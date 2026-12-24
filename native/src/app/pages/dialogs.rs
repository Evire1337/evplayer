//! The dialogs over the pages: playlists, a song's statistics, import, downloads.

use super::*;

impl App {
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        // what is saved, for the offline dialog's counts
        let saved = self.saved_now();
        let Some(d) = &mut self.dialog else { return };
        let mut done = false;
        let mut apply: Option<Box<dyn FnOnce(&mut App)>> = None;
        let frame = egui::Frame::new().fill(egui::Color32::from_rgb(0x0c, 0x2c, 0x28)).stroke(egui::Stroke::new(1.0, theme::edge())).corner_radius(20).inner_margin(22);
        let r = egui::Modal::new(egui::Id::unique("dialog")).frame(frame).backdrop_color(egui::Color32::from_black_alpha(140)).show(ctx, |ui| {
            ui.set_width(380.0);
            match d {
                Dialog::NewPlaylist { title, description, add } => {
                    ui.label(egui::RichText::new(crate::i18n::t("Новый плейлист")).font(theme::heavy(22.0)));
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(crate::i18n::t("Название")).font(theme::body(12.5)).color(theme::ink2()));
                    let r = ui.add(egui::TextEdit::singleline(title).char_limit(60).hint_text(crate::i18n::t("Например, «Ночная поездка»")).desired_width(f32::INFINITY));
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(crate::i18n::t("Описание (необязательно)")).font(theme::body(12.5)).color(theme::ink2()));
                    ui.add(egui::TextEdit::multiline(description).char_limit(300).desired_rows(2).desired_width(f32::INFINITY));
                    ui.add_space(14.0);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::pill_button(ui, None, "Создать", true).clicked() || enter {
                            let (t, d, a) = (title.trim().to_string(), description.trim().to_string(), std::mem::take(add));
                            apply = Some(Box::new(move |app: &mut App| {
                                let t = if t.is_empty() { crate::i18n::t("Новый плейлист") } else { t };
                                let with_songs = !a.is_empty();
                                let id = state::get().update_library(|l| {
                                    let id = l.create_playlist(&t, (!d.is_empty()).then_some(d.as_str()), None);
                                    l.add_to_playlist(&id, &a);
                                    id
                                });
                                let name = state::get().library.read().unwrap().playlists.iter().find(|p| p.id == id).map(|p| p.title.clone()).unwrap_or_default();
                                app.toast(&format!("Плейлист «{name}» создан"));
                                // an empty one is opened, to fill it
                                if !with_songs {
                                    app.go(Page::Playlist(id));
                                }
                            }));
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Rename { id, title, description } => {
                    ui.label(egui::RichText::new(crate::i18n::t("Изменить плейлист")).font(theme::heavy(22.0)));
                    ui.add_space(10.0);
                    ui.add(egui::TextEdit::singleline(title).hint_text(crate::i18n::t("Название")).desired_width(f32::INFINITY));
                    ui.add_space(6.0);
                    ui.add(egui::TextEdit::multiline(description).hint_text(crate::i18n::t("Описание")).desired_rows(3).desired_width(f32::INFINITY));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::pill_button(ui, None, "Сохранить", true).clicked() {
                            let (i, t, d) = (id.clone(), title.clone(), description.clone());
                            state::get().update_library(|l| l.rename_playlist(&i, &t, Some(&d)));
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Import { text, likes, error } => {
                    ui.set_width(440.0);
                    ui.label(egui::RichText::new(crate::i18n::t(if *likes { "Добавить в понравившиеся" } else { "Импорт плейлиста" })).font(theme::heavy(22.0)));
                    ui.add_space(8.0);
                    let about = if *likes {
                        "Вставьте код EvPlayer (строка с EVP) — например, скопированный из чьих-то «Понравившихся», — или ссылку на плейлист. Треки добавятся к вашим лайкам, повторы пропускаются."
                    } else {
                        "Вставьте ссылку на плейлист, альбом или трек из Spotify, Яндекс Музыки, YouTube / YouTube Music, SoundCloud или Deezer, код EvPlayer (строка с EVP) — или просто список песен, по одной на строку: «Исполнитель — Название». Из ВКонтакте: откройте плейлист или «Мою музыку» на vk.com, выделите треки мышью, скопируйте и вставьте сюда."
                    };
                    ui.label(egui::RichText::new(crate::i18n::t(about)).font(theme::body(12.5)).color(theme::ink3()));
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(crate::i18n::t("Ссылка, код или список песен")).font(theme::body(12.5)).color(theme::ink2()));
                    let r = ui.add(egui::TextEdit::multiline(text).hint_text("https://open.spotify.com/playlist/…, EVP2.… или\nИсполнитель — Название\nИсполнитель — Название").desired_rows(6).desired_width(f32::INFINITY));
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    if r.changed() {
                        error.clear();
                    }
                    let value = text.trim().to_string();
                    let kind = crate::import::link_kind(&value);
                    if kind.is_none() && crate::import::looks_like_track_list(text) {
                        ui.add_space(4.0);
                        let n = crate::import::parse_track_list(text).len();
                        ui.label(egui::RichText::new(format!("{} {n}. {}", crate::i18n::t("В списке песен:"), crate::i18n::t("Их найдём на YouTube Music и SoundCloud — сколько нашлось, будет видно в окошке загрузки."))).font(theme::body(12.5)).color(theme::ink3()));
                    }
                    if !error.is_empty() {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(crate::i18n::t(error)).font(theme::body(12.5)).color(theme::DANGER));
                    }
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::pill_button(ui, None, if *likes { "Добавить" } else { "Импортировать" }, true).clicked() && !value.is_empty() {
                            if kind.is_none() && !crate::import::looks_like_track_list(&value) {
                                *error = "Не похоже ни на ссылку, ни на код EvPlayer (он начинается с EVP), ни на список песен «Исполнитель — Название».".into();
                            } else if kind == Some(crate::import::Kind::Code) && !crate::import::extract_codes(&value).iter().any(|c| crate::import::decode_code(c).is_ok()) {
                                // a broken code is told here, before the dialog closes
                                *error = "Код повреждён или неполный. Скопируйте его целиком, начиная с EVP.".into();
                            } else {
                                let l = *likes;
                                apply = Some(Box::new(move |app: &mut App| app.start_import(value, if l { Some(true) } else { None })));
                                done = true;
                            }
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Download { picked, follow } => {
                    ui.label(egui::RichText::new(crate::i18n::t("Скачать для офлайн")).font(theme::heavy(22.0)));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(crate::i18n::t("Отметьте, что сохранить на этом компьютере: лайки, плейлисты или всё сразу. Скачанное играет без интернета.")).font(theme::body(12.5)).color(theme::ink2()));
                    ui.add_space(8.0);
                    let kept_lists = crate::keep::get().lists;
                    let rows: Vec<(String, usize, usize)> = crate::keep::all_scopes().into_iter().map(|s| {
                        let (total, kept) = crate::keep::status(&s, &saved.ids);
                        (s, total, kept)
                    }).filter(|r| r.1 > 0).collect();
                    if rows.is_empty() {
                        ui.label(egui::RichText::new(crate::i18n::t("Пока нечего скачивать: добавьте треки из SoundCloud или YouTube в лайки или плейлист.")).color(theme::ink2()));
                    } else {
                        let all_on = rows.iter().all(|r| picked.contains(&r.0));
                        let mut all = all_on;
                        if ui.checkbox(&mut all, egui::RichText::new(crate::i18n::t("Всё сразу")).font(theme::medium(13.5))).changed() {
                            *picked = if all { rows.iter().map(|r| r.0.clone()).collect() } else { vec![] };
                        }
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for (scope, total, kept) in &rows {
                                let mut on = picked.contains(scope);
                                let mut note = String::new();
                                if kept == total {
                                    note.push_str(&crate::i18n::t("всё скачано · "));
                                } else if *kept > 0 {
                                    note.push_str(&format!("{} {} {} ", crate::i18n::t("скачано"), kept, crate::i18n::t("из")));
                                }
                                note.push_str(&crate::i18n::tracks(*total));
                                if kept_lists.contains(scope) {
                                    note.push_str(&crate::i18n::t(" · следит"));
                                }
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut on, egui::RichText::new(crate::keep::title_of(scope)).font(theme::medium(13.5))).changed() {
                                        if on {
                                            picked.push(scope.clone());
                                        } else {
                                            picked.retain(|p| p != scope);
                                        }
                                    }
                                    ui.label(egui::RichText::new(note).font(theme::body(12.0)).color(theme::ink3()));
                                });
                            }
                        });
                    }
                    ui.add_space(6.0);
                    if let Some(v) = widgets::toggle_row(ui, "Докачивать новые треки", "Что добавите в эти списки потом, скачается само", *follow, true) {
                        *follow = v;
                    }
                    ui.add_space(10.0);
                    let missing = crate::keep::tracks_of(picked).iter().filter(|t| !saved.ids.contains(&t.id)).count();
                    ui.horizontal(|ui| {
                        let label = if picked.is_empty() { crate::i18n::t("Скачать") } else if missing > 0 { format!("{} {}", crate::i18n::t("Скачать"), crate::i18n::tracks(missing)) } else { crate::i18n::t("Сохранить выбор") };
                        if widgets::pill_button(ui, Some(ic::DOWNLOAD), &label, true).clicked() && !picked.is_empty() {
                            let (p, f) = (picked.clone(), *follow);
                            apply = Some(Box::new(move |app: &mut App| {
                                if f {
                                    crate::keep::add(&p);
                                }
                                let n = app.downloads.add(&crate::keep::tracks_of(&p));
                                app.toast(&if n > 0 { format!("{} {}", crate::i18n::t("Скачиваю для офлайн:"), crate::i18n::tracks(n)) } else { crate::i18n::t("Всё выбранное уже сохранено") });
                            }));
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Restore(b) => {
                    ui.label(egui::RichText::new(crate::i18n::t("Восстановить из копии?")).font(theme::heavy(22.0)));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(format!("{} {}.", crate::i18n::t("Всё, что сейчас есть в EvPlayer на этом компьютере, заменится содержимым копии от"), crate::backup::when(b))).color(theme::ink2()));
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(crate::i18n::t("EvPlayer перезапустится.")).font(theme::body(12.5)).color(theme::ink3()));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::pill_button(ui, None, "Восстановить", true).clicked() {
                            crate::backup::restore(&state::get().kv, b);
                            crate::system::restart();
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::FullSync => {
                    ui.label(egui::RichText::new(crate::i18n::t("Включить полную синхронизацию?")).font(theme::heavy(22.0)));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(crate::i18n::t("Все песни SoundCloud из «Понравившихся» будут отмечены лайком в вашем аккаунте, а плейлисты, созданные в EvPlayer, появятся там как приватные. Если убрать лайк или удалить такой плейлист в плеере, он исчезнет и на SoundCloud. Плейлисты, которые вы забрали с SoundCloud, и всё, что создано не в EvPlayer, не трогаются.")).color(theme::ink2()));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::pill_button(ui, None, "Включить", true).clicked() {
                            state::get().set_extra("soundcloudFullSync", serde_json::Value::Bool(true));
                            crate::services::scaccount::schedule(500);
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::TrackStats { track, range } => {
                    // TrackStatsDialog.tsx: the song, three counts, a chart and some facts
                    ui.set_width(596.0);
                    ui.spacing_mut().item_spacing.y = 16.0;
                    ui.label(egui::RichText::new(crate::i18n::t("Статистика трека")).font(theme::heavy(19.0)).color(INK));
                    let s = crate::stats::track_summary(&track.id);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), egui::Sense::hover());
                        let src = crate::ui::images::artwork_of(track);
                        widgets::paint_cover(ui, &mut self.images, src.as_deref(), r, 14);
                        ui.vertical(|ui| {
                            ui.add_space(8.0);
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(widgets::clipped(ui, &track.title, theme::medium(14.0), INK, 500.0));
                            ui.label(widgets::clipped(ui, &track.artist_line(), theme::body(13.0), theme::ink2(), 500.0));
                        });
                    });
                    let tile_w = (596.0 - 16.0) / 3.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for (label, row) in [("За неделю", s.week), ("За месяц", s.month), ("За всё время", s.all)] {
                            let (r, _) = ui.allocate_exact_size(vec2(tile_w, 76.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 16, egui::Color32::from_rgba_unmultiplied(238, 247, 244, 15));
                            ui.painter().text(r.min + vec2(14.0, 12.0), egui::Align2::LEFT_TOP, crate::i18n::t(label), theme::body(11.5), theme::ink3());
                            ui.painter().text(r.min + vec2(14.0, 27.0), egui::Align2::LEFT_TOP, row.n.to_string(), theme::heavy(24.0), INK);
                            ui.painter().text(r.min + vec2(14.0, 56.0), egui::Align2::LEFT_TOP, crate::i18n::t(&crate::stats::format_time(row.ms)), theme::body(11.5), theme::ink2());
                        }
                    });
                    if let Some(i) = kit::segmented(ui, &["Неделя", "30 дней", "Год"], *range) {
                        *range = i;
                    }
                    if s.all.n == 0 {
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new(crate::i18n::t("Этот трек ещё не слушали — статистика появится после первых 5 секунд.")).font(theme::body(14.0)).color(theme::ink3()));
                        });
                    } else {
                        stats_bars(ui, &s, *range);
                    }
                    // .stats-facts: two columns of name and value
                    let mut facts = vec![
                        ("Первое прослушивание".to_string(), long_date(s.first.as_deref())),
                        ("Последнее".to_string(), long_date(s.last.as_deref())),
                        ("В среднем в день (месяц)".to_string(), format!("{:.1}", s.month.n as f64 / 30.0)),
                        ("Среднее прослушивание".to_string(), if s.all.n > 0 { crate::i18n::t(&crate::stats::format_time(s.all.ms / s.all.n as f64)) } else { "—".into() }),
                    ];
                    if let Some(p) = track.plays {
                        let on = if track.source == crate::model::Source::Youtube { "YouTube" } else { "SoundCloud" };
                        facts.push((format!("{} {on}", crate::i18n::t("Прослушиваний на")), widgets::count(p)));
                    }
                    let col = (596.0 - 20.0) / 2.0;
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for pair in facts.chunks(2) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 20.0;
                                for (k, v) in pair {
                                    let (r, _) = ui.allocate_exact_size(vec2(col, 18.0), egui::Sense::hover());
                                    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, crate::i18n::t(k), theme::body(12.5), theme::ink3());
                                    ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, v, theme::medium(12.5), INK);
                                }
                            });
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::btn(ui, None, "Закрыть", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::SpotifyExport { lists, chosen, error } => {
                    ui.label(egui::RichText::new(crate::i18n::t("Импорт из Spotify")).font(theme::heavy(22.0)));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(crate::i18n::t("На spotify.com → «Конфиденциальность» → «Скачать свои данные» запросите архив (приходит на почту за несколько дней). Выберите здесь весь zip или JSON-файлы из него: YourLibrary.json, Playlist*.json, StreamingHistory*.json. EvPlayer найдёт эти песни на YouTube Music и SoundCloud.")).font(theme::body(12.5)).color(theme::ink2()));
                    ui.add_space(8.0);
                    if widgets::pill_button(ui, Some(ic::OPEN), "Выбрать zip или JSON", false).clicked() {
                        let files = crate::dialogs::pick_files_of("Архив данных Spotify", "*.zip;*.json");
                        if !files.is_empty() {
                            let found = crate::spotify_export::parse(&crate::spotify_export::read_files(&files));
                            if found.is_empty() {
                                *error = crate::i18n::t("В файлах не нашлось плейлистов или понравившихся. Нужен архив «Данные аккаунта» от Spotify.");
                                lists.clear();
                            } else {
                                error.clear();
                                *chosen = vec![true; found.len()];
                                *lists = found;
                            }
                        }
                    }
                    if !error.is_empty() {
                        ui.label(egui::RichText::new(error.as_str()).color(egui::Color32::from_rgb(0xff, 0x6b, 0x6b)));
                    }
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (i, l) in lists.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut chosen[i], egui::RichText::new(&l.title).font(theme::medium(13.5)));
                                ui.label(egui::RichText::new(crate::i18n::tracks(l.tracks.len())).font(theme::body(12.0)).color(theme::ink3()));
                            });
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let any = chosen.iter().any(|c| *c);
                        if widgets::pill_button(ui, Some(ic::DOWNLOAD), "Импортировать", true).clicked() && any {
                            let picked: Vec<crate::spotify_export::List> = lists.iter().zip(chosen.iter()).filter(|(_, c)| **c).map(|(l, _)| l.clone()).collect();
                            apply = Some(Box::new(move |app: &mut App| services::import_spotify_export(app, picked)));
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::ResetStats => {
                    ui.label(egui::RichText::new(crate::i18n::t("Сбросить статистику?")).font(theme::heavy(22.0)));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(crate::i18n::t("Все прослушивания, топы и умные плейлисты обнулятся. Это нельзя отменить.")).color(theme::ink2()));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::pill_button(ui, None, "Сбросить", true).clicked() {
                            crate::stats::clear();
                            crate::app::cache::stats_changed();
                            apply = Some(Box::new(|app: &mut App| {
                                app.pages.data_usage = None;
                                app.toast("Статистика сброшена");
                            }));
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Tags { id, title, artists, album, cover } => {
                    // tagEditor.tsx: the cover with its two buttons, then the three fields
                    ui.label(egui::RichText::new(crate::i18n::t("Теги и обложка")).font(theme::heavy(22.0)));
                    ui.add_space(12.0);
                    let current = id.strip_prefix("local:").map(|s| format!("localcover:{s}"));
                    let preview: Option<String> = match cover {
                        None => current.filter(|_| self.library.get(id).is_some_and(|r| r.has_cover)),
                        Some(c) => c.clone(),
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 14, egui::Color32::from_rgba_unmultiplied(238, 247, 244, 15));
                        if preview.is_some() {
                            widgets::paint_cover(ui, &mut self.images, preview.as_deref(), r, 14);
                        }
                        ui.vertical(|ui| {
                            ui.add_space(14.0);
                            if widgets::btn(ui, None, "Выбрать обложку", false).clicked() {
                                if let Some(path) = crate::dialogs::open_file("Картинки", "png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif") {
                                    match library::square_data_url(&path, 600) {
                                        Some(url) => *cover = Some(Some(url)),
                                        None => apply = Some(Box::new(|app: &mut App| app.toast("Не получилось открыть картинку"))),
                                    }
                                }
                            }
                            if preview.is_some() && widgets::btn(ui, None, "Убрать", false).clicked() {
                                *cover = Some(None);
                            }
                        });
                    });
                    ui.add_space(12.0);
                    let field = |ui: &mut Ui, label: &str, text: &mut String| {
                        ui.label(egui::RichText::new(crate::i18n::t(label)).font(theme::body(12.5)).color(theme::ink2()));
                        ui.add(egui::TextEdit::singleline(text).char_limit(300).desired_width(f32::INFINITY));
                        ui.add_space(8.0);
                    };
                    field(ui, "Название", title);
                    field(ui, "Исполнители (через запятую)", artists);
                    field(ui, "Альбом", album);
                    ui.add_space(6.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::pill_button(ui, None, "Сохранить", true).clicked() {
                            let patch = crate::library::LocalTrackEdit {
                                title: Some(title.clone()),
                                artists: Some(artists.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()),
                                album: Some(Some(album.trim().to_string()).filter(|a| !a.is_empty())),
                                cover: cover.clone(),
                            };
                            let i = id.clone();
                            apply = Some(Box::new(move |app: &mut App| app.save_tags(&i, patch)));
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::ConfirmDelete { id, title } => {
                    ui.label(egui::RichText::new(crate::i18n::t("Удалить плейлист?")).font(theme::heavy(22.0)));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(format!("«{title}»")).color(theme::ink2()));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::pill_button(ui, Some(ic::DELETE), "Удалить", true).clicked() {
                            let i = id.clone();
                            state::get().update_library(|l| l.delete_playlist(&i));
                            apply = Some(Box::new(|app: &mut App| app.go(Page::Library)));
                            done = true;
                        }
                        if widgets::pill_button(ui, None, "Отмена", false).clicked() {
                            done = true;
                        }
                    });
                }
            }
        });
        if r.should_close() {
            done = true;
        }
        if done {
            self.dialog = None;
        }
        if let Some(f) = apply {
            f(self);
        }
    }
}

/// "27 октября 2026 г." / "October 27, 2026" from a saved ISO time
pub(super) fn long_date(iso: Option<&str>) -> String {
    use chrono::Datelike;
    let Some(d) = iso.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&chrono::Local).date_naive()) else { return "—".into() };
    const RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
    const EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let m = d.month0() as usize;
    if crate::i18n::is_english() {
        format!("{} {}, {}", EN[m], d.day(), d.year())
    } else {
        format!("{} {} {} г.", d.day(), RU[m], d.year())
    }
}

/// Bars (TrackStatsDialog.tsx): listens per day (a week, 30 days) or per month (a year); a
/// bar under the pointer shows its count
pub(super) fn stats_bars(ui: &mut Ui, s: &crate::stats::TrackSummary, range: usize) {
    use chrono::Datelike;
    let english = crate::i18n::is_english();
    let (values, labels): (Vec<u32>, Vec<String>) = match range {
        2 => {
            const RU: [&str; 12] = ["янв", "февр", "мар", "апр", "мая", "июн", "июл", "авг", "сент", "окт", "нояб", "дек"];
            const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            s.monthly.iter().map(|(d, r)| (r.n, (if english { EN } else { RU })[d.month0() as usize].to_string())).unzip()
        }
        0 => {
            const RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
            const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
            s.daily[s.daily.len().saturating_sub(7)..].iter().map(|(d, r)| (r.n, (if english { EN } else { RU })[d.weekday().num_days_from_monday() as usize].to_string())).unzip()
        }
        _ => {
            let n = s.daily.len();
            s.daily.iter().enumerate().map(|(i, (d, r))| (r.n, if i % 5 == 4 || i == n - 1 { d.day().to_string() } else { String::new() })).unzip()
        }
    };
    let w = ui.available_width();
    let h = 150.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h + 18.0), egui::Sense::hover());
    let p = ui.painter();
    for f in [0.25, 0.5, 0.75, 1.0] {
        p.hline(rect.x_range(), rect.top() + h - h * f, egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(238, 247, 244, 20)));
    }
    let max = values.iter().copied().max().unwrap_or(1).max(1) as f32;
    let gap = if values.len() > 14 { 3.0 } else { 8.0 };
    let bar = (w - gap * (values.len() as f32 - 1.0)) / values.len() as f32;
    let hover = resp.hover_pos().map(|p| ((p.x - rect.left()) / (bar + gap)) as usize).filter(|i| *i < values.len());
    for (i, v) in values.iter().enumerate() {
        let x = rect.left() + i as f32 * (bar + gap);
        let bh = if *v == 0 { 2.0 } else { ((*v as f32 / max) * (h - 8.0)).max(4.0) };
        let r = Rect::from_min_size(pos2(x, rect.top() + h - bh), vec2(bar, bh));
        let fill = if *v == 0 { egui::Color32::from_rgba_unmultiplied(238, 247, 244, 26) } else if hover == Some(i) { theme::ACCENT } else { egui::Color32::from_rgba_unmultiplied(111, 240, 196, 178) };
        p.rect_filled(r, (bar / 2.0).min(4.0) as u8, fill);
        if !labels[i].is_empty() {
            p.text(pos2(x + bar / 2.0, rect.top() + h + 14.0), egui::Align2::CENTER_BOTTOM, &labels[i], egui::FontId::new(10.0, theme::medium500()), theme::ink3());
        }
    }
    if let Some(i) = hover {
        let x = rect.left() + i as f32 * (bar + gap) + bar / 2.0;
        let g = p.layout_no_wrap(values[i].to_string(), theme::heavy(11.5), theme::GROUND);
        let tip = Rect::from_center_size(pos2(x, rect.top() - 8.0), g.size() + vec2(16.0, 6.0));
        p.rect_filled(tip, 8, INK);
        p.galley(tip.center() - g.size() / 2.0, g, theme::GROUND);
    }
}
