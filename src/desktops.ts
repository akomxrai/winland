// Точки рабочих столов Windows на баре: клик — переключиться, колесо мыши — листать.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface Desktops { count: number; current: number }

const box = document.getElementById("desktops") as HTMLElement;
let state: Desktops = { count: 1, current: 0 };
let busy = false;

function render() {
  box.hidden = state.count <= 1;
  box.innerHTML = Array.from({ length: state.count }, (_, i) =>
    `<button class="dsk${i === state.current ? " on" : ""}" data-i="${i}" aria-label="Рабочий стол ${i + 1}" title="Рабочий стол ${i + 1}"></button>`,
  ).join("");
}

async function go(delta: number) {
  if (busy || delta === 0) return;
  busy = true;
  try {
    await invoke("desktop_switch", { delta });
    // сразу показываем новое положение, фоновая проверка подтвердит или поправит
    state = { ...state, current: Math.min(state.count - 1, Math.max(0, state.current + delta)) };
    render();
  } catch (e) {
    console.warn("desktop_switch", e);
  } finally {
    setTimeout(() => (busy = false), 250);
  }
}

export async function initDesktops() {
  try {
    state = await invoke<Desktops>("desktops_get");
  } catch (e) {
    console.warn("desktops_get", e);
  }
  render();
  await listen<Desktops>("desktops", (ev) => {
    state = ev.payload;
    render();
  });
  box.addEventListener("click", (e) => {
    const el = (e.target as HTMLElement).closest<HTMLElement>(".dsk");
    if (el) void go(Number(el.dataset.i) - state.current);
  });
  box.addEventListener("wheel", (e) => {
    e.preventDefault();
    const next = state.current + (e.deltaY > 0 ? 1 : -1);
    if (next >= 0 && next < state.count) void go(next - state.current);
  }, { passive: false });
}
