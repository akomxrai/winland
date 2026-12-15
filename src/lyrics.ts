// Тексты песен: LRCLIB (https://lrclib.net) — бесплатно, без ключа, есть синхронизированные (LRC) тексты.

export interface Line {
  t: number; // секунды от начала трека
  text: string;
}
export interface Lyrics {
  synced: Line[] | null;
  plain: string[] | null;
}

interface LrcLibItem {
  syncedLyrics?: string | null;
  plainLyrics?: string | null;
  instrumental?: boolean;
  duration?: number;
}

const cache = new Map<string, Promise<Lyrics | null>>();

/** Убираем «(Official Video)», «[Lyrics]», «feat. …» и прочий мусор, мешающий поиску. */
function clean(s: string): string {
  return s
    .replace(/[(\[][^)\]]*(official|lyric|video|audio|visuali[sz]er|remaster|prod\.?|free|download|hd|4k)[^)\]]*[)\]]/gi, "")
    .replace(/\s+(ft\.?|feat\.?)\s+.*/i, "")
    .replace(/\s{2,}/g, " ")
    .trim();
}

export function parseLrc(text: string): Line[] {
  const out: Line[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const stamps = [...raw.matchAll(/\[(\d+):(\d+(?:\.\d+)?)\]/g)];
    if (!stamps.length) continue;
    const body = raw.replace(/\[[^\]]*\]/g, "").trim();
    for (const m of stamps) out.push({ t: Number(m[1]) * 60 + Number(m[2]), text: body });
  }
  return out.sort((a, b) => a.t - b.t);
}

function toLyrics(item: LrcLibItem | undefined): Lyrics | null {
  if (!item || item.instrumental) return null;
  const synced = item.syncedLyrics ? parseLrc(item.syncedLyrics) : null;
  const plain = item.plainLyrics ? item.plainLyrics.split(/\r?\n/) : null;
  if (synced?.length) return { synced, plain };
  if (plain?.some((l) => l.trim())) return { synced: null, plain };
  return null;
}

async function api(path: string, params: Record<string, string>): Promise<unknown | null> {
  const res = await fetch(`https://lrclib.net/api/${path}?${new URLSearchParams(params)}`);
  if (!res.ok) return null;
  return res.json();
}

/** Выбирает версию текста, ближайшую по длительности: чужая версия (другой микс) даёт сдвиг тайм-кодов. */
function pickBest(list: LrcLibItem[] | null | undefined, durationSec: number): LrcLibItem | undefined {
  if (!list?.length) return undefined;
  const dist = (i: LrcLibItem) => (durationSec > 0 && typeof i.duration === "number" ? Math.abs(i.duration - durationSec) : 0);
  const byDist = (a: LrcLibItem, b: LrcLibItem) => dist(a) - dist(b);
  const synced = list.filter((i) => i.syncedLyrics).sort(byDist);
  if (synced.length && (durationSec <= 0 || dist(synced[0]) <= 6)) return synced[0];
  return list.filter((i) => i.plainLyrics).sort(byDist)[0] ?? synced[0];
}

async function lookup(artist: string, title: string, durationSec: number): Promise<Lyrics | null> {
  // На SoundCloud название часто «Исполнитель - Трек», а в artist — имя загрузившего.
  const candidates: Array<[string, string]> = [];
  const dash = title.split(/\s[-–—]\s/);
  if (dash.length >= 2) candidates.push([clean(dash[0]), clean(dash.slice(1).join(" - "))]);
  candidates.push([clean(artist), clean(title)]);

  for (const [a, t] of candidates) {
    if (!a || !t) continue;
    const params: Record<string, string> = { artist_name: a, track_name: t };
    if (durationSec > 0) params.duration = String(Math.round(durationSec));
    try {
      const hit = toLyrics((await api("get", params)) as LrcLibItem | undefined);
      if (hit) return hit;
    } catch {
      /* нет сети — пробуем дальше */
    }
  }
  for (const [a, t] of candidates) {
    try {
      const list = (await api("search", { q: `${a} ${t}`.trim() })) as LrcLibItem[] | null;
      const hit = toLyrics(pickBest(list, durationSec));
      if (hit) return hit;
    } catch {
      /* ignore */
    }
  }
  return null;
}

/** Текст песни с кэшем; `null` — не найден. */
export function getLyrics(artist: string, title: string, durationMs: number): Promise<Lyrics | null> {
  const key = `${artist}|${title}|${Math.round(durationMs / 1000)}`.toLowerCase();
  let p = cache.get(key);
  if (!p) {
    p = lookup(artist, title, durationMs / 1000);
    cache.set(key, p);
    // Неудачу не запоминаем навсегда (могла быть сеть).
    void p.then((r) => {
      if (!r) setTimeout(() => cache.delete(key), 60_000);
    });
  }
  return p;
}

/** Индекс строки, которая сейчас звучит (−1 — ещё до первой). */
export function currentIndex(lines: Line[], posSec: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].t <= posSec + 0.15) {
      ans = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  return ans;
}

// ---------- сдвиг текста относительно звука (на каждый трек отдельно) ----------
const OFFSETS_KEY = "music.lyricOffsets";
let offsets: Record<string, number> | null = null;

function loadOffsets(): Record<string, number> {
  if (!offsets) {
    try {
      offsets = JSON.parse(localStorage.getItem(OFFSETS_KEY) ?? "{}") as Record<string, number>;
    } catch {
      offsets = {};
    }
  }
  return offsets;
}
window.addEventListener("storage", (e) => {
  if (e.key === OFFSETS_KEY) offsets = null; // другое окно поменяло сдвиг
});

/** Сдвиг текста в секундах: положительный — текст позже звука, отрицательный — раньше. */
export function getOffset(key: string): number {
  const v = loadOffsets()[key];
  return typeof v === "number" && Number.isFinite(v) ? v : 0;
}

export function setOffset(key: string, seconds: number) {
  const all = loadOffsets();
  const v = Math.max(-10, Math.min(10, Math.round(seconds * 100) / 100));
  if (v === 0) delete all[key];
  else all[key] = v;
  const keys = Object.keys(all);
  for (const k of keys.slice(0, Math.max(0, keys.length - 200))) delete all[k];
  try {
    localStorage.setItem(OFFSETS_KEY, JSON.stringify(all));
  } catch {
    /* ignore */
  }
}
