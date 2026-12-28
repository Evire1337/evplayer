// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Track } from "@/types";

const sources = vi.hoisted(() => ({ asked: [] as string[], dead: false }));
vi.mock("./streams", () => ({
  streamCandidates: async function* (track: Track) {
    sources.asked.push(track.id);
    if (!sources.dead) yield { url: `https://x/${track.id}/${sources.asked.length}`, hls: false };
  },
  resolveStream: vi.fn(async () => Promise.reject(new Error("none"))),
}));

const song = (id: string): Track => ({ id, title: id, artists: [{ name: "a" }], durationMs: 200_000, source: "youtube" }) as unknown as Track;

const { player } = await import("./engine");
const { usePlayer } = await import("./store");
const { useSettings } = await import("@/settings/store");
const state = () => usePlayer.getState();
const breakOff = () => player.audio.dispatchEvent(new Event("error"));
const at = (seconds: number) => {
  player.audio.currentTime = seconds;
  player.audio.dispatchEvent(new Event("timeupdate"));
};

describe("a song that broke off in the middle", () => {
  beforeEach(async () => {
    vi.useFakeTimers();
    const media = HTMLMediaElement.prototype;
    vi.spyOn(media, "load").mockImplementation(() => {});
    vi.spyOn(media, "pause").mockImplementation(function (this: HTMLMediaElement) {
      this.dispatchEvent(new Event("pause"));
    });
    vi.spyOn(media, "play").mockImplementation(async function (this: HTMLMediaElement) {
      this.dispatchEvent(new Event("playing"));
    });
    sources.asked = [];
    sources.dead = false;
    useSettings.setState({ autoplay: false });
    usePlayer.setState({ repeat: "off", shuffle: false });
    await player.playQueue([song("one"), song("two")], 0, null);
    at(120);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("goes on from there, not from its beginning", async () => {
    breakOff();
    expect(state()).toMatchObject({ index: 0, status: "loading", positionMs: 120_000 });
    await vi.advanceTimersByTimeAsync(0);
    expect(state()).toMatchObject({ index: 0, status: "playing", positionMs: 120_000 });
    expect(player.audio.currentTime).toBe(120);
    expect(sources.asked).toEqual(["one", "one"]);
  });

  it("starts where it was dragged to meanwhile", async () => {
    breakOff();
    player.seek(60_000);
    await vi.advanceTimersByTimeAsync(0);
    expect(player.audio.currentTime).toBe(60);
  });

  it("stays paused, and keeps its place", async () => {
    player.toggle();
    expect(state().status).toBe("paused");
    breakOff();
    await vi.advanceTimersByTimeAsync(20_000);
    expect(state()).toMatchObject({ index: 0, status: "idle", positionMs: 120_000 });
    player.toggle();
    await vi.advanceTimersByTimeAsync(0);
    expect(state().status).toBe("playing");
    expect(player.audio.currentTime).toBe(120);
  });

  it("does not start by itself once pause was pressed", async () => {
    sources.dead = true;
    breakOff();
    await vi.advanceTimersByTimeAsync(500);
    player.toggle();
    sources.dead = false;
    await vi.advanceTimersByTimeAsync(20_000);
    expect(state()).toMatchObject({ index: 0, status: "idle", positionMs: 120_000 });
  });

  it("plays a song pressed twice while it loads", async () => {
    const list = [song("three"), song("four")];
    player.playFrom(list, 0);
    expect(state().status).toBe("loading");
    player.playFrom(list, 0);
    player.toggle();
    await vi.advanceTimersByTimeAsync(0);
    expect(state()).toMatchObject({ index: 0, status: "playing" });
    // and one being taken up
    at(50);
    breakOff();
    player.playFrom(list, 0);
    await vi.advanceTimersByTimeAsync(0);
    expect(state()).toMatchObject({ index: 0, status: "playing", positionMs: 50_000 });
  });

  it("waits for a network away for a moment", async () => {
    sources.dead = true;
    breakOff();
    await vi.advanceTimersByTimeAsync(1_000);
    sources.dead = false;
    await vi.advanceTimersByTimeAsync(1_500);
    expect(state()).toMatchObject({ index: 0, status: "playing", positionMs: 120_000 });
  });

  it("gives way to the next one when it keeps breaking there", async () => {
    for (let i = 0; i < 4; i++) {
      breakOff();
      await vi.advanceTimersByTimeAsync(0);
    }
    await vi.advanceTimersByTimeAsync(1_000);
    expect(state()).toMatchObject({ index: 1, status: "playing" });
    expect(sources.asked).toEqual(["one", "one", "one", "one", "two"]);
  });

  it("is over when that was its very end", async () => {
    at(198);
    breakOff();
    await vi.advanceTimersByTimeAsync(0);
    expect(state()).toMatchObject({ index: 1, status: "playing" });
  });
});
