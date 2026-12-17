import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))

function wav(name, frequency, seconds = 12) {
  const rate = 16000
  const frames = rate * seconds
  const buffer = Buffer.alloc(44 + frames * 2)
  buffer.write('RIFF', 0)
  buffer.writeUInt32LE(buffer.length - 8, 4)
  buffer.write('WAVEfmt ', 8)
  buffer.writeUInt32LE(16, 16)
  buffer.writeUInt16LE(1, 20)
  buffer.writeUInt16LE(1, 22)
  buffer.writeUInt32LE(rate, 24)
  buffer.writeUInt32LE(rate * 2, 28)
  buffer.writeUInt16LE(2, 32)
  buffer.writeUInt16LE(16, 34)
  buffer.write('data', 36)
  buffer.writeUInt32LE(frames * 2, 40)
  for (let i = 0; i < frames; i++) buffer.writeInt16LE(Math.round(Math.sin(2 * Math.PI * i * frequency / rate) * 12000), 44 + i * 2)
  return { name, mimeType:'audio/wav', buffer }
}

async function consoleAt(page) {
  await page.goto('/')
  const launch = page.getByRole('button', {name:'Mở bàn DJ',exact:true})
  await expect(launch).toHaveCount(0)
  await page.getByRole('button',{name:'Âm thanh',exact:true}).click()
  await launch.click()
  const dialog = page.getByRole('dialog',{name:'Bàn DJ',exact:true})
  await expect(dialog).toBeVisible()
  return { dialog, launch, a: dialog.getByRole('region',{name:'Deck A',exact:true}),
    b: dialog.getByRole('region',{name:'Deck B',exact:true}), mixer: dialog.getByRole('region',{name:'Bộ trộn'}) }
}

async function loadTone(deck, id, tone) {
  await deck.getByLabel('Tệp âm thanh Deck ' + id).setInputFiles(tone)
  await expect(deck.getByText('Sẵn sàng',{exact:true})).toBeVisible()
  await expect(deck).toContainText(tone.name)
  await expect(deck.getByRole('button',{name:'Phát',exact:true})).toBeEnabled()
}

const meter = (m, name) => m.getByRole('meter',{name,exact:true}).evaluate(el => el.value)

test('separate local decks play real WAV, seek/cue, change controls and meter the mix', async ({page}) => {
  await page.setViewportSize({width:980,height:640})
  const {dialog, a, b, mixer, launch} = await consoleAt(page)
  expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await expect(a.getByRole('button',{name:'Phát',exact:true})).toBeDisabled()
  await loadTone(a, 'A', wav('Bass local.wav', 220))
  await loadTone(b, 'B', wav('Clap local.wav', 660, 10))
  const aPos = a.getByRole('slider',{name:'Vị trí Deck A'})
  const bPos = b.getByRole('slider',{name:'Vị trí Deck B'})
  await expect(aPos).toHaveValue('0')
  await expect(bPos).toHaveValue('0')
  await aPos.fill('3')
  await a.getByRole('button',{name:'Đặt Cue'}).click()
  await aPos.fill('7')
  await a.getByRole('button',{name:'Về Cue'}).click()
  await expect(aPos).toHaveValue('3')
  await a.getByRole('slider',{name:'Tempo',exact:true}).fill('110')
  await expect(a.getByRole('slider',{name:'Tempo',exact:true})).toHaveValue('110')
  await expect(b.getByRole('slider',{name:'Tempo',exact:true})).toHaveValue('100')
  await a.getByRole('slider',{name:'Bass',exact:true}).fill('5')
  await b.getByRole('slider',{name:'Treble',exact:true}).fill('-4')
  await b.getByRole('slider',{name:'Mức deck',exact:true}).fill('.45')
  await a.getByRole('button',{name:'Phát',exact:true}).click()
  await b.getByRole('button',{name:'Phát',exact:true}).click()
  await expect(a.getByText('Đang phát',{exact:true})).toBeVisible()
  await expect(b.getByText('Đang phát',{exact:true})).toBeVisible()
  await expect.poll(async () => Number(await aPos.inputValue())).toBeGreaterThan(3.15)
  await expect.poll(async () => Number(await bPos.inputValue())).toBeGreaterThan(.15)
  const master = () => meter(mixer, 'Mức tín hiệu tổng')
  await expect.poll(master).toBeGreaterThan(.025)
  const fader = mixer.getByRole('slider',{name:'Crossfader A và B'})
  const center = mixer.getByRole('button',{name:'Giữa',exact:true})
  await mixer.getByRole('button',{name:'A',exact:true}).click()
  await expect(fader).toHaveValue('-1')
  await center.press('3')
  await expect(fader).toHaveValue('1')
  await center.press('2')
  await expect(fader).toHaveValue('0')
  await mixer.getByRole('slider',{name:'Âm lượng tổng'}).fill('0')
  await expect.poll(master).toBeLessThan(.01)
  await page.keyboard.press('Escape')
  await expect(dialog).toBeHidden()
  await expect(launch).toBeFocused()
  await launch.click()
  await expect(a.getByText('Chưa có bài',{exact:true})).toBeVisible()
  await expect(b.getByText('Chưa có bài',{exact:true})).toBeVisible()
  await dialog.getByRole('button',{name:'Đóng bàn DJ'}).click()
  await expect(dialog).toBeHidden()
})

test('pauses the timeline before deck playback; editor restart and window hide stop both decks', async ({page}) => {
  await page.addInitScript(project => {
    let id = 0
    const callbacks = new Map()
    const drops = new Map()
    window.djConsoleTransport = []
    window.djConsoleImports = []
    window.djConsoleCommits = []
    window.isTauri = true
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_, eventId) => drops.delete(eventId) }
    window.__TAURI_INTERNALS__ = {
      metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},
      transformCallback: fn => { callbacks.set(++id,fn); return id },
      unregisterCallback: key => callbacks.delete(key),
      invoke: async (command,args) => {
        if (command === 'editor_connect') return project
        if (command === 'plugin:event|listen') {
          const eventId = ++id
          if (args.event === 'tauri://drag-drop') {
            drops.set(eventId,args.handler)
            window.djConsoleDrop = (...paths) => {
              for (const key of drops.values()) callbacks.get(key)?.({payload:{position:{x:20,y:20},paths}})
            }
          }
          return eventId
        }
        if (command === 'editor_audio') {
          window.djConsoleImports.push(args.source)
          return [10000,false,[]]
        }
        if (command === 'editor_commit') {
          window.djConsoleCommits.push(args.project)
          return [args.project,{canUndo:true,canRedo:false}]
        }
        if (command === 'editor_transport') {
          window.djConsoleTransport.push(args)
          return new Promise(resolve => { window.ackDjConsoleTransport = resolve })
        }
        return null
      },
    }
  }, fixture)
  const {dialog,a,b} = await consoleAt(page)
  const mainPlaying = playing => page.evaluate(async playing => {
    const {useEditor,realtime} = await import('/src/stores/editor.ts')
    realtime.position = 4321
    useEditor.setState({playing})
  }, playing)
  await loadTone(a, 'A', wav('Cue A.wav', 220))
  await loadTone(b, 'B', wav('Cue B.wav', 440))
  await page.waitForFunction(() => !!window.djConsoleDrop)
  const dropped = 'C:\\Music\\Project.wav'
  await page.evaluate(path => window.djConsoleDrop(path,'C:\\Pictures\\Scene.webp','C:\\Fonts\\Family.ttf'), dropped)
  expect(await page.evaluate(() => window.djConsoleImports)).toEqual([])
  expect(await page.evaluate(() => window.djConsoleCommits)).toEqual([])
  await mainPlaying(true)
  await a.getByRole('button',{name:'Phát',exact:true}).click()
  await b.getByRole('button',{name:'Phát',exact:true}).click()
  await expect(a.getByText('Đang phát',{exact:true})).toHaveCount(0)
  await expect(b.getByText('Đang phát',{exact:true})).toHaveCount(0)
  expect(await page.evaluate(() => window.djConsoleTransport)).toEqual([{position:4321,playing:false}])
  await page.evaluate(() => window.ackDjConsoleTransport(null))
  await expect(a.getByText('Đang phát',{exact:true})).toBeVisible()
  await expect(b.getByText('Đang phát',{exact:true})).toBeVisible()
  await mainPlaying(true)
  await expect(a.getByText('Sẵn sàng',{exact:true})).toBeVisible()
  await expect(b.getByText('Sẵn sàng',{exact:true})).toBeVisible()
  await mainPlaying(false)
  await a.getByRole('button',{name:'Phát',exact:true}).click()
  await expect(a.getByText('Đang phát',{exact:true})).toBeVisible()
  await page.evaluate(() => {
    Object.defineProperty(document,'hidden',{configurable:true,value:true})
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await expect(a.getByText('Sẵn sàng',{exact:true})).toBeVisible()
  await page.evaluate(() => {
    Object.defineProperty(document,'hidden',{configurable:true,value:false})
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await expect(a.getByText('Đang phát',{exact:true})).toHaveCount(0)
  await dialog.getByRole('button',{name:'Đóng bàn DJ'}).click()
  await page.evaluate(path => window.djConsoleDrop(path), dropped)
  await expect.poll(() => page.evaluate(() => window.djConsoleImports)).toEqual([dropped])
})

test('unreadable file reports an error and only its own deck is affected', async ({page}) => {
  const {a,b} = await consoleAt(page)
  await loadTone(b, 'B', wav('Valid B.wav', 440))
  await a.getByLabel('Tệp âm thanh Deck A').setInputFiles({
    name:'Broken.wav', mimeType:'audio/wav', buffer:Buffer.from('not a wave file')
  })
  await expect(a.getByRole('alert')).toBeVisible()
  await expect(a.getByRole('button',{name:'Phát',exact:true})).toBeDisabled()
  await expect(b).toContainText('Valid B.wav')
  await expect(b.getByRole('button',{name:'Phát',exact:true})).toBeEnabled()
  await loadTone(a, 'A', wav('Recovery.wav', 330))
  await expect(a.getByRole('alert')).toHaveCount(0)
})
