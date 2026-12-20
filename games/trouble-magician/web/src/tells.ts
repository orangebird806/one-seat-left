// Do not suggest a deliberate miss just because a spell is impossible.
// Only the actual two-move forecast supports this explanation.
import type { Game } from "./table";
import { Lesson, Listener, Swap, cast, index, name, pct } from "./reading";

export function gamble(g:Game,l:Lesson) {
  const hp=g.players[l.seat].hp;
  const rolls=l.analysis?.misdirection?.winning_rolls;
  const threat=rolls?.every(row=>row.length===3)?"一念就能赢整场":
    rolls?.every(row=>row.includes(3))?"掷个 3 就能赢整场":"能一口咬走整场";
  return `下家那条龙，${threat}。咱们有 ${hp} 滴血，赌他听我念空，反倒不敢念。`;
}

// The bot compares the full visible hand against twelve other arrangements.
// Probe just one stone to check if a particular tell survives the comparison.
// A large average alone can be driven by a single unusual replacement.
type Tell = {swap:Swap; kind:"normal"|"chosen"; strength:number};
export function stoneTell(p:Listener,l:Lesson,other:number):Tell|undefined {
  const a=index(l.action), t=l.analysis?.discretion?.normal;
  if (!p.swaps || t===undefined || t!==other || p.costs[t]-p.costs[a]<=1e-8) return;
  let best:Tell|undefined;
  for (const swap of p.swaps) {
    const rows=swap.alternatives;
    if (rows.length<3) continue;
    for (const kind of ["normal","chosen"] as const) {
      const k=kind==="normal"?t:a, sign=kind==="normal"?1:-1;
      if (sign*p.costs[k]<=.0001 || sign*(p.visible[k]-p.average[k])<.03) continue;
      const changes=rows.map(x=>sign*(p.visible[k]-x[kind]));
      if (Math.min(...changes)<.015) continue;
      const strength=changes.reduce((sum,x)=>sum+x,0)/rows.length;
      if (strength>=.055 && (!best || best.strength<strength)) best={swap,kind,strength};
    }
  }
  return best;
}

function item(g:Game,p:Listener,k:number) {
  const n=g.players[p.seat].hand?.filter(s=>s===k).length??0;
  return n>1?`其中一块${name(k)}`:name(k);
}

export function hideLine(g:Game,l:Lesson,p:Listener,who:string,t:number) {
  const clue=stoneTell(p,l,t);
  if (!clue) return;
  const a=index(l.action), stone=name(clue.swap.stone);
  if (clue.kind==="normal") {
    const lead= t?`一看见${who}手里的${stone}，我就更爱念${name(t)}。`:
      `瞧，${who}有${stone}。见到它我通常更爱收手。`;
    return lead+`嘘，别让这家伙听出来。`;
  }
  if (!a) return `瞧，${who}有${stone}。见到它我平常更少收手。这回就停，让这家伙再猜猜。`;
  if (a===clue.swap.stone)
    return `${who}手里有${stone}，我平常就更少喊它。今天偏要喊，赌这家伙猜不到自己有。`;
  return `看见${who}手里的${stone}，我平常更少念${name(a)}。今天偏要念，让这家伙再猜猜。`;
}

export function swapView(g:Game,l:Lesson,p:Listener,t:number) {
  const clue=stoneTell(p,l,t);
  if (!clue) return "";
  const a=index(l.action),{stone,alternatives}=clue.swap;
  const k=clue.kind==="normal"?t:a;
  const row=(label:string,u:number,v:number,selected=false)=>
    `<tr${selected?' class="selected"':""}><th>${label}</th><td>${pct(u,1)}</td><td>${pct(v,1)}</td></tr>`;
  const tries=alternatives.map(x=>row("换成"+name(x.stone),x.chosen,x.normal)).join("");
  const direction=k===t?"低":"高";
  return `<div class="spotlight">
    <h4>只换掉${item(g,p,stone)}呢？</h4>
    <p>我试了 ${alternatives.length} 种换法，别的石头照旧。换完再估，咱们${cast(k)}的机会都比原来${direction}。</p>
    <table><thead><tr><th>对方的牌</th><th>${name(a)}</th><th>${name(t)}</th></tr></thead>
    <tbody>${row("保留"+name(stone),p.visible[a],p.visible[t],true)}${tries}</tbody></table>
  </div>`;
}
