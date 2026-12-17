import { useRef, useState } from 'react'
import { Icon } from './EditorUI'
import { useEditor } from './stores/editor'
import type { AudioSettings_Serialize } from './types/bindings'
import './dj-studio.css'

type Dj = NonNullable<AudioSettings_Serialize['dj']>
type Flavor = { id: Dj['style']; name: string; intensity: number; description: string }

const club: Flavor = {
  id: 'club', name: 'DJ / Club', intensity: 65,
  description: 'Kick chắc, bass gọn và nhún nhẹ theo nhịp.',
}
const flavors: readonly Flavor[] = [
  club,
  { id: 'nonstop', name: 'Nonstop', intensity: 68,
    description: 'Nhún mạnh theo bass, nén tiếng và thêm vang ngắn. Không tự nối bài.' },
  { id: 'festival', name: 'Festival', intensity: 60,
    description: 'Mở rộng âm trường stereo, làm sáng phần giai điệu.' },
  { id: 'bassRoom', name: 'Bass Room', intensity: 62,
    description: 'Dồn bass về giữa, thêm độ dày và một chút âm gằn.' },
  { id: 'afterHours', name: 'After Hours', intensity: 55,
    description: 'Làm dịu dải cao, thêm tiếng vọng nhẹ cho chất nhạc ấm.' },
]

function setDj(next: Dj) {
  const { project, edit } = useEditor.getState()
  const saved = project?.audioSettings.dj
  if (!project || (saved && saved.enabled === next.enabled &&
      saved.style === next.style && saved.intensity === next.intensity)) return
  edit(p => { p.audioSettings.dj = next })
}

function Intensity({ dj }: { dj: Dj }) {
  // Keep the UI responsive without queuing an analysis pass or journal entry for
  // every pixel. A complete drag or key repeat is a single undoable edit.
  const [draft, setDraft] = useState<number | null>(null)
  const active = useRef(false)
  const intensity = draft ?? dj.intensity
  function finish(value: number) {
    if (!active.current) return
    active.current = false
    setDraft(null)
    if (dj.enabled && dj.intensity !== value) setDj({ ...dj, intensity: value })
  }
  function cancel() {
    active.current = false
    setDraft(null)
  }

  return <label className="dj-intensity">
    <span>Cường độ</span><strong>{intensity}%</strong>
    <input type="range" min={0} max={100} step={1} value={intensity} disabled={!dj.enabled}
      aria-label="Cường độ DJ" aria-valuetext={intensity + '%'}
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
        const value = e.currentTarget.valueAsNumber
        if (active.current) setDraft(value)
        else setDj({ ...dj, intensity: value })
      }}
      onPointerUp={e => finish(e.currentTarget.valueAsNumber)}
      onPointerCancel={cancel} onLostPointerCapture={cancel}
      onKeyUp={e => finish(e.currentTarget.valueAsNumber)}
      onBlur={e => finish(e.currentTarget.valueAsNumber)}/>
  </label>
}

export function DjStudio() {
  const settings = useEditor(s => s.project?.audioSettings)
  const preview = useEditor(s => s.djPreview)
  const saved = settings?.dj
  const dj: Dj = saved ?? { enabled: false, style: club.id, intensity: club.intensity }
  const selected = flavors.find(f => f.id === dj.style) ?? club
  const status = settings?.enabled && settings.track && dj.enabled && dj.intensity > 0 ? preview : 'idle'
  const message = !settings ? 'Đang mở dự án…'
    : !settings.track ? 'Thêm âm thanh để nghe thử. Có thể chọn mẫu trước.'
    : !settings.enabled ? 'Âm thanh đang tắt. Bật lại để nghe thử.'
    : !dj.enabled ? 'Đang nghe không qua DJ. Chọn mẫu hoặc bật DJ để so sánh.'
    : dj.intensity === 0 ? 'Tăng cường độ để nghe hiệu ứng DJ.'
    : status === 'preparing' ? 'Đang xử lý hiệu ứng DJ…'
    : status === 'failed' ? 'Không thể nghe thử hiệu ứng DJ. Hãy tắt rồi bật lại DJ.'
    : status === 'ready' ? 'DJ đã sẵn sàng. Giữ nguyên tốc độ khi nghe và xuất video.'
    : 'Giữ nguyên tốc độ khi nghe và xuất video.'

  return <section className="dj-studio" aria-labelledby="dj-title"
    onKeyDown={e => { if (e.code === 'Space') e.stopPropagation() }}>
    <div className="dj-header">
      <h3 id="dj-title"><Icon name="sliders" size={15}/>DJ / Nhạc sàn</h3>
      <button type="button" aria-label="Bật DJ" aria-pressed={dj.enabled} disabled={!settings}
        title="Bật hoặc tạm tắt DJ để so sánh, không đổi cài đặt EQ"
        onClick={() => setDj({ ...dj, enabled: !dj.enabled })}>
        <i aria-hidden="true"/>{dj.enabled ? 'Đang bật' : 'Đang tắt'}
      </button>
    </div>
    <div className="dj-flavors" role="group" aria-label="Phong cách DJ">
      {flavors.map(flavor => <button type="button" key={flavor.id} disabled={!settings}
        aria-pressed={saved?.style === flavor.id} title={flavor.description}
        onClick={() => setDj({ enabled: true, style: flavor.id,
          intensity: saved?.style === flavor.id ? saved.intensity : flavor.intensity })}>
        {flavor.name}
      </button>)}
    </div>
    <p className="dj-description">{saved ? selected.description : 'Chọn phong cách để bật hiệu ứng cho bài nhạc.'}</p>
    <Intensity key={dj.style} dj={dj}/>
    <p className="dj-note" data-status={status} aria-live="polite">{message}</p>
  </section>
}
