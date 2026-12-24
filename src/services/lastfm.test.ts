import { afterEach, describe, expect, it, vi } from "vitest";
import checks from "../../shared/checks/scrobble.json";
import type { Track } from "@/types";
import { Listen, scrobbleAfterMs } from "./lastfm";

const track: Track = { id: "a", source: "soundcloud", title: "Кино - Группа крови", artists: [{ id: "u", name: "uploader" }], durationMs: 200_000 };

describe("Last.fm", () => {
  afterEach(() => vi.unstubAllGlobals());

  // the same numbers as the native build's (shared/src/lastfm.rs)
  it.each(checks.after as [number, number | null][])("a song of %d ms counts after %s", (duration, after) => expect(scrobbleAfterMs(duration)).toBe(after));

  it("shows a song once it plays and counts it once, by the artist in its title", () => {
    const lastfm = { playing: vi.fn(async () => undefined), heard: vi.fn(async () => undefined) };
    vi.stubGlobal("window", { evplayer: { lastfm } });
    const listen = new Listen();
    for (let ms = 0; ms <= 150_000; ms += 250) listen.heard(track, ms, 200_000);
    const song = { artist: "Кино", title: "Группа крови", durationMs: 200_000 };
    expect(lastfm.playing.mock.calls).toEqual([[song]]);
    expect(lastfm.heard).toHaveBeenCalledTimes(1);
    expect(lastfm.heard).toHaveBeenCalledWith(song, expect.any(Number));
  });
});
