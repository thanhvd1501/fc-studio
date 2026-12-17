import { memo, useDeferredValue, useEffect, useRef } from 'react'
import { useEditor, realtime, addLayer } from './stores/editor'
import {hasCardText} from './titleTemplates'
import {TextStudio} from './TextStudio'
import {SceneSettings, ClipControls, Director} from './SceneControls'
import {VideoLoops} from './VideoLoops'
export {MasterPreset} from './SceneControls'
const VisualSettings = memo(SceneSettings)
export function WorkspacePanel({tab}:{tab:string}) {
 const p=useEditor(s=>s.project),edit=useEditor(s=>s.edit)
 const visualProject=useDeferredValue(p)
 if(!p)return <p>Connecting editor…</p>
 return <div className="workspace-controls"><h3>{tab}</h3>
 {tab==='Nhanh'&&<><VideoLoops/><ClipControls quick/></>}
 {tab==='Nhanh'&&<SceneSettings project={p} quick/>}
 {tab==='Viz'&&<VisualSettings project={visualProject??p} quick={false}/>}
 {tab==='FX'&&<Director project={p}/>}
 {tab==='Nhanh'&&<><label>Project<input value={p.name} onChange={e=>edit(p=>{p.name=e.target.value})}/></label><label>Song title<input value={p.quickMetadata.songTitle} onChange={e=>edit(p=>{p.quickMetadata.songTitle=e.target.value})}/></label><label>Artist<input value={p.quickMetadata.artistOrChannel} onChange={e=>edit(p=>{p.quickMetadata.artistOrChannel=e.target.value})}/></label>{(['background','primary','secondary','accent','text','glow'] as const).map(k=><label key={k}>{k}<input type="color" value={p.moodPalette[k]} onChange={e=>edit(p=>{p.moodPalette[k]=e.target.value;p.moodPalette.name='Custom'})}/></label>)}</>}
 {tab==='Viz'&&<><p>Visual layers react to the selected audio band.</p><button onClick={()=>{addLayer();edit(p=>{const c=p.compositions.find(c=>c.id===p.mainCompositionId),l=c?.layers.at(-1);if(l){l.name='Audio visualizer';l.audioBindings=[{parameter:'opacity',signal:'band',expression:null,min:0,max:1,attack:30,release:160,band:0,amount:1,enabled:true}]}})}}>+ Visualizer</button>{p.compositions.find(c=>c.id===p.mainCompositionId)?.layers.filter(l=>l.kind==='shape').map(l=><label key={l.id}>{l.name}<input aria-label={`${l.name} opacity`} type="range" min="0" max="1" step="0.01" value={l.opacity??1} onChange={e=>edit(p=>{const x=p.compositions.flatMap(c=>c.layers).find(x=>x.id===l.id);if(x)x.opacity=Number(e.target.value)})}/></label>)}</>}
 {tab==='Đầu đề'&&<TextStudio/>}
 {tab==='FX'&&<><p>Composition passes</p>{p.compositions.find(c=>c.id===p.mainCompositionId)?.renderPasses.map(pass=><label key={pass.id}><input type="checkbox" checked={pass.enabled} onChange={e=>edit(p=>{const x=p.compositions.flatMap(c=>c.renderPasses).find(x=>x.id===pass.id);if(x)x.enabled=e.target.checked})}/>{pass.name}</label>)}<label>Title glow<input type="range" min="0" max="2" step="0.01" value={p.lyricDocument.textMaterial.glowIntensity??0} onChange={e=>edit(p=>{p.lyricDocument.textMaterial.glowIntensity=Number(e.target.value)})}/></label></>}
 </div>
}
export function LiveMeters() {
 const ref=useRef<HTMLCanvasElement>(null)
 useEffect(() => {
   const canvas = ref.current, ctx = canvas?.getContext('2d')
   if (!canvas || !ctx) return
   let id = 0, last = ''
   const draw = () => {
     const text = `${(realtime.position / 1000).toFixed(3)}s  ${realtime.fps.toFixed(1)} FPS`
     const left = Math.min(1, realtime.left) * 40, right = Math.min(1, realtime.right) * 40
     const signature = `${text}:${left}:${right}`
     if (signature !== last) {
       last = signature
       ctx.clearRect(0, 0, canvas.width, canvas.height)
       ctx.fillStyle = '#b7e8d9'
       ctx.font = '12px monospace'
       ctx.fillText(text, 5, 16)
       ctx.fillRect(205, 3, left, 5)
       ctx.fillRect(205, 12, right, 5)
     }
     id = requestAnimationFrame(draw)
   }
   id = requestAnimationFrame(draw)
   return () => cancelAnimationFrame(id)
 }, [])
 return <canvas ref={ref} width={250} height={22} aria-label="Timecode, renderer FPS and stereo VU"/>
}
export function StudioStatus() {
 const p=useEditor(s=>s.project),c=p?.compositions.find(c=>c.id===p.mainCompositionId)
 return <span>{c ? [c.width,c.height].join(' × ') : '—'} · FX {c?.renderPasses.filter(p=>p.enabled).length??0} · Title {p?.lyricDocument.lines.length ? `${p.lyricDocument.lines.length} cues` : p && hasCardText(p.quickMetadata) ? 'On' : 'Off'} · EQ {p?.audioSettings.eqEnabled?'On':'Off'} · Layers {c?.layers.length??0} · {p?.audioSettings.track?.split(/[\\/]/).at(-1)||'No audio'} · {((c?.durationMs??0)/1000).toFixed(1)}s</span>
}
