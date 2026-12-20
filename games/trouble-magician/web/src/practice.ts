// Simulated positions and two classroom layouts. Rebuild with
// tools/build_lessons.py. No room, network request or saved player required.
import "./style.css";
import "./modes.css";
import "./notebook.css";
import "./practice.css";
import positions from "./positions.json";
import { portrait } from "./cast";
import { bindNotes, notesPage } from "./lesson";
import { attemptText } from "./feedback";
import { morePractice } from "./related";
import { Question, board, perspective, prompt } from "./quiz";
import { Saved, forget, shelf } from "./shelf";
import { Lesson, index, name } from "./reading";

const questions = {
  score:  ["第三声", "火球术刚刚打中。你还要朝上家再念一遍吗？"],
  listen: ["最后两块", "对手念空火球术以后，你连中了幽灵和风雪。下一声，再下场雪还是点把火？"],
  chain:  ["起手", "手里五块，桌上有人五分。你想从哪一声开始？"],
  health: ["半瓶药", "还剩三滴血。该劈两边一下，还是先喝口药？"],
  echo:   ["再看一眼", "上家只剩一滴血。你要火球，还是猫头鹰？"],
  mirror: ["一口药", "下家已经拿走两块秘密石。你想喝一口药，还是叫醒黑暗幽灵？"],
  dream:  ["第一声", "人人都满血，场上已经看得见两块梦。你想先念什么？"],
  eighth: ["最后一分", "刚念中黑暗幽灵，上家只剩一滴血。现在追一发火球吗？"],
  gift:   ["朝哪边打", "上家剩一滴血，下家还有两滴。想把咒语送给谁？"],
  tie:    ["三位五分", "三个人都拿到了五分，上家还藏着两块秘密石。你想从哪一声起手？"],
  roll:   ["最后一滴", "你和对家都只剩一滴血，上家已经有七分。现在赌哪一声？"],
  survive: ["两条路", "对家两滴血，上下家各三滴。巨龙和幽灵，你更想用哪一招起手？"],
  extra: ["平分秋色", "三个人都还剩三滴血。先劈一道雷，还是让猫头鹰出去转一圈？"],
  again: ["第二发", "上家刚挨了你一记火球。手里还剩三块，你觉得能再来一发吗？"],
  fork: ["第三只？", "接连两只猫头鹰，带回了药水和闪电风暴。还想再叫一只吗？"],
  chorus: ["两发火球以后", "你还是满血，刚刚连中两发火球。再喊一声还是收手？"],
  frost: ["风雪往哪吹", "下家剩两滴血，上家还有六滴。再来一场雪还是换个方向打？"],
  even: ["五滴血", "大家都只掉了一滴血，只有对家拿到过秘密石。你想先念什么？"],
  near: ["下家四分", "第二轮。你有五滴血和一块秘密石。下家已有四分，轮到你了。"],
  far: ["下家五分", "也是第二轮，你还有五滴血和一块秘密石。这次下家有五分。你想怎么起手？"],
  sprint: ["两滴血", "上家连喝了两瓶药。你只剩两滴血，想好这回合怎么念了吗？"],
} as const;
type Page = Question & {id:keyof typeof questions};
const pages = positions as unknown as Page[];
const app=document.querySelector<HTMLElement>("#practice")!;
const past=new Set<string>();
// The URL keeps the challenge across reloads and navigation. Every
// choice comes straight from the board, including casts with no score.
const openMode=()=>location.hash.startsWith("#play/");
const link=(id:string)=>openMode()?"#play/"+id:"#"+id;

// The directory uses only titles and the same public, unanswered page
// list. Opening it does not load a solution or reset a live comparison.
const groups:[string,Page["id"][]][]=[
  ["怎么猜自己的牌",["listen","again","even"]],
  ["出手还是收手",["score","health","echo","frost"]],
  ["一口气念几声",["chain","sprint","extra","fork"]],
  ["谁先拿到八分",["mirror","eighth","gift","tie","roll","survive"]],
  ["换个座位想想",["dream","chorus","near","far"]],
];

function directory(i:number) {
  const topics=groups.map(([label,ids])=>{
    const links=ids.map(id=>{
      const j=pages.findIndex(p=>p.id===id);
      return `<a href="${link(id)}" ${j===i?'aria-current="page"':""}><b>${j+1}</b>${questions[id][0]}${past.has(id)?'<i aria-label="已答">✓</i>':""}</a>`;
    }).join("");
    return `<div><h3>${label}</h3><section>${links}</section></div>`;
  }).join("");
  const fresh=pages.some((p,j)=>j!==i && !past.has(p.id));
  return `<aside id="directory" class="p-index" aria-label="课间题目录" hidden>
    <header><span>这次答过 ${past.size} / ${pages.length} 题</span>
      <button type="button" data-draw-question>${fresh?"抽一道没做过的":"随机换一题"}　↗</button></header>
    ${topics}</aside>`;
}

function bindDirectory(i:number) {
  const button=app.querySelector<HTMLButtonElement>("[data-directory]")!;
  const panel=app.querySelector<HTMLElement>("#directory")!;
  const toggle=(show:boolean)=>{
    panel.hidden=!show;
    button.setAttribute("aria-expanded",String(show));
    if (!show) button.focus({preventScroll:true});
  };
  button.onclick=()=>toggle(panel.hidden);
  const current=panel.querySelector<HTMLAnchorElement>("[aria-current]");
  if (current) current.onclick=e=>{
    e.preventDefault();
    toggle(false);
    button.scrollIntoView({block:"nearest"});
  };
  panel.querySelector<HTMLButtonElement>("[data-draw-question]")!.onclick=()=>{
    const other=pages.filter((_,j)=>j!==i);
    const fresh=other.filter(p=>!past.has(p.id));
    const options=fresh.length ? fresh:other;
    location.hash=link(options[Math.floor(Math.random()*options.length)].id);
  };
  app.onkeydown=e=>{
    if (e.key==="Escape" && !panel.hidden) {
      toggle(false);
      button.scrollIntoView({block:"nearest"});
    }
  };
}

function nav(i:number) {
  return `<nav aria-label="选择题目"><a class="p-brand" href="./">←　回星塔</a>
    <button class="p-directory" type="button" data-directory aria-controls="directory" aria-expanded="false">弦钥的课间题 <small>目录</small></button><a href="#mine" class="my-cases" ${i<0?'aria-current="page"':""}>我的题</a>
    <div>${pages.map(({id},j)=>`<a href="${link(id)}" aria-label="第 ${j+1} 题" title="${openMode()?`第 ${j+1} 题`:questions[id][0]}" ${j===i?'aria-current="page"':""}
       class="${past.has(id)?"done":""}">${j+1}</a>`).join("")}</div></nav>`;
}

function layout(title:string,body:string,i:number,caption:string) {
  app.innerHTML=`${nav(i)}${directory(i)}<article tabindex="-1" class="modal notes-modal p-page">
    ${body}</article><div class="p-colophon">${caption}</div>`;
  bindDirectory(i);
  document.title=`${title} · 弦钥的课间题 · 出包魔法师`;
  app.querySelector<HTMLElement>("article")!.focus({preventScroll:true});
  window.scrollTo(0,0);
}

function row(page:Saved) {
  const g=page.game;
  const when=new Date(page.saved).toLocaleString("zh-CN",{month:"long",day:"numeric",hour:"2-digit",minute:"2-digit"});
  const me=g.players[g.turn];
  return `<li><a href="#mine/${page.id}"><strong>第 ${g.round} 轮　·　第 ${g.sequence+1} 手</strong>
    <span>${g.players.length} 人局　${me.hp} 血　${me.score} 分　手里 ${me.hand_count} 块</span>
    <small>${when} 留下</small></a><button data-ask-forget="${page.id}">移除</button></li>`;
}

function library(notFound=false) {
  const {pages,broken,unavailable}=shelf();
  const problem=unavailable?"这里没法访问浏览器存储。":notFound?"没找到这一题，可能已从本机移除了。":"";
  const intro=pages.length?"把当时的桌面摆回来。你先选，等会儿再翻我的笔记。":
    "在练习桌翻开推演笔记，或回看自己的一手，点「留下这一手」就能存到这里。";
  layout("我的题",`<div class="p-invitation">${portrait("guide","",false)}
      <div><h1>我的题</h1><p>${intro}</p></div></div>
    <p role="status" aria-live="polite" class="shelf-status">${problem}</p>
    <ul class="saved-questions">${pages.map(row).join("")}${broken.map(id=>`<li><span>有一题没能读出来</span>
       <button data-ask-forget="${id}">移除</button></li>`).join("")}</ul>
    <div class="p-actions"><small>只保存在这个浏览器、这个地址下。</small><a href="#score">回到课间题　→</a></div>`,
    -1,`我的练习　·　${pages.length} 题`);
  for (const btn of app.querySelectorAll<HTMLButtonElement>("[data-ask-forget]")) {
    btn.onclick=()=>{
      const ask=document.createElement("span");
      ask.className="remove-case";
      ask.innerHTML='<button data-remove>确认移除</button><button data-cancel>取消</button>';
      btn.replaceWith(ask);
      const cancel=ask.querySelector<HTMLButtonElement>("[data-cancel]")!;
      cancel.focus();
      cancel.onclick=()=>{ask.replaceWith(btn);btn.focus();};
      ask.querySelector<HTMLButtonElement>("[data-remove]")!.onclick=()=>{
        if (forget(btn.dataset.askForget!)) library();
        else app.querySelector<HTMLElement>(".shelf-status")!.textContent="没能移除，请确认浏览器允许保存。";
      };
    };
  }
}

function draw(answer?:{attempt:number; lesson:Lesson}) {
  const hash=location.hash.slice(1);
  if (hash==="mine") return library();
  const personal=hash.startsWith("mine/");
  const play=openMode();
  const slug=play?hash.slice(5):hash;
  const i=personal?-1:Math.max(0,pages.findIndex(p=>p.id===slug));
  const saved=personal?shelf().pages.find(p=>p.id===hash.slice(5)):undefined;
  const page=saved??pages[i];
  if (!page) return library(true);
  const {game:g}=page;
  const [title,question]=personal?[`再想想第 ${g.sequence+1} 手`, "桌面还是当时的样子。现在换你来，你会怎么选？"]:
    play?[`第 ${i+1} 题`,"我把提示收起来了。照实战来，你想怎么选？"]:questions[pages[i].id];
  const toggle=personal?"":`<a data-play-mode href="${play?"#":"#play/"}${page.id}">${play?"看题目提示":"按实战选招"}　⇄</a>`;
  const exercise=play?{...page,choices:g.legal_actions.filter(x=>x.type==="cast"||x.type==="stop").map(index)}:page;
  const r=perspective(g);
  if (answer && !personal) past.add(page.id);
  const next=pages[i+1];
  const forward=personal?'<a href="#mine">回到我的题　→</a>':
    next?`<a href="${link(next.id)}">下一题　→</a>`:'<a href="./">回星塔开一桌　→</a>';
  const footer=`<div class="p-actions"><button data-repeat>再试一次</button>${forward}</div>`;
  const body=answer?`<div class="p-answer">
    <div class="p-selected"><strong>你选了${name(answer.attempt)}</strong><span>${attemptText(r,g,answer.lesson,answer.attempt)}</span></div>
    <details class="p-record"><summary>再看一眼桌面</summary>${board(g,r)}</details>
    </div>${personal?morePractice:""}${notesPage(r,g,answer.lesson)}${footer}`:prompt(exercise,title,question,toggle,play);
  layout(title,body,i,personal?"我的练习　·　摘自练习桌":
    `${play?"实战选招　·　":""}${page.id==="dream" || page.id==="sprint"?"摘自练习桌":page.id==="near"||page.id==="far"?"情境练习":"摘自 AI 对局"}　·　${i+1} / ${pages.length}`);
  if (answer) {
    bindNotes(r,g,answer.lesson,answer.attempt);
    app.querySelector<HTMLButtonElement>("[data-repeat]")!.onclick=()=>draw();
  } else {
    const buttons=app.querySelectorAll<HTMLButtonElement>("[data-attempt]");
    buttons.forEach(btn=>{
      btn.onclick=async()=>{
        buttons.forEach(b=>b.disabled=true);
        btn.setAttribute("aria-busy","true");
        try {
          // A private question already has a local answer. Only built-in
          // IDs from the bundled catalog can select a static asset.
          const lesson:Lesson=saved?.lesson ?? (await import(`./answers/${pages[i].id}.json`)).default;
          if (!btn.isConnected || location.hash.slice(1)!==hash) return;
          if (lesson.sequence!==g.sequence || lesson.seat!==g.turn) throw new Error("Wrong position");
          draw({attempt:Number(btn.dataset.attempt),lesson});
        } catch {
          if (!btn.isConnected) return;
          buttons.forEach(b=>b.disabled=false);
          btn.removeAttribute("aria-busy");
          app.querySelector("[role=alert]")?.remove();
          btn.closest(".p-try")?.insertAdjacentHTML("beforeend",
            '<p role="alert">这页笔记没翻开。<button type="button" class="text-btn" data-reload>刷新再试</button></p>');
          app.querySelector<HTMLButtonElement>("[data-reload]")!.onclick=()=>location.reload();
        }
      };
    });
  }
}

window.addEventListener("storage",e=>{
  if (location.hash==="#mine" && (!e.key || e.key.startsWith("magician:shelf:"))) library();
});
window.addEventListener("hashchange",()=>draw());
draw();
