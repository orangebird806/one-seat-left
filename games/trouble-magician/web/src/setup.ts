import { portrait } from "./cast";

export function bindSetup(options: (value: string) => string) {
  const fields = document.querySelector<HTMLElement>("#ai-fields");
  if (!fields) return;
  const players = document.querySelector<HTMLSelectElement>("#players")!;
  const ai = document.querySelector<HTMLSelectElement>("#ai-count")!;
  const participating = document.querySelector<HTMLInputElement>("#participate")!;
  const learning = document.querySelector<HTMLInputElement>("#learning")!;
  const name = document.querySelector<HTMLInputElement>('#create-form input[name="name"]')!;
  const source = document.querySelector<HTMLSelectElement>('#create-form select[name="ai_driver"]')!;
  const defaultNames = [name.value, "弦钥的练习桌", "血月之夜"];
  const caption = document.querySelector<HTMLElement>("#ai-caption")!;
  const allBlood = document.querySelector<HTMLButtonElement>("#all-blood")!;
  const hint = document.querySelector<HTMLElement>("#mode-hint")!;
  const read = () => Array.from(fields.querySelectorAll("select"), e => e.value);
  const updateHint = () => {
    const chosen = read();
    const blood = chosen.length && chosen.every(v => v === "expert");
    if (defaultNames.includes(name.value)) name.value = defaultNames[learning.checked ? 1 : blood ? 2 : 0];
    caption.hidden = !chosen.length;
    allBlood.disabled = !!blood;
    hint.textContent = learning.checked ?
      (Number(players.value) === Number(ai.value) ?
        (source.value === "builtin" ? "全 AI 练习桌跟随行动席位，从暂停开始，可单步看演示。" : "导师跟随行动席位，外部 AI 由已连接的客户端控制。") :
        participating.checked ? "导师与你看到的牌相同。可以收起提示，先独立判断。" :
        "留出一席给朋友，导师只会向这名参赛者展示提示。") +
        (blood ? " 学习模式优先，桌面仍是白昼。" : "") :
      blood ? "血月之夜 · 所有 AI 都是血月，开局将使用红黑牌桌。" :
      "每位 AI 可选不同难度。取消参战、填满 AI 席位即可旁观。";
  };
  const aiFields = (blood = false) => {
    const old = read();
    fields.innerHTML = Array.from({ length: Number(ai.value) }, (_, i) => {
      const key = blood ? "expert" : old[i] || "normal";
      return `<label class="select-rival">${portrait(key,"",false)}<span>AI ${i + 1} 难度
        <select name="ai_difficulty_${i}">${options(key)}</select></span></label>`;
    }).join("");
    updateHint();
  };
  const adjust = () => {
    const max = Number(players.value) - (participating.checked ? 1 : 0);
    const min = learning.checked ? Number(players.value)-1 : 0;
    const selected = learning.checked ? max : Math.min(Number(ai.value),max);
    ai.innerHTML = Array.from({length: max - min + 1}, (_,i) =>
      `<option ${i+min === selected ? "selected" : ""}>${i+min}</option>`).join("");
    aiFields();
  };
  source.onchange = updateHint;
  players.onchange = adjust;
  participating.onchange = adjust;
  learning.onchange = adjust;
  ai.onchange = () => aiFields();
  allBlood.onclick = () => aiFields(true);
  fields.addEventListener("change", e => {
    const select = e.target as HTMLSelectElement;
    select.closest("label")!.querySelector(".portrait")!.outerHTML = portrait(select.value,"",false);
    updateHint();
  });
  adjust();
}
