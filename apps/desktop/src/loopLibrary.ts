import { isTauri } from '@tauri-apps/api/core'
import { create } from 'zustand'
import gallery from '../../../assets/loops/gallery.json'
import { commands, type LoopVideo as Clip } from './types/bindings'
import { useEditor } from './stores/editor'

export type LoopSlot = 'loopBackground' | 'loopOverlay'
export type { Clip }

// Video files are installed Tauri resources. Vite only serves their stills.
const posters = import.meta.glob<string>('../../../assets/loops/*.webp', {
  eager: true, query: '?url', import: 'default',
})
export const builtins = gallery.map(({ id, name, mood }) => ({
  source: 'builtin-loop://' + id + '.mp4', name, mood,
  poster: posters['../../../assets/loops/' + id + '.webp'],
}))

export function loopName(source: string) {
  return builtins.find(c => c.source === source)?.name ?? source.split(/[\\/]/).at(-1) ?? source
}
export function isLocalVideo(path: string) {
  return /^(?:[a-z]:[\\/]|\/(?!\/)).+\.(?:mp4|mov|webm|mkv|m4v|avi)$/i.test(path)
}

type Recent = { source: string; poster?: string }
export const useLoopShelf = create<{ slot: LoopSlot; recent: Recent[] }>(() => ({
  slot: 'loopBackground', recent: [],
}))

// Shared by Quick and Inspector. Keep recent paths and thumbnails in memory
// only, never the project/undo stack. No live players run in the gallery.
export async function rememberVideo(source: string) {
  if (!isLocalVideo(source) || !isTauri()) return
  const { recent } = useLoopShelf.getState()
  if (recent.some(c => c.source === source)) return
  const meta = useEditor.getState().project?.quickMetadata
  const active = [meta?.loopBackground?.source, meta?.loopOverlay?.source]
  const pinned = recent.filter(c => active.includes(c.source))
  const others = recent.filter(c => !active.includes(c.source))
  useLoopShelf.setState({ recent: [{ source }, ...pinned, ...others].slice(0, 10) })
  try {
    const result = await commands.loopVideoPoster(source)
    if (result.status === 'ok') {
      useLoopShelf.setState(state => ({
        recent: state.recent.map(c => c.source === source ? { source, poster: result.data } : c),
      }))
    }
  } catch {
    // A missing thumbnail should not prevent replacing/removing the clip.
  }
}

export function applyLoop(slot: LoopSlot, source: string) {
  useLoopShelf.setState({ slot })
  const current = useEditor.getState().project?.quickMetadata[slot]
  if (current?.source === source && current.enabled) return
  useEditor.getState().edit(p => {
    const defaults: Clip = {
      source, enabled: true, fit: 'cover', scale: 1,
      opacity: slot === 'loopBackground' ? 1 : .35,
      blendMode: slot === 'loopBackground' ? 'normal' : 'screen',
    }
    p.quickMetadata[slot] = { ...(p.quickMetadata[slot] ?? defaults), source, enabled: true }
  })
}
