import { test, expect } from '@playwright/test'
import fs from 'node:fs'
const fixture = JSON.parse(fs.readFileSync('../../crates/project-schema/tests/fixtures/full-project.mvproj','utf8'))
test('40 clips: zoom, scrubbing and Canvas do not mutate DOM each frame', async ({page}) => {
 await page.goto('http://127.0.0.1:1420')
 await page.evaluate(async p => {
   const {useEditor, waveform} = await import('/src/stores/editor.ts')
   const c=p.compositions.find(c=>c.id===p.mainCompositionId)
   c.layers=Array.from({length:40},(_,i)=>({...c.layers[0],id:`clip-${i}`,name:`Clip ${i}`,locked:false,kind:'shape',sourceId:null,startMs:i*500,endMs:90000+i*500}))
   waveform.duration=c.durationMs;waveform.peaks=Array.from({length:1024},(_,i)=>[-Math.abs(Math.sin(i)),Math.abs(Math.cos(i))]);
   useEditor.setState({project:p,past:[],future:[]})
 },fixture)
 await expect(page.getByLabel('Delete Clip 39', {exact:true})).toBeAttached()
 const results=await page.evaluate(async()=>{
  const {realtime}=await import('/src/stores/editor.ts')
  const timeline=document.querySelector('.timeline-panel')
  let mutations=0
  const observer=new MutationObserver(records=>{mutations+=records.filter(r=>r.type!=='attributes'||!['width','height'].includes(r.attributeName||'')).length})
  observer.observe(timeline,{subtree:true,childList:true,characterData:true,attributes:true})
  const samples=[];let last=performance.now()
  await new Promise(resolve=>{let n=0;const step=(now)=>{if(n>10)samples.push(now-last);last=now;realtime.zoom=1+(n%90)/30;realtime.position=n*350; n++;if(n<250)requestAnimationFrame(step);else resolve()};requestAnimationFrame(step)})
  observer.disconnect();samples.sort((a,b)=>a-b)
  return {layers:40,frames:samples.length,medianMs:samples[Math.floor(samples.length/2)],p95Ms:samples[Math.floor(samples.length*.95)],meanFps:1000/(samples.reduce((a,b)=>a+b,0)/samples.length),mutations}
 })
 console.log(JSON.stringify(results))
 fs.mkdirSync('test-results',{recursive:true});fs.writeFileSync('test-results/timeline-performance.json',JSON.stringify(results,null,2))
 expect(results.mutations).toBe(0)
 expect(results.p95Ms).toBeLessThan(25)
 expect(results.meanFps).toBeGreaterThan(55)
 const canvas=page.locator('.timeline-panel canvas');const box=await canvas.boundingBox()
 await page.mouse.move(box.x+100,box.y+40);await page.mouse.down();await page.mouse.move(box.x+180,box.y+40,{steps:15});await page.mouse.up()
 await page.getByRole('button',{name:'Undo',exact:true}).click()
 await page.getByRole('button',{name:'Redo',exact:true}).click()
 await page.getByRole('button',{name:'FX',exact:true}).click()
 await expect(page.getByText('Composition passes')).toBeVisible()
 await page.getByLabel('Master Preset').selectOption('1')
 await expect(page.getByLabel('Master Preset')).toHaveValue('1')
})
