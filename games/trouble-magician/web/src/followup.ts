// Invite one or two concrete challenges to the current comparison.
// Every answer points at a calculation that already exists on this page.
// Nothing here runs a policy, changes the advice, or reads a later turn.
import type { Game } from "./table";
import { Lesson, Line, Perspective, Trial, cast, index, name, pct, rank, seat, witness } from "./reading";
import { edgeChange, missingSpells } from "./finish";
import { recounts, wholeOrStone } from "./readback";
import { reactions } from "./reactions";
import { resets, scoreAnswer } from "./standings";
import { callGaps, missEcho } from "./signals";

type Kind="standings"|"clue"|"listen"|"health"|"score"|"whole"|"later"|"missing";
type Question = {kind:Kind; ask:string; answer:string; priority:number; probe?:number};
const change=(x:number)=>String(+(100*x).toFixed(x<.002?2:1));

export function questions(r:Perspective,g:Game,l:Lesson,a:Line,b:Line,
    probes:(Trial|undefined)[],hasRoutes:boolean,already?:Trial) {
  const out:Question[]=[];
  const book=l.analysis;
  const lead=a.value-b.value;
  if (!book || l.reason!=="plan" || lead<.0005) return out;
  const me=g.players[l.seat];
  const data=book.signals;
  if (data) {
    // Selection of b does not hide a third spell that overtakes a.
    const alt=rank(l).find(x=>x.spell!==a.spell);
    const estimate=reactions(g,l,a), quiet=estimate?.values[0];
    const echo=missEcho(g,l,a);
    if (quiet!=null && alt && quiet+.0005<alt.value && a.value-alt.value>.0001 &&
        g.players.every((p,i)=>i===l.seat || !!p.hand) && echo?.holders.length &&
        Math.abs(echo.response)>=.00005 && estimate?.seats.some(s=>Math.abs(s.impact)>.00005)) {
      out.push({kind:"listen",priority:12,ask:"他们要是没动摇呢？",
        answer:`假如听我念空也不改猜法，起手选${name(a.spell)}的胜算就从 ${pct(a.value,2)} 降到 ${pct(quiet,2)}。${name(alt.spell)}有 ${pct(alt.value,2)}，反超啦。`});
    }
    const q=callGaps(data,a.spell,b.spell);
    if (q && q.both>.004 && q.none<-.001 && q.both-q.tail>.001 &&
        Math.max(Math.abs(q.late),Math.abs(q.front-q.both))>.001) {
      const v=q.states.map(s=>pct(s.values[a.spell]!,2));
      out.push({kind:"later",priority:5,ask:"只听见头一声呢？",
        answer:`${name(a.spell)}这条路，每一声都听见有 ${v[3]} 的胜算。只听头一声是 ${v[1]}，只听后面的是 ${v[2]}。`});
    }
  }
  const scores=resets(g,l);
  if (scores && scores.all!==already && probes.includes(scores.all)) {
    out.push({kind:"standings",probe:probes.indexOf(scores.all),priority:8,
      ask:"把谁的分清零，你会换招？",answer:scoreAnswer(r,g,l,scores.all)});
  }
  const pair=wholeOrStone(l,a,recounts(l));
  if (pair) out.push({kind:"whole",priority:11,ask:"押的是一块，还是整手？",answer:pair});

  // The cue that changed my mind comes from the old moment. Compare
  // both likelihoods at that moment, then return to today's decision.
  const heard=probes.flatMap((t,probe)=>{
    if (t?.kind!=="ignore" || t.discretion || t.spell!==b.spell ||
        t.values[a.spell]==null || t.values[b.spell]==null ||
        t.values[b.spell]!<=t.values[a.spell]!+.0001) return [];
    const detail=witness(l,t);
    if (!detail) return [];
    return [{...detail,t,probe,change:edgeChange(a,b,t)}];
  }).sort((x,y)=>Number(y.t===already)-Number(x.t===already) || y.change-x.change);
  if (heard.length) {
    const {clue,s,absent,held,probe}=heard[0];
    const move=index(clue.action), same=move===s, own=a.spell===s;
    const who=seat(r,clue.player);
    const ask=same ? clue.success===false && !own ?
      `${who}念空了，怎么不跟？` : `听见${name(s)}，为什么${own?"跟":"不跟"}？` :
      `${move?name(move):"收手"}和${name(s)}有什么关系？`;
    const rate=(v:number)=>pct(v,v<.01 || v>.99?2:1);
    const moveText=cast(move);
    const answer=`我当时猜，咱们有${name(s)}，${who}${moveText}的机会是 ${rate(held)}。咱们没有呢？${rate(absent)}。${own?"所以我更信手里有。":"所以我没那么看好它啦。"}`;
    out.push({kind:"clue",ask,answer,probe,priority:8});
  }

  probes.forEach((t,probe)=>{
    if (!t || t===already || t.discretion || t.seat==null || t.kind!=="health" && t.kind!=="score") return;
    const mine=t.seat===l.seat;
    const subject=mine?"我":seat(r,t.seat);
    const old=g.players[t.seat];
    const blood=t.kind==="health";
    const delta=blood ? t.hp!-old.hp : t.score!-old.score;
    if (Math.abs(delta)!==1) return;
    const ask=`${subject}${delta===1?"多":"少"}${blood?"一滴血":"一分"}呢？`;
    const shift=edgeChange(a,b,t), after=lead-shift;
    const urgent=blood && mine && me.hp<=2 && delta===1;
    if (t.spell===a.spell && after>.001 && shift>.01 && (urgent || shift>lead*.5)) {
      out.push({kind:t.kind,probe,priority:urgent?10:4,ask,
        answer:`我还是会${cast(a.spell)}。可比起${name(b.spell)}，优势就从 ${change(lead)} 缩到 ${change(after)} 个百分点。`});
    } else if (t.spell===b.spell && after<-.001 && shift>.006) {
      out.push({kind:t.kind,probe,priority:urgent?10:6,ask,
        answer:`那我就${cast(b.spell)}啦。${name(a.spell)}原来领先 ${change(lead)} 个百分点，改完反倒落后 ${change(-after)} 个。`});
    }
  });
  if (hasRoutes) {
    const loss=missingSpells(l,a,b).find(x=>x.reversal && x.impact>.012);
    if (loss) out.push({kind:"missing",priority:3,ask:`后面不能念${name(loss.k)}呢？`,
      answer:`起手照旧能选。只从第二声起划掉${name(loss.k)}，${name(b.spell)}就能超过${name(a.spell)}。单看胜算，${name(loss.lead.spell)}排第一。`});
  }
  return out.sort((x,y)=>y.priority-x.priority).filter((x,i,all)=>all.findIndex(y=>y.kind===x.kind)===i).slice(0,2);
}

export function followups(entries:Question[]) {
  if (!entries.length) return "";
  const controls=entries.map(q=>`<button type="button" data-follow="${q.kind}" aria-expanded="false">${q.ask}</button>`).join("");
  const answers=entries.map(q=>`<div data-response="${q.kind}" hidden>${q.answer}
    <button type="button" data-look="${q.kind}" ${q.probe===undefined?"":`data-experiment="${q.probe}"`}>看这一笔 ↗</button></div>`).join("");
  return `<div class="follow-ups"><div><span>追问</span>${controls}</div>
    <div class="follow-answers" aria-live="polite">${answers}</div></div>`;
}

export function askAgain(view:HTMLElement,btn:HTMLButtonElement,a:Line) {
  const topic=btn.dataset.follow;
  if (topic) {
    const open=btn.getAttribute("aria-expanded")!=="true";
    view.querySelectorAll<HTMLElement>("[data-follow]").forEach(el=>el.setAttribute("aria-expanded",String(open && btn===el)));
    view.querySelectorAll<HTMLElement>("[data-response]").forEach(el=>el.hidden=!open || el.dataset.response!==topic);
    return;
  }
  const key=btn.dataset.look;
  const target=view.querySelector<HTMLElement>(
    key==="listen"?`[data-reactions="${a.spell}"]`:
    key==="whole"?".wager":key==="missing"?".missing":key==="later"?".heard-turn":".experiments");
  if (!target) return;
  for (let el:HTMLElement|null=target;el && el!==view;el=el.parentElement) {
    if (el instanceof HTMLDetailsElement) el.open=true;
  }
  if (key==="whole") target.querySelector<HTMLButtonElement>('[data-recount="0"]')?.click();
  if (key==="listen") {
    target.querySelector<HTMLButtonElement>('[data-reflect][aria-pressed="true"]')?.click();
    target.querySelectorAll<HTMLButtonElement>('[data-reaction][aria-pressed="true"]').forEach(k=>k.click());
  }
  if (btn.dataset.experiment!==undefined) {
    const test=target.querySelector<HTMLButtonElement>(`[data-probe="${btn.dataset.experiment}"]`);
    if (test?.closest(".other-trials[hidden]")) target.querySelector<HTMLButtonElement>("[data-more-trials]")?.click();
    test?.click();
  }
  view.querySelector("[data-back-ask]")?.remove();
  const back=document.createElement("button");
  back.type="button";
  back.dataset.backAsk="";
  back.textContent="↶　回到追问";
  back.onclick=()=>{
    back.remove();
    const origin=view.querySelector<HTMLButtonElement>(`[data-follow="${key}"]`);
    origin?.focus({preventScroll:true});
    origin?.scrollIntoView({block:"center"});
  };
  if (target instanceof HTMLDetailsElement) target.querySelector("summary")?.after(back);
  else target.prepend(back);
  target.tabIndex=-1;
  target.focus({preventScroll:true});
  target.scrollIntoView({block:"center"});
}
