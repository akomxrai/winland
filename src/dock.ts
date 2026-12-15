import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initTheme } from "./theme";

interface DockItem {
  id: string;
  name: string;
  path: string;
  icon_path: string;
  pinned: boolean;
  running: boolean;
  active: boolean;
  windows: number;
  title: string;
}

const $ = (id: string) => document.getElementById(id) as HTMLElement;

// ---------- док задач ----------
const iconCache = new Map<string, string | null>(); // путь -> data-URL (null: иконки нет)
const iconPending = new Set<string>();
const iconRetryAt = new Map<string, number>(); // не нашли иконку — повторим позже (окно могло ещё не появиться)
const dockEl = () => $("dock");
let dockItems: DockItem[] = [];

function initialsOf(name: string): string {
  const w = name.split(/[\s\-_.()]+/).filter(Boolean);
  return (w.length > 1 ? w[0][0] + w[1][0] : (w[0] ?? "?")[0]).toUpperCase();
}

function paintIcon(btn: HTMLElement, item: DockItem) {
  const png = iconCache.get(item.icon_path);
  btn.querySelector("img, .ini")?.remove();
  let el: HTMLElement;
  if (png) {
    const img = document.createElement("img");
    img.src = `data:image/png;base64,${png}`;
    img.alt = "";
    el = img;
  } else {
    el = document.createElement("span");
    el.className = "ini";
    el.textContent = initialsOf(item.name);
  }
  btn.prepend(el);
}

function ensureIcon(item: DockItem) {
  const key = item.icon_path;
  if (iconCache.has(key) || iconPending.has(key) || (iconRetryAt.get(key) ?? 0) > Date.now()) return;
  iconPending.add(key);
  invoke<string | null>("dock_icon", { path: key })
    .then((png) => {
      if (png) iconCache.set(key, png);
      else iconRetryAt.set(key, Date.now() + 20_000);
    })
    .catch(() => iconRetryAt.set(key, Date.now() + 20_000))
    .finally(() => {
      iconPending.delete(key);
      dockEl()
        .querySelectorAll<HTMLElement>(".dock-item")
        .forEach((b) => {
          const it = dockItems.find((x) => x.id === b.dataset.id);
          if (it && it.icon_path === key) paintIcon(b, it);
        });
    });
}

function renderDock(items: DockItem[]) {
  dockItems = items;
  const root = dockEl();
  const existing = new Map<string, HTMLElement>();
  root.querySelectorAll<HTMLElement>(".dock-item").forEach((b) => existing.set(b.dataset.id!, b));

  const nodes = items.map((item) => {
    let btn = existing.get(item.id);
    if (!btn) {
      btn = document.createElement("button");
      btn.className = "dock-item";
      btn.dataset.id = item.id;
      const dot = document.createElement("i");
      dot.className = "dot";
      btn.append(dot);
      // предпросмотр окон при наведении
      let hoverTimer: number | undefined;
      btn.addEventListener("mouseenter", () => {
        window.clearTimeout(hoverTimer);
        const it = dockItems.find((x) => x.id === btn!.dataset.id);
        if (!it?.running) return;
        hoverTimer = window.setTimeout(() => {
          const r = btn!.getBoundingClientRect();
          invoke("preview_show", { id: it.id, cx: r.left + r.width / 2 }).catch(() => {});
        }, 120);
      });
      btn.addEventListener("mouseleave", () => {
        window.clearTimeout(hoverTimer);
        invoke("preview_hide_soon").catch(() => {});
      });
      btn.addEventListener("click", () => {
        window.clearTimeout(hoverTimer);
        invoke("preview_hide").catch(() => {});
        invoke("dock_activate", { id: btn!.dataset.id }).catch((e) => console.error("dock:", e));
      });
      // правый клик: закрепить / открепить
      btn.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        const it = dockItems.find((x) => x.id === btn!.dataset.id);
        if (it) invoke("dock_toggle_pin", { name: it.name, path: it.path }).catch((err) => console.error("pin:", err));
      });
    }
    const prevIcon = btn.dataset.icon;
    btn.classList.toggle("running", item.running);
    btn.classList.toggle("active", item.active);
    // у запущенных приложений вместо подсказки — предпросмотр окон
    btn.title = item.running ? "" : `${item.name}\nПКМ — открепить`;
    if (prevIcon !== item.icon_path || !btn.querySelector("img, .ini")) {
      btn.dataset.icon = item.icon_path;
      paintIcon(btn, item);
    }
    ensureIcon(item);
    return btn;
  });
  root.replaceChildren(...nodes);
  requestAnimationFrame(() => requestAnimationFrame(reportBounds)); // после раскладки новой ширины
}

/** Сообщаем Rust, где лежит пилюля: от этого зависит зона, в которой док не сворачивается. */
function reportBounds() {
  // Свёрнутое окно узкое и «обрезает» пилюлю — ширину снимаем только у раскрытого дока.
  if (!document.body.classList.contains("expanded")) return;
  const pill = document.querySelector<HTMLElement>(".pill");
  if (!pill) return;
  const w = pill.getBoundingClientRect().width;
  if (w > 0) invoke("dock_report_bounds", { width: w }).catch(() => {});
}

window.addEventListener("DOMContentLoaded", async () => {
  // Раскладной док: по умолчанию свёрнут в линию, Rust сообщает о раскрытии.
  await listen<boolean>("dock-state", (e) => {
    document.body.classList.toggle("expanded", e.payload);
    // Окно только что стало широким — ждём раскладку.
    requestAnimationFrame(() => requestAnimationFrame(reportBounds));
  });
  const pill = document.querySelector<HTMLElement>(".pill");
  if (pill) new ResizeObserver(reportBounds).observe(pill);
  window.addEventListener("resize", reportBounds);
  await listen<DockItem[]>("dock", (e) => renderDock(e.payload));
  invoke<DockItem[]>("dock_items").then(renderDock).catch((e) => console.error("dock_items:", e));
  await initTheme();
});
