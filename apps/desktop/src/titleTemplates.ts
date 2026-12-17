import type { QuickMetadata_Serialize, TitleAlign, TitleCard, TitleStyle as StoredStyle } from './types/bindings'

// Specta allows null for non-finite floats, but Project::validate requires
// finite coordinates/size. Narrow once at the boundary for layout arithmetic.
export type TitleStyle = { [K in keyof StoredStyle]: NonNullable<StoredStyle[K]> }
export type TitleLayer = 'title' | 'artist' | number
export type TitleTemplate = {
  title: TitleStyle
  artist: TitleStyle
  id: string
  name: string
  quote: TitleStyle
}

// Coordinates reference the visible frame, not the desktop or the media crop.
function box(x: number, y: number, width: number, height: number, fontSizePx: number,
  weight: number, color: string, fontFamily = 'Segoe UI', align: TitleAlign = 'center'): TitleStyle {
  return { x, y, width, height, fontSizePx, weight, color, fontFamily, align }
}

const silk = 'Georgia', display = 'Arial', mono = 'Consolas', sans = 'Segoe UI'
export const titleTemplates: TitleTemplate[] = [
  {
    id: 'lotus', name: 'Tâm sen',
    title: box(50, 48.3, 17, 9, 61, 700, '#F1FCFF'),
    artist: box(50, 40.9, 14.5, 5, 33, 600, '#95EBF5'),
    quote: box(50, 57.4, 15, 8, 32, 400, '#D9EDFF', silk),
  },
  {
    id: 'ivory', name: 'Ngà trăng',
    title: box(50, 45, 16, 11, 76, 400, '#FFF4DB', silk),
    artist: box(50, 54, 16, 5.5, 36, 600, '#FFCD92'),
    quote: box(50, 88, 54, 10, 36, 400, '#FFEFDC', silk),
  },
  {
    id: 'afterglow', name: 'Dư âm',
    title: box(50, 50.6, 17, 11, 76, 700, '#FFD4EF', display),
    artist: box(50, 59.5, 14, 5.8, 35, 400, '#CBBEFF', mono),
    quote: box(50, 41, 14, 7, 30, 400, '#FFE5F1'),
  },
  {
    id: 'vinyl', name: 'Đĩa than',
    title: box(20, 77, 30, 11, 79, 700, '#FFF5E6', silk, 'left'),
    artist: box(20, 86.5, 30, 6, 40, 600, '#FFA980', sans, 'left'),
    quote: box(79, 85, 32, 11, 38, 400, '#FFE5C9', silk, 'right'),
  },
  {
    id: 'coast', name: 'Bờ xa',
    title: box(18.5, 49.5, 27, 15, 94, 700, '#F4FFFA', sans, 'left'),
    artist: box(18.5, 38, 27, 6, 40, 400, '#68E5CB', mono, 'left'),
    quote: box(18.5, 64, 27, 12, 36, 400, '#CDF2ED', sans, 'left'),
  },
  {
    id: 'cinema', name: 'Điện ảnh',
    title: box(50, 82.6, 56, 11, 78, 600, '#FFF5DA', silk),
    artist: box(50, 91.6, 40, 6, 38, 400, '#FFD183', mono),
    quote: box(50, 10.5, 55, 11, 40, 400, '#FFF4CD', silk),
  },
  {
    id: 'echo', name: 'Hồi âm',
    title: box(18, 48.5, 26, 15, 94, 700, '#FFF3FE', display, 'right'),
    artist: box(18, 60.5, 26, 7, 45, 400, '#ED9DFF', mono, 'right'),
    quote: box(82, 50, 26, 18, 51, 400, '#E2CEFF', silk, 'left'),
  },
  {
    id: 'chapter', name: 'Chương mới',
    title: box(27, 14, 44, 14, 96, 700, '#F4FAFF', display, 'left'),
    artist: box(27, 25, 44, 6.5, 42, 600, '#86BCFF', sans, 'left'),
    quote: box(27, 85, 44, 12, 42, 400, '#CDDDFF', silk, 'left'),
  },
  {
    id: 'twilight', name: 'Chạng vạng',
    title: box(81, 54.5, 27, 14, 95, 400, '#FFE7EE', silk, 'right'),
    artist: box(81, 43, 27, 7, 44, 700, '#FFA4BD', sans, 'right'),
    quote: box(81, 69, 27, 13, 40, 400, '#FFD9DC', sans, 'right'),
  },
  {
    id: 'frequency', name: 'Tần số',
    title: box(50, 13, 51, 13, 92, 700, '#D6F5FF', mono),
    artist: box(50, 24, 34, 7, 42, 600, '#77ECE5'),
    quote: box(50, 51, 15, 19, 46, 400, '#E1FBFF', silk),
  },
]

export function selectedStyle(card: TitleCard, key: TitleLayer): TitleStyle {
  return (typeof key === 'number' ? card.quotes[key]?.style ?? card.title : card[key]) as TitleStyle
}

export function boxCenter(value: number, extent: number) {
  return Math.max(extent / 2, Math.min(100 - extent / 2, value))
}

// New quotes follow the first one without hiding a name or an earlier quote.
export function nextQuoteStyle(card: TitleCard, base: TitleStyle): TitleStyle {
  const occupied = [card.title, card.artist, ...card.quotes.map(q => q.style)] as TitleStyle[]
  const candidate = { ...base }
  if (!card.quotes.length) return candidate
  for (const x of [base.x, 50, 25, 75]) {
    candidate.x = boxCenter(x, base.width)
    for (let step = 1; step <= 10; step++) {
      for (const sign of [1, -1]) {
        candidate.y = boxCenter(base.y + step * sign * (base.height + 1), base.height)
        if (occupied.every(rect =>
          Math.abs(rect.x - candidate.x) * 2 >= rect.width + base.width ||
          Math.abs(rect.y - candidate.y) * 2 >= rect.height + base.height)) return candidate
      }
    }
  }
  return candidate
}

export function applyTemplate(template: TitleTemplate, current?: TitleCard | null) {
  const card: TitleCard = {
    enabled: true, templateId: template.id,
    title: { ...template.title }, artist: { ...template.artist }, quotes: [],
  }
  const quotes = current?.quotes ?? [{ text: '' }]
  for (const { text } of quotes) card.quotes.push({ text, style: nextQuoteStyle(card, template.quote) })
  return card
}

export function hasCardText(meta: QuickMetadata_Serialize) {
  if (!meta.titleCard) return !!meta.songTitle
  return meta.titleCard.enabled && !!(meta.songTitle.trim() || meta.artistOrChannel.trim()
    || meta.titleCard.quotes.some(q => q.text.trim()))
}
