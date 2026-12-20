// The question always concerns the *current* hand. Earlier snapshots in
// this panel have seen the same public faces, even after a later refill.
// The other panel (Clue.without/with) describes what was known at the time.
import { Lesson, Perspective, ReadingSnapshot, ReadingStep, callText, cast, full, index,
  name, pct, points, seat } from "./reading";

type Row = {step:ReadingStep; next:ReadingSnapshot; before:number; after:number; change:number};
type Query = {
  id:string; label:string; value:(s:ReadingSnapshot)=>number;
  final:number; spell?:number; combination?:number;
};

function hand(l:Lesson,i:number):Query {
  const h=l.hands[i];
  return {id:"h"+i,label:"整手是 "+h.stones.join("、"),value:s=>s.hands[i],final:h.probability,combination:i};
}
function spell(l:Lesson,n:number):Query {
  return {id:"s"+n,label:"有 "+full(n),value:s=>s.probabilities[n],final:l.probabilities[n],spell:n};
}
function questions(l:Lesson) {
  return [...l.hands.map((_,i)=>hand(l,i)),...l.probabilities.flatMap((p,i)=>p>0?[spell(l,i)]:[])];
}
function changes(l:Lesson,q:Query) {
  const h=l.reading!;
  return h.steps.map((step,i)=>{
    const next=h.steps[i+1]?.before??h.heard;
    const before=q.value(step.before),after=q.value(next);
    return {step,next,before,after,change:after-before};
  });
}
function important(rows:Row[]) {
  return rows.reduce((a,b)=>Math.abs(a.change)>=Math.abs(b.change)?a:b);
}
const chance=(v:number)=>pct(v,v>0 && v<.01 || v>.99 && v<1?2:1);
const arrow=(a:number,b:number)=>chance(a)+" → "+chance(b);
const label=(r:Perspective,s:ReadingStep)=>`第 ${s.sequence} 手 · ${seat(r,s.player)}${callText(s)}`;

// Place a short, verifiable lead where a finishing line actually uses the
// hand. Don't credit a declaration for a boost that came only at calibration.
export function handLink(r:Perspective,l:Lesson) {
  if (!l.reading?.steps.length || !l.hands.length) return "";
  const q=hand(l,0), peak=important(changes(l,q));
  if (Math.abs(peak.change)<.025) return "";
  return `<button type="button" data-read-chain class="hand-link">
    <span>${label(r,peak.step)}</span><b>当中这一步　${arrow(peak.before,peak.after)}　↗</b></button>`;
}

// For a whole hand compare one competing hypothesis. The likelihood
// example is always about a single face at the original instant. Select
// it only if it supports the direction shown for today's hand.
function detail(r:Perspective,l:Lesson,q:Query,row:Row) {
  const {step,next,before,after,change}=row;
  const heading=`<b>${label(r,step)}</b>`;
  const text=`<span>${q.label}　${arrow(before,after)}</span>`;
  const clue=l.clues.find(c=>c.sequence===step.sequence);
  let counter="";
  let rates="";
  const exact=q.combination;
  const target=exact!=null?l.hands[exact].stones:[];
  if (exact!=null && Math.abs(change)>.002) {
    const alt=l.hands.map((h,i)=>({h,x:step.before.hands[i],y:next.hands[i]}))
      .filter(v=>change*(v.x-v.y)>0 && Math.abs(v.y-v.x)>.01)
      .sort((u,v)=>Math.abs(v.y-v.x)-Math.abs(u.y-u.x))[0];
    if (alt) counter=`<span>${alt.h.stones.join("、")} 却从 ${chance(alt.x)} 变成 ${chance(alt.y)}。</span>`;
  }
  if (clue && Math.abs(change)>.0005) {
    const possible=clue.chances.flatMap((pair,k)=>{
      if (!pair || q.spell && k!==q.spell) return [];
      const [absent,held]=pair;
      const then=clue.with[k]-clue.without[k];
      const now=next.probabilities[k]-step.before.probabilities[k];
      const sign=(q.spell || target.includes(k)?1:-1)*Math.sign(change);
      if (sign*then<.015 || sign*now<.015 || sign*(held-absent)<.01) return [];
      return [{k,held,absent,impact:Math.abs(now*then)}];
    }).sort((x,y)=>y.impact-x.impact);
    const pick=possible[0];
    if (pick) rates=`<p>我当时估过，咱们手里有${name(pick.k)}时，${seat(r,step.player)}这样出招的机会是 ${chance(pick.held)}。没有时是 ${chance(pick.absent)}。</p>`;
  }
  return `${heading}${text}${counter}${rates}`;
}

function omissions(l:Lesson,q:Query) {
  const tests=l.analysis?.tests.flatMap(t=>{
    if (t.kind!=="ignore" || !t.hands || !t.probabilities) return [];
    const after=q.value({hands:t.hands,probabilities:t.probabilities});
    if (Math.abs(after-q.final)<.0005 && t.spell===index(l.action)) return [];
    return [{t,after}];
  }).sort((x,y)=>Math.abs(y.after-q.final)-Math.abs(x.after-q.final));
  if (!tests?.length) return "";
  const rows=tests.map(({t,after})=>`<tr><th>第 ${t.sequence} 手</th><td>${arrow(q.final,after)}</td>
    <td>${t.spell===index(l.action)?"还选":"换成"}${name(t.spell)}</td></tr>`).join("");
  return `<div class="trace-cut"><h4>只略过一声，最后还这么选吗？</h4>
    <small>这次把其余线索都放回去，只跳过这手带来的读牌变化。牌面和出招记录照留。</small>
    <table><thead><tr><th>略过</th><th>我的把握</th><th>我会选</th></tr></thead><tbody>${rows}</tbody></table></div>`;
}

function revisions(l:Lesson,q:Query) {
  const h=l.reading!;
  if (!h.revisions.length) return "";
  const bare=l.analysis?.tests.find(t=>t.kind==="uncalibrated");
  const sample=bare ? `省下这一步，我${bare.spell===index(l.action)?"还是会":"就改为"}${cast(bare.spell)}。` : "";
  const effects=h.revisions.map(v=>({stone:v.stone,without:q.value(v.without)}))
    .filter(v=>Math.abs(v.without-q.final)>.0005)
    .sort((a,b)=>Math.abs(b.without-q.final)-Math.abs(a.without-q.final));
  if (!effects.length && Math.abs(q.value(h.heard)-q.final)<.0005) return "";
  return `<details class="trace-last"><summary>最后一笔怎么改的？</summary>
    <p>听完再看整轮的出招，给每种石头至少有一块、两块、三块的猜法各调一笔。${sample}</p>
    ${!effects.length?"":`<table><thead><tr><th>少算哪种牌的校正</th><th>我的把握</th></tr></thead><tbody>
      ${effects.map(v=>`<tr><th>${name(v.stone)}</th><td>${arrow(q.final,v.without)}</td></tr>`).join("")}</tbody></table>
      <small>每回只去掉一项，再把所有可能的手牌合起来算成 100%。各行单独看。</small>`}
    </details>`;
}

function page(r:Perspective,l:Lesson,q:Query) {
  const h=l.reading!;
  const rows=changes(l,q);
  const peak=important(rows);
  const stats=[[h.from_count?"只数牌":"前面几手",rows[0].before],["听完",q.value(h.heard)]];
  if (h.revisions.length) stats.push(["最后落笔",q.final]);
  const strip=stats.map(([term,p])=>`<span>${term}<b>${chance(Number(p))}</b></span>`).join("");
  if (Math.abs(peak.change)<.00005) return `<div class="trace-stats">${strip}</div>
    <p>一声声添回去，这项几乎没动。</p>${omissions(l,q)}${revisions(l,q)}`;
  const graph=rows.map(({step,before,after,change})=>{
    const sign=change>0?"rise":"fall";
    const minor=Math.abs(change)<.00005;
    const chosen=step===peak.step;
    return `<li><button type="button" data-clue="${step.sequence}" aria-pressed="${chosen}">
      <span>${label(r,step)}</span>
      <span class="trace-bar" aria-hidden="true">
        <i style="left:${100*Math.min(before,after)}%;width:${100*Math.abs(change)}%" class="${sign}"></i>
        <em style="left:${100*after}%"></em></span>
      <b>${chance(after)}</b><b class="${minor?"tiny":sign}">${minor?"·":points(change,Math.abs(change)<.001?2:1)}</b>
    </button></li>`;
  }).join("");
  return `<div class="trace-stats">${strip}</div>
    <div class="trace-pick" aria-live="polite">${detail(r,l,q,peak)}</div>
    <small>点一行看那一手。横线从 0 到 100%，最右边记升降了几个百分点。</small>
    <ol>${graph}</ol>${omissions(l,q)}${revisions(l,q)}`;
}

function initial(l:Lesson) {
  const top=hand(l,0);
  if (Math.abs(important(changes(l,top)).change)>.025) return top;
  return questions(l).map(q=>({q,weight:Math.abs(important(changes(l,q)).change)}))
    .sort((a,b)=>b.weight-a.weight)[0].q;
}

export function evidence(r:Perspective,l:Lesson) {
  if (!l.reading?.steps.length || !l.hands.length) return "";
  const first=initial(l);
  const opts=questions(l).map(q=>`<option value="${q.id}" ${q.id===first.id?"selected":""}>${q.label}</option>`).join("");
  return `<details class="trace fold"><summary>哪一声让我更信这手牌？</summary>
    <div class="trace-tools"><label>看哪一项
      <select data-trace>${opts}</select></label>
      <button type="button" data-return hidden>↶ 回到连唱</button></div>
    <p>先把眼下能数到的石头都算上，再把听来的线索依次添回去。每行猜的都是现在的手牌。${l.reading.from_count?"":"前面几手已经算进起点啦。"}</p>
    <div data-trace-view>${page(r,l,first)}</div>
  </details>`;
}

export function bindEvidence(r:Perspective,l:Lesson) {
  const notebook=document.querySelector<HTMLElement>(".notebook");
  const details=notebook?.querySelector<HTMLDetailsElement>(".trace");
  if (!details || !notebook) return;
  const select=details.querySelector<HTMLSelectElement>("[data-trace]")!;
  const view=details.querySelector<HTMLElement>("[data-trace-view]")!;
  const back=details.querySelector<HTMLButtonElement>("[data-return]")!;
  const opts=questions(l);
  const current=()=>opts.find(q=>q.id===select.value)!;
  select.addEventListener("change",()=>{view.innerHTML=page(r,l,current());});
  notebook.addEventListener("click",e=>{
    const button=(e.target as HTMLElement).closest<HTMLButtonElement>("button");
    if (!button) return;
    if (button.hasAttribute("data-read-chain")) {
      notebook.querySelector<HTMLButtonElement>('[data-sheet="cards"]')?.click();
      details.open=true;
      back.hidden=false;
      if (select.value!=="h0") select.value="h0";
      view.innerHTML=page(r,l,current());
      select.focus({preventScroll:true});
      details.scrollIntoView({block:"start"});
    }
    if (button===back) {
      notebook.querySelector<HTMLButtonElement>('[data-sheet="play"]')?.click();
      const jump=notebook.querySelector<HTMLButtonElement>("[data-read-chain]");
      jump?.focus({preventScroll:true});
      jump?.scrollIntoView({block:"center"});
    }
    if (button.dataset.clue) {
      const row=changes(l,current()).find(v=>v.step.sequence===Number(button.dataset.clue))!;
      view.querySelectorAll("[data-clue]").forEach(v=>v.setAttribute("aria-pressed",String(v===button)));
      const pick=view.querySelector<HTMLElement>(".trace-pick")!;
      pick.innerHTML=detail(r,l,current(),row);
      if (pick.getBoundingClientRect().top<Math.max(0,notebook.closest(".modal")?.getBoundingClientRect().top??0))
        pick.scrollIntoView({block:"nearest"});
    }
  });
}
