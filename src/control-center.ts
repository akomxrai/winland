import { invoke } from "@tauri-apps/api/core";
import { initTheme } from "./theme";

interface AppVolume {
  name: string;
  volume: number;
  muted: boolean;
  path?: string | null;
}
interface MixerState {
  master_volume: number;
  master_muted: boolean;
  apps: AppVolume[];
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const WARM_K = 3400;
const NEUTRAL_K = 6500;
const POLL_MS = 1500;
const NIGHT_KEY = "cc.night";

// ---------- утилиты ----------
function showError(e: unknown) {
  const el = $("err");
  el.textContent = String(e);
  el.hidden = false;
  setTimeout(() => (el.hidden = true), 4000);
}

/** Не чаще одного вызова на кадр, с последним значением. */
function rafThrottle<T>(fn: (v: T) => void) {
  let pending: T | undefined;
  let scheduled = false;
  return (v: T) => {
    pending = v;
    if (scheduled) return;
    scheduled = true;
    requestAnimationFrame(() => {
      scheduled = false;
      fn(pending as T);
    });
  };
}

function paint(el: HTMLInputElement) {
  const min = Number(el.min);
  const p = ((Number(el.value) - min) / (Number(el.max) - min)) * 100;
  el.style.setProperty("--p", `${p}%`);
}

/** Слайдер, который не перебивается опросом, пока его тянут. */
function bindSlider(el: HTMLInputElement, pctEl: HTMLElement | null, onChange: (v: number) => void) {
  let dragging = false;
  const send = rafThrottle(onChange);

  el.addEventListener("pointerdown", () => (dragging = true));
  window.addEventListener("pointerup", () => (dragging = false));
  el.addEventListener("input", () => {
    paint(el);
    if (pctEl) pctEl.textContent = `${el.value}%`;
    send(Number(el.value) / 100);
  });

  return (volume: number) => {
    if (dragging) return;
    el.value = String(Math.round(volume * 100));
    paint(el);
    if (pctEl) pctEl.textContent = `${el.value}%`;
  };
}

// ---------- общая громкость ----------
const setMasterUi = bindSlider($("master"), $("master-pct"), (v) =>
  invoke("mixer_set_master", { volume: v }).catch(showError),
);

// ---------- приложения ----------
interface Row {
  li: HTMLLIElement;
  slider: HTMLInputElement;
  set: (volume: number) => void;
  setMuted: (muted: boolean) => void;
}
const rows = new Map<string, Row>();

const iconCache = new Map<string, Promise<string | null>>();
function appIcon(path: string): Promise<string | null> {
  let p = iconCache.get(path);
  if (!p) {
    p = invoke<string | null>("mixer_icon", { path }).catch(() => null);
    iconCache.set(path, p);
  }
  return p;
}

function createRow(app: AppVolume): Row {
  const li = document.createElement("li");
  li.className = "app";
  li.innerHTML = `
    <span class="avatar"></span>
    <div class="body">
      <div class="line"><span class="name"></span><span class="pct mono">0%</span></div>
      <input type="range" min="0" max="100" step="1" />
    </div>
    <button class="icon-btn mute" aria-label="Без звука">
      <svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true">
        <path d="M3 10v4h4l5 4V6L7 10H3Zm13.5 2a4.5 4.5 0 0 0-2.5-4v8a4.5 4.5 0 0 0 2.5-4Z" />
        <path class="slash" d="M4 3.5 20.5 20" stroke="currentColor" stroke-width="2" stroke-linecap="round" fill="none" />
      </svg>
    </button>`;

  li.querySelector<HTMLElement>(".name")!.textContent = app.name;
  const avatar = li.querySelector<HTMLElement>(".avatar")!;
  avatar.textContent = app.name.charAt(0).toUpperCase();
  avatar.title = app.name;
  if (app.path) {
    void appIcon(app.path).then((b64) => {
      if (!b64) return;
      const img = document.createElement("img");
      img.alt = "";
      img.src = `data:image/png;base64,${b64}`;
      avatar.textContent = "";
      avatar.append(img);
      avatar.classList.add("has-icon");
    });
  }

  const slider = li.querySelector<HTMLInputElement>("input")!;
  const pct = li.querySelector<HTMLElement>(".pct")!;
  const muteBtn = li.querySelector<HTMLButtonElement>(".mute")!;

  const set = bindSlider(slider, pct, (v) =>
    invoke("mixer_set_app_volume", { name: app.name, volume: v }).catch(showError),
  );
  const setMuted = (m: boolean) => li.classList.toggle("muted", m);

  muteBtn.addEventListener("click", () => {
    const next = !li.classList.contains("muted");
    setMuted(next);
    invoke("mixer_set_app_mute", { name: app.name, muted: next }).catch(showError);
  });

  return { li, slider, set, setMuted };
}

function renderApps(apps: AppVolume[]) {
  const list = $("apps");
  const seen = new Set(apps.map((a) => a.name));

  for (const [name, row] of rows) {
    if (!seen.has(name)) {
      row.li.remove();
      rows.delete(name);
    }
  }
  for (const app of apps) {
    let row = rows.get(app.name);
    if (!row) {
      row = createRow(app);
      rows.set(app.name, row);
      list.append(row.li);
    }
    row.set(app.volume);
    row.setMuted(app.muted);
  }
  $("apps-empty").hidden = apps.length > 0;
}

async function refresh() {
  try {
    const s = await invoke<MixerState>("mixer_get");
    setMasterUi(s.master_volume);
    renderApps(s.apps);
  } catch (e) {
    showError(e);
  }
}

// ---------- ночной свет ----------
const nightEl = $<HTMLInputElement>("night");

function kelvinFor(warmth: number) {
  return Math.round(NEUTRAL_K - (warmth / 100) * (NEUTRAL_K - WARM_K));
}

const sendNight = rafThrottle((warmth: number) => {
  const k = kelvinFor(warmth);
  invoke("set_night_light", { kelvin: k }).catch(showError);
});

function updateNightLabel() {
  const w = Number(nightEl.value);
  $("night-k").textContent = w === 0 ? "Выкл" : `${kelvinFor(w)} K`;
}

nightEl.addEventListener("input", () => {
  paint(nightEl);
  updateNightLabel();
  sendNight(Number(nightEl.value));
  try {
    localStorage.setItem(NIGHT_KEY, nightEl.value);
  } catch {
    /* хранилище недоступно — не страшно */
  }
});

function restoreNight() {
  let saved = 0;
  try {
    saved = Number(localStorage.getItem(NIGHT_KEY) ?? 0) || 0;
  } catch {
    /* ignore */
  }
  nightEl.value = String(saved);
  paint(nightEl);
  updateNightLabel();
  // Рампа живёт, пока работает приложение, и сбрасывается при выходе — применяем сохранённое.
  if (saved > 0) invoke("set_night_light", { kelvin: kelvinFor(saved) }).catch(showError);
}

// ---------- быстрые плитки: страницы «Параметров Windows» ----------
for (const el of Array.from(document.querySelectorAll<HTMLElement>("[data-page]"))) {
  el.addEventListener("click", async () => {
    try {
      await invoke("open_system_settings", { page: el.dataset.page });
      await invoke("hide_control_center");
    } catch (e) {
      showError(e);
    }
  });
}

// ---------- выход из оболочки: два клика ----------
const quitBtn = $("quit");
let quitTimer: number | undefined;
quitBtn.addEventListener("click", async () => {
  if (!quitBtn.classList.contains("armed")) {
    quitBtn.classList.add("armed");
    quitTimer = window.setTimeout(() => quitBtn.classList.remove("armed"), 3000);
    return;
  }
  if (quitTimer !== undefined) window.clearTimeout(quitTimer);
  try {
    await invoke("quit_app");
  } catch (e) {
    showError(e);
  }
});
window.addEventListener("blur", () => quitBtn.classList.remove("armed"));

// ---------- питание: подтверждение в два клика ----------
const ARM_MS = 3000;
const powerButtons = Array.from(document.querySelectorAll<HTMLButtonElement>(".pwr"));
let armTimer: number | undefined;

function disarmAll() {
  if (armTimer !== undefined) window.clearTimeout(armTimer);
  armTimer = undefined;
  powerButtons.forEach((b) => b.classList.remove("armed"));
}

for (const btn of powerButtons) {
  btn.addEventListener("click", async () => {
    // Блокировка необратимых последствий не имеет — выполняется сразу.
    if (btn.dataset.instant) {
      try {
        await invoke("power_action", { action: btn.dataset.action });
        await invoke("hide_control_center");
      } catch (e) {
        showError(e);
      }
      return;
    }
    if (!btn.classList.contains("armed")) {
      // первый клик — подсветка «Точно?» (только одна кнопка за раз), через 3 с сбрасывается
      disarmAll();
      btn.classList.add("armed");
      armTimer = window.setTimeout(disarmAll, ARM_MS);
      return;
    }
    // второй клик — выполняем
    disarmAll();
    try {
      await invoke("power_action", { action: btn.dataset.action });
      await invoke("hide_control_center");
    } catch (e) {
      showError(e);
    }
  });
}
window.addEventListener("blur", disarmAll);

// ---------- жизненный цикл ----------
let timer: number | undefined;
function startPolling() {
  void refresh();
  timer ??= window.setInterval(refresh, POLL_MS);
}
function stopPolling() {
  if (timer !== undefined) window.clearInterval(timer);
  timer = undefined;
}

window.addEventListener("focus", startPolling); // окно показано и сфокусировано
window.addEventListener("blur", stopPolling); // скрыто при потере фокуса
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") invoke("hide_control_center").catch(showError);
});

window.addEventListener("DOMContentLoaded", async () => {
  paint($("master"));
  restoreNight();
  await initTheme();
  void refresh();
});

// ---------- окно настроек ----------
const gearBtn = $("open-settings");
gearBtn.addEventListener("click", () => {
  gearBtn.classList.remove("spin");
  void gearBtn.offsetWidth; // перезапуск анимации
  gearBtn.classList.add("spin");
  invoke("open_settings", {}).catch(showError);
});

// ---------- вид микшера: горизонтальный или вертикальный ----------
const APPS_VERTICAL_KEY = "cc.apps.vertical";
const appsLayoutBtn = $("apps-layout");
function applyAppsLayout(vertical: boolean) {
  $("apps").classList.toggle("vertical", vertical);
  document.querySelector(".apps-card")?.classList.toggle("vertical", vertical);
  appsLayoutBtn.classList.toggle("on", vertical);
  appsLayoutBtn.title = vertical ? "Горизонтальные ползунки" : "Вертикальные ползунки";
}
{
  let vertical = false;
  try {
    vertical = localStorage.getItem(APPS_VERTICAL_KEY) === "1";
  } catch {
    /* ignore */
  }
  applyAppsLayout(vertical);
}
appsLayoutBtn.addEventListener("click", () => {
  const next = !$("apps").classList.contains("vertical");
  applyAppsLayout(next);
  try {
    localStorage.setItem(APPS_VERTICAL_KEY, next ? "1" : "0");
  } catch {
    /* ignore */
  }
});
