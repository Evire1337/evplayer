import type { Track } from "@/types";
import { currentTrack, nextIndex, prevIndex, shuffledQueue, usePlayer } from "./store";
import { resolveStream, streamCandidates } from "./streams";
import { createAudioGraph, type AudioGraph } from "@/audio/graph";
import { setLevelingTrack } from "@/equalizer/eqAudio";
import { useEqualizerStore } from "@/equalizer/eqStore";
import { effectsForNextTrack, useEffects, type EffectsState } from "./effects";
import { attach, makeDeck, needsSoundGraph, startDeck, unload, type Deck } from "./deck";
import { Listening } from "./listening";
import { obeySystemButtons, showInSystem } from "./mediaSession";
import { similarTracks, songKey } from "./radio";
import type { PlayerAction, Steer } from "./steer";
import { forgetYouTubeAudio } from "@/services/youtube/direct";
import { useSettings } from "@/settings/store";
import { currentSource, type PlaySource } from "@/stats/playSource";

/** a song that cannot be played gives way to the next one after this long */
export const SKIP_BROKEN_AFTER_MS = 500;
/** a song that broke off in the middle is taken up again after these waits */
const TAKE_UP_AFTER_MS = [0, 2000, 5000];
/** this many breaks at about the same place, and the next song plays */
const MAX_BREAKS = 3;
/** this many broken songs in a row stop the player (no internet, a service down) */
const MAX_FAILED_IN_A_ROW = 5;

// Two <audio> "decks": one plays, the other gets the next song ready shortly before the
// end, so it starts without a gap (or fades in over the end, with crossfade on). The decks
// themselves are in deck.ts, what counts as heard in listening.ts, the system's media controls
// in mediaSession.ts.

interface Prepared {
  index: number;
  track: Track;
  /** playing a copy of the song from this service */
  route?: Track["source"];
  quality?: string;
  ready: boolean;
}

/** how long before the end the next song starts loading */
const PREPARE_BEFORE_MS = 25_000;

/** the same songs (in any order: a shuffled queue is still the same list) */
function sameQueue(a: Track[], b: Track[]): boolean {
  if (a.length !== b.length) return false;
  const ids = new Set(a.map((t) => t.id));
  return b.every((t) => ids.has(t.id));
}

class PlayerEngine {
  private decks: [Deck, Deck];
  private active = 0;
  private loadAbort: AbortController | null = null;
  private loadToken = 0;
  private graph: AudioGraph;
  private firstTrack = true;
  // the next song, waiting on the other deck
  private prepared: Prepared | null = null;
  private prepareAbort: AbortController | null = null;
  private transitioning = false;
  private listening = new Listening();
  private failedInARow = 0;
  private prepareSkip: string | null = null;
  private fadeTimer: ReturnType<typeof setTimeout> | undefined;
  private failedToken = -1;
  private breaks = 0;
  private brokeAt = 0;
  private takingUp = false;
  private skipTimer: ReturnType<typeof setTimeout> | undefined;
  private radioBusy = false;
  private playWhenExtended = false;
  /** a restored session starts at this position */
  private resumeAt = 0;
  // someone else leads the player for now (a shared listening session)
  private steer: Steer | null = null;
  private unsteeredDepth = 0;
  /** this player follows another one: it moves on to the next song only when told */
  private following = false;

  /**
   * Hand the person's actions to `steer` first (null: the player is its own again).
   * `follows`: someone else's player leads, so this one never moves on by itself (no
   * crossfade into the next song, no autoplay top-up); it still gets the next song ready.
   */
  steerWith(steer: Steer | null, follows = false): void {
    this.steer = steer;
    this.following = steer !== null && follows;
  }

  /** do what the steer itself decided: these calls are not handed back to it */
  unsteered<T>(fn: () => T): T {
    this.unsteeredDepth++;
    try {
      return fn();
    } finally {
      this.unsteeredDepth--;
    }
  }

  private steered(action: PlayerAction): boolean {
    return this.steer !== null && this.unsteeredDepth === 0 && this.steer(action);
  }

  private get cur(): Deck {
    return this.decks[this.active];
  }

  private get spare(): Deck {
    return this.decks[1 - this.active];
  }

  /** how far the heard sound is behind `audio.currentTime`, in ms */
  get outputLatencyMs(): number {
    return this.graph.latencyMs;
  }

  /** the sound goes through the page's sound graph (equalizer, effects): it costs processor time */
  get soundGraphOn(): boolean {
    return this.graph.active;
  }

  /** the element that is playing (for code that only needs to read it) */
  get audio(): HTMLAudioElement {
    return this.cur.audio;
  }

  constructor() {
    const state = usePlayer.getState();
    this.decks = [makeDeck(state.volume), makeDeck(state.volume)];
    for (const deck of this.decks) this.listen(deck);

    usePlayer.subscribe((s, prev) => {
      if (s.volume !== prev.volume || s.muted !== prev.muted) {
        this.graph.setMaster(s.muted ? 0 : s.volume);
        for (const deck of this.decks) {
          // through the graph the knob is the graph's own (audio/graph.ts)
          deck.audio.volume = this.graph.active ? 1 : s.volume;
          deck.audio.muted = s.muted;
        }
      }
      // the queue changed under the prepared song: get the right one ready instead
      if (this.prepared && s.queue !== prev.queue && s.queue[this.prepared.index]?.id !== this.prepared.track.id) this.dropPrepared();
    });
    obeySystemButtons(this);

    this.graph = createAudioGraph(this.decks.map((d) => d.audio));
    this.graph.setMaster(state.muted ? 0 : state.volume);
    useEffects.subscribe((fx) => this.applyEffects(fx));
    // something that needs the sound graph was switched on while music plays: wire it in now
    const wireIfNeeded = () => {
      if (!this.graph.active && needsSoundGraph() && this.decks.some((d) => !d.audio.paused)) this.graph.resume();
    };
    useEffects.subscribe(wireIfNeeded);
    useEqualizerStore.subscribe(wireIfNeeded);
    useSettings.subscribe(wireIfNeeded);
    window.addEventListener("beforeunload", () => this.listening.finish());
  }

  private listen(deck: Deck): void {
    const a = deck.audio;
    const isCur = () => deck === this.cur;
    a.addEventListener("play", () => {
      if (this.graph.active || needsSoundGraph()) this.graph.resume();
    });
    a.addEventListener("timeupdate", () => {
      // a song let go reports 0 once more
      if (!isCur() || !a.getAttribute("src")) return;
      const pos = a.currentTime * 1000;
      usePlayer.setState({ positionMs: pos });
      this.listening.heard(pos, !a.paused, usePlayer.getState().durationMs);
      this.nearEnd(a);
    });
    a.addEventListener("durationchange", () => {
      if (isCur() && Number.isFinite(a.duration)) usePlayer.setState({ durationMs: a.duration * 1000 });
    });
    a.addEventListener("playing", () => {
      if (!isCur()) return;
      this.failedInARow = 0;
      usePlayer.setState({ status: "playing", error: undefined });
    });
    a.addEventListener("pause", () => {
      if (!isCur() || usePlayer.getState().status !== "playing") return;
      // paused from outside (a media key, the system) in the middle of a crossfade: the
      // fading-out song stops too, and the new one is simply paused
      if (this.transitioning) this.finishTransition();
      usePlayer.setState({ status: "paused" });
    });
    a.addEventListener("canplay", () => {
      if (deck === this.spare && this.prepared) this.prepared.ready = true;
    });
    a.addEventListener("ended", () => {
      if (!isCur() || this.steered({ type: "ended" })) return;
      if (this.prepared?.ready && usePlayer.getState().repeat !== "one") this.transition(0);
      else this.advance(false);
    });
    a.addEventListener("error", () => {
      forgetYouTubeAudio(a.getAttribute("src") ?? "");
      if (deck === this.spare) {
        this.prepareFailed();
        return;
      }
      if (!isCur() || !a.getAttribute("src")) return;
      if (usePlayer.getState().status !== "loading") this.brokeOff("Не удалось воспроизвести трек");
    });
  }

  private applyEffects(fx: EffectsState = useEffects.getState()): void {
    for (const { audio } of this.decks) {
      audio.defaultPlaybackRate = fx.speed;
      audio.playbackRate = fx.speed;
      // linked: the speed also moves the pitch, the way a faster record sounds higher
      audio.preservesPitch = !fx.linked;
    }
    this.graph.apply({ pitchSemitones: fx.linked ? 0 : fx.pitch, reverb: fx.reverb, reverbAmount: fx.reverbAmount });
  }

  // ---- queue ---------------------------------------------------------------------------

  /**
   * `source`: the playlist or album the queue comes from (by default the page on screen),
   * so it shows up in "Недавно слушали"
   */
  async playQueue(tracks: Track[], startIndex = 0, source: PlaySource | null = currentSource()): Promise<void> {
    if (tracks.length === 0 || this.steered({ type: "playQueue", tracks, startIndex })) return;
    this.listening.source = source;
    this.listening.sourceIds = new Set(source ? tracks.map((t) => t.id) : []);
    this.resumeAt = 0;
    const { shuffle } = usePlayer.getState();
    const start = tracks[startIndex] ?? tracks[0];
    const queue = shuffle ? shuffledQueue(tracks, start.id) : tracks;
    const index = shuffle ? 0 : Math.max(0, startIndex);
    usePlayer.setState({ queue, index });
    await this.load(queue[index]);
  }

  /**
   * A song in a list was pressed. If it is the song already on (paused after a restart, say)
   * it goes on from where it is, but the list becomes the queue: "next" then plays the next
   * song of that list. It used to keep the old queue, so after a like came, for instance,
   * the radio of an earlier song.
   */
  playFrom(tracks: Track[], index: number): void {
    const s = usePlayer.getState();
    const track = tracks[index];
    if (!track) return;
    if (currentTrack(s)?.id !== track.id) {
      void this.playQueue(tracks, index);
      return;
    }
    if (this.steered({ type: "toggle" })) return;
    if (!sameQueue(s.queue, tracks)) {
      const queue = s.shuffle ? shuffledQueue(tracks, track.id) : tracks;
      usePlayer.setState({ queue, index: s.shuffle ? 0 : index });
      this.listening.source = currentSource();
      this.listening.sourceIds = new Set(this.listening.source ? tracks.map((t) => t.id) : []);
      this.dropPrepared();
    }
    if (s.status !== "loading") this.toggle();
  }

  /** last session's queue, shown paused until play is pressed */
  restore(queue: Track[], index: number, positionMs: number): void {
    const track = queue[index];
    usePlayer.setState({ queue, index, status: "idle", positionMs, durationMs: track.durationMs });
    this.resumeAt = positionMs > 3000 ? positionMs : 0;
    showInSystem(track);
  }

  async playIndex(index: number): Promise<void> {
    const track = usePlayer.getState().queue[index];
    if (!track || this.steered({ type: "playIndex", index })) return;
    this.resumeAt = 0;
    // "next" onto the song that is already waiting: switch at once
    if (this.prepared?.ready && this.prepared.index === index && this.prepared.track.id === track.id) {
      this.transition(0);
      return;
    }
    usePlayer.setState({ index });
    await this.load(track);
  }

  /** put a track right after the current one */
  playNext(track: Track): void {
    if (this.steered({ type: "add", track, next: true })) return;
    const s = usePlayer.getState();
    if (s.queue.length === 0) {
      void this.playQueue([track], 0, null);
      return;
    }
    const queue = [...s.queue];
    queue.splice(s.index + 1, 0, track);
    usePlayer.setState({ queue });
  }

  addToQueue(track: Track): void {
    if (this.steered({ type: "add", track, next: false })) return;
    const s = usePlayer.getState();
    if (s.queue.length === 0) {
      void this.playQueue([track], 0, null);
      return;
    }
    usePlayer.setState({ queue: [...s.queue, track] });
  }

  removeFromQueue(index: number): void {
    if (this.steered({ type: "remove", index })) return;
    const s = usePlayer.getState();
    if (index === s.index || index < 0 || index >= s.queue.length) return;
    const queue = s.queue.filter((_, i) => i !== index);
    usePlayer.setState({ queue, index: index < s.index ? s.index - 1 : s.index });
  }

  moveInQueue(from: number, to: number): void {
    if (this.steered({ type: "move", from, to })) return;
    const s = usePlayer.getState();
    if (from === to || from < 0 || from >= s.queue.length) return;
    const queue = [...s.queue];
    const [item] = queue.splice(from, 1);
    const target = Math.max(0, Math.min(queue.length, to));
    queue.splice(target, 0, item);
    let index = s.index;
    if (from === s.index) index = target;
    else {
      if (from < s.index) index--;
      if (target <= index) index++;
    }
    usePlayer.setState({ queue, index });
  }

  clearUpcoming(): void {
    if (this.steered({ type: "clearUpcoming" })) return;
    const s = usePlayer.getState();
    usePlayer.setState({ queue: s.queue.slice(0, s.index + 1) });
  }

  /** start a station from one song: the song, then similar ones */
  async startRadio(seed: Track): Promise<void> {
    if (this.steered({ type: "playQueue", tracks: [seed], startIndex: 0 })) return;
    await this.playQueue([seed], 0, null);
    const more = await similarTracks(seed, new Set([seed.id])).catch(() => []);
    const s = usePlayer.getState();
    if (currentTrack(s)?.id === seed.id) usePlayer.setState({ queue: [...s.queue, ...more] });
  }

  toggle(): void {
    if (this.steered({ type: "toggle" })) return;
    const { status } = usePlayer.getState();
    if (status === "playing") this.pause();
    else if (status === "paused") this.resume();
    // a song just pressed is only on its way (a double click presses it twice); one being taken
    // up after a break has played, and can be paused
    else if (status === "loading" && this.takingUp) this.putOff();
    else if (status === "error" || status === "idle") {
      const track = currentTrack();
      if (track) void this.load(track);
    }
  }

  private pause(): void {
    // a crossfade in progress ends right here: the old song goes, the new one keeps its
    // full level and waits on pause (it used to stay half-done, and the player hung)
    if (this.transitioning) this.finishTransition();
    this.cur.audio.pause();
  }

  /** the song waits, not loaded; it starts (at `resumeAt`) when play is pressed */
  private putOff(): void {
    this.loadToken++;
    this.loadAbort?.abort();
    clearTimeout(this.skipTimer);
    this.dropPrepared();
    unload(this.cur);
    usePlayer.setState({ status: "idle" });
  }

  private resume(): void {
    void this.cur.audio.play().catch(() => {});
  }

  next(): void {
    if (this.steered({ type: "next" })) return;
    this.advance(true);
  }

  prev(force = false): void {
    if (this.steered({ type: "prev", force })) return;
    // like most players: a few seconds in, "previous" restarts the song
    if (!force && usePlayer.getState().positionMs > 4000) {
      this.seek(0);
      return;
    }
    const i = prevIndex(usePlayer.getState());
    if (i >= 0) void this.playIndex(i);
  }

  seek(ms: number): void {
    if (!this.steered({ type: "seek", ms })) this.seekTo(ms);
  }

  private seekTo(ms: number): void {
    if (!Number.isFinite(ms)) return;
    const target = Math.max(0, ms);
    const { status } = usePlayer.getState();
    // not playing yet: that is where it starts
    if (status === "loading" || status === "idle") this.resumeAt = target;
    this.cur.audio.currentTime = target / 1000;
    this.listening.jumped(target);
    usePlayer.setState({ positionMs: target });
  }

  setVolume(volume: number): void {
    usePlayer.setState({ volume: Math.min(1, Math.max(0, volume)), muted: false });
  }

  toggleShuffle(): void {
    if (this.steered({ type: "shuffle" })) return;
    const state = usePlayer.getState();
    const track = currentTrack(state);
    if (!state.shuffle) {
      const queue = shuffledQueue(state.queue, track?.id);
      usePlayer.setState({ shuffle: true, queue, index: 0 });
    } else {
      usePlayer.setState({ shuffle: false });
    }
  }

  cycleRepeat(): void {
    if (this.steered({ type: "repeat" })) return;
    const order = { off: "all", all: "one", one: "off" } as const;
    usePlayer.setState((s) => ({ repeat: order[s.repeat] }));
  }

  private advance(manual: boolean): void {
    if (!manual && this.steered({ type: "ended" })) return;
    const state = usePlayer.getState();
    const i = nextIndex(state, manual);
    if (i < 0) {
      if (useSettings.getState().autoplay) void this.extendWithSimilar(true);
      else if (manual && state.queue.length > 1) void this.playIndex(0);
      else usePlayer.setState({ status: "paused" });
      return;
    }
    if (i === state.index && !manual) {
      // broken off near its end: nothing is left to play again
      if (this.cur.audio.error) {
        this.resumeAt = 0;
        void this.load(state.queue[i]);
        return;
      }
      this.seekTo(0);
      this.resume();
      return;
    }
    void this.playIndex(i);
  }

  /**
   * Add similar songs after the queue. With `play`, jump to the first of them (the queue
   * ran out); without, it is a quiet top-up while the last song is still playing, so
   * "next" never has to wait.
   */
  private async extendWithSimilar(play: boolean): Promise<void> {
    const state = usePlayer.getState();
    const seed = currentTrack(state);
    if (!seed) return;
    if (this.radioBusy) {
      if (play) this.playWhenExtended = true;
      return;
    }
    this.radioBusy = true;
    if (play) this.playWhenExtended = true;
    try {
      // songs heard recently are not offered again straight away
      const recent = state.queue.slice(Math.max(0, state.index - 100));
      const more = await similarTracks(seed, new Set([...recent.map((t) => t.id), ...recent.map(songKey)]));
      const now = usePlayer.getState();
      if (!more.length) {
        if (this.playWhenExtended) usePlayer.setState({ status: "paused", error: "Не нашлось похожих треков" });
        return;
      }
      usePlayer.setState({ queue: [...now.queue, ...more] });
      if (this.playWhenExtended && now.index === state.index) await this.playIndex(state.index + 1);
    } catch {
      if (this.playWhenExtended) usePlayer.setState({ status: "paused" });
    } finally {
      this.radioBusy = false;
      this.playWhenExtended = false;
    }
  }

  /** what happens when a song starts, however it started */
  private begin(track: Track): void {
    this.breaks = 0;
    this.brokeAt = 0;
    this.listening.start(track);
    showInSystem(track);
    if (!this.firstTrack) useEffects.setState(effectsForNextTrack(useEffects.getState()));
    setLevelingTrack(track.id);
    this.firstTrack = false;
    const st = usePlayer.getState();
    // a following player plays someone else's queue: it is theirs to top up
    if (!this.following && st.index >= st.queue.length - 2 && st.repeat === "off" && useSettings.getState().autoplay) void this.extendWithSimilar(false);
  }

  /**
   * The song on now broke off in the middle (the address ran out during a long pause, the
   * network was away): it is taken up again from there. Only when that keeps happening does
   * the next song play.
   */
  private brokeOff(message: string): void {
    const { positionMs, durationMs, status } = usePlayer.getState();
    const track = currentTrack();
    // a broken stream can report itself twice (the audio element and the stream reader)
    if (!track || status === "loading" || status === "error" || status === "idle") return;
    if (positionMs > this.brokeAt + 30_000) this.breaks = 0;
    // so close to the end there is nothing worth going back for
    if (status === "playing" && durationMs > 0 && positionMs > durationMs - 3000) return this.advance(false);
    if (this.breaks >= MAX_BREAKS) return this.failed(message);
    this.breaks++;
    this.brokeAt = positionMs;
    this.resumeAt = positionMs;
    if (status === "paused") {
      // it stays paused, and goes on from here when play is pressed
      this.putOff();
      return;
    }
    void this.load(track, 1);
  }

  /** `again`: which try this is to take the song up where it broke off (the same listen); 0: a new one */
  private async load(track: Track, again = 0): Promise<void> {
    const token = ++this.loadToken;
    this.takingUp = again > 0;
    this.loadAbort?.abort();
    const controller = new AbortController();
    this.loadAbort = controller;
    if (this.transitioning) this.finishTransition();
    this.dropPrepared();
    this.prepareSkip = null;
    unload(this.cur);
    clearTimeout(this.skipTimer);
    const from = again ? this.resumeAt : 0;
    usePlayer.setState({ status: "loading", positionMs: from, durationMs: track.durationMs, error: undefined, route: undefined, quality: undefined });
    if (!again) this.begin(track);
    try {
      // one way after another (another format, the same song on the other service) until
      // one really plays
      let lastError: unknown = null;
      let started = false;
      for await (const stream of streamCandidates(track, controller.signal)) {
        if (token !== this.loadToken) return;
        try {
          this.graph.setDeck(this.cur.audio, 1);
          await startDeck(this.cur, stream, () => this.applyEffects(), () => {
            if (token === this.loadToken) this.brokeOff("Поток прервался");
          });
        } catch (error) {
          if (token !== this.loadToken) return;
          if (error instanceof DOMException && error.name === "NotAllowedError") throw error;
          console.warn("[player] this source did not play, trying the next:", error);
          lastError = error;
          unload(this.cur);
          continue;
        }
        started = true;
        usePlayer.setState({ route: stream.via?.source, quality: stream.quality });
        this.applyResume();
        break;
      }
      if (!started) throw lastError ?? new Error("Не нашлось, откуда взять звук этой песни");
    } catch (error) {
      if (token !== this.loadToken || controller.signal.aborted) return;
      // the system did not let it start on its own (no click yet): not the song's fault
      if (error instanceof DOMException && error.name === "NotAllowedError") {
        usePlayer.setState({ status: "paused" });
        return;
      }
      if (again && again < TAKE_UP_AFTER_MS.length) {
        this.skipTimer = setTimeout(() => {
          if (token === this.loadToken) void this.load(track, again + 1);
        }, TAKE_UP_AFTER_MS[again]);
        return;
      }
      // the browser's own wording ("no supported source was found") means nothing to a listener
      const message = error instanceof DOMException && error.name === "NotSupportedError" ? "Не удалось открыть трек" : error instanceof Error ? error.message : String(error);
      this.failed(message);
    }
  }

  /**
   * The song on now cannot be played: say why and go on with the next one half a second
   * later instead of stopping. After several failures in a row (no internet, a service
   * down) the player stops rather than run through the whole queue.
   */
  private failed(message: string): void {
    const token = this.loadToken;
    // a broken stream can report itself twice (the audio element and the stream reader)
    if (this.failedToken === token) return;
    this.failedToken = token;
    this.failedInARow++;
    message = message.replace(/[.\s]+$/, "");
    if (this.failedInARow >= MAX_FAILED_IN_A_ROW) {
      this.failedInARow = 0;
      usePlayer.setState({ status: "error", error: `${message}. Подряд не включилось ${MAX_FAILED_IN_A_ROW} треков — проверьте интернет` });
      return;
    }
    usePlayer.setState({ status: "error", error: `${message} — включаю следующий` });
    clearTimeout(this.skipTimer);
    this.skipTimer = setTimeout(() => {
      if (token === this.loadToken && usePlayer.getState().status === "error" && !this.steered({ type: "ended" })) this.advance(true);
    }, SKIP_BROKEN_AFTER_MS);
  }

  // ---- the next song on the other deck -----------------------------------------------

  private nearEnd(audio: HTMLAudioElement): void {
    // a stream that does not tell its length: the length the service gave for the song
    const duration = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : usePlayer.getState().durationMs / 1000;
    if (!Number.isFinite(duration) || duration <= 0) return;
    const left = (duration - audio.currentTime) * 1000;
    const fade = useSettings.getState().crossfade;
    // the spare deck still holds the song fading out: prepare once the fade is over
    if (left < PREPARE_BEFORE_MS + fade * 1000 && !this.prepared && !this.transitioning) void this.prepareNext();
    if (fade > 0 && !this.following && !this.transitioning && this.prepared?.ready && left <= fade * 1000 && usePlayer.getState().repeat !== "one") {
      this.transition(Math.min(fade, left / 1000));
    }
  }

  private async prepareNext(): Promise<void> {
    const state = usePlayer.getState();
    if (state.repeat === "one") return;
    const index = nextIndex(state, false);
    const track = state.queue[index];
    if (index < 0 || !track || index === state.index || track.id === this.prepareSkip) return;
    const prepared: Prepared = { index, track, ready: false };
    this.prepared = prepared;
    this.prepareAbort?.abort();
    const controller = new AbortController();
    this.prepareAbort = controller;
    try {
      const stream = await resolveStream(track, controller.signal);
      if (this.prepared !== prepared) return;
      if (stream.via) prepared.route = stream.via.source;
      prepared.quality = stream.quality;
      const deck = this.spare;
      unload(deck);
      this.graph.setDeck(deck.audio, 0);
      attach(deck, stream, () => {
        if (this.prepared === prepared) this.prepareFailed();
        // it plays by now
        else if (deck === this.cur && currentTrack()?.id === track.id) this.brokeOff("Поток прервался");
      });
    } catch {
      // not asked for again on every tick until the end: it starts the full way at its turn
      if (this.prepared === prepared) this.prepareFailed();
    }
  }

  /**
   * The next song's first source did not load on the spare deck. Not tried again before its
   * turn (it used to be retried on every tick): then it starts the full way, trying every
   * source.
   */
  private prepareFailed(): void {
    if (this.prepared) this.prepareSkip = this.prepared.track.id;
    this.dropPrepared();
  }

  private dropPrepared(): void {
    this.prepareAbort?.abort();
    this.prepareAbort = null;
    if (this.prepared && !this.transitioning) unload(this.spare);
    this.prepared = null;
  }

  /** hand over to the prepared song: at once (fade 0) or fading over `fade` seconds */
  private transition(fade: number): void {
    const prepared = this.prepared;
    if (!prepared) return;
    const state = usePlayer.getState();
    if (state.queue[prepared.index]?.id !== prepared.track.id) {
      this.dropPrepared();
      this.advance(false);
      return;
    }
    const old = this.cur;
    this.active = 1 - this.active;
    const now = this.cur;
    this.prepared = null;
    this.loadToken++;
    this.applyEffects();
    const smooth = fade > 0.2 && this.graph.canFade;
    if (smooth) {
      this.transitioning = true;
      this.graph.setDeck(now.audio, 0);
      this.graph.fadeDeck(now.audio, 1, fade);
      this.graph.fadeDeck(old.audio, 0, fade);
      clearTimeout(this.fadeTimer);
      this.fadeTimer = setTimeout(() => {
        if (this.transitioning && this.cur === now) this.finishTransition();
      }, fade * 1000 + 150);
    } else {
      this.graph.setDeck(now.audio, 1);
      unload(old);
    }
    usePlayer.setState({ index: prepared.index, status: "playing", positionMs: 0, durationMs: prepared.track.durationMs, error: undefined, route: prepared.route, quality: prepared.quality });
    this.begin(prepared.track);
    void now.audio.play().catch(() => usePlayer.setState({ status: "paused" }));
  }

  /** end a crossfade now: the old song is unloaded, the new one plays at full level */
  private finishTransition(): void {
    clearTimeout(this.fadeTimer);
    this.transitioning = false;
    this.graph.setDeck(this.cur.audio, 1);
    unload(this.spare);
  }

  private applyResume(): void {
    if (!this.resumeAt) return;
    const at = this.resumeAt;
    this.resumeAt = 0;
    this.seekTo(at);
  }
}

export const player = new PlayerEngine();
