// A factor can account for most of the margin even when the order holds.
// Distinguish a measured contraction from a genuine reversal.
import type { Game } from "./table";
import { Lesson, Line, Perspective, Trial, later, name, seat, target } from "./reading";
import { callGaps } from "./signals";

export function silentTurn(l:Lesson):Trial|undefined {
  const row=l.analysis?.signals?.sequence?.quiet;
  if (!row) return;
  return {kind:"quiet_turn",values:row.values,spell:row.spell,discretion:false};
}

export function hearingEdge(g:Game,l:Lesson,a:Line,b:Line) {
  const z=l.analysis?.signals;
  const s=a.spell,t=b.spell;
  const gap=a.value-b.value;
  if (!z || !s || l.reason!=="plan" || gap<.003 || a.outcomes.clear+a.outcomes.strike>.20 ||
      b.outcomes.clear+b.outcomes.strike>.20) return;
  const capped=g.players[l.seat].hp===6 && (s===3 || s===8);
  const head=capped ? s===8?"满血喝药？":"满血做梦？":"";
  const q=callGaps(z,s,t);
  const mute=l.analysis!.tests.find(x=>x.kind==="unheard");
  const label=name(t);
  const other=t?`念${label}`:"收手";
  const test=silentTurn(l);
  if (q && test) {
    const first=q.front, next=q.tail;
    const after=later(a);
    const listens=after.spell>0 && after.share>.7 && l.probabilities[s]>.15;
    const affected=gap-q.none;
    const own=a.value-test.values[s]!;
    // If the difference is mostly the rival's loss, don't attribute
    // it to listeners responding positively to our own call.
    if (listens && affected>=Math.max(.004,gap*.53) && own>affected*.34 &&
        Math.max(q.late,q.both-first)>.0015) {
      if (q.none<-.0005 && test.spell===t && first>.0005 && next>.0005 &&
        q.states[1].spell===s && q.states[2].spell===s) {
        const word=s===8?"喝":s===3?"做梦":"试";
        return {topic:"series",test,text:`${head}只让他们听见第一声，或只听见后面的，我都肯${word}。要是整串都听不见，我就${other}啦。`};
      }
      if (q.none<-.0005 && test.spell===t) {
        const firstCall=after.spell===s?`我想让他们听我连念${name(s)}。`:
          `我想把后面那声${name(after.spell)}也念给他们听。`;
        return {topic:"series",test,text:`${head}${firstCall}整串都听不见的话，我就${other}。`};
      }
      if (t && q.none>=0 && q.none<.002 && q.late>q.early && q.late>.004) {
        const extra=after.spell===s?`第二声${name(s)}`:`后面那声${name(after.spell)}`;
        return {topic:"series",test,text:`${head}我惦记的还有${extra}。要是整串都没人听，我这招和${label}几乎打平。`};
      }
      if (!t && capped && q.none>=0 && q.none<gap*.45) {
        return {topic:"series",test,text:`${head}我还想让他们听我连念。整串都悄悄念，和收手比，这点优势就少了一大半。`};
      }
    }
  }
  if (!mute || mute.values[s]==null || mute.values[t]==null) return;
  const left=mute.values[s]!-mute.values[t]!;
  if (left<0 || left>.35*gap || gap-left<.004) return;
  const down=a.value-mute.values[s]!, up=mute.values[t]!-b.value;
  if (left<.001 && t) {
    const why=up>down*1.5 ? `我怕${label}那一声更容易说漏嘴。`:"我想让他们听见这一声。";
    return {topic:"narrow",test:mute,text:`${head}${why}要是没人听，和${label}比就快打平了。`};
  }
  if (capped && down>up && down>.003) {
    return {topic:"narrow",test:mute,text:`${head}我赌他们会留心听。要是谁也没记下这一声，比起${label}，我就没这么占便宜了。`};
  }
}

export function healthEdge(r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  const gap=a.value-b.value, s=a.spell, t=b.spell;
  if (l.reason!=="plan" || !s || !t || gap<.006 || ![2,5,6,7].includes(s) ||
      a.outcomes.clear+a.outcomes.strike>.1 || l.probabilities[s]<.42) return;
  const other=target(g,l,t);
  for (const {hp,i} of target(g,l,s)) {
    if (hp!==2 || other.some(x=>x.i===i)) continue;
    const test=l.analysis?.tests.find(q=>q.kind==="health" && q.seat===i && q.hp===hp+1 &&
      !q.discretion && q.spell===s && q.values[s]!=null && q.values[t]!=null);
    if (!test) continue;
    const left=test.values[s]!-test.values[t]!;
    if (left<.0001 || left>=.45*gap || gap-left<.006) continue;
    const actor=seat(r,i);
    const easier=l.probabilities[t]>l.probabilities[s]+.08?`${name(t)}好猜，可`:"";
    return {topic:"pressed",test,text:`${easier}${actor}只剩两滴血。${name(s)}一中就压到一滴。要是对方还有三滴，我这招的优势就少了一大半。`};
  }
}
