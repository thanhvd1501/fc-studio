import type { ComponentProps } from 'react'
import type { Icon } from './EditorUI'
import { atmospheres, particles } from './SceneControls'
import { previewUrl, sceneImageLabel } from './SceneImages'
import { builtins, loopName } from './loopLibrary'
import { waveform } from './stores/editor'
import type { Composition_Serialize as Composition, Layer_Serialize as Layer, Project_Serialize as Project } from './types/bindings'
import masters from '../../../assets/presets/masters.json'

export const ROW = 32
export const RULER = 28
export type Span = { startMs: number; endMs: number; text: string }
export type Track = {
  key: string; name: string; color: string; icon: ComponentProps<typeof Icon>['name']
  visible: boolean; spans: Span[]; info: string; thumbnail?: string | undefined
  layer?: Layer; tab?: string
}

const icons = { video: 'film', audio: 'wave', text: 'type', preComp: 'layers',
  adjustment: 'sliders', shape: 'grid', image: 'picture' } as const
const colors = ['#4cd5be', '#57b3ff', '#bc86ff', '#ff8dbb', '#f5b363', '#81d9fb', '#b4dc7a']

export function timecode(ms: number, precise = false) {
  const n = Math.floor(ms / 1000)
  const hh = Math.floor(n / 3600)
  const pair = (v: number) => String(v).padStart(2, '0')
  return (hh ? pair(hh) + ':' : '') + pair(Math.floor(n / 60) % 60) + ':' + pair(n % 60)
    + (precise ? '.' + String(Math.floor(ms % 1000)).padStart(3, '0') : '')
}

// Only real layers participate in compositing order / trims. Scene passes have
// explicit editor routes instead; they must never materialise as duplicate layers.
export function tracksFor(p: Project, comp: Composition) {
  const tracks: Track[] = comp.layers.map((layer, i) => {
    const { name, startMs, endMs, visible, kind, sourceId } = layer
    const info = timecode(startMs, true) + ' – ' + timecode(endMs, true)
    const color = colors[i % colors.length]!
    return { key: 'layer:' + layer.id, layer, color, name, info, icon: icons[kind], visible,
      thumbnail: kind === 'image' && sourceId?.startsWith('builtin-scene://') ? previewUrl(sourceId) : undefined,
      spans: [{ startMs, endMs, text: name }] }
  })
  function strip(key: string, name: string, info: string, color: string, icon: Track['icon'],
    tab: string, visible = true, media?: string) {
    tracks.push({ key, name, info, color, icon, tab, visible, spans: [{ startMs: 0, endMs: comp.durationMs, text: name }],
      thumbnail: media?.startsWith('builtin-scene://') ? previewUrl(media) : undefined })
  }
  const fx = p.sceneFx, meta = p.quickMetadata
  for (const key of ['loopOverlay', 'loopBackground'] as const) {
    const clip = meta[key]
    if (!clip) continue
    const overlay = key === 'loopOverlay'
    const name = (overlay ? 'Phủ · ' : 'Nền · ') + loopName(clip.source)
    tracks.push({
      key, name, tab: 'Tài sản', icon: 'film', color: overlay ? '#c99ffd' : '#5dd5ce',
      info: 'Lặp · ' + Math.round((clip.opacity ?? 1) * 100) + '%', visible: clip.enabled,
      spans: [{ startMs: 0, endMs: comp.durationMs, text: name }],
      thumbnail: builtins.find(c => c.source === clip.source)?.poster,
    })
  }
  if (fx) {
    const master = masters.find(m => m.scene.preset === fx.preset && m.scene.visualizer === fx.visualizer)
    strip('visualizer', master?.name ?? fx.visualizer, fx.bars + ' dải phổ', '#f7b449', 'wave', 'Viz', (fx.opacity ?? 1) > 0)
  }
  const bg = meta.backgroundMedia
  strip('background', bg ? sceneImageLabel(bg) : 'Nền · ' + p.moodPalette.name,
    bg ? 'Nền lớn' : 'Bảng màu', '#4cd5be', 'picture', 'Nhanh', !meta.loopBackground?.enabled, bg ?? undefined)
  if (meta.centerImage) {
    strip('center', sceneImageLabel(meta.centerImage.source), 'Ảnh giữa', '#57b3ff', 'disc', 'Nhanh', true, meta.centerImage.source)
  }
  if (fx) {
    strip('particles', fx.particles ? particles[fx.particles] : 'Hạt bụi', 'Hạt bụi', '#bf8aff', 'spark', 'Viz', !!fx.particles)
    strip('atmosphere', fx.atmosphere ? atmospheres[fx.atmosphere] : 'Khí quyển', 'Khí quyển', '#ff84b0', 'aurora', 'Viz', !!fx.atmosphere)
    strip('lights', 'Đèn sân khấu', 'Ánh sáng', '#59cdff', 'beams', 'Viz', !!fx.stageLights)
  }
  const lines = p.lyricDocument.lines
  const title = meta.titleCard
  const text = title
    ? [meta.songTitle, meta.artistOrChannel, ...title.quotes.map(q => q.text)].filter(t => t.trim()).join(' · ')
    : !lines.length ? meta.songTitle : ''
  if (text) strip('title', text, 'Chữ', '#ffc780', 'type', 'Đầu đề', title?.enabled ?? true)
  if (lines.length) tracks.push({ key: 'lyrics', name: 'Lời bài hát', color: '#b0e18f', icon: 'type', visible: true,
    info: lines.length + ' câu', tab: 'Đầu đề', spans: lines })
  if (p.transitions.length) tracks.push({ key: 'transitions', name: 'Chuyển tiếp', color: '#f99b84', icon: 'film', visible: true,
    info: p.transitions.length + ' hiệu ứng', tab: 'FX',
    spans: p.transitions.map(t => ({ startMs: t.startMs, endMs: t.endMs, text: t.style?.family ?? t.transition })) })
  const track = p.audioSettings.track
  if (track || waveform.peaks.length) {
    const name = track ? sceneImageLabel(track) : 'Âm thanh'
    tracks.push({ key: 'audio', name, color: '#72e0de', icon: 'wave', visible: true, info: 'Âm thanh', tab: 'Âm thanh',
      spans: [{ startMs: 0, endMs: waveform.duration || comp.durationMs, text: name }] })
  }
  return tracks
}
