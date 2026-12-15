import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { applyMotion, initTheme } from "./theme";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

function showError(e: unknown) {
  const el = $("err");
  el.textContent = String(e);
  el.hidden = false;
  setTimeout(() => (el.hidden = true), 4000);
}

// ---------- страницы ----------
const TITLES: Record<string, string> = { profile: "Профиль", tools: "Инструменты", general: "Общие", appearance: "Оформление", hotkeys: "Горячие клавиши", dashboard: "Обои-дашборд", backup: "Копия и обновления", about: "О программе" };
const navButtons = Array.from(document.querySelectorAll<HTMLButtonElement>(".nav[data-page]"));
function showPage(id: string) {
  if (!(id in TITLES)) id = "profile";
  for (const b of navButtons) b.classList.toggle("active", b.dataset.page === id);
  for (const p of Array.from(document.querySelectorAll<HTMLElement>(".page"))) p.hidden = p.id !== "page-" + id;
  $("page-title").textContent = TITLES[id];
  try {
    localStorage.setItem("settings.page", id);
  } catch {
    /* ignore */
  }
}
for (const b of navButtons) b.addEventListener("click", () => showPage(b.dataset.page as string));
$("close").addEventListener("click", () => void invoke("close_settings").catch(showError));
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !recording && !extraRecording) void invoke("close_settings").catch(showError);
});

// ---------- системная панель задач ----------
const taskbarSwitch = $("taskbar-switch");

async function refreshTaskbarSwitch() {
  try {
    const hidden = await invoke<boolean>("system_taskbar_hidden");
    taskbarSwitch.setAttribute("aria-checked", String(!hidden)); // включено = панель показана
  } catch (e) {
    showError(e);
  }
}

taskbarSwitch.addEventListener("click", async () => {
  const shownNow = taskbarSwitch.getAttribute("aria-checked") === "true";
  try {
    await invoke("system_taskbar_set_hidden", { hidden: shownNow });
  } catch (e) {
    showError(e);
  }
  await refreshTaskbarSwitch();
});

// ---------- настройки оболочки ----------
interface ShellSettings {
  dock_autohide: boolean;
  game_mode: boolean;
  autostart: boolean;
  launcher_hotkey: string;
}
const shellSwitches = Array.from(document.querySelectorAll<HTMLButtonElement>(".switch[data-key]"));


function applySettings(s: ShellSettings) {
  showHotkey(s.launcher_hotkey);
  for (const sw of shellSwitches) {
    sw.setAttribute("aria-checked", String(s[sw.dataset.key as keyof ShellSettings]));
  }
}
async function refreshSettings() {
  try {
    applySettings(await invoke<ShellSettings>("settings_get"));
  } catch (e) {
    showError(e);
  }
}
for (const sw of shellSwitches) {
  sw.addEventListener("click", async () => {
    const next = sw.getAttribute("aria-checked") !== "true";
    sw.setAttribute("aria-checked", String(next)); // сразу показываем, при ошибке вернём
    try {
      applySettings(await invoke<ShellSettings>("settings_set", { key: sw.dataset.key, value: next }));
    } catch (e) {
      showError(e);
      await refreshSettings();
    }
  });
}

// ---------- комбинация клавиш лаунчера ----------
const hotkeyBtn = $("hotkey-btn") as HTMLButtonElement;
const hotkeyHint = $("hotkey-hint");
const HOTKEY_HINT = "Нажмите кнопку и введите сочетание клавиш";
const DEFAULT_LABEL = "Alt+Space";
let recording = false;

function showHotkey(combo: string) {
  if (recording) return;
  hotkeyBtn.textContent = combo || DEFAULT_LABEL;
  hotkeyHint.textContent = combo ? HOTKEY_HINT : "По умолчанию: Alt+Space и Ctrl+Space";
}

/** Имя клавиши в формате global-hotkey (`KeyK` → `K`, `Digit1` → `1`, остальное как `event.code`). */
function keyName(code: string): string | null {
  if (/^(Control|Shift|Alt|Meta)(Left|Right)$/.test(code)) return null;
  if (code.startsWith("Key")) return code.slice(3);
  if (code.startsWith("Digit")) return code.slice(5);
  return code;
}

async function stopRecording(combo?: string) {
  window.removeEventListener("keydown", onHotkeyKey, true);
  recording = false;
  hotkeyBtn.classList.remove("recording");
  try {
    if (combo === undefined) {
      await invoke("launcher_hotkey_capture", { on: false });
      await refreshSettings();
    } else {
      // Команда сама перерегистрирует хоткеи (при ошибке вернёт прежние).
      applySettings(await invoke<ShellSettings>("launcher_hotkey_set", { combo }));
    }
  } catch (e) {
    showError(e);
    try {
      await invoke("launcher_hotkey_capture", { on: false });
    } catch {
      /* ignore */
    }
    await refreshSettings();
  }
}

function onHotkeyKey(e: KeyboardEvent) {
  e.preventDefault();
  e.stopPropagation();
  if (e.repeat) return;
  if (e.key === "Escape") {
    void stopRecording();
    return;
  }
  if (e.key === "Backspace") {
    void stopRecording(""); // вернуть Alt+Space / Ctrl+Space
    return;
  }
  const key = keyName(e.code);
  if (!key) {
    // Нажаты только модификаторы — показываем, что набрано.
    const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Win"].filter(Boolean);
    hotkeyBtn.textContent = mods.length ? mods.join("+") + "+…" : "Нажмите…";
    return;
  }
  const isFn = /^F\d{1,2}$/.test(key);
  if (!(e.ctrlKey || e.altKey || e.metaKey || e.shiftKey || isFn)) {
    hotkeyHint.textContent = "Добавьте Ctrl, Alt, Shift или Win";
    return;
  }
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Super");
  parts.push(key);
  void stopRecording(parts.join("+"));
}

hotkeyBtn.addEventListener("click", async () => {
  if (recording) {
    void stopRecording();
    return;
  }
  recording = true;
  hotkeyBtn.classList.add("recording");
  hotkeyBtn.textContent = "Нажмите…";
  hotkeyHint.textContent = "Esc — отмена, Backspace — по умолчанию";
  try {
    await invoke("launcher_hotkey_capture", { on: true }); // на время записи хоткеи лаунчера снимаются
  } catch (e) {
    showError(e);
  }
  window.addEventListener("keydown", onHotkeyKey, true);
});
window.addEventListener("blur", () => {
  if (recording) void stopRecording();
});


// ---------- Обои-дашборд ----------
interface DashSettings {
  enabled: boolean;
  github: string;
  osu: string;
  cards: Record<string, boolean>;
  osu_client_id: string;
  osu_client_secret: string;
}
const dashSwitch = document.getElementById("dash-switch") as HTMLButtonElement;
const dashGithub = document.getElementById("dash-github") as HTMLInputElement;
const dashOsu = document.getElementById("dash-osu") as HTMLInputElement;
const dashOsuId = document.getElementById("dash-osu-id") as HTMLInputElement;
const dashOsuSecret = document.getElementById("dash-osu-secret") as HTMLInputElement;
const dashCardSwitches = Array.from(document.querySelectorAll<HTMLButtonElement>(".dash-card"));
function applyDash(s: DashSettings) {
  dashSwitch.setAttribute("aria-checked", String(s.enabled));
  for (const sw of dashCardSwitches) sw.setAttribute("aria-checked", String(s.cards[sw.dataset.card as string] !== false));
  for (const [input, value] of [[dashGithub, s.github], [dashOsu, s.osu], [dashOsuId, s.osu_client_id], [dashOsuSecret, s.osu_client_secret]] as const) {
    if (document.activeElement !== input) input.value = value;
  }
}
async function loadDash() {
  try {
    applyDash(await invoke<DashSettings>("dashboard_get"));
  } catch (e) {
    showError(e);
  }
}
async function saveDash(args: Record<string, unknown>) {
  try {
    applyDash(await invoke<DashSettings>("dashboard_set", args));
  } catch (e) {
    showError(e);
  }
}
dashSwitch.addEventListener("click", () => {
  const next = dashSwitch.getAttribute("aria-checked") !== "true";
  dashSwitch.setAttribute("aria-checked", String(next));
  void saveDash({ enabled: next });
});
for (const sw of dashCardSwitches) {
  sw.addEventListener("click", () => {
    const next = sw.getAttribute("aria-checked") !== "true";
    sw.setAttribute("aria-checked", String(next));
    void saveDash({ card: sw.dataset.card, on: next });
  });
}
document.getElementById("dash-edit")!.addEventListener("click", () => {
  invoke("dashboard_edit", { on: true }).catch(showError);
});
for (const [input, key] of [[dashGithub, "github"], [dashOsu, "osu"], [dashOsuId, "osuClientId"], [dashOsuSecret, "osuClientSecret"]] as const) {
  input.addEventListener("change", () => void saveDash({ [key]: input.value }));
  input.addEventListener("keydown", (e) => {
    e.stopPropagation(); // не мешаем горячим клавишам окна
    if (e.key === "Enter") input.blur();
  });
}
void loadDash();

// ---------- Резервная копия ----------
const backupHint = document.getElementById("backup-hint") as HTMLElement;
const LAYOUT_KEYS = ["pos", "sizes"] as const;
function readLayout(): string {
  const out: Record<string, unknown> = {};
  for (const k of LAYOUT_KEYS) {
    try {
      const v = localStorage.getItem("dash-" + k);
      if (v) out[k] = JSON.parse(v);
    } catch {
      /* пропускаем повреждённое */
    }
  }
  return JSON.stringify(out);
}
document.getElementById("backup-export")!.addEventListener("click", async () => {
  try {
    const path = await invoke<string>("backup_export", { layout: readLayout() });
    backupHint.textContent = `Сохранено: ${path}`;
  } catch (e) {
    showError(e);
  }
});
document.getElementById("backup-import")!.addEventListener("click", async () => {
  try {
    const res = await invoke<{ path: string; layout: string }>("backup_import");
    const layout = JSON.parse(res.layout) as Record<string, unknown> | null;
    for (const k of LAYOUT_KEYS) {
      if (layout && layout[k]) localStorage.setItem("dash-" + k, JSON.stringify(layout[k]));
    }
    backupHint.textContent = "Загружено. Перезапустите Winland, чтобы применить настройки";
  } catch (e) {
    backupHint.textContent = String(e);
  }
});

// ---------- Обновления ----------
interface UpdateInfo { current: string; latest: string | null; newer: boolean; url: string; notes: string; can_install: boolean }
const updateHint = $("update-hint");
const updateOpen = $<HTMLButtonElement>("update-open");
const updateInstall = $<HTMLButtonElement>("update-install");
const banner = $("upd-banner");
let updateUrl = "";
let installing = false;
let dismissed = "";

const pref = (key: string, def: boolean) => {
  try {
    const v = localStorage.getItem(key);
    return v === null ? def : v === "1";
  } catch {
    return def;
  }
};
const setPref = (key: string, on: boolean) => {
  try {
    localStorage.setItem(key, on ? "1" : "0");
  } catch {
    /* ignore */
  }
};

function showBanner(u: UpdateInfo) {
  if (!u.newer || !u.latest || !u.can_install || dismissed === u.latest || installing) return;
  $("upd-text").textContent = `Доступна версия ${u.latest} (у вас ${u.current})`;
  banner.hidden = false;
}

async function installNow() {
  if (installing) return;
  installing = true;
  banner.hidden = false;
  $("upd-text").textContent = "Скачиваю обновление…";
  $("upd-bar").hidden = false;
  $<HTMLButtonElement>("upd-now").disabled = true;
  $<HTMLButtonElement>("upd-later").hidden = true;
  updateInstall.disabled = true;
  try {
    await invoke("update_install");
    $("upd-text").textContent = "Устанавливаю… Winland перезапустится сам";
  } catch (e) {
    installing = false;
    $("upd-bar").hidden = true;
    $("upd-text").textContent = `Не удалось обновить: ${String(e).slice(0, 120)}`;
    $<HTMLButtonElement>("upd-now").disabled = false;
    $<HTMLButtonElement>("upd-later").hidden = false;
    updateInstall.disabled = false;
  }
}

async function checkUpdate(silent = false) {
  if (!silent) {
    updateHint.textContent = "Проверяю…";
    updateOpen.hidden = true;
    updateInstall.hidden = true;
  }
  try {
    const u = await invoke<UpdateInfo>("update_check");
    updateUrl = u.url;
    if (!silent) {
      if (!u.latest) {
        updateHint.textContent = `Версия ${u.current}. ${u.notes}`;
      } else if (u.newer) {
        updateHint.textContent = `Доступна ${u.latest} (у вас ${u.current}).${u.notes ? " " + u.notes.slice(0, 120) : ""}`;
        updateOpen.hidden = false;
        updateInstall.hidden = !u.can_install;
      } else {
        updateHint.textContent = `Установлена последняя версия (${u.current})`;
      }
    } else if (u.newer && u.can_install) {
      updateInstall.hidden = false;
      updateOpen.hidden = false;
      updateHint.textContent = `Доступна ${u.latest} (у вас ${u.current})`;
    }
    showBanner(u);
    if (u.newer && u.can_install && pref("settings.autoInstall", false)) void installNow();
  } catch (e) {
    if (!silent) updateHint.textContent = String(e);
  }
}
$("update-check").addEventListener("click", () => void checkUpdate());
updateOpen.addEventListener("click", () => {
  invoke("open_repo_url", { url: updateUrl }).catch(showError);
});
updateInstall.addEventListener("click", () => void installNow());
$("upd-now").addEventListener("click", () => void installNow());
$("upd-later").addEventListener("click", () => {
  dismissed = $("upd-text").textContent?.match(/v?\d+\.\d+\.\d+\S*/)?.[0] ?? "";
  banner.hidden = true;
});
void listen<number>("update-progress", (e) => {
  $("upd-fill").style.width = `${e.payload}%`;
  if (installing && e.payload < 100) $("upd-text").textContent = `Скачиваю обновление… ${e.payload}%`;
});
for (const [id, key, def] of [["auto-check", "settings.autoCheck", true], ["auto-install", "settings.autoInstall", false]] as const) {
  const sw = $(id);
  sw.setAttribute("aria-checked", String(pref(key, def)));
  sw.addEventListener("click", () => {
    const next = sw.getAttribute("aria-checked") !== "true";
    sw.setAttribute("aria-checked", String(next));
    setPref(key, next);
  });
}
// Фоновая проверка: окно настроек создаётся при запуске и живёт всегда, поэтому таймер работает и когда оно скрыто.
setTimeout(() => {
  if (pref("settings.autoCheck", true)) void checkUpdate(true);
}, 25_000);
setInterval(() => {
  if (pref("settings.autoCheck", true) && !installing) void checkUpdate(true);
}, 6 * 3_600_000);

// ---------- остальные горячие клавиши ----------
interface HotkeyInfo { action: string; label: string; default: string; combo: string }
let extraRecording = false;

/** Записывает сочетание на кнопке: строка — новое, "" — по умолчанию, null — отмена. */
function recordCombo(btn: HTMLButtonElement): Promise<string | null> {
  return new Promise((resolve) => {
    extraRecording = true;
    btn.classList.add("recording");
    btn.textContent = "Нажмите…";
    void invoke("launcher_hotkey_capture", { on: true }).catch(showError); // на время записи глобальные хоткеи снимаются
    const finish = (value: string | null) => {
      window.removeEventListener("keydown", onKey, true);
      btn.classList.remove("recording");
      extraRecording = false;
      void invoke("launcher_hotkey_capture", { on: false })
        .catch(() => {})
        .finally(() => resolve(value));
    };
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      if (e.key === "Escape") return finish(null);
      if (e.key === "Backspace") return finish("");
      const key = keyName(e.code);
      if (!key) return;
      const isFn = /^F\d{1,2}$/.test(key);
      if (!(e.ctrlKey || e.altKey || e.metaKey || e.shiftKey || isFn)) return;
      const parts: string[] = [];
      if (e.ctrlKey) parts.push("Ctrl");
      if (e.altKey) parts.push("Alt");
      if (e.shiftKey) parts.push("Shift");
      if (e.metaKey) parts.push("Super");
      parts.push(key);
      finish(parts.join("+"));
    };
    window.addEventListener("keydown", onKey, true);
  });
}

function renderHotkeys(list: HotkeyInfo[]) {
  const box = $("hotkey-list");
  box.innerHTML = "";
  for (const h of list) {
    const row = document.createElement("div");
    row.className = "row-card";
    const text = document.createElement("div");
    text.className = "text";
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = h.label;
    const hint = document.createElement("span");
    hint.className = "hint";
    hint.textContent = h.combo ? (h.default ? `По умолчанию: ${h.default}` : "Назначено вами") : h.default ? "По умолчанию" : "Не назначено";
    text.append(name, hint);
    const btn = document.createElement("button");
    btn.className = "keybtn";
    btn.textContent = h.combo || h.default || "—";
    btn.addEventListener("click", async () => {
      const combo = await recordCombo(btn);
      if (combo === null) return renderHotkeys(list);
      try {
        renderHotkeys(await invoke<HotkeyInfo[]>("hotkey_set", { action: h.action, combo }));
      } catch (e) {
        showError(e);
        void loadHotkeys();
      }
    });
    row.append(text, btn);
    box.append(row);
  }
}
async function loadHotkeys() {
  try {
    renderHotkeys(await invoke<HotkeyInfo[]>("hotkeys_get"));
  } catch (e) {
    showError(e);
  }
}

// ---------- анимации и эффекты ----------
const motionBtns = Array.from(document.querySelectorAll<HTMLButtonElement>(".seg-btn[data-motion]"));
function showMotion() {
  let mode = "normal";
  try {
    mode = localStorage.getItem("ui.motion") ?? "normal";
  } catch {
    /* ignore */
  }
  for (const b of motionBtns) b.classList.toggle("active", b.dataset.motion === mode);
}
for (const b of motionBtns) {
  b.addEventListener("click", () => {
    try {
      localStorage.setItem("ui.motion", b.dataset.motion as string);
    } catch {
      /* ignore */
    }
    applyMotion(); // в других окнах подхватится событием storage
    showMotion();
  });
}
interface WinFx { animations: boolean; transparency: boolean; file_ext: boolean; hidden_files: boolean; dark: boolean }
const FX_KEYS = ["animations", "transparency", "file_ext", "hidden_files", "dark"] as const;
const fxSwitches = Object.fromEntries(FX_KEYS.map((k) => [k, $("fx-" + k)])) as Record<(typeof FX_KEYS)[number], HTMLElement>;
function applyFx(s: WinFx) {
  for (const k of FX_KEYS) fxSwitches[k].setAttribute("aria-checked", String(s[k]));
}
async function loadFx() {
  try {
    applyFx(await invoke<WinFx>("winfx_get"));
  } catch (e) {
    showError(e);
  }
}
for (const key of FX_KEYS) {
  fxSwitches[key].addEventListener("click", async () => {
    const next = fxSwitches[key].getAttribute("aria-checked") !== "true";
    fxSwitches[key].setAttribute("aria-checked", String(next));
    try {
      applyFx(await invoke<WinFx>("winfx_set", { key, value: next }));
    } catch (e) {
      showError(e);
      void loadFx();
    }
  });
}

// ---------- о программе ----------
void getVersion().then((v) => ($("about-version").textContent = v)).catch(() => {});
$("about-repo").addEventListener("click", () => {
  invoke("open_repo_url", { url: "https://github.com/akomxrai/winland" }).catch(showError);
});


// ---------- профиль GitHub ----------
interface GhRepo { name: string; description: string | null; language: string | null; stars: number; pushed_at: string | null }
interface GhProfile {
  login: string; name: string | null; bio: string | null; avatar: string | null; location: string | null; company: string | null; blog: string | null;
  public_repos: number; followers: number; following: number; created_at: string | null;
  repo: { stars: number | null; forks: number | null; issues: number | null; pushed_at: string | null; license: string | null };
  repos: GhRepo[];
  commits?: { message: string; date: string | null; sha: string | null }[];
}
const GH_CACHE = "settings.ghprofile";
const GH_URL = "https://github.com/akomxrai";
let ghLoadedAt = 0;

function mk(tag: string, cls: string, text?: string): HTMLElement {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}
function ago(iso: string | null): string {
  if (!iso) return "";
  const days = Math.floor((Date.now() - Date.parse(iso)) / 86_400_000);
  if (!Number.isFinite(days)) return "";
  if (days < 1) return "сегодня";
  if (days < 31) return `${days} дн. назад`;
  if (days < 365) return `${Math.floor(days / 30)} мес. назад`;
  return `${Math.floor(days / 365)} г. назад`;
}
function renderProfile(p: GhProfile) {
  $("gh-name").textContent = p.name || p.login;
  $("gh-login").textContent = "@" + p.login;
  $("gh-bio").textContent = p.bio ?? "";
  $("gh-bio").hidden = !p.bio;
  $("gh-initial").textContent = p.login.charAt(0).toUpperCase();
  const av = $("gh-avatar");
  av.querySelector("img")?.remove();
  if (p.avatar) {
    const img = document.createElement("img");
    img.alt = "";
    img.referrerPolicy = "no-referrer";
    img.onload = () => av.classList.add("has-img");
    img.src = p.avatar + (p.avatar.includes("?") ? "&" : "?") + "s=160";
    av.append(img);
  }
  const chips = $("gh-chips");
  chips.replaceChildren();
  for (const t of [p.location, p.company, p.blog]) if (t) chips.append(mk("span", "chip", t));
  $("st-repos").textContent = String(p.public_repos);
  $("st-followers").textContent = String(p.followers);
  $("st-following").textContent = String(p.following);
  $("st-since").textContent = p.created_at ? String(new Date(p.created_at).getFullYear()) : "–";
  const r = p.repo;
  const bits = [r.stars != null ? `★ ${r.stars}` : "", r.forks != null ? `форков: ${r.forks}` : "", r.issues != null ? `открытых задач: ${r.issues}` : "", r.license ?? "", r.pushed_at ? `обновлён ${ago(r.pushed_at)}` : ""].filter(Boolean);
  $("pr-line").textContent = bits.length ? bits.join(" · ") : "Данные репозитория недоступны";
  const cl = $("gh-commits");
  cl.replaceChildren();
  if (!p.commits?.length) cl.append(row("История изменений недоступна", ""));
  for (const c of p.commits ?? []) {
    const el = row(c.message || "(без описания)", "", [c.sha ?? "", ago(c.date)].filter(Boolean).join(" · "));
    if (c.sha) {
      el.classList.add("link");
      el.addEventListener("click", () => openGh(`${GH_URL}/winland/commit/${c.sha}`));
    }
    cl.append(el);
  }
  const list = $("gh-repos");
  list.replaceChildren();
  if (!p.repos.length) list.append(row("Публичных проектов пока нет", ""));
  for (const repo of p.repos) {
    const meta = [repo.language ?? "", repo.stars ? `★ ${repo.stars}` : "", ago(repo.pushed_at)].filter(Boolean).join(" · ");
    const el = row(repo.name, repo.description || "Без описания", meta);
    el.classList.add("link");
    el.addEventListener("click", () => openGh(`${GH_URL}/${encodeURIComponent(repo.name)}`));
    list.append(el);
  }
}
function row(name: string, hint: string, meta = ""): HTMLElement {
  const r = mk("div", "row-card");
  const t = mk("div", "text");
  t.append(mk("span", "name", name));
  if (hint) t.append(mk("span", "hint", hint));
  r.append(t);
  if (meta) r.append(mk("span", "hint mono", meta));
  return r;
}
function openGh(url: string) {
  invoke("open_repo_url", { url }).catch(showError);
}
async function loadProfile(force = false) {
  if (!force && Date.now() - ghLoadedAt < 300_000) return;
  const status = $("gh-status");
  try {
    const cached = localStorage.getItem(GH_CACHE);
    if (cached && !ghLoadedAt) renderProfile(JSON.parse(cached) as GhProfile);
  } catch {
    /* ignore */
  }
  status.textContent = "Обновляю данные…";
  try {
    const p = await invoke<GhProfile>("github_profile");
    renderProfile(p);
    ghLoadedAt = Date.now();
    status.textContent = "";
    try {
      localStorage.setItem(GH_CACHE, JSON.stringify(p));
    } catch {
      /* ignore */
    }
  } catch (e) {
    status.textContent = `Нет связи с GitHub — показаны сохранённые данные (${String(e).slice(0, 80)})`;
  }
}
$("gh-open").addEventListener("click", () => openGh(GH_URL));
$("pr-repo").addEventListener("click", () => openGh(GH_URL + "/winland"));
$("pr-issue").addEventListener("click", () => openGh(GH_URL + "/winland/issues/new"));
$("pr-releases").addEventListener("click", () => openGh(GH_URL + "/winland/releases"));
void getVersion().then((v) => ($("pr-version").textContent = "v" + v)).catch(() => {});

// ---------- инструменты ----------
const TOOLS: { id: string; name: string; icon: string }[] = [
  { id: "taskmgr", name: "Диспетчер задач", icon: '<path d="M3 12h4l3-8 4 16 3-8h4"/>' },
  { id: "devmgmt", name: "Диспетчер устройств", icon: '<rect x="4" y="4" width="16" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>' },
  { id: "services", name: "Службы", icon: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M19 5l-2 2M7 17l-2 2"/>' },
  { id: "diskmgmt", name: "Управление дисками", icon: '<ellipse cx="12" cy="6" rx="8" ry="3"/><path d="M4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6"/>' },
  { id: "sysinfo", name: "Сведения о системе", icon: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>' },
  { id: "network", name: "Сетевые адаптеры", icon: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>' },
  { id: "snip", name: "Снимок экрана", icon: '<path d="M4 8V5a1 1 0 0 1 1-1h3M16 4h3a1 1 0 0 1 1 1v3M20 16v3a1 1 0 0 1-1 1h-3M8 20H5a1 1 0 0 1-1-1v-3"/><circle cx="12" cy="12" r="2.5"/>' },
  { id: "winsettings", name: "Параметры Windows", icon: '<path d="M4 6h10M18 6h2M4 12h2M10 12h10M4 18h12M20 18h0"/><circle cx="16" cy="6" r="2"/><circle cx="8" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>' },
];
{
  const grid = $("tools-grid");
  for (const t of TOOLS) {
    const b = mk("button", "tool");
    b.innerHTML = `<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${t.icon}</svg>`;
    b.append(mk("span", "", t.name));
    b.addEventListener("click", () => void invoke("launch_tool", { id: t.id }).catch(showError));
    grid.append(b);
  }
}
$("tool-data").addEventListener("click", () => void invoke("open_data_dir").catch(showError));
$("tool-crash").addEventListener("click", () => void invoke("open_crash_log").catch(showError));


// ---------- цвет акцента ----------
type RGB = [number, number, number];
const clamp01 = (x: number) => Math.min(1, Math.max(0, x));
const toHex = (c: RGB) => "#" + c.map((n) => n.toString(16).padStart(2, "0")).join("");
function parseHex(s: string): RGB | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(s.trim());
  if (!m) return null;
  const v = parseInt(m[1], 16);
  return [(v >> 16) & 255, (v >> 8) & 255, v & 255];
}
function rgbToHsv([r, g, b]: RGB, prevH: number): [number, number, number] {
  const R = r / 255, G = g / 255, B = b / 255;
  const max = Math.max(R, G, B), min = Math.min(R, G, B), d = max - min;
  let h = prevH;
  if (d > 0) {
    if (max === R) h = ((G - B) / d + (G < B ? 6 : 0)) * 60;
    else if (max === G) h = ((B - R) / d + 2) * 60;
    else h = ((R - G) / d + 4) * 60;
  }
  return [h, max === 0 ? 0 : d / max, max];
}
function hsvToRgb(h: number, s: number, v: number): RGB {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
  };
  return [Math.round(f(5) * 255), Math.round(f(3) * 255), Math.round(f(1) * 255)];
}

const PRESETS: [string, string][] = [
  ["Красный", "#ff2a2a"], ["Оранжевый", "#ff8a1f"], ["Жёлтый", "#ffd21f"], ["Лайм", "#9be83c"], ["Зелёный", "#22e06b"],
  ["Бирюзовый", "#1fe0c0"], ["Голубой", "#1fc8ff"], ["Синий", "#3a6bff"], ["Индиго", "#6a4cff"], ["Фиолетовый", "#a24cff"],
  ["Пурпурный", "#e84cff"], ["Розовый", "#ff4c9d"], ["Белый", "#f2f2f2"], ["Material по умолчанию", "#6750a4"],
];
const SAVED_KEY = "settings.accent.saved";
const SAVED_MAX = 10;

const acc = { custom: false, rgb: [103, 80, 164] as RGB, hsv: [260, 0.51, 0.64] as [number, number, number], wall: "#6750a4" };
let accChain: Promise<unknown> = Promise.resolve();
let liveQueued = false;
const accColor = () => (acc.custom ? toHex(acc.rgb) : null);

function pushAccent(save: boolean) {
  if (save) {
    liveQueued = false;
    accChain = accChain.then(() => invoke<{ source: string }>("accent_set", { color: accColor(), save: true })).then((p) => {
      if (!acc.custom && p) acc.wall = p.source;
      paintAccent(false);
    }).catch(showError);
    return;
  }
  if (liveQueued) return;
  liveQueued = true;
  accChain = accChain
    .then(() => {
      liveQueued = false;
      return invoke("accent_set", { color: accColor(), save: false });
    })
    .catch(showError);
}

function setRgb(rgb: RGB, save: boolean, keepHsv = false) {
  acc.custom = true;
  acc.rgb = rgb;
  if (!keepHsv) acc.hsv = rgbToHsv(rgb, acc.hsv[0]);
  paintAccent();
  pushAccent(save);
}
function setHsv(h: number, s: number, v: number, save: boolean) {
  acc.hsv = [h, s, v];
  setRgb(hsvToRgb(h, s, v), save, true);
}

function paintAccent(syncInputs = true) {
  const shown = acc.custom ? toHex(acc.rgb) : acc.wall;
  $("acc-swatch").style.background = shown;
  $("acc-hint").textContent = acc.custom ? `Свой цвет ${shown.toUpperCase()}` : "Из обоев Windows";
  for (const b of Array.from($("acc-mode").querySelectorAll<HTMLElement>(".seg-btn"))) b.classList.toggle("active", (b.dataset.mode === "custom") === acc.custom);
  $("acc-body").classList.toggle("off", !acc.custom);
  const [h, s, v] = acc.hsv;
  $("acc-sv").style.setProperty("--hue", String(Math.round(h)));
  $("acc-svdot").style.left = `${s * 100}%`;
  $("acc-svdot").style.top = `${(1 - v) * 100}%`;
  $("acc-huedot").style.left = `${(h / 360) * 100}%`;
  const [r, g, b] = acc.rgb;
  for (const [k, val] of [["r", r], ["g", g], ["b", b]] as const) {
    const el = $<HTMLInputElement>("acc-" + k);
    const n = $<HTMLInputElement>("acc-" + k + "n");
    if (syncInputs || document.activeElement !== n) n.value = String(val);
    el.value = String(val);
  }
  $("acc-r").style.setProperty("--a", `rgb(0,${g},${b})`);
  $("acc-r").style.setProperty("--b", `rgb(255,${g},${b})`);
  $("acc-g").style.setProperty("--a", `rgb(${r},0,${b})`);
  $("acc-g").style.setProperty("--b", `rgb(${r},255,${b})`);
  $("acc-b").style.setProperty("--a", `rgb(${r},${g},0)`);
  $("acc-b").style.setProperty("--b", `rgb(${r},${g},255)`);
  const hexEl = $<HTMLInputElement>("acc-hex");
  if (document.activeElement !== hexEl) hexEl.value = toHex(acc.rgb).slice(1);
  const cur = toHex(acc.rgb).toLowerCase();
  for (const b of Array.from(document.querySelectorAll<HTMLElement>(".sw"))) b.classList.toggle("on", acc.custom && b.dataset.color === cur);
}

function drag(el: HTMLElement, onMove: (x: number, y: number) => void) {
  let active = false;
  const move = (e: PointerEvent) => {
    const r = el.getBoundingClientRect();
    onMove(clamp01((e.clientX - r.left) / r.width), clamp01((e.clientY - r.top) / r.height));
  };
  el.addEventListener("pointerdown", (e) => {
    active = true;
    el.setPointerCapture(e.pointerId);
    move(e);
  });
  el.addEventListener("pointermove", (e) => {
    if (active) move(e);
  });
  const end = () => {
    if (!active) return;
    active = false;
    pushAccent(true);
  };
  el.addEventListener("pointerup", end);
  el.addEventListener("pointercancel", end);
}

function loadSaved(): string[] {
  try {
    const a = JSON.parse(localStorage.getItem(SAVED_KEY) ?? "[]");
    return Array.isArray(a) ? a.filter((x) => typeof x === "string" && parseHex(x)).slice(0, SAVED_MAX) : [];
  } catch {
    return [];
  }
}
function renderSwatches() {
  const mk2 = (box: HTMLElement, list: [string, string][], empty = 0) => {
    box.replaceChildren();
    for (const [name, color] of list) {
      const b = document.createElement("button");
      b.className = "sw";
      b.dataset.color = color.toLowerCase();
      b.title = `${name} ${color.toUpperCase()}`;
      b.style.background = color;
      b.addEventListener("click", () => setRgb(parseHex(color)!, true));
      box.append(b);
    }
    for (let i = 0; i < empty; i++) box.append(mk("span", "sw empty"));
  };
  mk2($("acc-presets"), PRESETS);
  const saved = loadSaved();
  mk2($("acc-saved"), saved.map((c, i) => [`Мой цвет ${i + 1}`, c] as [string, string]), SAVED_MAX - saved.length);
  paintAccent();
}

function initAccent() {
  drag($("acc-sv"), (x, y) => setHsv(acc.hsv[0], x, 1 - y, false));
  drag($("acc-hue"), (x) => setHsv(x * 360, acc.hsv[1] || 0.01, acc.hsv[2] || 0.01, false));
  for (const k of ["r", "g", "b"] as const) {
    const idx = { r: 0, g: 1, b: 2 }[k];
    const apply = (val: number, save: boolean) => {
      const rgb = [...acc.rgb] as RGB;
      rgb[idx] = Math.min(255, Math.max(0, Math.round(val) || 0));
      setRgb(rgb, save);
    };
    const range = $<HTMLInputElement>("acc-" + k);
    range.addEventListener("input", () => apply(Number(range.value), false));
    range.addEventListener("change", () => pushAccent(true));
    const num = $<HTMLInputElement>("acc-" + k + "n");
    num.addEventListener("input", () => apply(Number(num.value), false));
    num.addEventListener("change", () => pushAccent(true));
  }
  const hex = $<HTMLInputElement>("acc-hex");
  hex.addEventListener("input", () => {
    const c = parseHex(hex.value);
    if (c) setRgb(c, false);
  });
  hex.addEventListener("change", () => pushAccent(true));
  $("acc-mode").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>(".seg-btn");
    if (!b) return;
    acc.custom = b.dataset.mode === "custom";
    paintAccent();
    pushAccent(true);
  });
  $("acc-save").addEventListener("click", () => {
    const list = loadSaved();
    const c = toHex(acc.rgb);
    if (!list.includes(c)) list.unshift(c);
    try {
      localStorage.setItem(SAVED_KEY, JSON.stringify(list.slice(0, SAVED_MAX)));
    } catch {
      /* ignore */
    }
    renderSwatches();
  });
  $("acc-clear").addEventListener("click", () => {
    try {
      localStorage.removeItem(SAVED_KEY);
    } catch {
      /* ignore */
    }
    renderSwatches();
  });
  renderSwatches();
}
async function loadAccent() {
  try {
    const [color, theme] = await Promise.all([invoke<string | null>("accent_get"), invoke<{ source: string }>("get_theme")]);
    const rgb = parseHex(color ?? theme.source);
    if (rgb) {
      acc.rgb = rgb;
      acc.hsv = rgbToHsv(rgb, 260);
    }
    acc.custom = !!color;
    acc.wall = color ? acc.wall : theme.source;
    paintAccent();
  } catch (e) {
    showError(e);
  }
}

// ---------- запуск ----------
window.addEventListener("DOMContentLoaded", async () => {
  await initTheme();
  initAccent();
  void loadAccent();
  showPage("profile");
  await listen<string>("settings-page", (ev) => showPage(ev.payload));
  void loadProfile();
  void refreshTaskbarSwitch();
  void refreshSettings();
  void loadDash();
  void loadHotkeys();
  void loadFx();
  showMotion();
});
window.addEventListener("focus", () => {
  // окно только скрывается и показывается заново — перезапускаем анимацию открытия
  const win = document.querySelector<HTMLElement>(".win");
  if (win) {
    win.style.animation = "none";
    void win.offsetWidth;
    win.style.animation = "";
  }
  void loadProfile();
  void refreshTaskbarSwitch();
  void refreshSettings();
});
