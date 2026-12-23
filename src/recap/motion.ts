import { useEffect, useRef, useState } from "react";
import { useSettings } from "@/settings/store";

// Time in the recap: how long a screen stays, and the numbers that run up. Nothing here keeps
// a timer once the recap is closed, paused or out of sight.

/** one screen of the stories */
export const SCREEN_MS = 7_000;
const COUNT_MS = 1_200;

const REDUCED = "(prefers-reduced-motion: reduce)";

/** no movement: «Экономия памяти» is on, or the system asks for less motion */
export function useCalm(): boolean {
  const saver = useSettings((s) => s.memorySaver);
  const [reduced, setReduced] = useState(() => window.matchMedia?.(REDUCED).matches ?? false);
  useEffect(() => {
    const query = window.matchMedia?.(REDUCED);
    if (!query) return;
    const update = () => setReduced(query.matches);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);
  return saver || reduced;
}

/** calls `done` when the screen has been up for its time; a pause keeps what is left of it */
export function useScreenTimer(screen: string, running: boolean, done: () => void): void {
  const left = useRef(SCREEN_MS);
  const act = useRef(done);
  act.current = done;
  useEffect(() => {
    left.current = SCREEN_MS;
  }, [screen]);
  useEffect(() => {
    if (!running) return;
    const started = performance.now();
    const timer = setTimeout(() => act.current(), left.current);
    return () => {
      clearTimeout(timer);
      left.current = Math.max(0, left.current - (performance.now() - started));
    };
  }, [screen, running]);
}

/** a number that runs up from zero, fast at first */
export function useCountUp(value: number, calm: boolean): number {
  const [shown, setShown] = useState(calm ? value : 0);
  useEffect(() => {
    if (calm) {
      setShown(value);
      return;
    }
    const started = performance.now();
    let frame = 0;
    const step = (now: number) => {
      const p = Math.min(1, Math.max(0, now - started) / COUNT_MS);
      setShown(Math.round(value * (1 - (1 - p) ** 4)));
      if (p < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [value, calm]);
  return shown;
}
