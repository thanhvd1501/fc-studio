import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react'
import { createPortal } from 'react-dom'
import { Icon } from './EditorUI'
import { DJ_AUDIO_ACCEPT, DjConsoleAudio, type DeckBand, type DeckId } from './dj-console-audio'
import { DJ_CONSOLE_ID, DJ_CONSOLE_OPEN } from './dj-console-session'
import { realtime, transport, useEditor } from './stores/editor'
import './dj-console.css'

type Snapshot = ReturnType<DjConsoleAudio['snapshot']>
type DeckState = Snapshot['decks'][DeckId]
const showTime = (seconds: number) => {
  const s = Math.max(0, Math.floor(seconds))
  return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0')
}
const toPercent = (value: number) => Math.round(value * 100) + '%'
const db = (value: number) => (value > 0 ? '+' : '') + value + ' dB'

function Meter({ label, value }: { label: string; value: number }) {
  return <meter className="console-meter" aria-label={label} min={0} max={1}
    low={.3} high={.78} optimum={.5} value={value}/>
}

function Knob({ name, value, min, max, step = 1, text, disabled, action }: {
  name: string; value: number; min: number; max: number; step?: number; text: string
  disabled?: boolean; action: (value: number) => void
}) {
  return <label className="console-control">
    <span>{name}</span><b>{text}</b>
    <input aria-label={name} aria-valuetext={text} type="range" min={min} max={max} step={step}
      value={value} disabled={disabled} onChange={e => action(e.currentTarget.valueAsNumber)}/>
  </label>
}

const bands: readonly [DeckBand, string][] = [['low', 'Bass'], ['mid', 'Mid'], ['high', 'Treble']]
function Deck({ id, deck, engine, redraw, choose, start, starting }: {
  id: DeckId; deck: DeckState; engine: DjConsoleAudio; redraw: () => void
  choose: (id: DeckId, file: File) => void; start: (id: DeckId) => void; starting: boolean
}) {
  const fileInput = useRef<HTMLInputElement>(null)
  const name = 'Deck ' + id.toUpperCase()
  const ready = deck.status === 'ready'
  const progress = ready && deck.duration ? 100 * deck.position / deck.duration : 0
  const active = deck.status === 'loading' ? 'Đang nạp'
    : deck.playing ? 'Đang phát'
    : deck.status === 'error' ? 'Lỗi tệp' : ready ? 'Sẵn sàng' : 'Chưa có bài'
  function edit(action: () => void) { action(); redraw() }
  return <section className="console-deck" data-deck={id} aria-label={name}>
    <header className="console-deck-head">
      <h3><span className="console-deck-letter">{id.toUpperCase()}</span>{name}</h3>
      <span className="console-deck-state" data-state={deck.playing ? 'playing' : deck.status}>{active}</span>
    </header>
    <div className="console-track">
      <strong title={deck.name}>{deck.name || 'Chọn bài nhạc cho ' + name}</strong>
      <span>{ready ? `${showTime(deck.duration)} · ${deck.pitchLock ? 'Giữ cao độ' : 'Tempo cố định'}` : 'Âm thanh từ tệp trên máy'}</span>
    </div>
    <button className="console-file-pick" type="button" onClick={() => fileInput.current?.click()}>
      <Icon name="plus" size={14}/>{ready ? 'Đổi tệp' : 'Chọn tệp'}
    </button>
    <input type="file" ref={fileInput} aria-label={'Tệp âm thanh ' + name} hidden accept={DJ_AUDIO_ACCEPT}
      onChange={e => {
        const file = e.currentTarget.files?.[0]
        if (file) choose(id, file)
        e.currentTarget.value = ''
      }}/>
    {deck.error && <p className="console-error" role="alert">{deck.error}</p>}

    <div className="console-reel" aria-hidden="true" style={{ '--console-progress': progress + '%' } as CSSProperties}>
      <div className="console-hub"><Icon name="wave" size={30}/></div>
    </div>
    <div className="console-time" aria-live="off"><strong>{showTime(deck.position)}</strong>
      <span>Cue {ready ? showTime(deck.cue) : '—'}</span><span>{showTime(deck.duration)}</span></div>
    <input className="console-position" type="range" aria-label={'Vị trí ' + name}
      aria-valuetext={showTime(deck.position) + ' trên ' + showTime(deck.duration)}
      min={0} max={ready ? Math.max(.01, deck.duration) : 1} step={.01} disabled={!ready}
      value={deck.position} onChange={e => edit(() => engine.seek(id, e.currentTarget.valueAsNumber))}/>
    <div className="console-transport">
      <button className="console-play" type="button" disabled={!(ready || deck.playing) || starting}
        onClick={() => deck.playing ? edit(() => engine.pause(id)) : start(id)}>
        <Icon name={deck.playing ? 'pause' : 'play'} size={15}/>
        {starting ? 'Đang mở…' : deck.playing ? 'Tạm dừng' : 'Phát'}
      </button>
      <button type="button" disabled={!ready || starting} onClick={() => edit(() => engine.toCue(id))}
        title="Tạm dừng và quay về mốc cue">Về Cue</button>
      <button type="button" disabled={!ready || starting} onClick={() => edit(() => engine.setCue(id))}
        title="Đặt vị trí hiện tại làm mốc cue">Đặt Cue</button>
    </div>

    <div className="console-deck-strip">
      <Knob name="Mức deck" value={deck.trim} min={0} max={1} step={.01} text={toPercent(deck.trim)}
        action={value => edit(() => engine.setTrim(id, value))}/>
      <Knob name="Tempo" value={deck.tempo} min={85} max={115} step={1} text={deck.tempo + '%'} disabled={!deck.pitchLock}
        action={value => edit(() => engine.setTempo(id, value))}/>
    </div>
    <div className="console-deck-eq" role="group" aria-label={'EQ ' + name}>
      {bands.map(([key, label]) => <Knob key={key} name={label} value={deck.eq[key]} min={-9} max={9}
        text={db(deck.eq[key])} action={value => edit(() => engine.setEq(id, key, value))}/>)}
    </div>
    <Meter label={'Mức tín hiệu ' + name} value={deck.peak}/>
  </section>
}

function Mixer({ snapshot, engine, redraw }: { snapshot: Snapshot; engine: DjConsoleAudio; redraw: () => void }) {
  const fader = snapshot.crossfader
  const move = (value: number) => { engine.setCrossfader(value); redraw() }
  return <section className="console-mixer" aria-label="Bộ trộn">
    <header><Icon name="sliders" size={17}/><h3>Bộ trộn</h3><span>MASTER</span></header>
    <div className="console-mixer-body">
      <label className="console-control">
        <span>Crossfader</span><b>{fader === 0 ? 'Giữa' : (fader < 0 ? 'A ' : 'B ') + toPercent(Math.abs(fader))}</b>
        <input aria-label="Crossfader A và B" type="range" min={-1} max={1} step={.01} value={fader}
          onChange={e => move(e.currentTarget.valueAsNumber)}/>
      </label>
      <div className="console-fader-buttons" role="group" aria-label="Vị trí crossfader">
        <button type="button" aria-pressed={fader === -1} onClick={() => move(-1)} title="Chỉ Deck A (1)">A</button>
        <button type="button" aria-pressed={fader === 0} onClick={() => move(0)} title="Trộn hai deck (2)">Giữa</button>
        <button type="button" aria-pressed={fader === 1} onClick={() => move(1)} title="Chỉ Deck B (3)">B</button>
      </div>
      <p className="console-key-hint">Phím <kbd>1</kbd><kbd>2</kbd><kbd>3</kbd> đổi vị trí fader.</p>
      <Knob name="Âm lượng tổng" value={snapshot.master} min={0} max={1} step={.01} text={toPercent(snapshot.master)}
        action={value => { engine.setMaster(value); redraw() }}/>
      <div className="console-master-level">
        <span>Tín hiệu ra</span><Meter label="Mức tín hiệu tổng" value={snapshot.masterPeak}/>
      </div>
    </div>
  </section>
}

type Session = {
  engine: DjConsoleAudio; generation: number; deckGeneration: Record<DeckId, number>
  pausing: Promise<boolean> | null; needsPause: boolean
}

export function DjConsole() {
  const dialog = useRef<HTMLDialogElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const session = useRef<Session | null>(null)
  const [state, setState] = useState<Snapshot | null>(null)
  const [problem, setProblem] = useState('')
  const [starting, setStarting] = useState<Partial<Record<DeckId, boolean>>>({})

  function redraw() {
    if (session.current) setState(session.current.engine.snapshot())
  }
  function stop() {
    if (!session.current) return
    session.current.generation++
    session.current.engine.pauseAll()
    setStarting({})
    redraw()
  }
  function dispose() {
    const current = session.current
    session.current = null
    if (current) {
      current.generation++
      current.engine.pauseAll()
      current.engine.dispose()
    }
  }
  function close() {
    dispose()
    dialog.current?.close()
    setState(null)
    setStarting({})
    trigger.current?.focus()
  }
  function open() {
    if (!dialog.current || dialog.current.open) return
    setProblem('')
    dispose()
    try {
      session.current = { engine: new DjConsoleAudio(), generation: 0, deckGeneration: { a: 0, b: 0 },
        pausing: null, needsPause: false }
      redraw()
    } catch {
      setProblem('Trình phát trên máy này không hỗ trợ bàn DJ.')
    }
    window.dispatchEvent(new Event(DJ_CONSOLE_OPEN))
    dialog.current.showModal()
  }

  useEffect(() => {
    const check = () => { if (document.hidden) stop() }
    const subscription = useEditor.subscribe((next, prev) => {
      if (next.playing && !prev.playing) stop()
    })
    const timer = window.setInterval(() => {
      if (dialog.current?.open && !document.hidden && session.current) redraw()
    }, 65)
    document.addEventListener('visibilitychange', check)
    window.addEventListener('pagehide', stop)
    return () => {
      window.clearInterval(timer)
      subscription()
      document.removeEventListener('visibilitychange', check)
      window.removeEventListener('pagehide', stop)
      dispose()
    }
  }, [])

  function choose(id: DeckId, file: File) {
    const active = session.current
    if (!active) return
    setProblem('')
    active.deckGeneration[id]++
    setStarting(s => ({ ...s, [id]: false }))
    const action = active.engine.load(id, file)
    redraw()
    void action.catch(e => {
      if (active === session.current && !(e instanceof DOMException && e.name === 'AbortError')
        && !active.engine.snapshot().decks[id].error) {
        setProblem(`Deck ${id.toUpperCase()}: ${e instanceof Error ? e.message : 'Không đọc được tệp âm thanh.'}`)
      }
    }).finally(() => { if (active === session.current) redraw() })
  }
  async function start(id: DeckId) {
    const active = session.current
    if (!active || document.hidden || starting[id]) return
    const generation = active.generation
    const deckGeneration = active.deckGeneration[id]
    const valid = () => session.current === active && generation === active.generation
      && deckGeneration === active.deckGeneration[id] && !!dialog.current?.open && !document.hidden
    setStarting(s => ({ ...s, [id]: true }))
    setProblem('')
    try {
      // Unlock Web Audio while this user gesture is still active.
      const resumed = active.engine.resume()
      // Calls from both decks share a pause acknowledgement; the editor's
      // playing flag changes optimistically before the native device pauses.
      if (!active.pausing && (active.needsPause || useEditor.getState().playing)) {
        active.needsPause = true
        const pausing = transport(realtime.position, false)
        active.pausing = pausing
        void pausing.then(ok => {
          if (active.pausing === pausing) {
            active.pausing = null
            active.needsPause = !ok
          }
        })
      }
      const paused = active.pausing ?? Promise.resolve(true)
      const [, ok] = await Promise.all([resumed, paused])
      if (!valid()) return
      if (!ok || useEditor.getState().playing) {
        throw new Error('Chưa tạm dừng được timeline. Hãy dừng timeline rồi thử lại.')
      }
      // Engine play tokens handle a pause/replacement during the media play
      // promise, without a stale completion pausing a newer deck start.
      await active.engine.play(id)
    } catch (e) {
      if (valid()) setProblem(e instanceof Error ? e.message : 'Không phát được deck.')
    } finally {
      if (valid()) {
        setStarting(s => ({ ...s, [id]: false }))
        redraw()
      }
    }
  }
  function handleKey(e: KeyboardEvent<HTMLDialogElement>) {
    // Keep global editor shortcuts (space, Home, End, delete) out of the dialog.
    e.stopPropagation()
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || e.repeat || e.target instanceof HTMLInputElement) return
    if (e.key === '1' || e.key === '2' || e.key === '3') {
      e.preventDefault()
      session.current?.engine.setCrossfader(Number(e.key) - 2)
      redraw()
    }
  }

  const consoleState = session.current
  return <>
    <button type="button" className="open-dj-console" ref={trigger} aria-haspopup="dialog"
      onClick={open}><Icon name="sliders" size={16}/> Mở bàn DJ</button>
    {createPortal(<dialog id={DJ_CONSOLE_ID} className="dj-console" ref={dialog} aria-labelledby="dj-console-title"
      onKeyDown={handleKey} onCancel={e => { e.preventDefault(); close() }} onClose={() => {
        // Ignore an old close event if a fresh session is already open.
        if (!dialog.current?.open) { dispose(); setState(null) }
      }}>
      <header className="console-header">
        <div className="console-badge" aria-hidden="true"><Icon name="sliders" size={23}/></div>
        <div><span className="console-eyebrow">FC STUDIO · LIVE MIX</span><h2 id="dj-console-title">Bàn DJ</h2>
          <p>Trộn trực tiếp từ hai tệp trên máy, độc lập với timeline.</p></div>
        <button type="button" className="console-close" aria-label="Đóng bàn DJ" onClick={close}><Icon name="close" size={19}/></button>
      </header>
      {problem && <p className="console-global-error" role="alert">{problem}</p>}
      {!!consoleState && state && <div className="console-grid">
        <Deck id="a" deck={state.decks.a} engine={consoleState.engine} redraw={redraw}
          choose={choose} start={id => void start(id)} starting={!!starting.a}/>
        <Mixer snapshot={state} engine={consoleState.engine} redraw={redraw}/>
        <Deck id="b" deck={state.decks.b} engine={consoleState.engine} redraw={redraw}
          choose={choose} start={id => void start(id)} starting={!!starting.b}/>
      </div>}
      <p className="console-footer"><span>Không ghi âm, không thay bài trong dự án.</span>
        <span>Đóng bàn sẽ dừng và làm trống hai deck, không xóa tệp gốc.</span></p>
    </dialog>, document.body)}
  </>
}
