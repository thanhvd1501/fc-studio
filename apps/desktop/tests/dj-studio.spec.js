import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj','utf8'))
const song = 'C:\\Music\\Saigon nights.wav'
const remixPath = 'C:\\Music\\Saigon nights - Remix 125%.wav'
const styles = [
  ['DJ / Club','club',65], ['Nonstop','nonstop',68], ['Festival','festival',60],
  ['Bass Room','bassRoom',62], ['After Hours','afterHours',55],
]

async function mount(page, audio, prepare = p => p) {
  await page.addInitScript(({ project, remixPath }) => {
    let saved = project, id = 0
    const history = [], redo = []
    window.djHistory = []
    window.djProjects = []
    window.djNative = []
    window.djMock = {}
    window.Audio = class {
      constructor(url) { this.url = url; window.djNative.push(['sampleCreated', url]) }
      play() { window.djNative.push(['samplePlayed']); return Promise.resolve() }
      pause() { window.djNative.push(['samplePaused']) }
      load() {}
      removeAttribute() {}
    }
    const revoke = URL.revokeObjectURL
    URL.revokeObjectURL = url => { window.djNative.push(['sampleRevoked', url]); revoke(url) }
    window.isTauri = true
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label:'main' }, currentWebview: { label:'main' } },
      transformCallback: () => ++id, unregisterCallback() {},
      invoke: async (command, args) => {
        if (command === 'plugin:event|listen') return ++id
        if (command === 'editor_connect') {
          window.djFrame = (size, playing, status, ms) => {
            const packet = new DataView(new ArrayBuffer(size))
            packet.setUint32(0, ms, true)
            if (size >= 17) packet.setUint8(16, Number(playing))
            if (size === 18) packet.setUint8(17, status)
            args.events.onmessage(packet.buffer)
          }
          return saved
        }
        if (command === 'watch_preview') args.events.onmessage({ state:'ready' })
        if (command === 'editor_audio') {
          const {source, path} = args
          return [(source ?? path) === remixPath ? 12000 : 15000, false, [[-0.1,0.1]]]
        }
        if (command === 'choose_audio_file') return 'C:\\Music\\Saigon nights.wav'
        if (command === 'editor_transport') window.djNative.push([command, args])
        if (command === 'dj_estimate_bpm') return {bpm:128,confidence:86}
        if (command === 'choose_dj_remix_file') {
          window.djNative.push([command, args])
          if (window.djMock.waitPicker) await new Promise(resolve => { window.djMock.finishPicker = resolve })
          return window.djMock.cancelPicker ? null : remixPath
        }
        if (command === 'dj_render_remix') {
          window.djNative.push([command, args])
          return {path:remixPath,source:saved.audioSettings.track,durationMs:12000,peakDbfs:-1}
        }
        if (command === 'dj_audition_remix') {
          window.djNative.push([command, args])
          return new ArrayBuffer(48)
        }
        if (command === 'editor_commit') {
          if (args.action === 'edit') {
            history.push(saved)
            redo.length = 0
            saved = args.project
          } else if (args.action === 'undo' && history.length) {
            redo.push(saved)
            saved = history.pop()
          } else if (args.action === 'redo' && redo.length) {
            history.push(saved)
            saved = redo.pop()
          }
          window.djHistory.push(saved.audioSettings)
          window.djProjects.push(saved)
          return [saved, { canUndo: history.length > 0, canRedo: redo.length > 0 }]
        }
        return null
      },
    }
  }, { project: prepare({ ...structuredClone(fixture), audioSettings: audio }), remixPath })
  await page.goto('/')
  await expect(page.getByRole('button',{ name:'Nhanh', exact:true })).toHaveAttribute('aria-pressed','true')
  await expect(page.locator('.dj-studio')).toBeHidden()
  await page.getByRole('button',{ name:'Âm thanh', exact:true }).click()
  const panel = page.getByRole('region',{ name:'DJ / Nhạc sàn', exact:true })
  await expect(panel).toBeVisible()
  await expect(panel.getByRole('button',{name:'Bật DJ'})).toBeEnabled()
  return panel
}

function studioProject(p) {
  const main = p.compositions.find(c => c.id === p.mainCompositionId)
  main.durationMs = 15000
  main.preCompositionIds = []
  main.layers = [{ ...main.layers[0], kind:'image', startMs:0, endMs:15000 }]
  p.lyricDocument.lines = []
  p.transitions = []
  p.quickMetadata.backgroundMedia = 'C:\\Pictures\\back.webp'
  return p
}

test('five DJ styles preserve EQ, track and other settings; A/B, undo and redo survive edits', async ({ page }) => {
  const initial = { ...fixture.audioSettings, track:null, enabled:true, masterGainDb:-2.5 }
  delete initial.dj
  const panel = await mount(page, initial)
  const commits = () => page.evaluate(() => window.djHistory)
  const last = () => page.evaluate(() => window.djHistory.at(-1))
  const bypass = panel.getByRole('button',{name:'Bật DJ'})
  const slider = panel.getByRole('slider',{name:'Cường độ DJ'})
  expect(await commits()).toEqual([])
  await expect(panel).toContainText('Thêm âm thanh để nghe thử')
  await expect(slider).toBeDisabled()
  await expect(bypass).toHaveAttribute('aria-pressed','false')
  for (const [name, style, intensity] of styles) {
    const button = panel.getByRole('button',{ name, exact:true })
    await button.click()
    await expect(button).toHaveAttribute('aria-pressed','true')
    await expect(bypass).toHaveAttribute('aria-pressed','true')
    await expect(slider).toHaveValue(String(intensity))
    await expect.poll(last).toEqual({ ...initial, dj:{ enabled:true, style, intensity } })
  }
  const beforeLoad = await last()
  await page.getByRole('button',{ name:'+ Thêm âm thanh', exact:true }).click()
  await expect.poll(last).toEqual({ ...beforeLoad, track:song })
  await expect(panel).toContainText('Giữ nguyên tốc độ')
  await panel.getByRole('button',{ name:'Nonstop', exact:true }).click()
  await expect(panel).toContainText('Không tự nối bài')
  await expect.poll(last).toEqual({ ...initial, track:song, dj:{ enabled:true, style:'nonstop', intensity:68 } })
  const count = (await commits()).length
  await slider.scrollIntoViewIfNeeded()
  const box = await slider.boundingBox()
  await page.mouse.move(box.x+box.width*0.68, box.y+box.height/2)
  await page.mouse.down()
  await page.mouse.move(box.x+box.width*0.33, box.y+box.height/2, {steps:10})
  expect(Number(await slider.inputValue())).toBeLessThan(40)
  expect(await commits()).toHaveLength(count)
  await page.mouse.up()
  const value = Number(await slider.inputValue())
  await expect.poll(commits).toHaveLength(count+1)
  await expect.poll(last).toEqual({ ...initial, track:song, dj:{ enabled:true, style:'nonstop', intensity:value } })
  await slider.press('ArrowRight')
  await expect.poll(last).toEqual({ ...initial, track:song, dj:{ enabled:true, style:'nonstop', intensity:value+1 } })
  await bypass.click()
  await expect(slider).toBeDisabled()
  await expect.poll(last).toEqual({ ...initial, track:song, dj:{ enabled:false, style:'nonstop', intensity:value+1 } })
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(slider).toBeEnabled()
  await expect(slider).toHaveValue(String(value+1))
  await page.getByRole('button',{name:'Redo',exact:true}).click()
  await expect(slider).toBeDisabled()
  await bypass.click()
  await expect.poll(last).toEqual({ ...initial, track:song, dj:{ enabled:true, style:'nonstop', intensity:value+1 } })
  await page.getByRole('button',{name:'Nhanh',exact:true}).click()
  await expect(page.locator('.dj-studio')).toBeHidden()
  await page.getByRole('button',{name:'Âm thanh',exact:true}).click()
  await expect(slider).toHaveValue(String(value+1))
})

test('native DJ preparation state and transport coexist with legacy frames', async ({page}) => {
  const panel = await mount(page, { ...fixture.audioSettings, track:song, enabled:true,
    dj:{ enabled:true, style:'club', intensity:65 } })
  const send = (...args) => page.evaluate(args => window.djFrame(...args), args)
  const transport = () => page.evaluate(async () => {
    const { realtime, useEditor } = await import('/src/stores/editor.ts')
    return [realtime.position, useEditor.getState().playing, useEditor.getState().djPreview]
  })
  await send(18, true, 1, 1024)
  await expect(panel).toContainText('Đang xử lý hiệu ứng DJ')
  expect(await transport()).toEqual([1024, true, 'preparing'])
  await send(18, true, 2, 1111)
  await expect(panel).toContainText('DJ đã sẵn sàng')
  await send(18, false, 3, 1350)
  await expect(panel).toContainText('Hãy tắt rồi bật lại DJ')
  expect(await transport()).toEqual([1350, false, 'failed'])
  await panel.getByRole('button',{name:'Bật DJ'}).click()
  await expect(panel).toContainText('không qua DJ')
  await send(17, true, 0, 1600)
  expect(await transport()).toEqual([1600, true, 'idle'])
  await send(16, false, 0, 1690)
  expect(await transport()).toEqual([1690, true, 'idle'])
  await send(19, false, 0, 1790)
  expect(await transport()).toEqual([1690, true, 'idle'])
})

test('loaded project retains saved style and mix; controls fit minimum panel and support 0–100%', async ({page}) => {
  const audio = { ...fixture.audioSettings, track:song, enabled:true,
    dj:{ enabled:true, style:'bassRoom', intensity:41 } }
  const panel = await mount(page, audio)
  const slider = panel.getByRole('slider',{ name:'Cường độ DJ' })
  await expect(panel.getByRole('button',{name:'Bass Room'})).toHaveAttribute('aria-pressed','true')
  await expect(slider).toHaveValue('41')
  expect(await page.evaluate(() => window.djHistory)).toEqual([])
  await page.setViewportSize({width:980,height:640})
  await page.evaluate(async () => {
    const {useWorkspaceStore} = await import('/src/stores/workspace.ts')
    useWorkspaceStore.getState().setPanelSize('left',210)
  })
  expect(await panel.evaluate(el => [el, ...el.querySelectorAll('button')].every(x =>
    x.scrollWidth <= x.clientWidth && x.scrollHeight <= x.clientHeight))).toBe(true)
  await slider.press('Home')
  await expect(slider).toHaveValue('0')
  await expect(panel).toContainText('Tăng cường độ')
  await slider.press('End')
  await expect(slider).toHaveValue('100')
  await expect.poll(() => page.evaluate(() => window.djHistory.at(-1))).toEqual({
    ...audio, dj:{ ...audio.dj, intensity:100 } })
})

test('DJ controls retain custom ratios across styles and reset with one undoable edit', async ({page}) => {
  const original = { ...fixture.audioSettings, track:song, enabled:true, dj:{enabled:true, style:'club', intensity:65} }
  const panel = await mount(page, original)
  await panel.getByText('Điều khiển nâng cao',{exact:true}).click()
  const rows = Object.fromEntries(['Bass','Drive','Pump','Echo'].map(name => [name,panel.getByRole('slider',{name,exact:true})]))
  for (const slider of Object.values(rows)) await expect(slider).toHaveValue('100')
  await rows.Bass.press('End')
  await rows.Echo.press('Home')
  await panel.getByRole('checkbox',{name:/Cân mức A\/B/}).check()
  await panel.getByRole('button',{name:'Nonstop',exact:true}).click()
  await expect(rows.Bass).toHaveValue('200')
  await expect(rows.Echo).toHaveValue('0')
  const last = () => page.evaluate(() => window.djHistory.at(-1))
  const adjusted = {bass:200,drive:100,pump:100,echo:0,levelMatch:true}
  await expect.poll(last).toEqual({ ...original,dj:{enabled:true,style:'nonstop',intensity:68,controls:adjusted} })
  await panel.getByRole('button',{name:'Đặt lại điều khiển nâng cao'}).click()
  await expect(rows.Echo).toHaveValue('100')
  await expect.poll(last).toEqual({ ...original,dj:{enabled:true,style:'nonstop',intensity:68} })
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(rows.Echo).toHaveValue('0')
  await expect(panel.getByRole('checkbox',{name:/Cân mức A\/B/})).toBeChecked()
  await panel.locator('summary').filter({hasText:'Tempo bản remix'}).click()
  await page.setViewportSize({width:980,height:640})
  await page.evaluate(async () => {
    const {useWorkspaceStore} = await import('/src/stores/workspace.ts')
    useWorkspaceStore.getState().setPanelSize('left',210)
  })
  expect(await panel.evaluate(el => [el, ...el.querySelectorAll('summary,button,input')].every(x =>
    x.scrollWidth <= x.clientWidth + 1))).toBe(true)
})

test('separate WAV fits the static scene, supports BPM and audition, and undo restores the original audio', async ({page}) => {
  const audio = { ...fixture.audioSettings, track:song, enabled:true, eqMode:'global', eqEnabled:true, masterGainDb:-3,
    dj:{enabled:true,style:'club',intensity:65,controls:{bass:150,drive:100,pump:75,echo:20,levelMatch:true}} }
  const panel = await mount(page, audio, studioProject)
  await panel.locator('summary').filter({hasText:'Tempo bản remix'}).click()
  await panel.getByRole('button',{name:'Đo BPM'}).click()
  await expect(panel.getByRole('spinbutton',{name:'BPM nguồn'})).toHaveValue('128')
  await expect(panel).toContainText('Độ tin cậy 86%')
  await panel.getByRole('slider',{name:'Tốc độ WAV'}).press('End')
  await expect(panel.getByLabel('BPM đích')).toHaveText('160.0')
  await panel.getByRole('spinbutton',{name:'BPM nguồn'}).fill('120')
  await expect(panel.getByLabel('BPM đích')).toHaveText('150.0')
  expect(await page.evaluate(() => window.djHistory)).toEqual([])
  const save = panel.getByRole('button',{name:'Tạo WAV…'})
  await page.evaluate(() => { window.djMock.cancelPicker = true })
  await save.click()
  await expect(save).toBeEnabled()
  await expect(panel.getByRole('region',{name:'Bản WAV đã tạo'})).toHaveCount(0)
  await page.evaluate(() => { window.djMock.cancelPicker = false })
  await save.click()
  const result = panel.getByRole('region',{name:'Bản WAV đã tạo'})
  await expect(result).toContainText('Saigon nights - Remix 125%.wav')
  expect(await page.evaluate(() => window.djHistory)).toEqual([])
  const recent = () => page.evaluate(() => window.djNative)
  expect(await recent()).toContainEqual(['dj_render_remix',{tempoPercent:125,outputPath:remixPath}])
  await page.evaluate(() => window.djFrame(18,true,2,3500))
  await result.getByRole('spinbutton',{name:'Nghe từ (giây)'}).fill('2.5')
  await result.getByRole('button',{name:'Nghe thử tối đa 20 giây'}).click()
  await expect(result.getByRole('button',{name:'Dừng nghe thử'})).toBeVisible()
  const events = await recent()
  expect(events).toContainEqual(['dj_audition_remix',{path:remixPath,startMs:2500}])
  expect(events.findIndex(([name]) => name === 'editor_transport')).toBeLessThan(events.findIndex(([name]) => name === 'samplePlayed'))
  expect(events).toContainEqual(['editor_transport',{position:3500,playing:false}])
  await page.getByRole('button',{name:'Viz',exact:true}).click()
  await expect.poll(recent).toContainEqual(['sampleRevoked',events.find(([name]) => name === 'sampleCreated')[1]])
  await page.getByRole('button',{name:'Âm thanh',exact:true}).click()
  await expect(result).toBeVisible()
  await result.getByRole('button',{name:'Dùng bản remix',exact:true}).click()
  const lastProject = () => page.evaluate(() => window.djProjects.at(-1))
  await expect.poll(async () => (await lastProject())?.audioSettings.track).toBe(remixPath)
  const p = await lastProject()
  expect(p.audioSettings).toEqual({...audio,track:remixPath,masterGainDb:0,eqEnabled:false,dj:{...audio.dj,enabled:false}})
  const main = p.compositions.find(c => c.id === p.mainCompositionId)
  expect(main.durationMs).toBe(12000)
  expect(main.layers[0].endMs).toBe(12000)
  expect(p.quickMetadata.backgroundMedia).toBe('C:\\Pictures\\back.webp')
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect.poll(async () => (await lastProject())?.audioSettings).toEqual(audio)
})

test('remix rechecks the source before rendering; timed projects require confirmation and keep their markers', async ({page}) => {
  const audio = { ...fixture.audioSettings, track:song, enabled:true, eqMode:'track', eqEnabled:true }
  const prepare = p => {
    studioProject(p)
    const main = p.compositions.find(c => c.id === p.mainCompositionId)
    main.layers[0].startMs = 900
    return p
  }
  const panel = await mount(page, audio, prepare)
  await panel.locator('summary').filter({hasText:'Tempo bản remix'}).click()
  const save = panel.getByRole('button',{name:'Tạo WAV…'})
  await page.evaluate(() => { window.djMock.waitPicker = true })
  await save.click()
  await page.waitForFunction(() => !!window.djMock.finishPicker)
  // Simulate a change in the editor while the OS dialog is open.
  await page.evaluate(async () => {
    const {useEditor} = await import('/src/stores/editor.ts')
    window.oldDjProject = useEditor.getState().project
    useEditor.setState({project:{...window.oldDjProject,audioSettings:{...window.oldDjProject.audioSettings,track:'another.wav'}}})
    window.djMock.waitPicker = false
    window.djMock.finishPicker()
  })
  await expect(panel).toContainText('Nhạc hoặc hiệu ứng đã thay đổi')
  const commands = () => page.evaluate(() => window.djNative.map(args => args[0]))
  expect(await commands()).not.toContain('dj_render_remix')
  await page.evaluate(async () => {
    const {useEditor} = await import('/src/stores/editor.ts')
    useEditor.setState({project:window.oldDjProject})
  })
  await save.click()
  const result = panel.getByRole('region',{name:'Bản WAV đã tạo'})
  await result.getByRole('button',{name:'Dùng bản remix',exact:true}).click()
  const prompt = result.getByRole('group',{name:'Xác nhận đổi bài có mốc thời gian'})
  await expect(prompt).toContainText('có thể lệch nhịp')
  await expect(prompt).toContainText('cuối video có thể im lặng')
  await prompt.getByRole('button',{name:'Hủy'}).click()
  expect(await page.evaluate(() => window.djHistory)).toEqual([])
  await result.getByRole('button',{name:'Dùng bản remix',exact:true}).click()
  await prompt.getByRole('button',{name:'Dùng và giữ mốc'}).click()
  const getLast = () => page.evaluate(() => window.djProjects.at(-1))
  await expect.poll(async () => (await getLast())?.audioSettings.track).toBe(remixPath)
  const p = await getLast()
  expect(p.audioSettings.eqEnabled).toBe(true)
  const main = p.compositions.find(c => c.id === p.mainCompositionId)
  expect([main.durationMs, main.layers[0].startMs, main.layers[0].endMs]).toEqual([15000,900,15000])
})
