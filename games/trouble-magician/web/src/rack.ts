// Keep the actual contingent plan. Fix just the hypothetical rack.
// A cast now succeeds iff we have a copy left. A secret is drawn from
// *outside* the entire rack. Branch.chance already mixes over possible
// racks, so it cannot be used to weight dice or faces after conditioning.
import { Branch, Lesson, Line, name, pct } from "./reading";

// At the end of a round we can also check a reconstructed candidate
// for which the original lesson did not publish an individual weight.
type Guess={stones:number[]; probability?:number};
const eps=1e-8;

export function givenHand(l:Lesson,line:Line,h:Guess) {
  if (!line.spell || !h?.stones.length || h.probability!==undefined && !(h.probability>0)) return;
  const prior=h.probability;
  const outside=l.unseen.slice();
  const rack=outside.map(()=>0);
  for (const s of h.stones) {
    if (!(outside[s]>0)) return;
    outside[s]--;
    rack[s]++;
  }
  let clear=0, strike=0, end=0;
  let miss: {step:number; spell:number} | undefined;
  let sameMiss=true;
  function visit(spell:number,rows:Branch[],step:number,p:number,recorded:number):boolean {
    if (step>h.stones.length || !rows.length) return false;
    const hit=rack[spell]>0;
    const n=outside.reduce((a,b)=>a+b,0);
    let accounted=0;
    for (const b of rows) {
      if (b.hit!==hit) continue;
      const f=b.secret;
      if (f && !outside[f]) continue;
      const weight=f ? outside[f]/n : b.die ? 1/3 : 1;
      const mass=p*weight, joint=recorded*b.chance;
      if (prior!==undefined && mass*prior>joint+eps) return false;
      accounted+=weight;
      if (b.follow?.spell) {
        if (!hit || !b.next?.length) return false;
        rack[spell]--;
        if (f) outside[f]--;
        const ok=visit(b.follow.spell,b.next,step+1,mass,joint);
        if (!ok) return false;
        rack[spell]++;
        if (f) outside[f]++;
        continue;
      }
      end+=mass;
      if (!hit) {
        miss??={step,spell};
        if (step!==miss.step || spell!==miss.spell) sameMiss=false;
      } else {
        sameMiss=false;
        if (b.payout) {
          if (step===h.stones.length) clear+=mass;
          else strike+=mass;
        }
      }
    }
    return Math.abs(accounted-1)<eps;
  }
  if (!visit(line.spell,line.branches,1,1,1) || Math.abs(end-1)>eps) return;
  return {clear,strike,take:clear+strike,miss:sameMiss?miss:undefined};
}

// All the other hands that hit, including hands outside the top three.
// The point to explain is what we still need *after* a successful start.
export function sameStart(l:Lesson,line:Line) {
  const h=l.hands[0];
  if (!h || !h.stones.includes(line.spell) || h.stones.length<2) return;
  const other=l.probabilities[line.spell]-h.probability;
  if (other<.01) return;
  const plan=givenHand(l,line,h);
  if (!plan) return;
  const total=line.outcomes.clear+line.outcomes.strike;
  const joint=plan.take*h.probability;
  const rest=(total-joint)/other;
  if (rest < -eps || rest>1+eps) return;
  return {top:plan.take,rest:Math.max(0,Math.min(1,rest)),portion:total>eps?joint/total:0};
}

export function ifDifferent(l:Lesson,line:Line) {
  const check=sameStart(l,line);
  if (!check || check.top-check.rest<.08 || check.portion<.25) return "";
  const {top,rest}=check;
  const first=name(line.spell);
  const win=top>=1-1e-12 ? "这手猜对，照这套念就能拿下本轮。" :
    `这手猜对，照这套念有 <b>${pct(top,1)}</b> 的机会拿下本轮。`;
  const other=rest<1e-12 ? "我没算到能当场收尾的路。" :
    `拿下本轮的机会${rest<.25?"只剩":"降到"} <b>${pct(rest,1)}</b>。`;
  let example="";
  for (const guess of l.hands.slice(1)) {
    if (guess.probability<.01 || !guess.stones.includes(line.spell)) continue;
    const missed=givenHand(l,line,guess)?.miss;
    if (!missed) continue;
    example=`<small>比如手里是 ${guess.stones.join("、")}，第 ${missed.step} 声${name(missed.spell)}就念空啦。</small>`;
    break;
  }
  return `<details class="same-start"><summary>有${first}，别处猜偏了呢？</summary>
    <div>${win}换成同样有${first}的其他手牌，${other}</div>${example}</details>`;
}
