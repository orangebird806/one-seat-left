// A separate, end-of-round exercise. Only the student's already revealed
// final stones and the public log are needed. No inference from opponents'
// intentions, no historical hidden hands and no dependence on tutor scores.
import type { Game } from "./table";
import { givenHand } from "./rack";
import { Lesson, index, name, pct } from "./reading";

type Event=Game["events"][number];
type Step={number:number; e:Event; draw:number; size:number};
const key=(faces:number[])=>faces.slice().sort().join("");
const list=(h:string)=>h.split("").join("、")||"空手";
const count=(h:string,k:number)=>h.split(String(k)).length-1;

// Compute the public refill sizes forward, including everyone else's
// consumption of the remaining deck. A fatal miscast never refills.
function round(end:Game,i:number) {
  const me=end.players[i];
  if (!end.result || !["finished","round_end"].includes(end.phase) || i!==end.viewer ||
      !me?.hand || me.hand.length!==me.hand_count) return;
  const log=end.events.filter(e=>e.round===end.round);
  if (log[0]?.kind!=="round_start" || log.at(-1)?.kind!=="round_end") return;
  const actions=log.slice(1,-1);
  const start=end.sequence-actions.length;
  const sizes=end.players.map(()=>5);
  let deck=end.deck_count+actions.filter(e=>e.kind==="cast").length+
    end.players.reduce((v,p)=>v+p.hand_count-5,0);
  const moves:Step[]=[];
  for (const [j,e] of actions.entries()) {
    if (e.kind==="take_secret") continue;
    const size=sizes[e.player];
    let draw=0;
    if (e.kind==="cast") sizes[e.player]--;
    else if (e.kind==="stop" || e.kind==="miscast") {
      if (j+1<actions.length) {
        draw=Math.min(5-size,deck);
        deck-=draw;
        sizes[e.player]+=draw;
      }
    } else return;
    if (e.player===i) moves.push({number:start+1+j,e,draw,size});
  }
  if (deck!==end.deck_count || end.players.some((p,j)=>p.hand_count!==sizes[j])) return;
  return {endHand:key(me.hand),moves};
}

// The multiset made up of the initial five and every refill of this
// player is fixed: all successful casts plus the final hand. Each reverse
// path merely assigns those stones to different draw times, so no draws
// or private stones of another player ever need to be reconstructed.
function remove(h:string,n:number):Set<string> {
  let hands=new Set([h]);
  for (let j=0;j<n;j++) {
    const prior=new Set<string>();
    for (const x of hands) for (let a=0;a<x.length;a++) {
      if (a===0 || x[a]!==x[a-1]) prior.add(x.slice(0,a)+x.slice(a+1));
    }
    hands=prior;
  }
  return hands;
}

export function reconstruct(end:Game,seat:number,number:number) {
  const facts=round(end,seat);
  if (!facts) return;
  const {endHand,moves}=facts;
  const at=moves.findIndex(x=>x.number===number);
  if (at<0) return;
  const links:Map<string,string[]>[]=[];
  let possible=new Set([endHand]);
  for (let j=moves.length-1;j>=0;j--) {
    const {draw,size,e}=moves[j];
    const edges=new Map<string,string[]>();
    for (const after of possible) {
      const candidates=e.kind==="cast" ? [key([...after.split("").map(Number),e.spell!])] : remove(after,draw);
      for (const before of candidates) {
        if (before.length!==size || e.kind==="miscast" && before.includes(String(e.spell))) continue;
        if (!edges.has(before)) edges.set(before,[]);
        edges.get(before)!.push(after);
      }
    }
    if (j<at) links.push(edges);
    possible=new Set(edges.keys());
    if (!possible.size) return;
  }
  // A hypothesis compatible with the suffix may still violate a miss
  // before this move. Keep only paths that reach the initial deal.
  for (const edges of links.reverse()) {
    const after=new Set<string>();
    for (const h of possible) for (const x of edges.get(h)!) after.add(x);
    possible=after;
  }
  const rest=moves.slice(at);
  const hits=rest.filter(x=>x.e.kind==="cast").map(x=>x.e.spell!);
  return {possible,hits,endHand,draws:rest.reduce((n,m)=>n+m.draw,0),first:moves[at]};
}

function findings(l:Lesson,hands:string[],played:number,retry?:number) {
  const pick=index(l.action);
  const rows=Array.from({length:8},(_,j)=>{
    const k=j+1, counts=hands.map(h=>count(h,k));
    const lo=Math.min(...counts), hi=Math.max(...counts);
    const before=l.physical[k], p=l.probabilities[k];
    const result=lo>0 ? lo===hi ? `有 ${lo} 块` : `至少 ${lo} 块` : hi===0?"没有":"还不确定";
    // For an individual position show the largest *verifiable* surprise.
    const surprise=lo>0?1-p:hi===0?p:-1;
    return {k,lo,hi,before,p,result,surprise};
  });
  const top=rows.slice().sort((a,b)=>b.surprise-a.surprise)[0];
  const focus=[...new Set([played,retry??0,pick,top.surprise>.15?top.k:0])].filter(Boolean);
  if (!focus.length && top.surprise>=0) focus.push(top.k);
  const interesting=focus.map(k=>rows[k-1]);
  if (!interesting.length) return "";
  const line=interesting.map(t=>`<tr><th>${name(t.k)}</th><td>${pct(t.before,1)}</td><td>${pct(t.p,1)}</td>
    <td>${t.result}</td></tr>`).join("");
  return `<table><thead><tr><th>那时手里</th><th>只数牌</th><th>我猜有</th><th>翻牌后核对</th></tr></thead><tbody>${line}</tbody></table>`;
}

// A hindsight exercise, never a new policy query. No real die roll,
// refill, later owl face or later action is passed into the forecast.
export function withStones(l:Lesson,hand:string,played:number,retry?:number) {
  const stones=hand.split("").map(Number);
  const pick=index(l.action);
  function outcome(k:number) {
    if (!k) return "交给下家";
    if (!stones.includes(k)) return "第一声就念空";
    const line=l.analysis?.lines.find(x=>x.spell===k);
    const plan=line && givenHand(l,line,{stones});
    if (!plan) return "第一声能中";
    if (plan.miss) return `第 ${plan.miss.step} 声${name(plan.miss.spell)}念空`;
    if (plan.clear>=1-1e-12) return "一路念到清空";
    if (plan.strike>=1-1e-12) return "能击倒对手";
    if (plan.take>=1-1e-12) return "能拿下本轮";
    return plan.take<=1e-12 ? "能中，没算到当场收尾的路" : `拿下本轮 ${pct(plan.take,1)}`;
  }
  const choices=[pick,played];
  if (retry!==undefined) choices.push(retry);
  const rows=[...new Set(choices)].map(k=>{
    const who=[pick===k?"我建议":"",played===k?"你当时选":"",retry===k?"这次选":""].filter(Boolean);
    return `<tr><th>${who.join(" · ")}</th><td>${name(k)}</td><td>${outcome(k)}</td></tr>`;
  });
  return `<b>手里是 ${list(hand)}，按当时的打算……</b>
    <table><tbody>${rows.join("")}</tbody></table>
    <small>只定下手牌。骰点和翻到的秘密石照开口前的算法，下一声也照原计划接。</small>`;
}

export function bindAnswers(l:Lesson,played:number,retry?:number) {
  const panel=document.querySelector<HTMLElement>(".answer-hands");
  if (!panel) return;
  const result=panel.querySelector<HTMLElement>(".answer-plan")!;
  const buttons=panel.querySelectorAll<HTMLButtonElement>("[data-check-hand]");
  for (const btn of buttons) btn.onclick=()=>{
    for (const item of buttons) item.setAttribute("aria-pressed",String(item===btn));
    result.innerHTML=withStones(l,btn.dataset.checkHand!,played,retry);
  };
}

// Kept outside the notebook and the quiz. Nothing here enters the room,
// the pre-decision observation export, the shelf or another recommendation.
export function answerSheet(end:Game|null,g:Game,l:Lesson,played:number,retry?:number) {
  if (!end || end.round!==g.round || g.viewer!==l.seat || g.turn!==l.seat ||
      g.sequence!==l.sequence || g.phase!=="playing" || g.players[l.seat].hand!==null) return "";
  const check=reconstruct(end,l.seat,g.sequence+1);
  if (!check || check.first.size!==g.players[l.seat].hand_count ||
      (check.first.e.kind==="stop"?0:check.first.e.spell)!==played) return "";
  const {possible,hits,endHand,draws}=check;
  const hands=[...possible].sort(), exact=hands.length===1;
  const label=exact?`${list(hands[0])}`:`还剩 ${hands.length} 种可能`;
  const guessed=l.hands.map(h=>possible.has(key(h.stones)));
  const phrase=exact ? guessed[0]?"嘿，我最看好的那手猜中了。":
      guessed.some(Boolean)?"猜到了，可惜没排在第一。":"这手，我没猜到。" :
      guessed[0]?"我最看好的那手还说得通。":"我最看好的那手，可以划掉啦。";
  const words=l.hands.map((h,j)=>`<li class="${guessed[j]?"kept":""}">
    <span>${h.stones.join("、")}</span><span>${pct(h.probability,2)}</span>
    <b>${guessed[j]?exact?"猜中":"可能":"排除"}</b></li>`).join("");
  const proof=`轮末亮牌是${list(endHand)}。${hits.length?`从这手起，念中的 ${hits.join("、")} 得放回去。`:"从这手起没再念中。"}`+
    (draws?`其间补过 ${draws} 块。把可能补进来的石头逐次拿掉，再核对每次念空的记录。`:"其间没再补牌。");
  const extra=exact ? `<section class="answer-plan">${withStones(l,hands[0],played,retry)}</section>` :
    `<details class="answer-hands"><summary>看看余下的 ${hands.length} 种 · 挑一手试试</summary>
      <div>${hands.map(h=>`<button type="button" data-check-hand="${h}" aria-pressed="false">${list(h)}</button>`).join("")}</div>
      <section class="answer-plan" aria-live="polite">选一手牌，看看当时的打算能走到哪儿。</section>
    </details>`;
  return `<details class="answer-sheet">
    <summary>翻牌对答案　·　这手我猜对了吗？</summary>
    <div class="answer-title"><b>第 ${g.sequence+1} 手前　${label}</b><span>${phrase}</span></div>
    <p>${proof}</p>${extra}
    ${findings(l,hands,played,retry)}
    <ul>${words}</ul>
  </details>`;
}
