// A controlled intervention on one opening's first-miss branches. The
// speech itself stays logged. Each subset changes only the estimated
// reactions in the value model, never a player's policy or cards.
import { Game } from "./table";
import { Lesson, Line, Perspective, name, pct, points, seat } from "./reading";

type Response = {i:number; bit:number; owns:boolean; impact:number; floor:number; prior:number; changed:number};
type Reading = {values:number[]; seats:Response[]; leader?:Response; gain:number; reverse:boolean};
const factorial=[1,1,2,6,24];

export function reactions(g:Game,l:Lesson,x:Line,reverse=false):Reading|undefined {
  const rows=x.branches.filter(b=>b.hit===false && !b.payout);
  const n=g.players.length-1, all=(1<<n)-1;
  if (!rows.length || !rows.every(b=>b.echo?.responses?.length===all+1)) return;
  // Older saved lessons have no reverse evaluations. Never estimate
  // what they would have said by negating or scaling the ordinary score.
  const canFlip=(e:NonNullable<typeof rows[number]["echo"]>)=>e.cues.some(([p,q])=>q<p && p<1);
  if (reverse && (!rows.some(b=>canFlip(b.echo!)) ||
      !rows.every(b=>!canFlip(b.echo!) || b.echo!.reversed?.length===all+1))) return;
  const mass=rows.reduce((w,b)=>w+b.chance,0);
  if (!mass) return;
  const values=Array.from({length:all+1},(_,k)=>x.value+rows.reduce((total,b)=>{
    const e=b.echo!;
    const v=reverse ? e.reversed?.[k]??e.responses![0] : e.responses![k];
    return total+b.chance*(v-b.value);
  },0));
  const gain=values[all]-values[0];
  const seats=Array.from({length:n},(_,j)=>{
    const i=(l.seat+j+1)%(n+1), bit=1<<j;
    let impact=0, floor=Infinity;
    // Exact average change over every order of adding the listener cues.
    for (let mask=0;mask<all;mask++) if (!(mask&bit)) {
      let count=0;
      for (let k=mask;k;k&=k-1) count++;
      const delta=values[mask|bit]-values[mask];
      impact+=delta*factorial[count]*factorial[n-count-1]/factorial[n];
      floor=Math.min(floor,delta);
    }
    let prior=0, changed=0;
    for (const b of rows) {
      const [p,q]=b.echo!.cues[j];
      prior+=p*b.chance/mass;
      changed+=(reverse?Math.min(1,p+p-q):q)*b.chance/mass;
    }
    return {i,bit,owns:!!g.players[i].hand?.includes(x.spell),impact,floor,prior,changed};
  });
  // Name a specific listener in the tutor line only with a robust effect:
  // helps in every subset and is clearly larger than the other effects.
  const [best,second]=seats.slice().sort((a,b)=>b.impact-a.impact);
  const leader=!reverse && best.owns && best.floor>.0001 && best.impact>.001 &&
    best.impact>=gain*.50 && best.impact>2*(second?.impact??0) ? best:undefined;
  return {values,seats,leader,gain,reverse};
}

function reactionResult(r:Perspective,x:Line,data:Reading,mask:number,options:Line[],other:Line) {
  const kept=data.seats.filter(s=>mask&s.bit);
  const who=kept.map(s=>seat(r,s.i)).join("、");
  const label=mask===0 ? "假如谁都不犹豫" : data.reverse ?
    kept.length===data.seats.length ? "假如大家反着想" : `假如只有${who}反着想` :
    kept.length===data.seats.length ? "照我原先的猜法" : `只算${who}的反应`;
  const odds=data.reverse ? kept.filter(s=>s.changed>s.prior+.0005).map(s=>
    `<span>${seat(r,s.i)}　${pct(s.prior,1)} → ${pct(s.changed,1)}</span>`).join("") : "";
  const trial=odds?`<div class="reaction-assumed"><b>假设他们更信手里有${name(x.spell)}</b>${odds}</div>`:"";
  const v=data.values[mask];
  const rival=options.filter(a=>a.spell!==x.spell).sort((a,b)=>b.value-a.value || b.spell-a.spell)[0];
  const gap=(line:Line)=>{
    const d=v-line.value;
    if (Math.abs(d)<1e-8) return `${name(x.spell)}和${name(line.spell)}打平`;
    const [first,last]=d>0 ? [x,line]:[line,x];
    const amount=Math.abs(d)<.00005?"不到 0.01":points(Math.abs(d),2).slice(1);
    return `${name(first.spell)}比${name(last.spell)}高 ${amount} 个百分点`;
  };
  // Keep the pair chosen in the notebook, even if a third spell wins.
  const more=rival.spell!==other.spell;
  const extra=more ? `<div>其他招里最强的是${name(rival.spell)} <b>${pct(rival.value,2)}</b>。${gap(rival)}。</div>`:"";
  return `${trial}<p>${label}。<b>${gap(other)}。</b></p>
    <div>${name(x.spell)} <b>${pct(v,2)}</b>　${name(other.spell)} <b>${pct(other.value,2)}</b></div>${extra}`;
}

export function reactionPanel(r:Perspective,g:Game,l:Lesson,x:Line,other:Line) {
  const data=reactions(g,l,x), options=l.analysis?.lines;
  if (!data || !options || options.length<2 || !data.seats.some(s=>Math.abs(s.impact)>.00005)) return "";
  if (data.seats.some(s=>!g.players[s.i].hand)) return "";
  const all=data.values.length-1;
  const controls=data.seats.map(s=>`<button type="button" data-reaction="${s.bit}" aria-pressed="true">
    ${seat(r,s.i)}　${points(s.impact,2)}</button>`).join("");
  const flip=reactions(g,l,x,true) ?
    `<div class="turn-around"><button type="button" data-reflect aria-pressed="false">换个猜法　他们反倒更敢猜？</button>
      <p hidden>要是他们觉得我在吓人呢？勾上的那几位，原先的把握减了多少，就试着反过来加多少，最多到 100%。</p></div>`:"";
  const noStone=data.seats.some(s=>!s.owns) ? "没拿这块的人，也可能跟着改猜法。" : "";
  const point=data.leader ? `我最在意的是${seat(r,data.leader.i)}。` : "";
  return `<div class="reaction-box" data-reactions="${x.spell}" data-other="${other.spell}">
    <h4>我在赌谁的反应？</h4>
    <p>${point}试试划掉一两个人，就当他们听见我念空，也没动摇。${noStone}</p>
    ${flip}<div class="trial-list">${controls}</div>
    <div class="reaction-result" aria-live="polite">${reactionResult(r,x,data,all,options,other)}</div>
    <small>只改${name(x.spell)}念空后的反应，其他招照旧。按钮记各人按不同顺序加回来时的平均影响，单位是百分点。</small>
  </div>`;
}
export function toggleReaction(btn:HTMLButtonElement,r:Perspective,g:Game,l:Lesson) {
  const root=btn.closest<HTMLElement>("[data-reactions]");
  const options=l.analysis?.lines;
  const x=options?.find(y=>y.spell===Number(root?.dataset.reactions));
  const other=options?.find(y=>y.spell===Number(root?.dataset.other));
  if (!root || !options || !x || !other) return;
  const flip=root.querySelector<HTMLButtonElement>("[data-reflect]");
  const active=flip?.getAttribute("aria-pressed")==="true";
  const reverse=btn===flip ? !active:active;
  const data=reactions(g,l,x,reverse);
  if (!data) return;
  btn.setAttribute("aria-pressed",String(btn.getAttribute("aria-pressed")!=="true"));
  if (btn===flip) {
    flip.textContent=reverse?"↶　换回我原先的猜法":"换个猜法　他们反倒更敢猜？";
    root.querySelector<HTMLElement>(".turn-around p")!.hidden=!reverse;
    for (const s of data.seats) {
      const key=root.querySelector<HTMLButtonElement>(`[data-reaction="${s.bit}"]`)!;
      key.innerHTML=`${seat(r,s.i)}　${points(s.impact,2)}`;
    }
  }
  const mask=Array.from(root.querySelectorAll<HTMLElement>('[data-reaction][aria-pressed="true"]'))
    .reduce((m,k)=>m|Number(k.dataset.reaction),0);
  root.querySelector<HTMLElement>(".reaction-result")!.innerHTML=reactionResult(r,x,data,mask,options,other);
}
