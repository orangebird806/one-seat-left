// Independently enumerate complete leaf histories. Their spell strings
// must fit the hypothetical rack. Count ordered secret faces by falling
// factorials, then compare to the browser's step-by-step conditioning.
const assert=require('node:assert/strict')
const stats={lines:0, conditioned:0, explicit:0, complete:0, examples:0, shown:0}
const close=(a,b)=>assert(Math.abs(a-b)<1e-8,[a,b].join(' / '))
const copies=(a,k)=>a.filter(x=>x===k).length
function falling(n,k) {
  let product=1
  for(let i=0;i<k;i++) product*=n-i
  return product
}

function leaves(line) {
  const paths=[]
  function expand(s,rows,casts,faces,rolls) {
    for(const b of rows) {
      const seen=b.secret?[...faces,b.secret]:faces
      const dice=rolls+Number(!!b.die)
      const hits=b.hit?[...casts,s]:casts
      if(b.next?.length) expand(b.follow.spell,b.next,hits,seen,dice)
      else paths.push({hits,seen,dice,miss:b.hit?0:s,won:b.hit && !!b.payout})
    }
  }
  expand(line.spell,line.branches,[],[],0)
  return paths
}

function byCounting(l,paths,stones) {
  const n=l.unseen.reduce((a,b)=>a+b,0)-stones.length
  const outcomes=new Set()
  let total=0,take=0
  next: for(const {hits,seen,dice,miss,won} of paths) {
    let ways=1
    for(let k=1;k<=8;k++) {
      const held=copies(stones,k), spent=copies(hits,k)
      if(spent>held || k===miss && spent<held) continue next
      ways*=falling(l.unseen[k]-held,copies(seen,k))
    }
    if(!ways) continue
    const mass=ways/(falling(n,seen.length)*3**dice)
    total+=mass
    if (won) take+=mass
    outcomes.add(miss?JSON.stringify({step:hits.length+1,spell:miss}):'end')
  }
  close(total,1)
  const one=[...outcomes][0]
  return {take,miss:outcomes.size===1 && one!=='end'?JSON.parse(one):undefined}
}

function check(l,{givenHand,sameStart,ifDifferent}) {
  for(const line of l.analysis?.lines??[]) {
    if (!line.spell) continue
    stats.lines++
    const paths=leaves(line)
    if(paths.some(x=>x.seen.length)) stats.explicit++
    let rest=0, other=0, strike=0, clear=0, known=0
    for (const [i,h] of l.hands.entries()) {
      if(!h.probability) continue
      const forecast=givenHand(l,line,h)
      assert(forecast)
      const verify=byCounting(l,paths,h.stones)
      close(forecast.take,verify.take)
      assert.deepEqual(forecast.miss,verify.miss)
      if(forecast.miss && forecast.miss.step>1) stats.examples++
      const route=(line.finishes??[]).filter(x=>x.clear && x.spells.join()===h.stones.join())
      close(forecast.clear*h.probability,route.reduce((p,x)=>p+x.chance,0))
      stats.conditioned++
      known+=h.probability
      strike+=h.probability*forecast.strike
      clear+=h.probability*forecast.clear
      if(i && h.stones.includes(line.spell)) {
        rest+=h.probability*forecast.take
        other+=h.probability
      }
    }
    const correct=l.alternatives===l.hands.length
    if (correct) close(known,1)
    const total=line.outcomes.strike+line.outcomes.clear
    assert(strike<=line.outcomes.strike+1e-8 && clear<=line.outcomes.clear+1e-8)
    assert(total-strike-clear<=1-known+1e-8)
    if(correct) {
      stats.complete++
      close(strike,line.outcomes.strike)
      close(clear,line.outcomes.clear)
    }
    const c=sameStart(l,line)
    const shown=ifDifferent(l,line)
    if (shown) {
      stats.shown++
      assert(c && c.top-c.rest>=.08 && c.portion>=.25)
      assert.doesNotMatch(shown,/undefined|NaN|Infinity/)
    }
    if(!c) continue
    const p=l.hands[0].probability
    close(c.top*p+c.rest*(l.probabilities[line.spell]-p),total)
    if(correct) close(c.rest,rest/other)
    assert(c.rest>=0 && c.rest<=1 && c.portion<=1+1e-8)
  }
}
// Condition on EVERY compatible rack from a separate public postmortem.
// Some of them are not in the published three guesses. Compare them too.
const review={moves:0,hands:0,plans:0,early:0,cut:0,dice:0,clear:0}
function checkReview(x,end,{answerSheet,withStones,givenHand,index,name}) {
  const {lesson:l,game:g,played,possible}=x
  if(!l) return
  review.moves++
  const pick=index(l.action)
  const retry=g.legal_actions.map(index).find(k=>k!==pick && k!==played)
  const display=answerSheet(end,g,l,played,retry)
  assert.match(display,/class="answer-plan"/)
  assert.doesNotMatch(display,/NaN|null|undefined|data-attempt|data-cast|data-follow/)
  assert.equal(answerSheet(null,g,l,played,retry),'')
  assert.equal(answerSheet({...end,round:end.round+1},g,l,played,retry),'')
  assert.equal(answerSheet(end,{...g,viewer:null},l,played,retry),'')
  assert.equal(answerSheet({...end,phase:'playing'},g,l,played,retry),'')
  const buttons=Array.from(display.matchAll(/data-check-hand="([1-8]+)"/g),m=>m[1])
  assert.deepEqual(buttons,possible.length===1?[]:possible)
  const lines=l.analysis?.lines.map(x=>[x,leaves(x)])??[]
  const actions=[...new Set([pick,played,retry].filter(s=>s!==undefined))]
  for(const hand of possible) {
    review.hands++
    const result=withStones(l,hand,played,retry)
    assert(result.includes(Array.from(hand).join('、')))
    if(possible.length===1) assert(display.includes(result))
    const rows=result.match(/<tr>.*?<\/tr>/g)
    assert.equal(rows.length,actions.length)
    const stones=Array.from(hand,Number)
    for(const [i,k] of actions.entries()) {
      const row=rows[i]
      assert(row.includes(name(k)))
      if(!k) {assert(row.includes('交给下家'));continue}
      if(!stones.includes(k)) {assert(row.includes('第一声就念空'));review.early++;continue}
      assert(!row.includes('第一声就念空'))
      const entry=lines.find(([x])=>x.spell===k)
      if(!entry) {assert(row.includes('第一声能中'));continue}
      const [line,paths]=entry
      const plan=givenHand(l,line,{stones})
      const expected=byCounting(l,paths,stones)
      assert(plan)
      close(plan.take,expected.take)
      assert.deepEqual(plan.miss,expected.miss)
      review.plans++
      if(expected.miss) {
        review.cut++
        assert(row.includes('第 '+expected.miss.step+' 声'+name(expected.miss.spell)+'念空'))
      } else if(plan.clear>1-1e-12) {
        review.clear++
        assert(row.includes('清空'))
      } else if(plan.take>1e-12 && plan.take<1-1e-12) {
        review.dice++
        assert(row.includes('拿下本轮 ') && row.includes('%'))
      }
    }
  }
}
module.exports={stats,check,review,checkReview}
