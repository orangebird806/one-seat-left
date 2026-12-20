// On a route that wins the round, everybody else's secrets stay put.
// Recover public awards from the route, without using any other seat's faces.
import type { Game } from "./table";
import { Line, Lesson, Perspective, name, pct, points, seat } from "./reading";

const takes=(x:Line)=>x.outcomes.clear+x.outcomes.strike;
function shares(g:Game,l:Lesson,x:Line,i:number) {
  const earned=new Map<number,number>();
  for (const r of x.finishes??[]) {
    const award=i===l.seat ? r.gain :
      r.clear || r.targets.includes(i) ? 0:1+g.players[i].secret_count;
    earned.set(award,(earned.get(award)??0)+r.chance);
  }
  const list=[...earned.keys()].sort((a,b)=>a-b);
  const low=list[0], high=list.at(-1)!;
  const paid=1-(earned.get(0)??0)/takes(x);
  const text=low===high?low?`+${low} 分`:"没分":low?
    `+${low}～${high} 分`:`${pct(paid,1)} 拿 ${high} 分`;
  return {low,high,paid,text};
}

function ledger(g:Game,l:Lesson,a:Line,b:Line) {
  if (!a.prizes || !b.prizes || !a.finishes?.length || !b.finishes?.length ||
      Math.min(takes(a),takes(b))<.05) return [];
  return g.players.flatMap((_,i)=>{
    const left=shares(g,l,a,i),right=shares(g,l,b,i);
    if (Math.max(left.high,right.high)<=(i===l.seat?3+g.players[i].secret_count:0)) return [];
    const x=a.prizes!.without[i],y=b.prizes!.without[i],impact=a.value-b.value-(x-y);
    if (Math.max(Math.abs(x-a.value),Math.abs(y-b.value))<.00005) return [];
    return [{i,x,y,left,right,impact}];
  }).sort((a,b)=>Math.abs(b.impact)-Math.abs(a.impact));
}

// State a guaranteed point difference only when it holds on *every*
// winning route. The fixed-line score test must explain most of the gap.
export function prizeStory(r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  const gap=a.value-b.value, left=takes(a),right=takes(b);
  if (l.reason!=="plan" || gap<.003 || Math.min(left,right)<.25 ||
      Math.max(a.outcomes.settlement?.win??0,b.outcomes.settlement?.win??0)>.10) return;
  for (const row of ledger(g,l,a,b).slice(0,1)) {
    if (row.impact<Math.max(.003,.55*gap)) continue;
    if (row.i===l.seat) {
      if (a.spell!==4 || row.left.low<=row.right.high) continue;
      const attack=b.branches.filter(z=>z.hit);
      const now=attack.length && attack.every(z=>z.payout && !z.payout.winners.length &&
        z.payout.gains[l.seat]===row.right.high);
      const later=a.finishes?.find(q=>q.spells.length===2 && q.spells[1]===b.spell && !q.clear &&
        q.chance>.85 && q.gain===row.right.high+1);
      if (later && now && l.probabilities[b.spell]>.88 && g.secret_slots.length) {
        return `${name(b.spell)}一中就能收尾。先叫猫头鹰再念它，能多拿一分，走通的把握还有 ${pct(later.chance,1)}。`;
      }
      if (b.spell<=4 && !now) continue;
      const min=row.left.high>row.left.low?"至少":"";
      const price=right>left+.045?`先念${name(b.spell)}更容易收尾，可赢了只拿 ${row.right.high} 分。`:
        `用${name(b.spell)}起手，赢下这轮能拿 ${row.right.high} 分。`;
      return `${price}先叫猫头鹰，拿下这轮就${min}有 ${row.left.low} 分。`;
    }
    if (Math.min(left,right)<.70 || row.left.high || !row.right.low ||
        row.right.low!==row.right.high) continue;
    const who=seat(r,row.i),p=g.players[row.i],gift=row.right.low;
    const label=p.score && p.score+gift<8?`从 ${p.score} 分涨到 ${p.score+gift} 分`:`拿 ${gift} 分`;
    const start=Math.min(left,right)>.98?"这轮两招都很稳。":"";
    return `${start}靠${name(b.spell)}那串收尾，${who}还能${label}。换我这条路，连这 ${gift} 分也不给。`;
  }
}

function testView(r:Perspective,g:Game,l:Lesson,a:Line,b:Line,row:ReturnType<typeof ledger>[number]) {
  const {i,x,y}=row;
  const next=x-y,gap=a.value-b.value;
  const tag=i===l.seat?"这回合新拿的秘密石不加分":`抹掉${seat(r,i)}活下来的 ${1+g.players[i].secret_count} 分`;
  const verdict=Math.abs(next)<.00005?"两招几乎打平":
    `${name(next>0?a.spell:b.spell)}${next*gap<-.000000001?"反超":"领先"} ${points(Math.abs(next),2).slice(1)} 个百分点`;
  return `<p>假如${tag}，<b>${verdict}</b>。</p>
    <div><span>${name(a.spell)}　${pct(a.value,2)} → <b>${pct(x,2)}</b></span>
      <span>${name(b.spell)}　${pct(b.value,2)} → <b>${pct(y,2)}</b></span></div>`;
}

export function prizePanel(r:Perspective,g:Game,l:Lesson,a:Line,b:Line,open:boolean) {
  const rows=ledger(g,l,a,b);
  if (!rows.length) return "";
  const controls=rows.map(({i},idx)=>`<button type="button" data-cross="${i}" aria-pressed="${!idx}">
    ${i===l.seat?"新拿的秘密石":seat(r,i)+"的存活分"}</button>`).join("");
  const list=g.players.map((_,i)=>{
    const left=shares(g,l,a,i),right=shares(g,l,b,i);
    return `<tr class="${i===rows[0].i?"marked":""}" data-award="${i}">
      <th>${seat(r,i)}</th><td>${left.text}</td><td>${right.text}</td></tr>`;
  }).join("");
  return `<details class="prize" ${open?"open":""}><summary>同样拿下本轮，谁还拿分？</summary>
    <table><thead><tr><th>起手</th><th>${name(a.spell)}</th><th>${name(b.spell)}</th></tr></thead>
      <tbody>${list}
        <tr class="after-prize"><th>结算后胜算</th><td>${pct(a.prizes!.when_won,2)}</td><td>${pct(b.prizes!.when_won,2)}</td></tr>
      </tbody></table>
    <small>只看这回合咱们赢下本轮的路线，胜算按各条路线的机会取平均。</small>
    <h4>试着划掉一笔分</h4>
    <div class="trial-list">${controls}</div>
    <div class="prize-test" aria-live="polite">${testView(r,g,l,a,b,rows[0])}</div>
    <small>后招照旧。只在咱们这回合赢下本轮时划掉这笔。箭头两边都从起手前算。</small>
  </details>`;
}

export function crossAward(btn:HTMLButtonElement,r:Perspective,g:Game,l:Lesson,a:Line,b:Line) {
  const box=btn.closest<HTMLElement>(".prize")!;
  const row=ledger(g,l,a,b).find(k=>k.i===Number(btn.dataset.cross));
  if (!row) return;
  box.querySelectorAll("[data-cross]").forEach(el=>el.setAttribute("aria-pressed",String(el===btn)));
  box.querySelectorAll<HTMLElement>("[data-award]").forEach(el=>el.classList.toggle("marked",Number(el.dataset.award)===row.i));
  box.querySelector<HTMLElement>(".prize-test")!.innerHTML=testView(r,g,l,a,b,row);
}
