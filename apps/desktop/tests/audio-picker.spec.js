import { expect, test } from '@playwright/test'
import { readFileSync } from 'node:fs'

const fixture = JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj', 'utf8'))
const localTrack = 'C:\\Âm nhạc\\Đêm phố.WAV'
const sunoUrl = 'https://suno.com/song/demo'

test('Add Audio immediately picks a local track, independent of the Suno input', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: 'Âm thanh', exact: true }).click()
  const add = page.getByRole('button', { name: '+ Thêm âm thanh', exact: true })
  await expect(add).toBeVisible()
  // Mock only the real Tauri IPC boundary; exercise the generated commands,
  // AudioLibrary, waveform state and native editor journal together.
  await page.evaluate(async ({ project, path }) => {
    const { useEditor } = await import('/src/stores/editor.ts')
    useEditor.setState({ project, past: [], future: [] })
    window.audioCalls = []
    window.isTauri = true
    const choices = [null, path]
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => {
        if (command === 'choose_audio_file') {
          window.audioCalls.push('dialog')
          if (!choices.length) throw { code: 'audio_dialog', message: 'Picker unavailable' }
          return choices.shift()
        }
        if (command === 'editor_audio') {
          window.audioCalls.push(args.source)
          return [15000, true, [[-0.4, 0.6]]]
        }
        if (command === 'editor_commit') {
          window.audioCalls.push('commit')
          return [args.project, { canUndo: true, canRedo: false }]
        }
        return null
      },
    }
  }, { project: fixture, path: localTrack })

  const calls = () => page.evaluate(() => window.audioCalls)
  const source = page.getByLabel('Đường dẫn hoặc Suno URL', { exact: true })
  const submit = page.getByRole('button', { name: 'Nhập đường dẫn hoặc Suno URL' })
  await expect(submit).toBeDisabled()
  await add.click()
  await expect(add).toBeEnabled()
  expect(await calls()).toEqual(['dialog'])
  await source.fill('  ' + sunoUrl + '  ')
  await add.click()
  await expect.poll(calls).toEqual(['dialog', 'dialog', localTrack, 'commit'])
  await expect(source).toHaveValue('  ' + sunoUrl + '  ')
  await expect(page.locator('.audio-library').getByRole('button', { name: /Đêm phố\.WAV/ })).toBeVisible()
  const current = () => page.evaluate(async () => {
    const { useEditor, waveform } = await import('/src/stores/editor.ts')
    return [useEditor.getState().project.audioSettings.track, waveform.duration, waveform.peaks]
  })
  expect(await current()).toEqual([localTrack, 15000, [[-0.4, 0.6]]])
  await add.click()
  await expect(page.getByText('Picker unavailable')).toBeVisible()
  expect(await current()).toEqual([localTrack, 15000, [[-0.4, 0.6]]])
  await source.press('Enter')
  await expect.poll(calls).toEqual(['dialog', 'dialog', localTrack, 'commit', 'dialog', sunoUrl, 'commit'])
  await source.fill(localTrack)
  await submit.click()
  await expect.poll(async () => (await calls()).slice(-2)).toEqual([localTrack, 'commit'])
})

test('browser preview opens one audio-only file chooser without importing a fake path', async ({ page }) => {
  await page.goto('/')
  const [chooser] = await Promise.all([
    page.waitForEvent('filechooser'),
    page.getByRole('button', {name: '+ Thêm âm thanh', exact: true}).click(),
  ])
  expect(chooser.isMultiple()).toBe(false)
  expect(await chooser.element().getAttribute('accept')).toBe('.mp3,.wav,.wave,.flac,.ogg')
  await chooser.setFiles({name: 'preview.wav', mimeType: 'audio/wav', buffer: Buffer.from('RIFF')})
  await expect(page.locator('.audio-library output')).toContainText('Windows')
  await expect(page.getByLabel('Đường dẫn hoặc Suno URL', {exact:true})).toHaveValue('')
})
