import { create } from 'zustand'
import { Channel, isTauri } from '@tauri-apps/api/core'
import { commands, type Project_Serialize, type Layer_Serialize } from '../types/bindings'
import { useWorkspaceStore } from './workspace'
export const realtime = { position: 0, left: 0, right: 0, fps: 0, zoom: 1, pan: 0 }
const report = (e: unknown) => useWorkspaceStore.getState().setRenderError(String(e))
export const waveform = { peaks: [] as [number | null, number | null][], duration: 0 }
let pending = Promise.resolve()
let confirmed: Project_Serialize | null = null
let version = 0
let loadedSource: string | null = null
export const flushEditorEdits = () => pending
export function markAudioLoaded(source: string) {
  loadedSource = source
}
async function syncAudio(project: Project_Serialize) {
  const track = project.audioSettings.track
  if (track && track !== loadedSource) {
    const loaded = await commands.editorAudio(track)
    if (loaded.status === 'error') throw Error(loaded.error.message)
    loadedSource = track
    waveform.duration = loaded.data[0]
    waveform.peaks = loaded.data[2]
  } else if (!track) {
    loadedSource = null
    waveform.peaks = []
    waveform.duration = 0
  }
}
// Pointer moves are previews. Only pointer-up should create a journal entry.
export function publish(project: Project_Serialize) {
  if (isTauri())
    pending = pending
      .then(async () => {
        const r = await commands.editorUpdate(project)
        if (r.status === 'error') report(r.error.message)
      })
      .catch(report)
}
function journal(action: 'edit' | 'undo' | 'redo', project: Project_Serialize | null) {
  const id = ++version
  pending = pending
    .then(async () => {
      if (project) await syncAudio(project)
      const r = await commands.editorCommit(action, project)
      if (r.status === 'error') throw Error(r.error.message)
      const [saved, state] = r.data
      useEditor.setState({ canUndo: state.canUndo, canRedo: state.canRedo })
      confirmed = saved
      if (!project) await syncAudio(saved)
      if (id === version) useEditor.setState({ project: saved })
    })
    .catch((e) => {
      report(e)
      if (id === version) useEditor.setState({ project: confirmed })
    })
}
const djPreviewStates = ['idle', 'preparing', 'ready', 'failed'] as const
export const useEditor = create<{
  playing: boolean
  djPreview: (typeof djPreviewStates)[number]
  canUndo: boolean
  canRedo: boolean
  project: Project_Serialize | null
  past: Project_Serialize[]
  future: Project_Serialize[]
  edit: (fn: (p: Project_Serialize) => void) => void
  undo: () => void
  redo: () => void
  commit: (project: Project_Serialize) => void
}>((set, get) => ({
  playing: false,
  djPreview: 'idle',
  canUndo: false,
  canRedo: false,
  project: null,
  past: [],
  future: [],
  commit: (project) => {
    const s = get()
    if (!s.project) return
    if (isTauri()) {
      set({ project })
      journal('edit', project)
      return
    }
    set({ project, past: [...s.past.slice(-99), s.project], future: [] })
  },
  edit: (fn) => {
    const s = get()
    if (!s.project) return
    const draft = structuredClone(s.project)
    fn(draft)
    s.commit(draft)
  },
  undo: () => {
    if (isTauri()) return journal('undo', null)
    const s = get(),
      p = s.past.at(-1)
    if (!p || !s.project) return
    set({ project: p, past: s.past.slice(0, -1), future: [...s.future, s.project] })
    publish(p)
  },
  redo: () => {
    if (isTauri()) return journal('redo', null)
    const s = get(),
      p = s.future.at(-1)
    if (!p || !s.project) return
    set({ project: p, future: s.future.slice(0, -1), past: [...s.past, s.project] })
    publish(p)
  },
}))
// Keep the render loop off React's update path. Only transport and DJ state edges
// change the controls; meter and playhead values stay on the mutable clock.
function setPlaying(playing: boolean) {
  if (useEditor.getState().playing !== playing) useEditor.setState({ playing })
}
let pendingTransports = 0
export async function connectEditor() {
  if (!isTauri()) return
  const channel = new Channel<unknown>()
  channel.onmessage = (packet) => {
    if (!(packet instanceof ArrayBuffer) || packet.byteLength < 16 || packet.byteLength > 18) return
    const v = new DataView(packet)
    // Older desktop builds send only meters and, optionally, transport state.
    const djPreview = packet.byteLength === 18 ? djPreviewStates[v.getUint8(17)] ?? 'idle' : 'idle'
    if (useEditor.getState().djPreview !== djPreview) useEditor.setState({ djPreview })
    // Don't overwrite a new seek/replay with an earlier frame still in transit.
    if (!pendingTransports) {
      realtime.position = v.getUint32(0, true)
      if (packet.byteLength >= 17) setPlaying(v.getUint8(16) !== 0)
      else if (waveform.duration && realtime.position >= waveform.duration) setPlaying(false)
    }
    realtime.left = v.getFloat32(4, true)
    realtime.right = v.getFloat32(8, true)
    realtime.fps = v.getFloat32(12, true)
  }
  try {
    const r = await commands.editorConnect(channel)
    if (r.status === 'ok') {
      confirmed = r.data
      useEditor.setState({ project: r.data })
    } else report(r.error.message)
  } catch (e) {
    report(e)
  }
}
export function transport(position: number, playing = useEditor.getState().playing) {
  realtime.position = Math.max(0, Math.round(position))
  setPlaying(playing)
  if (!isTauri()) return Promise.resolve(true)
  pendingTransports++
  return commands
    .editorTransport(realtime.position, playing)
    .then((r) => {
      if (r.status === 'error') { report(r.error.message); return false }
      return true
    })
    .catch(e => { report(e); return false })
    .finally(() => { pendingTransports-- })
}
export function togglePlayback() {
  const { playing, project } = useEditor.getState()
  const duration = waveform.duration || project?.compositions.find(c => c.id === project.mainCompositionId)?.durationMs
  const atEnd = duration && realtime.position >= duration
  transport(!playing && atEnd ? 0 : realtime.position, !playing)
}
export function addLayer() {
  useEditor.getState().edit((p) => {
    const c = p.compositions.find((c) => c.id === p.mainCompositionId)
    if (!c) return
    const layer: Layer_Serialize = {
      id: crypto.randomUUID(),
      name: `Layer ${c.layers.length + 1}`,
      visible: true,
      locked: false,
      blendMode: 'normal',
      startMs: 0,
      endMs: c.durationMs,
      opacity: 1,
      transform: { x: 0, y: 0, scale: 1, rotation: 0 },
      kind: 'shape',
      sourceId: null,
      audioBindings: [],
    }
    c.layers.push(layer)
  })
}
