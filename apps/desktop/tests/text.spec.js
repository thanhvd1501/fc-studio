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

test('drag and style title, artist and several quotes without altering karaoke', async ({ page }) => {
  await page.goto('/')
  await page.evaluate(async project => {
    const { useEditor } = await import('/src/stores/editor.ts')
    useEditor.setState({ project, past: [], future: [] })
  }, fixture)
  await page.getByRole('button', { name: 'Đầu đề', exact: true }).click()
  const panel = page.locator('.type-studio')
  const snapshot = () => page.evaluate(async () => {
    const { useEditor } = await import('/src/stores/editor.ts')
    const { project, past } = useEditor.getState()
    return { meta: project.quickMetadata, cues: project.lyricDocument.lines, undo: past.length }
  })
  await expect(panel.getByLabel('Hiện chữ')).not.toBeChecked()
  const tiles = panel.getByRole('group', { name: 'Mẫu bố cục chữ' }).getByRole('button')
  await expect(tiles).toHaveCount(10)
  await panel.getByLabel('Tên bài hát').fill('Đêm không lời')
  await panel.getByLabel('Tác giả / Nghệ sĩ').fill('Hà Giang')
  await panel.getByLabel('Trích dẫn 1', { exact: true }).fill('Đừng quên\nnhững mùa mưa')
  await panel.getByRole('button', { name: '+ Trích dẫn' }).click()
  await panel.getByLabel('Trích dẫn 2', { exact: true }).fill('Tháng sáu.')
  const boxes = page.locator('.type-overlay .type-box')
  await expect(boxes).toHaveCount(4)
  const unique = new Set()
  for (const tile of await tiles.all()) {
    await tile.click()
    const { meta } = await snapshot()
    expect(meta.songTitle).toBe('Đêm không lời')
    expect(meta.artistOrChannel).toBe('Hà Giang')
    expect(meta.titleCard.quotes.map(q => q.text)).toEqual(['Đừng quên\nnhững mùa mưa', 'Tháng sáu.'])
    const { title, artist, quotes } = meta.titleCard
    const rects = [title, artist, ...quotes.map(q => q.style)]
    unique.add(JSON.stringify(rects.map(r => [r.x, r.y])))
    for (const r of rects) {
      expect(Math.min(r.x, 100 - r.x) * 2).toBeGreaterThanOrEqual(r.width - .01)
      expect(Math.min(r.y, 100 - r.y) * 2).toBeGreaterThanOrEqual(r.height - .01)
    }
  }
  expect(unique.size).toBe(10)
  await tiles.first().click()
  const frame = await page.locator('.viewport-frame').boundingBox()
  const title = page.getByRole('button', { name: 'Di chuyển Tên bài hát' })
  const before = await snapshot()
  const start = await title.boundingBox()
  const x = start.x + start.width / 2, y = start.y + start.height / 2
  expect(await title.evaluate((el, { x, y }) => el.contains(document.elementFromPoint(x, y)), { x, y })).toBe(true)
  await page.mouse.move(x, y)
  await page.mouse.down()
  await page.mouse.move(x + frame.width * .2, y - frame.height * .15, { steps: 8 })
  await page.mouse.up()
  const after = await snapshot()
  expect(after.undo).toBe(before.undo + 1)
  expect(after.meta.titleCard.title.x).toBeCloseTo(70, 0)
  expect(after.meta.titleCard.title.y).toBeCloseTo(33.3, 0)
  expect(after.meta.titleCard.artist).toEqual(before.meta.titleCard.artist)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  expect((await snapshot()).meta).toEqual(before.meta)
  await page.getByRole('button', { name: 'Redo', exact: true }).click()
  expect((await snapshot()).meta).toEqual(after.meta)
  await boxes.nth(1).press('Shift+ArrowDown')
  await panel.getByLabel('Phông riêng').selectOption('Georgia')
  await panel.getByLabel('Cỡ tối đa (px)').fill('43')
  await panel.getByLabel('Cỡ tối đa (px)').press('Enter')
  await panel.getByText('Vị trí và khung chữ (%)').click()
  await panel.getByLabel('Tâm X').fill('0')
  await panel.getByLabel('Tâm X').press('Enter')
  const edited = await snapshot()
  expect(edited.meta.titleCard.artist).toMatchObject({ fontFamily: 'Georgia', fontSizePx: 43, x: 7.25, y: 41.9 })
  expect(edited.meta.titleCard.title).toEqual(after.meta.titleCard.title)
  expect(edited.cues).toEqual(fixture.lyricDocument.lines)
  await panel.getByLabel('Hiện chữ').uncheck()
  await expect(boxes).toHaveCount(0)
  await panel.getByLabel('Hiện chữ').check()
  await panel.getByRole('button', { name: 'Xóa trích dẫn 1' }).click()
  await expect(boxes).toHaveCount(3)
  await expect(boxes.last()).toHaveText('Tháng sáu.')
  await page.getByRole('button', { name: 'Viz', exact: true }).click()
  await expect(boxes.first()).toHaveText('Đêm không lời')
  await expect(page.getByRole('button', { name: 'Di chuyển Tên bài hát' })).toHaveCount(0)
})

test('blank title card, preview fit and narrow layout', async ({ page }) => {
  await page.goto('/')
  await page.evaluate(async project => {
    const { useEditor } = await import('/src/stores/editor.ts')
    project.quickMetadata = { ...project.quickMetadata, artistOrChannel: '', songTitle: '', backgroundMedia: null }
    project.lyricDocument.lines = []
    useEditor.setState({ project, past: [], future: [] })
  }, fixture)
  await page.getByRole('button', { name: 'Đầu đề', exact: true }).click()
  const panel = page.locator('.type-studio')
  await panel.getByRole('button', { name: 'Điền chữ mẫu' }).click()
  await expect(page.locator('.type-box')).toHaveCount(3)
  for (const aspect of ['16:9', '9:16', '1:1']) {
    await page.getByRole('button', { name: 'Preview aspect ratio' }).click()
    await page.getByRole('menuitem').filter({ hasText: aspect }).click()
    await expect.poll(() => page.locator('.type-box span').evaluateAll(nodes =>
      nodes.every(node => node.scrollWidth <= node.parentElement.clientWidth + 1 &&
        node.scrollHeight <= node.parentElement.clientHeight + 1))).toBeTruthy()
    if (aspect === '16:9' && process.env.TITLE_CARD_CAPTURE) await page.screenshot({ path: process.env.TITLE_CARD_CAPTURE })
  }
  await page.setViewportSize({ width: 980, height: 640 })
  await page.evaluate(async () => {
    const { useWorkspaceStore } = await import('/src/stores/workspace.ts')
    useWorkspaceStore.getState().setPanelSize('left', 210)
  })
  await expect.poll(() => panel.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
  await panel.getByRole('button', { name: 'Xóa trích dẫn 1' }).click()
  await expect(page.locator('.type-box')).toHaveCount(2)
  await panel.getByRole('button', { name: '+ Trích dẫn' }).click()
  await panel.getByLabel('Trích dẫn 1', { exact: true }).fill('Lại tìm nhau')
  await expect(page.locator('.type-box').last()).toHaveText('Lại tìm nhau')
})
