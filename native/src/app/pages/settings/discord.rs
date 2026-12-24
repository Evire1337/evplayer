//! Настройки → Discord, with the preview of the status.

use super::*;

impl App {
    /// Discord (settings/DiscordTab.tsx): the account, what is shown, how friends see it, the
    /// application
    pub(super) fn settings_discord(&mut self, ui: &mut Ui) {
        let s = state::get().settings();
        let st = crate::presence::discord_status();
        let has_id = !s.discord_app_id().is_empty();
        let show_setup = *self.pages.discord_setup.get_or_insert(!has_id);
        let (tone, label) = match st.status {
            "connected" => (Tone::Ok, "подключено"),
            "off" => (Tone::Off, "выключено"),
            "connecting" => (Tone::Warn, "подключаюсь…"),
            "no-discord" => (Tone::Warn, "Discord не запущен"),
            _ => (Tone::Warn, "ошибка"),
        };
        let name = st.user.as_ref().map(|u| u.global_name.clone().filter(|g| !g.is_empty()).unwrap_or_else(|| u.username.clone())).unwrap_or_else(|| crate::i18n::t("Вы"));
        // the status is asked for again every few seconds while the tab is open
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(2500));
        kit::tab_header(ui, ic::DISCORD, 235.0, "Discord", "Показывайте друзьям, что сейчас играет: трек, обложка и время прямо в профиле.");
        kit::gap(ui);
        let connected = st.status == "connected";
        let avatar = st.user.as_ref().and_then(|u| u.avatar.clone());
        let username = st.user.as_ref().map(|u| u.username.clone());
        kit::card(ui, "", "", None, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), egui::Sense::hover());
                self.round_avatar(ui, r, avatar.as_deref(), Color32::from_rgb(0x58, 0x65, 0xf2));
                let w = ui.available_width() - 14.0 - 42.0 - 14.0 - 150.0;
                ui.vertical(|ui| {
                    ui.set_width(w.max(120.0));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(if connected { name.clone() } else { "Discord".into() }).font(theme::heavy(17.0)).color(INK));
                    let sub = match (&username, connected) {
                        (Some(u), true) => format!("@{u}"),
                        _ => crate::i18n::t("Нужен запущенный Discord для компьютера"),
                    };
                    ui.label(egui::RichText::new(sub).font(theme::body(12.5)).color(theme::ink3()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut on = s.discord_enabled;
                    ui.add_enabled_ui(has_id, |ui| {
                        if kit::switch(ui, &mut on).changed() {
                            set_settings(|s| s.discord_enabled = on);
                            crate::presence::changed();
                        }
                    });
                    kit::pill(ui, tone, label);
                });
            });
            if !has_id {
                kit::note(ui, "Сначала один раз подключите приложение ниже — это займёт минуту.");
            }
            if has_id && s.discord_enabled && st.status == "no-discord" {
                kit::note(ui, "Не вижу Discord. Запустите приложение Discord для компьютера (не браузерную версию) — EvPlayer подключится сам.");
            }
            if let Some(e) = &st.error {
                let text = if e == "Invalid Client ID" { crate::i18n::t("такого Application ID нет — проверьте его ниже") } else { e.clone() };
                kit::error(ui, &format!("Discord: {text}"));
            }
        });
        // .dc-grid: what is shown, and the preview, side by side (1.2fr and 1fr)
        let w = ui.available_width();
        let right_w = ((w - 16.0) / 2.2).max(280.0);
        let left_w = w - 16.0 - right_w;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.vertical(|ui| {
                ui.set_width(left_w);
                kit::card(ui, "Что видно", "", None, |ui| {
                    kit::setting(ui, "Обложка", "Картинка трека рядом со статусом", |s| s.discord_show_artwork, |s, v| s.discord_show_artwork = v);
                    kit::setting(ui, "Время", "Полоска прогресса и сколько осталось", |s| s.discord_show_timeline, |s, v| s.discord_show_timeline = v);
                    kit::setting(ui, "Кнопка «Слушать»", "Друзья откроют трек в EvPlayer (а без него — на SoundCloud или YouTube)", |s| s.discord_show_button, |s, v| s.discord_show_button = v);
                    kit::setting(ui, "Слушать вместе", "Пока идёт совместная сессия, под статусом есть кнопка «Слушать вместе»: друг нажмёт — и войдёт в неё", |s| s.discord_join, |s, v| s.discord_join = v);
                    kit::setting(ui, "Показывать на паузе", "Иначе статус исчезает, пока музыка стоит", |s| s.discord_show_paused, |s, v| s.discord_show_paused = v);
                    let sel = match s.discord_status_shows {
                        StatusShows::Song => 0,
                        StatusShows::Artist => 1,
                        StatusShows::App => 2,
                    };
                    kit::row(ui, "В списке участников", "Что написано под вашим именем на сервере", |ui| {
                        if let Some(i) = kit::segmented(ui, &["Трек", "Исполнитель", "EvPlayer"], sel) {
                            set_settings(|s| s.discord_status_shows = [StatusShows::Song, StatusShows::Artist, StatusShows::App][i]);
                        }
                    });
                });
                crate::presence::changed();
            });
            ui.vertical(|ui| {
                ui.set_width(right_w);
                kit::card(ui, "Так увидят друзья", "", None, |ui| self.discord_preview(ui, if connected { &name } else { "Вы" }));
            });
        });
        let hint = "В этой сборке уже есть приложение EvPlayer — менять ничего не нужно.";
        let mut toggle = false;
        let mut actions = |ui: &mut Ui| {
            if widgets::btn(ui, None, if show_setup { "Скрыть" } else { "Настроить" }, false).clicked() {
                toggle = true;
            }
        };
        kit::card(ui, "Подключение приложения", hint, Some(&mut actions), |ui| {
            if show_setup {
                let steps = [
                    "Откройте discord.com/developers/applications и нажмите «New Application».",
                    "Назовите его EvPlayer — это имя появится в «Слушает …».",
                    "На странице «General Information» скопируйте Application ID и вставьте сюда.",
                ];
                for (i, step) in steps.iter().enumerate() {
                    let w = ui.available_width() - 20.0;
                    let g = kit::wrapped(ui, &format!("{}. {}", i + 1, crate::i18n::t(step)), theme::body(13.0), theme::ink2(), w, 18.85);
                    let (r, resp) = ui.allocate_exact_size(vec2(w + 20.0, g.size().y), egui::Sense::click());
                    ui.painter().galley(r.min + vec2(4.0, 0.0), g, theme::ink2());
                    if i == 0 && resp.clicked() {
                        crate::dialogs::open_path(std::path::Path::new("https://discord.com/developers/applications"));
                    }
                }
                ui.add_space(4.0);
                let mut id = state::get().settings.read().unwrap().discord_app_id.clone();
                if kit::field(ui, "Application ID", &mut id, crate::store::state::DEFAULT_DISCORD_APP_ID, false).changed() {
                    let digits: String = id.chars().filter(|c| c.is_ascii_digit()).collect();
                    set_settings(|s| s.discord_app_id = digits);
                    crate::presence::changed();
                }
            }
        });
        if toggle {
            self.pages.discord_setup = Some(!show_setup);
        }
    }

    /// a round picture: an avatar, or a colour with a person in it
    pub(super) fn round_avatar(&mut self, ui: &mut Ui, r: Rect, src: Option<&str>, fill: Color32) {
        match src {
            Some(url) => widgets::paint_cover(ui, &mut self.images, Some(url), r, (r.width() / 2.0) as u8),
            None => {
                ui.painter().circle_filled(r.center(), r.width() / 2.0, fill);
                crate::ui::icons::paint(ui.painter(), "user", Rect::from_center_size(r.center(), vec2(r.width() * 0.46, r.width() * 0.46)), Color32::WHITE);
            }
        }
    }

    /// .dc-preview: the profile card as a friend sees it in Discord
    pub(super) fn discord_preview(&mut self, ui: &mut Ui, name: &str) {
        let s = state::get().settings();
        let track = self.view.current().cloned();
        let playing = self.view.status == crate::player::Status::Playing;
        let shown = track.is_some() && (playing || s.discord_show_paused);
        let status_line = match (&track, s.discord_status_shows) {
            (None, _) => String::new(),
            (Some(_), StatusShows::App) => "EvPlayer".into(),
            (Some(t), StatusShows::Artist) => t.artist_line(),
            (Some(t), StatusShows::Song) => t.title.clone(),
        };
        if playing && s.discord_show_timeline {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        egui::Frame::new().fill(Color32::from_rgb(0x11, 0x12, 0x14)).stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 15))).corner_radius(16).inner_margin(14).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 15.0, Color32::from_rgb(0x58, 0x65, 0xf2));
                crate::ui::icons::paint(ui.painter(), "user", Rect::from_center_size(r.center(), vec2(14.0, 14.0)), Color32::WHITE);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(egui::RichText::new(name).font(theme::heavy(13.5)).color(Color32::from_rgb(0xf2, 0xf3, 0xf5)));
                    let line = if shown { format!("{} {status_line}", crate::i18n::t("Слушает")) } else { "—".into() };
                    ui.label(egui::RichText::new(line).font(theme::body(12.0)).color(Color32::from_rgb(0xb5, 0xba, 0xc1)));
                });
            });
            egui::Frame::new().fill(Color32::from_rgb(0x1e, 0x1f, 0x22)).corner_radius(10).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                let job = egui::text::LayoutJob::single_section(crate::i18n::t("Слушает EvPlayer").to_uppercase(), egui::TextFormat { font_id: theme::heavy(11.0), color: Color32::from_rgb(0xdb, 0xde, 0xe1), extra_letter_spacing: 0.44, ..Default::default() });
                ui.label(job);
                match (&track, shown) {
                    (Some(t), true) => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), egui::Sense::hover());
                            match crate::ui::images::artwork_of(t).filter(|_| s.discord_show_artwork) {
                                Some(a) => widgets::paint_cover(ui, &mut self.images, Some(&a), r, 8),
                                None => {
                                    ui.painter().rect_filled(r, 8, Color32::from_rgb(0x2b, 0x2d, 0x31));
                                    crate::ui::icons::paint(ui.painter(), "music", Rect::from_center_size(r.center(), vec2(26.0, 26.0)), Color32::from_rgb(0x80, 0x84, 0x8e));
                                }
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let w = ui.available_width();
                                let g = widgets::clipped(ui, &t.title, theme::heavy(13.5), Color32::from_rgb(0xf2, 0xf3, 0xf5), w);
                                ui.label(g);
                                let g = widgets::clipped(ui, &t.artist_line(), theme::body(12.5), Color32::from_rgb(0xb5, 0xba, 0xc1), w);
                                ui.label(g);
                                let dur = self.view.duration_ms;
                                if s.discord_show_timeline && playing && dur > 0.0 {
                                    let pos = (self.view.position_ms / 1000.0).floor() * 1000.0;
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let grey = Color32::from_rgb(0xb5, 0xba, 0xc1);
                                        ui.label(egui::RichText::new(widgets::time(pos)).font(theme::body(11.0)).color(grey));
                                        let bw = (ui.available_width() - 40.0).max(20.0);
                                        let (r, _) = ui.allocate_exact_size(vec2(bw, 4.0), egui::Sense::hover());
                                        ui.painter().rect_filled(r, 2, Color32::from_rgb(0x4e, 0x50, 0x58));
                                        let f = (pos / dur).clamp(0.0, 1.0) as f32;
                                        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f, 4.0)), 2, Color32::from_rgb(0xf2, 0xf3, 0xf5));
                                        ui.label(egui::RichText::new(widgets::time(dur)).font(theme::body(11.0)).color(grey));
                                    });
                                }
                                if !playing {
                                    ui.label(egui::RichText::new(crate::i18n::t("на паузе")).font(theme::body(12.5)).color(Color32::from_rgb(0xb5, 0xba, 0xc1)));
                                }
                            });
                        });
                        if s.discord_show_button && t.permalink.is_some() {
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 6, Color32::from_rgb(0x4e, 0x50, 0x58));
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, crate::i18n::t("Слушать в EvPlayer"), theme::medium(13.0), Color32::from_rgb(0xf2, 0xf3, 0xf5));
                        }
                    }
                    _ => kit::note(ui, if track.is_some() { "На паузе статус скрыт" } else { "Включите трек — здесь появится, как его видят друзья" }),
                }
            });
        });
    }
}
