import { test, expect } from '@playwright/test'
import fs from 'node:fs'

test('inspector packs, bindings and scene history', async ({ page }) => {
  const project = JSON.parse(
    fs.readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'),
  )
  await page.goto('/')
  await page.evaluate(async (project) => {
    const { useEditor } = await import('/src/stores/editor.ts')
    useEditor.setState({ project, past: [], future: [] })
  }, project)
  const panel = page.locator('.deep-inspector')
  const click = (name) => panel.getByRole('button', { name }).click()
  await click('Atmosphere Pro')
  await click('Các lớp')
  await click('Thêm đối tượng')
  await click('AudioBinding')
  await panel.getByLabel('Tín hiệu').selectOption('vocals')
  await expect(panel.getByText(/Tách stem/)).toBeVisible()
  await panel.getByLabel('Tín hiệu').blur()
  await page.keyboard.press('Control+z')
  await expect(panel.getByLabel('Tín hiệu')).toHaveValue('band')
  await page.keyboard.press('Control+Shift+z')
  await expect(panel.getByLabel('Tín hiệu')).toHaveValue('vocals')
  await click('Tài sản')
  await expect(panel.getByRole('button', { name: 'Tạo chiều sâu 3D' })).toBeDisabled()
  await click('Nhà xây dựng')
  await click('1080 × 1920')
  await expect
    .poll(() =>
      page.evaluate(async () => {
        const { useEditor } = await import('/src/stores/editor.ts')
        const p = useEditor.getState().project
        return p.compositions.find((c) => c.id === p.mainCompositionId).width
      }),
    )
    .toBe(1080)
})

test('studio spectra: 4K library uses the same masters, custom controls and undo', async ({page}) => {
  const catalog = JSON.parse(fs.readFileSync('../../assets/presets/masters.json','utf8'))
  const series = catalog.filter(m => m.description)
  expect(series).toHaveLength(10)
  const fixture = JSON.parse(fs.readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj','utf8'))
  await page.goto('/')
  await page.evaluate(async project => {
    const {useEditor} = await import('/src/stores/editor.ts')
    useEditor.setState({project, past:[], future:[]})
  }, fixture)
  const read = () => page.evaluate(async () => (await import('/src/stores/editor.ts')).useEditor.getState().project)
  const panel = page.locator('.deep-inspector')
  for (const item of series) {
    const button = panel.locator('.spectrum-card').filter({hasText:item.name})
    await expect(button).toContainText(item.description)
    await button.click()
    await expect(button).toHaveAttribute('aria-pressed','true')
    const selected = await read()
    expect(selected.sceneFx).toEqual(item.scene)
    expect(selected.moodPalette.name).toBe(item.moods[0])
    await expect(page.getByLabel('Master Preset')).toHaveValue(String(catalog.indexOf(item)))
  }
  const before = await read()
  await panel.getByRole('button',{name:'Tùy chỉnh phổ trong Nhà xây dựng'}).click()
  await panel.getByRole('slider',{name:/Rung theo kick/}).fill('75')
  expect((await read()).sceneFx.kick).toBe(0.75)
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  expect(await read()).toEqual(before)
})
