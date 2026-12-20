// Live and offline notebooks both use these discrete, re-evaluated
// beliefs. A change of winner need not be monotone. Do not interpolate.
import { Confidence, ConfidencePoint, Lesson, cast, index, name, pct } from "./reading";

const short=["停","巨龙","幽灵","梦","猫头鹰","闪电","风雪","火球","药水"];

export function switches(c:Confidence) {
  const starts:number[]=[];
  c.points.forEach((p,i)=>{if(i && p.spell!==c.points[i-1].spell) starts.push(i)});
  return starts;
}

const guess=(p:ConfidencePoint)=>pct(p.probability,2);
const play=(s:number)=>s===8?"喝药":cast(s);

function summary(c:Confidence,edges:number[]) {
  const list=c.points, last=list[list.length-1];
  if (!edges.length) {
    const which=list.find(x=>x.discretion), ordinary=list.find(x=>!x.discretion);
    if (which && ordinary)
      return `${guess(which)} 时我想藏牌才肯${play(last.spell)}。${guess(ordinary)} 时，光比胜算我也这么选。`;
    return `这几次我都选${name(last.spell)}。`;
  }
  if (edges.length>1) {
    const top=list.find(p=>!p.discretion)?.spell;
    if (top!==undefined && list.every(p=>p.values[top]!=null &&
        p.values.every((x,i)=>x===null || i===top || x<p.values[top]!-1e-8))) {
      const other=list.filter(p=>p.spell!==top);
      const choice=other.every(x=>x.spell===other[0].spell)?`选了${name(other[0].spell)}`:"改了主意";
      return `光看胜算，${list.length} 次都是${name(top)}排第一。可为了少给线索，有 ${other.length} 次我${choice}。`;
    }
    const actions=[list[0].spell,...edges.map(i=>list[i].spell)];
    return `换个把握，我居然改了 ${edges.length} 回主意。${actions.map(s=>short[s]).join(" → ")}。`;
  }
  const j=edges[0], left=list[j-1], right=list[j];
  return `${guess(left)} 时我还想${play(left.spell)}，${guess(right)} 时我就${play(right.spell)}啦。`;
}

// Falling confidence can change the live choice even when the same
// action leads on its own merits at every measured belief.
export function guardedChoice(l:Lesson,against?:number) {
  const c=l.analysis?.confidence, s=index(l.action);
  if (!c || c.earlier || s!==c.stone || l.reason!=="plan") return;
  const first=c.points[0];
  if (!first.discretion || first.spell===s || (against!==undefined && first.spell!==against)
      || first.probability+.1>=l.probabilities[s] || !c.points.every(p=>
        p.values[s]!=null && p.values.every((v,i)=>v===null || i===s || v<p.values[s]!-.0001))) return;
  const t=l.analysis!.tests.find(x=>x.kind==="recount" && x.stone===s && x.discretion && x.spell===first.spell);
  if (!t) return;
  const text=`${name(s)}，我有 ${pct(l.probabilities[s],1)} 的把握。降到 ${pct(first.probability,1)}，它的胜算还排第一，可那时我就想${play(first.spell)}藏线索啦。`;
  return {text,t};
}

export function pointResult(l:Lesson,i:number) {
  const c=l.analysis!.confidence!, p=c.points[i], k=p.spell;
  const ranked=p.values.flatMap((v,j)=>v===null?[]:[{j,v}]).sort((x,y)=>y.v-x.v||y.j-x.j);
  const advice=index(l.action);
  const alt=ranked.find(x=>x.j!==k)!;
  const compare=[k,alt.j];
  if (!compare.includes(advice)) compare.push(advice);
  const v=(s:number)=>{
    const f=p.values[s]!;
    let digits=2;
    while (digits<5 && compare.some(j=>Math.abs(p.values[j]!-f)>1e-10 && pct(f,digits)===pct(p.values[j]!,digits))) digits++;
    return pct(f,digits);
  };
  const scores=compare.map(s=>`<span>${name(s)} <b>${v(s)}</b></span>`).join("");
  const hit=p.hit!==undefined && c.stone!==advice ? `${name(advice)}命中 ${pct(p.hit,2)}。`:"";
  const reason=p.discretion ? `${name(alt.j)}胜算更高，可我想少漏点线索，选${name(k)}。` :
    Math.abs(p.values[k]!-alt.v)<1e-9?`两招打平，我选${name(k)}。`:`我选${name(k)}。`;
  return `<div><b>${guess(p)}</b>　${hit}${reason}</div><div class="sample-values"><small>整场胜算</small>${scores}</div>`;
}

export function confidenceView(l:Lesson) {
  const c=l.analysis?.confidence;
  if (!c?.points.length) return "";
  const edges=switches(c);
  const from=c.earlier?"只换这一种的把握，其余牌按现在的猜法搭配。":"从只数牌试到我现在的把握。";
  const what=c.stone===null ? `整手是 ${l.hands[0].stones.join("、")}` :
    c.earlier?`还有一块${name(c.stone)}`:`有${name(c.stone)}`;
  const selected=edges.length?edges[edges.length-1]:c.points.findIndex(x=>x.discretion);
  const current=selected<0?0:selected;
  const buttons=c.points.map((p,i)=>
    `<button type="button" data-confidence="${i}" aria-label="${what}的把握 ${guess(p)}，选${name(p.spell)}"
       aria-pressed="${i===current}"><b>${guess(p)}</b><span>${short[p.spell]}</span></button>`).join("");
  const columns=c.points.length;
  return `<div class="confidence"><h4>${what}，我敢押几成？</h4>
    <p>${summary(c,edges)}</p><div class="sample-list" style="--steps:${columns};--half:${Math.ceil(columns/2)}">${buttons}</div>
    <div class="sample-now" aria-live="polite">${pointResult(l,current)}</div>
    <small>${from}每次都重算后招，点一个数看看。</small></div>`;
}

export function bindConfidence(l:Lesson) {
  const c=l.analysis?.confidence;
  if (!c) return;
  document.querySelector<HTMLElement>(".notebook")?.addEventListener("click",e=>{
    const btn=(e.target as HTMLElement).closest<HTMLButtonElement>("[data-confidence]");
    const root=btn?.closest<HTMLElement>(".confidence");
    if (!btn || !root) return;
    const i=Number(btn.dataset.confidence);
    if (!c.points[i]) return;
    root.querySelectorAll("[data-confidence]").forEach(k=>k.setAttribute("aria-pressed",String(k===btn)));
    root.querySelector<HTMLElement>(".sample-now")!.innerHTML=pointResult(l,i);
  });
}
