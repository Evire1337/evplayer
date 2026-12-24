//! What is done to the player's state while it is locked: sound settings, loudness, the
//! position, what counts as heard, failures, the saved session.

use super::*;

/// the effects and the equalizer as the sound card's thread needs them
pub(super) fn sound_params(e: &crate::audio::dsp::eq::EqState, fx: &crate::store::state::Effects) -> crate::audio::dsp::Params {
    use crate::audio::dsp::{eq, BandParams, Params};
    let mut p = Params::default();
    if e.enabled {
        for (slot, b) in p.bands.iter_mut().zip(e.bands.iter()) {
            *slot = BandParams { kind: b.kind, frequency: b.frequency as f32, gain: if b.enabled { b.gain as f32 } else { 0.0 }, q: b.q as f32 };
        }
    }
    // with clip protection the level comes down by most of the boost; a limiter catches the rest
    let headroom = if e.enabled { (if e.protect { -eq::peak_boost_db(&e.bands) * 0.75 } else { 0.0 }) + e.preamp } else { 0.0 };
    p.preamp_db = headroom as f32;
    p.limiter = e.protect && (e.enabled || e.normalize);
    p.normalize = e.normalize;
    // the speed reads the song faster; unlinked, the shifter puts the pitch where it is asked
    p.pitch = if fx.linked { 1.0 } else { (2f64.powf(fx.pitch / 12.0) / fx.speed.clamp(0.5, 2.0)) as f32 };
    p.reverb = if fx.reverb { fx.reverb_amount.clamp(0.0, 1.0) as f32 } else { 0.0 };
    p
}

impl Core {
    pub(super) fn apply_sound(&mut self) {
        let st = state::get();
        let fx = st.effects.read().unwrap().clone();
        let e = st.eq.read().unwrap().clone();
        self.engine.set_speed(fx.speed.clamp(0.5, 2.0) as f32);
        self.engine.set_fx(sound_params(&e, &fx));
        if !e.normalize {
            self.engine.shared.level_db.store(0f32.to_bits(), Ordering::Relaxed);
        }
    }

    /// a new song: the last one's loudness is remembered, this one starts from its own
    pub(super) fn level_for(&mut self, id: &str) {
        let st = state::get();
        if let Some(prev) = &self.leveler_track {
            if self.leveler.settled() {
                if let Some(db) = self.leveler.loudness_db() {
                    st.remember_loudness(prev, db);
                }
            }
        }
        self.leveler = crate::audio::dsp::loudness::Leveler::new(st.remembered_loudness(id));
        self.leveler_track = Some(id.to_string());
        self.leveler_at = Instant::now();
        let g = self.leveler.gain_db(crate::audio::dsp::loudness::TARGET_DB) as f32;
        self.engine.shared.level_db.store(g.to_bits(), Ordering::Relaxed);
    }

    /// a look at the level while the song plays (the page did it every 150 ms, then every second)
    pub(super) fn level_tick(&mut self) {
        if !state::get().eq.read().unwrap().normalize {
            return;
        }
        let every = if self.leveler.settled() { Duration::from_secs(1) } else { Duration::from_millis(150) };
        let dt = self.leveler_at.elapsed();
        if dt < every {
            return;
        }
        self.leveler_at = Instant::now();
        let power = f32::from_bits(self.engine.shared.level_power.load(Ordering::Relaxed)) as f64;
        self.leveler.update(power, dt.as_millis().min(2000) as f64);
        let g = self.leveler.gain_db(crate::audio::dsp::loudness::TARGET_DB) as f32;
        self.engine.shared.level_db.store(g.to_bits(), Ordering::Relaxed);
    }

    pub(super) fn refresh_position(&mut self) {
        if let Some(d) = &self.deck {
            if d.ready.load(Ordering::Relaxed) && matches!(self.view.status, Status::Playing | Status::Paused) {
                self.view.position_ms = d.position_ms();
            }
        }
    }

    pub(super) fn seek_to(&mut self, ms: f64) {
        if !ms.is_finite() {
            return;
        }
        let ms = ms.max(0.0);
        match &self.deck {
            Some(_) if matches!(self.view.status, Status::Playing | Status::Paused | Status::Loading) => {
                let active = self.active;
                self.engine.seek(active, ms);
            }
            // not started yet (a restored session): it starts there
            _ => self.resume_at = ms,
        }
        self.last_pos = ms;
        self.view.position_ms = ms;
        // the song moved away from its end: what was prepared to follow waits again
        if self.prepared.as_ref().is_some_and(|p| p.armed) {
            let spare = 1 - self.active;
            self.engine.arm(spare, true);
        }
    }

    pub(super) fn heard(&mut self, pos: f64) {
        if self.last_pos >= 0.0 {
            let delta = pos - self.last_pos;
            // seeks are not listening: only small steps forward count
            if delta > 0.0 && delta < 3000.0 {
                self.heard_ms += delta;
            }
        }
        self.last_pos = pos;
        if let Some(t) = &self.session_track {
            let length = if self.view.duration_ms > 0.0 { self.view.duration_ms } else { t.duration_ms };
            self.scrobble.heard(t, self.heard_ms, length);
        }
        if !self.counted && self.heard_ms >= HISTORY_AFTER_MS {
            self.counted = true;
            let Some(track) = self.view.current().cloned() else { return };
            let st = state::get();
            if !st.settings.read().unwrap().no_history {
                let from = self.source.clone().filter(|_| self.source_ids.contains(&track.id));
                st.update_history(|h| h.push(&track, from.as_ref()));
            }
            crate::stats::record(&track, &self.session, self.heard_ms);
        }
    }

    /// the song is left: its listened time goes into the statistics (once counted)
    pub(super) fn finish_listen(&mut self) {
        if self.counted {
            if let Some(t) = &self.session_track {
                crate::stats::record(t, &self.session, self.heard_ms);
            }
        }
    }

    pub(super) fn finish_fade(&mut self) {
        if self.fading_until.take().is_some() {
            let active = self.active;
            self.engine.set_gain(active, 1.0);
            self.engine.unload(1 - active);
        }
    }

    /// nothing plays any more: silence, and the sound card may rest after a while
    pub(super) fn stop_sound(&mut self) {
        self.engine.set_paused(true);
        self.paused_since = Some(Instant::now());
    }

    /// songs added at the end, without those already in the queue
    pub(super) fn append(&mut self, more: Vec<Track>) {
        let have: std::collections::HashSet<String> = self.view.queue.iter().map(|t| t.id.clone()).collect();
        self.view.queue.extend(more.into_iter().filter(|t| !have.contains(&t.id)));
    }

    /// does this song come next by itself
    pub(super) fn is_next(&self, index: usize, id: &str) -> bool {
        queue::next_index(self.view.queue.len(), self.view.index, self.view.repeat, false) == Some(index) && self.view.queue.get(index).is_some_and(|t| t.id == id)
    }

    pub(super) fn drop_prepared(&mut self) {
        self.preparing = None;
        if self.prepared.take().is_some() && self.fading_until.is_none() {
            let spare = 1 - self.active;
            self.engine.unload(spare);
        }
    }

    /// the queue changed under the prepared song: get the right one ready instead
    pub(super) fn check_prepared(&mut self) {
        if self.prepared.as_ref().is_some_and(|p| !self.is_next(p.index, &p.track.id)) {
            self.drop_prepared();
        }
        // one still being looked up counts too: it would take the place of the right song
        if self.preparing.as_ref().is_some_and(|(_, i, id)| !self.is_next(*i, id)) {
            self.preparing = None;
        }
    }

    /// the song cannot be played: say why and go on with the next one half a second later
    pub(super) fn failed(&mut self, message: &str) {
        self.failed_in_a_row += 1;
        let message = message.trim_end_matches(['.', ' ']);
        if self.failed_in_a_row >= MAX_FAILED_IN_A_ROW {
            self.failed_in_a_row = 0;
            self.stop_sound();
            self.view.status = Status::Error;
            self.view.error = Some(format!("{message}. Подряд не включилось {MAX_FAILED_IN_A_ROW} треков — проверьте интернет"));
            return;
        }
        self.view.status = Status::Error;
        self.view.error = Some(format!("{message} — включаю следующий"));
        self.skip_at = Some((Instant::now() + SKIP_BROKEN_AFTER, self.token));
    }

    pub(super) fn save_session(&mut self, force: bool) {
        self.last_save = Instant::now();
        if self.view.queue.is_empty() {
            return;
        }
        self.refresh_position();
        let q = &self.view.queue;
        let key = format!("{}|{}|{}|{}|{}", q.len(), q[0].id, q[q.len() - 1].id, self.view.index, (self.view.position_ms / 5000.0).round());
        if key == self.last_saved && !force {
            return;
        }
        self.last_saved = key;
        // a long queue is cut around the current song so the file stays small
        let start = self.view.index.saturating_sub(50);
        let end = (start + 300).min(q.len());
        let s = Session { queue: q[start..end].to_vec(), index: (self.view.index - start) as i64, position_ms: self.view.position_ms };
        state::get().save_session(&s);
    }
}
