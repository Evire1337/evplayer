//! Настройки → Данные и копия, and what is downloaded for offline.

use super::*;

impl App {
    /// Данные и копия (DataTab in src/pages/SettingsPage.tsx)
    pub(super) fn settings_data(&mut self, ui: &mut Ui) {
        kit::tab_header(ui, ic::DATABASE, 45.0, "Данные и копия", "Всё хранится только на этом компьютере. Сделайте копию, чтобы перенести библиотеку.");
        kit::gap(ui);
        // what takes how much, looked at again every few seconds (not every frame: the cache is a folder walk)
        let stale = self.pages.data_usage.as_ref().is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(5));
        if stale {
            let kv = &state::get().kv;
            let library = kv.size(crate::state::LIBRARY) as u64;
            let stats = (kv.size(crate::state::HISTORY) + crate::stats::bytes()) as u64;
            let cache = dir_size(&crate::app::cache_dir());
            self.pages.data_usage = Some((std::time::Instant::now(), [library, stats, cache]));
        }
        let [library, stats, cache] = self.pages.data_usage.as_ref().map(|u| u.1).unwrap_or_default();
        // .usage-grid: three tiles
        let w = ui.available_width();
        let tile_w = (w - 20.0) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (label, value) in [("Библиотека", size_text(library)), ("Статистика и история", size_text(stats)), ("Кэш обложек и ответов", format!("{:.0} МБ", cache as f64 / 1024.0 / 1024.0))] {
                let (r, _) = ui.allocate_exact_size(vec2(tile_w, 62.0), egui::Sense::hover());
                ui.painter().rect(r, 16, theme::glass(), Stroke::new(1.0, theme::edge()), egui::StrokeKind::Inside);
                ui.painter().text(r.min + vec2(14.0, 12.0), Align2::LEFT_TOP, crate::i18n::t(label), theme::body(11.5), theme::ink3());
                ui.painter().text(r.min + vec2(14.0, 30.0), Align2::LEFT_TOP, value, theme::heavy(19.0), INK);
            }
        });
        kit::gap(ui);
        kit::card(ui, "Резервная копия", "Лайки, плейлисты, статистика, история, пресеты и настройки одним файлом", None, |ui| {
            ui.horizontal(|ui| {
                if widgets::btn(ui, None, "Сохранить копию", true).clicked() {
                    state::get().kv.flush();
                    let b = crate::backup::make(&state::get().kv);
                    if let Some(path) = crate::dialogs::save_file(&crate::backup::file_name(&b), "Резервная копия EvPlayer", "json") {
                        match serde_json::to_string(&b).map_err(|e| e.to_string()).and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string())) {
                            Ok(()) => self.toast("Копия сохранена"),
                            Err(e) => self.toast(&format!("Не удалось сохранить: {e}")),
                        }
                    }
                }
                if widgets::btn(ui, None, "Восстановить из копии", false).clicked() {
                    if let Some(path) = crate::dialogs::open_file("Резервная копия EvPlayer", "json") {
                        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| crate::backup::read(&t)) {
                            Ok(b) => self.dialog = Some(crate::app::Dialog::Restore(b)),
                            Err(e) => self.toast(&e),
                        }
                    }
                }
            });
        });
        self.offline_card(ui);
        kit::card(ui, "Очистка", "", None, |ui| {
            kit::row(ui, "Кэш", "Обложки и ответы сервисов — скачаются заново, когда понадобятся", |ui| {
                if widgets::btn(ui, None, "Очистить", false).clicked() {
                    let covers = crate::app::cache_dir().join("covers");
                    let _ = std::fs::remove_dir_all(&covers);
                    // the folder itself is made only at the start: without it no cover would be
                    // kept again until then
                    let _ = std::fs::create_dir_all(&covers);
                    super::super::home::forget_answers();
                    self.images.release_all();
                    self.pages.data_usage = None;
                    self.toast("Кэш очищен");
                }
            });
            kit::row(ui, "История прослушиваний", "«Недавно слушали» на главной и недавние запросы в поиске", |ui| {
                if widgets::btn(ui, None, "Очистить", false).clicked() {
                    state::get().update_history(|h| *h = Default::default());
                    super::super::search::clear_history();
                    self.pages.data_usage = None;
                    self.toast("История очищена");
                }
            });
            kit::row(ui, "Статистика", "Топы, графики и умные плейлисты строятся из неё", |ui| {
                if widgets::btn(ui, None, "Сбросить", false).clicked() {
                    self.dialog = Some(crate::app::Dialog::ResetStats);
                }
            });
            kit::row(ui, "Папка с данными", "Список ваших файлов и обложки к ним", |ui| {
                if widgets::btn(ui, None, "Открыть", false).clicked() {
                    crate::dialogs::open_path(&self.data_dir);
                }
            });
        });
    }

    /// "Скачанное для офлайн" (OfflineCard)
    pub(super) fn offline_card(&mut self, ui: &mut Ui) {
        let saved = self.saved_now();
        let (count, bytes) = (saved.ids.len(), saved.bytes);
        let lists = crate::keep::get().lists;
        kit::card(ui, "Скачанное для офлайн", "Песни из SoundCloud и YouTube, сохранённые на этом компьютере: играют без интернета", None, |ui| {
            let (title, hint) = if count > 0 {
                (crate::i18n::tracks(count), format!("{:.0} {}", bytes as f64 / 1024.0 / 1024.0, crate::i18n::t("МБ на диске")))
            } else {
                (crate::i18n::t("Пока ничего не скачано"), crate::i18n::t("Скачать можно трек, плейлист или лайки: правый клик по треку или кнопка на странице списка"))
            };
            kit::row(ui, &title, &hint, |ui| {
                if widgets::btn(ui, None, "Скачать…", true).clicked() {
                    self.dialog = Some(crate::app::Dialog::Download { picked: vec![], follow: true });
                }
            });
            if !lists.is_empty() {
                let names: Vec<String> = lists.iter().map(|l| crate::keep::title_of(l)).collect();
                kit::row(ui, "Докачиваются сами", &names.join(", "), |ui| {
                    if widgets::btn(ui, None, "Перестать", false).clicked() {
                        crate::keep::remove(&lists);
                    }
                });
            }
            kit::row(ui, "Папка со скачанным", "Файлы лежат там под служебными именами", |ui| {
                if widgets::btn(ui, None, "Открыть", false).clicked() {
                    let dir = self.downloads.folder();
                    let _ = std::fs::create_dir_all(&dir);
                    crate::dialogs::open_path(&dir);
                }
            });
            if count > 0 {
                kit::row(ui, "Сохранить в папку", "Копии как обычные файлы «Исполнитель - Название» с тегами и обложкой: для другого плеера или телефона. Скачанное остаётся как было", |ui| {
                    if widgets::btn(ui, None, "Выбрать папку…", false).clicked() {
                        if let Some(folder) = crate::dialogs::pick_folder_for("Куда сохранить копии") {
                            let tracks = self.saved_tracks();
                            let d = self.downloads.clone();
                            self.toast("Сохраняю копии…");
                            std::thread::spawn(move || match d.export(&tracks, &folder) {
                                Ok(r) => {
                                    let mut line = format!("{}: {} → {}", crate::i18n::t("Сохранено"), crate::i18n::tracks(r.copied), r.folder);
                                    if r.missing > 0 {
                                        line.push_str(&format!(" ({} {})", r.missing, crate::i18n::t("не нашлось")));
                                    }
                                    crate::app::toast_later(line);
                                }
                                Err(e) => crate::app::toast_later(e),
                            });
                        }
                    }
                });
                kit::row(ui, "Удалить всё скачанное", "Песни останутся в плейлистах и будут играть из интернета", |ui| {
                    if widgets::btn(ui, None, "Удалить", false).clicked() {
                        crate::keep::remove(&lists);
                        self.downloads.clear();
                        crate::app::cache::saved_changed();
                        self.toast("Скачанное удалено");
                    }
                });
            }
        });
    }
}

/// "12 КБ", "3.4 МБ" (formatBytes in the page)
pub(super) fn bytes_text(bytes: u64) -> String {
    if bytes < 1024 {
        return if bytes > 0 { "< 1 КБ".into() } else { "0 КБ".into() };
    }
    if bytes < 1024 * 1024 {
        return format!("{} КБ", (bytes as f64 / 1024.0).round());
    }
    let mb = bytes as f64 / 1024.0 / 1024.0;
    if bytes < 10 * 1024 * 1024 {
        format!("{mb:.1} МБ")
    } else {
        format!("{mb:.0} МБ")
    }
}

/// "12 КБ", "3.4 МБ" (sizeOf in the page)
pub(super) fn size_text(bytes: u64) -> String {
    let kb = bytes as f64 / 1024.0;
    if kb > 1024.0 {
        format!("{:.1} МБ", kb / 1024.0)
    } else {
        format!("{} КБ", kb.round().max(1.0) as u64)
    }
}

pub(super) fn dir_size(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| match e.file_type() {
        Ok(t) if t.is_dir() => dir_size(&e.path()),
        _ => e.metadata().map(|m| m.len()).unwrap_or(0),
    }).sum()).unwrap_or(0)
}
