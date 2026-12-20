// This head-to-head comparison has its own pair of baseline estimates.
// Never subtract its result from a tree-search value in the main duel.
import type { Game } from "./table";
import { Lesson, Misdirection, cast, index, name, pct, points } from "./reading";

type Offer=Required<Misdirection>;
function complete(t:Misdirection): t is Offer {
  return t.weights?.length===3 && t.checks?.length===5 && t.margin!==undefined &&
    t.ordinary!==undefined && t.expected!==undefined && !!t.winning_rolls && t.trust_change!==undefined &&
    t.guard_change!==undefined && t.ignore_change!==undefined;
}

const cases=["当真","防着我","没在听"];
const pp=(n:number)=>Math.abs(n)<.00005?"不到 0.01":String(+(100*Math.abs(n)).toFixed(2));
const relative=(n:number)=>Math.abs(n)<1e-10?"打平":`${n>0?"多":"少"} ${pp(n)} 个百分点`;

function reason(d:Offer) {
  const [gain,guard,payoff,signal,hesitate]=d.checks;
  if (d.trust_change>.00005 && !payoff && d.guard_change<-.00005)
    return `下家当真，我也只赚 ${pp(d.trust_change)} 个百分点。要是防着我，反倒赔 ${pp(d.guard_change)} 个。`;
  if (!payoff) return d.trust_change<0?"哪怕下家当真，我也吃亏。":"哪怕下家当真，这点好处也不够我冒险。";
  if (!guard) return `要是下家防着我，就得赔 ${pp(d.guard_change)} 个百分点。太贵了。`;
  if (!hesitate || !signal) return "我怕下家听了，照样敢念。";
  if (!gain) return d.expected>=d.ordinary?"能占点便宜。可差得这么少，我舍不得这几滴血。":
    `算上他不信的机会，我还得赔 ${pp(d.ordinary-d.expected)} 个百分点。`;
  return "我想试试这一声。";
}

// Reweight only the three responses that were actually evaluated. Hold
// the guard-to-ignore ratio, each conditional effect and the buffer fixed.
export function mixResponses(d:Misdirection,trust:number) {
  if (!complete(d)) return;
  const [,guard,ignore]=d.weights;
  if (guard+ignore<=0 || trust<0 || trust>1) return;
  const rest=(1-trust)/(guard+ignore);
  const weights=[trust,guard*rest,ignore*rest];
  const mix=(v:number[])=>weights.reduce((s,w,i)=>s+w*v[i],0);
  const gain=mix([d.trust_change,d.guard_change,d.ignore_change]);
  const reply=mix(d.replies);
  const passes=d.checks.slice(1).every(Boolean);
  return {weights,gain,reply,passes,enough:gain>d.margin && passes};
}

function outcome(d:Offer,t:number) {
  const q=mixResponses(d,t)!;
  const label=q.enough?"这笔账，值得我赌。":q.gain<0?"我才不赔这几滴血。":
    q.gain<=d.margin?"省下这几滴血吧，赚头还不够。":"我还不肯赌。";
  return `<p>我估下家跟念的机会是 <b>${pct(q.reply,1)}</b>。比起${cast(d.normal)}，故意念空的整场胜算${relative(q.gain)}。<b>${label}</b></p>`;
}

function weighting(d:Offer) {
  const start=d.weights[0];
  const snap=Math.round(start*1000);
  return `<div class="dragon-weigh">
    <h4>换你猜，下家有几成可能当真？</h4>
    <div class="dragon-range"><input type="range" min="0" max="1000" value="${snap}" data-trust
      aria-label="下家把我这声当真的可能" aria-valuetext="${pct(start,1)}">
      <output>${pct(start,1)}</output><button type="button" data-reset-trust>还原</button></div>
    <div class="dragon-choice" aria-live="polite">${outcome(d,start)}</div>
    <small>只调当真的机会。其余两种照原比例分，每种反应的得失照旧。这手的好处得超过 ${pp(d.margin)} 个百分点，我才考虑冒险。</small>
    </div>`;
}

export function stakes(g:Game,l:Lesson,d:Misdirection,declined=false) {
  const {normal,replies,winning_rolls:rolls}=d;
  const value=(k:number)=>l.estimates.find(e=>index(e.action)===k)!.value;
  const next=g.players[(l.seat+1)%g.players.length];
  const gain=3+next.secret_count;
  const faces=(list:number[])=>list.length===3?"任意":list.join("、")||"没有";
  const rows=rolls?.map(list=>`<td>${faces(list)}</td>`).join("");
  const why=rows?`<details class="dragon-dice"><summary>要是下家跟着念了呢？</summary>
    <p>下家有 ${next.score} 分。要是靠这条龙拿下本轮，就再得 ${gain} 分。咱们先赔几滴血，得看第一颗骰子。</p>
    <table><thead><tr><th>咱们先赔</th><th>1 滴</th><th>2 滴</th><th>3 滴</th></tr></thead>
      <tbody><tr><th>他掷几点独赢</th>${rows}</tr></tbody></table></details>`:"";
  const effects=[d.trust_change,d.guard_change,d.ignore_change];
  const effect=effects.every(v=>v!==undefined) ?
    `<tr><th>咱们的得失</th>${effects.map(v=>`<td>${points(v!,2)}</td>`).join("")}</tr>`:"";
  const weights=d.weights ? `<tr><th>我给的比重</th>${d.weights.map(v=>`<td>${pct(v,1)}</td>`).join("")}</tr>`:"";
  const top=declined && complete(d)?`<p class="dragon-why">${reason(d)}</p>`:"";
  const label=declined?"我把这两招单独比了一遍":"我赌他会迟疑";
  const estimate=declined?"下面的常规推演里，胜算会有些不同。这里两招都按下家的三种反应重新算。":"";
  return `<div class="${declined?"refused-offer":"feint-note"} dragon">
    ${top}<h3>${label}</h3>
    <div class="dragon-pair"><span>${name(normal)} <b>${pct(d.ordinary??value(normal),2)}</b></span>
      <span>故意念空 <b>${pct(d.expected??value(1),2)}</b></span></div>
    <p>两招的整场胜算。${estimate}</p>
    <table><thead><tr><th>听我念空</th>${cases.map(x=>`<th>${x}</th>`).join("")}</tr></thead>
      <tbody>${weights}<tr><th>我猜会跟念</th>${replies.map(p=>`<td>${pct(p,1)}</td>`).join("")}</tr>${effect}</tbody></table>
    ${effect?`<p>最后一行跟照常${cast(normal)}比，记的是咱们整场胜算能涨跌几个百分点。</p>`:""}
    ${complete(d)?weighting(d):""}${why}</div>`;
}

export function declined(g:Game,l:Lesson) {
  const d=l.analysis?.declined;
  if (!d || !complete(d)) return "";
  return `<details class="dragon-declined"><summary>下家手里的古代巨龙，要不要先喊一声？</summary>
    ${stakes(g,l,d,true)}</details>`;
}

export function bindDragon(l:Lesson,attempt?:number) {
  const d=l.analysis?.misdirection??l.analysis?.declined;
  if (!d || !complete(d)) return;
  const panel=document.querySelector<HTMLDetailsElement>(".notebook .dragon-declined");
  if (attempt===1 && panel) panel.open=true;
  const root=document.querySelector<HTMLElement>(".notebook .dragon-weigh");
  if (!root) return;
  const btn=root.querySelector<HTMLButtonElement>("[data-reset-trust]")!;
  const field=root.querySelector<HTMLInputElement>("[data-trust]")!;
  const initial=d.weights[0];
  const sync=()=>{
    const step=Number(field.value);
    const t=step===Math.round(1000*initial)?initial:step/1000;
    root.querySelector("output")!.textContent=pct(t,1);
    field.setAttribute("aria-valuetext",pct(t,1));
    root.querySelector<HTMLElement>(".dragon-choice")!.innerHTML=outcome(d,t);
  };
  field.addEventListener("input",sync);
  btn.addEventListener("click",()=>{field.value=field.defaultValue;sync()});
}
