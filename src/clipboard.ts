import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initTheme } from "./theme";

interface Item {
  id: number;
  kind: "text" | "files" | "image";
  text: string | null;
  thumb: string | null;
  width: number;
  height: number;
  time: number;
  pinned: boolean;
}
interface View {
  items: Item[];
  paused: boolean;
}

const $ = (id: string) => document.getElementById(id) as HTMLElement;
const panel = $("panel");
const list = $("list");
const empty = $("empty");
const foot = $("foot");
const search = $("q") as HTMLInputElement;
const pauseBtn = $("pause");

let items: Item[] = [];
let paused = false;
let tab: "all" | "text" | "image" = "all";

const PIN_SVG =
  '<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor" aria-hidden="true"><path d="M16 3v2l-1 1v5l3 3v2h-5v5l-1 1-1-1v-5H6v-2l3-3V6L8 5V3z"/></svg>';
const DEL_SVG =
  '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg>';

function ago(ms: number): string {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 10) return "только что";
  if (s < 60) return `${s} с назад`;
  const m = Math.round(s / 60);
  if (m < 60) return `${m} мин назад`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} ч назад`;
  return `${Math.round(h / 24)} д назад`;
}

function visible(): Item[] {
  const q = search.value.trim().toLowerCase();
  return items.filter((it) => {
    if (tab === "text" && it.kind === "image") return false;
    if (tab === "image" && it.kind !== "image") return false;
    if (q && !(it.text ?? "").toLowerCase().includes(q)) return false;
    return true;
  });
}

function render() {
  panel.classList.toggle("paused", paused);
  pauseBtn.setAttribute("aria-pressed", String(paused));
  pauseBtn.title = paused ? "Продолжить запись" : "Приостановить запись";
  foot.textContent = paused ? "Запись приостановлена" : "Клик по записи — скопировать, затем Ctrl+V";

  const shown = visible();
  list.replaceChildren(...shown.map(card));
  empty.hidden = shown.length > 0;
  if (!shown.length) {
    empty.textContent = items.length
      ? "Ничего не найдено"
      : "Здесь появится всё, что вы копируете,\nа также скриншоты (PrtScn, Win+Shift+S)";
    empty.style.whiteSpace = "pre-line";
  }
}

function card(it: Item): HTMLElement {
  const el = document.createElement("div");
  el.className = `item ${it.kind}${it.pinned ? " pinned" : ""}`;
  el.tabIndex = 0;

  if (it.kind === "image" && it.thumb) {
    const img = document.createElement("img");
    img.src = it.thumb;
    img.alt = "Скриншот";
    img.draggable = false;
    el.append(img);
  } else {
    const body = document.createElement("div");
    body.className = "body";
    body.textContent = (it.text ?? "").slice(0, 400);
    el.append(body);
  }

  const meta = document.createElement("div");
  meta.className = "meta";
  const kind = it.kind === "image" ? `${it.width}×${it.height}` : it.kind === "files" ? "Файлы" : `${(it.text ?? "").length} симв.`;
  meta.innerHTML = `<span class="mono"></span><span class="sp"></span><span></span>`;
  (meta.children[0] as HTMLElement).textContent = kind;
  (meta.children[2] as HTMLElement).textContent = ago(it.time);
  el.append(meta);

  const actions = document.createElement("div");
  actions.className = "actions";
  const pin = document.createElement("button");
  pin.className = it.pinned ? "on" : "";
  pin.title = it.pinned ? "Открепить" : "Закрепить";
  pin.innerHTML = PIN_SVG;
  pin.addEventListener("click", (e) => {
    e.stopPropagation();
    void act("clipboard_pin", it.id);
  });
  const del = document.createElement("button");
  del.className = "del";
  del.title = "Удалить";
  del.innerHTML = DEL_SVG;
  del.addEventListener("click", (e) => {
    e.stopPropagation();
    void act("clipboard_delete", it.id);
  });
  actions.append(pin, del);
  el.append(actions);

  const copy = async () => {
    el.classList.add("flash");
    try {
      await invoke("clipboard_copy", { id: it.id }); // скопирует и закроет окно
    } catch (e) {
      el.classList.remove("flash");
      foot.textContent = `Ошибка: ${String(e)}`;
    }
  };
  el.addEventListener("click", copy);
  el.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void copy();
  });
  return el;
}

async function act(cmd: string, id?: number) {
  try {
    apply(await invoke<View>(cmd, id === undefined ? {} : { id }));
  } catch (e) {
    foot.textContent = `Ошибка: ${String(e)}`;
  }
}

function apply(v: View) {
  items = v.items;
  paused = v.paused;
  render();
}

async function reload() {
  try {
    apply(await invoke<View>("clipboard_list"));
  } catch (e) {
    foot.textContent = `Ошибка: ${String(e)}`;
  }
}

function hide() {
  void invoke("hide_clipboard").catch(() => {});
}

for (const b of Array.from(document.querySelectorAll<HTMLButtonElement>("#tabs button"))) {
  b.addEventListener("click", () => {
    tab = b.dataset.tab as typeof tab;
    for (const o of Array.from(document.querySelectorAll("#tabs button"))) o.classList.toggle("on", o === b);
    render();
  });
}
search.addEventListener("input", render);
$("clear").addEventListener("click", () => void act("clipboard_clear"));
pauseBtn.addEventListener("click", async () => {
  try {
    apply(await invoke<View>("clipboard_set_paused", { paused: !paused }));
  } catch (e) {
    foot.textContent = `Ошибка: ${String(e)}`;
  }
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    hide();
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    const cards = Array.from(list.querySelectorAll<HTMLElement>(".item"));
    if (!cards.length) return;
    e.preventDefault();
    const cur = cards.indexOf(document.activeElement as HTMLElement);
    const next = e.key === "ArrowDown" ? Math.min(cards.length - 1, cur + 1) : cur <= 0 ? -1 : cur - 1;
    if (next < 0) search.focus();
    else cards[next].focus();
  }
});

// Клик по прозрачной части окна — закрыть.
document.addEventListener("mousedown", (e) => {
  if (!panel.contains(e.target as Node)) hide();
});

// При каждом показе — свежий список, пустой поиск и анимация появления.
window.addEventListener("focus", () => {
  search.value = "";
  void reload();
  search.focus();
  panel.classList.remove("pop");
  void panel.offsetWidth;
  panel.classList.add("pop");
});

window.addEventListener("DOMContentLoaded", async () => {
  await initTheme();
  await listen("clipboard-changed", () => void reload());
  await reload();
  search.focus();
  setInterval(() => items.length && render(), 30_000); // обновляем подписи «N мин назад»
});
