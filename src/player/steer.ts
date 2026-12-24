import type { Track } from "@/types";

/** what the person asked the player to do (handed to a steer before it happens) */
export type PlayerAction =
  | { type: "toggle" }
  | { type: "next" }
  | { type: "prev"; force: boolean }
  | { type: "seek"; ms: number }
  | { type: "playIndex"; index: number }
  | { type: "playQueue"; tracks: Track[]; startIndex: number }
  | { type: "add"; track: Track; next: boolean }
  | { type: "remove"; index: number }
  | { type: "move"; from: number; to: number }
  | { type: "clearUpcoming" }
  | { type: "shuffle" }
  | { type: "repeat" }
  /** the song came to its end (or could not be played) and the player would go on */
  | { type: "ended" };

/** takes an action over (returns true) or lets the player do it as usual */
export type Steer = (action: PlayerAction) => boolean;
