import {test, expect} from '@playwright/test'
import {readFileSync} from 'node:fs'

test('matched stage artwork follows its preset unless manually replaced', async ({page}) => {
  const project=JSON.parse(readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj','utf8'))
  const masters=JSON.parse(readFileSync('../../assets/presets/masters.json','utf8')).filter(m=>m.background)
  expect(masters).toHaveLength(5)
  project.quickMetadata.backgroundMedia=null
  const cover={source:'builtin-scene://aurora-lake.webp',shape:'circle',sizePercent:36}
  project.quickMetadata.centerImage=cover
  await page.goto('/')
  await page.evaluate(async p=>{
    const {useEditor}=await import('/src/stores/editor.ts')
    useEditor.setState({project:p,past:[],future:[]})
  }, project)
  const preset=page.getByLabel('Master Preset')
  const background=page.getByLabel('Đường dẫn nền lớn')
  const current=()=>page.evaluate(async()=>(await import('/src/stores/editor.ts')).useEditor.getState().project)
  for(const m of masters){
    await preset.selectOption({label:m.name})
    await expect(background).toHaveValue(m.background)
    await page.locator('.scene-photo-full').evaluate(img=>img.decode())
    const chosen=await current()
    expect(chosen.sceneFx.visualizer).toBe(m.scene.visualizer)
    expect(chosen.quickMetadata).toMatchObject({backgroundCover:true,presetBackground:true,centerImage:cover})
  }
  await preset.selectOption({label:'Neon Crown'})
  await expect(background).toHaveValue('')
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(background).toHaveValue(masters[4].background)
  // Even selecting the same image by hand must pin it.
  const gallery=page.getByRole('group',{name:'Ảnh có sẵn'})
  await gallery.getByRole('button',{name:masters[4].name,exact:true}).click()
  await preset.selectOption({label:masters[0].name})
  await expect(background).toHaveValue(masters[4].background)
  await page.getByRole('button',{name:'Gỡ nền lớn',exact:true}).click()
  await expect(background).toHaveValue('')
  expect((await current()).quickMetadata.centerImage).toEqual(cover)
  await preset.selectOption({label:masters[1].name})
  await expect(background).toHaveValue(masters[1].background)
})
