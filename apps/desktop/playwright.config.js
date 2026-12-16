import { defineConfig } from '@playwright/test'
const port = Number(process.env.PLAYWRIGHT_PORT || 1420)
const baseURL = `http://127.0.0.1:${port}`
export default defineConfig({
  testDir:'./tests', workers:1,
  use:{baseURL,channel:process.env.PLAYWRIGHT_CHANNEL || 'msedge',headless:true,viewport:{width:1440,height:900}},
  webServer:{command:`node ./node_modules/vite/bin/vite.js --host 127.0.0.1 --port ${port} --strictPort`,url:baseURL,reuseExistingServer:!process.env.PLAYWRIGHT_PORT},
  reporter:'list',
})
