import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initDesktops } from "./desktops";
import { initTheme } from "./theme";
import { initMusicBar } from "./music-bar";
import { WeatherState, describe, fetchWeather, formatTemp, iconSvg } from "./weather";

interface ActiveWindow {
  title: string;
}
interface Layout {
  code: string;
}
interface Snapshot {
  title: string;
  layout: string;
}
interface Stats {
  cpu: number;
  ram_used: number;
  ram_total: number;
}

const $ = (id: string) => document.getElementById(id) as HTMLElement;

// ---------- часы ----------
const timeFmt = new Intl.DateTimeFormat("ru-RU", { hour: "2-digit", minute: "2-digit", hour12: false });
const dateFmt = new Intl.DateTimeFormat("ru-RU", { weekday: "short", day: "numeric", month: "short" });

function tickClock() {
  const now = new Date();
  $("time").textContent = timeFmt.format(now);
  $("date").textContent = dateFmt.format(now);
  // следующий тик — ровно на границе минуты
  setTimeout(tickClock, 60_000 - (now.getSeconds() * 1000 + now.getMilliseconds()) + 50);
}

// ---------- CPU / RAM ----------
function setStat(valueId: string, barId: string, pct: number) {
  const p = Math.max(0, Math.min(100, Math.round(pct)));
  $(valueId).textContent = `${p}%`;
  $(barId).style.width = `${p}%`;
}

// ---------- погода ----------
const WEATHER_CACHE = "bar-weather-cache";
const RETRY_MS = [5_000, 15_000, 30_000, 60_000]; // нет сети — пробуем снова всё реже
let weatherRetry = 0;
let weatherTimer: number | undefined;

interface WeatherView {
  icon: string;
  temp: string;
  title: string;
}

function showWeather(v: WeatherView) {
  $("w-icon").innerHTML = v.icon;
  $("w-temp").textContent = v.temp;
  $("weather").title = v.title;
  $("weather").hidden = false; // пока данных нет — виджет не показываем, прочерков не бывает
}

async function refreshWeather() {
  window.clearTimeout(weatherTimer);
  try {
    const st = await invoke<WeatherState>("weather_state");
    if (!st.city.name) {
      // Город не выбран: виджет-подсказка, по клику открывается окно погоды с поиском.
      showWeather({ icon: "", temp: "Город", title: "Выберите город" });
      return;
    }
    const w = await fetchWeather(st.city);
    const d = describe(w.current.code, w.current.isDay);
    const view: WeatherView = {
      icon: iconSvg(d.kind, w.current.isDay, 22),
      temp: formatTemp(w.current.temp),
      title: `${st.city.name}: ${d.label}, ощущается как ${formatTemp(w.current.feels)}`,
    };
    showWeather(view);
    try {
      localStorage.setItem(WEATHER_CACHE, JSON.stringify(view));
    } catch {
      /* хранилище недоступно — не страшно */
    }
    weatherRetry = 0;
    weatherTimer = window.setTimeout(refreshWeather, 10 * 60_000);
  } catch (e) {
    console.error("weather:", e);
    const delay = RETRY_MS[Math.min(weatherRetry++, RETRY_MS.length - 1)];
    weatherTimer = window.setTimeout(refreshWeather, delay);
  }
}

function initWeather() {
  // Сразу показываем последние известные данные, чтобы на старте не было пустоты.
  try {
    const cached = localStorage.getItem(WEATHER_CACHE);
    if (cached) showWeather(JSON.parse(cached) as WeatherView);
  } catch {
    /* нет кэша */
  }
  void refreshWeather();
  void listen("weather-city", () => void refreshWeather());
  window.addEventListener("online", () => void refreshWeather());
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) void refreshWeather();
  });
  $("weather").addEventListener("click", () => {
    const r = $("weather").getBoundingClientRect();
    const anchor = Math.round((window.screenX + r.left + r.width / 2) * window.devicePixelRatio);
    invoke("toggle_weather", { anchorX: anchor }).catch((e) => console.error("weather popup:", e));
  });
}

// ---------- трей ----------
interface TrayStatus {
  network: { connected: boolean; kind: "wifi" | "ethernet" | "none" };
  battery: { percent: number; charging: boolean } | null;
}
const svg = (body: string) =>
  `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
const ICONS = {
  wifi: svg('<path d="M2 9a15 15 0 0 1 20 0" /><path d="M5.5 12.5a10 10 0 0 1 13 0" /><path d="M9 16a5 5 0 0 1 6 0" /><circle cx="12" cy="19.5" r="1" fill="currentColor" />'),
  offline: svg('<path d="M2 9a15 15 0 0 1 20 0" /><path d="M5.5 12.5a10 10 0 0 1 13 0" /><path d="M9 16a5 5 0 0 1 6 0" /><path d="M3 3l18 18" />'),
  battery: (pct: number, charging: boolean) =>
    svg(`<rect x="2" y="7" width="17" height="10" rx="2" /><path d="M22 11v2" /><rect x="4" y="9" width="${Math.max(1, Math.round((pct / 100) * 13))}" height="6" rx="1" fill="currentColor" stroke="none" />${charging ? '<path d="m11 8-2 4h4l-2 4" stroke="var(--md-sys-color-surface)" />' : ""}`),
};

async function refreshTrayStatus() {
  try {
    const s = await invoke<TrayStatus>("tray_status");
    const net = $("tray-net");
    // Значок проводной сети (монитор) не показываем; Wi-Fi и «нет сети» остаются.
    net.hidden = s.network.kind === "ethernet";
    net.innerHTML = s.network.kind === "wifi" ? ICONS.wifi : ICONS.offline;
    net.classList.toggle("dim", !s.network.connected);
    net.title = s.network.connected ? "Wi-Fi подключён" : "Нет подключения к сети";

    const bat = $("tray-bat");
    if (s.battery) {
      bat.hidden = false;
      bat.innerHTML = `${ICONS.battery(s.battery.percent, s.battery.charging)}<span>${s.battery.percent}%</span>`;
      bat.classList.toggle("low", s.battery.percent <= 15 && !s.battery.charging);
      bat.title = s.battery.charging ? "Батарея заряжается" : "Батарея";
    } else {
      bat.hidden = true;
    }
  } catch (e) {
    console.error("tray_status:", e);
  }
}

function initTray() {
  void refreshTrayStatus();
  setInterval(refreshTrayStatus, 5_000);

}

window.addEventListener("DOMContentLoaded", async () => {
  tickClock();
  initTray();
  initWeather();
  void initMusicBar();
  void initDesktops();

  // Ошибки страницы — в консоль `tauri dev`.
  const report = (message: string) => void invoke("log_js", { source: "bar", message }).catch(() => {});
  window.addEventListener("error", (e) => report(`error: ${e.message}`));
  window.addEventListener("unhandledrejection", (e) => report(`rejection: ${String(e.reason)}`));

  // Время и дата — открывают мини-календарь.
  const openCalendar = () => {
    report("клик по часам");
    return invoke("toggle_calendar").catch((e) => {
      console.error("calendar:", e);
      report(`toggle_calendar: ${String(e)}`);
    });
  };
  $("clock").addEventListener("click", openCalendar);
  $("clock").addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      void openCalendar();
    }
  });

  // Шеврон — панель иконок фоновых приложений (как трей в Windows).
  $("tray-more").addEventListener("click", () => {
    const r = $("tray-more").getBoundingClientRect();
    const anchor = Math.round((window.screenX + r.left + r.width / 2) * window.devicePixelRatio);
    invoke("toggle_tray_popup", { anchorX: anchor }).catch((e) => {
      console.error("tray popup:", e);
      report(`toggle_tray_popup: ${String(e)}`);
    });
  });

  $("clip").addEventListener("click", () => {
    invoke("toggle_clipboard").catch((e) => console.error("clipboard:", e));
  });

  $("cc").addEventListener("click", () => {
    invoke("toggle_control_center").catch((e) => console.error("control center:", e));
  });

  // Логотип слева — «Пуск»: открывает/закрывает лаунчер (как Alt+Space).
  $("logo").addEventListener("click", () => {
    invoke("toggle_launcher").catch((e) => console.error("launcher:", e));
  });

  // Раскладка: клик переключает язык в последнем активном (не нашем) окне.
  $("layout").addEventListener("click", () => {
    invoke("switch_layout").catch((e) => console.error("layout:", e));
  });

  await listen<ActiveWindow>("active-window", (e) => {
    void e;
  });
  await listen<Layout>("layout", (e) => {
    $("layout").textContent = e.payload.code;
  });
  await listen<Stats>("stats", ({ payload: s }) => {
    setStat("cpu-v", "cpu-bar", s.cpu);
    setStat("ram-v", "ram-bar", s.ram_total ? (s.ram_used / s.ram_total) * 100 : 0);
  });

  // События могли прийти до подписки — берём последние известные значения.
  const snap = await invoke<Snapshot>("widgets_snapshot");
  if (snap.layout) $("layout").textContent = snap.layout;

  await initTheme();
});
