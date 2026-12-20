import type { Game } from "./table";
import type { Perspective as Room } from "./reading";
import { Branch, Lesson, Line, Trial, breakdown, cast, cover, factors, full, index,
  later, listenerFor, looming, name, pct, points, rank, seat, wins, witness } from "./reading";
import { explain, Tip } from "./mentor";
import { askAgain, followups, questions } from "./followup";
import { conditionTable } from "./odds";
import { swapView } from "./tells";
import { stakes, declined } from "./dragon";
import { signalView, switchSignal } from "./signals";
import { toggleReaction } from "./reactions";
import { crossAward } from "./prizes";
import { silentTurn } from "./pressure";
import { finishView, sprint } from "./finish";
import { bothChanges, readbackView, switchRecount } from "./readback";
import { resets } from "./standings";

// This entire interaction runs against the page that was opened. An AI
// may move on the real table while the reader is trying alternatives.
type Snapshot = { r:Room; g:Game; l:Lesson; picked:Line; options:Line[]; tip:Tip };
type Experiment = {
  label: string;
  choice: number;
  probe?: Trial;
  value: (x:Line)=>number;
  concealed?: boolean;
};

const difference = (v:number) => {
  const abs=Math.abs(v);
  return abs<.00005 ? "不到 0.01" : String(+(abs*100).toFixed(abs<.001 ? 2 : 1));
};
const shown = (v:number) => pct(v, v<.01 || v>.99 ? 2 : 1);
// Don't display a tie next to a line declaring one spell ahead.
function comparePercent(v:number, values:number[]) {
  let digits=v<.01 || v>.99 ? 2 : 1;
  while (digits<4 && values.some(x=>Math.abs(v-x)>1e-9 && pct(v,digits)===pct(x,digits))) digits++;
  return pct(v,digits);
}
const button = (prop:string, id:number, text:string, on:boolean) =>
  `<button type="button" data-${prop}="${id}" aria-pressed="${on}">${text}</button>`;

function trialLabel(s:Snapshot,t:Trial) {
  if (t.kind==="ignore") {
    const c=s.l.clues.find(c=>c.sequence===t.sequence)!;
    return `略过第 ${c.sequence} 手`;
  }
  if (t.kind==="count_only") return "只数牌";
  if (t.kind==="uncalibrated") return "省下最后一笔";
  if (t.kind==="fresh_scores") return "全桌零分";
  if (t.kind==="unheard") return "别人没听见";
  if (t.kind==="quiet_turn") return "整串没听见";
  if (t.kind==="miss_mark") return "擦掉念空标记";
  const subject=seat(s.r,t.seat!);
  if (t.kind==="score") return `${subject}${t.score!>s.g.players[t.seat!].score?"多":"少"} 1 分`;
  return `${subject}${t.hp!>s.g.players[t.seat!].hp?"多":"少"} 1 血`;
}

function experiments(s:Snapshot,rival:Line) {
  const {l,picked}=s;
  const tip=s.tip.rival===rival.spell ? s.tip : explain(s.r,s.g,l,rival.spell);
  const lines=l.analysis!.lines;
  const short = lines.reduce((a,b)=>a.one_cast>b.one_cast ? a:b);
  const tests:Experiment[] = [];
  if (lines.some(x=>x.value-x.one_cast>.0001)) tests.push({
    label:"只念一声", choice:short.spell, value:x=>x.one_cast,
  });
  const silent=silentTurn(l);
  const probes=l.analysis!.tests.slice();
  if (silent && tip.topic==="series") probes.unshift(silent);
  for (const probe of probes) {
    if (probe.kind==="recount" || probe.kind==="keep_hit") continue;
    if (probe.values[picked.spell]===null || probe.values[rival.spell]===null) continue;
    tests.push({label:trialLabel(s,probe),choice:probe.spell,probe,
      value:x=>probe.values[x.spell]!,concealed:probe.discretion});
  }
  const order=(t:Experiment) => {
    const shift=(t.value(rival)-t.value(picked))-(rival.value-picked.value);
    const highlighted=tip.topic==="series" && t.probe?.kind==="quiet_turn" || tip.test && tip.test===t.probe || (tip.topic==="chain" && !t.probe &&
      t.value(picked)<t.value(rival));
    const cue=t.probe?.kind==="ignore" ? witness(s.l,t.probe) : null;
    return (highlighted ? 40:0) + (cue ? 5:0) + (t.choice===rival.spell ? 10 : t.choice!==picked.spell ? 4:0)
      + (t.probe?.kind==="fresh_scores" || t.probe?.kind==="count_only" || !t.probe ? 2:0)
      + Math.abs(shift);
  };
  return tests.sort((a,b)=>order(b)-order(a));
}

function noteFor(s:Snapshot,line:Line) {
  const {g,l}=s;
  if (!line.spell) {
    const draw=Math.min(g.deck_count,5-g.players[l.seat].hand_count);
    return draw ? `摸 ${draw} 块 · 换下家` : "交给下家";
  }
  const p=l.probabilities[line.spell], next=later(line);
  const hit=line.branches.filter(b=>b.hit);
  let after = "";
  if (hit.length && hit.every(b=>wins(b,l.seat))) after="中就赢";
  else if (hit.length && hit.every(b=>b.payout)) after="中就结算";
  else if (next.spell && next.share>.5) after=`${next.share>.99999?"可":"多半"}接${name(next.spell)}`;
  else if (hit.length && hit.every(b=>b.follow?.spell===0)) after="中就收手";
  return `命中 ${shown(p)}${after?" · "+after:""}`;
}

function totals(s:Snapshot,b:Line) {
  const a=s.picked;
  return `<div class="duel-cards">${[a,b].map((x,i)=>`<div class="duel-card">
    <span>${i ? "如果选" : "★ 弦钥选"} <b>${name(x.spell)}</b></span>
    <strong>${comparePercent(x.value,[a.value,b.value])}<small>整场胜算</small></strong>
    <div class="chances"><i style="width:${100*x.value}%"></i></div>
    <small>${noteFor(s,x)}</small></div>`).join("")}</div>`;
}

// Scores on the board and stones already taken are distinct. In
// particular a total of seven can come from above or below.
export function scoreChange(actor:string,p:{score:number;secret_count:number},score:number) {
  const total=score+p.secret_count;
  if (score===p.score+1) {
    if (total===5) return `${actor}多一分，拿个击杀就能到八分`;
    if (total===7) return `${actor}多一分，活到轮末就能到八分`;
  }
  if (score===p.score-1) {
    if (total===4) return `${actor}少一分，照现在的秘密石算，击杀也只到七分`;
    if (total===6) return `${actor}少一分，光靠存活就凑不够八分了`;
    if (total===7) return `${actor}少一分，活到轮末照样能凑够八分`;
    if (total>7) return `${actor}少一分，靠存活和秘密石也能到 ${total+1} 分`;
  }
  return `${actor}的 ${p.score} 分改成 ${score} 分`;
}

function intro(s:Snapshot,t:Experiment) {
  const q=t.probe;
  if (!q) return "这声念中就得收手";
  if (q.kind==="count_only") return "只按牌面、自己念过的咒和补牌来猜";
  if (q.kind==="uncalibrated") return "每一声都照听，省下出招前的整手校正";
  if (q.kind==="fresh_scores") return "累计分都归零，秘密石照留";
  if (q.kind==="unheard") return "就当别人没记下这一声，牌和血照算";
  if (q.kind==="quiet_turn") return "从这一声起，假如这回合接着念的咒别人都没记下，牌和血照算";
  if (q.kind==="miss_mark") return "这声要是念空，交棒时不打叉，排牌和扣血照算";
  if (q.kind==="ignore") {
    const c=s.l.clues.find(c=>c.sequence===q.sequence)!;
    const word=c.action.type==="cast" ? name(c.action.spell) : "收手";
    return `去掉${seat(s.r,c.player)}那次「${word}」给的读牌线索`;
  }
  const p=s.g.players[q.seat!], actor=seat(s.r,q.seat!);
  if (q.kind==="score") return scoreChange(actor,p,q.score!);
  return `${actor}的血量从 ${p.hp} 变成 ${q.hp}`;
}

function scoreTrials(s:Snapshot,b:Line) {
  const {r,g,l,picked:a}=s;
  const data=resets(g,l);
  if (!data) return "";
  const rows=data.rows.map(q=>{
    const pair=[a,b].map(x=>q.values[x.spell]!);
    const options=q.values.filter((v):v is number=>v!==null);
    const values=pair.map(v=>`<td>${comparePercent(v,options)}</td>`).join("");
    const outside=q.spell===a.spell || q.spell===b.spell ? "" :
      `<small>${comparePercent(q.values[q.spell]!,options)}</small>`;
    return `<tr data-cleared="${q.seat}" class="${q.spell!==a.spell?"changed":""}">
      <th>${seat(r,q.seat)}　${g.players[q.seat].score} → 0</th>${values}
      <td>${name(q.spell)}${q.discretion?" ✧":""}${outside}</td></tr>`;
  });
  const note=data.rows.some(q=>q.discretion)?"✧ 那次我想藏线索，没选胜算最高的招。":"";
  return `<div class="score-resets"><table><thead><tr>
      <th>只清这一席</th><th>${name(a.spell)}</th><th>${name(b.spell)}</th><th>我会选</th>
    </tr></thead><tbody>${rows.join("")}</tbody></table>
    <small>每次只改一个人的累计分，秘密石照留。最后一列从所有招里选。${note}</small></div>`;
}

function probeView(s:Snapshot,b:Line,t:Experiment) {
  const a=s.picked;
  const unchanged=t.choice===a.spell;
  const raw=!t.probe || ["unheard","quiet_turn","miss_mark"].includes(t.probe.kind);
  const choose=raw ? `单比胜算，${name(t.choice)}排第一。` : unchanged ? `我还是会${cast(a.spell)}。` : `那我就${cast(t.choice)}啦。`;
  const cue=t.probe?.kind==="ignore" ? witness(s.l,t.probe) : null;
  let extra="";
  if (cue) {
    const old=t.probe!.probabilities![cue.s], now=s.l.probabilities[cue.s];
    const revisit=`<button type="button" data-hear-at="${cue.clue.sequence}" data-hear-gem="${cue.s}">换个读法 ↗</button>`;
    extra=`<p class="evidence-line">我当时猜，咱们有${name(cue.s)}，${seat(s.r,cue.clue.player)}这样出招的机会是 ${shown(cue.held)}。咱们没有时是 ${shown(cue.absent)}。</p>
      <p class="evidence-line">少了这一声，眼下我对${name(cue.s)}的把握就从 ${shown(now)} 变成 ${shown(old)}。${revisit}</p>`;
  }
  const whole=s.l.hands[0];
  const after=t.probe?.kind==="uncalibrated" ? s.l.reading?.heard.hands[0] :
    t.probe?.kind==="ignore" ? t.probe.hands?.[0] : undefined;
  if (whole && after!=null && Math.abs(whole.probability-after)>=(cue?.clue ? .12:.015)) {
    extra+=`<p class="evidence-line">整手是 ${whole.stones.join("、")} 的把握会从 ${shown(whole.probability)} 变成 ${shown(after)}。</p>`;
  }
  if (t.probe && ["health","unheard","quiet_turn"].includes(t.probe.kind)) {
    const old=a.value-b.value, next=t.value(a)-t.value(b);
    if (old>.001 && next>.001 && next<old-.01) {
      extra=`<p class="evidence-line">${name(a.spell)}领先${name(b.spell)}的幅度，会从 ${difference(old)} 缩到 ${difference(next)} 个百分点。</p>`;
    }
  }
  if (t.probe?.kind==="score" && t.choice===b.spell && !unchanged) {
    const danger=looming(s.g,s.l,b);
    if (danger && danger.i===t.probe.seat && danger.chance>.25 &&
        s.g.players[danger.i].score+danger.gain===8) {
      const actor=seat(s.r,danger.i), p=s.g.players[danger.i];
      const secret=p.secret_count ? `，还藏着 ${p.secret_count} 块秘密石` : "";
      extra=`<p class="evidence-line">${actor}有 ${p.score} 分${secret}。咱们若${cast(b.spell)}，${actor}下一回合击杀或清空手牌的机会合计 ${shown(danger.chance)}，哪种都够赢。</p>`;
    }
  }
  const choices=[a,b];
  if (!choices.some(x=>x.spell===t.choice)) {
    const winner=s.l.analysis?.lines.find(x=>x.spell===t.choice);
    if (winner) choices.push(winner);
  }
  return `<div class="probe-line">${intro(s,t)}。<b>${choose}</b></div>${extra}
    <div class="probe-pair">${choices.map(x=>`<span>${name(x.spell)}
    <i>${comparePercent(x.value,choices.map(c=>c.value))}</i> → <b>${comparePercent(t.value(x),choices.map(t.value))}</b></span>`).join("")}</div>
    ${t.concealed ? '<small>两招太接近，我还想藏点线索。</small>' : ""}
    ${t.probe?.kind==="fresh_scores"?scoreTrials(s,b):""}
    ${t.probe?.kind==="health" && t.probe.seat===s.l.seat?bothChanges(s.l,a,t.probe):""}`;
}

function covered(a:Line,b:Line,key:string) {
  const trial=cover(a,b).find(x=>x.key===key)!;
  const reversed=(a.value-b.value)*trial.left < -1e-10;
  const pick=name(trial.left>0?a.spell:b.spell);
  const then=Math.abs(trial.left)<1e-8 ? "两招就打平了" :
    `${pick}${reversed?"反超":"领先"} ${difference(trial.left)} 个百分点`;
  return `遮住「${factors[trial.key]}」的变化，<b>${then}。</b>`;
}

function components(a:Line,b:Line) {
  const parts=breakdown(a,b);
  const scale=Math.max(.000001,...parts.map(x=>Math.abs(x.delta)));
  // The bars compare just the two columns, with one shared scale.
  const masks=cover(a,b);
  const first=masks.find(x=>(a.value-b.value)*x.left<0)??masks[0];
  const bars=parts.filter(x=>Math.abs(x.delta)>.000001 || masks.some(m=>m.key===x.key)).map(x=>{
    const key=x.key;
    const press=masks.some(m=>m.key===key);
    const label=press ? `<button type="button" data-mask="${key}" aria-pressed="${first?.key===key}">${factors[key]}</button>`:
        `<span>${factors[key]}</span>`;
    return `<li class="${x.delta>0?"plus":"minus"}">${label}
      <span class="shift-bar"><i style="width:${Math.abs(x.delta)/scale*50}%"></i></span>
      <b>${points(x.delta,2)}</b></li>`;
  }).join("");
  const experiment=first ? `<div class="cover-experiment"><p data-masked aria-live="polite">${covered(a,b,first.key)}</p>
    <small>点一行试试。连唱照旧，只把交给下家时的这一栏，换成没念咒就交棒的样子。已经结算的分支照算。</small></div>`:"";
  const delta=a.value-b.value;
  const net=Math.abs(delta)<1e-9 ? "这两招正好打平" :
    `合起来，${name(delta>0?a.spell:b.spell)}高 ${difference(delta)} 个百分点`;
  return `<details class="fold factors"><summary>后招不变，轮到下家时差在哪？</summary>
    <div class="balance"><span>← 偏向${name(b.spell)}</span><span>偏向${name(a.spell)} →</span></div>
    <ul>${bars}</ul><p>${net}。</p>
    <small>这里按轮到下家时的局面重算同一段差距。后招固定，每组按不同顺序放回来取平均。本轮直接结算另记一笔。</small>
    ${experiment}
  </details>`;
}

function branches(l:Lesson,x:Line) {
  function turn(b:Branch) {
    if (b.payout) {
      const win=b.payout.winners;
      if (wins(b,l.seat)) return "赢下整场";
      if (win.includes(l.seat)) return "并列获胜";
      if (win.length) return "对手登顶";
      return `本轮得 ${b.payout.gains[l.seat]} 分`;
    }
    if (b.hit===null) return "轮到下家";
    if (!b.hit) return `反噬 ${b.die||1} 血`;
    if (b.follow===null) return "看完再选";
    return b.follow.spell ? `接${name(b.follow.spell)}` : "收手";
  }
  // A die or a revealed face is always explicitly conditional, never the
  // live game result. Very small nonzero probabilities retain a '<' mark.
  const rows=x.branches.map(b=>{
    const tag=b.hit===null ? "收手" : b.hit ? "念中" : "念空";
    const split=b.secret ? ` · 翻出${name(b.secret)}` : b.die ? ` · 掷出 ${b.die}` : "";
    return `<li><span>${tag}${split}</span><span>${shown(b.chance)}</span><span>${turn(b)}</span>
      <b>${shown(b.value)}</b></li>`;
  }).join("");
  return `<h4>${full(x.spell)}</h4><ul class="branch-list">
    <li><span>情形</span><span>机会</span><span>下一步</span><span>整场胜算</span></li>${rows}</ul>`;
}

function results(s:Snapshot,a:Line,b:Line) {
  const next=!!a.outcomes.next;
  const both=[a,b].map(x=>x.outcomes);
  const entry=(title:string,read:(o:Line["outcomes"])=>number)=>{
    const [l,r]=both.map(read);
    if (l+r<1e-9) return "";
    return `<tr><th>${title}</th><td>${shown(l)}</td><td>${shown(r)}</td></tr>`;
  };
  const prizes=both.every(x=>x.settlement) && both.some(x=>x.settlement!.win+x.settlement!.split+x.settlement!.loss>.000001)
    ? `<tr><th class="settled" colspan="3">到我这回合结束，整场能分出胜负吗？</th></tr>
    ${entry("独自获胜",o=>o.settlement!.win)}${entry("并列获胜",o=>o.settlement!.split)}
    ${entry("对手获胜",o=>o.settlement!.loss)}${entry("还要下一轮",o=>o.settlement!.another_round)}
    ${entry("轮到下家",o=>o.pass)}`:"";
  return `<details class="fold"><summary>念中呢？念空呢？</summary>
      ${conditionTable(a,b)}
      ${branches(s.l,a)}${branches(s.l,b)}</details>
    <details class="fold"><summary>${next?"轮到下家，会发生什么？":"这一回合会怎么收尾？"}</summary>
    <table><thead><tr><th>从这一手算起</th><th>${name(a.spell)}</th><th>${name(b.spell)}</th></tr></thead><tbody>
    ${entry("自己清空",o=>o.clear)}${entry("击倒对手",o=>o.strike)}${entry("自己反噬出局",o=>o.backfire)}
    ${next ? entry("下家清空",o=>o.next!.clear)+entry("下家反噬出局",o=>o.next!.backfire)+
      entry("下家击倒我们",o=>o.next!.hit_us)+entry("下家只击倒旁人",o=>o.next!.hit_others)+
      entry("本轮继续",o=>o.next!.continue_round) : entry("轮到下家",o=>o.pass)}
    ${prizes}</tbody></table>
    ${prizes?"<small>这里只算我们这回合内的结算。上面的整场胜算还算了后续回合和轮次，并列时平分胜算。</small>":""}</details>`;
}

function listening(s:Snapshot,b:Line) {
  const {l,r,picked:a}=s;
  const d=l.analysis?.discretion;
  if (!d || (d.normal!==b.spell && b.value<=a.value+1e-9)) return "";
  const guard=listenerFor(l,b.spell);
  const net=b.value-a.value;
  const why=net<1e-8 ? "这两招的胜算一样。" : `单看胜算，${name(b.spell)}多 ${difference(net)} 个百分点。`;
  const notes=(d.listeners??[]).slice().sort((u,v)=>Number(v===guard)-Number(u===guard));
  const reveal=notes.map(p=>{
    const who=seat(r,p.seat), k=p.without;
    const when=k===a.spell?"我还是会"+cast(a.spell):"我就改成"+name(k);
    return `<details class="listener"><summary>不用防${who}偷听呢？<b>${when}</b></summary>
      <p>我把${who}的牌换了十二次，估了估咱们平常会怎么选。</p>
      <table><thead><tr><th>选招的机会</th><th>看见这手牌</th><th>换牌平均</th></tr></thead><tbody>
        ${[a,b].map(x=>`<tr><th>${name(x.spell)}</th><td>${shown(p.visible[x.spell])}</td><td>${shown(p.average[x.spell])}</td></tr>`).join("")}
      </tbody></table>
      <p>看哪招比换牌时更常选。那一声，最容易叫人听出手里有什么。</p>
      ${swapView(s.g,l,p,b.spell)}
    </details>`;
  }).join("");
  return `<div class="listen-test"><p>${why}我还得算算，谁能从这声里听出点什么。</p>${reveal}</div>`;
}

function compareView(s:Snapshot,b:Line) {
  const {r,g,l,picked:a}=s;
  const tip=explain(r,g,l,b.spell);
  const trials=experiments(s,b);
  const extra=tip.text!==s.tip.text ? `<p class="reply-text">「${tip.text}」</p>` : "";
  const probe=trials.length ? `<div class="experiments">
    <h4>要是换个条件呢？</h4>
    <div class="trial-list">${trials.slice(0,4).map((t,i)=>button("probe",i,t.label,i===0)).join("")}
      ${trials.length>4 ? `<button type="button" data-more-trials aria-expanded="false">更多 ＋</button>
        <div class="other-trials" hidden>${trials.slice(4).map((t,i)=>button("probe",i+4,t.label,false)).join("")}</div>`:""}
    </div>
    <div class="trial-result" aria-live="polite">${probeView(s,b,trials[0])}</div></div>` : "";
  const mask=listening(s,b);
  const racing=tip.topic==="prize" || tip.topic==="race" || tip.topic==="sprint" || s.tip.topic==="sprint" && !!sprint(g,l,a,b);
  const routes=finishView(r,g,l,a,b,racing,tip.topic==="prize");
  const detail=readbackView(l,a,b,tip.test)+signalView(r,g,l,a,b)+components(a,b)+results(s,a,b);
  const follow=followups(questions(r,g,l,a,b,trials.map(t=>t.probe),!!routes,tip.topic==="sprint"?undefined:tip.test));
  return totals(s,b)+extra+follow+mask+(racing?routes+probe:probe+routes)+detail;
}

function snapshot(r:Room,g:Game,l:Lesson):Snapshot|null {
  if (!l.analysis || l.analysis.misdirection) return null;
  const picked=l.analysis.lines.find(x=>x.spell===index(l.action));
  if (!picked) return null;
  return {r,g,l,picked,options:rank(l).filter(x=>x!==picked),tip:explain(r,g,l)};
}

function defaultRival(s:Snapshot) {
  return s.options.find(x=>x.spell===s.tip.rival) ?? s.options[0];
}

export function comparison(r:Room,g:Game,l:Lesson) {
  if (l.reason==="feint" && l.analysis?.misdirection) {
    return stakes(g,l,l.analysis.misdirection);
  }
  const s=snapshot(r,g,l);
  if (!s) return "";
  const other=defaultRival(s);
  const question=declined(g,l);
  if (!other) return `${question}<p>这一手，我选${name(s.picked.spell)}。整场胜算 ${shown(s.picked.value)}。</p>`;
  return `${question}<div class="duel">
    <h3>那这招呢？ <small>选一招和我比一比</small></h3>
    <div class="other-moves">${s.options.map(x=>button("rival",x.spell,
      `${name(x.spell)} <b>${comparePercent(x.value,[s.picked,...s.options].map(c=>c.value))}</b>`,x===other)).join("")}</div>
    <section class="duel-view">${compareView(s,other)}</section>
  </div>`;
}

export function bindComparison(r:Room,g:Game,l:Lesson) {
  const root=document.querySelector<HTMLElement>(".duel");
  const view=root?.querySelector<HTMLElement>(".duel-view");
  if (!root || !view) return;
  const s=snapshot(r,g,l);
  if (!s) return;
  let b=defaultRival(s);
  const press=(el:HTMLElement,prop:string) => root.querySelectorAll<HTMLElement>(`[data-${prop}]`)
    .forEach(k=>k.setAttribute("aria-pressed",String(k===el)));
  root.addEventListener("click",e=>{
    const btn=(e.target as HTMLElement).closest<HTMLButtonElement>("button");
    if (!btn) return;
    if (btn.dataset.follow || btn.dataset.look) {
      askAgain(view,btn,s.picked);
      return;
    }
    if (btn.dataset.rival!==undefined) {
      b=s.options.find(x=>x.spell===Number(btn.dataset.rival))!;
      press(btn,"rival");
      view.innerHTML=compareView(s,b);
    }
    if (btn.hasAttribute("data-more-trials")) {
      const more=view.querySelector<HTMLElement>(".other-trials")!;
      more.hidden=!more.hidden;
      btn.setAttribute("aria-expanded",String(!more.hidden));
      btn.textContent=more.hidden ? "更多 ＋" : "收起 −";
      if (more.hidden && more.querySelector('[aria-pressed="true"]')) {
        view.querySelector<HTMLButtonElement>('[data-probe="0"]')?.click();
      }
    }
    if (btn.dataset.cross!==undefined) crossAward(btn,r,g,l,s.picked,b);
    if (btn.dataset.reaction || btn.hasAttribute("data-reflect")) toggleReaction(btn,r,g,l);
    if (btn.dataset.signal) switchSignal(btn,view,l,s.picked,b);
    if (btn.dataset.recount) switchRecount(btn,view,l,s.picked,b);
    if (btn.dataset.mask) {
      press(btn,"mask");
      view.querySelector<HTMLElement>("[data-masked]")!.innerHTML=covered(s.picked,b,btn.dataset.mask);
    }
    if (btn.dataset.probe!==undefined) {
      const test=experiments(s,b)[Number(btn.dataset.probe)];
      press(btn,"probe");
      view.querySelector<HTMLElement>(".trial-result")!.innerHTML=probeView(s,b,test);
    }
  });
}
