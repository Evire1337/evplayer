//! The sound as the player sees it: load a song on a deck, play, pause, seek, fade. The work
//! is done by the decoder threads (decode.rs) and the sound card's thread (output.rs).
//!
//! The output to the sound card is opened on the first play and paused when the player has
//! been quiet a while (the player decides when), so an idle EvPlayer keeps no audio thread
//! busy and the system can let the sound card sleep.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::decode::{Block, Decoder, Track, RING_BLOCKS};
use super::output::{Cmd, DeckIn, Mixer, Shared};
use super::source::Spec;

pub struct Engine {
    pub shared: Arc<Shared>,
    cmds: rtrb::Producer<Cmd>,
    fx: rtrb::Producer<super::dsp::Params>,
    /// settings that found the ring full (the sound card rests): sent when there is room
    fx_waiting: Option<super::dsp::Params>,
    trash: rtrb::Consumer<DeckIn>,
    mixer: Arc<Mutex<Mixer>>,
    stream: Option<cpal::Stream>,
    running: bool,
    decks: [Option<Decoder>; 2],
    /// what the sound card is ("Динамики (Realtek) · 48 кГц"), for the diagnostics
    pub device: String,
    /// the system's id of that device (to notice when the default one changes)
    device_id: String,
}

impl Engine {
    pub fn new() -> Self {
        let shared = Shared::new();
        let (cmds, crx) = rtrb::RingBuffer::new(64);
        let (ttx, trash) = rtrb::RingBuffer::new(16);
        let (fx, fx_rx) = rtrb::RingBuffer::new(32);
        let mixer = Arc::new(Mutex::new(Mixer::with_fx(crx, ttx, shared.clone(), 48_000, Some(fx_rx))));
        Self { shared, cmds, fx, fx_waiting: None, trash, mixer, stream: None, running: false, decks: [None, None], device: String::new(), device_id: String::new() }
    }

    fn build(&mut self) -> Result<(), String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("нет устройства вывода звука")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = config.sample_rate();
        let channels = config.channels() as usize;
        self.device = format!("{} · {} кГц", device.description().map(|d| d.to_string()).unwrap_or_else(|_| "звуковая карта".into()), rate / 1000);
        self.device_id = device.id().map(|i| i.to_string()).unwrap_or_default();
        self.shared.device_rate.store(rate, Ordering::Relaxed);
        if let Ok(mut m) = self.mixer.lock() {
            m.set_rate(rate);
        }
        let mixer = self.mixer.clone();
        let shared = self.shared.clone();
        let err_shared = self.shared.clone();
        let on_error = move |e: cpal::Error| {
            eprintln!("[audio] {e}");
            err_shared.broken.store(true, Ordering::Relaxed);
        };
        let stream_config: cpal::StreamConfig = config.config();
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream::<f32, _, _>(
                stream_config,
                move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    note_latency(&shared, info);
                    match mixer.try_lock() {
                        Ok(mut m) => m.render(out, channels),
                        Err(_) => out.fill(0.0),
                    }
                },
                on_error,
                None,
            ),
            cpal::SampleFormat::I16 => {
                let mut buf = Vec::<f32>::new();
                device.build_output_stream::<i16, _, _>(
                    stream_config,
                    move |out: &mut [i16], info: &cpal::OutputCallbackInfo| {
                        note_latency(&shared, info);
                        if buf.len() < out.len() {
                            buf.resize(out.len(), 0.0);
                        }
                        let b = &mut buf[..out.len()];
                        match mixer.try_lock() {
                            Ok(mut m) => m.render(b, channels),
                            Err(_) => b.fill(0.0),
                        }
                        for (o, s) in out.iter_mut().zip(b.iter()) {
                            *o = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                        }
                    },
                    on_error,
                    None,
                )
            }
            other => return Err(format!("формат звуковой карты {other:?} не поддерживается")),
        }
        .map_err(|e| e.to_string())?;
        self.stream = Some(stream);
        self.shared.broken.store(false, Ordering::Relaxed);
        Ok(())
    }

    /// the sound card is open and running
    pub fn ensure_running(&mut self) -> Result<(), String> {
        if self.shared.broken.load(Ordering::Relaxed) {
            // unplugged headphones, a changed default device: open the new one
            self.stream = None;
            self.running = false;
        }
        if self.stream.is_none() {
            self.build()?;
        }
        if !self.running {
            if let Some(s) = &self.stream {
                s.play().map_err(|e| e.to_string())?;
            }
            self.running = true;
        }
        Ok(())
    }

    /// let the sound card go quiet (after a long pause): nothing runs until the next play
    pub fn suspend(&mut self) {
        if self.running {
            if let Some(s) = &self.stream {
                let _ = s.pause();
            }
            self.running = false;
        }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// The sound card the stream plays to went away, or the system's default output changed
    /// (headphones unplugged or plugged in). The stream is then made anew on the next play.
    pub fn output_changed(&mut self) -> bool {
        if self.stream.is_none() {
            return false;
        }
        let now = cpal::default_host().default_output_device().and_then(|d| d.id().ok()).map(|i| i.to_string()).unwrap_or_default();
        let changed = self.shared.broken.load(Ordering::Relaxed) || now != self.device_id;
        if changed {
            self.shared.broken.store(true, Ordering::Relaxed);
            self.running = false;
        }
        changed
    }

    /// the sound card's thread let go of songs: freed here
    pub fn collect(&mut self) {
        while self.trash.pop().is_ok() {}
        if let Some(p) = self.fx_waiting.take() {
            self.set_fx(p);
        }
    }

    fn send(&mut self, cmd: Cmd) {
        self.collect();
        if let Err(rtrb::PushError::Full(_)) = self.cmds.push(cmd) {
            eprintln!("[audio] command ring full");
        }
    }

    /// decode `spec` on `deck` from `start_ms`; the deck stays silent until `play`
    pub fn load(&mut self, deck: usize, spec: Spec, start_ms: f64) -> Arc<Track> {
        let (prod, cons) = rtrb::RingBuffer::<Block>::new(RING_BLOCKS);
        let dec = Decoder::start(spec, start_ms, prod);
        let track = dec.track.clone();
        if start_ms > 0.0 {
            track.pos.store((start_ms / 1000.0 * 44_100.0) as u64, Ordering::Relaxed);
        }
        self.send(Cmd::Load(deck, DeckIn { ring: cons, track: track.clone() }));
        self.decks[deck] = Some(dec);
        track
    }

    pub fn unload(&mut self, deck: usize) {
        self.send(Cmd::Unload(deck));
        self.decks[deck] = None;
    }

    pub fn track(&self, deck: usize) -> Option<Arc<Track>> {
        self.decks[deck].as_ref().map(|d| d.track.clone())
    }

    pub fn play(&mut self, deck: usize, on: bool) {
        self.send(Cmd::Play(deck, on));
    }

    pub fn set_gain(&mut self, deck: usize, gain: f32) {
        self.send(Cmd::SetGain(deck, gain));
    }

    pub fn fade(&mut self, deck: usize, to: f32, secs: f32) {
        self.send(Cmd::Fade(deck, to, secs));
    }

    /// `deck` starts by itself the moment the other one's song ends
    pub fn arm(&mut self, deck: usize, on: bool) {
        self.send(Cmd::Arm(deck, on));
    }

    pub fn seek(&mut self, deck: usize, ms: f64) {
        if let Some(d) = &self.decks[deck] {
            d.seek(ms);
            // a song that ran to its end stopped its deck: going back into it plays again
            // ("repeat one", dragging the time back after the last song)
            self.send(Cmd::Play(deck, true));
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    pub fn set_volume(&mut self, v: f32) {
        self.shared.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// the effects and the equalizer, whole
    pub fn set_fx(&mut self, p: super::dsp::Params) {
        // while the sound card rests nobody takes them: the newest wait and go in later
        self.fx_waiting = self.fx.push(p).err().map(|rtrb::PushError::Full(p)| p);
    }

    pub fn set_speed(&mut self, s: f32) {
        self.shared.speed.store(s.clamp(0.25, 4.0).to_bits(), Ordering::Relaxed);
    }

    /// the sound you hear is this far behind the position (the sound card's buffer)
    pub fn latency_ms(&self) -> f64 {
        self.shared.latency_us.load(Ordering::Relaxed) as f64 / 1000.0
    }

    pub fn mixer(&self) -> &Arc<Mutex<Mixer>> {
        &self.mixer
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

fn note_latency(shared: &Shared, info: &cpal::OutputCallbackInfo) {
    let ts = info.timestamp();
    let d = ts.playback.duration_since(ts.callback);
    shared.latency_us.store(d.as_micros().min(u32::MAX as u128) as u32, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// half a second of a loud tone, 48 kHz mono 16 bit
    fn tone(name: &str) -> std::path::PathBuf {
        let n = 24_000u32;
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + n * 2).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(48_000u32.to_le_bytes());
        b.extend(96_000u32.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((n * 2).to_le_bytes());
        for i in 0..n {
            b.extend((((i as f32 * 0.1).sin() * 20_000.0) as i16).to_le_bytes());
        }
        let p = std::env::temp_dir().join(format!("evplayer-{name}-{}.wav", std::process::id()));
        std::fs::write(&p, b).unwrap();
        p
    }

    /// render (no sound card) until `done`, the loudest sample heard on the way
    fn render_until(e: &Engine, done: impl Fn() -> bool) -> f32 {
        let mut out = vec![0f32; 960];
        let mut peak = 0f32;
        let since = Instant::now();
        while !done() && since.elapsed() < Duration::from_secs(5) {
            e.mixer().lock().unwrap().render(&mut out, 2);
            peak = out.iter().fold(peak, |m, s| m.max(s.abs()));
            std::thread::sleep(Duration::from_millis(1));
        }
        peak
    }

    #[test]
    fn a_song_that_ended_plays_again_when_sought() {
        // "repeat one" is exactly this: at the end, back to 0
        let file = tone("again");
        let mut e = Engine::new();
        e.set_volume(1.0);
        e.set_paused(false);
        let t = e.load(0, Spec::File(file.clone()), 0.0);
        e.set_gain(0, 1.0);
        e.play(0, true);
        assert!(render_until(&e, || t.ended.load(Ordering::Relaxed)) > 0.3);
        assert!(t.ended.load(Ordering::Relaxed), "it reached its end");
        e.seek(0, 0.0);
        let mut heard = 0f32;
        for _ in 0..40 {
            heard = heard.max(render_until(&e, || t.pos.load(Ordering::Relaxed) > 4000));
            if heard > 0.3 {
                break;
            }
        }
        assert!(heard > 0.3, "the second time was silent");
        drop(e);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn settings_made_while_the_card_rests_are_not_lost() {
        let mut e = Engine::new();
        for i in 0..50 {
            e.set_fx(super::super::dsp::Params { preamp_db: -(i as f32), ..Default::default() });
        }
        assert_eq!(e.fx_waiting.map(|p| p.preamp_db), Some(-49.0));
        let mut out = vec![0f32; 960];
        e.mixer().lock().unwrap().render(&mut out, 2);
        e.collect();
        assert!(e.fx_waiting.is_none(), "the newest went in as soon as there was room");
    }
}
