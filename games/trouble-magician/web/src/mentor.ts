// The short line on the table and the reply to “what about this spell?”
// use the same evidence. No random flavor line can displace a verified fact.
import type { Game } from "./table";
import type { Perspective as Room } from "./reading";
import { missEcho } from "./signals";
import { reactions } from "./reactions";
import { gamble, hideLine } from "./tells";
import { conditional, fallback, finishLabel } from "./odds";
import { givenHand } from "./rack";
import { scoreAnswer } from "./standings";
import { safeAlternative, sprint, missingSpells } from "./finish";
import { clinch, scoreStory } from "./race";
import { prizeStory } from "./prizes";
import { guardedChoice } from "./confidence";
import { reconsider } from "./revisit";
import { healthEdge, hearingEdge } from "./pressure";
import { pivotalRead, onRecount } from "./readback";
import { Branch, Lesson, Line, Trial, breakdown, callText, cast, cover, factors, full, index,
  later, listenerFor, looming, loudest, name, pct, rank, seat, target, wins, witness } from "./reading";

export type Tip = {
  title: string;
  text: string;
  topic: string;
  rival?: number;
  test?: Trial;
};

const tiny = 1e-8;
const likely = (n:number) => pct(n, n<.1 || n>.9 ? 1 : 0);
const label = (spell:number) => spell ? name(spell) : "收手";
const sole = (b:Branch,me:number) => b.payout?.winners.length && !b.payout.winners.includes(me);
const chanceOf = (a:Line, fn:(b:Branch)=>unknown) => a.branches.reduce((n,b)=>n+(fn(b)?b.chance:0),0);
const who = (r:Room,l:Lesson,i:number) => i===l.seat ? (r.seat===i ? "你":"这边") : seat(r,i);
const path = (a:Line) => a.outcomes.clear+a.outcomes.strike;
const risk = (a:Line) => {
  const next=a.outcomes.next;
  return a.outcomes.backfire + (next ? next.clear+next.hit_us : 0);
};

function waiting(r:Room,g:Game,l:Lesson):Tip {
  const i=l.seat, next=seat(r,g.turn);
  const end=!g.players[i].hand_count;
  if (l.reason==="secret")
    return {title:end ? "差最后一块秘密石" : "来，挑一块秘密石", topic:"secret",
      text:end ? "手里已经空了。再拿一分，咱们就走。" : g.secret_slots.length===1 ?
        "只剩它啦。翻过来，看看猫头鹰送了什么。" :
        g.players[i].score+g.players[i].secret_count===6 ? "拿到这块再撑到轮末，光靠存活分也够八分了。" :
        g.players[i].score+g.players[i].secret_count===4 ? "这块一到手，再拿个击杀就够八分了。选块顺眼的。" :
        g.secret_slots.length===2 ? "两块都背着身，谁也看不出区别。你挑，我来记。" :
        "背面都一样。选块顺眼的，翻过来我再帮你数。"};
  if (end) return {title:"等猫头鹰回来", text:"最后一块也念完啦。拿到秘密石就可以数分了。", topic:"empty"};
  const last=g.last_transition;
  const title=g.phase==="choose_secret" ? `${next}在挑秘密石` : `听听${next}怎么念`;
  if (last?.player===i && last.action.type==="cast" && last.success===false) {
    const s=last.action.spell;
    if (l.draws_after_miss[s]===0)
      return {title,topic:"ruled_out", text:`这声没白念。还没摸新牌，${name(s)}就可以先划掉啦。`};
  }
  const clue=l.clues?.at(-1);
  if (clue && clue.sequence===l.sequence) {
    const {i:s,shift}=loudest(clue);
    if (Math.abs(shift)>=.025) return {title,topic:"heard",
      text:`${seat(r,clue.player)}刚${callText(clue)}。手里有${name(s)}的把握，我从 ${likely(clue.without[s])} 改成 ${likely(clue.with[s])}。`};
  }
  const top=l.probabilities.indexOf(Math.max(...l.probabilities.slice(1)),1);
  return {title,topic:"waiting",text:`我猜${who(r,l,i)}手里有${name(top)}。现在有 ${pct(l.probabilities[top],1)} 的把握。`};
}

// A winning hit is established by the scoring rules after the cast. A
// network estimate near 100% must never trigger this line on its own.
function victory(r:Room,g:Game,l:Lesson,a:Line,score?:Trial):string | null {
  const i=l.seat, me=g.players[i], s=a.spell;
  const win=chanceOf(a,b=>wins(b,i));
  if (win<=tiny) return null;
  const hit=l.probabilities[s];
  if (win+tiny<hit) {
    const dice=a.branches.filter(b=>b.hit && wins(b,i)).map(b=>b.die);
    if (s===1 && dice.length) return `龙得先醒，再掷出 ${dice.join(" 或 ")}。这两关一过，整局就归我们啦。`;
    return null;
  }
  const b=a.branches.find(b=>wins(b,i))!;
  const pay=b.payout!;
  const gain=pay.gains[i];
  if (score?.seat!==undefined && score.score!<g.players[score.seat].score && hit<.20) {
    const other=l.analysis!.lines.find(line=>line.spell===score.spell)!;
    const danger=looming(g,l,other);
    if (danger && danger.i===score.seat && danger.chance>.85 &&
        g.players[danger.i].score+danger.gain===8)
      return `让${seat(r,danger.i)}出手，拿个击杀就够八分啦。赌这 ${likely(hit)}，中了咱们先赢。`;
    return `${who(r,l,score.seat)}少一分，我就${cast(score.spell)}了。现在赌这 ${likely(hit)}，一中就赢。`;
  }
  if (a.branches.filter(b=>b.hit).every(b=>b.payout &&
      b.payout.gains.every((v,k)=>v===pay.gains[k]))) {
    const other=g.players.findIndex((p,k)=>k!==i && p.score+pay.gains[k]>=8);
    if (other>=0) {
      if (pay.gains[other]===gain) return `${seat(r,other)}也能到八分，这轮还拿得一样多。好在咱们血多。`;
      return `一起过八分又怎样？咱们这轮拿 ${gain} 分，${seat(r,other)}只拿 ${pay.gains[other]} 分。`;
    }
  }
  if (me.hand_count===1) return `最后一块。念对了，${me.score} 加 ${gain} 就是 ${me.score+gain} 分，塔顶见！`;
  if (hit<.20) return `只剩 ${likely(hit)} 的机会，可这一声念中，整场就是我们的了。`;
  const victim=target(g,l,s)[0];
  if (victim?.hp===1) return `${seat(r,victim.i)}只剩一滴血。念中拿 ${gain} 分，${me.score+gain===8 ? "刚好八分" : "直接登顶"}。`;
  return `一中就能拿 ${gain} 分，${me.score+gain===8 ? "正好凑到八分" : "一口气过八分"}。机会就在这儿。`;
}

function spellEffect(r:Room,g:Game,l:Lesson,s:number):string {
  const me=g.players[l.seat], targets=target(g,l,s), weak=targets[0];
  if (s===0) {
    const draw=Math.min(g.deck_count,5-me.hand_count);
    return draw ? `到这儿就好。收手还能摸 ${draw} 块。` : "牌堆空了。我想留着这滴血。";
  }
  if (me.hand_count===1) return "最后一块，念中就能清空。别人的秘密石全白拿啦。";
  if (weak?.hp===1) return `${seat(r,weak.i)}只剩一滴血。念对了，这轮就由我们收尾。`;
  switch (s) {
    case 1: return weak.hp<=3 ? `${seat(r,weak.i)}还有 ${weak.hp} 血。龙掷出 ${weak.hp} 以上，这轮就结束了。` :
      "龙一醒，全桌都得挨一爪。念错嘛……挨那一爪的就是自己了。";
    case 2: return me.hp<6 ? "每人借我一滴血。嗯，还能给自己补上一滴。" : "这一声，桌上每个对手都得交出一滴血。";
    case 3: return me.hp<6 ? "先做个好梦，能回多少血就看骰子啦。" : "血是满的，可梦醒了，手里也少了一块。";
    case 4: return g.secret_slots.length ? "让猫头鹰替我们偷看一块秘密石。活到轮末，它还值一分。" :
      "猫头鹰的窝已经空了。好在念对了，手里还能少一块。";
    case 5: return targets.length===1 ? "一对一呀。雷电从两边打过来，也只能拿走一滴血。" : "两边一起劈。一声咒语换两滴血，划算吧？";
    case 6: return `风雪往下吹。念对了，${seat(r,weak.i)}就得少一滴血。`;
    case 7: return g.players.length===2?"一对一，风雪和火球都能打到对手。":`我想让${seat(r,weak.i)}尝尝火球的味道。`;
    default: return me.hp<6 ? "先悄悄补一滴血。喝完还想接着念，就只剩药水了。" : "满血喝药有点浪费呀。好在能少一块石头。";
  }
}

function scoreLine(r:Room,g:Game,l:Lesson,t:Trial):string {
  const i=t.seat!, p=g.players[i];
  const actor=who(r,l,i), total=p.score+p.secret_count;
  if (t.score!>p.score) {
    const way=total===4?"拿个击杀":"活到轮末";
    return `${actor}再多一分，${way}就能上八分。那我就得${cast(t.spell)}了。`;
  }
  const change=`${actor}少一分，我就${cast(t.spell)}了。`;
  if (total===5) return change+`现在${i===l.seat?"咱们":"对方"}拿一次击杀就够八分。`;
  if (total===7) return change+`现在${actor}只要活到轮末，就够八分。`;
  if (total>=8) return change+`${actor}手里还攥着 ${p.secret_count} 块秘密石呢。`;
  return `就差这一分。把${actor}的 ${p.score} 分换成 ${t.score} 分，我会${cast(t.spell)}。`;
}

function changedSpell(l:Lesson,a:Line,t:Trial) {
  const own=a.spell, alt=t.spell;
  const rise=own ? l.probabilities[own]-l.physical[own] : 0;
  const drop=alt ? l.physical[alt]-l.probabilities[alt] : 0;
  if (Math.max(rise,drop)<.045) return 0;
  return rise>=drop ? own : alt;
}

function onRead(r:Room,l:Lesson,a:Line,t:Trial):string {
  const s=changedSpell(l,a,t);
  const up=a.spell===s;
  const sign=up?1:-1;
  const p=l.probabilities[s], before=l.physical[s];
  const clue=l.clues?.filter(c=>l.sequence-c.sequence<=6 && sign*(c.with[s]-c.without[s])>=.07)
    .sort((c,d)=>sign*((d.with[s]-d.without[s])-(c.with[s]-c.without[s])))[0];
  if (clue && Math.abs(p-clue.with[s])<.055) {
    const heard=clue.action.type==="stop"? "一收手" : `一念${name(index(clue.action))}`;
    const change=up?"涨到":"掉到";
    return `${seat(r,clue.player)}${heard}，我对${name(s)}的把握就从 ${likely(clue.without[s])} ${change} ${likely(clue.with[s])}。`;
  }
  if (up) return p>.85 ? `我差点就${cast(t.spell)}了。听完这圈，${name(s)}有 ${likely(p)} 的把握呢。` :
    `光数牌我会${cast(t.spell)}。听完这圈，${name(s)}从 ${likely(before)} 涨到 ${likely(p)}。`;
  return p<.1 ? `还惦记${name(s)}？光数牌有 ${likely(before)}，听完这圈，只剩 ${likely(p)} 啦。` :
    `我也想过${name(s)}。可听完他们念咒，把握从 ${likely(before)} 掉到了 ${likely(p)}。`;
}

// Both numbers concern the hand we hold now. The omission keeps the
// outcome, draws and later play, only removing that decision's likelihood.
function onVoice(r:Room,l:Lesson,t:Trial):string {
  const {clue,s}=witness(l,t)!;
  const actor=seat(r,clue.player), spell=name(s), action=index(clue.action);
  const current=pct(l.probabilities[s],1), before=pct(t.probabilities![s],1);
  const act=callText(clue), heard=action ? `${actor}那声${name(action)}` : `${actor}那次收手`;
  if (s===t.spell) {
    if (action===s && clue.success===false)
      return `${actor}念空了${spell}，我反倒不想跟。略过这声我信 ${before}，算上只信 ${current}。`;
    if (action===s)
      return `${actor}敢念${spell}，我就犯嘀咕。略过这声，我有 ${before} 的把握。算上只剩 ${current}。`;
    return `要是略过${heard}，我就念${spell}。算上这笔，把握从 ${before} 掉到 ${current}。`;
  }
  if (t.spell===0)
    return `要是略过${heard}，我就收手啦。算上这笔，${spell}从 ${before} 涨到 ${current}。`;
  if (s===action)
    return `${actor}${act}，我反倒想跟着喊。略过这声我只信 ${before}，算上有 ${current}。`;
  return `${heard}让我更敢押${spell}，把握有 ${current}。少了这条线索，我会${cast(t.spell)}。`;
}

// A guess about another seat is stronger than a score flip. Require a
// visible holder, a lower response cue, and a positive measured effect
// from that cue on the chosen spell's miss branches.
function onSpeech(r:Room,g:Game,l:Lesson,a:Line,b:Line,t:Trial) {
  const s=a.spell, m=l.seat, n=g.players.length;
  const full=g.players[m].hp===6 && (s===3 || s===8);
  const echo=missEcho(g,l,a);
  const benefit=a.value-t.values[s]!;
  const cost=t.values[b.spell]!-b.value;
  if (benefit>.001 && echo?.holders.length && echo.weight>.12 && echo.response>.001 &&
      echo.withoutResponse>.001 && echo.response>=(a.value-b.value)*.4) {
    const model=reactions(g,l,a);
    const visible=echo.holders.filter(c=>c.before-c.after>.045 && (!model ||
      model.seats.some(p=>p.i===c.i && p.floor>0 && p.impact>.00005)))
      .sort((a,b)=>(model?.seats.find(p=>p.i===b.i)?.impact??0)-
        (model?.seats.find(p=>p.i===a.i)?.impact??0));
    if (visible.length) {
      const both=n>2 && [1,n-1].every(j=>visible.some(c=>c.i===(m+j)%n));
      const whose=both?"上下家都有":seat(r,visible[0].i)+"手里有";
      const word=s===3?"梦":s===8?"药水":name(s);
      const start=full ? (s===3?"满血做梦？":"满血喝药？") : "";
      const lead=model?.leader;
      if (both && lead && visible.some(c=>c.i===lead.i)) {
        const side=lead.i===(m+1)%n?"下家":lead.i===(m+n-1)%n?"上家":seat(r,lead.i);
        return `${start}${whose}${word}。我赌${side}听我念空，会怀疑自己没有。`;
      }
      const end=both?"他们":"对方";
      return `${start}${whose}${word}。我赌这一声哪怕念空，也能让${end}怀疑自己没有。`;
    }
  }
  const lose=t.values[b.spell]!>t.values[s]!+.0001;
  const leader=lose?b.spell:t.spell;
  if (!s) return `收手也好。要是${name(leader)}能悄悄念，不给别人听见，我倒更看好它。`;
  if (!leader) return `我还想让他们听听这声。要是他们都不留心，我就收手啦。`;
  if (cost>Math.max(benefit,.001)) {
    const start=full ? "满血，回不了血。" : "";
    return `${start}要能悄悄念，${name(leader)}占优。可让他们听见，我怕它比这声更吃亏。`;
  }
  if (full) return `满血，当然回不了。这声是念给别人听的。要是他们没听见，${name(leader)}就占上风。`;
  return `我在猜他们听了会怎么想。要是全当耳旁风，${name(leader)}就占上风。`;
}

// Only use a whole-hand reading when that exact combination has enough
// posterior mass and the real planner plays it through to a hand clear.
function onFinish(r:Room,g:Game,l:Lesson,a:Line,b:Line,selected:boolean) {
  const race=sprint(g,l,a,b);
  if (!race || !race.decisive) return;
  const {match,urgent,total,short,route,close}=race;
  const other=b.spell, s=a.spell;
  const chance=pct(total,1);
  const prize=finishLabel(a);
  const low=urgent ? g.players[l.seat].hp===1 ? "最后一滴血。" : "只剩两滴血。" : "";
  const sequence=route.spells.join("、");
  if (selected && other>s && l.probabilities[other]>.9 && b.outcomes.clear+b.outcomes.strike<.01) {
    const second=match?.stones[1];
    const lost=second && second<other && second!==s ?
      `${name(s)}和${name(second)}就都` : `${name(s)}就`;
    return `${name(other)}有 ${pct(l.probabilities[other],1)} 的把握。可先念它，${lost}接不回来啦。`;
  }
  if (match) {
    const hand=match.stones.join("、");
    const me=g.players[l.seat];
    if (me.hp===6 && (s===3 || s===8) && route.clear && route.spells.join("、")===hand &&
        Math.abs(route.chance-match.probability)<tiny && !a.outcomes.settlement?.loss) {
      const ask=s===3?"满血为什么做梦？":"满血还要喝药？";
      return `${ask}我押 ${hand}。有 ${pct(route.chance,1)} 的机会一口气清空，拿 ${route.gain} 分。`;
    }
    if (match.probability>=1-tiny && l.alternatives===1)
      return `手里就是 ${hand}。从头念下去，${total>1-tiny?"这一轮稳了。":`有 ${chance} 能拿下这轮。`}`;
    if (close && Math.abs(match.probability-total)<tiny && match.stones.length<=3 &&
        (givenHand(l,a,match)?.clear??0)>1-1e-12)
      return `${low}我押 ${hand}。要是猜对，正好一口气清空。把握有 ${chance}。`;
    return `${low}我押 ${hand}。从${name(s)}起手，有 ${chance} 的机会拿下${prize}。`;
  }
  if (!route.clear && route.targets.length===1 && route.chance>total*.70) {
    const victim=seat(r,route.targets[0]);
    if (route.awards?.length && route.awards.every(z=>z.payout.winners.length===1 && z.payout.winners[0]===l.seat))
      return `${low}我想连念 ${sequence}。有 ${pct(route.chance,1)} 的机会击倒${victim}，赢下整场。`;
    return `${low}我盯着${victim}呢。连念 ${sequence}，有 ${pct(route.chance,1)} 的机会击倒对方。`;
  }
  if (other && short)
    return `只念一声，${name(other)}更好。可这一串能把拿下${prize}的机会提到 ${chance}。`;
  return `${low}我想趁这回合收掉。试试 ${sequence} 这条路，走完的机会有 ${pct(route.chance,1)}。`;
}

// Make the object of a close-out explicit, even if retelling a recent
// clue or changing one counterfactual also switches the recommendation.
// Every possible hit has to end the round for the same reason.
function immediate(r:Room,g:Game,l:Lesson,a:Line,b:Line) {
  const m=l.seat, me=g.players[m], s=a.spell;
  const hit=l.probabilities[s], lead=path(a)-path(b);
  if (l.reason!=="plan" || !s || hit<.3 || a.value<b.value+.004 || lead<.12) return;
  const hits=a.branches.filter(x=>x.hit);
  const gain=hits[0]?.payout?.gains[m]??0;
  if (gain<3 || hits.some(x=>!x.payout || x.payout.gains[m]!==gain || x.payout.winners.length)) return;
  const rate=pct(hit,1);
  if (me.hand_count===1) {
    if (me.hp===6 && (s===3 || s===8)) {
      const ask=s===3?"满血做梦？":"满血喝药？";
      return `${ask}我想念掉最后这一块。押中就清空，拿 ${gain} 分。我有 ${rate} 的把握。`;
    }
    if (hit-l.physical[s]>.12)
      return `最后一块啦。我对${name(s)}的把握从光数牌的 ${pct(l.physical[s],1)} 涨到 ${rate}。念中就清空。`;
    return;
  }
  if (hit<.6) return;
  const weak=target(g,l,s).filter(p=>p.hp===1 && hits.every(q=>!q.payout!.hp[p.i]));
  if (!weak.length) return;
  const foe=seat(r,weak[0].i);
  if (weak.length===2 && s===5)
    return `两边都只剩一滴血。雷电一中，能一起带走，拿 ${gain} 分。我有 ${rate} 的把握。`;
  if (me.hp===1 && a.outcomes.backfire+.10<b.outcomes.backfire)
    return `咱们和${foe}都剩一滴血。猜中拿 ${gain} 分，猜错就出局。我押这声，${rate}。`;
  if (l.probabilities[b.spell]>hit && path(b)<.05)
    return `${name(b.spell)}更好猜。可${foe}只剩一滴血，这声有 ${rate} 的机会直接拿 ${gain} 分。`;
  if (hit-l.physical[s]>.12)
    return `${foe}只剩一滴血。光数牌，我有 ${pct(l.physical[s],1)} 的把握。听完这圈，敢押 ${rate} 拿下这轮。`;
  if (hit>.90 && lead>.3 && a.value-b.value>.05)
    return `${foe}只剩一滴血，有 ${rate} 的机会现在就拿下这轮，进账 ${gain} 分。`;
}

function onHealth(r:Room,g:Game,l:Lesson,t:Trial,a:Line):string {
  const i=t.seat!, before=g.players[i].hp, change=t.hp!>before?"多":"少";
  const subject=who(r,l,i);
  if (i===l.seat && before===1 && !a.spell)
    return `要是还有两滴血，我会陪你${cast(t.spell)}。最后这一滴，留着吧。`;
  if (i!==l.seat && before===1 && target(g,l,a.spell).some(v=>v.i===i))
    return `${subject}要是还有两滴血，我会${cast(t.spell)}。可惜，只剩一滴啦。`;
  if (i===l.seat && before===6) {
    const offer=`少一滴血，我就${cast(t.spell)}了。`;
    if (!a.spell) return offer+"可现在满血，咱们收手。";
    if (a.spell===4 && g.secret_slots.length) return offer+"现在满血，我想先拿块秘密石。";
    if ([1,2,5,6,7].includes(a.spell)) {
      const victims=target(g,l,a.spell);
      const aim=victims.length===1 ? seat(r,victims[0].i) : a.spell===5 ? "两边" : "全桌对手";
      return offer+`现在满血，先打${aim}。`;
    }
    return offer+`满血嘛，还是${name(a.spell)}合算。`;
  }
  if (i===l.seat && a.spell===8)
    return `${change}一滴血，我就${cast(t.spell)}。现在这瓶药还真得喝。`;
  if (i===l.seat && !a.spell) return `再${change}一滴血，我就敢${cast(t.spell)}。现在呀，我想把这回合让出去。`;
  return `${subject}还剩 ${before} 滴血。哪怕只${change}一滴，我都会改成${label(t.spell)}。`;
}

// This is a comparison about one concrete pair. In particular the risk
// of passing play on includes both a clear and a knockout by the next seat.
function contrast(r:Room,g:Game,l:Lesson,a:Line,b:Line):[string,string] {
  const s=a.spell, t=b.spell, p=l.probabilities, me=g.players[l.seat];
  const hit=p[s], rival=p[t], n=g.players.length;
  const next=seat(r,(l.seat+1)%n);
  const danger=looming(g,l,b);
  const follow=later(a), swing=a.value-b.value, raw=a.one_cast-b.one_cast;
  const risky=risk(b)-risk(a);
  const miss=b.outcomes.backfire-a.outcomes.backfire;
  const rivalDie=chanceOf(b,k=>sole(k,l.seat));
  const ownDie=chanceOf(a,k=>sole(k,l.seat));
  if (rivalDie>ownDie+.12) {
    const loss=b.branches.find(k=>sole(k,l.seat))!;
    const winner=seat(r,loss.payout!.winners[0]);
    if (loss.hit && b.branches.filter(k=>k.hit).every(k=>k.payout?.winners.length===1 && k.payout.winners[0]===loss.payout!.winners[0]))
      return ["avoid_loss",`${name(t)}就算中了，${winner}也能赢整场。这个忙可不能帮。`];
    if (!loss.hit && b.branches.filter(k=>k.hit===false).every(k=>k.payout?.winners.length===1 && k.payout.winners[0]===loss.payout!.winners[0]))
      return ["avoid_loss",`${name(t)}要是念空，${winner}就赢了。别把塔顶让出去。`];
  }
  if (danger && danger.chance>.40 && danger.chance>(looming(g,l,a)?.chance??1)+.10)
    return ["reply",`要是${cast(t)}，${next}这回合就有 ${likely(danger.chance)} 的机会击倒人或清空手牌，赢下整场。`];
  if (me.hp===1 && s===0 && t && b.outcomes.backfire>.05)
    return ["survive",`${name(t)}接下去，有 ${likely(b.outcomes.backfire)} 的机会反噬出局。最后一滴血，我舍不得。`];
  const goal=a.outcomes.settlement,alt=b.outcomes.settlement;
  if (goal && alt && swing>0) {
    if (goal.win>.20 && goal.win>alt.win+.14)
      return ["match",`${alt.win<tiny?`要是${cast(t)}，就得再等了。`:`${name(t)}有 ${likely(alt.win)} 的机会当场赢。`}从这声起手，直接赢下整场的机会有 ${likely(goal.win)}。`];
    if (alt.loss>.20 && goal.loss+.14<alt.loss)
      return ["avoid_loss",`要是${cast(t)}，有 ${likely(alt.loss)} 的机会把整场送出去。我这边${goal.loss>tiny?`只有 ${likely(goal.loss)}`:"能躲开这一劫"}。`];
  }
  const omitted=missingSpells(l,a,b)[0];
  if (l.reason==="plan" && s && omitted?.reversal && omitted.impact>.007) {
    const nextName=name(omitted.k);
    if (omitted.k===t && s<t && follow.spell===t && follow.share>.85)
      return ["chain",`${nextName}留到第二声。先念它，${name(s)}就接不回来啦。`];
    const want=omitted.k===s?`我想再念一声${name(s)}`:`我还想在后面接${nextName}`;
    return ["chain",`${want}。要是后面不能念它，就轮到${t?name(t):"收手"}占上风了。`];
  }
  if (follow.spell && raw < -.0005 && swing>0 && follow.share>.5) {
    if (follow.spell===t && s<t && follow.share>1-tiny)
      return ["chain",`${name(t)}留到第二声。要是先念它，就接不回${name(s)}了。`];
    if (follow.share>1-tiny && !t) return ["chain",`收手也不错。可这声要是中了，后面那声${name(follow.spell)}就值了。`];
    if (follow.share>1-tiny) return ["chain",`只比第一声，${name(t)}占优。可这声一中，还能接${name(follow.spell)}。`];
    return ["chain",`只论眼前，${name(t)}更好。可我还惦记着后面那声${name(follow.spell)}呢。`];
  }
  if (miss>.10 && me.hp===1)
    return ["survive",`只剩一滴血。换成${name(t)}，这回合反噬出局的机会就从 ${likely(a.outcomes.backfire)} 升到 ${likely(b.outcomes.backfire)}。`];
  if (a.outcomes.clear>b.outcomes.clear+.12 && path(a)>path(b)+.15 && a.outcomes.clear>a.outcomes.strike)
    return ["clear", b.outcomes.clear<.001 ? `等等，先别${cast(t)}。从这里起手，我有 ${likely(a.outcomes.clear)} 的机会把手牌清空。` :
      `从这里起手，清空的机会有 ${likely(a.outcomes.clear)}。换成${name(t)}只剩 ${likely(b.outcomes.clear)}。`];
  if (path(a)>path(b)+.13 && a.outcomes.strike>a.outcomes.clear)
    return ["take_round",path(b)<.001 ? `要是现在${cast(t)}就太可惜了。这一串有 ${likely(path(a))} 的机会拿下本轮。` :
      `这一串有 ${likely(path(a))} 的机会拿下本轮。换成${name(t)}只有 ${likely(path(b))}。`];
  if (risky>.07 && a.outcomes.next && b.outcomes.next)
    return ["reply",`算到${next}出完招，咱们出局的危险能从 ${likely(risk(b))} 降到 ${likely(risk(a))}。`];
  const compared=fallback(a,b,me.hp);
  if (s===0) {
    const payoff=b.value-b.one_cast;
    if (t===1 && me.hp<=3 && rival<.96) return ["dragon_risk",`没念准的话，龙这一爪就可能拿走剩下的 ${me.hp} 滴血。`];
    if (t===8 && me.hp===6 && rival<.99) return ["full",`血是满的。拿一滴血去赌这瓶药，哪怕猜中也补不了。`];
    if (compared) return compared;
    if (t && rival<.70 && payoff<.003) {
      const draw=Math.min(5-me.hand_count,g.deck_count);
      return ["hold",`${name(t)}有 ${likely(1-rival)} 的机会念空。${draw ? `先摸 ${draw} 块再说。` : "留着这滴血吧。"}`];
    }
    if (rival>1-tiny && swing>0)
      return ["hold",`${name(t)}是能念中。可算到最后，收手还有 ${likely(a.value)} 胜算，念完只剩 ${likely(b.value)}。`];
    const extra = g.deck_count ? Math.min(5-me.hand_count,g.deck_count) : 0;
    return ["hold",extra ? `现在收手能摸 ${extra} 块。${name(t)}嘛，我不想再拿血去换了。` :
      `堆里一块也没了。${name(t)}一旦落空，白白少一滴血。`];
  }
  const weak=target(g,l,s)[0];
  if (weak?.hp===1 && (!t || !target(g,l,t).some(x=>x.i===weak.i)))
    return ["finish",`${t && rival>hit+.05 ? name(t)+"更好猜，我知道。" : ""}${seat(r,weak.i)}就一滴血，咱们能收掉这轮。`];
  if (hit>1-tiny && rival<.995 && l.physical[s]>1-1e-12) {
    if (follow.spell && follow.share>.9) return ["certain",`这一块跑不掉了。念完别急着收手，我还想接${name(follow.spell)}。`];
    return ["certain",t ? `${name(t)}还得猜，这一块已经能确定了。` : "手里一定还有这块。先把它念掉，再说收手的事。"];
  }
  if (t && hit+.05<rival && Math.min(hit,1-rival)>.005) {
    // Compare conditional values only when the condition has actual mass.
    const payoff=(line:Line,hit:boolean) => conditional(line,hit)!.value;
    const fail=payoff(a,false), miss=payoff(b,false);
    const good=payoff(a,true), land=payoff(b,true);
    if (fail>miss+.025 && (1-rival)*(fail-miss) > hit*(good-land))
      return ["miss_cost",`${name(t)}好猜，可猜错只剩 ${likely(miss)} 胜算。这一声落空还剩 ${likely(fail)}。`];
    if (good>land+.035)
      return ["payoff",`念中${name(t)}有 ${likely(land)} 胜算。换这声难猜点，中了却有 ${likely(good)}。`];
  }
  if (hit>rival+.10 && t>0 && swing>=.002)
    return ["likely",`${name(t)}只有 ${likely(rival)} 的把握。这一声，我有 ${likely(hit)}。`];
  const {key}=breakdown(a,b)[0];
  if (s===4 && g.secret_slots.length && me.score+me.secret_count===4)
    return ["secret_point","把这块秘密石攥好。再拿一次击杀，就够八分啦。"];
  if (s===4 && g.secret_slots.length && me.score+me.secret_count===6)
    return ["secret_point","这一块到手，哪怕只拿存活分，也正好凑到八分。"];
  if ((key==="points" || key==="hints") && s===4 && g.secret_slots.length)
    return ["secret_point","我想先看一块秘密石。能排掉些可能，活下来还多一分。"];
  if (key==="health" && me.hp<6 && [2,3,8].includes(s))
    return ["heal",me.hp===1 ? "一滴血都快见底了。先把自己救回来。" :
      `咱们还差 ${6-me.hp} 滴血才满。我更想趁现在补一口。`];
  if (follow.spell && follow.share>.67 && a.value-a.one_cast>.003 && swing>raw+.001) {
    return ["chain",s===follow.spell ? `我想连念两声${name(s)}。第一声成了，再看第二声。` :
      `我想把${name(follow.spell)}留在后面。先试这声，中了再接。`];
  }
  if (t && t!==s && hit+0.08<rival && s===1 && weak?.hp<=3)
    return ["dragon",`${name(t)}更稳。可只要龙掷出 ${weak.hp} 以上，整轮就能收掉。`];
  if (b.outcomes.next && a.outcomes.next && b.outcomes.next.clear>a.outcomes.next.clear+.025)
    return ["reply",`我在防${next}清空手牌。换成${name(t)}，这个危险会从 ${likely(a.outcomes.next.clear)} 涨到 ${likely(b.outcomes.next.clear)}。`];
  if (compared) return compared;
  if (s && t===0 && hit>.50 && a.outcomes.backfire<.01 && me.hp>(s===1?3:1))
    return ["continue",`现在收手呀？我有 ${likely(hit)} 的把握，错一声也还撑得住。`];
  if (t && s && hit>rival+.015)
    return ["likely",`${name(t)}有 ${likely(rival)} 的把握，这一声是 ${likely(hit)}。我选更稳的。`];
  const decisive=cover(a,b).find(x=>x.delta>.001 && x.left<-.0001 && swing>0);
  if (decisive) return ["cover",`我把${factors[decisive.key]}遮起来重算了一遍。你猜怎么着？${name(t)}反超啦。`];
  return [key,spellEffect(r,g,l,s)];
}

export function explain(r:Room,g:Game,l:Lesson,against?:number):Tip {
  if (!l.action) return waiting(r,g,l);
  const s=index(l.action), m=l.seat, me=g.players[m];
  const title=s ? `${l.estimates.some(e=>e.action.type==="stop") || g.minimum>1 ? "接着念" : "我会念"} ${full(s)}` : "嘘，先收手";
  const tip=(topic:string,text:string,rival?:number,test?:Trial):Tip=>({title,topic,text,rival,test});
  const book=l.analysis;
  if (l.reason==="feint") {
    return {title:"小声点。我想念古代巨龙",topic:"feint",rival:book?.misdirection?.normal,
      text:gamble(g,l)};
  }
  const a=book?.lines.find(x=>x.spell===s);
  if (!book || !a) return tip("effect",spellEffect(r,g,l,s));
  if (book.discretion) {
    const t=against??book.initial, choice=book.lines.find(line=>line.spell===t);
    if (choice && (t===book.initial || choice.value>a.value+tiny)) {
      const guard=listenerFor(l,t);
      const i=guard?.seat??book.discretion.advantage.indexOf(Math.max(...book.discretion.advantage));
      const listener=seat(r,i);
      const detail=guard && hideLine(g,l,guard,listener,t);
      if (detail) return tip("conceal",detail,t);
      if (guard && guard.without===t)
        return tip("conceal",`若不用防${listener}听出线索，我会${cast(t)}。这回嘛，让人家再猜一会儿。`,t);
      if (!guard) return tip("conceal",`${name(t)}的胜算更高。可我还得留神，不能让他们猜出手里有什么呀。`,t);
      return tip("conceal",s===0 ? `再${cast(t)}，${listener}就更好猜了。我想让这家伙再猜一会儿。` :
        t===0 ? `收手也会说漏嘴呀。我可不想给${listener}递线索。` :
        `${name(t)}我也喜欢。可惜那一声，太容易给${listener}递线索了。`,t);
    }
  }
  const update=reconsider(l,against);
  if (update) return tip("revisit",update,book.revisit!.expected.spell);
  const choices=rank(l).filter(x=>x.spell!==s);
  const other=choices.find(x=>x.spell===against) ?? safeAlternative(l,a,choices);
  if (s===0 && !other) return tip("only","能接的咒语全划掉了。再念，就只剩反噬啦。");
  // A highlighted change is a real policy reversal with a positive margin.
  const flips=book.tests.filter(t=>t.spell!==s && !t.discretion && !book.discretion &&
    t.kind!=="uncalibrated" && t.kind!=="unheard" && t.kind!=="miss_mark" && t.kind!=="recount" && t.kind!=="keep_hit" &&
    (against===undefined || t.spell===against) && t.values[t.spell]!>t.values[s]!+.0001);
  const gain=(t:Trial)=>t.values[t.spell]!-t.values[s]!+a.value-book.lines.find(x=>x.spell===t.spell)!.value;
  flips.sort((a,b)=>gain(b)-gain(a));
  const score=flips.find(t=>t.kind==="score");
  const clue=flips.find(t=>t.kind==="ignore" && gain(t)>.004 && witness(l,t));
  const win=victory(r,g,l,a,score);
  if (other && !win && s) {
    const fork=score && choices.find(x=>x.spell===score.spell);
    const options=fork && fork!==other && against===undefined?[other,fork]:[other];
    for (const x of options) {
      const story=scoreStory(r,g,l,a,x);
      if (story) return tip("race",story,x.spell,x===fork?score:undefined);
    }
  }
  if (other && !win && s && me.hand_count>1) {
    // An immediate knockout can be far more tempting than the numerical
    // runner-up. Compare a bonus route against the same strike without
    // the owl, but only when removing that bonus explains the margin.
    if (a.spell===4 && against===undefined && !score) {
      for (const route of a.finishes??[]) {
        if (route.clear || route.spells.length!==2 || route.chance<=.85) continue;
        const rival=choices.find(q=>q.spell===route.spells[1]);
        if (!rival || rival===other || l.probabilities[rival.spell]<.95) continue;
        const bonus=prizeStory(r,g,l,a,rival);
        if (bonus) return tip("prize",bonus,rival.spell);
      }
    }
    const prize=prizeStory(r,g,l,a,other);
    if (prize) return tip("prize",prize,other.spell);
    const finish=onFinish(r,g,l,a,other,against!==undefined);
    if (finish) return tip("sprint",finish,other.spell,sprint(g,l,a,other)?.urgent);
    const crown=clinch(g,l,a,other);
    if (crown) return tip("race",crown,other.spell);
  }
  if (other && !score && !win) {
    const strike=immediate(r,g,l,a,other);
    if (strike) return tip("immediate",strike,other.spell);
  }
  if (clue && !score && gain(clue)>.015) {
    const direct=chanceOf(a,b=>b.hit && b.payout && b.payout.gains[m]>=3);
    const allWin=s && win && gain(clue)>.08 && a.branches.filter(b=>b.hit).every(b=>wins(b,m));
    if (allWin || (!win && s && direct>.75 && Math.abs(direct-l.probabilities[s])<tiny)) {
      const {clue:c,s:stone}=witness(l,clue)!;
      const actor=seat(r,c.player), held=stone===s;
      const end=allWin?"整场":"这轮";
      const before=pct(clue.probabilities![stone],1), now=pct(l.probabilities[stone],1);
      const change=c.action.type==="cast" && index(c.action)===stone ?
        `${actor}${callText(c)}。略过这声我信 ${before}，算上${held?"敢押":"只信"} ${now}。` :
        `${actor}那次${callText(c)}算进来，${name(stone)}我${held?"敢押":"只信"} ${now}。`;
      const bet=held?"这声":name(s);
      return tip("voice",`${change}${bet}一中就赢${end}。`,clue.spell,clue);
    }
    if (!win) return tip("voice",onVoice(r,l,clue),clue.spell,clue);
  }
  if (win && (against===undefined || !other || chanceOf(a,b=>wins(b,m))>chanceOf(other,b=>wins(b,m))+tiny))
    return tip("win",win,score?.spell??other?.spell,score);
  if (me.hand_count===1 && s && other?.spell && l.probabilities[s]>l.probabilities[other.spell]+.03)
    return tip("last",`只剩最后一块啦。${name(s)}有 ${likely(l.probabilities[s])} 的把握，猜中就清空。`,other.spell);
  if (other && !s && me.hp===1 && other.outcomes.backfire>.10) {
    const [topic,text]=contrast(r,g,l,a,other);
    return tip(topic,text,other.spell);
  }
  // A full-health dream cannot heal. A switch to a different healing
  // spell at 5 HP says very little about why we'd pick it at 6.
  const capped=me.hp===6 && (s===3 || s===8);
  const muted=book.tests.find(t=>t.kind==="unheard");
  const pair=against===undefined ? muted?.spell : against;
  const rival=book.lines.find(x=>x.spell===pair);
  const heard=muted && rival && s===book.initial && rival.spell!==s &&
    muted.values[rival.spell]!>muted.values[s]!+.0001 && a.value>rival.value+tiny &&
    a.value-rival.value+muted.values[rival.spell]!-muted.values[s]!>.003;
  if (heard && capped)
    return tip("spoken",onSpeech(r,g,l,a,rival,muted),rival.spell,muted);
  if (score && (gain(score)>.012 || gain(score)>=gain(flips[0])*.8))
    return tip("score",scoreLine(r,g,l,score),score.spell,score);
  if (clue && gain(clue)>.40*gain(flips[0]))
    return tip("voice",onVoice(r,l,clue),clue.spell,clue);
  if (heard && (!flips.length || a.value-rival.value+muted.values[rival.spell]!-muted.values[s]!>.55*gain(flips[0])))
    return tip("spoken",onSpeech(r,g,l,a,rival,muted),rival.spell,muted);
  if (other) {
    const read=pivotalRead(l,a,other);
    if (read && (!flips.length || gain(read)>=.8*gain(flips[0])))
      return tip("wager",onRecount(l,read),read.spell,read);
  }
  const first=flips.find(t=>{
    if (t.kind==="count_only") return changedSpell(l,a,t)>0 && gain(t)>.003;
    if (t.kind!=="health" || gain(t)<.006) return false;
    if (t.seat!==m) return g.players[t.seat!].hp===1 || gain(t)>.02;
    if (me.hp===6) return !capped && [2,3,8].includes(t.spell);
    return !s || me.hp<=2 || [2,3,8].includes(s) || gain(t)>.025;
  });
  if (first?.kind==="health") return tip("health_change",onHealth(r,g,l,first,a),first.spell,first);
  if (first?.kind==="count_only") return tip("read",onRead(r,l,a,first),first.spell,first);
  const start=flips.find(t=>t.kind==="fresh_scores" && gain(t)>.008);
  if (start) return tip("score_reset",scoreAnswer(r,g,l,start),start.spell,start);
  if (other) {
    const [topic,text]=contrast(r,g,l,a,other);
    const guarded=guardedChoice(l,against);
    if (guarded && ["secret_point","likely","full","hints","cover","both","payoff","settlement","health","stones","threats"].includes(topic))
      return tip("guarded",guarded.text,guarded.t.spell,guarded.t);
    const situational=healthEdge(r,g,l,a,other)??hearingEdge(g,l,a,other);
    if (situational && !["avoid_loss","match","clear","take_round","survive","reply","race"].includes(topic))
      return tip(situational.topic,situational.text,other.spell,situational.test);
    return tip(topic,text,other.spell);
  }
  return tip("only",spellEffect(r,g,l,s));
}
