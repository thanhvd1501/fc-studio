import { memo, useEffect, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import {
  commands,
  type Project_Serialize as Project,
  type Layer_Serialize as Layer,
  type Signal,
} from './types/bindings'
import { addLayer, useEditor } from './stores/editor'
import { useLayerSelection } from './stores/workspace'
import { ClipControls, SceneSettings, selectMaster } from './SceneControls'
import { VideoLoops } from './VideoLoops'
import masters from '../../../assets/presets/masters.json'
import packs from '../../../assets/presets/studio.json'
import shader from '../../../assets/shaders/layer.wgsl?raw'
import { Icon } from './EditorUI'
import './inspector.css'

// Keep the original seven studio packs intact. New spectrum cards resolve
// the master by ID, so inserting a preset never changes their selection.
const spectrumIcons: Record<string, Parameters<typeof Icon>[0]['name']> = {
  'orbit-relay': 'scope',
  'iris-weave': 'disc',
  'capsule-rail': 'sliders',
  'mirror-steps': 'layers',
  'satin-delta': 'aurora',
  'phase-scope': 'wave',
  'nova-dust': 'spark',
  'photon-mesh': 'grid',
  'studio-five': 'sliders',
  'quiet-wings': 'beams',
}

function packIcon(pack: (typeof packs)[number]) {
  switch (pack.particles) {
    case 'champagne': return 'spark'
    case 'neonRain': return 'film'
    case 'embers': return 'disc'
    case 'flares': return 'beams'
    case 'stardust': return 'wave'
    default: return pack.atmosphere === 'horizon' ? 'scope' : 'aurora'
  }
}

const edit = (fn: (p: Project) => void) => useEditor.getState().edit(fn)
const main = (p: Project) => p.compositions.find((c) => c.id === p.mainCompositionId)

function Code({
  value,
  wgsl = false,
  save,
}: {
  value: string
  wgsl?: boolean
  save: (v: string) => void
}) {
  const [code, set] = useState(value)
  const [error, report] = useState('')
  useEffect(() => {
    set(value)
  }, [value])
  useEffect(() => {
    if (code === value) {
      report('')
      return
    }
    let active = true
    const timer = setTimeout(async () => {
      try {
        if (!isTauri()) throw Error('Cần ứng dụng desktop để chạy mã')
        if (wgsl || code.trim()) {
          const result = await commands.validateCode(wgsl, code)
          if (result.status === 'error') throw Error(result.error.message)
        }
        if (active) {
          report('')
          save(code)
        }
      } catch (e) {
        if (active) report(String(e))
      }
    }, 450)
    return () => {
      active = false
      clearTimeout(timer)
    }
  }, [code, value, wgsl])
  return (
    <>
      <textarea
        spellCheck={false}
        aria-label={wgsl ? 'WGSL' : 'Rhai'}
        rows={wgsl ? 14 : 2}
        placeholder="signal + beat * 0.25"
        value={code}
        onChange={(e) => set(e.target.value)}
      />
      {error && <pre role="alert">{error}</pre>}
    </>
  )
}

function Layers({ p }: { p: Project }) {
  const id = useLayerSelection(s => s.id)
  const select = (id: string) => useLayerSelection.setState({ id })
  const layers = main(p)?.layers ?? []
  const l = layers.find((v) => v.id === id) ?? layers.at(-1)
  function change(fn: (v: Layer) => void) {
    edit((d) => {
      const row = main(d)?.layers.find((v) => v.id === l?.id)
      if (row) fn(row)
    })
  }
  const targets = l ? ['opacity', ...Object.keys(l.transform)] : []
  return (
    <>
      <button
        onClick={() => {
          addLayer()
          select('')
        }}
      >
        ＋ Thêm đối tượng
      </button>
      {l && (
        <div key={l.id}>
          <select aria-label="Chọn lớp" value={l.id} onChange={(e) => select(e.target.value)}>
            {layers.map((row) => (
              <option key={row.id} value={row.id}>
                {row.name} · {row.kind}
              </option>
            ))}
          </select>
          <label>
            Khóa
            <input
              type="checkbox"
              checked={l.locked}
              onChange={() => change((v) => (v.locked = !v.locked))}
            />
          </label>
          <fieldset disabled={l.locked}>
            <label>
              Tên
              <input value={l.name} onChange={(e) => change((v) => (v.name = e.target.value))} />
            </label>
            <label>
              Hiện
              <input
                type="checkbox"
                checked={l.visible}
                onChange={() => change((v) => (v.visible = !v.visible))}
              />
            </label>
            <label>
              Hòa trộn
              <select
                value={l.blendMode}
                onChange={(e) => change((v) => (v.blendMode = e.target.value as Layer['blendMode']))}
              >
                {['normal', 'screen', 'add', 'multiply', 'overlay'].map((k) => (
                  <option key={k}>{k}</option>
                ))}
              </select>
            </label>
            {['video', 'image', 'preComp'].includes(l.kind) && (
              <label>
                Nguồn
                <input
                  value={l.sourceId ?? ''}
                  onChange={(e) => change((v) => (v.sourceId = e.target.value))}
                />
              </label>
            )}
            {(['startMs', 'endMs', 'opacity'] as const).map((k) => (
              <label key={k}>
                {k}
                <input
                  type="number"
                  min={0}
                  max={k === 'opacity' ? 1 : undefined}
                  step={k === 'opacity' ? 0.01 : 1}
                  value={l[k] ?? 0}
                  onChange={(e) => change((v) => (v[k] = +e.target.value))}
                />
              </label>
            ))}
            {(Object.keys(l.transform) as Array<keyof Layer['transform']>).map((k) => (
              <label key={k}>
                {k}
                <input
                  type="number"
                  step={k === 'rotation' ? 1 : 0.01}
                  value={l.transform[k] ?? 0}
                  onChange={(e) => change((v) => (v.transform[k] = +e.target.value))}
                />
              </label>
            ))}
            <h4>Điều khiển theo âm thanh</h4>
            {l.audioBindings.map((b, i) => {
              const patch = (fields: Partial<typeof b>) =>
                change((v) => Object.assign(v.audioBindings[i]!, fields))
              return (
                <section key={i}>
                  <label>
                    Bật
                    <input
                      type="checkbox"
                      checked={b.enabled}
                      onChange={() => patch({ enabled: !b.enabled })}
                    />
                  </label>
                  <label>
                    Thuộc tính
                    <select value={b.parameter} onChange={(e) => patch({ parameter: e.target.value })}>
                      {[...targets, 'height'].map((k) => (
                        <option key={k}>{k}</option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Tín hiệu
                    <select
                      value={b.signal ?? 'band'}
                      onChange={(e) => patch({ signal: e.target.value as Signal })}
                    >
                      <option value="band">Dải FFT</option>
                      <option value="drums">Kick / Drum</option>
                      <option value="bass">Bass</option>
                      <option value="vocals">Vocal</option>
                    </select>
                  </label>
                  {b.signal &&
                    b.signal !== 'band' &&
                    (!p.stems || p.stems.source !== p.audioSettings.track) && (
                      <small>Tách stem trong Tài sản trước khi dùng.</small>
                    )}
                  {(['band', 'min', 'max', 'amount', 'attack', 'release'] as const).map((k) => {
                    const ms = k === 'attack' || k === 'release'
                    return k === 'band' && b.signal && b.signal !== 'band' ? null : (
                      <label key={k}>
                        {k}
                        {ms ? ' (ms)' : ''}
                        <input
                          type="number"
                          min={ms || k === 'band' || k === 'amount' ? 0 : -10000}
                          max={ms ? 2000 : k === 'band' ? 255 : k === 'amount' ? 1 : 10000}
                          step={ms || k === 'band' ? 1 : 0.01}
                          value={b[k] ?? 0}
                          onChange={(e) => patch({ [k]: +e.target.value })}
                        />
                      </label>
                    )
                  })}
                  <small>Rhai · signal, beat, time (s)</small>
                  <Code
                    value={b.expression ?? ''}
                    save={(expression) => patch({ expression: expression.trim() || null })}
                  />
                  <button onClick={() => change((v) => v.audioBindings.splice(i, 1))}>
                    Gỡ liên kết
                  </button>
                </section>
              )
            })}
            <button
              disabled={l.audioBindings.length >= 32}
              onClick={() =>
                change((v) =>
                  v.audioBindings.push({
                    parameter: 'scale',
                    band: 0,
                    signal: 'band',
                    enabled: true,
                    min: 1,
                    max: 1.4,
                    attack: 30,
                    release: 180,
                    amount: 1,
                    expression: null,
                  }),
                )
              }
            >
              ＋ AudioBinding
            </button>
          </fieldset>
        </div>
      )}
      <details>
        <summary>WGSL · Tất cả các lớp</summary>
        <Code wgsl value={p.layerShader ?? shader} save={(v) => edit((d) => (d.layerShader = v))} />
        <button onClick={() => edit((d) => (d.layerShader = null))}>Shader mặc định</button>
      </details>
    </>
  )
}

export const Inspector = memo(function Inspector() {
  const tab = useLayerSelection(s => s.tab)
  const set = (tab: number) => useLayerSelection.setState({ tab })
  const p = useEditor((s) => (tab === 0 ? Boolean(s.project) : s.project))
  const currentPreset = useEditor(s => tab === 0 ? s.project?.sceneFx?.preset : null)
  const [status, show] = useState('')
  const [busy, working] = useState(false)
  useEffect(() => {
    if (!isTauri()) return
    const off = listen<[string, number, number]>('ai-progress', ({ payload: [name, n, total] }) =>
      show(name + ' · ' + (total ? Math.round((n * 100) / total) + '%' : n + ' B')),
    )
    return () => {
      void off.then((stop) => stop())
    }
  }, [])
  async function analyze(depth: boolean) {
    working(true)
    show('Đang chuẩn bị DirectML…')
    try {
      const r = await commands.analyzeMedia(depth)
      if (r.status === 'error') throw Error(r.error.message)
      edit((d) => (d[depth ? 'depthMap' : 'stems'] = r.data))
      show('Đã xử lý · ' + r.data.path)
    } catch (e) {
      show(String(e))
    } finally {
      working(false)
    }
  }
  async function recover() {
    try {
      const r = await commands.recoverProject()
      if (r.status === 'error') throw Error(r.error.message)
      useEditor.getState().commit(r.data)
      show('Đã khôi phục autosave.mvproj')
    } catch (e) {
      show(String(e))
    }
  }
  if (!p) return null
  return (
    <div className="deep-inspector">
      <nav>
        {['Phòng thu', 'Các lớp', 'Tài sản', 'Nhà xây dựng'].map((t, i) => (
          <button key={t} aria-pressed={tab === i} onClick={() => set(i)}>
            {t}
          </button>
        ))}
      </nav>
      {tab === 0 && (
        <>
          <h4>Thư viện mẫu 4K</h4>
          {packs.map((pack) => (
            <button
              key={pack.name}
              className="pack-card"
              onClick={() =>
                edit((d) => {
                  const scene = masters[pack.master]!.scene
                  d.sceneFx = {
                    ...scene,
                    atmosphere: pack.atmosphere,
                    particles: pack.particles,
                  } as Project['sceneFx']
                })
              }
            >
              <Icon name={packIcon(pack)} size={20} />
              <span>{pack.name}<small>{masters[pack.master]?.name}</small></span>
            </button>
          ))}
          <h4>Phổ nhạc · Studio</h4>
          {masters.map((master, index) => master.description && (
            <button
              key={master.scene.preset}
              className="pack-card spectrum-card"
              aria-pressed={currentPreset === master.scene.preset}
              onClick={() => selectMaster(index)}
            >
              <Icon name={spectrumIcons[master.scene.preset] ?? 'wave'} size={20} />
              <span>{master.name}<small>{master.description}</small></span>
            </button>
          ))}
          <button onClick={() => set(3)}>Tùy chỉnh phổ trong Nhà xây dựng</button>
        </>
      )}
      {typeof p === 'object' && tab === 1 && <Layers p={p} />}
      {typeof p === 'object' && tab === 2 && (
        <>
          <VideoLoops />
          <ClipControls quick={false} />
          <ClipControls quick />
          <h4>AI · DirectML</h4>
          <button
            disabled={busy || !isTauri() || !p.quickMetadata.backgroundMedia || !!p.quickMetadata.loopBackground?.enabled}
            title={p.quickMetadata.loopBackground?.enabled ? 'Ẩn video nền để tạo chiều sâu từ ảnh nền.' : undefined}
            onClick={() => void analyze(true)}
          >
            Tạo chiều sâu 3D
          </button>
          {p.depthMap && <button onClick={() => edit((d) => (d.depthMap = null))}>Gỡ parallax</button>}
          <small>{p.audioSettings.track}</small>
          <button
            disabled={busy || !isTauri() || !p.audioSettings.track}
            onClick={() => void analyze(false)}
          >
            Tách Drum · Bass · Vocal
          </button>
          <p role="status">{status}</p>
          <button disabled={!isTauri()} onClick={() => void recover()}>
            Khôi phục autosave.mvproj
          </button>
        </>
      )}
      {typeof p === 'object' && tab === 3 && (
        <>
          <h4>Scene Architect</h4>
          <div className="scene-grid">
            {[
              [3840, 2160],
              [2160, 3840],
              [1080, 1920],
              [2160, 2160],
            ].map(([w, h]) => (
              <button
                key={w + 'x' + h}
                onClick={() =>
                  edit((d) => {
                    const c = main(d)
                    if (c && w && h) {
                      c.width = w
                      c.height = h
                    }
                  })
                }
              >
                {w} × {h}
              </button>
            ))}
          </div>
          <SceneSettings project={p} quick />
          <button
            onClick={() => {
              addLayer()
              set(1)
            }}
          >
            ＋ Lớp hình
          </button>
          {main(p)?.layers.map((l, i) => (
            <button
              key={l.id}
              disabled={!i || l.locked}
              onClick={() =>
                edit((d) => {
                  const a = main(d)?.layers
                  if (a) a.splice(i - 1, 0, ...a.splice(i, 1))
                })
              }
            >
              ↑ {l.name}
            </button>
          ))}
        </>
      )}
    </div>
  )
})
