import { defineConfig } from '@playwright/test'

const port = Number(process.env.TEXT_TEST_PORT || 1421)
const baseURL = `http://127.0.0.1:${port}`

export default defineConfig({
  testDir: './tests',
  testMatch: 'text.spec.js',
  workers: 1,
  use: { baseURL, channel: 'msedge', headless: true, viewport: { width: 1440, height: 900 } },
  webServer: { command: `pnpm dev --port ${port} --strictPort`, url: baseURL, reuseExistingServer: false },
  reporter: 'list',
})
