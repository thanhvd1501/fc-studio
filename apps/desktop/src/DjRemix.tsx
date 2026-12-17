import { useEffect, useRef, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { DjRange } from './DjRange'
import { DJ_CONSOLE_OPEN } from './dj-console-session'
import { commands, type Project_Serialize } from './types/bindings'
import { flushEditorEdits, realtime, transport, useEditor } from './stores/editor'

type SavedRemix = {
  path: string; source: string; durationMs: number; peakDbfs: number | null
  projectId: string; tempo: number
}
type Flag = 'idle' | 'bpm' | 'picker' | 'render' | 'audition' | 'apply'
type Message = { text: string; error?: boolean }
type BpmHint = { key: string; text: string; confidence?: number }

const nameOf = (path: string) => path.split(/[\\/]/).at(-1) ?? path
const getMain = (p: Project_Serialize) => p.compositions.find(c => c.id === p.mainCompositionId)
const staticLayer = (layer: Project_Serialize['compositions'][number]['layers'][number], duration: number) =>
  layer.startMs === 0 && layer.endMs === duration && ['image', 'shape', 'text', 'adjustment'].includes(layer.kind)

function hasTiming(p: Project_Serialize) {
  const main = getMain(p)
  return !!(p.lyricDocument.lines.length || p.transitions.length || main?.preCompositionIds.length ||
    main?.layers.some(layer => !staticLayer(layer, main.durationMs)))
}

function forSource(p: Project_Serialize | null, projectId: string, source: string) {
  return p?.id === projectId && p.audioSettings.track === source
}

// An edit can finish while the Windows picker is open. Compare audio values
// rather than object identity/serialized field order across the journal.
function recipe(p: Project_Serialize) {
  const a = p.audioSettings, d = a.dj, c = d?.controls
  return JSON.stringify([a.enabled, a.eqEnabled, a.eqMode, a.masterGainDb,
    a.eqBands.map(b => [b.enabled, b.frequencyHz, b.gainDb, b.q]),
    d?.enabled, d?.style, d?.intensity, c?.bass, c?.drive, c?.pump, c?.echo, c?.levelMatch])
}

function lengthLabel(ms: number) {
  const s = Math.round(ms / 1000)
  return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0')
}

export function DjRemix({ visible }: { visible: boolean }) {
  const projectId = useEditor(s => s.project?.id)
  const source = useEditor(s => s.project?.audioSettings.track)
  const enabled = useEditor(s => s.project?.audioSettings.enabled)
  const key = JSON.stringify([projectId, source])
  const native = isTauri()
  const [tempo, setTempo] = useState(100)
  const [bpm, setBpm] = useState<BpmHint | null>(null)
  const [result, setResult] = useState<SavedRemix | null>(null)
  const [flag, setFlag] = useState<Flag>('idle')
  const busy = useRef<Flag>('idle')
  const [message, setMessage] = useState<Message | null>(null)
  const [confirm, setConfirm] = useState(false)
  const [playing, setPlaying] = useState(false)
  const [start, setStart] = useState('0')
  const player = useRef<{ audio: HTMLAudioElement; url: string } | null>(null)
  const token = useRef(0)
  const mounted = useRef(true)
  const canRender = native && !!source
  const bpmValue = bpm?.key === key ? bpm.text : ''
  const base = Number(bpmValue)
  const canApply = !!result && projectId === result.projectId && source === result.source

  function stopPlayer() {
    const current = player.current
    player.current = null
    if (current) {
      current.audio.pause()
      current.audio.removeAttribute('src')
      current.audio.load()
      URL.revokeObjectURL(current.url)
    }
  }
  function silence() {
    token.current += 1
    stopPlayer()
    setPlaying(false)
  }
  useEffect(() => {
    mounted.current = true
    const stop = useEditor.subscribe((next, prev) => {
      if (next.playing && !prev.playing && (player.current || busy.current === 'audition')) silence()
    })
    window.addEventListener(DJ_CONSOLE_OPEN, silence)
    return () => {
      mounted.current = false
      token.current += 1
      stopPlayer()
      stop()
      window.removeEventListener(DJ_CONSOLE_OPEN, silence)
    }
  }, [])
  useEffect(() => {
    if (!visible) silence()
  }, [visible])
  useEffect(() => {
    silence()
    setConfirm(false)
  }, [key])

  async function run(which: Flag, job: () => Promise<void>) {
    if (busy.current !== 'idle') return
    busy.current = which
    setFlag(which)
    setMessage(null)
    try { await job() }
    catch (e) {
      if (mounted.current) setMessage({ text: e instanceof Error ? e.message : String(e), error: true })
    }
    finally {
      busy.current = 'idle'
      if (mounted.current) setFlag('idle')
    }
  }
  function capture() {
    const p = useEditor.getState().project
    const track = p?.audioSettings.track
    if (!p || !track) throw new Error('Hãy nạp một bài nhạc trước.')
    return { id: p.id, track, recipe: recipe(p) }
  }
  function estimate() {
    void run('bpm', async () => {
      const { id, track } = capture()
      await flushEditorEdits()
      if (!forSource(useEditor.getState().project, id, track)) return
      const response = await commands.djEstimateBpm()
      if (!mounted.current || !forSource(useEditor.getState().project, id, track)) return
      if (response.status === 'error') throw new Error(response.error.message)
      const { bpm: value, confidence } = response.data
      if (value === null || !Number.isFinite(value) || value <= 0) {
        setMessage({ text: 'Chưa nhận ra BPM đủ rõ. Bạn có thể nhập BPM nguồn nếu biết.' })
        return
      }
      setBpm({ key: JSON.stringify([id, track]), text: String(Math.round(value * 10) / 10), confidence })
    })
  }
  function save() {
    void run('picker', async () => {
      setConfirm(false)
      const request = capture()
      const speed = tempo
      silence()
      const baseName = nameOf(request.track).replace(/\.[^.]+$/, '').slice(0, 80)
      const picked = await commands.chooseDjRemixFile(`${baseName || 'FC Studio'} - Remix ${speed}%.wav`)
      if (!mounted.current) return
      if (picked.status === 'error') throw new Error(picked.error.message)
      if (!picked.data) return
      await flushEditorEdits()
      const now = useEditor.getState().project
      if (!now || !forSource(now, request.id, request.track) || recipe(now) !== request.recipe) {
        throw new Error('Nhạc hoặc hiệu ứng đã thay đổi. Hãy bấm Tạo WAV lại.')
      }
      setFlag('render')
      const rendered = await commands.djRenderRemix(speed, picked.data)
      if (!mounted.current) return
      if (rendered.status === 'error') throw new Error(rendered.error.message)
      setResult({ ...rendered.data, projectId: request.id, tempo: speed })
      const mapped = forSource(useEditor.getState().project, request.id, request.track)
        ? realtime.position * 100 / speed : 0
      setStart((Math.max(0, Math.min(mapped, rendered.data.durationMs - 1)) / 1000).toFixed(1))
    })
  }
  function audition() {
    if (!result) return
    if (playing) { silence(); return }
    void run('audition', async () => {
      const id = ++token.current
      const startMs = Math.max(0, Math.min(Math.round((Number(start) || 0) * 1000), result.durationMs - 1))
      const response = await commands.djAuditionRemix(result.path, startMs)
      if (!mounted.current || id !== token.current) return
      if (response.status === 'error') throw new Error(response.error.message)
      if (!(response.data instanceof ArrayBuffer) || response.data.byteLength < 44) {
        throw new Error('Không nhận được đoạn WAV để nghe thử.')
      }
      const url = URL.createObjectURL(new Blob([response.data], { type: 'audio/wav' }))
      const audio = new Audio(url)
      player.current = { audio, url }
      audio.onended = () => { if (player.current?.audio === audio) silence() }
      audio.onerror = () => {
        if (player.current?.audio !== audio) return
        silence()
        setMessage({ text: 'Không phát được đoạn nghe thử.', error: true })
      }
      if (useEditor.getState().playing && !(await transport(realtime.position, false))) {
        silence()
        throw new Error('Chưa tạm dừng được bài đang phát. Hãy dừng bài và thử lại.')
      }
      if (!mounted.current || id !== token.current) return
      try {
        await audio.play()
        if (mounted.current && id === token.current) setPlaying(true)
      } catch (e) {
        if (id !== token.current) return
        silence()
        throw e
      }
    })
  }
  function apply(accepted = false) {
    if (!result) return
    const old = useEditor.getState().project
    if (!old || !forSource(old, result.projectId, result.source)) return
    if (!accepted && hasTiming(old)) { setConfirm(true); return }
    void run('apply', async () => {
      await flushEditorEdits()
      const next = useEditor.getState().project
      if (!next || !forSource(next, result.projectId, result.source)) {
        throw new Error('Dự án không còn dùng bài nhạc nguồn của bản WAV này.')
      }
      if (hasTiming(next) && !accepted) { setConfirm(true); return }
      setConfirm(false)
      silence()
      if (useEditor.getState().playing && !(await transport(realtime.position, false))) {
        throw new Error('Chưa tạm dừng được bài đang phát. Hãy dừng bài và thử lại.')
      }
      const current = useEditor.getState().project
      if (!current || !forSource(current, result.projectId, result.source)) {
        throw new Error('Dự án không còn dùng bài nhạc nguồn của bản WAV này.')
      }
      const timed = hasTiming(current)
      if (timed && !accepted) { setConfirm(true); return }
      useEditor.getState().edit(p => {
        const main = getMain(p)
        if (main) {
          if (timed) main.durationMs = Math.max(main.durationMs, result.durationMs)
          else {
            for (const layer of main.layers) if (staticLayer(layer, main.durationMs)) layer.endMs = result.durationMs
            main.durationMs = result.durationMs
          }
        }
        p.audioSettings.track = result.path
        if (p.audioSettings.eqMode !== 'track') p.audioSettings.eqEnabled = false
        p.audioSettings.masterGainDb = 0
        if (p.audioSettings.dj) p.audioSettings.dj.enabled = false
      })
      await flushEditorEdits()
      if (!mounted.current) return
      if (!forSource(useEditor.getState().project, result.projectId, result.path)) {
        throw new Error('Chưa chuyển được nhạc của dự án. Bản WAV vẫn được lưu.')
      }
      setMessage({ text: 'Đang dùng bản remix. Bấm Undo để trở về bài gốc và các hiệu ứng trước đó.' })
    })
  }

  const processing = flag !== 'idle'
  const notice = flag === 'render' ? 'Đang tạo WAV; bài nhạc hiện tại không thay đổi.'
    : flag === 'bpm' ? 'Đang ước tính BPM…' : flag === 'audition' ? 'Đang chuẩn bị đoạn nghe thử…'
    : flag === 'apply' ? 'Đang nạp bản remix vào dự án…' : message?.text
  return <details className="dj-details" onToggle={e => { if (!e.currentTarget.open) silence() }}>
    <summary>Tempo bản remix<span className="dj-detail-badge">WAV riêng</span></summary>
    <div className="dj-details-body">
      <p className="dj-note">Đổi tốc độ trong WAV mới và giữ cao độ. Chỉnh công thức ở đây không đổi bài đang phát.
        Bản WAV áp dụng các hiệu ứng và mức âm hiện tại.</p>
      <DjRange label="Tốc độ WAV" min={80} max={125} step={.5} value={tempo}
        disabled={processing} onCommit={setTempo}/>
      <div className="dj-bpm">
        <label>BPM nguồn<input type="number" min={20} max={350} step=".1" placeholder="Nếu biết"
          value={bpmValue} disabled={processing || !source}
          onChange={e => setBpm({ key, text: e.currentTarget.value })}/></label>
        <div><span>BPM đích</span><span className="dj-bpm-target" role="status" aria-label="BPM đích">
          {base >= 20 && base <= 350 ? (base * tempo / 100).toFixed(1) : '—'}
        </span></div>
      </div>
      {bpm?.key === key && bpm.confidence !== undefined &&
        <p className="dj-note">BPM ước tính · Độ tin cậy {bpm.confidence}%. Có thể chỉnh lại BPM nguồn.</p>}
      <div className="dj-actions">
        <button type="button" disabled={!canRender || processing} onClick={estimate}>Đo BPM</button>
        <button className="dj-primary" type="button" disabled={!canRender || processing} onClick={save}>Tạo WAV…</button>
      </div>
      {!native ? <p className="dj-note">Mở FC Studio trên Windows để tạo WAV.</p>
        : !source ? <p className="dj-note">Thêm bài nhạc trước khi đo BPM hoặc tạo WAV.</p>
        : !enabled ? <p className="dj-note">Âm thanh cảnh đang tắt; WAV vẫn tạo từ bài đã chọn.</p> : null}
      {notice && <p className="dj-note" data-status={message?.error && !processing ? 'failed' : undefined}
        role="status">{notice}</p>}
      {result && <section className="dj-result" aria-label="Bản WAV đã tạo">
        <strong title={result.path}>{nameOf(result.path)}</strong>
        <p className="dj-note">{lengthLabel(result.durationMs)} · {result.tempo}%
          {result.peakDbfs !== null ? ` · Đỉnh ${result.peakDbfs.toFixed(1)} dBFS` : ''}</p>
        <label className="dj-start">Nghe từ (giây)<input type="number" min={0} step={.1}
          max={Math.max(0, (result.durationMs - 1) / 1000)} value={start} disabled={processing || playing}
          onChange={e => setStart(e.currentTarget.value)}/></label>
        <button type="button" disabled={processing} onClick={audition}>
          {playing ? 'Dừng nghe thử' : 'Nghe thử tối đa 20 giây'}
        </button>
        {canApply && !confirm && <button className="dj-primary" type="button" disabled={processing}
          onClick={() => apply()}>Dùng bản remix</button>}
        {!canApply && source !== result.path &&
          <p className="dj-note">Bài nguồn đã thay đổi. WAV vẫn có thể nghe thử hoặc nhập riêng.</p>}
        {confirm && canApply && <div className="dj-warning" role="group" aria-label="Xác nhận đổi bài có mốc thời gian">
          <p>Giữ nguyên mốc của lớp, lời và chuyển cảnh. Chúng có thể lệch nhịp; cuối video có thể im lặng.</p>
          <div className="dj-actions">
            <button type="button" disabled={processing} onClick={() => setConfirm(false)}>Hủy</button>
            <button type="button" className="dj-primary" disabled={processing}
              onClick={() => apply(true)}>Dùng và giữ mốc</button>
          </div>
        </div>}
      </section>}
    </div>
  </details>
}
