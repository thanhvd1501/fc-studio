import {useEffect, useRef} from 'react'
import {create} from 'zustand'
import files from '../../../assets/backgrounds/gallery.txt?raw'
import {publish, useEditor} from './stores/editor'
import {builtins, useLoopShelf, type Clip} from './loopLibrary'

const PREFIX = 'builtin-scene://'
const previews = import.meta.glob<string>('../../../assets/backgrounds/*.webp', {
  eager: true, query: '?url', import: 'default',
})
const gallery = files.trim().split(/\r?\n/).map(file => ({
  id: PREFIX + file,
  name: file.replace(/^ref-/, '').replace(/\.webp$/, '').replaceAll('-', ' ').replace(/\b[a-z]/g, c=>c.toUpperCase()),
  thumbnail: previews[`../../../assets/backgrounds/${file}`],
}))

export const DEFAULT_CENTER_SIZE = 58
// Drag previews never enter the undo journal until the gesture ends.
const useSizePreview = create<{value: number|null}>(()=>({value:null}))

export function CenterImageSize() {
  const center = useEditor(s=>s.project?.quickMetadata.centerImage)
  const size = center?.sizePercent ?? DEFAULT_CENTER_SIZE
  const display = useSizePreview(s=>s.value) ?? size
  const dragging = useRef(false)

  function commit(value:number) {
    if (!center || size === value) return
    useEditor.getState().edit(p=>{
      if (p.quickMetadata.centerImage) p.quickMetadata.centerImage.sizePercent = value
    })
  }
  function resize(value:number) {
    if (!dragging.current) return commit(value) // keyboard
    useSizePreview.setState({value})
    const p = useEditor.getState().project
    if (p?.quickMetadata.centerImage) {
      const meta = p.quickMetadata
      publish({...p, quickMetadata:{...meta, centerImage:{...p.quickMetadata.centerImage, sizePercent:value}}})
    }
  }
  function cancel() {
    if (!dragging.current) return
    dragging.current = false
    useSizePreview.setState({value:null})
    const p = useEditor.getState().project
    if (p) publish(p)
  }
  useEffect(()=>cancel, [])

  return <div className="scene-image-size">
    <label htmlFor="center-size">Kích thước ảnh giữa</label>
    <output htmlFor="center-size">{display}%</output>
    <input id="center-size" type="range" min={10} max={100} step={1} value={display}
      aria-valuetext={`${display}% cạnh ngắn`} disabled={!center}
      onPointerDown={e=>{
        if (!e.isPrimary || e.button!==0) return
        e.currentTarget.setPointerCapture(e.pointerId)
        dragging.current = true
      }}
      onChange={e=>resize(e.currentTarget.valueAsNumber)}
      onPointerUp={e=>{
        if (!dragging.current || !e.isPrimary) return
        dragging.current = false
        useSizePreview.setState({value:null})
        commit(e.currentTarget.valueAsNumber)
      }}
      onPointerCancel={cancel} onLostPointerCapture={cancel}/>
    <button type="button" aria-label="Đặt lại kích thước ảnh giữa" title="Mặc định: 58% cạnh ngắn"
      disabled={!center || size===DEFAULT_CENTER_SIZE} onClick={()=>commit(DEFAULT_CENTER_SIZE)}>Đặt lại</button>
  </div>
}

export function sceneImageLabel(source: string) {
  return gallery.find(image=>image.id===source)?.name ?? source.split(/[\\/]/).at(-1) ?? source
}
export function previewUrl(source: string|null|undefined) {
  if (!source) return undefined
  return gallery.find(image=>image.id===source)?.thumbnail
    ?? (/^https?:\/\//i.test(source) && /\.(png|webp|jpe?g)(?:[?#].*)?$/i.test(source) ? source : undefined)
}
// Design preview only. In the desktop app the native renderer owns the
// playhead, so a second browser video player must not run alongside it.
function DesignLoop({clip, overlay = false}: {clip: Clip; overlay?: boolean}) {
  const local = useLoopShelf(s => s.recent.find(c => c.source === clip.source)?.poster)
  const poster = builtins.find(c => c.source === clip.source)?.poster ?? local
  if (!poster) return null
  return <img className="loop-design-poster" alt={overlay ? 'Video phủ' : 'Video nền'} src={poster}
    style={{objectFit:clip.fit === 'stretch' ? 'fill' : clip.fit, opacity:clip.opacity ?? 1,
      transform:'scale(' + (clip.scale ?? 1) + ')', mixBlendMode:clip.blendMode === 'add' ? 'plus-lighter' : clip.blendMode}}/>
}
export function DesignSceneImages() {
  const video = useEditor(s=>s.project?.quickMetadata.loopBackground)
  const overlay = useEditor(s=>s.project?.quickMetadata.loopOverlay)
  const background = useEditor(s=>s.project?.quickMetadata.backgroundMedia)
  const cover = useEditor(s=>s.project?.quickMetadata.backgroundCover)
  const center = useEditor(s=>s.project?.quickMetadata.centerImage)
  const size = useSizePreview(s=>s.value) ?? center?.sizePercent ?? DEFAULT_CENTER_SIZE
  const full = previewUrl(background)
  const inset = previewUrl(center?.source)
  if (!full && !inset && !video?.enabled && !overlay?.enabled) return null
  return <div className="scene-photo-design">
    {video?.enabled ? <DesignLoop clip={video}/> : full && <img className="scene-photo-full" style={{objectFit:cover ? 'cover' : 'fill'}} src={full}
      alt="Nền lớn trong bản xem trước" referrerPolicy="no-referrer"/>}
    {inset && center && <div className={`scene-photo-tile ${center.shape}`} style={{width:`${size}cqmin`}}><img src={inset}
      alt="Ảnh giữa trong bản xem trước" referrerPolicy="no-referrer"/></div>}
    {overlay?.enabled && <DesignLoop clip={overlay} overlay/>}
  </div>
}

type Target = 'background' | 'center'
export function SceneImageGallery({target, setTarget, active, onSelect}: {
  target: Target, setTarget: (target: Target)=>void, active: string|null|undefined, onSelect: (source: string)=>void,
}) {
  return <div className="scene-image-fields" role="group" aria-label="Ảnh có sẵn">
    <strong>Ảnh có sẵn</strong>
    <div className="scene-grid">
      <button aria-pressed={target==='background'} onClick={()=>setTarget('background')}>Dùng làm nền lớn</button>
      <button aria-pressed={target==='center'} onClick={()=>setTarget('center')}>Dùng làm ảnh giữa</button>
    </div>
    <div className="scene-image-gallery">{gallery.map(image=>
      <button key={image.id} aria-pressed={active===image.id} disabled={!image.thumbnail}
        onClick={()=>onSelect(image.id)} title={image.name}>
        {image.thumbnail && <img src={image.thumbnail} alt="" loading="lazy"/>}
        <span>{image.name}</span>
      </button>
    )}</div>
  </div>
}

