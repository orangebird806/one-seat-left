// One turn at a time. A high chance of owning a hand, the chance of
// completing a particular route, and match equity have different units.
import { Game, spells } from "./table";
import { closeRace, prizeLabel } from "./race";
import { prizePanel } from "./prizes";
import { canWalk } from "./walk";
import { ifDifferent } from "./rack";
import { handLink } from "./evidence";
import { Finish, Lesson, Line, Perspective, Trial, name, pct, seat } from "./reading";

export const takesRound = (x:Line) => x.outcomes.clear + x.outcomes.strike;
const exactHand = (hand:number[],route:Finish) => route.clear &&
  route.spells.length===hand.length && route.spells.every((k,i)=>hand[i]===k);
const cap = (x:Line,k:number) => x.limits?.[k-1] ?? (k===1 ? x.one_cast : x.value);
const turnLength = (g:Game,l:Lesson) => g.players[l.seat].hand_count;
const near = 1e-8;

export function capWinner(l:Lesson,k:number) {
  return l.analysis!.lines.reduce((a,b)=>cap(a,k)>cap(b,k) ||
    cap(a,k)===cap(b,k) && a.spell>b.spell ? a:b);
}

// A player is likely to ask about a much safer first cast. Give that
// comparison priority only when its value is close to the actual runner-up.
export function safeAlternative(l:Lesson,a:Line,options:Line[]) {
  const best=options[0];
  const p=l.probabilities;
  if (!best || !a.spell || !best.spell || l.analysis?.discretion || takesRound(a)<.2) return best;
  return options.filter(x=>x.spell && best.value-x.value<.012 && p[x.spell]>.90 &&
      p[x.spell]-p[a.spell]>.10 && takesRound(a)-takesRound(x)>.12)
    .sort((u,v)=>p[v.spell]-p[u.spell])[0] ?? best;
}

export function edgeChange(a:Line,b:Line,test:Trial) {
  const left=test.values[a.spell], right=test.values[b.spell];
  if (left==null || right==null) return 0;
  return (a.value-b.value)-(left-right);
}

// Require an actual multi-cast finish. A hand guess only belongs in the
// short explanation if the planner would play that entire sequence.
export function sprint(g:Game,l:Lesson,a:Line,b:Line) {
  const routes=a.finishes;
  if (l.reason!=="plan" || !routes?.length || a.value<=b.value+near) return;
  const total=takesRound(a), swing=total-takesRound(b);
  const chain=routes.filter(r=>r.spells.length>=2);
  const mass=chain.reduce((n,r)=>n+r.chance,0);
  if (total<.18 || swing<.05 || mass<.12 || mass<total*.6) return;
  const likely=l.hands[0];
  const match=likely && likely.probability>=.25 &&
    chain.some(r=>r.chance>=.10 && exactHand(likely.stones,r)) ? likely : undefined;
  const hp=g.players[l.seat].hp;
  const test=l.analysis!.tests.find(t=>t.kind==="health" && t.seat===l.seat && t.hp===hp+1);
  const urgent=hp<=2 && test && edgeChange(a,b,test)>.01 ? test : undefined;
  const short=cap(a,1)<cap(b,1)-.0001;
  // A modest change in the round-win rate can be the entire point of a
  // full-health heal. Check its actual chain, not just the margin.
  if (swing<.12 && !(match && short && a.value-a.one_cast>.04 && a.value-b.value>.005)) return;
  const route=chain[0];
  const close=route.clear && route.chance>=total*.65;
  const decisive=short || !!urgent || (match?.probability??0)>=.40 && swing>.2;
  return {total,swing,match,urgent,short,route,close,decisive};
}

export function missingSpells(l:Lesson,a:Line,b:Line) {
  if (!a.without_follow || !b.without_follow) return [];
  const all=l.analysis!.lines;
  return spells.flatMap((_,idx)=>{
    const k=idx+1;
    const score=(x:Line)=>x.without_follow![k];
    if (!all.every(x=>x.without_follow)) return [];
    const lead=all.reduce((x,y)=>score(x)>score(y) || score(x)===score(y) && x.spell>y.spell ? x:y);
    const left=score(a),right=score(b);
    const impact=(a.value-left)-(b.value-right);
    const reversal=left+.0001<right && a.value>b.value+.0001;
    if (a.value-left<.0001 && b.value-right<.0001) return [];
    return [{k,left,right,impact,lead,reversal}];
  }).sort((x,y)=>Number(y.reversal)-Number(x.reversal) || y.impact-x.impact);
}

function omissions(l:Lesson,a:Line,b:Line) {
  const rows=missingSpells(l,a,b);
  if (!rows.length) return "";
  const first=rows[0];
  const label=first.reversal?`后面少了${name(first.k)}，哪招更好？`:"少了哪一声，会影响起手？";
  const head=first.reversal ?
    `后面不能再念${name(first.k)}，${name(b.spell)}就能反超${name(a.spell)}。`:"";
  return `<details class="tempo missing"><summary>${label}</summary>
    <table><thead><tr><th>后面禁用</th><th>${name(a.spell)}</th><th>${name(b.spell)}</th><th>胜算最高</th></tr></thead>
      <tbody>${rows.map(({k,left,right,lead,reversal})=>`<tr class="${reversal?"pivot":""}">
        <th>${name(k)}</th><td>${pct(left,2)}</td><td>${pct(right,2)}</td>
        <td class="${lead.spell===a.spell?"pace-a":""}">${name(lead.spell)}</td></tr>`).join("")}</tbody></table>
    <small>${head}第一声照常选。从第二声起，这个回合禁用左边那招，我再挑一遍后招。最后一列比较所有起手的整场胜算。</small>
  </details>`;
}

function chips(ids:number[]) {
  return `<span class="incantation" aria-label="${ids.map(name).join("、")}">${ids.map(k=>
    `<span title="${name(k)}" style="--gem:${spells[k-1].color}">${k}</span>`).join("")}</span>`;
}

function route(r:Perspective,l:Lesson,x:Finish) {
  const tag=x.clear ? "清空" : x.targets.length===1 ? `击倒${seat(r,x.targets[0])}` : `击倒 ${x.targets.length} 人`;
  const die=x.dice.length && x.dice.length<3 ? `首骰 ${x.dice.join(" 或 ")}` : "";
  return `<li><span>${chips(x.spells)}${die?`<small>${die}</small>`:""}</span>
    <span>${tag}<small>本轮 +${x.gain} 分${prizeLabel(r,l,x)}</small></span><b>${pct(x.chance,1)}</b></li>`;
}

function routeList(r:Perspective,l:Lesson,x:Line) {
  const rows=x.finishes;
  if (!rows?.length) return "";
  const walk=canWalk(l)?`<button type="button" data-try-path="${x.spell}" aria-label="试走${name(x.spell)}起手">试走 ↗</button>`:"";
  return `<div class="route-set"><h4>${name(x.spell)}起手${walk}<span>拿下本轮　${pct(takesRound(x),1)}</span></h4>
    <ul>${rows.map(y=>route(r,l,y)).join("")}</ul></div>`;
}

function routes(r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  const first=routeList(r,l,a),second=routeList(r,l,b);
  if (!first && !second) return "";
  const likely=l.hands[0];
  const together=a.finishes?.some(path=>path.spells.length>=2);
  const check=together?ifDifferent(l,a):"";
  const show=likely && together && (check || a.finishes?.some(path=>exactHand(likely.stones,path)));
  const prior=likely?.counted;
  const shift=prior!=null && Math.abs(prior-likely.probability)>.0005 ?
    `光数牌 ${pct(prior,1)} → 现在 ${pct(likely.probability,1)}` : `把握 ${pct(likely.probability,1)}`;
  const hand=show ? `<div class="read-combo"><b>我最看好</b>${chips(likely.stones)}<span>${shift}</span></div>${handLink(r,l)}`:"";
  const gap=first && !second ? (b.spell ? `先念${name(b.spell)}，我没算到能当场拿下的路。` : "收手就轮到下家了。") : "";
  return `${hand}${first}${second}<small>${gap}每条路都从这一声之前算起，念空和骰点一起算。</small>${check}${closeRace(r,g,l,a,b)}`;
}

function horizon(g:Game,l:Lesson,a:Line,b:Line) {
  const n=turnLength(g,l);
  if (!a.limits || !b.limits || n<2) return "";
  const order=Array.from({length:n},(_,i)=>i+1);
  const leaders=order.map(k=>capWinner(l,k));
  if (l.analysis!.lines.every(x=>x.value-x.one_cast<.00005)) return "";
  const gaps=order.map(k=>cap(a,k)-cap(b,k));
  let index=0;
  for (let i=1;i<n;i++) if (gaps[i-1]<-.00005 && gaps[i]>.00005) index=i;
  const over=index ? `从最多 ${index} 声放到 ${index+1} 声，${name(a.spell)}反超${name(b.spell)}。` : "";
  const rows=order.map((k,i)=>{
    const leader=leaders[i];
    const active=leader.spell===a.spell;
    return `<tr class="${i===index && index?"pivot":""}">
      <th>${k} 声</th><td>${pct(cap(a,k),2)}</td><td>${pct(cap(b,k),2)}</td>
      <td class="${active?"pace-a":""}">${name(leader.spell)}</td></tr>`;
  }).join("");
  return `<table><thead><tr><th>最多</th><th>${name(a.spell)}</th><th>${name(b.spell)}</th><th>胜算最高</th></tr></thead>
      <tbody>${rows}</tbody></table>
    <small>${over}中了也可以提前收手。每行都重新选后招，末列比的是所有招的整场胜算。</small>`;
}

export function finishView(r:Perspective,g:Game,l:Lesson,a:Line,b:Line,open:boolean,points=false) {
  const sequence=routes(r,g,l,a,b)+prizePanel(r,g,l,a,b,points);
  const pace=horizon(g,l,a,b);
  if (!sequence && !pace) return "";
  const title=sequence ? "这一串，怎么拿下本轮？" : "能接几声，会改选哪招？";
  const lost=omissions(l,a,b);
  const body=sequence && pace ? sequence+`<details class="tempo"><summary>最多能念几声，才值得换招？</summary>${pace}</details>` : sequence || pace;
  return `<details class="fold routes" ${open?"open":""}><summary>${title}</summary>${body}${lost}</details>`;
}
