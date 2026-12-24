//! The player: the queue, which deck plays what, getting the next song ready, crossfades,
//! skipping a song that will not play. The same behaviour as src/player/engine.ts, with the
//! two <audio> elements replaced by the engine's two decks (audio/engine.rs).
//!
//! Everything the person does comes here as a method call (from the window, a global key, the
//! tray, the media keys). A small thread looks after the player while it plays: ten times a
//! second it notes the position, starts the next song's preparation near the end, notices the
//! end, the armed deck that took over, a source that failed. While nothing plays it sleeps.

pub mod backing;
mod loading;
mod locked;
pub mod matching;
pub mod queue;
pub mod resolve;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::audio::decode::Track as Deck;
use crate::audio::engine::Engine;
use crate::model::{Source, Track};
use crate::state;
use crate::store::state::{PlaySource, Session, HISTORY_AFTER_MS};
use locked::sound_params;
pub use queue::Repeat;
use resolve::{Candidate, Resolve};

/// a source that has not started playing by then counts as not working
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// a song that cannot be played gives way to the next one after this long
const SKIP_BROKEN_AFTER: Duration = Duration::from_millis(500);
/// this many broken songs in a row stop the player (no internet, a service down)
const MAX_FAILED_IN_A_ROW: u32 = 5;
/// how long before the end the next song starts loading
const PREPARE_BEFORE_MS: f64 = 25_000.0;
/// the sound card is let go after the player has been paused this long
const SUSPEND_AFTER: Duration = Duration::from_secs(8);
/// "previous" a few seconds in restarts the song (like most players)
const RESTART_AFTER_MS: f64 = 4000.0;
const TICK: Duration = Duration::from_millis(100);

/// A song's length: the decoder's, unless it is far shorter than the one the service gave
/// (a stream's first piece read for the whole song). Taken as it was, the player faded into
/// the next song or moved on after a few seconds.
fn length_of(decoded: Option<f64>, known: f64) -> f64 {
    match decoded {
        Some(d) if known > 0.0 && d < known * 0.8 => known,
        Some(d) => d,
        None => known,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Error,
}

/// what the window shows of the player
#[derive(Clone, Debug, Default)]
pub struct View {
    pub queue: Vec<Track>,
    pub index: usize,
    pub status: Status,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub volume: f32,
    pub muted: bool,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub error: Option<String>,
    /// the original did not play: a copy of the song from this service is playing
    pub route: Option<Source>,
    /// that copy itself (its artist, title and length), to say which recording plays
    pub copy: Option<Track>,
    /// "opus 160 кбит/с"
    pub quality: Option<String>,
    /// part of the song fetched (0..1)
    pub buffered: f32,
    /// the network is slower than the song
    pub buffering: bool,
}

impl View {
    pub fn current(&self) -> Option<&Track> {
        self.queue.get(self.index)
    }
}

struct Prepared {
    index: usize,
    track: Track,
    deck: Arc<Deck>,
    route: Option<Source>,
    copy: Option<Track>,
    quality: Option<String>,
    armed: bool,
}

struct Core {
    view: View,
    engine: Engine,
    active: usize,
    /// the load in progress; a load whose token is not the current one gave way to another
    token: u64,
    cancel: Arc<AtomicBool>,
    deck: Option<Arc<Deck>>,
    prepared: Option<Prepared>,
    preparing: Option<(u64, usize, String)>,
    /// a song whose preparation failed: it starts the full way at its turn
    prepare_skip: Option<String>,
    /// a crossfade until then: the other deck is let go afterwards
    fading_until: Option<Instant>,
    switched_seen: u64,
    resume_at: f64,
    failed_in_a_row: u32,
    skip_at: Option<(Instant, u64)>,
    paused_since: Option<Instant>,
    // listening: how much of the current song was actually heard
    heard_ms: f64,
    last_pos: f64,
    counted: bool,
    /// the same listen for Last.fm
    scrobble: crate::scrobble::Listen,
    source: Option<PlaySource>,
    source_ids: std::collections::HashSet<String>,
    radio_busy: bool,
    play_when_extended: bool,
    first_track: bool,
    last_saved: String,
    last_save: Instant,
    /// volume levelling of the song playing
    leveler: crate::audio::dsp::loudness::Leveler,
    leveler_track: Option<String>,
    leveler_at: Instant,
    /// the last look at the output device
    device_check: Instant,
    /// the listening session of the song playing (statistics count a session once)
    session: String,
    session_track: Option<Track>,
    /// grows when another list becomes the queue: similar songs looked up for the old one stay out
    queue_gen: u64,
    /// how often the song playing broke off and was taken up again, and where it last did
    breaks: u32,
    broke_at: f64,
}

/// what a person asks the player to do (src/player/engine.ts PlayerAction): during a listening
/// session these go to the session first (jam/engine.rs), which may take them over
#[derive(Clone, Debug)]
pub enum PlayerAction {
    PlayQueue { tracks: Vec<Track>, start: usize },
    PlayIndex(usize),
    Toggle,
    Next,
    Prev,
    Seek(f64),
    Add { track: Track, next: bool },
    Remove(usize),
    Move(usize, usize),
    ClearUpcoming,
    Shuffle,
    Repeat,
}

/// returns true when it took the action over (the player then does nothing itself)
pub type Steer = Arc<dyn Fn(&PlayerAction) -> bool + Send + Sync>;

thread_local! {
    /// the session's own calls on this thread are not steered back to it
    static UNSTEERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// do `f` without the session taking the actions over (the session itself plays this way)
pub fn unsteered<R>(f: impl FnOnce() -> R) -> R {
    let was = UNSTEERED.with(|u| u.replace(true));
    let r = f();
    UNSTEERED.with(|u| u.set(was));
    r
}

pub struct Player {
    /// a listening session steering what is pressed
    steer: Mutex<Option<Steer>>,
    /// a guest of a session: the host's player moves on, this one only follows it (no song
    /// is prepared or started here by itself)
    follower: AtomicBool,
    core: Mutex<Core>,
    wake: Condvar,
    resolver: Arc<dyn Resolve>,
    /// what the person sees changed (the window is told to draw)
    notify: Box<dyn Fn() + Send + Sync>,
}

impl Player {
    pub fn new(resolver: Arc<dyn Resolve>, notify: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        let st = state::get();
        let mut engine = Engine::new();
        let volume = st.volume();
        engine.set_volume(volume);
        engine.set_speed(st.effects.read().unwrap().speed as f32);
        let core = Core {
            view: View { volume, index: 0, ..Default::default() },
            engine,
            active: 0,
            token: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            deck: None,
            prepared: None,
            preparing: None,
            prepare_skip: None,
            fading_until: None,
            switched_seen: 0,
            resume_at: 0.0,
            failed_in_a_row: 0,
            skip_at: None,
            paused_since: None,
            heard_ms: 0.0,
            last_pos: -1.0,
            counted: false,
            scrobble: Default::default(),
            source: None,
            source_ids: Default::default(),
            radio_busy: false,
            play_when_extended: false,
            first_track: true,
            last_saved: String::new(),
            last_save: Instant::now(),
            leveler: Default::default(),
            leveler_track: None,
            leveler_at: Instant::now(),
            device_check: Instant::now(),
            session: String::new(),
            session_track: None,
            queue_gen: 0,
            breaks: 0,
            broke_at: 0.0,
        };
        let me = Arc::new(Self { steer: Mutex::new(None), follower: AtomicBool::new(false), core: Mutex::new(core), wake: Condvar::new(), resolver, notify: Box::new(notify) });
        me.apply_sound();
        let watcher = Arc::downgrade(&me);
        let _ = std::thread::Builder::new().name("player".into()).spawn(move || watch(watcher));
        me
    }

    /// a copy of what the window shows
    pub fn view(&self) -> View {
        let mut c = self.core.lock().unwrap();
        c.refresh_position();
        c.view.clone()
    }

    /// the current song without copying the queue
    pub fn current(&self) -> Option<Track> {
        let c = self.core.lock().unwrap();
        c.view.current().cloned()
    }

    pub fn status(&self) -> Status {
        self.core.lock().unwrap().view.status
    }

    /// the song's length, without copying the queue
    pub fn duration_ms(&self) -> f64 {
        self.core.lock().unwrap().view.duration_ms
    }

    pub fn position_ms(&self) -> f64 {
        let mut c = self.core.lock().unwrap();
        c.refresh_position();
        c.view.position_ms
    }

    /// how far the heard sound is behind the position, in ms (lyrics wait for it)
    pub fn latency_ms(&self) -> f64 {
        self.core.lock().unwrap().engine.latency_ms()
    }

    pub fn device(&self) -> String {
        self.core.lock().unwrap().engine.device.clone()
    }

    fn changed(&self) {
        self.wake.notify_all();
        (self.notify)();
    }

    // ---- a listening session -----------------------------------------------------------------

    /// a session steers the player (None: back to normal); `follower`: this copy follows a host
    pub fn steer_with(&self, steer: Option<Steer>, follower: bool) {
        *self.steer.lock().unwrap() = steer;
        self.follower.store(follower, Ordering::Relaxed);
        if follower {
            self.core.lock().unwrap().drop_prepared();
        }
    }

    /// the session took the action over
    fn steered(&self, a: PlayerAction) -> bool {
        if UNSTEERED.with(|u| u.get()) {
            return false;
        }
        let steer = self.steer.lock().unwrap().clone();
        steer.is_some_and(|s| s(&a))
    }

    fn following(&self) -> bool {
        self.follower.load(Ordering::Relaxed)
    }

    /// the queue as a host shows it, without starting anything (a guest's view)
    pub fn show_queue(&self, queue: Vec<Track>, index: usize) {
        let mut c = self.core.lock().unwrap();
        c.view.queue = queue;
        c.view.index = index;
        drop(c);
        self.changed();
    }

    /// the song playing reached its end (a guest waits for the host's next song)
    pub fn at_end(&self) -> bool {
        self.core.lock().unwrap().deck.as_ref().is_some_and(|d| d.ended.load(Ordering::Relaxed))
    }

    /// what a session's host watches, without copying the queue: (a hash of the queue's songs,
    /// index, status, position)
    pub fn fingerprint(&self) -> (u64, usize, Status, f64) {
        use std::hash::{Hash, Hasher};
        let mut c = self.core.lock().unwrap();
        c.refresh_position();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        c.view.queue.len().hash(&mut h);
        for t in &c.view.queue {
            t.id.hash(&mut h);
        }
        (h.finish(), c.view.index, c.view.status, c.view.position_ms)
    }

    /// the whole queue and where it is, without copying the view twice
    pub fn queue_state(&self) -> (Vec<Track>, usize, Status, f64) {
        let mut c = self.core.lock().unwrap();
        c.refresh_position();
        (c.view.queue.clone(), c.view.index, c.view.status, c.view.position_ms)
    }

    // ---- what the person does --------------------------------------------------------------

    /// play `tracks` from `start`; `source` is the playlist or album they come from
    pub fn play_queue(self: &Arc<Self>, tracks: Vec<Track>, start: usize, source: Option<PlaySource>) {
        if tracks.is_empty() || self.steered(PlayerAction::PlayQueue { tracks: tracks.clone(), start }) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        c.source_ids = if source.is_some() { tracks.iter().map(|t| t.id.clone()).collect() } else { Default::default() };
        c.source = source;
        c.resume_at = 0.0;
        let start = start.min(tracks.len() - 1);
        let (queue, index) = if c.view.shuffle { (queue::shuffled(&tracks, Some(&tracks[start].id)), 0) } else { (tracks, start) };
        c.view.queue = queue;
        c.view.index = index;
        c.queue_gen += 1;
        self.load(&mut c);
        drop(c);
        self.changed();
    }

    /// A song in a list was pressed. The song already on goes on from where it is, but the
    /// list becomes the queue (so "next" plays the next song of that list).
    pub fn play_from(self: &Arc<Self>, tracks: Vec<Track>, index: usize, source: Option<PlaySource>) {
        let Some(track) = tracks.get(index).cloned() else { return };
        if self.steered(PlayerAction::PlayQueue { tracks: tracks.clone(), start: index }) {
            return;
        }
        let same = self.core.lock().unwrap().view.current().map(|t| t.id == track.id).unwrap_or(false);
        if !same {
            return self.play_queue(tracks, index, source);
        }
        {
            let mut c = self.core.lock().unwrap();
            if !queue::same_songs(&c.view.queue, &tracks) {
                let (q, i) = if c.view.shuffle { (queue::shuffled(&tracks, Some(&track.id)), 0) } else { (tracks.clone(), index) };
                c.view.queue = q;
                c.view.index = i;
                c.queue_gen += 1;
                c.source_ids = if source.is_some() { tracks.iter().map(|t| t.id.clone()).collect() } else { Default::default() };
                c.source = source;
                c.drop_prepared();
            }
        }
        self.toggle();
    }

    /// last session's queue, shown paused until play is pressed
    pub fn restore(&self, s: Session) {
        let mut c = self.core.lock().unwrap();
        let index = s.index.max(0) as usize;
        let Some(track) = s.queue.get(index).cloned() else { return };
        c.view.queue = s.queue;
        c.view.index = index;
        c.view.status = Status::Idle;
        c.view.position_ms = s.position_ms;
        c.view.duration_ms = track.duration_ms;
        c.resume_at = if s.position_ms > 3000.0 { s.position_ms } else { 0.0 };
        drop(c);
        self.changed();
    }

    pub fn play_index(self: &Arc<Self>, index: usize) {
        if self.steered(PlayerAction::PlayIndex(index)) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        let Some(track) = c.view.queue.get(index).cloned() else { return };
        c.resume_at = 0.0;
        // "next" onto the song that is already waiting: switch at once
        if c.prepared.as_ref().is_some_and(|p| p.index == index && p.track.id == track.id && p.deck.ready.load(Ordering::Relaxed)) {
            self.transition(&mut c, 0.0);
        } else {
            c.view.index = index;
            self.load(&mut c);
        }
        drop(c);
        self.changed();
    }

    pub fn toggle(self: &Arc<Self>) {
        if self.steered(PlayerAction::Toggle) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        match c.view.status {
            Status::Playing => {
                c.finish_fade();
                c.engine.set_paused(true);
                c.view.status = Status::Paused;
                c.paused_since = Some(Instant::now());
            }
            Status::Paused => {
                if c.engine.ensure_running().is_ok() {
                    // the queue had run out: play starts the last song over
                    if c.deck.as_ref().is_some_and(|d| d.ended.load(Ordering::Relaxed)) {
                        c.seek_to(0.0);
                    }
                    c.engine.set_paused(false);
                    c.view.status = if c.deck.as_ref().is_some_and(|d| d.ready.load(Ordering::Relaxed)) { Status::Playing } else { Status::Loading };
                    c.paused_since = None;
                }
            }
            Status::Idle | Status::Error => {
                if c.view.current().is_some() {
                    self.load(&mut c);
                }
            }
            Status::Loading => {}
        }
        drop(c);
        self.changed();
    }

    pub fn next(self: &Arc<Self>) {
        if self.steered(PlayerAction::Next) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        self.advance(&mut c, true);
        drop(c);
        self.changed();
    }

    pub fn prev(self: &Arc<Self>) {
        if self.steered(PlayerAction::Prev) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        c.refresh_position();
        if c.view.position_ms > RESTART_AFTER_MS {
            c.seek_to(0.0);
        } else if let Some(i) = queue::prev_index(c.view.queue.len(), c.view.index, c.view.repeat) {
            drop(c);
            return self.play_index(i);
        }
        drop(c);
        self.changed();
    }

    pub fn seek(&self, ms: f64) {
        if self.steered(PlayerAction::Seek(ms)) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        c.seek_to(ms);
        drop(c);
        self.changed();
    }

    pub fn seek_by(&self, delta_ms: f64) {
        let mut c = self.core.lock().unwrap();
        c.refresh_position();
        let to = (c.view.position_ms + delta_ms).clamp(0.0, c.view.duration_ms.max(0.0));
        if !UNSTEERED.with(|u| u.get()) && self.steer.lock().unwrap().is_some() {
            drop(c);
            return self.seek(to);
        }
        c.seek_to(to);
        drop(c);
        self.changed();
    }

    pub fn set_volume(&self, v: f32) {
        let mut c = self.core.lock().unwrap();
        let v = v.clamp(0.0, 1.0);
        c.view.volume = v;
        c.view.muted = false;
        c.engine.set_volume(v);
        drop(c);
        state::get().save_volume(v);
        self.changed();
    }

    pub fn toggle_mute(&self) {
        let mut c = self.core.lock().unwrap();
        c.view.muted = !c.view.muted;
        let v = if c.view.muted { 0.0 } else { c.view.volume };
        c.engine.set_volume(v);
        drop(c);
        self.changed();
    }

    pub fn toggle_shuffle(&self) {
        if self.steered(PlayerAction::Shuffle) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        if !c.view.shuffle {
            let first = c.view.current().map(|t| t.id.clone());
            c.view.queue = queue::shuffled(&c.view.queue, first.as_deref());
            c.view.index = 0;
            c.view.shuffle = true;
        } else {
            c.view.shuffle = false;
        }
        c.drop_prepared();
        drop(c);
        self.changed();
    }

    pub fn cycle_repeat(&self) {
        if self.steered(PlayerAction::Repeat) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        c.view.repeat = c.view.repeat.next();
        // the next song was armed to follow; with "repeat one" the same one comes again
        c.drop_prepared();
        drop(c);
        self.changed();
    }

    /// put a song right after the current one, or at the end
    pub fn add(self: &Arc<Self>, track: Track, next: bool) {
        if self.steered(PlayerAction::Add { track: track.clone(), next }) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        if c.view.queue.is_empty() {
            drop(c);
            return self.play_queue(vec![track], 0, None);
        }
        if next {
            let at = c.view.index + 1;
            c.view.queue.insert(at, track);
        } else {
            c.view.queue.push(track);
        }
        c.check_prepared();
        drop(c);
        self.changed();
    }

    pub fn remove(&self, index: usize) {
        if self.steered(PlayerAction::Remove(index)) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        if index == c.view.index || index >= c.view.queue.len() {
            return;
        }
        c.view.queue.remove(index);
        if index < c.view.index {
            c.view.index -= 1;
        }
        c.check_prepared();
        drop(c);
        self.changed();
    }

    pub fn move_song(&self, from: usize, to: usize) {
        if self.steered(PlayerAction::Move(from, to)) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        let index = c.view.index;
        c.view.index = queue::move_in_queue(&mut c.view.queue, index, from, to);
        c.check_prepared();
        drop(c);
        self.changed();
    }

    /// a song's details changed (its tags edited): the queue's copies show them too; what is
    /// playing goes on as it is
    pub fn refresh_track(&self, fresh: &Track) {
        let mut c = self.core.lock().unwrap();
        let mut any = false;
        for t in c.view.queue.iter_mut().filter(|t| t.id == fresh.id) {
            *t = fresh.clone();
            any = true;
        }
        drop(c);
        if any {
            self.changed();
        }
    }

    pub fn clear_upcoming(&self) {
        if self.steered(PlayerAction::ClearUpcoming) {
            return;
        }
        let mut c = self.core.lock().unwrap();
        let keep = (c.view.index + 1).min(c.view.queue.len());
        c.view.queue.truncate(keep);
        c.drop_prepared();
        drop(c);
        self.changed();
    }

    /// a station from one song: the song, then similar ones
    pub fn start_radio(self: &Arc<Self>, seed: Track) {
        if self.steered(PlayerAction::PlayQueue { tracks: vec![seed.clone()], start: 0 }) {
            return;
        }
        self.play_queue(vec![seed.clone()], 0, None);
        // with autoplay on, the similar songs are already being looked up for a queue this short
        if self.core.lock().unwrap().radio_busy {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let mut exclude = std::collections::HashSet::new();
            exclude.insert(seed.id.clone());
            let more = me.resolver.similar(&seed, &exclude);
            let mut c = me.core.lock().unwrap();
            if c.view.current().is_some_and(|t| t.id == seed.id) {
                c.append(more);
            }
            drop(c);
            me.changed();
        });
    }

    /// "Скорость": the speed of every song now (linked: the pitch moves with it)
    pub fn apply_speed(&self, _speed: f64) {
        self.apply_sound();
    }

    /// the effects and the equalizer as they are set now, sent to the sound card's thread
    pub fn apply_sound(&self) {
        let mut c = self.core.lock().unwrap();
        c.apply_sound();
    }

    /// the effects' processing chain on the sound card's thread
    pub fn with_chain<R>(&self, f: impl FnOnce(&mut crate::audio::dsp::Chain) -> R) -> Option<R> {
        let c = self.core.lock().unwrap();
        let mixer = c.engine.mixer().clone();
        drop(c);
        let mut m = mixer.lock().ok()?;
        Some(f(&mut m.chain))
    }

    /// save the queue now (on quit)
    pub fn save_session(&self) {
        let mut c = self.core.lock().unwrap();
        c.save_session(true);
        c.finish_listen();
    }

    /// quit: silence first, so the sound card is not cut mid-sample
    pub fn shutdown(&self) {
        let mut c = self.core.lock().unwrap();
        c.engine.set_paused(true);
        c.cancel.store(true, Ordering::Relaxed);
        drop(c);
        std::thread::sleep(Duration::from_millis(30));
        let mut c = self.core.lock().unwrap();
        c.engine.unload(0);
        c.engine.unload(1);
        c.engine.suspend();
    }

    /// one look at the player while it plays; false when there is nothing to look after
    fn tick(self: &Arc<Self>) -> bool {
        let mut c = self.core.lock().unwrap();
        c.engine.collect();
        let mut changed = false;
        // the armed deck took over
        let switched = c.engine.shared.switched.load(Ordering::Relaxed);
        if switched != c.switched_seen {
            c.switched_seen = switched;
            if c.prepared.as_ref().is_some_and(|p| p.armed) {
                self.took_over(&mut c);
                changed = true;
            }
        }
        if let Some(until) = c.fading_until {
            if Instant::now() >= until {
                c.finish_fade();
            }
        }
        if let Some((at, token)) = c.skip_at {
            if Instant::now() >= at {
                c.skip_at = None;
                if token == c.token && c.view.status == Status::Error && !self.following() {
                    self.advance(&mut c, true);
                    changed = true;
                }
            }
        }
        let playing = c.view.status == Status::Playing;
        if let Some(deck) = c.deck.clone() {
            if playing {
                let before = c.view.position_ms;
                c.refresh_position();
                let pos = c.view.position_ms;
                c.heard(pos);
                c.level_tick();
                if (pos - before).abs() > 250.0 {
                    changed = true;
                }
                // the song broke off in the middle
                if deck.ended.load(Ordering::Relaxed) {
                    if let Some(e) = deck.error() {
                        self.broke_off(&mut c, &e);
                        changed = true;
                    } else if c.prepared.as_ref().is_some_and(|p| p.armed) {
                        // the sound card's thread switches by itself, unless it was armed a moment
                        // after the end: then the switch is made here
                        if c.engine.shared.switched.load(Ordering::Relaxed) == c.switched_seen {
                            self.transition(&mut c, 0.0);
                            changed = true;
                        }
                    } else if self.following() {
                        // a guest: the host's player moves on, and this one follows it
                    } else {
                        self.advance(&mut c, false);
                        changed = true;
                    }
                } else {
                    let known = c.view.current().map(|t| t.duration_ms).unwrap_or(0.0);
                    let duration = length_of(deck.duration_ms(), known);
                    let left = duration - pos;
                    let fade = state::get().settings.read().unwrap().crossfade.max(0.0);
                    if duration > 0.0 && left < PREPARE_BEFORE_MS + fade * 1000.0 && c.prepared.is_none() && c.fading_until.is_none() && !self.following() {
                        self.prepare_next(&mut c);
                    }
                    // the next song's source is dead: it starts the full way at its turn
                    if let Some(id) = c.prepared.as_ref().filter(|p| p.deck.error().is_some()).map(|p| p.track.id.clone()) {
                        c.drop_prepared();
                        c.prepare_skip = Some(id);
                    }
                    let ready = c.prepared.as_ref().is_some_and(|p| p.deck.ready.load(Ordering::Relaxed));
                    // with no crossfade the next song follows the end itself, between two samples
                    if ready && fade <= 0.0 && c.prepared.as_ref().is_some_and(|p| !p.armed) {
                        let spare = 1 - c.active;
                        c.engine.arm(spare, true);
                        if let Some(p) = c.prepared.as_mut() {
                            p.armed = true;
                        }
                    }
                    if fade > 0.0 && ready && duration > 0.0 && left <= fade * 1000.0 && c.view.repeat != Repeat::One && c.fading_until.is_none() {
                        self.transition(&mut c, (left / 1000.0).min(fade));
                        changed = true;
                    }
                }
                let buffering = deck.starved.load(Ordering::Relaxed);
                if buffering != c.view.buffering {
                    c.view.buffering = buffering;
                    changed = true;
                }
                if let Some(r) = deck.remote.lock().unwrap().as_ref() {
                    c.view.buffered = r.fetched();
                } else {
                    c.view.buffered = 1.0;
                }
            }
        }
        // headphones unplugged or another output chosen in the system: the stream moves to the
        // new device; with "pause when headphones are unplugged" the music stops instead of
        // going on from the speakers (the page did this with devicechange)
        if c.device_check.elapsed() > Duration::from_secs(2) && c.engine.is_running() {
            c.device_check = Instant::now();
            if c.engine.output_changed() {
                let pause = state::get().settings.read().unwrap().pause_on_device_change;
                if pause && c.view.status == Status::Playing {
                    c.engine.set_paused(true);
                    c.view.status = Status::Paused;
                    c.paused_since = Some(Instant::now());
                } else if c.view.status == Status::Playing {
                    let _ = c.engine.ensure_running();
                }
                changed = true;
            }
        }
        // the sound card could not be opened when it changed: tried again until it can
        if c.device_check.elapsed() > Duration::from_secs(2) && !c.engine.is_running() && matches!(c.view.status, Status::Playing | Status::Loading) {
            c.device_check = Instant::now();
            let _ = c.engine.ensure_running();
        }
        // a long pause lets the sound card go
        if let Some(since) = c.paused_since {
            if since.elapsed() > SUSPEND_AFTER && c.engine.is_running() {
                c.engine.suspend();
            }
        }
        if c.last_save.elapsed() > Duration::from_secs(10) {
            c.save_session(false);
        }
        let busy = matches!(c.view.status, Status::Playing | Status::Loading) || c.skip_at.is_some() || c.fading_until.is_some() || (c.paused_since.is_some() && c.engine.is_running());
        drop(c);
        if changed {
            (self.notify)();
        }
        busy
    }
}

/// the player's own thread: looks after it while it plays, sleeps while it does not
fn watch(player: std::sync::Weak<Player>) {
    loop {
        let Some(p) = player.upgrade() else { return };
        let busy = p.tick();
        if busy {
            drop(p);
            std::thread::sleep(TICK);
        } else {
            // nothing to look after: sleep until something is done with the player
            let c = p.core.lock().unwrap();
            let _ = p.wake.wait_timeout(c, Duration::from_secs(30)).unwrap();
        }
    }
}

#[cfg(test)]
mod length_tests {
    #[test]
    fn a_length_far_shorter_than_the_song_s_is_not_believed() {
        // the first ten-second piece of a three-minute song
        assert_eq!(super::length_of(Some(10_000.0), 191_000.0), 191_000.0);
        // a copy a little shorter or longer than the original: its own length
        assert_eq!(super::length_of(Some(186_000.0), 191_000.0), 186_000.0);
        assert_eq!(super::length_of(Some(200_000.0), 191_000.0), 200_000.0);
        assert_eq!(super::length_of(None, 191_000.0), 191_000.0);
        assert_eq!(super::length_of(Some(10_000.0), 0.0), 10_000.0);
    }
}
