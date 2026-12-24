//! Last.fm for the native player: when a song counts as playing and as listened to. Talking to
//! Last.fm itself is in shared/src/lastfm.rs, the same for both builds.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use evplayer_shared::lastfm::{scrobble_after_ms, LastFm, Song};

use crate::model::Track;

/// a song skipped sooner than this is not shown as playing
const PLAYING_AFTER_MS: f64 = 3000.0;

static LASTFM: OnceLock<Arc<LastFm>> = OnceLock::new();

pub fn init(data_dir: PathBuf) {
    let _ = LASTFM.set(LastFm::new(data_dir));
}

/// None: not started (the tests)
pub fn get() -> Option<&'static Arc<LastFm>> {
    LASTFM.get()
}

/// one listen of one song
#[derive(Default)]
pub struct Listen {
    began: Option<Instant>,
    shown: bool,
    sent: bool,
}

impl Listen {
    /// `heard_ms` of the song have really been played so far
    pub fn heard(&mut self, track: &Track, heard_ms: f64, duration_ms: f64) {
        let began = *self.began.get_or_insert_with(Instant::now);
        if self.shown && self.sent {
            return;
        }
        let Some(lastfm) = get().filter(|l| l.signed_in()) else { return };
        let song = || {
            let (title, artist) = crate::player::matching::split_title(track);
            Song { artist, title, duration_ms }
        };
        if !self.shown && heard_ms >= PLAYING_AFTER_MS {
            self.shown = true;
            lastfm.playing(song());
        }
        if !self.sent && scrobble_after_ms(duration_ms).is_some_and(|need| heard_ms >= need) {
            self.sent = true;
            lastfm.heard(song(), began.elapsed());
        }
    }
}
