import { expect, test } from '@playwright/test'

test.use({ launchOptions:{args:['--mute-audio']} })
test.setTimeout(90_000)

test('console crossfade is constant power, reaches both endpoints and keeps master sample headroom', async ({ page }) => {
  await page.goto('/')
  const mixes = await page.evaluate(async () => {
    const { DjMixGraph, DJ_CONSOLE_PEAK } = await import('/src/dj-console-audio.ts')
    async function render(cross, louder = false) {
      const rate = 48000
      const frames = 16384
      const ctx = new OfflineAudioContext(2, frames, rate)
      const graph = new DjMixGraph(ctx)
      graph.setCrossfader(cross)
      graph.setMaster(1)
      for (const [i, id] of ['a','b'].entries()) {
        const track = ctx.createBuffer(2, frames, rate)
        for (let ch=0; ch<2; ch++) {
          const output = track.getChannelData(ch)
          for (let n=0; n<frames; n++) {
            output[n] = louder ? (ch === 0 ? 1 : -1) : 0.18*Math.sin(n * Math.PI*2*(i ? 880:220)/rate)
          }
        }
        const source = ctx.createBufferSource()
        source.buffer = track
        source.connect(graph.input(id))
        source.start()
      }
      const results = await ctx.startRendering()
      const pcm = results.getChannelData(0).slice(6000, 15600)
      const power = (hz) => {
        let re=0, im=0
        for (let i=0; i<pcm.length; i++) {
          const t = i * Math.PI*2*hz/rate
          re += pcm[i]*Math.cos(t); im += pcm[i]*Math.sin(t)
        }
        return Math.hypot(re, im)*2/pcm.length
      }
      return { a:power(220), b:power(880), peak:Math.max(...pcm.map(Math.abs)) }
    }
    return {
      left:await render(-1), center:await render(0), right:await render(1),
      loud:await render(0,true), ceiling:DJ_CONSOLE_PEAK,
    }
  })
  expect(mixes.left.a).toBeCloseTo(0.18, 3)
  expect(mixes.left.b).toBeLessThan(0.0001)
  expect(mixes.right.a).toBeLessThan(0.0001)
  expect(mixes.right.b).toBeCloseTo(0.18, 3)
  expect(mixes.center.a).toBeCloseTo(Math.SQRT1_2 * 0.18, 3)
  expect(mixes.center.b).toBeCloseTo(Math.SQRT1_2 * 0.18, 3)
  expect(mixes.loud.peak).toBeGreaterThan(0.8)
  expect(mixes.loud.peak).toBeLessThanOrEqual(mixes.ceiling + 0.000001)
})

test('actual Chromium media from two WAV files can play, crossfade, cue independently and keep a tone on pitch at 115%', async ({ page }) => {
  await page.goto('/')
  await page.evaluate(async () => {
    const { DjConsoleAudio } = await import('/src/dj-console-audio.ts')
    const dj = new DjConsoleAudio()
    // An out-of-phase right channel must not disappear from a real peak meter.
    const tone = (hz, name) => {
      const rate=48000, frames=10 * rate
      const bytes=new Uint8Array(44+frames*4)
      const d=new DataView(bytes.buffer)
      const text=(offset,s)=>bytes.set(new TextEncoder().encode(s),offset)
      text(0,'RIFF'); d.setUint32(4,36+frames*4,true); text(8,'WAVEfmt ')
      d.setUint32(16,16,true); d.setUint16(20,1,true); d.setUint16(22,2,true)
      d.setUint32(24,rate,true); d.setUint32(28,rate*4,true)
      d.setUint16(32,4,true); d.setUint16(34,16,true)
      text(36,'data'); d.setUint32(40,frames*4,true)
      for(let i=0;i<frames;i++) {
        const y=Math.round(0.3*32767*Math.sin(i*2*Math.PI*hz/rate))
        d.setInt16(44+i*4,y,true); d.setInt16(46+i*4,-y,true)
      }
      return new File([bytes],name,{type:'audio/wav'})
    }
    await Promise.all([dj.load('a',tone(220,'Kick A.wav')),dj.load('b',tone(880,'Synth B.wav'))])
    window.testDj = dj
    window.testPower = hz => {
      const pcm = new Float32Array(8192)
      dj.readMaster(0, pcm)
      let re=0, im=0
      for (let i=0;i<pcm.length;i++){
        const phase=i*2*Math.PI*hz/dj.sampleRate
        re+=pcm[i]*Math.cos(phase); im+=pcm[i]*Math.sin(phase)
      }
      return Math.hypot(re,im)*2/pcm.length
    }
    const start = document.createElement('button')
    start.id='dj-test-start'
    start.style='position:fixed;z-index:2147483647;top:0;left:0'
    start.textContent='Start synthetic console'
    start.onclick=()=>{ void Promise.all([dj.play('a'),dj.play('b')]) }
    document.body.append(start)
    dj.setCrossfader(-1)
  })
  try {
    await page.locator('#dj-test-start').click()
    await expect.poll(() => page.evaluate(() => {
      const snap=window.testDj.snapshot()
      return snap.decks.a.playing && snap.decks.b.playing && snap.decks.a.peak>0.12 && snap.decks.b.peak>0.12
        && snap.masterPeak > 0.15
    }), {timeout:6000}).toBe(true)
    await expect.poll(() => page.evaluate(() => window.testPower(220) > window.testPower(880)*15)).toBe(true)
    await page.evaluate(()=>window.testDj.setCrossfader(0))
    await expect.poll(() => page.evaluate(() => {
      const [left,right]=[window.testPower(220),window.testPower(880)]
      return left>0.12 && right>0.12 && Math.abs(left-right) < 0.025
    })).toBe(true)
    await page.evaluate(() => {
      const d=window.testDj
      d.setCrossfader(1)
      d.seek('a',1.75)
      d.setCue('a')
      d.seek('a',3.5)
      d.toCue('a')
      d.setTempo('b',115)
    })
    const result = await page.evaluate(() => window.testDj.snapshot())
    expect(result.decks.a.cue).toBeCloseTo(1.75, 1)
    expect(result.decks.a.position).toBeCloseTo(1.75, 1)
    expect(result.decks.a.playing).toBe(false)
    expect(result.decks.b.playing).toBe(true)
    expect(result.decks.b.pitchLock).toBe(true)
    expect(result.decks.b.tempo).toBe(115)
    await expect.poll(() => page.evaluate(() => window.testPower(880) > window.testPower(1012)*10 &&
      window.testPower(880) > window.testPower(220)*10 && window.testPower(880)>0.12)).toBe(true)
    await expect.poll(() => page.evaluate(() => window.testDj.snapshot().decks.b.position)).toBeGreaterThan(result.decks.b.position + 0.1)
    const before = await page.evaluate(async () => {
      await window.testDj.play('a')
      return window.testDj.snapshot().decks
    })
    await page.waitForTimeout(700)
    const after = await page.evaluate(() => window.testDj.snapshot().decks)
    const rate = (after.b.position - before.b.position) / (after.a.position - before.a.position)
    expect(rate).toBeGreaterThan(1.06)
    expect(rate).toBeLessThan(1.24)
  } finally {
    await page.evaluate(() => window.testDj?.dispose())
  }
})



test('deck EQ and trim affect only their own channel, and master trim affects both', async ({ page }) => {
  await page.goto('/')
  const [base, edited, master] = await page.evaluate(async () => {
    const { DjMixGraph } = await import('/src/dj-console-audio.ts')
    const rate=48000, frames=16000
    return Promise.all([0,1,2].map(async kind => {
      const ctx=new OfflineAudioContext(2,frames,rate)
      const mix=new DjMixGraph(ctx)
      if (kind > 0) { mix.setTrim('a',0.4); mix.setEq('b','high',9) }
      if (kind === 2) mix.setMaster(0.41)
      for (const [deck,hz] of [['a',180],['b',7400]]) {
        const input=ctx.createBuffer(1,frames,rate)
        const pcm=input.getChannelData(0)
        for(let i=0;i<frames;i++) pcm[i]=0.10*Math.sin(i*2*Math.PI*hz/rate)
        const src=ctx.createBufferSource()
        src.buffer=input
        src.connect(mix.input(deck))
        src.start()
      }
      const out=(await ctx.startRendering()).getChannelData(0).slice(6000,15600)
      return [180,7400].map(hz=>{
        let re=0, im=0
        for(let i=0;i<out.length;i++) {
          const t=i*2*Math.PI*hz/rate
          re+=out[i]*Math.cos(t); im+=out[i]*Math.sin(t)
        }
        return Math.hypot(re,im)*2/out.length
      })
    }))
  })
  expect(edited[0]/base[0]).toBeCloseTo(0.4,2)
  expect(edited[1]/base[1]).toBeGreaterThan(1.6)
  expect(master[0]/edited[0]).toBeCloseTo(0.5,2)
  expect(master[1]/edited[1]).toBeCloseTo(0.5,2)
})
