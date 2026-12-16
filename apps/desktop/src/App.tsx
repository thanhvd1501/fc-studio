import { Inspector } from "./Inspector"
import { Icon, PanelHeading, InspectorSection, PropertyRow } from './EditorUI'
import { MasterPreset, WorkspacePanel, LiveMeters, StudioStatus } from './StudioControls'
import { AudioLibrary } from './AudioLibrary'
import { Timeline } from './Timeline'
import { addLayer, realtime, transport, useEditor } from './stores/editor'
import { isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef, useState, type PointerEvent } from 'react'
import { ExportQueue } from './ExportQueue'
import { DesignSceneImages } from './SceneImages'
import { commands } from './types/bindings'
import { useWorkspaceStore, type PreviewAspect } from './stores/workspace'
import { aspectFrame, toViewportRect } from './viewportGeometry'

const aspects: PreviewAspect[] = ['16:9', '9:16', '1:1', 'FIT']
function HistoryButtons() {
  const canUndo = useEditor(s => s.canUndo || s.past.length > 0)
  const canRedo = useEditor(s => s.canRedo || s.future.length > 0)
  return <><button disabled={!canUndo} onClick={() => useEditor.getState().undo()}>Undo</button><button disabled={!canRedo} onClick={() => useEditor.getState().redo()}>Redo</button></>
}
function App() {
  const [tab, setTab] = useState('Nhanh')
  const [inspector, setInspector] = useState(true)
  const eqEnabled = useEditor(s => s.project?.audioSettings.eqEnabled)
  const frameRate = useEditor(s => s.project?.exportConfig.fps)
  const resolution = useEditor(s => s.project?.exportConfig.resolution)
  const hasText = useEditor(s => Boolean(s.project?.quickMetadata.songTitle || s.project?.lyricDocument.lines.length))
  const hasSceneImages = useEditor(s => Boolean(s.project?.quickMetadata.backgroundMedia || s.project?.quickMetadata.centerImage))
  const composition = useEditor(s => s.project?.compositions.find(c => c.id === s.project?.mainCompositionId))
  const zoneRef = useRef<HTMLDivElement>(null)
  const viewportRef = useRef<HTMLDivElement>(null)
  const syncViewport = useRef<(() => void) | null>(null)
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
    let active = true
    const disposers: Array<() => void> = []
    const subscribe = (subscription: Promise<() => void>) => {
      void subscription.then((unlisten) => {
        if (active) disposers.push(unlisten)
        else unlisten()
      }).catch((error: unknown) => {
        if (active) useWorkspaceStore.getState().setRenderError(String(error))
      })
    }
    subscribe(listen('viewport-scale-changed', () => syncViewport.current?.()))
    subscribe(listen<string>('viewport-renderer-error', (event) => {
      useWorkspaceStore.getState().setRenderError(event.payload || null)
    }))
    return () => {
      active = false
      disposers.forEach((fn) => fn())
      useWorkspaceStore.getState().setNativeConnected(false)
    }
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
        store.setLastRect(`${Math.round(rect.width)} × ${Math.round(rect.height)} @ ${rect.dpiScale.toFixed(2)}×`)
        if (isTauri()) void commands.setViewportRect(rect).then((result) => {
          if (active && result.status === 'error') store.setRenderError(result.error.message)
        }).catch((error: unknown) => {
          if (active) store.setRenderError(String(error))
        })
      })
    }
    const observer = new ResizeObserver(sync)
    observer.observe(zone)
    window.addEventListener('resize', sync)
    window.addEventListener('scroll', sync, true)
    let query: MediaQueryList
    const watchDpi = () => {
      query = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`)
      query.addEventListener('change', watchDpi, { once: true })
      sync()
    }
    syncViewport.current = sync
    watchDpi()
    return () => {
      active = false
      syncViewport.current = null
      cancelAnimationFrame(frame)
      observer.disconnect()
      window.removeEventListener('resize', sync)
      window.removeEventListener('scroll', sync, true)
      query.removeEventListener('change', watchDpi)
    }
  }, [aspect, leftWidth, rightWidth, timelineHeight, inspector])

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

  return <main className={`studio-shell ${nativeConnected ? 'native-preview' : 'design-preview'}`} style={{ gridTemplateColumns: `${leftWidth}px 5px minmax(300px,1fr) 5px ${inspector ? rightWidth : 0}px`, gridTemplateRows: `56px minmax(230px,1fr) 5px ${timelineHeight}px 30px` }}>
    <header className="topbar panel-surface" style={{ gridColumn: '1 / -1' }}>
      <nav className="brand-group" aria-label="Chế độ editor"><span className="brand-mark" aria-label="FC Studio"><Icon name="wave"/></span>{['Nhanh','Âm thanh','Viz','Đầu đề','FX'].map(t=><button key={t} aria-pressed={tab===t} onClick={()=>setTab(t)}>{t}</button>)}<button aria-pressed={inspector} onClick={()=>setInspector(!inspector)}>Inspector</button><button aria-pressed={eqEnabled} onClick={()=>useEditor.getState().edit(p=>{p.audioSettings.eqEnabled=!p.audioSettings.eqEnabled})}>EQ</button></nav><MasterPreset/>
      <div className="top-actions"><HistoryButtons/><button className="icon-button" aria-label="Project options"><Icon name="dots"/></button><ExportQueue/></div>
    </header>
    <aside className="left-panel panel-surface" style={{ gridColumn: 1, gridRow: 2 }}>
      <div hidden={!['Nhanh', 'Âm thanh'].includes(tab)}><AudioLibrary/></div>{tab === 'Nhanh' ? <details className="quick-settings" open><summary>Ảnh nền · Thiết lập nhanh</summary><WorkspacePanel tab={tab}/></details> : tab !== 'Âm thanh' && <WorkspacePanel tab={tab}/>}
    </aside>
    <button className="resize-handle vertical" style={{ gridColumn: 2, gridRow: 2 }} aria-label="Resize project panel" onPointerDown={(e) => resizeStart('left', e)}/>
    <section className="center-stage" style={{ gridColumn: 3, gridRow: 2 }}>
      <div className="stage-toolbar"><div className="stage-title"><span className="stage-light"/><span>COMPOSITION</span><b>MAIN</b></div><div className="stage-actions"><button className="aspect-button" aria-label="Preview aspect ratio" onClick={() => useWorkspaceStore.getState().setMenuOpen(!menuOpen)}>{aspect}<Icon name="chevron" size={13}/></button>{menuOpen && <div className="aspect-menu floating-menu" role="menu">{aspects.map((value) => <button key={value} role="menuitem" className={value === aspect ? 'selected' : ''} onClick={() => { useWorkspaceStore.getState().setAspect(value); useWorkspaceStore.getState().setMenuOpen(false) }}><span>{value}</span><small>{value === 'FIT' ? 'Fit to window' : `Canvas ${value}`}</small></button>)}</div>}<select aria-label="Resolution" value={resolution||'fullHd1080p'} onChange={e=>useEditor.getState().edit(p=>{const sizes={hd720p:[1280,720],fullHd1080p:[1920,1080],qhd1440p:[2560,1440],uhd4K:[3840,2160]} as const;const key=e.target.value as keyof typeof sizes;p.exportConfig.resolution=key;const c=p.compositions.find(c=>c.id===p.mainCompositionId);if(c){c.width=sizes[key][0];c.height=sizes[key][1]}})}>{[['hd720p','720p'],['fullHd1080p','1080p'],['qhd1440p','1440p'],['uhd4K','4K']].map(([v,l])=><option key={v} value={v}>{l}</option>)}</select><button onClick={()=>{useWorkspaceStore.getState().setAspect('16:9');useWorkspaceStore.getState().setPanelSize('left',260);useWorkspaceStore.getState().setPanelSize('right',286);useWorkspaceStore.getState().setPanelSize('timeline',196)}}>Reset view</button><span className="toolbar-divider"/><button className="zoom-button"><Icon name="zoom" size={15}/>100%</button></div></div>
      <div className="viewport-zone" ref={zoneRef} aria-label="Native graphics preview viewport"><div className="viewport-frame" ref={viewportRef}>
        {!nativeConnected && <DesignSceneImages/>}
        <div className="viewport-guides" aria-hidden="true"><span className="guide-corner tl"/><span className="guide-corner tr"/><span className="guide-corner bl"/><span className="guide-corner br"/></div><div className="viewport-hud"><span><span className="hud-pulse"/> {nativeConnected ? 'DX12 PREVIEW' : 'DESIGN PREVIEW'}</span><span>{lastRect}</span></div>{/* Empty canvas illustration, independent of rendered media. */}{!hasText && !hasSceneImages && !composition?.layers.length && <div className="viewport-center-copy"><div className="canvas-art" aria-hidden="true"><Icon name="wave" size={54}/><div className="preview-emblem"><span/><Icon name="spark" size={26}/></div><Icon name="wave" size={54}/></div><span className="canvas-label">LIVE CANVAS</span><p>The stage is ready for your first composition.</p><small>Import media or add a visualizer to get started</small></div>}
      </div>
        {overlayOpen ? <div className="airspace-card"><div className="airspace-top"><span className="airspace-icon"><Icon name="grid" size={16}/></span><span className="airspace-tag">OVERLAY TEST</span><button className="airspace-close" aria-label="Close overlay test" onClick={() => useWorkspaceStore.getState().setOverlayOpen(false)}><Icon name="close" size={13}/></button></div><strong>WebView stays interactive</strong><p>This menu floats over the DX12 preview surface.</p><div className="airspace-bottom"><span><span className="interactive-led"/> Click-through check</span><button onClick={() => report('Overlay click received — WebView hit-testing is active.')}>Test click <span>↗</span></button></div></div> : <button className="reopen-overlay" onClick={() => useWorkspaceStore.getState().setOverlayOpen(true)}><Icon name="grid" size={14}/> Show overlay test</button>}
      </div>
      <div className="transport-bar"><LiveMeters/><div className="preview-transport"><button aria-label="Về đầu" onClick={()=>transport(0)}>⏮</button><button aria-label="Phát / Tạm dừng" onClick={()=>transport(realtime.position,!realtime.playing)}><Icon name="play"/><Icon name="pause"/></button><button aria-label="Về cuối" onClick={()=>transport(composition?.durationMs||0,false)}>⏭</button></div></div>
    </section>
    <button className="resize-handle vertical" style={{ gridColumn: 4, gridRow: 2 }} aria-label="Resize inspector panel" onPointerDown={(e) => resizeStart('right', e)}/>
    <aside className="right-panel panel-surface" style={{ gridColumn: 5, gridRow: 2, display: inspector ? undefined : 'none' }}><PanelHeading icon={<Icon name="sliders"/>} title="Inspector"/><div className="inspector-body"><Inspector/><details><summary>Canvas · Preview</summary><div className="selection-badge"><span className="selection-icon"><Icon name="grid" size={16}/></span><span><strong>Composition</strong><small>Main canvas</small></span><span className="selection-state">ACTIVE</span></div><InspectorSection title="Canvas"><PropertyRow label="Aspect ratio"><span className="property-value">{aspect}</span></PropertyRow><PropertyRow label="Resolution"><span className="property-value">{composition ? [composition.width, composition.height].join(' × ') : '—'}</span></PropertyRow><PropertyRow label="Frame rate"><span className="property-value">{frameRate ?? '—'} <i>fps</i></span></PropertyRow></InspectorSection><InspectorSection title="Preview"><PropertyRow label="Graphics"><span className="status-value"><span/> {nativeConnected ? 'DirectX 12' : 'Design preview'}</span></PropertyRow><PropertyRow label="Display scale"><span className="property-value">{Math.round(dpiScale * 100)}<i>%</i></span></PropertyRow><PropertyRow label="Viewport"><span className="property-value">{lastRect}</span></PropertyRow></InspectorSection><button className="add-layer-button" onClick={addLayer}><Icon name="plus" size={15}/> Thêm đối tượng</button></details></div></aside>
    <button className="resize-handle horizontal" style={{ gridColumn: '1 / -1', gridRow: 3 }} aria-label="Resize timeline" onPointerDown={(e) => resizeStart('timeline', e)}/>
    <Timeline/>
    <footer className="statusbar panel-surface" style={{ gridColumn: '1 / -1', gridRow: 5 }}><div><span className={nativeConnected ? 'status-led online' : 'status-led'}/><span>{nativeConnected ? 'NATIVE RENDERER CONNECTED' : 'DESIGN PREVIEW'}</span><span className="status-separator">·</span><StudioStatus/></div><div><span>{renderError ?? 'READY'}</span><span className="status-separator">·</span><span>{Math.round(dpiScale * 100)}% DPI</span><span className="status-separator">·</span><span>COLOR: sRGB</span></div></footer>
  </main>
}

export default App
