//! What happens to the sound after the decks meet, in the order of src/audio/graph.ts:
//!   pitch shifter -> dry + reverb -> levelling -> preamp -> equalizer bands -> limiter
//! (the volume comes after, in output.rs). Each stage is skipped while it changes nothing,
//! so with everything off the chain costs a few comparisons per block.
//!
//! Settings come from the main side as a whole `Params` through a lock-free ring; changes
//! glide (the equalizer's levels over a few hundred milliseconds, like the page's
//! setTargetAtTime), so dragging a point or switching a preset never clicks.

pub mod eq;
pub mod loudness;
mod pitch;
mod reverb;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use eq::{coefficients, BandType, Coefficients, MAX_BANDS};

use super::output::Shared;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandParams {
    pub kind: BandType,
    pub frequency: f32,
    /// dB; 0 for a band that is off
    pub gain: f32,
    pub q: f32,
}

impl Default for BandParams {
    fn default() -> Self {
        Self { kind: BandType::Peaking, frequency: 1000.0, gain: 0.0, q: 1.0 }
    }
}

/// everything the chain needs to know, sent whole on every change
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub bands: [BandParams; MAX_BANDS],
    /// the level before the bands, dB (the preamp and the clip-protection headroom)
    pub preamp_db: f32,
    pub limiter: bool,
    /// volume levelling on: the level gain comes from `Shared::level_db`
    pub normalize: bool,
    /// the pitch shifter's ratio (1: off)
    pub pitch: f32,
    /// 0: no reverb
    pub reverb: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self { bands: [BandParams::default(); MAX_BANDS], preamp_db: 0.0, limiter: false, normalize: false, pitch: 1.0, reverb: 0.0 }
    }
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    c: Coefficients,
    /// direct form II transposed state, per channel
    z: [[f64; 2]; 2],
    /// the band as it is now (gliding toward the target)
    now: BandParams,
}

impl Biquad {
    #[inline(always)]
    fn run(&mut self, ch: usize, x: f64) -> f64 {
        let c = &self.c;
        let z = &mut self.z[ch];
        let y = c.b0 * x + z[0];
        z[0] = c.b1 * x - c.a1 * y + z[1];
        z[1] = c.b2 * x - c.a2 * y;
        // a band ringing out after the sound stops does not sink into subnormal numbers
        if z[0].abs() < 1e-30 {
            z[0] = 0.0;
        }
        if z[1].abs() < 1e-30 {
            z[1] = 0.0;
        }
        y
    }
}

/// The page's DynamicsCompressor as "Защита от хрипа" set it: threshold -1 dBFS, ratio 20, hard
/// knee, attack 3 ms, release 120 ms, and the browser's 6 ms look-ahead. The gain moves
/// smoothly and is put on the sound 6 ms late, so a peak is turned down before it arrives.
/// (It used to cut each sample over the line at once: that is clipping, and with a bass boost
/// it rasped.)
struct Limiter {
    /// the gain reduction now, dB (0: none)
    reduction: f32,
    attack: f32,
    release: f32,
    delay: Vec<[f32; 2]>,
    at: usize,
}

impl Limiter {
    const RATIO: f32 = 20.0;
    const THRESHOLD_DB: f32 = -1.0;
    /// The browser's compressor also turns everything up a little, to make up for what it takes
    /// from the peaks: by 0.6 of what it would take from a full-scale one. Without it the
    /// native build was half a dB quieter with the protection on
    const MAKEUP_DB: f32 = 0.6 * -Self::THRESHOLD_DB * (1.0 - 1.0 / Self::RATIO);
    const LOOKAHEAD_MS: f32 = 6.0;

    fn new(rate: u32) -> Self {
        let k = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * rate as f32)).exp();
        let n = ((Self::LOOKAHEAD_MS * 0.001 * rate as f32) as usize).max(1);
        Self { reduction: 0.0, attack: k(3.0), release: k(120.0), delay: vec![[0.0; 2]; n], at: 0 }
    }

    /// one frame in, the frame of 6 ms ago out, turned down as much as the peaks now need
    #[inline(always)]
    fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = l.abs().max(r.abs());
        // dB over the threshold, and the reduction a 20:1 ratio asks for
        let over = if peak > 0.89 { (20.0 * peak.log10() - Self::THRESHOLD_DB).max(0.0) } else { 0.0 };
        let want = over * (1.0 - 1.0 / Self::RATIO);
        let k = if want > self.reduction { self.attack } else { self.release };
        self.reduction += (want - self.reduction) * k;
        if self.reduction < 1e-6 {
            self.reduction = 0.0;
        }
        let [dl, dr] = std::mem::replace(&mut self.delay[self.at], [l, r]);
        self.at += 1;
        if self.at == self.delay.len() {
            self.at = 0;
        }
        if self.reduction == 0.0 {
            return (dl, dr);
        }
        let g = 10f32.powf(-self.reduction / 20.0);
        (dl * g, dr * g)
    }
}

pub struct Chain {
    rate: u32,
    params: Params,
    incoming: Option<rtrb::Consumer<Params>>,
    shared: Option<Arc<Shared>>,
    bands: [Biquad; MAX_BANDS],
    /// the preamp as it is now, linear
    preamp: f32,
    level: f32,
    limiter: Limiter,
    /// what the limiter adds back, as it is now, linear
    makeup: f32,
    pitch: pitch::Shifter,
    reverb: reverb::Reverb,
    /// the reverb's level as it is now (it fades out before it is switched off)
    wet: f32,
}

impl Chain {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            params: Params::default(),
            incoming: None,
            shared: None,
            bands: [Biquad::default(); MAX_BANDS],
            preamp: 1.0,
            level: 1.0,
            limiter: Limiter::new(rate),
            makeup: 1.0,
            pitch: pitch::Shifter::new(),
            reverb: reverb::Reverb::new(rate),
            wet: 0.0,
        }
    }

    /// where the settings come from, and where the measured level goes
    pub fn connect(&mut self, incoming: rtrb::Consumer<Params>, shared: Arc<Shared>) {
        self.incoming = Some(incoming);
        self.shared = Some(shared);
    }

    fn take_params(&mut self) {
        if let Some(rx) = &mut self.incoming {
            while let Ok(p) = rx.pop() {
                self.params = p;
            }
        }
    }

    /// the bands glide toward their settings: about a quarter of the way per block
    fn glide_bands(&mut self) {
        let rate = self.rate as f64;
        for (b, want) in self.bands.iter_mut().zip(self.params.bands.iter()) {
            // the sound card's rate changed: the band starts at its setting (nothing to glide
            // from; a step from NaN stays NaN, which left the equalizer without effect on
            // every card that does not run at 48 kHz)
            if b.now.gain.is_nan() {
                b.now = *want;
                b.z = Default::default();
                b.c = coefficients(b.now.kind, b.now.frequency as f64, b.now.gain as f64, b.now.q as f64, rate);
                continue;
            }
            if b.now == *want {
                continue;
            }
            let near = |a: f32, b: f32, eps: f32| (a - b).abs() <= eps;
            if b.now.kind != want.kind {
                b.now.kind = want.kind;
            }
            let step = |a: f32, t: f32| a + (t - a) * 0.35;
            b.now.gain = if near(b.now.gain, want.gain, 0.01) { want.gain } else { step(b.now.gain, want.gain) };
            b.now.frequency = if near(b.now.frequency, want.frequency, 0.5) { want.frequency } else { step(b.now.frequency, want.frequency) };
            b.now.q = if near(b.now.q, want.q, 0.001) { want.q } else { step(b.now.q, want.q) };
            b.c = coefficients(b.now.kind, b.now.frequency as f64, b.now.gain as f64, b.now.q as f64, rate);
        }
    }

    /// `buf`: interleaved stereo at the sound card's rate
    pub fn process(&mut self, buf: &mut [f32], rate: u32) {
        if rate != self.rate {
            self.rate = rate;
            self.limiter = Limiter::new(rate);
            self.reverb = reverb::Reverb::new(rate);
            for b in &mut self.bands {
                b.now = BandParams::default();
                b.now.gain = f32::NAN; // recomputed on the next glide
            }
        }
        self.take_params();
        let p = self.params;
        let frames = buf.len() / 2;

        // pitch
        if (p.pitch - 1.0).abs() > 1e-4 || self.pitch.busy() {
            self.pitch.process(buf, p.pitch);
        }

        // reverb: the tail fades out before the reverb is let go
        let wet_target = p.reverb.clamp(0.0, 1.0);
        if wet_target > 0.0 || self.wet > 0.0001 {
            self.reverb.process(buf, &mut self.wet, wet_target, frames);
        }

        // The level the player measures for volume levelling: of both channels mixed into one,
        // as the browser's meter hears a song. Measured apart, a song with a wide stereo picture
        // counts as louder than it did there, and was turned down more.
        if let Some(sh) = &self.shared {
            if p.normalize && frames > 0 {
                let sum: f64 = buf.chunks_exact(2).map(|f| ((f[0] + f[1]) as f64 * 0.5).powi(2)).sum();
                sh.level_power.store(((sum / frames as f64) as f32).to_bits(), Ordering::Relaxed);
            }
        }

        // levelling, preamp, bands, limiter
        let level_db = match &self.shared {
            Some(sh) if p.normalize => f32::from_bits(sh.level_db.load(Ordering::Relaxed)),
            _ => 0.0,
        };
        let level_target = 10f32.powf(level_db / 20.0);
        let preamp_target = 10f32.powf(p.preamp_db / 20.0);
        self.glide_bands();
        let any_band = self.bands.iter().any(|b| b.now.gain != 0.0 && !b.now.gain.is_nan());
        let level_k = 1.0 - (-1.0 / (1.2 * self.rate as f32)).exp(); // tau 1.2 s
        let pre_k = 1.0 - (-1.0 / (0.02 * self.rate as f32)).exp();
        let makeup_target = if p.limiter { 10f32.powf(Limiter::MAKEUP_DB / 20.0) } else { 1.0 };
        let steady = (self.level - level_target).abs() < 1e-4 && (self.preamp - preamp_target).abs() < 1e-4 && (self.makeup - makeup_target).abs() < 1e-4;
        if !any_band && !p.limiter && steady && (level_target - 1.0).abs() < 1e-4 && (preamp_target - 1.0).abs() < 1e-4 {
            self.level = level_target;
            self.preamp = preamp_target;
            self.makeup = makeup_target;
            return;
        }
        for i in 0..frames {
            self.level += (level_target - self.level) * level_k;
            self.preamp += (preamp_target - self.preamp) * pre_k;
            self.makeup += (makeup_target - self.makeup) * pre_k;
            let g = self.level * self.preamp;
            let mut l = (buf[2 * i] * g) as f64;
            let mut r = (buf[2 * i + 1] * g) as f64;
            if any_band {
                for b in self.bands.iter_mut() {
                    if b.now.gain != 0.0 && !b.now.gain.is_nan() {
                        l = b.run(0, l);
                        r = b.run(1, r);
                    }
                }
            }
            let (mut l, mut r) = (l as f32, r as f32);
            if p.limiter {
                (l, r) = self.limiter.run(l, r);
            }
            buf[2 * i] = l * self.makeup;
            buf[2 * i + 1] = r * self.makeup;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_equalizer_works_on_a_card_of_another_rate() {
        // 44.1 kHz headphones: a 1 kHz tone with +12 dB at 1 kHz gets about four times louder
        let mut c = Chain::new(48_000);
        c.params.bands[0] = BandParams { kind: BandType::Peaking, frequency: 1000.0, gain: 12.0, q: 1.0 };
        let mut peak = 0f32;
        for block in 0..60 {
            let mut buf: Vec<f32> = (0..441).flat_map(|i| {
                let s = (2.0 * std::f32::consts::PI * 1000.0 * (block * 441 + i) as f32 / 44_100.0).sin() * 0.05;
                [s, s]
            }).collect();
            c.process(&mut buf, 44_100);
            peak = buf.iter().fold(0f32, |m, s| m.max(s.abs()));
        }
        assert!((peak - 0.199).abs() < 0.01, "{peak}");
    }

    fn tone(freq: f32, rate: u32, frames: usize, amp: f32) -> Vec<f32> {
        (0..frames).flat_map(|i| {
            let s = (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * amp;
            [s, s]
        }).collect()
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt()
    }

    #[test]
    fn with_everything_off_the_sound_is_untouched() {
        let mut c = Chain::new(48_000);
        let mut buf = tone(440.0, 48_000, 4800, 0.5);
        let orig = buf.clone();
        c.process(&mut buf, 48_000);
        assert_eq!(buf, orig);
    }

    #[test]
    fn a_band_boosts_its_frequency_by_its_gain() {
        let mut c = Chain::new(48_000);
        let (mut tx, rx) = rtrb::RingBuffer::new(4);
        c.connect(rx, Shared::new());
        let mut p = Params::default();
        p.bands[0] = BandParams { kind: BandType::Peaking, frequency: 1000.0, gain: 6.0, q: 1.0 };
        tx.push(p).unwrap();
        // let the glide settle, then measure
        for _ in 0..40 {
            let mut b = tone(1000.0, 48_000, 480, 0.1);
            c.process(&mut b, 48_000);
        }
        let mut b = tone(1000.0, 48_000, 4800, 0.1);
        let before = rms(&b);
        c.process(&mut b, 48_000);
        let db = 20.0 * (rms(&b[2000..]) / before).log10();
        assert!((db - 6.0).abs() < 0.3, "{db}");
    }

    /// `cargo test --release chain_cost -- --ignored --nocapture`: the processor time of a
    /// second of sound through ten bands, the reverb and the limiter
    #[test]
    #[ignore]
    fn chain_cost() {
        let mut c = Chain::new(48_000);
        let (mut tx, rx) = rtrb::RingBuffer::new(4);
        c.connect(rx, Shared::new());
        let mut p = Params { limiter: true, reverb: 0.5, preamp_db: 3.0, ..Params::default() };
        for (i, b) in p.bands.iter_mut().enumerate() {
            *b = BandParams { kind: BandType::Peaking, frequency: 31.0 * 2f32.powi(i as i32), gain: 6.0, q: 1.4 };
        }
        tx.push(p).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..100 {
            let mut b = tone(200.0, 48_000, 480, 0.8);
            c.process(&mut b, 48_000);
        }
        // and a second of silence after it (the reverb's tail fading out)
        for _ in 0..100 {
            let mut b = vec![0f32; 960];
            c.process(&mut b, 48_000);
        }
        println!("two seconds of sound in {:?}", t.elapsed());
    }

    /// a loud, bassy song made of tones and noise, the same on every run (and easy to make again
    /// in a browser, to compare the two builds)
    fn loud_song(frames: usize) -> Vec<f32> {
        let rate = 48_000.0f64;
        let mut seed = 12345u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            seed as f64 / 2_147_483_648.0 - 1.0
        };
        let w = 2.0 * std::f64::consts::PI;
        (0..frames).flat_map(|i| {
            let t = i as f64 / rate;
            let (kick, hat) = ((i % 24_000) as f64 / rate, (i % 12_000) as f64 / rate);
            let low = (w * 55.0 * kick).sin() * (-kick * 9.0).exp() + 0.5 * (w * 82.4 * t).sin();
            let hat = 0.25 * (-hat * 40.0).exp();
            let l = (1.6 * (low + 0.18 * ((w * 220.0 * t).sin() + (w * 330.3 * t).sin()) + hat * noise())).tanh() * 0.98;
            let r = (1.6 * (low + 0.18 * ((w * 277.2 * t).sin() + (w * 440.7 * t).sin()) + hat * noise())).tanh() * 0.98;
            [l as f32, r as f32]
        }).collect()
    }

    /// the song through the six bands at `gains`: its level in dB from the third second on
    fn song_level(gains: [f32; 6], preamp_db: f32, limiter: bool) -> (f32, f32) {
        let mut c = Chain::new(48_000);
        let mut p = Params { limiter, preamp_db, ..Params::default() };
        for ((slot, b), g) in p.bands.iter_mut().zip(eq::default_bands()).zip(gains) {
            *slot = BandParams { kind: b.kind, frequency: b.frequency as f32, gain: g, q: b.q as f32 };
        }
        c.params = p;
        let mut song = loud_song(48_000 * 8);
        for block in song.chunks_mut(960) {
            c.process(block, 48_000);
        }
        let heard = &song[48_000 * 4..];
        (20.0 * rms(heard).log10(), heard.iter().fold(0f32, |m, s| m.max(s.abs())))
    }

    #[test]
    fn as_loud_as_in_the_browser_build() {
        let (flat, bass, more) = ([0.0; 6], [6.0, 2.5, 0.0, 0.0, 0.0, 0.0], [12.0, 6.0, 0.0, 0.0, 0.0, 0.0]);
        // the same song through the page's graph in Chromium (an OfflineAudioContext), dB
        for (name, gains, preamp, limiter, page) in [
            ("nothing", flat, 0.0, false, -5.38),
            ("protection", flat, 0.0, true, -4.92),
            ("protection, a quiet song", flat, -8.0, true, -12.81),
            ("bass", bass, 0.0, false, -2.84),
            ("bass, protection", bass, -5.2, true, -7.48),
            ("a lot of bass", more, 0.0, false, 0.36),
            ("a lot of bass, protection", more, -10.0, true, -9.08),
        ] {
            let (db, _) = song_level(gains, preamp, limiter);
            assert!((db - page).abs() < 0.15, "{name}: {db} here, {page} there");
        }
    }

    #[test]
    fn a_song_is_measured_as_the_browser_heard_it() {
        // the channels against each other cancel out: half as loud a meter reading as the sum
        let mut c = Chain::new(48_000);
        let shared = Shared::new();
        let (_tx, rx) = rtrb::RingBuffer::new(1);
        c.connect(rx, shared.clone());
        c.params.normalize = true;
        c.process(&mut [0.5, 0.5].repeat(480), 48_000);
        assert!((Shared::f(&shared.level_power) - 0.25).abs() < 1e-6);
        c.process(&mut [0.5, 0.0].repeat(480), 48_000);
        assert!((Shared::f(&shared.level_power) - 0.0625).abs() < 1e-3);
    }

    #[test]
    fn the_limiter_turns_loud_sound_down_without_clipping_it() {
        let mut c = Chain::new(48_000);
        let (mut tx, rx) = rtrb::RingBuffer::new(4);
        c.connect(rx, Shared::new());
        // a 200 Hz tone 10 dB over full scale
        tx.push(Params { limiter: true, preamp_db: 12.0, ..Params::default() }).unwrap();
        let mut out = Vec::new();
        for _ in 0..100 {
            let mut b = tone(200.0, 48_000, 480, 0.8);
            c.process(&mut b, 48_000);
            out = b;
        }
        let peak = out.iter().fold(0.0, |m: f32, s| m.max(s.abs()));
        // 20:1 above the threshold: about full scale, as the page's compressor leaves it
        assert!(peak > 0.9 && peak < 1.2, "{peak}");
        // the gain is steady, so the wave keeps its shape: a sine still, not a clipped one
        let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
        assert!((peak / rms - std::f32::consts::SQRT_2).abs() < 0.03, "crest {}", peak / rms);
    }
}
