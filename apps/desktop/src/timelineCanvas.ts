import { realtime, waveform } from './stores/editor'
import { ROW, RULER, timecode, type Track } from './timelineTracks'

export type ClipDrag = {
  id: string; edge: 'start' | 'end' | 'move'; x: number; start: number; end: number; a: number; b: number
}

function fit(el: HTMLCanvasElement) {
  const w = el.clientWidth, h = el.clientHeight, ratio = devicePixelRatio
  if (el.width !== Math.round(w * ratio) || el.height !== Math.round(h * ratio)) {
    el.width = Math.round(w * ratio)
    el.height = Math.round(h * ratio)
  }
  const ctx = el.getContext('2d')!
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0)
  return { ctx, w, h }
}

export const maxPan = (duration: number, zoom: number) => Math.floor(duration * (1 - 1 / zoom))
export const panMs = (duration: number) => Math.min(realtime.pan, maxPan(duration, realtime.zoom))

export function drawClock(el: HTMLCanvasElement, duration: number) {
  const { ctx, w, h } = fit(el)
  ctx.clearRect(0, 0, w, h)
  ctx.fillStyle = '#87f2f4'
  ctx.font = 'bold 12px Consolas, monospace'
  ctx.textAlign = 'right'
  ctx.fillText(timecode(realtime.position, true), 86, 17)
  ctx.fillStyle = '#bac9db'
  ctx.font = '11px Consolas, monospace'
  ctx.textAlign = 'left'
  ctx.fillText('/ ' + timecode(duration, true), 93, 17)
}

function drawWave(ctx: CanvasRenderingContext2D, scale: number, offset: number, y: number, w: number) {
  const { peaks, duration } = waveform
  if (!peaks.length || !duration) return
  const step = duration * scale / peaks.length
  ctx.beginPath()
  ctx.strokeStyle = '#79e8e1'
  for (let i = Math.floor(offset / step); i < Math.min(peaks.length, (offset + w) / step); i++) {
    const x = i * step - offset
    const bin = peaks[i]!
    ctx.moveTo(x, y + (bin[0] ?? 0) * 11)
    ctx.lineTo(x, y + (bin[1] ?? 0) * 11)
  }
  ctx.stroke()
}

function drawTrack(ctx: CanvasRenderingContext2D, row: Track, y: number, w: number, scale: number,
  offset: number, drag: ClipDrag | null, selected: boolean) {
  if (selected) {
    ctx.fillStyle = '#23334b'
    ctx.fillRect(0, y, w, ROW)
  }
  const active = row.layer?.id === drag?.id ? drag : null
  ctx.globalAlpha = row.visible ? 1 : .48
  for (const span of row.spans) {
    const a = Math.round((active?.a ?? span.startMs) * scale - offset)
    const b = Math.round((active?.b ?? span.endMs) * scale - offset)
    if (a >= w || b < 0) continue
    const width = Math.max(1, b - a)
    ctx.fillStyle = row.color + (selected ? '45' : '2c')
    ctx.fillRect(a, y + 4, width, 24)
    ctx.strokeStyle = selected ? '#c1f2ff' : row.color + 'a0'
    ctx.strokeRect(a + .5, y + 4.5, width - 1, 23)
    if (row.layer && !row.layer.locked) {
      ctx.fillStyle = row.color
      ctx.fillRect(a, y + 5, 3, 22)
      ctx.fillRect(b - 3, y + 5, 3, 22)
    }
    if (row.key === 'audio' && waveform.peaks.length) {
      drawWave(ctx, scale, offset, y + ROW / 2, w)
      continue
    }
    const left = Math.max(a, 0) + 9
    if (b - left <= 8) continue
    ctx.fillStyle = '#e0e9f7'
    ctx.save()
    ctx.beginPath()
    ctx.rect(left - 1, y + 4, b - left - 4, 24)
    ctx.clip()
    ctx.fillText(span.text, left, y + 20)
    if (active && b - left > 240) {
      ctx.fillStyle = '#b6fffa'
      ctx.textAlign = 'right'
      ctx.fillText(timecode(active.a, true) + ' – ' + timecode(active.b, true), Math.min(b, w) - 10, y + 20)
    }
    ctx.restore()
  }
  ctx.globalAlpha = 1
}

// Rendering cost depends on visible rows, not the number of layers. Both the
// ruler and the time conversion used for dragging account for zoom and pan.
export function drawTracks(el: HTMLCanvasElement, tracks: Track[], duration: number,
  top: number, drag: ClipDrag | null, selected: string) {
  const { ctx, w, h } = fit(el)
  if (!w || !h) return
  ctx.fillStyle = '#0c1320'
  ctx.fillRect(0, 0, w, h)
  const scale = w / duration * realtime.zoom, offset = panMs(duration) * scale
  const tick = [100, 200, 500, 1000, 2000, 5000, 10000, 15000, 30000, 60000, 120000, 300000,
    600000, 1800000, 3600000].find(ms => ms * scale >= 90) ?? Math.ceil(90 / scale)
  ctx.fillStyle = '#141f30'
  ctx.fillRect(0, 0, w, RULER)
  ctx.font = '11px Consolas, monospace'
  ctx.fillStyle = '#b8c7de'
  ctx.strokeStyle = '#93b0d81f'
  ctx.beginPath()
  for (let t = Math.floor(panMs(duration) / tick) * tick; t * scale - offset < w; t += tick) {
    const x = Math.round(t * scale - offset) + .5
    ctx.fillText(timecode(t, tick < 1000), x + 6, 17)
    ctx.moveTo(x, 0)
    ctx.lineTo(x, h)
    for (let j = 1; j < 5; j++) {
      const u = Math.round(x + j * tick * scale / 5) + .5
      ctx.moveTo(u, 22)
      ctx.lineTo(u, RULER)
    }
  }
  ctx.moveTo(0, RULER - .5)
  ctx.lineTo(w, RULER - .5)
  ctx.stroke()
  ctx.save()
  ctx.beginPath()
  ctx.rect(0, RULER, w, h - RULER)
  ctx.clip()
  ctx.font = '12px "Segoe UI", sans-serif'
  for (let i = Math.floor(top / ROW); i * ROW + RULER - top < h; i++) {
    const y = RULER + i * ROW - top, row = tracks[i]
    if (row) drawTrack(ctx, row, y, w, scale, offset, drag, row.key === selected)
    ctx.fillStyle = '#93b0d81b'
    ctx.fillRect(0, y + ROW - 1, w, 1)
  }
  ctx.restore()
  const head = Math.round(realtime.position * scale - offset)
  ctx.fillStyle = '#68e4f6'
  ctx.fillRect(head - 1, 18, 2, h)
  ctx.beginPath()
  ctx.moveTo(head - 6, 17)
  ctx.lineTo(head + 6, 17)
  ctx.lineTo(head + 6, 22)
  ctx.lineTo(head, 28)
  ctx.lineTo(head - 6, 22)
  ctx.fill()
  ctx.fillRect(w - 8, h, 3, -Math.min(1, realtime.left) * 40)
  ctx.fillRect(w - 4, h, 3, -Math.min(1, realtime.right) * 40)
}
