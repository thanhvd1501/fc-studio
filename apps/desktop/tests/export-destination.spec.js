import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))
const protectedPath = 'C:\\Program Files\\FC Studio\\Bản nhạc.mp4'
const videoPath = 'C:\\Users\\artist\\Videos\\Bản nhạc.mp4'
const capturePath = 'C:\\Users\\artist\\Videos\\Captures'
const captureVideo = capturePath + '\\Bản nhạc (2).mp4'

test('An inaccessible output can be corrected without losing the project or enqueuing twice', async ({page}) => {
  await page.goto('/')
  await page.getByRole('button', {name:'Export', exact:true}).click()
  await page.evaluate(({project, denied, output, capture, resolved}) => {
    window.isTauri = true
    window.exportAttempts = []
    const choices = [null, output]
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (command, args) => {
        if (command === 'load_export_project') return project
        if (command === 'choose_export_file') {
          window.exportAttempts.push(['pick', args.currentPath])
          return choices.shift()
        }
        if (command === 'enqueue_export') {
          window.exportAttempts.push(['enqueue', args.config.outputPath, args.config.fps])
          if (args.config.outputPath === denied) {
            throw { code: 'export_permission', message: 'Không có quyền ghi. Nhấn “Chọn nơi lưu”.' }
          }
          const folder = args.config.outputPath === capture
          const name = new TextEncoder().encode(folder ? resolved : args.config.outputPath)
          const packet = new Uint8Array(13 + name.length)
          const id = folder ? 8 : 7
          new DataView(packet.buffer).setUint32(1, id, true)
          packet.set(name, 13)
          args.events.onmessage(packet.buffer)
          return id
        }
        return null
      },
    }
  }, { project: fixture, denied: protectedPath, output: videoPath, capture: capturePath, resolved: captureVideo })

  const queue = page.getByRole('dialog', {name:'Render queue'})
  await queue.getByLabel('Project file (.mvproj)').fill('studio.mvproj')
  await queue.getByRole('button', {name:'Load project'}).click()
  const path = queue.getByLabel('Output MP4 path')
  const saveAs = queue.getByRole('button', {name:/Chọn nơi lưu/})
  const add = queue.getByRole('button', {name:'Add to queue'})
  await queue.getByLabel('FPS').fill('30')
  await path.fill(protectedPath)
  await add.click()
  await expect(queue.getByRole('alert')).toContainText('Không có quyền ghi')
  await expect(queue.getByRole('listitem')).toHaveCount(0)
  await saveAs.click()
  await expect(path).toHaveValue(protectedPath)
  await saveAs.click()
  await expect(path).toHaveValue(videoPath)
  await expect(queue.getByRole('alert')).toHaveCount(0)
  await expect(queue.getByRole('listitem')).toHaveCount(0)
  await add.click()
  await expect(queue.getByRole('listitem')).toHaveCount(1)
  await expect(queue.getByRole('listitem')).toContainText(videoPath)
  expect(await page.evaluate(() => window.exportAttempts)).toEqual([
    ['enqueue', protectedPath, 30], ['pick', protectedPath], ['pick', protectedPath], ['enqueue', videoPath, 30],
  ])
  await path.fill(capturePath)
  await add.click()
  await expect(queue.getByRole('listitem')).toHaveCount(2)
  await expect(queue.getByRole('listitem').nth(1)).toContainText(captureVideo)
  expect((await page.evaluate(() => window.exportAttempts)).at(-1)).toEqual(['enqueue', capturePath, 30])
})
