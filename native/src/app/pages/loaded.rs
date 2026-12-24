//! What a page asks a service for: asked on a thread, kept while the page is the same.

use super::super::task::Load;

/// what a page loads from a service, kept per page
pub struct Loaded<T> {
    /// what the answer is for; empty: nothing asked yet, or to be asked again
    key: String,
    pub(super) load: Load<T>,
    /// the answer before the one being waited for (`keeping`)
    pub(super) before: Option<T>,
    /// when the answer came
    at: Option<std::time::Instant>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Self { key: String::new(), load: Load::Idle, before: None, at: None }
    }
}

impl<T: Send + 'static> Loaded<T> {
    /// load for `key` (again when the key changed); the answer when it is in
    pub fn get(&mut self, key: &str, f: impl FnOnce() -> T + Send + 'static) -> Option<&T> {
        if self.key != key {
            self.begin(key, f);
        }
        self.before = None;
        self.poll();
        self.load.ready()
    }

    /// The same for a row whose answer only grows old (recommendations): the last answer stays
    /// on screen until the new one is in, so a song that starts or a like does not blank it.
    pub fn keeping(&mut self, key: &str, f: impl FnOnce() -> T + Send + 'static) -> Option<&T> {
        if self.key != key {
            if let Load::Ready(v) = std::mem::replace(&mut self.load, Load::Idle) {
                self.before = Some(v);
            }
            self.begin(key, f);
        }
        self.poll();
        if self.load.ready().is_some() {
            self.before = None;
        }
        self.load.ready().or(self.before.as_ref())
    }

    fn begin(&mut self, key: &str, f: impl FnOnce() -> T + Send + 'static) {
        self.key = key.to_string();
        self.at = None;
        self.load = Load::start(f);
    }

    pub(super) fn poll(&mut self) {
        if !self.load.poll() && self.at.is_none() {
            self.at = Some(std::time::Instant::now());
        }
    }

    /// an answer that is no good (no network at that moment) and at least `age` old is asked
    /// for again the next time the page wants it; how long until then, when it is too fresh
    pub fn retry_if(&mut self, age: std::time::Duration, bad: impl FnOnce(&T) -> bool) -> Option<std::time::Duration> {
        if !self.load.ready().is_some_and(bad) {
            return None;
        }
        let left = age.saturating_sub(self.at.map(|t| t.elapsed()).unwrap_or(age));
        if left.is_zero() {
            self.key.clear();
        }
        Some(left)
    }
}

/// a row that came back empty is looked for again when the page is opened after this long
pub const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(60);
