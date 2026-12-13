import { invoke } from "@tauri-apps/api/core";
import { initTheme } from "./theme";

interface Hit {
  name: string;
  path: string;
  pinned: boolean;
}
interface QueryResult {
  calc: string | null;
  hits: Hit[];
}
type Item =
  | { kind: "calc"; expr: string; value: string }
  | { kind: "app"; name: string; path: string; pinned: boolean };

const input = document.getElementById("q") as HTMLInputElement;
const list = document.getElementById("results") as HTMLUListElement;
const empty = document.getElementById("empty") as HTMLElement;
const panel = document.getElementById("panel") as HTMLElement;

let items: Item[] = [];
let selected = 0;
let seq = 0; // отбрасываем устаревшие ответы при быстром вводе

// ---------- иконки приложений (лениво, по мере появления в списке) ----------
const iconCache = new Map<string, string | null>();
const iconWaiters = new Map<string, Array<(png: string | null) => void>>();
let active = 0;
const queue: string[] = [];
const MAX_PARALLEL = 4;

function pump() {
  while (active < MAX_PARALLEL && queue.length) {
    const path = queue.shift()!;
    active++;
    invoke<string | null>("dock_icon", { path })
      .catch(() => null)
      .then((png) => {
        iconCache.set(path, png);
        for (const cb of iconWaiters.get(path) ?? []) cb(png);
        iconWaiters.delete(path);
      })
      .finally(() => {
        active--;
        pump();
      });
  }
}

function withIcon(path: string, cb: (png: string | null) => void) {
  if (iconCache.has(path)) return cb(iconCache.get(path)!);
  const w = iconWaiters.get(path);
  if (w) return void w.push(cb);
  iconWaiters.set(path, [cb]);
  queue.push(path);
  pump();
}

// Иконку запрашиваем, только когда строка попала в видимую область списка.
const seen = new IntersectionObserver(
  (entries) => {
    for (const en of entries) {
      if (!en.isIntersecting) continue;
      const el = en.target as HTMLElement;
      seen.unobserve(el);
      const path = el.dataset.iconPath;
      if (!path) continue;
      withIcon(path, (png) => {
        if (!png || !el.isConnected) return;
        const img = document.createElement("img");
        img.src = `data:image/png;base64,${png}`;
        img.alt = "";
        el.replaceChildren(img);
        el.style.background = "transparent";
      });
    }
  },
  { root: list, rootMargin: "120px" },
);

// ---------- бейджи-запасной вариант ----------
const BADGES = [
  ["--md-sys-color-primary-container", "--md-sys-color-on-primary-container"],
  ["--md-sys-color-secondary-container", "--md-sys-color-on-secondary-container"],
  ["--md-sys-color-tertiary-container", "--md-sys-color-on-tertiary-container"],
];

function initials(name: string): string {
  const words = name.split(/[\s\-_.()]+/).filter(Boolean);
  const letters = words.length > 1 ? words[0][0] + words[1][0] : (words[0] ?? "?")[0];
  return letters.toUpperCase();
}

function badgeFor(name: string): [string, string] {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  const [bg, fg] = BADGES[h % BADGES.length];
  return [`var(${bg})`, `var(${fg})`];
}

// ---------- отрисовка ----------
function render() {
  seen.disconnect();
  list.replaceChildren(
    ...items.map((item, i) => {
      const li = document.createElement("li");
      li.className = "item" + (i === selected ? " selected" : "");
      li.setAttribute("role", "option");

      const badge = document.createElement("span");
      badge.className = "badge";
      const title = document.createElement("span");
      title.className = "title";
      const sub = document.createElement("span");
      sub.className = "sub";

      if (item.kind === "calc") {
        badge.textContent = "=";
        badge.style.background = "var(--md-sys-color-primary)";
        badge.style.color = "var(--md-sys-color-on-primary)";
        title.textContent = item.value;
        title.classList.add("mono", "calc-value");
        sub.textContent = `${item.expr} · Enter — скопировать результат`;
      } else {
        const [bg, fg] = badgeFor(item.name);
        badge.textContent = initials(item.name);
        badge.style.background = bg;
        badge.style.color = fg;
        badge.dataset.iconPath = item.path;
        seen.observe(badge);
        title.textContent = item.name;
        sub.textContent = "Приложение";
      }

      const text = document.createElement("span");
      text.className = "text";
      text.append(title, sub);

      const hint = document.createElement("kbd");
      hint.className = "enter";
      hint.textContent = "↵";

      li.append(badge, text);
      if (item.kind === "app") {
        const pin = document.createElement("button");
        pin.className = "pin" + (item.pinned ? " on" : "");
        pin.title = item.pinned ? "Открепить от панели (Ctrl+P)" : "Закрепить на панели (Ctrl+P)";
        pin.textContent = "📌";
        pin.addEventListener("click", (e) => {
          e.stopPropagation();
          void togglePin(item);
        });
        li.append(pin);
        sub.textContent = item.pinned ? "Приложение · закреплено" : "Приложение";
        li.addEventListener("contextmenu", (e) => {
          e.preventDefault();
          void togglePin(item);
        });
      }
      li.append(hint);
      li.addEventListener("mousemove", () => select(i, false));
      li.addEventListener("click", () => void activate(item));
      return li;
    }),
  );
  empty.hidden = items.length > 0 || input.value.trim() === "";
}

function select(i: number, scroll = true) {
  if (items.length === 0) return;
  selected = (i + items.length) % items.length;
  list.querySelectorAll("li").forEach((li, idx) => li.classList.toggle("selected", idx === selected));
  if (scroll) list.children[selected]?.scrollIntoView({ block: "nearest" });
}

// ---------- запрос ----------
async function run(query: string) {
  const mine = ++seq;
  try {
    const r = await invoke<QueryResult>("launcher_query", { query });
    if (mine !== seq) return;
    items = [];
    if (r.calc !== null) items.push({ kind: "calc", expr: query.trim(), value: r.calc });
    for (const h of r.hits) items.push({ kind: "app", ...h });
    selected = 0;
    render();
  } catch (e) {
    console.error("launcher_query:", e);
  }
}

// ---------- действия ----------
async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    // запасной путь, если Clipboard API недоступен
    const ta = document.createElement("textarea");
    ta.value = text;
    document.body.append(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
  }
}

async function togglePin(item: Item | undefined) {
  if (!item || item.kind !== "app") return;
  try {
    item.pinned = await invoke<boolean>("dock_toggle_pin", { name: item.name, path: item.path });
    const keep = selected;
    render();
    select(keep, false);
  } catch (e) {
    console.error("pin:", e);
  }
}

async function hide() {
  await invoke("hide_launcher").catch(() => {});
}

async function activate(item: Item | undefined) {
  if (!item) return;
  if (item.kind === "calc") {
    await copyText(item.value);
    await hide();
  } else {
    await invoke("launcher_launch", { path: item.path }).catch((e) => console.error("launch:", e));
  }
}

// ---------- клавиатура ----------
window.addEventListener("keydown", (e) => {
  if (e.ctrlKey && e.code === "KeyP") {
    e.preventDefault();
    void togglePin(items[selected]);
    return;
  }
  switch (e.key) {
    case "ArrowDown":
      e.preventDefault();
      select(selected + 1);
      break;
    case "ArrowUp":
      e.preventDefault();
      select(selected - 1);
      break;
    case "Tab":
      e.preventDefault();
      select(selected + (e.shiftKey ? -1 : 1));
      break;
    case "Enter":
      e.preventDefault();
      void activate(items[selected]);
      break;
    case "Escape":
      e.preventDefault();
      void hide();
      break;
  }
});

input.addEventListener("input", () => void run(input.value));

// Клик по прозрачной части окна — закрыть.
document.addEventListener("mousedown", (e) => {
  if (!panel.contains(e.target as Node)) void hide();
});

// Окно показано и получило фокус: чистый поиск + анимация появления.
window.addEventListener("focus", () => {
  input.value = "";
  void run("");
  input.focus();
  panel.classList.remove("pop");
  void panel.offsetWidth; // перезапуск анимации
  panel.classList.add("pop");
});

window.addEventListener("DOMContentLoaded", async () => {
  input.focus();
  await initTheme();
  void run("");
});
