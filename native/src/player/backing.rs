//! The music of «Итоги года»: the year's own songs under the stories, each from its middle, one
//! fading into the next as the screens change (docs/year-recap.md says which song goes with
//! which screen). It has its own output next to the player's, so the queue, the history, the
//! statistics and the media keys know nothing of it. The whole of it lives while the stories
//! are open; dropped, it fades out and lets the sound card go.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::resolve::{Candidate, Resolve};
use crate::audio::decode::Track as Deck;
use crate::audio::dsp::loudness::{Leveler, TARGET_DB};
use crate::audio::engine::Engine;
use crate::model::Track;
use crate::state;

/// a song starts this far in: past the intro, near its best part
const START_AT: f64 = 0.35;
/// one song into another, in seconds
const FADE_S: f32 = 1.2;
/// the last song when the stories close
const FADE_OUT_S: f32 = 0.6;
const TICK: Duration = Duration::from_millis(100);
/// a source that has not begun by then is given up for the next one
const START_TIMEOUT: Duration = Duration::from_secs(12);

enum Order {
    /// this song now, and the one that will probably be wanted after it
    Play(Track, Option<Track>),
    Silent(bool),
    Found(String, Vec<Candidate>),
    Stop,
}

pub struct Backing {
    orders: Sender<Order>,
    wanted: Option<String>,
    silent: bool,
    /// the song that sounds now
    pub now: Arc<Mutex<Option<String>>>,
}

impl Backing {
    pub fn start(resolver: Arc<dyn Resolve>, volume: f32, silent: bool) -> Self {
        let (orders, rx) = channel();
        let back = orders.clone();
        let now = Arc::new(Mutex::new(None));
        let n = now.clone();
        let _ = std::thread::Builder::new().name("recap music".into()).spawn(move || run(rx, back, resolver, volume, silent, n));
        Self { orders, wanted: None, silent, now }
    }

    /// the song of the screen shown; asked every frame, it changes the music only when the song does
    pub fn play(&mut self, track: &Track, after: Option<&Track>) {
        if self.wanted.as_deref() != Some(track.id.as_str()) {
            self.wanted = Some(track.id.clone());
            let _ = self.orders.send(Order::Play(track.clone(), after.cloned()));
        }
    }

    /// the button on the stories, a hidden window: quiet, and back where it was
    pub fn silent(&mut self, on: bool) {
        if self.silent != on {
            self.silent = on;
            let _ = self.orders.send(Order::Silent(on));
        }
    }
}

impl Drop for Backing {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
    }
}

/// where the music of a song starts
fn start_ms(duration_ms: f64) -> f64 {
    if duration_ms > 45_000.0 { duration_ms * START_AT } else { 0.0 }
}

struct Trying {
    id: String,
    deck: Arc<Deck>,
    slot: usize,
    since: Instant,
}

/// looks up where songs can be played from, each once, on threads of their own
struct Lookup {
    resolver: Arc<dyn Resolve>,
    back: Sender<Order>,
    stop: Arc<AtomicBool>,
    asked: HashSet<String>,
}

impl Lookup {
    fn ask(&mut self, t: &Track) {
        if !self.asked.insert(t.id.clone()) {
            return;
        }
        let (t, r, stop, back) = (t.clone(), self.resolver.clone(), self.stop.clone(), self.back.clone());
        std::thread::spawn(move || {
            let list = r.candidates(&t, stop.clone()).filter_map(Result::ok).take(2).collect();
            if !stop.load(Ordering::Relaxed) {
                let _ = back.send(Order::Found(t.id, list));
            }
        });
    }
}

fn run(rx: Receiver<Order>, back: Sender<Order>, resolver: Arc<dyn Resolve>, volume: f32, mut silent: bool, now: Arc<Mutex<Option<String>>>) {
    let mut engine = Engine::new();
    engine.set_volume(volume);
    let eq = state::get().eq.read().unwrap().clone();
    // the equalizer and levelling as in the player, but at the songs' own speed and pitch
    engine.set_fx(super::sound_params(&eq, &Default::default()));
    engine.set_paused(silent);
    let mut quiet_since = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let mut lookup = Lookup { resolver, back, stop: stop.clone(), asked: HashSet::new() };
    let mut found: HashMap<String, Vec<Candidate>> = HashMap::new();
    // the song wanted (and its length), the one being started, the one that sounds, the one
    // fading out
    let mut wanted: Option<(String, f64)> = None;
    let mut trying: Option<Trying> = None;
    let mut playing: Option<(usize, String)> = None;
    let mut old: Option<(usize, Instant)> = None;
    let mut leveler = Leveler::default();
    loop {
        match rx.recv_timeout(TICK) {
            Ok(Order::Play(t, after)) => {
                lookup.ask(&t);
                if let Some(a) = after {
                    lookup.ask(&a);
                }
                // back to the one still on: nothing to change
                let on = playing.as_ref().is_some_and(|(_, id)| *id == t.id);
                wanted = (!on).then_some((t.id, t.duration_ms));
            }
            Ok(Order::Silent(on)) => {
                silent = on;
                quiet_since = Instant::now();
                if on || engine.ensure_running().is_ok() {
                    engine.set_paused(on);
                }
            }
            Ok(Order::Found(id, list)) => {
                found.insert(id, list);
            }
            Ok(Order::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        engine.collect();
        if silent {
            if engine.is_running() && quiet_since.elapsed() > Duration::from_secs(1) {
                engine.suspend();
            }
            continue;
        }
        if let Some((slot, _)) = old.filter(|(_, at)| at.elapsed().as_secs_f32() > FADE_S + 0.1) {
            engine.unload(slot);
            old = None;
        }
        // the one being started: it sounds now, or its next source is tried
        if let Some(t) = trying.take() {
            if wanted.as_ref().is_none_or(|(id, _)| *id != t.id) || t.deck.error().is_some() || t.since.elapsed() > START_TIMEOUT {
                engine.unload(t.slot);
            } else if t.deck.ready.load(Ordering::Relaxed) {
                if let Some((p, _)) = playing.take() {
                    engine.fade(p, 0.0, FADE_S);
                    old = Some((p, Instant::now()));
                }
                leveler = Leveler::new(state::get().remembered_loudness(&t.id));
                engine.play(t.slot, true);
                engine.fade(t.slot, 1.0, FADE_S);
                *now.lock().unwrap() = Some(t.id.clone());
                playing = Some((t.slot, t.id));
                wanted = None;
            } else {
                trying = Some(t);
            }
        }
        // start what is wanted, once its address is known and a deck is free
        if let (Some((id, length)), None, None) = (&wanted, &trying, old) {
            if let Some(list) = found.get_mut(id) {
                if list.is_empty() || engine.ensure_running().is_err() {
                    // it cannot be played: the song before goes on
                    wanted = None;
                } else {
                    let slot = playing.as_ref().map(|(p, _)| 1 - p).unwrap_or(0);
                    let deck = engine.load(slot, list.remove(0).spec, start_ms(*length));
                    engine.set_gain(slot, 0.0);
                    trying = Some(Trying { id: id.clone(), deck, slot, since: Instant::now() });
                    // an address serves once: asked for again when the story comes back to it
                    lookup.asked.remove(id);
                    let id = id.clone();
                    if list.is_empty() {
                        found.remove(&id);
                    }
                }
            }
        }
        if eq.normalize && playing.is_some() {
            let power = f32::from_bits(engine.shared.level_power.load(Ordering::Relaxed)) as f64;
            leveler.update(power, TICK.as_millis() as f64);
            engine.shared.level_db.store((leveler.gain_db(TARGET_DB) as f32).to_bits(), Ordering::Relaxed);
        }
    }
    stop.store(true, Ordering::Relaxed);
    if let (Some((p, _)), false) = (playing, silent) {
        engine.fade(p, 0.0, FADE_OUT_S);
        std::thread::sleep(Duration::from_secs_f32(FADE_OUT_S + 0.1));
    }
    engine.unload(0);
    engine.unload(1);
    engine.suspend();
}
