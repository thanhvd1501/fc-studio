import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const project = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))
project.quickMetadata.backgroundMedia = 'builtin-scene://aurora-lake.webp'

async function mountNative(page, initial = { state: 'loading' }) {
  await page.addInitScript(({ project, initial }) => {
    let id = 0
    window.isTauri = true
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback: () => ++id,
      unregisterCallback() {},
      invoke: async (name, args) => {
        if (name === 'plugin:event|listen') return ++id
        if (name === 'editor_connect') return project
        if (name === 'set_viewport_rect') window.sentRect = args.rect
        if (name === 'watch_preview') {
          window.previewChannel = args.events
          args.events.onmessage(initial)
        }
        return null
      },
    }
  }, { project, initial })
  await page.goto('/')
  await expect.poll(() => page.evaluate(() => window.sentRect?.width ?? 0)).toBeGreaterThan(0)
  return page.locator('.viewport-frame')
}

test('native startup stays opaque until a rendered frame and covers lost surfaces', async ({ page }) => {
  const frame = await mountNative(page)
  const shell = page.locator('.studio-shell')
  const publish = state => page.evaluate(state => window.previewChannel.onmessage({ state }), state)
  const fallback = frame.locator('.scene-photo-full')
  await expect(frame).toHaveAttribute('aria-busy', 'true')
  await expect(shell).toHaveCSS('background-color', 'rgb(11, 13, 17)')
  await expect(fallback).toBeVisible()
  await fallback.evaluate(image => image.decode())
  await publish('ready')
  await expect(shell).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
  await expect(frame).toHaveCSS('background-image', 'none')
  await expect(frame).toHaveAttribute('aria-busy', 'false')
  await expect(fallback).toHaveCount(0)
  await publish('loading')
  await expect(shell).toHaveCSS('background-color', 'rgb(11, 13, 17)')
  await expect(fallback).toBeVisible()
  await publish('ready')
  await expect(page.locator('.native-preview .viewport-frame')).toBeVisible()
})

test('a delayed native renderer does not uncover the window or prevent recovery', async ({ page }) => {
  await page.clock.install()
  const frame = await mountNative(page)
  await page.clock.fastForward(15_001)
  await expect(frame.getByRole('status')).toContainText('DX12 chưa trả về khung hình')
  await expect(page.locator('.studio-shell')).toHaveCSS('background-color', 'rgb(11, 13, 17)')
  await page.evaluate(() => window.previewChannel.onmessage({ state: 'ready' }))
  await expect(frame.getByRole('status')).toHaveCount(0)
  await expect(frame).toHaveAttribute('data-preview', 'ready')
})

test('early renderer failure retains an opaque preview and reports the cause', async ({ page }) => {
  const frame = await mountNative(page, { state: 'failed', message: 'No DX12 adapter' })
  await expect(frame.getByRole('alert')).toContainText('No DX12 adapter')
  await expect(frame).toHaveAttribute('aria-busy', 'false')
  await expect(page.locator('.studio-shell')).toHaveCSS('background-color', 'rgb(11, 13, 17)')
  await expect(frame.locator('.scene-photo-full')).toBeVisible()
})
