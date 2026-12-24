//! A guest's side of a session: what they press goes to the host, what the host plays is followed.

use super::*;

impl Jam {
    /// what a guest presses becomes a request to the host
    pub(super) fn steer_guest(&self, a: &PlayerAction) -> bool {
        let v = self.view();
        let ask = |req: Value| self.send(json!({ "t": "ask", "req": req }));
        let offset = self.engine.lock().unwrap().offset;
        let (queue, _, status, _) = self.player.queue_state();
        match a {
            PlayerAction::Shuffle | PlayerAction::Repeat => {
                toast(crate::i18n::t("Перемешивание и повтор в сессии — у организатора"));
                return true;
            }
            PlayerAction::Add { track, next } => {
                self.note_added_by(&track.id, &v.name);
                ask(json!({ "do": "add", "track": track, "next": next }));
                toast(if *next { format!("«{}» сыграет следующим", track.title) } else { format!("«{}» добавлен в общую очередь", track.title) });
                return true;
            }
            _ => {}
        }
        if v.control == Control::Host {
            // a list pressed: its song goes into the queue instead
            if let PlayerAction::PlayQueue { tracks, start } = a {
                if let Some(t) = tracks.get(*start) {
                    self.note_added_by(&t.id, &v.name);
                    ask(json!({ "do": "add", "track": t, "next": false }));
                    toast(format!("Музыкой управляет организатор: «{}» добавлен в очередь", t.title));
                    return true;
                }
            }
            toast(crate::i18n::t("Музыкой в этой сессии управляет организатор"));
            return true;
        }
        match a {
            PlayerAction::Toggle => ask(json!({ "do": "toggle", "playing": status != Status::Playing })),
            PlayerAction::Next => ask(json!({ "do": "next" })),
            PlayerAction::Prev => ask(json!({ "do": "prev" })),
            PlayerAction::Seek(ms) => {
                ask(json!({ "do": "seek", "ms": ms }));
                // heard here at once; the host's next report then agrees
                self.engine.lock().unwrap().seek_held_until = Some(Instant::now() + SEEK_HOLD);
                let p = self.player.clone();
                let ms = *ms;
                unsteered(|| p.seek(ms));
            }
            PlayerAction::PlayIndex(i) => {
                if let Some(t) = queue.get(*i) {
                    ask(json!({ "do": "jump", "index": i + offset, "trackId": t.id }));
                }
            }
            PlayerAction::PlayQueue { tracks, start } => {
                let (list, s) = protocol::fit_tracks(tracks, *start);
                if let Some(t) = list.get(s) {
                    self.note_added_by(&t.id, &v.name);
                    ask(json!({ "do": "play", "tracks": list, "startIndex": s }));
                }
            }
            PlayerAction::Remove(i) => {
                if let Some(t) = queue.get(*i) {
                    ask(json!({ "do": "remove", "index": i + offset, "trackId": t.id }));
                }
            }
            PlayerAction::Move(from, to) => ask(json!({ "do": "move", "from": from + offset, "to": to + offset })),
            PlayerAction::ClearUpcoming => ask(json!({ "do": "clear" })),
            _ => {}
        }
        true
    }

    pub(super) fn guest_receive(self: &Arc<Self>, msg: &Value, from: &str) {
        let v = self.view();
        let me = self.my_id();
        let from_host = {
            let mut e = self.engine.lock().unwrap();
            let h = e.host_id == from;
            if h {
                e.last_from_host = Some(Instant::now());
            }
            h
        };
        match msg["t"].as_str().unwrap_or("") {
            "state" => self.follow_state(msg, from),
            "refuse" => {
                if msg["to"].as_str() == Some(me.as_str()) && v.status == JamStatus::Joining {
                    self.finish(Some(msg["reason"].as_str().unwrap_or("").to_string()));
                }
            }
            "wait" => {
                if msg["to"].as_str() == Some(me.as_str()) && v.status == JamStatus::Joining {
                    self.set(|v| v.waiting = true);
                    self.engine.lock().unwrap().join_deadline = Some((Instant::now() + KNOCK, crate::i18n::t("Организатор так и не ответил")));
                }
            }
            "kick" => {
                if from_host && msg["id"].as_str() == Some(me.as_str()) {
                    self.finish(Some(crate::i18n::t("Организатор исключил вас из сессии")));
                }
            }
            "moved" => {
                if !from_host || msg["to"].as_str() != Some(me.as_str()) {
                    return;
                }
                let link = self.engine.lock().unwrap().link.clone();
                if let Some(l) = link {
                    let code = protocol::normalize_code(&l.unseal(msg["sealed"].as_str().unwrap_or(""), from).unwrap_or_default());
                    if !code.is_empty() {
                        let c = code.clone();
                        self.set(|v| v.code = c);
                        l.join(&code);
                    }
                }
            }
            "end" => {
                if from_host {
                    self.finish(Some(crate::i18n::t("Организатор завершил сессию")));
                }
            }
            "note" => {
                if from_host && msg["by"].as_str() != Some(me.as_str()) {
                    toast(msg["text"].as_str().unwrap_or("").chars().take(160).collect::<String>());
                }
            }
            "chat" | "react" => {
                if v.people.iter().any(|p| p.id == from) {
                    self.show(msg, from);
                }
            }
            _ => {}
        }
    }

    pub(super) fn follow_state(self: &Arc<Self>, msg: &Value, from: &str) {
        let v = self.view();
        let me = self.my_id();
        let people: Vec<Person> = serde_json::from_value(msg["people"].clone()).unwrap_or_default();
        let host_id = self.engine.lock().unwrap().host_id.clone();
        // only the host speaks for the session: the key marked as the host in it
        if if host_id.is_empty() { !people.iter().any(|p| p.id == from && p.host) } else { from != host_id } {
            return;
        }
        let inside = people.iter().any(|p| p.id == me);
        if v.status == JamStatus::Joining {
            if !inside {
                return; // the host has not let us in yet
            }
            self.welcome(from);
        } else if !inside {
            self.finish(Some(crate::i18n::t("Вы больше не в этой сессии")));
            return;
        }
        let control: Control = serde_json::from_value(msg["control"].clone()).unwrap_or_default();
        let access: Access = serde_json::from_value(msg["access"].clone()).unwrap_or_default();
        let code = msg["code"].as_str().unwrap_or("").to_string();
        let index = msg["now"]["index"].as_u64().unwrap_or(0) as usize;
        self.set(|v| {
            v.people = people;
            v.control = control;
            v.access = access;
            if !code.is_empty() {
                v.code = code;
            }
        });
        let rev = msg["rev"].as_u64();
        if let Some(q) = msg.get("queue").filter(|q| q.is_object()) {
            let offset = q["offset"].as_u64().unwrap_or(0) as usize;
            let tracks: Vec<Track> = q["tracks"].as_array().map(|l| l.iter().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect()).unwrap_or_default();
            {
                let mut e = self.engine.lock().unwrap();
                e.offset = offset;
                e.queue_rev = q["rev"].as_u64();
                e.last_from_host = Some(Instant::now());
            }
            if let Some(by) = q["by"].as_object() {
                let by: Vec<(String, String)> = by.iter().filter_map(|(k, n)| Some((k.clone(), n.as_str()?.to_string()))).collect();
                self.set(|v| v.added_by.extend(by));
            }
            self.player.show_queue(tracks, index.saturating_sub(offset));
        }
        // the queue changed and its new part has not come (yet, or at all): ask for it
        let (queue_rev, last_resync) = {
            let e = self.engine.lock().unwrap();
            (e.queue_rev, e.last_resync)
        };
        if rev != queue_rev {
            if last_resync.is_none_or(|t| t.elapsed() > RESYNC) {
                self.engine.lock().unwrap().last_resync = Some(Instant::now());
                self.send(json!({ "t": "resync" }));
            }
            return;
        }
        // where the host is counts from when the message came, by this computer's own clock:
        // the clocks of two computers can differ by seconds
        let mut now = msg["now"].clone();
        now["at"] = (now_ms() - LATENCY_MS).into();
        self.follow(&now);
    }

    pub(super) fn welcome(self: &Arc<Self>, host: &str) {
        let (queue, index, _, pos) = self.player.queue_state();
        {
            let mut e = self.engine.lock().unwrap();
            e.join_deadline = None;
            e.host_id = host.to_string();
            e.before = Some((queue, index, pos));
            e.last_from_host = Some(Instant::now());
            e.next_here = Some(Instant::now() + HERE);
        }
        self.set(|v| {
            v.status = JamStatus::Live;
            v.host = false;
            v.waiting = false;
        });
        let weak = Arc::downgrade(self);
        self.player.steer_with(Some(Arc::new(move |a| weak.upgrade().is_some_and(|j| j.steer_guest(a)))), true);
        toast(format!("{} {}", crate::i18n::t("Вы слушаете вместе с"), self.name_of(host)));
    }

    /// play what the host plays, where the host is; and nothing else
    pub(super) fn follow(&self, now: &Value) {
        let (queue, _, status, pos) = self.player.queue_state();
        let offset = self.engine.lock().unwrap().offset;
        let host_index = now["index"].as_u64().unwrap_or(0) as usize;
        let local = host_index.wrapping_sub(offset);
        let track = queue.get(local).cloned();
        let p = self.player.clone();
        // nothing of the host's that can play here: this player stays quiet rather than going
        // on with something of its own
        let quiet = || {
            if status == Status::Playing {
                unsteered(|| p.toggle());
            }
        };
        let Some(track) = track.filter(|t| now["trackId"].as_str() == Some(t.id.as_str())) else { return quiet() };
        if track.source == Source::Local {
            let mut e = self.engine.lock().unwrap();
            if e.warned_local != track.id {
                e.warned_local = track.id.clone();
                toast(format!("У организатора играет файл с его компьютера: «{}». Здесь его не послушать.", track.title));
            }
            drop(e);
            return quiet();
        }
        let target = protocol::position_now(now, now_ms(), track.duration_ms);
        let host_playing = now["playing"].as_bool().unwrap_or(false);
        let playing_id = self.engine.lock().unwrap().playing_id.clone();
        if playing_id != track.id || matches!(status, Status::Idle | Status::Error) {
            self.engine.lock().unwrap().playing_id = track.id.clone();
            unsteered(|| {
                if !host_playing {
                    if status == Status::Playing {
                        p.toggle();
                    }
                    p.restore(crate::store::state::Session { queue: queue.clone(), index: local as i64, position_ms: target });
                    return;
                }
                p.play_index(local);
            });
            // The song takes a moment to start: catch up with the host when it does. Closer than
            // the page does it (it caught up only past 1.5 s): a quarter of a second is the most a
            // guest is let behind at the start; later drift is left alone below DRIFT_MS, as a
            // seek is heard and small drift is not.
            if host_playing {
                let p = self.player.clone();
                let now = now.clone();
                let dur = track.duration_ms;
                std::thread::spawn(move || {
                    for _ in 0..80 {
                        std::thread::sleep(Duration::from_millis(50));
                        if p.status() == Status::Playing {
                            let behind = protocol::position_now(&now, now_ms(), dur) + p.latency_ms();
                            if (behind - p.position_ms()).abs() > START_DRIFT_MS {
                                unsteered(|| p.seek(behind));
                            }
                            break;
                        }
                    }
                });
            }
            return;
        }
        if status == Status::Loading {
            return;
        }
        // this copy ended a moment before the host's: wait for the next song instead of starting over
        if self.player.at_end() {
            return;
        }
        let held = self.engine.lock().unwrap().seek_held_until.is_some_and(|t| Instant::now() < t);
        unsteered(|| {
            if host_playing != (status == Status::Playing) {
                p.toggle();
            }
            // right after a seek here, the host's older position is not a reason to jump back
            if !held && (pos - target).abs() > DRIFT_MS {
                p.seek(target);
            }
        });
    }
}
