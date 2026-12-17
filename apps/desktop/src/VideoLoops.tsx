import { useEffect, useRef, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { Icon } from './EditorUI'
import { applyLoop, builtins, loopName, rememberVideo, useLoopShelf, type Clip, type LoopSlot } from './loopLibrary'
import { publish, useEditor } from './stores/editor'
import { commands } from './types/bindings'
import './video-loops.css'

const slots = [
  ['loopBackground', 'Nền toàn khung'],
  ['loopOverlay', 'Lớp phủ'],
] as const
const modes: Record<Clip['blendMode'], string> = {
  normal: 'Bình thường', screen: 'Làm sáng', add: 'Cộng', multiply: 'Nhân', overlay: 'Phủ',
}

function update(slot: LoopSlot, change: Partial<Clip> | null) {
  useEditor.getState().edit(p => {
    const clip = p.quickMetadata[slot]
    if (clip) p.quickMetadata[slot] = change ? { ...clip, ...change } : null
  })
}

// Send transient values to the renderer but only record one undo per drag.
function Level({ slot, clip, field }: { slot: LoopSlot; clip: Clip; field: 'opacity' | 'scale' }) {
  const [draft, setDraft] = useState<number | null>(null)
  const dragging = useRef(false)
  const percent = Math.round((clip[field] ?? 1) * 100)
  const scale = field === 'scale'
  const title = scale ? 'Tỉ lệ' : 'Độ mờ'

  function cancel() {
    if (!dragging.current) return
    dragging.current = false
    setDraft(null)
    const p = useEditor.getState().project
    if (p) publish(p)
  }
  useEffect(() => cancel, [])
  function commit(v: number) {
    if (v === percent) return cancel()
    dragging.current = false
    setDraft(null)
    update(slot, { [field]: v / 100 })
  }

  return <label className="loop-level">
    {title}
    <input type="range" min={scale ? 10 : 0} max={scale ? 400 : 100} value={draft ?? percent}
      aria-label={title + ' video lặp'} aria-valuetext={(draft ?? percent) + '%'}
      onPointerDown={e => {
        if (e.button !== 0 || !e.isPrimary) return
        dragging.current = true
        e.currentTarget.setPointerCapture(e.pointerId)
      }}
      onChange={e => {
        const value = e.currentTarget.valueAsNumber
        if (!dragging.current) return commit(value)
        setDraft(value)
        const p = useEditor.getState().project
        if (p) publish({ ...p, quickMetadata: { ...p.quickMetadata, [slot]: { ...clip, [field]: value / 100 } } })
      }}
      onPointerUp={e => { if (dragging.current && e.isPrimary) commit(e.currentTarget.valueAsNumber) }}
      onPointerCancel={cancel} onLostPointerCapture={cancel}/>
    <output>{draft ?? percent}%</output>
  </label>
}

function Settings({ slot, clip }: { slot: LoopSlot; clip: Clip }) {
  return <div className="loop-settings">
    <div className="loop-current">
      <button aria-pressed={clip.enabled} aria-label="Hiện video lặp"
        title={clip.enabled ? 'Ẩn video' : 'Hiện video'} onClick={() => update(slot, { enabled: !clip.enabled })}>
        <Icon name={clip.enabled ? 'eye' : 'eyeOff'}/>
      </button>
      <strong title={clip.source}>{clip.enabled ? '' : 'Đã ẩn · '}{loopName(clip.source)}</strong>
      <button aria-label="Gỡ video lặp" title="Gỡ khỏi dự án" onClick={() => update(slot, null)}>
        <Icon name="trash" size={15}/>
      </button>
    </div>
    <label>Khung hình
      <select value={clip.fit} onChange={e => update(slot, { fit: e.target.value as Clip['fit'] })}>
        <option value="cover">Lấp đầy</option>
        <option value="contain">Vừa khung</option>
        <option value="stretch">Kéo giãn</option>
      </select>
    </label>
    {slot === 'loopOverlay' && <label>Hòa trộn
      <select value={clip.blendMode} onChange={e => update(slot, { blendMode: e.target.value as Clip['blendMode'] })}>
        {Object.entries(modes).map(([id, text]) => <option key={id} value={id}>{text}</option>)}
      </select>
    </label>}
    <Level slot={slot} clip={clip} field="scale"/>
    <Level slot={slot} clip={clip} field="opacity"/>
  </div>
}

export function VideoLoops() {
  const meta = useEditor(s => s.project?.quickMetadata)
  const { slot, recent } = useLoopShelf()
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  const clip = meta?.[slot]
  const bg = meta?.loopBackground?.source
  const fg = meta?.loopOverlay?.source

  useEffect(() => {
    if (bg) void rememberVideo(bg)
    if (fg) void rememberVideo(fg)
  }, [bg, fg])

  async function pick() {
    if (!isTauri()) return setMessage('Mở ứng dụng desktop để chọn video trên máy.')
    setBusy(true)
    setMessage('')
    try {
      const result = await commands.chooseLoopVideo()
      if (result.status === 'error') setMessage(result.error.message)
      else if (result.data) applyLoop(slot, result.data)
    } catch (error) {
      setMessage(String(error))
    } finally {
      setBusy(false)
    }
  }

  if (!meta) return null
  const local = recent.map(({ source, poster }) => ({ source, poster, name: loopName(source), mood: 'Trên máy' }))
  return <section className="video-loops" aria-label="Video lặp">
    <h4><Icon name="replay" size={15}/> Video lặp <span>{builtins.length} mẫu</span></h4>
    <div className="loop-modes">
      {slots.map(([id, label]) => <button key={id} aria-label={label} aria-pressed={slot === id}
        onClick={() => { setMessage(''); useLoopShelf.setState({ slot: id }) }}>
        {id === 'loopBackground' ? <span>Nền<span className="loop-long"> toàn khung</span></span> : label}
        {meta[id] && <Icon name={meta[id]?.enabled ? 'eye' : 'eyeOff'} size={13}/>}
      </button>)}
    </div>
    {clip && <Settings key={slot + clip.source} slot={slot} clip={clip}/>}
    <button className="loop-pick" onClick={() => void pick()} disabled={busy}
      title="MP4, MOV, MKV, WebM, M4V, AVI">
      <Icon name="folder"/>{busy ? 'Đang kiểm tra…' : 'Thêm video từ máy'}
    </button>
    {message && <small role="alert">{message}</small>}
    <div className="loop-gallery" role="group" aria-label="Thư viện video lặp">
      {[...local, ...builtins].map(({ source, name, mood, poster }) => {
        const active = clip?.source === source && clip.enabled
        return <button key={source} title={source.startsWith('builtin-loop://') ? name + ' · ' + mood : source}
          aria-label={name} aria-pressed={active} onClick={() => { setMessage(''); applyLoop(slot, source) }}>
          {poster ? <img src={poster} alt="" loading="lazy" decoding="async"/> : <Icon name="film" size={23}/>}
          <strong>{name}</strong><small>{mood}</small>
          {active && <span>Đang dùng</span>}
        </button>
      })}
    </div>
    <small>Lặp đến hết bài nhạc, không lấy tiếng của video.</small>
  </section>
}
