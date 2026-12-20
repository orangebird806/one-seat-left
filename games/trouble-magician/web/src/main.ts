import licenseText from "../../LICENSE?raw";
import { version } from "../package.json";
import "./style.css";
import "./modes.css";
import "./notebook.css";
import "./board.css";
import "./practice.css";
import "./recap.css";
import { bindSetup } from "./setup";
import { Action, Game, Room, spells, difficulties, esc, hearts } from "./table";
import { character, portrait, characterPage, setNames, mode, modeCards, setScene } from "./cast";
import { recentTurns, recent, seatEffect } from "./chants";
import { playSpellEffects } from "./spellFx";
import { icon } from "./icons";
import { index } from "./reading";
import { downloadReplay, readReplay, ReplayFile, ReplayTable } from "./replay";
import { bindKeep } from "./shelf";
import { archive, bindArchive, sideEvents } from "./chronicle";
import { resultPanel, sameTable } from "./results";
import { Recap, recapPage, quizPage, returnToRecap } from "./recap";
import { bindAnswers } from "./reveal";
import { Lesson, Review, coachPanel, notesPage, reviewPage, bindNotes, spellHint, playbackButtons } from "./lesson";
const difficultyOptions = (selected = "normal") =>
  Object.entries(difficulties)
    .map(
      ([value, label]) =>
        `<option value="${value}" ${value === selected ? "selected" : ""}>${label}</option>`,
    )
    .join("");
const allBuiltinAi = (r: Room) =>
  r.seats.length > 0 &&
  r.seats.every((s) => s.kind === "ai" && s.driver === "builtin");
function tower() {
  return `<svg viewBox="0 0 560 570" class="tower-art" aria-hidden="true"><defs><linearGradient id="stone" x2="1" y2="1"><stop stop-color="#777baf"/><stop offset="1" stop-color="#282d59"/></linearGradient><linearGradient id="roof" x2="1" y2="1"><stop stop-color="#b9a9e4"/><stop offset="1" stop-color="#4b4883"/></linearGradient><radialGradient id="halo"><stop stop-color="#b4a0f1" stop-opacity=".23"/><stop offset="1" stop-color="#b4a0f1" stop-opacity="0"/></radialGradient><linearGradient id="light" x2="0" y2="1"><stop stop-color="#ffe7ac"/><stop offset="1" stop-color="#c28a64"/></linearGradient></defs><circle cx="280" cy="265" r="248" fill="url(#halo)"/><g fill="none" stroke="#8b80bd" opacity=".3"><ellipse cx="280" cy="470" rx="210" ry="65"/><ellipse cx="280" cy="470" rx="175" ry="48"/><path d="m65 470 215-70 215 70-215 70Z"/><circle cx="280" cy="270" r="202" stroke-dasharray="2 13"/></g><path d="m163 442 115-42 121 42-116 53Z" fill="#171c38"/><path d="m170 423 110-35 110 35v26l-110 39-110-39Z" fill="#363955"/><path d="m170 423 110 39 110-39-110-36Z" fill="#656280"/><path d="M214 245h132v179q-66 40-132 0Z" fill="url(#stone)"/><path d="M280 246h66v178q-29 18-66 20Z" fill="#282d53" opacity=".7"/><path d="M205 246v-20l75-14 75 14v20q-74 35-150 0Z" fill="#66648c"/><path d="m193 225 87-136 87 136q-88 38-174 0Z" fill="url(#roof)"/><path d="m280 89 87 136q-45 22-87 22Z" fill="#514d80"/><path d="m280 89-10-24 10-19 10 19Z" fill="#dfc59c"/><g fill="url(#light)" stroke="#9283a8" stroke-width="4"><path d="M243 288v-15a10 10 0 0 1 20 0v18Z"/><path d="M306 291v-18a10 10 0 0 1 20 0v15Z"/><path d="M244 349v-15a10 10 0 0 1 20 0v18Z"/><path d="M305 351v-17a10 10 0 0 1 20 0v15Z"/></g><path d="M266 440v-47q14-25 28 0v47" fill="#121b34" stroke="#9b86a2" stroke-width="3"/><path d="m211 310 69 14 67-14m-135 65 68 14 66-14" fill="none" stroke="#a29bbf" stroke-opacity=".3" stroke-width="4"/><path d="m266 442-19 12 22 9-19 11 20 8" fill="none" stroke="#a299ad" stroke-width="7"/><g fill="#e4c696"><path d="m104 177 3 10 10 3-10 3-3 10-3-10-10-3 10-3Z"/><path d="m419 267 3 10 10 3-10 3-3 10-3-10-10-3 10-3Z"/><circle cx="161" cy="310" r="2"/><circle cx="381" cy="131" r="2"/><circle cx="401" cy="368" r="2"/></g><g transform="translate(96 370) rotate(-17)"><rect width="52" height="70" rx="9" fill="#3e385c" stroke="#b8a0c6"/><path d="m26 15 13 20-13 20-13-20Z" fill="none" stroke="#d5bad9"/><circle cx="26" cy="35" r="5" fill="#d5bad9"/></g><g transform="translate(408 166) rotate(18)"><rect width="45" height="62" rx="8" fill="#4b405d" stroke="#d6bca0"/><path d="m27 11-15 23h11l-4 17 17-24H25Z" fill="#d6bca0"/></g></svg>`;
}
const app = document.querySelector<HTMLDivElement>("#app")!;
let session: { code: string; token: string } | null = null;
try {
  session = JSON.parse(sessionStorage.getItem("magician-session") || "null");
} catch {}
let room: Room | null = null,
  home = !session,
  busy = false,
  offline = false,
  modal = "",
  first = 0;
let replay: ReplayTable | null = null;
let replayTicket = 0;
const studyRoom = () => replay?.room ?? room;
let toastTimer: number;
let freshCast: {number: number; at: number} | undefined;
let lesson: Lesson | null = null;
let lessonError = false;
let review: Review | null = null;
let reviewError = false;
let reviewTicket = 0;
let reviewNumber:number|undefined;
// A recap stays in this tab while visiting its individual questions. The
// latest student action, not the bots' clock, determines when it is stale.
let recap:Recap|null=null;
let showChoices=false,recapError=false;
let reviewMode:"normal"|"fromRecap"|"quiz"|number="normal";
async function openRecap(r:Room) {
  const t=++reviewTicket;
  recapError=false;
  if (recap && recap.seat===r.seat && recap.entries.at(-1)?.number===r.review_sequence) {
    render();
    return;
  }
  recap=null;
  showChoices=false;
  render();
  try {
    const result:Recap=await (replay ? replay.study("recap") : api(`/rooms/${r.code}/recap`));
    if (reviewTicket!==t || modal!=="recap" || studyRoom()?.code!==r.code) return;
    if (result.seat!==r.seat || result.entries.at(-1)?.number!==r.review_sequence)
      recapError=true;
    else recap=result;
  } catch {
    if (reviewTicket!==t || modal!=="recap" || studyRoom()?.code!==r.code) return;
    recapError=true;
  }
  render();
}

async function loadReview(r:Room,number?:number,source:typeof reviewMode="normal") {
  if (number) replay?.beforeDecision(number);
  modal="review";
  reviewMode=source;
  reviewNumber=number;
  const t=++reviewTicket;
  review = null;
  reviewError = false;
  render();
  try {
    const path=number?`/review/${number}`:"/review";
    const prior:Review=await (replay ? replay.study("review",number) : api(`/rooms/${r.code}${path}`));
    if (reviewTicket!==t || modal!=="review" || studyRoom()?.code!==r.code) return;
    if (prior.game.sequence+1!==(number??r.review_sequence) || prior.lesson.seat!==r.seat ||
        prior.lesson.sequence!==prior.game.sequence || prior.game.turn!==r.seat) {
      reviewError = true;
    } else {
      review=prior;
    }
  } catch {
    if (reviewTicket!==t || modal!=="review" || studyRoom()?.code!==r.code) return;
    reviewError=true;
  }
  render();
}
let showHints = true;
const hintsKey = "magician-hints-hidden";
try { showHints = !session || sessionStorage.getItem(hintsKey)!==session.code; } catch {}
let lessonTicket = 0;
const currentLesson = () => showHints ? lesson : null;
async function loadLesson(r: Room) {
  const ticket = ++lessonTicket;
  lesson = null;
  lessonError = false;
  if (!r.learning || !showHints || r.lesson_seat == null || !r.game || r.game.result) return;
  const key = session?.token;
  try {
    const data: { revision: number; lesson: Lesson } = await api(`/rooms/${r.code}/lesson`);
    if (ticket !== lessonTicket || key !== session?.token || room?.code !== r.code ||
        data.revision !== room.revision || data.lesson.sequence !== room.game?.sequence ||
        data.lesson.seat !== room.lesson_seat) return;
    lesson = data.lesson;
  } catch {
    if (ticket !== lessonTicket || room?.revision !== r.revision || room.code !== r.code) return;
    lessonError = true;
  }
  if (!modal && !home) render();
}

function acceptRoom(next: Room) {
  if (session && next.code !== session.code) return;
  const previous = room;
  if (previous?.code === next.code && next.revision < previous.revision) return;
  setNames(next);
  room = next;
  if (!previous || previous.code !== next.code || previous.revision !== next.revision)
    void loadLesson(next);
  const g = next.game, before = previous?.game, t = g?.last_transition;
  if (previous?.code === next.code && !home && !modal && before && g && g.sequence > before.sequence) {
    const target = g.phase === "choose_secret" && g.turn === next.seat ? ".choose-secret" :
      g.result && next.seat !== null ? ".result-panel" : "";
    if (target) requestAnimationFrame(() =>
      document.querySelector(target)?.scrollIntoView({ block: "nearest" }));
  }
  if (home || !previous || previous.code !== next.code || !before || !g || !t ||
      g.sequence <= before.sequence || t.action.type !== "cast" || t.success === null) return;
  freshCast = {number:g.sequence, at:Date.now()};
}
function toast(message: string) {
  document.querySelector(".toast")?.remove();
  const e = document.createElement("div");
  e.className = "toast";
  e.setAttribute("role", "status");
  e.textContent = message;
  document.body.append(e);
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => e.remove(), 4500);
}
async function api(path: string, body?: unknown, auth = true) {
  const res = await fetch(`/api${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: {
      "Content-Type": "application/json",
      ...(auth && session ? { Authorization: `Bearer ${session.token}` } : {}),
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  const data = await res.json();
  if (!res.ok) throw new Error(data.error || "请求失败");
  return data;
}
function clearStudy() {
  reviewTicket++;
  recap = null;
  review = null;
  showChoices = false;
  reviewMode = "normal";
  modal = "";
}

// A finished table and a file from the lobby enter the same read-only view.
// Keep session, live room and hints intact, including on failed imports.
const replayKey = "magician-replay";
async function openReplay(getFile: () => Promise<ReplayFile>, seat?: number) {
  const ticket = ++replayTicket;
  const previous = replay;
  previous?.pause();
  try {
    const file = await getFile();
    if (ticket !== replayTicket) return;
    const table = await ReplayTable.load(file, body => api("/replays", body, false),
      seat, seat !== undefined ? previous ?? undefined : undefined);
    if (ticket !== replayTicket) return;
    clearStudy();
    replay = table;
    try {
      sessionStorage.setItem(replayKey, JSON.stringify({file, seat: table.seat, home}));
      history.replaceState(null,"","#replay");
    } catch { /* Storage is optional for a one-off review. */ }
    render();
    if (seat === undefined) window.scrollTo(0,0);
  } catch (err) {
    if (ticket !== replayTicket) return;
    if (!replay) forgetReplay();
    render();
    toast((err as Error).message);
  }
}
function forgetReplay() {
  try {
    sessionStorage.removeItem(replayKey);
    if (location.hash === "#replay") history.replaceState(null,"",location.pathname+location.search);
  } catch {}
}
function bindReplay() {
  const file = document.querySelector<HTMLInputElement>("#replay-file")!;
  file.onchange = () => {
    const chosen = file.files?.[0];
    if (chosen) void openReplay(() => readReplay(chosen));
  };
  document.querySelectorAll<HTMLButtonElement>("[data-import-replay]").forEach(button =>
    button.onclick = () => { replay?.pause(); file.click(); });
  const fromRoom = (): Promise<ReplayFile> => api(`/rooms/${room!.code}/replay`);
  document.querySelector<HTMLButtonElement>("[data-open-replay]")?.addEventListener("click", () => {
    void openReplay(fromRoom);
  });
  document.querySelector<HTMLButtonElement>("[data-export-replay]")?.addEventListener("click", async () => {
    try {
      downloadReplay(replay?.file ?? await fromRoom());
      toast("回放已生成。分享文件后，对方也能翻看所有人的牌。");
    } catch (err) { toast((err as Error).message); }
  });
  document.querySelector<HTMLButtonElement>("[data-exit-replay]")?.addEventListener("click", () => {
    replayTicket++;
    replay?.pause();
    replay = null;
    clearStudy();
    forgetReplay();
    render();
    if (!home) document.querySelector(".result-panel")?.scrollIntoView({block:"nearest"});
    else window.scrollTo(0,0);
  });
  replay?.bind(render, seat => void openReplay(async () => replay!.file, seat),
    (n, quiz) => void loadReview(replay!.room, n, quiz ? "quiz" : "normal"), !!modal);
}
function remember(s: { code: string; token: string }) {
  replayTicket++;
  freshCast = undefined;
  lessonTicket++;
  reviewTicket++;
  recap=null;
  reviewMode="normal";
  showChoices=false;
  review = null;
  lesson = null;
  lessonError = false;
  showHints = true;
  sessionStorage.removeItem(hintsKey);
  offline = false;
  first = 0;
  session = s;
  sessionStorage.setItem("magician-session", JSON.stringify(s));
  window.scrollTo(0, 0);
  home = false;
  room = null;
}
async function refresh() {
  if (!session || home || replay) return;
  const auth = session;
  try {
    const next = await api(`/rooms/${auth.code}/state`);
    if (session !== auth || home || replay) return;
    if (!room || next.revision > room.revision || offline) {
      acceptRoom(next);
      offline = false;
      if (!modal) render();
    }
  } catch (e) {
    if (session === auth && !offline && !home && !replay) {
      offline = true;
      if (!modal) render();
    }
  }
}
async function mutate(path: string, body: unknown) {
  if (busy || !session || replay) return;
  busy = true;
  render();
  try {
    acceptRoom(await api(`/rooms/${session.code}/${path}`, body));
    modal = "";
  } catch (e) {
    toast((e as Error).message);
    await refresh();
  } finally {
    busy = false;
    render();
  }
}
async function createLobby(config:unknown,hide=false) {
  if (busy) return;
  busy=true;
  const submit=document.querySelector<HTMLButtonElement>('#create-form button:not([type="button"])');
  if (submit) submit.disabled=true;
  else render();
  try {
    const s=await api("/rooms",config,false);
    remember(s);
    if (hide) {
      showHints=false;
      sessionStorage.setItem(hintsKey,s.code);
    }
    modal="";
    await refresh();
  } catch (err) {
    toast((err as Error).message);
  } finally {
    busy=false;
    render();
  }
}

async function quickAiGame(scene = "stars") {
  if (busy) return;
  busy = true;
  render();
  try {
    const s = await api(
      "/rooms",
      {
        name: scene === "day" ? "弦钥的练习桌" : scene === "blood" ? "血月之夜" : "与三位魔法师的快速对局",
        player_name: "见习魔法师",
        players: 4,
        ai_count: 3,
        ai_driver: "builtin",
        participate: true,
        learning: scene === "day",
        ai_difficulties: scene === "blood" ? ["expert", "expert", "expert"] : ["easy", "normal", "hard"],
      },
      false,
    );
    remember(s);
    acceptRoom(await api(`/rooms/${s.code}/start`, { revision: 0, first: 0 }));
    if (scene === "stars") toast("三位魔法师已入座，祝你好运");
  } catch (err) {
    toast((err as Error).message);
    await refresh();
  } finally {
    busy = false;
    render();
  }
}
function header() {
  if (replay) return `<header class="replay-head">
    <button class="text-btn" data-exit-replay>← ${home ? "返回大厅" : "返回终局"}</button>
    <nav><button class="text-btn" data-import-replay>导入回放</button>
    <button class="text-btn" data-export-replay>导出回放 ↓</button></nav>
  </header>`;
  return `<header><a href="#" class="brand" data-home><span class="brand-mark">✧</span><span>出包魔法师<small>ABRACA… WHAT?</small></span></a><nav><span class="nav-label">${home ? "星塔之夜" : {day:"白昼课堂", blood:"血月之夜", stars:"星塔之夜"}[mode(room)]} <i>·</i> 在线桌游</span><button class="text-btn" data-modal="rules">玩法指南 <span>↗</span></button>${session ? '<button class="text-btn" data-resume>我的房间</button>' : ""}</nav></header>`;
}
function landing() {
  return `<main class="landing"><section class="hero"><div class="hero-copy"><div class="eyebrow"><span></span> 欢迎来到不太靠谱的魔法世界</div><h1>咒语已就位。<br>出包，<em>也没关系。</em></h1><p class="intro">你看得见所有人的魔法，唯独看不见自己的。<br>相信推理，或是相信一点点运气——<br>下一位登上星塔的魔法师，会是你吗？</p><div class="hero-actions"><button class="primary" data-modal="create">✧ &nbsp; 创建房间 <span>→</span></button><button class="secondary" data-quick-ai>✦ &nbsp; 和 AI 开一局</button><button class="secondary" data-modal="join">加入好友房间</button></div>${modeCards()}<div class="hero-meta"><span>♧ &nbsp;2–5 人对战</span><span>◷ &nbsp;约 20–30 分钟</span><button class="import-match" data-import-replay>↥ 导入回放</button><a class="mentor-exercises" href="./lessons.html">✧ 弦钥的课间题 ↗</a></div></div><div class="hero-visual"><div class="orbit-label">THE TOWER AWAITS</div>${tower()}<div class="art-caption"><span class="tiny-star">✧</span> 每一次出包，都离大魔法师更近一步 <span class="tiny-star">✧</span></div></div></section><section class="roster" aria-label="认识魔法师">${Object.entries(difficulties).map(([key, title]) => `<button class="roster-person" data-profile="${key}">${portrait(key,"",false)}<span><small>${title}</small><strong>${character(key).name}</strong><em>${character(key).role}</em></span><i>↗</i></button>`).join("")}</section><section class="features"><div><span class="feature-num">01</span><h3>朋友，来一场魔法乱斗</h3><p>创建专属房间，分享房间码。<br>让远方的朋友，也坐在同一张桌边。</p></div><div><span class="feature-num">02</span><h3>猜不到？那就大胆一点</h3><p>观察对手、数数魔法石。<br>推理与运气，让每一回合都有惊喜。</p></div><div><span class="feature-num">03</span><h3>和魔法师们切磋一下</h3><p>选择不同难度的内置魔法师。<br>也可接入自己的 AI，或旁观全 AI 对战。</p></div></section><section class="grimoire"><div class="section-heading"><div><span class="eyebrow">THE LITTLE GRIMOIRE</span><h2>八种魔法，一点小小的混乱。</h2></div><button class="text-btn" data-modal="rules">翻开魔法手册 →</button></div><div class="spell-gallery">${spells.map((s, i) => `<button class="gallery-card" style="--spell:${s.color}" data-spell="${i}"><span class="spell-number">0${i + 1}</span>${icon(s.icon)}<strong>${s.name}</strong><small>${s.short} · 共 ${i + 1} 块</small></button>`).join("")}</div></section></main>`;
}
function seatCard(r: Room, i: number, last?: ReturnType<typeof recentTurns>["last"]) {
  const fx = seatEffect(r, i, last, freshCast);
  const s = r.seats[i],
    p = r.game?.players[i],
    active =
      r.game?.turn === i && ["playing", "choose_secret"].includes(r.game.phase);
  return `<article data-seat="${i}" class="seat-card ${active ? "active" : ""} ${r.seat === i ? "self" : ""}"><div class="seat-top">${fx.face(s.kind === "ai" ? portrait(s.difficulty, "seat-portrait") : `<span class="avatar av${i}">${["☾", "✧", "❋", "♜", "❖"][i]}</span>`)}<div><strong>${esc(s.name)}</strong><small>座位 ${i + 1} · ${s.kind === "ai" ? "AI · " + (difficulties[s.difficulty || "normal"] || "标准") : r.seat === i ? "你" : s.occupied ? "魔法师" : "空席"}</small></div>${p ? `<span class="score">${p.score}<small> / 8 分</small></span>` : `<span class="ready ${s.ready ? "yes" : ""}">${s.ready ? "已就位" : s.kind === "ai" ? "待接入" : "待加入"}</span>`}</div>${p ? `${hearts(p.hp, fx.delta, fx.elapsed)}<div class="hand" aria-label="${p.hand ? "可见手牌" : "未亮出的手牌"}">${p.hand ? p.hand.map((n) => `<div class="mini-stone" style="--spell:${spells[n - 1].color}" title="${spells[n - 1].name}">${icon(spells[n - 1].icon)}<b>${n}</b></div>`).join("") : Array.from({ length: p.hand_count }, () => '<div class="mini-stone back">✧</div>').join("")}</div><div class="secret-note">${r.learning && p.hand ? "明牌 " + p.hand_count + " 块　·　" : ""}秘密石 ${p.secret_count} ${p.secrets?.length ? `<span>仅你可见：${p.secrets.map((n) => `${n}·${spells[n - 1].name}`).join("、")}</span>` : ""}</div>` : `<div class="seat-placeholder">${s.kind === "ai" ? s.driver === "builtin" ? character(s.difficulty).role : "由外部客户端控制" : "一位魔法师即将到来"}</div>`}${!p && s.kind === "ai" && r.is_host ? `<label class="difficulty-label">AI 难度<select data-ai-difficulty="${i}" ${busy ? "disabled" : ""}>${difficultyOptions(s.difficulty || "normal")}</select></label>` : ""}</article>`;
}
function roomView(r: Room) {
  const g = r.game;
  const calls = g && recentTurns(g,r.seat);
  const acting = g && r.seat === g.turn && g.phase === "playing";
  const scene = mode(r);
  const subtitle = scene === "day" ? "☀　学习模式　/　白昼课堂" :
    scene === "blood" ? "☾　血月降临　/　BLOOD MOON" : g ? "THE SPELLBOUND TABLE" : "GATHER YOUR MAGICIANS";
  return `<main class="room-page"><div class="room-heading"><div><div class="eyebrow">${subtitle}</div><h1>${esc(r.name)} <span class="pill">${g ? "第 " + g.round + " 轮" : "准备大厅"}</span></h1></div><div class="room-tools">${g ? playbackButtons(r, g) : ""}<button class="secondary compact" data-copy>房间码 <b>${r.code}</b> ▢</button><button class="text-btn" data-home>返回大厅</button></div></div>${offline ? '<div class="connection-warning">连接中断，正在重连。房间进度已保存。</div>' : ""}<div class="table-layout"><section class="play-area"><div class="seats seats-${r.seats.length}">${r.seats.map((_, i) => seatCard(r, i, calls?.last)).join("")}</div><div class="game-content">${!g ? `<div class="waiting-panel">${r.learning ? portrait("guide","lobby-portrait") : scene === "blood" ? portrait("expert","lobby-portrait") : '<span class="large-star">✧</span>'}<h2>${r.learning ? "白昼练习桌" : scene === "blood" ? "血月升起，准备迎战。" : "好戏，就差大家入座。"}</h2><p>${r.learning ? (allBuiltinAi(r) ? "开局时 AI 会暂停。点下一步，看导师如何从当前席位出招。" : r.seat === null ? (r.seats.some(s => s.kind === "human") ? "真人参赛者可看提示，房主只看公共信息。" : "导师会跟随当前行动席位。") : "弦钥会在一旁给你读牌提示。") : scene === "blood" ? "所有 AI 都选择了血月。" : r.seats.some(s => s.kind === "human" && !s.occupied) ? "分享房间码，邀请好友加入。" : "魔法师已经入座。"} ${r.seats.some((s) => s.kind === "ai") ? (allBuiltinAi(r) ? "全内置 AI 对局：开局后观战者可看到所有 AI 的手牌。" : r.seats.some(s => s.kind === "ai" && s.driver === "external") ? "外部 AI 需由客户端连接。" : "内置 AI 已自动就绪。") : ""}</p>${r.is_host ? `<label class="first-player">起始玩家（按标准规则选择最年长者）<select id="first">${r.seats.map((s, i) => `<option value="${i}" ${first === i ? "selected" : ""}>座位 ${i + 1} · ${esc(s.name)}</option>`).join("")}</select></label><button class="primary" data-start ${busy || r.seats.some((s) => !s.ready) ? "disabled" : ""}>✧ &nbsp; 开始魔法对决 →</button>${r.seats.some((s) => s.kind === "ai" && s.driver === "external") ? '<button class="secondary" data-agents>查看 AI 接口凭证</button>' : ""}` : '<p class="muted">等待房主开始对局…</p>'}</div>` : gameTable(r, g, !!acting, recent(calls!.others))}</div></section><aside class="side-panel"><div class="panel-title">${g ? "星塔记事" : "对局备忘"} <span>✧</span></div>${
    g
      ? sideEvents(r,g)
      : '<div class="lobby-notes"><b>看不见，才有趣。</b><p>每人 5 块魔法石，只有其他人能看到。请不要用屏幕分享暴露朋友的手牌。</p><b>累计 8 分，争夺塔顶。</b><p>击杀或清空手牌得 3 分，其他存活者得 1 分。秘密石还会带来额外奖励。</p><b>旁观也有边界。</b><p>普通对局的旁观房主仅能看到公共信息；全内置 AI 对局会展示所有 AI 手牌，方便观战。</p></div>'
  }<button class="text-btn full" data-modal="rules">打开完整玩法指南 ↗</button></aside></div></main>`;
}
function targetText(r: Room, g: Game, spell: number) {
  const n = r.seats.length, actor = g.turn;
  const down = (actor + 1) % n, up = (actor + n - 1) % n;
  const label = (i: number) => `座位 ${i + 1} · ${esc(r.seats[i].name)}`;
  if (spell === 6) return `↓ ${label(down)}`;
  if (spell === 7) return `↑ ${label(up)}`;
  if (spell === 5) return up === down ? `↑↓ ${label(up)}（仅一次）` : `↑ 座位 ${up + 1} · ↓ 座位 ${down + 1}`;
  return spell <= 2 ? "目标：其他所有玩家" : spell === 4 ? "目标：秘密石" : "目标：施法者自己";
}
function turnBanner(r: Room, g: Game, acting: boolean) {
  if (g.result) return "";
  const actor = r.seats[g.turn];
  const choosing = g.phase === "choose_secret";
  const paused = r.playback === "paused" && actor.kind === "ai" && actor.driver === "builtin";
  const headline = paused ? "演示已暂停 · " + esc(actor.name) + " 等待下一步" :
    acting ? "轮到你施法了" :
    choosing ? (r.seat === g.turn ? "请选择秘密石" : esc(actor.name) + " 正在选择秘密石") :
    "等待 " + esc(actor.name) + " 施法";
  const tip = acting ? `从 ${g.minimum} 号起可连唱 · 按座号顺序，首尾相邻` :
    r.seat === null ? (allBuiltinAi(r) ? "全 AI 观战 · 所有手牌可见" : "公共视角旁观") :
    choosing && r.seat === g.turn ? "秘密石仅自己可见" : "观察对手，推断自己的手牌";
  return `<div class="turn-banner" role="status"><span class="status-light"></span>${headline}<small>${tip}</small></div>`;
}

function secretChoice(g: Game) {
  return `<div class="choose-secret"><h3>猫头鹰带来了秘密，选一块收藏。</h3>
    <p>仅你能看到所选石头，且不能用它施法。</p>
    ${g.secret_slots.map((i) => `<button class="secret-stone" data-secret="${i}" ${busy ? "disabled" : ""}>✧<small>秘密 ${i + 1}</small></button>`).join("")}
  </div>`;
}

function gameTable(r: Room, g: Game, acting: boolean, chant: string) {
  const advice = r.learning && !g.result ? currentLesson() : null;
  const pending=!!(r.learning && !g.result && showHints && r.lesson_seat!=null && !advice && !lessonError);
  const stop = advice?.action?.type === "stop";
  const canStop = g.legal_actions.some((a) => a.type === "stop");
  const blood = mode(r) === "blood";
  const title = r.learning ? "魔法练习桌" : blood ? "血月魔法阵" : "公共魔法阵";
  const cards = spells.map((s, i) => {
    const n = i + 1;
    const legal = acting && g.legal_actions.some((a) => a.type === "cast" && a.spell === n);
    const recommended = advice?.action?.type === "cast" && advice.action.spell === n;
    return `<button class="cast-card ${legal ? "castable" : acting ? "passed-spell" : ""} ${recommended ? "recommended" : ""} ${advice || pending ? "has-read" : ""}"
        data-cast="${n}" style="--spell:${s.color}" ${!legal || busy ? "disabled" : ""} title="${s.desc}">
      <span class="cast-top"><b>${n}</b><span><span>已公开 </span>${g.board[n]}/${n}</span></span>
      ${icon(s.icon)}<strong>${s.name}</strong><small>${s.short}</small>
      ${g.result?"":`<span class="spell-target">${targetText(r, g, n)}</span>`}
      <span class="stone-dots" aria-hidden="true">${Array.from({length:n}, (_, j) =>
        `<i class="${j < g.board[n] ? "used" : ""}"></i>`).join("")}</span>
      ${pending?'<span class="spell-read loading-odds" aria-hidden="true"><span>持有 <b>…</b></span><span class="odds-track"></span><span>牌堆约 … 块</span></span>':spellHint(advice,n)}
      <span class="cast-label">${legal ? "咏唱此法术 ↗" : acting ? "不可连唱" : "共 " + n + " 块魔法石"}</span>
    </button>`;
  }).join("");
  const actions = acting ? `<div class="turn-actions">
    <p>${canStop ? "继续连唱，还是见好就收？" : "每个回合必须至少尝试施放一次。"}<small>施放失败会扣血并立即结束回合。</small></p>
    <button class="secondary ${stop ? "recommended" : ""}" data-stop ${!canStop || busy ? "disabled" : ""}>
      ${stop ? "★ 导师推荐 · " : ""}${g.deck_count ? "收手并补牌" : "收手"} →
    </button></div>` : "";
  return `${resultPanel(r, g, busy, chant)}<div class="board-panel">
    <div class="board-title">
      <div><span class="eyebrow">${r.learning ? "THE STUDY TABLE" : blood ? "THE CRIMSON CIRCLE" : "THE COMMON KNOWLEDGE"}</span><h2>${title}</h2></div>
      <span class="board-counts"><span class="muted">牌堆 ${g.deck_count} &nbsp;·&nbsp; 秘密石 ${g.secret_slots.length}</span>
        <button class="see-history" data-modal="history" aria-label="打开星塔记事">记事 ↗</button></span>
    </div>
    ${g.result ? "" : chant}
    ${coachPanel(r,g,advice,showHints,lessonError)}
    ${turnBanner(r,g,acting)}
    ${g.phase === "choose_secret" && r.seat === g.turn ? secretChoice(g) : ""}
    ${g.result?"":`<p class="direction-note">按座号顺序，首尾相邻<br>法术目标以当前施法者（座位 ${g.turn + 1}）为准</p>`}
    <div class="cast-grid">${cards}</div>${actions}
  </div>`;
}
function dialog() {
  const room = studyRoom();
  if (!modal) return "";
  let content = "";
  const notebook = modal === "notes" || modal === "review" || modal==="recap";
  if (modal==="recap") content=recap?recapPage(recap,showChoices):
    recapError?'<h2>没能集齐小笺</h2><button class="notes-link" data-modal="recap">再找找 ↻</button>':
    '<h2>让我把你念过的几声圈出来……</h2>';
  else if (modal === "review" && room) content = (reviewMode!=="normal"?returnToRecap:"")+
    (review ? reviewMode==="quiz"?quizPage(review):reviewPage(room,review,replay?.endOfRound(review.game.round) ?? room.game,typeof reviewMode==="number"?reviewMode:undefined) :
    reviewError ? '<h2>没翻到这一页</h2><button class="notes-link" data-retry-review>再找找 ↻</button>' :
    '<p role="status">等等，我把石头摆回你出招前的样子……</p>');
  else if (modal === "notes" && room?.game && lesson) content = notesPage(room,room.game,lesson,true);
  else if (modal==="history" && room?.game) content=archive(room,room.game);
  else if (modal.startsWith("profile:")) content = characterPage(modal.split(":")[1]);
  else if (modal === "create")
    content = `<div class="eyebrow">A NEW TABLE, A NEW STORY</div><h2>开一桌魔法对决。</h2><form id="create-form"><label class="study-toggle">${portrait("guide","",false)}<span><b>学习模式</b><small>白昼练习桌 · 最多一名真人</small></span><input type="checkbox" id="learning" name="learning"/><i></i></label><label>房间名称<input name="name" required maxlength="32" value="今晚，谁会出包？"/></label><label>你的昵称<input name="player_name" required maxlength="20" value="见习魔法师" autocomplete="nickname"/></label><div class="form-row"><label>参赛人数<select name="players" id="players">${[2, 3, 4, 5].map((n) => `<option ${n === 4 ? "selected" : ""}>${n}</option>`).join("")}</select></label><label>AI 席位<select name="ai_count" id="ai-count">${[0, 1, 2, 3].map((n) => `<option>${n}</option>`).join("")}</select></label></div><label>AI 来源<select name="ai_driver"><option value="builtin">内置 AI · 自动对战</option><option value="external">外部客户端 · 自行接入</option></select></label><div class="ai-caption" id="ai-caption"><span>选择对手</span><button type="button" class="text-btn" id="all-blood">☾　全部设为血月</button></div><div id="ai-fields"></div><label class="check-label"><input type="checkbox" name="participate" id="participate" checked/> 我也参加对战</label><p class="form-hint" id="mode-hint" aria-live="polite"></p><button class="primary full" ${busy ? "disabled" : ""}>创建房间 →</button></form>`;
  else if (modal === "join")
    content = `<div class="eyebrow">SAVE YOU A SEAT</div><h2>朋友们在等你。</h2><form id="join-form"><label>房间码<input name="code" required pattern="[A-Za-z0-9]{6}" maxlength="6" placeholder="六位房间码" value="${esc(new URLSearchParams(location.search).get("room") || "")}" style="text-transform:uppercase"/></label><label>你的昵称<input name="name" required maxlength="20" placeholder="怎么称呼这位魔法师？" autocomplete="nickname"/></label><button class="primary full" ${busy ? "disabled" : ""}>加入房间 →</button></form>`;
  else if (modal === "license") {
    const paragraphs = licenseText.trim().split(/\r?\n\r?\n/).map(text => `<div>${esc(text)}</div>`);
    content = `<div class="eyebrow">出包魔法师 · v${version}</div><h2>开源许可</h2>
      <div class="license-text" lang="en">${paragraphs.join("\n\n")}</div>
      <p>本项目为非官方同人实现。游戏名称和原作归其原权利人所有。第三方依赖保留各自的许可。</p>`;
  } else if (modal === "rules")
    content = `<div class="eyebrow">STANDARD RULES · 2–5 PLAYERS</div><h2>一份不出包的魔法指南。</h2><div class="rule-content"><h3>白天学读牌，夜晚迎战血月</h3><p>所有 AI 都选择血月时，桌面会变成血月之夜。如果开启学习模式，桌面始终保持白昼。学习模式最多允许一名真人，导师只站在这一席的视角。若全是内置 AI，可以跟着行动席位单步演示。持有率是手中至少有一块的估计概率，翻开推演笔记可查看牌堆数量估计和选招比较。也可以收起提示，出招后再回看。点「试走」可以在纸上挑结果、换骰点。喜欢哪一手，点「留下这一手」存成自己的课间题。每轮结束时打开「课后小笺」，能挑以前的出招重新选。本轮复盘还可以点「翻牌对答案」，考考弦钥猜得准不准。</p><h3>01 · 看别人的，猜自己的</h3><p>共 36 块魔法石，编号 1～8，每种数量等于编号。每人 5 块，自己的要到本轮结束才看得见。生命初始和上限都是 6。两人局公开移除 12 块，三人局 6 块；另留 4 块秘密石。</p><h3>02 · 施法，然后决定要不要收手</h3><p>每回合至少尝试一次。猜中则移除一块并结算法术，可继续施放不小于上一次编号的法术。猜错失去 1 生命，回合结束；龙的反噬改为掷骰失去 1～3 生命。结束回合补满 5 块，牌堆不足则尽量补。</p><h3>03 · 每一轮都离塔顶更近</h3><p>任意玩家死亡或有人清空手牌，本轮立即结束。清空者得 3 分，其他人生命归零、不得分。击杀者得 3 分，其他存活者得 1 分。反噬自杀则其余存活者各得 1 分。存活者每块秘密石额外得 1 分。</p><p>每轮重新洗全部石头并恢复 6 生命，由上轮结束行动者的下家开始（首尾相邻）。有人累计达到 8 分，整场结束。同时达到 8 分的人先比本轮得分，再比余血。两项都相同就共同获胜。线上起始玩家由房主按最年长者选择，违规编号会被界面阻止。</p><h3>04 · 认识你的魔法</h3>${spells.map((s, i) => `<div class="rule-spell" style="--spell:${s.color}">${icon(s.icon)}<div><b>${i + 1} · ${s.name} × ${i + 1}</b><p>${s.desc}</p></div></div>`).join("")}<p>秘密石仅持有者可见；4 号成功后选取，秘密石用尽则无效果。内置 AI 自动行动；外部 AI 需自行连接程序。所有难度都遵守相同的隐藏信息规则。每轮结束和游戏结束后，玩家可以看到自己的手牌；全内置 AI 对局的观战者可以看到所有 AI 的手牌。</p><a href="https://www.rulespal.com/abracada-what/rulebook" target="_blank" rel="noopener">查看标准规则书 ↗</a></div>`;
  else if (modal.startsWith("spell:")) {
    const i = Number(modal.split(":")[1]),
      s = spells[i];
    content = `<div class="spell-detail" style="--spell:${s.color}">${icon(s.icon)}<div class="eyebrow">SPELL 0${i + 1} · ${i + 1} STONES</div><h2>${s.name}</h2><p>${s.desc}</p><button class="primary" data-modal="create">去试试这道咒语 →</button></div>`;
  } else if (modal === "agents")
    content = `<div class="eyebrow">BRING YOUR OWN INTELLIGENCE</div><h2>为你的 AI 开放的座位。</h2><p>凭证可控制对应 AI 席位。每个客户端先读取 difficulty，以该难度发送 ready 确认，再轮询 state 并提交 actions。请妥善保存，不要分享给对手。</p><pre id="agent-output">正在读取接口凭证…</pre><p class="form-hint">完整协议见项目 docs/API.md；内置 AI 自动运行；这些凭证仅用于外部接入或调试。</p>`;
  if (notebook && replay) content = replay.warning() + content;
  return `<div class="modal-backdrop"><section class="modal ${modal === "rules" || modal === "license" || modal==="history" || notebook ? "wide" : ""} ${modal.startsWith("profile:") ? "profile-modal" : notebook ? "notes-modal" : ""}" role="dialog" aria-modal="true" aria-label="${modal==="history"?"星塔记事":modal === "rules" ? "玩法指南" : modal === "license" ? "开源许可" : modal === "recap" ? "弦钥的课后小笺" : modal === "review" ? "回看我的出招" : modal === "notes" ? "推演笔记" : modal.startsWith("profile:") ? "角色介绍" : "房间设置"}" tabindex="-1"><button class="close" aria-label="关闭" data-close>×</button>${content}</section></div>`;
}
function render() {
  const focused = document.activeElement as HTMLInputElement | null;
  const id = focused?.id;
  const history = document.querySelector<HTMLElement>(".event-list");
  const past = (history?.scrollTop ?? 0) > 4 ? history : null;
  const pastTop = past?.scrollTop ?? 0, pastHeight = past?.scrollHeight ?? 0;
  setScene(replay?.room ?? (home ? null : room));
  if (modal) replay?.pause();
  app.innerHTML = `${header()}${replay ? replay.html() : home ? landing() : room ? roomView(room) : '<main class="loading">✧<p>正在为你点亮魔法阵…</p><button class="secondary" data-home>返回大厅</button></main>'}<footer><span>✧ &nbsp; 出包魔法师 · ${replay ? "白昼复盘" : home ? "星塔之夜" : {stars:"星塔之夜", day:"白昼课堂", blood:"血月之夜"}[mode(room)]}</span><span>v${version} · 非官方同人实现 · 标准规则</span><button class="license-link" data-modal="license" title="查看 MIT 许可">© 2026 orangebird · MIT</button><button class="text-btn" data-modal="rules">让魔法发生。</button></footer><input type="file" id="replay-file" aria-label="导入整局回放" accept=".json,application/json" hidden>${dialog()}`;
  if (past) {
    const log = document.querySelector<HTMLElement>(".event-list");
    if (log) log.scrollTop = pastTop + log.scrollHeight - pastHeight;
  }
  if (modal) {
    document.querySelector<HTMLElement>(".modal")?.focus();
    if (id) document.getElementById(id)?.focus();
  }
  bind();
  if (!modal) playSpellEffects();
}
function openModal(which: string) {
  const room = studyRoom();
  modal = which;
  if (which==="recap" && room?.review_sequence) {
    void openRecap(room);
    return;
  }
  if (which==="review" && room?.review_sequence) {
    void loadReview(room);
    return;
  }
  render();
  if (which === "agents")
    api(`/rooms/${session!.code}/agents`)
      .then((data) => {
        const el = document.querySelector("#agent-output");
        if (el)
          el.textContent = JSON.stringify(
            {
              base_url: location.origin + "/api",
              room: session!.code,
              ...data,
            },
            null,
            2,
          );
      })
      .catch((e) => toast(e.message));
}
function bind() {
  bindReplay();
  const room = studyRoom();
  if (modal==="history" && room?.game) bindArchive(room,room.game);
  const wireNotes = (r:Room,g:Game,l:Lesson,trail=g.events,attempt?:number)=>{
    bindNotes(r,g,l,attempt);
    const previous=l.analysis?.revisit?.number;
    if (previous && r.seat===l.seat) {
      document.querySelector<HTMLButtonElement>("[data-prior]")?.addEventListener("click",()=>{
        if (room?.code!==r.code || !["notes","review"].includes(modal??"")) return;
        const from=modal==="review" && reviewMode!=="normal"?"fromRecap":"normal";
        void loadReview(r,previous,from);
      });
    }
    bindKeep(g,l,trail,async()=> replay ? replay.observations(g.sequence) :
      api(`/rooms/${r.code}/observations/${g.sequence+1}`));
  };
  if (modal==="notes" && room?.game && lesson) wireNotes(room,room.game,lesson);
  if (modal==="recap" && room && recap) {
    document.querySelector<HTMLButtonElement>("[data-recap-reveal]")!.onclick=()=>{
      showChoices=!showChoices;
      const more=document.querySelector<HTMLDetailsElement>(".recap-more")?.open;
      render();
      if (more) document.querySelector<HTMLDetailsElement>(".recap-more")!.open=true;
      document.querySelector<HTMLButtonElement>("[data-recap-reveal]")?.focus();
    };
    document.querySelectorAll<HTMLButtonElement>("[data-quiz],[data-open-turn]").forEach(btn=>{
      btn.onclick=()=>{
        const q=btn.dataset.quiz,n=Number(q??btn.dataset.openTurn);
        if (room && recap?.entries.some(x=>x.number===n)) void loadReview(room,n,q?"quiz":"fromRecap");
      };
    });
  }
  if (modal==="review" && room && reviewError) {
    document.querySelector<HTMLButtonElement>("[data-retry-review]")!.onclick=()=>{
      if (room) void loadReview(room,reviewNumber,reviewMode);
    };
  }
  if (modal==="review" && room && review && reviewMode==="quiz") {
    document.querySelectorAll<HTMLButtonElement>(".redo-question [data-attempt], [data-skip-quiz]").forEach(btn=>{
      btn.onclick=()=>{
        const attempt=btn.dataset.attempt;
        reviewMode=attempt===undefined?"fromRecap":Number(attempt);
        render();
      };
    });
  } else if (modal==="review" && room && review) {
    const chosen=typeof reviewMode==="number"?reviewMode:index(review.action);
    wireNotes(room,review.game,review.lesson,review.trail,chosen);
    bindAnswers(review.lesson,index(review.action),typeof reviewMode==="number"?reviewMode:undefined);
    const jump=(n:number)=>{
      if (room && review?.decisions?.includes(n)) void loadReview(room,n,reviewMode==="normal"?"normal":"fromRecap");
    };
    document.querySelectorAll<HTMLElement>("[data-review-step]").forEach(el=>
      el.onclick=()=>jump(Number(el.dataset.reviewStep)));
    document.querySelector<HTMLSelectElement>("[data-review-jump]")?.addEventListener("change",ev=>
      jump(Number((ev.currentTarget as HTMLSelectElement).value)));
  }
  document.querySelectorAll<HTMLElement>("[data-quick]").forEach(el =>
    el.onclick = () => void quickAiGame(el.dataset.quick));
  document.querySelectorAll<HTMLElement>("[data-profile]").forEach(el =>
    el.onclick = () => openModal("profile:" + el.dataset.profile));
  document.querySelectorAll<HTMLButtonElement>("[data-playback]").forEach(el => {
    el.disabled ||= busy;
    el.onclick = () => void mutate("playback", {revision: room!.revision, playback: el.dataset.playback});
  });
  document.querySelector<HTMLElement>("[data-hints]")?.addEventListener("click", () => {
    showHints = !showHints;
    if (showHints) sessionStorage.removeItem(hintsKey);
    else sessionStorage.setItem(hintsKey,room!.code);
    if (showHints && !lesson && room) void loadLesson(room);
    render();
  });
  document.querySelector<HTMLElement>("[data-retry-lesson]")?.addEventListener("click", () => {
    void loadLesson(room!);
    render();
  });
  document.querySelectorAll<HTMLElement>("[data-home]").forEach(
    (el) =>
      (el.onclick = (e) => {
        e.preventDefault();
        home = true;
        window.scrollTo(0, 0);
        modal = "";
        render();
      }),
  );
  document.querySelectorAll<HTMLElement>("[data-resume]").forEach(
    (el) =>
      (el.onclick = () => {
        home = false;
        render();
        void refresh();
      }),
  );
  document
    .querySelectorAll<HTMLElement>("[data-modal]")
    .forEach((el) => (el.onclick = () => openModal(el.dataset.modal!)));
  document
    .querySelector<HTMLElement>("[data-quick-ai]")
    ?.addEventListener("click", () => void quickAiGame());
  document
    .querySelectorAll<HTMLElement>("[data-spell]")
    .forEach(
      (el) => (el.onclick = () => openModal("spell:" + el.dataset.spell)),
    );
  document
    .querySelector<HTMLElement>("[data-close]")
    ?.addEventListener("click", () => {
      modal = "";
      render();
    });
  document
    .querySelector<HTMLElement>(".modal-backdrop")
    ?.addEventListener("click", (e) => {
      if (e.target === e.currentTarget) {
        modal = "";
        render();
      }
    });
  document
    .querySelector<HTMLSelectElement>("#first")
    ?.addEventListener(
      "change",
      (e) => (first = Number((e.target as HTMLSelectElement).value)),
    );
  document
    .querySelector<HTMLElement>("[data-start]")
    ?.addEventListener(
      "click",
      () => void mutate("start", { revision: room!.revision, first }),
    );
  document
    .querySelector<HTMLElement>("[data-copy]")
    ?.addEventListener("click", () => {
      navigator.clipboard
        .writeText(`${location.origin}${location.pathname}?room=${room!.code}`)
        .then(() => toast("邀请链接已复制"))
        .catch(() => toast(`房间码：${room!.code}`));
    });
  document
    .querySelector<HTMLElement>("[data-agents]")
    ?.addEventListener("click", () => openModal("agents"));
  const move = (action: Action) =>
    void mutate("actions", { revision: room!.revision, action });
  document
    .querySelectorAll<HTMLButtonElement>("[data-cast]")
    .forEach(
      (el) =>
        (el.onclick = () =>
          move({ type: "cast", spell: Number(el.dataset.cast) })),
    );
  document
    .querySelectorAll<HTMLButtonElement>("[data-secret]")
    .forEach(
      (el) =>
        (el.onclick = () =>
          move({ type: "take_secret", index: Number(el.dataset.secret) })),
    );
  document
    .querySelector<HTMLElement>("[data-stop]")
    ?.addEventListener("click", () => move({ type: "stop" }));
  document
    .querySelector<HTMLElement>("[data-next]")
    ?.addEventListener("click", () => move({ type: "next_round" }));
  document.querySelector<HTMLElement>("[data-rematch]")?.addEventListener("click",()=>{
    if (!room || busy) return;
    const config=sameTable(room);
    if (config) void createLobby(config,room.learning && !showHints);
  });
  bindSetup(difficultyOptions);
  document
    .querySelectorAll<HTMLSelectElement>("[data-ai-difficulty]")
    .forEach(
      (el) =>
        (el.onchange = () =>
          void mutate("agents/config", {
            revision: room!.revision,
            seat: Number(el.dataset.aiDifficulty),
            difficulty: el.value,
          })),
    );
  document
    .querySelector<HTMLFormElement>("#create-form")
    ?.addEventListener("submit", e => {
      e.preventDefault();
      const d = new FormData(e.currentTarget as HTMLFormElement);
      void createLobby({
        name: d.get("name"),
        player_name: d.get("player_name"),
        players: Number(d.get("players")),
        ai_count: Number(d.get("ai_count")),
        ai_driver: d.get("ai_driver") || "builtin",
        participate: d.has("participate"),
        learning: d.has("learning"),
        ai_difficulties: Array.from(
          { length: Number(d.get("ai_count")) },
          (_, i) => d.get("ai_difficulty_" + i) || "normal",
        )
      });
    });
  document
    .querySelector<HTMLFormElement>("#join-form")
    ?.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (busy) return;
      const form = e.currentTarget as HTMLFormElement,
        d = new FormData(form);
      busy = true;
      (form.querySelector("button") as HTMLButtonElement).disabled = true;
      try {
        remember(
          await api(
            `/rooms/${String(d.get("code")).toUpperCase()}/join`,
            { name: d.get("name") },
            false,
          ),
        );
        modal = "";
        await refresh();
      } catch (err) {
        toast((err as Error).message);
      } finally {
        busy = false;
        render();
      }
    });
}
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && modal) {
    modal = "";
    render();
  }
  if (e.key === "Tab" && modal) {
    const els = Array.from(
      document.querySelectorAll<HTMLElement>(
        ".modal button:not([disabled]),.modal input,.modal select,.modal a,.modal summary",
      ),
    ).filter(el=>el.getClientRects().length>0);
    const f = els[0],
      l = els[els.length - 1];
    if (
      e.shiftKey &&
      (document.activeElement === f ||
        document.activeElement === document.querySelector(".modal"))
    ) {
      e.preventDefault();
      l?.focus();
    } else if (!e.shiftKey && document.activeElement === l) {
      e.preventDefault();
      f?.focus();
    }
  }
});
render();
if (location.hash === "#replay") {
  try {
    const saved = JSON.parse(sessionStorage.getItem(replayKey) || "null");
    if (saved?.file) {
      home = !session || saved.home === true;
      void openReplay(async () => saved.file, saved.seat);
    } else forgetReplay();
  } catch { forgetReplay(); }
} else if (new URLSearchParams(location.search).has("room") && !session)
  openModal("join");
async function poll() {
  await refresh();
  window.setTimeout(poll, 300);
}
void poll();
