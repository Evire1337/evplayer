import type { Track } from "@/types";
import type { LastFmSong } from "@/platform/api";
import { splitTitle } from "@/player/match";

// Last.fm for the page: when a song counts as playing and as listened to. Talking to Last.fm
// itself, the sign-in and the songs that wait for a connection are in shared/src/lastfm.rs,
// the same for both builds. In a plain browser there is no Last.fm.

const SHORTEST_MS = 30_000;
const LISTENED_MS = 240_000;
/** a song skipped sooner than this is not shown as playing */
const PLAYING_AFTER_MS = 3000;

/** how much of a song has to be heard before it counts, as Last.fm asks; null: too short to count */
export const scrobbleAfterMs = (durationMs: number): number | null => (durationMs > SHORTEST_MS ? Math.min(durationMs / 2, LISTENED_MS) : null);

const songOf = (track: Track, durationMs: number): LastFmSong => ({ ...splitTitle(track), durationMs });

/** one listen of one song */
export class Listen {
  private began: number | null = null;
  private shown = false;
  private sent = false;

  /** `heardMs` of the song have really been played so far */
  heard(track: Track, heardMs: number, durationMs: number): void {
    this.began ??= Date.now();
    const api = window.evplayer?.lastfm;
    if (!api) return;
    if (!this.shown && heardMs >= PLAYING_AFTER_MS) {
      this.shown = true;
      void api.playing(songOf(track, durationMs)).catch(() => undefined);
    }
    const need = scrobbleAfterMs(durationMs);
    if (!this.sent && need !== null && heardMs >= need) {
      this.sent = true;
      void api.heard(songOf(track, durationMs), Date.now() - this.began).catch(() => undefined);
    }
  }
}
