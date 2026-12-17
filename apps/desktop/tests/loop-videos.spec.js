import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const project = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))
const gallery = JSON.parse(readFileSync('../../assets/loops/gallery.json', 'utf8'))
const state = page => page.evaluate(async () => {
  const { useEditor } = await import('/src/stores/editor.ts')
  const { project: p, past } = useEditor.getState()
  return { ...p.quickMetadata, duration: p.compositions[0].durationMs, layers: p.compositions[0].layers, edits: past.length }
})
const quick = page => page.locator('.left-panel .video-loops')
const row = (page, key) => page.locator('.mc-row[data-track="' + key + '"]')

test.beforeEach(async ({ page }) => {
  await page.goto('/')
  await page.evaluate(async p => {
    const { useEditor } = await import('/src/stores/editor.ts')
    const c = p.compositions[0]
    c.layers = []
    c.preCompositionIds = []
    p.transitions = []
    p.lyricDocument.lines = []
    p.audioSettings.track = null
    p.quickMetadata.backgroundMedia = 'builtin-scene://aurora-lake.webp'
    useEditor.setState({ project: p, past: [], future: [] })
  }, project)
})

test('ten bundled muted loops have stills, not ten running decoders', async ({ page }) => {
  const panel = quick(page)
  expect(gallery).toHaveLength(10)
  const cards = panel.locator('.loop-gallery button')
  await expect(cards).toHaveCount(gallery.length)
  await expect(panel.locator('video')).toHaveCount(0)
  for (const { id, name, mood } of gallery) {
    const button = panel.getByRole('button', { name, exact: true })
    await expect(button).toContainText(mood)
    await button.click()
    await button.locator('img').evaluate(img => img.decode())
    await expect(button).toHaveAttribute('aria-pressed', 'true')
    await expect(row(page, 'loopBackground')).toContainText(name)
    expect((await state(page)).loopBackground.source).toBe('builtin-loop://' + id + '.mp4')
  }
  await expect(row(page, 'loopBackground')).toHaveCount(1)
  expect((await state(page)).layers).toEqual([])
})

test('independent loops, settings, eye controls, still restoration and undo in Main Comp', async ({ page }) => {
  const panel = quick(page)
  await panel.getByRole('button', { name: gallery[0].name }).click()
  await panel.getByRole('button', { name: 'Lớp phủ' }).click()
  await panel.getByRole('button', { name: gallery[1].name }).click()
  await panel.getByLabel('Hòa trộn').selectOption('multiply')
  await panel.getByLabel('Khung hình').selectOption('contain')
  await panel.getByLabel('Độ mờ video lặp').press('ArrowLeft')
  const scale = panel.getByLabel('Tỉ lệ video lặp')
  await scale.scrollIntoViewIfNeeded()
  const bounds = await scale.boundingBox()
  const { edits } = await state(page)
  await page.mouse.move(bounds.x + 10, bounds.y + bounds.height / 2)
  await page.mouse.down()
  await page.mouse.move(bounds.x + bounds.width * .76, bounds.y + bounds.height / 2, { steps: 6 })
  await page.mouse.up()
  const after = await state(page)
  expect(after.edits).toBe(edits + 1)
  expect(after.loopOverlay.scale).toBeGreaterThan(2)
  expect(after.loopOverlay).toMatchObject({ fit: 'contain', opacity: .34, blendMode: 'multiply' })
  expect(after.loopBackground).toMatchObject({ fit: 'cover', opacity: 1, scale: 1, enabled: true })
  expect(after.backgroundMedia).toBe('builtin-scene://aurora-lake.webp')
  const bg = row(page, 'loopBackground')
  const fx = row(page, 'loopOverlay')
  await bg.getByRole('button', { name: /^Visibility/ }).click()
  await expect(page.locator('.scene-photo-full')).toBeVisible()
  await expect(fx).toHaveAttribute('data-visible', 'true')
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(bg).toHaveAttribute('data-visible', 'true')
  await expect(row(page, 'background')).toHaveAttribute('data-visible', 'false')
  const inspector = page.locator('.deep-inspector .video-loops')
  await bg.locator('.mc-name').click()
  await expect(inspector.getByLabel('Tỉ lệ video lặp')).toHaveValue('100')
  const depth = page.getByRole('button', { name: 'Tạo chiều sâu 3D' })
  await expect(depth).toBeDisabled()
  await expect(depth).toHaveAttribute('title', /Ẩn video nền/)
  await fx.locator('.mc-name').click()
  await expect(inspector.getByLabel('Hòa trộn')).toHaveValue('multiply')
  await inspector.getByLabel('Khung hình').selectOption('stretch')
  await expect(panel.getByLabel('Khung hình')).toHaveValue('stretch')
  for (const [width, height] of [[1440, 900], [980, 640]]) {
    await page.setViewportSize({ width, height })
    if (width === 980) await page.evaluate(async () => {
      const { useWorkspaceStore } = await import('/src/stores/workspace.ts')
      useWorkspaceStore.setState({ leftWidth: 210, rightWidth: 220 })
    })
    const overflow = await page.locator('.video-loops, .video-loops label, .loop-gallery, .loop-modes').evaluateAll(
      nodes => nodes.filter(n => n.scrollWidth > n.clientWidth + 1).map(n => n.className))
    expect(overflow).toEqual([])
  }
  await inspector.getByLabel('Gỡ video lặp').click()
  await expect(fx).toHaveCount(0)
  await page.locator('.left-panel .scene-image-gallery').getByRole('button', { name: 'Velvet Orbit' }).click()
  await expect(bg).toHaveAttribute('data-visible', 'false')
  expect((await state(page)).backgroundMedia).toBe('builtin-scene://velvet-orbit.webp')
  await expect(depth).not.toHaveAttribute('title', /Ẩn video nền/)
})

test('native import cancellation, error handling, shared poster and shorter replacement song', async ({ page }) => {
  const path = 'C:\\Video\\Ngày mới.MOV'
  await page.evaluate(async path => {
    const { useEditor } = await import('/src/stores/editor.ts')
    const p = useEditor.getState().project
    p.compositions[0].durationMs = 0
    window.loopCalls = []
    const picks = [null, path]
    const durations = [12000, 3000, 2000]
    window.isTauri = true
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => {
        if (command === 'choose_loop_video') {
          if (!picks.length) throw { code: 'loop_video', message: 'Không đọc được video' }
          return picks.shift()
        }
        if (command === 'loop_video_poster') {
          window.loopCalls.push(args.path)
          return document.createElement('canvas').toDataURL('image/jpeg')
        }
        if (command === 'editor_commit') return [args.project, { canUndo: true, canRedo: false }]
        if (command === 'editor_audio') return [durations.shift(), false, []]
        return null
      },
    }
  }, path)
  const panel = quick(page)
  const picker = panel.getByRole('button', { name: 'Thêm video từ máy' })
  await picker.click()
  await expect(row(page, 'loopBackground')).toHaveCount(0)
  await picker.click()
  const local = panel.getByRole('button', { name: 'Ngày mới.MOV' })
  await expect(local.locator('img')).toHaveAttribute('src', /^data:image\/jpeg/)
  await panel.getByRole('button', { name: 'Lớp phủ' }).click()
  await local.click()
  await picker.click()
  await expect(panel.getByRole('alert')).toContainText('Không đọc được video')
  expect(await page.evaluate(() => window.loopCalls)).toEqual([path])
  const input = page.getByLabel('Đường dẫn hoặc Suno URL', { exact: true })
  for (const [name, length] of [['long.wav', 12000], ['short.wav', 3000], ['shorter.wav', 3000]]) {
    if (name === 'shorter.wav') await page.evaluate(async () => (await import('/src/stores/editor.ts')).addLayer())
    await input.fill(name)
    await input.press('Enter')
    await expect(page.locator('.audio-library output')).toHaveText('Đã nạp')
    await expect.poll(async () => (await state(page)).duration).toBe(length)
    const spans = await page.evaluate(async () => {
      const { useEditor } = await import('/src/stores/editor.ts')
      const { tracksFor } = await import('/src/timelineTracks.ts')
      const p = useEditor.getState().project
      return tracksFor(p, p.compositions[0]).filter(t => t.key.startsWith('loop')).map(t => t.spans[0].endMs)
    })
    expect(spans).toEqual([length, length])
  }
  const result = await state(page)
  expect(result.loopBackground.source).toBe(path)
  expect(result.loopOverlay.source).toBe(path)
  expect(JSON.stringify(result)).not.toContain('data:image')
})
