// Reset the probability of one event to the value obtained by counting.
// The solver retains the relative masses within *both* groups of hands.
// This is not the same question as ignoring a player's last declaration.
import { Lesson, Line, Trial, cast, name, pct } from "./reading";
import { confidenceView } from "./confidence";
import { edgeChange } from "./finish";

export type Recount = Trial & {kind:"recount"; stone:number|null; before:number; counted:number};

export function recounts(l:Lesson):Recount[] {
  return l.analysis?.tests.filter((t):t is Recount=>t.kind==="recount") ?? [];
}

// Claims in the short sentence need an outright switch. A tie-break
// driven by a listener, or a third winner, is explained separately.
export function changesMind(a:Line,t:Recount) {
  return t.spell!==a.spell && !t.discretion && t.values[t.spell]!>t.values[a.spell]!+.0001;
}

export function pivotalRead(l:Lesson,a:Line,b:Line) {
  if (l.reason!=="plan" || a.value<=b.value+.0001) return;
  return recounts(l).filter(t=>changesMind(a,t) && t.spell===b.spell && edgeChange(a,b,t)>=.012)
    .filter(t=>t.stone===null ? l.hands[0].probability>=.3 && t.before>t.counted :
      t.stone===a.spell && t.before>t.counted || t.stone===b.spell && t.before<t.counted)
    .sort((x,y)=>edgeChange(a,b,y)-edgeChange(a,b,x))[0];
}

export function onRecount(l:Lesson,t:Recount) {
  const item=t.stone===null ? `这一手 ${l.hands[0].stones.join("、")}` : name(t.stone);
  const move=t.before>t.counted?"降回":"升回";
  return `${item}，我有 ${pct(t.before,1)} 的把握。要是${move} ${pct(t.counted,1)}，我就${cast(t.spell)}啦。`;
}

const hand = (l:Lesson)=>l.hands[0].stones.join("、");
const label = (t:Recount)=>t.stone===null ? "整手" : name(t.stone);
const bet = (l:Lesson,t:Recount)=>t.stone===null ? `整手是 ${hand(l)}` : `手里有${name(t.stone)}`;

export function wholeOrStone(l:Lesson,a:Line,tests:Recount[]) {
  const all=tests.find(t=>t.stone===null), stone=tests.find(t=>t.stone===a.spell);
  if (l.reason==="plan" && all && stone && changesMind(a,all) && stone.spell===a.spell &&
      stone.before>stone.counted && all.before>all.counted && !stone.discretion &&
      l.hands[0].stones.includes(a.spell) && l.hands[0].probability>=.25) {
    return `哪怕${bet(l,stone)}的把握降到 ${pct(stone.counted,1)}，我还${cast(a.spell)}。可要是 ${hand(l)} 这手只剩 ${pct(all.counted,1)}，我就${cast(all.spell)}了。`;
  }
  return "";
}

// Neither change suffices by itself. Only tell this story when the
// fourth result is from the same reweighted hands, and all four
// recommendations are clear in the actual estimates. A close call
// settled by hiding information is a different lesson.
export function handAndHealth(l:Lesson,a:Line) {
  const tests=l.analysis?.tests;
  const keep=tests?.find(t=>t.kind==="keep_hit");
  const both=keep?.extra_hp;
  const top=l.hands[0];
  if (l.reason!=="plan" || !tests || !top || !keep || !both || keep.after==null ||
      !a.spell || both.hp<2 || both.hp>6 || both.spell===a.spell || !top.stones.includes(a.spell)) return;
  const health=tests.find(t=>t.kind==="health" && t.seat===l.seat && t.hp===both.hp);
  const other=l.analysis?.lines.find(x=>x.spell===both.spell);
  if (!health || !other || health.spell!==a.spell || keep.spell!==a.spell ||
      [health,keep,both].some(t=>t.discretion || !t.values || t.values[a.spell]==null || t.values[both.spell]==null)) return;
  const left=a.spell, right=both.spell;
  const rows=[
    {hp:both.hp-1,p:top.probability,x:a.value,y:other.value},
    {hp:both.hp,p:top.probability,x:health.values[left]!,y:health.values[right]!},
    {hp:both.hp-1,p:keep.after,x:keep.values[left]!,y:keep.values[right]!},
    {hp:both.hp,p:keep.after,x:both.values[left]!,y:both.values[right]!},
  ];
  if (rows.some(({x,y,p},i)=>![x,y,p].every(v=>Number.isFinite(v) && v>=0 && v<=1) ||
      (i===3?y-x:x-y)<.0001)) return;
  return {rows,left,right,health,keep};
}

export function bothChanges(l:Lesson,a:Line,t:Trial) {
  const data=handAndHealth(l,a);
  if (!data || (t!==data.health && t!==data.keep)) return "";
  const {rows,left,right}=data;
  const direction=rows[0].p>rows[2].p?"没那么信":"更信";
  const ask=t===data.health?`要是我还${direction}这手牌呢？`:"这时候再多一滴血呢？";
  const result=rows.map(({hp,p,x,y},i)=>`<tr>
    <th>${hp} 血</th><td>${pct(p,2)}</td><td>${i===3?pct(x,2):`<b>${pct(x,2)}</b>`}</td>
    <td>${i===3?`<b>${pct(y,2)}</b>`:pct(y,2)}</td></tr>`).join("");
  return `<details class="hand-heart"><summary>${ask}</summary>
    <p>光改一处，我都还${cast(left)}。两处一起改，我才会<b>${cast(right)}</b>。</p>
    <p>${name(left)}的命中率都按 ${pct(l.probabilities[left],2)} 算。这手牌是 ${hand(l)}。</p>
    <table><thead><tr><th>血量</th><th>这手牌</th><th>${name(left)}</th><th>${name(right)}</th></tr></thead>
    <tbody>${result}</tbody></table><small>后两列是整场胜算。粗体是我会选的招。</small>
    </details>`;
}

export function readbackView(l:Lesson,a:Line,b:Line,highlight?:Trial) {
  const tests=recounts(l);
  const keep=l.analysis?.tests.find(t=>t.kind==="keep_hit");
  if (!tests.length && !keep) return "";
  const rank=(t:Recount)=>(t===highlight ? 30 : 0)+(!l.analysis?.confidence?.earlier && t.stone===l.analysis?.confidence?.stone ? 15:0)+(changesMind(a,t)?10:0)+
    (t.stone===null ? 4:0)+(t.spell===b.spell ? 2:0)+Math.abs(edgeChange(a,b,t));
  tests.sort((x,y)=>rank(y)-rank(x));
  const pair=wholeOrStone(l,a,tests);
  const first=tests[0];
  const title=pair?"我押的是一块，还是一整手？":
    tests.some(t=>t.spell!==a.spell)?"哪一处猜偏了，我就会换招？":"把这些猜测调回去，还会这么选吗？";
  const opened=highlight?.kind==="recount";
  const buttons=tests.map((t,i)=>`<button type="button" data-recount="${t.stone??0}"
    aria-pressed="${i===0}">${label(t)}${t.spell!==a.spell?" ↷":""}</button>`).join("");
  const fixed=keep ? `<button type="button" data-recount="9" aria-pressed="${!first}">固定命中率${keep.spell!==a.spell?" ↷":""}</button>` : "";
  return `<details class="fold wager" ${opened?"open":""}>
    <summary>${title}</summary>${pair?`<p class="bet-line">${pair}</p>`:""}
    <div class="trial-list">${buttons}${fixed}</div>
    <div class="recounted" aria-live="polite">${recountResult(l,a,b,first??keep!)}</div>
    <small>↷ 表示我会换招。每次把一条猜测调回光数牌的水平，相关的把握也会跟着变。符合和不符合的两组手牌，组内各自按原比例分。</small>
  </details>`;
}

function recountResult(l:Lesson,a:Line,b:Line,t:Trial) {
  const fixed=t.kind==="keep_hit", hit=pct(l.probabilities[a.spell],1);
  const label=fixed?`${name(a.spell)}的命中率还是 ${hit}。只在能念中的手牌里，把最看好那手的占比调回光数牌的水平。这样一来，整手是 ${hand(l)}`:bet(l,t as Recount);
  const before=fixed?l.hands[0].probability:t.before!;
  const after=fixed?t.after!:t.counted!;
  const choice=t.spell===a.spell?`我还是${cast(a.spell)}。`:`我会改成${name(t.spell)}。`;
  const lines=[a,b];
  if (!lines.some(x=>x.spell===t.spell)) lines.push(l.analysis!.lines.find(x=>x.spell===t.spell)!);
  const rows=lines.map(x=>`<span>${name(x.spell)} <i>${pct(x.value,2)}</i> → <b>${pct(t.values[x.spell]!,2)}</b></span>`);
  const sample=l.analysis?.confidence;
  const grid=sample && !sample.earlier && sample.stone===t.stone && !fixed ? confidenceView(l):"";
  return `<div class="probe-line">${label}的把握从 ${pct(before,1)} ${before>after?"降":"升"}到 ${pct(after,1)}，<b>${choice}</b></div>
    <div class="probe-pair">${rows.join("")}</div><small>整场胜算${t.discretion?"　·　两招接近，我还想藏点线索。":""}</small>${grid}${fixed?bothChanges(l,a,t):""}`;
}

export function switchRecount(btn:HTMLButtonElement,view:HTMLElement,l:Lesson,a:Line,b:Line) {
  const key=Number(btn.dataset.recount);
  const t=key===9 ? l.analysis?.tests.find(t=>t.kind==="keep_hit") : recounts(l).find(t=>(t.stone??0)===key);
  if (!t) return;
  view.querySelectorAll("[data-recount]").forEach(k=>k.setAttribute("aria-pressed",String(k===btn)));
  view.querySelector<HTMLElement>(".recounted")!.innerHTML=recountResult(l,a,b,t);
}
