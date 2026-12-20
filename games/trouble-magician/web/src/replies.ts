// After a simulated handoff we see exactly the rack the next seat cannot
// see. Enumerate what those stones permit, never how that seat would act.
// No draw or secret face is needed. An owl only changes the count.
import type { Game } from "./table";
import { Perspective, full, seat } from "./reading";

type Handoff={hp:number[];secrets:number;slots:number};
type Step={spell:number;die:number};
type State=Handoff & {path:Step[]; clear:boolean; gains?:number[]; winners?:number[]};
type Table={next:number;me:number;hand:number[];scores:number[];carried:number[];start:State};
type Route={state:State;title:string};

export function visibleTable(g:Game,me:number,t:Handoff):Table|undefined {
  const next=(me+1)%g.players.length, p=g.players[next];
  if (!p.hand?.length || p.hand.length!==p.hand_count || t.hp.some(v=>!v)) return;
  return {next,me,hand:p.hand.slice().sort((a,b)=>a-b),scores:g.players.map(q=>q.score),
    carried:g.players.map((q,i)=>i===me?t.secrets:q.secret_count),
    start:{hp:[...t.hp],secrets:p.secret_count,slots:t.slots,path:[],clear:false}};
}

const rolls=(k:number)=>k===1 || k===3;
function options(table:Table,z:State) {
  if (z.gains) return [];
  const first=z.path.at(-1)?.spell??1;
  const tiles=table.hand.slice();
  for (const {spell:k} of z.path) tiles.splice(tiles.indexOf(k),1);
  return [...new Set(tiles.filter(k=>k>=first))];
}

// Every transition here assumes an actual hit. A final owl collects
// before scoring. A clear overrides any simultaneous knockout.
function cast(table:Table,z:State,x:Step):State {
  const {next,hand,scores,carried}=table;
  const k=x.spell, n=z.hp.length;
  const hp=z.hp.map((v,i)=>{
    if (i===next) return [2,3,8].includes(k)?Math.min(6,v+(x.die||1)):v;
    const left=i===(next+1)%n, right=i===(next+n-1)%n;
    const hit=k<=2 || k===5 && (left || right) || k===6 && left || k===7 && right;
    return hit?Math.max(0,v-(x.die||1)):v;
  });
  const owl=Number(k===4 && z.slots>0);
  const path=[...z.path,x], clear=path.length===hand.length;
  const out:State={path,clear,hp,slots:z.slots-owl,secrets:z.secrets+owl};
  if (!clear && hp.every(Boolean)) return out;
  if (clear) hp.forEach((_,i)=>{if (i!==next) hp[i]=0});
  const gains=hp.map((v,i)=>i===next?3+out.secrets:v?1+carried[i]:0);
  const reached=scores.flatMap((v,i)=>v+gains[i]>=8?[i]:[]);
  out.gains=gains;
  out.winners=reached.filter(i=>!reached.some(j=>gains[j]>gains[i] ||
    gains[j]===gains[i] && hp[j]>hp[i]));
  return out;
}

export function endings(table:Table) {
  const rows:State[]=[];
  function visit(z:State) {
    if (z.gains) { rows.push(z); return; }
    for (const spell of options(table,z)) {
      for (const die of rolls(spell)?[1,2,3]:[0]) visit(cast(table,z,{spell,die}));
    }
  }
  visit(table.start);
  return rows;
}

// Use a short witness, preferring a line without dice when tied. These
// are existential bounds for successful calls, not weighted forecasts.
export function examples(table:Table,rows=endings(table)) {
  const {next,me}=table;
  const dice=(z:State)=>z.path.filter(x=>x.die).length;
  const list=rows.slice().sort((a,b)=>a.path.length-b.path.length || dice(a)-dice(b));
  const paths:Route[]=[];
  const put=(state:State|undefined,title:string)=>{
    if (state && !paths.some(x=>x.state===state)) paths.push({state,title});
  };
  put(list.find(z=>z.hp[me]===0),"咱们出局");
  const solo=list.find(z=>z.winners!.length===1 && z.winners![0]===next);
  const joint=list.find(z=>z.winners!.includes(next));
  if (solo) put(solo,"下家独赢");
  else put(joint,"下家并列获胜");
  put(list.find(z=>z.winners!.length && !z.winners!.includes(next)),"别人登顶");
  if (!paths.length || paths.every(x=>x.state.path.length>list[0].path.length)) put(list[0],"拿下本轮");
  return paths;
}

export function replay(table:Table,route:Step[]) {
  let z=table.start;
  for (const x of route) {
    if (!options(table,z).includes(x.spell) || !(rolls(x.spell)?[1,2,3]:[0]).includes(x.die)) break;
    z=cast(table,z,x);
  }
  return z;
}

// This counts enemy casts from the handoff, not the earlier policy
// sensitivity test that grants the player a heart *before* choosing.
export function extraHeart(table:Table,paths:Route[]) {
  const {me,start}=table;
  const first=paths.find(x=>!x.state.hp[me]);
  if (!first || start.hp[me]>=6) return "";
  const hp=start.hp.slice();
  hp[me]++;
  const before=first.state.path.length;
  const next=endings({...table,start:{...start,hp}}).filter(x=>!x.hp[me]);
  if (!next.length) return "交棒时咱们要是多一滴血，下家这回合就没法让咱们出局了。";
  const after=Math.min(...next.map(x=>x.path.length));
  return after>before ? `现在最快 ${before} 声就能带走咱们。交棒时多一滴血，下家至少得念 ${after} 声。` : "";
}

function view(r:Perspective,table:Table,z:State,paths:Route[],chosen:number,heart:string) {
  const {next,me,hand,scores}=table;
  const actor=seat(r,next);
  const chips=paths.map(({title,state},i)=>`<button type="button" data-route="${i}" aria-pressed="${i===chosen}">${state.path.length} 声 · ${title}</button>`);
  const calls=z.path.map(({spell,die},i)=>{
    const pick=die?[1,2,3].map(n=>`<button type="button" data-redo-roll="${i}" data-rolled="${n}"
      aria-label="第 ${i+1} 声掷 ${n}" aria-pressed="${n===die}">${n}</button>`).join(""):"";
    return `<li><b>${full(spell)}</b>${die?`<div><span>掷</span>${pick}</div>`:""}</li>`;
  }).join("");
  const winners=z.winners;
  const tags=z.hp.map((hp,i)=>{
    const old=table.start.hp[i];
    const change=old===hp?`${hp} 血`:`${old} → ${hp} 血`;
    const points=z.gains?`${scores[i]} ＋ ${z.gains[i]} = ${scores[i]+z.gains[i]} 分`:`${scores[i]} 分`;
    return `<span class="${winners?.includes(i)?"crowned":i===me?"actor":""}">
      <b>${seat(r,i)}</b><strong class="${hp<old?"lost":""}">${change}</strong><small>${points}</small></span>`;
  }).join("");
  const available=options(table,z);
  let end=available.length?"再选一块，得按顺序哦。":"手里还有石头，可接不上了。";
  const can=available.map(k=>`<button type="button" data-add-reply="${k}">${full(k)}</button>`).join("");
  if (winners) {
    const hit=z.hp.flatMap((v,i)=>!v?[seat(r,i)]:[]);
    end=z.clear?`${actor}清空手牌。`:`${actor}击倒${hit.join("、")}，拿下这轮。`;
    if (!winners.length) end+="还没人到八分。";
    else {
      end+=winners.map(i=>seat(r,i)).join("、")+(winners.length===1?"赢下整场。":"并列获胜。");
      if (scores.filter((v,i)=>v+z.gains![i]>=8).length>1) end+="一起过线，先比本轮得分，再比余血。";
    }
  }
  const bonus=z.secrets-table.start.secrets;
  return `<div class="reply-stones">${actor}手里　<b>${hand.join("、")}</b></div>
    <small>假如下家都猜中，试一条最短的路。</small>
    ${heart?`<div class="reply-heart">${heart}</div>`:""}
    <div class="reply-tools">${chips.join("")}
      <button type="button" data-reply-reset>自己排一串</button></div>
    ${calls?`<ol class="reply-steps">${calls}</ol>`:""}
    <div class="walk-desk">${tags}</div>
    <div class="reply-after">${bonus?`这串拿了 ${bonus} 块秘密石。`:""}${end}</div>
    <div class="reply-tools">${can}${z.path.length?'<button type="button" data-reply-undo>↶　撤一声</button>':""}</div>
    <small>这里只看牌面能走通的路。骰点可以换，提前结束就停。下家自己可看不到这些牌。</small>`;
}

export function bindReplies(panel:HTMLElement,r:Perspective,g:Game,me:number,t:Handoff) {
  const box=panel.querySelector<HTMLDetailsElement>(".next-turn");
  const table=box && visibleTable(g,me,t);
  if (!box || !table) return;
  const root=box.querySelector<HTMLElement>(".next-view")!;
  let ready=false;
  box.ontoggle=()=>{
    if (!box.open || ready) return;
    ready=true;
    const paths=examples(table), heart=extraHeart(table,paths);
    let current=paths[0].state;
    root.innerHTML=view(r,table,current,paths,0,heart);
    root.onclick=e=>{
      const btn=(e.target as HTMLElement).closest<HTMLButtonElement>("button");
      if (!btn) return;
      const path=current.path.slice();
      const d=btn.dataset;
      let choice=-1;
      if (d.route!==undefined) {
        choice=Number(d.route);
        current=paths[choice].state;
      } else if (d.replyReset!==undefined) current=table.start;
      else if (d.replyUndo!==undefined) current=replay(table,path.slice(0,-1));
      else if (d.redoRoll!==undefined) {
        const i=Number(d.redoRoll);
        path[i]={...path[i],die:Number(d.rolled)};
        current=replay(table,path);
      } else if (d.addReply!==undefined) {
        const spell=Number(d.addReply);
        current=replay(table,[...path,{spell,die:rolls(spell)?1:0}]);
      } else return;
      root.innerHTML=view(r,table,current,paths,choice,heart);
      const selector=d.redoRoll!==undefined?
        `[data-redo-roll="${d.redoRoll}"][data-rolled="${d.rolled}"]` :
        choice>=0 ? `[data-route="${choice}"]` :
        d.replyReset!==undefined?"[data-reply-reset]":"[data-add-reply],[data-reply-undo]";
      root.querySelector<HTMLButtonElement>(selector)?.focus({preventScroll:true});
      root.querySelector(".reply-after")?.scrollIntoView({block:"nearest"});
    };
  };
}
