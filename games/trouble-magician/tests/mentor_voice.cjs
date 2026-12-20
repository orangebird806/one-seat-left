// Pipe the output of lesson_cases to this file. Compile the same functions
// as the game with web's existing TypeScript dependency (no install needed).
const fs = require('node:fs')
const path = require('node:path')
const os = require('node:os')
const assert = require('node:assert/strict')
const readline = require('node:readline')
const {createRequire} = require('node:module')
const root = path.join(__dirname, '..')
const web = path.resolve(process.env.WEB_BUILD_ROOT || path.join(root, 'web'))
const ts = createRequire(path.join(web, 'package.json'))('typescript')
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'voice-'))
process.on('exit', ()=>fs.rmSync(tmp,{recursive:true,force:true}))
for (const module of ['reading','table','reactions','signals','tells','race','evidence','walk','revisit','confidence','pressure','prizes','finish','readback','odds','mentor','comparison','dragon','feedback','reveal','results','followup','related','hearing','replies','rack','standings']) {
  const file = path.join(root, 'web','src',module+'.ts')
  const js = ts.transpileModule(fs.readFileSync(file,'utf8'), {
    compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.CommonJS}
  })
  fs.writeFileSync(path.join(tmp,module+'.js'),js.outputText)
}
const {resets,scoreAnswer}=require(path.join(tmp,'standings'))
const racks=require(path.join(root,'tests','mentor_rack.cjs'))
const {givenHand,sameStart,ifDifferent}=require(path.join(tmp,'rack'))
const {hearOnce,hearing,readingRows}=require(path.join(tmp,'hearing'))
const {related}=require(path.join(tmp,'related'))
const puzzles=JSON.parse(fs.readFileSync(path.join(root,'web/src/positions.json')))
  .map(({id,game,choices})=>({id,game,choices,get lesson(){throw new Error("Read an answer while matching")}}))
let suggested=0,available=0
const {reconstruct,answerSheet,withStones}=require(path.join(tmp,'reveal'))
const {attemptText,cost,emptyPanel,backfireResult}=require(path.join(tmp,'feedback'))
const {mixResponses} = require(path.join(tmp,'dragon'))
const {confidenceView,pointResult,switches,guardedChoice}=require(path.join(tmp,'confidence'))
const {explain} = require(path.join(tmp,'mentor'))
const {reactions}=require(path.join(tmp,'reactions'))
const {signalGaps,missEcho,callGaps} = require(path.join(tmp,'signals'))
const {evidence} = require(path.join(tmp,'evidence'))
const {revisitPanel,reconsider,secondStone}=require(path.join(tmp,'revisit'))
const {comparison,scoreChange} = require(path.join(tmp,'comparison'))
const {handAndHealth,bothChanges}=require(path.join(tmp,'readback'))
const {index,witness,cover,listenerFor,name} = require(path.join(tmp,'reading'))
const {visibleTable,endings,examples,replay,extraHeart}=require(path.join(tmp,'replies'))
const {canWalk, walkStep, traceTurn} = require(path.join(tmp,'walk'))
const {stoneTell,hideLine} = require(path.join(tmp,'tells'))

let seen=0, pairs=0, guesses=0, flips=0, conceal=0, swaps=0
let rehearsals=0, boards=0, turns=0, eliminated=0
let combined=0, combinedBuiltIn=0
const topics = new Map()
const followups = new Map()
const ears={rows:0,checked:0,focused:0,corrected:0}

function rehearsal(g,l,r,alt) {
  if (!canWalk(l)) {
    assert(!l.analysis || l.analysis.misdirection || l.analysis.lines.every(x=>!x.spell))
    return
  }
  rehearsals++
  const actor=l.seat, me=g.players[actor]
  function step(line,path) {
    boards++
    const t=traceTurn(g,l,line,path)
    assert.equal(t.trail.length,path.length)
    assert(t.unused.every(v=>v>=0))
    assert.equal(t.hand,me.hand_count-t.trail.filter(u=>u.result.hit).length)
    const gathered=t.trail.filter(u=>u.spell===4 && u.result.hit).length
    assert.equal(t.secrets,me.secret_count+Math.min(gathered,g.secret_slots.length))
    assert.equal(t.slots,Math.max(0,g.secret_slots.length-gathered))
    assert(t.hp.every(v=>v>=0 && v<=6))
    const view=walkStep(r,g,l,line,path)
    assert.doesNotMatch(view,/NaN|undefined|null|data-cast|data-attempt|data-modal/)
    assert.equal(view,walkStep(r,alt,l,line,path))
    const end=t.trail.at(-1)?.result
    assert.equal(view.includes('class="next-turn'),!t.spell && !end?.payout && (!end?.hit || !!end.follow))
    if (end?.payout) assert.deepEqual(t.hp,end.payout.hp)
    if (end) {
      assert(Math.abs(end.value-t.value)<1e-8)
      assert.equal(t.spell,end.follow?.spell??0)
      if (end.follow?.spell) {
        const stopped=traceTurn(g,l,line,path,true)
        assert.equal(stopped.value,end.follow.stop)
        assert.deepEqual(stopped.hp,t.hp)
        assert(stopped.choices.length===0 && !stopped.spell)
        assert(view.includes('data-walk-stop'))
        const stopView=walkStep(r,g,l,line,path,true)
        assert(!stopView.includes('data-walk-pick'))
        assert(stopView.includes('class="next-turn'))
      }
      if (end.hit && !end.follow && !end.payout) assert(view.includes('还没选下一声'))
    }
    assert(t.chance>0 && t.chance<=1.000001)
    assert.equal((view.match(/data-walk-pick=/g)||[]).length,t.spell?t.choices.length:0)
    if (!t.spell) {
      turns++
      return t.chance
    }
    return t.choices.reduce((acc,_,i)=>acc+step(line,[...path,i]),0)
  }
  for (const line of l.analysis.lines) {
    assert(Math.abs(step(line,[])-1)<1e-8)
    const prev=line.branches.find(b=>b.follow?.spell)
    if (prev) {
      const {next,...first}=prev
      assert.equal(canWalk({...l,analysis:{...l.analysis,lines:[{...line,spell:index(l.action),branches:[first]}]}}),false)
    }
  }
}

function verify({game:g, lesson:l, id, example}) {
  const seat=l.seat, self=g.players[seat]
  const r={seat,seats:g.players.map((_,i)=>({name:(i+1)+' 号'}))}
  const note=explain(r,g,l)
  topics.set(note.topic,1+(topics.get(note.topic)||0))
  seen++
  const a=l.analysis
  assert(note.text && note.title)
  assert.doesNotMatch(note.text,/NaN|undefined|null|直觉|模型|念收手|我知道他|他一定会|看穿了/)
  // If a spectator sees the active bot's actual stones, nothing in that
  // hand may change the tutor's reasoning or any of the cards she shows.
  const spectator={...r,seat:null}
  const otherView={...g,players:g.players.map((p,i)=>i===seat?{...p,hand:Array(p.hand_count).fill(7)}:p)}
  if (g.phase==='playing') {
    const pick=index(l.action)
    const alternate=a?.lines.find(x=>x.spell!==pick)?.spell??pick
    const linked=related(g,alternate,pick,puzzles)
    available++
    if(linked.length) suggested++
    assert.equal(new Set(linked.map(q=>q.description)).size,linked.length)
    assert(linked.length<=2)
    const fog={...otherView,players:otherView.players.map((p,i)=>i===seat?p:{...p,secrets:[2]}),
      events:[],round:g.round+100}
    assert.deepEqual(related(fog,alternate,pick,puzzles),linked)
    for(const q of linked) {
      const target=puzzles[q.number-1]
      assert.equal(q.id,target.id)
      assert.notEqual(q.id,id)
      assert.equal(q.players,target.game.players.length)
      assert(!/undefined|NaN|Infinity/.test(q.description))
      if (q.description.includes('之间选')) {
        assert(target.choices.includes(alternate) && target.choices.includes(pick))
        assert(q.description.includes(name(pick)) && q.description.includes(name(alternate)))
      }
    }
    const empty=emptyPanel(r,g,l)
    assert.equal(emptyPanel(spectator,g,l),'')
    assert.equal(empty,emptyPanel(r,otherView,l))
    assert.doesNotMatch(empty,/undefined|NaN|null|Infinity|data-cast|data-attempt/)
    if(a) for(const line of a.lines) {
      for(const b of line.branches) if (b.hit===false && b.payout) {
        const {hp,gains,winners}=backfireResult(g)
        assert.deepEqual({hp,gains,winners},b.payout)
      }
    }
    for(const move of g.legal_actions) {
      const k=index(move)
      const phrase=attemptText(r,g,l,k)
      const unscored=a && k && l.physical[k]===0 && l.probabilities[k]===0 &&
        !(k===1 && (a.declined || a.misdirection)) && !a.lines.some(x=>x.spell===k)
      assert.equal(empty.includes('data-empty="'+k+'"'),Boolean(unscored))
      assert.doesNotMatch(phrase,/undefined|NaN|null|Infinity|第 -/)
      assert.equal(phrase,attemptText(r,otherView,l,k))
      if(!k || l.probabilities[k]>0 || k===1 && (a?.misdirection || a?.declined)) continue
      assert.equal(l.physical[k],0)
      assert.match(phrase,/没算胜算/)
      assert(phrase.includes(cost(g,l,k)))
      if(!l.unseen[k]) assert(phrase.includes(k+' 块都齐啦'))
      else if(l.draws_after_miss[k]===0) assert.match(phrase,/还没摸新牌/)
      if(self.hp===1) assert.match(phrase,/直接出局/)
      if(k===1 && self.hp===2) assert.match(phrase,/掷出 2 或 3 就出局/)
      eliminated++
    }
  }
  rehearsal(g,l,spectator,otherView)
  racks.check(l,{givenHand,sameStart,ifDifferent})
  const mainLine=a?.lines.find(x=>x.spell===index(l.action))
  const cross=mainLine && handAndHealth(l,mainLine)
  if(cross) {
    combined++
    if(id) combinedBuiltIn++
    const {health,keep,left,right,rows}=cross
    assert.equal(left,index(l.action))
    assert.notEqual(right,left)
    assert.deepEqual(rows.map(t=>t.hp),[self.hp,self.hp+1,self.hp,self.hp+1])
    assert.deepEqual(rows.map(t=>t.p),[l.hands[0].probability,l.hands[0].probability,keep.after,keep.after])
    assert.deepEqual([health,keep,keep.extra_hp].map(t=>t.spell),[left,left,right])
    assert(![health,keep,keep.extra_hp].some(t=>t.discretion))
    for(const [i,row] of rows.entries()) {
      assert.equal(row.x>row.y,i!==3)
      const from=i?[health,keep,keep.extra_hp][i-1]:undefined
      for(const [j,z] of [[left,row.x],[right,row.y]]) {
        assert.equal(z,from?from.values[j]:a.lines.find(x=>x.spell===j).value)
      }
    }
    for(const origin of [health,keep]) {
      const text=bothChanges(l,mainLine,origin)
      assert(text.includes(name(left)) && text.includes(name(right)))
      assert.doesNotMatch(text,/undefined|NaN|Infinity|念收手/)
    }
    for(const extra_hp of [undefined,{...keep.extra_hp,spell:left},{...keep.extra_hp,discretion:true},
                           {...keep.extra_hp,values:Array(9).fill(null)}]) {
      const copy={...l,analysis:{...a,tests:a.tests.map(t=>t===keep?{...keep,extra_hp}:t)}}
      assert.equal(handAndHealth(copy,mainLine),undefined)
    }
  }
  if(id==='sprint') {
    assert(cross && cross.left===1 && cross.right===8)
    const dragon=a.lines.find(x=>x.spell===1)
    const stats=sameStart(l,dragon)
    assert.equal(stats.top,1)
    assert(Math.abs(stats.rest-.03599652)<1e-7)
    assert(Math.abs(stats.portion-.97666406)<1e-7)
    assert.equal(givenHand(l,{...dragon,branches:dragon.branches.filter(b=>b.die!==2)},l.hands[0]),undefined)
    assert.equal(givenHand(l,dragon,{stones:[1,1,6,6,8],probability:.4}),undefined)
    assert.equal(ifDifferent(l,{...dragon,branches:[]}),"")
  }
  assert.deepEqual(explain(spectator,otherView,l),explain(spectator,g,l))
  const ticket=comparison(spectator,g,l)
  assert.equal(comparison(spectator,otherView,l),ticket)
  const raised=[...ticket.matchAll(/data-follow="(\w+)"/g)].map(m=>m[1])
  assert(raised.length<=2 && new Set(raised).size===raised.length)
  if(raised.length) {
    assert.equal(l.reason,'plan')
    assert.doesNotMatch(ticket,/undefined|NaN|Infinity|念收手/)
    for (const kind of raised) {
      followups.set(kind,1+(followups.get(kind)||0))
      assert(ticket.includes('data-response="'+kind+'" hidden'))
      assert(ticket.includes('data-look="'+kind+'"'))
      if(kind==='listen') assert(ticket.includes('data-reactions="'+index(l.action)+'"'))
      if(kind==='later') assert(ticket.includes('class="heard-turn"'))
      if(kind==='whole') assert(ticket.includes('data-recount="0"'))
      if(kind==='missing') assert(ticket.includes('class="tempo missing"'))
      if(kind==='health' || kind==='score' || kind==='clue') {
        const probe=ticket.split('data-look="'+kind+'" data-experiment="')[1].split('"')[0]
        assert(ticket.includes('data-probe="'+probe+'"'))
        const label=ticket.split('data-probe="'+probe+'"')[1].split('>')[1].split('<')[0]
        if(kind==='clue') {
          const step=Number(label.match(/略过第 (\d+) 手/)[1])
          const t=a.tests.find(t=>t.kind==='ignore'&&t.sequence===step)
          const w=witness(l,t)
          assert(w && !t.discretion && t.values[t.spell]>t.values[index(l.action)]+.0001)
          const response=ticket.split('data-response="clue" hidden>')[1].split('<')[0]
          assert(response.includes(name(w.s)) && response.includes('我当时猜'))
          assert.equal(w.held>w.absent,w.s===index(l.action))
          assert.equal(w.s===index(l.action),l.probabilities[w.s]>t.probabilities[w.s])
        } else assert.match(label,kind==='health'?/血/:/分/)
      }
    }
  }
  const positions=resets(g,l)
  if(a?.score_resets?.length) {
    assert(positions)
    const {rows,all,changed}=positions
    const zero=scoreAnswer(r,g,l,all)
    assert.deepEqual(rows.map(x=>x.seat),g.players.flatMap((p,i)=>p.score?[i]:[]))
    assert(changed.every(q=>q.spell!==index(l.action)))
    if(raised.includes('standings')) {
      assert(positions.all.spell!==index(l.action))
      assert(ticket.includes(scoreAnswer(spectator,g,l,all)))
    }
    if(id==='score') {
      assert.equal(changed.length,1)
      assert.equal(changed[0].seat,1)
      assert.match(zero,/2 号的 4 分.*魔法药水/)
    }
    if(id==='eighth') {
      assert.equal(changed.length,0)
      assert.match(zero,/换谁我都不改招/)
    }
    if(id==='tie') {
      assert.deepEqual(changed.map(x=>x.spell),[2,6])
      assert(changed[1].discretion && !changed[0].discretion)
    }
    // Old and incomplete notebooks cannot support individual claims.
    for(const altered of [rows.slice(1),undefined]) {
      const old={...l,analysis:{...a,score_resets:altered}}
      assert(!resets(g,old))
      assert.equal(scoreAnswer(r,g,old,all),'大家都归零，我会'+(all.spell?'念'+name(all.spell):'收手')+'。')
    }
  } else {
    assert(!positions && !raised.includes('standings'))
  }
  const pages=hearing(spectator,l,note.test)
  assert.doesNotMatch(pages,/NaN|undefined|null|Infinity|data-cast|data-modal/)
  for(const clue of l.clues) {
    ears.rows++
    for(const [k,rates] of clue.chances.entries()) {
      if(!rates) continue
      const [absent,held]=rates,prior=clue.without[k]
      const {after}=hearOnce(prior,held,absent)
      assert(after!==null && Math.abs(after-clue.with[k])<1e-8)
      assert(Math.abs(hearOnce(prior,.5,.5).after-prior)<1e-10)
      ears.checked++
    }
  }
  if (note.test?.kind==='ignore') {
    const w=witness(l,note.test)
    const [first]=readingRows(l,note.test)
    assert(first.open && first.stone===w.s && first.clue.sequence===w.clue.sequence)
    assert(pages.includes('data-source="'+w.clue.sequence+'" data-gem="'+w.s+'"'))
    const loud=require(path.join(tmp,'reading')).loudest(w.clue)
    if (loud.i!==w.s) ears.corrected++
    ears.focused++
  }
  const redirect=/data-hear-at="(\d+)" data-hear-gem="(\d+)"/.exec(ticket)
  if(redirect) {
    const stone=Number(redirect[2]), clue=l.clues.find(x=>x.sequence===Number(redirect[1]))
    assert(clue && clue.chances[stone])
    const [row]=readingRows(l,undefined,{clue,stone})
    assert(row.open && row.clue===clue && row.stone===stone)
  }
  const source=evidence(spectator,l)
  assert.doesNotMatch(source,/NaN|undefined|null|看穿了|他肯定|他一定会/)
  assert.equal(!!source,!!l.reading?.steps.length)
  assert.equal(evidence(r,{...l,reading:undefined}),'')
  if (source) {
    assert(!source.includes('data-read-chain'))
    if (source.includes('data-clue=')) assert.equal((source.match(/data-clue=/g)||[]).length,l.reading.steps.length)
  }
  const prev=revisitPanel(r,l,true)
  assert.equal(Boolean(prev),!!a?.revisit)
  if(prev){
    assert.doesNotMatch(prev,/NaN|undefined|null|念收手|我知道他|他一定会|看穿了/)
    const u=a.revisit
    assert(prev.includes('data-prior="'+u.number+'"'))
    assert(!revisitPanel(spectator,l,true).includes('data-prior'))
    assert(!revisitPanel(r,l,false).includes('data-prior'))
    if(note.topic==='revisit') {
      assert.equal(l.reason,'plan')
      assert.equal(note.rival,u.expected.spell)
      assert.equal(u.spell,u.advised)
      assert.equal(reconsider(l),note.text)
      assert(prev.includes('class="restore"'))
    }
  }
  const conf=a?.confidence
  const grid=confidenceView(l)
  assert.equal(Boolean(grid), !!conf)
  if(conf) {
    assert.doesNotMatch(grid,/undefined|NaN|Infinity|null|念收手|一定赢/)
    assert.equal((grid.match(/data-confidence=/g)||[]).length,conf.points.length)
    assert.equal((grid.match(/aria-pressed="true"/g)||[]).length,1)
    assert(conf.earlier || switches(conf).length>=1)
    for(const [i,p] of conf.points.entries()){
      const line=pointResult(l,i)
      assert.doesNotMatch(line,/undefined|NaN|Infinity|null|念收手/)
      assert(line.includes(name(p.spell)))
      assert.equal(line.includes('少漏点线索'),p.discretion)
    }
    if(id==='sprint') {
      assert.match(grid,/20\.99%.*喝药.*22\.42%.*古代巨龙/s)
      assert.deepEqual(switches(conf),[4])
    }
    if(id==='even'){
      assert.deepEqual(switches(conf),[1,3,4])
      assert.match(grid,/7 次.*猫头鹰.*2 次.*雷电风暴/s)
      assert.equal(guardedChoice(l).t.spell,5)
    }
  }
  const gamble=a?.misdirection??a?.declined
  if (gamble?.weights) {
    const view=comparison(r,g,l)
    assert.equal(view.includes('dragon-declined'),Boolean(a.declined))
    assert(view.includes('data-trust'))
    assert.doesNotMatch(view,/NaN|undefined|Infinity|null/)
    const m=mixResponses(gamble,gamble.weights[0])
    assert.equal(m.enough,Boolean(a.misdirection))
    assert(Math.abs(m.gain-(gamble.expected-gamble.ordinary))<1e-9)
    assert.equal(mixResponses(gamble,1).gain,gamble.trust_change)
    assert.equal(mixResponses(gamble,1).reply,gamble.replies[0])
    for(let v=0;v<=100;v++) {
      const point=mixResponses(gamble,v/100)
      assert(point.gain>-1 && point.gain<1 && point.reply>=0 && point.reply<=1)
      assert(Math.abs(point.weights.reduce((x,y)=>x+y)-1)<1e-9)
      if(point.enough) assert(point.gain>gamble.margin && gamble.checks.slice(1).every(Boolean))
    }
    if(id==='far') assert(!mixResponses(gamble,1).enough)
    if(id==='near') {
      assert(mixResponses(gamble,1).enough)
      assert(!mixResponses(gamble,0).enough)
    }
  }
  const prevCounts=secondStone(l)
  assert.doesNotMatch(prevCounts,/undefined|NaN|Infinity|null/)
  if (prevCounts) assert(a.repeat && a.repeat.pair>0)
  if(id==='again'){
    assert.match(prevCounts,/24\.25% ÷ 65\.63% ≈ .*36\.94%.*67\.95%/s)
    assert.equal(note.topic,'revisit')
    assert.match(note.text,/喝药.*火球术.*36\.9%.*68%/)
    assert.match(prev,/36\.8%/)
    assert.match(note.text,/照刚才的猜法.*喝药占优.*藏线索.*再念火球术.*光比胜算也选它/)
    assert.match(prev,/魔法药水的胜算更高.*少漏线索.*火球术/)
  }
  if(id==='fork'){
    assert.match(note.text,/猫头鹰.*暴风雪.*喝药.*清空/)
    assert.match(prev,/照旧筛选后招.*27\.96%.*27\.58%/)
    assert.match(prev,/雷电风暴.*0\.995%.*40%.*10\.9%/s)
  }
  if(id==='chorus'){
    assert.equal(note.topic,'series')
    assert.equal(note.test.kind,'quiet_turn')
    assert.match(note.text,/满血.*只听见.*整串.*收手/s)
  }
  if(id==='frost'){
    assert.equal(note.topic,'pressed')
    assert.equal(note.test.seat,1)
    assert.equal(note.test.hp,3)
  }
  if (a?.misdirection) {
    assert.equal(note.topic,'feint')
    assert.equal(index(l.action),1)
    assert.equal(l.probabilities[1],0)
    assert(self.hp>=4 && g.players[(seat+1)%4].hand.includes(1))
    assert(note.text.includes('赌') && note.text.includes(self.hp+' 滴血'))
    const duel=comparison(r,g,l)
    assert.doesNotMatch(duel,/NaN|undefined|null/)
    if (a.misdirection.winning_rolls) assert(duel.includes('他掷几点独赢'))
    return
  }
  assert.notEqual(note.topic,'feint')
  assert(!comparison(r,g,l).includes('feint-note'))
  if (!a) return
  for(const x of a.lines) {
    const row=reactions(g,l,x)
    if(!row) continue
    const full=row.values.at(-1)
    assert(Math.abs(full-x.value)<1e-7)
    assert.equal(row.values.length,2**(g.players.length-1))
    assert(Math.abs(row.seats.reduce((acc,e)=>acc+e.impact,0)-row.gain)<1e-7)
    assert(row.seats.every(e=>e.floor<=e.impact+1e-9))
    const mirror=reactions(g,l,x,true)
    if(mirror) {
      assert(!mirror.leader)
      assert(Math.abs(row.values[0]-mirror.values[0])<1e-9)
      assert(mirror.values.every(v=>v>=-1e-9 && v<=1.000001))
      assert(Math.abs(mirror.seats.reduce((acc,e)=>acc+e.impact,0)-mirror.gain)<1e-7)
      assert(mirror.seats.every((s,j)=>s.prior===row.seats[j].prior &&
          s.changed>=s.prior-1e-6 && s.changed<=1.000001 && s.prior>=row.seats[j].changed-1e-6))
    }
    if(row.leader) {
      assert(row.leader.floor>.0001)
      assert(g.players[row.leader.i].hand.includes(x.spell))
    }
  }
  const winner=index(l.action)
  for(const t of a.tests.filter(t=>t.kind==='score')) {
    const p=g.players[t.seat]
    const change=scoreChange('下家',p,t.score)
    const up=t.score>p.score
    assert(change.includes(up?'多一分':'少一分'))
    assert(!change.includes(!up?'多一分':'少一分'))
    if(change.includes('照样能凑够八分')) assert.equal(t.score+p.secret_count,7)
  }
  if (id==='listen') {
    assert.match(note.text,/念空火球术.*略过这声我信 78\.9%.*算上只信 3\.1%.*暴风雪一中就赢整场/)
    assert(raised.includes('clue'))
    assert.match(ticket,/有火球术.*0\.73%.*96\.4%/s)
  }
  if(id==='even') {
    assert.equal(note.topic,'guarded')
    assert.equal(note.rival,5)
    assert.match(note.text,/80\.2%.*51\.5%.*雷电风暴藏线索/)
  }
  if (a.discretion) {
    conceal++
    const t=a.discretion.normal
    const guard=listenerFor(l,t)
    assert.equal(note.topic,'conceal')
    if (guard) {
      const clue=stoneTell(guard,l,t)
      if (clue) {
        swaps++
        assert.equal(note.text,hideLine(g,l,guard,r.seats[guard.seat].name,t))
        assert(note.text.includes(name(clue.swap.stone)))
        assert(comparison(r,g,l).includes('只换掉'))
        assert(g.players[guard.seat].hand.includes(clue.swap.stone))
        assert(clue.swap.alternatives.length>=3)
        const norm=clue.kind==='normal', sign=norm?1:-1, j=norm?t:winner
        assert(sign*guard.costs[j]>0)
        assert(sign*(guard.visible[j]-guard.average[j])>0)
        for (const x of clue.swap.alternatives) assert(sign*(guard.visible[j]-x[clue.kind])>.01499)
      }
      const old={...guard,swaps:undefined}
      assert.equal(stoneTell(old,l,t),undefined)
      assert.equal(stoneTell(guard,l,winner),undefined)
    }
  }
  const chosen=a.lines.find(m=>m.spell===winner)
  assert(chosen)
  if (['eighth','gift','tie','roll'].includes(id)) {
    assert.equal(note.topic,'race')
    assert(chosen.finishes.length)
    const duel=comparison(r,g,l)
    assert.doesNotMatch(duel,/NaN|undefined|null/)
    assert.match(duel,id==='eighth'?/独赢整场/:/这轮归我，整场归谁/)
    if (id==='tie') {
      const line=chosen.finishes.find(row=>row.spells.join()==='3,5,6')
      assert(line.awards.some(z=>z.die===2 && z.payout.winners.length===2 && z.payout.winners.includes(seat)))
      assert(line.awards.some(z=>z.die===3 && z.payout.winners.length===1 && z.payout.winners[0]===seat))
    }
  }
  const exampleId=example+'/'+g.sequence
  if (exampleId==='35/56') assert.match(note.text,/满血.*3、4、7.*36\.8%.*清空.*5 分/)
  if (exampleId==='51/58') assert.match(note.text,/火球术.*先叫猫头鹰.*多拿一分.*99\.8%/)
  if (exampleId==='58/26') assert.match(note.text,/两边.*一滴血.*一起带走.*4 分/)
  if (exampleId==='93/40') assert.match(note.text,/满血.*最后.*清空/)
  if (exampleId==='107/68') assert.match(note.text,/5、6.*97\.6%.*赢下整场/)
  // A large update to a belief need not be the point of the play.
  if (note.topic==='immediate') {
    const hit=chosen.branches.filter(q=>q.hit)
    assert(hit.length>0 && hit.every(q=>q.payout && q.payout.gains[seat]>=3 && !q.payout.winners.length))
    assert(!chosen.finishes.some(q=>q.spells.length!==1))
    assert(Math.abs(chosen.outcomes.strike+chosen.outcomes.clear-l.probabilities[winner])<1e-8)
  }
  if (id==='sprint') {
    assert.equal(note.topic,'sprint')
    assert.equal(winner,1)
    assert.equal(note.rival,6)
    assert.match(note.text,/两滴血.*1、4、6、6、8.*49\.3%/)
    assert.doesNotMatch(note.text,/雷电风暴|没有机会|一定|没下回合/)
    assert(Math.abs(l.hands[0].probability-.481942)<.000001)
    assert(Math.abs(l.hands[0].counted-1/42)<.000001)
    assert.deepEqual(chosen.finishes.map(x=>x.spells),[[1,4,6,6,8],[1,4,6,6]])
    assert.deepEqual(chosen.finishes.map(x=>x.dice),[[1,2],[3]])
    assert.deepEqual(chosen.finishes[1].targets,[1])
    const limits = [1,2,3,4,5].map(k=>require(path.join(tmp,'finish')).capWinner(l,k).spell)
    assert.deepEqual(limits,[8,4,1,1,1])
  }
  if (id==='dream') {
    assert.equal(winner,3)
    assert.equal(note.topic,'spoken')
    assert.match(note.text,/满血.*上下家.*我赌/)
    assert.equal(note.test.kind,'unheard')
    assert.equal(note.rival,6)
    assert.doesNotMatch(note.text,/实际|看穿|药|回血|一定|下家会|实测/)
    const echo=missEcho(g,l,chosen)
    assert.equal(echo.holders.length,2)
    const influences=reactions(g,l,chosen)
    if (influences) {
      assert.match(note.text,/我赌上家听我念空/)
      const test=reactions(g,l,chosen,true)
      assert(test)
      assert.deepEqual(test.values.map(v=>Math.round(v*1e4)),[3524,3512,3514,3503,3485,3473,3477,3465])
      assert.deepEqual(test.seats.map(s=>Math.round(s.impact*1e4)),[-12,-9,-39])
      const legacy=JSON.parse(JSON.stringify(chosen))
      for(const b of legacy.branches) if(b.echo) delete b.echo.reversed
      assert.equal(reactions(g,l,legacy,true),undefined)
      assert.equal(influences.leader.i,3)
      assert.deepEqual(influences.seats.map(s=>Math.round(s.impact*10000)),[9,8,57])
      assert(influences.values[4]>a.lines.find(x=>x.spell===6).value)
      assert(influences.values[1]<a.lines.find(x=>x.spell===6).value)
    }
    assert(echo.response>.007 && echo.response<.0073)
    assert(Math.abs(echo.recordFirst+echo.withoutResponse-echo.response-echo.counts)<1e-8)
    assert(echo.withoutResponse>.0074 && echo.withoutResponse<.0076)
    assert(a.signals.states[3].spell===3 && a.signals.states[5].spell===6)
    // No names or bluff prose when the projected listener is absent.
    const unseen={...g,players:g.players.map(p=>({...p,hand:null}))}
    assert.doesNotMatch(explain(r,unseen,l).text,/上下家|怀疑自己没有/)
    const muted={...l,analysis:{...a,tests:a.tests.filter(t=>t.kind!=='unheard')}}
    assert.doesNotMatch(explain(r,g,muted).text,/怀疑自己没有|满血做梦|药瓶/)
  }
  for (const b of a.lines) {
    if (winner===b.spell) continue
    pairs++
    const tip=explain(r,g,l,b.spell)
    assert(tip.rival===b.spell || tip.rival===undefined)
    assert.doesNotMatch(tip.text,/NaN|undefined|喝下收手|念收手|undefined|模型|实测|对手实际/)
    if (self.hp===6 && [3,8].includes(winner)) {
      assert.doesNotMatch(tip.text,/先补|先救|给自己补|这瓶药还真得喝|少一滴血，我就念魔法药水/)
    }
    if (tip.topic==='spoken') {
      assert.equal(tip.test.kind,'unheard')
      assert.equal(winner,a.initial)
      assert(chosen.value>b.value)
      assert(tip.test.values[winner]<tip.test.values[b.spell])
      flips++
    }
    if (tip.topic==='voice') {
      const c=witness(l,tip.test)
      assert(c && tip.test.values[b.spell]>tip.test.values[winner]+.0001)
      assert(tip.text.includes(name(c.s)))
      const {pct}=require(path.join(tmp,'reading'))
      assert(tip.text.includes(pct(l.probabilities[c.s],1)))
      if(tip.text.includes('略过') && tip.text.includes('算上'))
        assert(tip.text.includes(pct(tip.test.probabilities[c.s],1)))
    }
    if (tip.topic==='cover') assert(cover(chosen,b).some(x=>x.left<0))
    if (tip.text.includes('怀疑自己没有')) {
      const echo=missEcho(g,l,chosen)
      assert.equal(tip.topic,'spoken')
      assert(echo.response>.001 && echo.withoutResponse>.001 && echo.holders.length)
      for (const row of echo.holders) {
        assert(g.players[row.i].hand.includes(winner))
        assert(row.before>row.after)
      }
      guesses++
    }
    const {threshold,conditional}=require(path.join(tmp,'odds'))
    const check=threshold(chosen,b)
    if(check) {
      const {pivot,hit,miss}=check
      assert(Math.abs(hit.value*pivot+miss.value*(1-pivot)-b.value)<1e-8)
      assert(Math.abs(hit.value*hit.chance+miss.value*miss.chance-chosen.value)<1e-8)
    }
    if (tip.topic==='continue') {
      assert(!chosen.branches.some(x=>!x.hit && x.payout))
    }
    if (tip.topic==='threshold') {
      const data=winner?threshold(chosen,b):threshold(b,chosen)
      const {pct}=require(path.join(tmp,'reading'))
      assert(data && tip.text.includes(pct(data.pivot,1)) && tip.text.includes(pct(data.hit.chance,1)))
    }
    if (tip.topic==='miss_floor') {
      assert.equal(b.spell,0)
      assert(conditional(chosen,false).value>b.value)
    }
    if(tip.topic==='wager') {
      assert.equal(tip.test.kind,'recount')
      assert(tip.test.values[b.spell]>tip.test.values[winner])
    }
    if (!a.signals) continue
    if(tip.topic==='pressed' || tip.topic==='narrow') {
      const u=tip.test.values
      assert(u[winner]>=u[b.spell] && u[winner]-u[b.spell]<.45*(chosen.value-b.value))
    }
    const timing=callGaps(a.signals,winner,b.spell)
    if (timing) {
      assert(Math.abs(timing.none+timing.early+timing.late-(chosen.value-b.value))<1e-8)
      if (tip.topic==='series') {
        assert.equal(tip.test.kind,'quiet_turn')
        assert(timing.both-timing.none>.52*timing.both)
        assert(timing.late>.001 || timing.both-timing.front>.001)
        assert.equal(tip.test.values,timing.states[0].values)
      }
    }
    const gap=signalGaps(a.signals,winner,b.spell)
    const delta=chosen.value-b.value
    assert(Math.abs(gap.full-delta)<1e-9)
    assert(Math.abs(gap.effects.reduce((v,row)=>v+row.delta,gap.base)-delta)<1e-9)
    if (!g.sequence) assert.equal(gap.effects[0].delta,0)
    if (self.hp===1) assert.equal(gap.effects[2].delta,0)
  }
}

const audit={verified:0,certain:0,ambiguous:0,draw:0,owls:0,emptyDeck:0,backfire:0}
function checkHands({end, answers, backfire}) {
  if(backfire) {
    assert.equal(end.result.reason,'backfire')
    const final=backfireResult(backfire)
    assert.deepEqual(final.gains,end.result.gains)
    assert.deepEqual(final.scores,end.players.map(p=>p.score))
    assert.deepEqual(final.hp,end.players.map(p=>p.hp))
    assert.deepEqual(final.winners,end.winners)
  }
  const me=end.viewer
  const number=answers[0].number
  for(const x of answers) {
    racks.checkReview(x,end,{answerSheet,withStones,givenHand,index,name})
    const facts=reconstruct(end,me,x.number)
    assert(facts)
    assert.equal(facts.first.draw,x.draw)
    assert.deepEqual([...facts.possible].sort(),x.possible)
    audit.verified++
    if(x.draw) audit.draw++
    if(x.possible.length===1) audit.certain++
    else audit.ambiguous++
  }
  if(!end.deck_count) audit.emptyDeck++
  if(end.events.some(e=>e.player===me&&e.kind==='take_secret')) audit.owls++
  if(end.result.reason==='backfire') audit.backfire++
  assert(!reconstruct({...end,phase:'playing'},me,number))
  assert(!reconstruct({...end,result:null},me,number))
  assert(!reconstruct({...end,viewer:null},me,number))
  assert(!reconstruct({...end,events:end.events.slice(1)},me,number))
  assert(!reconstruct({...end,players:end.players.map(p=>({...p,hand:null}))},me,number))
  assert(!reconstruct(end,me,number-1))
}

const replies={boards:0,endings:0,dice:0,win:0,shared:0,extra:0,delayed:0}
function checkReplies({me,players,frame,lines,extra}) {
  const table=visibleTable({players},me,frame)
  assert(table)
  const next=table.next
  const blank=players.map((p,i)=>i===next?{...p,hand:null}:p)
  assert.equal(visibleTable({players:blank},me,frame),undefined)
  // We know only the public rack. Our replenishment and others' secret
  // faces may not change the answer.
  const decoy=players.map((p,i)=>({...p,hand:i===next?p.hand:[3,4],secrets:[7,8]}))
  assert.deepEqual(visibleTable({players:decoy},me,frame),table)
  const actual=endings(table)
  assert.deepEqual(actual,lines)
  replies.boards++
  for (const z of actual) {
    replies.endings++
    if(z.winners.includes(next)) replies.win++
    if(z.winners.length>1) replies.shared++
    if(z.path.some(x=>x.die)) replies.dice++
    assert.deepEqual(replay(table,z.path),z)
    assert.deepEqual(replay(table,[...z.path,{spell:8,die:0}]),z)
  }
  const picked=examples(table,actual)
  assert(picked.length>0 && picked.length<=4)
  const min=xs=>Math.min(...xs.map(x=>x.path.length))
  const shown=picked.map(x=>x.state)
  assert.equal(min(shown),min(actual))
  const note=extraHeart(table,picked)
  const before=min(actual.filter(x=>!x.hp[me]))
  if(extra!==null) replies.extra++
  if(extra===null || !Number.isFinite(before) || before===extra) assert.equal(note,'')
  else {
    replies.delayed++
    if(extra===0) assert.match(note,/没法让咱们出局/)
    else {
      assert(extra>before)
      assert(note.includes('最快 '+before+' 声') && note.includes('得念 '+extra+' 声'))
    }
  }
  const canWin=x=>x.winners.length===1 && x.winners[0]===next
  for(const rule of [x=>!x.hp[me],canWin,x=>x.winners.length && !x.winners.includes(next)]) {
    assert.equal(min(actual.filter(rule)),min(shown.filter(rule)))
  }
}
async function main() {
  assert.equal(hearOnce(.5,0,0).after,null)
  assert.equal(hearOnce(.8,0,1).after,0)
  assert.equal(hearOnce(.2,1,0).after,1)
  assert(Math.abs(hearOnce(.4,.25,.5).after-.25)<1e-12)
  assert.match(scoreChange('自己',{score:6,secret_count:2},5),/少一分.*照样能凑够八分/)
  assert.match(scoreChange('自己',{score:5,secret_count:1},6),/多一分.*能到八分/)
  const final=players=>backfireResult({turn:0,players:players.map(([hp,score,secret_count])=>({hp,score,secret_count}))})
  assert.deepEqual(final([[1,7,1],[2,7,0],[1,6,2],[6,7,0]]).winners,[2])
  assert.deepEqual(final([[1,7,0],[2,7,1],[3,6,1],[1,7,0]]).winners,[2])
  assert.deepEqual(final([[1,7,0],[3,7,1],[3,6,1],[1,7,0]]).winners,[1,2])
  assert.deepEqual(final([[1,7,2],[5,6,0]]).winners,[])
  const questions=JSON.parse(fs.readFileSync(path.join(root,'web/src/positions.json')))
  for (const p of questions) {
    const lesson=JSON.parse(fs.readFileSync(path.join(root,'web/src/answers',p.id+'.json')))
    assert.deepEqual(p.lesson,{physical:lesson.physical})
    assert.equal(p.game.sequence,lesson.sequence)
    assert.equal(p.game.turn,lesson.seat)
    assert(p.choices.includes(index(lesson.action)))
    verify({...p,lesson})
  }
  for await(const line of readline.createInterface({input:process.stdin})) {
    if (!line) continue
    const position=JSON.parse(line)
    if(position.kind==='reply') {checkReplies(position);continue}
    if(position.kind==='reveal') {checkHands(position);continue}
    try { verify(position) } catch(e) {
      console.error('Example',position.example,'sequence',position.game.sequence)
      throw e
    }
  }
  assert(guesses>0 && flips>0)
  if(replies.boards) {console.log(replies);assert(replies.dice && replies.win)}
  if(audit.verified) {assert(Object.values(audit).every(x=>x>0));console.log(audit)}
  if(racks.review.moves) {
    console.log({postmortem:racks.review})
    assert.equal(audit.verified,racks.review.moves)
    assert(Object.values(racks.review).every(v=>v>0))
  }
  console.log({racks:racks.stats,combined,combinedBuiltIn})
  console.log({positions:seen,pairs,guesses,flips,conceal,swaps,rehearsals,boards,turns,eliminated,suggested,available,topics:topics.size,ears,followups:Object.fromEntries(followups)})
}
main().catch(e=>{console.error(e);process.exitCode=1})
