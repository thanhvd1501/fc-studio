import { isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef, type PointerEvent, type ReactNode } from 'react'
import { commands } from './types/bindings'
import { useWorkspaceStore, type PreviewAspect } from './stores/workspace'
import { aspectFrame, toViewportRect } from './viewportGeometry'

const aspects: PreviewAspect[] = ['16:9', '9:16', '1:1', 'FIT']
type IconName = 'layers' | 'sliders' | 'film' | 'wave' | 'grid' | 'play' | 'chevron' | 'spark' | 'folder' | 'dots' | 'plus' | 'zoom' | 'close'

function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  const common = { width: size, height: size, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', strokeWidth: 1.65, strokeLinecap: 'round' as const, strokeLinejoin: 'round' as const, 'aria-hidden': true as const }
  const paths: Record<IconName, ReactNode> = {
    layers: <><path d="m12 3 9 5-9 5-9-5 9-5Z"/><path d="m3 12 9 5 9-5M3 16l9 5 9-5"/></>,
    sliders: <><path d="M4 21v-7m0-4V3m8 18v-9m0-4V3m8 18v-5m0-4V3M2 14h4m4-6h4m4 6h4"/></>,
    film: <><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 4v16M17 4v16M3 9h4m-4 6h4m10-6h4m-4 6h4"/></>,
    wave: <path d="M3 12h2l2-7 4 14 4-12 2 9 2-4h2"/>,
    grid: <><rect x="3" y="3" width="8" height="8" rx="1.5"/><rect x="13" y="3" width="8" height="8" rx="1.5"/><rect x="3" y="13" width="8" height="8" rx="1.5"/><rect x="13" y="13" width="8" height="8" rx="1.5"/></>,
    play: <path d="m8 5 11 7-11 7V5Z" fill="currentColor" stroke="none"/>,
    chevron: <path d="m7 10 5 5 5-5"/>,
    spark: <><path d="m12 3 1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8L12 3Z"/><path d="m19 15 .8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8L19 15Z"/></>,
    folder: <><path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v10H3V7Z"/><path d="M3 10h18"/></>,
    dots: <><circle cx="5" cy="12" r="1" fill="currentColor"/><circle cx="12" cy="12" r="1" fill="currentColor"/><circle cx="19" cy="12" r="1" fill="currentColor"/></>,
    plus: <><path d="M12 5v14M5 12h14"/></>,
    zoom: <><circle cx="10.8" cy="10.8" r="6.8"/><path d="m16 16 5 5M8 10.8h5.6"/></>,
    close: <><path d="m6 6 12 12M18 6 6 18"/></>,
  }
  return <svg {...common}>{paths[name]}</svg>
}

function PanelHeading({ icon, title }: { icon: ReactNode; title: string }) {
  return <div className="panel-heading"><span className="panel-heading-icon">{icon}</span><strong>{title}</strong><span className="panel-heading-spacer"/><button className="small-icon" aria-label={`${title} options`}><Icon name="dots" size={16}/></button></div>
}
function InspectorSection({ title, children }: { title: string; children: ReactNode }) { return <section className="inspector-section"><div className="section-title">{title}<span/></div>{children}</section> }
function PropertyRow({ label, children }: { label: string; children: ReactNode }) { return <div className="property-row"><span>{label}</span>{children}</div> }

function App() {
  const zoneRef = useRef<HTMLDivElement>(null)
  const viewportRef = useRef<HTMLDivElement>(null)
  const aspect = useWorkspaceStore((s) => s.aspect)
  const leftWidth = useWorkspaceStore((s) => s.leftWidth)
  const rightWidth = useWorkspaceStore((s) => s.rightWidth)
  const timelineHeight = useWorkspaceStore((s) => s.timelineHeight)
  const overlayOpen = useWorkspaceStore((s) => s.overlayOpen)
  const menuOpen = useWorkspaceStore((s) => s.menuOpen)
  const nativeConnected = useWorkspaceStore((s) => s.nativeConnected)
  const dpiScale = useWorkspaceStore((s) => s.dpiScale)
  const renderError = useWorkspaceStore((s) => s.renderError)
  const lastRect = useWorkspaceStore((s) => s.lastRect)

  useEffect(() => {
    if (!isTauri()) return
    useWorkspaceStore.getState().setNativeConnected(true)
    let dispose: (() => void)[] = []
    void Promise.all([
      listen<number>('viewport-scale-changed', (event) => { const scale = Number(event.payload); if (Number.isFinite(scale) && scale > 0) useWorkspaceStore.getState().setDpiScale(scale) }),
      listen<string>('viewport-renderer-error', (event) => useWorkspaceStore.getState().setRenderError(event.payload)),
    ]).then((fns) => { dispose = fns })
    return () => { dispose.forEach((fn) => fn()); useWorkspaceStore.getState().setNativeConnected(false) }
  }, [])

  useEffect(() => {
    const zone = zoneRef.current
    if (!zone) return
    let frame = 0
    let active = true
    const sync = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        if (!active || !zone.isConnected) return
        const container = zone.getBoundingClientRect()
        const layout = aspectFrame(aspect, container)
        const viewport = viewportRef.current
        if (!viewport) return
        // Apply the aspect-constrained size before measuring, so the published
        // rectangle and the native scissor always agree with the DOM frame.
        viewport.style.width = `${layout.width}px`
        viewport.style.height = `${layout.height}px`
        const bounds = viewport.getBoundingClientRect()
        const rect = toViewportRect(bounds, window.devicePixelRatio || 1)
        const store = useWorkspaceStore.getState()
        store.setDpiScale(rect.dpiScale)
        store.setLastRect(`${rect.width} × ${rect.height} @ ${rect.dpiScale.toFixed(2)}×`)
        if (isTauri()) void commands.setViewportRect(rect).then((result) => {
          if (typeof result === 'object' && result !== null && 'status' in result && result.status === 'error' && 'error' in result) store.setRenderError(String(result.error))
          else store.setRenderError(null)
        }).catch((error: unknown) => store.setRenderError(error instanceof Error ? error.message : String(error)))
      })
    }
    const observer = new ResizeObserver(sync)
    observer.observe(zone)
    window.addEventListener('resize', sync)
    window.addEventListener('scroll', sync, true)
    const query = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`)
    query.addEventListener('change', sync)
    sync()
    return () => { active = false; cancelAnimationFrame(frame); observer.disconnect(); window.removeEventListener('resize', sync); window.removeEventListener('scroll', sync, true); query.removeEventListener('change', sync) }
  }, [aspect, leftWidth, rightWidth, timelineHeight])

  const resizeStart = (side: 'left' | 'right' | 'timeline', event: PointerEvent<HTMLButtonElement>) => {
    event.preventDefault()
    const start = { x: event.clientX, y: event.clientY, leftWidth, rightWidth, timelineHeight }
    const move = (e: globalThis.PointerEvent) => {
      const store = useWorkspaceStore.getState()
      if (side === 'left') store.setPanelSize('left', start.leftWidth + e.clientX - start.x)
      if (side === 'right') store.setPanelSize('right', start.rightWidth - e.clientX + start.x)
      if (side === 'timeline') store.setPanelSize('timeline', start.timelineHeight - e.clientY + start.y)
    }
    const done = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', done) }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', done, { once: true })
  }
  const report = (message: string) => useWorkspaceStore.getState().setRenderError(message)

  return <main className="studio-shell" style={{ gridTemplateColumns: `${leftWidth}px 5px minmax(300px,1fr) 5px ${rightWidth}px`, gridTemplateRows: `56px minmax(230px,1fr) 5px ${timelineHeight}px 30px` }}>
    <header className="topbar panel-surface" style={{ gridColumn: '1 / -1' }}>
      <div className="brand-group"><div className="brand-mark"><Icon name="spark" size={18}/></div><div className="brand-text"><strong>FRAMECRAFT</strong><span>STUDIO <i>PREVIEW</i></span></div><div className="header-divider"/><button className="project-button"><span className="project-dot"/>Untitled session<Icon name="chevron" size={13}/></button></div>
      <div className="top-actions"><span className="autosave"><span/> All changes saved</span><button className="icon-button" aria-label="Project options"><Icon name="dots"/></button><button className="export-button" onClick={() => report('Export setup is part of a later workspace phase.')}>Export <span>↗</span></button></div>
    </header>
    <aside className="left-panel panel-surface" style={{ gridColumn: 1, gridRow: 2 }}>
      <PanelHeading icon={<Icon name="layers"/>} title="Project"/><div className="panel-tabs"><button className="active">Media</button><button>Layers</button><button>Effects</button></div>
      <button className="media-import" onClick={() => report('Import controls will be connected when media decoding is available.')}><span className="import-icon"><Icon name="folder" size={18}/></span><span><strong>Bring in your first media</strong><small>Audio, video, images and more</small></span><Icon name="plus" size={15}/></button>
      <div className="empty-library"><div className="library-orbit"><span/><span/><Icon name="film" size={18}/></div><strong>Your library starts here</strong><p>Drop files into the workspace or browse your computer.</p><button onClick={() => report('File import will be enabled with the media decoder.')}>Browse files</button></div><div className="panel-footer"><span><span className="quiet-led"/> LOCAL PROJECT</span><span>0 ITEMS</span></div>
    </aside>
    <button className="resize-handle vertical" style={{ gridColumn: 2, gridRow: 2 }} aria-label="Resize project panel" onPointerDown={(e) => resizeStart('left', e)}/>
    <section className="center-stage" style={{ gridColumn: 3, gridRow: 2 }}>
      <div className="stage-toolbar"><div className="stage-title"><span className="stage-light"/><span>COMPOSITION</span><b>MAIN</b></div><div className="stage-actions"><button className="aspect-button" aria-label="Preview aspect ratio" onClick={() => useWorkspaceStore.getState().setMenuOpen(!menuOpen)}>{aspect}<Icon name="chevron" size={13}/></button>{menuOpen && <div className="aspect-menu floating-menu" role="menu">{aspects.map((value) => <button key={value} role="menuitem" className={value === aspect ? 'selected' : ''} onClick={() => { useWorkspaceStore.getState().setAspect(value); useWorkspaceStore.getState().setMenuOpen(false) }}><span>{value}</span><small>{value === 'FIT' ? 'Fit to window' : `Canvas ${value}`}</small></button>)}</div>}<span className="toolbar-divider"/><button className="zoom-button"><Icon name="zoom" size={15}/>100%</button></div></div>
      <div className="viewport-zone" ref={zoneRef} aria-label="Native graphics preview viewport"><div className="viewport-frame" ref={viewportRef}>
        <div className="viewport-guides" aria-hidden="true"><span className="guide-corner tl"/><span className="guide-corner tr"/><span className="guide-corner bl"/><span className="guide-corner br"/></div><div className="viewport-hud"><span><span className="hud-pulse"/> DX12 PREVIEW</span><span>{lastRect}</span></div><div className="viewport-center-copy"><div className="preview-emblem"><span/><Icon name="spark" size={21}/></div><span className="canvas-label">LIVE CANVAS</span><p>The stage is ready for your first composition.</p><small>Import media or add a visualizer to get started</small></div>
      </div>
        {overlayOpen ? <div className="airspace-card"><div className="airspace-top"><span className="airspace-icon"><Icon name="grid" size={16}/></span><span className="airspace-tag">OVERLAY TEST</span><button className="airspace-close" aria-label="Close overlay test" onClick={() => useWorkspaceStore.getState().setOverlayOpen(false)}><Icon name="close" size={13}/></button></div><strong>WebView stays interactive</strong><p>This menu floats over the DX12 preview surface.</p><div className="airspace-bottom"><span><span className="interactive-led"/> Click-through check</span><button onClick={() => report('Overlay click received — WebView hit-testing is active.')}>Test click <span>↗</span></button></div></div> : <button className="reopen-overlay" onClick={() => useWorkspaceStore.getState().setOverlayOpen(true)}><Icon name="grid" size={14}/> Show overlay test</button>}
      </div>
      <div className="transport-bar"><button className="transport-button"><Icon name="dots" size={18}/></button><div className="transport-spacer"/><span className="timecode">00:00:00<span>.000</span></span><button className="play-button"><Icon name="play" size={13}/></button><span className="timecode muted-time">00:00:00<span>.000</span></span><div className="transport-spacer"/><button className="transport-button"><Icon name="grid" size={15}/></button></div>
    </section>
    <button className="resize-handle vertical" style={{ gridColumn: 4, gridRow: 2 }} aria-label="Resize inspector panel" onPointerDown={(e) => resizeStart('right', e)}/>
    <aside className="right-panel panel-surface" style={{ gridColumn: 5, gridRow: 2 }}><PanelHeading icon={<Icon name="sliders"/>} title="Inspector"/><div className="inspector-body"><div className="selection-badge"><span className="selection-icon"><Icon name="grid" size={16}/></span><span><strong>Composition</strong><small>Main canvas</small></span><span className="selection-state">ACTIVE</span></div><InspectorSection title="Canvas"><PropertyRow label="Aspect ratio"><span className="property-value">{aspect}</span></PropertyRow><PropertyRow label="Resolution"><span className="property-value">1920 <i>×</i> 1080</span></PropertyRow><PropertyRow label="Frame rate"><span className="property-value">60 <i>fps</i></span></PropertyRow></InspectorSection><InspectorSection title="Preview"><PropertyRow label="Graphics"><span className="status-value"><span/> DirectX 12</span></PropertyRow><PropertyRow label="Display scale"><span className="property-value">{Math.round(dpiScale * 100)}<i>%</i></span></PropertyRow><PropertyRow label="Viewport"><span className="property-value">{lastRect}</span></PropertyRow></InspectorSection><button className="add-layer-button" onClick={() => report('Layer creation will be connected in the editing workspace phase.')}><Icon name="plus" size={15}/> Add layer</button></div><div className="panel-footer"><span>NO SELECTION</span><span>—</span></div></aside>
    <button className="resize-handle horizontal" style={{ gridColumn: '1 / -1', gridRow: 3 }} aria-label="Resize timeline" onPointerDown={(e) => resizeStart('timeline', e)}/>
    <section className="timeline-panel panel-surface" style={{ gridColumn: '1 / -1', gridRow: 4 }}><div className="timeline-heading"><div className="timeline-title"><Icon name="wave" size={16}/><span>TIMELINE</span><b>00:00:00.000</b></div><div className="timeline-controls"><button className="timeline-zoom"><span>−</span><i><em/></i><span>+</span></button><button className="icon-button"><Icon name="dots"/></button></div></div><div className="timeline-content"><div className="track-labels"><div className="track-label"><span className="track-color visual"/><span>Visuals</span><Icon name="dots" size={14}/></div><div className="track-label"><span className="track-color audio"/><span>Audio</span><Icon name="dots" size={14}/></div></div><div className="track-area"><div className="ruler"><span>00:00</span><span>00:10</span><span>00:20</span><span>00:30</span><span>00:40</span><span>00:50</span><span>01:00</span><span>01:10</span></div><div className="empty-track"><span className="add-track"><Icon name="plus" size={13}/> Drop a visual layer here</span></div><div className="empty-track second"><span className="add-track"><Icon name="plus" size={13}/> Drop an audio track here</span></div></div></div></section>
    <footer className="statusbar panel-surface" style={{ gridColumn: '1 / -1', gridRow: 5 }}><div><span className={nativeConnected ? 'status-led online' : 'status-led'}/><span>{nativeConnected ? 'NATIVE RENDERER CONNECTED' : 'DESIGN PREVIEW'}</span><span className="status-separator">·</span><span>DX12 / WEBVIEW2</span></div><div><span>{renderError ?? 'READY'}</span><span className="status-separator">·</span><span>{Math.round(dpiScale * 100)}% DPI</span><span className="status-separator">·</span><span>COLOR: sRGB</span></div></footer>
  </main>
}

export default App
