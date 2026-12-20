// Condition only on the first cast. All die rolls, secrets, optimal
// continuations and eventual handoffs keep their original probability.
import { Line, name, pct } from "./reading";

export function conditional(x:Line,hit:boolean) {
  let chance=0, share=0;
  for (const b of x.branches) if (b.hit===hit) {
    chance+=b.chance;
    share+=b.chance*b.value;
  }
  return chance>0 ? {chance,value:share/chance} : null;
}

export function threshold(x:Line,other:Line) {
  const hit=conditional(x,true), miss=conditional(x,false);
  if (!hit || !miss || Math.min(hit.chance,miss.chance)<.00001) return;
  const gain=hit.value-miss.value;
  if (gain<.003) return;
  const pivot=(other.value-miss.value)/gain;
  if (pivot<=0 || pivot>=1) return;
  return {pivot,hit,miss};
}

// A reversal in what appears safer isn't evidence for an intent to bluff.
// Use the measured value after a miss. Do not infer why another player acts.
export function fallback(a:Line,b:Line,hp:number):[string,string]|undefined {
  const x=a.spell?a:b,other=a.spell?b:a;
  const hit=conditional(x,true), miss=conditional(x,false);
  if (!hit || !miss || Math.min(hit.chance,miss.chance)<.005 || a.value<=b.value+.0001) return;
  const full=hp===6 && [3,8].includes(x.spell);
  const word=x.spell===8?"喝药":x.spell===3?"做梦":"接着念";
  if (a.spell && !b.spell) {
    if (miss.value>other.value+.001 && miss.chance>.2) {
      const start=full?`满血还${word}？`:"值得再试一声。";
      return ["miss_floor",`${start}我算过，念空还有 ${pct(miss.value,1)} 胜算。现在收手，只有 ${pct(other.value,1)}。`];
    }
    const t=threshold(a,b);
    if (t && t.hit.chance>t.pivot+.04 && !full && hit.chance<.9) {
      return ["threshold",`按这套念法，命中 ${pct(t.pivot,1)} 就能和收手打平。我有 ${pct(hit.chance,1)} 的把握，值得试。`];
    }
    if (full && hit.value>other.value+.002) {
      return ["payoff",`满血${word}，确实补不了。可要是念中，胜算就从收手的 ${pct(b.value,1)} 涨到 ${pct(hit.value,1)}。`];
    }
  }
  if (!a.spell) {
    if (hit.value<a.value-.001 && hit.chance>.4)
      return ["hold",`${name(b.spell)}就算猜中，胜算也只有 ${pct(hit.value,1)}。收手有 ${pct(a.value,1)} 呢。`];
    const t=threshold(b,a);
    if (t && hit.chance+.04<t.pivot && hit.chance>.6 && !full)
      return ["threshold",`${name(b.spell)}得有 ${pct(t.pivot,1)} 的把握才赶得上收手。我只敢算 ${pct(hit.chance,1)}。`];
  }
  if (a.spell && b.spell) {
    const alt=conditional(b,true), fail=conditional(b,false);
    if (!alt || !fail || Math.min(alt.chance,fail.chance)<.005) return;
    if (hit.chance<alt.chance-.002 && hit.value>alt.value+.008 && miss.value>fail.value+.008)
      return ["both",`${name(b.spell)}更好猜。可把念中、念空分开比，${name(a.spell)}两边的胜算都更高。`];
    if (hit.chance+.03<alt.chance && hit.value>alt.value+.01 && miss.value>=fail.value-.002)
      return ["payoff",`${name(b.spell)}更好猜，中了有 ${pct(alt.value,1)} 胜算。我想搏这声，中了有 ${pct(hit.value,1)}。`];
    if (Math.abs(hit.chance-alt.chance)<.002 && hit.value>alt.value+.001 && miss.value>fail.value+.001)
      return ["both",`两边念中的机会都在 ${pct(hit.chance,1)} 左右。我把念中、念空分开算，这声两边都占优。`];
    if (miss.value>fail.value+.003 && hit.value<=alt.value && miss.chance>=.2)
      return ["miss_cost",`我更在意失手的代价。${name(b.spell)}念空只剩 ${pct(fail.value,1)} 胜算，这声还有 ${pct(miss.value,1)}。`];
  }
}

export function finishLabel(a:Line) {
  const x=a.outcomes;
  const now=x.settlement;
  return now && now.win>.01 && Math.abs(now.win-x.clear-x.strike)<1e-8 ? "整场" : "这轮";
}

export function conditionTable(a:Line,b:Line) {
  const lines=[a,b].filter(x=>x.spell);
  const check=a.spell && b.spell ? a : lines[0];
  const base=check===a?b:a;
  const t=threshold(check,base);
  const rows=lines.map(x=>{
    const hit=conditional(x,true), miss=conditional(x,false);
    const cell=(n:number|undefined)=>n==null?"—":pct(n,2);
    return `<tr><th>${name(x.spell)}</th><td>${cell(hit?.chance)}</td><td>${cell(hit?.value)}</td><td>${cell(miss?.value)}</td></tr>`;
  }).join("");
  const why=t&&Math.abs(t.pivot-t.hit.chance)>.002?
    `照这两笔胜算算，${name(check.spell)}命中率在 ${pct(t.pivot,2)} 左右，就能和${name(base.spell)}打平。`:"";
  const stop=base.spell?"":`收手的胜算是 ${pct(base.value,2)}。`;
  return `<table class="conditional"><thead><tr><th>起手</th><th>命中率</th><th>念中后</th><th>念空后</th></tr></thead>
    <tbody>${rows}</tbody></table><small>${stop}${why}先分念中和念空。骰子、秘密石和接下来的选择都按原来的推演算。</small>`;
}
