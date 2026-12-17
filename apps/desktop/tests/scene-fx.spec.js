import {test, expect} from '@playwright/test'
import fs from 'node:fs'

const masters=JSON.parse(fs.readFileSync('../../assets/presets/masters.json','utf8'))
const moods=JSON.parse(fs.readFileSync('../../assets/presets/moods.json','utf8'))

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

test('each Viz master has its own offline preview and remains keyboard selectable', async ({page})=>{
  const gallery = page.getByRole('group',{name:'Xem trước các mẫu phổ',exact:true})
  await expect(gallery.getByRole('button')).toHaveCount(masters.length)
  await expect(gallery.locator('canvas,video')).toHaveCount(0)
  const layout = () => gallery.evaluate(el => ({
    columns: getComputedStyle(el).gridTemplateColumns.split(' ').length,
    clipped: [...el.querySelectorAll('button')].filter(b =>
      b.scrollWidth>b.clientWidth || b.scrollHeight>b.clientHeight).map(b=>b.textContent),
    overflow: el.scrollWidth > el.clientWidth,
  }))
  expect(await layout()).toEqual({columns:3,clipped:[],overflow:false})
  const sources = await gallery.locator('img').evaluateAll(async images => {
    for (const img of images) img.loading='eager'
    await Promise.all(images.map(img=>img.decode()))
    return images.map(img=>[new URL(img.src).pathname.split('/').pop(), img.naturalWidth, img.naturalHeight])
  })
  expect(sources).toEqual(masters.map(m=>[m.scene.preset+'.webp',192,108]))
  const first = gallery.getByRole('button',{name:masters[0].name,exact:true})
  const last = gallery.getByRole('button',{name:masters.at(-1).name,exact:true})
  await first.click()
  await last.press('Enter')
  await expect(last).toHaveAttribute('aria-pressed','true')
  await expect(page.getByLabel('Master Preset',{exact:true})).toHaveValue(String(masters.length-1))
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(first).toHaveAttribute('aria-pressed','true')
  const handle=await page.getByRole('button',{name:'Resize project panel'}).boundingBox()
  await page.mouse.move(handle.x+2,handle.y+8)
  await page.mouse.down()
  await page.mouse.move(210,handle.y+8)
  await page.mouse.up()
  expect(await layout()).toEqual({columns:2,clipped:[],overflow:false})
})

test('master and mood controls commit within one frame and FX survives undo',async({page})=>{
  const timings=await page.evaluate(async ({masters,moods})=>{
    const {useEditor}=await import('/src/stores/editor.ts')
    const palettes=new Map(moods.map(m=>[m.name,m]))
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
      samples.push(await click(master.name))
      if(useEditor.getState().project.moodPalette.name!==master.moods[0])throw Error('Wrong default: '+master.name)
      for(const mood of master.moods) {
        samples.push(await click(mood))
        const p=useEditor.getState().project
        const palette=palettes.get(mood)
        if(!palette || Object.entries(palette).some(([key,value])=>p.moodPalette[key]!==value))throw Error('Wrong palette: '+master.name+' / '+mood)
        if(Object.entries(master.scene).some(([key,value])=>JSON.stringify(p.sceneFx[key])!==JSON.stringify(value)))throw Error('Scene selection lost: '+master.name+' / '+mood)
      }
    }
    return samples
  }, {masters,moods})
  expect(timings).toHaveLength(masters.length*(1+moods.length))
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

test('mood swatches fit the narrow panel and undo restores the previous palette',async({page})=>{
  const gallery=page.getByRole('group',{name:'Màu sắc & tâm trạng khung cảnh'})
  await expect(gallery.getByRole('button')).toHaveCount(19)
  const handle=await page.getByRole('button',{name:'Resize project panel'}).boundingBox()
  await page.mouse.move(handle.x+2,handle.y+8)
  await page.mouse.down()
  await page.mouse.move(210,handle.y+8)
  await page.mouse.up()
  const layout=await gallery.evaluate(el=>({
    columns:getComputedStyle(el).gridTemplateColumns.split(' ').length,
    clipped:[...el.querySelectorAll('button')].filter(b=>b.scrollWidth>b.clientWidth||b.scrollHeight>b.clientHeight).map(b=>b.textContent),
    overflow:el.scrollWidth>el.clientWidth,
  }))
  expect(layout).toEqual({columns:2,clipped:[],overflow:false})
  const read=()=>page.evaluate(async()=>(await import('/src/stores/editor.ts')).useEditor.getState().project)
  await page.getByLabel('Master Preset').selectOption({label:'Crystal Forest'})
  const before=await read()
  const target=gallery.getByRole('button',{name:'Silver Mist'})
  await target.click()
  await expect(target).toHaveAttribute('aria-pressed','true')
  expect(await read()).toEqual({...before,moodPalette:moods.find(m=>m.name==='Silver Mist')})
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(target).toHaveAttribute('aria-pressed','false')
  expect(await read()).toEqual(before)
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

test('atmosphere picker keeps master, lights and palette intact and supports undo', async ({page})=>{
  await page.getByLabel('Master Preset').selectOption({label:'Neon Crown'})
  const picker = page.locator('.workspace-controls').getByRole('combobox',{name:'Khí quyển'})
  const read = ()=>page.evaluate(async()=>(await import('/src/stores/editor.ts')).useEditor.getState().project)
  const original = await read()
  const ids = ['horizon','aurora','smoke','gold','prism','dream','silkCurtain','sunShafts',
    'lunarHalo','lensBokeh','nebula','waterCaustics','velvetDunes','anamorphicFlare','']
  for (const id of ids) {
    await picker.selectOption(id)
    await expect(picker).toHaveValue(id)
    expect(await read()).toEqual({...original,sceneFx:{...original.sceneFx,atmosphere:id||null}})
  }
  await page.getByRole('button',{name:'Undo',exact:true}).click()
  await expect(picker).toHaveValue('anamorphicFlare')
  await page.getByRole('button',{name:'Nhanh',exact:true}).click()
  await expect(picker).toHaveValue('anamorphicFlare')
  await picker.selectOption({label:'Tinh vân'})
  expect((await read()).sceneFx.atmosphere).toBe('nebula')
})
