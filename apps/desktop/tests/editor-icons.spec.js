import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))

test('icon buttons fit their bounds and show actual layer / playback state', async ({ page }) => {
  await page.goto('/')
  await page.evaluate(async project => {
    const { useEditor } = await import('/src/stores/editor.ts')
    const main = project.compositions.find(c => c.id === project.mainCompositionId)
    main.layers[0].name = 'VeryLongUnbrokenLayerName'.repeat(8)
    main.layers[0].locked = true
    main.layers[0].visible = true
    useEditor.setState({ project, past: [], future: [] })
  }, fixture)

  const row = page.locator('.layer-list > div').first()
  await expect(row.locator('[data-icon="lock"]')).toBeVisible()
  for (const [width, height] of [[1440, 900], [980, 640]]) {
    await page.setViewportSize({ width, height })
    const problems = await page.locator('button:visible svg[data-icon]').evaluateAll(icons =>
      icons.flatMap(svg => {
        const button = svg.closest('button')
        const b = button.getBoundingClientRect()
        const s = svg.getBoundingClientRect()
        const centered = button.innerText.trim() || Math.abs(s.left + s.right - b.left - b.right) <= 1
        const fits = s.width >= 11 && s.height === s.width && s.left >= b.left && s.right <= b.right &&
          s.top >= b.top && s.bottom <= b.bottom && Math.abs(s.top + s.bottom - b.top - b.bottom) <= 1
        return centered && fits ? [] : [svg.dataset.icon]
      }))
    expect(problems).toEqual([])
    expect(await row.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    await expect(page.locator('.preview-transport [data-icon="replay"]')).toBeInViewport()
  }

  const lock = row.getByRole('button', { name: /^Lock / })
  const remove = row.getByRole('button', { name: /^Delete / })
  await expect(remove).toBeDisabled()
  await lock.click()
  await expect(lock.locator('[data-icon="unlock"]')).toBeVisible()
  await expect(remove).toBeEnabled()
  const visibility = row.getByRole('button', { name: /^Visibility / })
  await visibility.click()
  await expect(visibility.locator('[data-icon="eyeOff"]')).toBeVisible()
  await expect(visibility).toHaveAttribute('aria-pressed', 'false')
  await page.getByRole('button', { name: 'Phát', exact: true }).click()
  await expect(page.locator('[data-icon="pause"]')).toHaveCount(2)
  await expect(page.locator('[data-icon="play"]')).toHaveCount(0)
  await page.keyboard.press('Space')
  await expect(page.locator('[data-icon="play"]')).toHaveCount(2)
  await expect(page.locator('[data-icon="pause"]')).toHaveCount(0)
})

test('Phát lại restarts once at zero, even when audio ends before the timeline', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: 'Âm thanh', exact: true }).click()
  const replay = page.getByRole('button', { name: 'Phát lại', exact: true })
  await expect(replay).toBeDisabled()
  await page.evaluate(async project => {
    const { connectEditor, realtime, useEditor, waveform } = await import('/src/stores/editor.ts')
    waveform.duration = 15000
    window.isTauri = true
    window.transportCalls = []
    window.transportState = () => [realtime.position, useEditor.getState().playing]
    // Mock only the IPC boundary. Send the same binary frame as Session::frame.
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (command, args) => {
        if (command === 'editor_connect') {
          window.audioFrame = (ms, playing) => {
            const bytes = new ArrayBuffer(17)
            const view = new DataView(bytes)
            view.setUint32(0, ms, true)
            view.setUint8(16, Number(playing))
            args.events.onmessage(bytes)
          }
          return project
        }
        if (command === 'editor_transport') {
          window.transportCalls.push(args)
          await new Promise(resolve => { window.transportAck = resolve })
        }
        return null
      },
    }
    await connectEditor()
    window.audioFrame(14990, true)
  }, fixture)
  await expect(replay).toBeEnabled()
  await expect(page.locator('.preview-transport [data-icon="pause"]')).toBeVisible()
  await page.evaluate(() => window.audioFrame(15000, false))
  await expect(page.locator('.preview-transport [data-icon="play"]')).toBeVisible()
  await replay.click()
  await page.evaluate(() => window.audioFrame(15000, false)) // still in flight before command ACK
  expect(await page.evaluate(() => window.transportState())).toEqual([0, true])
  await page.evaluate(() => window.transportAck())
  await page.evaluate(() => window.audioFrame(95, true))
  expect(await page.evaluate(() => window.transportState())).toEqual([95, true])
  await page.evaluate(() => window.audioFrame(15000, false))
  expect(await page.evaluate(() => window.transportState())).toEqual([15000, false])
  expect(await page.evaluate(() => window.transportCalls)).toEqual([{ position: 0, playing: true }])
})
