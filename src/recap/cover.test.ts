import { describe, expect, it } from "vitest";
import { paletteOf } from "./cover";

const pixels = (...colours: Array<[number, number, number, number]>) => colours.flatMap(([r, g, b, times]) => Array.from({ length: times }, () => [r, g, b, 255]).flat());
const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));

describe("the colours of a cover", () => {
  it("are a dark and a bright shade of its colour, not of the black around it", () => {
    const [dark, bright] = paletteOf(pixels([5, 5, 5, 80], [220, 30, 40, 20]))!;
    const [r, g, b] = rgb(bright);
    expect(r).toBeGreaterThan(200);
    expect(Math.max(g, b)).toBeLessThan(r - 60);
    expect(Math.max(...rgb(dark))).toBeLessThan(70);
  });

  it("are not taken from a black-and-white cover", () => {
    expect(paletteOf(pixels([10, 10, 10, 50], [240, 240, 240, 50]))).toBeNull();
    expect(paletteOf([])).toBeNull();
  });
});
