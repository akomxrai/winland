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
      const best = list?.find((i) => i.syncedLyrics) ?? list?.find((i) => i.plainLyrics);
      const hit = toLyrics(best);
      if (hit) return hit;
    } catch {
      /* ignore */
    }
  }
  return null;
}

/** Текст песни с кэшем; `null` — не найден. */
export function getLyrics(artist: string, title: string, durationMs: number): Promise<Lyrics | null> {
  const key = `${artist}|${title}`.toLowerCase();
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
