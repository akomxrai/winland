import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initTheme } from "./theme";
import { Lyrics, currentIndex, getLyrics } from "./lyrics";

interface Info {
  active: boolean;
  app: string;
  soundcloud: boolean;
  title: string;
  artist: string;
  playing: boolean;
  position_ms: number;
  duration_ms: number;
  key: string;
}
interface Snapshot {
  info: Info;
  thumb: string | null;
}
type Style = "karaoke" | "list" | "single" | "subs";
type Fx = "sweep" | "rainbow" | "neon" | "wave" | "none";
interface Prefs {
  style: Style;
  size: number;
  bar_line: boolean;
  only_soundcloud: boolean;
  fx: Fx;
}

const $ = (id: string) => document.getElementById(id) as HTMLElement;

let info: Info | null = null;
let infoAt = 0;
let prefs: Prefs = { style: "karaoke", size: 1, bar_line: false, only_soundcloud: false, fx: "sweep" };
let lyrics: Lyrics | null = null;
let lyricsKey = "";
let lineEls: HTMLElement[] = [];
let lineWords: { el: HTMLElement; from: number; to: number }[][] = [];
let activeLine = -1;
let lastIdx = -2;

const PLAY = '<svg viewBox="0 0 24 24" width="26" height="26" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>';
const PAUSE = '<svg viewBox="0 0 24 24" width="26" height="26" fill="currentColor"><path d="M7 5h4v14H7zM13 5h4v14h-4z"/></svg>';

const fmt = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

function position(): number {
  if (!info) return 0;
  const p = info.position_ms + (info.playing ? performance.now() - infoAt : 0);
  return info.duration_ms > 0 ? Math.min(p, info.duration_ms) : p;
}

// ---------- шапка плеера ----------
function setCover(src: string | null) {
  const c = $("cover");
  c.replaceChildren();
  if (src) {
    const img = document.createElement("img");
    img.src = src;
    img.alt = "";
    c.append(img);
    $("bg").style.backgroundImage = `url("${src}")`;
    $("bg").style.opacity = "0.28";
  } else {
    c.innerHTML = '<span class="ph">♪</span>';
    $("bg").style.opacity = "0";
  }
}

function paintInfo() {
  const i = info;
  const has = !!i?.active && !!(i.title || i.artist);
  $("title").textContent = has ? i!.title || i!.artist : "Ничего не играет";
  $("artist").textContent = has && i!.title ? i!.artist : "";
  $("src").textContent = has && i!.soundcloud ? "SoundCloud" : has ? i!.app.replace(/\.exe$/i, "") : "";
  $("play").innerHTML = i?.playing ? PAUSE : PLAY;
  $("panel").classList.toggle("playing", !!i?.playing); // пластинка крутится
}

// ---------- текст ----------
function buildLyrics() {
  const box = $("lyrics");
  box.replaceChildren();
  lineEls = [];
  lineWords = [];
  activeLine = -1;
  lastIdx = -2;
  if (!info?.active) return note("Включите песню в SoundCloud");
  if (!lyrics) return note("Текст не найден");

  if (lyrics.synced) {
    box.dataset.style = prefs.style;
    box.dataset.fx = prefs.fx;
    for (const l of lyrics.synced) {
      const p = document.createElement("p");
      p.className = "ln" + (l.text ? "" : " blank");
      const words: { el: HTMLElement; from: number; to: number }[] = [];
      const parts = (l.text || "♪").split(/\s+/).filter(Boolean);
      const total = parts.reduce((a, w) => a + w.length + 1, 0);
      let acc = 0;
      parts.forEach((w, k) => {
        const el = document.createElement("span");
        el.className = "w";
        el.textContent = w;
        el.style.setProperty("--h", String((k * 47 + 200) % 360));
        words.push({ el, from: acc / total, to: (acc + w.length + 1) / total });
        acc += w.length + 1;
        p.append(el);
        if (k < parts.length - 1) p.append(" ");
      });
      lineWords.push(words);
      lineEls.push(p);
      box.append(p);
    }
  } else if (lyrics.plain) {
    // Текст без таймкодов: просто прокручиваемый список.
    box.dataset.style = "list";
    for (const t of lyrics.plain) {
      const p = document.createElement("p");
      p.className = "ln plain" + (t.trim() ? "" : " blank");
      p.textContent = t;
      box.append(p);
    }
  }
}

function note(text: string) {
  const p = document.createElement("p");
  p.className = "note";
  p.textContent = text;
  $("lyrics").dataset.style = prefs.style;
  $("lyrics").append(p);
}

async function loadLyrics() {
  if (!info?.active) {
    lyrics = null;
    lyricsKey = "";
    return buildLyrics();
  }
  if (info.key === lyricsKey) return;
  const key = info.key;
  lyricsKey = key;
  lyrics = null;
  $("lyrics").replaceChildren();
  note("Ищу текст…");
  const found = await getLyrics(info.artist, info.title, info.duration_ms);
  if (lyricsKey !== key) return;
  lyrics = found;
  buildLyrics();
}

function highlight(idx: number) {
  if (idx === lastIdx || !lineEls.length) return;
  lastIdx = idx;
  lineEls.forEach((el, i) => {
    el.classList.toggle("cur", i === idx);
    el.classList.toggle("near", i === idx - 1 || i === idx + 1);
    el.classList.toggle("next", i === idx + 1);
    el.classList.toggle("done", i < idx);
  });
  if (activeLine !== idx) {
    // Прошлая строка возвращается к CSS-состоянию (done), новая заполняется по кадрам.
    for (const w of lineWords[activeLine] ?? []) {
      w.el.style.removeProperty("--p");
      w.el.classList.remove("act");
    }
    activeLine = idx;
  }
  const box = $("lyrics");
  const el = lineEls[Math.max(idx, 0)];
  if (!el || prefs.style === "single" || prefs.style === "subs") return;
  const frac = prefs.style === "list" ? 0.3 : 0.5;
  box.scrollTo({ top: el.offsetTop - box.clientHeight * frac + el.clientHeight / 2, behavior: "smooth" });
}

// Заливка слов: время строки делится между словами пропорционально их длине.
function fillWords(idx: number, posSec: number) {
  const words = lineWords[idx];
  const lines = lyrics?.synced;
  if (!words || !lines || idx < 0) return;
  const start = lines[idx].t;
  const next = lines[idx + 1]?.t ?? start + 4;
  const span = Math.max(0.4, Math.min(next - start, 12) - 0.15);
  const frac = Math.min(1, Math.max(0, (posSec - start) / span));
  for (const w of words) {
    const p = Math.min(1, Math.max(0, (frac - w.from) / (w.to - w.from)));
    w.el.style.setProperty("--p", p.toFixed(3));
    w.el.classList.toggle("act", p > 0 && p < 1);
  }
}

// ---------- прогресс и кадры ----------
function frame() {
  const pos = position();
  const dur = info?.duration_ms ?? 0;
  $("t-now").textContent = fmt(pos);
  $("t-total").textContent = dur > 0 ? fmt(dur) : "—:—";
  ($("seek-fill") as HTMLElement).style.width = dur > 0 ? `${(pos / dur) * 100}%` : "0%";
  if (lyrics?.synced) {
    const idx = currentIndex(lyrics.synced, pos / 1000);
    highlight(idx);
    fillWords(idx, pos / 1000);
  }
  requestAnimationFrame(frame);
}

// ---------- настройки ----------
function applyPrefs() {
  $("styles").querySelectorAll<HTMLElement>("button").forEach((b) => b.classList.toggle("on", b.dataset.style === prefs.style));
  document.documentElement.style.setProperty("--ly-size", `${Math.round(20 * prefs.size)}px`);
  ($("bar-line") as HTMLInputElement).checked = prefs.bar_line;
  $("fx").querySelectorAll<HTMLElement>("button").forEach((b) => b.classList.toggle("on", b.dataset.fx === prefs.fx));
  $("lyrics").dataset.fx = prefs.fx;
  if (lyrics?.synced) $("lyrics").dataset.style = prefs.style;
  lastIdx = -2;
}

function savePrefs(patch: Partial<Prefs>) {
  prefs = { ...prefs, ...patch };
  applyPrefs();
  invoke("media_prefs_set", { patch }).catch((e) => console.error("media_prefs_set:", e));
}

window.addEventListener("DOMContentLoaded", async () => {
  await initTheme();

  $("styles").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("button[data-style]");
    if (b) savePrefs({ style: b.dataset.style as Style });
  });
  $("size-down").addEventListener("click", () => savePrefs({ size: Math.max(0.7, +(prefs.size - 0.1).toFixed(2)) }));
  $("size-up").addEventListener("click", () => savePrefs({ size: Math.min(1.8, +(prefs.size + 0.1).toFixed(2)) }));
  $("bar-line").addEventListener("change", (e) => savePrefs({ bar_line: (e.target as HTMLInputElement).checked }));
  $("fx").addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("button[data-fx]");
    if (b) savePrefs({ fx: b.dataset.fx as Fx });
  });

  const ctl = (action: string) => () => void invoke("media_control", { action }).catch((e) => console.error("media_control:", e));
  $("prev").addEventListener("click", ctl("prev"));
  $("play").addEventListener("click", ctl("play_pause"));
  $("next").addEventListener("click", ctl("next"));
  $("seek").addEventListener("click", (e) => {
    const dur = info?.duration_ms ?? 0;
    if (dur <= 0) return;
    const r = $("seek").getBoundingClientRect();
    const ms = Math.round(Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * dur);
    void invoke("media_control", { action: "seek", ms });
  });

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") void invoke("hide_music");
  });

  await listen<Info>("media", (e) => {
    const prevKey = info?.key;
    info = e.payload;
    infoAt = performance.now();
    paintInfo();
    if (info.key !== prevKey || info.key !== lyricsKey) void loadLyrics();
  });
  await listen<string | null>("media-thumb", (e) => setCover(e.payload));
  await listen<Prefs>("media-prefs", (e) => {
    prefs = e.payload;
    applyPrefs();
  });

  try {
    prefs = await invoke<Prefs>("media_prefs_get");
    const snap = await invoke<Snapshot>("media_snapshot");
    setCover(snap.thumb);
    info = snap.info;
    infoAt = performance.now();
  } catch (e) {
    console.error("media:", e);
  }
  if (prefs.only_soundcloud) savePrefs({ only_soundcloud: false }); // фильтр убран из интерфейса
  if (!prefs.fx) prefs.fx = "sweep";
  applyPrefs();
  paintInfo();
  void loadLyrics();
  requestAnimationFrame(frame);
});
