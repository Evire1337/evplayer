//! Настройки → Клавиши: every action with its key combinations.

use super::*;

impl App {
    /// Клавиши (settings/KeysTab.tsx): the scope, a filter, each action with its keys; pressing
    /// the keys waits for a new combination
    pub(super) fn settings_keys(&mut self, ui: &mut Ui) {
        use crate::app::keys::{self as k, Scope};
        kit::tab_header(ui, ic::KEYBOARD, 265.0, "Клавиши", "Нажмите на сочетание, чтобы поменять его. Esc — отмена, Backspace — убрать клавишу.");
        kit::gap(ui);
        self.record_key(ui);
        let scope = [Scope::App, Scope::Global, Scope::Overlay][self.pages.keys_scope.min(2)];
        let settings = state::get().settings();
        let taken = crate::system::taken_hotkeys();
        kit::card(ui, "", "", None, |ui| {
            ui.horizontal(|ui| {
                if let Some(i) = kit::segmented(ui, &["В окне EvPlayer", "Везде в системе", "В мини-плеере"], self.pages.keys_scope) {
                    self.pages.keys_scope = i;
                    self.pages.keys_listening = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(240.0, 36.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 12, Color32::from_rgba_unmultiplied(238, 247, 244, 18));
                    crate::ui::icons::paint(ui.painter(), "search", Rect::from_center_size(pos2(rect.left() + 12.0 + 7.5, rect.center().y), vec2(15.0, 15.0)), theme::ink3());
                    let inner = Rect::from_min_max(pos2(rect.left() + 12.0 + 15.0 + 8.0, rect.top()), pos2(rect.right() - 12.0, rect.bottom()));
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    c.add(egui::TextEdit::singleline(&mut self.pages.keys_query).hint_text(egui::RichText::new(crate::i18n::t("Найти действие")).color(theme::ink3())).frame(egui::Frame::NONE).font(egui::FontId::new(13.0, theme::medium500())).desired_width(inner.width()).align(egui::Align2::LEFT_CENTER));
                });
            });
            ui.add_space(6.0);
            if scope == Scope::Overlay {
                kit::note(ui, "Работают, когда мини-плеер в фокусе — кликните по нему один раз, например в игре в оконном режиме.");
            }
            if scope == Scope::Global {
                let before = settings.global_shortcuts;
                kit::setting(ui, "Глобальные клавиши включены", "Работают, даже когда EvPlayer свёрнут или в трее. Медиаклавиши клавиатуры работают всегда", |s| s.global_shortcuts, |s, v| s.global_shortcuts = v);
                if state::get().settings.read().unwrap().global_shortcuts != before {
                    self.keys.apply_global(&state::get().settings());
                }
            }
            let q = self.pages.keys_query.trim().to_lowercase();
            let list: Vec<&k::Shortcut> = k::SHORTCUTS.iter().filter(|d| d.scope == scope && (q.is_empty() || format!("{} {}", crate::i18n::t(d.title), crate::i18n::t(d.hint)).to_lowercase().contains(&q) || format!("{} {}", d.title, d.hint).to_lowercase().contains(&q))).collect();
            for (n, def) in list.iter().enumerate() {
                let acc = k::binding(&settings.shortcuts, def).map(str::to_string);
                let listening = self.pages.keys_listening == Some(def.id);
                let changed = settings.shortcuts.get(def.id).is_some_and(|v| v.as_str() != def.default);
                let failed = scope == Scope::Global && settings.global_shortcuts && acc.as_ref().is_some_and(|a| taken.contains(a));
                // .key-row: 9 by 4 padding, lines between, a soft accent while waiting for a key
                let w = ui.available_width();
                let text_w = w - 150.0 - 30.0 - 36.0 - if failed { 190.0 } else { 0.0 };
                let tg = kit::wrapped(ui, &crate::i18n::t(def.title), theme::medium(13.5), INK, text_w, 18.0);
                let hg = kit::wrapped(ui, &crate::i18n::t(def.hint), theme::body(12.0), theme::ink3(), text_w, 16.8);
                let h = (tg.size().y + 2.0 + hg.size().y).max(36.0) + 18.0;
                let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
                if n > 0 {
                    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, Color32::from_rgba_unmultiplied(238, 247, 244, 15)));
                }
                if listening {
                    ui.painter().rect_filled(rect, 14, Color32::from_rgba_unmultiplied(111, 240, 196, 20));
                }
                let text_h = tg.size().y + 2.0 + hg.size().y;
                let y = rect.center().y - text_h / 2.0;
                let th = tg.size().y;
                ui.painter().galley(pos2(rect.left() + 4.0, y), tg, INK);
                ui.painter().galley(pos2(rect.left() + 4.0, y + th + 2.0), hg, theme::ink3());
                // the undo, the keys, then the "taken" note, right to left
                let undo = Rect::from_center_size(pos2(rect.right() - 4.0 - 15.0, rect.center().y), vec2(30.0, 30.0));
                if changed {
                    let r = ui.interact(undo, ui.scope_id().with(("undo", def.id)), egui::Sense::click());
                    if r.hovered() {
                        ui.painter().circle_filled(undo.center(), 15.0, theme::hover());
                    }
                    crate::ui::icons::paint(ui.painter(), "undo", Rect::from_center_size(undo.center(), vec2(15.0, 15.0)), if r.hovered() { INK } else { theme::ink2() });
                    let r = r.on_hover_text(crate::i18n::t("Вернуть как было"));
                    if r.clicked() {
                        let id = def.id;
                        set_settings(|s| {
                            s.shortcuts.remove(id);
                        });
                        self.keys.apply_global(&state::get().settings());
                    }
                }
                let key_rect = Rect::from_min_size(pos2(undo.left() - 12.0 - 150.0, rect.center().y - 18.0), vec2(150.0, 36.0));
                let r = ui.interact(key_rect, ui.scope_id().with(("key", def.id)), egui::Sense::click());
                ui.painter().rect(
                    key_rect,
                    12,
                    Color32::from_rgba_unmultiplied(238, 247, 244, if r.hovered() { 26 } else { 15 }),
                    Stroke::new(1.0, if listening { theme::ACCENT } else { theme::edge() }),
                    egui::StrokeKind::Inside,
                );
                if listening {
                    ui.painter().text(key_rect.center(), Align2::CENTER_CENTER, crate::i18n::t("Нажмите сочетание…"), theme::heavy(12.5), theme::ACCENT);
                } else if let Some(a) = &acc {
                    paint_keys(ui, key_rect, a);
                } else {
                    ui.painter().text(key_rect.center(), Align2::CENTER_CENTER, crate::i18n::t("не задано"), theme::body(12.5), theme::ink3());
                }
                let r = r.on_hover_text(crate::i18n::t(if listening { "Esc — отмена, Backspace — убрать" } else { "Нажмите, чтобы назначить" }));
                if r.clicked() {
                    self.pages.keys_listening = if listening { None } else { Some(def.id) };
                }
                if failed {
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left(), rect.top()), pos2(key_rect.left() - 12.0, rect.bottom()))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                    kit::pill(&mut c, Tone::Warn, "занято другой программой");
                }
            }
            if list.is_empty() {
                kit::note(ui, "Ничего не нашлось.");
            }
            ui.add_space(6.0);
            if widgets::btn(ui, Some("@undo"), "Сбросить все в этом разделе", false).clicked() {
                set_settings(|s| {
                    for d in k::SHORTCUTS.iter().filter(|d| d.scope == scope) {
                        s.shortcuts.remove(d.id);
                    }
                });
                self.keys.apply_global(&state::get().settings());
                self.toast("Клавиши сброшены");
            }
        });
        crate::app::keys::RECORDING.store(self.pages.keys_listening.is_some(), std::sync::atomic::Ordering::Relaxed);
    }

    /// a key pressed while a shortcut waits for one
    pub(super) fn record_key(&mut self, ui: &mut Ui) {
        use crate::app::keys as k;
        let Some(id) = self.pages.keys_listening else { return };
        let Some(def) = k::SHORTCUTS.iter().find(|d| d.id == id) else { return };
        let pressed: Vec<(egui::Key, egui::Modifiers)> = ui.ctx().input(|i| i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, modifiers, .. } = e { Some((*key, *modifiers)) } else { None }).collect());
        for (key, m) in pressed {
            if key == egui::Key::Escape {
                self.pages.keys_listening = None;
                return;
            }
            if matches!(key, egui::Key::Backspace | egui::Key::Delete) {
                set_settings(|s| {
                    s.shortcuts.insert(id.to_string(), serde_json::Value::Null);
                });
                self.keys.apply_global(&state::get().settings());
                self.pages.keys_listening = None;
                return;
            }
            let Some(next) = k::accelerator(key, m) else { continue };
            let fkey = next.rsplit('+').next().is_some_and(|k| k.len() > 1 && k.starts_with('F'));
            if def.scope == k::Scope::Global && !(m.ctrl || m.alt) && !fkey {
                self.toast("Для глобальной клавиши нужен Ctrl или Alt — иначе она перехватит обычный ввод");
                return;
            }
            let current = state::get().settings().shortcuts;
            let clash = k::conflict_for(&current, id, &next);
            set_settings(|s| {
                s.shortcuts.insert(id.to_string(), serde_json::Value::String(next.clone()));
                if let Some(c) = clash {
                    s.shortcuts.insert(c.id.to_string(), serde_json::Value::Null);
                }
            });
            if let Some(c) = clash {
                self.toast(&format!("«{}» {} «{}» — {}", k::pretty(&next), crate::i18n::t("было у"), crate::i18n::t(c.title), crate::i18n::t("там теперь пусто")));
            }
            self.keys.apply_global(&state::get().settings());
            self.pages.keys_listening = None;
            return;
        }
    }
}

/// a key combination as kbd boxes, centred in `rect`
pub(super) fn paint_keys(ui: &Ui, rect: Rect, acc: &str) {
    let parts: Vec<String> = crate::app::keys::pretty(acc).split(" + ").map(str::to_string).collect();
    let gs: Vec<_> = parts.iter().map(|k| ui.painter().layout_no_wrap(k.clone(), theme::medium(12.0), Color32::PLACEHOLDER)).collect();
    let total: f32 = gs.iter().map(|g| g.size().x + 16.0).sum::<f32>() + 4.0 * (gs.len().saturating_sub(1)) as f32;
    let mut x = rect.center().x - total / 2.0;
    for g in gs {
        let r = Rect::from_min_size(pos2(x, rect.center().y - (g.size().y + 6.0) / 2.0), g.size() + vec2(16.0, 6.0));
        ui.painter().rect(r, 7, Color32::from_rgba_unmultiplied(238, 247, 244, 26), Stroke::new(1.0, theme::edge()), egui::StrokeKind::Inside);
        let w = g.size().x;
        ui.painter().galley(r.center() - g.size() / 2.0, g, INK);
        x += w + 16.0 + 4.0;
    }
}
