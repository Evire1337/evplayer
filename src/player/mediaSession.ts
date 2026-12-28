import type { Track } from "@/types";
import { usePlayer } from "./store";

// The system's own media controls (the flyout of Windows, media keys, a headset's buttons).

/** what song they show */
export function showInSystem(track: Track): void {
  if (!("mediaSession" in navigator)) return;
  navigator.mediaSession.metadata = new MediaMetadata({
    title: track.title,
    artist: track.artists.map((a) => a.name).join(", "),
    artwork: track.artwork && /^https:/.test(track.artwork) ? [{ src: track.artwork, sizes: "500x500" }] : [],
  });
}

/** what their buttons do */
export function obeySystemButtons(player: { toggle(): void; next(): void; prev(): void; seek(ms: number): void }): void {
  if (!("mediaSession" in navigator)) return;
  const ms = navigator.mediaSession;
  // a song on its way plays by itself
  ms.setActionHandler("play", () => usePlayer.getState().status !== "loading" && player.toggle());
  ms.setActionHandler("pause", () => player.toggle());
  ms.setActionHandler("nexttrack", () => player.next());
  ms.setActionHandler("previoustrack", () => player.prev());
  ms.setActionHandler("seekto", (d) => d.seekTime !== undefined && player.seek(d.seekTime * 1000));
}
