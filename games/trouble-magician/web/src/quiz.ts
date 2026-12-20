// The offline questions and the private in-room retries use the same
// layout. Neither displays the previous answer or the recommendation.
import { portrait } from "./cast";
import type { Exercise } from "./shelf";
import { Lesson, Perspective, full, name, pct, seat } from "./reading";
import { Game, spells } from "./table";

export function perspective(g:Game):Perspective {
  const n=g.players.length;
  const labels=n===2 ? ["你","对手"] : n===3 ? ["你","下家","上家"] :
    n===4 ? ["你","下家","对家","上家"] : ["你","下家","下下家","上上家","上家"];
  return {seat:g.turn, seats:g.players.map((_,i)=>({name:labels[(i+n-g.turn)%n]}))};
}

function stones(faces:(number|null)[]) {
  return faces.map(s=>s===null ? '<span class="unknown" aria-label="未知">?</span>' :
    `<span style="--tone:${spells[s-1].color}" title="${name(s)}">${s}</span>`).join("");
}

export function board(g:Game,r:Perspective) {
  const n=g.players.length;
  const self=g.players[g.turn];
  const order=g.players.map((_,k)=>(k+g.turn)%n);
  const rows=order.map(i=>{
    const p=g.players[i];
    return `<tr><th>${seat(r,i)}</th>
      <td class="${p.hp===1?"last-hp":""}">${p.hp}<span aria-hidden="true"> ♥</span></td>
      <td>${p.score}</td><td>${p.secret_count||"—"}</td>
      <td><span class="p-stones">${stones(p.hand??Array(p.hand_count).fill(null))}</span></td></tr>`;
  }).join("");
  const secrets=self.secrets?.length ? `<span>你藏着的秘密石　${self.secrets.map(name).join("、")}</span>`:"";
  const actions=g.events.map((e,i)=>{
    const move=e.kind==="stop"?"收手":e.kind==="take_secret"?"取走一块秘密石":
      (e.kind==="miscast"?"念空":"念中")+name(e.spell!);
    return `<li><span>第 ${g.sequence-g.events.length+i+1} 手</span><b>${seat(r,e.player)}</b>
      <span>${move}${e.die?` · 掷出 ${e.die}`:""}</span></li>`;
  });
  const counts=spells.map((s,j)=>`<li><span>${j+1} · ${s.name}</span>
    <b>${g.board[j+1]} / ${j+1}</b></li>`).join("");
  return `<section class="p-board">
    <table><thead><tr><th>座次 ↓</th><th>生命</th><th>累计分</th><th>秘密石</th><th>手牌</th></tr></thead><tbody>${rows}</tbody></table>
    <div class="p-pool">${secrets}<span>牌堆 ${g.deck_count} 块　待翻 ${g.secret_slots.length} 块</span></div>
    <details class="p-record"><summary>看公开牌和本轮经过</summary>
      <div class="p-log"><div><h3>公开数量 / 总数</h3><ul>${counts}</ul></div>
        <div><h3>最近的动作在上面</h3>${actions.length ? `<ol reversed>${actions.reverse().join("")}</ol>` : "还没人开口。"}</div></div>
    </details>
  </section>`;
}

export type Question=Omit<Exercise,"lesson"> & {lesson:Pick<Lesson,"physical">};
export function prompt(page:Question,title:string,question:string,modeLink="",allMoves=false) {
  const {game:g,lesson:l,choices}=page;
  const buttons=choices.map(k=>{
    const effect=k ? (g.players.length===2 && [5,6,7].includes(k) ? "对手失去 1 血" :
      k===7 ? "上家失去 1 血" : k===6 ? "下家失去 1 血" : spells[k-1].short) : `补 ${Math.min(g.deck_count,5-g.players[g.turn].hand_count)} 块，换下家`;
    return `<button type="button" data-attempt="${k}" style="--tone:${k?spells[k-1].color:"#dfb774"}">
      <strong>${full(k)}</strong><span>${effect}</span></button>`;
  }).join("");
  const counts=choices.filter(Boolean).map(s=>`<b>${name(s)}　${pct(l.physical[s],1)}</b>`).join("");
  return `<div class="p-invitation">${portrait("guide","",false)}
    <div><small>第 ${g.round} 轮 · ${g.sequence?`第 ${g.sequence} 手后`:"开局"}</small>
    <h1>${title}</h1><p>${question}</p></div></div>
    ${board(g,perspective(g))}
    <section class="p-try">
      <div class="p-tag"><div>轮到你啦 <span>${g.minimum===1 ? (allMoves?"任选一声":"从这几招里挑一声") : `接着念得从 ${g.minimum} 号起`}</span></div>${modeLink}</div>
      <div class="p-choices ${choices.length>=4?"many":""}">${buttons}</div>
      <details class="p-record"><summary>只数牌，能猜到多少？</summary>
        <div class="p-odds">${counts}</div>
        <p>光数石头，算上你自己的试探和补牌。我还没把他们的咒语算进去。</p>
      </details>
    </section>`;
}
