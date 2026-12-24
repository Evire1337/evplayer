// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import { useSettings } from "./store";

const KEY = "evplayer.settings.v1";

describe("settings saved by an earlier version", () => {
  beforeEach(() => localStorage.clear());

  it("load without the removed mixer and splitter, and keep everything else", async () => {
    const saved = {
      crossfade: 7,
      shortcuts: { "app.search": "Ctrl+K" },
      yandexAccount: { login: "me", name: "Me", playlists: 2 },
      mixVoice: 0,
      mixBass: 1.5,
      mixWidth: 0,
      mixMuted: ["bass"],
      mixSolo: "voice",
      stemsOn: true,
      stemsCacheMb: 5000,
      stemFaders: { vocals: 0, drums: 1, bass: 1, other: 1 },
      stemMuted: ["drums"],
      stemSolo: "vocals",
      stemPresets: [{ id: "1", name: "Mine" }],
    };
    localStorage.setItem(KEY, JSON.stringify({ state: saved, version: 1 }));
    await useSettings.persist.rehydrate();
    const s = useSettings.getState();
    expect(s).toMatchObject({ crossfade: 7, shortcuts: { "app.search": "Ctrl+K" }, yandexAccount: { login: "me" }, autoplay: true });
    // the next save drops them from the storage too
    s.set({ autoplay: false });
    const stored = JSON.parse(localStorage.getItem(KEY)!) as { state: Record<string, unknown>; version: number };
    expect(stored.version).toBe(1);
    expect(stored.state.crossfade).toBe(7);
    expect(Object.keys(stored.state).filter((k) => /^(mix|stem)/.test(k))).toEqual([]);
  });
});
