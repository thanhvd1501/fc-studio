import { test, expect } from '@playwright/test'
import { readFileSync } from 'node:fs'

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))
const transitions = JSON.parse(readFileSync('../../assets/presets/transitions.json', 'utf8'))

test('FX transition labels fit at desktop width and after narrowing the project panel', async ({ page }) => {
  await page.goto('/')
  await page.evaluate(async project => {
    const { useEditor } = await import('/src/stores/editor.ts')
    useEditor.setState({ project, past: [], future: [] })
  }, fixture)
  await page.getByRole('button', { name: 'FX', exact: true }).click()
  const panel = page.locator('.left-panel')
  const list = panel.locator('.transition-library')
  await expect(list.getByRole('button')).toHaveCount(transitions.length)

  async function checkLayout(columns) {
    const layout = await list.evaluate(element => {
      const clipped = Array.from(element.querySelectorAll('button')).filter(button => {
        const range = document.createRange()
        range.selectNodeContents(button)
        const text = range.getBoundingClientRect()
        const box = button.getBoundingClientRect()
        return text.left < box.left || text.right > box.right || text.top < box.top || text.bottom > box.bottom
      }).map(button => button.textContent)
      const controls = element.closest('.workspace-controls')
      return {
        columns: getComputedStyle(element).gridTemplateColumns.split(' ').length,
        overflow: element.scrollWidth > element.clientWidth || controls.scrollWidth > controls.clientWidth,
        clipped,
      }
    })
    expect(layout).toEqual({ columns, overflow: false, clipped: [] })
    expect((await page.locator('.center-stage').boundingBox()).width).toBeGreaterThanOrEqual(300)
  }

  const initial = await panel.boundingBox()
  await checkLayout(2)
  expect(initial.width).toBeGreaterThanOrEqual(320)
  await page.setViewportSize({ width: 980, height: 670 })
  await checkLayout(2)
  const handle = await page.getByRole('button', { name: 'Resize project panel' }).boundingBox()
  await page.mouse.move(handle.x + 2, handle.y + 8)
  await page.mouse.down()
  await page.mouse.move(210, handle.y + 8)
  await page.mouse.up()
  await checkLayout(1)
  await page.getByRole('button', { name: 'Reset view' }).click()
  expect((await panel.boundingBox()).width).toBe(initial.width)
  await checkLayout(2)
})
