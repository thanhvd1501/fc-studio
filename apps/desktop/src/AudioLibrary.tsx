import { Icon } from './EditorUI'
import { useEffect, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { commands } from './types/bindings'
import { useEditor, waveform, markAudioLoaded } from './stores/editor'
export { waveform } from './stores/editor'
export function AudioLibrary() {
  const [recording,setRecording]=useState(false)
  async function mic() { if(recording){const r=await commands.editorMicStop();if(r.status==='error')setMessage(r.error.message);return} setRecording(true);setMessage('Recording microphone (max 10 minutes)');try{const r=await commands.editorMic();if(r.status==='error')throw Error(r.error.message);await load(r.data)}catch(e){setMessage(String(e))}finally{setRecording(false)} }
  const [source,setSource]=useState(''),[query,setQuery]=useState(''),[message,setMessage]=useState('')
  const [tracks,setTracks]=useState<{source:string;duration:number;lrc:boolean}[]>([])
  async function load(path: string) {
    setMessage('Đang nạp…')
    try { const r=await commands.editorAudio(path);if(r.status==='error')throw Error(r.error.message);const [duration,lrc,peaks]=r.data;markAudioLoaded(path);waveform.peaks=peaks;waveform.duration=duration;setTracks(t=>[...t.filter(t=>t.source!==path),{source:path,duration,lrc}]);useEditor.getState().edit(p=>{p.audioSettings.track=path;const c=p.compositions.find(c=>c.id===p.mainCompositionId);if(c)c.durationMs=Math.max(c.durationMs,duration)});setMessage('Đã nạp') }catch(e){setMessage(String(e))}
  }
  useEffect(()=>{if(!isTauri())return;let active=true;let stop:(()=>void)|undefined;void getCurrentWebview().onDragDropEvent(e=>{if(e.payload.type==='drop'){const paths=e.payload.paths;void (async()=>{for(const path of paths)if(/\.(mp3|wav|flac)$/i.test(path))await load(path)})()}}).then(fn=>{if(active)stop=fn;else fn()});return()=>{active=false;stop?.()}},[])
  return <div className="audio-library">
    <h2><Icon name="wave" size={20}/>Thư viện Âm thanh</h2>
    <label className="audio-search"><Icon name="search"/><input aria-label="Tìm âm thanh" placeholder="Tìm kiếm…" value={query} onChange={e=>setQuery(e.target.value)}/></label>
    <label className="audio-source"><span>Đường dẫn MP3 / WAV / FLAC hoặc Suno</span><input aria-label="Đường dẫn hoặc Suno URL" placeholder="Dán đường dẫn hoặc Suno URL" value={source} onChange={e=>setSource(e.target.value)}/></label>
    <button onClick={()=>void load(source)}>+ Thêm âm thanh / Suno</button>
    <button aria-pressed={recording} onClick={()=>void mic()}><Icon name="mic"/>{recording?'Stop recording':'Mic'}</button>
    <div className="audio-dropzone"><Icon name="wave" size={36}/><strong>Kéo thả âm thanh vào cửa sổ</strong><span>MP3, WAV, FLAC</span><small>Thêm nhạc để bắt đầu composition</small></div>
    {tracks.filter(t=>t.source.toLowerCase().includes(query.toLowerCase())).map(t=><button key={t.source} onClick={()=>void load(t.source)}>{t.source.split(/[\\/]/).at(-1)} · {(t.duration/1000).toFixed(1)}s · {t.lrc?'LRC ✓':'Chưa có LRC'}</button>)}
    <output aria-live="polite">{message}</output>
  </div>
}
