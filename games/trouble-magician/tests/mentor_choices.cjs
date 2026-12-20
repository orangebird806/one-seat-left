// Exercise all legal answers, including guaranteed misses and stop.
// Use a fresh browser context per width. These pages are static and must
// work without any API calls or access to a room.
const assert=require('node:assert/strict')
const questions=require('../web/src/positions.json')

module.exports=async function tryEveryMove(browser,origin,width) {
  const p=await browser.newPage({viewport:{width,height:810},locale:'zh-CN'})
  const problems=[]
  p.setDefaultTimeout(6000)
  p.on('pageerror',e=>problems.push(e.message))
  p.on('request',r=>{
    if(!r.url().startsWith(origin+'/') || r.url().includes('/api/') || r.method()!=='GET') problems.push(r.url())
  })
  let moves=0, compared=0, unavailable=0, calls=0, matches=0, followups=0
  for(const {id,game} of questions) {
    const lesson=require('../web/src/answers/'+id+'.json')
    const url=origin+'/lessons.html#play/'+id
    await p.goto(url)
    await p.waitForSelector('nav a[aria-current=page][href="#play/'+id+'"]')
    for(const m of game.legal_actions) {
      const choice=m.spell||0
      const picked=lesson.action.spell||0
      const key=id+'/'+choice
      const before=p.locator('[data-attempt="'+choice+'"]')
      assert.equal(await before.count(),1,key)
      const title=(await before.locator("strong").textContent()).split(" · ").pop()
      await before.evaluate(btn=>btn.click())
      await p.waitForSelector('.p-selected')
      const check=await p.evaluate(()=>{
        const get=k=>document.querySelector(k)
        const notes=get('.notebook')
        const rival=get('[data-rival][aria-pressed=true]')
        const omitted=get('.skipped[open] [data-empty][aria-pressed=true]')
        const misplaced=[]
        const scan=stage=>{
          if(document.documentElement.scrollWidth>innerWidth+1) misplaced.push(stage+' page')
          for(const el of document.querySelectorAll('.p-selected,.duel,.follow-answers,.notes-head,.trial-result,.reply-text,.hand-heart,table,.dragon,.empty-price,.p-answer,.recounted')) {
            if(el.scrollWidth>el.clientWidth+2) misplaced.push(stage+' '+el.tagName+'.'+el.className)
          }
        }
        scan('answer')
        const follow=[...notes.querySelectorAll('[data-follow]')]
        for(const btn of follow) {
          btn.click()
          const topic=btn.dataset.follow
          const detail=get('[data-response="'+topic+'"]:not([hidden])')
          if(!detail) misplaced.push('hidden '+topic)
          scan(topic)
          const target=get('[data-look="'+topic+'"]')
          target.click()
          const back=get('[data-back-ask]')
          if(!back || !back.getClientRects().length) misplaced.push('no target '+topic)
          scan('detail '+topic)
          if(back)back.click()
          if(document.activeElement!==btn) misplaced.push('return '+topic)
          btn.click()
        }
        return {rival:rival?.dataset.rival,skipped:omitted?.dataset.empty,
          feint:!!get('.feint-note'),refused:!!get('.dragon-declined[open]'),
          title:get('.p-selected strong').innerText, reply:get('.p-selected span').innerText,
          broken:/undefined|NaN|Infinity/.test(notes.textContent),follow:follow.length,misplaced}
      })
      const a=lesson.analysis
      assert.equal(check.title,'你选了'+title,key)
      assert(!check.broken,key)
      assert.deepEqual(check.misplaced,[],key+' '+check.misplaced)
      followups+=check.follow
      if(choice===picked) {
        assert.match(check.reply,/想到一块/,key)
        matches++
      } else if(choice===1 && a.declined) {
        assert(check.refused,key)
        calls++
      } else if(!a.lines.some(x=>x.spell===choice)) {
        assert.equal(check.skipped,String(choice),key)
        assert.match(check.reply,/没算胜算/,key)
        unavailable++
      } else if(a.misdirection) {
        assert(check.feint,key)
        calls++
      } else {
        assert.equal(check.rival,String(choice),key)
        compared++
      }
      moves++
      await p.locator('[data-repeat]').evaluate(btn=>btn.click())
      assert.equal(await p.locator('.p-selected,.notebook,.p-invitation .recommended').count(),0,key)
      assert.equal(p.url(),url,key)
    }
  }
  assert.equal(matches,questions.length)
  assert.deepEqual(problems,[])
  await p.close()
  assert.equal(moves,compared+unavailable+calls+matches)
  console.log('Verified all choices at '+width+'px',{moves,compared,unavailable,calls,matches,followups})
}
