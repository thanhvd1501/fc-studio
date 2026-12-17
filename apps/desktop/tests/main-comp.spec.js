import { test, expect } from '@playwright/test'
import fs from 'node:fs'
const project = JSON.parse(fs.readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))
const master = JSON.parse(fs.readFileSync('../../assets/presets/masters.json', 'utf8')).find(m => m.name === 'Frost Lotus')

test.beforeEach(async ({page}) => {
  await page.goto('/')
  await page.evaluate(async ({ p, scene }) => {
    const {useEditor, realtime} = await import('/src/stores/editor.ts')
    const c = p.compositions.find(c => c.id === p.mainCompositionId)
    c.layers = []
    c.renderPasses = []
    p.sceneFx = { ...scene, opacity: .62, stageLights: true, particles: 'flares', atmosphere: 'aurora' }
    p.quickMetadata.backgroundMedia = 'builtin-scene://aurora-lake.webp'
    p.quickMetadata.centerImage = { source:'builtin-scene://neon-ridges.webp', sizePercent:50, shape:'circle' }
    p.audioSettings.track = 'Biển đêm.wav'
    realtime.position = 14350
    useEditor.setState({ project:p, past:[], future:[] })
  }, {p:project,scene:master.scene})
})
const state = page => page.evaluate(async () => {
  const {useEditor, realtime} = await import('/src/stores/editor.ts')
  const { project, past } = useEditor.getState()
  return { fx:project.sceneFx, layers:project.compositions[0].layers, time:realtime.position, edits:past.length }
})

test('Main Comp shows the real preset, media, effects, timed cues and soundtrack', async ({ page }) => {
  const timeline = page.locator('.mc')
  const row = name => timeline.locator('[data-track="' + name + '"]')
  await expect(row('visualizer')).toContainText('Frost Lotus')
  await expect(row('particles')).toContainText('Pháo sáng 4 cánh')
  await expect(row('lyrics')).toContainText('1 câu')
  await expect(row('transitions')).toContainText('1 hiệu ứng')
  await expect(row('audio')).toContainText('Biển đêm.wav')
  await expect(row('background').locator('img')).toBeVisible()
  await expect(row('center').locator('img')).toBeVisible()
  await timeline.locator('img').evaluateAll(images => Promise.all(images.map(i => i.decode())))
  for (const [width,height] of [[1440,900],[980,640]]) {
    await page.setViewportSize({width,height})
    await expect(row('lights')).toBeInViewport()
    await expect(timeline.locator('.mc-expand')).toBeInViewport()
    const overflow = await timeline.locator('.timeline-heading, .timeline-tracks, .mc-row').evaluateAll(nodes =>
      nodes.filter(n => n.scrollWidth > n.clientWidth).map(n => n.className))
    expect(overflow).toEqual([])
  }
  const vis = row('visualizer').getByRole('button',{name:/^Visibility /})
  await vis.click()
  expect((await state(page)).fx.opacity).toBe(0)
  await vis.click()
  expect((await state(page)).fx.opacity).toBe(.62)
  const toggle = row('particles').getByRole('button',{name:/^Visibility /})
  await toggle.click()
  expect((await state(page)).fx.particles).toBe(null)
  await toggle.click()
  expect((await state(page)).fx.particles).toBe('flares')
  await row('lights').getByRole('button',{name:/^Visibility /}).click()
  expect((await state(page)).fx.stageLights).toBe(false)
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  expect((await state(page)).fx.stageLights).toBe(true)
  await row('visualizer').locator('.mc-name').click()
  await expect(page.getByRole('button',{name:'Viz',exact:true})).toHaveAttribute('aria-pressed','true')
  expect((await state(page)).layers).toEqual([])
  await row('audio').scrollIntoViewIfNeeded()
  const at = await timeline.locator('.timeline-tracks').evaluate(el => {
    const top = el.getBoundingClientRect().top
    return [el.scrollTop, el.querySelector('canvas').getBoundingClientRect().top - top, el.querySelector('header').getBoundingClientRect().top - top]
  })
  expect(at[0]).toBeGreaterThan(0)
  expect(at.slice(1)).toEqual([0,0])
})

test('layer selection, order, duplicate, trim and undo share the editor journal', async ({page}) => {
  const timeline = page.locator('.mc')
  const first = timeline.locator('.mc-row').first()
  await timeline.locator('.mc-add').click()
  await expect(page.getByLabel('Chọn lớp')).toBeVisible()
  await first.locator('select').selectOption('multiply')
  await first.getByRole('button',{name:/^Nhân bản /}).click()
  const { layers } = await state(page)
  expect(layers.length).toBe(2)
  expect(layers[1].blendMode).toBe('multiply')
  expect(layers[1].id).not.toBe(layers[0].id)
  await first.getByRole('button',{name:/^Đưa xuống /}).click()
  expect((await state(page)).layers[0].id).toBe(layers[1].id)
  await first.locator('.mc-name').click()
  await expect(page.getByLabel('Chọn lớp')).toHaveValue(layers[1].id)
  const { edits } = await state(page)
  const lane = await timeline.locator('.timeline-tracks canvas').boundingBox()
  const drag = async () => {
    await page.mouse.move(lane.x + 2, lane.y + 43)
    await page.mouse.down()
    await page.mouse.move(lane.x + 150, lane.y + 43, { steps: 5 })
    await page.mouse.up()
  }
  await drag()
  const after = await state(page)
  expect(after.edits).toBe(edits + 1)
  expect(after.layers[0].startMs).toBeGreaterThan(0)
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  expect((await state(page)).layers[0].startMs).toBe(0)
  await first.getByRole('button',{name:/^Lock /}).click()
  await drag()
  expect((await state(page)).layers[0].startMs).toBe(0)
  await page.getByLabel('Timeline zoom').fill('2')
  await page.getByLabel('Timeline pan').fill('90000')
  await page.mouse.click(lane.x + lane.width / 2, lane.y + 10)
  expect(Math.abs((await state(page)).time - 135000)).toBeLessThan(200)
})
