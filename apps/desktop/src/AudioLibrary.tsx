import { DjStudio } from './DjStudio'
import { DjConsole } from './DjConsole'
import { isDjConsoleOpen } from './dj-console-session'
import { Icon } from './EditorUI'
import { useEffect, useRef, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { commands } from './types/bindings'
import { useEditor, waveform, markAudioLoaded } from './stores/editor'
export { waveform } from './stores/editor'
export function AudioLibrary({showDj}: {showDj: boolean}) {
  const [recording,setRecording]=useState(false)
  async function mic() { if(recording){const r=await commands.editorMicStop();if(r.status==='error')setMessage(r.error.message);return} setRecording(true);setMessage('Recording microphone (max 10 minutes)');try{const r=await commands.editorMic();if(r.status==='error')throw Error(r.error.message);await load(r.data)}catch(e){setMessage(String(e))}finally{setRecording(false)} }
  const [source,setSource]=useState(''),[query,setQuery]=useState(''),[message,setMessage]=useState('')
  const [tracks,setTracks]=useState<{source:string;duration:number;lrc:boolean}[]>([])
  const [picking,setPicking]=useState(false)
  const browserPicker = useRef<HTMLInputElement>(null)

  async function pickAudio() {
    if (!isTauri()) {
      browserPicker.current?.click()
      return
    }
    setPicking(true)
    try {
      const result = await commands.chooseAudioFile()
      if (result.status === 'error') setMessage(result.error.message)
      else if (result.data) await load(result.data)
    } catch (error) {
      setMessage(String(error))
    } finally {
      setPicking(false)
    }
  }

  async function load(path: string) {
    if (!path.trim()) return
    if (!isTauri()) {
      setMessage('Mở FC Studio trên Windows để nhập âm thanh vào dự án.')
      return
    }
    setMessage('Đang nạp…')
    try {
      const r = await commands.editorAudio(path)
      if (r.status === 'error') throw Error(r.error.message)
      const [duration, lrc, peaks] = r.data
      const previous = waveform.duration
      markAudioLoaded(path)
      waveform.peaks = peaks
      waveform.duration = duration
      setTracks(t => [...t.filter(t => t.source !== path), { source: path, duration, lrc }])
      useEditor.getState().edit(p => {
        const c = p.compositions.find(c => c.id === p.mainCompositionId)
        // A loop follows the song even when a shorter one replaces it. Never
        // truncate manually timed footage, transitions or lyrics.
        if (c) {
          const followsSong = p.audioSettings.track && c.durationMs === previous &&
            !c.layers.length && !c.preCompositionIds.length && !p.transitions.length && !p.lyricDocument.lines.length
          c.durationMs = followsSong ? duration : Math.max(c.durationMs, duration)
        }
        p.audioSettings.track = path
      })
      setMessage('Đã nạp')
    } catch (e) {
      setMessage(String(e))
    }
  }
  useEffect(() => {
    if (!isTauri()) return
    let active = true
    let stop: (() => void) | undefined
    void getCurrentWebview().onDragDropEvent(event => {
      if (!active || isDjConsoleOpen() || event.payload.type !== 'drop') return
      const paths = event.payload.paths
      void (async () => {
        for (const path of paths) {
          if (!active || isDjConsoleOpen()) break
          if (/\.(mp3|wave?|flac|ogg)$/i.test(path)) await load(path)
        }
      })()
    }).then(fn => { if (active) stop = fn; else fn() })
    return () => { active = false; stop?.() }
  }, [])
  return <div className="audio-library">
    <h2><Icon name="wave" size={20}/>Thư viện Âm thanh</h2>
    <label className="audio-search"><Icon name="search"/><input aria-label="Tìm âm thanh" placeholder="Tìm kiếm…" value={query} onChange={e=>setQuery(e.target.value)}/></label>
    <button type="button" disabled={picking} onClick={()=>void pickAudio()}>+ Thêm âm thanh</button>
    {!isTauri() && <input ref={browserPicker} hidden type="file" accept=".mp3,.wav,.wave,.flac,.ogg"
      onChange={e=>{
        // Browser previews cannot expose a filesystem path to the desktop decoder.
        if (e.currentTarget.files?.length) setMessage('Mở FC Studio trên Windows để nhập âm thanh vào dự án.')
        e.currentTarget.value=''
      }}/>}
    {showDj && <DjConsole/>}
    <DjStudio visible={showDj}/>
    <form className="audio-source" onSubmit={e=>{
      e.preventDefault()
      if (!picking) void load(source.trim())
    }}>
      <input aria-label="Đường dẫn hoặc Suno URL" placeholder="Dán đường dẫn hoặc Suno URL" value={source} onChange={e=>setSource(e.target.value)}/>
      <button type="submit" aria-label="Nhập đường dẫn hoặc Suno URL" disabled={picking || !source.trim()}>Nhập</button>
    </form>
    <button aria-pressed={recording} onClick={()=>void mic()}><Icon name="mic"/>{recording?'Stop recording':'Mic'}</button>
    <div className="audio-dropzone"><Icon name="wave" size={36}/><strong>Kéo thả âm thanh vào cửa sổ</strong><span>MP3, WAV, FLAC, OGG</span><small>Thêm nhạc để bắt đầu composition</small></div>
    {tracks.filter(t=>t.source.toLowerCase().includes(query.toLowerCase())).map(t=><button key={t.source} onClick={()=>void load(t.source)}>{t.source.split(/[\\/]/).at(-1)} · {(t.duration/1000).toFixed(1)}s · {t.lrc?'LRC ✓':'Chưa có LRC'}</button>)}
    <output aria-live="polite">{message}</output>
  </div>
}
