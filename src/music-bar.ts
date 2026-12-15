// Музыкальный виджет в баре: обложка, название, кнопки; клик открывает полный плеер с текстом.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Lyrics, currentIndex, getLyrics, getOffset } from "./lyrics";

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
interface Prefs {
  bar_line: boolean;
}

const $ = (id: string) => document.getElementById(id) as HTMLElement;

let info: Info | null = null;
let infoAt = 0;
let prefs: Prefs = { bar_line: false };
let lyrics: Lyrics | null = null;
let lyricsKey = "";
let lastShown = "";

/** Длинный текст прокручивается туда-обратно, короткий стоит на месте. */
function marquee(el: HTMLElement, text: string) {
  if (el.dataset.text === text) return;
  el.dataset.text = text;
  el.textContent = text;
  el.classList.remove("scroll");
  el.style.removeProperty("--shift");
  requestAnimationFrame(() => {
    const box = el.parentElement;
    if (!box) return;
    const over = el.scrollWidth - box.clientWidth;
    if (over > 4) {
      el.style.setProperty("--shift", `-${over + 6}px`);
      el.style.setProperty("--dur", `${Math.max(6, over / 18)}s`);
      el.classList.add("scroll");
    }
  });
}

function setCover(src: string | null) {
  const img = $("m-cover") as HTMLImageElement;
  if (src) {
    img.src = src;
    img.hidden = false;
    $("m-cover-ph").hidden = true;
  } else {
    img.hidden = true;
    img.removeAttribute("src");
    $("m-cover-ph").hidden = false;
  }
}

function currentLine(): string | null {
  if (!prefs.bar_line || !info || !lyrics?.synced) return null;
  const pos = (info.position_ms + (info.playing ? performance.now() - infoAt : 0)) / 1000;
  const i = currentIndex(lyrics.synced, pos - getOffset(info.key));
  return i >= 0 ? lyrics.synced[i].text || "♪" : null;
}

function paint() {
  const root = $("music");
  root.hidden = false; // виджет виден всегда
  if (!info || !info.active || (!info.title && !info.artist)) {
    // Ничего не играет: заглушка, клик по-прежнему открывает плеер.
    root.classList.remove("playing");
    root.classList.add("idle");
    $("m-play").innerHTML = PLAY;
    lastShown = "";
    marquee($("m-title"), "Музыка");
    marquee($("m-sub"), "Ничего не играет");
    $("m-sub").classList.remove("lyric");
    root.title = "Музыка — ничего не играет. Включите песню в SoundCloud";
    return;
  }
  root.classList.remove("idle");
  root.classList.toggle("playing", info.playing);
  $("m-play").innerHTML = info.playing ? PAUSE : PLAY;
  marquee($("m-title"), info.title || info.artist);
  const sub = currentLine() ?? (info.title ? info.artist : "");
  if (sub !== lastShown) {
    lastShown = sub;
    marquee($("m-sub"), sub);
    $("m-sub").classList.toggle("lyric", currentLine() !== null);
  }
  $("music").title = `${info.artist ? info.artist + " — " : ""}${info.title}${info.soundcloud ? " · SoundCloud" : ""}`;
}

const PLAY = '<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>';
const PAUSE = '<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor"><path d="M7 5h4v14H7zM13 5h4v14h-4z"/></svg>';

async function ensureLyrics() {
  if (!prefs.bar_line || !info?.active || info.key === lyricsKey) return;
  const key = info.key;
  lyricsKey = key;
  lyrics = null;
  const found = await getLyrics(info.artist, info.title, info.duration_ms);
  if (lyricsKey === key) lyrics = found;
}

export async function initMusicBar() {
  const root = $("music");

  const apply = (i: Info) => {
    info = i;
    infoAt = performance.now();
    void ensureLyrics();
    paint();
  };

  await listen<Info>("media", (e) => apply(e.payload));
  await listen<string | null>("media-thumb", (e) => setCover(e.payload));
  await listen<Prefs>("media-prefs", (e) => {
    prefs = e.payload;
    lyricsKey = "";
    lastShown = "";
    void ensureLyrics();
    paint();
  });

  try {
    prefs = await invoke<Prefs>("media_prefs_get");
    const snap = await invoke<Snapshot>("media_snapshot");
    setCover(snap.thumb);
    apply(snap.info);
  } catch (e) {
    console.error("media:", e);
  }

  // Строка текста в баре меняется чаще, чем приходят события (раз в секунду).
  setInterval(() => {
    if (prefs.bar_line && info?.playing) paint();
  }, 250);

  const ctl = (action: string) => (e: Event) => {
    e.stopPropagation();
    invoke("media_control", { action }).catch((err) => console.error("media_control:", err));
  };
  $("m-prev").addEventListener("click", ctl("prev"));
  $("m-play").addEventListener("click", ctl("play_pause"));
  $("m-next").addEventListener("click", ctl("next"));
  $("m-open").addEventListener("click", () => {
    const r = root.getBoundingClientRect();
    const left = Math.round((window.screenX + r.left) * window.devicePixelRatio);
    invoke("toggle_music", { leftX: left }).catch((e) => console.error("music popup:", e));
  });
}
