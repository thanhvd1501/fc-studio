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
