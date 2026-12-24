//! The public list: a room everyone knows the key of, where open sessions are announced.

use super::*;

impl Jam {
    pub(super) fn lobby(self: &Arc<Self>) -> Option<Arc<Link>> {
        if let Some(l) = self.engine.lock().unwrap().lobby_link.clone() {
            return Some(l);
        }
        let me = Arc::downgrade(self);
        let l = Arc::new(
            Link::open(Box::new(move |msg, _| {
                if let Some(j) = me.upgrade() {
                    j.lobby_receive(&msg);
                }
            }))
            .ok()?,
        );
        l.join(LOBBY);
        self.engine.lock().unwrap().lobby_link = Some(l.clone());
        self.run_clock();
        Some(l)
    }

    /// the lobby is closed when nobody here looks at it or announces in it
    pub(super) fn lobby_idle(&self) {
        let v = self.view();
        let mut e = self.engine.lock().unwrap();
        if e.browsing || (v.host && v.listed) {
            return;
        }
        if let Some(l) = e.lobby_link.take() {
            l.close();
        }
    }

    pub(super) fn announce(self: &Arc<Self>) {
        let v = self.view();
        if !v.host || v.status != JamStatus::Live || !v.listed || v.access == Access::Closed {
            return;
        }
        let song = self.player.current().map(|t| format!("{} — {}", t.artists.first().map(|a| a.name.as_str()).unwrap_or(""), t.title));
        let me = self.clone();
        std::thread::spawn(move || {
            if let Some(l) = me.lobby() {
                l.send(&json!({ "t": "open", "code": v.code, "host": v.name, "people": v.people.len(), "access": v.access, "song": song }));
            }
        });
    }

    pub(super) fn unlist(&self, code: &str) {
        if let Some(l) = self.engine.lock().unwrap().lobby_link.clone() {
            l.send(&json!({ "t": "gone", "code": code }));
        }
        self.lobby_idle();
    }

    /// show the public list (while the join screen is open) or stop
    pub fn browse(self: &Arc<Self>, on: bool) {
        self.engine.lock().unwrap().browsing = on;
        if !on {
            self.set(|v| v.lobby.clear());
            self.lobby_idle();
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let _ = me.lobby();
        });
    }

    pub(super) fn lobby_receive(&self, msg: &Value) {
        match msg["t"].as_str() {
            Some("gone") => {
                let code = msg["code"].as_str().unwrap_or("").to_string();
                self.set(|v| v.lobby.retain(|l| l.code != code));
            }
            Some("open") if self.engine.lock().unwrap().browsing => {
                let code = protocol::normalize_code(msg["code"].as_str().unwrap_or(""));
                if code.is_empty() || code == self.view.lock().unwrap().code {
                    return;
                }
                let host: String = msg["host"].as_str().unwrap_or("").chars().take(24).collect();
                let entry = Listed {
                    code: code.clone(),
                    host: if host.is_empty() { crate::i18n::t("Кто-то") } else { host },
                    people: (msg["people"].as_u64().unwrap_or(1) as usize).clamp(1, MAX_PEOPLE),
                    access: if msg["access"].as_str() == Some("ask") { Access::Ask } else { Access::Open },
                    song: msg["song"].as_str().map(|s| s.chars().take(120).collect()),
                    seen: Instant::now(),
                };
                self.set(|v| {
                    v.lobby.retain(|l| l.code != code);
                    v.lobby.push(entry);
                    v.lobby.sort_by(|a, b| b.people.cmp(&a.people));
                    v.lobby.truncate(50);
                });
            }
            _ => {}
        }
    }
}
