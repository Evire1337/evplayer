import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { useVisible } from "@/app/visibility";
import { listeningData } from "@/stats/listeningStats";
import { usePlayer } from "@/player/store";
import { IconClose, IconMute, IconPause, IconPlay, IconVolume } from "@/ui/components/Icons";
import { closeOnBack } from "@/ui/navigation";
import { coverPalette, fade, lighten, loadCover, type Palette } from "./cover";
import { SCREEN_MS, useCalm, useScreenTimer } from "./motion";
import { endRecapMusic, musicOf, silenceRecapMusic, startRecapMusic, type RecapMusic } from "./music";
import { yearRecap } from "./recap";
import { SCREENS, TooEarly } from "./screens";
import { closeRecap, useRecap } from "./store";

// «Итоги года» on the whole window: screens that follow one another by themselves. A press on
// the right goes on, on the left third goes back, holding stops the time; the keys do the
// same. The keys the player shares (space, arrows) do not reach it here; it waits while the
// year's own songs play under the screens (music.ts).

/** pressed for longer than this, it was a hold to read, not a tap to go on */
const HOLD_MS = 260;

/** the colours of the song of the year's cover, once it is loaded */
function useCoverPalette(url: string | undefined): Palette | null {
  const [palette, setPalette] = useState<Palette | null>(null);
  useEffect(() => {
    let current = true;
    void loadCover(url).then((img) => current && setPalette(img && coverPalette(img)));
    return () => {
      current = false;
    };
  }, [url]);
  return palette;
}

function Scenery({ colors: [dark, bright], variant, onShown }: { colors: Palette; variant: number; onShown?: () => void }) {
  const style = { "--dark": dark, "--b1": fade(bright, 0.95), "--b2": fade(bright, 0.55), "--b3": fade(bright, 0.16), "--b4": fade(bright, 0) } as CSSProperties;
  return (
    <div className={`recap-scenery v${variant % 4}`} style={style} aria-hidden="true" onAnimationEnd={(e) => e.target === e.currentTarget && onShown?.()}>
      <i /><i /><i />
    </div>
  );
}

export default function RecapDialog() {
  const year = useRecap((s) => s.year);
  const savedIndex = useRecap((s) => s.index);
  // counted once: a song playing meanwhile must not change the numbers under the eyes
  const recap = useMemo(() => yearRecap(listeningData(), year), [year]);
  const screens = useMemo(() => (recap.enough ? SCREENS.filter((s) => s.has(recap)) : []), [recap]);
  const index = Math.min(savedIndex, Math.max(0, screens.length - 1));
  const screen = screens[index] as (typeof screens)[number] | undefined;
  const last = index >= screens.length - 1;

  const calm = useCalm();
  const visible = useVisible((s) => s.visible);
  const [held, setHeld] = useState(false);
  const [paused, setPaused] = useState(false);
  /** grows when the same screen is shown from its start again */
  const [take, setTake] = useState(0);
  const root = useRef<HTMLDivElement>(null);

  const show = useCallback(
    (next: number) => {
      const target = Math.max(0, Math.min(screens.length - 1, next));
      if (target === useRecap.getState().index) {
        // back on the first screen plays it again; there is nothing after the last one
        if (next < 0) setTake((n) => n + 1);
        return;
      }
      setPaused(false);
      useRecap.setState({ index: target });
    },
    [screens],
  );
  const step = useCallback((by: 1 | -1) => show(useRecap.getState().index + by), [show]);

  const still = held || paused || !visible;
  const key = `${screen?.id}:${take}`;
  useScreenTimer(key, Boolean(screen) && !last && !still, () => step(1));

  // the year's songs under the screens
  const silent = useRecap((s) => s.silent);
  const [music, setMusic] = useState<RecapMusic | null>(null);
  useEffect(() => {
    if (!recap.enough) return;
    const own = startRecapMusic(useRecap.getState().silent);
    setMusic(own);
    // play pressed elsewhere (the notification, a media key): the player's song it is then
    const off = usePlayer.subscribe((s, before) => {
      if (s.status !== "playing" || before.status === "playing" || useRecap.getState().silent) return;
      own?.close();
      setMusic(null);
    });
    return () => {
      off();
      own?.close();
      // still open: the window is only hidden, and the player keeps waiting
      if (!useRecap.getState().open) endRecapMusic();
    };
  }, [recap]);
  useEffect(() => {
    const track = screen && musicOf(recap, screen.id);
    if (track) music?.play(track);
  }, [music, recap, screen]);
  useEffect(() => {
    if (music) silenceRecapMusic(music, silent || !visible);
  }, [music, silent, visible]);

  // the screen before stays underneath until the new colours have faded in over it
  const palette = useCoverPalette(recap.enough ? recap.topSongs[0]?.track.artwork : undefined);
  const colorsAt = (i: number): Palette => (screens[i].id === "song" && palette ? palette : screens[i].colors);
  const colors = screen ? colorsAt(index) : SCREENS[0].colors;
  const bright = colors[1];
  const [shown, setShown] = useState(index);
  const under = !calm && screen && shown !== index && screens[shown] ? shown : null;

  useEffect(() => closeOnBack(closeRecap), []);

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    root.current?.focus({ preventScroll: true });
    document.documentElement.classList.add("has-recap");
    return () => {
      document.documentElement.classList.remove("has-recap");
      if (before?.isConnected) before.focus({ preventScroll: true });
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const onButton = (e.target as HTMLElement | null)?.closest?.(".recap button");
      if (e.key === "Escape") closeRecap();
      else if (e.key === "ArrowRight") step(1);
      else if (e.key === "ArrowLeft") step(-1);
      else if (e.key === " " && onButton) return;
      else if (e.key === " ") {
        if (!e.repeat) setPaused((p) => !p);
      } else if (e.key === "Tab") {
        // the page behind is covered: the focus stays among the buttons here
        const buttons = [...(root.current?.querySelectorAll<HTMLElement>("button:not(:disabled)") ?? [])];
        if (!buttons.length) return;
        const at = buttons.indexOf(document.activeElement as HTMLElement);
        buttons[(at + (e.shiftKey ? -1 : 1) + buttons.length) % buttons.length].focus();
      } else return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    // before the app's own keys (app/shortcuts.ts), which would pause the music
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [step]);

  const press = useRef<{ id: number; at: number } | null>(null);
  const onPointerDown = (e: React.PointerEvent) => {
    if (!screen || e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    press.current = { id: e.pointerId, at: performance.now() };
    // the finger may leave the window: the release still has to arrive here
    e.currentTarget.setPointerCapture(e.pointerId);
    setHeld(true);
  };
  const onPointerEnd = (e: React.PointerEvent, go: boolean) => {
    const started = press.current;
    if (!started || started.id !== e.pointerId) return;
    press.current = null;
    setHeld(false);
    if (go && performance.now() - started.at < HOLD_MS) step(e.clientX < window.innerWidth / 3 ? -1 : 1);
  };

  return createPortal(
    <div
      ref={root}
      className={`recap${calm ? " is-calm" : ""}${still ? " is-still" : ""}`}
      role="dialog"
      aria-modal="true"
      aria-label="Итоги года"
      tabIndex={-1}
      style={{ "--screen-ms": `${SCREEN_MS}ms` } as CSSProperties}
      onPointerDown={onPointerDown}
      onPointerUp={(e) => onPointerEnd(e, true)}
      onPointerCancel={(e) => onPointerEnd(e, false)}
      onContextMenu={(e) => e.preventDefault()}
    >
      {under !== null && <Scenery key={screens[under].id} colors={colorsAt(under)} variant={under} />}
      <Scenery key={screen?.id ?? "early"} colors={colors} variant={index} onShown={() => setShown(index)} />
      <div key={key} className={`recap-screen is-${screen?.id ?? "early"}`} style={{ "--tint": lighten(bright, 0.55), "--bar": fade(bright, 0.62) } as CSSProperties}>
        {screen ? <screen.View r={recap} calm={calm} restart={() => show(0)} /> : <TooEarly />}
      </div>
      {/* the window has no frame of its own: it is moved by this strip */}
      <div className="recap-drag" data-tauri-drag-region />
      <header className="recap-head">
        {screens.length > 0 && (
          <span className="recap-progress" aria-hidden="true">
            {screens.map((s, i) => (
              <span key={s.id} className={i < index || (i === index && last) ? "is-done" : ""}>{i === index && !last && <i key={key} />}</span>
            ))}
          </span>
        )}
        <span className="recap-controls">
          {screen && music && (
            <button type="button" className="recap-round" aria-label={silent ? "Включить музыку" : "Без музыки"} onClick={() => useRecap.setState({ silent: !silent })}>{silent ? <IconMute size={18} /> : <IconVolume size={18} />}</button>
          )}
          {screen && !last && (
            <button type="button" className="recap-round" aria-label={paused ? "Продолжить" : "Пауза"} onClick={() => setPaused((p) => !p)}>{paused ? <IconPlay size={18} /> : <IconPause size={18} />}</button>
          )}
          <button type="button" className="recap-round" aria-label="Закрыть" onClick={closeRecap}><IconClose size={20} /></button>
        </span>
      </header>
    </div>,
    document.body,
  );
}
