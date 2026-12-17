import { useRef, useState } from 'react'

export function DjRange({ label, name, value, min = 0, max = 100, step = 1, disabled, title, onCommit }: {
  label: string; name?: string; value: number; min?: number; max?: number; step?: number
  disabled?: boolean; title?: string; onCommit: (value: number) => void
}) {
  // A full drag/key repeat is one preview recalculation and one undo step.
  const [draft, setDraft] = useState<number | null>(null)
  const active = useRef(false)
  const display = draft ?? value
  function finish(next: number) {
    if (!active.current) return
    active.current = false
    setDraft(null)
    if (!disabled && value !== next) onCommit(next)
  }
  function cancel() {
    active.current = false
    setDraft(null)
  }
  return <label className="dj-intensity" title={title}>
    <span>{label}</span><strong>{display}%</strong>
    <input type="range" min={min} max={max} step={step} value={display} disabled={disabled}
      aria-label={name ?? label} aria-valuetext={display + '%'}
      onPointerDown={e => {
        if (e.button !== 0) return
        active.current = true
        e.currentTarget.setPointerCapture(e.pointerId)
      }}
      onKeyDown={e => {
        if (e.key === 'Escape') cancel()
        else if (/^(Arrow(Up|Down|Left|Right)|Home|End|PageUp|PageDown)$/.test(e.key)) active.current = true
      }}
      onChange={e => {
        const next = e.currentTarget.valueAsNumber
        if (active.current) setDraft(next)
        else onCommit(next)
      }}
      onPointerUp={e => finish(e.currentTarget.valueAsNumber)}
      onPointerCancel={cancel} onLostPointerCapture={cancel}
      onKeyUp={e => finish(e.currentTarget.valueAsNumber)}
      onBlur={e => finish(e.currentTarget.valueAsNumber)}/>
  </label>
}
