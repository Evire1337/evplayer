import { describe, expect, it } from "vitest";
import checks from "../../shared/checks/match.json";
import { bestMatch, copyOrder, isOriginal, isSameRecording, searchQueryFor, simplify, versionTags } from "./match";
import type { Track } from "@/types";

// The cases are in shared/checks/match.json: the native build runs the same ones, so a rule
// changed in one build and forgotten in the other shows here.

interface Song { title: string; artist: string; ms: number; id?: string; source?: string; preview?: boolean; explicit?: boolean }

const track = (s: Song): Track => ({
  id: s.id ?? s.title, source: (s.source ?? "soundcloud") as Track["source"], title: s.title, artists: [{ id: s.artist, name: s.artist }], durationMs: s.ms, preview: s.preview, explicit: s.explicit,
});
const strings = (rows: unknown) => rows as string[][];

describe("which recordings are the same", () => {
  it.each(strings(checks.simplify))("cleans %s", (title, clean) => expect(simplify(title)).toBe(clean));
  it.each(strings(checks.query))("asks for %s by %s", (title, artist, query) => expect(searchQueryFor(track({ title, artist, ms: 1 }))).toBe(query));
  it.each(checks.versions as [string, string[]][])("sees what version %s is", (title, tags) => expect([...versionTags(title)].sort()).toEqual(tags));
  it.each(checks.same)("same recording: $name", (c) => expect(isSameRecording(track(c.wanted), track(c.candidate), { anyArtist: c.anyArtist })).toBe(c.expect));
  it.each(checks.original)("the original: $name", (c) => expect(isOriginal(track(c.wanted), track(c.candidate))).toBe(c.expect));
  it.each(checks.pick)("picks: $name", (c) => {
    const options = c as typeof c & { requireArtist?: boolean; playable?: boolean };
    expect(bestMatch(track(c.wanted), c.candidates.map(track), c.threshold, options)?.id ?? null).toBe(c.expect);
  });
  it.each(checks.order)("orders: $name", (c) => {
    const wanted = track(c.wanted);
    for (const list of [c.candidates, [...c.candidates].reverse()]) expect(list.map(track).sort((a, b) => copyOrder(wanted, a, b)).map((t) => t.id)).toEqual(c.expect);
  });
});
