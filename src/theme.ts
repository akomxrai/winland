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

/** Применяет палитру из Rust и подписывается на живое обновление при смене обоев. */
export async function initTheme() {
  await listen<ThemePayload>("theme-changed", (e) => applyTheme(e.payload));
  applyTheme(await invoke<ThemePayload>("get_theme"));
}
