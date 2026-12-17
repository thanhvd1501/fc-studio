import { create } from 'zustand'
import { isTauri } from '@tauri-apps/api/core'
import type { PreviewState } from '../types/bindings'

export type PreviewAspect = '16:9' | '9:16' | '1:1' | 'FIT'
export type PreviewFps = 30 | 60
const previewFpsKey = 'fc-studio:preview-fps'

function getPreviewFps(): PreviewFps {
  try { return localStorage.getItem(previewFpsKey) === '60' ? 60 : 30 }
  catch { return 30 }
}

type WorkspaceState = {
  aspect: PreviewAspect
  previewFps: PreviewFps
  setPreviewFps: (fps: PreviewFps) => void
  leftWidth: number
  rightWidth: number
  timelineHeight: number
  menuOpen: boolean
  preview: PreviewState | null
  dpiScale: number
  lastRect: string
  renderError: string | null
  setAspect: (aspect: PreviewAspect) => void
  resetView: () => void
  setPanelSize: (side: 'left' | 'right' | 'timeline', size: number) => void
  setMenuOpen: (open: boolean) => void
  setPreview: (preview: PreviewState) => void
  setDpiScale: (scale: number) => void
  setLastRect: (rect: string) => void
  setRenderError: (error: string | null) => void
}

const initialView = {
  aspect: '16:9',
  leftWidth: 340,
  rightWidth: 286,
  timelineHeight: 266,
} as const

export const useWorkspaceStore = create<WorkspaceState>((set) => ({
  ...initialView,
  previewFps: getPreviewFps(),
  setPreviewFps: (previewFps) => {
    try { localStorage.setItem(previewFpsKey, String(previewFps)) }
    catch { /* Restricted storage still allows a per-session preference. */ }
    set({ previewFps })
  },
  resetView: () => set(initialView),
  menuOpen: false,
  preview: isTauri() ? { state: 'loading' } : null,
  dpiScale: typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1,
  lastRect: 'waiting for viewport',
  renderError: null,
  setAspect: (aspect) => set({ aspect }),
  setPanelSize: (side, size) => {
    if (side === 'left') set({ leftWidth: Math.min(420, Math.max(210, size)) })
    if (side === 'right') set({ rightWidth: Math.min(440, Math.max(220, size)) })
    if (side === 'timeline') set({ timelineHeight: Math.min(340, Math.max(140, size), Math.max(640, window.innerHeight) - 321) })
  },
  setMenuOpen: (menuOpen) => set({ menuOpen }),
  setPreview: (preview) => set({ preview }),
  setDpiScale: (dpiScale) => set({ dpiScale }),
  setLastRect: (lastRect) => set({ lastRect }),
  setRenderError: (renderError) => set({ renderError }),
}))

// Inspector and Main Comp share UI selection, never project/undo state.
export const useLayerSelection = create<{ id: string; tab: number }>(() => ({ id: '', tab: 0 }))
