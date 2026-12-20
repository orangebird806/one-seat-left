import { Action, Game, esc, spells } from "./table";

export type Perspective = {seat:number|null; seats:{name:string}[]};

export type Trial = {
  kind: "count_only" | "uncalibrated" | "fresh_scores" | "health" | "score" | "ignore" | "unheard" | "quiet_turn" | "miss_mark" | "recount" | "keep_hit";
  after?: number;
  extra_hp?: SignalState & {hp:number; discretion:boolean};
  stone?: number | null;
  before?: number;
  counted?: number;
  sequence?: number;
  probabilities?: number[];
  hands?: number[];
  seat?: number;
  score?: number;
  hp?: number;
  spell: number;
  values: (number | null)[];
  discretion: boolean;
};

export type Echo = {
  quiet: number;
  counts_only: number;
  response_only: number;
  cues: [number, number][];
  responses?: number[];
  reversed?: number[];
};

export type SignalState = {spell:number; values:(number|null)[]};
export type ScoreReset = {seat:number; spell:number; values:(number|null)[]; discretion:boolean};
export type Signals = {
  can_read:boolean; states:SignalState[];
  sequence?: {quiet:SignalState;first:SignalState};
};

export type Payout = {gains: number[]; hp: number[]; winners: number[]};
export type Branch = {
  echo?: Echo | null;
  hit: boolean | null;
  die: number;
  secret: number;
  chance: number;
  value: number;
  follow: {
    spell: number; value: number; stop: number;
    alternative?: {spell:number; value:number; probability:number};
  } | null;
  next?: Branch[];
  payout: Payout | null;
};

export const factors = {
  settlement: "本轮直接结算",
  threats: "场上攻防与威胁",
  points: "分数与秘密石",
  health: "桌上血量",
  stones: "手牌与牌堆",
  hints: "交棒时的咏唱记录",
};
export type Factor = keyof typeof factors;

export type Finish = {
  spells: number[];
  chance: number;
  clear: boolean;
  dice: number[];
  targets: number[];
  gain: number;
  awards?: {chance:number; die:number; payout:Payout}[];
};

export type Line = {
  limits?: number[];
  without_follow?: number[];
  finishes?: Finish[];
  prizes?: {when_won:number; without:number[]};
  spell: number;
  value: number;
  one_cast: number;
  factors: Record<Factor, number>;
  occlusion?: Record<Factor, number>;
  branches: Branch[];
  outcomes: {
    clear: number; strike: number; backfire: number; pass: number;
    settlement?: {
      win:number; split:number; share:number; loss:number; another_round:number;
    };
    next: {
      continue_round: number; clear: number; backfire: number; hit_us: number; hit_others: number;
    } | null;
  };
};

export type Swap = {
  stone: number;
  alternatives: {stone:number;normal:number;chosen:number}[];
};
export type Listener = {
  seat: number;
  visible: number[];
  average: number[];
  costs: number[];
  without: number;
  swaps?: Swap[];
};

// The optional fields allow saved exercises from earlier previews to open.
export type Misdirection = {
  normal: number;
  replies: number[];
  trust_change?: number;
  guard_change?: number;
  ignore_change?: number;
  winning_rolls?: number[][];
  ordinary?: number; expected?:number; weights?:number[]; margin?:number; checks?:boolean[];
};

export type ConfidencePoint = SignalState & { probability:number; hit?:number; discretion:boolean };
export type Confidence = { earlier:boolean; stone:number|null; points:ConfidencePoint[] };

export type Revisit = {
  carried?: SignalState;
  number:number; spell:number; advised:number; secret:number; expanded:boolean;
  chance:number; probabilities:number[]; expected:NonNullable<Branch["follow"]>;
  tests?: {hand?:SignalState; scope:SignalState; table?:SignalState; hand_scope?:SignalState};
};

export type Analysis = {
  confidence?: Confidence;
  revisit?: Revisit;
  repeat?: {number:number;spell:number;first:number;pair:number;secret:number;conditional:number};
  initial: number;
  score_resets?: ScoreReset[];
  reference: number;
  lines: Line[];
  tests: Trial[];
  signals?: Signals | null;
  discretion: {normal:number; advantage:number[]; listeners:Listener[]; limit:number} | null;
  misdirection: Misdirection | null;
  declined?:Misdirection;
};

export type Clue = {
  sequence: number; player: number; action: Action; success: boolean|null;
  without: number[]; with: number[];
  chances: ([number,number]|null)[];
};
export type ReadingSnapshot = {hands:number[]; probabilities:number[]};
export type ReadingStep = Pick<Clue,"sequence"|"player"|"action"|"success"> & {before:ReadingSnapshot};
export type HandHistory = {
  from_count:boolean;
  steps:ReadingStep[];
  heard: ReadingSnapshot;
  revisions: {stone:number;without:ReadingSnapshot}[];
};
export type Lesson = {
  version: string;
  seat: number;
  sequence: number;
  action: Action | null;
  reason: "observing" | "secret" | "only_action" | "plan" | "conceal" | "feint";
  probabilities: number[];
  physical: number[];
  mean_deck: number[];
  mean_hand: number[];
  calls: number[];
  misses: number[];
  draws_after_miss: (number|null)[];
  unseen: number[];
  alternatives: number;
  estimates: { action: Action; value: number; visits: number }[];
  hands: { stones: number[]; probability: number; counted?: number|null }[];
  analysis: Analysis | null;
  clues: Clue[];
  reading?: HandHistory;
};

export function pct(value: number, digits = 0): string {
  const n = Math.max(0, Math.min(1, value));
  const label = +(100 * n).toFixed(digits);
  const unit=10**(-digits);
  if (n > 1e-12 && !label) return "＜" + unit + "%";
  if (n < 1 - 1e-12 && label === 100) return "＞" + (100-unit) + "%";
  return label + "%";
}
export function points(value: number, digits = 1): string {
  const label = +(100 * Math.abs(value)).toFixed(digits);
  if (Math.abs(value)<1e-12) return "0";
  return (value>0 ? "+" : "−") + (label || (digits===2 ? "＜0.01" : "＜0.1"));
}
export const count = (n: number) => n > 1e-9 && n < .005 ? "＜0.01" : n.toFixed(2);
export const name = (id: number) => id ? spells[id - 1].name : "收手";
export const cast = (id: number) => id ? "念" + name(id) : "收手";
export const full = (id: number) => id ? `${id} · ${name(id)}` : "收手";
export const index = (a: Action | null) => a?.type === "cast" ? a.spell : 0;
export const seat = (r: Perspective, i: number) => {
  if (i === r.seat) return "你";
  const text = r.seats[i]?.name || "";
  return text && Array.from(text).length<=7 ? esc(text) : `${i+1} 号`;
};
export function target(g:Game, l:Lesson, s:number) {
  const n = g.players.length;
  return g.players.flatMap((p,i) => {
    const off = (i + n - l.seat) % n;
    return off && (s <= 2 && s > 0 || ((s === 5 || s === 6) && off === 1) ||
      ((s === 5 || s === 7) && off === n - 1)) ? [{hp:p.hp, i}] : [];
  }).sort((a,b)=>a.hp-b.hp);
}
export const wins = (b:Branch, i:number) => b.payout?.winners.length===1 && b.payout.winners[0]===i;
// How often would the next seat take the whole match by clearing or
// scoring a knockout? Only quote this when both are outright wins even
// against the highest possible survival bonus. The current player might
// still collect owls before handing over the turn.
export function looming(g:Game,l:Lesson,other:Line) {
  const n=other.outcomes.next, i=(l.seat+1)%g.players.length;
  const next=g.players[i], gain=3+next.secret_count;
  if (!n || next.score+gain<8) return null;
  for (const [j,p] of g.players.entries()) {
    if (j===i) continue;
    const canCollect=j===l.seat && other.spell>0 && other.spell<=4;
    const extra=canCollect ? Math.min(g.secret_slots.length,p.hand_count-1) : 0;
    const survival=p.secret_count+1+extra;
    if (p.score+survival>=8 && survival>=gain) return null;
  }
  return {i,gain,chance:n.clear+n.hit_us+n.hit_others};
}

export function listenerFor(l:Lesson,against:number) {
  const a=index(l.action);
  const rows=l.analysis?.discretion?.listeners;
  return rows?.map(p=>({p,delta:p.costs[against]-p.costs[a]}))
    .filter(x=>x.delta>1e-8)
    .sort((u,v)=>Number(v.p.without===against)-Number(u.p.without===against) || v.delta-u.delta)[0]?.p;
}

export const rank = (l:Lesson) => [...(l.analysis?.lines ?? [])].sort((a,b)=>b.value-a.value || b.spell-a.spell);
export const breakdown = (a:Line,b:Line) => (Object.keys(factors) as Factor[])
  .map(key=>({key,delta:a.factors[key]-b.factors[key]})).sort((x,y)=>y.delta-x.delta);

// Unlike a bar's average contribution, this is a single measured network
// input replacement. One group at a time. All other groups stay present.
export function cover(a:Line,b:Line) {
  if (!a.occlusion || !b.occlusion) return [];
  return breakdown(a,b).flatMap(({key,delta})=>{
    if (key==="settlement") return [];
    const shift=a.occlusion![key]-b.occlusion![key];
    if (Math.abs(shift)<1e-7) return [];
    return [{key,delta,shift,left:a.value-b.value-shift}];
  }).sort((u,v)=>Math.abs(v.shift)-Math.abs(u.shift));
}

export function loudest(c: Clue) {
  const i = spells.map((_,k)=>k+1).sort((a,b) =>
    Math.abs(c.with[b]-c.without[b])-Math.abs(c.with[a]-c.without[a]))[0];
  const shift = c.with[i]-c.without[i];
  return {i, shift};
}
export const callText = (c:Pick<Clue,"action"|"success">) => c.action.type === "stop" ? "收手" :
  `${c.success ? "念中" : "念空"}${name(index(c.action))}`;
export function later(line:Line) {
  const totals = new Map<number,number>();
  let chance = 0;
  for (const b of line.branches) {
    if (!b.hit) continue;
    chance+=b.chance;
    const n=b.follow?.spell;
    if (n) totals.set(n,(totals.get(n)??0)+b.chance);
  }
  const [spell,mass] = [...totals.entries()].sort((a,b)=>b[1]-a[1])[0] ?? [0,0];
  return { spell, share:chance ? mass/chance : 0 };
}

// Same moment, known outcome, two hypothetical sets of own hands. Quote
// this only if the later planning-time change still points the same way.
export function witness(l:Lesson, t:Trial) {
  const clue=l.clues.find(c=>c.sequence===t.sequence);
  if (!clue || !t.probabilities) return;
  const picked=index(l.action);
  const candidates=[picked,t.spell].flatMap(s=>{
    const rates=clue.chances[s];
    if (!s || !rates) return [];
    const [absent,held]=rates, sign=s===picked ? 1:-1;
    const swing=sign*(l.probabilities[s]-t.probabilities![s]);
    const evidence=sign*(clue.with[s]-clue.without[s]);
    const edge=sign*(held-absent);
    if (swing<.04 || evidence<.035 || edge<.015) return [];
    return [{clue,s,absent,held,swing,edge}];
  });
  return candidates.sort((x,y)=>y.swing-x.swing)[0];
}
