// Recommend practice from the student's visible board. The candidates
// contain no solutions. Neither the outcome nor a classroom identifier
// participates in matching or leaves this browser.
import type { Game } from "./table";
import { name } from "./reading";

type Page={id:string;game:Game;choices:number[]};
type Trait={description:string;weight:number};
const unique=(xs:number[])=>Array.from(new Set(xs));

function traits(g:Game) {
  const found:Trait[]=[];
  const add=(ok:boolean,description:string,weight:number)=>{if (ok) found.push({description,weight});};
  const p=g.players, i=g.turn, n=p.length, me=p[i];
  const next=p[(i+1)%n], above=p[(i+n-1)%n];
  const others=p.filter((_,j)=>i!==j);
  const left=others.reduce((sum,q)=>sum+(q.hand?.filter(s=>s===3).length??0),0);
  const rest=g.legal_actions.some(t=>t.type==="stop");
  add(!g.sequence && left===2,"开局就看得见两块梦",14);
  add(me.hp===1,"自己只剩一滴血",12);
  add(me.hp===2,"自己只剩两滴血",6);
  add(me.hp===6 && rest,"满血，还能继续念或收手",5);
  add(me.hp===3 && me.hand_count===5,"三滴血，手里五块",4);
  add(me.hp===6 && !rest,"满血起手",2);
  add(n===2 && me.hand_count<=2,"两人局，手里至多两块",9);
  add(g.minimum===7 && rest,"刚刚念中了火球术",8);
  add(g.minimum===4 && rest,"猫头鹰刚刚飞回来",7);
  add(g.minimum===6 && rest,"刚念过暴风雪，还能接火球术",6);
  add(!rest && !!next.hand?.includes(1),"下家手里有古代巨龙",7);
  add(next.hp===2 && g.minimum<=6,"下家两滴血，可以念暴风雪",4);
  add(above.hp===1 && g.minimum<=7,"上家一滴血，可以念火球术",5);
  add(p.every(q=>q.hp===5),"每人都只掉了一滴血",8);
  add(p.filter(q=>q.score>=5).length>=2,"至少两个人拿到五分或更多",5);
  add(others.some(q=>q.score+q.secret_count>=7),"有人光靠存活和秘密石就能过线",7);
  add(others.some(q=>q.secret_count>=2),"有人已经拿走两块秘密石",4);
  add(g.secret_slots.length>0 && g.minimum<=4 && me.score+me.secret_count===4,"自己连秘密石算四分，桌上还有秘密石",5);
  return found;
}

// Avoid sending a student straight back to the identical visible puzzle.
// Ignore seat names, absolute seat indices, timestamps and earlier rounds.
function sameBoard(g:Game,h:Game) {
  const seats=(x:Game)=>x.players.map((_,j)=>{
    const p=x.players[(x.turn+j)%x.players.length];
    return [p.hp,p.score,p.hand_count,p.secret_count,j?p.hand:null,j?null:p.secrets];
  });
  return g.minimum===h.minimum && g.deck_count===h.deck_count &&
    g.secret_slots.length===h.secret_slots.length && g.board.join()===h.board.join() &&
    JSON.stringify(seats(g))===JSON.stringify(seats(h));
}

export function related(g:Game,tried:number,advice:number,pages:Page[]) {
  const want=unique([tried,advice]);
  const source=new Set(traits(g).map(t=>t.description));
  const score=pages.flatMap(({id,game,choices},j)=>{
    if (sameBoard(g,game)) return [];
    const together=traits(game).filter(t=>source.has(t.description)).sort((a,b)=>b.weight-a.weight);
    const common=want.filter(k=>choices.includes(k));
    const pair=common.length===2;
    const clue=together[0];
    const similarStart=clue && clue.weight===2 && common.length>0;
    if ((!clue || clue.weight<4) && !pair && !similarStart) return [];
    const description=clue && clue.weight>=4 ? clue.description:
      pair ? `也能在${name(tried)}和${name(advice)}之间选`:
      `满血起手，${name(common[0])}也在备选里`;
    const weight=(clue?.weight??0)+(pair?6:common.length)+
      (g.players.length===game.players.length?1:0)+(together[1]?.weight??0)/4;
    return [{id,number:j+1,players:game.players.length,description,weight}];
  });
  return score.sort((a,b)=>b.weight-a.weight || a.number-b.number)
    .filter((q,i,list)=>list.findIndex(z=>z.description===q.description)===i).slice(0,2);
}

export const morePractice=`<details class="related"><summary>换张桌子，练一手相似的？</summary>
  <div aria-live="polite">我找找看……</div></details>`;

export function bindRelated(g:Game,tried:number,advice:number) {
  const box=document.querySelector<HTMLDetailsElement>("details.related");
  if (!box) return;
  const body=box.querySelector<HTMLElement>("div")!;
  let loaded=false;
  box.ontoggle=async()=>{
    if (!box.open || loaded) return;
    loaded=true;
    try {
      // Only the bundled positions are requested. No query string or room
      // data is attached. The other question is opened in a separate tab.
      const pages=(await import("./positions.json")).default as unknown as Page[];
      if (!box.isConnected) return;
      const matches=related(g,tried,advice,pages);
      body.innerHTML=matches.map(q=>`<a href="./lessons.html#${q.id}" target="_blank" rel="noopener noreferrer">
        <b>第 ${q.number} 题　${q.players} 人局</b><span>${q.description}　↗</span></a>`).join("") ||
        '没找到很像的。<a href="./lessons.html" target="_blank" rel="noopener noreferrer">从课间题里挑一手　↗</a>';
    } catch {
      body.textContent="没能翻开题集。收起后再试试。";
      loaded=false;
    }
  };
}
