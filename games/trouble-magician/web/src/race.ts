// Winning the round and winning the match can pull in opposite directions.
// Assess only adjudicated endings on the original branches. No prediction
// about what a rival will decide is needed for any of these explanations.
import type { Game } from "./table";
import { Branch, Finish, Lesson, Line, Payout, Perspective, name, pct, seat } from "./reading";

const lost=(p:Payout,i:number)=>p.winners.length>0 && !p.winners.includes(i);
const won=(p:Payout,i:number)=>p.winners.length===1 && p.winners[0]===i;
const moves=(route:Finish)=>route.spells.join("、");
const hits=(x:Line)=>x.branches.filter(b=>b.hit===true);
const sole=(list:Branch[])=>{
  const i=list[0]?.payout?.winners[0];
  return i!==undefined && list.every(b=>b.payout && won(b.payout,i))?i:undefined;
};

// A low dragon roll can be worse than an outright miss. Conversely a
// large roll can give a survivor the point they needed. Never group faces
// that hand the match to different winners.
function dice(r:Perspective,g:Game,l:Lesson,a:Line) {
  if (a.spell!==1 || a.value<=0) return;
  const m=l.seat, faces=hits(a);
  const bad=faces.filter(b=>b.payout && lost(b.payout,m));
  const escape=faces.filter(b=>!b.payout || !b.payout.winners.length);
  const i=sole(bad);
  if (i===undefined || bad.length+escape.length!==3 || !escape.length ||
      escape.every(b=>b.value<.001) || bad.reduce((v,b)=>v+b.chance,0)<.08) return;
  const rival=seat(r,i), gains=bad[0].payout!.gains[i];
  const total=g.players[i].score+gains;
  const need=escape.map(b=>b.die).join(" 或 ");
  const fails=bad.map(b=>b.die).join(" 或 ");
  const price=bad.every(b=>b.payout!.gains[l.seat]>=3)?"这轮归咱们，可":"";
  return `我赌龙掷 ${need}。掷 ${fails} 的话，${price}${rival}活着就有 ${total} 分，整场归对方。`;
}

function tiebreak(r:Perspective,l:Lesson,a:Line) {
  if (a.spell!==3) return;
  const m=l.seat;
  for (const path of a.finishes??[]) {
    if (!path.awards || path.chance<.06) continue;
    const shared=path.awards.find(z=>z.die && z.payout.winners.length===2 && z.payout.winners.includes(m));
    if (!shared) continue;
    const j=shared.payout.winners.find(i=>i!==m)!;
    const solo=path.awards.find(z=>z.die>shared.die && won(z.payout,m) &&
      z.payout.gains[m]===z.payout.gains[j] && z.payout.hp[m]>z.payout.hp[j]);
    if (!solo || path.awards.some(z=>z.die===solo.die && !won(z.payout,m) ||
      z.die===shared.die && z.payout.winners.join()!==shared.payout.winners.join())) continue;
    return `按 ${moves(path)} 念到底，咱们和${seat(r,j)}得比余血。梦掷 ${shared.die} 是并列，掷 ${solo.die} 就能独赢。`;
  }
}

function owl(g:Game,l:Lesson,a:Line,b:Line) {
  const me=l.seat,p=g.players[me];
  const hit=hits(b);
  if (!a.spell || !hit.length || !g.secret_slots.length || l.probabilities[b.spell]<.2 ||
      hit.some(z=>!z.payout || z.payout.winners.length || z.payout.gains[me]<3 ||
        z.payout.gains[me]!==hit[0].payout!.gains[me])) return;
  const short=p.score+hit[0].payout!.gains[me];
  const route=a.finishes?.find(q=>q.spells.includes(4) && q.spells.length>=2 && q.chance>=.10 &&
    q.awards?.length && q.awards.every(x=>won(x.payout,me)));
  if (!route || short>=8 || p.score+route.gain<8) return;
  const after=p.score+route.gain;
  const plan=route.spells.length===2 && a.spell===4 && route.spells[1]===b.spell?
    `先拿一块秘密石，再念${name(b.spell)}` : `按 ${moves(route)} 连下去，让猫头鹰多拿分`;
  return `现在念${name(b.spell)}，赢了这轮也只到 ${short} 分。${plan}，${after===8?"刚好 ":""}${after} 分登顶。`;
}

function gift(r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  const hit=hits(b), i=sole(hit), m=l.seat;
  const fail=b.outcomes.settlement?.loss??0;
  if (i===undefined || i===m || !a.spell || fail<.12 || (a.outcomes.settlement?.loss??1)>fail-.10 ||
      l.probabilities[b.spell]<.1) return;
  const total=g.players[i].score+hit[0].payout!.gains[i];
  const who=seat(r,i);
  const route=a.finishes?.find(q=>q.chance>=.12 && (q.clear || q.targets.includes(i)) &&
    !q.awards?.some(z=>lost(z.payout,m)));
  const response=route ? route.clear?`我想走 ${moves(route)}，把手牌清空。`:
    route.spells.length>1?`我想连念 ${moves(route)}，先收掉${who}。`:`我得瞄准${who}。`:
    "别急着替人家收场。";
  return `念中${name(b.spell)}，咱们赢这轮，${who}却能拿到 ${total} 分赢整场。${response}`;
}

// A full match win down the line can be the clearest reason to start
// here even if no single sensitivity test reverses the first choice.
export function clinch(g:Game,l:Lesson,a:Line,b:Line) {
  if (l.reason!=="plan" || a.value<=b.value+1e-6) return;
  const routes=a.finishes?.filter(y=>y.spells.length>1 && y.awards?.length &&
    y.awards.every(z=>won(z.payout,l.seat)))??[];
  const p=g.players[l.seat], path=routes[0], other=b.outcomes.settlement?.win??0;
  if (!path || path.chance<.20 || path.chance<other+.13) return;
  const need=8-p.score-p.secret_count-3;
  const start=need>0 && path.spells.includes(4) ?
    `光拿 3 分还差 ${need} 分，猫头鹰得来帮个忙。`:"";
  return `${start}连念 ${moves(path)}，能拿 ${path.gain} 分赢下整场。走通这条路的机会有 ${pct(path.chance,1)}。`;
}

export function scoreStory(r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  if (l.reason!=="plan" || a.value<=b.value+1e-6) return;
  return dice(r,g,l,a) || tiebreak(r,l,a) || owl(g,l,a,b) || gift(r,g,l,a,b);
}

function champion(r:Perspective,l:Lesson,p:Payout) {
  if (won(p,l.seat)) return "独赢整场";
  if (p.winners.includes(l.seat)) return "并列获胜";
  if (p.winners.length===1) return seat(r,p.winners[0])+"登顶";
  return "对手并列登顶";
}

export function prizeLabel(r:Perspective,l:Lesson,path:Finish) {
  const list=path.awards;
  if (!list?.length) return "";
  const labels=[...new Set(list.map(z=>champion(r,l,z.payout)))];
  return labels.length===1 ? " · "+labels[0] : " · 还得比余血";
}

// Exact score lines for cases in which several seats qualify or the
// caster takes the round but concedes the game. Keep common wins compact.
export function closeRace(r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  const rows:string[]=[];
  for (const path of [...a.finishes??[],...b.finishes??[]]) {
    for (const arm of path.awards??[]) {
      const {winners,hp,gains}=arm.payout;
      const qualified=g.players.flatMap((p,i)=>p.score+gains[i]>=8?[i]:[]);
      if (won(arm.payout,l.seat) && qualified.length===1) continue;
      const seats=[l.seat,...qualified.filter(i=>i!==l.seat)];
      const tally=seats.map(i=>{
        const p=g.players[i];
        const who=i===l.seat?"咱们":seat(r,i);
        return `<span class="${winners.includes(i)?"leader":""}">${who}　${p.score} + ${gains[i]} = ${p.score+gains[i]} 分　${hp[i]} ♥</span>`;
      }).join("");
      const die=arm.die?` · 首骰 ${arm.die}`:"";
      rows.push(`<li><b>${moves(path)}${die}　${pct(arm.chance,1)}</b>
        <em>${champion(r,l,arm.payout)}</em><div>${tally}</div></li>`);
    }
  }
  if (!rows.length) return "";
  return `<details class="photo-finish"><summary>这轮归我，整场归谁？</summary>
    <p>只列对手够 8 分的收尾。一起过线才比本轮得分，再比余血。</p>
    <ul>${rows.join("")}</ul></details>`;
}
