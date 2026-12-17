import { test, expect } from '@playwright/test'
import { readFileSync } from 'node:fs'
const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj','utf8'))
fixture.lyricDocument.settings = { karaoke: true, inMs: 550, outMs: 550, loopMs: 1500, beatSync: false, preset: 0, fontFiles: [] }

test('title tools preserve timing and support switching modes and undo', async ({ page }) => {
  await page.goto('/')
  // Supply a project to Vite's design preview. Native IPC is covered by desktop smoke.
  await page.evaluate(async project => {
    const { useEditor } = await import('/src/stores/editor.ts')
    useEditor.setState({ project, past: [], future: [] })
  }, fixture)
  await page.getByRole('button', { name: 'Đầu đề', exact: true }).click()
  const panel = page.locator('.text-studio')
  await expect(panel.getByRole('navigation').getByRole('button')).toHaveCount(6)
  const mode = panel.getByRole('combobox', { name: 'Chế độ', exact: true })
  await mode.selectOption('subtitle')
  await expect(panel.getByLabel('Chế độ', { exact: true })).toHaveValue('subtitle')

  await panel.getByRole('button', { name: 'Phong cách' }).click()
  await panel.getByLabel('Danh mục', { exact: true }).selectOption('lux')
  await expect(panel.locator('.text-presets button')).toHaveCount(7)
  const gold = panel.getByRole('button', { name: 'Ánh vàng 24K lấp lánh' })
  await gold.click()
  await expect(gold).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(gold).toHaveAttribute('aria-pressed', 'false')

  await panel.getByRole('button', { name: 'Thời gian', exact: true }).click()
  const cue = panel.getByRole('group', { name: 'Dòng 1', exact: true })
  await cue.getByLabel('Bắt đầu (ms)', { exact: true }).fill('11950')
  await cue.getByLabel('Bắt đầu (ms)', { exact: true }).press('Enter')
  await expect(cue.getByRole('group')).toHaveCount(4)
  await cue.getByLabel('Lời dòng 1').fill('những ánh sáng lấp lánh')
  await expect(cue.getByRole('group')).toHaveCount(0)
  await panel.getByRole('button', { name: 'Cử động' }).click()
  const entrance = panel.getByRole('group', { name: 'Đi vào (In)' })
  await entrance.getByLabel('Hoạt họa').selectOption('slide')
  await panel.getByLabel('Đồng bộ', { exact: true }).selectOption('beat')

  await panel.getByRole('button', { name: 'LRC', exact: true }).click()
  const source = '[00:01.000]<00:01.000>người <00:01.600>dệt'
  await panel.getByLabel('Nhập lời bài hát').setInputFiles({
    name: 'lyrics.lrc', mimeType: 'text/plain', buffer: Buffer.from(source),
  })
  await expect(panel.getByLabel('Nội dung lời bài hát')).toHaveValue(source)
  await expect(panel.getByLabel('Định dạng')).toHaveValue('enhancedLrc')
  await panel.getByRole('button', { name: 'Phông chữ', exact: true }).click()
  await expect(panel.getByLabel('Nhóm')).toHaveValue('Tất cả')
  await expect(panel.getByRole('alert')).toHaveCount(0)
  const size = panel.getByLabel('Cỡ chữ (px)')
  await size.fill('')
  await size.pressSequentially('108')
  await size.press('Enter')
  await expect(size).toHaveValue('108')
  await size.fill('700')
  await size.press('Enter')
  await expect(size).toHaveValue('108')
  await panel.getByRole('button', { name: 'Lớp phủ', exact: true }).click()
  await expect(panel.getByLabel('Màu chữ')).toBeVisible()

  const doc = await page.evaluate(async () => {
    const { useEditor } = await import('/src/stores/editor.ts')
    return useEditor.getState().project.lyricDocument
  })
  expect(doc.settings.karaoke).toBe(false)
  expect(doc.textMaterial.fontSizePx).toBe(108)
  expect(doc.settings.beatSync).toBe(true)
  expect(doc.animation.inAnimation).toBe('slide')
  expect(doc.lines[0].text).toBe('những ánh sáng lấp lánh')
  expect(doc.lines[0].startMs).toBe(11950)
})

test('font picker handles unavailable family, cancel, local file and quoted Windows paths', async ({ page }) => {
  await page.goto('/')
  const path = 'C:\\Phông chữ\\Đường về.ttf'
  await page.evaluate(async ({ project, path }) => {
    const { useEditor } = await import('/src/stores/editor.ts')
    project.audioSettings.track = null
    useEditor.setState({ project, past: [], future: [] })
    const choices = [null, path]
    const system = [{ family: 'Segoe UI', category: 'Sans' }, { family: 'Times New Roman', category: 'Serif' }]
    const extra = { family: 'Đường về', category: 'Script' }
    let id = 0
    window.fontCommits = []
    window.isTauri = true
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: () => ++id,
      unregisterCallback() {},
      invoke: async (name, args) => {
        if (name === 'plugin:event|listen') return ++id
        if (name === 'text_fonts') return args.fontFiles.includes(path) ? [...system, extra] : system
        if (name === 'choose_font_file') return choices.shift()
        if (name === 'text_import_font') return args.path === path ? [extra] : []
        if (name === 'editor_commit') {
          window.fontCommits.push(args.project.lyricDocument)
          return [args.project, { canUndo: true, canRedo: false }]
        }
        return null
      },
    }
  }, { project: fixture, path })
  await page.getByRole('button', { name: 'Đầu đề', exact: true }).click()
  const panel = page.locator('.text-studio')
  await panel.getByRole('button', { name: 'Phông chữ', exact: true }).click()
  const family = panel.getByLabel('Phông chữ', { exact: true })
  await expect(family.locator('option:checked')).toContainText('Segoe UI')
  await panel.getByLabel('Nhóm').selectOption('Serif')
  await family.selectOption('Times New Roman')
  const browse = panel.getByRole('button', { name: 'Chọn tệp phông chữ…' })
  await browse.click()
  await expect(family).toHaveValue('Times New Roman')
  await browse.click()
  await expect(family).toHaveValue('Đường về')
  await panel.getByLabel('Đường dẫn .ttf / .otf').fill('"' + path + '"')
  await panel.getByRole('button', { name: 'Nhập phông chữ' }).click()
  await expect(panel.getByLabel('Đường dẫn .ttf / .otf')).toHaveValue('')
  await expect(panel.getByRole('alert')).toHaveCount(0)
  await expect.poll(() => page.evaluate(() => window.fontCommits.at(-1)?.settings.fontFiles)).toEqual([path])
})
