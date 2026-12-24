import { currentTrack } from "@/player/store";
import type { JamLink } from "./link";
import { LOBBY, normalizeCode } from "./protocol";
import { useJam } from "./store";
import { JAM_MAX, type JamMessage } from "./types";

/** a listed session not heard from for this long is taken off the list */
const LISTED_FOR_MS = 30_000;

/**
 * The public list: a room everyone knows the key of, where open sessions are announced. It
 * is connected only while someone here looks at it or has a session in it.
 */
export class Lobby {
  private link: JamLink | null = null;
  private browsing = false;
  private timer: ReturnType<typeof setInterval> | undefined;

  constructor(private readonly newLink: (onMessage: (msg: JamMessage) => void) => Promise<JamLink>) {}

  private async open(): Promise<JamLink> {
    if (!this.link) {
      this.link = await this.newLink((msg) => this.receive(msg));
      await this.link.join(LOBBY);
    }
    return this.link;
  }

  private closeIfIdle(): void {
    const j = useJam.getState();
    if (this.browsing || (j.host && j.listed)) return;
    this.link?.close();
    this.link = null;
  }

  /** say that this host's session is there (and what plays in it) */
  async announce(): Promise<void> {
    const j = useJam.getState();
    if (!j.host || j.status !== "live" || !j.listed || j.access === "closed") return;
    const song = currentTrack();
    const link = await this.open().catch(() => null);
    void link?.send({ t: "open", code: j.code, host: j.name, people: j.people.length, access: j.access, song: song ? `${song.artists[0]?.name ?? ""} — ${song.title}` : undefined });
  }

  /** the app is closing: take the session off the list without waiting */
  goodbye(code: string): void {
    void this.link?.send({ t: "gone", code });
  }

  async unlist(code: string): Promise<void> {
    await this.link?.send({ t: "gone", code });
    this.closeIfIdle();
  }

  /** show the public list (while the join screen is open) or stop */
  async browse(on: boolean): Promise<void> {
    this.browsing = on;
    clearInterval(this.timer);
    if (!on) {
      useJam.setState({ lobby: [] });
      this.closeIfIdle();
      return;
    }
    try {
      await this.open();
    } catch {
      return; // no connection: the list stays empty
    }
    this.timer = setInterval(() => {
      const now = Date.now();
      useJam.setState((s) => (s.lobby.some((l) => now - l.seen > LISTED_FOR_MS) ? { lobby: s.lobby.filter((l) => now - l.seen <= LISTED_FOR_MS) } : s));
    }, 5000);
  }

  private receive(msg: JamMessage): void {
    if (msg.t === "gone") {
      useJam.setState((s) => ({ lobby: s.lobby.filter((l) => l.code !== msg.code) }));
      return;
    }
    if (msg.t !== "open" || !this.browsing) return;
    const code = normalizeCode(String(msg.code));
    if (!code || code === useJam.getState().code) return;
    const entry = {
      code,
      host: String(msg.host ?? "").slice(0, 24) || "Кто-то",
      people: Math.max(1, Math.min(JAM_MAX, Number(msg.people) || 1)),
      access: msg.access === "ask" ? ("ask" as const) : ("open" as const),
      song: typeof msg.song === "string" ? msg.song.slice(0, 120) : undefined,
      seen: Date.now(),
    };
    useJam.setState((s) => ({ lobby: [...s.lobby.filter((l) => l.code !== code), entry].sort((a, b) => b.people - a.people).slice(0, 50) }));
  }
}
