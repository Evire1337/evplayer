//! «Итоги года» on screen: full-window stories with the numbers of crate::recap
//! (docs/year-recap.md: the screens, their colours and controls, the same as the Tauri
//! build's). Everything is drawn with the painter: big soft spots of colour drift slowly, the
//! numbers run up, the lines slide in one after another. It draws 60 times a second only
//! while something slides in, 30 while the spots drift, and not at all with the memory saver
//! once a screen stands still; closed, nothing of it runs.

use std::time::{Duration, Instant};

mod drawing;

use drawing::*;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui};

use super::covers::{self, rgba};
use crate::app::App;
use crate::model::Track;
use crate::player::backing::Backing;
use crate::player::Status;
use crate::recap::{self, Recap};
use crate::ui::images::{artwork_of, Images};
use crate::ui::theme;

/// a screen stands this long
const SLIDE_S: f32 = 7.0;
/// what is remembered of the recap (recap_state)
const HIDDEN_KEY: &str = "evplayer.recap.v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slide {
    Start,
    Time,
    Songs,
    TopSong,
    TopSongs,
    TopArtist,
    TopArtists,
    Calendar,
    Character,
    Card,
}

impl Slide {
    /// the two colours of its background
    fn colors(self) -> (Color32, Color32) {
        let (a, b) = match self {
            Slide::Start | Slide::Card => (0x0b3b33, 0x6ff0c4),
            Slide::Time => (0x1b1464, 0x7b5cff),
            Slide::Songs => (0x5b1230, 0xff5c8a),
            Slide::TopSong => (0x3a1c00, 0xff9f43),
            Slide::TopSongs => (0x0a2a4a, 0x38b6ff),
            Slide::TopArtist => (0x3d0a4a, 0xe05cff),
            Slide::TopArtists => (0x4a2a00, 0xffd166),
            Slide::Calendar => (0x06302a, 0x2ee6a6),
            Slide::Character => (0x2a0a0a, 0xff6b4a),
        };
        (rgba(a, 1.0), rgba(b, 1.0))
    }
}

/// the stories while they are open
pub struct RecapUi {
    data: Recap,
    slides: Vec<Slide>,
    at: usize,
    /// seconds the screen has stood (a pause does not count)
    t: f32,
    /// seconds since opening (the drift goes on through the screens)
    drift: f32,
    last: Instant,
    paused: bool,
    playlist_made: bool,
    /// the year's own songs under the screens (none during «Слушать вместе»: the session's
    /// music stays)
    music: Option<Backing>,
    /// the button: the stories without music
    silent: bool,
    /// the player was playing and waits for the end of the stories
    resume: bool,
    /// when it was asked to stop: a moment later it playing means somebody pressed play
    hushed: Instant,
}

impl RecapUi {
    pub fn new(year: i32) -> Self {
        let data = crate::stats::read(|d| recap::of_year(d, year));
        let slides = [Slide::Start, Slide::Time, Slide::Songs, Slide::TopSong, Slide::TopSongs, Slide::TopArtist, Slide::TopArtists, Slide::Calendar, Slide::Character, Slide::Card]
            .into_iter()
            .filter(|s| match s {
                Slide::TopSong => !data.songs.is_empty(),
                Slide::TopSongs => data.songs.len() > 1,
                Slide::TopArtist => !data.artists.is_empty(),
                Slide::TopArtists => data.artists.len() > 1,
                _ => true,
            })
            .collect();
        Self { data, slides, at: 0, t: 0.0, drift: 0.0, last: Instant::now(), paused: false, playlist_made: false, music: None, silent: false, resume: false, hushed: Instant::now() }
    }

    /// for --snapshot: that screen, everything in place
    pub fn stand_at(&mut self, n: usize) {
        self.at = n.min(self.slides.len() - 1);
        self.t = 4.0;
        self.paused = true;
    }

    /// a screen's number in docs/year-recap.md
    fn number(slide: Slide) -> usize {
        slide as usize + 1
    }

    /// the song of the screen shown; the one after it is looked up ahead
    fn play_music(&mut self) {
        let Some(m) = self.music.as_mut() else { return };
        let song = |at: usize| self.slides.get(at).and_then(|s| self.data.music(Self::number(*s)));
        if let Some(t) = song(self.at) {
            let after = (self.at + 1..self.slides.len()).filter_map(song).find(|n| n.id != t.id);
            m.play(t, after);
        }
    }

    fn go(&mut self, to: usize) {
        self.at = to;
        self.t = 0.0;
    }
}

// ---- words ---------------------------------------------------------------------------------------

fn round_button(ui: &Ui, p: &Painter, r: Rect, id: &str, icon: &str, tip: String) -> bool {
    let resp = ui.interact(r, ui.scope_id().with(("recap", id)), Sense::click());
    p.circle_filled(r.center(), r.width() / 2.0, Color32::from_black_alpha(if resp.hovered() { 150 } else { 80 }));
    crate::ui::icons::paint(p, icon, Rect::from_center_size(r.center(), r.size() * 0.46), Color32::WHITE);
    resp.on_hover_text(tip).clicked()
}

fn wide_button(ui: &Ui, p: &Painter, center: Pos2, id: &str, text: &str, primary: bool, u: f32) -> (Rect, bool) {
    let g = p.layout_no_wrap(text.to_string(), theme::medium(16.0 * u), if primary { rgba(0x06201d, 1.0) } else { Color32::WHITE });
    let r = Rect::from_center_size(center, g.size() + vec2(40.0, 22.0) * u);
    let resp = ui.interact(r, ui.scope_id().with(("recap", id)), Sense::click());
    let fill = if primary { Color32::from_white_alpha(if resp.hovered() { 255 } else { 235 }) } else { Color32::from_white_alpha(if resp.hovered() { 62 } else { 34 }) };
    p.rect_filled(r, (r.height() / 2.0) as u8, fill);
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    (r, resp.clicked())
}

/// what is kept of the recap: the year its card on Home was closed in, whether it plays music
fn recap_state() -> serde_json::Value {
    crate::store::kv::read_state(&crate::state::get().kv, HIDDEN_KEY).filter(|v: &serde_json::Value| v.is_object()).unwrap_or_else(|| serde_json::json!({}))
}

impl App {
    pub fn open_recap(&mut self) {
        let mut s = RecapUi::new(recap::default_year(chrono::Local::now().date_naive()));
        let v = self.player.view();
        s.silent = recap_state().get("silent").and_then(|v| v.as_bool()).unwrap_or(false);
        let session = crate::jam::engine::get().is_some_and(|j| j.view().status != crate::jam::engine::JamStatus::Idle);
        if s.data.enough() && !session {
            if !s.silent {
                self.hush_player(&mut s);
            }
            s.music = Some(Backing::start(self.resolver.clone(), if v.muted { 0.0 } else { v.volume }, s.silent));
        }
        self.recap = Some(s);
    }

    /// the player makes room for the stories' music
    fn hush_player(&mut self, s: &mut RecapUi) {
        if self.player.status() == Status::Playing {
            s.resume = true;
            self.player.toggle();
        }
        s.hushed = Instant::now();
    }

    /// the stories as a picture (--snapshot, --page): without a sound
    pub fn open_recap_silently(&mut self) {
        self.recap = Some(RecapUi::new(recap::default_year(chrono::Local::now().date_naive())));
    }

    /// the window went out of sight or came back: the stories stand still there, without music
    pub fn recap_shown(&mut self, shown: bool) {
        if let Some(s) = self.recap.as_mut() {
            let silent = s.silent || !shown;
            if let Some(m) = s.music.as_mut() {
                m.silent(silent);
            }
        }
    }

    /// The stories over the whole window, while they are open. True when they are: the pages
    /// under them are not laid out at all.
    pub fn recap_ui(&mut self, ui: &mut Ui, screen: Rect) -> bool {
        let Some(mut s) = self.recap.take() else { return false };
        let saver = crate::state::get().settings.read().unwrap().memory_saver;
        let dt = s.last.elapsed().as_secs_f32().min(0.1);
        s.last = Instant::now();
        let enough = s.data.enough();
        let slide = s.slides[s.at];
        // play was pressed elsewhere (a media key, the tray): the player's song it is then
        if s.music.is_some() && !s.silent && self.view.status == Status::Playing && s.hushed.elapsed() > Duration::from_secs(1) {
            s.music = None;
        }
        s.play_music();
        let last = s.at + 1 == s.slides.len();
        let ctx = ui.ctx().clone();

        // the whole window: press right to go on, left to go back, hold to stop
        let resp = ui.interact(screen, ui.scope_id().with("recap-screen"), Sense::click());
        // behind other windows it stops where it is, and nothing is drawn
        let focused = ctx.input(|i| i.focused);
        let held = resp.is_pointer_button_down_on() || !focused || s.paused;
        if saver {
            s.t = s.t.max(3.0) + if held { 0.0 } else { dt };
        } else {
            s.drift += dt;
            if !held {
                s.t += dt;
            }
        }
        let u = (screen.height() / 800.0).min(screen.width() / 1120.0).clamp(0.6, 2.2);
        let p = ui.painter().with_clip_rect(screen);
        let (dark, mut light) = slide.colors();
        // the song of the year in its cover's own colour
        if slide == Slide::TopSong {
            if let Some(c) = s.data.songs.first().and_then(|x| artwork_of(&x.track)).and_then(|a| self.images.tint(&a)) {
                light = c;
            }
        }
        ground(&p, screen, dark, light, if saver { 2.0 } else { s.drift });
        let mut close = false;
        let mut go: Option<usize> = None;
        let words = Color32::WHITE;
        if enough {
            let mut pen = Pen { p: p.clone(), images: &mut self.images, u, t: s.t, drift: s.drift };
            draw_slide(&mut pen, screen, &s.data, slide);
            // the bars: how far each screen is
            let n = s.slides.len() as f32;
            let bars = Rect::from_min_size(screen.min + vec2(24.0, 15.0), vec2(screen.width() - 24.0 - 164.0, 4.0));
            let bw = (bars.width() - 6.0 * (n - 1.0)) / n;
            for i in 0..s.slides.len() {
                let b = Rect::from_min_size(pos2(bars.left() + i as f32 * (bw + 6.0), bars.top()), vec2(bw, 4.0));
                p.rect_filled(b, 2, Color32::from_white_alpha(56));
                let f = if i < s.at { 1.0 } else if i > s.at { 0.0 } else { (s.t / SLIDE_S).min(1.0) };
                if f > 0.0 {
                    p.rect_filled(Rect::from_min_size(b.min, vec2(bw * f, 4.0)), 2, words);
                }
            }
        } else {
            let c = screen.center();
            crate::ui::icons::paint(&p, "logo", Rect::from_center_size(c - vec2(0.0, 80.0 * u), vec2(84.0, 68.0) * u), words);
            p.text(c, Align2::CENTER_CENTER, tr("Послушайте ещё немного — и итоги соберутся", "Listen a little more and your year will come together"), theme::heavy(30.0 * u), words);
        }
        let r = Rect::from_min_size(pos2(screen.right() - 62.0, screen.top() + 46.0), vec2(38.0, 38.0));
        let mut over_button = r.contains(ctx.pointer_latest_pos().unwrap_or_default());
        if round_button(ui, &p, r, "close", "close", tr("Закрыть", "Close")) {
            close = true;
        }
        if enough && !last {
            let r = r.translate(vec2(-48.0, 0.0));
            over_button |= r.contains(ctx.pointer_latest_pos().unwrap_or_default());
            if round_button(ui, &p, r, "pause", if s.paused { "play" } else { "pause" }, if s.paused { tr("Дальше", "Go on") } else { tr("Пауза", "Pause") }) {
                s.paused = !s.paused;
            }
        }
        if s.music.is_some() {
            let r = r.translate(vec2(if last { -48.0 } else { -96.0 }, 0.0));
            over_button |= r.contains(ctx.pointer_latest_pos().unwrap_or_default());
            if round_button(ui, &p, r, "sound", if s.silent { "mute" } else { "volume" }, if s.silent { tr("Включить музыку", "Music on") } else { tr("Без музыки", "Music off") }) {
                s.silent = !s.silent;
                if !s.silent {
                    self.hush_player(&mut s);
                }
                if let Some(m) = s.music.as_mut() {
                    m.silent(s.silent);
                }
                let mut saved = recap_state();
                saved["silent"] = s.silent.into();
                crate::store::kv::write_state(&crate::state::get().kv, HIDDEN_KEY, &saved, 0);
            }
        }
        if enough && slide == Slide::Card {
            let y = screen.bottom() - 58.0 * u;
            let name = format!("{} {}", tr("Мой", "My"), s.data.year);
            let labels = [
                (tr("Сохранить картинку", "Save the picture"), true),
                (if s.playlist_made { tr("Плейлист создан", "Playlist made") } else { format!("{} «{name}»", tr("Плейлист", "Playlist")) }, false),
                (tr("Сначала", "From the start"), false),
            ];
            let widths: Vec<f32> = labels.iter().map(|(l, _)| p.layout_no_wrap(l.clone(), theme::medium(16.0 * u), words).size().x + 40.0 * u).collect();
            let mut x = screen.center().x - (widths.iter().sum::<f32>() + 24.0 * u) / 2.0;
            let mut pressed = None;
            for (i, (l, primary)) in labels.iter().enumerate() {
                let (r, hit) = wide_button(ui, &p, pos2(x + widths[i] / 2.0, y), ["save", "list", "again"][i], l, *primary, u);
                over_button |= r.contains(ctx.pointer_latest_pos().unwrap_or_default());
                if hit {
                    pressed = Some(i);
                }
                x += widths[i] + 12.0 * u;
            }
            match pressed {
                Some(0) => {
                    if let Some(path) = crate::dialogs::save_file(&format!("EvPlayer {}.png", s.data.year), "Картинка", "png") {
                        let (d, loader) = (s.data.clone(), self.images.loader());
                        std::thread::spawn(move || {
                            let (cache, covers) = loader.folders();
                            crate::app::toast_later(match save_card(&d, &path, cache, covers) {
                                Ok(()) => tr("Картинка сохранена", "Picture saved"),
                                Err(e) => format!("{}: {e}", tr("Картинка не сохранилась", "The picture was not saved")),
                            });
                        });
                    }
                }
                Some(1) if !s.playlist_made => {
                    s.playlist_made = true;
                    let tracks: Vec<Track> = s.data.songs.iter().map(|x| x.track.clone()).collect();
                    crate::state::get().update_library(|l| {
                        let id = l.create_playlist(&name, None, None);
                        l.add_to_playlist(&id, &tracks);
                    });
                    self.toast(&format!("Плейлист «{name}» создан"));
                }
                Some(2) => go = Some(0),
                _ => {}
            }
        }
        // keys and presses
        let (next, prev, space, esc) = ctx.input_mut(|i| {
            let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
            (k(egui::Key::ArrowRight), k(egui::Key::ArrowLeft), k(egui::Key::Space), k(egui::Key::Escape))
        });
        close |= esc;
        if space && !last {
            s.paused = !s.paused;
        }
        if enough {
            let pressed_at = resp.clicked().then(|| resp.interact_pointer_pos()).flatten().filter(|_| !over_button);
            let back = prev || pressed_at.is_some_and(|q| q.x < screen.left() + screen.width() / 3.0);
            let on = next || pressed_at.is_some_and(|q| q.x >= screen.left() + screen.width() / 3.0);
            if back {
                go = Some(s.at.saturating_sub(1));
            } else if (on || (s.t >= SLIDE_S && !held)) && !last {
                go = Some(s.at + 1);
            }
        }
        if let Some(to) = go {
            s.go(to);
        }
        // 60 frames a second while things slide in, 30 while only the light drifts
        if !focused {
        } else if !saver {
            ctx.request_repaint_after(Duration::from_millis(if s.t < 3.0 { 15 } else { 32 }));
        } else if !held && !last {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if !close {
            self.recap = Some(s);
        } else {
            // the music fades out, and what played before goes on
            drop(s.music.take());
            if s.resume && self.player.status() == Status::Paused {
                self.player.toggle();
            }
            ctx.request_repaint();
        }
        true
    }

    /// «Ваш 2026 в EvPlayer»: the invitation under the greeting in December and January, until
    /// it is closed (then not again this time)
    pub fn recap_banner(&mut self, ui: &mut Ui) {
        let today = chrono::Local::now().date_naive();
        if !recap::in_season(today) {
            return;
        }
        let year = recap::default_year(today);
        let kv = &crate::state::get().kv;
        let hidden = recap_state().get("hidden").and_then(|v| v.as_i64());
        if hidden == Some(year as i64) || crate::stats::top_tracks(crate::stats::Range::All, 1).is_empty() {
            return;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 116.0), Sense::click());
        if !ui.is_rect_visible(r) {
            return;
        }
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.add(covers::linear_gradient(p.pixels_per_point(), r, 24.0, 105.0, &[(rgba(0x7b5cff, 1.0), 0.0), (rgba(0xff5c8a, 1.0), 0.55), (rgba(0xff9f43, 1.0), 1.0)]));
        for i in 0..5 {
            p.circle_stroke(pos2(r.right() - 120.0, r.center().y), 40.0 + 34.0 * i as f32, Stroke::new(1.5, Color32::from_white_alpha(52 - 9 * i as u8)));
        }
        crate::ui::icons::paint(&p, "logo", Rect::from_center_size(pos2(r.right() - 120.0, r.center().y), vec2(52.0, 42.0)), Color32::WHITE);
        if resp.hovered() {
            p.rect_filled(r, 24, Color32::from_white_alpha(16));
        }
        p.text(pos2(r.left() + 28.0, r.top() + 26.0), Align2::LEFT_TOP, format!("{} {year} {}", tr("Ваш", "Your"), tr("в EvPlayer", "in EvPlayer")), theme::heavy(29.0), Color32::WHITE);
        p.text(pos2(r.left() + 28.0, r.bottom() - 26.0), Align2::LEFT_BOTTOM, tr("Смотреть итоги года →", "See your year in review →"), theme::medium(15.0), Color32::from_white_alpha(225));
        let x = Rect::from_center_size(r.right_top() + vec2(-24.0, 24.0), vec2(28.0, 28.0));
        let xr = ui.interact(x, ui.scope_id().with("recap-hide"), Sense::click());
        crate::ui::icons::paint(&p, "close", Rect::from_center_size(x.center(), vec2(14.0, 14.0)), Color32::from_white_alpha(if xr.hovered() { 255 } else { 170 }));
        if xr.on_hover_text(tr("Скрыть до следующего года", "Hide until next year")).clicked() {
            let mut saved = recap_state();
            saved["hidden"] = year.into();
            crate::store::kv::write_state(kv, HIDDEN_KEY, &saved, 0);
        } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.open_recap();
        }
        ui.add_space(8.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_lengths_and_numbers_in_words() {
        crate::i18n::set_english(false);
        assert_eq!(nonstop(20.0 * 60_000.0), "20 минут");
        assert_eq!(nonstop(61.0 * 60_000.0), "1 час и 1 минута");
        assert_eq!(nonstop((8.0 * 1440.0 + 13.0 * 60.0 + 5.0) * 60_000.0), "8 суток и 13 часов");
        assert_eq!(nonstop((21.0 * 1440.0 + 3.0) * 60_000.0), "21 сутки");
        assert_eq!(grouped(1_234_567), "1\u{a0}234\u{a0}567");
        assert_eq!(grouped(999), "999");
        assert_eq!(times_word(22), "раза");
        assert_eq!(times_word(112), "раз");
    }

    /// `EVP_DATA=<a data folder> EVP_OUT=card.png`: the picture as «Сохранить картинку» makes it
    #[test]
    #[ignore]
    fn saves_the_card() {
        let dir = std::path::PathBuf::from(std::env::var_os("EVP_DATA").expect("EVP_DATA"));
        crate::state::init(dir.clone());
        let d = crate::stats::read(|d| recap::of_year(d, recap::default_year(chrono::Local::now().date_naive())));
        assert!(d.enough());
        let out = std::path::PathBuf::from(std::env::var_os("EVP_OUT").expect("EVP_OUT"));
        let since = Instant::now();
        save_card(&d, &out, None, dir.join("local-covers")).unwrap();
        println!("{:?}", since.elapsed());
        assert_eq!(image::image_dimensions(&out).unwrap(), (1080, 1920));
    }

    #[test]
    fn lines_come_in_one_after_another_and_numbers_end_exact() {
        assert_eq!(enter(0.0, 0.0), 0.0);
        assert!(enter(0.3, 0.0) > enter(0.3, 2.0));
        assert_eq!(enter(9.0, 9.0), 1.0);
        assert_eq!(count_up(5.0, 12345.0), 12345);
    }
}
