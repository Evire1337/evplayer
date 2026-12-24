//! The host's side of a session: tells everyone what plays, lets people in, does what guests
//! ask for, and the host's controls (who may choose songs, who gets in, a new code).

use super::*;

impl Jam {
    /// the host's own actions go through as usual; who added a song is noted and told
    pub(super) fn steer_host(&self, a: &PlayerAction) -> bool {
        let me = self.view.lock().unwrap().name.clone();
        let id = self.my_id();
        match a {
            PlayerAction::Add { track, .. } => {
                self.note_added_by(&track.id, &me);
                self.send(json!({ "t": "note", "text": format!("{me} добавляет «{}»", track.title), "by": id }));
            }
            PlayerAction::PlayQueue { tracks, start } => {
                if let Some(t) = tracks.get(*start) {
                    self.note_added_by(&t.id, &me);
                    self.send(json!({ "t": "note", "text": format!("{me} включает «{}»", t.title), "by": id }));
                }
            }
            _ => {}
        }
        false
    }

    /// anything the others need to know about is sent soon after it happens
    pub(super) fn watch_player(&self) {
        let (hash, index, status, pos) = self.player.fingerprint();
        let now = Instant::now();
        let mut e = self.engine.lock().unwrap();
        let soon = match e.watched {
            None => true,
            Some((h, i, s, p, at)) => {
                if h != hash || i != index {
                    // the visible part of the queue follows the current song
                    e.rev += 1;
                }
                let expected = if s == Status::Playing { p + now.duration_since(at).as_millis() as f64 } else { p };
                let seeked = (pos - expected).abs() > 2500.0;
                h != hash || i != index || s != status || seeked
            }
        };
        e.watched = Some((hash, index, status, pos, now));
        if soon && e.send_at.is_none() {
            e.send_at = Some(now + SEND_SOON);
        }
    }

    pub(super) fn send_soon(&self) {
        let mut e = self.engine.lock().unwrap();
        if e.send_at.is_none() {
            e.send_at = Some(Instant::now() + SEND_SOON);
        }
    }

    pub(super) fn beat(self: &Arc<Self>, v: &View) {
        let beats = {
            let mut e = self.engine.lock().unwrap();
            e.beats += 1;
            e.next_beat = Some(Instant::now() + BEAT);
            if e.beats % FULL_EVERY == 0 {
                e.sent_rev = None;
            }
            e.beats
        };
        self.send_state();
        let now = Instant::now();
        // guests who went quiet, and people who waited too long to be let in
        let heard = self.engine.lock().unwrap().heard.clone();
        for p in v.people.iter().filter(|p| !p.host) {
            if heard.get(&p.id).is_none_or(|t| now.duration_since(*t) > GUEST_GONE) {
                self.drop_person(&p.id, Some(format!("{} {}", p.name, crate::i18n::t("отключился"))));
            }
        }
        if v.knocks.iter().any(|k| now.duration_since(k.at) > KNOCK) {
            self.set(|v| v.knocks.retain(|k| now.duration_since(k.at) <= KNOCK));
        }
        if v.listed && beats % ANNOUNCE_EVERY == 0 {
            self.announce();
        }
    }

    pub(super) fn now_playing(&self) -> Value {
        let (queue, index, status, pos) = self.player.queue_state();
        json!({
            "index": index,
            "trackId": queue.get(index).map(|t| t.id.clone()),
            // a song still loading is not playing yet: guests start it when the host's starts
            "playing": status == Status::Playing,
            "positionMs": pos.round(),
            "at": now_ms(),
        })
    }

    pub(super) fn send_state(&self) {
        let v = self.view();
        if !v.host || v.status != JamStatus::Live {
            return;
        }
        let (queue, index, _, _) = self.player.queue_state();
        let (rev, window) = {
            let mut e = self.engine.lock().unwrap();
            e.send_at = None;
            let w = if e.sent_rev != Some(e.rev) {
                let mut w = protocol::queue_window(&queue, index, e.rev, 60);
                let by: serde_json::Map<String, Value> = w["tracks"].as_array().map(|t| t.iter().filter_map(|t| t["id"].as_str()).filter_map(|id| v.added_by.get(id).map(|n| (id.to_string(), Value::String(n.clone())))).collect()).unwrap_or_default();
                w["by"] = Value::Object(by);
                e.sent_rev = Some(e.rev);
                Some(w)
            } else {
                None
            };
            (e.rev, w)
        };
        let mut msg = json!({ "t": "state", "code": v.code, "control": v.control, "access": v.access, "people": v.people, "now": self.now_playing(), "rev": rev });
        if let Some(w) = window {
            msg["queue"] = w;
        }
        self.send(msg);
    }

    pub(super) fn drop_person(&self, id: &str, message: Option<String>) {
        self.engine.lock().unwrap().heard.remove(id);
        self.set(|v| v.people.retain(|p| p.id != id));
        if let Some(m) = message {
            toast(m);
        }
        self.send_soon();
    }

    pub(super) fn refuse(&self, to: &str, reason: &str) {
        self.send(json!({ "t": "refuse", "to": to, "reason": reason }));
    }

    /// why this person cannot come in ("" when they can)
    pub(super) fn kept_out(&self, id: &str, name: &str) -> String {
        let v = self.view.lock().unwrap();
        if name.is_empty() {
            return crate::i18n::t("Напишите своё имя, чтобы войти");
        }
        if v.people.len() >= MAX_PEOPLE {
            return crate::i18n::t("В сессии уже нет мест");
        }
        if v.people.iter().any(|p| p.id != id && protocol::same_name(&p.name, name)) {
            return format!("Имя «{name}» в этой сессии уже занято. Выберите другое.");
        }
        String::new()
    }

    pub(super) fn host_receive(self: &Arc<Self>, msg: &Value, from: &str) {
        let v = self.view();
        let member = v.people.iter().any(|p| p.id == from);
        if member {
            self.engine.lock().unwrap().heard.insert(from.to_string(), Instant::now());
        }
        match msg["t"].as_str().unwrap_or("") {
            "join" => {
                let name: String = msg["name"].as_str().unwrap_or("").trim().chars().take(24).collect();
                let color = msg["color"].as_str().unwrap_or("#6ff0c4").to_string();
                let pass = self.engine.lock().unwrap().pass.clone();
                let invited = !pass.is_empty() && msg["ticket"].as_str() == Some(pass.as_str());
                if member {
                    return self.let_in(from, &name, &color);
                }
                if self.engine.lock().unwrap().banned.contains(from) && !invited {
                    return self.refuse(from, &crate::i18n::t("Организатор исключил вас из этой сессии"));
                }
                let reason = self.kept_out(from, &name);
                if !reason.is_empty() {
                    return self.refuse(from, &reason);
                }
                if !invited && v.access == Access::Closed {
                    return self.refuse(from, &crate::i18n::t("Организатор закрыл вход в эту сессию"));
                }
                if !invited && v.access == Access::Ask {
                    let known = v.knocks.iter().any(|k| k.id == from);
                    let (f, n, c) = (from.to_string(), name.clone(), color.clone());
                    self.set(|v| {
                        v.knocks.retain(|k| k.id != f);
                        v.knocks.push(Knock { id: f, name: n, color: c, at: Instant::now() });
                    });
                    self.send(json!({ "t": "wait", "to": from }));
                    if !known {
                        toast(format!("{name} {}", crate::i18n::t("просится в сессию")));
                    }
                    return;
                }
                self.let_in(from, &name, &color);
            }
            "leave" => {
                if member {
                    self.drop_person(from, Some(format!("{} {}", self.name_of(from), crate::i18n::t("вышел из сессии"))));
                } else {
                    let f = from.to_string();
                    self.set(|v| v.knocks.retain(|k| k.id != f));
                }
            }
            "resync" if member => {
                self.engine.lock().unwrap().sent_rev = None;
                self.send_soon();
            }
            "ask" if member => self.apply(&msg["req"], from),
            "chat" | "react" if member => self.show(msg, from),
            _ => {}
        }
    }

    pub(super) fn let_in(&self, id: &str, name: &str, color: &str) {
        let already = self.view.lock().unwrap().people.iter().any(|p| p.id == id);
        let person = Person { id: id.to_string(), name: name.to_string(), color: color.to_string(), host: false };
        self.set(|v| {
            v.people.retain(|p| p.id != person.id);
            v.knocks.retain(|k| k.id != person.id);
            v.people.push(person);
        });
        {
            let mut e = self.engine.lock().unwrap();
            e.heard.insert(id.to_string(), Instant::now());
            // the newcomer needs the whole visible queue
            e.sent_rev = None;
        }
        if !already {
            toast(format!("{name} {}", crate::i18n::t("слушает вместе с вами")));
        }
        self.send_state();
    }

    /// the host lets in someone who asked
    pub fn admit(&self, id: &str) {
        let Some(k) = self.view.lock().unwrap().knocks.iter().find(|k| k.id == id).cloned() else { return };
        let reason = self.kept_out(id, &k.name);
        if !reason.is_empty() {
            let i = id.to_string();
            self.set(|v| v.knocks.retain(|x| x.id != i));
            self.refuse(id, &reason);
            toast(reason);
            return;
        }
        self.let_in(id, &k.name, &k.color);
    }

    /// the host does not let someone in
    pub fn turn_away(&self, id: &str) {
        let i = id.to_string();
        self.set(|v| v.knocks.retain(|k| k.id != i));
        self.refuse(id, &crate::i18n::t("Организатор не пустил вас в сессию"));
    }

    /// a guest's request, done on the host's player (which then tells everyone)
    pub(super) fn apply(&self, req: &Value, from: &str) {
        let who = self.name_of(from);
        let what = req["do"].as_str().unwrap_or("");
        // the host decides, but a song may always be added
        if self.view.lock().unwrap().control == Control::Host && what != "add" {
            return;
        }
        let (queue, _, status, _) = self.player.queue_state();
        let at = |index: Option<u64>, id: &str| -> Option<usize> {
            let i = index.unwrap_or(u64::MAX) as usize;
            if queue.get(i).is_some_and(|t| t.id == id) {
                Some(i)
            } else {
                queue.iter().position(|t| t.id == id)
            }
        };
        let track_of = |v: &Value| serde_json::from_value::<Track>(v.clone()).ok();
        let p = self.player.clone();
        unsteered(|| match what {
            "toggle" => {
                if req["playing"].as_bool() != Some(status == Status::Playing) {
                    p.toggle();
                }
            }
            "next" => p.next(),
            "prev" => p.prev(),
            "seek" => p.seek(req["ms"].as_f64().unwrap_or(0.0)),
            "jump" => {
                if let Some(i) = at(req["index"].as_u64(), req["trackId"].as_str().unwrap_or("")) {
                    p.play_index(i);
                }
            }
            "play" => {
                let tracks: Vec<Track> = req["tracks"].as_array().map(|l| l.iter().filter_map(track_of).collect()).unwrap_or_default();
                let start = req["startIndex"].as_u64().unwrap_or(0) as usize;
                if let Some(t) = tracks.get(start) {
                    self.note_added_by(&t.id, &who);
                    let line = format!("{who} включает «{}»", t.title);
                    toast(line.clone());
                    self.send(json!({ "t": "note", "text": line, "by": from }));
                    p.play_queue(tracks.clone(), start, None);
                }
            }
            "add" => {
                if let Some(t) = track_of(&req["track"]) {
                    self.note_added_by(&t.id, &who);
                    let line = format!("{who} добавляет «{}»", t.title);
                    toast(line.clone());
                    self.send(json!({ "t": "note", "text": line, "by": from }));
                    p.add(t, req["next"].as_bool().unwrap_or(false));
                }
            }
            "remove" => {
                if let Some(i) = at(req["index"].as_u64(), req["trackId"].as_str().unwrap_or("")) {
                    p.remove(i);
                }
            }
            "move" => p.move_song(req["from"].as_u64().unwrap_or(0) as usize, req["to"].as_u64().unwrap_or(0) as usize),
            "clear" => p.clear_upcoming(),
            _ => {}
        });
    }

    // ---- the host's controls ---------------------------------------------------------------------

    pub fn set_control(&self, control: Control) {
        self.set(|v| v.setup.control = control);
        self.save();
        let v = self.view();
        if v.host && v.status == JamStatus::Live {
            self.set(|v| v.control = control);
            self.send_soon();
        }
    }

    /// who gets in from now on; closing turns away everyone still waiting
    pub fn set_access(self: &Arc<Self>, access: Access) {
        self.set(|v| v.setup.access = access);
        self.save();
        let v = self.view();
        if !v.host || v.status != JamStatus::Live {
            return;
        }
        self.set(|v| v.access = access);
        for k in &v.knocks {
            match access {
                Access::Closed => self.turn_away(&k.id),
                Access::Open => self.admit(&k.id),
                Access::Ask => {}
            }
        }
        if v.listed {
            if access == Access::Closed {
                self.unlist(&v.code);
            } else {
                self.announce();
            }
        }
        self.send_soon();
    }

    /// put the session in the public list, or take it off
    pub fn set_listed(self: &Arc<Self>, listed: bool) {
        self.set(|v| v.setup.listed = listed);
        self.save();
        let v = self.view();
        if !v.host || v.status != JamStatus::Live {
            return;
        }
        self.set(|v| v.listed = listed);
        if listed {
            self.announce();
        } else {
            self.unlist(&v.code);
        }
    }

    pub fn kick(&self, id: &str) {
        let v = self.view();
        let Some(p) = v.people.iter().find(|p| p.id == id).cloned() else { return };
        if !v.host || p.host {
            return;
        }
        self.engine.lock().unwrap().banned.insert(id.to_string());
        self.send(json!({ "t": "kick", "id": id }));
        self.drop_person(id, Some(format!("{} {}", p.name, crate::i18n::t("исключён из сессии"))));
    }

    /// A new code (and so a new link and Discord pass). The people in the session move along on
    /// their own; the old code leads nowhere any more.
    pub fn change_code(self: &Arc<Self>) {
        let v = self.view();
        if !v.host || v.status != JamStatus::Live {
            return;
        }
        let code = protocol::new_code();
        let Some(link) = self.engine.lock().unwrap().link.clone() else { return };
        for p in v.people.iter().filter(|p| !p.host) {
            if let Some(sealed) = link.seal(&code, &p.id) {
                link.send(&json!({ "t": "moved", "to": p.id, "sealed": sealed }));
            }
        }
        for k in &v.knocks {
            self.refuse(&k.id, &crate::i18n::t("Организатор сменил код сессии"));
        }
        link.join(&code);
        if v.listed {
            self.unlist(&v.code);
        }
        {
            let mut e = self.engine.lock().unwrap();
            e.banned.clear();
            e.pass = ticket();
            e.sent_rev = None;
        }
        let c = code.clone();
        self.set(|v| {
            v.code = c;
            v.knocks.clear();
        });
        self.send_state();
        if v.listed {
            self.announce();
        }
        toast(format!("{} {code}", crate::i18n::t("Новый код сессии:")));
    }
}
