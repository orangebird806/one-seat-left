import type { Room } from "./table";

type Portrait = {
  name: string;
  role: string;
  art: string;
  accent: string;
  quote: string;
  description: string;
};

export const cast: Record<string, Portrait> = {
  easy: {
    name: "露米",
    role: "墨结学徒",
    art: new URL("./art/apprentice.webp", import.meta.url).href,
    accent: "#f2b05e",
    quote: "先找最可能有的那一块。哎，我的墨水呢？",
    description: "18 岁的魔法学徒，把第一只墨水杯别进了辫子。昨天头一回念出了火球术，今天就敢来星塔找人比试。你看，她的袖口还焦着呢。",
  },
  normal: {
    name: "罗岑",
    role: "学院绘图师",
    art: new URL("./art/scholar.webp", import.meta.url).href,
    accent: "#76ccdb",
    quote: "风往哪里吹，纸燕会替我画出来。",
    description: "35 岁的魔法学院讲师。用三角测绘镜标出云层的边界，再把地图折成衣领上的纸燕。他会记住施法的线索，也开始权衡命中机会和法术效果。",
  },
  hard: {
    name: "伊翁",
    role: "算星贤者",
    art: new URL("./art/elder.webp", import.meta.url).href,
    accent: "#cca6ec",
    quote: "不妨再想想，老夫为什么偏偏留了这一手？",
    description: "这位人类老法师爱在衣领上绣棋谱，胸前的金塔是他最得意的一枚棋子。他会盘算后面的连唱，必要时也舍得放弃眼前的便宜。",
  },
  expert: {
    name: "弦钥",
    role: "月蚀守望者",
    art: new URL("./art/blood.webp", import.meta.url).href,
    accent: "#ff7b7d",
    quote: "嘘。你还没念咒呢，心跳怎么就快了？",
    description: "住在星塔顶层的银发吸血鬼。她朝你笑时，你才发现月亮发夹上的两处缺口，恰好与她的尖牙吻合。你还没开口，她已经把椅子往你身边挪了一点。",
  },
  guide: {
    name: "弦钥",
    role: "白昼导师",
    art: new URL("./art/guide.webp", import.meta.url).href,
    accent: "#70c4ae",
    quote: "往这边坐坐。替我挡一小块阳光，我就借你看一眼笔记。",
    description: "清晨，弦钥把翅膀收进银发，编了一绺细辫。她用那枚带着牙印的月亮发夹别住书页，悄悄把整本笔记推到你面前。昨晚被她赢走的那支笔也夹在里面。",
  },
};

export const character = (key: string | null) => cast[key || "normal"] || cast.normal;

export function portrait(key: string | null, cls = "", interactive = true) {
  const who = character(key);
  const tag = interactive ? "button" : "span";
  const attrs = interactive ? `type="button" data-profile="${key}" aria-label="认识${who.name} · ${who.role}"` : "";
  return `<${tag} ${attrs} class="portrait ${cls}" style="--tint:${who.accent}"><img src="${who.art}" alt="${who.name} · ${who.role}" draggable="false"></${tag}>`;
}

export function characterPage(key: string) {
  const who = character(key);
  return `<article class="character-page" style="--tint:${who.accent}">
    <div class="portrait-stage">${portrait(key, "", false)}</div>
    <div class="profile-copy"><div class="eyebrow">星塔来客　✧　${who.role}</div>
    <h2>${who.name}</h2><blockquote>「${who.quote}」</blockquote><p>${who.description}</p>
    ${["guide","expert"].includes(key) ? `<button class="text-btn" data-profile="${key === "guide" ? "expert" : "guide"}">看她的另一面　⇄</button>` : ""}
    </div></article>`;
}

export function setNames(room: Room) {
  for (const seat of room.seats) {
    if (seat.kind !== "ai" || seat.driver !== "builtin" || !/^星塔魔法师 \d+$/.test(seat.name)) continue;
    const same = room.seats.filter(s => s.kind === "ai" && s.driver === "builtin" && s.difficulty === seat.difficulty);
    const suffix = same.length > 1 ? " · " + ["Ⅰ", "Ⅱ", "Ⅲ", "Ⅳ", "Ⅴ"][same.indexOf(seat)] : "";
    seat.name = character(seat.difficulty).name + suffix;
  }
}

export function mode(room: Room | null) {
  if (room?.learning) return "day";
  const bots = room?.seats.filter(s => s.kind === "ai") ?? [];
  return bots.length && bots.every(s => s.difficulty === "expert") ? "blood" : "stars";
}

export function setScene(room: Room | null) {
  const scene = mode(room);
  if (document.documentElement.dataset.scene === scene) return;
  document.documentElement.dataset.scene = scene;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content",
    { day: "#fff5d9", blood: "#20090e", stars: "#10142a" }[scene]);
  document.title = "出包魔法师 · " + { day: "白昼练习桌", blood: "血月之夜", stars: "星塔之夜" }[scene];
  document.querySelectorAll(".cast-feedback,.moon-fx").forEach(el => el.remove());
}

export function modeCards() {
  return `<div class="mode-cards">
    <button class="mode-card practice" data-quick="day">${portrait("guide", "", false)}
      <span><strong>学习模式</strong><small>跟着导师，练习读牌</small></span><i>↗</i></button>
    <button class="mode-card challenge" data-quick="blood">${portrait("expert", "", false)}
      <span><strong>血月挑战</strong><small>独自迎战三位血月</small></span><i>↗</i></button>
    </div>`;
}

// Ephemeral ink and claw marks are visual feedback only, never blockers.
export function moonEffect(room: Room, changes: number[], success: boolean) {
  if (mode(room) !== "blood" || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  document.querySelector(".moon-fx")?.remove();
  const fx = document.createElement("div");
  fx.className = "moon-fx" + (!success || changes.some(n => n < 0) ? " wound" : "");
  fx.setAttribute("aria-hidden", "true");
  fx.innerHTML = `<span class="moon-vein"></span>` + Array.from({length: 14}, (_, i) =>
    `<i style="--arc:${i * 137.5}deg;--flight:${34 + (i * 47) % 95}px;--delay:${i * 13}ms"></i>`).join("");
  document.body.append(fx);
  window.setTimeout(() => fx.remove(), 1450);
}
