//! The player's window: the frame of the page (title bar, rail, mini player, backdrop), the
//! pages, the menus and dialogs. The layout follows src/App.tsx and src/styles/app.css.
//!
//! Hidden in the tray or minimized for a few seconds, the window lets go of its pages and
//! pictures (like the page's useAsleep), so their memory goes back to the system; the music
//! plays on.

pub mod actions;
pub mod cache;
mod frame;
pub mod keys;
mod pages;
mod sound_panel;
pub use pages::now::sung_line;
pub use sound_panel::sound_panel;
pub mod task;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Ui};
use winit::window::Window;

use crate::model::Track;
use crate::player::{Player, Status, View};
use crate::state;
use crate::ui::images::{artwork_of, Images};
use crate::ui::theme::{self, ic, INK};
use crate::ui::widgets;
use actions::Action;
use pages::Pages;

static RENDERER: OnceLock<&'static str> = OnceLock::new();

/// what draws the window, for Настройки → Диагностика
pub fn set_renderer_name(name: &'static str) {
    let _ = RENDERER.set(name);
}

pub fn renderer_name() -> &'static str {
    RENDERER.get().copied().unwrap_or("—")
}

/// the position moves on screen this often while a song plays
const TICK_PLAYING: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    Now,
    Search,
    Library,
    /// a playlist of yours by id, or "likes"
    Playlist(String),
    Files,
    Settings,
    Artist(String),
    /// an album or playlist on a service ("scp:…", "ytb:…")
    Collection(String),
}

impl Page {
    fn name(&self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::Now => "now",
            Page::Search => "search",
            Page::Library => "library",
            Page::Playlist(_) => "playlist",
            Page::Files => "files",
            Page::Settings => "settings",
            Page::Artist(_) => "artist",
            Page::Collection(_) => "collection",
        }
    }
}

/// a short message at the bottom ("Добавлено в «Утро»")
pub struct Toast {
    pub text: String,
    pub until: Instant,
}

/// the menu of a song (right click, "…")
pub struct Menu {
    pub track: Track,
    pub at: egui::Pos2,
    /// the playlist it is in (to offer "remove from the playlist")
    pub playlist_item: Option<(String, String)>,
    /// its place in the queue, when the menu is opened from "Далее"
    pub queue_index: Option<usize>,
    /// "Добавить в плейлист" has its list open at the side
    pub sub: bool,
    /// opened on "Мои файлы": the file can be taken out of EvPlayer from here
    pub files_page: bool,
}

/// toasts from other threads (a copy-out that finished), shown on the next frame
static LATER: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

impl App {
    /// "Вышла версия X" with a restart button (UpdateToast.tsx); nothing until there is one
    fn update_toast(&mut self, ui: &mut Ui, screen: Rect) {
        let crate::updates::Status::Ready { version } = crate::updates::status() else { return };
        if self.update_dismissed {
            return;
        }
        let w = 520.0_f32.min(screen.width() - 32.0);
        let rect = Rect::from_min_size(egui::pos2(screen.center().x - w / 2.0, screen.bottom() - 190.0), egui::vec2(w, 52.0));
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        egui::Frame::new().fill(egui::Color32::from_rgba_unmultiplied(8, 22, 24, 245)).corner_radius(16).inner_margin(egui::Margin::symmetric(14, 8)).show(&mut cui, |ui| {
            ui.set_width(w - 28.0);
            ui.label(egui::RichText::new(format!("{} {version}. {}", crate::i18n::t("Вышла версия"), crate::i18n::t("Она установится при перезапуске."))).color(INK));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::pill_button(ui, None, "Позже", false).clicked() {
                    self.update_dismissed = true;
                }
                if widgets::pill_button(ui, None, "Перезапустить", true).clicked() {
                    if let Err(e) = crate::updates::install() {
                        self.toast(&e);
                    }
                }
            });
        });
    }
}

pub fn toast_later(text: impl Into<String>) {
    LATER.lock().unwrap().push(text.into());
    crate::events::repaint();
}

pub enum Dialog {
    NewPlaylist { title: String, description: String, add: Vec<Track> },
    Rename { id: String, title: String, description: String },
    ConfirmDelete { id: String, title: String },
    /// "Импорт плейлиста" (or "Добавить в понравившиеся" from the likes' menu): the text pasted,
    /// where it goes, and what was wrong with it
    Import { text: String, likes: bool, error: String },
    /// "Скачать для офлайн": the lists ticked, and whether they keep themselves complete
    Download { picked: Vec<String>, follow: bool },
    /// "Восстановить из копии?"
    Restore(crate::backup::BackupFile),
    /// "Сбросить статистику?"
    ResetStats,
    /// "Включить полную синхронизацию?" with SoundCloud
    FullSync,
    /// "Статистика трека": the song, and the chart's range (0 week, 1 30 days, 2 year)
    TrackStats { track: Track, range: usize },
    /// Spotify's data archive: the lists found in it and which are ticked
    SpotifyExport { lists: Vec<crate::spotify_export::List>, chosen: Vec<bool>, error: String },
    /// "Теги и обложка" of one of your files (tagEditor.tsx): the fields as typed, and the
    /// cover: unchanged (None), a new picture (Some(Some(data url))) or taken away (Some(None))
    Tags { id: String, title: String, artists: String, album: String, cover: Option<Option<String>> },
}

/// an import running (or just finished): its panel at the bottom
pub struct Importing {
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    pub progress: Arc<std::sync::Mutex<crate::import::Progress>>,
    pub finished_at: Option<Instant>,
}

pub struct App {
    pub data_dir: PathBuf,
    pub player: Arc<Player>,
    pub library: Arc<crate::library::Library>,
    pub offline: Arc<crate::offline::Offline>,
    pub images: Images,
    pub page: Page,
    back: Vec<Page>,
    pub pages: Pages,
    pub toasts: Vec<Toast>,
    pub menu: Option<Menu>,
    pub dialog: Option<Dialog>,
    pub importing: Option<Importing>,
    window: Option<Arc<WindowHandle>>,
    hidden_since: Option<Instant>,
    asleep: bool,
    want_hide: bool,
    want_show: bool,
    quitting: bool,
    started: Instant,
    pub first_frame: Option<Duration>,
    /// the last view of the player, taken once per frame (shared: it holds the whole queue)
    pub view: Rc<View>,
    pub shared: cache::Shared,
    pub tray: bool,
    /// "Позже" on the new version's toast
    pub update_dismissed: bool,
    logo: Option<egui::TextureHandle>,
    pub resolver: Arc<crate::player::resolve::Resolver>,
    pub downloads: Arc<crate::downloads::Downloads>,
    pub keys: keys::Keys,
    /// the folders of "Мои файлы" watched: new files show up, deleted ones go
    pub watcher: Option<Arc<crate::library::Watcher>>,
    /// files are being dragged over the window (the files page lights up)
    pub dragging_files: bool,
    /// paths dropped on the window since the last frame
    dropped: Vec<PathBuf>,
    /// «Итоги года» are open over everything
    pub recap: Option<pages::recap::RecapUi>,
}

/// what the app keeps of the window (to drag it, minimize it, know if it is maximized)
pub struct WindowHandle {
    pub window: std::rc::Weak<Window>,
}

thread_local! {
    static WINDOW: std::cell::RefCell<Option<std::rc::Rc<Window>>> = const { std::cell::RefCell::new(None) };
}

fn with_window<R>(f: impl FnOnce(&Window) -> R) -> Option<R> {
    WINDOW.with(|w| w.borrow().as_ref().map(|w| f(w)))
}

impl App {
    pub fn new(ctx: &egui::Context, data_dir: PathBuf, started: Instant) -> Self {
        theme::apply(ctx);
        let st = state::get();
        apply_language(&st.settings());
        let library = crate::library::Library::new(data_dir.clone());
        let offline = crate::offline::Offline::new(&data_dir);
        crate::scrobble::init(data_dir.clone());
        let resolver = crate::player::resolve::Resolver::new(library.clone(), offline.clone());
        let player = Player::new(resolver.clone(), || {
            cache::player_changed();
            crate::events::repaint();
            crate::presence::changed();
        });
        if st.settings.read().unwrap().resume_on_start {
            if let Some(s) = st.session() {
                if !s.queue.is_empty() {
                    player.restore(s);
                }
            }
        }
        let cache = (!st.settings.read().unwrap().no_cache).then(|| cache_dir().join("covers"));
        let images = Images::new(cache, data_dir.join("local-covers"));
        let keys = keys::Keys::new();
        // as the Tauri build: the watched folders catch up with what changed while it was
        // closed, then follow changes (one thread asleep on a channel; nothing for a picture)
        let watcher = (!std::env::args().any(|a| a == "--snapshot")).then(|| crate::library::Watcher::start(library.clone(), cache::files_changed));
        Self {
            data_dir,
            player,
            library,
            offline: offline.clone(),
            images,
            page: Page::Home,
            back: Vec::new(),
            pages: Pages::default(),
            toasts: Vec::new(),
            menu: None,
            dialog: None,
            importing: None,
            window: None,
            hidden_since: None,
            asleep: false,
            want_hide: false,
            want_show: false,
            quitting: false,
            started,
            first_frame: None,
            view: Default::default(),
            shared: Default::default(),
            tray: false,
            update_dismissed: false,
            logo: None,
            downloads: {
                let d = crate::downloads::Downloads::new(offline.clone(), resolver.clone());
                // a picture of a page (--snapshot) fetches nothing
                if !std::env::args().any(|a| a == "--snapshot") {
                    crate::keep::start(d.clone());
                    crate::updates::start();
                    crate::services::scaccount::start();
                }
                d
            },
            resolver,
            keys,
            watcher,
            dragging_files: false,
            dropped: Vec::new(),
            recap: None,
        }
    }

    // ---- what the window asks of the app ---------------------------------------------------

    pub fn attach_window(&mut self, window: &std::rc::Rc<Window>) {
        WINDOW.with(|w| *w.borrow_mut() = Some(window.clone()));
        self.window = Some(Arc::new(WindowHandle { window: std::rc::Rc::downgrade(window) }));
        crate::system::start();
        self.tray = true;
        self.keys.apply_global(&state::get().settings());
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        crate::presence::start(self.player.clone(), hwnd);
        crate::presence::changed();
    }

    /// The video card was lost and a new one is being set up: every picture it held is gone,
    /// so the covers, icons and the logo are made again as they are next shown, and the fonts
    /// are set again, which sends their atlas whole to the new card.
    pub fn gpu_lost(&mut self, ctx: &egui::Context) {
        self.images.release_all();
        self.logo = None;
        self.pages.jam.qr = None;
        crate::ui::icons::forget(ctx);
        theme::apply(ctx);
    }

    /// out of sight a while: the pictures and the pages go (the window drops its painter too)
    pub fn sleep(&mut self) {
        self.asleep = true;
        self.images.release_all();
        self.pages = std::mem::take(&mut self.pages).asleep();
        self.sleep_shared();
        keys::RECORDING.store(false, std::sync::atomic::Ordering::Relaxed);
        self.logo = None;
        self.menu = None;
    }

    /// started by Windows at sign-in with --hidden: straight to the tray
    pub fn starts_hidden(&self) -> bool {
        std::env::args().any(|a| a == "--hidden" || a == "--minimized")
    }

    pub fn window_shown(&mut self, shown: bool) {
        self.recap_shown(shown);
        if shown {
            self.hidden_since = None;
            self.asleep = false;
            // "Сворачивать в трей" asked while it was going down: it is up again
            self.want_hide = false;
        } else if self.hidden_since.is_none() {
            self.hidden_since = Some(Instant::now());
        }
    }

    pub fn window_minimized(&mut self) {
        if state::get().settings.read().unwrap().minimize_to_tray {
            self.want_hide = true;
        }
        self.window_shown(false);
    }

    pub fn close_to_tray(&self) -> bool {
        !self.quitting && state::get().settings.read().unwrap().close_to_tray && self.tray
    }

    pub fn quit(&mut self) {
        self.quitting = true;
        // a goodbye, so the others in a session do not wait for the timeout
        if let Some(j) = crate::jam::engine::get() {
            j.goodbye();
        }
        self.player.save_session();
        self.player.shutdown();
        state::get().kv.flush();
        crate::presence::quit();
        crate::system::quit();
    }

    /// files or a folder dropped on the window, from Explorer: added (a folder becomes watched)
    /// (Windows sends one event per path: they are gathered and added together on the next frame)
    pub fn dropped_file(&mut self, path: PathBuf) {
        self.dragging_files = false;
        self.dropped.push(path);
    }

    /// Adds files and folders to "Мои файлы" in the background, as `add_paths` of the Tauri
    /// build: a folder is remembered and watched; the result comes as a toast (localFiles.ts).
    pub fn add_local(&self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let lib = self.library.clone();
        let watcher = self.watcher.clone();
        std::thread::spawn(move || {
            let (result, folders) = lib.add(&paths);
            if let Some(w) = &watcher {
                for f in &folders {
                    w.watch(f);
                }
            }
            let (added, skipped) = (result.added.len(), result.skipped);
            if added > 0 {
                let mut text = format!("{} {added}", crate::i18n::t("Добавлено файлов:"));
                if skipped > 0 {
                    text.push_str(&format!(", {} {skipped}", crate::i18n::t("пропущено:")));
                }
                toast_later(text);
            } else if skipped > 0 || folders.is_empty() {
                toast_later(crate::i18n::t("В выбранном нет аудиофайлов"));
            }
            cache::files_changed();
        });
    }

    /// "Перестать следить" for a folder: its songs stay, new ones no longer come
    pub fn unwatch_folder(&self, folder: &str) {
        self.library.unwatch(folder);
        if let Some(w) = &self.watcher {
            w.unwatch(folder);
        }
        cache::files_changed();
    }

    pub fn action(&mut self, a: Action) {
        let p = self.player.clone();
        match a {
            Action::PlayPause => p.toggle(),
            Action::Next => p.next(),
            Action::Prev => p.prev(),
            Action::SeekForward => p.seek_by(5000.0),
            Action::SeekBack => p.seek_by(-5000.0),
            Action::VolumeUp => {
                let v = p.view().volume;
                p.set_volume(v + 0.05)
            }
            Action::VolumeDown => {
                let v = p.view().volume;
                p.set_volume(v - 0.05)
            }
            Action::Mute => p.toggle_mute(),
            Action::Like => {
                if let Some(t) = p.current() {
                    self.toggle_like(&t);
                }
            }
            Action::Shuffle => p.toggle_shuffle(),
            Action::Repeat => p.cycle_repeat(),
            Action::ShowWindow => self.want_show = true,
            // the mini player is the event loop's: it goes there
            Action::ToggleOverlay | Action::HideOverlay => crate::events::send(crate::events::Event::Action(a)),
            Action::Search => {
                self.want_show = true;
                self.go(Page::Search);
                self.pages.search.focus = true;
            }
            Action::Settings => {
                self.want_show = true;
                self.go(Page::Settings);
            }
            Action::NowPlaying => {
                self.want_show = true;
                self.go(Page::Now);
            }
            Action::Quit => crate::events::send(crate::events::Event::Quit),
            Action::Noop => {}
        }
    }

    /// an evplayer:// link given to the program: a session to join (a QR code, an invite)
    pub fn open_link(&mut self, link: &str) {
        let code = crate::jam::protocol::normalize_code(link);
        let Some(jam) = crate::jam::engine::get().cloned() else { return };
        if code.is_empty() {
            self.toast(&format!("Ссылка: {link}"));
            return;
        }
        jam.set_open(true);
        let v = jam.view();
        if v.status == crate::jam::engine::JamStatus::Idle {
            // the whole text: an invite from Discord carries the host's pass after the code
            jam.join(link);
        } else if v.code != code {
            self.toast("Чтобы войти в другую сессию, сначала выйдите из этой");
        }
    }

    pub fn wants_hide(&mut self) -> bool {
        std::mem::take(&mut self.want_hide)
    }

    pub fn wants_show(&mut self) -> bool {
        std::mem::take(&mut self.want_show)
    }

    /// for --snapshot: open a page by its name
    pub fn open_page_by_name(&mut self, name: &str) {
        // "settings:8" opens that tab of the settings
        if let Some(tab) = name.strip_prefix("settings:").and_then(|t| t.parse().ok()) {
            self.pages.settings_tab = tab;
            // the picture of the diagnostics tab shows it without turning it on for good
            if tab == 8 {
                state::get().settings.write().unwrap().dev_tools = true;
            }
            self.page = Page::Settings;
            return;
        }
        // "menu" and "trackstats": the likes with a song's menu (its playlists open) or its statistics
        if name == "menu" || name == "trackstats" {
            let first = state::get().library.read().unwrap().likes.first().map(|l| l.track.clone());
            self.page = Page::Playlist("likes".into());
            if let Some(t) = first {
                if name == "menu" {
                    self.menu = Some(Menu { track: t, at: pos2(700.0, 260.0), playlist_item: None, queue_index: None, sub: true, files_page: false });
                } else {
                    self.dialog = Some(Dialog::TrackStats { track: t, range: 1 });
                }
            }
            return;
        }
        // "search:<words>" opens the search with that query
        if let Some(q) = name.strip_prefix("search:") {
            self.pages.search.query = q.to_string();
            self.page = Page::Search;
            return;
        }
        // "playlist:first" opens the first of your playlists
        if name == "playlist:first" {
            if let Some(p) = state::get().library.read().unwrap().playlists.first() {
                self.page = Page::Playlist(p.id.clone());
                return;
            }
        }
        // "artist:scu:123" or "artist:name:Кино" opens that artist
        if let Some(id) = name.strip_prefix("artist:") {
            self.page = Page::Artist(id.to_string());
            return;
        }
        // "smart:on_repeat" opens that smart list
        if name.starts_with("smart:") {
            self.page = Page::Playlist(name.to_string());
            return;
        }
        // "recap:3": that screen of «Итоги года»
        if let Some(n) = name.strip_prefix("recap:").and_then(|n| n.parse().ok()) {
            self.open_recap_silently();
            if let Some(r) = self.recap.as_mut() {
                r.stand_at(n);
            }
            return;
        }
        // "library:list": the library as a list (only for this picture, nothing is saved)
        if name == "library:list" {
            state::get().settings.write().unwrap().library_view = crate::store::state::LibraryView::List;
            self.page = Page::Library;
            return;
        }
        self.page = match name {
            "now" => Page::Now,
            "search" => Page::Search,
            "library" => Page::Library,
            "likes" => Page::Playlist("likes".into()),
            "files" => Page::Files,
            "settings" => Page::Settings,
            "jam" => {
                if let Some(j) = crate::jam::engine::get() {
                    j.set_open(true);
                }
                Page::Now
            }
            "sound" => {
                self.pages.sound_open = true;
                Page::Library
            }
            _ => Page::Home,
        };
    }

    // ---- helpers for the pages ----------------------------------------------------------------

    pub fn go(&mut self, page: Page) {
        if page != self.page {
            let old = std::mem::replace(&mut self.page, page);
            self.back.push(old);
            if self.back.len() > 50 {
                self.back.remove(0);
            }
            self.page_changed();
        }
        self.menu = None;
    }

    pub fn go_back(&mut self) {
        self.page = self.back.pop().unwrap_or(Page::Home);
        self.menu = None;
        self.page_changed();
    }

    /// Another page is open now. What was typed into the last one's filter, its open menus and
    /// a drag go with it (they are not this page's), a shortcut waiting for its key gives up
    /// (else the window's keys stay dead), and what could not be loaded is tried again.
    fn page_changed(&mut self) {
        self.pages.left();
        keys::RECORDING.store(false, std::sync::atomic::Ordering::Relaxed);
        self.pages.opened(&self.page);
    }

    /// read a link, a code or a list of songs into a playlist (or the likes)
    pub fn start_import(&mut self, text: String, to_likes: Option<bool>) {
        if let Some(i) = &self.importing {
            i.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = Arc::new(std::sync::Mutex::new(crate::import::Progress::default()));
        let (c, p) = (cancel.clone(), progress.clone());
        std::thread::spawn(move || crate::import::run(text, to_likes, c, p));
        self.importing = Some(Importing { cancel, progress, finished_at: None });
    }

    /// queue songs for offline and say how many
    pub fn download(&mut self, tracks: &[Track]) {
        let n = self.downloads.add(tracks);
        self.toast(&if n == 0 { "Уже скачано".to_string() } else { format!("Скачать для офлайн: {}", crate::i18n::tracks(n)) });
    }

    /// the songs saved for offline that the app knows the names of (likes, playlists, history)
    pub fn saved_tracks(&self) -> Vec<Track> {
        let saved = self.saved_now();
        let lib = state::get().library.read().unwrap();
        let hist = state::get().history.lock().unwrap();
        let mut seen = std::collections::HashSet::new();
        lib.likes.iter().map(|l| &l.track)
            .chain(lib.playlists.iter().flat_map(|p| p.items.iter().map(|i| &i.track)))
            .chain(hist.entries.iter().map(|e| &e.track))
            .chain(self.view.queue.iter())
            .filter(|t| saved.ids.contains(&t.id) && seen.insert(t.id.clone()))
            .cloned()
            .collect()
    }

    pub fn toast(&mut self, text: &str) {
        self.toasts.push(Toast { text: crate::i18n::t(text), until: Instant::now() + Duration::from_millis(3200) });
        crate::events::repaint();
    }

    /// the heart: as in the Tauri build, the heart itself shows the change (no toast)
    pub fn toggle_like(&mut self, t: &Track) {
        state::get().update_library(|l| l.toggle_like(t));
    }

    /// a song in a list was pressed: the list becomes the queue
    pub fn play_list(&mut self, tracks: &[Track], index: usize, source: Option<crate::store::state::PlaySource>) {
        self.player.play_from(tracks.to_vec(), index, source);
    }

}

/// the language of the interface, from the settings
pub fn apply_language(s: &crate::store::state::Settings) {
    use crate::store::state::Language;
    let english = match s.language {
        Language::En => true,
        Language::Ru => false,
        Language::Auto => !crate::i18n::system_is_russian(),
    };
    crate::i18n::set_english(english);
}

/// %LOCALAPPDATA%\EvPlayer: what can be fetched again (covers)
pub fn cache_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("EvPlayer").join("native-cache")
}

