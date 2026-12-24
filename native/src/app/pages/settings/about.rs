//! Настройки → О программе, with the updates.

use super::*;

impl App {
    /// О программе (About in src/pages/SettingsPage.tsx)
    pub(super) fn settings_about(&mut self, ui: &mut Ui) {
        // .about-hero: a soft accent gradient, the icon, the name and the version
        let w = ui.available_width();
        let (hero, _) = ui.allocate_exact_size(vec2(w, 112.0), egui::Sense::hover());
        kit::gradient_rect(ui, hero, 24.0, Color32::from_rgba_unmultiplied(111, 240, 196, 41), Color32::from_rgba_unmultiplied(31, 106, 138, 51), 135.0);
        ui.painter().rect_stroke(hero, 24, Stroke::new(1.0, theme::edge()), egui::StrokeKind::Inside);
        let icon = Rect::from_min_size(pos2(hero.left() + 20.0, hero.center().y - 36.0), vec2(72.0, 72.0));
        // the program's icon (./icon.png in the page), loaded when this tab is first opened
        if self.logo.is_none() {
            if let Ok(img) = image::load_from_memory(include_bytes!("../../../../../src-tauri/icons/128x128@2x.png")) {
                let img = img.into_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                self.logo = Some(ui.ctx().load_texture("about-icon", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR));
            }
        }
        if let Some(logo) = &self.logo {
            ui.painter().add(egui::Shape::Rect(egui::epaint::RectShape::filled(icon, 20, Color32::WHITE).with_texture(logo.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)))));
        }
        let x = icon.right() + 18.0;
        ui.painter().text(pos2(x, hero.center().y - 4.0), Align2::LEFT_BOTTOM, "EvPlayer", theme::heavy(26.0), INK);
        let line = format!("{} {} · {}", crate::i18n::t("Версия"), env!("CARGO_PKG_VERSION"), crate::i18n::t("открытый проект, лицензия MIT"));
        let g = ui.painter().layout_no_wrap(line, theme::body(14.0), theme::ink3());
        let vr = Rect::from_min_size(pos2(x, hero.center().y + 4.0), g.size());
        ui.painter().galley(vr.min, g, theme::ink3());
        // seven clicks on the version within three seconds turn the developer's tools on or off
        if ui.interact(vr, ui.scope_id().with("version"), egui::Sense::click()).clicked() {
            let now = std::time::Instant::now();
            self.pages.version_clicks.retain(|t| now.duration_since(*t) < std::time::Duration::from_secs(3));
            self.pages.version_clicks.push(now);
            if self.pages.version_clicks.len() >= 7 {
                self.pages.version_clicks.clear();
                let on = !state::get().settings.read().unwrap().dev_tools;
                set_settings(|s| s.dev_tools = on);
                self.toast(if on { "Диагностика включена: Настройки → Диагностика" } else { "Диагностика выключена" });
            }
        }
        kit::gap(ui);
        // .donate-card
        let tw = w - 40.0 - 46.0 - 16.0 - 16.0 - 140.0;
        let tg = ui.painter().layout_no_wrap(crate::i18n::t("Поддержать автора"), theme::medium(13.5), INK);
        let hg = kit::wrapped(ui, &crate::i18n::t("EvPlayer бесплатный и без рекламы. Если он вам нравится, можно поддержать разработку через DonationAlerts."), theme::body(12.0), theme::ink3(), tw, 16.8);
        let h = (tg.size().y + 3.0 + hg.size().y).max(46.0) + 36.0;
        let (card, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
        kit::gradient_rect(ui, card, 22.0, Color32::from_rgba_unmultiplied(255, 140, 60, 46), Color32::from_rgba_unmultiplied(255, 80, 120, 36), 135.0);
        ui.painter().rect_stroke(card, 22, Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 170, 120, 64)), egui::StrokeKind::Inside);
        let di = Rect::from_min_size(pos2(card.left() + 20.0, card.center().y - 23.0), vec2(46.0, 46.0));
        kit::gradient_rect(ui, di, 14.0, Color32::from_rgb(0xff, 0x9a, 0x3c), Color32::from_rgb(0xff, 0x4f, 0x7a), 145.0);
        crate::ui::icons::paint(ui.painter(), "heartFill", Rect::from_center_size(di.center(), vec2(22.0, 22.0)), Color32::WHITE);
        let tx = di.right() + 16.0;
        let th = tg.size().y;
        let ty = card.center().y - (th + 3.0 + hg.size().y) / 2.0;
        ui.painter().galley(pos2(tx, ty), tg, INK);
        ui.painter().galley(pos2(tx, ty + th + 3.0), hg, theme::ink3());
        // .btn.donate
        let bg = ui.painter().layout_no_wrap(crate::i18n::t("Поддержать"), theme::medium(14.0), Color32::PLACEHOLDER);
        let br = Rect::from_min_size(pos2(card.right() - 20.0 - bg.size().x - 32.0, card.center().y - 20.0), vec2(bg.size().x + 32.0, 40.0));
        let resp = ui.interact(br, ui.scope_id().with("donate"), egui::Sense::click());
        kit::gradient_rect(ui, br, 20.0, Color32::from_rgb(0xff, 0x9a, 0x3c), Color32::from_rgb(0xff, 0x4f, 0x7a), 135.0);
        ui.painter().galley(br.center() - bg.size() / 2.0, bg, Color32::WHITE);
        if resp.clicked() {
            crate::dialogs::open_path(std::path::Path::new("https://www.donationalerts.com/r/evire"));
        }
        kit::gap(ui);
        kit::card(ui, "", "", None, |ui| {
            self.updates_row(ui);
            kit::row(ui, "Исходный код", "github.com/Evire1337/evplayer", |ui| {
                if widgets::btn(ui, None, "Открыть", false).clicked() {
                    crate::dialogs::open_path(std::path::Path::new("https://github.com/Evire1337/evplayer"));
                }
            });
        });
        kit::note(ui, "Музыка — SoundCloud и YouTube, тексты — LRCLIB и Genius. EvPlayer не связан с этими сервисами.");
    }

    /// "Обновления" (filled in by the updater)
    pub(super) fn updates_row(&mut self, ui: &mut Ui) {
        let st = crate::updates::status();
        let icon = |ui: &mut Ui, r: Rect| {
            ui.painter().rect_filled(r, 10, Color32::from_rgba_unmultiplied(238, 247, 244, 18));
            crate::ui::icons::paint(ui.painter(), "refresh", Rect::from_center_size(r.center(), vec2(16.0, 16.0)), theme::ink2());
        };
        kit::row_full(ui, Some(&icon), "Обновления", &crate::updates::line(&st), false, false, |ui| {
            if let crate::updates::Status::Ready { .. } = st {
                if widgets::btn(ui, None, "Перезапустить", true).clicked() {
                    if let Err(e) = crate::updates::install() {
                        self.toast(&e);
                    }
                }
            } else {
                let busy = matches!(st, crate::updates::Status::Checking | crate::updates::Status::Downloading { .. });
                if kit::btn_if(ui, !busy, None, "Проверить", false).clicked() {
                    crate::updates::check_now();
                }
            }
        });
    }
}
