import { Game, Room, esc, spells } from "./table";

// Rematches create a new lobby. Only recreate seats that are local to the
// host. A second human or an external agent needs a fresh invitation.
export function sameTable(r:Room) {
  if (!r.is_host || r.game?.phase!=="finished") return;
  const bots=r.seats.filter(s=>s.kind==="ai" && s.driver==="builtin");
  const playing=r.seat===0 && r.seats[0].kind==="human";
  if (bots.length+Number(playing)!==r.seats.length || !bots.length ||
      bots.some(s=>!s.difficulty)) return;
  return {
    name:r.name, player_name:playing?r.seats[0].name:"观战席", players:r.seats.length,
    ai_count:bots.length, ai_difficulties:bots.map(s=>s.difficulty),
    ai_driver:"builtin", participate:playing, learning:r.learning
  };
}

// The server adjudicates. Explain the tie-break only among players who
// crossed eight. Comparing total scores here would produce the wrong winner.
export function finishReason(scores:number[],gains:number[],hp:number[],winners:number[]) {
  if (!winners.length) return "";
  const i=winners[0];
  const eligible=scores.flatMap((s,j)=>s>=8?[j]:[]);
  if (eligible.length===1) return `独自跨过 8 分线，累计 ${scores[i]} 分。`;
  const lead=`${eligible.length} 人达到 8 分，先比本轮得分。`;
  if (winners.length>1) return lead+`胜者同得 ${gains[i]} 分，余血也同为 ${hp[i]}，共同获胜。`;
  const tied=eligible.filter(j=>j!==i && gains[j]===gains[i]);
  if (!tied.length) {
    const second=Math.max(...eligible.filter(j=>j!==i).map(j=>gains[j]));
    return lead+`本轮最高 ${gains[i]} 分，胜过次席的 ${second} 分。`;
  }
  return lead+`最高同为 ${gains[i]} 分，再比余血，${hp[i]} 比 ${Math.max(...tied.map(j=>hp[j]))}。`;
}

const label=(r:Room,i:number)=>{
  const name=r.seats[i].name;
  return Array.from(name).length>9 || r.seats.some((s,j)=>j!==i && s.name===name)?
    `${i+1} 号`:esc(name);
};

function finalMove(r:Room,g:Game) {
  const result=g.result!;
  const last=g.events.slice().reverse().find(e=>e.round===g.round &&
    (e.kind==="cast" || e.kind==="miscast"));
  const actor=result.winner??last?.player??(g.turn+g.players.length-1)%g.players.length;
  const who=label(r,actor), spell=last?.spell?spells[last.spell-1].name:"";
  if (result.reason==="backfire") return `${who}念空${spell}，反噬出局`;
  if (result.reason==="empty_hand") return `${who}清空手牌，其余人本轮无分`;
  const down=g.players.flatMap((p,i)=>p.hp?[]:[label(r,i)]);
  return `${who}用${spell}击倒了${down.join("、")}`;
}

function tally(r:Room,g:Game) {
  const {winner,gains,reason}=g.result!;
  const rows=g.players.map((p,i)=>{
    const award=p.hp?p.secret_count:0;
    const role=winner===i?(reason==="empty_hand"?"清空":"击杀"):p.hp?"存活":
      reason==="backfire"?"反噬":"出局";
    const source=p.hp ? `${role} ${gains[i]-award}${award?` ＋ 秘密石 ${award}`:""}` :
      p.secret_count ? `${role} · 秘密石无分`:role;
    const won=g.winners.includes(i);
    return `<tr class="${won?"champion":""}">
      <th scope="row" title="${esc(r.seats[i].name)}">${won?'<i aria-label="胜者">★</i>':""}${label(r,i)}${i===r.seat?" (你)":""}</th>
      <td>${p.hp}</td><td>${source}</td><td>+${gains[i]}</td>
      <td><small>${p.score-gains[i]} → </small><b>${p.score}</b></td></tr>`;
  });
  return `<table class="tally" aria-label="本轮结算"><thead><tr>
    <th scope="col">魔法师</th><th>余血</th><th>得分来源</th><th>本轮</th><th>累计分</th>
    </tr></thead><tbody>${rows.join("")}</tbody></table>`;
}

function reveal(r:Room,g:Game) {
  if (r.seat===null || r.seat!==g.viewer || r.seats[r.seat].kind!=="human") return "";
  const hand=g.players[r.seat].hand;
  if (!hand?.length) return "";
  return `<p class="leftovers">你的剩牌　${hand.map(k=>spells[k-1].name).join("、")}</p>`;
}

export function resultPanel(r:Room,g:Game,busy:boolean, chant="") {
  if (!g.result) return "";
  const finished=g.phase==="finished";
  const move=finalMove(r,g);
  const title=finished?g.winners.map(i=>label(r,i)).join("、")+
    (g.winners.length>1?" 共同登顶":" 登顶星塔"):move;
  const why=finished?finishReason(g.players.map(p=>p.score),g.result.gains,g.players.map(p=>p.hp),g.winners):
    `下一轮由${label(r,g.turn)}先手。`;
  const disabled=busy?"disabled":"";
  const next=r.is_host || r.seat!==null ? `<button class="primary" data-next ${disabled}>下一轮 →</button>`:"";
  const again=sameTable(r)?`<button class="primary" data-rematch ${disabled}>原班再开一桌 →</button>`:"";
  return `<section class="result-panel settlement" aria-label="第 ${g.round} 轮结算">
    <div class="eyebrow">第 ${g.round} 轮　·　${finished?"终局":"本轮结算"}</div>
    <h2>${title}</h2><p class="why">${finished?move+"。":""}${why}</p>
    ${chant}${tally(r,g)}${reveal(r,g)}
    <div class="end-actions">
    ${finished && r.replay_available ? `<button class="primary" data-open-replay ${disabled}>☀ 白昼复盘</button>
      <button class="secondary" data-export-replay ${disabled}>导出回放 ↓</button>` : ""}
    ${finished ? again+`<button class="secondary" data-modal="create">${again?"换个配置":"再开一桌"}</button>` : next}
    ${r.learning && r.review_sequence ? `<button class="secondary" data-modal="recap">课后小笺</button>
      <button class="text-btn review-link" data-modal="review">复盘第 ${r.review_sequence} 手　↶</button>` : ""}
    </div>
    ${finished && r.replay_available ? '<p class="replay-disclosure">回放隐去昵称和房间信息。分享文件后，对方可以查看所有人的牌。</p>' : ""}
    </section>`;
}
