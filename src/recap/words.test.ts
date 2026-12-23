import { afterEach, describe, expect, it } from "vitest";
import { setCurrentLang } from "@/i18n/lang";
import { translate } from "@/i18n/translate";
import { daysAndHours as withNoBreaks, dayInWords, minutesWord, timesWord } from "./words";

const HOUR = 3_600_000;
const daysAndHours = (ms: number) => withNoBreaks(ms)?.replaceAll("\u00a0", " ") ?? null;

describe("the phrases of the recap", () => {
  afterEach(() => setCurrentLang("ru"));

  it("picks the word by the rules of the language on the screen", () => {
    expect([1, 3, 51, 12].map(minutesWord)).toEqual(["минута", "минуты", "минута", "минут"]);
    setCurrentLang("en");
    expect([1, 3, 51].map((n) => translate(minutesWord(n), "en"))).toEqual(["minute", "minutes", "minutes"]);
    expect([1, 2].map((n) => translate(timesWord(n), "en"))).toEqual(["time", "times"]);
  });

  it("says listened time in days and hours, and is silent under an hour", () => {
    expect(daysAndHours((8 * 24 + 13) * HOUR)).toBe("8 суток и 13 часов");
    expect(daysAndHours(25 * HOUR)).toBe("1 сутки и 1 час");
    expect(daysAndHours(48 * HOUR)).toBe("2 суток");
    expect(daysAndHours(22 * HOUR)).toBe("22 часа");
    expect(daysAndHours(HOUR - 1)).toBeNull();
  });

  it("names the year of a date only when it is another one", () => {
    expect(dayInWords(new Date(2026, 2, 3), 2026)).toBe("3 марта");
    expect(dayInWords(new Date(2025, 2, 3), 2026)).toBe("3 марта 2025");
  });

  it("reads in English too", () => {
    expect(translate("это 8 суток и 13 часов без остановки", "en")).toBe("that is 8 days and 13 hours non-stop");
    expect(translate(`это ${withNoBreaks((8 * 24 + 13) * HOUR)} без остановки`, "en")).toBe("that is 8 days and 13 hours non-stop");
    expect(translate("это 1 сутки без остановки", "en")).toBe("that is 1 day non-stop");
    expect(translate("EvPlayer считает с 24 November", "en")).toBe("EvPlayer has been counting since 24 November");
    expect(translate("впервые — 3 March", "en")).toBe("first heard on 3 March");
    expect(translate("Плейлист „Мой 2026“", "en")).toBe('Playlist "My 2026"');
    expect(translate("Ваш 2026 в EvPlayer", "en")).toBe("Your 2026 in EvPlayer");
  });
});
