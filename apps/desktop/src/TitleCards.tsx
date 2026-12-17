import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from 'react'
import { create } from 'zustand'
import { publish, useEditor } from './stores/editor'
import type { QuickMetadata_Serialize as Metadata, TitleCard, TitleStyle } from './types/bindings'
import {
  applyTemplate, boxCenter, nextQuoteStyle, selectedStyle, titleTemplates,
  type TitleLayer, type TitleTemplate,
} from './titleTemplates'
import './title-cards.css'

const useSelection = create<{ layer: TitleLayer }>(() => ({ layer: 'title' }))
const select = (layer: TitleLayer) => useSelection.setState({ layer })
const first = titleTemplates[0]!
const names = { title: 'Tên bài hát', artist: 'Tác giả / Nghệ sĩ' }
const example = { title: 'Biển đêm', artist: 'HÀ LINH', quote: 'Có người vẫn chờ bình minh.' }
const fonts = ['Segoe UI', 'Arial', 'Georgia', 'Times New Roman', 'Consolas', 'Tahoma', 'Verdana']

function layerName(layer: TitleLayer) {
  return typeof layer === 'number' ? 'Trích dẫn ' + (layer + 1) : names[layer]
}

function editCard(change: (card: TitleCard, meta: Metadata) => void) {
  useEditor.getState().edit(project => {
    const meta = project.quickMetadata
    meta.titleCard ??= applyTemplate(first)
    change(meta.titleCard, meta)
  })
}

function TemplateTile({ template, active }: { template: TitleTemplate; active: boolean }) {
  // A miniature diagram of the actual layout, not a background baked into the video.
  return <button type="button" className="type-tile" aria-pressed={active}
    onClick={() => editCard((card, meta) => { meta.titleCard = applyTemplate(template, card) })}>
    <svg viewBox="0 0 160 90" aria-hidden="true">
      <circle cx="80" cy="45" r="23" stroke={template.artist.color} fill="none" opacity=".6" />
      <circle cx="80" cy="45" r="26" stroke={template.artist.color} strokeDasharray="1 3" opacity=".32" fill="none" />
      {(['title', 'artist', 'quote'] as const).map(key => {
        const item = template[key]
        const x = item.x + (item.align === 'left' ? -item.width / 2 : item.align === 'right' ? item.width / 2 : 0)
        return <text key={key} x={x * 1.6} y={item.y * .9} dominantBaseline="central"
          textAnchor={item.align === 'left' ? 'start' : item.align === 'right' ? 'end' : 'middle'}
          fontWeight={item.weight} fill={item.color} fontFamily={item.fontFamily} fontSize={item.fontSizePx / 10}>
          {key === 'quote' ? 'Bình minh' : example[key]}
        </text>
      })}
    </svg>
    <span>{template.name}</span>
  </button>
}

function StyleEditor({ layer, style, family }: { layer: TitleLayer; style: TitleStyle; family: string }) {
  function patch(values: Partial<TitleStyle>) {
    editCard(card => {
      const item = selectedStyle(card, layer)
      Object.assign(item, values)
      item.x = boxCenter(item.x, item.width)
      item.y = boxCenter(item.y, item.height)
    })
  }
  function numberField(key: 'x' | 'y' | 'width' | 'height' | 'fontSizePx', name: string, min = 0, max = 100) {
    const value = Number(style[key].toFixed(2))
    return <label>{name}<input type="number" key={value} defaultValue={value} step="any" min={min} max={max}
      onKeyDown={event => { if (event.key === 'Enter') event.currentTarget.blur() }}
      onBlur={event => {
        const n = event.currentTarget.valueAsNumber
        if (n >= min && n <= max && n !== value) patch({ [key]: n })
        event.currentTarget.value = String(value)
      }} /></label>
  }
  return <fieldset className="type-style">
    <legend>{layerName(layer)}</legend>
    <div className="type-pair">
      <label>Phông riêng<select value={style.fontFamily} onChange={e => patch({ fontFamily: e.target.value })}>
        {[...new Set([...fonts, family, style.fontFamily])].map(font => <option key={font}>{font}</option>)}
      </select></label>
      {numberField('fontSizePx', 'Cỡ tối đa (px)', 8, 512)}
    </div>
    <div className="type-tools">
      <label>Màu<input type="color" value={style.color} onChange={e => patch({ color: e.target.value })} /></label>
      <label>Độ đậm<select value={style.weight} onChange={e => patch({ weight: Number(e.target.value) })}>
        {[300, 400, 500, 600, 700, 800, 900].map(w => <option key={w}>{w}</option>)}
      </select></label>
      <label>Căn chữ<select value={style.align} onChange={e => patch({ align: e.target.value as TitleStyle['align'] })}>
        <option value="left">Trái</option><option value="center">Giữa</option><option value="right">Phải</option>
      </select></label>
    </div>
    <details>
      <summary>Vị trí và khung chữ (%)</summary>
      <div className="type-pair">
        {numberField('x', 'Tâm X')}{numberField('y', 'Tâm Y')}
        {numberField('width', 'Chiều rộng', 1)}{numberField('height', 'Chiều cao', 1)}
      </div>
    </details>
  </fieldset>
}

export function TitleCards() {
  const meta = useEditor(s => s.project?.quickMetadata)
  const family = useEditor(s => s.project?.lyricDocument.textMaterial.fontFamily)
  const selected = useSelection(s => s.layer)
  if (!meta) return null
  const card = meta.titleCard ?? applyTemplate(first)
  const template = titleTemplates.find(t => t.id === card.templateId) ?? first
  const layer = typeof selected === 'number' && !card.quotes[selected] ? 'title' : selected
  const hasText = meta.songTitle || meta.artistOrChannel || card.quotes.some(q => q.text)
  return <div className="type-studio">
    <div className="type-heading">
      <strong>Chữ trên video</strong>
      <label><input type="checkbox" checked={!!meta.titleCard?.enabled}
        onChange={e => editCard(c => { c.enabled = e.target.checked })}/> Hiện chữ</label>
    </div>
    <div className="type-hint">Kéo từng dòng trên khung xem trước để đổi vị trí.</div>
    {(['title', 'artist'] as const).map(key => {
      const field = key === 'title' ? 'songTitle' : 'artistOrChannel'
      return <label key={key} data-current={layer === key}>{names[key]}
        <input value={meta[field]} placeholder={example[key]} onFocus={() => select(key)}
          onChange={event => editCard((c, m) => { m[field] = event.target.value; c.enabled = true })} />
      </label>
    })}
    {card.quotes.map((quote, index) =>
      <div key={index} className="type-quote">
        <label data-current={layer === index}>{layerName(index)}
          <textarea rows={2} maxLength={512} value={quote.text} onFocus={() => select(index)}
            placeholder={example.quote} onChange={event => editCard(c => {
              c.quotes[index]!.text = event.target.value
              c.enabled = true
            })} />
        </label>
        <button type="button" aria-label={'Xóa trích dẫn ' + (index + 1)} onClick={() => {
          editCard(c => { c.quotes.splice(index, 1) })
          select('title')
        }}>×</button>
      </div>)}
    <div className="type-heading">
      <button type="button" disabled={card.quotes.length >= 6} onClick={() => {
        select(card.quotes.length)
        editCard(c => {
          c.enabled = true
          c.quotes.push({ text: '', style: nextQuoteStyle(c, template.quote) })
        })
      }}>+ Trích dẫn</button>
      {!hasText && <button type="button" onClick={() => editCard((c, m) => {
        m.songTitle = example.title
        m.artistOrChannel = example.artist
        c.enabled = true
        if (c.quotes[0]) c.quotes[0].text = example.quote
        else c.quotes.push({ text: example.quote, style: { ...template.quote } })
      })}>Điền chữ mẫu</button>}
    </div>
    {meta.titleCard && <StyleEditor key={layer} layer={layer} style={selectedStyle(card, layer)} family={family ?? 'Segoe UI'}/>}
    <div className="type-heading"><strong>10 mẫu bố cục</strong><span>{meta.titleCard ? template.name : 'Chọn mẫu'}</span></div>
    <div className="type-gallery" role="group" aria-label="Mẫu bố cục chữ">
      {titleTemplates.map(item => <TemplateTile key={item.id} template={item} active={meta.titleCard?.templateId === item.id} />)}
    </div>
  </div>
}

type Position = Pick<TitleStyle, 'x' | 'y'>
function move(style: TitleStyle, dx: number, dy: number): Position {
  const round = (n: number) => Math.round(n * 100) / 100
  return {
    x: boxCenter(round(style.x + dx), style.width),
    y: boxCenter(round(style.y + dy), style.height),
  }
}

// Design preview only. With DX12 active, the DOM contains transparent handles,
// never a second copy of the rendered glyphs.
function DesignText({ style, text }: { style: TitleStyle; text: string }) {
  const ref = useRef<HTMLSpanElement>(null)
  useLayoutEffect(() => {
    const item = ref.current
    const box = item?.parentElement
    if (!item || !box) return
    const fit = () => {
      const frame = box.parentElement!
      const size = style.fontSizePx * Math.min(frame.clientWidth, frame.clientHeight) / 1080
      let low = 0, high = size
      for (let step = 0; step < 9; step++) {
        const px = step === 0 ? size : (low + high) / 2
        item.style.fontSize = px + 'px'
        if (item.scrollHeight <= box.clientHeight && item.scrollWidth <= box.clientWidth) {
          low = px
          if (!step) return
        } else high = px
      }
      item.style.fontSize = low + 'px'
    }
    fit()
    const observer = new ResizeObserver(fit)
    observer.observe(box)
    return () => observer.disconnect()
  }, [style, text])
  return <span ref={ref} style={{ fontFamily: style.fontFamily, fontWeight: style.weight,
    color: style.color, textAlign: style.align }}>{text}</span>
}

const arrows: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1],
}

function TitleHandle({ layer, text, style, editing, native }: {
  layer: TitleLayer; text: string; style: TitleStyle; editing: boolean; native: boolean
}) {
  const chosen = useSelection(s => s.layer === layer)
  const drag = useRef<{ id: number; x: number; y: number; bounds: DOMRect; frame: number } | null>(null)
  const [preview, setPreview] = useState<Position | null>(null)
  const { x, y } = preview ?? style
  function finishDrag(position?: Position) {
    if (!drag.current) return
    cancelAnimationFrame(drag.current.frame)
    drag.current = null
    setPreview(null)
    if (position && (position.x !== style.x || position.y !== style.y)) {
      editCard(c => Object.assign(selectedStyle(c, layer), position))
    } else {
      const current = useEditor.getState().project
      if (current) publish(current)
    }
  }
  useEffect(() => () => finishDrag(), [editing, layer])
  function dragTo(event: PointerEvent<HTMLDivElement>, end: boolean) {
    const active = drag.current
    if (!active || event.pointerId !== active.id) return
    const position = move(style, (event.clientX - active.x) * 100 / active.bounds.width,
      (event.clientY - active.y) * 100 / active.bounds.height)
    if (end) return finishDrag(position)
    setPreview(position)
    cancelAnimationFrame(active.frame)
    active.frame = requestAnimationFrame(() => {
      const original = useEditor.getState().project
      if (!original?.quickMetadata.titleCard) return
      const card = structuredClone(original.quickMetadata.titleCard)
      Object.assign(selectedStyle(card, layer), position)
      publish({ ...original, quickMetadata: { ...original.quickMetadata, titleCard: card } })
    })
  }
  return <div className="type-box" role={editing ? 'button' : undefined} tabIndex={editing ? 0 : undefined}
    aria-label={editing ? 'Di chuyển ' + layerName(layer) : undefined}
    aria-pressed={editing ? chosen : undefined}
    data-moving={!!preview}
    style={{
      left: boxCenter(x, style.width) + '%', top: boxCenter(y, style.height) + '%',
      width: style.width + '%', height: style.height + '%',
    }}
    onKeyDown={e => {
      if (!editing) return
      if (e.key === 'Escape') return finishDrag()
      if (e.key === ' ' || e.key === 'Enter') {
        e.preventDefault()
        return select(layer)
      }
      const arrow = arrows[e.key]
      if (!arrow || drag.current) return
      e.preventDefault()
      e.stopPropagation()
      select(layer)
      const step = e.shiftKey ? 1 : .1
      editCard(c => Object.assign(selectedStyle(c, layer), move(style, arrow[0] * step, arrow[1] * step)))
    }}
    onPointerDown={e => {
      if (!editing || !e.isPrimary || e.button !== 0) return
      e.currentTarget.setPointerCapture(e.pointerId)
      select(layer)
      drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY,
        bounds: e.currentTarget.parentElement!.getBoundingClientRect(), frame: 0 }
    }}
    onPointerMove={e => dragTo(e, false)}
    onPointerUp={e => dragTo(e, true)}
    onLostPointerCapture={() => finishDrag()} onPointerCancel={() => finishDrag()}>
    {!native && <DesignText style={style} text={text}/>}
  </div>
}

export function TitleOverlay({ editing, native }: { editing: boolean; native: boolean }) {
  const meta = useEditor(s => s.project?.quickMetadata)
  const card = meta?.titleCard
  if (!meta || !card?.enabled || (native && !editing)) return null
  const handle = (key: TitleLayer, text: string, style: TitleStyle) => text.trim() &&
    <TitleHandle key={key} layer={key} text={text} style={style} editing={editing} native={native}/>
  return <div className="type-overlay">
    {handle('title', meta.songTitle, card.title)}
    {handle('artist', meta.artistOrChannel, card.artist)}
    {card.quotes.map((quote, i) => handle(i, quote.text, quote.style))}
  </div>
}
