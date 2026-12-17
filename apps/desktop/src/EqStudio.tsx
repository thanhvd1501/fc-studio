import { useState, type KeyboardEvent } from 'react'
import { Icon } from './EditorUI'
import { EQ_BOUNDS, EQ_PRESET_GROUPS, EQ_PRESETS, MAX_EQ_BANDS, matchingPreset, presetBands, responseDb } from './eq-presets'
import { useEditor } from './stores/editor'
import type { AudioSettings_Serialize as Settings, BiquadBand } from './types/bindings'
import './eq-studio.css'

type Parameter = keyof typeof EQ_BOUNDS
type Draft = { field: Parameter; value: number }
const defaults = { frequencyHz: 1000, gainDb: 0, q: 1 }
const edit = (change: (settings: Settings) => void) => useEditor.getState().edit(p => change(p.audioSettings))
const fieldSpecs: { field: Parameter; title: string; unit: string; step: number }[] = [
  { field: 'frequencyHz', title: 'Tần số', unit: 'Hz', step: 1 },
  { field: 'gainDb', title: 'Mức tăng / cắt', unit: 'dB', step: 0.1 },
  { field: 'q', title: 'Độ rộng (Q)', unit: '', step: 0.01 },
]
const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))
const round = (value: number) => Number(value.toFixed(2))
const signed = (value: number) => (value > 0 ? '+' : '') + round(value)
const frequencyLabel = (hz: number) => hz >= 1000 ? round(hz / 1000) + ' kHz' : round(hz) + ' Hz'
const colors = ['#6aece4','#bdadff','#ffb58e','#fc88b2','#a5e884','#85bbff']
const ticks = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000]
const dbTicks = [18, 9, 0, -9, -18]
const x = (hz: number) => 32 + 255 * Math.log10(clamp(hz, 20, 20_000) / 20) / 3
const y = (db: number) => 8 + (18 - clamp(db, -18, 18)) / 36 * 104
const curveSamples = Array.from({ length: 241 }, (_, i) => 20 * 10 ** (3 * i / 240))

function ResponseGraph({ bands, active, enabled }: { bands: BiquadBand[]; active: number; enabled: boolean }) {
  const curve = curveSamples.map((hz, i) => `${i === 0 ? 'M' : 'L'}${x(hz).toFixed(2)} ${y(responseDb(bands, hz)).toFixed(2)}`).join(' ')
  return <figure className="eq-figure" data-bypass={!enabled}>
    <figcaption><span>ĐÁP TUYẾN TẦN SỐ</span><span>{enabled ? 'dB' : 'BYPASS'}</span></figcaption>
    <svg role="img" aria-label="Đồ thị đáp tuyến EQ theo tần số logarit" viewBox="0 0 300 132">
      {ticks.map((hz, i) => <g key={hz}><path d={`M${x(hz)} 8V112`} className="eq-grid-line"/>
        {[0,2,5,8].includes(i) && <text x={x(hz)} y={127} textAnchor="middle">{hz >= 1000 ? (hz/1000)+'k' : hz}</text>}
      </g>)}
      {dbTicks.map(db => <g key={db}><path d={`M32 ${y(db)}H287`} className={db === 0 ? 'eq-zero-line' : 'eq-grid-line'}/>
        <text x={26} y={y(db)+3.3} textAnchor="end">{signed(db)}</text>
      </g>)}
      <path d={`${curve} L287 ${y(0)} H32 Z`} className="eq-curve-fill"/>
      <path data-testid="eq-response" d={curve} className="eq-curve-line"/>
      {bands.map((b, i) => <g key={i} opacity={b.enabled ? 1 : 0.38}>
        <circle cx={x(b.frequencyHz ?? defaults.frequencyHz)} cy={y(b.gainDb ?? defaults.gainDb)} r={i===active ? 5.5 : 3.5} fill="#11151c" stroke={colors[i%colors.length]} strokeWidth={i===active ? 2 : 1.4}>
          <title>Dải {i+1}: {frequencyLabel(b.frequencyHz ?? defaults.frequencyHz)} · {signed(b.gainDb ?? defaults.gainDb)} dB</title>
        </circle>
      </g>)}
    </svg>
  </figure>
}

function ParameterControl({ field, title, unit, step, value, onDraft, onCommit }: {
  field: Parameter; title: string; unit: string; step: number; value: number
  onDraft: (value: number | null) => void; onCommit: (value: number) => void
}) {
  const [input, setInput] = useState<string | null>(null)
  const [sliding, setSliding] = useState<number | null>(null)
  const [min, max] = EQ_BOUNDS[field]
  const isHz = field === 'frequencyHz'
  const current = sliding ?? (input !== null && input.trim() !== '' && Number.isFinite(Number(input))
    ? clamp(Number(input), min, max) : value)
  const inputLabel = [title, unit].filter(Boolean).join(' ')
  const toSlider = (n: number) => isHz ? Math.log(clamp(n, min, max)) : clamp(n, min, max)
  const fromSlider = (n: string) => isHz ? Math.round(clamp(Math.exp(Number(n)), min, max)) : round(Number(n))
  const finishNumber = () => {
    if (input !== null && input.trim() !== '' && Number.isFinite(Number(input))) {
      const n = round(clamp(Number(input), min, max))
      onCommit(isHz ? Math.round(n) : n)
    }
    setInput(null)
    onDraft(null)
  }
  const finishSlider = () => {
    if (sliding !== null) onCommit(sliding)
    setSliding(null)
    onDraft(null)
  }
  const keyNumber = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') { event.preventDefault(); event.currentTarget.blur() }
    if (event.key === 'Escape') {
      // Drop the edit without triggering the blur commit.
      event.preventDefault(); setInput(null); onDraft(null)
    }
  }
  return <div className="eq-parameter">
    <label><span>{title}{unit && <small> · {unit}</small>}</span>
      <input type="number" aria-label={inputLabel} min={min} max={max} step={step} value={input ?? round(sliding ?? value)}
        onChange={e => {
          const str=e.target.value
          setInput(str)
          const n=Number(str)
          onDraft(str.trim() !== '' && Number.isFinite(n) ? clamp(n, min, max) : null)
        }}
        onBlur={finishNumber} onKeyDown={keyNumber}/>
    </label>
    <input type="range" aria-label={title+' – thanh chỉnh'} aria-valuetext={round(current)+(unit ? ' '+unit : '')}
      min={toSlider(min)} max={toSlider(max)} step={isHz ? 'any' : step} value={toSlider(current)}
      onChange={e => { const n=fromSlider(e.target.value); setSliding(n); onDraft(n) }}
      onPointerUp={finishSlider} onKeyUp={finishSlider} onBlur={finishSlider}
      onPointerCancel={() => { setSliding(null); onDraft(null) }}/>
  </div>
}

export function EqStudio() {
  const settings = useEditor(s => s.project?.audioSettings)
  const [selected, select] = useState(0)
  const [draft, setDraft] = useState<Draft | null>(null)
  if (!settings) return <section id="eq-studio" className="eq-studio"><h2>Cân bằng âm thanh</h2><p>Đang mở dự án…</p></section>
  const bands = settings.eqBands
  const index = Math.min(selected, Math.max(0, bands.length-1))
  const band = bands[index]
  const preview = draft && band ? bands.map((b,i) => i===index ? {...b,[draft.field]:draft.value} : b) : bands
  const currentPreset = matchingPreset(bands)
  const preset = EQ_PRESETS.find(p => p.id === currentPreset)
  const updateBand = (change: Partial<BiquadBand>) => {
    const original = useEditor.getState().project?.audioSettings.eqBands[index]
    if (!original || Object.entries(change).every(([key,value]) => original[key as keyof BiquadBand] === value)) return
    edit(audio => { const b=audio.eqBands[index]; if (b) Object.assign(b, change) })
  }
  const newBand = () => {
    if (bands.length >= MAX_EQ_BANDS) return
    const frequencyHz = [1000, 100, 300, 3200, 9000, 60, 620, 5500].find(hz => !bands.some(b => b.frequencyHz === hz)) ?? 1000
    setDraft(null)
    select(bands.length)
    edit(audio => { audio.eqBands.push({ frequencyHz, gainDb: 0, q: 1, enabled: true }); audio.eqEnabled = true })
  }
  const choosePreset = (id: string) => {
    const p = EQ_PRESETS.find(p => p.id === id)
    if (!p) return
    setDraft(null)
    select(0)
    edit(audio => { audio.eqBands = presetBands(p); audio.eqEnabled = true })
  }
  return <section id="eq-studio" className="eq-studio" aria-labelledby="eq-heading">
    <header className="eq-header">
      <div className="eq-title"><Icon name="sliders"/><h2 id="eq-heading">Cân bằng âm thanh</h2></div>
      <button type="button" className="eq-bypass" aria-pressed={settings.eqEnabled} aria-label="Bật EQ"
        title="Bật / tắt bộ lọc để so sánh A/B; giữ nguyên các dải"
        onClick={() => edit(audio => {audio.eqEnabled = !audio.eqEnabled})}>
        <i aria-hidden="true"/>{settings.eqEnabled ? 'EQ bật' : 'Bypass'}
      </button>
    </header>
    <ResponseGraph bands={preview} active={band ? index : -1} enabled={settings.eqEnabled}/>
    <label className="eq-select"><span>Mẫu EQ</span>
      <select value={currentPreset} onChange={e => choosePreset(e.target.value)}>
        <option value="" disabled>{bands.length ? 'Tùy chỉnh' : `Chọn 1 trong ${EQ_PRESETS.length} mẫu EQ…`}</option>
        {EQ_PRESET_GROUPS.map(group => <optgroup key={group.label} label={group.label}>
          {group.presets.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
        </optgroup>)}
      </select>
    </label>
    <p className="eq-help">{preset?.description ?? 'Chọn mẫu làm điểm xuất phát hoặc thêm dải và tự chỉnh.'}</p>
    <label className="eq-select"><span>Áp dụng cho</span>
      <select value={settings.eqMode} onChange={e => {
        const mode=e.target.value as Settings['eqMode']
        edit(audio => {audio.eqMode=mode})
      }}>
        <option value="global">Âm thanh và phổ nhạc</option>
        <option value="track">Chỉ phổ nhạc</option>
        {settings.eqMode === 'master' && <option value="master">Âm thanh và phổ nhạc (Master cũ)</option>}
      </select>
    </label>
    <p className="eq-help">{settings.eqMode === 'track' ? 'Thay đổi hình phổ trong preview và bản xuất, giữ tiếng gốc.' : 'Nghe khi phát nhạc, duy trì cùng thiết lập khi xuất video.'}</p>
    <div className="eq-section-line"><strong>Dải tần <small>{bands.length}/{MAX_EQ_BANDS}</small></strong>
      <button type="button" onClick={newBand} disabled={bands.length >= MAX_EQ_BANDS}><Icon name="plus" size={13}/>Thêm dải</button>
    </div>
    {bands.length !== 0 && <div className="eq-band-list" aria-label="Chọn dải tần">
      {bands.map((b, i) => <button type="button" key={i} className={b.enabled ? undefined : 'eq-band-off'}
        aria-pressed={i===index} aria-label={`Dải ${i+1}: ${frequencyLabel(b.frequencyHz ?? defaults.frequencyHz)}`}
        onClick={() => {setDraft(null);select(i)}}>
        <span className="eq-band-chip" style={{color:colors[i%colors.length]}}>{i+1}</span><span>{frequencyLabel(b.frequencyHz ?? defaults.frequencyHz)}</span>
      </button>)}
    </div>}
    {band && <div className="eq-band" key={index}>
      <div className="eq-section-line"><label className="eq-band-toggle">
        <input type="checkbox" checked={band.enabled} onChange={e => updateBand({enabled:e.target.checked})}/>Dải {index+1} hoạt động
      </label><button type="button" className="eq-remove" aria-label={`Xóa dải ${index+1}`} title="Xóa dải" onClick={() => {
        setDraft(null); select(Math.min(index,Math.max(0,bands.length-2))); edit(audio => { audio.eqBands.splice(index,1) })
      }}><Icon name="trash" size={15}/></button></div>
      {fieldSpecs.map(spec => <ParameterControl key={spec.field} {...spec} value={band[spec.field] ?? defaults[spec.field]}
        onDraft={value => setDraft(value === null ? null : {field:spec.field,value})}
        onCommit={value => updateBand({[spec.field]:value})}/>)}
      <p className="eq-help">Q thấp chỉnh vùng rộng; Q cao tập trung vào một tần số hẹp. Nên tăng nhẹ để tránh vỡ tiếng.</p>
      <button type="button" className="eq-flat" disabled={!bands.some(b => b.gainDb !== 0)}
        onClick={() => edit(audio => audio.eqBands.forEach(b => {b.gainDb=0}))}>Đưa tất cả về 0 dB</button>
    </div>}
    {!settings.track && <p className="eq-notice">Chưa có bài nhạc. Thêm nhạc ở mục Âm thanh để nghe thử EQ.</p>}
  </section>
}

