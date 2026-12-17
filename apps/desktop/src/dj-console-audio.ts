/** The console is intentionally separate from project audio and its transport. */
export type DeckId = 'a' | 'b'
export type DeckBand = 'low' | 'mid' | 'high'

const fileExtensions = ['wav', 'wave', 'mp3', 'flac', 'ogg', 'oga', 'm4a', 'aac']
export const DJ_AUDIO_ACCEPT = fileExtensions.map(ext => '.' + ext).join(',')
export const DJ_CONSOLE_PEAK = 0.84
const MAX_FILE_BYTES = 512 * 1024 * 1024
const MAX_TRACK_SECONDS = 2 * 60 * 60
const ids: readonly DeckId[] = ['a', 'b']
const NO_FX = { low: 0, mid: 0, high: 0 }

type Status = 'empty' | 'loading' | 'ready' | 'error'
export type DeckSnapshot = {
  status: Status
  name: string
  error: string
  position: number
  duration: number
  cue: number
  playing: boolean
  trim: number
  tempo: number
  pitchLock: boolean
  eq: Record<DeckBand, number>
  /** Channel peak is measured after the channel fader, before the crossfader. */
  peak: number
}
export type DjConsoleSnapshot = {
  decks: Record<DeckId, DeckSnapshot>
  crossfader: number
  master: number
  masterPeak: number
}

export const initialDjConsole = (): DjConsoleSnapshot => {
  const channel = (): DeckSnapshot => ({
    status:'empty', name:'', error:'', position:0, duration:0, cue:0,
    playing:false, trim:1, tempo:100, pitchLock:false, eq:{...NO_FX}, peak:0,
  })
  return {decks:{a:channel(), b:channel()}, crossfader:0, master:0.82, masterPeak:0}
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value))
}

/** Constant-power stereo handover, with true silent endpoints. */
export function djCrossfade(value: number): [number, number] {
  const x = clamp(Number.isFinite(value) ? value : 0, -1, 1)
  if (x === -1) return [1, 0]
  if (x === 1) return [0, 1]
  const theta = (x + 1) * Math.PI / 4
  return [Math.cos(theta), Math.sin(theta)]
}

function softCeiling(x: number): number {
  const threshold = 0.66
  if (Math.abs(x) <= threshold) return x
  const tail = DJ_CONSOLE_PEAK - threshold
  return Math.sign(x) * (threshold + tail * Math.tanh((Math.abs(x) - threshold) / tail))
}

type Meter = { nodes: [AnalyserNode, AnalyserNode]; buffers: Float32Array<ArrayBuffer>[] }
function makeMeter(ctx: BaseAudioContext, input: AudioNode): Meter {
  const split = ctx.createChannelSplitter(2)
  input.connect(split)
  const nodes: [AnalyserNode, AnalyserNode] = [ctx.createAnalyser(),ctx.createAnalyser()]
  nodes.forEach((node, i) => {
    node.fftSize = 8192
    split.connect(node, i)
  })
  return { nodes, buffers:nodes.map(n => new Float32Array(n.fftSize)) }
}
function peakOf(meter: Meter): number {
  let peak = 0
  for (let ch = 0; ch < 2; ch++) {
    const node = meter.nodes[ch]!
    const values = meter.buffers[ch]!
    node.getFloatTimeDomainData(values)
    // A max across channels survives an out-of-phase stereo source.
    for (const value of values) peak = Math.max(peak, Math.abs(value))
  }
  return Number.isFinite(peak) ? clamp(peak, 0, 1) : 0
}

type Channel = {
  input: GainNode
  eq: Record<DeckBand, BiquadFilterNode>
  trim: GainNode
  meter: Meter
  fade: GainNode
}

/** Reused unchanged by real media playback and offline DSP tests. */
export class DjMixGraph {
  private channels: Record<DeckId, Channel>
  private control: GainNode
  private ceiling: WaveShaperNode
  private meter: Meter
  constructor(private readonly ctx: BaseAudioContext, output: AudioNode = ctx.destination) {
    this.control = ctx.createGain()
    this.control.gain.value = 0.82
    this.ceiling = ctx.createWaveShaper()
    // Sample peak guard (not a true-peak measurement). Preserve quieter inputs.
    this.ceiling.curve = Float32Array.from({length:4097}, (_, i) => softCeiling(i / 2048 - 1))
    this.ceiling.oversample = 'none'
    this.meter = makeMeter(ctx, this.ceiling)
    this.control.connect(this.ceiling).connect(output)
    const channel = (): Channel => {
      const input = ctx.createGain(), trim = ctx.createGain(), fade = ctx.createGain()
      const low = ctx.createBiquadFilter(), mid = ctx.createBiquadFilter(), high = ctx.createBiquadFilter()
      low.type = 'lowshelf'; low.frequency.value = 150
      mid.type = 'peaking'; mid.frequency.value = 1000; mid.Q.value = 0.8
      high.type = 'highshelf'; high.frequency.value = 5600
      input.connect(low).connect(mid).connect(high).connect(trim)
      const meter = makeMeter(ctx, trim)
      trim.connect(fade).connect(this.control)
      fade.gain.value = Math.SQRT1_2
      return {input, eq:{low,mid,high}, trim, meter, fade}
    }
    this.channels = {a:channel(), b:channel()}
  }
  input(id: DeckId): AudioNode { return this.channels[id].input }
  private ramp(param: AudioParam, value: number) {
    const now = this.ctx.currentTime
    if (typeof param.cancelAndHoldAtTime === 'function') param.cancelAndHoldAtTime(now)
    else param.cancelScheduledValues(now)
    param.setTargetAtTime(value, now, 0.012)
  }
  setCrossfader(value: number) {
    const [a, b] = djCrossfade(value)
    this.ramp(this.channels.a.fade.gain, a)
    this.ramp(this.channels.b.fade.gain, b)
  }
  setTrim(id: DeckId, value: number) {
    if (Number.isFinite(value)) this.ramp(this.channels[id].trim.gain, clamp(value, 0, 1))
  }
  setEq(id: DeckId, band: DeckBand, db: number) {
    if (Number.isFinite(db)) this.ramp(this.channels[id].eq[band].gain, clamp(db, -9, 9))
  }
  setMaster(value: number) {
    if (Number.isFinite(value)) this.ramp(this.control.gain, clamp(value, 0, 1))
  }
  peak(id?: DeckId): number { return peakOf(id ? this.channels[id].meter : this.meter) }
  readMaster(ch: 0 | 1, samples: Float32Array<ArrayBuffer>) {
    this.meter.nodes[ch].getFloatTimeDomainData(samples)
  }
}

type Media = { element: HTMLAudioElement; url: string; source: MediaElementAudioSourceNode; name: string }
type Deck = {
  media: Media | null
  pending: AbortController | null
  sequence: number
  wantsPlay: boolean
  error: string
  cue: number
  trim: number
  tempo: number
  eq: Record<DeckBand, number>
}
const abortError = () => new DOMException('Đã hủy thao tác trên deck.', 'AbortError')

function waitForMetadata(element: HTMLAudioElement, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    const timeout = window.setTimeout(() => finish(new Error('Đọc thông tin bài nhạc quá lâu.')), 12_000)
    const metadata = () => finish()
    const unreadable = () => finish(new Error('Không đọc được định dạng này. Hãy thử WAV hoặc MP3.'))
    const cancel = () => finish(abortError())
    function finish(error?: Error) {
      window.clearTimeout(timeout)
      element.removeEventListener('loadedmetadata', metadata)
      element.removeEventListener('error', unreadable)
      signal.removeEventListener('abort', cancel)
      if (error) reject(error)
      else resolve()
    }
    element.addEventListener('loadedmetadata',metadata,{once:true})
    element.addEventListener('error',unreadable,{once:true})
    signal.addEventListener('abort',cancel,{once:true})
    if (signal.aborted) cancel()
  })
}
function release(element: HTMLAudioElement, url: string) {
  element.pause()
  element.removeAttribute('src')
  element.load()
  URL.revokeObjectURL(url)
}

export class DjConsoleAudio {
  private readonly context: AudioContext
  private readonly graph: DjMixGraph
  private readonly decks: Record<DeckId, Deck>
  private cross = 0
  private master = 0.82
  private disposed = false
  private canLockPitch = 'preservesPitch' in HTMLMediaElement.prototype
  constructor() {
    if (typeof AudioContext === 'undefined') throw new Error('Thiết bị này không hỗ trợ bộ trộn âm thanh.')
    this.context = new AudioContext({latencyHint:'interactive'})
    this.graph = new DjMixGraph(this.context)
    const make = (): Deck => ({media:null,pending:null,sequence:0,wantsPlay:false,error:'',cue:0,trim:1,tempo:100,eq:{...NO_FX}})
    this.decks = {a:make(), b:make()}
  }

  async load(id: DeckId, file: File): Promise<void> {
    if (this.disposed) throw abortError()
    const deck = this.decks[id]
    if (!fileExtensions.includes(file.name.split('.').at(-1)?.toLowerCase() ?? '') || file.size === 0) {
      throw new Error('Chọn tệp âm thanh WAV, MP3, FLAC, OGG, M4A hoặc AAC.')
    }
    if (file.size > MAX_FILE_BYTES) throw new Error('Tệp deck phải nhỏ hơn 512 MiB.')
    deck.pending?.abort()
    const token = new AbortController()
    deck.pending = token
    deck.error = ''
    const element = new Audio()
    element.preload = 'metadata'
    const url = URL.createObjectURL(file)
    try {
      const loaded = waitForMetadata(element, token.signal)
      element.src = url
      element.load()
      await loaded
      if (this.disposed || deck.pending !== token) throw abortError()
      if (!Number.isFinite(element.duration) || element.duration <= 0 || element.duration > MAX_TRACK_SECONDS) {
        throw new Error('Deck chỉ hỗ trợ bài nhạc dài tối đa 2 giờ, có thời lượng xác định.')
      }
      // Keep the previous deck usable until the replacement decodes.
      const source = this.context.createMediaElementSource(element)
      source.connect(this.graph.input(id))
      this.releaseMedia(deck)
      deck.media = {element, url, source, name:file.name}
      element.addEventListener('error', () => {
        if (deck.media?.element === element) deck.error = 'Bài nhạc này không phát được.'
      })
      deck.cue = 0
      element.preservesPitch = this.canLockPitch
      element.playbackRate = deck.tempo / 100
    } catch (e) {
      release(element, url)
      if (deck.pending === token && !token.signal.aborted) {
        deck.error = e instanceof Error ? e.message : 'Không nạp được bài nhạc.'
      }
      throw e
    } finally {
      if (deck.pending === token) deck.pending = null
    }
  }

  private releaseMedia(deck: Deck) {
    deck.sequence += 1
    deck.wantsPlay = false
    if (!deck.media) return
    deck.media.source.disconnect()
    release(deck.media.element, deck.media.url)
    deck.media = null
  }

  async resume(): Promise<void> {
    if (this.disposed) throw abortError()
    if (this.context.state !== 'running') await this.context.resume()
    if (this.disposed) throw abortError()
  }
  async play(id: DeckId): Promise<void> {
    if (this.disposed) throw abortError()
    const deck = this.decks[id]
    const media = deck.media?.element
    if (!media) return
    deck.wantsPlay = true
    const sequence = ++deck.sequence
    await this.resume()
    if (sequence !== deck.sequence || deck.media?.element !== media) return
    if (media.ended) media.currentTime = 0
    try { await media.play() }
    catch (error) {
      if (sequence === deck.sequence) { deck.wantsPlay = false; throw error }
      return
    }
    if (sequence !== deck.sequence && (!deck.wantsPlay || deck.media?.element !== media)) media.pause()
  }
  pause(id: DeckId) {
    const deck = this.decks[id]
    deck.sequence += 1
    deck.wantsPlay = false
    deck.media?.element.pause()
  }
  pauseAll() { for (const id of ids) this.pause(id) }

  seek(id: DeckId, seconds: number) {
    const media = this.decks[id].media?.element
    if (media && Number.isFinite(seconds) && Number.isFinite(media.duration)) {
      media.currentTime = clamp(seconds, 0, media.duration)
    }
  }
  setCue(id: DeckId) {
    const deck = this.decks[id]
    if (deck.media) deck.cue = deck.media.element.currentTime
  }
  toCue(id: DeckId) {
    this.pause(id)
    this.seek(id, this.decks[id].cue)
  }
  setTrim(id: DeckId, value: number) {
    if (!Number.isFinite(value)) return
    this.decks[id].trim = clamp(value,0,1)
    this.graph.setTrim(id, value)
  }
  setEq(id: DeckId, band: DeckBand, db: number) {
    if (!Number.isFinite(db)) return
    this.decks[id].eq[band] = clamp(db,-9,9)
    this.graph.setEq(id, band, db)
  }
  setTempo(id: DeckId, percent: number) {
    if (!Number.isFinite(percent) || !this.canLockPitch) return
    const deck = this.decks[id]
    deck.tempo = clamp(percent,85,115)
    if (deck.media) deck.media.element.playbackRate = deck.tempo / 100
  }
  setCrossfader(value: number) {
    if (!Number.isFinite(value)) return
    this.cross = clamp(value,-1,1)
    this.graph.setCrossfader(this.cross)
  }
  setMaster(value: number) {
    if (!Number.isFinite(value)) return
    this.master = clamp(value,0,1)
    this.graph.setMaster(this.master)
  }

  snapshot(): DjConsoleSnapshot {
    const read = (id: DeckId): DeckSnapshot => {
      const deck = this.decks[id], media = deck.media?.element
      const playing = Boolean(media && !media.paused && !media.ended)
      return {
        status:deck.pending ? 'loading' : media ? 'ready' : deck.error ? 'error' : 'empty',
        name:deck.media?.name ?? '', error:deck.error,
        position:media?.currentTime ?? 0, duration:media?.duration ?? 0,
        cue:deck.cue, playing, trim:deck.trim, tempo:deck.tempo,
        pitchLock:this.canLockPitch, eq:{...deck.eq}, peak:playing ? this.graph.peak(id) : 0,
      }
    }
    return {
      decks:{a:read('a'), b:read('b')},crossfader:this.cross,master:this.master,masterPeak:this.graph.peak(),
    }
  }

  get sampleRate() { return this.context.sampleRate }
  readMaster(ch: 0 | 1, samples: Float32Array<ArrayBuffer>) { this.graph.readMaster(ch,samples) }

  dispose() {
    if (this.disposed) return
    this.disposed = true
    for (const id of ids) {
      const deck = this.decks[id]
      deck.pending?.abort()
      deck.pending = null
      this.releaseMedia(deck)
    }
    void this.context.close().catch(() => {})
  }
}

