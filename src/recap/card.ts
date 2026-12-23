import logo from "@/logo.svg";
import { currentLang } from "@/i18n/lang";
import { translate } from "@/i18n/translate";
import { formatListenTime } from "@/stats/format";
import { artistLine } from "@/ui/format";
import { shellPath } from "./art";
import { loadCover } from "./cover";
import { character, type YearRecap } from "./recap";
import { minutesOf, minutesWord, number, playsLabel, timesWord } from "./words";

// The picture to keep and send: one tall card with the whole year on it, drawn on a canvas so
// what the last screen shows is exactly what is saved.

export const CARD_WIDTH = 1080;
export const CARD_HEIGHT = 1920;

const MARGIN = 76;
const FONT = `Onest, "Segoe UI", system-ui, sans-serif`;
const DARK = "#0b3b33";
const BRIGHT = "#6ff0c4";
const INK = "#f3fffa";
const SOFT = "rgba(233, 255, 247, 0.74)";
const WEIGHTS = [500, 600, 800];

/** the page translates itself; a canvas has to be told */
const t = (text: string) => translate(text, currentLang());

type Ctx = CanvasRenderingContext2D;

function font(ctx: Ctx, size: number, weight = 800, spacing = 0): void {
  ctx.font = `${weight} ${size}px ${FONT}`;
  // older engines have no letterSpacing: the text is only a little wider there
  if ("letterSpacing" in ctx) ctx.letterSpacing = `${spacing}px`;
}

/** the text cut to the width with "…" */
function cut(ctx: Ctx, text: string, width: number): string {
  if (ctx.measureText(text).width <= width) return text;
  // by whole characters, so an emoji is never cut in half
  const chars = [...text];
  while (chars.length && ctx.measureText(`${chars.join("").trimEnd()}…`).width > width) chars.pop();
  return `${chars.join("").trimEnd()}…`;
}

/** the text in lines of the width, at most so many; what does not fit ends with "…" */
function wrap(ctx: Ctx, text: string, width: number, max: number): string[] {
  const lines: string[] = [];
  let line = "";
  const words = text.split(/\s+/).filter(Boolean);
  for (let i = 0; i < words.length; i++) {
    const next = line ? `${line} ${words[i]}` : words[i];
    if (!line || ctx.measureText(next).width <= width) {
      line = next;
      continue;
    }
    if (lines.length === max - 1) return [...lines, cut(ctx, [line, ...words.slice(i)].join(" "), width)];
    lines.push(cut(ctx, line, width));
    line = words[i];
  }
  return line ? [...lines, cut(ctx, line, width)] : lines;
}

/** the largest size at which the text fits the width */
function fit(ctx: Ctx, text: string, width: number, size: number, spacing = 0): number {
  let s = size;
  for (font(ctx, s, 800, spacing * s); s > 24 && ctx.measureText(text).width > width; font(ctx, s, 800, spacing * s)) s -= 4;
  return s;
}

function blob(ctx: Ctx, x: number, y: number, r: number, alpha: number): void {
  const g = ctx.createRadialGradient(x, y, 0, x, y, r);
  for (const [at, part] of [[0, 1], [0.35, 0.62], [0.7, 0.18], [1, 0]]) g.addColorStop(at, `rgba(111, 240, 196, ${alpha * part})`);
  ctx.fillStyle = g;
  ctx.fillRect(x - r, y - r, r * 2, r * 2);
}

/** a cover cut to a square or a circle; without one, a gradient of its own in its place */
function picture(ctx: Ctx, img: HTMLImageElement | null, x: number, y: number, size: number, radius: number): void {
  ctx.save();
  ctx.beginPath();
  ctx.roundRect(x, y, size, size, radius);
  ctx.save();
  ctx.shadowColor = "rgba(0, 0, 0, 0.45)";
  ctx.shadowBlur = 60;
  ctx.shadowOffsetY = 24;
  ctx.fillStyle = DARK;
  ctx.fill();
  ctx.restore();
  ctx.clip();
  if (img && img.naturalWidth) {
    const side = Math.min(img.naturalWidth, img.naturalHeight);
    ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, x, y, size, size);
  } else {
    const g = ctx.createLinearGradient(x, y, x + size, y + size);
    g.addColorStop(0, BRIGHT);
    g.addColorStop(1, "#125a4d");
    ctx.fillStyle = g;
    ctx.fillRect(x, y, size, size);
    ctx.translate(x + size * 0.15, y + size * 0.15);
    ctx.scale((size * 0.7) / 1000, (size * 0.7) / 1000);
    ctx.fillStyle = "rgba(4, 34, 28, 0.35)";
    ctx.fill(new Path2D(shellPath()));
  }
  ctx.restore();
}

function label(ctx: Ctx, text: string, x: number, y: number): void {
  font(ctx, 27, 600, 0.5);
  ctx.fillStyle = BRIGHT;
  ctx.fillText(t(text), x, y);
}

/** the logo is an svg of the app's own: it is always there, but its picture loads like any other */
async function loadLogo(): Promise<HTMLImageElement | null> {
  const img = new Image();
  img.src = logo;
  return img.decode().then(() => img, () => null);
}

function background(ctx: Ctx): void {
  const g = ctx.createLinearGradient(0, 0, CARD_WIDTH * 0.4, CARD_HEIGHT);
  g.addColorStop(0, "#0d4a40");
  g.addColorStop(0.55, DARK);
  g.addColorStop(1, "#052420");
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, CARD_WIDTH, CARD_HEIGHT);
  blob(ctx, 1010, 60, 820, 0.62);
  blob(ctx, 40, 1080, 640, 0.24);
  blob(ctx, 980, 1900, 720, 0.4);
  ctx.save();
  ctx.translate(560, -330);
  ctx.rotate(0.35);
  ctx.fillStyle = "rgba(214, 255, 240, 0.13)";
  ctx.fill(new Path2D(shellPath()));
  ctx.restore();
}

/** draws the card on the canvas; false when it was called off before the pictures came */
export async function drawCard(canvas: HTMLCanvasElement, r: YearRecap, signal?: AbortSignal): Promise<boolean> {
  const song = r.topSongs[0];
  const artist = r.artists[0];
  const [songCover, artistCover, snail] = await Promise.all([
    loadCover(song?.track.artwork),
    loadCover(artist?.cover),
    loadLogo(),
    // a canvas does not wait for fonts: drawn too early, the text would be in another one
    ...WEIGHTS.map((w) => document.fonts?.load(`${w} 40px Onest`, "Итоги 2026 Year").catch(() => [])),
  ]);
  if (signal?.aborted) return false;
  canvas.width = CARD_WIDTH;
  canvas.height = CARD_HEIGHT;
  const ctx = canvas.getContext("2d");
  if (!ctx) return false;
  ctx.textBaseline = "alphabetic";
  background(ctx);

  // whose card it is
  if (snail) ctx.drawImage(snail, MARGIN, 70, 82, 62);
  font(ctx, 40, 800, -0.5);
  ctx.fillStyle = INK;
  ctx.fillText("EvPlayer", MARGIN + 102, 116);

  // the year and the minutes
  const inner = CARD_WIDTH - MARGIN * 2;
  font(ctx, 62, 800, -1);
  ctx.fillText(t(`Ваш ${r.year}`), MARGIN, 262);
  const minutes = minutesOf(r.ms);
  const digits = number(minutes);
  const size = fit(ctx, digits, inner, 268, -0.05);
  ctx.fillText(digits, MARGIN - size * 0.04, 262 + 46 + size * 0.72);
  const under = 262 + 46 + size * 0.72;
  font(ctx, 46, 600, -0.5);
  ctx.fillStyle = SOFT;
  ctx.fillText(t(`${minutesWord(minutes)} музыки`), MARGIN, under + 80);

  // the song: cover on the left; the artist: portrait on the right, so the eye goes across
  const songY = under + 150;
  const songSize = 330;
  if (song) {
    picture(ctx, songCover, MARGIN, songY, songSize, 44);
    const x = MARGIN + songSize + 44;
    const width = CARD_WIDTH - MARGIN - x;
    font(ctx, 50, 800, -1);
    const lines = wrap(ctx, song.track.title, width, 3);
    let y = songY + (songSize - (lines.length * 58 + 142)) / 2 + 24;
    label(ctx, "Песня года", x, y);
    y += 66;
    font(ctx, 50, 800, -1);
    ctx.fillStyle = INK;
    for (const line of lines) {
      ctx.fillText(line, x, y);
      y += 58;
    }
    font(ctx, 32, 500);
    ctx.fillStyle = SOFT;
    ctx.fillText(cut(ctx, artistLine(song.track.artists), width), x, y - 4);
    ctx.fillText(`${number(song.plays)} ${t(timesWord(song.plays))}`, x, y + 42);
  }

  const artistY = songY + songSize + 52;
  const artistSize = 220;
  if (artist) {
    const x = CARD_WIDTH - MARGIN - artistSize;
    picture(ctx, artistCover, x, artistY, artistSize, artistSize / 2);
    const width = x - 40 - MARGIN;
    ctx.textAlign = "right";
    label(ctx, "Исполнитель года", x - 40, artistY + 62);
    font(ctx, 56, 800, -1);
    ctx.fillStyle = INK;
    ctx.fillText(cut(ctx, artist.name, width), x - 40, artistY + 126);
    font(ctx, 32, 500);
    ctx.fillStyle = SOFT;
    ctx.fillText(`${t(formatListenTime(artist.ms))} · ${number(artist.plays)} ${t(playsLabel(artist.plays))}`, x - 40, artistY + 174);
    ctx.textAlign = "left";
  }

  // the five songs
  let y = artistY + (artist ? artistSize : 0) + 76;
  label(ctx, "Топ-5 песен", MARGIN, y);
  y += 58;
  for (const [i, row] of r.topSongs.slice(0, 5).entries()) {
    font(ctx, 38, 800);
    ctx.fillStyle = BRIGHT;
    ctx.fillText(String(i + 1), MARGIN, y);
    font(ctx, 28, 500);
    const times = `${number(row.plays)} ${t(timesWord(row.plays))}`;
    const timesWidth = ctx.measureText(times).width;
    ctx.fillStyle = SOFT;
    ctx.textAlign = "right";
    ctx.fillText(times, CARD_WIDTH - MARGIN, y);
    ctx.textAlign = "left";
    const room = inner - 56 - timesWidth - 36;
    font(ctx, 36, 800, -0.3);
    ctx.fillStyle = INK;
    const title = cut(ctx, row.track.title, room);
    ctx.fillText(title, MARGIN + 56, y);
    const left = room - ctx.measureText(title).width - 18;
    font(ctx, 30, 500);
    // the artist follows on the same line when a readable piece of the name fits
    if (left > 90) {
      ctx.fillStyle = SOFT;
      ctx.fillText(cut(ctx, artistLine(row.track.artists), left), MARGIN + 56 + room - left, y);
    }
    y += 58;
  }

  // the character
  const who = character(r);
  const panelY = CARD_HEIGHT - MARGIN - 172;
  ctx.fillStyle = BRIGHT;
  ctx.beginPath();
  ctx.roundRect(MARGIN, panelY, inner, 172, 48);
  ctx.fill();
  ctx.fillStyle = "#06302a";
  const nameSize = fit(ctx, t(who.name), inner - 96, 68, -0.02);
  ctx.fillText(t(who.name), MARGIN + 48, panelY + 54 + nameSize * 0.44);
  font(ctx, 32, 600);
  ctx.fillText(cut(ctx, t(who.text), inner - 96), MARGIN + 48, panelY + 136);
  return true;
}

/** the card as a PNG file */
export function cardPng(canvas: HTMLCanvasElement): Promise<Blob> {
  return new Promise((resolve, reject) => canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("empty picture"))), "image/png"));
}
