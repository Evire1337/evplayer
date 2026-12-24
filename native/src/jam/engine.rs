//! A listening session (src/jam/engine.ts, the same rules and the same messages, so native
//! and Tauri copies share sessions). The host's player is the one that counts: it plays as
//! usual and tells everyone what it does a few times a second at most (and every few seconds
//! anyway). Guests follow it, and what a guest presses goes to the host as a request, so there
//! is one queue and one clock. Guests say they are still there every few seconds; whoever goes
//! quiet drops out of the list.
//!
//! Who gets in is the host's call: anyone with the code, only whoever the host lets in, or
//! nobody new. A session can also be put in the public list (a room everyone knows the key
//! of), where others see it with the number of people in it.
//!
//! The network and its threads exist only while a session (or the public list) is open; one
//! small thread keeps the session's clock (beats, hellos, timeouts) and sleeps between them.

mod guest;
mod host;
mod lobby;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::link::Link;
use super::protocol::{self, DRIFT_MS, LOBBY, MAX_PEOPLE};
use crate::model::{Source, Track};
use crate::player::{unsteered, Player, PlayerAction, Status};

/// the host repeats where it is this often, even when nothing changes
const BEAT: Duration = Duration::from_millis(4000);
/// and the whole visible queue every this many beats (a guest may have missed a change)
const FULL_EVERY: u64 = 6;
/// a listed session says it is there every this many beats
const ANNOUNCE_EVERY: u64 = 3;
const HERE: Duration = Duration::from_secs(10);
/// a guest not heard from for this long is gone
const GUEST_GONE: Duration = Duration::from_secs(40);
/// the host not heard from for this long: the session is over for this guest
const HOST_GONE: Duration = Duration::from_secs(30);
const JOIN_TIMEOUT: Duration = Duration::from_secs(12);
/// how long someone waits to be let in (and the host has to answer)
const KNOCK: Duration = Duration::from_secs(180);
/// a listed session not heard from for this long is taken off the list
const LISTED_FOR: Duration = Duration::from_secs(30);
/// a guest asks for the queue again at most this often
const RESYNC: Duration = Duration::from_secs(3);
/// about how long a message takes from the host to a guest through the relays (ms)
const LATENCY_MS: f64 = 150.0;
/// after a guest's own seek, the host's reports are not followed for this long
const SEEK_HOLD: Duration = Duration::from_millis(2500);
/// when a guest's song starts, it catches up with the host past this much (ms)
const START_DRIFT_MS: f64 = 250.0;
/// a few changes in a row go out as one message
const SEND_SOON: Duration = Duration::from_millis(120);
/// the session's clock looks at things this often
const TICK: Duration = Duration::from_millis(200);
const CHAT_KEPT: usize = 50;
const REACTIONS_KEPT: usize = 20;
const KEY: &str = "evplayer.jam.v1";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Control {
    #[default]
    Anyone,
    Host,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    #[default]
    Open,
    Ask,
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum JamStatus {
    #[default]
    Idle,
    Starting,
    Joining,
    Live,
}

/// how a session started here is set up (and stays set up for the next one)
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Setup {
    pub control: Control,
    pub access: Access,
    pub listed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub color: String,
    pub host: bool,
}

#[derive(Clone, Debug)]
pub struct Knock {
    pub id: String,
    pub name: String,
    pub color: String,
    pub at: Instant,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub from: String,
    pub text: String,
    pub at: Instant,
}

#[derive(Clone, Debug)]
pub struct Listed {
    pub code: String,
    pub host: String,
    pub people: usize,
    pub access: Access,
    pub song: Option<String>,
    pub seen: Instant,
}

/// what the window shows of a session (src/jam/store.ts)
#[derive(Clone, Debug, Default)]
pub struct View {
    pub open: bool,
    pub status: JamStatus,
    /// joining: asked the host, waiting to be let in
    pub waiting: bool,
    pub host: bool,
    pub code: String,
    pub control: Control,
    pub access: Access,
    pub listed: bool,
    pub people: Vec<Person>,
    pub knocks: Vec<Knock>,
    pub chat: Vec<Line>,
    pub reactions: Vec<Line>,
    /// who put a song in the queue, by track id
    pub added_by: HashMap<String, String>,
    pub lobby: Vec<Listed>,
    pub setup: Setup,
    pub browse: bool,
    pub name: String,
    pub color: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    name: String,
    color: String,
    setup: Setup,
    browse: bool,
}

#[derive(Default)]
struct Engine {
    link: Option<Arc<Link>>,
    lobby_link: Option<Arc<Link>>,
    browsing: bool,
    // host
    heard: HashMap<String, Instant>,
    banned: HashSet<String>,
    pass: String,
    rev: u64,
    sent_rev: Option<u64>,
    beats: u64,
    next_beat: Option<Instant>,
    send_at: Option<Instant>,
    watched: Option<(u64, usize, Status, f64, Instant)>,
    // guest
    host_id: String,
    last_from_host: Option<Instant>,
    offset: usize,
    queue_rev: Option<u64>,
    last_resync: Option<Instant>,
    before: Option<(Vec<Track>, usize, f64)>,
    join_deadline: Option<(Instant, String)>,
    warned_local: String,
    playing_id: String,
    seek_held_until: Option<Instant>,
    next_here: Option<Instant>,
}

pub struct Jam {
    view: Mutex<View>,
    engine: Mutex<Engine>,
    player: Arc<Player>,
    clock_running: std::sync::atomic::AtomicBool,
}

static JAM: OnceLock<Arc<Jam>> = OnceLock::new();

pub fn get() -> Option<&'static Arc<Jam>> {
    JAM.get()
}

fn toast(text: impl Into<String>) {
    crate::app::toast_later(text);
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

fn ticket() -> String {
    rand::random::<[u8; 12]>().iter().map(|b| format!("{b:02x}")).collect()
}

fn uid() -> String {
    format!("{:032x}", rand::random::<u128>())
}

pub fn init(player: Arc<Player>) -> &'static Arc<Jam> {
    JAM.get_or_init(|| Jam::new(player))
}

impl Jam {
    /// a session engine for this player (the program has one: `init`)
    pub fn new(player: Arc<Player>) -> Arc<Jam> {
        {
        let read: Option<Saved> = crate::store::kv::read_state(&crate::state::get().kv, KEY);
        // nothing saved yet: the public list is shown by default
        let browse = read.as_ref().map(|s| s.browse).unwrap_or(true);
        let saved = read.unwrap_or_default();
        let color = if saved.color.is_empty() { protocol::COLORS[rand::random::<usize>() % protocol::COLORS.len()].to_string() } else { saved.color };
        let view = View { name: saved.name, color, setup: saved.setup, browse, ..Default::default() };
        Arc::new(Jam { view: Mutex::new(view), engine: Mutex::new(Engine::default()), player, clock_running: false.into() })
        }
    }
}

impl Jam {
    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }

    fn set(&self, f: impl FnOnce(&mut View)) {
        f(&mut self.view.lock().unwrap());
        crate::events::repaint();
        // the Discord status shows the session's size and its "Слушать вместе" button
        crate::presence::changed();
    }

    fn save(&self) {
        let v = self.view.lock().unwrap();
        let s = Saved { name: v.name.clone(), color: v.color.clone(), setup: v.setup, browse: v.browse };
        drop(v);
        crate::store::kv::write_state(&crate::state::get().kv, KEY, &s, 0);
    }

    pub fn set_open(self: &Arc<Self>, open: bool) {
        self.set(|v| v.open = open);
        if !open {
            self.browse(false);
        }
    }

    pub fn set_profile(&self, name: Option<String>, color: Option<String>) {
        self.set(|v| {
            if let Some(n) = name {
                v.name = n.chars().take(24).collect();
            }
            if let Some(c) = color {
                v.color = c;
            }
        });
        self.save();
    }

    pub fn set_browse(self: &Arc<Self>, on: bool) {
        self.set(|v| v.browse = on);
        self.save();
        self.browse(on);
    }

    fn my_id(&self) -> String {
        self.engine.lock().unwrap().link.as_ref().map(|l| l.id()).unwrap_or_default()
    }

    /// the pass for Discord invites (the host's, while the session is on)
    pub fn discord_pass(&self) -> String {
        if self.view.lock().unwrap().host {
            self.engine.lock().unwrap().pass.clone()
        } else {
            String::new()
        }
    }

    fn send(&self, msg: Value) {
        let link = self.engine.lock().unwrap().link.clone();
        if let Some(l) = link {
            l.send(&msg);
        }
    }

    fn name_of(&self, id: &str) -> String {
        self.view.lock().unwrap().people.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| crate::i18n::t("Кто-то"))
    }

    fn note_added_by(&self, track_id: &str, name: &str) {
        self.set(|v| {
            v.added_by.insert(track_id.to_string(), name.to_string());
        });
    }

    fn open_link(self: &Arc<Self>, code: &str) -> Result<Arc<Link>, String> {
        let existing = self.engine.lock().unwrap().link.clone();
        let link = match existing {
            Some(l) => l,
            None => {
                let me = Arc::downgrade(self);
                let l = Arc::new(Link::open(Box::new(move |msg, from| {
                    if let Some(j) = me.upgrade() {
                        j.receive(msg, from);
                    }
                }))?);
                self.engine.lock().unwrap().link = Some(l.clone());
                l
            }
        };
        link.join(code);
        Ok(link)
    }

    fn name_is_set(&self) -> bool {
        if self.view.lock().unwrap().name.trim().is_empty() {
            toast(crate::i18n::t("Сначала напишите своё имя: так вас увидят в сессии"));
            return false;
        }
        true
    }

    // ---- starting and leaving ------------------------------------------------------------------

    pub fn start(self: &Arc<Self>) {
        let v = self.view();
        if v.status != JamStatus::Idle || !self.name_is_set() {
            return;
        }
        self.set(|v| v.status = JamStatus::Starting);
        let me = self.clone();
        std::thread::spawn(move || {
            let code = protocol::new_code();
            let link = match me.open_link(&code) {
                Ok(l) => l,
                Err(e) => {
                    me.reset();
                    toast(e);
                    return;
                }
            };
            let v = me.view();
            let person = Person { id: link.id(), name: v.name.trim().to_string(), color: v.color.clone(), host: true };
            {
                let mut e = me.engine.lock().unwrap();
                e.pass = ticket();
                e.rev += 1;
                e.next_beat = Some(Instant::now() + BEAT);
            }
            me.set(|v| {
                v.status = JamStatus::Live;
                v.host = true;
                v.code = code.clone();
                v.people = vec![person];
                v.control = v.setup.control;
                v.access = v.setup.access;
                v.listed = v.setup.listed;
            });
            let weak = Arc::downgrade(&me);
            me.player.steer_with(Some(Arc::new(move |a| weak.upgrade().is_some_and(|j| j.steer_host(a)))), false);
            me.run_clock();
            if v.setup.listed {
                me.announce();
            }
        });
    }

    pub fn join(self: &Arc<Self>, input: &str) {
        let v = self.view();
        if v.status != JamStatus::Idle || !self.name_is_set() {
            return;
        }
        let code = protocol::normalize_code(input);
        if code.is_empty() {
            toast(crate::i18n::t("Это не похоже на код сессии: он выглядит как JAM-7K9P-2QXZ"));
            return;
        }
        self.set(|v| {
            v.status = JamStatus::Joining;
            v.code = code.clone();
        });
        let me = self.clone();
        let ticket = protocol::ticket_of(input);
        std::thread::spawn(move || {
            if let Err(e) = me.open_link(&code) {
                me.finish(Some(e));
                return;
            }
            let v = me.view();
            let mut msg = json!({ "t": "join", "name": v.name.trim(), "color": v.color });
            if let Some(t) = ticket {
                msg["ticket"] = t.into();
            }
            me.send(msg);
            me.engine.lock().unwrap().join_deadline = Some((Instant::now() + JOIN_TIMEOUT, crate::i18n::t("Сессия не нашлась. Проверьте код: организатор должен быть в сети.")));
            me.run_clock();
        });
    }

    /// leave (a guest), stop waiting to be let in, or end the session for everyone (the host)
    pub fn leave(self: &Arc<Self>) {
        let v = self.view();
        if v.status == JamStatus::Idle {
            return;
        }
        if v.status == JamStatus::Live || v.waiting {
            self.send(if v.host { json!({ "t": "end" }) } else { json!({ "t": "leave" }) });
            // time to get "I'm leaving" out before the connection closes
            std::thread::sleep(Duration::from_millis(600));
        }
        let message = if v.status != JamStatus::Live { None } else if v.host { Some(crate::i18n::t("Сессия завершена")) } else { Some(crate::i18n::t("Вы вышли из сессии")) };
        self.finish(message);
    }

    /// the program closes: a goodbye, so the others do not wait for the timeout
    pub fn goodbye(&self) {
        let v = self.view();
        if v.status == JamStatus::Live || v.waiting {
            self.send(if v.host { json!({ "t": "end" }) } else { json!({ "t": "leave" }) });
        }
        if v.host && v.listed {
            if let Some(l) = self.engine.lock().unwrap().lobby_link.clone() {
                l.send(&json!({ "t": "gone", "code": v.code }));
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }

    fn reset(&self) {
        self.set(|v| {
            v.status = JamStatus::Idle;
            v.waiting = false;
            v.host = false;
            v.code.clear();
            v.control = Control::Anyone;
            v.access = Access::Open;
            v.listed = false;
            v.people.clear();
            v.knocks.clear();
            v.chat.clear();
            v.reactions.clear();
            v.added_by.clear();
        });
    }

    /// stop everything here; a guest gets their own music back, paused
    fn finish(&self, message: Option<String>) {
        let v = self.view();
        let was_guest = !v.host && v.status == JamStatus::Live;
        if v.host && v.listed {
            self.unlist(&v.code);
        }
        let before = {
            let mut e = self.engine.lock().unwrap();
            if let Some(l) = e.link.take() {
                l.close();
            }
            let before = e.before.take();
            let lobby = e.lobby_link.take();
            let browsing = e.browsing;
            *e = Engine { lobby_link: lobby, browsing, ..Default::default() };
            before
        };
        self.player.steer_with(None, false);
        if was_guest {
            // the session's music stops; what this guest listened to before comes back
            unsteered(|| {
                if self.player.status() == Status::Playing {
                    self.player.toggle();
                }
                if let Some((queue, index, pos)) = before.filter(|b| !b.0.is_empty()) {
                    self.player.restore(crate::store::state::Session { queue, index: index as i64, position_ms: pos });
                }
            });
        }
        self.reset();
        if let Some(m) = message {
            toast(m);
        }
    }

    // ---- the clock -------------------------------------------------------------------------------

    fn run_clock(self: &Arc<Self>) {
        if self.clock_running.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("jam".into()).spawn(move || {
            loop {
                std::thread::sleep(TICK);
                let v = me.view();
                let busy = v.status != JamStatus::Idle || me.engine.lock().unwrap().lobby_link.is_some();
                if !busy {
                    break;
                }
                me.tick(&v);
            }
            me.clock_running.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }

    fn tick(self: &Arc<Self>, v: &View) {
        let now = Instant::now();
        // the public list forgets sessions not heard from
        if v.lobby.iter().any(|l| now.duration_since(l.seen) > LISTED_FOR) {
            self.set(|v| v.lobby.retain(|l| now.duration_since(l.seen) <= LISTED_FOR));
        }
        if v.status == JamStatus::Joining {
            let deadline = self.engine.lock().unwrap().join_deadline.clone();
            if let Some((t, msg)) = deadline {
                if now >= t {
                    self.finish(Some(msg));
                }
            }
            return;
        }
        if v.status != JamStatus::Live {
            return;
        }
        if v.host {
            self.watch_player();
            let (send, beat) = {
                let e = self.engine.lock().unwrap();
                (e.send_at.is_some_and(|t| now >= t), e.next_beat.is_some_and(|t| now >= t))
            };
            if send {
                self.send_state();
            }
            if beat {
                self.beat(v);
            }
        } else {
            let (here, gone) = {
                let mut e = self.engine.lock().unwrap();
                let here = e.next_here.is_some_and(|t| now >= t);
                if here {
                    e.next_here = Some(now + HERE);
                }
                (here, e.last_from_host.is_some_and(|t| now.duration_since(t) > HOST_GONE))
            };
            if here {
                self.send(json!({ "t": "here" }));
            }
            if gone {
                self.finish(Some(crate::i18n::t("Связь с организатором пропала, сессия закрыта")));
            }
        }
    }

    // ---- both ------------------------------------------------------------------------------------

    fn receive(self: &Arc<Self>, msg: Value, from: String) {
        let v = self.view();
        if matches!(v.status, JamStatus::Idle | JamStatus::Starting) {
            return;
        }
        if v.host {
            self.host_receive(&msg, &from);
        } else {
            self.guest_receive(&msg, &from);
        }
    }

    fn show(&self, msg: &Value, from: &str) {
        let name = self.name_of(from);
        if msg["t"].as_str() == Some("chat") {
            let text: String = msg["text"].as_str().unwrap_or("").chars().take(200).collect();
            self.set(|v| {
                v.chat.push(Line { from: name, text, at: Instant::now() });
                if v.chat.len() > CHAT_KEPT {
                    v.chat.remove(0);
                }
            });
        } else {
            let emoji: String = msg["emoji"].as_str().unwrap_or("").chars().take(8).collect();
            self.set(|v| {
                v.reactions.push(Line { from: name, text: emoji, at: Instant::now() });
                if v.reactions.len() > REACTIONS_KEPT {
                    v.reactions.remove(0);
                }
            });
        }
    }

    pub fn send_chat(&self, text: &str) {
        let clean: String = text.trim().chars().take(200).collect();
        let v = self.view();
        if clean.is_empty() || v.status != JamStatus::Live {
            return;
        }
        let c = clean.clone();
        self.set(|x| {
            x.chat.push(Line { from: v.name.clone(), text: c, at: Instant::now() });
            if x.chat.len() > CHAT_KEPT {
                x.chat.remove(0);
            }
        });
        self.send(json!({ "t": "chat", "id": uid(), "text": clean }));
    }

    pub fn react(&self, emoji: &str) {
        let v = self.view();
        if v.status != JamStatus::Live {
            return;
        }
        let e = emoji.to_string();
        self.set(|x| {
            x.reactions.push(Line { from: v.name.clone(), text: e, at: Instant::now() });
            if x.reactions.len() > REACTIONS_KEPT {
                x.reactions.remove(0);
            }
        });
        self.send(json!({ "t": "react", "id": uid(), "emoji": emoji }));
    }
}
