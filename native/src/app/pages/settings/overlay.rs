//! Настройки → Мини-плеер.

use super::*;

impl App {
    /// Мини-плеер (settings/OverlayTab.tsx)
    pub(super) fn settings_overlay(&mut self, ui: &mut Ui) {
        let s = state::get().settings();
        let shown = crate::ui::mini::is_shown();
        kit::tab_header(ui, ic::MINI, 190.0, "Мини-плеер", "Маленькое окно поверх всех программ: обложка, название, строка текста и кнопки.");
        kit::gap(ui);
        kit::card(ui, "", "", None, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                // .ov-sample: a drawing of the mini player
                let (r, _) = ui.allocate_exact_size(vec2(260.0, 80.0), egui::Sense::hover());
                let p = ui.painter();
                p.add(egui::Shadow { offset: [0, 16], blur: 40, spread: 0, color: Color32::from_black_alpha(89) }.as_shape(r, CornerRadius::same(20)));
                p.rect(r, 20, Color32::from_rgba_unmultiplied(6, 22, 22, 230), Stroke::new(1.0, theme::edge()), egui::StrokeKind::Inside);
                let art = Rect::from_min_size(r.min + vec2(10.0, 10.0), vec2(60.0, 60.0));
                kit::gradient_rect(ui, art, 13.0, Color32::from_rgb(0x6f, 0xf0, 0xc4), Color32::from_rgb(0x1f, 0x6a, 0x8a), 145.0);
                let x = art.right() + 12.0;
                let lw = r.right() - 10.0 - x;
                let p = ui.painter();
                let ly = r.center().y - (8.0 + 7.0 + 8.0 + 7.0 + 4.0) / 2.0;
                p.rect_filled(Rect::from_min_size(pos2(x, ly), vec2(lw, 8.0)), 4, Color32::from_rgba_unmultiplied(238, 247, 244, 77));
                p.rect_filled(Rect::from_min_size(pos2(x, ly + 15.0), vec2(lw * 0.7, 8.0)), 4, Color32::from_rgba_unmultiplied(238, 247, 244, 38));
                p.rect_filled(Rect::from_min_size(pos2(x, ly + 30.0), vec2(lw * 0.4, 4.0)), 2, Color32::from_rgba_unmultiplied(238, 247, 244, 128));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(egui::RichText::new(crate::i18n::t(if shown { "Мини-плеер открыт" } else { "Мини-плеер спрятан" })).font(theme::medium(13.5)).color(INK));
                    ui.label(egui::RichText::new(crate::i18n::t("Перетаскивайте его за название трека. Спрятать — клавишей, из трея или здесь.")).font(theme::body(12.0)).color(theme::ink3()));
                    if kit::btn_if(ui, s.overlay_enabled, None, if shown { "Спрятать" } else { "Показать сейчас" }, true).clicked() {
                        crate::events::send(crate::events::Event::Action(crate::app::actions::Action::ToggleOverlay));
                    }
                });
            });
        });
        kit::card(ui, "Поведение", "", None, |ui| {
            kit::setting(ui, "Мини-плеер включён", "Если выключить, его нельзя будет открыть ни клавишей, ни из трея", |s| s.overlay_enabled, |s, v| s.overlay_enabled = v);
            kit::setting_if(ui, "Поверх всех окон", "Не прячется за браузером и играми в окне", s.overlay_enabled, |s| s.overlay_on_top, |s, v| s.overlay_on_top = v);
            kit::setting_if(ui, "Показывать при сворачивании", "Свернули EvPlayer — появился мини-плеер; развернули — исчез", s.overlay_enabled, |s| s.overlay_on_minimize, |s, v| s.overlay_on_minimize = v);
            kit::setting_if(ui, "Строка текста песни", "Вместо исполнителя показывать строку, которую сейчас поют", s.overlay_enabled, |s| s.overlay_show_lyrics, |s, v| s.overlay_show_lyrics = v);
        });
        kit::card(ui, "Где появляется", "Если вы перетащили мини-плеер, он остаётся там, пока не выберете угол заново", None, |ui| {
            use OverlayCorner::*;
            let corners = [(TopLeft, "Слева сверху"), (TopCenter, "По центру сверху"), (TopRight, "Справа сверху"), (BottomLeft, "Слева снизу"), (BottomCenter, "По центру снизу"), (BottomRight, "Справа снизу")];
            // .corner-picker: a little screen, 300 by 168, the six places on it
            let (screen, _) = ui.allocate_exact_size(vec2(300.0, 168.0), egui::Sense::hover());
            ui.painter().rect(screen, 16, Color32::from_rgba_unmultiplied(238, 247, 244, 15), Stroke::new(1.0, theme::edge()), egui::StrokeKind::Inside);
            for (i, (c, label)) in corners.iter().enumerate() {
                let size = vec2(64.0, 30.0);
                let x = match i % 3 {
                    0 => screen.left() + 10.0,
                    1 => screen.center().x - 32.0,
                    _ => screen.right() - 10.0 - size.x,
                };
                let y = if i < 3 { screen.top() + 10.0 } else { screen.bottom() - 10.0 - size.y };
                let rect = Rect::from_min_size(pos2(x, y), size);
                let r = ui.interact(rect, ui.scope_id().with(("corner", i)), egui::Sense::click());
                let on = s.overlay_corner == *c;
                let fill = if on { theme::ACCENT } else if r.hovered() { Color32::from_rgba_unmultiplied(238, 247, 244, 89) } else { Color32::from_rgba_unmultiplied(238, 247, 244, 46) };
                ui.painter().rect_filled(Rect::from_center_size(rect.center(), vec2(52.0, 18.0)), 6, fill);
                if r.on_hover_text(crate::i18n::t(label)).clicked() {
                    let c = *c;
                    set_settings(|s| s.overlay_corner = c);
                }
            }
        });
        kit::card(ui, "Клавиши", "", None, |ui| {
            let key = |id: &str| crate::app::keys::SHORTCUTS.iter().find(|d| d.id == id).and_then(|d| crate::app::keys::binding(&s.shortcuts, d)).map(crate::app::keys::pretty).unwrap_or_else(|| crate::i18n::t("не задано"));
            kit::row(ui, "В окне EvPlayer", &key("app.overlay"), |_| {});
            kit::row(ui, "Из любой программы", &key("global.overlay"), |_| {});
            let inside = format!(
                "{} — {}, {} / {} — {}, {} — {}, {} — {}",
                key("overlay.playPause"),
                crate::i18n::t("пауза"),
                key("overlay.prev"),
                key("overlay.next"),
                crate::i18n::t("треки"),
                key("overlay.like"),
                crate::i18n::t("нравится"),
                key("overlay.hide"),
                crate::i18n::t("спрятать")
            );
            kit::row(ui, "Внутри мини-плеера", &inside, |_| {});
            kit::note(ui, "Поменять — во вкладке «Клавиши». Ещё мини-плеер открывается из меню значка в трее.");
        });
    }
}
