import { Action, Game, Room, difficulties, esc, hearts, spells } from "./table";
import { CastClock, seatEffect } from "./chants";
import { portrait, setNames } from "./cast";
import { finishReason } from "./results";
import "./replay.css";

// Replays never own a room or a token. Only the replay, its perspective and
// the requested page go to the same game server for deterministic playback.
export type ReplayFile = {
  format: string;
  ruleset: string;
  seed: string;
  first: number;
  focus: number;
  seats: ({ kind: "human" } | { kind: "ai"; difficulty: string; driver: "builtin" | "external" })[];
  actions: [number, Action][];
  scores: number[];
  winners: number[];
  uncertain_secrets?: number[];
};
type Pages = { frames: Game[]; hands: number[][] };
type Request = (body: unknown) => Promise<any>;
const face = (n: number) => spells[n-1].name;
const decision = (a: Action) => a.type === "cast" || a.type === "stop";

export async function readReplay(input: File): Promise<ReplayFile> {
  if (!input.size || input.size > 256 * 1024) throw new Error("请选一份 256 KB 以内的整局回放。");
  let file;
  try { file = JSON.parse((await input.text()).replace(/^\uFEFF/, "")); }
  catch { throw new Error("读不到回放，请选择游戏导出的 .replay.json 文件。"); }
  if (file?.format !== "trouble-magician-replay-v1" || !Array.isArray(file.actions)) {
    throw new Error("请选择整局回放文件。单手复现文件和房间存档不能直接导入。");
  }
  return file;
}

export function downloadReplay(file: ReplayFile) {
  const data = new Blob([JSON.stringify(file) + "\n"], { type: "application/json" });
  const url = URL.createObjectURL(data);
  const a = document.createElement("a");
  a.href = url;
  const date = new Date();
  const stamp = new Date(date.getTime() - date.getTimezoneOffset()*60000)
    .toISOString().slice(0,19).replace(/[T:]/g, "-");
  a.download = `magician-${stamp}-${file.seats.length}p.replay.json`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 15000);
}

export class ReplayTable {
  readonly room: Room;
  readonly decisions: number[];
  private readonly starts: number[];
  private readonly frames: Game[];
  private readonly hands: number[][];
  private cursor = 0;
  private freshCast?: CastClock;
  private speed = 1;
  private reveal = false;
  private playing = false;
  private timer?: number;

  private constructor(
    readonly file: ReplayFile, readonly seat: number, pages: Pages,
    private readonly request: Request, old?: ReplayTable,
  ) {
    this.frames = pages.frames;
    this.hands = pages.hands;
    this.decisions = file.actions.flatMap(([i, action], k) => i === seat && decision(action) ? [k+1] : []);
    this.starts = this.frames.flatMap((g, k) => !k || g.round !== this.frames[k-1].round ? [k] : []);
    this.cursor = old?.cursor ?? 0;
    this.speed = old?.speed ?? 1;
    this.reveal = old?.reveal ?? false;
    this.room = {
      code: "REPLAY", name: "白昼复盘", revision: this.last, is_host: false,
      seat, seats: file.seats.map((s,i) => ({
        name: s.kind === "human" ? `${i+1} 号玩家` : s.driver === "builtin" ? `星塔魔法师 ${i+1}` : `外接 AI · ${i+1}`,
        kind: s.kind, occupied: true, ready: true, ai_version: null,
        difficulty: s.kind === "ai" ? s.difficulty : null,
        driver: s.kind === "ai" ? s.driver : "external",
      })),
      learning: true, lesson_seat: seat, playback: null,
      review_sequence: this.decisions.at(-1) ?? null, game: this.frames[this.last],
    };
    setNames(this.room);
  }

  static async load(file: ReplayFile, request: Request, seat?: number, old?: ReplayTable) {
    const pages: Pages = await request({ replay: file, page: "table", seat });
    return new ReplayTable(file, seat ?? file.focus, pages, request, old);
  }

  study(page: "recap" | "review", number?: number) {
    return this.request({ replay: this.file, seat: this.seat, page, number });
  }
  private get last() { return this.frames.length - 1; }
  private get frame() { return this.frames[this.cursor]; }

  // Keep single-question exports just as private as at a live classroom.
  // The optional face-up hand is never an input to the teacher or a quiz.
  observations(sequence: number): Game[] {
    const views = this.frames.slice(0, sequence+1);
    const trail = views.flatMap(g => g.events)
      .filter(e => e.round === this.frames[sequence].round && e.kind !== "round_start");
    return views.map((g,i) => ({ ...g, events: i === sequence ? trail : [] }));
  }

  // The existing after-round hand exercise needs the complete round, including
  // the ending hand, even if it isn't the last round of this match.
  endOfRound(round: number): Game {
    const start = this.starts[round-1], end = (this.starts[round] ?? this.frames.length)-1;
    const g = this.frames[end];
    return {
      ...g, events: this.frames.slice(start, end+1).flatMap(f => f.events),
      players: g.players.map((p,i) => i === this.seat ? {...p, hand: this.hands[end]} : p),
    };
  }

  warning() {
    const picks = this.file.uncertain_secrets;
    if (!picks?.length) return "";
    const label = picks.map(n => {
      const action = this.file.actions[n-1][1];
      return action.type === "take_secret" ? `第 ${n} 手按第 ${action.index+1} 格` : "";
    }).join("、");
    return `<p class="replay-warning">旧局还原 · ${label}推演。原选石位置不确定，可能影响后续读牌。</p>`;
  }

  private label(i: number) {
    const s = this.room.seats[i];
    return s.kind === "ai" ? `${i+1} 号 · ${esc(s.name)}` : esc(s.name);
  }

  private describe(g: Game) {
    const t = g.last_transition;
    if (!t || t.action.type === "next_round") return `第 ${g.round} 轮开始 · ${g.turn+1} 号先手`;
    if (t.action.type === "stop") return "收手" + (this.frames[g.sequence-1].deck_count > g.deck_count ? "并补牌" : "");
    if (t.action.type === "take_secret")
      return this.file.uncertain_secrets?.includes(g.sequence) ? "选取秘密石 · 格位待确认" :
        `取走秘密石 ${t.action.index+1}`;
    const die = g.events[0]?.die;
    return `${face(t.action.spell)}${die ? " · 骰 " + die : ""} ${t.success ? "✓" : "×"}`;
  }

  private timeline() {
    const g = this.frame;
    const start = this.starts[g.round-1], end = this.starts[g.round] ?? this.frames.length;
    return this.frames.slice(start, end).map((f, k) => {
      const n = start + k, t = f.last_transition, actor = t?.player;
      const mine = actor === this.seat && k > 0;
      return `<li class="${mine ? "mine" : ""} ${n>this.cursor ? "later" : ""}">
        <button data-seek="${n}" aria-current="${n === this.cursor ? "step" : "false"}">
          <small>${n || "✦"}</small><b>${k ? (mine ? "你" : actor!+1+" 号") : "开局"}</b>
          <span class="${t?.success === false ? "miss" : ""}">${this.describe(f)}</span>
        </button>
        ${mine && t && decision(t.action) ? `<button class="line-note" data-read="${n}" aria-label="复盘第 ${n} 手">笔记</button>` : ""}
      </li>`;
    }).join("");
  }

  // Match the actual table, including the previous seal after a stop or owl.
  private latestCall() {
    for (let k=this.cursor; k>0 && this.frames[k].round===this.frame.round; k--) {
      const e = this.frames[k].events[0];
      if (e?.kind === "cast" || e?.kind === "miscast") return {number:k, e};
    }
  }

  private board() {
    const g = this.frame, call = this.latestCall();
    return g.players.map((p,i) => {
      const fx = seatEffect(this.room, i, call, this.freshCast);
      const s = this.room.seats[i], me = this.seat === i;
      const hand = p.hand ?? (this.reveal || g.result ? this.hands[this.cursor] : null);
      const stones = hand ? hand.map(k =>
        `<span class="replay-stone" style="--chip:${spells[k-1].color}" title="${face(k)}">${k}<small>${face(k)}</small></span>`
      ).join("") : `<span class="replay-stone hidden-face">✧</span>`.repeat(p.hand_count);
      const secret = p.secrets?.map(face).join("、");
      const assumed = this.file.uncertain_secrets?.some(n => n <= this.cursor &&
        this.frames[n].round === g.round && this.file.actions[n-1][0] === i);
      const gain = g.result ? `<em>＋${g.result.gains[i]}</em>` : "";
      return `<li data-seat="${i}" class="replay-seat ${me?"pov":""} ${!g.result && g.turn===i ? "acting":""}">
        ${fx.face(s.kind === "ai" ? portrait(s.difficulty, "", false) : `<span class="seat-star">✧</span>`)}
        <div class="replay-who"><b>${this.label(i)}${me ? " · 你" : ""}</b>
          <div class="replay-score">${hearts(p.hp, fx.delta, fx.elapsed)}<span>${p.score} 分${gain}</span></div></div>
        <div class="replay-cards">${stones || "<small>已清空</small>"}</div>
        ${p.secret_count ? `<div class="replay-secrets">秘密石 · ${secret ? (assumed ? "推定 " : "") + secret : p.secret_count+" 块"}</div>` : ""}
      </li>`;
    }).join("");
  }


  private status() {
    const g = this.frame;
    if (g.phase === "finished") {
      const names = g.winners.map(i => this.label(i)).join("、");
      const why = finishReason(g.players.map(p=>p.score), g.result!.gains, g.players.map(p=>p.hp), g.winners);
      return `<strong>${names} 登顶星塔</strong><span>${why}</span>`;
    }
    if (g.result) return `<strong>第 ${g.round} 轮结算</strong><span>${g.result.winner === null ? "反噬出局" :
      this.label(g.result.winner) + (g.result.reason === "empty_hand" ? " 清空手牌" : " 击倒对手")} · 下轮 ${g.turn+1} 号先手</span>`;
    const mine = this.seat === g.turn;
    return `<strong>${mine ? "轮到你" : this.label(g.turn)}${g.phase==="choose_secret" ? "选择秘密石" : "施法"}</strong>
      <span>${g.phase==="choose_secret" ? "翻开后只对自己可见" : `可以从 ${g.minimum} 号开始念${g.legal_actions.some(a=>a.type==="stop") ? "，也可以收手" : ""}`}</span>`;
  }

  private guide() {
    // The board is shown *before* the next action. Never pass a post-cast
    // observation to the tutor, even when jumping directly from the log.
    const current = this.decisions.includes(this.cursor+1) ? this.cursor+1 : undefined;
    const next = this.decisions.find(n=>n>this.cursor+1);
    const prev = this.decisions.slice().reverse().find(n=>n<this.cursor+1);
    const n = current ?? this.decisions.slice().reverse().find(n=>n<=this.cursor) ?? next;
    const text = current ? "换作你，现在想念哪一句？" : n ? `要不要翻回第 ${n} 手，再想一次？` : "这一席还没来得及出招。";
    return `<section class="replay-guide">
      ${portrait("guide","",false)}
      <div><small>白昼导师 · 弦钥</small><b>${text}</b></div>
      <div class="study-buttons">
        ${n ? `<button type="button" data-retry-move="${n}">重选一遍</button>
          <button type="button" data-read="${n}" class="ink">第 ${n} 手笔记 ↗</button>` : ""}
      </div>
      <div class="study-jumps">
        <button type="button" ${prev ? `data-seek="${prev-1}"` : "disabled"}>← 上次出招</button>
        <span>${this.seat+1} 号视角 · 共 ${this.decisions.length} 手</span>
        <button type="button" ${next ? `data-seek="${next-1}"` : "disabled"}>下次出招 →</button>
      </div>
    </section>`;
  }

  html() {
    const g = this.frame, n = this.cursor, last = this.last;
    const t = g.last_transition;
    const caption = t && t.action.type!=="next_round" ? `${t.player+1} 号 · ` : "";
    return `<main class="replay-page">
      <div class="replay-title">
        <div><div class="eyebrow">☀　白昼课堂　/　整局回放</div>
          <h1>赛后复盘 <small>${this.starts.length} 轮 · ${last} 手</small></h1></div>
        <div class="replay-opt">
          <label>视角 <select data-replay-seat aria-label="复盘座位">
          ${this.room.seats.map((s,i)=>`<option value="${i}" ${this.seat===i?"selected":""}>${this.label(i)}${s.difficulty?" · "+difficulties[s.difficulty]:""}</option>`).join("")}
          </select></label>
          <button type="button" data-modal="recap" class="ink" ${this.decisions.length?"":"disabled"}>✧ 课后小笺</button>
        </div>
      </div>
      ${this.warning()}
      <section class="replay-deck" aria-label="回放进度">
        <div class="deck-buttons">
          <button data-seek="0" aria-label="回到开局" ${n?"":"disabled"}>⇤</button>
          <button data-seek="${n-1}" aria-label="上一手" ${n?"":"disabled"}>‹</button>
          <button class="ink" data-replay-play aria-pressed="${this.playing}">${this.playing ? "Ⅱ 暂停" : n===last ? "↺ 重播" : "▶ 播放"}</button>
          <button data-seek="${n+1}" aria-label="下一手" ${n===last?"disabled":""}>›</button>
          <button data-seek="${last}" aria-label="跳到终局" ${n===last?"disabled":""}>⇥</button>
        </div>
        <input type="range" aria-label="回放手数" data-scrub min="0" max="${last}" value="${n}" />
        <output>${n} / ${last}</output>
        <select aria-label="播放速度" data-replay-speed>
          ${[0.5,1,2,4].map(x=>`<option value="${x}" ${x===this.speed?"selected":""}>${x}×</option>`).join("")}
        </select>
        <select aria-label="跳至轮次" data-replay-round>
          ${this.starts.map((k,r)=>`<option value="${k}" ${g.round===r+1?"selected":""}>第 ${r+1} 轮</option>`).join("")}
        </select>
      </section>
      <div class="replay-columns">
        <div class="replay-desk">
          <div class="replay-now">
            <div>${this.status()}</div>
            <span>${n ? "第 "+n+" 手　" : ""}${caption}${this.describe(g)}</span>
          </div>
          <div class="replay-stock">
            <span>牌堆 <b>${g.deck_count}</b>　秘密石 <b>${g.secret_slots.length}</b></span>
            <label><input type="checkbox" data-reveal-hand ${this.reveal?"checked":""}/> 翻看自己的手牌</label>
          </div>
          <div class="replay-stage" style="--cast-time:${this.freshCast?.duration ?? 2450}ms">
            <ol class="replay-seats">${this.board()}</ol>
          </div>
          <div class="replay-board" aria-label="本轮已公开的魔法石">
            ${spells.map((s,i)=>`<span title="${s.name}，已公开 ${g.board[i+1]} 块"><b>${s.name}</b>${g.board[i+1]} / ${i+1}</span>`).join("")}
          </div>
          ${this.guide()}
        </div>
        <aside class="replay-events">
          <h2>第 ${g.round} 轮 · 行动记录</h2>
          <p>点一手看出招后的桌面，点笔记回到出招前。</p>
          <ol>${this.timeline()}</ol>
        </aside>
      </div>
      <p class="replay-fine">导师按当时看得见的线索推演。导出的整局回放可还原所有座位的牌。</p>
    </main>`;
  }

  beforeDecision(n: number) {
    this.pause();
    if (this.decisions.includes(n)) {
      this.cursor = n-1;
      this.freshCast = undefined;
    }
  }

  pause() {
    window.clearTimeout(this.timer);
    this.playing = false;
  }

  bind(render: () => void, changeSeat: (seat: number) => void,
       review: (number: number, quiz: boolean) => void, modal: boolean) {
    window.clearTimeout(this.timer);
    if (modal) return;
    const seek = (number: number, auto = false) => {
      if (!auto || number >= this.last) this.pause();
      this.cursor = Math.min(this.last, Math.max(0,number));
      this.freshCast = {number:this.cursor, at:Date.now(), duration:this.playing ? Math.min(2450, 1700 / this.speed) : 2450};
      render();
    };
    const root = document.querySelector<HTMLElement>(".replay-page")!;
    const el = <T extends HTMLElement>(selector: string) => root.querySelector<T>(selector)!;
    root.querySelectorAll<HTMLButtonElement>("[data-seek]").forEach(button => {
      button.onclick = () => seek(Number(button.dataset.seek));
    });
    root.querySelectorAll<HTMLButtonElement>("[data-read],[data-retry-move]").forEach(button => {
      button.onclick = () => {
        this.pause();
        review(Number(button.dataset.read ?? button.dataset.retryMove), !!button.dataset.retryMove);
      };
    });
    el<HTMLButtonElement>("[data-replay-play]").onclick = () => {
      if (this.playing) this.pause();
      else {
        if (this.cursor === this.last) this.cursor = 0;
        this.playing = true;
      }
      render();
      document.querySelector<HTMLButtonElement>("[data-replay-play]")?.focus({preventScroll:true});
    };
    const scrub = el<HTMLInputElement>("[data-scrub]");
    scrub.oninput = () => {
      this.pause();
      el("output").textContent = scrub.value+" / "+this.last;
      el("[data-replay-play]").textContent = "▶ 播放";
    };
    scrub.onchange = () => {
      seek(Number(scrub.value));
      document.querySelector<HTMLInputElement>("[data-scrub]")?.focus({preventScroll:true});
    };
    const round = el<HTMLSelectElement>("[data-replay-round]");
    round.onchange = () => seek(Number(round.value));
    const speed = el<HTMLSelectElement>("[data-replay-speed]");
    speed.onchange = () => {this.speed = Number(speed.value); render();};
    const seat = el<HTMLSelectElement>("[data-replay-seat]");
    seat.onchange = () => {this.pause(); seat.disabled = true; changeSeat(Number(seat.value));};
    el<HTMLInputElement>("[data-reveal-hand]").onchange = () => {this.reveal = !this.reveal; render();};
    const log = el(".replay-events ol"), current = el('[aria-current="step"]');
    log.scrollTop = current.getBoundingClientRect().top - log.getBoundingClientRect().top - log.clientHeight*.42;
    if (this.playing) this.timer = window.setTimeout(() => seek(this.cursor+1, true), 1700 / this.speed);
  }
}
