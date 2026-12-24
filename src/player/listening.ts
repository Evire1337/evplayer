import { Listen } from "@/services/lastfm";
import { keeps } from "@/settings/store";
import { HISTORY_AFTER_MS, useHistory } from "@/stats/history";
import { recordListen } from "@/stats/listeningStats";
import type { PlaySource } from "@/stats/playSource";
import type { Track } from "@/types";

/**
 * How much of the current song was actually heard: seeks do not count, only small steps
 * forward do. Heard long enough, the song goes to the history, the statistics and Last.fm.
 */
export class Listening {
  /** the playlist (or album, …) the queue was started from */
  source: PlaySource | null = null;
  /** its songs: the ones added to the queue later are not part of it */
  sourceIds = new Set<string>();
  private session = "";
  private track: Track | null = null;
  private heardMs = 0;
  private lastPos = -1;
  private counted = false;
  private scrobble = new Listen();

  start(track: Track): void {
    this.finish();
    this.session = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
    this.track = track;
    this.heardMs = 0;
    this.lastPos = -1;
    this.counted = false;
    this.scrobble = new Listen();
  }

  /** the song is at `positionMs` now; `durationMs`: its length, 0 when not known */
  heard(positionMs: number, playing: boolean, durationMs: number): void {
    if (playing && this.lastPos >= 0) {
      const delta = positionMs - this.lastPos;
      if (delta > 0 && delta < 3000) this.heardMs += delta;
    }
    this.lastPos = positionMs;
    const track = this.track;
    if (!track) return;
    if (playing) this.scrobble.heard(track, this.heardMs, durationMs || track.durationMs);
    if (this.counted || this.heardMs < HISTORY_AFTER_MS) return;
    this.counted = true;
    if (keeps("history")) useHistory.getState().push(track, undefined, this.source && this.sourceIds.has(track.id) ? this.source : null);
    recordListen(track, this.session, this.heardMs);
  }

  /** the position was moved by hand: what is between is not heard */
  jumped(positionMs: number): void {
    this.lastPos = positionMs;
  }

  /** the song is over (or the app closes): write down all that was heard of it */
  finish(): void {
    if (this.track && this.counted) recordListen(this.track, this.session, this.heardMs);
  }
}
