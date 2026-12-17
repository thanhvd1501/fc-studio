import { Icon } from './EditorUI'
import { togglePlayback, transport, useEditor } from './stores/editor'

export function TransportControls({ surface, duration }: { surface: 'preview' | 'timeline'; duration: number }) {
  const playing = useEditor(s => s.playing)
  const hasTrack = useEditor(s => Boolean(s.project?.audioSettings.track))
  const preview = surface === 'preview'
  const action = playing ? 'Tạm dừng' : 'Phát'
  return (
    <div className={`transport-controls ${surface}-transport`} role="group" aria-label={preview ? 'Xem trước' : 'Dòng thời gian'}>
      <button aria-label={preview ? 'Về đầu' : 'Timeline: Về đầu'} title="Về đầu (Home)" onClick={() => transport(0)}>
        <Icon name="skipStart" size={18}/>
      </button>
      <button aria-label={preview ? action : `Timeline: ${action}`} title={`${action} (Space)`} onClick={togglePlayback}>
        <Icon name={playing ? 'pause' : 'play'} size={20}/>
      </button>
      {preview && (
        <button className="replay-button" aria-label="Phát lại" title="Phát lại từ đầu" disabled={!hasTrack || !duration} onClick={() => transport(0, true)}>
          <Icon name="replay"/><span>Phát lại</span>
        </button>
      )}
      <button aria-label={preview ? 'Về cuối' : 'Timeline: Về cuối'} title="Về cuối (End)" onClick={() => transport(duration, false)}>
        <Icon name="skipEnd" size={18}/>
      </button>
    </div>
  )
}
