import { artistKey, dayKey, type StatsData, type TopArtist, type TopTrack } from "@/stats/listeningStats";

// «Итоги года»: everything the stories show, counted from the listening statistics. The
// native build counts the same way (docs/year-recap.md is the one description of both), so a
// change here is a change there. Nothing in this file touches the page or the storage.

/** fewer plays than this say nothing about a year yet: the stories wait */
const MIN_PLAYS = 10;
/** the year is counted from its start when the first day is not later than this */
const EARLY_START = "01-31";
const HOUR_MS = 3_600_000;

export interface RecapSong extends TopTrack {
  /** when it was heard for the very first time (ISO), maybe in an earlier year */
  first: string;
}

export interface YearRecap {
  year: number;
  /** enough was listened to for the stories */
  enough: boolean;
  plays: number;
  ms: number;
  uniqueSongs: number;
  /** all songs of the year, the most played first */
  topSongs: RecapSong[];
  /** all artists of the year, the most played first; the picture is of their most played song */
  artists: TopArtist[];
  activeDays: number;
  /** the longest run of days with music */
  streak: number;
  bestDay: { day: string; ms: number } | null;
  /** listened time by month, January first */
  months: number[];
  /** listened time by day ("2026-11-24") */
  calendar: Record<string, number>;
  /** the first day of the year there is anything about */
  firstDay: string | null;
  /** counting began after January: the first screen says since when */
  lateStart: boolean;
  /** songs heard for the first time this year; null when nothing older is known (all would be new) */
  discoveries: number | null;
}

/** in January people still look back at the year that has just ended */
export function defaultYear(now = new Date()): number {
  return now.getMonth() === 0 ? now.getFullYear() - 1 : now.getFullYear();
}

/** the weeks when Home offers the recap by itself: December and January */
export function isRecapSeason(now = new Date()): boolean {
  return now.getMonth() === 11 || now.getMonth() === 0;
}

const byPlays = (a: { plays: number; ms: number }, b: { plays: number; ms: number }) => b.plays - a.plays || b.ms - a.ms;

function nextDay(day: string): string {
  const [y, m, d] = day.split("-").map(Number);
  return dayKey(new Date(y, m - 1, d + 1));
}

function longestStreak(days: string[]): number {
  let best = 0;
  let run = 0;
  let expected = "";
  for (const day of [...days].sort()) {
    run = day === expected ? run + 1 : 1;
    best = Math.max(best, run);
    expected = nextDay(day);
  }
  return best;
}

export function yearRecap(data: Pick<StatsData, "tracks">, year: number): YearRecap {
  const prefix = `${year}-`;
  const songs: RecapSong[] = [];
  const calendar: Record<string, number> = {};
  const playsByDay: Record<string, number> = {};
  const months = Array.from({ length: 12 }, () => 0);
  let discoveries = 0;
  let knowsEarlier = false;

  for (const record of Object.values(data.tracks)) {
    // the local year, as the days are local too
    const firstYear = new Date(record.first).getFullYear();
    if (firstYear < year) knowsEarlier = true;
    let plays = 0;
    let ms = 0;
    for (const [day, row] of Object.entries(record.days)) {
      if (!day.startsWith(prefix)) continue;
      plays += row.n;
      ms += row.ms;
      calendar[day] = (calendar[day] ?? 0) + row.ms;
      playsByDay[day] = (playsByDay[day] ?? 0) + row.n;
      months[Number(day.slice(5, 7)) - 1] += row.ms;
    }
    if (plays === 0) continue;
    songs.push({ track: record.track, plays, ms, first: record.first });
    if (firstYear === year) discoveries += 1;
  }
  songs.sort(byPlays);

  const artists = new Map<string, TopArtist>();
  for (const song of songs) {
    for (const artist of song.track.artists ?? []) {
      const key = artistKey(artist);
      if (!key) continue;
      const row = artists.get(key) ?? { id: artist.id, name: artist.name.trim(), plays: 0, ms: 0, cover: undefined };
      row.plays += song.plays;
      row.ms += song.ms;
      // songs come most played first, so this is the picture of the artist's favourite one
      row.cover ??= song.track.artwork;
      artists.set(key, row);
    }
  }

  const days = Object.keys(calendar).sort();
  const active = days.filter((day) => playsByDay[day] > 0);
  let bestDay: YearRecap["bestDay"] = null;
  for (const day of days) if (calendar[day] > (bestDay?.ms ?? 0)) bestDay = { day, ms: calendar[day] };
  const plays = songs.reduce((sum, s) => sum + s.plays, 0);
  const firstDay = days[0] ?? null;

  return {
    year,
    enough: plays >= MIN_PLAYS,
    plays,
    ms: days.reduce((sum, day) => sum + calendar[day], 0),
    uniqueSongs: songs.length,
    topSongs: songs,
    artists: [...artists.values()].sort(byPlays),
    activeDays: active.length,
    streak: longestStreak(active),
    bestDay,
    months,
    calendar,
    firstDay,
    lateStart: firstDay !== null && firstDay.slice(5) > EARLY_START,
    discoveries: knowsEarlier ? discoveries : null,
  };
}

export type CharacterId = "repeat" | "fan" | "marathon" | "explorer" | "daily" | "lover";

export interface Character {
  id: CharacterId;
  name: string;
  text: string;
}

/** the numbers the character is chosen by */
export interface CharacterFacts {
  /** share of the plays that went to one song */
  song: number;
  /** share of the plays that went to one artist */
  artist: number;
  /** different songs per play: 1 when nothing was played twice */
  variety: number;
  /** listened time per day with music */
  perDay: number;
}

export function characterFacts(r: Pick<YearRecap, "plays" | "ms" | "uniqueSongs" | "topSongs" | "artists" | "activeDays">): CharacterFacts {
  const plays = Math.max(1, r.plays);
  return {
    song: (r.topSongs[0]?.plays ?? 0) / plays,
    artist: (r.artists[0]?.plays ?? 0) / plays,
    variety: r.uniqueSongs / plays,
    perDay: r.ms / Math.max(1, r.activeDays),
  };
}

/** what kind of listener the year shows: the first rule that fits */
export function character(r: Parameters<typeof characterFacts>[0] & Pick<YearRecap, "streak">): Character {
  const { song, artist, variety, perDay } = characterFacts(r);
  if (song >= 0.12) return { id: "repeat", name: "На репите", text: "Нашли свою песню и не отпускаете" };
  if (artist >= 0.25) return { id: "fan", name: "Преданный фанат", text: "Один исполнитель — и больше никого не нужно" };
  if (perDay >= 3 * HOUR_MS) return { id: "marathon", name: "Марафонец", text: "Музыка у вас не фон, а целый день" };
  if (variety >= 0.6) return { id: "explorer", name: "Исследователь", text: "Почти каждый раз — что-то новое" };
  if (r.streak >= 14) return { id: "daily", name: "Каждый день", text: "Ни дня без музыки" };
  return { id: "lover", name: "Меломан", text: "Всего понемногу и со вкусом" };
}
