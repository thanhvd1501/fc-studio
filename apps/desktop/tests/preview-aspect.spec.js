import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))

test('the aspect menu follows its trigger over the preview and stays independent from resolution', async ({ page }) => {
  await page.goto('/')
  await page.evaluate(async project => {
    const { useEditor } = await import('/src/stores/editor.ts')
    const { useWorkspaceStore } = await import('/src/stores/workspace.ts')
    useEditor.setState({ project, past: [], future: [] })
    useWorkspaceStore.getState().setPreview({ state: 'ready' })
  }, fixture)
  const trigger = page.getByRole('button', { name: 'Preview aspect ratio' })
  const menu = page.locator('.aspect-menu')
  const resolution = page.getByRole('combobox', { name: 'Resolution', exact: true })
  await expect(page.locator('.native-preview .viewport-frame')).toBeVisible()
  await trigger.click()
  for (const [width, height] of [[1600, 950], [980, 640]]) {
    await page.setViewportSize({ width, height })
    const button = await trigger.boundingBox()
    const list = await menu.boundingBox()
    const stage = await page.locator('.center-stage').boundingBox()
    expect(Math.abs(list.x - button.x)).toBeLessThan(1)
    expect(list.y - button.y - button.height).toBeGreaterThan(0)
    expect(list.x + list.width).toBeLessThanOrEqual(stage.x + stage.width)
    expect(list.y + list.height).toBeLessThanOrEqual(stage.y + stage.height)
    expect(await menu.getByRole('menuitem').evaluateAll(items => items.length === 4 && items.every(el => {
      const r = el.getBoundingClientRect()
      return el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
    }))).toBe(true)
  }
  await menu.getByRole('menuitem').filter({ hasText: '9:16' }).click()
  await expect(menu).toBeHidden()
  await expect(trigger).toHaveText('9:16')
  await expect.poll(async () => {
    const rect = await page.locator('.viewport-frame').boundingBox()
    return rect.width / rect.height
  }).toBeCloseTo(9 / 16, 2)
  await trigger.click()
  await resolution.click()
  await expect(menu).toBeHidden()
  await page.keyboard.press('Escape')
  await resolution.selectOption('hd720p')
  await expect(resolution).toHaveValue('hd720p')
  await expect(trigger).toHaveText('9:16')
})

test('keyboard opens, navigates and dismisses the aspect menu', async ({ page }) => {
  await page.goto('/')
  const trigger = page.getByRole('button', { name: 'Preview aspect ratio' })
  await trigger.press('Enter')
  const items = page.locator('.aspect-menu').getByRole('menuitem')
  await expect(items.first()).toBeFocused()
  await page.keyboard.press('ArrowUp')
  await expect(items.last()).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(trigger).toBeFocused()
  await expect(trigger).toHaveAttribute('aria-expanded', 'false')
  await trigger.press('ArrowDown')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await expect(trigger).toHaveText('9:16')
  await trigger.press('Enter')
  await page.keyboard.press('Tab')
  await expect(page.locator('.aspect-menu')).toBeHidden()
  await expect(page.locator('.stage-actions select')).toBeFocused()
})
