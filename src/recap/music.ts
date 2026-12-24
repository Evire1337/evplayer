import type { Track } from "@/types";
import { useEqualizerStore } from "@/equalizer/eqStore";
import { LoudnessLeveler, PHONE_TARGET_DB, TARGET_DB, rememberedLoudness } from "@/equalizer/loudness";
import { useJam } from "@/jam/store";
import { isPhone } from "@/platform/device";
import { mediaStream } from "@/platform/net";
import { player } from "@/player/engine";
import { streamCandidates } from "@/player/streams";
import { usePlayer } from "@/player/store";
import type { YearRecap } from "./recap";

// The music of «Итоги года»: the year's own songs under the stories, each from its middle, one
// fading into the next as the screens change. It has its own two <audio> elements next to the
// player's, so the queue, the history, the statistics and the notification know nothing of it.
// The native build does the same (native/src/player/backing.rs); docs/year-recap.md has the rules.

/** a song starts this far in: past the intro, near its best part */
const START_AT = 0.35;
/** shorter ones start from the beginning */
const SHORT_MS = 45_000;
const FADE_MS = 1200;
const FADE_OUT_MS = 600;
const STEP_MS = 40;
/** a source that has not begun by then is given up for the next one */
const START_TIMEOUT_MS = 12_000;
/** how loud a song never measured is played: most are mastered louder than the levelling's target */
const UNKNOWN_DB = -10;

/** the song under a screen (its id in screens.tsx); null when the year has none */
export function musicOf(r: Pick<YearRecap, "topSongs" | "artists">, screen: string): Track | null {
  const n = r.topSongs.length;
  if (!n) return null;
  const at = () => {
    switch (screen) {
      case "intro":
      case "time":
        return 1 % n;
      case "songs":
        return 2 % n;
      case "artist":
      case "top-artists": {
        // the artist of the year: their most played song but the song of the year
        const name = r.artists[0]?.name;
        const other = r.topSongs.findIndex((s, i) => i > 0 && s.track.artists.some((a) => a.name === name));
        return Math.max(0, other);
      }
      case "calendar":
      case "character":
        return 3 % n;
      default:
        return 0;
    }
  };
  return r.topSongs[at()].track;
}

export const startMs = (durationMs: number) => (durationMs > SHORT_MS ? durationMs * START_AT : 0);

interface Voice {
  id: string;
  audio: HTMLAudioElement;
  /** its own level (volume levelling), under the fades */
  level: number;
  fade: number;
  stop: () => void;
}

/** volume levelling without the sound graph: it can only turn a song down, which is what most need */
function levelOf(id: string): number {
  if (!useEqualizerStore.getState().normalize) return 1;
  const gain = new LoudnessLeveler(rememberedLoudness(id) ?? UNKNOWN_DB).gainDb(isPhone ? PHONE_TARGET_DB : TARGET_DB);
  return Math.min(1, 10 ** (gain / 20));
}

export class RecapMusic {
  private now: Voice | null = null;
  private voices = new Set<Voice>();
  private wanted: string | null = null;
  private silent: boolean;
  private look: AbortController | null = null;
  private timer: ReturnType<typeof setInterval> | undefined;
  private closed = false;

  constructor(silent: boolean) {
    this.silent = silent;
  }

  /** the song of the screen shown; the music changes only when the song does */
  play(track: Track): void {
    if (this.closed || this.wanted === track.id) return;
    this.wanted = track.id;
    this.look?.abort();
    if (this.now?.id === track.id) return;
    const look = new AbortController();
    this.look = look;
    void this.begin(track, look.signal);
  }

  setSilent(on: boolean): void {
    if (this.silent === on || this.closed) return;
    this.silent = on;
    for (const v of this.voices) {
      if (on) v.audio.pause();
      else void v.audio.play().catch(() => undefined);
    }
  }

  close(): void {
    this.closed = true;
    this.look?.abort();
    this.glide(null, FADE_OUT_MS);
  }

  private async begin(track: Track, signal: AbortSignal): Promise<void> {
    try {
      for await (const stream of streamCandidates(track, signal)) {
        if (signal.aborted) return;
        const voice = await this.open(track, stream, signal).catch(() => null);
        if (!voice) continue;
        if (signal.aborted) return voice.stop();
        this.voices.add(voice);
        this.glide(voice, FADE_MS);
        if (this.silent) voice.audio.pause();
        return;
      }
    } catch {
      // it cannot be played: the song before goes on
    }
  }

  /** a source opened at the song's middle and really playing, still silent */
  private async open(track: Track, stream: { url: string; hls: boolean }, signal: AbortSignal): Promise<Voice> {
    const audio = new Audio();
    audio.preload = "auto";
    audio.volume = 0;
    const from = startMs(track.durationMs) / 1000;
    let hls: { destroy(): void } | null = null;
    const stop = () => {
      audio.pause();
      hls?.destroy();
      audio.removeAttribute("src");
      audio.load();
    };
    try {
      await new Promise<void>((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error("too slow")), START_TIMEOUT_MS);
        const settle = (error?: unknown) => {
          clearTimeout(timer);
          if (error) reject(error);
          else resolve();
        };
        signal.addEventListener("abort", () => settle(new Error("not wanted")), { once: true });
        audio.addEventListener("error", () => settle(new Error("not opened")), { once: true });
        audio.addEventListener("playing", () => settle(), { once: true });
        const start = () => void audio.play().catch(settle);
        if (stream.hls) {
          void import("hls.js").then(({ default: Hls }) => {
            if (signal.aborted) return;
            const h = new Hls({ enableWorker: true, startPosition: from, maxBufferLength: 20 });
            hls = h;
            h.on(Hls.Events.ERROR, (_e, data) => data.fatal && settle(new Error("not opened")));
            h.loadSource(stream.url);
            h.attachMedia(audio);
            start();
          }, settle);
        } else {
          audio.addEventListener("loadedmetadata", () => from && (audio.currentTime = from), { once: true });
          audio.src = mediaStream(stream.url);
          start();
        }
      });
    } catch (e) {
      stop();
      throw e;
    }
    return { id: track.id, audio, level: levelOf(track.id), fade: 0, stop };
  }

  /** `to` comes up while everything else goes down and is let go */
  private glide(to: Voice | null, ms: number): void {
    this.now = to;
    clearInterval(this.timer);
    this.timer = setInterval(() => {
      const { volume, muted } = usePlayer.getState();
      for (const v of this.voices) {
        v.fade = Math.min(1, Math.max(0, v.fade + (v === this.now ? 1 : -1) * (STEP_MS / ms)));
        v.audio.volume = muted ? 0 : Math.min(1, volume * v.level * v.fade);
        if (v !== this.now && v.fade === 0) {
          v.stop();
          this.voices.delete(v);
        }
      }
      // it stays on while a song plays: the volume may be turned meanwhile
      if (!this.voices.size) clearInterval(this.timer);
    }, STEP_MS);
  }
}

/** the player was playing and goes on when the stories close */
let playerWaits = false;
/** when it was asked to wait: it says so only a moment later */
let hushedAt = -Infinity;
const HUSH_MS = 1000;
const playerPlays = () => usePlayer.getState().status === "playing" && performance.now() - hushedAt > HUSH_MS;
/** these stories have had their music already: the window was only hidden and came back */
let begun = false;

function hushPlayer(): void {
  if (!playerPlays()) return;
  playerWaits = true;
  hushedAt = performance.now();
  player.toggle();
}

/**
 * The music for the stories on the screen; null when they go without it: a session's music
 * plays («Слушать вместе»), or play was pressed while the window was hidden.
 */
export function startRecapMusic(silent: boolean): RecapMusic | null {
  if (useJam.getState().status !== "idle") return null;
  if (begun && playerPlays()) return null;
  begun = true;
  if (!silent) hushPlayer();
  return new RecapMusic(silent);
}

/** the button: with music again, the player makes room for it */
export function silenceRecapMusic(music: RecapMusic, silent: boolean): void {
  if (!silent) hushPlayer();
  music.setSilent(silent);
}

/** the stories closed: what played before them goes on */
export function endRecapMusic(): void {
  if (playerWaits && usePlayer.getState().status === "paused") player.toggle();
  playerWaits = false;
  hushedAt = -Infinity;
  begun = false;
}
