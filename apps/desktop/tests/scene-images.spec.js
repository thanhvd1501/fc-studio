import {test, expect} from '@playwright/test'
import {readFileSync} from 'node:fs'

test('built-in backgrounds are independently replaceable and center masks survive undo', async ({page}) => {
  const fixture=JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj','utf8'))
  await page.goto('/')
  await page.evaluate(async p=>{
    const {useEditor}=await import('/src/stores/editor.ts')
    useEditor.setState({project:p,past:[],future:[]})
  },fixture)
  const gallery=page.getByRole('group',{name:'Ảnh có sẵn'})
  for (const name of ['Aurora Lake','Neon Ridges','Velvet Orbit']) {
    await expect(gallery.getByRole('button',{name,exact:true})).toBeEnabled()
  }
  await gallery.getByRole('button',{name:'Aurora Lake'}).click()
  const preview = page.locator('.scene-photo-design')
  const background = preview.getByRole('img',{name:'Nền lớn trong bản xem trước'})
  const center = preview.getByRole('img',{name:'Ảnh giữa trong bản xem trước'})
  await expect(background).toBeVisible()
  await expect.poll(()=>background.evaluate(img=>img.naturalWidth)).toBeGreaterThan(0)
  const source=await background.getAttribute('src')
  await gallery.getByRole('button',{name:'Dùng làm ảnh giữa'}).click()
  await gallery.getByRole('button',{name:'Neon Ridges'}).click()
  await expect(center).toBeVisible()
  await expect.poll(()=>center.evaluate(img=>img.naturalWidth)).toBeGreaterThan(0)
  expect(await center.getAttribute('src')).not.toEqual(source)
  await expect(background).toHaveAttribute('src',source)
  await expect(preview.locator('.scene-photo-tile')).toHaveClass(/roundedSquare/)
  const shape=page.getByLabel('Hình ảnh giữa')
  await shape.selectOption('square')
  await expect(preview.locator('.scene-photo-tile')).toHaveClass(/\bsquare\b/)
  await shape.selectOption('circle')
  await expect(preview.locator('.scene-photo-tile')).toHaveClass(/\bcircle\b/)
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(shape).toHaveValue('square')

  await gallery.getByRole('button',{name:'Velvet Orbit'}).click()
  await expect(background).toHaveAttribute('src',source)
  const saved=await page.evaluate(async()=>{
    const {useEditor}=await import('/src/stores/editor.ts')
    return useEditor.getState().project.quickMetadata
  })
  expect(saved.backgroundMedia).toBe('builtin-scene://aurora-lake.webp')
  expect(saved.backgroundCover).toBe(true)
  expect(saved.centerImage).toEqual({source:'builtin-scene://velvet-orbit.webp',shape:'square'})

  await page.getByRole('button',{name:'Gỡ nền lớn',exact:true}).click()
  await expect(background).toHaveCount(0)
  await expect(center).toBeVisible()
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(background).toBeVisible()
  await page.getByRole('button',{name:'Gỡ ảnh giữa',exact:true}).click()
  await expect(center).toHaveCount(0)
  await expect(background).toBeVisible()
})

