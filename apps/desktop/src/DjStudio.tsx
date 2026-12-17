import { Icon } from './EditorUI'
import { DjRange } from './DjRange'
import { DjRemix } from './DjRemix'
import { useEditor } from './stores/editor'
import type { AudioSettings_Serialize } from './types/bindings'
import './dj-studio.css'

type Dj = NonNullable<AudioSettings_Serialize['dj']>
type DjControls = NonNullable<Dj['controls']>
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

const standard: DjControls = { bass: 100, drive: 100, pump: 100, echo: 100, levelMatch: false }
const knobs = [
  ['bass', 'Bass', 'Độ dày và lực dải trầm.'],
  ['drive', 'Drive', 'Tăng độ gằn và hài âm.'],
  ['pump', 'Pump', 'Độ nhún của âm lượng theo kick và bass.'],
  ['echo', 'Echo', 'Mức tiếng vọng stereo ngắn.'],
] as const

function setDj(change: (current: Dj) => Dj) {
  const { project, edit } = useEditor.getState()
  const saved = project?.audioSettings.dj
  const next = change(saved ?? { enabled: false, style: club.id, intensity: club.intensity })
  if (!project || (saved && saved.enabled === next.enabled &&
      saved.style === next.style && saved.intensity === next.intensity &&
      saved.controls === next.controls)) return
  edit(p => { p.audioSettings.dj = next })
}

function DjAdvanced({ dj, available }: { dj: Dj; available: boolean }) {
  const controls = { ...standard, ...dj.controls }
  const changed = knobs.some(([key]) => controls[key] !== standard[key]) || controls.levelMatch
  const update = (patch: Partial<DjControls>) =>
    setDj(current => ({ ...current, controls: { ...standard, ...current.controls, ...patch } }))
  return <details className="dj-details">
    <summary>Điều khiển nâng cao{changed && <span className="dj-detail-badge">Đã chỉnh</span>}</summary>
    <div className="dj-details-body">
      <p className="dj-note">100% là mức của mẫu đang chọn. Khi đổi mẫu, các tỷ lệ này được giữ lại.</p>
      <div className="dj-knobs">
        {knobs.map(([key, label, title]) => <DjRange key={key} label={label} value={controls[key]}
          max={200} disabled={!available || !dj.enabled} title={title}
          onCommit={value => update({ [key]: value })}/>)}
      </div>
      <label className="dj-checkbox" title="Chỉ hạ mức bản DJ khi cần, không khuếch đại âm thanh.">
        <input type="checkbox" checked={controls.levelMatch} disabled={!available || !dj.enabled}
          onChange={e => update({ levelMatch: e.currentTarget.checked })}/>
        <span>Cân mức A/B<small>Chỉ giảm âm lượng bản DJ để dễ so sánh.</small></span>
      </label>
      <button type="button" disabled={!available || !changed}
        onClick={() => setDj(current => {
          const reset = { ...current }
          delete reset.controls
          return reset
        })}>Đặt lại điều khiển nâng cao</button>
    </div>
  </details>
}

export function DjStudio({ visible }: { visible: boolean }) {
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

  return <section className="dj-studio" aria-labelledby="dj-title" hidden={!visible}
    onKeyDown={e => { if (e.code === 'Space') e.stopPropagation() }}>
    <div className="dj-header">
      <h3 id="dj-title"><Icon name="sliders" size={15}/>DJ / Nhạc sàn</h3>
      <button type="button" aria-label="Bật DJ" aria-pressed={dj.enabled} disabled={!settings}
        title="Bật hoặc tạm tắt DJ để so sánh, không đổi cài đặt EQ"
        onClick={() => setDj(current => ({ ...current, enabled: !current.enabled }))}>
        <i aria-hidden="true"/>{dj.enabled ? 'Đang bật' : 'Đang tắt'}
      </button>
    </div>
    <div className="dj-flavors" role="group" aria-label="Phong cách DJ">
      {flavors.map(flavor => <button type="button" key={flavor.id} disabled={!settings}
        aria-pressed={saved?.style === flavor.id} title={flavor.description}
        onClick={() => setDj(current => ({ ...current, enabled: true, style: flavor.id,
          intensity: saved?.style === flavor.id ? current.intensity : flavor.intensity }))}>
        {flavor.name}
      </button>)}
    </div>
    <p className="dj-description">{saved ? selected.description : 'Chọn phong cách để bật hiệu ứng cho bài nhạc.'}</p>
    <DjRange key={dj.style} label="Cường độ" name="Cường độ DJ" value={dj.intensity}
      disabled={!dj.enabled} onCommit={value => setDj(current => ({ ...current, intensity: value }))}/>
    <p className="dj-note" data-status={status} aria-live="polite">{message}</p>
    <DjAdvanced dj={dj} available={!!settings}/>
    <DjRemix visible={visible}/>
  </section>
}
