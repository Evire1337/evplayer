//! Настройки → Диагностика: what the program takes and what to do about it.

use super::*;

impl App {
    /// Диагностика (settings/DiagnosticsTab.tsx): what the program takes right now and what to
    /// do about it. Measures only while this tab is open.
    pub(super) fn settings_diagnostics(&mut self, ui: &mut Ui) {
        kit::tab_header(ui, ic::CHART, 200.0, "Диагностика", "Сколько памяти и процессора берёт приложение, что из этого стоит дороже всего и что с этим сделать. Замеры идут только пока открыт этот раздел.");
        kit::gap(ui);
        let probe = self.pages.probe.get_or_insert_with(crate::diagnostics::Probe::new);
        probe.tick(std::time::Duration::from_secs(2));
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
        let sample = probe.last.clone().unwrap_or_default();
        let settings = state::get().settings();
        let fx = state::get().effects.read().unwrap().clone();
        let (eq_on, normalize) = {
            let eq = state::get().eq.read().unwrap();
            (eq.enabled, eq.normalize)
        };
        let sound_processing = eq_on || normalize || fx.reverb || (fx.speed - 1.0).abs() > 0.001 || fx.pitch.abs() > 0.001 || settings.crossfade > 0.0;
        let mut stored: Vec<(String, usize)> = state::get().kv.snapshot().into_iter().map(|(k, v)| (k, v.len())).collect();
        stored.sort_by(|a, b| b.1.cmp(&a.1));
        let advice = crate::diagnostics::advise(&sample, &crate::diagnostics::Knobs { memory_saver: settings.memory_saver, overlay_enabled: settings.overlay_enabled, sound_processing }, &stored);
        let lib = state::get().library.read().unwrap();
        let counts = (lib.likes.len(), lib.playlists.len(), lib.playlists.iter().map(|p| p.items.len()).sum::<usize>());
        drop(lib);
        let history = state::get().history.lock().unwrap().entries.len();
        let queue = self.view.queue.len();
        let offline = self.saved_now().ids.len();
        let ready = probe_ready(&sample);
        let report = {
            let mut lines = vec![
                format!("EvPlayer (нативная версия {}) — диагностика, {}", env!("CARGO_PKG_VERSION"), chrono::Local::now().format("%d.%m.%Y %H:%M:%S")),
                format!("Память: своя {:.1} МБ, в оперативной {:.1} МБ; потоков {}", sample.private_mb, sample.working_mb, sample.threads),
                format!("Процессор: {:.1}%; кадров в секунду {:.1}; звук {:.2}% ядра; отрисовка: {}", sample.cpu, sample.fps, sample.sound, crate::app::renderer_name()),
                format!("Обложек в памяти: {}; звуковая карта: {}", self.images.count(), self.player.device()),
                format!("Данные: лайков {}, плейлистов {} ({} треков), история {}, очередь {}, офлайн {}", counts.0, counts.1, counts.2, history, queue, offline),
                format!("Хранилище: {}", stored.iter().take(8).map(|(k, b)| format!("{k} {}", crate::diagnostics::mb(*b as f64))).collect::<Vec<_>>().join(", ")),
            ];
            lines.push(format!("Советы: {}", if advice.is_empty() { "нет".to_string() } else { advice.iter().map(|a| a.title).collect::<Vec<_>>().join(", ") }));
            lines.join("\n")
        };
        let mut copy = false;
        let mut actions = |ui: &mut Ui| {
            if kit::btn_if(ui, ready, None, "Скопировать отчёт", false).clicked() {
                copy = true;
            }
        };
        let device = self.player.device();
        let covers = self.images.count();
        let first_frame = self.first_frame;
        kit::card(ui, "Сейчас", "", Some(&mut actions), |ui| {
            if !ready {
                kit::note(ui, "Замеряю…");
                return;
            }
            kit::value_row(ui, "Память всего", "1 процесс приложения, как «Память» в диспетчере задач", &crate::diagnostics::mb(sample.private_mb * 1024.0 * 1024.0));
            kit::value_row(ui, "Процессор", "Доля всего процессора, как в диспетчере задач", &format!("{:.1}%", sample.cpu));
            kit::value_row(ui, "В оперативной памяти", &format!("{} {}", crate::i18n::t("С общими библиотеками Windows; потоков:"), sample.threads), &crate::diagnostics::mb(sample.working_mb * 1024.0 * 1024.0));
            kit::value_row(ui, "Отрисовка", &format!("{}: {}", crate::i18n::t("Окно рисуется только когда что-то меняется"), crate::app::renderer_name()), &format!("{:.0} {}", sample.fps, crate::i18n::t("кадр/с")));
            kit::value_row(ui, "Обработка звука", &format!("{} · {}", crate::i18n::t("Эквалайзер, эффекты, кроссфейд"), if device.is_empty() { crate::i18n::t("звуковая карта не открыта") } else { device.clone() }), &if sound_processing { format!("{} · {:.2}% {}", crate::i18n::t("включена"), sample.sound, crate::i18n::t("ядра")) } else { crate::i18n::t("выключена") });
            kit::value_row(ui, "Обложек в памяти", "Картинки, которые сейчас на видеокарте", &covers.to_string());
            if let Some(t) = first_frame {
                kit::value_row(ui, "Первый кадр", "С запуска программы до первого нарисованного окна", &format!("{} мс", t.as_millis()));
            }
        });
        if copy {
            ui.ctx().copy_text(report);
            self.toast("Отчёт скопирован: его можно прислать разработчику");
        }
        let mut fix: Option<&str> = None;
        kit::card(ui, "Советы", "", None, |ui| {
            if ready && advice.is_empty() {
                kit::note(ui, "Всё в порядке: ничего лишнего не тратится.");
            }
            for a in &advice {
                let (tone, tag) = match a.level {
                    0 => (Tone::Warn, "важно"),
                    1 => (Tone::Info, "стоит"),
                    _ => (Tone::Off, "к сведению"),
                };
                let icon = move |ui: &mut Ui, r: Rect| {
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.left(), r.top() + 4.0), vec2(120.0, 24.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    kit::pill(&mut c, tone, tag);
                };
                let id = a.id;
                kit::row_full(ui, Some(&icon), a.title, &a.detail, false, false, |ui| match id {
                    "memory" => {
                        if widgets::btn(ui, None, "Включить экономию памяти", true).clicked() {
                            fix = Some("memory");
                        }
                    }
                    "overlay" => {
                        if widgets::btn(ui, None, "Выключить мини-плеер", true).clicked() {
                            fix = Some("overlay");
                        }
                    }
                    _ => {}
                });
            }
        });
        match fix {
            Some("memory") => set_settings(|s| s.memory_saver = true),
            Some("overlay") => set_settings(|s| s.overlay_enabled = false),
            _ => {}
        }
        if ready {
            kit::card(ui, "Данные", "", None, |ui| {
                kit::value_row(ui, "Библиотека", &format!("{} {}, {} {}", counts.1, crate::i18n::t("плейлистов"), crate::i18n::tracks(counts.2), crate::i18n::t("в них")), &format!("{} {}", counts.0, crate::i18n::t("лайков")));
                kit::value_row(ui, "История и очередь", &format!("{} {offline}", crate::i18n::t("Офлайн:")), &format!("{history} / {queue}"));
                for (k, b) in stored.iter().take(5) {
                    kit::value_row(ui, k, "Хранится на этом устройстве", &crate::diagnostics::mb(*b as f64));
                }
            });
        }
    }
}

/// the first reading is in
pub(super) fn probe_ready(s: &crate::diagnostics::Sample) -> bool {
    s.private_mb > 0.0 || s.working_mb > 0.0
}
