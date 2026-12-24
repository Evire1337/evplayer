import type { Track } from "@/types";

// Finding the same song on another service: YouTube tracks first look for the SoundCloud
// upload, so they play through our own audio path (equalizer, speed, reverb all work).

const NOISE = /\((?:official|lyrics?|audio|video|music video|hd|hq|4k|visuali[sz]er|клип|текст|премьера)[^)]*\)|\[(?:[^\]]*)\]|official (?:music )?video|lyric video|official audio/gi;
/** what re-uploaders add to a title: "(ALL CREDITS TO mikeeysmind) not my song" */
const REUPLOAD = /\(?\s*(?:all )?credits? (?:go(?:es)? )?to [^)]*\)?|\bnot my (?:song|music|track)\b|\bno copyright(?: infringement)?(?: intended)?\b|\bi do not own (?:this|the) (?:song|music)\b/gi;

export function simplify(value: string): string {
  return value
    .toLowerCase()
    .replace(NOISE, " ")
    .replace(REUPLOAD, " ")
    .replace(/\b(?:feat|ft|prod)\.?\s.*$/i, " ")
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

function words(value: string): Set<string> {
  return new Set(simplify(value).split(" ").filter((w) => w.length > 1 || /\d/.test(w)));
}

function overlap(a: Set<string>, b: Set<string>): number {
  if (!a.size || !b.size) return 0;
  let shared = 0;
  for (const w of a) if (b.has(w)) shared++;
  return shared / Math.min(a.size, b.size);
}

/** "Artist - Title" uploads put the artist into the title: split it back out */
export function splitTitle(track: Pick<Track, "title" | "artists">): { title: string; artist: string } {
  const m = /^(.+?)\s+[-–—]\s+(.+)$/.exec(track.title);
  if (m) return { artist: m[1], title: m[2] };
  return { artist: track.artists[0]?.name ?? "", title: track.title };
}

/** a whole word (or words) in any alphabet: \b only knows Latin letters */
const word = (pattern: string) => new RegExp(`(?<![\\p{L}\\p{N}])(?:${pattern})(?![\\p{L}\\p{N}])`, "u");

/** markers of another version of a song: a remix, a cover, sped up, an edit… */
const VERSION_TAGS: Array<[string, RegExp]> = [
  ["remix", word("remix|rmx|ремикс")],
  ["cover", word("cover|кавер")],
  ["sped", word("sped|speed ?up|ускор\\p{L}*")],
  ["slowed", word("slowed|замедл\\p{L}*")],
  ["reverb", word("reverb")],
  ["nightcore", word("nightcore")],
  ["live", word("live|концерт\\p{L}*")],
  ["instrumental", word("instrumental|минус|минусовка")],
  ["karaoke", word("karaoke|караоке")],
  ["8d", word("8d")],
  // "radio edit" / "clean edit" are the same song
  ["edit", word("(?<!radio |clean |explicit )edit")],
  ["bootleg", word("bootleg")],
  ["flip", word("flip")],
  ["mashup", word("mash ?up|мэшап")],
  ["phonk", word("phonk|фонк")],
  ["vip", word("vip")],
  ["rework", word("rework|remake")],
  ["bass", word("bass ?boost(?:ed)?")],
  ["acoustic", word("acoustic|акустик\\p{L}*")],
  // "Club Mix", "Extended Mix", but not "Original Mix"
  ["mix", word("(?<!original )mix")],
  // sound-alikes and fan takes: the same title by someone else, often with the artist in the name
  ["parody", word("parody|parodie|пародия|пародии")],
  ["tribute", word("tribute|трибьют")],
  ["imitation", word("in the style of|made famous by|originally performed by|type beat|в стиле")],
  ["lofi", word("lo-?fi|лофи")],
  ["tiktok", word("tik ?tok|тик ?ток")],
  ["fanmade", word("fan ?made")],
];

export function versionTags(title: string): Set<string> {
  const t = title.toLowerCase().replace(/ё/g, "е");
  return new Set(VERSION_TAGS.filter(([, re]) => re.test(t)).map(([tag]) => tag));
}

/**
 * Good enough to play in place of the song: a close match of about the same length.
 * (bestMatch's threshold is for finding the song at all, e.g. when importing a list.)
 */
export function isSameRecording(wanted: Track, candidate: Track, options: { anyArtist?: boolean } = {}): boolean {
  const diff = wanted.durationMs && candidate.durationMs ? Math.abs(wanted.durationMs - candidate.durationMs) : Infinity;
  if (isOriginal(wanted, candidate)) return true;
  if (diff !== Infinity && diff > 15000) return false;
  if (matchScore(wanted, candidate) >= 0.8) return true;
  // the very same title, as long to a few seconds, and not another version: the same song even
  // when the artist is written differently. Only where the caller says the candidates are a
  // catalogue (YouTube Music songs) and the wanted artist is just an uploader's name: among
  // SoundCloud uploads the same title with any artist is a parody or a stranger's song.
  return Boolean(options.anyArtist) && diff < 3000 && titleScore(wanted, candidate) === 1 && sameVersion(wanted, candidate);
}

/** 0..1: does the candidate name the wanted artist, as its artist or in its title */
export function artistScore(wanted: Track, candidate: Track): number {
  return nameOverlap(words(splitTitle(wanted).artist), words(`${candidate.artists.map((a) => a.name).join(" ")} ${candidate.title}`));
}

const artistNames = (track: Track) => track.artists.map((a) => a.name).join(" ");

/**
 * What a bracket may say without being another version: how the release is named, who is on
 * it, its year.
 */
const PLAIN_BRACKET_WORDS = new Set([
  "remaster", "remastered", "radio", "edit", "version", "original", "explicit", "clean", "single", "album", "deluxe", "bonus", "track",
  "mono", "stereo", "official", "audio", "video", "music", "lyric", "lyrics", "visualizer", "visualiser", "hd", "hq", "4k", "from", "the",
  "оригинал", "версия", "официальный", "клип", "текст", "премьера", "сингл",
  // a re-upload's credit line: «(all credits to …)», «(no copyright)»
  "all", "credit", "credits", "go", "goes", "to", "no", "copyright", "not", "my", "song", "own",
]);
/** "(feat. X)", "(prod. by X)", "(with X)", "(при уч. X)": who is on it, not a version */
const ON_IT = ["feat", "ft", "prod", "with", "при уч", "при участии", "w/"];

/**
 * The candidate's brackets say something the wanted song does not: «Школа не нужна
 * (mylancore)», «(Пират)», «(дуэт)» — most often another person's version.
 */
function extraBracket(wanted: Track, candidate: Track): boolean {
  const known = words(`${wanted.title} ${artistNames(wanted)}`);
  const names = words(artistNames(candidate));
  return [...candidate.title.matchAll(/\(([^)]*)\)|\[([^\]]*)\]/g)].some((m) => {
    const inside = (m[1] ?? m[2] ?? "").toLowerCase();
    if (ON_IT.some((p) => inside.trimStart().startsWith(p))) return false;
    return inside
      .split(/[^\p{L}\p{N}]+/u)
      .some((w) => [...w].length > 1 && !/^[0-9]+$/.test(w) && !PLAIN_BRACKET_WORDS.has(w) && !known.has(w) && !names.has(w));
  });
}

/**
 * A recording this long is not a song but a mix, a stream or a video: never a song's
 * "original" unless the song itself is that long.
 */
const SONG_LENGTH_LIMIT_MS = 7 * 60_000;

/** the title without what is in brackets: "VVV (HE'S BACK)" is "vvv" */
const mainTitle = (track: Track) => simplify(splitTitle(track).title.replace(/\([^)]*\)|\[[^\]]*\]/g, " "));

/**
 * The artist's own release of the song: the same artist, the same title (what is in brackets
 * aside) and not another version. It may be much longer: a SoundCloud upload is often a part of
 * the song (a minute of it), and the original is what should play then.
 */
export function isOriginal(wanted: Track, candidate: Track): boolean {
  const title = mainTitle(wanted);
  if (!title || title !== mainTitle(candidate) || !sameTags(wanted, candidate) || extraBracket(wanted, candidate)) return false;
  // the wanted song's own bracket ("(mylancore)") is another version, unless the wanted one is
  // plainly a part of the candidate (a snippet titled "VVV (HE'S BACK)" of "VVV")
  const aPart = wanted.durationMs > 0 && wanted.durationMs < candidate.durationMs * 0.6;
  if (extraBracket(candidate, wanted) && !aPart) return false;
  // about as long, or the wanted one is plainly a part of it; a little longer is an extended mix
  const diff = wanted.durationMs && candidate.durationMs ? Math.abs(wanted.durationMs - candidate.durationMs) : 0;
  if (diff > 15000 && wanted.durationMs > candidate.durationMs * 0.6) return false;
  // much longer is fine for a part of the song (a snippet's full version), not for an
  // eleven-minute video standing in for a two-minute song
  if (diff > 15000 && candidate.durationMs > wanted.durationMs && candidate.durationMs > SONG_LENGTH_LIMIT_MS) return false;
  const artist = words(splitTitle(wanted).artist);
  return nameOverlap(artist, words(candidate.artists.map((a) => a.name).join(" "))) === 1;
}

const sameVersion = (wanted: Track, candidate: Track) => sameTags(wanted, candidate) && !extraBracket(wanted, candidate) && !extraBracket(candidate, wanted);

function sameTags(wanted: Track, candidate: Track): boolean {
  const a = versionTags(wanted.title);
  const b = versionTags(candidate.title);
  return a.size === b.size && [...a].every((tag) => b.has(tag));
}

/** 0..1: all of the wanted title is in the candidate's, and the candidate's has nothing much besides */
function titleScore(wanted: Track, candidate: Track): number {
  const w = splitTitle(wanted);
  const c = splitTitle(candidate);
  // both ways: "Love" is not "Love Me Harder" by the same artist, though every word is there
  const wantedTitle = words(w.title);
  const found = overlap(wantedTitle, words(`${c.title} ${c.artist}`));
  const credited = words(`${c.artist} ${candidate.artists.map((a) => a.name).join(" ")}`);
  const named = new Set([...words(c.title)].filter((x) => !credited.has(x)));
  const extra = named.size ? [...named].filter((x) => wantedTitle.has(x) || words(w.artist).has(x)).length / named.size : 1;
  return found && extra ? (2 * found * extra) / (found + extra) : 0;
}

/** like overlap, but a name inside a longer one counts ("mikeey" in "mikeeysmind") */
function nameOverlap(a: Set<string>, b: Set<string>): number {
  if (!a.size || !b.size) return 0;
  let shared = 0;
  for (const w of a) if ([...b].some((x) => x === w || (Math.min(x.length, w.length) >= 4 && (x.startsWith(w) || w.startsWith(x))))) shared++;
  return shared / Math.min(a.size, b.size);
}

/** 0..1: how sure we are that `candidate` is the same recording as `wanted` */
export function matchScore(wanted: Track, candidate: Track): number {
  const w = splitTitle(wanted);
  const artistWords = words(w.artist);
  const artistScore = nameOverlap(artistWords, words(`${candidate.artists.map((a) => a.name).join(" ")} ${candidate.title}`));
  let score = titleScore(wanted, candidate) * 0.6 + artistScore * 0.3;
  if (wanted.durationMs && candidate.durationMs) {
    // a remix or an edit is usually a different length: that counts for a lot
    const diff = Math.abs(wanted.durationMs - candidate.durationMs);
    score += diff < 4000 ? 0.1 : diff < 8000 ? 0.05 : diff < 15000 ? 0 : diff < 30000 ? -0.2 : -0.5;
  }
  // remixes, covers, sped-up versions are different songs unless that is what was asked for;
  // read from the raw title: tags are often in brackets, which simplify() drops
  const wantedTags = versionTags(wanted.title);
  const candidateTags = versionTags(candidate.title);
  for (const tag of new Set([...wantedTags, ...candidateTags])) {
    if (wantedTags.has(tag) !== candidateTags.has(tag)) score -= 0.35;
  }
  // a bracket naming someone else ("(mylancore)") counts as another version too
  if (extraBracket(wanted, candidate) || extraBracket(candidate, wanted)) score -= 0.35;
  return score;
}

/** scores this close are the same quality of match: only then does the uncensored one decide */
const SCORE_TIE = 0.05;

/**
 * Orders copies of one song, best first (for Array.sort): the artist's own release, then the
 * closest match; between matches that are about equally close, the uncensored version. The
 * mark never lifts a worse match over a better one: a remix with the mark is still a remix.
 */
export function copyOrder(wanted: Track, a: Track, b: Track): number {
  const original = Number(isOriginal(wanted, b)) - Number(isOriginal(wanted, a));
  if (original) return original;
  const gap = matchScore(wanted, b) - matchScore(wanted, a);
  if (Math.abs(gap) >= SCORE_TIE) return gap;
  return Number(b.explicit ?? false) - Number(a.explicit ?? false) || gap;
}

/**
 * @param options.requireArtist the candidate must name the wanted artist (a list imported from
 *   another service knows the artist: the same title by someone else is another song)
 * @param options.playable skip what the service gives out only as a preview
 */
export function bestMatch(wanted: Track, candidates: Track[], threshold = 0.72, options: { requireArtist?: boolean; playable?: boolean } = {}): Track | null {
  let best: Track | null = null;
  let bestScore = threshold;
  for (const candidate of candidates) {
    if (options.playable && candidate.preview) continue;
    if (options.requireArtist && wanted.artists.length && artistScore(wanted, candidate) < 0.5) continue;
    const score = matchScore(wanted, candidate);
    // on a tie the later one wins, unless the earlier is the uncensored version
    if (score > bestScore || (score === bestScore && !(best?.explicit && !candidate.explicit))) {
      best = candidate;
      bestScore = score;
    }
  }
  return best;
}

export function searchQueryFor(track: Pick<Track, "title" | "artists">): string {
  const { artist, title } = splitTitle(track);
  return `${simplify(artist)} ${simplify(title)}`.trim();
}
