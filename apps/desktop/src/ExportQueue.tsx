import { Icon } from './EditorUI'
import { useEditor } from './stores/editor'
import { Channel, isTauri } from '@tauri-apps/api/core'
import { useRef, useState } from 'react'
import {
  commands, type AspectRatio, type ExportConfig_Serialize, type Project_Serialize, type Resolution,
} from './types/bindings'

type Row = { id: number; path: string; state: number; status: string }
const resolutions: [Resolution, string][] = [['hd720p','720p'],['fullHd1080p','1080p'],['qhd1440p','1440p'],['uhd4K','4K']]
const aspects: [AspectRatio, string][] = [['landscape16x9','16:9'],['portrait9x16','9:16'],['square1x1','1:1']]

export function ExportQueue() {
  const dialog = useRef<HTMLDialogElement>(null)
  const meters = useRef(new Map<number, HTMLCanvasElement>())
  const progress = useRef(new Map<number, string>())

  function drawProgress(id: number) {
    const canvas = meters.current.get(id)
    const context = canvas?.getContext('2d')
    if (!canvas || !context) return
    context.clearRect(0, 0, canvas.width, canvas.height)
    context.fillStyle = '#c1f3df'
    context.font = '14px system-ui'
    context.fillText(progress.current.get(id) ?? '', 0, 16)
  }
  const [path,setPath] = useState('')
  const [project,setProject] = useState<Project_Serialize>()
  const [config,setConfig] = useState<ExportConfig_Serialize>()
  const [rows,setRows] = useState<Row[]>([])
  const [message,setMessage] = useState('')
  const [busy,setBusy] = useState(false)

  async function run(action: () => Promise<void>) {
    setBusy(true)
    setMessage('')
    try { await action() } catch (e) { setMessage(e instanceof Error ? e.message : String(e)) } finally { setBusy(false) }
  }
  async function load() {
    const result = await commands.loadExportProject(path.trim())
    if (result.status === 'error') throw Error(result.error.message)
    setProject(result.data)
    setConfig(result.data.exportConfig)
  }
  async function chooseOutput() {
    if (!config) return
    if (!isTauri()) throw Error('Hãy mở ứng dụng Windows để chọn nơi lưu video.')
    const result = await commands.chooseExportFile(config.outputPath?.trim() ?? '')
    if (result.status === 'error') throw Error(result.error.message)
    if (result.data) setConfig({ ...config, outputPath: result.data })
  }
  async function enqueue() {
    if (!project || !config?.outputPath) return
    const output = config.outputPath.trim()
    const channel = new Channel<unknown>()
    let previousState: number | undefined
    let resolvedOutput = output
    channel.onmessage = packet => {
      if (!(packet instanceof ArrayBuffer) || packet.byteLength < 13) return
      const data = new DataView(packet)
      const state = data.getUint8(0)
      const id = data.getUint32(1,true)
      if (state === 0) resolvedOutput = new TextDecoder().decode(packet.slice(13))
      if (state === 1) {
        const percent = data.getFloat32(5, true)
        const fps = data.getFloat32(9, true)
        progress.current.set(id, `${percent.toFixed(1)}% · ${fps.toFixed(1)} fps`)
        drawProgress(id)
      } else {
        progress.current.delete(id)
      }
      if (state === previousState) return
      previousState = state
      const status = state === 0 ? 'Queued' : state === 1 ? 'Exporting'
        : state === 2 ? 'Complete' : new TextDecoder().decode(packet.slice(13))
      setRows(list => [...list.filter(row => row.id !== id), { id, path: resolvedOutput, state, status }]
        .sort((a, b) => a.id - b.id))
    }
    const result = await commands.enqueueExport(project, { ...config, outputPath: output }, channel)
    if (result.status === 'error') throw Error(result.error.message)
  }
  async function cancel(id:number) {
    const result=await commands.cancelExport(id)
    if(result.status==='error') throw Error(result.error.message)
  }

  return <><button className="export-button" onClick={() => { const current = useEditor.getState().project; setMessage(''); if(current){setProject(current);setConfig(current.exportConfig)} dialog.current?.showModal() }}>Export <Icon name="arrowUpRight" size={15}/></button>
    <dialog ref={dialog} className="export-dialog" aria-label="Render queue">
      <header><h2>Render queue</h2><button onClick={() => dialog.current?.close()} aria-label="Close render queue" className="icon-button"><Icon name="close"/></button></header>
      <label>Project file (.mvproj)<input value={path} disabled={busy} onChange={e => { setPath(e.target.value); setProject(undefined); setConfig(undefined) }} /></label>
      <button disabled={busy || !path.trim()} onClick={() => void run(load)}>Load project</button>
      {project && config && <fieldset disabled={busy}><legend>{project.name}</legend>
        <div className="export-options"><label>Resolution<select value={config.resolution} onChange={e=>setConfig({...config,resolution:e.target.value as Resolution})}>{resolutions.map(([v,label])=><option key={v} value={v}>{label}</option>)}</select></label>
        <label>Aspect ratio<select value={config.aspectRatio} onChange={e=>setConfig({...config,aspectRatio:e.target.value as AspectRatio})}>{aspects.map(([v,label])=><option key={v} value={v}>{label}</option>)}</select></label>
        <label>FPS<input type="number" min="1" max="240" value={config.fps} onChange={e=>setConfig({...config,fps:Number(e.target.value)})}/></label></div>
        <label>Audio<select value={!config.includeAudio?'off':config.losslessAudio?'alac':'aac'} onChange={e=>setConfig({...config,includeAudio:e.target.value!=='off',losslessAudio:e.target.value==='alac'})}><option value="aac">AAC 320 kbps</option><option value="alac">Lossless (ALAC)</option><option value="off">Video only</option></select></label>
        <label>Output MP4 path<input placeholder="Nhập đường dẫn đến thư mục hoặc tệp .mp4"
          value={config.outputPath ?? ''} onChange={e=>{ setMessage(''); setConfig({...config,outputPath:e.target.value}) }}/></label>
        <div className="export-actions">
          <button onClick={()=>void run(chooseOutput)}>Chọn nơi lưu…</button>
          <button disabled={!config.outputPath?.trim()} onClick={()=>void run(enqueue)}>Add to queue</button>
        </div>
      </fieldset>}
      {message && <p role="alert">{message}</p>}
      <ul>{rows.map(row => <li key={row.id}>
        <strong>{row.path}</strong><span>{row.status}</span>
        {row.state === 1 && <canvas width={200} height={20} aria-label="Export percentage and frames per second"
          ref={canvas => {
            if (canvas) {
              meters.current.set(row.id, canvas)
              drawProgress(row.id)
            } else {
              meters.current.delete(row.id)
            }
          }} />}
        {row.state < 2 && <button onClick={() => void run(() => cancel(row.id))}>Cancel</button>}
      </li>)}</ul>
    </dialog></>
}
