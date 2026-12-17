import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

test.setTimeout(120_000)

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))
const flat = { track: null, enabled: true, eqEnabled: false, eqBands: [], eqMode: 'global', masterGainDb: 0 }

async function mount(page, audioSettings = flat) {
  await page.addInitScript(project => {
    const history = [], redo = []
    let saved = project, id = 0
    window.eqCommits = []
    window.isTauri = true
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: () => ++id, unregisterCallback() {},
      invoke: async (name, args) => {
        if (name === 'plugin:event|listen') return ++id
        if (name === 'editor_connect') return saved
        if (name === 'watch_preview') args.events.onmessage({ state: 'ready' })
        if (name === 'editor_commit') {
          if (args.action === 'edit') {
            history.push(saved); redo.length = 0; saved = args.project
          } else if (args.action === 'undo' && history.length) {
            redo.push(saved); saved = history.pop()
          } else if (args.action === 'redo' && redo.length) {
            history.push(saved); saved = redo.pop()
          }
          window.eqCommits.push(saved.audioSettings)
          return [saved, { canUndo: history.length > 0, canRedo: redo.length > 0 }]
        }
        return null
      },
    }
  }, { ...fixture, audioSettings })
  await page.goto('/')
  await expect(page.locator('.statusbar')).toContainText(audioSettings.eqEnabled ? 'EQ On' : 'EQ Off')
  await page.getByRole('button', { name: 'EQ', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Cân bằng âm thanh' })).toBeVisible()
}

test('EQ opens without changing the project; all 18 grouped templates apply distinct compatible curves', async ({ page }) => {
  await mount(page)
  const getLast = () => page.evaluate(() => window.eqCommits.at(-1))
  expect(await page.evaluate(() => window.eqCommits.length)).toBe(0)
  const preset = page.getByRole('combobox', { name: 'Mẫu EQ' })
  const groups = await preset.locator('optgroup').evaluateAll(list => list.map(group => ({
    label: group.label, ids: Array.from(group.querySelectorAll('option'), option => option.value),
  })))
  expect(groups).toEqual([
    { label: 'Thông dụng', ids: ['vocal','podcast','sub','club','rock','acoustic','cinema','soft','clean','lofi'] },
    { label: 'Remix / EDM', ids: ['deep-house','warehouse-techno','progressive-trance','drum-and-bass','dubstep-bass','future-bass','hardstyle','vocal-remix'] },
  ])
  const options = groups.flatMap(group => group.ids)
  const remixIds = new Set(groups[1].ids)
  const curves = new Set()
  const paths = new Set()
  for (const id of options) {
    await preset.selectOption(id)
    await expect(preset).toHaveValue(id)
    const settings = await getLast()
    expect(settings.eqEnabled).toBe(true)
    expect(settings.eqMode).toBe('global')
    expect(settings.masterGainDb).toBe(0)
    expect(settings.eqBands.length).toBeGreaterThanOrEqual(3)
    if (remixIds.has(id)) {
      // Check the cascaded response, not just the maximum gain of a single band.
      const peak = await page.evaluate(async bands => {
        const { responseDb } = await import('/src/eq-presets.ts')
        return Math.max(...Array.from({ length:1201 }, (_,i) => responseDb(bands,20 * 10 ** (i / 400))))
      }, settings.eqBands)
      expect(peak).toBeGreaterThan(0.5)
      expect(peak).toBeLessThanOrEqual(3)
    }
    expect(settings.eqBands.length).toBeLessThanOrEqual(16)
    for (const band of settings.eqBands) {
      expect(band.enabled).toBe(true)
      expect(band.frequencyHz).toBeGreaterThanOrEqual(20)
      expect(band.frequencyHz).toBeLessThanOrEqual(20000)
      expect(Math.abs(band.gainDb)).toBeLessThanOrEqual(18)
      expect(band.q).toBeGreaterThan(0)
    }
    curves.add(JSON.stringify(settings.eqBands))
    paths.add(await page.getByTestId('eq-response').getAttribute('d'))
  }
  expect(curves.size).toBe(options.length)
  expect(paths.size).toBe(options.length)
  await expect(page.locator('.statusbar')).toContainText('EQ On')

  const before = await getLast()
  const bypass = page.getByRole('button', { name: 'Bật EQ', exact: true })
  await bypass.click()
  await expect(page.locator('.statusbar')).toContainText('EQ Off')
  expect(await getLast()).toEqual({ ...before, eqEnabled: false })
  await bypass.click()
  await expect(page.locator('.statusbar')).toContainText('EQ On')
  expect(await getLast()).toEqual(before)

  await page.getByRole('combobox', { name: 'Áp dụng cho' }).selectOption('track')
  expect(await getLast()).toEqual({ ...before, eqMode: 'track' })
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(page.getByRole('combobox', { name: 'Áp dụng cho' })).toHaveValue('global')
  await page.getByRole('button', { name: 'Redo', exact: true }).click()
  await expect(page.getByRole('combobox', { name: 'Áp dụng cho' })).toHaveValue('track')
  await preset.selectOption('drum-and-bass')
  await expect(preset).toHaveValue('drum-and-bass')
  expect((await getLast()).eqMode).toBe('track')
})

test('imported settings are kept; custom bands use precise, bounded, undoable edits', async ({ page }) => {
  await page.setViewportSize({ width: 980, height: 640 })
  const imported = { ...flat, eqMode: 'master', eqEnabled: true,
    eqBands: [{ enabled: true, frequencyHz: 650, gainDb: -2.5, q: 1.8 }] }
  await mount(page, imported)
  const committed = () => page.evaluate(() => window.eqCommits.at(-1))
  expect(await page.evaluate(() => window.eqCommits.length)).toBe(0)
  await expect(page.getByRole('combobox', { name: 'Áp dụng cho' })).toHaveValue('master')
  await expect(page.getByRole('spinbutton', { name: 'Tần số Hz' })).toHaveValue('650')
  await page.getByRole('button', { name: 'Thêm dải' }).click()
  await expect(page.getByText('2/16')).toBeVisible()
  expect((await committed()).eqBands[0]).toEqual(imported.eqBands[0])
  const set = async (label, value) => {
    const input = page.getByRole('spinbutton', { name: label, exact: true })
    await input.fill(value)
    await input.press('Enter')
  }
  await set('Tần số Hz', '3250')
  await set('Mức tăng / cắt dB', '40')
  await set('Độ rộng (Q)', '2.75')
  expect((await committed()).eqBands[1]).toEqual({ enabled:true, frequencyHz:3250, gainDb:18, q:2.75 })
  await page.getByRole('slider', { name: 'Mức tăng / cắt – thanh chỉnh' }).press('ArrowLeft')
  expect((await committed()).eqBands[1].gainDb).toBe(17.9)
  await page.getByRole('checkbox', { name: 'Dải 2 hoạt động' }).uncheck()
  expect((await committed()).eqBands[1].enabled).toBe(false)
  await page.getByRole('button', { name: 'Xóa dải 2' }).click()
  expect((await committed()).eqBands).toEqual(imported.eqBands)
  await page.getByRole('button', { name: 'Đưa tất cả về 0 dB' }).click()
  expect((await committed()).eqBands[0]).toEqual({ ...imported.eqBands[0], gainDb: 0 })
  const layout = await page.locator('#eq-studio').evaluate(el => [el.clientWidth, el.scrollWidth])
  expect(layout[1]).toBeLessThanOrEqual(layout[0])
})

