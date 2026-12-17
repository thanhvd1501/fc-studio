import type { BiquadBand } from './types/bindings'

export const MAX_EQ_BANDS = 16
export const EQ_BOUNDS = {
  frequencyHz: [20, 20_000],
  gainDb: [-18, 18],
  q: [0.15, 12],
} as const

type BandSpec = readonly [frequencyHz: number, gainDb: number, q: number]
type EqPreset = { id: string; name: string; description: string; curve: readonly BandSpec[] }

export const EQ_PRESETS: readonly EqPreset[] = [
  { id: 'vocal', name: 'Giọng hát rõ', description: 'Lùi vùng đục, đưa giọng hát ra trước mà vẫn giữ độ tự nhiên.', curve: [[270,-2.5,0.9],[1100,1,0.9],[3100,3,0.85],[9800,1.5,0.85]] },
  { id: 'podcast', name: 'Podcast rõ lời', description: 'Giảm tiếng ù và làm rõ phụ âm; hợp với giọng nói thu gần mic.', curve: [[85,-6,0.75],[340,-3,1.1],[2400,3.5,0.95],[7100,-1.8,1.65]] },
  { id: 'sub', name: 'Sub-bass sâu', description: 'Tăng lực dải rất trầm, bớt ù quanh 220 Hz.', curve: [[42,4.5,0.85],[95,2,1],[220,-2.5,0.9]] },
  { id: 'club', name: 'EDM / Club', description: 'Kick rõ, trung thấp gọn và thêm độ sáng cho hi-hat.', curve: [[68,4.5,0.9],[205,-2.8,0.9],[1100,-1.6,0.9],[8500,3,0.85]] },
  { id: 'rock', name: 'Rock sống động', description: 'Thêm lực cho trống và độ nét cho guitar, tránh đẩy quá nhiều tiếng xì.', curve: [[105,2.5,1.1],[430,-2,0.9],[1750,2.4,0.8],[4400,1.6,1.05]] },
  { id: 'acoustic', name: 'Acoustic tự nhiên', description: 'Giữ độ ấm của nhạc cụ, thêm một chút chi tiết ở dây đàn và hơi thở.', curve: [[175,1.6,0.9],[550,-1.5,1.05],[2900,1.4,0.95],[10500,2,0.8]] },
  { id: 'cinema', name: 'Điện ảnh ấm', description: 'Dải trầm đầy hơn, vùng chói dịu xuống cho nhạc nền và ambient.', curve: [[62,2,0.9],[190,2.3,0.85],[3050,-1.7,1.0],[9200,-1.4,0.8]] },
  { id: 'soft', name: 'Dịu treble', description: 'Làm mềm vùng gắt và tiếng xì trên bản thu hoặc tai nghe quá sáng.', curve: [[3200,-2.1,1.25],[6700,-3.8,1.55],[12500,-2.1,0.8]] },
  { id: 'clean', name: 'Khử âm đục', description: 'Cắt vùng lùng bùng và âm hộp; không đẩy bass hay treble lên.', curve: [[145,-2.2,1.1],[295,-3.7,0.85],[660,-1.8,1.2]] },
  { id: 'lofi', name: 'Lo-fi mềm', description: 'Bo nhẹ hai đầu dải tần, giữ phần trung ấm và gần.', curve: [[40,-4.5,0.6],[230,2.2,0.9],[3300,-2.5,0.85],[11000,-6,0.65]] },
]

export const presetBands = (preset: EqPreset): BiquadBand[] =>
  preset.curve.map(([frequencyHz, gainDb, q]) => ({ frequencyHz, gainDb, q, enabled: true }))

export function matchingPreset(bands: readonly BiquadBand[]): string {
  return EQ_PRESETS.find(({ curve }) => curve.length === bands.length && curve.every(([hz, db, q], i) => {
    const band = bands[i]
    return band?.enabled && band.frequencyHz === hz && Math.abs((band.gainDb ?? 0) - db) < 1e-4 && Math.abs((band.q ?? 0) - q) < 1e-4
  }))?.id ?? ''
}

// Evaluate the same peaking biquad transfer function as audio-engine at its
// canonical 48 kHz. Summing the bands in dB is equivalent to cascading them.
export function responseDb(bands: readonly BiquadBand[], hz: number): number {
  const w = 2 * Math.PI * hz / 48_000
  const c = Math.cos(w), s = Math.sin(w), c2 = Math.cos(2*w), s2 = Math.sin(2*w)
  return bands.reduce((db, band) => {
    if (!band.enabled || !band.gainDb || !band.frequencyHz || !band.q) return db
    const w0 = 2 * Math.PI * band.frequencyHz / 48_000
    const amplitude = 10 ** (band.gainDb / 40)
    const alpha = Math.sin(w0) / (2 * band.q)
    const b1 = -2 * Math.cos(w0)
    const power = (k: number) => (1 + k + b1*c + (1-k)*c2) ** 2 + (b1*s + (1-k)*s2) ** 2
    const gain = 10 * Math.log10(power(alpha*amplitude) / power(alpha/amplitude))
    return Number.isFinite(gain) ? db + gain : db
  }, 0)
}

