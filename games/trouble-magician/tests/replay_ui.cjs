// Run with the same CHROME, WEB_DIR and MAGICIAN_BIN_DIR as learning_ui.cjs.
// This creates only synthetic rooms, and uses the real browser download for import.
const assert=require('node:assert/strict')
const fs=require('node:fs/promises')
const path=require('node:path')
const net=require('node:net')
const os=require('node:os')
const {spawn}=require('node:child_process')
const {once}=require('node:events')
const {setTimeout:delay}=require('node:timers/promises')
const {chromium}=require('playwright-core')

async function layouts(page) {
  for(const width of [320,360,390,420,570,710,742,960,961,1080,1152,1280,1366,1920]) {
    await page.setViewportSize({width,height:860})
    const overflow=await page.evaluate(()=>{
      const items=[]
      if(document.documentElement.scrollWidth>innerWidth+1)items.push('window')
      const sel='.replay-page,.replay-page button,.replay-deck,.replay-guest,.replay-seat,.replay-board,.replay-stone,.replay-events,.recent-chants,.hp,.seat-top,.modal,.replay-opt,.replay-guide,.study-jumps'
      for(const item of document.querySelectorAll(sel)){
        if(item.clientWidth && item.scrollWidth>item.clientWidth+2)items.push(item.className+':'+(item.scrollWidth-item.clientWidth))
      }
      return items
    })
    assert.deepEqual(overflow,[],'overflow at '+width+': '+overflow.join(', '))
  }
  await page.setViewportSize({width:1320,height:900})
}
async function test(browser,base) {
  const api=async(url,body,token)=>{
    const res=await fetch(base+'/api'+url,{
      method:body?'POST':'GET',
      headers:{'Content-Type':'application/json',...(token?{Authorization:'Bearer '+token}:{})},
      body:body?JSON.stringify(body):undefined,
    })
    const data=await res.json()
    assert.equal(res.status,200,data.error)
    return data
  }
  const owner=await api('/rooms',{name:'Private room',player_name:'Secret human',
    players:4,ai_count:3,participate:true,ai_driver:'external',ai_difficulties:Array(3).fill('expert')})
  const url='/rooms/'+owner.code
  const robots=(await api(url+'/agents',undefined,owner.token)).agents
  for(const a of robots)await api(url+'/ready',{difficulty:'expert'},a.token)
  const keys=[owner.token,...robots.map(x=>x.token)]
  let room=await api(url+'/start',{revision:3,first:1},owner.token)
  const p=await browser.newPage({viewport:{width:1320,height:900},acceptDownloads:true})
  p.setDefaultTimeout(10000)
  const errors=[],writes=[]
  p.on('pageerror',err=>errors.push(err.message))
  p.on('request',r=>{
    if(r.url().endsWith('/api/replays') && r.headers().authorization)errors.push('token in import')
    if(r.url().includes('/api/rooms/') && r.method()!=='GET')writes.push(r.url())
  })
  const see=selector=>p.locator(selector).first().waitFor({state:'visible'})
  const click=selector=>p.locator(selector).first().click()
  const checkEffect=async(stage,spell)=>{
    const canvas=stage+' .spell-canvas'
    await see(canvas)
    await p.waitForFunction(selector=>{
      const layer=document.querySelector(selector)
      if(!layer?.width || !layer.height)return false
      const rect=layer.getBoundingClientRect()
      const head=document.querySelector('.cast-feedback').closest('.spell-head').getBoundingClientRect()
      const x=(head.left-rect.left)*layer.width/rect.width
      const y=(head.top-rect.top)*layer.height/rect.height
      return layer.getContext('2d').getImageData(x,y,head.width,head.height).data.some(v=>v>0)
    },canvas)
    assert.equal(await p.locator('.spell-canvas').count(),1)
    assert.equal(await p.locator(canvas).evaluate(c=>getComputedStyle(c).pointerEvents),'none')
    assert.equal(await p.locator('.cast-feedback').getAttribute('data-spell'),String(spell))
    assert.equal(await p.locator('.cast-feedback').evaluate(f=>getComputedStyle(f).backgroundColor),'rgba(0, 0, 0, 0)')
  }
  const save=async(selector)=>{
    const [file]=await Promise.all([p.waitForEvent('download'),click(selector)])
    assert.match(file.suggestedFilename(),/\.json$/)
    return JSON.parse(await fs.readFile(await file.path(),'utf8'))
  }
  const session=async()=>p.evaluate(()=>JSON.parse(sessionStorage.getItem('magician-session')))
  await p.goto(base)
  await p.evaluate(value=>sessionStorage.setItem('magician-session',JSON.stringify(value)),owner)
  await p.reload()
  await see('.room-page')
  assert.match(await p.locator('[data-cast="5"]').innerText(),/闪电风暴/)
  assert.equal(await p.locator('.hp small,[data-export-replay]').count(),0)
  let moves=[],firstCycle=true
  while(room.game.phase!=='finished') {
    const g=room.game
    const seat=g.phase==='round_end'?0:g.turn
    const action=g.phase==='round_end'?{type:'next_round'}:
      g.phase==='choose_secret'?{type:'take_secret',index:g.secret_slots[0]}:
      g.minimum>1?{type:'stop'}:{type:'cast',spell:g.round===1?4:8}
    room=await api(url+'/actions',{action,revision:room.revision},keys[seat])
    moves.push([seat,action])
    if (g.round===1 && seat!==0 && action.type==='cast' && moves.length<9) {
      await see(`.seat-card[data-seat="${seat}"] .spell-head [data-cast-number="${moves.length}"]`)
      assert.equal(await p.locator('.cast-feedback').count(),1)
      assert.equal((await p.locator('.cast-feedback').innerText()).trim(),'')
      assert.equal(await p.locator('body>.cast-feedback,.board-panel .cast-feedback').count(),0)
      await checkEffect('.seats',action.spell)
      const event=room.game.events.findLast(e=>e.kind==='cast'||e.kind==='miscast')
      const affected=event.hp_changes.flatMap((d,i)=>d<0?[i]:[])
      assert.deepEqual(await p.locator('.spell-head.hurt').evaluateAll(heads=>
        heads.map(h=>+h.closest('[data-seat]').dataset.seat)),affected)
    }
    if(firstCycle && room.game.turn===0 && seat===3) {
      firstCycle=false
      await see('.recent-chants [data-caller="2"]')
      assert.equal(await p.locator('.recent-chants>div').innerText(),'咏唱记录')
      assert.deepEqual(await p.locator('[data-caller]').evaluateAll(rows=>rows.map(x=>+x.dataset.caller)),[1,2,3])
      const missed=room.game.events.filter(e=>e.kind==='miscast').length
      assert.equal(await p.locator('.miss-call').count(),missed)
      await layouts(p)
    }
    assert(moves.length<2048)
  }
  await see('[data-open-replay]')
  assert.equal(await p.locator('html').getAttribute('data-scene'),'blood')
  const file=await save('[data-export-replay]')
  assert.deepEqual(file.actions,moves)
  for(const hidden of ['Private room','Secret human',...keys])assert(!JSON.stringify(file).includes(hidden))
  await click('[data-open-replay]')
  await see('.replay-page')
  assert.equal(await p.locator('html').getAttribute('data-scene'),'day')
  await layouts(p)
  assert.equal(await p.locator('.replay-seat.pov .hidden-face').count(),5)
  await click('[data-reveal-hand]')
  assert.equal(await p.locator('.replay-seat.pov .hidden-face').count(),0)
  await click('[aria-label="下一手"]')
  await see('.replay-seat[data-seat="1"] .cast-feedback')
  await checkEffect('.replay-stage',4)
  await p.emulateMedia({reducedMotion:'reduce'})
  await click('[aria-label="回到开局"]')
  await click('[aria-label="下一手"]')
  await see('.cast-feedback')
  assert.equal(await p.locator('.spell-canvas').count(),0)
  await p.emulateMedia({reducedMotion:'no-preference'})
  await click('[aria-label="跳到终局"]')
  assert.match(await p.locator('.replay-now').innerText(),/登顶星塔/)
  await layouts(p)
  await p.selectOption('[data-replay-round]',{label:'第 2 轮'})
  await see('.replay-events [aria-current="step"]')
  const seat=p.locator('[data-replay-seat]')
  await seat.selectOption('1')
  await see('.replay-seat.pov[data-seat="1"]')
  await click('[data-modal="recap"]')
  await see('.recap-picks')
  await click('[data-recap-reveal]')
  await see('.recap-twins')
  await click('.recap-picks [data-quiz]')
  await see('.redo-question')
  await click('.redo-question [data-attempt]')
  await see('.review-heading')
  await p.selectOption('[data-review-jump]','1')
  await see('[data-sequence="0"]')
  await click('.keep>summary')
  const observations=await save('[data-export-views]')
  assert.equal(observations.length,1)
  assert.equal(observations[0].viewer,1)
  assert.equal(observations[0].players[1].hand,null)
  assert(observations[0].players.every((x,i)=>i===1||x.secrets===null))
  await p.keyboard.press('Escape')
  await see('.replay-page')
  await p.reload()
  await see('.replay-seat.pov[data-seat="1"]')
  assert.deepEqual(await session(),owner)
  await click('[data-exit-replay]')
  await see('.result-panel')
  assert.equal(await p.locator('html').getAttribute('data-scene'),'blood')
  await click('.room-tools [data-home]')
  await see('.landing')
  const upload=async data=>{
    const [picker]=await Promise.all([p.waitForEvent('filechooser'),click('[data-import-replay]')])
    await picker.setFiles({name:'match.replay.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(data))})
  }
  await upload(file)
  await see('.replay-page')
  assert.deepEqual(await save('[data-export-replay]'),file)
  await p.selectOption('[data-replay-speed]','4')
  await click('[data-replay-play]')
  await p.waitForFunction(()=>+document.querySelector('[data-scrub]').value>0)
  await click('[data-replay-play]')
  const now=await p.inputValue('[data-scrub]')
  await delay(550)
  assert.equal(await p.inputValue('[data-scrub]'),now)
  await upload({...file,scores:[]})
  await p.waitForFunction(()=>document.querySelector('.toast')?.textContent.includes('比分'))
  assert.equal(await p.inputValue('[data-scrub]'),now)
  await click('[data-exit-replay]')
  await see('.landing')
  assert.deepEqual(await session(),owner)
  assert.deepEqual(writes,[])
  assert.deepEqual(errors,[])
  await p.close()
}

async function main(){
  const directory=await fs.mkdtemp(path.join(os.tmpdir(),'magician-replay-ui-'))
  const listener=net.createServer().listen(0,'127.0.0.1')
  await once(listener,'listening')
  const addr='127.0.0.1:'+listener.address().port,base='http://'+addr
  await new Promise(resolve=>listener.close(resolve))
  const exe=path.join(process.env.MAGICIAN_BIN_DIR || 'target/release',
    'magician-server'+(process.platform==='win32'?'.exe':''))
  const server=spawn(exe,[],{env:{...process.env,DATA_DIR:directory,BIND_ADDR:addr},stdio:['ignore','ignore','inherit']})
  try {
    for(let k=0;k<100;k++) {
      try {if((await fetch(base+'/api/health')).ok)break}catch{}
      await delay(50)
    }
    const browser=await chromium.launch({executablePath:process.env.CHROME||'/usr/bin/google-chrome',
      headless:true,args:['--disable-dev-shm-usage','--no-proxy-server','--disable-background-networking']})
    try {await test(browser,base)} finally {await browser.close()}
    console.log('Verified in-seat casting, day review, import/export, perspectives, quiz, playback and room return.')
  }finally{
    if(server.exitCode===null && server.kill())await once(server,'exit')
    await fs.rm(directory,{recursive:true,force:true})
  }
}
main().catch(e=>{console.error(e);process.exitCode=1})
