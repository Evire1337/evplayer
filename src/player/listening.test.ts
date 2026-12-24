import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Track } from "@/types";

const recordListen = vi.fn();
const push = vi.fn();
vi.mock("@/stats/listeningStats", () => ({ recordListen }));
vi.mock("@/stats/history", () => ({ HISTORY_AFTER_MS: 5000, useHistory: { getState: () => ({ push }) } }));
vi.mock("@/settings/store", () => ({ keeps: () => true }));
vi.mock("@/services/lastfm", () => ({ Listen: class { heard() {} } }));
const { Listening } = await import("./listening");

const track: Track = { id: "a", source: "soundcloud", title: "Song", artists: [{ id: "u", name: "Artist" }], durationMs: 200_000 };
const play = (l: InstanceType<typeof Listening>, from: number, to: number) => {
  for (let ms = from; ms <= to; ms += 250) l.heard(ms, true, 200_000);
};

describe("what counts as heard", () => {
  beforeEach(() => vi.clearAllMocks());

  it("counts a song once it was heard long enough, and all of it when it is over", () => {
    const l = new Listening();
    l.start(track);
    play(l, 0, 4000);
    expect(push).not.toHaveBeenCalled();
    play(l, 4250, 9000);
    expect(push).toHaveBeenCalledTimes(1);
    l.finish();
    expect(recordListen).toHaveBeenLastCalledWith(track, expect.any(String), 9000);
  });

  it("does not count what was skipped over", () => {
    const l = new Listening();
    l.start(track);
    play(l, 0, 1000);
    l.jumped(100_000);
    play(l, 100_000, 101_000);
    l.heard(150_000, true, 200_000);
    l.finish();
    expect(recordListen).not.toHaveBeenCalled();
  });

  it("names the playlist only for its own songs", () => {
    const l = new Listening();
    l.source = { kind: "playlist", id: "p" } as never;
    l.start(track);
    play(l, 0, 6000);
    expect(push).toHaveBeenLastCalledWith(track, undefined, null);
    l.sourceIds = new Set(["a"]);
    l.start(track);
    play(l, 0, 6000);
    expect(push).toHaveBeenLastCalledWith(track, undefined, l.source);
  });
});
