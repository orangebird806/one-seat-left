// Questions allow every legal cast. Only some of those casts have two
// comparable estimates. Keep proof of absence, rules, and the dedicated
// dragon comparison distinct from the ordinary continuation scores.
import { Game } from "./table";
import { finishReason } from "./results";
import { Lesson, Perspective, index, name, pct, seat } from "./reading";

function inventory(r:Perspective,g:Game,l:Lesson,k:number) {
  const parts:string[]=[];
  let total=0;
  const add=(where:string,n:number)=>{
    if (n>0) {
      total+=n;
      parts.push(`${where} ${n} 块`);
    }
  };
  add("桌面",g.board[k]);
  for (let j=1;j<g.players.length;j++) {
    const i=(l.seat+j)%g.players.length;
    add(seat(r,i),g.players[i].hand?.filter(x=>x===k).length??0);
  }
  add("咱们的秘密石",g.players[l.seat].secrets?.filter(x=>x===k).length??0);
  return total===k?parts.join("、"):"";
}

function proof(r:Perspective,g:Game,l:Lesson,k:number) {
  if (!l.unseen[k]) {
    const counts=inventory(r,g,l,k);
    return counts ? `${counts}。${k} 块都齐啦。` :
      `${name(k)}一共 ${k} 块，都能数到啦。`;
  }
  if (l.draws_after_miss[k]===0) {
    // Only identify a move by number on a complete, single-round trail.
    const moves=g.events.filter(e=>e.round===g.round &&
      ["cast","miscast","take_secret","stop"].includes(e.kind));
    const j=moves.map(e=>e.player===l.seat && e.kind==="miscast" && e.spell===k).lastIndexOf(true);
    const when=j<0 ? "上次" : `第 ${g.sequence-moves.length+j+1} 手`;
    return `${when}你就念空了，中间还没摸新牌呢。`;
  }
  return "把咱们念过的、摸过的都算上，哪手牌里都没有它。";
}

export function cost(g:Game,l:Lesson,k:number) {
  const hp=g.players[l.seat].hp;
  if (hp===1) return "只剩一滴血，这声会让咱们直接出局。";
  if (k!==1) return `念空扣一滴血，剩 ${hp-1} 滴，轮到下家。`;
  if (hp===2) return "只剩两滴血，反噬掷出 2 或 3 就出局。";
  if (hp===3) return "只剩三滴血，反噬掷出 3 就出局。";
  return `反噬扣一到三滴血，剩 ${hp-3} 到 ${hp-1} 滴，轮到下家。`;
}

export function attemptText(r:Perspective,g:Game,l:Lesson,tried:number) {
  const a=l.analysis;
  if (tried===index(l.action)) return "这一手，咱们想到一块儿啦。";
  if (tried===1 && a?.declined) return "这声一定念空。可我还真拿它算过一回。";
  if (tried && l.probabilities[tried]===0 && l.physical[tried]===0) {
    return `${proof(r,g,l,tried)}${cost(g,l,tried)}这声我没算胜算。`;
  }
  if (a?.misdirection) {
    const k=a.misdirection.normal;
    if (tried===k) return `照常打，我也选${name(k)}。再看看另一种办法。`;
    const value=(s:number)=>a.lines.find(x=>x.spell===s)?.value;
    const v=value(tried), w=value(k);
    if (v!==undefined && w!==undefined) {
      const digits=pct(v,2)===pct(w,2)?3:2;
      return `照常打，${name(tried)}胜算 ${pct(v,digits)}，${name(k)}是 ${pct(w,digits)}。我又把${name(k)}和故意念空的巨龙单独算了一遍。`;
    }
    return `这一手，我把古代巨龙单独拿来和${name(k)}比过。`;
  }
  if (!a?.lines.some(x=>x.spell===tried)) return "这招我没算胜算。";
  return "来，咱们对照着看。";
}

// A known miss has a certain price. Only score it if it actually ends
// the round. No inferred hand, draw, or continuation value is needed.
export function backfireResult(g:Game) {
  const hp=g.players.map((p,i)=>i===g.turn?0:p.hp);
  const gains=g.players.map((p,i)=>hp[i]?1+p.secret_count:0);
  const scores=g.players.map((p,i)=>p.score+gains[i]);
  const candidates=scores.flatMap((v,i)=>v>=8?[i]:[]);
  const winners=candidates.filter(i=>!candidates.some(j=>gains[j]>gains[i] ||
    gains[j]===gains[i] && hp[j]>hp[i]));
  return {hp,gains,scores,winners};
}

function price(r:Perspective,g:Game,l:Lesson,k:number) {
  const me=g.players[l.seat];
  const proofText=`<p><b>${name(k)}</b>　${proof(r,g,l,k)}</p><p>${cost(g,l,k)}</p>`;
  if (me.hp>(k===1?3:1)) return proofText;
  const {hp,gains,scores,winners}=backfireResult(g);
  const rows=g.players.map((p,i)=>`<tr><th>${seat(r,i)}</th><td>${hp[i]}</td>
    <td>${gains[i] ? `1 ＋ ${p.secret_count}` : "0"}</td>
    <td>${p.score} → <b>${scores[i]}</b></td></tr>`).join("");
  const win=winners.length ? `${winners.map(i=>seat(r,i)).join("、")}${winners.length>1?"共同":""}赢下整场。${finishReason(scores,gains,hp,winners)}` :
    `没人够 8 分。下一轮，${seat(r,(g.turn+1)%g.players.length)}先开口。`;
  const stake=me.secret_count?`咱们那 ${me.secret_count} 块秘密石也没分啦。`:"";
  return `${proofText}<div class="empty-cost">
    <b>${me.hp===1?"反噬出局，这轮就到这儿。":"要是这一掷让咱们出局……"}</b>
    <p>没人拿击杀分，活着的各拿一分，再加秘密石。${stake}</p>
    <table><thead><tr><th>座位</th><th>余血</th><th>存活 ＋ 秘密石</th><th>累计分</th></tr></thead>
      <tbody>${rows}</tbody></table><p>${win}</p></div>`;
}

function skipped(g:Game,l:Lesson) {
  const a=l.analysis;
  if (!a || g.turn!==l.seat || g.phase!=="playing") return [];
  return g.legal_actions.flatMap(m=>{
    if (m.type!=="cast") return [];
    const k=m.spell;
    if (k===1 && (a.declined || a.misdirection) || a.lines.some(x=>x.spell===k)) return [];
    return l.probabilities[k]===0 && l.physical[k]===0 ? [k]:[];
  });
}

export function emptyPanel(r:Perspective,g:Game,l:Lesson) {
  if (r.seat!==l.seat || g.viewer!==l.seat) return "";
  const options=skipped(g,l);
  if (!options.length) return "";
  const chips=options.map((k,i)=>`<button type="button" data-empty="${k}" aria-pressed="${i===0}">${name(k)}</button>`).join("");
  return `<details class="fold skipped"><summary>手里没有，硬念呢？</summary>
    <div class="empty-choices">${chips}</div>
    <div class="empty-price" aria-live="polite">${price(r,g,l,options[0])}</div>
    <small>这几招一定念空。我没拿它们比胜算，倒是能算出会赔什么。</small></details>`;
}

export function bindEmpty(r:Perspective,g:Game,l:Lesson,attempt?:number) {
  const card=document.querySelector<HTMLDetailsElement>(".notebook .skipped");
  if (!card) return;
  const buttons=card.querySelectorAll<HTMLButtonElement>("[data-empty]");
  buttons.forEach(button=>{
    const k=Number(button.dataset.empty);
    button.onclick=()=>{
      buttons.forEach(b=>b.setAttribute("aria-pressed",String(b===button)));
      card.querySelector<HTMLElement>(".empty-price")!.innerHTML=price(r,g,l,k);
    };
    if (k===attempt) {
      card.parentElement!.prepend(card);
      card.open=true;
      button.click();
    }
  });
}
