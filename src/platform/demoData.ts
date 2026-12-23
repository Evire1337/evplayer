import type { TrackStatsRecord } from "@/stats/listeningStats";
import type { Track } from "@/types";

// Sample data for looking at the whole design in a browser without a library of your own:
// open http://localhost:5173/?demo (once; `?demo=reset` fills it again). Pictures are drawn
// here, so nothing is fetched. Development only (platform/web.ts); a real install never has it.

const NAMES: Array<[string, string, number]> = [
  ["Metaroom", "EMBRYOGLYPH", 214],
  ["Madatracker", "Alexandria", 187],
  ["Земфира", "Хочешь?", 183],
  ["Playboi Carti", "Magnolia", 182],
  ["Mac DeMarco", "Chamber of Reflection", 232],
  ["Radiohead", "Everything In Its Right Place", 251],
  ["Макс Корж", "Жить в кайф", 175],
  ["The Weeknd", "Blinding Lights", 202],
  ["Boards of Canada", "Roygbiv", 150],
  ["Очень длинное имя исполнителя и ещё немного", "Очень длинное название песни, которое не помещается в одну строку списка", 305],
  ["Lana Del Rey", "Summertime Sadness", 265],
  ["Kendrick Lamar", "Not Like Us", 275],
  ["Daft Punk", "Veridis Quo", 345],
  ["Billie Eilish", "bad guy", 194],
];

const cover = (seed: number): string => {
  const hue = (seed * 47) % 360;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="400"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue},70%,55%)"/><stop offset="1" stop-color="hsl(${(hue + 70) % 360},75%,25%)"/></linearGradient></defs><rect width="400" height="400" fill="url(#g)"/><circle cx="${120 + (seed % 5) * 40}" cy="${140 + (seed % 3) * 50}" r="${70 + (seed % 4) * 15}" fill="hsla(${(hue + 160) % 360},80%,70%,0.35)"/></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
};

export const demoTracks: Track[] = NAMES.map(([artist, title, seconds], i) => ({
  id: `sc:${9_000_000 + i}`,
  source: "soundcloud",
  title,
  artists: [{ id: `scu:${i}`, name: artist }],
  durationMs: seconds * 1000,
  artwork: cover(i + 1),
  permalink: `https://soundcloud.com/demo/track-${i}`,
}));

const WORDS = ["Полночь", "Neon", "Окна", "Slow Motion", "Дождь", "Static", "Электричка", "Paper Planes", "Север", "Afterglow", "Маяк", "Velvet"];

/** more songs, only in the statistics: a year has more of them than a library page needs */
const moreTracks: Track[] = Array.from({ length: 84 }, (_, i) => ({
  id: `sc:${9_100_000 + i}`,
  source: "soundcloud",
  title: `${WORDS[i % WORDS.length]}${i >= WORDS.length ? ` ${Math.floor(i / WORDS.length) + 1}` : ""}`,
  artists: [i % 3 ? { id: `scu:extra${i % 37}`, name: `${WORDS[(i * 5) % WORDS.length]} ${["Club", "Quartet", "FM"][i % 3]}` } : { id: `scu:${i % NAMES.length}`, name: NAMES[i % NAMES.length][0] }],
  durationMs: (150 + ((i * 37) % 160)) * 1000,
  artwork: cover(i + 20),
}));

/** thirteen months of listening, into last year (the same plays on every run), so the statistics and «Итоги года» are full */
function demoStats(now = new Date()): { version: 1; seeded: true; tracks: Record<string, TrackStatsRecord> } {
  let seed = 7;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const all = [...demoTracks, ...moreTracks];
  const tracks: Record<string, TrackStatsRecord> = {};
  for (let back = 390; back >= 0; back--) {
    const date = new Date(now.getFullYear(), now.getMonth(), now.getDate() - back, 18);
    // quiet days, and seasons: more music in spring and in autumn
    if (random() < 0.13) continue;
    const plays = Math.round((6 + random() * 22) * (1 + 0.45 * Math.sin((date.getMonth() / 12) * Math.PI * 4)));
    for (let p = 0; p < plays; p++) {
      // a few favourites are played far more often than the rest; new songs come in over the year
      const known = Math.min(all.length, 40 + Math.round((390 - back) / 6));
      const track = all[Math.floor(random() ** 2.1 * known)];
      const iso = date.toISOString();
      const record = (tracks[track.id] ??= { track, days: {}, old: { n: 0, ms: 0 }, first: iso, last: iso });
      const key = `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
      const row = (record.days[key] ??= { n: 0, ms: 0 });
      row.n += 1;
      row.ms += Math.round(track.durationMs * (0.6 + random() * 0.4));
      record.last = iso;
    }
  }
  return { version: 1, seeded: true, tracks };
}

const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();

const PLAYLISTS: Array<[string, number[]]> = [
  ["Любимое", [0, 1, 2, 3, 4, 5]],
  ["Для дороги", [6, 7, 8, 9]],
  ["Очень длинное название плейлиста, которое точно не поместится в одну строку карточки", [10, 11, 12]],
  ["Phonk", [3, 13]],
  ["Утро", [4, 5, 8]],
  ["Пустой", []],
];

export function demoStorage(): Record<string, unknown> {
  const playlists = PLAYLISTS.map(([title, ids], p) => ({
    id: `pl_demo${p}`,
    title,
    createdAt: ago(60 * 24 * (p + 1)),
    updatedAt: ago(60 * (p + 1)),
    items: ids.map((i, n) => ({ id: `it_${p}_${n}`, track: demoTracks[i], addedAt: ago(30 * (n + 1)) })),
  }));
  return {
    "evplayer.library.v1": { state: { likes: demoTracks.slice(0, 9).map((track, i) => ({ track, addedAt: ago(10 * (i + 1)) })), playlists }, version: 0 },
    "evplayer.history.v1": {
      state: {
        entries: demoTracks.map((track, i) => ({ track, playedAt: ago(5 + i * 9), ...(i % 3 === 0 ? { from: "playlist:pl_demo0" } : {}) })),
        sources: [0, 1, 2].map((p) => ({ source: { page: "playlist", id: `pl_demo${p}` }, playedAt: ago(20 + p * 40) })),
      },
      version: 0,
    },
    "evplayer.stats.v1": demoStats(),
  };
}

/** fills the storage when the address says `?demo` (and it is empty, or says `?demo=reset`) */
export function seedDemo(): void {
  try {
    const flag = new URLSearchParams(location.search).get("demo");
    if (flag === null) return;
    const reset = flag === "reset";
    for (const [key, value] of Object.entries(demoStorage())) {
      if (reset || localStorage.getItem(key) === null) localStorage.setItem(key, JSON.stringify(value));
    }
  } catch {
    // no storage: the page simply starts empty
  }
}
