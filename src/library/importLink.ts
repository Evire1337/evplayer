import type { Track } from "@/types";
import { resolveSoundCloudUrl } from "@/services/soundcloud/api";
import { youTubeCollection } from "@/services/youtube/music";
import { decodePlaylistCode, extractPlaylistCodes, looksLikePlaylistCode } from "./playlistCode";
import { matchTracks, type NamedTrack } from "./matchTracks";
import { useLibrary } from "./store";
import { useImportProgress } from "./importProgress";
import { toast } from "@/ui/toasts";
import { isYandexMusicUrl, parseYandexLink, yandexCollection } from "@/services/yandex/music";
import { hasSpotifyAccess, spotifyCollection } from "@/services/spotify/webApi";
import { spotifyGuestPlaylist } from "@/services/spotify/guest";
import { useNavigation } from "@/ui/navigation";
import { looksLikeTrackList, parseTrackList } from "./trackList";

// "Import by link": paste a playlist, album or track link from a service and it becomes
// one of your playlists.

export type LinkKind = "soundcloud" | "youtube" | "spotify" | "deezer" | "yandex" | "code" | "apple" | null;

export function linkKind(text: string): LinkKind {
  const value = text.trim();
  if (looksLikePlaylistCode(value)) return "code";
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return null;
  }
  const host = url.hostname.replace(/^www\./, "").replace(/^m\./, "");
  if (host === "soundcloud.com" || host === "on.soundcloud.com") return "soundcloud";
  if (host === "youtube.com" || host === "music.youtube.com" || host === "youtu.be") return "youtube";
  if (host === "open.spotify.com" || host === "spotify.link") return "spotify";
  if (host === "deezer.com" || host === "link.deezer.com") return "deezer";
  if (host === "music.apple.com") return "apple";
  if (isYandexMusicUrl(url)) return "yandex";
  return null;
}

export const looksLikeLink = (text: string) => linkKind(text) !== null;

interface Fetched {
  title: string;
  description?: string;
  tracks?: Track[];
  named?: NamedTrack[];
  /** the playlist's picture on the service */
  artwork?: string;
  /** the source showed only part of the list */
  truncated?: boolean;
  /** your own picture from an EvPlayer code (a data: url) */
  icon?: string;
  /** an EvPlayer code made from «Понравившиеся» */
  likes?: boolean;
}

async function youtube(url: URL, signal: AbortSignal): Promise<Fetched> {
  const list = url.searchParams.get("list");
  if (list) {
    const c = await youTubeCollection(list.startsWith("VL") ? list : `VL${list}`, signal);
    return { title: c.title, tracks: c.tracks, artwork: c.artwork, description: "Импортировано из YouTube" };
  }
  const id = url.hostname === "youtu.be" ? url.pathname.slice(1) : url.searchParams.get("v");
  if (!id) throw new Error("В ссылке нет видео или плейлиста");
  const res = await fetch(`https://www.youtube.com/oembed?format=json&url=${encodeURIComponent(`https://www.youtube.com/watch?v=${id}`)}`, { signal });
  const info = res.ok ? ((await res.json()) as { title?: string; author_name?: string; thumbnail_url?: string }) : {};
  const track: Track = {
    id: `yt:${id}`,
    source: "youtube",
    title: info.title ?? "YouTube",
    artists: info.author_name ? [{ id: `ytn:${info.author_name}`, name: info.author_name }] : [],
    durationMs: 0,
    artwork: info.thumbnail_url,
    permalink: `https://music.youtube.com/watch?v=${id}`,
  };
  return { title: track.title, tracks: [track] };
}

/**
 * Spotify, best source first: your account / own app (official API), then the guest access
 * of Spotify's web player (whole playlist, no sign-in), then the embed page (100 songs).
 */
async function spotify(url: URL, signal: AbortSignal): Promise<Fetched> {
  let target = url;
  if (url.hostname === "spotify.link") {
    const res = await fetch(url, { signal });
    target = new URL(res.url);
  }
  const m = /\/(playlist|album|track)\/([A-Za-z0-9]+)/.exec(target.pathname);
  if (!m) throw new Error("Ссылка Spotify должна вести на плейлист, альбом или трек");
  if (hasSpotifyAccess()) {
    // the whole list through the official API, page after page
    const full = await spotifyCollection(m[1] as "playlist" | "album" | "track", m[2], signal, (n, total) =>
      useImportProgress.getState().update(`Spotify: прочитано ${n} из ${total}`),
    );
    return { title: full.title, named: full.tracks, artwork: full.artwork, description: "Импортировано из Spotify" };
  }
  const embed = await spotifyEmbed(m[1], m[2], signal);
  if (m[1] === "playlist") {
    try {
      const guest = await spotifyGuestPlaylist(m[2], signal, (n, total) => useImportProgress.getState().update(`Spotify: прочитано ${n} из ${total}`));
      if (guest.tracks.length >= embed.named.length && guest.tracks.length > 0) {
        return { ...embed, named: guest.tracks, truncated: guest.total !== undefined && guest.tracks.length < guest.total };
      }
    } catch (e) {
      if (signal.aborted) throw e;
      // the web player changed or Spotify refused: the embed page below still works
    }
  }
  return embed;
}

/** Spotify's embed page (the one other sites use for the Spotify player): at most 100 songs */
async function spotifyEmbed(kind: string, id: string, signal: AbortSignal): Promise<Fetched & { named: NamedTrack[] }> {
  const res = await fetch(`https://open.spotify.com/embed/${kind}/${id}`, { signal });
  if (!res.ok) throw new Error(`Spotify ответил ${res.status}`);
  const html = await res.text();
  const json = /<script id="__NEXT_DATA__" type="application\/json">(.+?)<\/script>/s.exec(html)?.[1];
  if (!json) throw new Error("Spotify не показал список треков");
  const entity = JSON.parse(json)?.props?.pageProps?.state?.data?.entity as
    | { name?: string; title?: string; subtitle?: string; duration?: number; coverArt?: { sources?: Array<{ url: string; width?: number }> }; trackList?: Array<{ title: string; subtitle: string; duration?: number }> }
    | undefined;
  if (!entity) throw new Error("Spotify не показал список треков");
  const list = entity.trackList?.length
    ? entity.trackList
    : [{ title: entity.name ?? entity.title ?? "", subtitle: entity.subtitle ?? "", duration: entity.duration }];
  const named = list
    .filter((t) => t.title)
    .map((t) => ({ title: t.title, artists: t.subtitle.split(/,\s*/).filter(Boolean), durationMs: t.duration }));
  // the embed page stops at 100 songs: a longer playlist needs the official API
  const cut = kind === "playlist" && list.length >= 100;
  const covers = entity.coverArt?.sources ?? [];
  const artwork = [...covers].sort((a, b) => (b.width ?? 0) - (a.width ?? 0))[0]?.url;
  return { title: entity.name ?? entity.title ?? "Spotify", named, artwork, description: "Импортировано из Spotify", truncated: cut };
}

async function deezer(url: URL, signal: AbortSignal): Promise<Fetched> {
  let target = url;
  if (url.hostname === "link.deezer.com") {
    const res = await fetch(url, { signal });
    target = new URL(res.url);
  }
  const m = /\/(playlist|album|track)\/(\d+)/.exec(target.pathname);
  if (!m) throw new Error("Ссылка Deezer должна вести на плейлист, альбом или трек");
  const res = await fetch(`https://api.deezer.com/${m[1]}/${m[2]}`, { signal });
  const body = (await res.json()) as {
    title?: string;
    error?: { message?: string };
    duration?: number;
    artist?: { name: string };
    picture_xl?: string;
    cover_xl?: string;
    tracks?: { data?: Array<{ title: string; duration: number; artist?: { name: string } }> };
  };
  if (body.error) throw new Error(body.error.message ?? "Deezer не нашёл ссылку");
  const rows = m[1] === "track" ? [{ title: body.title ?? "", duration: body.duration ?? 0, artist: body.artist }] : (body.tracks?.data ?? []);
  return {
    title: body.title ?? "Deezer",
    artwork: body.picture_xl ?? body.cover_xl,
    description: "Импортировано из Deezer",
    named: rows.map((t) => ({ title: t.title, artists: t.artist ? [t.artist.name] : [], durationMs: t.duration * 1000 })),
  };
}

async function fetchLink(text: string, signal: AbortSignal): Promise<Fetched> {
  const kind = linkKind(text);
  // a pasted list of songs (from a VK playlist page, notes, a message)
  if (!kind && looksLikeTrackList(text)) {
    return { title: "Импорт списком", named: parseTrackList(text), description: "Импортировано списком песен" };
  }
  if (kind === "code") {
    const shared = await decodePlaylistCode(text.trim());
    return { title: shared.title, description: shared.description, tracks: shared.tracks, icon: shared.icon, likes: shared.likes };
  }
  const url = new URL(text.trim());
  switch (kind) {
    case "soundcloud": {
      const { title, tracks, artwork } = await resolveSoundCloudUrl(url.toString(), signal);
      return { title, tracks, artwork, description: "Импортировано из SoundCloud" };
    }
    case "youtube":
      return youtube(url, signal);
    case "spotify":
      return spotify(url, signal);
    case "deezer":
      return deezer(url, signal);
    case "yandex": {
      const link = parseYandexLink(url.toString());
      if (!link) throw new Error("Ссылка Яндекс Музыки должна вести на плейлист, альбом, трек или профиль");
      const { title, tracks } = await yandexCollection(link, signal);
      return { title, named: tracks, description: "Импортировано из Яндекс Музыки" };
    }
    case "apple":
      throw new Error("Apple Music не даёт читать плейлисты без своего аккаунта разработчика. Экспортируйте плейлист в Spotify или вставьте названия вручную.");
    default:
      throw new Error("Эту ссылку не получилось распознать");
  }
}

let running: AbortController | null = null;

/** where an import goes: a new playlist, or added to «Понравившиеся» */
export type ImportTarget = "playlist" | "likes";

/** what a shared list is called as a playlist: someone else's likes under their own name would look like yours */
export const sharedTitle = (title: string, likes?: boolean): string => (likes || title.trim() === "Понравившиеся" ? "Лайки друга" : title);

function songsWord(n: number): string {
  const d = n % 10;
  const dd = n % 100;
  if (d === 1 && dd !== 11) return `${n} трек`;
  if (d >= 2 && d <= 4 && (dd < 12 || dd > 14)) return `${n} трека`;
  return `${n} треков`;
}

/**
 * fetch the link or read the code, match songs if needed, then save it as a new playlist
 * and open it. A code made from someone's likes becomes a playlist too: a friend's songs go into
 * your likes only when you ask for it («Понравившиеся» → «Вставить код или ссылку»).
 */
/** several codes pasted at once (a text file with all the playlists): each becomes its own playlist */
async function importManyCodes(codes: string[], target?: ImportTarget): Promise<void> {
  running?.abort();
  const controller = new AbortController();
  running = controller;
  const progress = useImportProgress.getState();
  progress.start(`Читаю коды: 0 из ${codes.length}`, () => controller.abort());
  let lists = 0;
  let songs = 0;
  let broken = 0;
  let last: string | undefined;
  for (const [n, code] of codes.entries()) {
    if (controller.signal.aborted) return;
    progress.update(`Читаю коды: ${n + 1} из ${codes.length}`);
    try {
      const shared = await decodePlaylistCode(code);
      if (!shared.tracks.length) continue;
      const lib = useLibrary.getState();
      if (target === "likes") {
        songs += lib.addLikes(shared.tracks);
      } else {
        const playlist = lib.createPlaylist(sharedTitle(shared.title, shared.likes), shared.description);
        if (shared.icon) lib.updatePlaylist(playlist.id, { icon: shared.icon });
        lib.addToPlaylist(playlist.id, shared.tracks);
        songs += shared.tracks.length;
        lists++;
        last = playlist.id;
      }
    } catch {
      broken++;
    }
  }
  const summary = `Плейлистов: ${lists}, песен: ${songs}${broken ? `, не прочиталось кодов: ${broken}` : ""}`;
  if (last) useNavigation.getState().go("library");
  toast(summary);
  progress.finish({ ok: lists + songs > 0, text: lists + songs > 0 ? `Готово · ${summary}` : "Ни один код не прочитался. Скопируйте их целиком, начиная с EVP." });
}

export async function importFromLink(text: string, target?: ImportTarget): Promise<void> {
  const codes = extractPlaylistCodes(text);
  if (codes.length > 1) return importManyCodes(codes, target);
  running?.abort();
  const controller = new AbortController();
  running = controller;
  const progress = useImportProgress.getState();
  const isCode = linkKind(text) === "code";
  const isList = !linkKind(text) && looksLikeTrackList(text);
  progress.start(isCode ? "Читаю код…" : isList ? "Читаю список…" : "Читаю ссылку…", () => controller.abort());
  try {
    const fetched = await fetchLink(text, controller.signal);
    let tracks = fetched.tracks ?? [];
    if (fetched.named?.length) {
      progress.update(`Ищу песни: 0 из ${fetched.named.length}`);
      tracks = await matchTracks(fetched.named, {
        signal: controller.signal,
        onProgress: (p) => progress.update(`Ищу песни: ${p.done} из ${p.total} (найдено ${p.found})`),
      });
    }
    if (controller.signal.aborted) return;
    if (!tracks.length) throw new Error("В ссылке не нашлось треков, которые можно слушать");
    progress.update(`Сохраняю: ${tracks.length} из ${tracks.length}`);
    const lib = useLibrary.getState();
    const missed = fetched.named ? fetched.named.length - tracks.length : 0;
    const missedNote = missed > 0 ? `, ${missed} не нашлось` : "";
    let summary: string;
    const title = sharedTitle(fetched.title, fetched.likes);
    if (target === "likes") {
      const added = lib.addLikes(tracks);
      const already = tracks.length - added;
      summary = `В «Понравившиеся» добавлено ${songsWord(added)}${already > 0 ? ` (${already} уже были)` : ""}${missedNote}`;
      useNavigation.getState().go("playlist", "likes");
    } else {
      const playlist = lib.createPlaylist(title, fetched.description);
      const icon = fetched.icon ?? (fetched.artwork && /^https:/.test(fetched.artwork) ? fetched.artwork : undefined);
      if (icon) lib.updatePlaylist(playlist.id, { icon });
      lib.addToPlaylist(playlist.id, tracks);
      summary = `Плейлист «${title}»: ${songsWord(tracks.length)}${missedNote}`;
      useNavigation.getState().go("playlist", playlist.id);
    }
    toast(summary);
    progress.finish({ ok: true, text: `Готово · ${summary}` });
    if (fetched.truncated) {
      toast("Без входа Spotify показывает по ссылке только первые 100 треков. Войдите через Spotify в Настройки → Сервисы — и импорт заберёт плейлист целиком", "error");
    }
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    // replaced by a newer import: the panel is that one's now
    if (running !== controller) return;
    if (controller.signal.aborted) progress.finish({ ok: false, text: "Загрузка отменена" });
    else {
      // the progress panel shows the failure: a toast with the same words would say it twice
      progress.finish({ ok: false, text: `Не загрузилось: ${message}` });
    }
  } finally {
    if (running === controller) {
      running = null;
      // cancelled before anything was saved
      if (useImportProgress.getState().text !== null) progress.finish({ ok: false, text: "Загрузка отменена" });
    }
  }
}
