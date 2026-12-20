// Ask what changes when scores matter. A whole-table reset can switch
// the action even when no single player's points suffice to do that.
import type { Game } from "./table";
import { Lesson, Perspective, ScoreReset, Trial, cast, index, seat } from "./reading";

export function resets(g:Game,l:Lesson) {
  const rows=l.analysis?.score_resets;
  if (!rows?.length) return;
  const pick=index(l.action);
  const all=l.analysis?.tests.find(q=>q.kind==="fresh_scores");
  const active=g.players.flatMap((p,i)=>p.score>0?[i]:[]);
  if (!all || all.spell===pick || rows.length<2 || rows.length!==active.length ||
      active.some((i,j)=>rows[j].seat!==i)) return;
  const changed=rows.filter(row=>row.spell!==pick);
  return {all,rows,changed};
}

export function scoreAnswer(r:Perspective,g:Game,l:Lesson,t:Trial) {
  const all=`大家都归零，我会${cast(t.spell)}。`;
  const data=resets(g,l);
  const subject=(i:number)=>i===l.seat?"咱们":seat(r,i);
  const score=(i:number)=>`${subject(i)}的 ${g.players[i].score} 分`;
  if (!data) {
    const active=g.players.flatMap((p,i)=>p.score?[i]:[]);
    return active.length===1 ? `把${score(active[0])}清零，我就${cast(t.spell)}了。` : all;
  }
  const {changed,rows}=data;
  if (!changed.length) return all+"可要是每次只清一个人的分，换谁我都不改招。";
  const first=changed.find(x=>x.spell===t.spell)??changed[0];
  const second=changed.find(x=>x.spell!==first.spell);
  const trial=(q:ScoreReset)=>`只抹掉${score(q.seat)}，我会${cast(q.spell)}。`;
  if (changed.length===1 && first.spell===t.spell)
    return trial(first)+"单独抹掉其他人的分，我都不换。";
  if (second && first.spell===t.spell) return trial(first)+trial(second);
  if (changed.every(x=>x.spell===t.spell)) {
    if (changed.length===rows.length) return all+"每次只清一个人的分，换谁都一样。";
    const who=changed.map(q=>subject(q.seat)).join("、");
    return all+`只清一个人的分，轮到${who}时我也会换。`;
  }
  return all+trial(first);
}
