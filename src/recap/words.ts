import { currentLang, localeOf } from "@/i18n/lang";
import { plural } from "@/stats/format";

// Phrases of «Итоги года», used by the screens and by the saved picture alike.

const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;

/**
 * The Russian word for a number that stands apart from it. In Russian 21 and 51 take the same
 * word as 1; the dictionary turns that one into the English singular, so English picks by itself.
 */
export const word = (n: number, one: string, few: string, many: string): string =>
  currentLang() === "en" ? (n === 1 ? one : many) : plural(n, one, few, many);

export const minutesOf = (ms: number): number => Math.floor(ms / 60_000);

export const number = (n: number): string => n.toLocaleString(localeOf(currentLang()));

export const percent = (share: number): string => `${Math.round(share * 100)}%`;

/** "8 суток и 13 часов"; null under an hour, when it would only repeat the minutes */
export function daysAndHours(ms: number): string | null {
  const days = Math.floor(ms / DAY_MS);
  const hours = Math.floor((ms % DAY_MS) / HOUR_MS);
  const parts = [];
  // no-break spaces: a line never ends between the number and its word
  if (days) parts.push(`${days}\u00a0${plural(days, "сутки", "суток", "суток")}`);
  if (hours) parts.push(`${hours}\u00a0${plural(hours, "час", "часа", "часов")}`);
  return parts.length ? parts.join(" и ") : null;
}

/** "24 ноября"; the year is named only when it is not the one on the screen */
export function dayInWords(date: Date, year: number): string {
  const locale = localeOf(currentLang());
  const words = date.toLocaleDateString(locale, { day: "numeric", month: "long" });
  return date.getFullYear() === year ? words : `${words} ${date.getFullYear()}`;
}

/** a day of the statistics ("2026-11-24") as a local date */
export const dateOf = (day: string): Date => new Date(`${day}T00:00:00`);

/** "раз" is both one and many, so the English "time" cannot come from the dictionary */
export const timesWord = (n: number): string => (currentLang() === "en" && n === 1 ? "time" : word(n, "раз", "раза", "раз"));
export const minutesWord = (n: number): string => word(n, "минута", "минуты", "минут");
export const playsLabel = (n: number): string => word(n, "прослушивание", "прослушивания", "прослушиваний");
