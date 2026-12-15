// Обои-дашборд: четыре карточки, всё обновляется само по таймерам.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initTheme } from "./theme";
import { City, WeatherState, describe, fetchWeather, formatTemp, iconSvg } from "./weather";

const $ = (id: string) => document.getElementById(id) as HTMLElement;

interface DashSettings { enabled: boolean; github: string; osu: string; cards: Record<string, boolean> }
interface ScreenTime { today: number; uptime: number; days: { date: string; secs: number }[] }
interface OsuProfile { username: string; global_rank: number | null; country_rank: number | null }
interface Contribution { date: string; count: number; level: number }

const MIN = 60_000;
const nf = new Intl.NumberFormat("ru-RU");
let settings: DashSettings = { enabled: true, github: "", osu: "", cards: {} };

function cached<T>(key: string): T | null {
  try {
    const v = localStorage.getItem("dash-" + key);
    return v ? (JSON.parse(v) as T) : null;
  } catch {
    return null;
  }
}
function store(key: string, value: unknown) {
  try {
    localStorage.setItem("dash-" + key, JSON.stringify(value));
  } catch {
    /* хранилище недоступно — не страшно */
  }
}
function setNote(id: string, msg: string | null) {
  const el = $(id);
  el.hidden = !msg;
  el.textContent = msg ?? "";
}
function dur(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  return h > 0 ? `${h} ч ${String(m).padStart(2, "0")} м` : `${m} м`;
}
const localDate = (d: Date) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

// ---------- время за ПК ----------
const WEEKDAYS = ["вс", "пн", "вт", "ср", "чт", "пт", "сб"];
async function refreshTime() {
  try {
    const t = await invoke<ScreenTime>("screentime_get");
    $("time-today").textContent = dur(t.today);
    $("time-uptime").textContent = `сессия ${dur(t.uptime)}`;
    const byDate = new Map(t.days.map((d) => [d.date, d.secs]));
    const days: { date: string; secs: number; label: string; today: boolean }[] = [];
    for (let i = 6; i >= 0; i--) {
      const d = new Date();
      d.setDate(d.getDate() - i);
      const key = localDate(d);
      days.push({ date: key, secs: byDate.get(key) ?? 0, label: WEEKDAYS[d.getDay()], today: i === 0 });
    }
    const max = Math.max(1, ...days.map((d) => d.secs));
    $("time-bars").innerHTML = days
      .map((d) => `<div class="bar${d.today ? " today" : ""}" title="${dur(d.secs)}"><i style="height:${Math.round((d.secs / max) * 100)}%"></i><span>${d.label}</span></div>`)
      .join("");
  } catch (e) {
    console.warn("screentime", e);
  }
}

// ---------- погода ----------
async function refreshWeather() {
  try {
    const state = await invoke<WeatherState>("weather_state");
    const city: City = state.city;
    if (!city.name) {
      $("weather-city").textContent = "Город не выбран (клик по погоде в баре)";
      return;
    }
    const w = await fetchWeather(city);
    const cur = describe(w.current.code, w.current.isDay);
    $("weather-city").textContent = city.name;
    $("weather-icon").innerHTML = iconSvg(cur.kind, w.current.isDay, 56, true);
    $("weather-temp").textContent = formatTemp(w.current.temp);
    $("weather-desc").textContent = `${cur.label} · ощущается ${formatTemp(w.current.feels)}`;
    const today = w.daily[0];
    $("weather-side").textContent = `${w.current.wind.toFixed(1)} м/с\n${Math.round(w.current.humidity)}%${today ? `\n${formatTemp(today.min)} … ${formatTemp(today.max)}` : ""}`;
    store("weather", { city: city.name, temp: $("weather-temp").textContent });
  } catch (e) {
    console.warn("weather", e);
  }
}

// ---------- GitHub ----------
async function refreshGithub() {
  const user = settings.github;
  $("gh-user").textContent = user ? "@" + user : "";
  if (!user) {
    setNote("gh-note", "Укажите ник GitHub: Настройки → Дашборд");
    return;
  }
  try {
    const r = await fetch(`https://github-contributions-api.jogruber.de/v4/${encodeURIComponent(user)}?y=last`);
    if (!r.ok) throw new Error(`HTTP ${r.status}`);
    const data = (await r.json()) as { total?: Record<string, number>; contributions: Contribution[] };
    const list = data.contributions.slice().sort((a, b) => a.date.localeCompare(b.date));
    store("github-" + user, { list, total: data.total });
    renderGithub(list, data.total ?? {});
    setNote("gh-note", null);
  } catch (e) {
    console.warn("github", e);
    const c = cached<{ list: Contribution[]; total: Record<string, number> }>("github-" + user);
    if (c) renderGithub(c.list, c.total);
    setNote("gh-note", c ? "Нет связи с GitHub, показаны сохранённые данные" : "Не удалось получить данные GitHub");
  }
}
function renderGithub(list: Contribution[], total: Record<string, number>) {
  const todayKey = localDate(new Date());
  const past = list.filter((c) => c.date <= todayKey);
  const today = past.find((c) => c.date === todayKey)?.count ?? 0;
  // серия: если сегодня ещё пусто, считаем со вчерашнего дня
  let streak = 0;
  let i = past.length - 1;
  if (i >= 0 && past[i].date === todayKey && past[i].count === 0) i--;
  for (; i >= 0 && past[i].count > 0; i--) streak++;
  const year = total.lastYear ?? past.reduce((s, c) => s + c.count, 0);
  $("gh-today").textContent = String(today);
  $("gh-streak").textContent = String(streak);
  $("gh-year").textContent = nf.format(year);
  // последние 15 недель, столбцы — недели с понедельника
  const last = past.slice(-105);
  const firstDow = last.length ? (new Date(last[0].date + "T00:00:00").getDay() + 6) % 7 : 0;
  const cells = Array<string>(firstDow).fill('<i style="visibility:hidden"></i>');
  for (const c of last) cells.push(`<i class="l${Math.min(4, c.level)}" title="${c.date}: ${c.count}"></i>`);
  $("gh-heat").innerHTML = cells.join("");
}

// ---------- osu! ----------
async function refreshOsu() {
  const name = settings.osu;
  $("osu-user").textContent = name;
  if (!name) {
    $("osu-global").textContent = "—";
    $("osu-country").textContent = "—";
    $("osu-delta").textContent = "мировой ранг";
    setNote("osu-note", "Укажите ник osu! в центре управления (шестерёнка → Дашборд)");
    return;
  }
  try {
    const p = await invoke<OsuProfile>("osu_profile", { username: name });
    store("osu-" + name, p);
    renderOsu(p, name);
    setNote("osu-note", null);
  } catch (e) {
    console.warn("osu", e);
    const c = cached<OsuProfile>("osu-" + name);
    if (c) renderOsu(c, name);
    setNote("osu-note", c ? "osu! недоступен, показаны сохранённые данные" : String(e));
  }
}
function renderOsu(p: OsuProfile, name: string) {
  $("osu-global").textContent = p.global_rank ? "#" + nf.format(p.global_rank) : "—";
  $("osu-country").textContent = p.country_rank ? "#" + nf.format(p.country_rank) : "—";
  const el = $("osu-delta");
  el.className = "sub";
  el.textContent = "мировой ранг";
  if (!p.global_rank) return;
  // сравниваем с последним сохранённым днём раньше сегодняшнего
  const key = "osu-history-" + name;
  const hist = cached<Record<string, number>>(key) ?? {};
  const today = localDate(new Date());
  const prevDay = Object.keys(hist).filter((d) => d < today).sort().pop();
  hist[today] = p.global_rank;
  for (const d of Object.keys(hist).sort().slice(0, -30)) delete hist[d];
  store(key, hist);
  if (prevDay) {
    const diff = hist[prevDay] - p.global_rank; // меньше номер — выше ранг
    if (diff !== 0) {
      el.classList.add(diff > 0 ? "up" : "down");
      el.textContent = `${diff > 0 ? "▲" : "▼"} ${nf.format(Math.abs(diff))} с ${prevDay.slice(5)}`;
    }
  }
}

// ---------- расположение карточек ----------
const BASE_W = 340;
const MIN_W = 220;
const MAX_W = 700;
type Sizes = Record<string, number | string>;
const loadSizes = (): Sizes => cached<Sizes>("sizes") ?? {};
/** Ширина карточки; старые значения s/m/l из прошлой версии переводятся в пиксели. */
function widthOf(v: number | string | undefined): number {
  if (typeof v === "number") return v;
  return v === "s" ? 280 : v === "l" ? 440 : BASE_W;
}
function setWidth(el: HTMLElement, w: number) {
  el.style.width = w + "px";
  el.style.setProperty("--k", String(w / BASE_W));
}
const GAP = 10;
type Pos = { x: number; y: number };
const cards = Array.from(document.querySelectorAll<HTMLElement>(".card"));
const loadPos = (): Record<string, Pos> => cached<Record<string, Pos>>("pos") ?? {};
function clampPos(p: Pos, el: HTMLElement): Pos {
  return {
    x: Math.min(Math.max(0, p.x), Math.max(0, window.innerWidth - el.offsetWidth)),
    y: Math.min(Math.max(0, p.y), Math.max(0, window.innerHeight - el.offsetHeight)),
  };
}
function layout() {
  const saved = loadPos();
  const sizes = loadSizes();
  let y = 8; // стандартная колонка справа
  for (const el of cards) {
    el.hidden = settings.cards[el.dataset.card!] === false;
    if (el.hidden) continue;
    setWidth(el, Math.min(MAX_W, Math.max(MIN_W, widthOf(sizes[el.dataset.card!]))));
    const p = saved[el.dataset.card!] ?? { x: window.innerWidth - el.offsetWidth - 20, y };
    const c = clampPos(p, el);
    el.style.left = c.x + "px";
    el.style.top = c.y + "px";
    y += el.offsetHeight + GAP;
  }
}
let dragging: { el: HTMLElement; dx: number; dy: number } | null = null;
let resizing: { el: HTMLElement; startX: number; startW: number } | null = null;
for (const el of cards) {
  const rz = document.createElement("div");
  rz.className = "rz";
  rz.title = "Потяните, чтобы изменить размер";
  rz.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
    rz.setPointerCapture(e.pointerId);
    resizing = { el, startX: e.clientX, startW: el.offsetWidth };
  });
  rz.addEventListener("pointermove", (e) => {
    if (!resizing || resizing.el !== el) return;
    setWidth(el, Math.round(Math.min(MAX_W, Math.max(MIN_W, resizing.startW + e.clientX - resizing.startX))));
  });
  const endResize = () => {
    if (!resizing || resizing.el !== el) return;
    resizing = null;
    const all = loadSizes();
    all[el.dataset.card!] = el.offsetWidth;
    store("sizes", all);
    layout();
  };
  rz.addEventListener("pointerup", endResize);
  rz.addEventListener("pointercancel", endResize);
  el.appendChild(rz);
  el.addEventListener("pointerdown", (e) => {
    if (!document.body.classList.contains("editing")) return;
    el.setPointerCapture(e.pointerId);
    dragging = { el, dx: e.clientX - el.offsetLeft, dy: e.clientY - el.offsetTop };
    el.classList.add("drag");
  });
  el.addEventListener("pointermove", (e) => {
    if (!dragging || dragging.el !== el) return;
    const c = clampPos({ x: e.clientX - dragging.dx, y: e.clientY - dragging.dy }, el);
    el.style.left = c.x + "px";
    el.style.top = c.y + "px";
  });
  const end = () => {
    if (!dragging || dragging.el !== el) return;
    dragging = null;
    el.classList.remove("drag");
    const all = loadPos();
    all[el.dataset.card!] = { x: el.offsetLeft, y: el.offsetTop };
    store("pos", all);
  };
  el.addEventListener("pointerup", end);
  el.addEventListener("pointercancel", end);
}
function setEditing(on: boolean) {
  document.body.classList.toggle("editing", on);
  $("editbar").hidden = !on;
}
$("edit-done").addEventListener("click", () => void invoke("dashboard_edit", { on: false }));
$("edit-reset").addEventListener("click", () => {
  store("pos", {});
  store("sizes", {});
  layout();
});
window.addEventListener("resize", layout);

// ---------- запуск ----------
function every(fn: () => void | Promise<void>, ms: number) {
  void fn();
  setInterval(() => void fn(), ms);
}

async function main() {
  await initTheme();
  try {
    settings = await invoke<DashSettings>("dashboard_get");
  } catch (e) {
    console.warn("dashboard_get", e);
  }
  await listen<DashSettings>("dashboard-settings", (ev) => {
    settings = ev.payload;
    layout();
    void refreshGithub();
    void refreshOsu();
  });
  await listen<boolean>("dashboard-edit", (ev) => setEditing(ev.payload));
  layout();
  await listen("weather-city", () => void refreshWeather());
  every(refreshTime, MIN / 2);
  every(refreshWeather, 15 * MIN);
  every(refreshGithub, 30 * MIN);
  every(refreshOsu, 30 * MIN);
  setInterval(() => { if (!dragging && !resizing) layout(); }, 5000); // высоты карточек меняются после загрузки данных
}
void main();
