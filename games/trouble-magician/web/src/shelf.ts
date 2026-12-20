// The shelf exists only on this browser and origin. A question is a
// participant's pre-cast view plus that view's precomputed explanation.
// No room object, player name, credential or subsequent action is stored.
import { index, Lesson, Perspective } from "./reading";
import type { Game } from "./table";

export type Exercise = {game:Game; lesson:Lesson; choices:number[]};
export type Saved = Exercise & {id:string; saved:number};

const prefix="magician:shelf:v1:";
const validId=(id:string)=>/^[a-z0-9]{6,32}$/.test(id);
const face=(s:number)=>Number.isInteger(s) && s>=1 && s<=8;

function sameView(g:Game,l:Lesson) {
  if (g.phase!=="playing" || !l.action || g.turn!==g.viewer || g.turn!==l.seat ||
      g.sequence!==l.sequence || g.result!==null || !g.players[g.turn] ||
      g.players.length<2 || g.players.length>5) return false;
  if (!g.legal_actions.some(a=>index(a)===index(l.action)) || !g.legal_actions.every(a=>
      a.type==="stop" || a.type==="cast" && face(a.spell))) return false;
  return g.players.every((p,i)=>i===l.seat?
      p.hand===null && p.secrets?.length===p.secret_count && p.secrets.every(face):
      p.secrets===null && p.hand?.length===p.hand_count && p.hand.every(face));
}

// A damaged local record is never rendered as text or markup. All strings
// in a participant question are game enums or version identifiers.
function dataOnly(x:unknown):boolean {
  if (x===null || typeof x==="boolean") return true;
  if (typeof x==="number") return Number.isFinite(x);
  if (typeof x==="string") return /^[a-z][a-z0-9_-]{0,47}$/.test(x);
  if (Array.isArray(x)) return x.every(dataOnly);
  if (typeof x!=="object") return false;
  return Object.entries(x).every(([k,v])=>/^[a-z][a-z0-9_]*$/.test(k) &&
    !["name","token","code","seed","deck","rng","secret_pool","constructor","prototype"].includes(k) && dataOnly(v));
}

function question(game:Game,lesson:Lesson,trail:Game["events"]):Exercise {
  if (!sameView(game,lesson)) throw new Error("请在自己的出招前留题。");
  const {sequence,viewer,turn,round,minimum,board,deck_count,secret_slots,legal_actions}=game;
  const events=trail.filter(e=>e.round===round && ["stop","take_secret","cast","miscast"].includes(e.kind))
    .map(({round,player,kind,spell,die})=>({round,player,kind,spell,die}));
  const players=game.players.map(({hp,score,hand_count,hand,secret_count,secrets},i)=>({
    hp,score,hand_count,hand:i===viewer?null:hand,secret_count,secrets:i===viewer?secrets:null,
  }));
  // All legal actions, including physically impossible spells, are offered.
  // Never infer the answer from a missing button.
  const choices=legal_actions.map(index);
  const g:Game={sequence,viewer,turn,round,minimum,board,deck_count,secret_slots,legal_actions,
    players,phase:"playing",winners:[],last_transition:null,result:null,events};
  return {game:g,lesson,choices};
}

function read(id:string):Saved|null {
  if (!validId(id)) return null;
  try {
    const raw=localStorage.getItem(prefix+id);
    if (!raw) return null;
    const row=JSON.parse(raw) as Saved;
    if (!dataOnly(row) || row.id!==id || !Number.isSafeInteger(row.saved) ||
        !sameView(row.game,row.lesson) || row.choices.join()!==row.game.legal_actions.map(index).join()) return null;
    return row;
  } catch { return null; }
}

export function shelf() {
  const pages:Saved[]=[], broken:string[]=[];
  try {
    for (let i=0;i<localStorage.length;i++) {
      const key=localStorage.key(i);
      if (!key?.startsWith(prefix)) continue;
      const id=key.slice(prefix.length);
      if (!validId(id)) continue;
      const row=read(id);
      if (row) pages.push(row);
      else broken.push(id);
    }
  } catch { return {pages,broken,unavailable:true}; }
  pages.sort((x,y)=>y.saved-x.saved || y.id.localeCompare(x.id));
  return {pages,broken,unavailable:false};
}

export function forget(id:string) {
  if (!validId(id)) return false;
  try {
    localStorage.removeItem(prefix+id);
    return true;
  } catch { return false; }
}

const signature=(p:Exercise)=>JSON.stringify([p.game,p.lesson.version,p.lesson.probabilities,p.lesson.action]);

function save(g:Game,l:Lesson,trail:Game["events"]) {
  const item=question(g,l,trail);
  const key=signature(item);
  const prev=shelf().pages.find(row=>signature(row)===key);
  if (prev) return {id:prev.id,existed:true};
  const saved=Date.now();
  const id=saved.toString(36)+Math.random().toString(36).slice(2,9);
  const record={...item,id,saved};
  if (!dataOnly(record)) throw new Error("这份笔记的格式不对。");
  localStorage.setItem(prefix+id,JSON.stringify(record));
  return {id,existed:false};
}

export function keepTools(r:Perspective,g:Game,l:Lesson) {
  if (r.seat!==l.seat || !sameView(g,l)) return "";
  return `<details class="keep"><summary>✧　留下这一手</summary>
    <div><button data-save-question>存为课间题</button><a href="./lessons.html#mine" target="_blank" rel="noopener">我的题 ↗</a>
      <button data-export-views>导出复现文件</button></div>
    <p role="status" aria-live="polite">课间题只留在这个浏览器。复现文件含开局到出招前你看过的局面和自己的秘密石，遇到奇怪的建议时可以拿来复盘。</p>
  </details>`;
}

export function bindKeep(g:Game,l:Lesson,trail:Game["events"],fetchViews:()=>Promise<Game[]>) {
  const box=document.querySelector<HTMLElement>(".keep");
  if (!box) return;
  const status=box.querySelector<HTMLElement>("[role=status]")!;
  const button=box.querySelector<HTMLButtonElement>("[data-save-question]")!;
  button.onclick=()=>{
    try {
      const {id,existed}=save(g,l,trail);
      const link=document.createElement("a");
      link.href=`./lessons.html#mine/${id}`;
      link.target="_blank";
      link.rel="noopener";
      link.textContent="重做这一题 ↗";
      status.textContent=existed?"这题已经在本机的题集里啦。　":"收好了。下回先自己选，再来看我的笔记。　";
      status.append(link);
    } catch {
      status.textContent="这次没存下来。看看浏览器是否允许保存，或先腾出些空间。";
    }
  };
  const download=box.querySelector<HTMLButtonElement>("[data-export-views]")!;
  download.onclick=async()=>{
    download.disabled=true;
    try {
      const views=await fetchViews();
      if (!box.isConnected) return;
      if (views.length!==g.sequence+1 || !sameView(views.at(-1)!,l) ||
          !views.every((v,i)=>v.sequence===i && v.viewer===l.seat &&
            v.players.every((p,j)=>j===l.seat?p.hand===null:p.secrets===null)) || !dataOnly(views)) {
        throw new Error("Unexpected history");
      }
      const blob=new Blob([JSON.stringify(views)+"\n"],{type:"application/json"});
      const url=URL.createObjectURL(blob);
      const a=document.createElement("a");
      a.href=url;
      a.download=`magician-r${g.round}-move${g.sequence+1}.json`;
      a.click();
      setTimeout(()=>URL.revokeObjectURL(url),15000);
      status.textContent="已请求下载。文件到你开口前就停了，里面没有昵称、房间码和自己的手牌。";
    } catch {
      status.textContent="没能导出。请等桌面连上后再试。";
    } finally { download.disabled=false; }
  };
}
