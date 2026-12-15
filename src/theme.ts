import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface ThemePayload {
  vars: Record<string, string>;
  dark: boolean;
}

let appliedKeys: string[] = [];

export function applyTheme(t: ThemePayload) {
  const root = document.documentElement;
  appliedKeys.forEach((k) => root.style.removeProperty(k));
  appliedKeys = Object.keys(t.vars);
  for (const [name, value] of Object.entries(t.vars)) root.style.setProperty(name, value);
  root.dataset.scheme = t.dark ? "dark" : "light";
}

const MOTION_KEY = "ui.motion";
const MOTION_CSS: Record<string, string> = {
  fast: "*,*::before,*::after{transition-duration:0.1s!important;transition-delay:0s!important}",
  off: "*,*::before,*::after{animation-duration:0.001ms!important;animation-delay:0s!important;transition-duration:0.001ms!important;transition-delay:0s!important}",
};

/** Скорость анимаций интерфейса: normal | fast | off. Хранится в localStorage и действует во всех окнах сразу. */
export function applyMotion() {
  let mode = "normal";
  try {
    mode = localStorage.getItem(MOTION_KEY) ?? "normal";
  } catch {
    /* хранилище недоступно */
  }
  let el = document.getElementById("motion-style");
  if (!el) {
    el = document.createElement("style");
    el.id = "motion-style";
    document.head.appendChild(el);
  }
  el.textContent = MOTION_CSS[mode] ?? "";
}

/** Применяет палитру из Rust и подписывается на живое обновление при смене обоев. */
export async function initTheme() {
  applyMotion();
  window.addEventListener("storage", (e) => {
    if (e.key === MOTION_KEY) applyMotion();
  });
  await listen<ThemePayload>("theme-changed", (e) => applyTheme(e.payload));
  applyTheme(await invoke<ThemePayload>("get_theme"));
}
