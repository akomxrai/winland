import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initTheme } from "./theme";
import { City, Kind, Weather, WeatherState, describe, fetchWeather, formatTemp, iconSvg, searchCities } from "./weather";

const $ = (id: string) => document.getElementById(id) as HTMLElement;

const SKY: Record<string, string> = {
  "clear-day": "linear-gradient(160deg, #1f6fe0 0%, #4fb3f0 100%)",
  "clear-night": "linear-gradient(160deg, #0d1736 0%, #2d3f7d 100%)",
  "partly-day": "linear-gradient(160deg, #3f82d6 0%, #8db9e3 100%)",
  "partly-night": "linear-gradient(160deg, #141f45 0%, #3a4a7a 100%)",
  cloudy: "linear-gradient(160deg, #596a82 0%, #8d9bb0 100%)",
  fog: "linear-gradient(160deg, #78838f 0%, #a8b0b8 100%)",
  rain: "linear-gradient(160deg, #33445c 0%, #5c7592 100%)",
  snow: "linear-gradient(160deg, #6f88a6 0%, #b9c9db 100%)",
  storm: "linear-gradient(160deg, #23273d 0%, #4a4e70 100%)",
};
function sky(kind: Kind, isDay: boolean): string {
  if (kind === "clear" || kind === "partly") return SKY[`${kind}-${isDay ? "day" : "night"}`];
  return SKY[kind];
}

const dayFmt = new Intl.DateTimeFormat("ru-RU", { weekday: "short", day: "numeric" });
const hm = (iso: string) => iso.slice(11, 16);

let state: WeatherState | null = null;
let weather: Weather | null = null;
let loadedAt = 0;
let loading = false;

function setStatus(msg: string | null) {
  const s = $("status");
  s.hidden = !msg;
  s.textContent = msg ?? "";
}

function render(w: Weather, city: City) {
  const cur = describe(w.current.code, w.current.isDay);
  $("hero").style.setProperty("--sky", sky(cur.kind, w.current.isDay));
  $("city").textContent = city.name;
  $("cond").textContent = cur.label;
  $("hero-icon").innerHTML = iconSvg(cur.kind, w.current.isDay, 76, true);
  $("temp").textContent = formatTemp(w.current.temp);
  const today = w.daily[0];
  $("range").textContent = `↑ ${formatTemp(today.max)}  ↓ ${formatTemp(today.min)}   ·   рассвет ${hm(w.sunrise)}  закат ${hm(w.sunset)}`;

  $("feels").textContent = formatTemp(w.current.feels);
  $("wind").textContent = `${w.current.wind.toFixed(1)} м/с`;
  $("hum").textContent = `${Math.round(w.current.humidity)}%`;

  $("hourly").innerHTML = w.hourly
    .map((h, i) => {
      const d = describe(h.code, h.isDay);
      return `<div class="hr${i === 0 ? " now" : ""}"><span class="t mono">${i === 0 ? "Сейчас" : hm(h.time)}</span>${iconSvg(d.kind, h.isDay, 26)}<span class="mono">${formatTemp(h.temp)}</span><span class="p mono">${h.pop >= 20 ? h.pop + "%" : ""}</span></div>`;
    })
    .join("");

  const gmin = Math.min(...w.daily.map((d) => d.min));
  const gmax = Math.max(...w.daily.map((d) => d.max));
  const span = Math.max(1, gmax - gmin);
  $("daily").innerHTML = w.daily
    .map((d, i) => {
      const dd = describe(d.code, true);
      const label = i === 0 ? "Сегодня" : i === 1 ? "Завтра" : dayFmt.format(new Date(d.date + "T12:00:00"));
      const left = ((d.min - gmin) / span) * 100;
      const width = Math.max(6, ((d.max - d.min) / span) * 100);
      return `<div class="dy"><span class="d">${label}</span>${iconSvg(dd.kind, true, 22)}<span class="lo mono">${formatTemp(d.min)}</span><span class="bar"><i style="left:${left}%;width:${width}%"></i></span><span class="hi mono">${formatTemp(d.max)}</span></div>`;
    })
    .join("");
}

async function load(force = false) {
  if (loading) return;
  try {
    state = await invoke<WeatherState>("weather_state");
  } catch (e) {
    setStatus(`Не удалось прочитать город: ${String(e)}`);
    return;
  }
  if (!state.city.name) {
    $("city").textContent = "Город не выбран";
    setStatus("Найдите свой город в поиске выше");
    return;
  }
  const sameCity = weather && $("city").textContent === state.city.name;
  if (!force && sameCity && Date.now() - loadedAt < 5 * 60_000) return;

  loading = true;
  $("view").classList.add("loading");
  setStatus(null);
  try {
    weather = await fetchWeather(state.city);
    loadedAt = Date.now();
    render(weather, state.city);
  } catch (e) {
    console.error("weather:", e);
    setStatus(weather ? "Нет связи — показаны прошлые данные" : "Не удалось получить погоду. Проверьте интернет.");
    $("city").textContent = state.city.name;
  } finally {
    loading = false;
    $("view").classList.remove("loading");
  }
}

// ---------- поиск города ----------
const input = $("q") as HTMLInputElement;
let searchTimer: number | undefined;
let results: City[] = [];
let active = -1;

const sub = (c: City) => [c.admin, c.country].filter(Boolean).join(", ");

function showResults(list: City[], hint?: string, empty?: string) {
  results = list;
  active = list.length ? 0 : -1;
  const box = $("results");
  box.hidden = false;
  const items = list
    .map((c, i) => `<button class="res${i === 0 ? " active" : ""}" data-i="${i}"><span class="n">${esc(c.name)}</span><span class="s">${esc(sub(c))}</span></button>`)
    .join("");
  box.innerHTML = (hint && list.length ? `<div class="hint">${hint}</div>` : "") + items + (!list.length && empty ? `<div class="none">${empty}</div>` : "");
  if (!list.length && !empty) box.hidden = true;
}

function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
}

function hideResults() {
  $("results").hidden = true;
  results = [];
}

function highlight() {
  $("results").querySelectorAll(".res").forEach((el, i) => el.classList.toggle("active", i === active));
}

async function choose(c: City) {
  input.value = "";
  hideResults();
  input.blur();
  try {
    await invoke("weather_select", { city: c });
    // Событие `weather-city` перезагрузит данные; на случай гонки грузим и тут.
    await load(true);
  } catch (e) {
    setStatus(`Не удалось сохранить город: ${String(e)}`);
  }
}

function onInput() {
  window.clearTimeout(searchTimer);
  const q = input.value.trim();
  if (!q) return showRecent();
  searchTimer = window.setTimeout(async () => {
    try {
      const list = await searchCities(q);
      if (input.value.trim() === q) showResults(list, undefined, "Ничего не найдено");
    } catch (e) {
      showResults([], undefined, "Поиск недоступен — нет связи");
      console.error("geocoding:", e);
    }
  }, 280);
}

function showRecent() {
  const recent = state?.recent ?? [];
  if (recent.length) showResults(recent, "Недавние города");
  else hideResults();
}

window.addEventListener("DOMContentLoaded", async () => {
  await initTheme();
  void load(true);

  input.addEventListener("input", onInput);
  input.addEventListener("focus", () => {
    if (!input.value.trim()) showRecent();
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!results.length) return;
      active = (active + (e.key === "ArrowDown" ? 1 : -1) + results.length) % results.length;
      highlight();
    } else if (e.key === "Enter" && results[active]) {
      e.preventDefault();
      void choose(results[active]);
    } else if (e.key === "Escape") {
      e.stopPropagation();
      if (input.value || !$("results").hidden) {
        input.value = "";
        hideResults();
      } else {
        void invoke("hide_weather");
      }
    }
  });
  $("results").addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement).closest<HTMLElement>(".res");
    if (btn) void choose(results[Number(btn.dataset.i)]);
  });
  // Закрытие по клику мимо списка внутри окна.
  $("view").addEventListener("mousedown", () => {
    input.value = "";
    hideResults();
  });

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") void invoke("hide_weather");
  });
  window.addEventListener("focus", () => void load());
  await listen("weather-city", () => void load(true));
});
