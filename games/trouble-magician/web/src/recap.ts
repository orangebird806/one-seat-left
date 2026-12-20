// A short list from just this student's own pre-decision estimates. No
// outcome, result, later move, or true hand is an input to the selection.
import { Action } from "./table";
import { index, name, pct, points } from "./reading";
import type { Review } from "./lesson";
import { portrait } from "./cast";
import { prompt } from "./quiz";

type Thought = {action:Action; hit:number|null; value:number|null};
type Entry = {
  number:number; round:number; hp:number; score:number; hand_count:number;
  can_stop:boolean; played:Thought; advice:Thought;
};
export type Recap = {seat:number; revision:number; entries:Entry[]};
type Pick = {row:Entry; label:string};
const same=(x:Entry)=>index(x.played.action)===index(x.advice.action);
const stop=(x:Entry)=>x.played.action.type==="stop" || x.advice.action.type==="stop";
function gap(x:Entry) {
  const a=x.advice.value,b=x.played.value;
  // Stop has a score but no hit rate. Keep a definite miscast and a
  // forecast from a separate bluff comparison out of ordinary rankings.
  return a===null || b===null || x.advice.hit===0 || x.played.hit===0 ? null:a-b;
}

export function highlights(entries:Entry[]) {
  const result:Pick[]=[];
  const choose=(candidates:Entry[],label:string)=>{
    if (result.length>=3) return;
    const x=candidates.find(z=>result.every(p=>p.row!==z));
    if (x) result.push({row:x,label});
  };
  const other=entries.filter(x=>!same(x));
  const measured=other.filter(x=>gap(x) !== null);
  const bets=measured.filter(x=>gap(x)! >= .005)
    .sort((a,b)=>gap(b)!-gap(a)! || b.number-a.number);
  choose(bets,"我这招领先最多");
  choose(other.filter(x=>x.played.hit===0 || x.advice.hit===0),"手里没有，也念？");
  choose(bets.filter(stop),"继续还是收手");
  choose(measured.filter(x=>gap(x)! < -.00005),"你的招，单比胜算还高些");
  choose(bets.filter(x=>!stop(x) && x.played.hit!>x.advice.hit!+.12),"你选的更容易念中");
  choose(entries.filter(x=>same(x) && x.played.hit!==null && x.played.hit>0 && x.played.hit<.5)
    .sort((a,b)=>a.played.hit!-b.played.hit!),"咱们都敢押这一声");
  choose(bets.filter(x=>x.hp<=2),"只剩一两滴血");
  choose(bets.filter(x=>x.score>=5),"眼看就要到八分");
  choose(bets,"换一招再比比");
  choose(measured.filter(x=>Math.abs(gap(x)!)<.005),"胜算很接近");
  choose(other,"你和我想得不一样");
  const recent=entries.slice().reverse();
  choose(recent.filter(x=>x.hp===1),"最后一滴血");
  choose(recent.filter(x=>x.hand_count===1),"最后一块");
  choose(recent.filter(x=>x.can_stop),"这一手能收手");
  choose(recent,"翻回这一手");
  return result;
}

function card(row:Entry,expose:boolean,label?:string) {
  const {number,round,hp,score,hand_count,played,advice}=row;
  const delta=gap(row);
  const word=(x:Thought)=>name(index(x.action))+(x.value!==null && delta!==null?`　${pct(x.value,2)}`:"");
  const edge=delta!==null && Math.abs(delta)>.00005?
    `相差 ${points(Math.abs(delta),2).slice(1)} 个百分点`:"";
  const answer=!expose?"":`<div class="recap-twins">
    ${same(row)?`<span>咱们都选 <b>${word(played)}</b></span>`:
      `<span>你选了 <b>${word(played)}</b></span><span>我会选 <b>${word(advice)}</b></span>`}
    ${edge?`<small>${edge}</small>`:""}</div>`;
  return `<li data-recap-number="${number}">
    <div class="recap-event"><b>第 ${number} 手</b><span>第 ${round} 轮　${hp} 血　${score} 分　手里 ${hand_count} 块</span>
      ${expose && label?`<em>${label}</em>`:""}</div>
    ${answer}
    <div class="recap-actions">
      <button type="button" data-quiz="${number}">重选一遍</button>
      <button type="button" data-open-turn="${number}">看笔记 ↗</button>
    </div></li>`;
}

export function recapPage(report:Recap,expose:boolean) {
  const rows=report.entries, picked=highlights(rows);
  const matched=rows.filter(same).length;
  const first=picked.map(({row,label})=>card(row,expose,label)).join("");
  const later=rows.filter(row=>picked.every(p=>p.row!==row)).reverse();
  const agreement=matched===rows.length ? "咱们每一手都想到一块儿啦。" :
    matched ? `有 ${matched} 手咱们想得一样。` : "咱们想的招还真不一样呢。";
  const text=expose?`${agreement}数字是当时的整场胜算，两招都算过才摆在一起。`:
    `我圈了 ${picked.length} 手。咱们把骰子收回去，忘掉后面发生的事，再选一遍？`;
  return `<section class="recap">
    <div class="recap-header">${portrait("guide","",false)}<div>
      <div class="eyebrow">白昼课堂　·　共 ${rows.length} 手</div>
      <h2>弦钥的课后小笺</h2><p>${text}</p>
    </div></div>
    <div class="recap-switch"><h3>我圈的题</h3>
      <button type="button" data-recap-reveal aria-pressed="${expose}">${expose?"收起对照":"看看你和我的选择"}</button></div>
    <ul class="recap-picks">${first}</ul>
    ${later.length?`<details class="recap-more"><summary>其余 ${later.length} 手</summary>
      <ul>${later.map(row=>card(row,expose)).join("")}</ul></details>`:""}
    <small class="recap-foot">每一手都回到你开口前。重选只写在这张纸上。</small></section>`;
}

export function quizPage(review:Review) {
  const {game,lesson,trail}=review;
  const g={...game,events:trail??game.events};
  // Include every legal answer even if the belief excludes it.
  const choices=game.legal_actions.map(index).sort((a,b)=>(a||9)-(b||9));
  const title=`第 ${game.sequence+1} 手，再来一次`;
  return `<section class="redo-question">
    ${prompt({game:g,lesson,choices},title,"刚才咱们选了什么，先不说。这次你想怎么念？")}
    <button type="button" class="text-btn" data-skip-quiz>直接看笔记 ↗</button></section>`;
}

export const returnToRecap=`<div class="recap-return"><button type="button" data-modal="recap">← 回到课后小笺</button></div>`;
