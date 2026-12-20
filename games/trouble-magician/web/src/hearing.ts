// Re-read one public choice at the time it happened. The prior already
// conditions on observed outcomes and replenishment. A clue is a pair of
// likelihoods, not access to another player's private belief or intention.
import { Clue, Lesson, Perspective, Trial, callText, cast, index, loudest, name, pct, seat, witness } from "./reading";

type Read={clue:Clue; stone:number};
const rate=(p:number)=>pct(p,p>0 && p<.01 || p>.99 && p<1?2:1);
const mass=(p:number)=>pct(p,p>0 && p<.001?3:2);

export function hearOnce(prior:number,held:number,absent:number) {
  const yes=prior*held, no=(1-prior)*absent;
  return {yes,no,after:yes+no ? yes/(yes+no):null};
}

const shift=(c:Clue,k:number)=>c.with[k]-c.without[k];

// The strongest movement at the time often concerns a different spell
// from the one that matters now. Keep the spoken clue and this row aligned.
export function readingRows(l:Lesson,test?:Trial,selected?:Read) {
  const attention=test?.kind==="ignore"?witness(l,test):undefined;
  const active=selected??(attention && {clue:attention.clue,stone:attention.s});
  const focus=active?.clue.sequence??test?.sequence;
  return (l.clues??[]).map(clue=>{
    const open=clue.sequence===focus;
    const stone=open && active?active.stone:loudest(clue).i;
    return {clue,stone,open};
  }).filter(x=>x.open || Math.abs(shift(x.clue,x.stone))>=.02)
    .sort((x,y)=>Number(y.open)-Number(x.open) || y.clue.sequence-x.clue.sequence)
    .slice(0,5);
}

function slider(label:string,k:number,value:number) {
  return `<label><span>${label}</span><input type="range" min="0" max="100" step="any"
    data-willing="${k}" value="${value*100}" aria-label="${label}" aria-valuetext="${rate(value)}">
    <output>${rate(value)}</output></label>`;
}

function result(c:Clue,s:number,held:number,absent:number) {
  const p=c.without[s];
  const {yes,no,after}=hearOnce(p,held,absent);
  if (after===null) return '两边都选零，就解释不了这一手啦。调高一边试试。';
  const caption=Math.abs(after-p)<1e-10?"两边一样，听了也不用改。":
    after>p?"我就更信咱们有。":"我就更信咱们没有。";
  return `<div>第 ${c.sequence} 手时，有${name(s)}的把握　<b>${mass(p)} → ${mass(after)}</b></div>
    <div class="ink-strip" aria-hidden="true"><i style="width:${after*100}%"></i></div>
    <div class="ear-math">
      <span>有　${mass(p)} × ${mass(held)} ≈ <b>${mass(yes)}</b></span>
      <span>无　${mass(1-p)} × ${mass(absent)} ≈ <b>${mass(no)}</b></span>
    </div>
    <small>把两行末尾的数加起来，看看「有」占几成。${caption}</small>`;
}

function instrument(r:Perspective,c:Clue,s:number) {
  const [absent,held]=c.chances[s]!;
  return `<div class="rehear" data-source="${c.sequence}" data-gem="${s}" hidden>
    <div>你猜，${seat(r,c.player)}有多常${cast(index(c.action))}？</div>
    ${slider("咱们有"+name(s),1,held)}${slider("咱们没有",0,absent)}
    <div class="heard-once" aria-live="polite">${result(c,s,held,absent)}</div>
    <div class="ear-tools">
      <button type="button" data-same-rates>两边一样</button>
      <button type="button" data-my-rates>换回弦钥的猜法</button>
    </div>
    <small>只重听当时这一步，结果和补牌照算。后面的推演照旧。</small>
  </div>`;
}

export function earPages(r:Perspective,l:Lesson,t?:Trial,focus?:Read) {
  return readingRows(l,t,focus).map(({clue:c,stone:i,open})=>{
    const rates=c.chances[i];
    const label=`<span>第 ${c.sequence} 手 · ${seat(r,c.player)}${callText(c)}</span><span>${name(i)}</span><b class="${shift(c,i)>0?"rise":"fall"}">${rate(c.without[i])} → ${rate(c.with[i])}</b>`;
    if (!rates) return `<li><div>${label}</div></li>`;
    // This is a separate omission rerun on today's hand. In particular
    // its inputs need not equal the hearing-time prior or posterior.
    const skipped=l.analysis?.tests.find(x=>x.kind==="ignore" && x.sequence===c.sequence)?.probabilities?.[i];
    const now=l.probabilities[i];
    const updated=skipped!=null && (Math.abs(skipped-c.without[i])>.001 || Math.abs(now-c.with[i])>.001)?
      `<span class="heard-today">现在再看${name(i)}　略过这笔 ${rate(skipped)}　算上 ${rate(now)}</span>`:"";
    return `<li><details ${open?"open":""}><summary>${label}</summary>
      <div class="ear-page">
        <div>我当时猜，咱们有${name(i)}，${seat(r,c.player)}这样出招的机会是 ${rate(rates[1])}。没有时是 ${rate(rates[0])}。</div>
        ${updated}<button type="button" data-rehear aria-expanded="false">试试你的猜法</button>
        ${instrument(r,c,i)}
      </div>
    </details></li>`;
  }).join("");
}

export function hearing(r:Perspective,l:Lesson,t?:Trial) {
  const rows=earPages(r,l,t);
  return rows?`<div class="heard-choices"><h3>哪一声让我改了主意？</h3>
    <ul class="hear-list">${rows}</ul>
    <p>箭头对比当时的两次估计。先看结果和补牌，再算上对方为什么选这一招。</p>
    <button type="button" data-back-hearing hidden>↶　回到刚才那笔</button></div>`:"";
}

export function bindHearing(r:Perspective,l:Lesson) {
  const book=document.querySelector<HTMLElement>(".notebook");
  const list=book?.querySelector<HTMLElement>(".hear-list");
  if (!book || !list) return;
  const back=book.querySelector<HTMLButtonElement>("[data-back-hearing]")!;
  // Untouched sliders retain their full-precision probabilities.
  function refresh(el:HTMLElement,reset=false,equal=false) {
    const panel=el.closest<HTMLElement>(".rehear")!;
    const c=l.clues.find(x=>x.sequence===Number(panel.dataset.source))!;
    const s=Number(panel.dataset.gem), rates=c.chances[s]!;
    const p=c.without[s], average=p*rates[1]+(1-p)*rates[0];
    const values=[...rates];
    for (const input of panel.querySelectorAll<HTMLInputElement>("[data-willing]")) {
      const i=Number(input.dataset.willing);
      if (reset || equal) input.value=String((equal?average:rates[i])*100);
      values[i]=input.valueAsNumber/100;
      const value=rate(values[i]);
      input.setAttribute("aria-valuetext",value);
      input.parentElement!.querySelector("output")!.textContent=value;
    }
    panel.querySelector<HTMLElement>(".heard-once")!.innerHTML=result(c,s,values[1],values[0]);
  }
  list.addEventListener("input",e=>{
    const el=e.target;
    if (el instanceof HTMLInputElement && el.hasAttribute("data-willing")) refresh(el);
  });
  book.addEventListener("click",e=>{
    const btn=(e.target as HTMLElement).closest<HTMLButtonElement>("button");
    if (!btn) return;
    if (btn.hasAttribute("data-rehear")) {
      const panel=btn.nextElementSibling as HTMLElement;
      panel.hidden=!panel.hidden;
      btn.setAttribute("aria-expanded",String(!panel.hidden));
      btn.textContent=panel.hidden?"试试你的猜法":"收起试算";
    }
    if (btn.hasAttribute("data-my-rates") || btn.hasAttribute("data-same-rates"))
      refresh(btn,btn.hasAttribute("data-my-rates"),btn.hasAttribute("data-same-rates"));
    if (btn.dataset.hearAt) {
      const c=l.clues.find(x=>x.sequence===Number(btn.dataset.hearAt));
      const s=Number(btn.dataset.hearGem);
      if (!c?.chances[s]) return;
      book.querySelector<HTMLButtonElement>('[data-sheet="cards"]')?.click();
      list.innerHTML=earPages(r,l,undefined,{clue:c,stone:s});
      const open=list.querySelector<HTMLButtonElement>("[data-rehear]")!;
      open.click();
      back.hidden=false;
      back.onclick=()=>{
        back.hidden=true;
        book.querySelector<HTMLButtonElement>('[data-sheet="play"]')?.click();
        btn.focus({preventScroll:true});
        btn.scrollIntoView({block:"center"});
      };
      open.focus({preventScroll:true});
      list.querySelector("details")!.scrollIntoView({block:"center"});
    }
  });
}
