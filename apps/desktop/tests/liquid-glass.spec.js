import { expect, test } from '@playwright/test'

test('glass stays outside the render surfaces, including after resizing and hiding Inspector', async ({ page }) => {
  await page.goto('/')
  await page.locator('.studio-shell').waitFor()
  await page.evaluate(async () => {
    const { useWorkspaceStore } = await import('/src/stores/workspace.ts')
    useWorkspaceStore.getState().setPreview({ state: 'ready' })
  })
  await expect(page.locator('.native-preview .viewport-frame')).toBeVisible()

  for (const [width, height] of [[1600, 950], [980, 640]]) {
    await page.setViewportSize({ width, height })
    await expect(page.locator('.statusbar')).toBeInViewport()
    await expect(page.locator('.statusbar')).toHaveCSS('font-variant-numeric', 'tabular-nums')
    const violations = await page.evaluate(() => {
      const problems = []
      for (const el of document.querySelectorAll('.studio-shell *')) {
        const style = getComputedStyle(el)
        if (style.backdropFilter !== 'none' && !el.matches('.left-panel,.right-panel'))
          problems.push('extra blur: ' + el.className)
        if (el.matches('canvas,.center-stage,.viewport-zone,.viewport-frame') && style.filter !== 'none')
          problems.push('filtered render surface: ' + el.className)
      }
      return problems
    })
    expect(violations).toEqual([])
    await expect(page.locator('.native-preview .viewport-frame')).toHaveCSS('background-image', 'none')
  }

  const inspector = page.getByRole('button', { name: 'Inspector', exact: true })
  await inspector.click()
  await expect(page.locator('.right-panel')).toBeHidden()
  await expect(page.locator('.viewport-frame')).toBeInViewport()
  await inspector.click()
  await expect(page.locator('.right-panel')).toBeVisible()
})

test('glass respects reduced motion, contrast mode and keyboard focus', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce', forcedColors: 'active' })
  await page.goto('/')
  await expect(page.locator('.left-panel')).toHaveCSS('backdrop-filter', 'none')
  await expect(page.locator('.right-panel')).toHaveCSS('backdrop-filter', 'none')
  const action = page.locator('.export-button')
  await expect(action).toHaveCSS('transition-duration', '0s')
  await page.keyboard.press('Tab')
  await expect(page.locator('.brand-group button').first()).toBeFocused()
  await expect(page.locator('.brand-group button').first()).toHaveCSS('outline-style', 'solid')
})
