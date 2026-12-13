import { invoke } from "@tauri-apps/api/core";
import { initTheme } from "./theme";

const $ = (id: string) => document.getElementById(id) as HTMLElement;

const WEEKDAYS = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
const monthFmt = new Intl.DateTimeFormat("ru-RU", { month: "long" });
const todayFmt = new Intl.DateTimeFormat("ru-RU", { weekday: "long", day: "numeric", month: "long" });

/** Первый день показываемого месяца. */
let view = firstOfMonth(new Date());

function firstOfMonth(d: Date): Date {
  return new Date(d.getFullYear(), d.getMonth(), 1);
}

function sameDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

function capitalize(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

function render() {
  const now = new Date();
  $("title").textContent = `${capitalize(monthFmt.format(view))} ${view.getFullYear()}`;
  $("today-label").textContent = capitalize(todayFmt.format(now));

  // Неделя начинается с понедельника; всегда 6 строк, чтобы высота окна не прыгала.
  const offset = (view.getDay() + 6) % 7;
  const start = new Date(view.getFullYear(), view.getMonth(), 1 - offset);

  const cells: HTMLElement[] = [];
  for (let i = 0; i < 42; i++) {
    const d = new Date(start.getFullYear(), start.getMonth(), start.getDate() + i);
    const cell = document.createElement("span");
    cell.className = "day mono";
    cell.textContent = String(d.getDate());
    if (d.getMonth() !== view.getMonth()) cell.classList.add("other");
    if (d.getDay() === 0 || d.getDay() === 6) cell.classList.add("weekend");
    if (sameDay(d, now)) cell.classList.add("today");
    cells.push(cell);
  }
  $("days").replaceChildren(...cells);
}

function shift(months: number) {
  view = new Date(view.getFullYear(), view.getMonth() + months, 1);
  render();
}

function goToday() {
  view = firstOfMonth(new Date());
  render();
}

function hide() {
  void invoke("hide_calendar").catch(() => {});
}

window.addEventListener("keydown", (e) => {
  switch (e.key) {
    case "Escape":
      e.preventDefault();
      hide();
      break;
    case "ArrowLeft":
    case "PageUp":
      e.preventDefault();
      shift(-1);
      break;
    case "ArrowRight":
    case "PageDown":
      e.preventDefault();
      shift(1);
      break;
    case "Home":
      e.preventDefault();
      goToday();
      break;
  }
});

// Колесо мыши листает месяцы.
window.addEventListener(
  "wheel",
  (e) => {
    e.preventDefault();
    shift(e.deltaY > 0 ? 1 : -1);
  },
  { passive: false },
);

// Клик по прозрачной части окна — закрыть.
document.addEventListener("mousedown", (e) => {
  if (!$("panel").contains(e.target as Node)) hide();
});

// Каждый раз при показе — текущий месяц и свежая «сегодняшняя» дата, плюс анимация появления.
window.addEventListener("focus", () => {
  report("focus");
  goToday();
  const panel = $("panel");
  panel.classList.remove("pop");
  void panel.offsetWidth; // перезапуск анимации
  panel.classList.add("pop");
});

const report = (message: string) => void invoke("log_js", { source: "calendar", message }).catch(() => {});
window.addEventListener("error", (e) => report(`error: ${e.message}`));
window.addEventListener("unhandledrejection", (e) => report(`rejection: ${String(e.reason)}`));

window.addEventListener("DOMContentLoaded", async () => {
  report("страница загружена");
  $("weekdays").replaceChildren(
    ...WEEKDAYS.map((w, i) => {
      const s = document.createElement("span");
      s.textContent = w;
      if (i >= 5) s.classList.add("weekend");
      return s;
    }),
  );
  $("prev").addEventListener("click", () => shift(-1));
  $("next").addEventListener("click", () => shift(1));
  $("title").addEventListener("click", goToday);
  $("today").addEventListener("click", goToday);
  render();
  await initTheme();
});
