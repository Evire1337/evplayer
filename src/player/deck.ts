import Hls from "hls.js";
import { useEqualizerStore } from "@/equalizer/eqStore";
import { isPhone } from "@/platform/device";
import { mediaStream } from "@/platform/net";
import { useSettings } from "@/settings/store";
import { useEffects } from "./effects";

// One of the player's two <audio> "decks": HLS streams go through hls.js, plain files play
// directly. Which deck plays what is the engine's business (engine.ts).

/** a source that has not started playing by then counts as not working */
const START_TIMEOUT_MS = 20_000;

export interface Deck {
  audio: HTMLAudioElement;
  hls: Hls | null;
}

export interface Stream {
  url: string;
  hls: boolean;
}

export function makeDeck(volume: number): Deck {
  const audio = new Audio();
  audio.crossOrigin = "anonymous";
  audio.preload = "auto";
  audio.volume = volume;
  return { audio, hls: null };
}

export function attach(deck: Deck, stream: Stream, onFatal: () => void): void {
  if (stream.hls && Hls.isSupported()) {
    // a long buffer: in the background (a phone in another app) the page's timers are
    // slowed down, and with only half a minute buffered the sound ran dry and stuttered
    const hls = new Hls({ enableWorker: true, maxBufferLength: 120, maxMaxBufferLength: 180, backBufferLength: 20 });
    deck.hls = hls;
    hls.loadSource(stream.url);
    hls.attachMedia(deck.audio);
    hls.on(Hls.Events.ERROR, (_event, data) => data.fatal && onFatal());
  } else {
    // service addresses go through the app's proxy so the sound can pass the equalizer
    deck.audio.src = mediaStream(stream.url);
    deck.audio.load();
  }
}

/**
 * Attach a source and wait until it really plays (or fails, or takes too long).
 * `beforePlay` runs between the two; `onBroken`: the stream broke after it had started.
 */
export function startDeck(deck: Deck, stream: Stream, beforePlay: () => void, onBroken: () => void): Promise<void> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const settle = (error?: unknown) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      deck.audio.removeEventListener("error", onError);
      if (error) reject(error);
      else resolve();
    };
    const onError = () => settle(new Error("Не удалось открыть трек"));
    const timer = setTimeout(() => settle(new Error("Трек слишком долго не начинается")), START_TIMEOUT_MS);
    deck.audio.addEventListener("error", onError);
    // a stream that breaks before it starts: the next source; after: the next song
    attach(deck, stream, () => {
      if (!settled) settle(new Error("Поток не открылся"));
      else onBroken();
    });
    beforePlay();
    deck.audio.play().then(() => settle(), settle);
  });
}

export function unload(deck: Deck): void {
  if (deck.hls) {
    deck.hls.destroy();
    deck.hls = null;
  }
  deck.audio.pause();
  if (deck.audio.getAttribute("src")) {
    deck.audio.removeAttribute("src");
    deck.audio.load();
  }
}

/**
 * Whether the sound has to go through the page's sound graph (equalizer, volume levelling,
 * pitch, reverb, crossfade). A phone that uses none of these plays through Android's own
 * audio path, which keeps going smoothly in the background (the graph can crackle there when
 * Android slows the page down). Once wired in, the graph stays until the app restarts.
 */
export function needsSoundGraph(): boolean {
  if (!isPhone) return true;
  const eq = useEqualizerStore.getState();
  const fx = useEffects.getState();
  return eq.enabled || eq.normalize || fx.reverb || (!fx.linked && fx.pitch !== 0) || useSettings.getState().crossfade > 0;
}
