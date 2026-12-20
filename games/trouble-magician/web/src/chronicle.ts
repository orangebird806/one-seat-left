// Public events only. The display log is a suffix of play and may start
// mid-round. Count backwards: round_end is a marker on the preceding move,
// round_start consumes a next_round action except for the initial deal.
import { Game, Room, esc, spells } from "./table";

type Entry=Game["events"][number];
export function numbered(g:Pick<Game,"sequence"|"events">) {
  let k=g.sequence;
  return g.events.slice().reverse().map(e=>{
    const number=e.kind==="round_end" || e.kind==="round_start" && e.round===1 ? null : k--;
    return {e,number};
  });
}

export function publicMove(e:Entry) {
  if (e.kind==="round_start") return "新一轮开始，魔法石已重新分发";
  if (e.kind==="round_end") return "本轮结束，分数已结算";
  if (e.kind==="take_secret") return "收取一块秘密石";
  if (e.kind==="stop") return "收手";
  const k=e.spell!;
  return `${e.kind==="cast"?"念中":"念空"} ${k} · ${spells[k-1].name}`;
}

function word(r:Room,e:Entry) {
  const mark=e.kind==="round_start" || e.kind==="round_end";
  const player=mark?"":esc(r.seats[e.player]?.name || "魔法师")+" ";
  const die=e.die?` <b class="die" aria-label="骰点 ${e.die}">⚄ ${e.die}</b>`:"";
  return player+publicMove(e)+die;
}

export function sideEvents(r:Room,g:Game) {
  return `<div class="event-list">${numbered(g).map(({e,number})=>
    `<div class="event ${e.kind==="miscast"?"miss":""}"><span class="event-dot"></span><p><small>第 ${e.round} 轮${number?`　·　第 ${number} 手`:""}</small>${word(r,e)}</p></div>`).join("")}</div>`;
}

export function archive(r:Room,g:Game) {
  const rounds=[...new Set(g.events.map(e=>e.round))].reverse();
  return `<div class="chronicle">
    <div class="eyebrow">公开记录　·　${g.sequence?`截至第 ${g.sequence} 手`:"开局"}</div>
    <h2>星塔记事</h2>
    <div class="history-choices">
      <select data-round aria-label="按轮次查看">
        ${rounds.map(k=>`<option value="${k}">第 ${k} 轮</option>`).join("")}
        <option value="0">全部轮次</option>
      </select>
      <select data-actor aria-label="按座位查看">
        <option value="-1">全部座位</option>
        ${r.seats.map((s,i)=>`<option value="${i}">${i+1} · ${esc(s.name)}</option>`).join("")}
      </select>
      <select data-face aria-label="按法术查看">
        <option value="0">全部行动</option>
        ${spells.map((s,i)=>`<option value="${i+1}">${i+1} · ${s.name}</option>`).join("")}
      </select>
    </div>
    <div data-timeline></div>
  </div>`;
}

export function bindArchive(r:Room,g:Game) {
  const box=document.querySelector(".chronicle")!;
  const view=box.querySelector<HTMLElement>("[data-timeline]")!;
  const n=(kind:string)=>Number(box.querySelector<HTMLSelectElement>(`[data-${kind}]`)!.value);
  const events=numbered(g);
  const incomplete=g.events[0]?.kind!=="round_start";
  const oldest=g.events[0]?.round;
  function display() {
    const actor=n("actor"), round=n("round"), spell=n("face");
    const rows=events.filter(({e})=>{
      if (e.kind==="round_end" || e.kind==="round_start" || round && round!==e.round) return false;
      if (actor>=0 && actor!==e.player) return false;
      return !spell || (e.kind==="cast" || e.kind==="miscast") && spell===e.spell;
    });
    const hit=rows.filter(x=>x.e.kind==="cast").length;
    const miss=rows.filter(x=>x.e.kind==="miscast").length;
    const clipped=incomplete && (!round || round===oldest);
    const summary=rows.length?`念中 ${hit} 次　念空 ${miss} 次`:"还没有这样的记录。";
    const items=rows.map(({e,number})=>
      `<li class="${e.kind==="miscast"?"miss":""}"><small>${round?"":`第 ${e.round} 轮　`}第 ${number} 手</small>
        <span>${word(r,e)}</span></li>`).join("");
    view.innerHTML=`<p class="history-summary" role="status">${summary}</p>
      ${rows.length?`<ol reversed>${items}</ol>`:""}
      <small>${clipped?`这里只列最近的记录，第 ${oldest} 轮开头的动作已省略。`:"最近的动作排在最前面。"} 打开记事本时的桌面已定格。</small>`;
  }
  box.querySelectorAll("select").forEach(x=>x.onchange=display);
  display();
}
