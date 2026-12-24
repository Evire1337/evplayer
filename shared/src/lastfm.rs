//! Last.fm: what is playing, and every song listened to, in the person's Last.fm profile.
//! Both builds use this one module; the players only say "this song began" and "this one was
//! listened to" (`scrobble_after_ms` says when that is).
//!
//! Sign-in goes through the person's browser: Last.fm asks there, and gives a session key for
//! the program. The password never comes here. Songs heard without a connection wait in a small
//! file next to the library and go out with the next one.
//!
//! Last.fm wants every program to have an API key and its secret. They come with the build
//! (EVPLAYER_LASTFM_KEY and EVPLAYER_LASTFM_SECRET while it compiles); a build without them
//! asks the person for their own.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const API: &str = "https://ws.audioscrobbler.com/2.0/";
const SIGN_IN: &str = "https://www.last.fm/api/auth/";
/// how long the browser's answer is waited for
const SIGN_IN_WAIT: Duration = Duration::from_secs(5 * 60);
const ASK_EVERY: Duration = Duration::from_secs(3);
/// as many songs as Last.fm takes at once
const BATCH: usize = 50;
/// Last.fm refuses songs older than two weeks
const KEPT_FOR_S: u64 = 14 * 24 * 3600;
const KEPT_MOST: usize = 2000;

const SHORTEST_MS: f64 = 30_000.0;
const LISTENED_MS: f64 = 240_000.0;

/// How much of a song has to be heard before it counts, as Last.fm asks: half of it, four
/// minutes of a long one. None: too short to count at all.
pub fn scrobble_after_ms(duration_ms: f64) -> Option<f64> {
    (duration_ms > SHORTEST_MS).then(|| (duration_ms / 2.0).min(LISTENED_MS))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub artist: String,
    pub title: String,
    #[serde(default)]
    pub duration_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Heard {
    #[serde(flatten)]
    song: Song,
    /// when it began, seconds since 1970
    at: u64,
}

/// what is kept in lastfm.json
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    name: Option<String>,
    session: Option<String>,
    /// the person's own key and secret, for a build that has none
    api_key: String,
    secret: String,
    queue: Vec<Heard>,
}

/// what the settings show
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// there is a key to talk to Last.fm with
    pub ready: bool,
    /// it came with the build: nothing to fill in
    pub built_in: bool,
    pub api_key: String,
    pub name: Option<String>,
    /// the browser is open and its answer is waited for
    pub signing_in: bool,
    /// songs that wait for a connection
    pub waiting: usize,
    pub error: Option<String>,
}

#[derive(Default)]
struct Live {
    signing_in: bool,
    sending: bool,
    now: Option<Song>,
    error: Option<String>,
}

pub struct LastFm {
    file: PathBuf,
    api: String,
    built_in: Option<(&'static str, &'static str)>,
    saved: Mutex<Saved>,
    live: Mutex<Live>,
    /// a newer sign-in (or a sign-out) ends the one that waits
    turn: AtomicU64,
}

enum Problem {
    /// Last.fm's own answer: its number and words
    Said(i64, String),
    /// no connection, or something else than an answer came
    Unreachable(String),
}

impl Problem {
    fn text(&self) -> String {
        match self {
            Problem::Said(4 | 9 | 14 | 15, _) => "Last.fm просит войти заново".into(),
            Problem::Said(10 | 13 | 26, _) => "Last.fm не принял API key или секрет".into(),
            Problem::Said(n, text) => format!("Last.fm: {text} ({n})"),
            Problem::Unreachable(e) => format!("Last.fm не отвечает: {e}"),
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Last.fm's signature: every parameter by name, then the secret, as MD5
fn signature(params: &BTreeMap<String, String>, secret: &str) -> String {
    use md5::{Digest, Md5};
    let mut h = Md5::new();
    for (k, v) in params {
        h.update(k);
        h.update(v);
    }
    h.update(secret);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

impl LastFm {
    pub fn new(dir: PathBuf) -> Arc<Self> {
        let built_in = match (option_env!("EVPLAYER_LASTFM_KEY"), option_env!("EVPLAYER_LASTFM_SECRET")) {
            (Some(k), Some(s)) if !k.is_empty() && !s.is_empty() => Some((k, s)),
            _ => None,
        };
        Self::at(dir, API.into(), built_in)
    }

    fn at(dir: PathBuf, api: String, built_in: Option<(&'static str, &'static str)>) -> Arc<Self> {
        let file = dir.join("lastfm.json");
        let saved = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(Self { file, api, built_in, saved: Mutex::new(saved), live: Default::default(), turn: AtomicU64::new(0) })
    }

    pub fn status(&self) -> Status {
        let s = self.saved.lock().unwrap();
        let l = self.live.lock().unwrap();
        Status {
            ready: self.built_in.is_some() || (!s.api_key.is_empty() && !s.secret.is_empty()),
            built_in: self.built_in.is_some(),
            api_key: s.api_key.clone(),
            name: s.name.clone(),
            signing_in: l.signing_in,
            waiting: s.queue.len(),
            error: l.error.clone(),
        }
    }

    fn change(&self, f: impl FnOnce(&mut Saved)) {
        let mut s = self.saved.lock().unwrap();
        f(&mut s);
        // written aside and put in place whole: a crash in between leaves the old file
        let part = self.file.with_extension("json.part");
        if let Ok(json) = serde_json::to_vec(&*s) {
            let _ = std::fs::write(&part, json).and_then(|_| std::fs::rename(&part, &self.file));
        }
    }

    /// the person's own key and secret; the sign-in made with another key is no good for them
    pub fn set_keys(&self, api_key: &str, secret: &str) -> Result<(), String> {
        let (key, secret) = (api_key.trim().to_lowercase(), secret.trim().to_lowercase());
        let fits = |s: &str| s.is_empty() || (s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit()));
        if !fits(&key) || !fits(&secret) {
            return Err("API key и секрет Last.fm — это 32 знака: цифры и буквы от a до f".into());
        }
        self.sign_out();
        self.change(|s| (s.api_key, s.secret) = (key, secret));
        Ok(())
    }

    fn keys(&self) -> (String, String) {
        if let Some((k, s)) = self.built_in {
            return (k.into(), s.into());
        }
        let s = self.saved.lock().unwrap();
        (s.api_key.clone(), s.secret.clone())
    }

    fn call(&self, method: &str, params: impl IntoIterator<Item = (String, String)>) -> Result<serde_json::Value, Problem> {
        let (key, secret) = self.keys();
        let mut all: BTreeMap<String, String> = params.into_iter().collect();
        all.insert("method".into(), method.into());
        all.insert("api_key".into(), key);
        let sig = signature(&all, &secret);
        all.insert("api_sig".into(), sig);
        all.insert("format".into(), "json".into());
        let unreachable = |e: reqwest::Error| Problem::Unreachable(e.without_url().to_string());
        let client = crate::userproxy::apply_blocking(reqwest::blocking::Client::builder()).timeout(Duration::from_secs(20)).build().map_err(unreachable)?;
        let body: serde_json::Value = client.post(&self.api).form(&all).send().map_err(unreachable)?.json().map_err(unreachable)?;
        match body.get("error").and_then(|e| e.as_i64()) {
            Some(n) => Err(Problem::Said(n, body.get("message").and_then(|m| m.as_str()).unwrap_or_default().to_string())),
            None => Ok(body),
        }
    }

    /// Opens Last.fm in the browser (`open`) and waits, on a thread of its own, until the
    /// person has allowed the program there.
    pub fn sign_in(self: &Arc<Self>, open: impl FnOnce(&str) + Send + 'static) {
        let me = self.clone();
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut l = self.live.lock().unwrap();
            l.signing_in = true;
            l.error = None;
        }
        std::thread::spawn(move || {
            let end = me.wait_for_the_browser(turn, open, ASK_EVERY);
            if me.turn.load(Ordering::SeqCst) != turn {
                return;
            }
            let mut l = me.live.lock().unwrap();
            l.signing_in = false;
            l.error = end.err();
            drop(l);
            me.send();
        });
    }

    fn wait_for_the_browser(&self, turn: u64, open: impl FnOnce(&str), every: Duration) -> Result<(), String> {
        let token = self.call("auth.getToken", []).map_err(|p| p.text())?;
        let token = token["token"].as_str().ok_or("Last.fm ответил не так, как обычно")?.to_string();
        open(&format!("{SIGN_IN}?api_key={}&token={token}", self.keys().0));
        let since = Instant::now();
        while since.elapsed() < SIGN_IN_WAIT {
            std::thread::sleep(every);
            if self.turn.load(Ordering::SeqCst) != turn {
                return Ok(());
            }
            match self.call("auth.getSession", [("token".to_string(), token.clone())]) {
                Ok(v) => {
                    let of = |k: &str| v["session"][k].as_str().map(str::to_string);
                    let session = of("key").ok_or("Last.fm ответил не так, как обычно")?;
                    self.change(|s| (s.name, s.session) = (of("name"), Some(session)));
                    return Ok(());
                }
                // not allowed yet, or the connection blinked
                Err(Problem::Said(14, _) | Problem::Unreachable(_)) => {}
                Err(p) => return Err(p.text()),
            }
        }
        Err("Вход в Last.fm не подтверждён в браузере".into())
    }

    /// also ends a sign-in that waits
    pub fn sign_out(&self) {
        self.turn.fetch_add(1, Ordering::SeqCst);
        {
            let mut l = self.live.lock().unwrap();
            *l = Live { sending: l.sending, ..Default::default() };
        }
        self.change(|s| (s.name, s.session, s.queue) = (None, None, Vec::new()));
    }

    pub fn signed_in(&self) -> bool {
        self.saved.lock().unwrap().session.is_some()
    }

    /// this song plays now
    pub fn playing(self: &Arc<Self>, song: Song) {
        if self.signed_in() && !song.artist.is_empty() && !song.title.is_empty() {
            self.live.lock().unwrap().now = Some(song);
            self.send();
        }
    }

    /// this song, begun `ago` before now, was listened to
    pub fn heard(self: &Arc<Self>, song: Song, ago: Duration) {
        if !self.signed_in() || song.artist.is_empty() || song.title.is_empty() {
            return;
        }
        let at = unix_now().saturating_sub(ago.as_secs());
        self.change(|s| {
            s.queue.push(Heard { song, at });
            let extra = s.queue.len().saturating_sub(KEPT_MOST);
            s.queue.drain(..extra);
        });
        self.send();
    }

    /// what waits goes out, on a thread that ends with it (nothing runs while nothing plays);
    /// what does not go waits for the next song
    fn send(self: &Arc<Self>) {
        if !self.signed_in() || std::mem::replace(&mut self.live.lock().unwrap().sending, true) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || loop {
            let result = me.send_once();
            let mut l = me.live.lock().unwrap();
            match result {
                Ok(true) => l.error = None,
                Ok(false) => {
                    // checked under the lock: a song that came meanwhile starts a new round
                    if l.now.is_none() || !me.signed_in() {
                        l.sending = false;
                        return;
                    }
                }
                Err(p) => {
                    l.error = Some(p.text());
                    l.now = None;
                    l.sending = false;
                    drop(l);
                    if matches!(p, Problem::Said(9, _)) {
                        // taken back on the site: signed out here too, the songs wait
                        me.change(|s| (s.name, s.session) = (None, None));
                    }
                    return;
                }
            }
        });
    }

    /// one request, if there is something to send
    fn send_once(&self) -> Result<bool, Problem> {
        let Some(session) = self.saved.lock().unwrap().session.clone() else { return Ok(false) };
        let field = |k: &str, v: String| (k.to_string(), v);
        let now = self.live.lock().unwrap().now.take();
        if let Some(song) = now {
            let r = self.call("track.updateNowPlaying", [field("artist", song.artist), field("track", song.title), field("duration", format!("{}", (song.duration_ms / 1000.0) as u64)), field("sk", session)]);
            // a name Last.fm does not like is not worth stopping for
            return match r {
                Err(Problem::Said(6, _)) | Ok(_) => Ok(true),
                Err(p) => Err(p),
            };
        }
        let oldest = unix_now().saturating_sub(KEPT_FOR_S);
        let batch: Vec<Heard> = {
            let s = self.saved.lock().unwrap();
            s.queue.iter().take(BATCH).cloned().collect()
        };
        if batch.is_empty() {
            return Ok(false);
        }
        let fresh: Vec<&Heard> = batch.iter().filter(|h| h.at > oldest).collect();
        if !fresh.is_empty() {
            let mut params = vec![field("sk", session)];
            for (i, h) in fresh.iter().enumerate() {
                params.push((format!("artist[{i}]"), h.song.artist.clone()));
                params.push((format!("track[{i}]"), h.song.title.clone()));
                params.push((format!("timestamp[{i}]"), h.at.to_string()));
                params.push((format!("duration[{i}]"), format!("{}", (h.song.duration_ms / 1000.0) as u64)));
            }
            match self.call("track.scrobble", params) {
                // refused for good (a wrong parameter): the same again would be refused again
                Ok(_) | Err(Problem::Said(6 | 7, _)) => {}
                Err(p) => return Err(p),
            }
        }
        self.change(|s| s.queue.retain(|h| !batch.contains(h)));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: (&str, &str) = ("0123456789abcdef0123456789abcdef", "fedcba9876543210fedcba9876543210");

    fn song(title: &str) -> Song {
        Song { artist: "Кино".into(), title: title.into(), duration_ms: 200_000.0 }
    }

    /// Last.fm for the tests: answers by the method asked for, and says what it was asked
    fn server(answer: impl Fn(&str, usize) -> String + Send + 'static) -> (String, Arc<Mutex<Vec<BTreeMap<String, String>>>>) {
        let http = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", http.server_addr());
        let asked: Arc<Mutex<Vec<BTreeMap<String, String>>>> = Default::default();
        let log = asked.clone();
        std::thread::spawn(move || {
            for mut r in http.incoming_requests() {
                let mut body = String::new();
                r.as_reader().read_to_string(&mut body).unwrap();
                let p: BTreeMap<String, String> = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
                let method = p["method"].clone();
                let nth = log.lock().unwrap().iter().filter(|q| q["method"] == method).count();
                log.lock().unwrap().push(p);
                let _ = r.respond(tiny_http::Response::from_string(answer(&method, nth)));
            }
        });
        (url, asked)
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("evplayer-lastfm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn until(what: impl Fn() -> bool) {
        let since = Instant::now();
        while !what() {
            assert!(since.elapsed() < Duration::from_secs(10), "did not happen");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_song_counts_after_half_of_it_or_four_minutes() {
        // the page runs the same cases (src/services/lastfm.test.ts)
        let checks: serde_json::Value = serde_json::from_str(include_str!("../checks/scrobble.json")).unwrap();
        for r in checks["after"].as_array().unwrap() {
            assert_eq!(scrobble_after_ms(r[0].as_f64().unwrap()), r[1].as_f64(), "{r}");
        }
    }

    #[test]
    fn signs_the_way_last_fm_describes() {
        // md5 of "api_keyxxxxxxxxmethodauth.getSessiontokenyyyyyymysecret"
        let p: BTreeMap<String, String> = [("token", "yyyyyy"), ("method", "auth.getSession"), ("api_key", "xxxxxxxx")].map(|(k, v)| (k.into(), v.into())).into();
        use md5::{Digest, Md5};
        let whole: String = Md5::digest("api_keyxxxxxxxxmethodauth.getSessiontokenyyyyyymysecret").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(signature(&p, "mysecret"), whole);
    }

    #[test]
    fn signs_in_through_the_browser_and_sends_what_was_heard() {
        let (url, asked) = server(|method, nth| match (method, nth) {
            ("auth.getToken", _) => r#"{"token":"tok"}"#.into(),
            ("auth.getSession", 0) => r#"{"error":14,"message":"not yet"}"#.into(),
            ("auth.getSession", _) => r#"{"session":{"name":"listener","key":"sk1"}}"#.into(),
            _ => "{}".into(),
        });
        let l = LastFm::at(dir("signin"), url, Some(KEYS));
        let opened = Mutex::new(String::new());
        l.wait_for_the_browser(0, |u| *opened.lock().unwrap() = u.into(), Duration::from_millis(5)).unwrap();
        assert_eq!(*opened.lock().unwrap(), format!("{SIGN_IN}?api_key={}&token=tok", KEYS.0));
        assert_eq!(l.status().name.as_deref(), Some("listener"));

        l.playing(song("Группа крови"));
        l.heard(song("Звезда по имени Солнце"), Duration::from_secs(100));
        until(|| asked.lock().unwrap().iter().any(|p| p["method"] == "track.scrobble") && l.status().waiting == 0);
        let asked = asked.lock().unwrap();
        let sent = asked.iter().find(|p| p["method"] == "track.scrobble").unwrap();
        assert_eq!((sent["artist[0]"].as_str(), sent["track[0]"].as_str(), sent["sk"].as_str()), ("Кино", "Звезда по имени Солнце", "sk1"));
        assert!((unix_now() - 100).abs_diff(sent["timestamp[0]"].parse().unwrap()) <= 2);
        // every request is signed without the "format" it also carries
        let mut signed = sent.clone();
        let (sig, _) = (signed.remove("api_sig").unwrap(), signed.remove("format"));
        assert_eq!(sig, signature(&signed, KEYS.1));
        assert!(asked.iter().any(|p| p["method"] == "track.updateNowPlaying" && p["duration"] == "200"));
    }

    #[test]
    fn songs_wait_for_a_connection_over_a_restart() {
        let d = dir("offline");
        std::fs::write(d.join("lastfm.json"), r#"{"name":"listener","session":"sk1"}"#).unwrap();
        // a busy service (11): the songs stay
        let (busy, _) = server(|_, _| r#"{"error":11,"message":"offline"}"#.into());
        let l = LastFm::at(d.clone(), busy, Some(KEYS));
        l.heard(song("a"), Duration::ZERO);
        until(|| l.status().error.is_some());
        l.heard(song("b"), Duration::ZERO);
        until(|| !l.live.lock().unwrap().sending);
        assert_eq!(l.status().waiting, 2);
        drop(l);

        let (url, asked) = server(|_, _| "{}".into());
        let l = LastFm::at(d, url, Some(KEYS));
        assert_eq!(l.status().waiting, 2);
        l.heard(song("c"), Duration::ZERO);
        until(|| l.status().waiting == 0);
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 1, "all at once");
        assert_eq!((asked[0]["track[0]"].as_str(), asked[0]["track[2]"].as_str()), ("a", "c"));
    }

    #[test]
    fn a_session_taken_back_on_the_site_signs_out_here() {
        let d = dir("revoked");
        std::fs::write(d.join("lastfm.json"), r#"{"name":"listener","session":"sk1"}"#).unwrap();
        let (url, _) = server(|_, _| r#"{"error":9,"message":"Invalid session key"}"#.into());
        let l = LastFm::at(d, url, Some(KEYS));
        l.heard(song("a"), Duration::ZERO);
        until(|| !l.signed_in());
        assert_eq!((l.status().name, l.status().waiting), (None, 1));
        assert_eq!(l.status().error.as_deref(), Some("Last.fm просит войти заново"));
        // signed out: nothing is collected
        l.heard(song("b"), Duration::ZERO);
        assert_eq!(l.status().waiting, 1);
    }

    #[test]
    fn signing_out_forgets_the_person_and_their_songs() {
        let d = dir("signout");
        std::fs::write(d.join("lastfm.json"), r#"{"name":"listener","session":"sk1","queue":[{"artist":"a","title":"b","at":1}]}"#).unwrap();
        let l = LastFm::at(d.clone(), String::new(), Some(KEYS));
        assert_eq!((l.signed_in(), l.status().waiting), (true, 1));
        l.sign_out();
        assert_eq!((l.signed_in(), l.status().waiting), (false, 0));
        assert!(!std::fs::read_to_string(d.join("lastfm.json")).unwrap().contains("sk1"));
    }

    #[test]
    fn takes_only_keys_that_look_like_last_fm_s() {
        let l = LastFm::at(dir("keys"), String::new(), None);
        assert!(!l.status().ready);
        assert!(l.set_keys("nonsense", KEYS.1).is_err());
        l.set_keys(&format!(" {} ", KEYS.0.to_uppercase()), KEYS.1).unwrap();
        assert_eq!((l.status().ready, l.status().api_key.as_str()), (true, KEYS.0));
    }
}
