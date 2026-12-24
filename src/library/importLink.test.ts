// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { importFromLink, linkKind } from "./importLink";
import { useLibrary } from "./store";

describe("linkKind", () => {
  it("recognises service links", () => {
    expect(linkKind("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=1")).toBe("spotify");
    expect(linkKind("https://music.youtube.com/playlist?list=PL123")).toBe("youtube");
    expect(linkKind("https://youtu.be/abc")).toBe("youtube");
    expect(linkKind("https://soundcloud.com/a/sets/b")).toBe("soundcloud");
    expect(linkKind("https://www.deezer.com/en/playlist/908622995")).toBe("deezer");
    expect(linkKind("EVP2.abc")).toBe("code");
    expect(linkKind("https://music.yandex.ru/users/x/playlists/3")).toBe("yandex");
    expect(linkKind("daft punk")).toBeNull();
    expect(linkKind("https://example.com/x")).toBeNull();
  });
});

import { parseCounts } from "./importProgress";
import { decodePlaylistCode, encodePlaylistCode } from "./playlistCode";

describe("import progress", () => {
  it("reads the counts out of a step", () => {
    expect(parseCounts("Ищу песни: 12 из 80 (найдено 10)")).toEqual({ done: 12, total: 80, found: 10 });
    expect(parseCounts("Читаю ссылку…")).toEqual({ done: null, total: null, found: null });
  });

  it("a friend's likes become a playlist of their own and leave your likes alone", async () => {
    const t = { id: "sc:1", source: "soundcloud" as const, title: "A", artists: [], durationMs: 1 };
    const code = await encodePlaylistCode({ title: "Понравившиеся", likes: true, tracks: [t] });
    // no mark: an older version would put the songs straight into the likes
    expect((await decodePlaylistCode(code)).likes).toBeUndefined();
    useLibrary.setState({ likes: [], playlists: [] });
    await importFromLink(code);
    expect(useLibrary.getState().likes).toEqual([]);
    expect(useLibrary.getState().playlists.map((p) => [p.title, p.items.length])).toEqual([["Лайки друга", 1]]);
    // a code of an older version, which carries the mark: the same
    const old = `EVP1.${btoa(JSON.stringify({ v: 2, n: "X", l: 1, t: [["s", "sc:9", "Y", 1000, "", []]] }))}`;
    await importFromLink(old);
    expect(useLibrary.getState().likes).toEqual([]);
    // asked for from «Понравившиеся»: into the likes
    await importFromLink(code, "likes");
    expect(useLibrary.getState().likes.length).toBe(1);
    expect((await decodePlaylistCode(await encodePlaylistCode({ title: "P", tracks: [t] }))).likes).toBeUndefined();
  });
});
