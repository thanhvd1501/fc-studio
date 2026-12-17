import { Inspector } from "./Inspector"
import studioIcon from '../src-tauri/icons/icon.png'
import { Icon, PanelHeading, InspectorSection, PropertyRow } from './EditorUI'
import { MasterPreset, WorkspacePanel, LiveMeters, StudioStatus } from './StudioControls'
import { AudioLibrary } from './AudioLibrary'
import { Timeline } from './Timeline'
import { addLayer, useEditor } from './stores/editor'
import { TransportControls } from './TransportControls'
import { Channel, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useRef, useState, type PointerEvent } from 'react'
import { ExportQueue } from './ExportQueue'
import { EqStudio } from './EqStudio'
import { TitleOverlay } from './TitleCards'
import { hasCardText } from './titleTemplates'
import { DesignSceneImages } from './SceneImages'
import { commands, type PreviewState } from './types/bindings'
import { useWorkspaceStore, type PreviewAspect } from './stores/workspace'
import { aspectFrame, toViewportRect } from './viewportGeometry'

const aspects: PreviewAspect[] = ['16:9', '9:16', '1:1', 'FIT']
function PreviewAspectMenu({ aspect }: { aspect: PreviewAspect }) {
  const menuOpen = useWorkspaceStore(s => s.menuOpen)
  const setMenuOpen = useWorkspaceStore(s => s.setMenuOpen)
  const picker = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const menu = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!menuOpen) return
    menu.current?.querySelector<HTMLButtonElement>('.selected')?.focus({ preventScroll: true })
    const dismiss = (event: globalThis.PointerEvent) => {
      if (!picker.current?.contains(event.target as Node)) setMenuOpen(false)
    }
    document.addEventListener('pointerdown', dismiss, true)
    return () => document.removeEventListener('pointerdown', dismiss, true)
  }, [menuOpen, setMenuOpen])

  const close = () => {
    setMenuOpen(false)
    trigger.current?.focus({ preventScroll: true })
  }

  return <div className="aspect-picker" ref={picker}
    onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) setMenuOpen(false) }}
    onKeyDown={e => {
      if (e.key === 'Escape' && menuOpen) {
        e.preventDefault()
        close()
      } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) {
        e.preventDefault()
        if (!menuOpen) return setMenuOpen(true)
        const items = Array.from(menu.current!.querySelectorAll('button'))
        const index = items.indexOf(document.activeElement as HTMLButtonElement)
        const next = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1
          : (index + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
        items[next]?.focus()
      }
    }}>
    <button ref={trigger} className="aspect-button" aria-label="Preview aspect ratio"
      aria-haspopup="menu" aria-expanded={menuOpen} aria-controls={menuOpen ? 'preview-aspects' : undefined}
      onClick={() => setMenuOpen(!menuOpen)}>{aspect}<Icon name="chevron" size={13}/></button>
    {menuOpen && <div className="aspect-menu floating-menu" role="menu" aria-label="Preview aspect ratio" id="preview-aspects" ref={menu}>
      {aspects.map(value => <button key={value} role="menuitem" tabIndex={-1}
        aria-current={value === aspect} className={value === aspect ? 'selected' : ''}
        onClick={() => { useWorkspaceStore.getState().setAspect(value); close() }}>
        <span>{value}</span><small>{value === 'FIT' ? 'Fit to window' : `Canvas ${value}`}</small>
      </button>)}
    </div>}
  </div>
}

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
  const hasText = useEditor(s => Boolean(s.project && (hasCardText(s.project.quickMetadata) || s.project.lyricDocument.lines.length)))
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
  const preview = useWorkspaceStore((s) => s.preview)
  const [previewDelayed, setPreviewDelayed] = useState(false)
  const nativeConnected = preview?.state === 'ready'
  const previewError = preview?.state === 'failed' ? preview.message : null
  const previewLabel = nativeConnected ? 'DX12 PREVIEW' : !preview ? 'DESIGN PREVIEW'
    : previewError ? 'DX12 UNAVAILABLE' : 'LOADING DX12'
  const dpiScale = useWorkspaceStore((s) => s.dpiScale)
  const renderError = useWorkspaceStore((s) => s.renderError)
  const lastRect = useWorkspaceStore((s) => s.lastRect)

  useEffect(() => {
    setPreviewDelayed(false)
    if (preview?.state !== 'loading') return
    // Only change the status text, never uncover the native window on a timer.
    const pending = window.setTimeout(() => setPreviewDelayed(true), 15_000)
    return () => window.clearTimeout(pending)
  }, [preview?.state])

  useEffect(() => {
    if (!isTauri()) return
    let active = true
    const events = new Channel<PreviewState>((state) => {
      if (active) useWorkspaceStore.getState().setPreview(state)
    })
    void commands.watchPreview(events).then((result) => {
      if (active && result.status === 'error') {
        useWorkspaceStore.getState().setPreview({ state: 'failed', message: result.error.message })
      }
    }).catch((error: unknown) => {
      if (active) useWorkspaceStore.getState().setPreview({ state: 'failed', message: String(error) })
    })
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

  return <main className={`studio-shell ${nativeConnected ? 'native-preview' : 'design-preview'}`} style={{ gridTemplateColumns: `minmax(210px,${leftWidth}px) 5px minmax(300px,1fr) 5px ${inspector ? `minmax(220px,${rightWidth}px)` : '0px'}`, gridTemplateRows: `56px minmax(230px,1fr) 5px ${timelineHeight}px 30px` }}>
    <header className="topbar panel-surface" style={{ gridColumn: '1 / -1' }}>
      <nav className="brand-group" aria-label="Chế độ editor"><img className="brand-mark" src={studioIcon} alt="FC Studio" draggable={false}/>{['Nhanh','Âm thanh','Viz','Đầu đề','FX'].map(t=><button key={t} aria-pressed={tab===t} onClick={()=>setTab(t)}>{t}</button>)}<button aria-pressed={inspector} onClick={()=>setInspector(!inspector)}>Inspector</button><button aria-pressed={tab==='EQ'} aria-controls={tab==='EQ' ? 'eq-studio' : undefined} title={eqEnabled ? 'Cài đặt EQ (đang bật)' : 'Cài đặt EQ'} onClick={()=>setTab('EQ')}>EQ{eqEnabled && <span className="eq-active-dot" aria-hidden="true"/>}</button></nav><MasterPreset/>
      <div className="top-actions"><HistoryButtons/><button className="icon-button" aria-label="Project options"><Icon name="dots"/></button><ExportQueue/></div>
    </header>
    <aside className="left-panel panel-surface" style={{ gridColumn: 1, gridRow: 2 }}>
      <div hidden={!['Nhanh', 'Âm thanh'].includes(tab)}><AudioLibrary/></div>{tab === 'EQ' ? <EqStudio/> : tab === 'Nhanh' ? <details className="quick-settings" open><summary>Ảnh nền · Thiết lập nhanh</summary><WorkspacePanel tab={tab}/></details> : tab !== 'Âm thanh' && <WorkspacePanel tab={tab}/>}
    </aside>
    <button className="resize-handle vertical" style={{ gridColumn: 2, gridRow: 2 }} aria-label="Resize project panel" onPointerDown={(e) => resizeStart('left', e)}/>
    <section className="center-stage" style={{ gridColumn: 3, gridRow: 2 }}>
      <div className="stage-toolbar"><div className="stage-title"><span className="stage-light"/><span>COMPOSITION</span><b>MAIN</b></div><div className="stage-actions"><PreviewAspectMenu aspect={aspect}/><select aria-label="Resolution" value={resolution||'fullHd1080p'} onChange={e=>useEditor.getState().edit(p=>{const sizes={hd720p:[1280,720],fullHd1080p:[1920,1080],qhd1440p:[2560,1440],uhd4K:[3840,2160]} as const;const key=e.target.value as keyof typeof sizes;p.exportConfig.resolution=key;const c=p.compositions.find(c=>c.id===p.mainCompositionId);if(c){c.width=sizes[key][0];c.height=sizes[key][1]}})}>{[['hd720p','720p'],['fullHd1080p','1080p'],['qhd1440p','1440p'],['uhd4K','4K']].map(([v,l])=><option key={v} value={v}>{l}</option>)}</select><button onClick={() => useWorkspaceStore.getState().resetView()}>Reset view</button><span className="toolbar-divider"/><button className="zoom-button"><Icon name="zoom" size={15}/>100%</button></div></div>
      <div className="viewport-zone" ref={zoneRef} aria-label="Native graphics preview viewport"><div className="viewport-frame" ref={viewportRef} data-preview={preview?.state ?? 'design'} aria-busy={preview?.state === 'loading'}>
        {!nativeConnected && <DesignSceneImages/>}
        <TitleOverlay native={nativeConnected} editing={tab === 'Đầu đề'}/>
        <div className="viewport-guides" aria-hidden="true"><span className="guide-corner tl"/><span className="guide-corner tr"/><span className="guide-corner bl"/><span className="guide-corner br"/></div>
        <div className="viewport-hud"><span><span className="hud-pulse"/> {previewLabel}</span><span>{lastRect}</span></div>
        {preview && !nativeConnected ? <div className="preview-notice" role={previewError ? 'alert' : 'status'}>
          {previewError ? <>Không thể mở bản xem trước DX12.<small>{previewError}</small></>
            : previewDelayed ? 'DX12 chưa trả về khung hình. Vẫn đang chờ kết nối.'
            : 'Đang tải bản xem trước…'}
        </div> : !hasText && !hasSceneImages && !composition?.layers.length && <div className="viewport-center-copy"><div className="canvas-art" aria-hidden="true"><Icon name="wave" size={54}/><div className="preview-emblem"><span/><Icon name="spark" size={26}/></div><Icon name="wave" size={54}/></div><span className="canvas-label">LIVE CANVAS</span><p>The stage is ready for your first composition.</p><small>Import media or add a visualizer to get started</small></div>}
      </div>
        {tab !== 'Đầu đề' && (overlayOpen ? <div className="airspace-card"><div className="airspace-top"><span className="airspace-icon"><Icon name="grid" size={16}/></span><span className="airspace-tag">OVERLAY TEST</span><button className="airspace-close" aria-label="Close overlay test" onClick={() => useWorkspaceStore.getState().setOverlayOpen(false)}><Icon name="close" size={13}/></button></div><strong>WebView stays interactive</strong><p>This menu floats over the DX12 preview surface.</p><div className="airspace-bottom"><span><span className="interactive-led"/> Click-through check</span><button onClick={() => report('Overlay click received — WebView hit-testing is active.')}>Test click <Icon name="arrowUpRight" size={11}/></button></div></div> : <button className="reopen-overlay" onClick={() => useWorkspaceStore.getState().setOverlayOpen(true)}><Icon name="grid" size={14}/> Show overlay test</button>)}
      </div>
      <div className="transport-bar"><LiveMeters/><TransportControls surface="preview" duration={composition?.durationMs ?? 0}/></div>
    </section>
    <button className="resize-handle vertical" style={{ gridColumn: 4, gridRow: 2 }} aria-label="Resize inspector panel" onPointerDown={(e) => resizeStart('right', e)}/>
    <aside className="right-panel panel-surface" style={{ gridColumn: 5, gridRow: 2, display: inspector ? undefined : 'none' }}><PanelHeading icon={<Icon name="sliders"/>} title="Inspector"/><div className="inspector-body"><Inspector/><details><summary>Canvas · Preview</summary><div className="selection-badge"><span className="selection-icon"><Icon name="grid" size={16}/></span><span><strong>Composition</strong><small>Main canvas</small></span><span className="selection-state">ACTIVE</span></div><InspectorSection title="Canvas"><PropertyRow label="Aspect ratio"><span className="property-value">{aspect}</span></PropertyRow><PropertyRow label="Resolution"><span className="property-value">{composition ? [composition.width, composition.height].join(' × ') : '—'}</span></PropertyRow><PropertyRow label="Frame rate"><span className="property-value">{frameRate ?? '—'} <i>fps</i></span></PropertyRow></InspectorSection><InspectorSection title="Preview"><PropertyRow label="Graphics"><span className="status-value"><span/> {nativeConnected ? 'DirectX 12' : 'Design preview'}</span></PropertyRow><PropertyRow label="Display scale"><span className="property-value">{Math.round(dpiScale * 100)}<i>%</i></span></PropertyRow><PropertyRow label="Viewport"><span className="property-value">{lastRect}</span></PropertyRow></InspectorSection><button className="add-layer-button" onClick={addLayer}><Icon name="plus" size={15}/> Thêm đối tượng</button></details></div></aside>
    <button className="resize-handle horizontal" style={{ gridColumn: '1 / -1', gridRow: 3 }} aria-label="Resize timeline" onPointerDown={(e) => resizeStart('timeline', e)}/>
    <Timeline openTab={setTab} showInspector={() => setInspector(true)}/>
    <footer className="statusbar panel-surface" style={{ gridColumn: '1 / -1', gridRow: 5 }}><div><span className={nativeConnected ? 'status-led online' : 'status-led'}/><span>{nativeConnected ? 'NATIVE RENDERER CONNECTED' : previewLabel}</span><span className="status-separator">·</span><StudioStatus/></div><div><span>{previewError ?? renderError ?? (preview?.state === 'loading' ? 'LOADING' : 'READY')}</span><span className="status-separator">·</span><span>{Math.round(dpiScale * 100)}% DPI</span><span className="status-separator">·</span><span>COLOR: sRGB</span></div></footer>
  </main>
}

export default App
