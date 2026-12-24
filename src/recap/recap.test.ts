// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import checks from "../../shared/checks/recap.json";
import type { TrackStatsRecord } from "@/stats/listeningStats";
import { musicOf, startMs } from "./music";
import { character, characterFacts, defaultYear, isRecapSeason, yearRecap, type YearRecap } from "./recap";

const MIN = 60_000;

function record(id: string, days: Record<string, [number, number]>, extra: { artist?: string; artistId?: string; first?: string } = {}): TrackStatsRecord {
  const keys = Object.keys(days).sort();
  return {
    track: { id, source: "soundcloud", title: id, artists: [{ id: extra.artistId ?? "unknown", name: extra.artist ?? "Кто-то" }], durationMs: 200_000, artwork: `${id}.jpg` },
    days: Object.fromEntries(Object.entries(days).map(([day, [n, min]]) => [day, { n, ms: min * MIN }])),
    old: { n: 100, ms: 100 * MIN },
    first: extra.first ?? `${keys[0]}T12:00:00`,
    last: `${keys[keys.length - 1]}T12:00:00`,
  };
}

const recap = (records: TrackStatsRecord[], year = 2026) => yearRecap({ tracks: Object.fromEntries(records.map((r) => [r.track.id, r])) }, year);

describe("the year on the screen", () => {
  it("is the one that has just ended in January, the current one after", () => {
    expect(defaultYear(new Date(2027, 0, 1))).toBe(2026);
    expect(defaultYear(new Date(2027, 0, 31, 23, 59))).toBe(2026);
    expect(defaultYear(new Date(2027, 1, 1))).toBe(2027);
    expect(defaultYear(new Date(2026, 11, 31))).toBe(2026);
  });

  it("is offered on Home from December 1 to January 31", () => {
    expect(isRecapSeason(new Date(2026, 10, 30, 23, 59))).toBe(false);
    expect(isRecapSeason(new Date(2026, 11, 1))).toBe(true);
    expect(isRecapSeason(new Date(2027, 0, 31))).toBe(true);
    expect(isRecapSeason(new Date(2027, 1, 1))).toBe(false);
  });
});

describe("counting a year", () => {
  it("takes only the days of that year, and never the folded old total", () => {
    const r = recap([record("a", { "2025-12-31": [5, 50], "2026-01-01": [2, 6], "2026-12-31": [1, 3], "2027-01-01": [7, 70] })]);
    expect(r.plays).toBe(3);
    expect(r.ms).toBe(9 * MIN);
    expect(r.months[0]).toBe(6 * MIN);
    expect(r.months[11]).toBe(3 * MIN);
    expect(r.calendar).toEqual({ "2026-01-01": 6 * MIN, "2026-12-31": 3 * MIN });
  });

  it("orders songs by plays, then by listened time, and drops the ones not played that year", () => {
    const r = recap([
      record("few", { "2026-03-01": [2, 50] }),
      record("same-short", { "2026-03-01": [4, 5] }),
      record("same-long", { "2026-03-01": [4, 9] }),
      record("last-year", { "2025-03-01": [40, 90] }),
    ]);
    expect(r.topSongs.map((s) => s.track.id)).toEqual(["same-long", "same-short", "few"]);
    expect(r.uniqueSongs).toBe(3);
  });

  it("counts every artist of a song, joins the nameless ids by name and skips unknown ones", () => {
    const both = record("both", { "2026-03-01": [3, 9] });
    both.track.artists = [{ id: "scu:1", name: "Metaroom" }, { id: "scu:2", name: "Alexandria" }];
    const r = recap([
      both,
      record("own", { "2026-03-02": [5, 10] }, { artistId: "scu:2", artist: "Alexandria" }),
      record("file1", { "2026-03-02": [1, 1] }, { artist: "Земфира" }),
      record("file2", { "2026-03-02": [1, 1] }, { artist: " земфира " }),
      record("empty", { "2026-03-02": [9, 1] }, { artist: "Unknown Artist" }),
      record("blank", { "2026-03-02": [9, 1] }, { artist: "  " }),
    ]);
    expect(r.artists.map((a) => [a.name, a.plays])).toEqual([["Alexandria", 8], ["Metaroom", 3], ["Земфира", 2]]);
    // the picture is of the most played song
    expect(r.artists[0].cover).toBe("own.jpg");
  });

  it("finds the longest run of days, over the end of a month and a leap-year February too", () => {
    expect(recap([record("a", { "2026-01-30": [1, 1], "2026-01-31": [1, 1], "2026-02-01": [1, 1], "2026-02-03": [1, 1] })]).streak).toBe(3);
    expect(recap([record("a", { "2028-02-28": [1, 1], "2028-02-29": [1, 1], "2028-03-01": [1, 1] })], 2028).streak).toBe(3);
    expect(recap([]).streak).toBe(0);
  });

  it("does not take a day that only finished a song from the evening before for a day with music", () => {
    const r = recap([record("a", { "2026-05-01": [1, 3], "2026-05-02": [0, 2] })]);
    expect(r.activeDays).toBe(1);
    expect(r.ms).toBe(5 * MIN);
  });

  it("names the day with the most music, all songs together", () => {
    const r = recap([record("a", { "2026-05-01": [1, 30], "2026-05-02": [9, 20] }), record("b", { "2026-05-02": [1, 15] })]);
    expect(r.bestDay).toEqual({ day: "2026-05-02", ms: 35 * MIN });
    expect(recap([]).bestDay).toBeNull();
  });

  it("says since when it counts only when that was after January", () => {
    expect(recap([record("a", { "2026-01-31": [1, 1] })]).lateStart).toBe(false);
    const late = recap([record("a", { "2026-11-24": [1, 1] })]);
    expect(late.firstDay).toBe("2026-11-24");
    expect(late.lateStart).toBe(true);
  });

  it("counts discoveries only when something older is known", () => {
    const fresh = record("new", { "2026-05-01": [1, 3] });
    expect(recap([fresh]).discoveries).toBeNull();
    const old = record("old", { "2026-05-01": [1, 3] }, { first: "2025-06-01T12:00:00" });
    expect(recap([fresh, old]).discoveries).toBe(1);
  });

  it("waits for ten plays", () => {
    expect(recap([record("a", { "2026-05-01": [9, 30] })]).enough).toBe(false);
    expect(recap([record("a", { "2026-05-01": [10, 30] })]).enough).toBe(true);
    expect(recap([]).enough).toBe(false);
  });
});

describe("the character", () => {
  // nothing stands out: 100 plays of 40 songs, an hour a day
  const plain = { plays: 100, uniqueSongs: 40, activeDays: 20, ms: 20 * 60 * MIN, streak: 3, topSongs: [{ plays: 11 }], artists: [{ plays: 24 }] } as unknown as YearRecap;
  const who = (patch: Record<string, unknown>) => character({ ...plain, ...patch } as YearRecap).name;

  it("is the first rule that fits, from its exact threshold", () => {
    expect(who({})).toBe("Меломан");
    expect(who({ streak: 14 })).toBe("Каждый день");
    expect(who({ streak: 14, uniqueSongs: 60 })).toBe("Исследователь");
    expect(who({ uniqueSongs: 60, ms: 20 * 180 * MIN })).toBe("Марафонец");
    expect(who({ ms: 20 * 180 * MIN, artists: [{ plays: 25 }] })).toBe("Преданный фанат");
    expect(who({ artists: [{ plays: 25 }], topSongs: [{ plays: 12 }] })).toBe("На репите");
  });

  it("survives a year with nothing in it", () => {
    expect(characterFacts(recap([]))).toEqual({ song: 0, artist: 0, variety: 0, perDay: 0 });
  });
});

// what the native build's test runs too (native/src/recap.rs): both must tell the same year
describe("the checks both builds share", () => {
  const SCREEN_IDS = ["intro", "time", "songs", "song", "top-songs", "artist", "top-artists", "calendar", "character", "card"];
  const known = (r: YearRecap): Record<string, unknown> => ({
    plays: r.plays,
    minutes: r.ms / MIN,
    songs: r.topSongs.map((s) => s.track.id),
    artists: r.artists.map((a) => [a.name, a.plays]),
    discoveries: r.discoveries,
    activeDays: r.activeDays,
    streak: r.streak,
    bestDay: r.bestDay && [r.bestDay.day, r.bestDay.ms / MIN],
    enough: r.enough,
    firstDay: r.firstDay,
    lateStart: r.lateStart,
    character: character(r).name,
    music: SCREEN_IDS.map((id) => musicOf(r, id)?.id ?? "-").join(""),
  });

  it.each(checks.cases)("$name", (c) => {
    const records = c.tracks.map((t) => {
      const r = record(t.id, t.days as unknown as Record<string, [number, number]>, { first: `${t.first}T12:00:00` });
      r.track.artists = t.artists.map(([id, name]) => ({ id, name }));
      return r;
    });
    const all = known(recap(records, c.year));
    expect(Object.fromEntries(Object.keys(c.expect).map((k) => [k, all[k]]))).toEqual(c.expect);
  });
});

it("the recap's music starts from the middle of a song, a short one from its beginning", () => {
  expect(startMs(200_000)).toBe(70_000);
  expect(startMs(30_000)).toBe(0);
});
