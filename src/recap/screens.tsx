import { Fragment, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { currentLang, localeOf } from "@/i18n/lang";
import { translate } from "@/i18n/translate";
import logo from "@/logo.svg";
import { useLibrary } from "@/library/store";
import { formatListenTime } from "@/stats/format";
import Artwork from "@/ui/components/Artwork";
import { IconDownload, IconListPlus, IconRefresh, IconUser } from "@/ui/components/Icons";
import { artistLine } from "@/ui/format";
import { toast } from "@/ui/toasts";
import { CharacterSign, Dial, ShareRing, Shell } from "./art";
import { CARD_HEIGHT, CARD_WIDTH, cardPng, drawCard } from "./card";
import type { Palette } from "./cover";
import { useCountUp } from "./motion";
import { character, characterFacts, type CharacterId, type YearRecap } from "./recap";
import { savePicture } from "./save";
import { dateOf, dayInWords, daysAndHours, minutesOf, minutesWord, number, percent, playsLabel, timesWord, word } from "./words";

// The ten screens of «Итоги года» (docs/year-recap.md has the table). A screen is its two
// colours and what is on it; RecapDialog.tsx shows them one after another.

export interface ScreenProps {
  r: YearRecap;
  /** nothing moves: numbers and lines are simply there */
  calm: boolean;
  restart: () => void;
}

export interface Screen {
  id: string;
  colors: Palette;
  /** there is something to show on it */
  has: (r: YearRecap) => boolean;
  View: (props: ScreenProps) => ReactNode;
}

/** how many songs go to the playlist «Мой 2026» */
const PLAYLIST_SONGS = 50;

/** a line that comes up from below in its turn */
const turn = (i: number, more?: CSSProperties) => ({ "--i": i, ...more }) as CSSProperties;

/** a number across the screen: as large as its digits allow */
function Big({ value, calm, i, max }: { value: number; calm: boolean; i: number; max?: string }) {
  const shown = useCountUp(value, calm);
  const final = number(value);
  return (
    <span className="recap-big rise" role="img" aria-label={final} style={turn(i, { "--chars": final.length, ...(max ? { "--max": max } : {}) } as CSSProperties)}>
      {number(shown)}
    </span>
  );
}

function Fact({ value, label, i }: { value: string; label: string; i: number }) {
  return (
    <span className="recap-fact rise" style={turn(i)}>
      <b>{value}</b>
      <span>{label}</span>
    </span>
  );
}

/** the width of the longest word in letter heights (capitals are wider): it has to fit the line */
const wordWidth = (text: string) => Math.max(...text.split(/\s+/).map((w) => w.length * (w === w.toUpperCase() ? 0.76 : 0.64))).toFixed(2);

/**
 * A title or a name as large as it can be: long ones get smaller letters, so they stay whole
 * for longer.
 */
function Name({ text, i }: { text: string; i: number }) {
  const size = text.length > 44 ? " is-long" : text.length > 20 ? " is-mid" : "";
  return <span className={`recap-name rise${size}`} style={turn(i, { "--word": wordWidth(text) } as CSSProperties)} data-no-translate>{text}</span>;
}

function Intro({ r }: ScreenProps) {
  return (
    <>
      <Shell className="is-turning at-corner" />
      <div className="recap-body is-intro">
        <span className="recap-lead rise" style={turn(0)}>Ваш</span>
        <span className="recap-year" aria-label={String(r.year)} role="img">
          {[...String(r.year)].map((digit, i) => (
            <span key={i} className="rise" style={turn(1 + i)}>{digit}</span>
          ))}
        </span>
        <span className="recap-lead rise" style={turn(5)}>в EvPlayer</span>
        {r.lateStart && r.firstDay && (
          <span className="recap-note rise" style={turn(7)}>{`EvPlayer считает с ${dayInWords(dateOf(r.firstDay), r.year)}`}</span>
        )}
      </div>
      <span className="recap-snail" aria-hidden="true">
        <span className="recap-trail" />
        <img src={logo} alt="" draggable={false} />
      </span>
    </>
  );
}

function Time({ r, calm }: ScreenProps) {
  const minutes = minutesOf(r.ms);
  const words = daysAndHours(r.ms);
  return (
    <>
      <Dial />
      <div className="recap-body">
        <span className="recap-lead rise" style={turn(0)}>Вы слушали музыку</span>
        <Big value={minutes} calm={calm} i={1} />
        <span className="recap-unit rise" style={turn(2)}>{minutesWord(minutes)}</span>
        {words && <span className="recap-text rise" style={turn(4)}>{`это ${words} без остановки`}</span>}
        <span className="recap-facts">
          <Fact i={6} value={number(r.activeDays)} label={word(r.activeDays, "день с музыкой", "дня с музыкой", "дней с музыкой")} />
          <Fact i={7} value={number(r.plays)} label={playsLabel(r.plays)} />
        </span>
      </div>
    </>
  );
}

function Songs({ r, calm }: ScreenProps) {
  const covers = [...new Set(r.topSongs.map((s) => s.track.artwork).filter(Boolean))].slice(0, 12) as string[];
  // three columns of the year's covers; with only a few of them the screen is better without
  const columns = covers.length >= 6 ? [0, 1, 2].map((c) => covers.filter((_, i) => i % 3 === c)) : [];
  return (
    <>
      {columns.length > 0 && (
        <span className="recap-wall" aria-hidden="true">
          {columns.map((list, c) => (
            <span key={c} className="recap-wall-column">
              {[...list, ...list].map((src, i) => <span key={i} className="recap-art"><Artwork src={src} size="card" lazy={false} /></span>)}
            </span>
          ))}
        </span>
      )}
      <div className="recap-body is-low">
        <Big value={r.uniqueSongs} calm={calm} i={0} />
        <span className="recap-unit rise" style={turn(1)}>{word(r.uniqueSongs, "разная песня", "разные песни", "разных песен")}</span>
        <span className="recap-facts">
          <Fact i={3} value={number(r.artists.length)} label={word(r.artists.length, "исполнитель", "исполнителя", "исполнителей")} />
          {r.discoveries !== null && r.discoveries > 0 && (
            <Fact i={4} value={number(r.discoveries)} label={word(r.discoveries, "открытие года", "открытия года", "открытий года")} />
          )}
        </span>
      </div>
    </>
  );
}

function TopSong({ r }: ScreenProps) {
  const song = r.topSongs[0];
  const minutes = minutesOf(song.ms);
  return (
    <div className="recap-body is-split">
      <span className="recap-hero rise" style={turn(0)}>
        <span className="recap-disc is-turning" aria-hidden="true" />
        <span className="recap-art"><Artwork src={song.track.artwork} size="full" lazy={false} /></span>
      </span>
      <span className="recap-words">
        <span className="recap-eyebrow rise" style={turn(2)}>Песня года</span>
        <Name text={song.track.title} i={3} />
        <span className="recap-sub rise" style={turn(4)} data-no-translate>{artistLine(song.track.artists)}</span>
        <span className="recap-facts">
          <Fact i={6} value={number(song.plays)} label={timesWord(song.plays)} />
          <Fact i={7} value={number(minutes)} label={minutesWord(minutes)} />
        </span>
        <span className="recap-note rise" style={turn(9)}>{`впервые — ${dayInWords(new Date(song.first), r.year)}`}</span>
      </span>
    </div>
  );
}

function TopSongs({ r }: ScreenProps) {
  return (
    <>
      <Shell className="is-turning at-side" />
      <div className="recap-body">
        <h2 className="recap-title rise" style={turn(0)}>Топ-5 песен</h2>
        <ol className="recap-list">
          {r.topSongs.slice(0, 5).map((song, i) => (
            <li key={song.track.id} className="rise" style={turn(2 + i, { "--row": i } as CSSProperties)}>
              <span className="recap-rank">{i + 1}</span>
              <span className="recap-art"><Artwork src={song.track.artwork} size="card" lazy={false} /></span>
              <span className="recap-row-text" data-no-translate>
                <b>{song.track.title}</b>
                <span>{artistLine(song.track.artists)}</span>
              </span>
              <span className="recap-row-value"><b>{number(song.plays)}</b> <span>{timesWord(song.plays)}</span></span>
            </li>
          ))}
        </ol>
      </div>
    </>
  );
}

/** an artist's picture is the cover of their most played song */
function Portrait({ src }: { src?: string }) {
  return <span className="recap-art is-round">{src ? <Artwork src={src} size="full" lazy={false} /> : <IconUser size={64} />}</span>;
}

function TopArtist({ r }: ScreenProps) {
  const artist = r.artists[0];
  const minutes = minutesOf(artist.ms);
  const share = artist.plays / r.plays;
  return (
    <div className="recap-body is-split is-artist">
      <span className="recap-hero is-round rise" style={turn(0)}>
        <span className="recap-ripples" aria-hidden="true"><i /><i /><i /></span>
        <Portrait src={artist.cover} />
        <ShareRing share={share} />
      </span>
      <span className="recap-words">
        <span className="recap-eyebrow rise" style={turn(2)}>Исполнитель года</span>
        <Name text={artist.name} i={3} />
        <span className="recap-facts">
          <Fact i={5} value={number(minutes)} label={minutesWord(minutes)} />
          <Fact i={6} value={percent(share)} label="всех прослушиваний" />
        </span>
      </span>
    </div>
  );
}

function TopArtists({ r }: ScreenProps) {
  const top = r.artists.slice(0, 5);
  return (
    <>
      <Shell className="is-turning at-side is-mirrored" />
      <div className="recap-body">
        <h2 className="recap-title rise" style={turn(0)}>Топ-5 исполнителей</h2>
        <ol className="recap-list is-artists">
          {top.map((artist, i) => (
            <li key={artist.id + artist.name} className="rise" style={turn(2 + i, { "--row": i } as CSSProperties)}>
              <span className="recap-rank">{i + 1}</span>
              <Portrait src={artist.cover} />
              <span className="recap-row-text">
                <b data-no-translate>{artist.name}</b>
                <span className="recap-track"><i style={{ "--share": artist.ms / Math.max(1, ...top.map((a) => a.ms)) } as CSSProperties} /></span>
              </span>
              <span className="recap-row-value">{formatListenTime(artist.ms)}</span>
            </li>
          ))}
        </ol>
      </div>
    </>
  );
}

function Calendar({ r }: ScreenProps) {
  const max = Math.max(1, ...r.months);
  const best = r.months.indexOf(max);
  return (
    <div className="recap-body is-calendar">
      <h2 className="recap-title rise" style={turn(0)}>Год по месяцам</h2>
      <span className="recap-months">
        {r.months.map((ms, m) => {
          // "сент." and "Sept" are the only names that do not fit in three letters
          const name = new Date(r.year, m, 1).toLocaleDateString(localeOf(currentLang()), { month: "short" }).slice(0, 3);
          return (
            <span key={m} className={`recap-month${m === best ? " is-best" : ""}`} style={turn(m)}>
              <span className="recap-month-room">
                <i style={{ "--share": ms / max } as CSSProperties} className={ms ? "" : "is-empty"}>
                  {m === best && <em>{formatListenTime(ms)}</em>}
                </i>
              </span>
              <span className="recap-month-name" data-no-translate>{name[0]}<span>{name.slice(1)}</span></span>
            </span>
          );
        })}
      </span>
      <span className="recap-facts">
        {r.bestDay && (
          <span className="recap-fact rise" style={turn(8)}>
            <span>Самый музыкальный день</span>
            <b>{dayInWords(dateOf(r.bestDay.day), r.year)}</b>
            <span>{formatListenTime(r.bestDay.ms)}</span>
          </span>
        )}
        <span className="recap-fact rise" style={turn(10)}>
          <span>Музыка без пропусков</span>
          <b>{`${number(r.streak)} ${word(r.streak, "день", "дня", "дней")}`}</b>
          <span>подряд</span>
        </span>
      </span>
    </div>
  );
}

function CharacterScreen({ r }: ScreenProps) {
  const who = character(r);
  const facts = characterFacts(r);
  const rows: Array<{ of: CharacterId; label: string; value: string }> = [
    { of: "repeat", label: "Доля любимой песни", value: percent(facts.song) },
    { of: "fan", label: "Доля любимого исполнителя", value: percent(facts.artist) },
    { of: "marathon", label: "В день с музыкой", value: formatListenTime(facts.perDay) },
    { of: "explorer", label: "Разных песен на 100 прослушиваний", value: String(Math.round(facts.variety * 100)) },
    { of: "daily", label: "Дней подряд", value: number(r.streak) },
  ];
  return (
    <div className="recap-body is-split is-character">
      <span className="recap-hero is-sign rise" style={turn(0)}><CharacterSign id={who.id} /></span>
      <span className="recap-words">
        <span className="recap-eyebrow rise" style={turn(1)}>Ваш характер</span>
        <span className="recap-name is-character rise" style={turn(2, { "--word": wordWidth(translate(who.name, currentLang())) } as CSSProperties)}>{who.name}</span>
        <span className="recap-text rise" style={turn(4)}>{who.text}</span>
        <dl className="recap-table">
          {rows.map((row, i) => (
            <div key={row.of} className={`rise${row.of === who.id ? " is-reason" : ""}`} style={turn(6 + i)}>
              <dt>{row.label}</dt>
              <dd>{row.value}</dd>
            </div>
          ))}
        </dl>
      </span>
    </div>
  );
}

/** «Мой 2026»: made once; asked for again, it only takes the songs it does not have yet */
function makePlaylist(r: YearRecap): void {
  const library = useLibrary.getState();
  const title = `Мой ${r.year}`;
  const songs = r.topSongs.slice(0, PLAYLIST_SONGS).map((s) => s.track);
  const existing = library.playlists.find((p) => p.title === title);
  const added = library.addToPlaylist((existing ?? library.createPlaylist(title)).id, songs);
  toast(!existing ? `Плейлист «${title}» создан` : added ? `Добавлено в «${title}»` : `Уже есть в «${title}»`);
}

function Card({ r, restart }: ScreenProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [ready, setReady] = useState(false);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    const el = canvas.current!;
    const controller = new AbortController();
    drawCard(el, r, controller.signal)
      .then((done) => done && setReady(true))
      .catch((error) => console.warn("[recap card]", error));
    return () => {
      controller.abort();
      // eight megabytes of pixels go now, not when the garbage collector gets to them
      el.width = el.height = 0;
    };
  }, [r]);
  const save = async () => {
    if (!canvas.current || saving) return;
    setSaving(true);
    try {
      const where = await savePicture(`EvPlayer-${r.year}.png`, await cardPng(canvas.current));
      if (where) toast(where === "gallery" ? "Картинка в галерее, в альбоме EvPlayer" : "Картинка сохранена");
    } catch (error) {
      toast(error instanceof Error ? error.message : String(error), "error");
    } finally {
      setSaving(false);
    }
  };
  return (
    <div className="recap-body is-card">
      <canvas ref={canvas} width={CARD_WIDTH} height={CARD_HEIGHT} className={`recap-canvas${ready ? " is-ready" : ""}`} role="img" aria-label="Карточка с итогами года" />
      <span className="recap-actions">
        <span className="recap-title rise" style={turn(1)}>{`Вот и весь ${r.year}`}</span>
        <button type="button" className="recap-button is-main rise" style={turn(3)} disabled={!ready || saving} onClick={() => void save()}><IconDownload size={20} /><span>Сохранить картинку</span></button>
        <button type="button" className="recap-button rise" style={turn(4)} onClick={() => makePlaylist(r)}><IconListPlus size={20} /><span>{`Плейлист „Мой ${r.year}“`}</span></button>
        <button type="button" className="recap-button is-quiet rise" style={turn(5)} onClick={restart}><IconRefresh size={18} /><span>Сначала</span></button>
      </span>
    </div>
  );
}

/** too few plays to say anything about the year */
export function TooEarly() {
  return (
    <Fragment>
      <Shell className="is-turning at-corner" />
      <div className="recap-body is-early">
        <img src={logo} alt="" className="recap-early-snail rise" style={turn(0)} draggable={false} />
        <span className="recap-title rise" style={turn(1)}>{"Послушайте ещё немного\u00a0— и итоги соберутся"}</span>
      </div>
    </Fragment>
  );
}

const always = () => true;

export const SCREENS: Screen[] = [
  { id: "intro", colors: ["#0b3b33", "#6ff0c4"], has: always, View: Intro },
  { id: "time", colors: ["#1b1464", "#7b5cff"], has: (r) => r.ms >= 60_000, View: Time },
  { id: "songs", colors: ["#5b1230", "#ff5c8a"], has: (r) => r.uniqueSongs > 0, View: Songs },
  // the colours are only for a cover that has none of its own (RecapDialog.tsx)
  { id: "song", colors: ["#3a1c00", "#ff9f43"], has: (r) => r.topSongs.length > 0, View: TopSong },
  { id: "top-songs", colors: ["#0a2a4a", "#38b6ff"], has: (r) => r.topSongs.length > 1, View: TopSongs },
  { id: "artist", colors: ["#3d0a4a", "#e05cff"], has: (r) => r.artists.length > 0, View: TopArtist },
  { id: "top-artists", colors: ["#4a2a00", "#ffd166"], has: (r) => r.artists.length > 1, View: TopArtists },
  { id: "calendar", colors: ["#06302a", "#2ee6a6"], has: (r) => r.ms > 0, View: Calendar },
  { id: "character", colors: ["#2a0a0a", "#ff6b4a"], has: always, View: CharacterScreen },
  { id: "card", colors: ["#0b3b33", "#6ff0c4"], has: always, View: Card },
];
