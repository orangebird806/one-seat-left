// Change what the planner knows before it chooses a continuation. These
// effects and the fixed-plan network bars answer two different questions.
import type { Game } from "./table";
import { reactionPanel } from "./reactions";
import { Lesson, Line, Perspective, Signals, name, pct, points, seat } from "./reading";

const READ=1, SPOKEN=2, MISS=4, ALL=READ|SPOKEN|MISS;
const channels = [
  {bit:READ, label:"从别人听来", short:"听别人", off:"手牌只按数牌、自己的试探和补牌来猜。"},
  {bit:SPOKEN, label:"这一声给别人听", short:"说给别人", off:"我当他们没记下这一声。后面接着念的照记。"},
  {bit:MISS, label:"自己念空的标记", short:"记下念空", off:"这声若落空，交棒时擦掉那个叉。扣血、排牌照算。"},
] as const;

// Each term is the mean marginal change in the gap across all 3! orders.
// The raw scores in the eight states precede any separate concealment cost.
export function signalGaps(ledger:Signals,a:number,b:number) {
  const gaps=ledger.states.map(s=>s.values[a]!-s.values[b]!);
  const effects=channels.map(({bit})=>{
    let mean=0;
    for (let k=0;k<=ALL;k++) {
      if (k & bit) continue;
      const w=k===0 || (k|bit)===ALL ? 1/3 : 1/6;
      mean+=w*(gaps[k|bit]-gaps[k]);
    }
    return {bit,delta:mean};
  });
  return {base:gaps[0],effects,full:gaps[ALL]};
}

// For a first miss that passes play on, the network sees both raw
// announcement counts and its estimate of how listeners might react.
// Quoting a guess about a specific listener also requires a visible stone.
export function missEcho(g:Game,l:Lesson,x:Line) {
  const rows=x.branches.flatMap(b=>b.echo && b.hit===false && !b.payout ? [{b,e:b.echo}] : []);
  if (!rows.length) return;
  const n=g.players.length;
  let weight=0, response=0, counts=0, recordFirst=0, withoutResponse=0;
  const cues=Array.from({length:n-1},(_,j)=>({i:(l.seat+j+1)%n,before:0,after:0}));
  for (const {b,e} of rows) {
    weight+=b.chance;
    response+=b.chance*(b.value-e.counts_only+e.response_only-e.quiet)/2;
    counts+=b.chance*(b.value-e.response_only+e.counts_only-e.quiet)/2;
    recordFirst+=b.chance*(e.counts_only-e.quiet);
    withoutResponse+=b.chance*(b.value-e.counts_only);
    cues.forEach((c,j)=>{
      c.before+=b.chance*e.cues[j][0];
      c.after+=b.chance*e.cues[j][1];
    });
  }
  const holders=cues.filter(c=>g.players[c.i].hand?.includes(x.spell))
    .map(c=>({...c,before:c.before/weight,after:c.after/weight}))
    .filter(c=>c.before-c.after>.0005);
  return {weight,response,counts,recordFirst,withoutResponse,holders};
}

function echoView(r:Perspective,g:Game,l:Lesson,x:Line,other:Line) {
  const echo=missEcho(g,l,x);
  if (!echo?.holders.length || Math.abs(echo.response)<.00005) return "";
  const rows=echo.holders.map(c=>`<tr><th>${seat(r,c.i)}</th><td>${pct(c.before,1)}</td><td>${pct(c.after,1)}</td></tr>`).join("");
  const word=name(x.spell);
  const doubt=!l.sequence ? `我猜他们会想，「她要是看见我有${word}，还敢头一个念它？」开局这声，我会多算一次。` :
    "听我敢喊这一声，我猜他们会少信自己手里的那块。";
  return `<details class="my-bet"><summary>要是${word}念空，谁会犹豫？</summary>
    <p>我看得见${word}，拿着它的人却看不见。${doubt}</p>
    <table><thead><tr><th>拿着这块的</th><th>没听见</th><th>听见我念空</th></tr></thead><tbody>${rows}</tbody></table>
    <small>这声有 ${pct(echo.weight,1)} 的机会念空并交给下家。按这个机会折算，先记咒语，胜算变动 ${points(echo.recordFirst,2)} 个百分点。再算他们的反应，变动 ${points(echo.withoutResponse,2)} 个百分点。</small>
    ${reactionPanel(r,g,l,x,other)}
    </details>`;
}

function rerun(data:Signals,a:Line,b:Line,mask:number) {
  const state=data.states[mask];
  const options=[a.spell,b.spell];
  if (!options.includes(state.spell)) options.push(state.spell);
  const scores=options.map(k=>`<span>${name(k)} <b>${pct(state.values[k]!,2)}</b></span>`).join("");
  const ignored=channels.filter(x=>!(mask & x.bit)).map(x=>x.off).join("");
  const best=state.values[state.spell]!;
  const ties=state.values.flatMap((f,i)=>f!==null && Math.abs(f-best)<1e-9 ? [name(i)]:[]);
  const winner=ties.length>1 ? ties.join("、")+"并列第一" : name(state.spell)+"排第一";
  return `<p>${ignored||"三条都照常记。"}<b>单比胜算，${winner}。</b></p><div>${scores}</div>`;
}

// First vs subsequent calls with the current hand reading and personal
// miss flag held fixed. Each corner re-optimizes every continuation.
export function callGaps(data:Signals,a:number,b:number) {
  if (!data.sequence) return;
  const {quiet,first}=data.sequence;
  const states=[quiet,first,data.states[ALL^SPOKEN],data.states[ALL]];
  const gaps=states.map(k=>k.values[a]!-k.values[b]!);
  const [none,front,tail,both]=gaps;
  const early=(front-none+both-tail)/2, late=(tail-none+both-front)/2;
  return {states,gaps,early,late,none,front,tail,both};
}

function hearing(data:Signals,a:Line,b:Line) {
  const q=callGaps(data,a.spell,b.spell);
  if (!q) return "";
  const changed=[a,b].some(x=>[0,1].some(i=>Math.abs(q.states[i].values[x.spell]!-
    q.states[i+2].values[x.spell]!)>.00005));
  if (!changed) return "";
  const rows=["都没记","只记第一声","只记后面的","每一声都记"].map((label,i)=>{
    const state=q.states[i];
    const lead=Math.abs(q.gaps[i])>.00005?(q.gaps[i]>0?a:b):undefined;
    const cells=[a,b].map(x=>`<td class="${x===lead?"ahead":""}">${pct(state.values[x.spell]!,2)}</td>`).join("");
    return `<tr><th>${label}</th>${cells}</tr>`;
  }).join("");
  const part=(x:number)=>{
    if (Math.abs(x)<.00005) return "几乎没拉开差距";
    return `给${name(x>0?a.spell:b.spell)}添了 ${points(Math.abs(x),2).slice(1)} 个百分点的优势`;
  };
  return `<details class="heard-turn"><summary>第一声和后面几声，哪边更要紧？</summary>
    <p>我让他们只记这回合接下来的一部分咒语。手牌照原样猜，血量和石头照算，每次都重选后招。</p>
    <table><thead><tr><th>他们记下</th><th>${name(a.spell)}</th><th>${name(b.spell)}</th></tr></thead><tbody>${rows}</tbody></table>
    <small>轮流先记一边，再取平均。第一声${part(q.early)}，后面的咒语${part(q.late)}。</small>
    </details>`;
}

export function signalView(r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  const data=l.analysis?.signals;
  if (!data) return "";
  const {base,effects,full}=signalGaps(data,a.spell,b.spell);
  const entries=[...channels.map((x,i)=>({...x,delta:effects[i].delta})),
    {bit:0,label:"其余差距",delta:base}];
  const scale=Math.max(.000001,...entries.map(x=>Math.abs(x.delta)));
  const bars=entries.map(x=>{
    const value=x.bit===READ && !data.can_read ? "—" : points(x.delta,2);
    return `<li data-part="${x.bit}" class="${x.delta<0?"minus":x.delta>0?"plus":""}">
      <span>${x.label}</span><span class="shift-bar"><i style="width:${Math.abs(x.delta)/scale*50}%"></i></span>
      <b>${value}</b></li>`;
  }).join("");
  const controls=channels.map(x=>`<button type="button" data-signal="${x.bit}" aria-pressed="true"
    ${x.bit===READ && !data.can_read?"disabled":""}>${x.short}</button>`).join("");
  const total=Math.abs(full)<1e-9?"两招打平":`${name(full>0?a.spell:b.spell)}领先 ${points(Math.abs(full),2).slice(1)} 个百分点`;
  const start=!l.sequence && data.can_read ? "还没人开口，听来的这笔是零。" : !data.can_read ? "这一手没法单独算听来的线索。" : "";
  return `<details class="fold factors signals"><summary>谁给谁留了线索？</summary>
    <div class="balance"><span>← 偏向${name(b.spell)}</span><span>偏向${name(a.spell)} →</span></div>
    <ul>${bars}</ul><p>${start}合起来，${total}。</p>
    <small>三条线索按各种顺序放回去，每回都重想后招。上面记的是平均能拉开多少个百分点。</small>
    <div class="signal-controls"><h4>划掉几笔，再想一遍</h4>
      <div class="trial-list">${controls}</div>
      <div class="signal-state" aria-live="polite">${rerun(data,a,b,ALL)}</div>
    </div>${hearing(data,a,b)}${echoView(r,g,l,a,b)}${echoView(r,g,l,b,a)}
  </details>`;
}

export function switchSignal(btn:HTMLButtonElement,view:HTMLElement,l:Lesson,a:Line,b:Line) {
  const data=l.analysis?.signals;
  if (!data || btn.disabled) return;
  btn.setAttribute("aria-pressed",String(btn.getAttribute("aria-pressed")!=="true"));
  const mask=Array.from(view.querySelectorAll<HTMLElement>('[data-signal][aria-pressed="true"]'))
    .reduce((m,el)=>m|Number(el.dataset.signal),0);
  view.querySelector<HTMLElement>(".signal-state")!.innerHTML=rerun(data,a,b,mask);
}
