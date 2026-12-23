//! What the pages work out from the library, the history and the statistics, kept until one of
//! those changes. The window is laid out on every move of the mouse, and copying and sorting
//! hundreds of songs each time made that slower the more music there was; now a frame costs
//! the same whatever the library holds, and the work is done once after a change.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::App;
use crate::model::Track;
use crate::state;

/// an answer and what it was worked out for; asked for anything else, it is worked out anew
pub struct Memo<K, V>(Option<(K, Rc<V>)>);

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: PartialEq, V> Memo<K, V> {
    pub fn get(&mut self, key: K, make: impl FnOnce() -> V) -> Rc<V> {
        match &self.0 {
            Some((k, v)) if *k == key => v.clone(),
            _ => {
                let v = Rc::new(make());
                self.0 = Some((key, v.clone()));
                v
            }
        }
    }
}

/// The state everything kept here depends on: another stamp, and it is worked out again. Taken
/// once a frame.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Stamp {
    library: u64,
    history: u64,
    stats: u64,
    /// the index of "Мои файлы"
    files: u64,
    /// the songs saved for offline
    saved: u64,
    english: bool,
}

static FILES: AtomicU64 = AtomicU64::new(0);
static SAVED: AtomicU64 = AtomicU64::new(0);
static STATS: AtomicU64 = AtomicU64::new(0);
static PLAYER: AtomicU64 = AtomicU64::new(0);

/// the player told that something it shows changed (the queue, the song, the volume, …)
pub fn player_changed() {
    PLAYER.fetch_add(1, Ordering::Release);
}

/// the player is looked at whole at least this often: how much of a song is fetched moves
/// without a word from it
const WHOLE_VIEW_EVERY: Duration = Duration::from_millis(1000);

/// "Мои файлы" changed (files added, edited, taken out, or found by the watcher): called after
/// the change by whoever made it, on any thread
pub fn files_changed() {
    FILES.fetch_add(1, Ordering::Release);
    crate::events::repaint();
}

/// saved copies were deleted (a finished download shows in the downloads' own count)
pub fn saved_changed() {
    SAVED.fetch_add(1, Ordering::Release);
    crate::events::repaint();
}

/// the statistics were reset
pub fn stats_changed() {
    STATS.fetch_add(1, Ordering::Release);
}

fn hash_of(v: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// a listen adds time to today's total, so the total and the day tell one state from another
fn stats_stamp() -> u64 {
    hash_of((crate::stats::listened_today().to_bits(), chrono::Local::now().date_naive(), STATS.load(Ordering::Acquire)))
}

/// the newest entry is the one that moves, and it carries the time it was played
fn history_stamp() -> u64 {
    let h = state::get().history.lock().unwrap();
    hash_of((h.entries.len(), h.sources.len(), h.entries.first().map(|e| (&e.track.id, &e.played_at)), h.sources.first().map(|s| &s.played_at)))
}

/// the songs saved for offline
#[derive(Default)]
pub struct Saved {
    pub ids: HashSet<String>,
    pub bytes: u64,
}

/// what the whole window uses, brought up to date at the start of a frame
#[derive(Default)]
pub struct Shared {
    pub stamp: Stamp,
    liked: Rc<HashSet<String>>,
    saved: Rc<Saved>,
    fresh: bool,
    /// the offline marks the song rows have now: the saved songs' stamp and those being fetched
    marked: Cell<Option<u64>>,
    /// the player's changes counted at the last whole look at it, and when that was
    viewed: Option<(u64, Instant)>,
    files: Memo<u64, usize>,
    smart: Memo<Stamp, Vec<SmartList>>,
}

/// a playlist that fills itself, with its songs
pub struct SmartList {
    pub kind: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub hue: f32,
    pub tracks: Vec<Track>,
}

impl App {
    /// a frame begins: look at what changed since the last one
    pub fn refresh_shared(&mut self) {
        // each version is read before the data it stands for: a change in between is seen
        // again next frame, never missed
        let stamp = Stamp {
            library: crate::keep::library_version(),
            history: history_stamp(),
            stats: stats_stamp(),
            files: FILES.load(Ordering::Acquire),
            saved: hash_of((self.downloads.status().done_count, SAVED.load(Ordering::Acquire))),
            english: crate::i18n::is_english(),
        };
        let old = self.shared.stamp;
        if !self.shared.fresh || old.library != stamp.library {
            self.shared.liked = Rc::new(state::get().library.read().unwrap().likes.iter().map(|l| l.track.id.clone()).collect());
        }
        if !self.shared.fresh || old.saved != stamp.saved {
            let list = self.downloads.saved();
            self.shared.saved = Rc::new(Saved { bytes: list.iter().map(|e| e.size).sum(), ids: list.into_iter().map(|e| e.id).collect() });
        }
        self.shared.stamp = stamp;
        self.shared.fresh = true;
    }

    /// What the player shows now. Its view holds the whole queue, thousands of songs when all of
    /// "Мои файлы" play: copied when the player says something changed, else only the position
    /// and what moves with it are asked for.
    pub fn refresh_view(&mut self) {
        let count = PLAYER.load(Ordering::Acquire);
        let fresh = self.shared.viewed.is_some_and(|(n, at)| n == count && at.elapsed() < WHOLE_VIEW_EVERY);
        if let Some(v) = Rc::get_mut(&mut self.view).filter(|_| fresh) {
            v.position_ms = self.player.position_ms();
            v.duration_ms = self.player.duration_ms();
            v.status = self.player.status();
            return;
        }
        self.view = Rc::new(self.player.view());
        self.shared.viewed = Some((count, Instant::now()));
    }

    pub fn is_liked(&self, id: &str) -> bool {
        if self.shared.fresh && self.shared.stamp.library == crate::keep::library_version() {
            return self.shared.liked.contains(id);
        }
        state::get().library.read().unwrap().is_liked(id)
    }

    pub fn liked_ids(&self) -> Rc<HashSet<String>> {
        self.shared.liked.clone()
    }

    /// the songs saved for offline, as of this frame
    pub fn saved_now(&self) -> Rc<Saved> {
        self.shared.saved.clone()
    }

    /// the offline marks of the song rows drawn next
    pub fn mark_kept(&self) {
        let saving: HashSet<String> = self.downloads.status().running.into_keys().collect();
        let mut names: Vec<&String> = saving.iter().collect();
        names.sort();
        let key = hash_of((self.shared.stamp.saved, names));
        if self.shared.marked.replace(Some(key)) != Some(key) {
            crate::ui::widgets::set_kept(self.shared.saved.ids.clone(), saving);
        }
    }

    /// saved copies go from the disk
    pub fn forget_saved(&self, ids: &[String]) {
        self.downloads.remove(ids);
        saved_changed();
    }

    /// how many songs "Мои файлы" has
    pub fn files_count(&mut self) -> usize {
        let library = &self.library;
        *self.shared.files.get(self.shared.stamp.files, || library.list().len())
    }

    /// the playlists that fill themselves, also the empty ones
    pub fn smart_lists(&mut self) -> Rc<Vec<SmartList>> {
        self.shared.smart.get(self.shared.stamp, || {
            let liked: Vec<Track> = state::get().library.read().unwrap().likes.iter().map(|l| l.track.clone()).collect();
            crate::stats::SMART.iter().map(|&(kind, title, desc, hue)| SmartList { kind, title, desc, hue, tracks: crate::stats::smart(kind, &liked, 100) }).collect()
        })
    }

    /// the window sleeps: the lists go (the liked and saved ids are a few kilobytes, and the
    /// mini player asks for them)
    pub fn sleep_shared(&mut self) {
        self.shared.smart = Memo::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_out_once_per_key() {
        let mut m: Memo<(u64, String), usize> = Memo::default();
        let mut made = 0;
        for (v, q) in [(1, "a"), (1, "a"), (2, "a"), (2, "b"), (2, "b")] {
            let r = m.get((v, q.to_string()), || {
                made += 1;
                made
            });
            assert_eq!(*r, made);
        }
        assert_eq!(made, 3);
    }
}
