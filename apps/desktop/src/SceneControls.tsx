import {useEffect, useState} from 'react'
import {create} from 'zustand'
import {isTauri} from '@tauri-apps/api/core'
import {getCurrentWebview} from '@tauri-apps/api/webview'
import masters from '../../../assets/presets/masters.json'
import moods from '../../../assets/presets/moods.json'
import transitions from '../../../assets/presets/transitions.json'
import {useEditor, realtime} from './stores/editor'
import {Icon} from './EditorUI'
import {CenterImageSize, DEFAULT_CENTER_SIZE, SceneImageGallery, sceneImageLabel} from './SceneImages'
import {commands, type CenterImageShape} from './types/bindings'
import type {Atmosphere, SceneFx_Serialize as Scene, TransitionStyle, TitleLayout, Project_Serialize as Project} from './types/bindings'

export const particles = {champagne:'Bụi sâm panh',embers:'Than hồng nhung',stardust:'Bụi sao tinh tú',flares:'Pháo sáng 4 cánh',neonRain:'Mưa Neon'}
export const atmospheres = {
  horizon: 'Sương mù chân trời', aurora: 'Sương mù cực quang', smoke: 'Khói sân khấu',
  gold: 'Rò rỉ vàng', prism: 'Prism Flare', dream: 'Cảnh giấc mơ',
  silkCurtain: 'Màn lụa cực quang', sunShafts: 'Nắng xuyên mây',
  lunarHalo: 'Hào quang trăng', lensBokeh: 'Bokeh trôi',
  nebula: 'Tinh vân', waterCaustics: 'Vân sáng mặt nước',
  velvetDunes: 'Đồi nhung', anamorphicFlare: 'Vệt sáng điện ảnh',
} satisfies Record<Atmosphere, string>

const edit = (change: (project: Project) => void) => useEditor.getState().edit(change)
const main = (project: Project) => project.compositions.find(c => c.id === project.mainCompositionId)
const palette = (name: string | undefined) => moods.find(m => m.name === name) ?? moods[0]!
const sceneOf = (index: number) => ({stageLights:false, ...structuredClone(masters[index]!.scene)}) as Scene
const update = (change: (scene: Scene) => void) => edit(p => change(p.sceneFx ??= sceneOf(0)))
export function selectMaster(index: number) {
  const {project, commit}=useEditor.getState()
  const master=masters[index]
  if (!project || !master) return
  const meta=project.quickMetadata
  const background=master.background ?? null
  // An explicit photo, video or cover is never replaced by a scene change.
  // A matched plate follows the master until the user chooses their own.
  const follow=meta.presetBackground && meta.backgroundMedia?.startsWith('builtin-scene://ref-')
  const quickMetadata=follow || (!meta.backgroundMedia && background)
    ? {...meta,backgroundMedia:background,backgroundCover:!!background,presetBackground:!!background}
    : meta
  commit({...project,quickMetadata,sceneFx:sceneOf(index),moodPalette:{...palette(master.moods[0])}})
}

export function selectMood(name:string) {
  const {project,commit}=useEditor.getState()
  if(project)commit({...project,sceneFx:project.sceneFx??sceneOf(0),moodPalette:{...palette(name)}})
}
export function MasterPreset() {
  const id = useEditor(s => s.project?.sceneFx?.preset)
  const index = masters.findIndex(m => m.scene.preset === id)
  return <div className="master-preset">
    <button aria-label="Previous preset" onClick={() => selectMaster((Math.max(index,0)+masters.length-1)%masters.length)}><Icon name="previous"/></button>
    <select aria-label="Master Preset" value={index} onChange={e => selectMaster(Number(e.target.value))}>
      <option value={-1} disabled>Custom</option>{masters.map((m,i) => <option key={m.scene.preset} value={i}>{m.name}</option>)}
    </select><button aria-label="Next preset" onClick={() => selectMaster((index+1)%masters.length)}><Icon name="next"/></button>
  </div>
}

function Slider({label,value,min,max,change}: {label:string,value:number,min:number,max:number,change:(v:number)=>void}) {
  return <label>{label}<input type="range" min={min} max={max} step="1" value={value} onChange={e=>change(Number(e.target.value))}/><output>{Math.round(value)}%</output></label>
}

export function SceneSettings({project:p,quick}: {project:Project,quick:boolean}) {
  const s=p.sceneFx ?? sceneOf(0)
  const preset=masters.find(m=>m.scene.preset===s.preset) ?? masters[0]!
  return <section className="scene-settings">
    {!quick && <><h4>Master Presets</h4><div className="scene-grid">{masters.map((m,i)=><button key={m.scene.preset} aria-pressed={p.sceneFx?.preset===m.scene.preset} onClick={()=>selectMaster(i)}>{m.name}</button>)}</div>
    <h4 id="scene-mood-heading">Màu sắc &amp; tâm trạng khung cảnh</h4>
    <div className="scene-grid scene-moods" role="group" aria-labelledby="scene-mood-heading">
      {preset.moods.map(name => {
        const {primary,secondary,accent} = palette(name)
        return <button key={name} aria-pressed={p.moodPalette.name===name} onClick={()=>selectMood(name)}>
          <span aria-hidden="true" style={{background:`linear-gradient(90deg, ${primary} 40%, ${secondary} 40% 70%, ${accent} 70%)`}}/>
          {name}
        </button>
      })}
    </div></>}
    <h4>{quick?'Transform Visualizer':'Tùy chỉnh nhanh'}</h4>
    <Slider label="Quy mô" value={(s.scale??1)*100} min={5} max={400} change={v=>update(s=>{s.scale=v/100})}/>
    <Slider label="Độ mờ" value={(s.opacity??1)*100} min={0} max={100} change={v=>update(s=>{s.opacity=v/100})}/>
    <label>Số dải phổ<input type="range" min={128} max={144} step={1} value={s.bars} onChange={e=>update(s=>{s.bars=Number(e.target.value)})}/><output>{s.bars}</output></label>
    {(['X','Y'] as const).map((axis,i)=><Slider key={axis} label={axis} value={(s.position[i]??0)*100} min={-100} max={100} change={v=>update(s=>{s.position[i]=v/100})}/>)}
    <div className="scene-grid">{['Trái','Giữa','Phải'].map((name,i)=><button key={name} onClick={()=>update(s=>{s.position=[(i-1)*0.25,0]})}>{name}</button>)}</div>
    <label>Hạt bụi<select value={p.sceneFx?.particles??''} onChange={e=>update(s=>{s.particles=e.target.value as Scene['particles'] || null})}>
      <option value="">Tắt</option>{Object.entries(particles).map(([id,name])=><option key={id} value={id}>{name}</option>)}</select></label>
    <Slider label="Gió" value={(s.wind??0)*100} min={-100} max={100} change={v=>update(s=>{s.wind=v/100})}/>
    <label>Khí quyển<select value={p.sceneFx?.atmosphere??''} onChange={e=>update(s=>{s.atmosphere=e.target.value as Scene['atmosphere'] || null})}>
      <option value="">Tắt</option>{Object.entries(atmospheres).map(([id,name])=><option key={id} value={id}>{name}</option>)}</select></label>
    <label>Đèn sân khấu<input type="checkbox" checked={s.stageLights ?? false} onChange={e=>update(scene=>{scene.stageLights=e.target.checked})}/></label>
    {quick && !p.quickMetadata.titleCard && <label>Bố cục tiêu đề<select value={p.quickMetadata.titleLayout} onChange={e=>edit(p=>{p.quickMetadata.titleLayout=e.target.value as TitleLayout})}>{['center','topLeft','topCenter','topRight','bottomLeft','bottomRight'].map(name=><option key={name}>{name}</option>)}</select></label>}
  </section>
}

const isImage=(path:string)=>/\.(png|webp|jpe?g)(?:[?#].*)?$/i.test(path)
const isVideo=(path:string)=>/\.(mp4|mov|webm|mkv)(?:[?#].*)?$/i.test(path)
const useBackgroundLibrary = create<{paths:string[], remember:(path:string)=>void}>(set=>({
  paths:[], remember:path=>set(state=>({paths:[path,...state.paths.filter(x=>x!==path)]}))
}))
type ClipRole = 'background' | 'center' | 'overlay' | 'intro'
const shapes: [CenterImageShape, string][] = [
  ['square', 'Vuông'], ['roundedSquare', 'Vuông bo góc'], ['circle', 'Tròn'],
]

export function ClipControls({quick}: {quick:boolean}) {
  const [sourceDraft, setSourceDraft] = useState<string|null>(null)
  const [centerDraft, setCenterDraft] = useState<string|null>(null)
  const [preferredShape, setPreferredShape] = useState<CenterImageShape>('roundedSquare')
  const [galleryTarget, setGalleryTarget] = useState<'background'|'center'>('background')
  const [picking, setPicking] = useState(false)
  const [message, setMessage] = useState('')
  const library = useBackgroundLibrary(s => s.paths)
  const background = useEditor(s => s.project?.quickMetadata.backgroundMedia)
  const center = useEditor(s => s.project?.quickMetadata.centerImage)
  const source = sourceDraft ?? background ?? ''
  const centerSource = centerDraft ?? center?.source ?? ''
  const shape = center?.shape ?? preferredShape

  function apply(path: string, role: ClipRole) {
    path = path.trim()
    if (!isImage(path) && (role === 'center' || !isVideo(path))) {
      setMessage(role === 'center' ? 'Ảnh giữa phải là PNG, JPEG hoặc WebP.' : 'Chọn đường dẫn ảnh hoặc video.')
      return
    }
    setMessage('')
    if (isVideo(path)) useBackgroundLibrary.getState().remember(path)
    if (role === 'background') setSourceDraft(null)
    if (role === 'center') setCenterDraft(null)
    edit(p => {
      if (role === 'background') {
        p.quickMetadata.backgroundMedia = path
        p.quickMetadata.backgroundCover = isImage(path)
        p.quickMetadata.presetBackground = false
        return
      }
      if (role === 'center') {
        const previous = p.quickMetadata.centerImage
        p.quickMetadata.centerImage = {
          source: path, shape: previous?.shape ?? preferredShape,
          sizePercent: previous?.sizePercent ?? DEFAULT_CENTER_SIZE,
        }
        return
      }
      const c=main(p)
      if(!c)return
      const start=role==='intro'?0:Math.min(realtime.position,c.durationMs)
      const end=role==='intro'?Math.min(c.durationMs||3000,3000):c.durationMs||start+3000
      c.durationMs=Math.max(c.durationMs,end)
      c.layers.push({id:crypto.randomUUID(),name:path.split(/[\\/]/).at(-1)||path,kind:isImage(path)?'image':'video',sourceId:path,startMs:start,endMs:end,locked:false,visible:true,blendMode:'normal',opacity:1,transform:{scale:1,x:0,y:0,rotation:0},audioBindings:[]})
    })
  }

  async function pick(role: 'background'|'center') {
    setPicking(true)
    try {
      const result = await commands.chooseSceneImage()
      if (result.status === 'error') setMessage(result.error.message)
      else if (result.data) apply(result.data, role)
    } catch (error) {
      setMessage(String(error))
    } finally {
      setPicking(false)
    }
  }

  function clear(role: 'background'|'center') {
    setMessage('')
    if (role === 'background') {
      setSourceDraft(null)
      edit(p => {
        p.quickMetadata.backgroundMedia = null
        p.quickMetadata.backgroundCover = false
        p.quickMetadata.presetBackground = false
      })
    } else {
      setCenterDraft(null)
      edit(p => { p.quickMetadata.centerImage = null })
    }
  }

  useEffect(() => {
    if(!quick||!isTauri())return
    let active=true
    const stop=getCurrentWebview().onDragDropEvent(e=>{
      if(active && e.payload.type==='drop'){
        const path=e.payload.paths.find(p=>isImage(p)||isVideo(p))
        if(path)apply(path,'background')
      }
    })
    return ()=>{active=false;void stop.then(unlisten=>unlisten())}
  },[quick])

  return <section>
    <h4>{quick ? 'Ảnh nền & ảnh giữa' : 'Clip & FX'}</h4>
    <div className="scene-image-fields" role="group" aria-label="Nền toàn khung">
      {quick && <strong>Nền toàn khung</strong>}
      <input aria-label={quick ? 'Đường dẫn nền lớn' : 'Đường dẫn media'} placeholder="Đường dẫn ảnh hoặc video" value={source}
        onChange={e=>setSourceDraft(e.target.value)} onKeyDown={e=>{if(e.key==='Enter')apply(source,'background')}}/>
      <div className="scene-grid">
        {quick && <button disabled={picking || !isTauri()} onClick={()=>void pick('background')}>Chọn ảnh nền lớn</button>}
        <button onClick={()=>apply(source,'background')}>{quick ? 'Áp dụng nền lớn' : '+ Vòng lặp BG'}</button>
        {!quick&&<><button onClick={()=>apply(source,'overlay')}>+ Lớp phủ</button><button onClick={()=>apply(source,'intro')}>+ Video giới thiệu</button></>}
        {background && <button onClick={()=>clear('background')}>Gỡ nền lớn</button>}
      </div>
      {background && <small title={background}>{sceneImageLabel(background)}</small>}
      {library.length>0&&<label>Thư viện nền lặp<select value={background??''} onChange={e=>apply(e.target.value,'background')}><option value="" disabled>Chọn video</option>{library.map(path=><option key={path}>{path}</option>)}</select></label>}
    </div>
    {quick && <>
      <div className="scene-image-fields" role="group" aria-label="Ảnh giữa">
        <strong>Ảnh giữa</strong>
        <input aria-label="Đường dẫn ảnh giữa" placeholder="Đường dẫn PNG, JPEG hoặc WebP" value={centerSource}
          onChange={e=>setCenterDraft(e.target.value)} onKeyDown={e=>{if(e.key==='Enter')apply(centerSource,'center')}}/>
        <div className="scene-grid">
          <button disabled={picking || !isTauri()} onClick={()=>void pick('center')}>Chọn ảnh giữa</button>
          <button onClick={()=>apply(centerSource,'center')}>Áp dụng ảnh giữa</button>
          {center && <button onClick={()=>clear('center')}>Gỡ ảnh giữa</button>}
        </div>
        {center && <small title={center.source}>{sceneImageLabel(center.source)}</small>}
        <label>Hình ảnh giữa<select value={shape} onChange={e=>{
          const next=e.target.value as CenterImageShape
          setPreferredShape(next)
          if (center) edit(p=>{if(p.quickMetadata.centerImage)p.quickMetadata.centerImage.shape=next})
        }}>{shapes.map(([value,label])=><option key={value} value={value}>{label}</option>)}</select></label>
        <CenterImageSize key={center?.source}/>
      </div>
      <SceneImageGallery target={galleryTarget} setTarget={setGalleryTarget}
        active={galleryTarget==='background' ? background : center?.source} onSelect={id=>apply(id,galleryTarget)}/>
    </>}
    {message && <p role="alert">{message}</p>}
  </section>
}

export function Director({project}: {project:Project}) {
  const [query,setQuery]=useState(''),[group,setGroup]=useState('Tất cả')
  const groups=['Tất cả',...new Set(transitions.map(t=>t.group))]
  const s=project.sceneFx
  function insert(t:typeof transitions[number]){
    edit(p=>{
      const c=main(p)
      if(!c)return
      const startMs=Math.round(realtime.position)
      const endMs=startMs+t.durationMs
      c.durationMs=Math.max(c.durationMs,endMs)
      p.transitions.push({id:crypto.randomUUID(),fromLayerId:'',toLayerId:'',transition:'custom',startMs,endMs,durationMs:t.durationMs,intensity:t.intensity,style:{...t.style,family:t.style.family as TransitionStyle['family']}})
    })
  }
  return <section><ClipControls quick={false}/><h4>Đạo diễn · Máy quay · Thẻ</h4>
    {(['kick','pan','zoom'] as const).map(key=><Slider key={key} label={{kick:'Rung theo kick',pan:'Pan',zoom:'Zoom'}[key]} value={(s?.[key]??0)*100} min={key==='kick'?0:-100} max={100} change={v=>update(s=>{s[key]=v/100})}/>)}
    <h4>+ Hiệu ứng chuyển tiếp</h4><input placeholder="Tìm chuyển tiếp" aria-label="Tìm chuyển tiếp" value={query} onChange={e=>setQuery(e.target.value)}/>
    <select aria-label="Nhóm chuyển tiếp" value={group} onChange={e=>setGroup(e.target.value)}>{groups.map(g=><option key={g}>{g}</option>)}</select>
    <div className="scene-grid transition-library">{transitions.filter(t=>(group==='Tất cả'||t.group===group)&&t.name.toLowerCase().includes(query.trim().toLowerCase())).map(t=><button key={t.id} onClick={()=>insert(t)}>{t.name}</button>)}</div>
    {project.transitions.filter(t=>t.style).map(t=><label key={t.id}>{t.style?.family} · {t.startMs}–{t.endMs} ms<button onClick={()=>edit(p=>{p.transitions=p.transitions.filter(x=>x.id!==t.id)})}>Gỡ</button></label>)}
  </section>
}
