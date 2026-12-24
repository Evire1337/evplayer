//! The pages, each in its own file, and what several of them share: the menu of a song, the
//! dialogs, rows of cards, lists of songs.

mod artist;
pub mod covers;
mod dialogs;
mod files;
mod home;
pub mod jam;
mod library;
mod loaded;
pub mod now;
pub mod recap;
mod search;
pub mod services;
mod settings;
mod track_menu;
pub mod kit;
pub mod sound;

use egui::{pos2, vec2, Rect, Ui};

use super::{App, Dialog, Menu, Page};
use crate::model::{CollectionSummary, Track};
use crate::state;
use crate::store::state::PlaySource;
use crate::ui::theme::{self, ic, INK};
use crate::ui::widgets;

pub use loaded::{Loaded, RETRY_AFTER};
pub use search::SearchState;

/// what the pages keep while the window is open (dropped when it sleeps)
#[derive(Default)]
pub struct Pages {
    pub search: SearchState,
    pub home: home::HomeState,
    pub artist: artist::ArtistState,
    pub collection: artist::CollectionState,
    pub playlist_filter: String,
    /// Мои файлы: "Поиск по файлам"
    pub files_filter: String,
    pub settings_tab: usize,
    pub sound_open: bool,
    pub volume_open: bool,
    pub show_queue: Option<bool>,
    /// Настройки → Данные: when the sizes were looked at, and library / statistics / cache bytes
    pub data_usage: Option<(std::time::Instant, [u64; 3])>,
    /// the offline menu of a playlist is open
    pub offline_menu: bool,
    /// clicks on the version in О программе (seven turn the diagnostics on)
    pub version_clicks: Vec<std::time::Instant>,
    /// the diagnostics' measurements while their tab is open
    pub probe: Option<crate::diagnostics::Probe>,
    /// Настройки → Сервисы и импорт
    pub services: services::ServicesState,
    /// «Слушать вместе»
    pub jam: jam::JamUi,
    /// a playlist's "…" and its order menu are open
    pub playlist_menu: bool,
    pub sort_menu: bool,
    /// Настройки → Клавиши: the scope shown, the filter, and the shortcut waiting for a key
    pub keys_scope: usize,
    pub keys_query: String,
    pub keys_listening: Option<&'static str>,
    /// Настройки → Внешний вид: what each "Не сохранять" item takes, looked at every few seconds
    pub dont_keep: Option<(std::time::Instant, [u64; 5])>,
    /// Настройки → Discord: the setup steps are open
    pub discord_setup: Option<bool>,
    /// Настройки → Звук: the band chosen on the graph, the preset whose menu is open, and the
    /// name / code dialog (save, rename, paste)
    pub eq_band: Option<String>,
    pub eq_menu: Option<(String, egui::Pos2)>,
    pub eq_dialog: Option<sound::PresetDialog>,
    /// «Сейчас играет»: when the lyrics were last scrolled by hand, and where they are scrolled
    pub lyrics_hand: Option<std::time::Instant>,
    pub lyrics_y: f32,
    pub lyrics_laid: now::LaidLyrics,
    /// what the open page worked out from the library
    pub lists: library::Lists,
    pub files: files::Lists,
    /// a row being dragged to a new place (useReorder)
    pub drag: Option<Drag>,
    /// «Далее» was last opened at this place and song (it opens at the current song again when another plays)
    pub queue_at: Option<(usize, String)>,
}

/// a drag in a list: which list, the row taken, the row under the pointer and which half
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub list: &'static str,
    pub from: usize,
    pub over: usize,
    pub before: bool,
}

/// where the dragged item ends up in the list after the move (finalIndex)
pub fn final_index(from: usize, over: usize, before: bool) -> usize {
    let to = over + if before { 0 } else { 1 };
    if from < to { to - 1 } else { to }
}

impl Pages {
    /// the page was left: what belongs to it alone is forgotten
    pub fn left(&mut self) {
        self.playlist_filter.clear();
        self.files_filter.clear();
        self.offline_menu = false;
        self.playlist_menu = false;
        self.sort_menu = false;
        self.keys_query.clear();
        self.keys_listening = None;
        self.eq_menu = None;
        self.eq_dialog = None;
        self.drag = None;
        // the lists of a page not open are only memory
        self.lists = Default::default();
        self.files = Default::default();
    }

    /// a page was opened: what failed to load on it before is asked for again
    pub fn opened(&mut self, page: &Page) {
        match page {
            Page::Home => self.home.opened(),
            Page::Search => self.search.opened(),
            Page::Now => now::retry_lyrics(),
            Page::Artist(_) => self.artist.opened(),
            Page::Collection(_) => self.collection.opened(),
            _ => {}
        }
    }

    /// Out of sight a while: the lists and what was loaded go, to give their memory back. What
    /// the person set stays, so the window comes back as it was left: the search, the tab of
    /// the settings, the period of the top, the filters, what was typed in the session's dialog.
    pub fn asleep(self) -> Self {
        Self {
            search: self.search,
            settings_tab: self.settings_tab,
            home: self.home.asleep(),
            playlist_filter: self.playlist_filter,
            files_filter: self.files_filter,
            show_queue: self.show_queue,
            keys_scope: self.keys_scope,
            // the picture of the QR code was on the video card
            jam: jam::JamUi { qr: None, ..self.jam },
            ..Default::default()
        }
    }

    /// One row of a list that can be reordered, after it was laid out: a drag starts on it,
    /// the pointer over it marks where the row would land, and the accent line shows it
    /// (2 px, 8 in from the sides, as .drop-before / .drop-after).
    pub fn reorder_row(&mut self, ui: &Ui, list: &'static str, i: usize, r: &egui::Response) {
        if r.drag_started() {
            self.drag = Some(Drag { list, from: i, over: i, before: true });
        }
        let Some(d) = self.drag.as_mut().filter(|d| d.list == list) else { return };
        if let Some(p) = ui.ctx().pointer_latest_pos() {
            if p.y >= r.rect.top() && p.y < r.rect.bottom() {
                d.over = i;
                d.before = p.y < r.rect.center().y;
            }
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if d.over == i && d.from != i {
            let y = if d.before { r.rect.top() } else { r.rect.bottom() };
            ui.painter().rect_filled(Rect::from_min_max(pos2(r.rect.left() + 8.0, y - 1.0), pos2(r.rect.right() - 8.0, y + 1.0)), 2, theme::ACCENT);
        }
    }

    /// After the list: the move to make when the pointer was let go over another place, or
    /// nothing; Escape gives the drag up
    pub fn reorder_end(&mut self, ctx: &egui::Context, list: &'static str) -> Option<(usize, usize)> {
        let d = self.drag.filter(|d| d.list == list)?;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.drag = None;
            return None;
        }
        if ctx.input(|i| i.pointer.any_down()) {
            return None;
        }
        self.drag = None;
        let to = final_index(d.from, d.over, d.before);
        (d.over != d.from && to != d.from).then_some((d.from, to))
    }
}

/// the playlist a list of songs is, and the item each row stands for
pub type ItemOf<'a> = (&'a str, &'a dyn Fn(usize) -> Option<String>);

/// whether a press on a song's row starts it (every list asks here): the first click, or with
/// "Запуск двойным кликом" the second one. Without it the second click of a double click does
/// nothing: it would pause the song the first has just started.
pub fn row_plays(out: &widgets::RowOut) -> bool {
    let by_double = state::get().settings.read().unwrap().double_click_to_play;
    plays_on(by_double, out.clicked, out.double || out.response.triple_clicked())
}

fn plays_on(by_double: bool, clicked: bool, again: bool) -> bool {
    if by_double { again } else { clicked && !again }
}

impl App {
    /// a list of songs; pressing one plays the list from it
    /// `dated`: the notes are the dates songs were added, in their own column
    pub fn track_list(&mut self, ui: &mut Ui, tracks: &[Track], source: Option<PlaySource>, playlist: Option<ItemOf>, extra: &dyn Fn(usize) -> Option<String>, dated: bool) {
        self.track_list_full(ui, tracks, source, playlist, extra, dated, false, false);
    }

    /// a list of your own whose songs can be dragged to a new place: the move, when one was made
    #[allow(clippy::too_many_arguments)]
    pub fn track_list_reorder(&mut self, ui: &mut Ui, tracks: &[Track], source: Option<PlaySource>, playlist: Option<ItemOf>, extra: &dyn Fn(usize) -> Option<String>, dated: bool) -> Option<(usize, usize)> {
        self.track_list_full(ui, tracks, source, playlist, extra, dated, false, true)
    }

    /// a list whose songs show their service (SC, YT, Файл) before the artist (showSource)
    pub fn track_list_badged(&mut self, ui: &mut Ui, tracks: &[Track], source: Option<PlaySource>) {
        self.track_list_full(ui, tracks, source, None, &|_| None, false, true, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn track_list_full(&mut self, ui: &mut Ui, tracks: &[Track], source: Option<PlaySource>, playlist: Option<ItemOf>, extra: &dyn Fn(usize) -> Option<String>, dated: bool, badge: bool, reorder: bool) -> Option<(usize, usize)> {
        let current = self.view.current().map(|t| t.id.clone());
        let liked = self.liked_ids();
        self.mark_kept();
        // only the rows on screen are laid out: a playlist of thousands costs as much as a short one
        let row_h = 62.0 + ui.spacing().item_spacing.y;
        widgets::set_row_drag(reorder);
        egui::ScrollArea::vertical().id_salt(("tracks", &self.page)).auto_shrink([false, false]).show_rows(ui, row_h - ui.spacing().item_spacing.y, tracks.len(), |ui, range| {
            for i in range {
                let t = &tracks[i];
                let e = extra(i);
                let out = widgets::track_row_full(ui, &mut self.images, t, current.as_deref() == Some(t.id.as_str()), liked.contains(&t.id), e.as_deref(), None, dated, badge);
                if reorder {
                    self.pages.reorder_row(ui, "tracks", i, &out.response);
                }
                if row_plays(&out) {
                    self.play_list(tracks, i, source.clone());
                }
                if out.like {
                    self.toggle_like(t);
                }
                if out.menu {
                    let at = ui.ctx().pointer_latest_pos().unwrap_or(out.response.rect.center());
                    let item = playlist.and_then(|(pid, items)| items(i).map(|item| (pid.to_string(), item)));
                    self.menu = Some(Menu { track: t.clone(), at, playlist_item: item, queue_index: None, sub: false, files_page: false });
                }
            }
        });
        widgets::set_row_drag(false);
        if reorder { self.pages.reorder_end(ui.ctx(), "tracks") } else { None }
    }

    /// a row of cards that scrolls sideways
    pub fn card_row(&mut self, ui: &mut Ui, id: &str, tracks: &[Track]) {
        let w = 172.0;
        egui::ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for (i, t) in tracks.iter().enumerate() {
                    let src = crate::ui::images::artwork_of(t);
                    let r = widgets::card(ui, &mut self.images, src.as_deref(), &t.title, &t.artist_line(), w, false);
                    if r.clicked() {
                        self.play_list(tracks, i, None);
                    }
                    if r.secondary_clicked() {
                        self.menu = Some(Menu { track: t.clone(), at: ui.ctx().pointer_latest_pos().unwrap_or(r.rect.center()), playlist_item: None, queue_index: None, sub: false, files_page: false });
                    }
                }
            });
        });
    }

    /// a row of albums or playlists that scrolls sideways
    pub fn collection_row(&mut self, ui: &mut Ui, id: &str, list: &[CollectionSummary]) {
        let w = 172.0;
        egui::ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for c in list {
                    if widgets::card(ui, &mut self.images, c.artwork.as_deref(), &c.title, &c.subtitle, w, false).clicked() {
                        self.go(Page::Collection(c.id.clone()));
                    }
                }
            });
        });
    }

    pub fn page_title(&mut self, ui: &mut Ui, text: &str) {
        ui.add_space(18.0);
        ui.label(egui::RichText::new(crate::i18n::t(text)).font(theme::heavy(40.0)).color(INK));
        ui.add_space(8.0);
    }

    /// "loading" in the middle of an empty part of a page
    pub fn loading(ui: &mut Ui) {
        ui.add_space(30.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            // no spinner: an animation would keep the window drawing all the time it waits
            ui.label(egui::RichText::new(crate::i18n::t("Загрузка…")).color(theme::ink2()));
        });
    }

    pub fn muted(ui: &mut Ui, text: &str) {
        ui.label(egui::RichText::new(crate::i18n::t(text)).font(theme::body(13.0)).color(theme::ink2()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// waits for the answer being loaded
    fn wait(l: &mut Loaded<u32>) {
        for _ in 0..500 {
            l.poll();
            if l.load.ready().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("no answer");
    }

    #[test]
    fn a_page_shows_only_its_own_answer_and_a_row_keeps_the_last() {
        let slow = |v: u32| move || {
            std::thread::sleep(Duration::from_millis(30));
            v
        };
        let mut l = Loaded::default();
        assert_eq!(l.get("a", slow(1)), None);
        wait(&mut l);
        assert_eq!(l.get("a", slow(9)), Some(&1));
        assert_eq!(l.get("b", slow(2)), None, "another page's data never shows");
        wait(&mut l);
        assert_eq!(l.keeping("c", slow(3)), Some(&2), "the last row stays meanwhile");
        assert_eq!(l.keeping("d", slow(4)), Some(&2), "also when the key changes twice");
        wait(&mut l);
        assert_eq!(l.keeping("d", slow(9)), Some(&4));
        assert_eq!(l.before, None);
    }

    #[test]
    fn a_failed_answer_is_asked_for_again() {
        let mut l = Loaded::default();
        l.get("a", || 0);
        wait(&mut l);
        assert_eq!(l.retry_if(Duration::ZERO, |v| *v > 0), None, "a good answer stays");
        assert!(l.retry_if(Duration::from_secs(60), |v| *v == 0).is_some_and(|left| left > Duration::from_secs(50)));
        assert_eq!(l.get("a", || 1), Some(&0), "too fresh to ask again");
        assert_eq!(l.retry_if(Duration::ZERO, |v| *v == 0), Some(Duration::ZERO));
        assert_eq!(l.keeping("a", || 1), Some(&0));
        wait(&mut l);
        assert_eq!(l.get("a", || 9), Some(&1));
    }

    #[test]
    fn a_double_click_starts_a_song_once() {
        // (clicked, the second or third click) as egui reports a double click
        let presses = [(true, false), (true, true)];
        let starts = |by_double| presses.iter().filter(|p| plays_on(by_double, p.0, p.1)).count();
        assert_eq!((starts(false), starts(true)), (1, 1));
        assert!(plays_on(false, true, false));
        assert!(!plays_on(true, true, false), "a single click only selects");
    }

    #[test]
    fn places_the_item_before_or_after_the_row_it_was_dropped_on() {
        assert_eq!(final_index(0, 3, true), 2);
        assert_eq!(final_index(0, 3, false), 3);
        assert_eq!(final_index(5, 1, true), 1);
        assert_eq!(final_index(5, 1, false), 2);
        assert_eq!(final_index(2, 2, false), 2);
    }
}
