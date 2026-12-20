import { icon } from "./icons";
import { Game, Room, esc, spells } from "./table";
import { numbered } from "./chronicle";
import "./chants.css";

type Call = { e: Game["events"][number]; number: number | null };
type Turn = { actor: number; calls: Call[] };

// Rebuild from public events, including on reconnect. Group *before* removing
// our seat so consecutive turns by the same rival in a duel stay distinct.
export function recentTurns(g: Game, seat: number | null) {
  const turns: Turn[] = [];
  for (const item of numbered(g).reverse()) {
    const e = item.e;
    if (e.round !== g.round || (e.kind !== "cast" && e.kind !== "miscast")) continue;
    if (turns.at(-1)?.actor !== e.player) turns.push({actor:e.player,calls:[]});
    turns.at(-1)!.calls.push(item);
  }
  const last = turns.at(-1)?.calls.at(-1);
  const others = turns.filter(t=>t.actor!==seat).slice(-(g.players.length-Number(seat!==null)));
  return {last, others};
}

export function recent(others: Turn[]) {
  if (!others.length) return "";
  const items = others.map(turn => {
    const chips = turn.calls.map(({e, number}) => {
      const hit = e.kind === "cast", id = e.spell!;
      const label = `第 ${number} 手 · ${spells[id-1].name} · ${hit ? "念中" : "念空"}${e.die ? " · 骰点 "+e.die : ""}`;
      return `<span class="chant-chip ${hit?"hit-call":"miss-call"}" title="${label}" aria-label="${label}" data-called="${id}">
        ${id}${hit?"":"<b>×</b>"}</span>`;
    }).join("");
    return `<li data-caller="${turn.actor}"><strong>${turn.actor+1} 号</strong>${chips}</li>`;
  }).join("");
  return `<div class="recent-chants">
    <div>咏唱记录</div>
    <ol>${items}</ol>
  </div>`;
}

export type CastClock = { number: number; at: number; duration?: number };

// Re-rendering after a hint or connection update must not restart a cast.
export function seatEffect(r: Room, i: number, last: Call | undefined, clock?: CastClock) {
  const e = last?.e;
  const elapsed = clock && clock.number === last?.number ? Math.max(0,Date.now()-clock.at) : Infinity;
  const fresh = elapsed < (clock?.duration ?? 2450);
  const delta = e?.hp_changes?.[i] ?? 0;
  const casting = e?.player === i;
  const style = `style="--elapsed:${fresh ? -elapsed : 0}ms"`;
  const hit = e?.kind === "cast";
  const title = e && casting ? `${i+1} 号 · ${esc(r.seats[i].name)} ${hit?"念中":"念空"}${spells[e.spell!-1].name}${e.die?" · 骰点 "+e.die:""}` : "";
  const seal = fresh && e && casting ? `<span class="cast-feedback ${hit?"success":"failure"}" role="status"
    title="${title}" aria-label="${title}" data-cast-number="${last!.number}" data-spell="${e.spell}"
    style="--spell:${spells[e.spell!-1].color}">
    ${icon(spells[e.spell!-1].icon)}
    </span>` : "";
  const impact = !fresh || !delta ? "" : delta > 0 ? "heal" : "hurt";
  const face = (avatar: string) => `<span class="spell-head ${fresh?"fresh":""} ${impact}" ${style}>
    ${avatar}${seal}</span>`;
  return {face, delta:fresh ? delta : 0, elapsed:fresh ? elapsed : 0};
}
