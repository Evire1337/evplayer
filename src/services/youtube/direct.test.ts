import { afterEach, describe, expect, it, vi } from "vitest";
import { audioFormats, bestFormat, forgetYouTubeAudio, parseVisitorData, playabilityProblem, resolveYouTubeAudio, toStream, videoIdOf } from "./direct";

const reply = {
  playabilityStatus: { status: "OK" },
  streamingData: {
    adaptiveFormats: [
      { itag: 137, mimeType: 'video/mp4; codecs="avc1"', url: "https://x/v", bitrate: 9 },
      { itag: 140, mimeType: 'audio/mp4; codecs="mp4a.40.2"', url: "https://r.googlevideo.com/a?expire=1900000000", bitrate: 130000, contentLength: "3000000" },
      { itag: 251, mimeType: 'audio/webm; codecs="opus"', url: "https://r.googlevideo.com/b?expire=1900000000", bitrate: 140000, contentLength: "2500000" },
      { itag: 250, mimeType: 'audio/webm; codecs="opus"', signatureCipher: "s=abc", bitrate: 70000 },
    ],
  },
};

describe("youtube direct audio", () => {
  it("keeps only audio with a plain address and prefers opus 251", () => {
    const formats = audioFormats(reply);
    expect(formats.map((f) => f.itag)).toEqual([140, 251]);
    const best = bestFormat(formats)!;
    expect(best.itag).toBe(251);
    expect(toStream(best)).toMatchObject({ codec: "opus", mimeType: "audio/webm", contentLength: 2500000, expiresAt: 1900000000 * 1000 });
  });

  it("explains unplayable videos", () => {
    expect(playabilityProblem(reply)).toBeNull();
    expect(playabilityProblem({ playabilityStatus: { status: "ERROR", reason: "Video unavailable" } })).toBe("Video unavailable");
    expect(playabilityProblem({ playabilityStatus: { status: "LOGIN_REQUIRED" } })).toBe("YouTube: LOGIN_REQUIRED");
  });

  it("reads the visitor id from sw.js_data", () => {
    const id = "CgtBYmNkZWZnaGlqa2wiAbCdEfGh";
    expect(parseVisitorData(`)]}'\n[[[["x"]]]] ${id}`)).toBe(id);
    expect(parseVisitorData("nothing")).toBeNull();
  });

  it("accepts yt: ids and bare video ids only", () => {
    expect(videoIdOf("yt:dQw4w9WgXcQ")).toBe("dQw4w9WgXcQ");
    expect(videoIdOf("sc:123")).toBeNull();
    expect(videoIdOf("name:song")).toBeNull();
  });
});

describe("an address that gives only the first minute", () => {
  /** the main app answers or not; the backup app's address refuses everything after the first MB */
  function youtube(mainWorks: () => boolean, length = 2_500_000, cutVisitors = 0) {
    const asked: string[] = [];
    let visitors = 0;
    vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
      if (input.includes("sw.js_data")) return new Response(`CgtBYmNkZWZnaGlqa2wiAbCdEf${String(++visitors).padStart(4, "0")}`);
      if (input.includes("/player")) {
        const { clientName: app, visitorData } = JSON.parse(String(init?.body)).context.client as Record<string, string>;
        const cut = app === "ANDROID_VR" || (cutVisitors > 0 && !(visitors >= cutVisitors && visitorData.endsWith(String(visitors))));
        asked.push(app);
        if (app === "VISIONOS" && !mainWorks()) return new Response("", { status: 503 });
        const url = `https://r.googlevideo.com/videoplayback?c=${app}&cut=${cut}&expire=4000000000&n=${asked.length}`;
        return Response.json({ playabilityStatus: { status: "OK" }, streamingData: { adaptiveFormats: [{ itag: 251, mimeType: "audio/webm", url, bitrate: 1, contentLength: String(length) }] } });
      }
      const first = Number(/bytes=(\d+)-/.exec(new Headers(init?.headers).get("range") ?? "")?.[1]);
      return new Response(null, { status: input.includes("cut=true") && first >= 1_048_576 ? 403 : 206 });
    }));
    return asked;
  }
  afterEach(() => vi.unstubAllGlobals());

  it("is not taken, and the next song gets a whole one again", async () => {
    let works = false;
    youtube(() => works);
    await expect(resolveYouTubeAudio("aaaaaaaaaaa")).rejects.toThrow("не отдаётся до конца");
    works = true;
    expect((await resolveYouTubeAudio("aaaaaaaaaaa")).url).toContain("c=VISIONOS");
  });

  it("is replaced by a whole one with another visitor id, and that id is kept", async () => {
    const asked = youtube(() => true, 2_500_000, 3);
    // an earlier test left a good visitor id: this one is refused first
    expect((await resolveYouTubeAudio("ccccccccccc")).url).toContain("c=VISIONOS");
    const tries = asked.length;
    expect(tries).toBeGreaterThan(1);
    await resolveYouTubeAudio("ddddddddddd");
    expect(asked).toHaveLength(tries + 1);
  });

  it("stops asking with id after id when none gets a whole song", async () => {
    const asked = youtube(() => true, 2_500_000, 1000);
    await expect(resolveYouTubeAudio("eeeeeeeeeee")).rejects.toThrow("не отдаётся до конца");
    expect(asked).toHaveLength(7);
    await expect(resolveYouTubeAudio("fffffffffff")).rejects.toThrow("не отдаётся до конца");
    expect(asked).toHaveLength(9);
    // and is whole again as soon as an id does
    vi.unstubAllGlobals();
    youtube(() => true);
    expect((await resolveYouTubeAudio("fffffffffff")).url).toContain("c=VISIONOS");
  });

  it("is asked for anew once it did not play", async () => {
    const asked = youtube(() => true);
    const { url } = await resolveYouTubeAudio("bbbbbbbbbbb");
    await resolveYouTubeAudio("bbbbbbbbbbb");
    expect(asked).toHaveLength(1);
    forgetYouTubeAudio("https://r.googlevideo.com/another");
    await resolveYouTubeAudio("bbbbbbbbbbb");
    expect(asked).toHaveLength(1);
    forgetYouTubeAudio(url);
    await resolveYouTubeAudio("bbbbbbbbbbb");
    expect(asked).toHaveLength(2);
  });
});
