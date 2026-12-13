import { invoke } from "@tauri-apps/api/core";
import { initTheme } from "./theme";

interface TrayIcon {
  id: string;
  title: string;
  icon: string | null;
}
interface TrayScan {
  icons: TrayIcon[];
  toolbars: number;
  buttons: number;
}

const $ = (id: string) => document.getElementById(id) as HTMLElement;
let lastKey = "";

function render(scan: TrayScan) {
  // Перерисовываем только при изменении набора иконок, чтобы не мигало.
  const key = scan.icons.map((i) => `${i.id}|${i.title}|${i.icon?.length ?? 0}`).join(";") + `#${scan.toolbars}/${scan.buttons}`;
  if (key === lastKey) return;
  lastKey = key;

  const grid = $("grid");
  grid.replaceChildren();
  for (const ic of scan.icons) {
    const b = document.createElement("button");
    b.className = "ti";
    b.title = ic.title;
    if (ic.icon) {
      const img = document.createElement("img");
      img.src = `data:image/png;base64,${ic.icon}`;
      img.alt = "";
      b.append(img);
    } else {
      b.textContent = (ic.title.trim()[0] ?? "?").toUpperCase();
    }
    b.addEventListener("click", () => void click(ic.id, "left"));
    b.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      void click(ic.id, "right");
    });
    grid.append(b);
  }

  const empty = $("empty");
  if (scan.icons.length === 0) {
    empty.hidden = false;
    empty.textContent =
      scan.toolbars === 0
        ? "Панель трея Explorer не найдена (в этой сборке Windows 11 она может быть недоступна)."
        : `Иконок нет (панелей: ${scan.toolbars}, кнопок: ${scan.buttons}).`;
  } else {
    empty.hidden = true;
  }
  fit();
}

function fit() {
  const r = $("panel").getBoundingClientRect();
  void invoke("tray_popup_resize", { width: Math.ceil(r.width) + 16, height: Math.ceil(r.height) + 16 }).catch(() => {});
}

async function click(id: string, button: "left" | "right") {
  try {
    await invoke("tray_icon_click", { id, button });
  } catch (e) {
    console.error("tray_icon_click:", e);
    void invoke("log_js", { source: "tray", message: `click ${id}: ${String(e)}` }).catch(() => {});
  }
}

async function refresh() {
  if (document.hidden || !document.hasFocus()) return;
  try {
    render(await invoke<TrayScan>("tray_icons"));
  } catch (e) {
    console.error("tray_icons:", e);
  }
}

window.addEventListener("DOMContentLoaded", async () => {
  await initTheme();
  void refresh();
  setInterval(refresh, 2000);
  window.addEventListener("focus", () => void refresh());
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") void invoke("hide_tray_popup");
  });
});
