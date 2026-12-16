import {useEditor} from './stores/editor'

const PREFIX = 'builtin-scene://'
const previews = import.meta.glob<string>('../../../assets/backgrounds/*.webp', {
  eager: true, query: '?url', import: 'default',
})
const gallery = [
  ['aurora-lake.webp', 'Aurora Lake'],
  ['neon-ridges.webp', 'Neon Ridges'],
  ['velvet-orbit.webp', 'Velvet Orbit'],
].map(([file, name]) => ({
  id: PREFIX + file,
  name: name!,
  thumbnail: previews[`../../../assets/backgrounds/${file}`],
}))

export function sceneImageLabel(source: string) {
  return gallery.find(image=>image.id===source)?.name ?? source.split(/[\\/]/).at(-1) ?? source
}
function previewUrl(source: string|null|undefined) {
  if (!source) return undefined
  return gallery.find(image=>image.id===source)?.thumbnail
    ?? (/^https?:\/\//i.test(source) && /\.(png|webp|jpe?g)(?:[?#].*)?$/i.test(source) ? source : undefined)
}
export function DesignSceneImages() {
  const background = useEditor(s=>s.project?.quickMetadata.backgroundMedia)
  const cover = useEditor(s=>s.project?.quickMetadata.backgroundCover)
  const center = useEditor(s=>s.project?.quickMetadata.centerImage)
  const full = previewUrl(background)
  const inset = previewUrl(center?.source)
  if (!full && !inset) return null
  return <div className="scene-photo-design">
    {full && <img className="scene-photo-full" style={{objectFit:cover ? 'cover' : 'fill'}} src={full}
      alt="Nền lớn trong bản xem trước" referrerPolicy="no-referrer"/>}
    {inset && center && <div className={`scene-photo-tile ${center.shape}`}><img src={inset}
      alt="Ảnh giữa trong bản xem trước" referrerPolicy="no-referrer"/></div>}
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

