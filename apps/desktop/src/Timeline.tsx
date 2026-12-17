import { useEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent } from 'react'
import { addLayer, connectEditor, realtime, transport, togglePlayback, useEditor, publish, waveform } from './stores/editor'
import { useLayerSelection, useWorkspaceStore } from './stores/workspace'
import { Icon } from './EditorUI'
import { useLoopShelf } from './loopLibrary'
import { TransportControls } from './TransportControls'
import { ROW, RULER, tracksFor, timecode, type Track } from './timelineTracks'
import { drawClock, drawTracks, maxPan, panMs, type ClipDrag } from './timelineCanvas'
import type { Atmosphere, Particles, BlendMode, Composition_Serialize as Composition, Project_Serialize as Project, Layer_Serialize as Layer } from './types/bindings'
import './timeline.css'

const blends: Record<BlendMode, string> = {
  normal: 'Bình thường', screen: 'Làm sáng', add: 'Cộng', multiply: 'Nhân', overlay: 'Phủ',
}
const main = (p: Project) => p.compositions.find(c => c.id === p.mainCompositionId)
const edit = (fn: (p: Project) => void) => useEditor.getState().edit(fn)
function changeComp(fn: (c: Composition) => void) {
  edit(p => { const c = main(p); if (c) fn(c) })
}
function editLayer(id: string, fn: (layer: Layer) => void) {
  changeComp(c => { const layer = c.layers.find(l => l.id === id); if (layer) fn(layer) })
}

function shortcuts(e: KeyboardEvent) {
  if (e.defaultPrevented || (e.target as HTMLElement).closest('input,select,textarea,[contenteditable=true]')) return
  if (e.code === 'Space') { e.preventDefault(); togglePlayback() }
  if (e.code === 'Home') { e.preventDefault(); transport(0) }
  if (e.code === 'End') {
    e.preventDefault()
    const p = useEditor.getState().project
    if (p) transport(main(p)?.durationMs ?? 0, false)
  }
  if ((e.ctrlKey || e.metaKey) && e.code === 'KeyZ') {
    e.preventDefault()
    if (e.shiftKey) useEditor.getState().redo()
    else useEditor.getState().undo()
  }
}

function reorder(from: number, to: number) {
  if (from < 0 || from === to) return
  changeComp(({ layers }) => {
    if (!layers[from] || layers[from].locked || !layers[to]) return
    const [item] = layers.splice(from, 1)
    if (item) layers.splice(to, 0, item)
  })
}

function LayerActions({ layer, index, count }: { layer: Layer; index: number; count: number }) {
  const { locked, id, name } = layer
  function duplicate() {
    const copy = { ...structuredClone(layer), id: crypto.randomUUID(), name: name + ' · bản sao' }
    changeComp(c => c.layers.splice(index + 1, 0, copy))
    useLayerSelection.setState({ id: copy.id })
  }
  return <>
    <select disabled={locked} value={layer.blendMode} aria-label={'Hòa trộn lớp ' + name}
      onChange={e => editLayer(id, l => { l.blendMode = e.target.value as BlendMode })}>
      {Object.entries(blends).map(([v, label]) => <option key={v} value={v}>{label}</option>)}
    </select>
    <div className="mc-actions">
      <button disabled={locked || !index} title="Đưa lên" aria-label={'Đưa lên ' + name}
        onClick={() => reorder(index, index - 1)}><Icon name="chevron" size={14}/></button>
      <button disabled={locked || index === count - 1} title="Đưa xuống" aria-label={'Đưa xuống ' + name}
        onClick={() => reorder(index, index + 1)}><Icon name="chevron" size={14}/></button>
      <button disabled={locked} title="Nhân bản lớp" aria-label={'Nhân bản ' + name}
        onClick={duplicate}><Icon name="copy" size={14}/></button>
      <button aria-label={'Lock ' + name} aria-pressed={locked} title={locked ? 'Mở khóa lớp' : 'Khóa lớp'}
        onClick={() => editLayer(id, l => { l.locked = !l.locked })}><Icon name={locked ? 'lock' : 'unlock'} size={14}/></button>
      <button disabled={locked} title="Xóa lớp" aria-label={'Delete ' + name}
        onClick={() => changeComp(c => { c.layers = c.layers.filter(x => x.id !== id) })}><Icon name="trash" size={14}/></button>
    </div>
  </>
}

function Eye({ row, project }: { row: Track; project: Project }) {
  const fx = project.sceneFx
  // FX are stored as nullable options rather than independent layers. Keep
  // the previous value for a reversible eye toggle during this session.
  const previous = useRef<{ opacity: number; particles: Particles; atmosphere: Atmosphere }>({
    opacity: 1, particles: 'stardust', atmosphere: 'horizon',
  })
  const { layer, key, visible, name } = row
  if (!layer && key !== 'loopBackground' && key !== 'loopOverlay' && !(key === 'title' && project.quickMetadata.titleCard) &&
      !(fx && ['visualizer', 'lights', 'particles', 'atmosphere'].includes(key))) {
    return <span className="mc-fixed" title="Thành phần của dự án"><Icon name="layers" size={14}/></span>
  }
  function toggle() {
    if (layer) return editLayer(layer.id, l => { l.visible = !l.visible })
    edit(p => {
      if (key === 'loopBackground' || key === 'loopOverlay') {
        const clip = p.quickMetadata[key]
        if (clip) clip.enabled = !visible
        return
      }
      if (key === 'title' && p.quickMetadata.titleCard) p.quickMetadata.titleCard.enabled = !visible
      const s = p.sceneFx
      if (!s) return
      const saved = previous.current
      if (key === 'lights') s.stageLights = !visible
      if (key === 'visualizer') {
        if (s.opacity) saved.opacity = s.opacity
        s.opacity = visible ? 0 : saved.opacity
      }
      if (key === 'particles') {
        if (s.particles) saved.particles = s.particles
        s.particles = visible ? null : saved.particles
      }
      if (key === 'atmosphere') {
        if (s.atmosphere) saved.atmosphere = s.atmosphere
        s.atmosphere = visible ? null : saved.atmosphere
      }
    })
  }
  return <button aria-label={'Visibility ' + name} aria-pressed={visible} title={visible ? 'Ẩn lớp' : 'Hiện lớp'}
    onClick={toggle}><Icon name={visible ? 'eye' : 'eyeOff'} size={16}/></button>
}

export function Timeline({ openTab, showInspector }: { openTab: (tab: string) => void; showInspector: () => void }) {
  const project = useEditor(s => s.project)
  const comp = project && main(project)
  const duration = comp?.durationMs || 60000
  const tracks = useMemo(() => project && comp ? tracksFor(project, comp) : [], [project, comp])
  const id = useLayerSelection(s => s.id)
  const [scene, setScene] = useState('')
  const selected = scene && tracks.some(t => t.key === scene) ? scene : 'layer:' + id
  const [zoom, setZoom] = useState(realtime.zoom)
  const [pan, setPan] = useState(realtime.pan)
  const height = useWorkspaceStore(s => s.timelineHeight)
  const scroll = useRef<HTMLDivElement>(null)
  const clock = useRef<HTMLCanvasElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const drag = useRef<ClipDrag | null>(null)
  const dragged = useRef('')
  const lastPreview = useRef(0)
  useEffect(() => {
    void connectEditor()
    window.addEventListener('keydown', shortcuts)
    return () => window.removeEventListener('keydown', shortcuts)
  }, [])
  useEffect(() => {
    const el = canvas.current, timer = clock.current, viewport = scroll.current
    if (!el || !timer || !viewport) return
    let frame = 0, last = ''
    const draw = () => {
      const signature = [el.clientWidth, el.clientHeight, devicePixelRatio, viewport.scrollTop,
        realtime.zoom, realtime.pan, realtime.position, realtime.left, realtime.right,
        drag.current?.a, drag.current?.b, waveform.duration, waveform.peaks.length].join(':')
      if (signature !== last) {
        drawClock(timer, duration)
        drawTracks(el, tracks, duration, viewport.scrollTop, drag.current, selected)
        last = signature
      }
      frame = requestAnimationFrame(draw)
    }
    draw()
    return () => cancelAnimationFrame(frame)
  }, [duration, tracks, selected])
  useEffect(() => {
    const reset = () => setScene('')
    return useLayerSelection.subscribe(reset)
  }, [])

  function inspect(layerId: string) {
    useLayerSelection.setState({ id: layerId, tab: 1 })
    showInspector()
  }
  function choose(row: Track) {
    if (row.layer) inspect(row.layer.id)
    else if (row.key === 'loopBackground' || row.key === 'loopOverlay') {
      useLoopShelf.setState({ slot: row.key })
      useLayerSelection.setState({ tab: 2 })
      showInspector()
      setScene(row.key)
      requestAnimationFrame(() => document.querySelector('.inspector-body')?.scrollTo({ top: 0 }))
    } else if (row.tab) { setScene(row.key); openTab(row.tab) }
  }
  function add() {
    addLayer()
    const p = useEditor.getState().project
    const l = p && main(p)?.layers.at(-1)
    if (l) {
      inspect(l.id)
      requestAnimationFrame(() => scroll.current?.querySelector('.mc-row.is-selected')?.scrollIntoView({ block: 'nearest' }))
    }
  }
  function locate(e: PointerEvent<HTMLCanvasElement>) {
    const el = e.currentTarget, box = el.getBoundingClientRect()
    const x = e.clientX - box.left, y = e.clientY - box.top
    const scale = el.clientWidth / duration * realtime.zoom
    const index = Math.floor((y + (scroll.current?.scrollTop ?? 0) - RULER) / ROW)
    return { x, scale, time: Math.min(duration, panMs(duration) + x / scale), row: y >= RULER ? tracks[index] : undefined }
  }
  function down(e: PointerEvent<HTMLCanvasElement>) {
    if (!e.isPrimary || e.button !== 0) return
    const { x, time, scale, row } = locate(e)
    const l = row?.layer
    if (l && time >= l.startMs - 6 / scale && time <= l.endMs + 6 / scale) {
      useLayerSelection.setState({ id: l.id })
      if (l.locked) return
      const start = Math.abs(time - l.startMs) * scale, end = Math.abs(time - l.endMs) * scale
      drag.current = { id: l.id, edge: start < 7 && start <= end ? 'start' : end < 7 ? 'end' : 'move',
        x, start: l.startMs, end: l.endMs, a: l.startMs, b: l.endMs }
    } else {
      if (row) setScene(row.key)
      transport(time)
    }
    e.currentTarget.setPointerCapture(e.pointerId)
  }
  function move(e: PointerEvent<HTMLCanvasElement>) {
    const { x, time, scale, row } = locate(e)
    if (!e.currentTarget.hasPointerCapture(e.pointerId)) {
      const l = row?.layer
      const over = l && time >= l.startMs - 6 / scale && time <= l.endMs + 6 / scale
      const edge = l && Math.min(Math.abs(time - l.startMs), Math.abs(time - l.endMs)) * scale < 7
      e.currentTarget.style.cursor = !over ? 'crosshair' : l.locked ? 'not-allowed' : edge ? 'ew-resize' : 'grab'
      return
    }
    const d = drag.current
    if (!d) return transport(time)
    const delta = Math.round((x - d.x) / scale)
    if (d.edge === 'start') d.a = Math.max(0, Math.min(d.end - 1, d.start + delta))
    else if (d.edge === 'end') d.b = Math.min(duration, Math.max(d.start + 1, d.end + delta))
    else {
      d.a = Math.max(0, Math.min(duration - (d.end - d.start), d.start + delta))
      d.b = d.a + d.end - d.start
    }
    if (project && performance.now() - lastPreview.current > 33) {
      lastPreview.current = performance.now()
      const draft = structuredClone(project), layer = main(draft)?.layers.find(l => l.id === d.id)
      if (layer && !layer.locked) { layer.startMs = d.a; layer.endMs = d.b; publish(draft) }
    }
  }
  function finish(e: PointerEvent<HTMLCanvasElement>) {
    if (!e.isPrimary) return
    const d = drag.current
    drag.current = null
    if (!d) return
    if (e.type === 'pointerup' && (d.a !== d.start || d.b !== d.end)) {
      editLayer(d.id, l => { if (!l.locked) { l.startMs = d.a; l.endMs = d.b } })
    } else if (project) publish(project)
  }
  const panLimit = maxPan(duration, zoom)
  const expanded = height >= Math.min(340, Math.max(640, window.innerHeight) - 321)
  return <section className="timeline-panel panel-surface mc" aria-label="Main Comp"
    style={{ '--mc-row': ROW + 'px', '--mc-ruler': RULER + 'px' } as CSSProperties}>
    <div className="timeline-heading">
      <strong title={comp?.name}><Icon name="layers" size={17}/><span>{comp?.name || 'Main Comp'}</span><b>{tracks.length}</b></strong>
      <div className="mc-passes">
        {comp?.renderPasses.map(pass => <button key={pass.id} aria-pressed={pass.enabled} onClick={() => changeComp(c => {
          const x = c.renderPasses.find(x => x.id === pass.id)
          if (x) x.enabled = !x.enabled
        })}>{pass.name}</button>)}
        <button onClick={() => changeComp(c => c.renderPasses.push({
          id: crypto.randomUUID(), name: 'Pass', enabled: true, order: c.renderPasses.length,
        }))}>+ Pass</button>
      </div>
      <canvas className="mc-clock" ref={clock} width={184} height={26} aria-label={'Vị trí / thời lượng ' + timecode(duration, true)}/>
      <TransportControls surface="timeline" duration={comp?.durationMs ?? 0}/>
      <label>Zoom <input aria-label="Timeline zoom" type="range" min="1" max="10" step="0.1" value={zoom}
        onChange={e => {
          setZoom(realtime.zoom = e.currentTarget.valueAsNumber)
          setPan(realtime.pan = panMs(duration))
        }}/><output>{zoom.toFixed(1)}×</output></label>
      <label>Pan<input aria-label="Timeline pan" type="range" min="0" max={panLimit} disabled={!panLimit}
        value={Math.min(pan, panLimit)} onChange={e => setPan(realtime.pan = e.currentTarget.valueAsNumber)}/></label>
      <button className="mc-add" disabled={!comp} onClick={add}>+ Thêm lớp</button>
      <button className="mc-expand" title={expanded ? 'Thu gọn Main Comp' : 'Mở rộng Main Comp'}
        onClick={() => useWorkspaceStore.getState().setPanelSize('timeline', expanded ? 266 : 340)}><Icon name="expand"/></button>
    </div>
    <div className="mc-viewport"><div className="timeline-tracks" ref={scroll}>
      <div className="layer-list">
        <header className="mc-header"><span/><span title="Hiển thị"><Icon name="eye" size={14}/></span>
          <span>#</span><span>Lớp / nguồn</span><span>Chế độ</span><span>Thao tác</span></header>
        {project && tracks.map((row, index) => {
          const layer = row.layer, name = row.name
          const hint = name + ' · ' + row.info + ' · ' + (row.tab ?? 'Inspector')
          return <div className={'mc-row' + (selected === row.key ? ' is-selected' : '')} data-track={row.key}
            data-visible={row.visible} key={row.key + ':' + project.id + ':' + project.sceneFx?.preset}
            style={{ '--mc-color': row.color } as CSSProperties} draggable={!!layer && !layer.locked}
            onDragStart={e => { if (layer) { dragged.current = layer.id; e.dataTransfer.effectAllowed = 'move' } }}
            onDragEnd={() => { dragged.current = '' }}
            onDragOver={e => { if (layer && dragged.current) e.preventDefault() }}
            onDrop={e => {
              if (!comp || !layer || !dragged.current) return
              e.preventDefault()
              reorder(comp.layers.findIndex(l => l.id === dragged.current), index)
              dragged.current = ''
            }}>
            <span className={layer && !layer.locked ? 'mc-grip' : ''}/>
            <Eye row={row} project={project}/>
            <span className="mc-index"><i/>{index + 1}</span>
            <button className="mc-name" title={hint} aria-label={'Chỉnh ' + name} onClick={() => choose(row)}>
              {row.thumbnail ? <img src={row.thumbnail} alt="" draggable={false}/> : <Icon name={row.icon} size={15}/>}
              <span className="layer-name">{name}</span>
            </button>
            {layer ? <LayerActions layer={layer} index={index} count={comp?.layers.length ?? 0}/> : <>
              <span className="mc-info" title={row.info}>{row.info}</span>
              <button className="mc-link" onClick={() => choose(row)} aria-label={'Mở ' + row.tab + ' · ' + name}>
                {row.tab}<Icon name="arrowUpRight" size={12}/></button>
            </>}
          </div>
        })}
      </div>
      <canvas ref={canvas} aria-label="Thước thời gian và các đoạn của Main Comp"
        onPointerDown={down} onPointerMove={move} onPointerUp={finish} onPointerCancel={finish} onLostPointerCapture={finish}/>
    </div></div>
  </section>
}
