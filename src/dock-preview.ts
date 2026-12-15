// Страница окна предпросмотра: подписи и кнопки, а сами миниатюры рисует DWM (см. dockpreview.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initTheme } from "./theme";

interface Item { hwnd: number; title: string }

const row = document.getElementById("row") as HTMLElement;

function render(items: Item[]) {
  row.replaceChildren(
    ...items.map((it) => {
      const card = document.createElement("div");
      card.className = "card";
      const head = document.createElement("div");
      head.className = "head";
      const title = document.createElement("span");
      title.className = "title";
      title.textContent = it.title;
      const x = document.createElement("button");
      x.className = "x";
      x.textContent = "✕";
      x.title = "Закрыть окно";
      x.addEventListener("click", (e) => {
        e.stopPropagation();
        void invoke("preview_close_window", { hwnd: it.hwnd });
      });
      head.append(title, x);
      const thumb = document.createElement("div");
      thumb.className = "thumb";
      thumb.dataset.hwnd = String(it.hwnd);
      card.append(head, thumb);
      card.addEventListener("click", () => void invoke("preview_activate", { hwnd: it.hwnd }));
      return card;
    }),
  );
  // после раскладки сообщаем Rust, куда класть миниатюры
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      const rects = Array.from(row.querySelectorAll<HTMLElement>(".thumb")).map((el) => {
        const r = el.getBoundingClientRect();
        return { hwnd: Number(el.dataset.hwnd), x: r.left, y: r.top, w: r.width, h: r.height };
      });
      invoke("preview_layout", { rects }).catch((e) => console.warn("preview_layout", e));
    }),
  );
}

document.documentElement.addEventListener("mouseenter", () => void invoke("preview_keep"));
document.documentElement.addEventListener("mouseleave", () => void invoke("preview_hide_soon"));

window.addEventListener("DOMContentLoaded", async () => {
  await listen<Item[]>("dock-preview", (ev) => render(ev.payload));
  invoke<Item[]>("preview_items").then(render).catch(() => {});
  await initTheme();
});
