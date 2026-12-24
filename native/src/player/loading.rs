//! Getting a song to sound: its sources tried one after another, the next song made ready on
//! the other deck, the crossfade and the gapless change, the similar songs after the queue.

use super::*;

impl Player {
    /// start the current song from its first working source
    pub(super) fn load(self: &Arc<Self>, c: &mut Core) {
        self.load_from(c, false);
    }

    /// `again`: the song broke off (a long pause, a network away for a while) and is taken up
    /// where it was, from a fresh address: the same listen, not a new one
    pub(super) fn load_from(self: &Arc<Self>, c: &mut Core, again: bool) {
        let Some(track) = c.view.current().cloned() else { return };
        c.token += 1;
        c.cancel.store(true, Ordering::Relaxed);
        c.cancel = Arc::new(AtomicBool::new(false));
        c.finish_fade();
        c.drop_prepared();
        c.prepare_skip = None;
        c.skip_at = None;
        let active = c.active;
        c.engine.unload(active);
        c.deck = None;
        c.view.status = Status::Loading;
        c.view.position_ms = c.resume_at;
        c.view.duration_ms = track.duration_ms;
        c.view.error = None;
        c.view.route = None;
        c.view.copy = None;
        c.view.quality = None;
        c.view.buffered = 0.0;
        c.play_when_extended = false;
        if again {
            c.last_pos = -1.0;
        } else {
            self.begin(c, &track);
        }
        if let Err(e) = c.engine.ensure_running() {
            c.view.status = Status::Error;
            c.view.error = Some(format!("Звук не выводится: {e}"));
            return;
        }
        c.engine.set_paused(false);
        c.paused_since = None;
        let token = c.token;
        let cancel = c.cancel.clone();
        let me = self.clone();
        let _ = std::thread::Builder::new().name("load".into()).spawn(move || {
            // a song taken up again waits for the network a little longer each time
            let waits: &[u64] = if again { &[0, 2, 5, 10] } else { &[0] };
            for (i, wait) in waits.iter().enumerate() {
                let until = Instant::now() + Duration::from_secs(*wait);
                while Instant::now() < until {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                if me.clone().load_worker(track.clone(), token, cancel.clone(), i + 1 == waits.len()) {
                    return;
                }
            }
        });
    }

    /// true when it is done with (playing, or given way to another song); `last`: no source
    /// worked and there is no further try, so the song is said to have failed
    pub(super) fn load_worker(self: Arc<Self>, track: Track, token: u64, cancel: Arc<AtomicBool>, last: bool) -> bool {
        let mut last_error: Option<String> = None;
        let mut started = false;
        for candidate in self.resolver.clone().candidates(&track, cancel.clone()) {
            if cancel.load(Ordering::Relaxed) {
                return true;
            }
            let candidate = match candidate {
                Ok(c) => c,
                Err(e) => {
                    last_error = Some(e);
                    continue;
                }
            };
            let deck = {
                let mut c = self.core.lock().unwrap();
                if c.token != token {
                    return true;
                }
                let active = c.active;
                // where the song is to start (moved if the time was dragged meanwhile): the same
                // for every source tried, not only the first
                c.resume_at = 0.0;
                let at = c.view.position_ms;
                let deck = c.engine.load(active, candidate.spec.clone(), at);
                c.engine.set_gain(active, 1.0);
                c.engine.play(active, true);
                c.deck = Some(deck.clone());
                deck
            };
            // wait until it really plays, fails, or takes too long
            let since = Instant::now();
            let outcome = loop {
                if cancel.load(Ordering::Relaxed) {
                    return true;
                }
                if let Some(e) = deck.error() {
                    break Err(e);
                }
                if deck.ready.load(Ordering::Relaxed) {
                    break Ok(());
                }
                if since.elapsed() > START_TIMEOUT {
                    break Err("Трек слишком долго не начинается".to_string());
                }
                std::thread::sleep(Duration::from_millis(30));
            };
            match outcome {
                Ok(()) => {
                    let mut c = self.core.lock().unwrap();
                    if c.token != token {
                        return true;
                    }
                    c.failed_in_a_row = 0;
                    c.view.status = if c.engine.shared.paused.load(Ordering::Relaxed) { Status::Paused } else { Status::Playing };
                    c.view.route = candidate.via.as_ref().map(|t| t.source);
                    c.view.copy = candidate.via.clone();
                    c.view.quality = candidate.quality.clone().or_else(|| Some(deck.codec.lock().unwrap().clone()).filter(|s| !s.is_empty()));
                    let known = c.view.current().map(|t| t.duration_ms).unwrap_or(0.0);
                    c.view.duration_ms = length_of(deck.duration_ms(), known.max(c.view.duration_ms));
                    started = true;
                    drop(c);
                    self.changed();
                    break;
                }
                Err(e) => {
                    eprintln!("[player] this source did not play, trying the next: {e}");
                    self.resolver.failed(&track, &candidate);
                    last_error = Some(e);
                }
            }
        }
        if !started && last && !cancel.load(Ordering::Relaxed) {
            let mut c = self.core.lock().unwrap();
            if c.token == token {
                let msg = last_error.unwrap_or_else(|| "Не нашлось, откуда взять звук этой песни".into());
                c.failed(&msg);
            }
            drop(c);
            self.changed();
        }
        started || last || cancel.load(Ordering::Relaxed)
    }

    /// The song playing broke off in the middle: it is taken up again from there (the address
    /// ran out during a long pause, the network was away). Only when that keeps happening does
    /// the next song play.
    pub(super) fn broke_off(self: &Arc<Self>, c: &mut Core, error: &str) {
        let pos = c.view.position_ms;
        if pos > c.broke_at + 30_000.0 {
            c.breaks = 0;
        }
        if c.breaks >= 3 {
            return c.failed(error);
        }
        if c.view.duration_ms > 0.0 && pos > c.view.duration_ms - 3000.0 {
            // nothing worth going back for
            return self.advance(c, false);
        }
        c.breaks += 1;
        c.broke_at = pos;
        c.resume_at = pos;
        if let Some(t) = c.view.current().cloned() {
            self.resolver.stale(&t, c.view.copy.as_ref());
        }
        self.load_from(c, true);
    }

    /// what happens when a song starts, however it started
    pub(super) fn begin(self: &Arc<Self>, c: &mut Core, track: &Track) {
        c.finish_listen();
        c.session = format!("{:x}{:04x}", crate::store::state::now_ms() as u64, rand::random::<u16>());
        c.session_track = Some(track.clone());
        c.level_for(&track.id);
        c.heard_ms = 0.0;
        c.last_pos = -1.0;
        c.counted = false;
        c.scrobble = Default::default();
        c.breaks = 0;
        c.broke_at = 0.0;
        if !c.first_track {
            // effects that are not kept reset with the song
            let fx = state::get().effects.read().unwrap().clone();
            if !fx.keep && !fx.is_neutral() {
                state::get().set_effects(|e| *e = crate::store::state::Effects { keep: false, ..Default::default() });
                c.apply_sound();
            }
        }
        c.first_track = false;
        // a song near the end of the queue: similar songs are added quietly
        let near_end = c.view.index + 2 >= c.view.queue.len();
        if near_end && c.view.repeat == Repeat::Off && state::get().settings.read().unwrap().autoplay {
            self.extend_with_similar(c, false);
        }
        let _ = track;
    }

    pub(super) fn advance(self: &Arc<Self>, c: &mut Core, manual: bool) {
        match queue::next_index(c.view.queue.len(), c.view.index, c.view.repeat, manual) {
            None => {
                if state::get().settings.read().unwrap().autoplay {
                    self.extend_with_similar(c, true);
                } else if manual && c.view.queue.len() > 1 {
                    c.view.index = 0;
                    self.load(c);
                } else {
                    c.stop_sound();
                    c.view.status = Status::Paused;
                }
            }
            Some(i) if i == c.view.index && !manual => {
                c.seek_to(0.0);
                c.engine.set_paused(false);
                c.view.status = Status::Playing;
            }
            Some(i) => {
                if c.prepared.as_ref().is_some_and(|p| p.index == i && p.deck.ready.load(Ordering::Relaxed)) {
                    self.transition(c, 0.0);
                } else {
                    c.view.index = i;
                    c.resume_at = 0.0;
                    self.load(c);
                }
            }
        }
    }

    /// add similar songs after the queue; `play`: jump to the first of them (the queue ran out)
    pub(super) fn extend_with_similar(self: &Arc<Self>, c: &mut Core, play: bool) {
        let Some(seed) = c.view.current().cloned() else { return };
        if play {
            c.play_when_extended = true;
        }
        if c.radio_busy {
            return;
        }
        c.radio_busy = true;
        let from = c.view.index.saturating_sub(100);
        let mut exclude: std::collections::HashSet<String> = c.view.queue[from..].iter().map(|t| t.id.clone()).collect();
        exclude.extend(c.view.queue[from..].iter().map(resolve::song_key));
        let index_then = c.view.index;
        let gen = c.queue_gen;
        let me = self.clone();
        std::thread::spawn(move || {
            let more = me.resolver.similar(&seed, &exclude);
            let mut c = me.core.lock().unwrap();
            c.radio_busy = false;
            let play = std::mem::take(&mut c.play_when_extended);
            if c.queue_gen != gen {
                // another list plays now: these belong to the old one. The new one may be short too
                if play || c.view.index + 2 >= c.view.queue.len() && c.view.repeat == Repeat::Off && state::get().settings.read().unwrap().autoplay {
                    me.extend_with_similar(&mut c, play);
                }
                return;
            }
            if more.is_empty() {
                if play {
                    c.stop_sound();
                    c.view.status = Status::Paused;
                    c.view.error = Some("Не нашлось похожих треков".into());
                }
            } else {
                c.append(more);
                if play && c.view.index == index_then && index_then + 1 < c.view.queue.len() {
                    c.view.index = index_then + 1;
                    c.resume_at = 0.0;
                    me.load(&mut c);
                }
            }
            drop(c);
            me.changed();
        });
    }

    /// get the next song ready on the other deck
    pub(super) fn prepare_next(self: &Arc<Self>, c: &mut Core) {
        if c.view.repeat == Repeat::One || c.prepared.is_some() || c.preparing.is_some() {
            return;
        }
        let Some(index) = queue::next_index(c.view.queue.len(), c.view.index, c.view.repeat, false) else { return };
        if index == c.view.index {
            return;
        }
        let track = c.view.queue[index].clone();
        if c.prepare_skip.as_deref() == Some(track.id.as_str()) {
            return;
        }
        c.preparing = Some((c.token, index, track.id.clone()));
        let token = c.token;
        let cancel = c.cancel.clone();
        let me = self.clone();
        std::thread::spawn(move || {
            let first = me.resolver.clone().candidates(&track, cancel.clone()).find_map(|r| r.ok());
            let mut c = me.core.lock().unwrap();
            // given up meanwhile (another song plays, another one was looked up in its place)
            if c.token != token || !c.preparing.as_ref().is_some_and(|(t, i, id)| *t == token && *i == index && *id == track.id) {
                return;
            }
            c.preparing = None;
            // still the song that comes next: the queue may have been changed meanwhile
            if !c.is_next(index, &track.id) {
                return;
            }
            let Some(Candidate { spec, via, quality }) = first else {
                c.prepare_skip = Some(track.id.clone());
                return;
            };
            let spare = 1 - c.active;
            let deck = c.engine.load(spare, spec, 0.0);
            c.engine.set_gain(spare, 1.0);
            // it is armed once it can really play (tick): a source that turns out dead must not
            // take over, there would be silence with the next song's name on screen
            c.prepared = Some(Prepared { index, track, deck, route: via.as_ref().map(|t| t.source), copy: via, quality, armed: false });
        });
    }

    /// hand over to the prepared song: at once (fade 0) or fading over `fade` seconds
    pub(super) fn transition(self: &Arc<Self>, c: &mut Core, fade: f64) {
        let Some(p) = c.prepared.take() else { return };
        if c.view.queue.get(p.index).map(|t| t.id != p.track.id).unwrap_or(true) {
            let spare = 1 - c.active;
            c.engine.unload(spare);
            return self.advance(c, false);
        }
        let old = c.active;
        let new = 1 - old;
        c.active = new;
        c.token += 1;
        c.cancel.store(true, Ordering::Relaxed);
        c.cancel = Arc::new(AtomicBool::new(false));
        c.engine.arm(new, false);
        if fade > 0.2 {
            c.engine.set_gain(new, 0.0);
            c.engine.play(new, true);
            c.engine.fade(new, 1.0, fade as f32);
            c.engine.fade(old, 0.0, fade as f32);
            c.fading_until = Some(Instant::now() + Duration::from_secs_f64(fade + 0.15));
        } else {
            c.engine.set_gain(new, 1.0);
            c.engine.play(new, true);
            c.engine.unload(old);
        }
        // pressed while paused: the sound card may be resting
        let _ = c.engine.ensure_running();
        c.paused_since = None;
        c.engine.set_paused(false);
        c.deck = Some(p.deck.clone());
        c.view.index = p.index;
        c.view.status = Status::Playing;
        c.view.position_ms = 0.0;
        c.view.duration_ms = length_of(p.deck.duration_ms(), p.track.duration_ms);
        c.view.error = None;
        c.view.route = p.route;
        c.view.copy = p.copy;
        c.view.quality = p.quality.or_else(|| Some(p.deck.codec.lock().unwrap().clone()).filter(|s| !s.is_empty()));
        c.failed_in_a_row = 0;
        self.begin(c, &p.track);
    }

    /// the armed deck took over by itself at the end of the song (no crossfade)
    pub(super) fn took_over(self: &Arc<Self>, c: &mut Core) {
        let Some(p) = c.prepared.take() else { return };
        let old = c.active;
        c.active = 1 - old;
        c.engine.unload(old);
        if !c.is_next(p.index, &p.track.id) {
            // the queue was changed in the very last moment: the right song instead
            c.view.index = queue::next_index(c.view.queue.len(), c.view.index, c.view.repeat, false).unwrap_or(c.view.index);
            c.resume_at = 0.0;
            return self.load(c);
        }
        c.token += 1;
        c.deck = Some(p.deck.clone());
        c.view.index = p.index;
        c.view.status = Status::Playing;
        c.view.position_ms = 0.0;
        c.view.duration_ms = length_of(p.deck.duration_ms(), p.track.duration_ms);
        c.view.error = None;
        c.view.route = p.route;
        c.view.copy = p.copy;
        c.view.quality = p.quality.or_else(|| Some(p.deck.codec.lock().unwrap().clone()).filter(|s| !s.is_empty()));
        self.begin(c, &p.track);
    }
}
