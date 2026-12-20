// A rehearsal ranks the best continuation after one hypothetical hit.
// An actual turn updates the reading, explores that branch afresh and
// only then asks how much the announcement might disclose.
import { confidenceView } from "./confidence";
import { capWinner, missingSpells } from "./finish";
import { Lesson, Perspective, Revisit, SignalState, cast, index, listenerFor, name, pct, seat } from "./reading";

type Change = keyof NonNullable<Revisit["tests"]>;
const labels:Record<Change,string>={
  hand:"沿用原先的猜牌",scope:"照旧筛选后招",table:"沿用原先对整桌的判断",hand_scope:"猜牌和筛选都照旧",
};

function returnTo(q:Revisit,now:number) {
  const was=q.expected.spell;
  // Only describe a reversal when the new plan is actually scored in
  // both searches. An unexamined move does not have a known value.
  const keys:Change[]=["hand","scope","table","hand_scope"];
  return keys.filter(k=>{
    const row=q.tests?.[k];
    return row && row.spell===was && row.values[now]!=null &&
      row.values[was]!>row.values[now]!+.0001;
  });
}

const readChange=(l:Lesson,q:Revisit,now:number)=>{
  const [v]=[q.expected.spell,now].filter(Boolean).map(s=>({
    s,from:q.probabilities[s],to:l.probabilities[s],shift:l.probabilities[s]-q.probabilities[s],
  })).sort((x,y)=>Math.abs(y.shift)-Math.abs(x.shift));
  return v;
};

// Name a previously shallow continuation only with a direct test on
// the cap AND a separate ban on its last spell. Avoid die and reveal
// paths here: a single sequence may represent several different boards.
export function longerRoute(l:Lesson,q:Revisit,now:number) {
  const checks=q.tests;
  if (!checks || checks.hand || !q.expanded || checks.scope.spell!==q.expected.spell) return;
  const a=l.analysis!.lines.find(x=>x.spell===now), b=l.analysis!.lines.find(x=>x.spell===q.expected.spell);
  if (!a?.limits || !b || now<5 || a.value<=b.value+.003) return;
  for (const f of a.finishes??[]) {
    if (!f.clear || f.spells.length<2 || f.spells[0]!==now || f.chance<.05) continue;
    const k=f.spells.length-1, end=f.spells[k];
    if (capWinner(l,k)!==b || capWinner(l,k+1)!==a || checks.scope.values[now]==null ||
        Math.abs(a.limits[k-1]-checks.scope.values[now]!)>1e-7 ||
        !missingSpells(l,a,b).some(x=>x.k===end && x.lead===b && x.reversal)) continue;
    let branches=a.branches, chance=1;
    for (let j=0;j<k;j++) {
      const hit=branches.find(v=>v.hit);
      if (!hit || hit.die || hit.secret || hit.follow?.spell!==f.spells[j+1]) {
        chance=0;break;
      }
      chance*=hit.chance;
      branches=hit.next??[];
    }
    if (!chance) continue;
    return {end,k,chance,prior:chance*q.chance,path:f.spells.slice(0,k),finish:f.chance};
  }
}

const intended=(s:number)=>s===8?"喝药":cast(s);

function oldDecision(q:Revisit) {
  const rerun=q.carried;
  if (!rerun) return;
  const scores=rerun.values.flatMap((v,s)=>v===null?[]:[{s,v}]).sort((a,b)=>b.v-a.v||b.s-a.s);
  const best=scores[0];
  const hide=best.v>rerun.values[rerun.spell]!+.0000001;
  return {choice:rerun.spell,best:best.s,hide};
}
export function reconsider(l:Lesson,against?:number) {
  const a=l.analysis, q=a?.revisit;
  if (!a || !q || !q.tests || a.discretion || q.advised!==q.spell ||
      (against!==undefined && against!==q.expected.spell) || (q.secret && !q.expanded)) return;
  const now=a.initial, was=q.expected.spell, keys=returnTo(q,now);
  const lead=`我刚才还想${intended(was)}呢。`;
  if (keys.length!==1) return;
  if (keys[0]==="hand") {
    const {s,from,to,shift}=readChange(l,q,now);
    if (Math.abs(shift)<.06 || (s===now)!==(shift>0)) return;
    const which=`${q.spell===s?"还留着":"手里有"}一块${name(s)}`;
    if (s===q.spell && shift>.1 && q.secret===0) {
      const alt=oldDecision(q);
      const again=`还有一块的把握从 ${pct(from,1)} 涨到 ${pct(to,1)}`;
      if (alt?.hide && alt.choice===s && alt.best===was)
        return `照刚才的猜法，${intended(was)}占优，想藏线索我才会再念${name(s)}。现在${again}，光比胜算也选它啦。`;
      return lead+`可再来一块${name(s)}，我的把握从 ${pct(from,1)} 涨到了 ${pct(to,1)}。`;
    }
    const verb=shift>0?"涨到":"掉到";
    return lead+`可${which}的把握，从 ${pct(from,1)} ${verb}了 ${pct(to,1)}。`;
  }
  if (keys[0]==="scope" && q.chance<.12) {
    const extra=longerRoute(l,q,now);
    if (extra) {
      const last=extra.end===8?"喝药":cast(extra.end);
      const play=extra.path.every(s=>s===now) && extra.k>1 ? `连念 ${extra.k} 声${name(now)}` :
        extra.path.map(name).join("、");
      return lead+`可${play}，再${last}，正好能清空。少算最后一声我就错过啦。`;
    }
    const first=q.secret?`真翻出了${name(q.secret)}，`:"真走到这儿了，";
    return lead+first+`多往后算几步，${name(now)}反超啦。`;
  }
}

function correction(l:Lesson,q:Revisit,now:number) {
  const t=readChange(l,q,now);
  if (Math.abs(t.shift)<.01 || (q.secret && !q.expanded)) return "";
  const s=t.s;
  const rev=l.reading?.revisions.find(x=>x.stone===s)?.without.probabilities[s];
  const delta=rev==null ? 0:t.to-rev;
  const clue=rev!=null && delta*t.shift>0 && Math.abs(rev-t.from)<.4*Math.abs(t.shift) ?
    `我把${name(s)}这笔校正擦掉试了试，把握就回到 ${pct(rev,1)}。`:"";
  const copies=q.spell===s?`念中一块后，手里还有${name(s)}`:`手里有${name(s)}`;
  return `<p>${q.spell===s?"":"两回都按"+name(q.spell)+"念中来猜。"}${copies}的把握从
    <b>${pct(t.from,1)}</b> 变成 <b>${pct(t.to,1)}</b>。${clue}</p>`;
}

function reason(r:Perspective,l:Lesson,q:Revisit,now:number) {
  const was=q.expected.spell, fresh=name(now);
  const chosen=index(l.action);
  if (was===now) {
    const p=listenerFor(l,now);
    const why=p && p.without===now?
      `先不管${seat(r,p.seat)}能听出什么，我还是会${intended(now)}。`:
      `只比胜算，排头的还是${fresh}。`;
    return why+`可真要开口，我还想少漏点线索，就改成了${name(chosen)}。`;
  }
  const keys=returnTo(q,now);
  const long=longerRoute(l,q,now);
  const pruned=q.tests?.scope.values[now]===null && q.tests.scope.spell===was &&
    !(q.secret && !q.expanded) && q.probabilities[now]>0 && q.probabilities[now]<.02499;
  const focus=pruned?
    `上页我把${fresh}划掉了，当时算它只有 ${pct(q.probabilities[now],2)} 的把握。轮到这一步再把它放回来，居然是它排第一。`:
    long?
    `从上页叫猫头鹰、翻出${name(q.secret)}，一路到${long.path.map(name).join("、")}都中，只有 ${pct(long.prior,3)}。
      现在从这儿起算，连中这 ${long.k} 声就有 ${pct(long.chance,1)}。再接${name(long.end)}清空是 ${pct(long.finish,1)}。`:
    q.secret && !q.expanded?
    `刚才还没细算翻出哪一块。现在我看见了${name(q.secret)}，重算一遍，${fresh}排第一。`:
    keys.length>1?`只比胜算，下面标绿的几行都能让${name(was)}重新排第一。`:
    keys[0]==="hand"?`还拿上一页的猜法配这手牌，${name(was)}的胜算就又排第一了。`:
    keys[0]==="scope"?`上页我把不大容易走到的后招略过去了。要是按原来的办法筛，还是${name(was)}。`:
    keys[0]==="table"?`把我对这桌人打法的判断换回刚才那一份，${name(was)}就又排第一。`:
    keys[0]==="hand_scope"?`猜牌和筛后招的办法要一起换回去，原来的${name(was)}才又排第一。`:
    `这一页重算，${fresh}排到了前头。`;
  const old=oldDecision(q);
  const hidden=old?.hide ? `沿用原来的猜牌，${name(old.best)}的胜算更高。可真要开口，为了少漏线索，我会${intended(old.choice)}。`:"";
  if (!l.analysis?.discretion && hidden && keys.length===1 && keys[0]==="hand" && old?.best===was)
    return hidden+`现在，${fresh}连胜算也排第一了。`;
  const shift=l.analysis?.discretion?`这回按胜算我会选${fresh}，再想想该藏哪句，最后才选${name(chosen)}。`:"";
  return focus+hidden+shift;
}

function sideBySide(l:Lesson,q:Revisit,now:number) {
  const a=l.analysis!, was=q.expected.spell, last=index(l.action);
  const alt=was===now?last:now;
  const entry=(label:string,one:number|null,two:number|null,active:boolean)=>{
    const digits=one!==null && two!==null && Math.abs(one-two)<.0001?3:2;
    const show=(value:number|null)=>value==null?"没算":pct(value,digits);
    return `<tr${active?' class="restore"':""}><th>${label}</th><td>${show(one)}</td><td>${show(two)}</td></tr>`;
  };
  const keyset=returnTo(q,now);
  const current=(k:number)=>a.lines.find(x=>x.spell===k)?.value??null;
  const other=!alt?q.expected.stop:q.expected.alternative?.spell===alt?q.expected.alternative.value:null;
  const rows=other===null?"":entry("上一页的预想",q.expected.value,other,false);
  const check=(key:Change,z?:SignalState)=>{
    if (!z) return "";
    return entry(labels[key],z.values[was],z.values[alt],keyset.includes(key));
  };
  const tests=q.tests?check("hand",q.tests.hand)+check("scope",q.tests.scope)+check("table",q.tests.table)+
    check("hand_scope",q.tests.hand_scope):"";
  const basis=tests?"横线下方每次从现在重算，只换掉这一项。":"";
  return `<table><thead><tr><th>整场胜算</th><th>${name(was)}</th><th>${name(alt)}</th></tr></thead>
    <tbody>${rows}${entry("现在",current(was),current(alt),false)}</tbody>${tests?`<tbody class="compare-old">${tests}</tbody>`:""}</table>
    <small>都从这声念中后算。${basis}${a.discretion?"选招时另算会漏多少线索。":""}</small>`;
}

export function revisitPanel(r:Perspective,l:Lesson,live:boolean) {
  const q=l.analysis?.revisit;
  if (!q || q.expected.spell===index(l.action)) return "";
  const now=l.analysis!.initial, old=q.expected.spell;
  const recall=q.spell===q.advised?`上页${intended(old)}占优`:`顺着这招，我原想${intended(old)}`;
  const reveal=q.secret && q.expanded?`，翻出${name(q.secret)}`:"";
  const head=`第 ${q.number} 手 · ${name(q.spell)}念中${reveal}`;
  const card=l.analysis?.repeat;
  const why=card && card.pair>1e-9 && Math.abs(card.conditional-l.probabilities[card.spell])>.025 ?
    `<button type="button" data-another>再有一块${name(card.spell)}，怎么算的？　↗</button>`:"";
  const jump=live && r.seat===l.seat?`<button type="button" data-prior="${q.number}">翻回第 ${q.number} 手　↶</button>`:"";
  return `<details class="revisit"><summary>${recall}，怎么换了？</summary>
    <div class="revisit-title"><b>${head}</b>${jump}</div>
    <p>${reason(r,l,q,now)}</p>${q.tests?.hand?correction(l,q,now):""}
    ${sideBySide(l,q,now)}${why}</details>`;
}

// A conditional probability, a newly learned face and a fresh
// calibration are three different steps. Do not merge them into a clue.
export function secondStone(l:Lesson) {
  const t=l.analysis?.repeat;
  if (!t || t.pair<=1e-9 || t.first<=0) return "";
  const {spell:k,first,pair,conditional:old,secret}=t;
  const now=l.probabilities[k];
  const prob=pair/first;
  const digits=Math.min(pair,1-first)<.0005 ? 3:2;
  const owner=`第 ${t.number} 手念${name(k)}之前`;
  const share=`<div class="copy-counts"><span>至少一块 <b>${pct(first,digits)}</b></span>
    <span>至少两块 <b>${pct(pair,digits)}</b></span></div>`;
  const next=secret?`<p>再看猫头鹰翻出的${name(secret)}，把握${Math.abs(prob-old)<.00005?"还是":"变成"}
    <b>${pct(old,2)}</b>。</p>`:"";
  const changed=Math.abs(old-now)>.00005;
  const top=Math.abs(old-now)>.075?"　·　我改过这一笔":"";
  const after=changed?`<p>中间没人再出招。我重新估了一遍剩下的牌，写下了 <b>${pct(now,2)}</b>。</p>`:
    `<p>拿剩下的手牌重猜，这一笔也一样。</p>`;
  const val=pct(prob,2);
  const exact=pair>.0001 && first<.99999 ?
    `<div class="copy-sum">${pct(pair,digits)} ÷ ${pct(first,digits)} ≈ <b>${val}</b></div>`:"";
  return `<details class="copies"><summary>刚念中${name(k)}，还有一块吗？${top}</summary>
    <div class="copy-inside"><h4>${owner}</h4>${share}
    <div aria-hidden="true" class="copy-odds"><i style="width:${100*first}%"><b style="width:${100*Math.min(1,prob)}%"></b></i></div>
    <p>念中了，没这块的手牌就划掉。剩下这些里，原来至少有两块的才够再念一次。${exact?"":`算下来是 <b>${val}</b>。`}</p>
    ${exact}${next}${after}${l.analysis?.confidence?.earlier ? confidenceView(l):""}</div></details>`;
}

export function bindSecondStone() {
  const notebook=document.querySelector<HTMLElement>(".notebook");
  const card=notebook?.querySelector<HTMLDetailsElement>(".copies");
  if (!notebook || !card) return;
  notebook.querySelector<HTMLButtonElement>("[data-another]")?.addEventListener("click",()=>{
    notebook.querySelector<HTMLButtonElement>('[data-sheet="cards"]')?.click();
    card.open=true;
    card.querySelector("summary")?.focus({preventScroll:true});
    card.scrollIntoView({block:"center"});
  });
}
