// Walk a recorded plan, not the played hand. Only public counts and
// the outcomes chosen here affect the board. Each child is conditional
// on the complete prefix, including earlier dice and owl faces.
import { Game, spells } from "./table";
import { bindReplies, visibleTable } from "./replies";
import { Branch, Lesson, Line, Perspective, full, index, name, pct, points, seat, target } from "./reading";

export function canWalk(l:Lesson) {
  const a=l.analysis;
  return !!a && !a.misdirection && a.lines.some(x=>x.spell===index(l.action)) && a.lines.some(x=>x.spell) &&
    a.lines.every(x=>x.branches.every(b=>!b.follow?.spell || b.next?.length));
}

type Pick = {spell:number; result:Branch; siblings:Branch[]};
type Frame = {
  hp:number[]; secrets:number; hand:number; slots:number; unused:number[];
  trail:Pick[]; chance:number; spell:number; choices:Branch[]; value:number;
};

export function traceTurn(g:Game,l:Lesson,line:Line,path:number[],stop=false) {
  const me=g.players[l.seat];
  const t:Frame={hp:g.players.map(p=>p.hp),secrets:me.secret_count,hand:me.hand_count,
    slots:g.secret_slots.length,unused:[...l.unseen],trail:[],chance:1,
    spell:line.spell,choices:line.branches,value:line.value};
  for (const i of path) {
    const s=t.spell,b=t.choices[i];
    if (!s || !b) break;
    t.trail.push({spell:s,result:b,siblings:t.choices});
    t.chance*=b.chance;
    t.value=b.value;
    const die=b.die||1;
    if (b.hit) {
      t.hand--;
      t.unused[s]--;
      if (s===4 && t.slots) {
        t.secrets++;
        t.slots--;
        if (b.secret) t.unused[b.secret]--;
      }
      if ([2,3,8].includes(s)) t.hp[l.seat]=Math.min(6,t.hp[l.seat]+die);
      for (const {i} of target(g,l,s)) t.hp[i]=Math.max(0,t.hp[i]-die);
    } else t.hp[l.seat]=Math.max(0,t.hp[l.seat]-die);
    // Emptying the rack also knocks out seats untouched by the spell.
    if (b.payout) t.hp=b.payout.hp.slice();
    t.spell=b.follow?.spell??0;
    t.choices=b.next??[];
  }
  const follow=t.trail.at(-1)?.result.follow;
  if (stop && follow?.spell) {
    t.spell=0;
    t.choices=[];
    t.value=follow.stop;
  }
  return t;
}

const sum=(rows:Branch[])=>rows.reduce((v,b)=>v+b.chance,0);
const rate=(v:number)=>pct(v,1);
const face=(b:Branch)=>b.die?`掷 ${b.die}`:b.secret?`翻 ${b.secret}`:"";
const event=(b:Branch)=>!b.hit?(b.die?`空 · ${face(b)}`:"空"):face(b)||"中";
const token=(s:number)=>`<i style="--gem:${spells[s-1].color}">${s}</i>`;

function ribbon(t:Frame) {
  if (!t.trail.length) return "";
  return `<div class="walk-trail">${t.trail.map(({spell,result},i)=>
    `<button type="button" data-walk-at="${i}" aria-label="重选第 ${i+1} 声${name(spell)}的结果">
      ${token(spell)}<span>${event(result)}</span></button>`).join("")}
    <small>走到这里　<b>${rate(t.chance)}</b></small></div>`;
}

function table(r:Perspective,g:Game,l:Lesson,t:Frame) {
  const pay=t.trail.at(-1)?.result.payout;
  return `<div class="walk-desk">${g.players.map((p,i)=>{
    const hp=t.hp[i],gain=pay?.gains[i];
    const score=gain?`${p.score}＋${gain} 分`:`${p.score} 分`;
    const blood=p.hp===hp ? `${hp} 血` : `${p.hp} → ${hp} 血`;
    const who=pay?.winners.includes(i)?"crowned":i===l.seat?"actor":"";
    return `<span class="${who}"><b>${seat(r,i)}</b>
      <strong class="${hp<p.hp?"lost":""}">${blood}</strong>
      <small>${score}</small></span>`;
  }).join("")}</div>
    <div class="walk-stock"><span>${!pay && !t.spell?"补牌前":"手里还剩"} <b>${t.hand}</b> 块</span>
    <span>已拿秘密石 <b>${t.secrets}</b> 块</span>
    <span>待翻 <b>${t.slots}</b> 块</span></div>`;
}

// An owl can make another branch's intended sequence physically
// impossible. Only name that sequence when it actually occurs in a sibling.
function consumes(rows:Branch[],spell:number,want:number):number {
  let count=0;
  for (const b of rows) {
    if (!b.hit) continue;
    const later=b.next && b.follow ? consumes(b.next,b.follow.spell,want):0;
    count=Math.max(count,Number(spell===want)+later);
  }
  return count;
}

function fork(t:Frame) {
  const last=t.trail.at(-1);
  if (!last?.result.hit || !last.result.follow) return "";
  const {result:b,siblings}=last;
  const other=siblings.filter(x=>x.hit && x.follow && x.follow.spell!==b.follow!.spell)
    .sort((a,b)=>b.chance-a.chance);
  if (!other.length) return "";
  const k=b.secret;
  if (k) {
    const count=t.unused[k];
    const alt=other.find(x=>x.next && x.follow && consumes(x.next,x.follow.spell,k)>count);
    if (alt) {
      const have=count ? `手里最多剩 ${count} 块` : "手里一块也不剩了";
      const lost=count===1?`，连念两声${name(k)}的路断了`:"";
      return `秘密石翻出${name(k)}，${have}${lost}。`;
    }
  }
  const x=other[0];
  if (!face(x)) return "";
  const choice=x.follow!.spell;
  const move=choice?`接${name(choice)}`:"收手";
  const change=x.secret?`翻到${name(x.secret)}`:`掷出 ${x.die} 点`;
  return `这一声要是${change}，我会${move}。`;
}

function outcome(g:Game,l:Lesson,t:Frame,b:Branch) {
  const s=t.spell;
  if (!b.hit) return t.hp[l.seat]<=(b.die||1)?"反噬倒下":`扣 ${b.die||1} 血`;
  if (b.payout) return t.hand===1?"清空手牌":"击倒对手";
  if (s===4) return t.slots?"拿秘密石":"无石可翻";
  if (s===3 || s===8) {
    const heal=Math.min(6-t.hp[l.seat],b.die||1);
    return heal?`回 ${heal} 血`:"已经满血";
  }
  if (s===1) return `各扣 ${b.die} 血`;
  if (s===5 && g.players.length===2) return "扣对手 1 血";
  return spells[s-1].short;
}

function choices(g:Game,l:Lesson,t:Frame,hit:boolean) {
  const rows=t.choices.filter(b=>b.hit===hit);
  if (!rows.length) return "";
  const p=sum(rows),owl=!!rows[0].secret,die=!!rows[0].die;
  const group=hit?"念中":"念空";
  const label=owl?"假设翻到哪块秘密石？":die?"选个骰点":"";
  const items=rows.map(b=>{
    const top=owl?full(b.secret):die?face(b):group;
    const sub=owl?rate(b.chance/p):outcome(g,l,t,b);
    return `<button type="button" data-walk-pick="${t.choices.indexOf(b)}"
      data-hit="${hit}" data-die="${b.die}" data-face="${b.secret}"
      aria-label="假如${group}${name(t.spell)}${owl?"，翻出"+name(b.secret):face(b)}">
      <b>${top}${label?"":"　"+rate(p)}</b><span>${sub}</span></button>`;
  }).join("");
  return `<div class="walk-choice ${hit?"success":"fail"} ${owl?"reveal":die?"roll":""}">
    ${label?`<div>${group} ${rate(p)}　<small>${label}</small></div>`:""}${items}</div>`;
}

function comparison(t:Frame,stopped:boolean) {
  const tip=t.trail.at(-1)?.result.follow;
  if (!tip) return "";
  const alt=tip.alternative;
  const cast=alt?`${name(alt.spell)}能中 ${rate(alt.probability)}，整场 ${pct(alt.value,2)}。`:"";
  if (!tip.spell) return cast?`<p>要再念，${cast}</p>`:"";
  const diff=tip.value-tip.stop;
  if (stopped) return `<p>照原来的打算，接${name(tip.spell)}有 ${pct(tip.value,2)} 的胜算。</p>`;
  const gain=diff>.00005?`　再念 ${points(diff,2)} 个百分点`:"，再念也差不多";
  return `<div class="walk-compare"><span>收手 ${pct(tip.stop,2)}${gain}</span>
    <button type="button" data-walk-stop>试试收手</button></div>
    ${cast?`<small>另一招　${cast}</small>`:""}`;
}

function ending(r:Perspective,g:Game,l:Lesson,t:Frame,stopped:boolean) {
  const b=t.trail.at(-1)?.result,p=b?.payout;
  if (p) {
    const gain=p.gains[l.seat];
    const targets=t.hp.flatMap((v,i)=>!v?[seat(r,i)]:[]);
    const tag=!b!.hit?"反噬倒下":t.hand?`击倒${targets.join("、")}`:"清空手牌";
    const champs=p.winners;
    const caption=`${tag}，本轮${gain?" +"+gain+" 分":"没得分"}`;
    if (!champs.length) return [caption,`咱们现在 ${g.players[l.seat].score+gain} 分。下一轮，接着来。`];
    const standings=champs.map(i=>`${seat(r,i)}（${g.players[i].score+p.gains[i]} 分）`);
    const eligible=g.players.filter((v,i)=>v.score+p.gains[i]>=8);
    const extra=eligible.length>1?"一起过线，先比本轮得分，再比余血。":"";
    return [caption,`${standings.join("、")}${champs.length>1?"并列获胜":"赢下整场"}。${extra}`];
  }
  if (b?.hit && !b.follow) return ["这一页只算到这里", "这儿我还没选下一声。真走到了再打算。"];
  const title=b?.hit===false?`念空了，反噬 ${b.die||1} 血`:stopped?"好，就停在这里":
    !b && index(l.action)!==0?"假如现在收手":"我会在这里收手";
  const k=Math.min(5-t.hand,g.deck_count);
  const draw=k?`咱们补 ${k} 块，`:"";
  return [title,`${draw}轮到${seat(r,(l.seat+1)%t.hp.length)}。`];
}

// No pass is established when the planner stopped expanding a hit.
export function handsOff(t:Frame) {
  const b=t.trail.at(-1)?.result;
  return !t.spell && !b?.payout && (!b?.hit || !!b.follow);
}

export function walkStep(r:Perspective,g:Game,l:Lesson,line:Line,path:number[],stop=false) {
  const t=traceTurn(g,l,line,path,stop);
  const [title,detail]=t.spell ? [`第 ${t.trail.length+1} 声　${full(t.spell)}`,fork(t)]:
    ending(r,g,l,t,stop);
  const choice=t.spell?`<div class="walk-options">
    ${choices(g,l,t,true)}${choices(g,l,t,false)}</div>`:"";
  const tip=t.choices.some(x=>x.secret)?"翻石的比例按这声已经念中算。":
    t.spell===3 && t.hp[l.seat]>=5? (t.hp[l.seat]===6?"已经满血，念中也不回血。":"念中就满血，掷几点都一样。"):
    t.spell===4 && t.slots && t.choices.some(x=>x.hit && !x.secret)?"这次只算拿石，不分翻出的花色。":"";
  const response=handsOff(t) && visibleTable(g,l.seat,t)?
    `<details class="next-turn fold"><summary>交给下家，最快几声能收场？</summary>
      <div class="next-view" aria-live="polite"></div></details>`:"";
  return `${ribbon(t)}
    <section class="walk-card">
      <div class="walk-title"><h3>${title}</h3><span>整场胜算　<b>${pct(t.value,2)}</b></span></div>
      ${detail?`<p>${detail}</p>`:""}
      ${choice}
      ${tip?`<small>${tip}</small>`:""}
      ${comparison(t,stop)}
    </section>
    ${table(r,g,l,t)}
    ${response}
    <small class="walk-guide">选结果，在纸上试走。${t.trail.length?"点上面的石头，就能改那一声。":""}照起手前的计划推演，真出招时我会再看一遍。</small>`;
}

export function walkPanel(l:Lesson) {
  const selected=index(l.action);
  const options=l.analysis!.lines.map(x=>
    `<option value="${x.spell}" ${x.spell===selected?"selected":""}>${x.spell===selected?"★ ":""}${full(x.spell)}</option>`);
  return `<section class="walk" data-page="walk" hidden>
    <div class="walk-tools">
      <label>起手 <select data-walk-start aria-label="选择试走的起手">${options.join("")}</select></label>
      <button type="button" data-walk-back disabled>上一步</button>
      <button type="button" data-walk-reset disabled>重来</button></div>
    <div data-walk-view aria-live="polite" aria-atomic="true"></div></section>`;
}

export function bindWalk(r:Perspective,g:Game,l:Lesson) {
  const panel=document.querySelector<HTMLElement>('[data-page="walk"]');
  if (!panel) return;
  const book=panel.closest(".notebook")!;
  const content=panel.querySelector<HTMLElement>("[data-walk-view]")!;
  const select=panel.querySelector<HTMLSelectElement>("[data-walk-start]")!;
  const back=panel.querySelector<HTMLButtonElement>("[data-walk-back]")!;
  const reset=panel.querySelector<HTMLButtonElement>("[data-walk-reset]")!;
  let path:number[]=[],stop=false;
  function draw(focus=false) {
    const line=l.analysis!.lines.find(x=>x.spell===Number(select.value))!;
    back.disabled=reset.disabled=path.length===0;
    content.innerHTML=walkStep(r,g,l,line,path,stop);
    if (content.querySelector(".next-turn")) bindReplies(content,r,g,l.seat,traceTurn(g,l,line,path,stop));
    if (!focus) return;
    const target=content.querySelector<HTMLButtonElement>("[data-walk-pick]") ?? back;
    target.focus({preventScroll:true});
    panel!.querySelector(".walk-card")?.scrollIntoView({block:"nearest"});
  }
  function fresh() {
    path=[];
    stop=false;
    draw();
  }
  select.onchange=fresh;
  book.addEventListener("click",e=>{
    const btn=(e.target as HTMLElement).closest<HTMLButtonElement>("button");
    if (!btn) return;
    if (btn.dataset.tryPath!==undefined) {
      select.value=btn.dataset.tryPath;
      fresh();
      const tab=book.querySelector<HTMLButtonElement>('[data-sheet="walk"]')!;
      tab.click();
      tab.focus({preventScroll:true});
      tab.closest(".notebook-nav")!.scrollIntoView({block:"start"});
      return;
    }
    if (btn.dataset.walkPick!==undefined) path.push(Number(btn.dataset.walkPick));
    else if (btn.hasAttribute("data-walk-stop")) stop=true;
    else if (btn===back) {
      if (stop) stop=false;
      else path.pop();
    } else if (btn===reset || btn.dataset.walkAt!==undefined) {
      path.length=Number(btn.dataset.walkAt??0);
      stop=false;
    } else return;
    draw(true);
  });
  draw();
}
