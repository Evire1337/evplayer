import { isOpenHost, proxied, schemeBase } from "@/platform/net";

// Covers whose pixels are read (the colours of «Песня года», the saved picture): a picture
// from another site would lock the canvas, so services' covers come through the app's own proxy.

const LOAD_TIMEOUT_MS = 8_000;

/** the app may read this picture: drawn here, its own file, or on a host the proxy serves */
function readable(url: string): boolean {
  return /^(data:|blob:)/.test(url) || url.startsWith(schemeBase("evmedia")) || isOpenHost(url);
}

/** the picture, ready to be drawn and read; null when it is not there or not ours to read */
export function loadCover(url: string | undefined): Promise<HTMLImageElement | null> {
  if (!url || !readable(url)) return Promise.resolve(null);
  return new Promise((resolve) => {
    const img = new Image();
    // a cover that never answers must not hold the picture up
    const timer = setTimeout(() => done(null), LOAD_TIMEOUT_MS);
    const done = (result: HTMLImageElement | null) => {
      clearTimeout(timer);
      img.onload = img.onerror = null;
      resolve(result);
    };
    img.onload = () => done(img);
    img.onerror = () => done(null);
    img.crossOrigin = "anonymous";
    img.src = proxied(url);
  });
}

/** dark and bright colour of a screen, as "#rrggbb" */
export type Palette = readonly [dark: string, bright: string];

function toHsl(r: number, g: number, b: number): [number, number, number] {
  const max = Math.max(r, g, b) / 255;
  const min = Math.min(r, g, b) / 255;
  const l = (max + min) / 2;
  const d = max - min;
  if (d === 0) return [0, 0, l];
  const s = d / (1 - Math.abs(2 * l - 1));
  const [R, G, B] = [r / 255, g / 255, b / 255];
  const h = max === R ? ((G - B) / d + 6) % 6 : max === G ? (B - R) / d + 2 : (R - G) / d + 4;
  return [h * 60, Math.min(1, s), l];
}

function toHex(h: number, s: number, l: number): string {
  const a = s * Math.min(l, 1 - l);
  const part = (n: number) => {
    const k = (n + h / 30) % 12;
    const v = l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    return Math.round(v * 255).toString(16).padStart(2, "0");
  };
  return `#${part(0)}${part(8)}${part(4)}`;
}

/** the colour with an opacity, for soft edges */
export const fade = (hex: string, alpha: number): string => `${hex}${Math.round(alpha * 255).toString(16).padStart(2, "0")}`;

/** the colour with white in it: small letters in it stay readable on the dark one */
export const lighten = (hex: string, white: number): string =>
  `#${[1, 3, 5].map((i) => Math.round(parseInt(hex.slice(i, i + 2), 16) * (1 - white) + 255 * white).toString(16).padStart(2, "0")).join("")}`;

const HUE_BUCKETS = 24;

/**
 * The cover's main colour as a dark and a bright shade of it. The most common colour is often
 * the black around a picture, so colourful pixels weigh more; a black-and-white cover gives
 * null (grey would look like a screen that did not load).
 */
export function paletteOf(pixels: ArrayLike<number>): Palette | null {
  const weight = new Array<number>(HUE_BUCKETS).fill(0);
  const saturation = new Array<number>(HUE_BUCKETS).fill(0);
  let count = 0;
  for (let i = 0; i + 3 < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    count++;
    const [h, s, l] = toHsl(pixels[i], pixels[i + 1], pixels[i + 2]);
    // near black and near white have a hue only by accident
    const w = s * (1 - Math.abs(2 * l - 1));
    const bucket = Math.floor((h / 360) * HUE_BUCKETS) % HUE_BUCKETS;
    weight[bucket] += w;
    saturation[bucket] += w * s;
  }
  const best = weight.indexOf(Math.max(...weight));
  if (!count || weight[best] / count < 0.02) return null;
  const hue = ((best + 0.5) / HUE_BUCKETS) * 360;
  const s = saturation[best] / weight[best];
  return [toHex(hue, Math.min(0.75, s), 0.13), toHex(hue, Math.max(0.55, Math.min(0.95, s)), 0.62)];
}

export function coverPalette(img: HTMLImageElement): Palette | null {
  try {
    const side = 32;
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = side;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return null;
    ctx.drawImage(img, 0, 0, side, side);
    return paletteOf(ctx.getImageData(0, 0, side, side).data);
  } catch {
    // unreadable after all: the screen keeps its own colours
    return null;
  }
}
