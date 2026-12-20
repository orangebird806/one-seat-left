import { Room, Game, Action, esc, spells } from "./table";
import { portrait } from "./cast";
import { Lesson, Perspective, Trial, count, index, name, pct, seat } from "./reading";
import { explain } from "./mentor";
import { bindHearing, hearing } from "./hearing";
import { attemptText, bindEmpty, emptyPanel } from "./feedback";
import { answerSheet } from "./reveal";
import { bindRelated, morePractice } from "./related";
import { bindDragon } from "./dragon";
import { bindConfidence } from "./confidence";
import { bindSecondStone, revisitPanel, secondStone } from "./revisit";
import { comparison, bindComparison } from "./comparison";
import { bindWalk, canWalk, walkPanel } from "./walk";
import { keepTools } from "./shelf";
import { evidence, bindEvidence } from "./evidence";
export type { Lesson } from "./reading";

export function playbackButtons(r: Room, g: Game) {
  if (!r.learning || !r.is_host || g.phase === "finished" ||
      !r.seats.some(s => s.kind === "ai" && s.driver === "builtin")) return "";
  const botTurn = g.phase === "round_end" ? r.seats.every(s => s.kind === "ai" && s.driver === "builtin") :
    r.seats[g.turn].kind === "ai" && r.seats[g.turn].driver === "builtin";
  return `<div class="playback">
    ${r.playback === "auto" ? '<button data-playback="paused">Ⅱ　暂停 AI</button>' :
       `<button data-playback="auto">▷　自动演示</button>
        <button data-playback="step" ${!botTurn || r.playback !== "paused" ? "disabled" : ""}>${r.playback === "step" ? "推演中…" : "下一步　→"}</button>`}
    </div>`;
}

export function coachPanel(r: Room, g: Game, l: Lesson | null, shown: boolean, error: boolean) {
  if (!r.learning || r.lesson_seat == null || g.result) return "";
  const previous=r.review_sequence ?
    `<button class="notes-link review-link" data-modal="review">复盘第 ${r.review_sequence} 手　↶</button>` : "";
  const advice=l && shown ? explain(r,g,l) : null;
  const [title, detail] = !shown ? ["好，我先不说。", r.seat===null ? "想看笔记的时候，拉一下我的袖子。" : "你先选。等你出完招，咱们再翻笔记。"] :
    advice ? [advice.title,advice.text] : error ? ["哎，墨水洇开了", "让我再写一遍？你也可以先出招。"] :
    ["让我想想……", "别催呀，才数到第三块。"];
  return `<section class="coach-panel">
    ${portrait("guide", "mentor")}
    <div class="coach-text" aria-live="polite">
      <div class="coach-line"><span>弦钥导师　·　${r.seat === r.lesson_seat ? "你的视角" : "座位 " + (r.lesson_seat+1) + " 的视角"}</span>
        <button class="hint-switch" data-hints>${shown ? "收起提示" : "显示提示"}</button></div>
      <h3>${title}</h3><p>${detail}</p>
      <div class="coach-links">${shown && l ? '<button class="notes-link" data-modal="notes">翻开推演笔记　↗</button>' :
        shown && error ? '<button class="notes-link" data-retry-lesson>重新推演</button>' : ""}${previous}</div>
    </div></section>`;
}

export function spellHint(l: Lesson | null, n: number) {
  if (!l) return "";
  const p = l.probabilities[n];
  const recommended = l.action?.type === "cast" && l.action.spell === n;
  return `<span class="spell-read">
    <span>持有 <b>${pct(p,1)}</b></span>
    <span class="odds-track"><i style="width:${Math.min(100,100*p)}%"></i></span>
    <span>牌堆约 ${count(l.mean_deck[n])} 块</span>
    ${recommended ? '<b class="recommend">★ 导师推荐</b>' : ""}</span>`;
}


function clues(r: Perspective, l: Lesson, focus?:Trial) {
  const ids = spells.map((_, i) => i + 1);
  const ruledOut = ids.filter(i => !l.unseen[i]);
  const ruledOutText = ruledOut.length ? `<p>${ruledOut.map(name).join("、")}，一块不差。都在眼前，先划掉。</p>` : "";
  const attempts = ids.filter(i => l.calls[i] > 0 || l.draws_after_miss[i] != null);
  const items = attempts.map(i => {
    const draws = l.draws_after_miss[i];
    const observations = [];
    if (l.calls[i]) observations.push(`其他人念过 ${l.calls[i]} 次，其中 ${l.misses[i]} 次失败`);
    if (draws === 0) observations.push("刚才念空了，还没补牌，划掉");
    if (draws !== null && draws > 0) observations.push(`上次念空以后，又摸了 ${draws} 块`);
    return `<li><b>${i} · ${name(i)}</b><span>${observations.join("。")}。</span></li>`;
  });
  const ranked = ids.filter(i=>l.unseen[i] > 0).sort((a,b) =>
    Math.abs(l.probabilities[b]-l.physical[b]) - Math.abs(l.probabilities[a]-l.physical[a]));
  const id = ranked[0];
  const shift = (l.probabilities[id] - l.physical[id]) * 100;
  const conclusion = Math.abs(shift) > .05 ?
    `我改得最多的是${name(id)}。光数石头，我会写 ${pct(l.physical[id],1)}。再听听桌上的动静……改成 ${pct(l.probabilities[id],1)}。` :
    "这一手，光数石头就和我猜得差不多了。";
  return `${hearing(r,l,focus)}
    <h3>这一轮的线索</h3>
    ${ruledOutText}
    ${items.length ? `<ul class="observations">${items.join("")}</ul>` : "<p>先听听他们怎么念。</p>"}
    <p>${conclusion}</p>`;
}

export function notesPage(r: Perspective, g: Game, l: Lesson, live=false) {
  const {title,text,test} = explain(r,g,l);
  const change = (id:number) => {
    const diff = (l.probabilities[id]-l.physical[id])*100;
    return Math.abs(diff) < .05 ? "—" : (diff > 0 ? "+" : "−")+Math.abs(diff).toFixed(1);
  };
  const subject = r.seat === l.seat ? "你" : esc(r.seats[l.seat].name);
  const duel = comparison(r,g,l);
  const walk=duel && canWalk(l);
  return `<section class="notebook">
    <div class="notes-head">${portrait("guide","",false)}<div><div class="eyebrow">弦钥的推演笔记　·　${subject}的视角</div>
    <h2>${title}</h2><p>${text}</p></div></div>
    <div class="notebook-nav">
      ${duel?`<button data-sheet="play" aria-pressed="true">怎么选</button>
        <button data-sheet="cards" aria-pressed="false">怎么读牌</button>`:""}
      ${walk?`<button data-sheet="walk" aria-pressed="false">试走</button>`:""}
      <span class="snapshot" data-sequence="${l.sequence}">第 ${g.round} 轮　·　${l.sequence?`第 ${l.sequence} 手后`:"开局"}</span>
    </div>
    ${live?keepTools(r,g,l):""}
    ${duel ? `<section data-page="play">${revisitPanel(r,l,live)}${duel}${emptyPanel(r,g,l)}</section>`:""}
    ${walk?walkPanel(l):""}
    <section data-page="cards" ${duel ? "hidden":""}>
    <h3>手里有哪一种魔法石</h3>
    <table><thead><tr><th>法术</th><th>只数牌</th><th>持有</th><th>变化</th><th>手中约</th><th>堆中约</th></tr></thead>
    <tbody>${spells.map((s,i) => {
      const n=i+1;
      return `<tr class="${l.action?.type === "cast" && l.action.spell === n ? "selected" : ""}">
        <th>${n} ${s.name}</th><td>${pct(l.physical[n],1)}</td><td><b>${pct(l.probabilities[n],1)}</b></td>
        <td>${change(n)}</td><td>${count(l.mean_hand[n])}</td><td>${count(l.mean_deck[n])}</td></tr>`;
    }).join("")}</tbody></table>
    <p>手里 ${g.players[l.seat].hand_count} 块，堆里 ${g.deck_count} 块。先数石头，再听大家怎么念。“持有”就是我猜手里至少有一块的把握。</p>
    ${secondStone(l)}${evidence(r,l)}
    ${clues(r,l,test)}
    <h3>可能的手牌组合 <small>共 ${l.alternatives} 种</small></h3>
    <div class="hand-guesses">${l.hands.map(h=>`<div>
      <div>${h.stones.map(n=>`<span title="${name(n)}">${n}</span>`).join("")}</div>
      <div>${h.counted!=null && Math.abs(h.counted-h.probability)>.0005?`<small>${pct(h.counted,1)} →</small>`:""}<b>${pct(h.probability,1)}</b></div>
      </div>`).join("")}</div>
    <p>前 ${l.hands.length} 种是我最看好的整手牌。箭头从光数牌的把握，指到听过大家念咒后的把握。同一个数字写几回，就是几块。</p>
    <h3>桌上看得见的手牌</h3>
    <div class="known-hands">${g.players.map((p,i)=>i === l.seat || !p.hand ? "" :
       `<p><b>${i+1} · ${esc(r.seats[i].name)}</b>　${p.hand.map(n=>name(n)).join("、") || "已清空"}</p>`).join("") || "<p>当前旁观权限不展示手牌。</p>"}</div>
    </section>
    <p class="version-note">☾　记得还我。入夜以后，这本笔记我还要用的。　—— 弦钥</p>
  </section>`;
}

export type Review = {game:Game; lesson:Lesson; action:Action; decisions?:number[]; trail?:Game["events"]};

function browse(decisions:number[],number:number) {
  const i=decisions.indexOf(number);
  if (i<0 || decisions.length<2) return "";
  return `<nav class="bookmarks" aria-label="回看我的出招">
    <button ${i>0?`data-review-step="${decisions[i-1]}"`:"disabled"}>← 上一手</button>
    <label>我的出招 <select data-review-jump aria-label="选择出招">
      ${decisions.map(k=>`<option value="${k}" ${k===number?"selected":""}>第 ${k} 手</option>`).join("")}
    </select></label>
    <button ${i<decisions.length-1?`data-review-step="${decisions[i+1]}"`:"disabled"}>下一手 →</button>
  </nav>`;
}

export function reviewPage(r:Perspective,{game:g,lesson:l,action,decisions,trail}:Review,end:Game|null,retry?:number) {
  const tried=index(action), number=g.sequence+1;
  const phrase=attemptText(r,trail?{...g,events:trail}:g,l,retry??tried);
  const bet=retry===undefined?`你选了${name(tried)}`:`原来选${name(tried)}，这次选${name(retry)}`;
  const rows=g.players.map((p,i)=>`<tr><th>${seat(r,i)}</th><td>${p.hp}</td>
    <td>${p.score}</td><td>${p.secret_count}</td><td>${p.hand?.join(" ")??"？".repeat(p.hand_count)}</td></tr>`).join("");
  return `${browse(decisions??[],number)}<div class="review-heading"><b>第 ${number} 手 · ${bet}</b><p>${phrase}</p>
    <details class="review-table"><summary>出招前的桌面</summary>
      <table><thead><tr><th>座位</th><th>血量</th><th>分数</th><th>秘密石</th><th>手牌</th></tr></thead><tbody>${rows}</tbody></table>
      <p>牌堆 ${g.deck_count} 块　待翻 ${g.secret_slots.length} 块　自己的秘密石　${g.players[l.seat].secrets?.map(name).join("、")||"无"}</p>
    </details></div>${morePractice}${answerSheet(end,g,l,tried,retry)}${notesPage(r,g,l,true)}`;
}

export function bindNotes(r:Perspective,g:Game,l:Lesson,attempt?:number) {
  bindComparison(r,g,l);
  bindEmpty(r,g,l,attempt);
  if (attempt!==undefined) bindRelated(g,attempt,index(l.action));
  bindEvidence(r,l);
  bindSecondStone();
  bindConfidence(l);
  bindHearing(r,l);
  bindDragon(l,attempt);
  bindWalk(r,g,l);
  if (attempt!==undefined && attempt!==index(l.action))
    document.querySelector<HTMLButtonElement>(`[data-rival="${attempt}"]`)?.click();
  const tabs=document.querySelectorAll<HTMLButtonElement>("[data-sheet]");
  tabs.forEach(tab=>tab.addEventListener("click",()=>{
    tabs.forEach(b=>b.setAttribute("aria-pressed",String(b===tab)));
    document.querySelectorAll<HTMLElement>("[data-page]").forEach(page=>{
      page.hidden=page.dataset.page!==tab.dataset.sheet;
    });
  }));
}
