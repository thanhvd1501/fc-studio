import {test, expect} from '@playwright/test'
import fs from 'node:fs'

test.beforeEach(async({page})=>{
  const fixture=JSON.parse(fs.readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj','utf8'))
  await page.goto('/')
  await page.evaluate(async p=>{
    const {useEditor}=await import('/src/stores/editor.ts')
    useEditor.setState({project:p,past:[],future:[]})
  },fixture)
  await page.getByRole('button',{name:'Viz',exact:true}).click()
  await expect(page.getByRole('button',{name:'Circular ECG / Pulse Ring',exact:true})).toBeVisible()
})

test('master and mood controls commit within one frame and FX survives undo',async({page})=>{
  const timings=await page.evaluate(async catalog=>{
    const {useEditor}=await import('/src/stores/editor.ts')
    const masters=catalog
    const click = async label => {
      const button=[...document.querySelectorAll('.scene-grid button')].find(b=>b.textContent===label)
      if(!button)throw Error('Missing '+label)
      const start=performance.now()
      button.click()
      await Promise.resolve()
      return performance.now()-start
    }
    const samples=[]
    for(const master of masters) {
      for(const mood of master.moods) {
        samples.push(await click(master.name), await click(mood))
        const p=useEditor.getState().project
        if(Object.entries(master.scene).some(([key,value])=>JSON.stringify(p.sceneFx[key])!==JSON.stringify(value))||p.moodPalette.name!==mood)throw Error('Scene or mood selection lost: '+master.name+' / '+mood)
      }
    }
    return samples
  }, JSON.parse(fs.readFileSync('../../assets/presets/masters.json','utf8')))
  const worst=Math.max(...timings)
  console.log('Master/mood editor commit max (ms)',worst)
  expect(worst).toBeLessThan(16)
  await page.getByLabel('Master Preset').selectOption({label:'Linear ECG / Horizon Pulse'})
  const bins=page.locator('.workspace-controls').getByRole('slider',{name:/Số dải phổ/})
  await expect(bins).toHaveValue('144')
  await bins.fill('130')
  await expect(bins).toHaveValue('130')
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(bins).toHaveValue('144')
  await page.getByRole('button',{name:'FX',exact:true}).click()
  await page.getByLabel('Nhóm chuyển tiếp').selectOption('Xu hướng')
  await page.getByLabel('Tìm chuyển tiếp').fill('Prism')
  await page.getByRole('button',{name:'Prism · North',exact:true}).click()
  await expect(page.getByText('prism · 0–750 ms')).toBeVisible()
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(page.getByText('prism · 0–750 ms')).toHaveCount(0)
})

test('stage lights are independent of mood, background and the selected visualizer',async({page})=>{
  await page.getByLabel('Master Preset').selectOption({label:'Neon Crown'})
  const lights=page.locator('.workspace-controls').getByRole('checkbox',{name:'Đèn sân khấu'})
  await expect(lights).toBeChecked()
  await page.getByLabel('Master Preset').selectOption({label:'Prism HUD'})
  await expect(lights).toBeChecked()
  await lights.uncheck()
  await page.getByRole('button',{name:'Glacier',exact:true}).click()
  await expect(lights).not.toBeChecked()
  await page.getByLabel('Master Preset').selectOption({label:'Linear ECG / Horizon Pulse'})
  await expect(lights).not.toBeChecked()
  const before=await page.evaluate(async()=>(await import('/src/stores/editor.ts')).useEditor.getState().project)
  await lights.check()
  const after=await page.evaluate(async()=>(await import('/src/stores/editor.ts')).useEditor.getState().project)
  expect(after.sceneFx).toEqual({...before.sceneFx,stageLights:true})
  expect(after.quickMetadata).toEqual(before.quickMetadata)
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(lights).not.toBeChecked()
})
