import { waveform } from './AudioLibrary'
import { useEffect, useRef } from 'react'
import { addLayer, connectEditor, realtime, transport, togglePlayback, useEditor, publish } from './stores/editor'
import { Icon } from './EditorUI'
import { TransportControls } from './TransportControls'
import type { BlendMode } from './types/bindings'
export function Timeline() {
  const comp = useEditor(s => s.project?.compositions.find(c => c.id === s.project?.mainCompositionId))
  const canvas = useRef<HTMLCanvasElement>(null)

  const drag = useRef<{ id: string; edge: string; x: number; start: number; end: number; a: number; b: number } | null>(null)
  const lastPreview = useRef(0)
  const dragged = useRef('')
  useEffect(() => { void connectEditor() }, [])
  useEffect(() => {
    const el = canvas.current; if (!el) return
    let frame = 0
    const draw = () => {
      const ctx = el.getContext('2d'); if (!ctx) return
      const w = el.clientWidth, h = el.clientHeight, dpr = devicePixelRatio
      if (el.width !== Math.round(w*dpr) || el.height !== Math.round(h*dpr)) { el.width = Math.round(w*dpr); el.height = Math.round(h*dpr) }
      ctx.setTransform(dpr,0,0,dpr,0,0); ctx.fillStyle = '#11141a'; ctx.fillRect(0,0,w,h)
      const p = useEditor.getState().project, c = p?.compositions.find(c => c.id === p.mainCompositionId)
      const scale = w / (c?.durationMs || 60000) * realtime.zoom
      ctx.strokeStyle='rgba(255,255,255,.06)';ctx.beginPath();for(let y=22;y<h;y+=34){ctx.moveTo(0,y);ctx.lineTo(w,y)}ctx.stroke();
      ctx.save();ctx.translate(-realtime.pan*scale,0);
      ctx.font = '11px monospace'; ctx.fillStyle = '#9cabbc'
      for (let x=Math.floor(realtime.pan*scale/80)*80; x<w+realtime.pan*scale; x+=80) { ctx.fillText(`${(x/scale/1000).toFixed(1)}s`, x+3, 15);ctx.beginPath();ctx.moveTo(x,22);ctx.lineTo(x,h);ctx.stroke() }
      c?.layers.forEach((l,i) => { const d=drag.current?.id === l.id ? drag.current : null; const a=(d?.a ?? l.startMs)*scale,b=(d?.b ?? l.endMs)*scale; ctx.fillStyle=l.visible?'#22434e':'#29323e';ctx.fillRect(a,28+i*34,Math.max(1,b-a),27);ctx.fillStyle='#dce8f5';ctx.fillText(l.name,a+8,46+i*34);ctx.fillRect(a,28+i*34,3,27);ctx.fillRect(b-3,28+i*34,3,27) })
      ctx.strokeStyle='#00d2d3';ctx.beginPath();waveform.peaks.forEach((v,i)=>{const x=i/waveform.peaks.length*waveform.duration*scale;ctx.moveTo(x,h-16+(v[0]||0)*12);ctx.lineTo(x,h-16+(v[1]||0)*12)});ctx.stroke();
      ctx.fillStyle='#00d2d3';ctx.fillRect(realtime.position*scale,22,2,h);ctx.beginPath();ctx.moveTo(realtime.position*scale-5,18);ctx.lineTo(realtime.position*scale+7,18);ctx.lineTo(realtime.position*scale+1,27);ctx.closePath();ctx.fill()
      ctx.restore();ctx.fillStyle='#00d2d3';ctx.fillRect(w-8,h-40,3,-Math.min(1,realtime.left)*40);ctx.fillRect(w-4,h-40,3,-Math.min(1,realtime.right)*40);
      frame=requestAnimationFrame(draw)
    }; frame=requestAnimationFrame(draw);return () => cancelAnimationFrame(frame)
  }, [])
  const editLayer = (id: string, fn: (l: NonNullable<typeof comp>['layers'][number]) => void) => useEditor.getState().edit(p => { const l=p.compositions.find(c=>c.id===p.mainCompositionId)?.layers.find(l=>l.id===id);if(l)fn(l) })
  useEffect(() => { const key=(e: KeyboardEvent) => { if ((e.target as HTMLElement).closest('input,select,textarea')) return; if(e.code==='Space'){e.preventDefault();togglePlayback()} if(e.code==='Home'){e.preventDefault();transport(0)}if(e.code==='End'){e.preventDefault();const p=useEditor.getState().project;transport(p?.compositions.find(c=>c.id===p.mainCompositionId)?.durationMs||0,false)}if((e.ctrlKey||e.metaKey)&&e.code==='KeyZ'){e.preventDefault();if(e.shiftKey)useEditor.getState().redo();else useEditor.getState().undo()} };window.addEventListener('keydown',key);return()=>window.removeEventListener('keydown',key) },[])
  return <section className="timeline-panel panel-surface" style={{gridColumn:'1 / -1',gridRow:4,overflow:'auto'}}>
    <div className="timeline-heading"><strong>{comp?.name||'Main Comp'}</strong>{comp?.renderPasses.map(pass=><button key={pass.id} aria-pressed={pass.enabled} onClick={()=>useEditor.getState().edit(p=>{const x=p.compositions.flatMap(c=>c.renderPasses).find(x=>x.id===pass.id);if(x)x.enabled=!x.enabled})}>{pass.name}</button>)}<button onClick={()=>useEditor.getState().edit(p=>{const c=p.compositions.find(c=>c.id===p.mainCompositionId);c?.renderPasses.push({id:crypto.randomUUID(),name:'Pass',enabled:true,order:c.renderPasses.length})})}>+ Pass</button><TransportControls surface="timeline" duration={comp?.durationMs ?? 0}/><label>Zoom <input aria-label="Timeline zoom" type="range" min="1" max="10" step="0.1" defaultValue="1" onChange={e=>{realtime.zoom=Number(e.target.value)}}/></label><label>Pan<input aria-label="Timeline pan" type="range" min="0" max={comp?.durationMs||60000} defaultValue="0" onChange={e=>{realtime.pan=Number(e.target.value)}}/></label><button onClick={addLayer}>+ Thêm lớp</button></div>
    <div className="timeline-tracks" style={{display:'grid',gridTemplateColumns:'330px 1fr',minHeight:Math.max(100,28+(comp?.layers.length||0)*34)}}><div className="layer-list" style={{paddingTop:28}}>{comp?.layers.map(l=><div key={l.id} draggable={!l.locked} onDragStart={()=>{dragged.current=l.id}} onDragOver={e=>e.preventDefault()} onDrop={()=>useEditor.getState().edit(p=>{const c=p.compositions.find(c=>c.id===p.mainCompositionId);if(!c)return;const from=c.layers.findIndex(x=>x.id===dragged.current),to=c.layers.findIndex(x=>x.id===l.id);if(from<0||to<0||c.layers[from]?.locked)return;const [item]=c.layers.splice(from,1);if(item)c.layers.splice(to,0,item)})} style={{height:34,display:'flex',gap:4,alignItems:'center'}}>
      <button aria-label={`Visibility ${l.name}`} aria-pressed={l.visible} title={l.visible ? 'Ẩn lớp' : 'Hiện lớp'} onClick={()=>editLayer(l.id,x=>{x.visible=!x.visible})}>
        <Icon name={l.visible ? 'eye' : 'eyeOff'}/>
      </button>
      <button aria-label={`Lock ${l.name}`} aria-pressed={l.locked} title={l.locked ? 'Mở khóa lớp' : 'Khóa lớp'} onClick={()=>editLayer(l.id,x=>{x.locked=!x.locked})}>
        <Icon name={l.locked ? 'lock' : 'unlock'}/>
      </button>
      <span className="layer-name" title={l.name}>{l.name}</span>
      <select disabled={l.locked} value={l.blendMode} onChange={e=>editLayer(l.id,x=>{x.blendMode=e.target.value as BlendMode})}>{['normal','screen','add','multiply','overlay'].map(v=><option key={v}>{v}</option>)}</select>
      <button disabled={l.locked} title="Xóa lớp" aria-label={`Delete ${l.name}`} onClick={()=>useEditor.getState().edit(p=>{const c=p.compositions.find(c=>c.id===p.mainCompositionId);if(c)c.layers=c.layers.filter(x=>x.id!==l.id)})}>
        <Icon name="trash" size={15}/>
      </button>
    </div>)}</div>
    <canvas ref={canvas} style={{width:'100%',height:'100%',minWidth:0,touchAction:'none'}} onPointerDown={e=>{const el=e.currentTarget,r=el.getBoundingClientRect(),x=e.clientX-r.left,y=e.clientY-r.top,scale=el.clientWidth/(comp?.durationMs||60000)*realtime.zoom,l=comp?.layers[Math.floor((y-28)/34)];el.setPointerCapture(e.pointerId);if(l&&x>=(l.startMs-realtime.pan)*scale-6&&x<=(l.endMs-realtime.pan)*scale+6){if(l.locked){el.releasePointerCapture(e.pointerId);return;}drag.current={id:l.id,edge:Math.abs(x-(l.startMs-realtime.pan)*scale)<7?'start':Math.abs(x-(l.endMs-realtime.pan)*scale)<7?'end':'move',x,start:l.startMs,end:l.endMs,a:l.startMs,b:l.endMs}}else transport(x/scale+realtime.pan)}} onPointerMove={e=>{if(!e.currentTarget.hasPointerCapture(e.pointerId))return;const d=drag.current,scale=e.currentTarget.clientWidth/(comp?.durationMs||60000)*realtime.zoom,x=e.clientX-e.currentTarget.getBoundingClientRect().left;if(!d){transport(x/scale+realtime.pan);return}const delta=Math.round((x-d.x)/scale),duration=comp?.durationMs||60000;if(d.edge==='start')d.a=Math.max(0,Math.min(d.end-1,d.start+delta));else if(d.edge==='end')d.b=Math.min(duration,Math.max(d.start+1,d.end+delta));else{d.a=Math.max(0,Math.min(duration-(d.end-d.start),d.start+delta));d.b=d.a+d.end-d.start}if(performance.now()-lastPreview.current>33){lastPreview.current=performance.now();const p=useEditor.getState().project;if(p){const draft=structuredClone(p),layer=draft.compositions.flatMap(c=>c.layers).find(l=>l.id===d.id);if(layer){layer.startMs=d.a;layer.endMs=d.b;publish(draft)}}}}} onPointerUp={e=>{const d=drag.current;if(d)editLayer(d.id,l=>{l.startMs=d.a;l.endMs=d.b});drag.current=null;e.currentTarget.releasePointerCapture(e.pointerId)}} onPointerCancel={()=>{drag.current=null;const p=useEditor.getState().project;if(p)publish(p)}}/>
    </div>
  </section>
}
