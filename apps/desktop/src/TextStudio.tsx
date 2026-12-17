import { useEffect, useId, useState, type ReactNode } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import textPresets from '../../../assets/presets/text.json'
import { TitleCards } from './TitleCards'
import { isDjConsoleOpen } from './dj-console-session'
import { useEditor } from './stores/editor'
import { commands, type FontEntry, type LyricAnimation, type LyricDocument_Serialize, type LyricFormat, type LyricLine, type TitleLayout } from './types/bindings'

const tabs = ['Cử động', 'Lớp phủ', 'Phông chữ', 'Phong cách', 'LRC', 'Thời gian'] as const
const phases = [
  { name: 'Đi vào (In)', key: 'inAnimation', duration: 'inMs' },
  { name: 'Đi ra (Out)', key: 'outAnimation', duration: 'outMs' },
  { name: 'Vòng lặp (Loop)', key: 'loopAnimation', duration: 'loopMs' },
] as const
const animations: LyricAnimation[] = ['none', 'fade', 'slide', 'scale', 'typewriter', 'wave', 'glow']
const layouts: Record<TitleLayout, string> = {
  center: 'Giữa', topLeft: 'Trên trái', topCenter: 'Trên giữa', topRight: 'Trên phải',
  bottomLeft: 'Dưới trái', bottomRight: 'Dưới phải',
}
const formats: Record<LyricFormat, string> = {
  lrc: 'LRC theo dòng', enhancedLrc: 'Enhanced LRC (từng từ)', srt: 'SRT', plainText: 'Văn bản',
}

function SelectField({ label, value, onChange, children }: {
  label: string; value: string; onChange: (value: string) => void; children: ReactNode
}) {
  const id = useId()
  return <div className="text-field">
    <label htmlFor={id}>{label}</label>
    <select id={id} value={value} onChange={event => onChange(event.target.value)}>{children}</select>
  </div>
}

type EditLyrics = (change: (lyrics: LyricDocument_Serialize) => void) => void

function Motion({ lyrics, edit }: { lyrics: LyricDocument_Serialize; edit: EditLyrics }) {
  return <>
    {phases.map(phase => <fieldset key={phase.key}>
      <legend>{phase.name}</legend>
      <SelectField label="Hoạt họa" value={lyrics.animation[phase.key]}
        onChange={value => edit(doc => { doc.animation[phase.key] = value as LyricAnimation })}>
        {animations.map(name => <option key={name}>{name}</option>)}
      </SelectField>
      <label>Thời lượng (giây)
        <input type="number" min={phase.duration === 'loopMs' ? 0.01 : 0} max="30" step="0.01"
          value={lyrics.settings[phase.duration] / 1000}
          onChange={event => {
            const ms = Math.round(event.target.valueAsNumber * 1000)
            if (Number.isFinite(ms) && ms >= (phase.duration === 'loopMs' ? 10 : 0) && ms <= 30000)
              edit(doc => { doc.settings[phase.duration] = ms })
          }} />
      </label>
    </fieldset>)}
    <SelectField label="Đồng bộ" value={lyrics.settings.beatSync ? 'beat' : 'fixed'}
      onChange={value => edit(doc => { doc.settings.beatSync = value === 'beat' })}>
      <option value="fixed">Tốc độ cố định</option>
      <option value="beat">Nhịp độ (Beat-sync)</option>
    </SelectField>
  </>
}

function Fonts({ lyrics, edit, hasTitle }: { lyrics: LyricDocument_Serialize; edit: EditLyrics; hasTitle: boolean }) {
  const [fonts, setFonts] = useState<FontEntry[]>([])
  const [group, setGroup] = useState('Tất cả')
  const [path, setPath] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  // Project snapshots clone arrays on every edit. Reload the catalog only for path changes.
  const fontPaths = JSON.stringify(lyrics.settings.fontFiles ?? [])
  useEffect(() => {
    if (!isTauri()) return
    let active = true
    commands.textFonts(JSON.parse(fontPaths)).then(result => {
      if (!active) return
      if (result.status === 'ok') setFonts(result.data)
      else setError(result.error.message)
    }).catch(cause => { if (active) setError(String(cause)) })
    return () => { active = false }
  }, [fontPaths])

  useEffect(() => {
    if (!isTauri()) return
    let active = true
    const listener = getCurrentWebview().onDragDropEvent(event => {
      if (active && event.payload.type === 'drop' && !isDjConsoleOpen()) {
        const dropped = event.payload.paths.find(file => /\.(ttf|otf)$/i.test(file))
        if (dropped) setPath(dropped)
      }
    }).catch(cause => { if (active) setError(String(cause)) })
    return () => { active = false; void listener.then(unlisten => unlisten?.()) }
  }, [])

  async function importFont() {
    setBusy(true)
    try {
      // Windows "Copy as path" surrounds filenames with double quotes.
      let file = path.trim().replace(/^"(.+)"$/, '$1')
      if (!file) {
        const selected = await commands.chooseFontFile()
        if (selected.status === 'error') throw Error(selected.error.message)
        if (!selected.data) return
        file = selected.data
      }
      const result = await commands.textImportFont(file)
      if (result.status === 'error') throw Error(result.error.message)
      const family = result.data[0]?.family
      if (!family) throw Error('Phông chữ không có tên họ phông.')
      setFonts(previous => {
        const entries = new Map(previous.map(entry => [entry.family, entry]))
        for (const entry of result.data) entries.set(entry.family, entry)
        return [...entries.values()].sort((a, b) => a.family.localeCompare(b.family))
      })
      edit(doc => {
        doc.settings.fontFiles ??= []
        if (!doc.settings.fontFiles.includes(file)) doc.settings.fontFiles.push(file)
        doc.textMaterial.fontFamily = family
      })
      setGroup('Tất cả')
      setPath('')
      setError('')
    } catch (cause) { setError(String(cause)) }
    finally { setBusy(false) }
  }

  const current = lyrics.textMaterial.fontFamily
  const unavailable = fonts.length > 0 && !fonts.some(font => font.family === current)
  const fallback = unavailable && ['Segoe UI', 'Arial', 'DejaVu Sans']
    .find(name => fonts.some(font => font.family === name))
  const fontSize = lyrics.textMaterial.fontSizePx ?? 64
  return <>
    <SelectField label="Nhóm" value={group} onChange={setGroup}>
      {['Tất cả', 'Sans', 'Serif', 'Display', 'Script', 'Mono'].map(name => <option key={name}>{name}</option>)}
    </SelectField>
    <SelectField label="Phông chữ" value={current} onChange={value => edit(doc => { doc.textMaterial.fontFamily = value })}>
      {(!fonts.some(font => font.family === current && (group === 'Tất cả' || font.category === group))) &&
        <option value={current}>{fallback ? fallback + ' (thay cho ' + current + ')' : current}</option>}
      {fonts.filter(font => group === 'Tất cả' || font.category === group)
        .map(font => <option key={font.family} value={font.family}>{font.family}</option>)}
    </SelectField>
    {unavailable && <p role="status">Không tìm thấy {current}. Chọn phông khác hoặc nhập tệp phông chữ.</p>}
    <label>Cỡ chữ (px)<input key={fontSize} type="number" min="8" max="512" defaultValue={fontSize}
      onBlur={event => {
        const input = event.currentTarget
        const size = input.valueAsNumber
        if (!(size >= 8 && size <= 512)) input.value = String(fontSize)
        else if (size !== fontSize) edit(doc => { doc.textMaterial.fontSizePx = size })
      }}
      onKeyDown={event => { if (event.key === 'Enter') event.currentTarget.blur() }} /></label>
    {!hasTitle && !lyrics.lines.length && <p>Nhập đầu đề hoặc lời bài hát để xem phông chữ.</p>}
    {(hasTitle || lyrics.lines.length > 0) && lyrics.settings.inMs > 0 && lyrics.animation.inAnimation !== 'none' &&
      <p>Phát hoặc kéo qua đoạn chữ xuất hiện để xem phông chữ.</p>}
    <label>Đường dẫn .ttf / .otf<input value={path} placeholder="Kéo thả tệp hoặc dán đường dẫn"
      onChange={event => setPath(event.target.value)} /></label>
    <button disabled={busy || !isTauri()} onClick={importFont}>{path.trim() ? 'Nhập phông chữ' : 'Chọn tệp phông chữ…'}</button>
    {error && <p role="alert">{error}</p>}
  </>
}

function Milliseconds({ label, value, min, max, onChange }: {
  label: string; value: number; min: number; max: number; onChange: (time: number) => void
}) {
  return <label>{label}<input key={value} type="number" min={min} max={max} step={1} defaultValue={value}
    onBlur={event => {
      const input = event.currentTarget
      if (!input.validity.valid || !Number.isInteger(input.valueAsNumber)) {
        input.value = String(value)
        return
      }
      if (input.valueAsNumber !== value) onChange(input.valueAsNumber)
    }}
    onKeyDown={event => { if (event.key === 'Enter') event.currentTarget.blur() }} /></label>
}

function CueTiming({ line, index, edit }: { line: LyricLine; index: number; edit: EditLyrics }) {
  const update = (change: (line: LyricLine) => void) => edit(doc => {
    const cue = doc.lines.find(cue => cue.id === line.id)
    if (cue) change(cue)
  })
  return <fieldset>
    <legend>Dòng {index + 1}</legend>
    <textarea aria-label={`Lời dòng ${index + 1}`} value={line.text} rows={2} onChange={event => {
      const text = event.target.value
      update(cue => { cue.text = text; cue.words = [] })
    }} />
    <Milliseconds label="Bắt đầu (ms)" value={line.startMs} min={0}
      max={line.words[0]?.startMs ?? line.endMs - 1} onChange={time => update(cue => { cue.startMs = time })} />
    <Milliseconds label="Kết thúc (ms)" value={line.endMs}
      min={line.words.at(-1)?.endMs ?? line.startMs + 1} max={4294967295}
      onChange={time => update(cue => { cue.endMs = time })} />
    {line.words.map((word, j) => <fieldset key={j}>
      <legend>Từ {j + 1} · {word.text}</legend>
      <Milliseconds label="Bắt đầu từ (ms)" value={word.startMs}
        min={line.words[j - 1]?.endMs ?? line.startMs} max={word.endMs - 1}
        onChange={time => update(cue => { const w = cue.words[j]; if (w) w.startMs = time })} />
      <Milliseconds label="Kết thúc từ (ms)" value={word.endMs}
        min={word.startMs + 1} max={line.words[j + 1]?.startMs ?? line.endMs}
        onChange={time => update(cue => { const w = cue.words[j]; if (w) w.endMs = time })} />
    </fieldset>)}
  </fieldset>
}

export function TextStudio() {
  const project = useEditor(state => state.project)
  const edit = useEditor(state => state.edit)
  const [tab, setTab] = useState<typeof tabs[number]>('Cử động')
  const [category, setCategory] = useState('all')
  const [source, setSource] = useState(project?.lyricDocument.source ?? '')
  const [format, setFormat] = useState<LyricFormat>(project?.lyricDocument.sourceFormat ?? 'enhancedLrc')
  const [error, setError] = useState('')
  if (!project) return null
  const lyrics = project.lyricDocument
  const editLyrics: EditLyrics = change => edit(draft => change(draft.lyricDocument))

  async function parse() {
    try {
      const result = await commands.textParse(source, format)
      if (result.status === 'error') throw Error(result.error.message)
      edit(draft => {
        const doc = draft.lyricDocument
        const main = draft.compositions.find(c => c.id === draft.mainCompositionId)
        if (main) {
          for (const line of result.data.lines) main.durationMs = Math.max(main.durationMs, line.endMs)
        }
        doc.lines = result.data.lines
        doc.sourceFormat = result.data.sourceFormat
        doc.source = source
        if (format === 'srt') doc.settings.karaoke = false
      })
      setError('')
    } catch (cause) { setError(String(cause)) }
  }

  async function readFile(file: File) {
    try {
      const text = await file.text()
      setSource(text)
      const name = file.name.toLowerCase()
      setFormat(name.endsWith('.srt') ? 'srt' : name.endsWith('.txt') ? 'plainText'
        : /<\d+:\d+/.test(text) ? 'enhancedLrc' : 'lrc')
      setError('')
    } catch (cause) { setError(String(cause)) }
  }

  async function download() {
    try {
      const result = await commands.textSerialize(lyrics, format)
      if (result.status === 'error') throw Error(result.error.message)
      const link = document.createElement('a')
      const url = URL.createObjectURL(new Blob([result.data], { type: 'text/plain;charset=utf-8' }))
      link.href = url
      link.download = format === 'srt' ? 'lyrics.srt' : format === 'plainText' ? 'lyrics.txt' : 'lyrics.lrc'
      link.click()
      setTimeout(() => URL.revokeObjectURL(url), 1000)
      setError('')
    } catch (cause) { setError(String(cause)) }
  }

  return <section className="text-studio">
    <TitleCards/>
    <strong className="type-divider">{project.quickMetadata.titleCard ? 'Lời bài hát & karaoke' : 'Đầu đề cổ điển & karaoke'}</strong>
    {!project.quickMetadata.titleCard && <label>Đầu đề cổ điển<input value={project.quickMetadata.songTitle}
      onChange={event => edit(draft => { draft.quickMetadata.songTitle = event.target.value })} /></label>}
    {!project.quickMetadata.titleCard && <SelectField label="Bố cục" value={project.quickMetadata.titleLayout}
      onChange={value => edit(draft => { draft.quickMetadata.titleLayout = value as TitleLayout })}>
      {Object.entries(layouts).map(([value, name]) => <option key={value} value={value}>{name}</option>)}
    </SelectField>}
    <nav aria-label="Công cụ Đầu đề">{tabs.map(name =>
      <button key={name} aria-pressed={tab === name} onClick={() => setTab(name)}>{name}</button>)}</nav>
    <SelectField label="Chế độ" value={lyrics.settings.karaoke ? 'karaoke' : 'subtitle'}
      onChange={value => editLyrics(doc => { doc.settings.karaoke = value === 'karaoke' })}>
      <option value="subtitle">Phụ đề video</option><option value="karaoke">Karaoke</option>
    </SelectField>
    {tab === 'Cử động' && <Motion lyrics={lyrics} edit={editLyrics} />}
    {tab === 'Lớp phủ' && <>
      <label>Màu chữ<input type="color" value={lyrics.textMaterial.color} onChange={event => {
        const color = event.target.value
        editLyrics(doc => { doc.textMaterial.color = color })
      }} /></label>
      <label>Ánh sáng<input type="range" min="0" max="3" step="0.05" value={lyrics.textMaterial.glowIntensity ?? 0}
        onChange={event => { const value = event.target.valueAsNumber; editLyrics(doc => { doc.textMaterial.glowIntensity = value }) }} /></label>
    </>}
    {tab === 'Phông chữ' && <Fonts lyrics={lyrics} edit={editLyrics} hasTitle={Boolean(project.quickMetadata.songTitle.trim())} />}
    {tab === 'Phong cách' && <>
      <SelectField label="Danh mục" value={category} onChange={setCategory}>
        <option value="all">Tất cả</option><option value="lux">4K sang trọng</option>
      </SelectField>
      <div className="text-presets">{textPresets.filter(preset => category === 'all' || preset.category === category)
        .map(preset => <button key={preset.id} aria-pressed={lyrics.settings.preset === preset.id}
          onClick={() => editLyrics(doc => { doc.settings.preset = preset.id })}>{preset.name}</button>)}</div>
    </>}
    {tab === 'LRC' && <>
      <SelectField label="Định dạng" value={format} onChange={value => setFormat(value as LyricFormat)}>
        {Object.entries(formats).map(([value, name]) => <option key={value} value={value}>{name}</option>)}
      </SelectField>
      <input aria-label="Nhập lời bài hát" type="file" accept=".lrc,.srt,.txt"
        onChange={event => { const file = event.target.files?.[0]; if (file) void readFile(file) }} />
      <textarea aria-label="Nội dung lời bài hát" rows={10} value={source} onChange={event => setSource(event.target.value)} />
      <button onClick={parse}>Áp dụng lời</button><button onClick={download}>Xuất lời</button>
      {error && <p role="alert">{error}</p>}
    </>}
    {tab === 'Thời gian' && (lyrics.lines.length
      ? lyrics.lines.map((line, index) => <CueTiming key={line.id} line={line} index={index} edit={editLyrics} />)
      : <p>Nhập lời trong tab LRC để chỉnh mốc thời gian.</p>)}
  </section>
}
