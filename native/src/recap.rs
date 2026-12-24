//! «Итоги года»: what a year of listening adds up to, from the statistics both builds keep
//! (evplayer.stats.v1). The numbers and their rules are described in docs/year-recap.md, the
//! same for the Tauri build (src/recap/recap.ts); the screens are app/pages/recap.rs.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};

use crate::model::Track;
use crate::stats::{day_key, Data, TopArtist};

/// fewer listens than this say nothing about a year
pub const MIN_PLAYS: u32 = 10;
/// the songs of the playlist «Мой 2026»
pub const PLAYLIST_SONGS: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub track: Track,
    pub plays: u32,
    pub ms: f64,
    /// the first listen ever (local date)
    pub first: Option<NaiveDate>,
}

/// what kind of listener the year shows (the first rule that fits)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    OnRepeat,
    Fan,
    Marathon,
    Explorer,
    EveryDay,
    Lover,
}

impl Character {
    /// (Russian name, its line; English name, its line)
    pub fn words(self) -> [&'static str; 4] {
        match self {
            Character::OnRepeat => ["На репите", "Нашли свою песню и не отпускаете", "On repeat", "You found your song and never let it go"],
            Character::Fan => ["Преданный фанат", "Один исполнитель — и больше никого не нужно", "Devoted fan", "One artist, and nobody else needed"],
            Character::Marathon => ["Марафонец", "Музыка у вас не фон, а целый день", "Marathoner", "Music is not your background, it is your whole day"],
            Character::Explorer => ["Исследователь", "Почти каждый раз — что-то новое", "Explorer", "Almost every time, something new"],
            Character::EveryDay => ["Каждый день", "Ни дня без музыки", "Every day", "Not a day without music"],
            Character::Lover => ["Меломан", "Всего понемногу и со вкусом", "Music lover", "A bit of everything, with taste"],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Recap {
    pub year: i32,
    pub plays: u32,
    pub ms: f64,
    pub unique: usize,
    /// most played first, at most PLAYLIST_SONGS
    pub songs: Vec<Song>,
    /// most played first, at most five
    pub artists: Vec<TopArtist>,
    pub artist_count: usize,
    /// songs first heard this year; None when everything on record is from this year
    pub discoveries: Option<usize>,
    pub active_days: usize,
    pub streak: usize,
    pub best_day: Option<(NaiveDate, f64)>,
    pub months: [f64; 12],
    /// the first day of the year anything is known about
    pub first_day: Option<NaiveDate>,
    pub character: Character,
}

/// the year the recap is about on this day: in January still the one just past
pub fn default_year(today: NaiveDate) -> i32 {
    if today.month() == 1 { today.year() - 1 } else { today.year() }
}

/// the weeks the home page invites to it: December and January
pub fn in_season(today: NaiveDate) -> bool {
    matches!(today.month(), 12 | 1)
}

fn local_day(iso: &str) -> Option<NaiveDate> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|t| t.with_timezone(&chrono::Local).date_naive())
}

pub fn of_year(data: &Data, year: i32) -> Recap {
    let (from, to) = (format!("{year:04}-01-01"), format!("{year:04}-12-31"));
    let mut songs: Vec<Song> = Vec::new();
    let mut days: std::collections::BTreeMap<&str, (u32, f64)> = Default::default();
    let mut older = false;
    let mut found_this_year = 0;
    for r in data.tracks.values() {
        let first = local_day(&r.first);
        older |= first.is_some_and(|d| d.year() < year);
        let (mut plays, mut ms) = (0, 0.0);
        for (day, row) in r.days.range(from.clone()..=to.clone()) {
            plays += row.n;
            ms += row.ms;
            let d = days.entry(day.as_str()).or_default();
            d.0 += row.n;
            d.1 += row.ms;
        }
        if plays == 0 {
            continue;
        }
        if first.is_some_and(|d| d.year() == year) {
            found_this_year += 1;
        }
        songs.push(Song { track: r.track.clone(), plays, ms, first });
    }
    songs.sort_by(|a, b| b.plays.cmp(&a.plays).then(b.ms.total_cmp(&a.ms)));
    let plays = songs.iter().map(|s| s.plays).sum();
    let ms: f64 = songs.iter().map(|s| s.ms).sum();
    let unique = songs.len();

    // artists, as "Ваши топ-исполнители" counts them
    let mut artists: Vec<TopArtist> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for s in &songs {
        for a in &s.track.artists {
            let name = a.name.trim();
            if name.is_empty() || name == "Unknown Artist" {
                continue;
            }
            let key = if !a.id.is_empty() && a.id != "unknown" { a.id.clone() } else { format!("name:{}", name.to_lowercase()) };
            let i = *at.entry(key).or_insert_with(|| {
                artists.push(TopArtist { id: a.id.clone(), name: name.to_string(), plays: 0, ms: 0.0, cover: crate::ui::images::artwork_of(&s.track) });
                artists.len() - 1
            });
            artists[i].plays += s.plays;
            artists[i].ms += s.ms;
        }
    }
    artists.sort_by(|a, b| b.plays.cmp(&a.plays).then(b.ms.total_cmp(&a.ms)));
    let artist_count = artists.len();

    let mut months = [0.0; 12];
    let (mut active_days, mut streak, mut run) = (0, 0, 0);
    let mut last: Option<NaiveDate> = None;
    let mut best_day: Option<(NaiveDate, f64)> = None;
    let mut first_day = None;
    for (key, (n, ms)) in &days {
        let Ok(day) = NaiveDate::parse_from_str(key, "%Y-%m-%d") else { continue };
        months[day.month0() as usize] += ms;
        if *n == 0 {
            continue;
        }
        first_day.get_or_insert(day);
        active_days += 1;
        run = if last.is_some_and(|l| l.succ_opt() == Some(day)) { run + 1 } else { 1 };
        streak = streak.max(run);
        last = Some(day);
        if best_day.is_none_or(|b| *ms > b.1) {
            best_day = Some((day, *ms));
        }
    }
    let share = |n: u32| if plays > 0 { n as f64 / plays as f64 } else { 0.0 };
    let character = if songs.first().is_some_and(|s| share(s.plays) >= 0.12) {
        Character::OnRepeat
    } else if artists.first().is_some_and(|a| share(a.plays) >= 0.25) {
        Character::Fan
    } else if active_days > 0 && ms / active_days as f64 >= 3.0 * 3_600_000.0 {
        Character::Marathon
    } else if plays > 0 && unique as f64 / plays as f64 >= 0.6 {
        Character::Explorer
    } else if streak >= 14 {
        Character::EveryDay
    } else {
        Character::Lover
    };
    songs.truncate(PLAYLIST_SONGS);
    artists.truncate(5);
    Recap { year, plays, ms, unique, songs, artists, artist_count, discoveries: older.then_some(found_this_year), active_days, streak, best_day, months, first_day, character }
}

impl Recap {
    /// The song under a screen of the stories, by the screen's number in the table of
    /// docs/year-recap.md (the same rule as src/recap/music.ts). Screens next to each other
    /// share a song where they tell of the same thing, so it has time to be heard.
    pub fn music(&self, screen: usize) -> Option<&Track> {
        let n = self.songs.len();
        if n == 0 {
            return None;
        }
        let at = match screen {
            1 | 2 => 1 % n,
            3 => 2 % n,
            // the artist of the year: their most played song but the song of the year
            6 | 7 => {
                let artist = self.artists.first();
                let theirs = |s: &Song| artist.is_some_and(|a| s.track.artists.iter().any(|x| x.name == a.name));
                self.songs.iter().enumerate().position(|(i, s)| i > 0 && theirs(s)).unwrap_or(0)
            }
            8 | 9 => 3 % n,
            // the song of the year, the five, the card
            _ => 0,
        };
        Some(&self.songs[at].track)
    }

    pub fn enough(&self) -> bool {
        self.plays >= MIN_PLAYS
    }

    /// counted only from some day on (the program was new): worth saying on the first screen
    pub fn partial_since(&self) -> Option<NaiveDate> {
        self.first_day.filter(|d| day_key(*d) > format!("{:04}-01-31", self.year))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Artist;
    use crate::stats::{Record, Row};

    fn data(rows: &[(&str, &str, &str, &[(&str, u32, f64)])]) -> Data {
        let mut d = Data::default();
        for (id, artist, first, days) in rows {
            let track = Track { id: id.to_string(), title: format!("Song {id}"), artists: vec![Artist { id: format!("scu:{artist}"), name: artist.to_string() }], ..Default::default() };
            let days = days.iter().map(|(k, n, min)| (k.to_string(), Row { n: *n, ms: min * 60_000.0 })).collect();
            d.tracks.insert(id.to_string(), Record { track, days, old: Row { n: 900, ms: 9e9 }, first: format!("{first}T12:00:00Z"), last: "2026-12-01T12:00:00Z".into(), sid: None, sms: None });
        }
        d
    }

    /// what the page's tests run too (src/recap/recap.test.ts): both must tell the same year
    #[test]
    fn the_checks_both_builds_share() {
        use serde_json::{json, Value};
        let checks: Value = serde_json::from_str(include_str!("../../shared/checks/recap.json")).unwrap();
        for c in checks["cases"].as_array().unwrap() {
            let mut d = Data::default();
            for t in c["tracks"].as_array().unwrap() {
                let text = |v: &Value| v.as_str().unwrap().to_string();
                let artists = t["artists"].as_array().unwrap().iter().map(|a| Artist { id: text(&a[0]), name: text(&a[1]) }).collect();
                let days = t["days"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), Row { n: v[0].as_u64().unwrap() as u32, ms: v[1].as_f64().unwrap() * 60_000.0 })).collect();
                let track = Track { id: text(&t["id"]), artists, ..Default::default() };
                d.tracks.insert(track.id.clone(), Record { track, days, old: Row { n: 900, ms: 9e9 }, first: format!("{}T12:00:00Z", text(&t["first"])), last: String::new(), sid: None, sms: None });
            }
            let r = of_year(&d, c["year"].as_i64().unwrap() as i32);
            let all = json!({
                "plays": r.plays,
                "minutes": r.ms / 60_000.0,
                "songs": r.songs.iter().map(|s| &s.track.id).collect::<Vec<_>>(),
                "artists": r.artists.iter().map(|a| json!([a.name, a.plays])).collect::<Vec<_>>(),
                "discoveries": r.discoveries,
                "activeDays": r.active_days,
                "streak": r.streak,
                "bestDay": r.best_day.map(|(d, ms)| json!([day_key(d), ms / 60_000.0])),
                "enough": r.enough(),
                "firstDay": r.first_day.map(day_key),
                "lateStart": r.partial_since().is_some(),
                "character": r.character.words()[0],
                "music": (1..=10).map(|s| r.music(s).map_or("-", |t| t.id.as_str())).collect::<String>(),
            });
            for (k, want) in c["expect"].as_object().unwrap() {
                // 61 and 61.0 are the same number
                let same = match (all[k].as_f64(), want.as_f64()) {
                    (Some(a), Some(b)) => a == b,
                    _ => all[k].to_string().replace(".0]", "]") == want.to_string(),
                };
                assert!(same, "{}: {k} is {}, not {want}", c["name"], all[k]);
            }
        }
    }

    #[test]
    fn counts_only_the_year_s_days() {
        let d = data(&[
            ("a", "X", "2025-05-05", &[("2025-12-31", 50, 100.0), ("2026-01-01", 2, 8.0), ("2026-12-31", 1, 4.0), ("2027-01-01", 9, 9.0)]),
            ("b", "Y", "2026-03-03", &[("2026-03-03", 5, 10.0), ("2026-03-04", 1, 30.0)]),
            ("c", "X", "2026-03-04", &[("2026-03-05", 3, 9.0)]),
        ]);
        let r = of_year(&d, 2026);
        assert_eq!((r.plays, r.unique, r.ms), (12, 3, 61.0 * 60_000.0));
        assert_eq!(r.songs.iter().map(|s| s.track.id.as_str()).collect::<Vec<_>>(), ["b", "a", "c"], "by plays, then by time");
        // X is on two songs: 6 plays, as many as Y, but less time
        assert_eq!(r.artists.iter().map(|a| (a.name.as_str(), a.plays)).collect::<Vec<_>>(), [("Y", 6), ("X", 6)]);
        assert_eq!(r.discoveries, Some(2));
        assert_eq!((r.active_days, r.streak), (5, 3));
        assert_eq!(r.best_day, Some((NaiveDate::from_ymd_opt(2026, 3, 4).unwrap(), 30.0 * 60_000.0)));
        assert_eq!(r.months[2], 49.0 * 60_000.0);
        assert_eq!(r.partial_since(), None);
        assert!(r.enough());
    }

    #[test]
    fn every_screen_has_a_song_of_the_year_under_it() {
        let day = |n| [("2026-03-03", n, 1.0)];
        let r = of_year(&data(&[("a", "X", "2026-03-03", &day(9)), ("b", "Y", "2026-03-03", &day(5)), ("c", "X", "2026-03-03", &day(4)), ("d", "Z", "2026-03-03", &day(3))]), 2026);
        let ids = |r: &Recap| (1..=10).map(|s| r.music(s).unwrap().id.clone()).collect::<String>();
        // the song of the year under its own screen and the card; X's other song under the artist
        assert_eq!(ids(&r), "bbcaaccdda");
        assert_eq!(ids(&of_year(&data(&[("a", "X", "2026-03-03", &day(20))]), 2026)), "aaaaaaaaaa");
        assert!(of_year(&data(&[]), 2026).music(4).is_none());
    }

    #[test]
    fn a_new_library_says_since_when_it_counts() {
        let r = of_year(&data(&[("a", "X", "2026-11-24", &[("2026-11-24", 3, 9.0)])]), 2026);
        assert_eq!(r.partial_since(), NaiveDate::from_ymd_opt(2026, 11, 24));
        assert_eq!(r.discoveries, None, "everything is new: not worth saying");
        assert!(!r.enough());
        assert_eq!(of_year(&Data::default(), 2026).plays, 0);
    }

    #[test]
    fn the_character_is_the_first_that_fits() {
        // many songs once each: an explorer
        let ids: Vec<String> = (0..40).map(|i| format!("s{i}")).collect();
        let artists: Vec<String> = (0..40).map(|i| format!("A{i}")).collect();
        let day: &[(&str, u32, f64)] = &[("2026-02-02", 1, 3.0)];
        let mut rows: Vec<(&str, &str, &str, &[(&str, u32, f64)])> = (0..40).map(|i| (ids[i].as_str(), artists[i].as_str(), "2026-02-02", day)).collect();
        assert_eq!(of_year(&data(&rows), 2026).character, Character::Explorer);
        // one of them on repeat wins over it
        rows[0].3 = &[("2026-02-02", 10, 30.0)];
        assert_eq!(of_year(&data(&rows), 2026).character, Character::OnRepeat);
        // the same artist everywhere
        let day2: &[(&str, u32, f64)] = &[("2026-02-02", 2, 3.0)];
        let rows: Vec<(&str, &str, &str, &[(&str, u32, f64)])> = (0..40).map(|i| (ids[i].as_str(), "One", "2026-02-02", day2)).collect();
        assert_eq!(of_year(&data(&rows), 2026).character, Character::Fan);
    }

    #[test]
    fn january_still_looks_back() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        assert_eq!(default_year(d(2027, 1, 5)), 2026);
        assert_eq!(default_year(d(2026, 12, 23)), 2026);
        assert!(in_season(d(2027, 1, 31)) && !in_season(d(2027, 2, 1)));
    }
}
