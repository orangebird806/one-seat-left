export type Action =
  | { type: "cast"; spell: number }
  | { type: "stop" }
  | { type: "take_secret"; index: number }
  | { type: "next_round" };
type Player = {
  hp: number;
  score: number;
  hand_count: number;
  hand: number[] | null;
  secret_count: number;
  secrets: number[] | null;
};
export type Game = {
  viewer: number | null;
  sequence: number;
  last_transition: null | { sequence: number; player: number; action: Action; success: boolean | null };
  phase: string;
  players: Player[];
  turn: number;
  round: number;
  minimum: number;
  board: number[];
  deck_count: number;
  secret_slots: number[];
  legal_actions: Action[];
  winners: number[];
  result: null | { reason: string; winner: number | null; gains: number[] };
  events: {
    round: number;
    player: number;
    kind: string;
    spell: number | null;
    die: number | null;
    hp_changes?: number[];
  }[];
};
export type Room = {
  code: string;
  name: string;
  revision: number;
  is_host: boolean;
  seat: number | null;
  seats: {
    name: string;
    kind: string;
    occupied: boolean;
    ready: boolean;
    difficulty: string | null;
    driver: "external" | "builtin";
    ai_version: string | null;
  }[];
  game: Game | null;
  learning: boolean;
  lesson_seat: number | null;
  review_sequence: number | null;
  replay_available?: boolean;
  playback: "auto" | "paused" | "step" | null;
};
export const spells = [
  {
    name: "古代巨龙",
    short: "全场伤害",
    desc: "掷 1～3 骰，其他所有人受到等量伤害。施放失败时，你受到骰子点数的反噬。",
    color: "#ed986f",
    icon: "dragon",
  },
  {
    name: "黑暗幽灵",
    short: "汲取生命",
    desc: "其他所有人失去 1 点生命，你恢复 1 点生命。",
    color: "#b9a0f0",
    icon: "ghost",
  },
  {
    name: "甜蜜的梦",
    short: "骰子治疗",
    desc: "掷 1～3 骰，恢复等量生命，最高 6 点。",
    color: "#e9b7d5",
    icon: "moon",
  },
  {
    name: "猫头鹰",
    short: "秘密奖励",
    desc: "选择并私下查看一块秘密石。它不能施放；本轮存活时，每块额外加 1 分。",
    color: "#ceaf7b",
    icon: "owl",
  },
  {
    name: "闪电风暴",
    short: "↑↓ 攻击上下方",
    desc: "上方和下方邻座各失去 1 点生命。首尾相邻；两人局对手只受到 1 点伤害。",
    color: "#e4c969",
    icon: "bolt",
  },
  {
    name: "暴风雪",
    short: "↓ 攻击下方玩家",
    desc: "下方邻座失去 1 点生命（座位编号 +1）。最下方攻击最上方，首尾相邻。",
    color: "#86c5df",
    icon: "snow",
  },
  {
    name: "火球术",
    short: "↑ 攻击上方玩家",
    desc: "上方邻座失去 1 点生命（座位编号 -1）。最上方攻击最下方，首尾相邻。",
    color: "#ee9b81",
    icon: "fire",
  },
  {
    name: "魔法药水",
    short: "恢复生命",
    desc: "恢复 1 点生命，最高 6 点。之后本回合只能继续施放 8 号。",
    color: "#9ac8b1",
    icon: "potion",
  },
];
export const difficulties: Record<string, string> = {
  easy: "简单",
  normal: "标准",
  hard: "困难",
  expert: "血月",
};
export const esc = (s: unknown) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );

export function hearts(hp: number, delta = 0, elapsed = 0) {
  const marks = Array.from({length:6}, (_,j) => {
    const state = j < hp ? "alive" : "";
    const change = j < hp && j >= hp-delta ? "hp-up" : j >= hp && j < hp-delta ? "hp-down" : "";
    return `<span aria-hidden="true" class="${state} ${change}">♥</span>`;
  });
  return `<span class="hp" style="--elapsed:${-elapsed}ms" role="img" aria-label="${hp} 点生命">${marks.join("")}</span>`;
}
