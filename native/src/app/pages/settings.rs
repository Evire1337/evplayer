//! Настройки, tab for tab as src/pages/SettingsPage.tsx and settings/* have them: the same
//! groups and tabs, the same cards, rows, hints and controls (kit.rs draws them the way the
//! page's CSS does).

mod about;
mod data;
mod diagnostics;
mod discord;
mod keys;
mod overlay;

use data::{bytes_text, dir_size};

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Stroke, Ui};

use super::kit::{self, Tone};
use crate::app::App;
use crate::state;
use crate::store::state::{Language, LyricsSize, OverlayCorner, SearchSource, StatusShows};
use crate::ui::theme::{self, ic, GROUND, INK};
use crate::ui::widgets;

/// the page's own width (.page max-width 1240, padding 8 each side)
const PAGE_W: f32 = 1224.0;
/// .settings-layout: the tabs' column and the gap after it
const NAV_W: f32 = 240.0;
const NAV_GAP: f32 = 22.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Playback,
    Sound,
    Services,
    Appearance,
    Keys,
    Overlay,
    Discord,
    Data,
    Diagnostics,
    About,
}

const TABS: [(Tab, &str, &str, &str); 10] = [
    (Tab::Playback, ic::PLAY_CIRCLE, "Воспроизведение", "Музыка"),
    (Tab::Sound, ic::EQ, "Звук и эквалайзер", "Музыка"),
    (Tab::Services, ic::PLUG, "Сервисы и импорт", "Музыка"),
    (Tab::Appearance, "@palette", "Внешний вид", "Приложение"),
    (Tab::Keys, ic::KEYBOARD, "Клавиши", "Приложение"),
    (Tab::Overlay, ic::MINI, "Мини-плеер", "Приложение"),
    (Tab::Discord, ic::DISCORD, "Discord", "Приложение"),
    (Tab::Data, ic::DATABASE, "Данные и копия", "Прочее"),
    (Tab::Diagnostics, ic::CHART, "Диагностика", "Прочее"),
    (Tab::About, ic::INFO, "О программе", "Прочее"),
];

/// the place of a tab by its old number ("settings:N" in the snapshot tool and links)
fn tab_at(i: usize) -> Tab {
    TABS.get(i).map(|t| t.0).unwrap_or(Tab::Playback)
}

fn set_settings(f: impl FnOnce(&mut crate::store::state::Settings)) {
    state::get().set_settings(f);
}

impl App {
    pub fn settings(&mut self, ui: &mut Ui) {
        self.page_title(ui, "Настройки");
        let avail = ui.available_rect_before_wrap();
        let width = avail.width().min(PAGE_W);
        let dev_tools = state::get().settings.read().unwrap().dev_tools;
        let mut tab = tab_at(self.pages.settings_tab);
        if tab == Tab::Diagnostics && !dev_tools {
            tab = Tab::Playback;
            self.pages.settings_tab = 0;
        }
        // .settings-tabs: glass, rounded 24, padding 12; groups 14 apart
        let nav_rect = Rect::from_min_size(avail.min, vec2(NAV_W, avail.height()));
        let mut nav = ui.new_child(egui::UiBuilder::new().max_rect(nav_rect.shrink(12.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        let bg = nav.painter().add(egui::Shape::Noop);
        nav.spacing_mut().item_spacing.y = 2.0;
        let mut last_group = "";
        for (i, (id, icon, label, group)) in TABS.iter().enumerate() {
            if *id == Tab::Diagnostics && !dev_tools {
                continue;
            }
            if *group != last_group {
                if !last_group.is_empty() {
                    nav.add_space(12.0);
                }
                last_group = group;
                let job = egui::text::LayoutJob::single_section(crate::i18n::t(group).to_uppercase(), egui::TextFormat { font_id: theme::heavy(11.0), color: theme::ink3(), extra_letter_spacing: 0.88, ..Default::default() });
                let g = nav.painter().layout_job(job);
                let (r, _) = nav.allocate_exact_size(vec2(NAV_W - 24.0, g.size().y + 8.0), egui::Sense::hover());
                nav.painter().galley(pos2(r.left() + 12.0, r.top() + 2.0), g, theme::ink3());
            }
            let (rect, r) = nav.allocate_exact_size(vec2(NAV_W - 24.0, 38.0), egui::Sense::click());
            let on = tab == *id;
            let (fill, fg) = if on {
                (INK, GROUND)
            } else if r.hovered() {
                (theme::hover(), INK)
            } else {
                (Color32::TRANSPARENT, theme::ink2())
            };
            nav.painter().rect_filled(rect, 13, fill);
            let icon_color = if on { fg } else { fg.gamma_multiply(0.8) };
            crate::ui::icons::paint(nav.painter(), icon.trim_start_matches('@'), Rect::from_center_size(pos2(rect.left() + 12.0 + 8.5, rect.center().y), vec2(17.0, 17.0)), icon_color);
            nav.painter().text(pos2(rect.left() + 12.0 + 17.0 + 11.0, rect.center().y), Align2::LEFT_CENTER, crate::i18n::t(label), theme::medium(13.5), fg);
            if r.clicked() && !on {
                self.pages.settings_tab = i;
                self.pages.keys_listening = None;
                crate::app::keys::RECORDING.store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let used = nav.min_rect().expand(12.0);
        let nav_bg = Rect::from_min_size(nav_rect.min, vec2(NAV_W, used.height()));
        nav.painter().set(bg, egui::Shape::rect_filled(nav_bg, 24, theme::glass()));
        let body = Rect::from_min_max(pos2(avail.left() + NAV_W + NAV_GAP, avail.top()), pos2(avail.left() + width, avail.bottom()));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        egui::ScrollArea::vertical().id_salt(("settings", self.pages.settings_tab)).auto_shrink([false, false]).show(&mut bui, |ui| {
            ui.set_width(ui.available_width() - 10.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            match tab {
                Tab::Playback => self.settings_playback(ui),
                Tab::Sound => self.settings_sound(ui),
                Tab::Services => self.settings_services(ui),
                Tab::Appearance => self.settings_look(ui),
                Tab::Keys => self.settings_keys(ui),
                Tab::Overlay => self.settings_overlay(ui),
                Tab::Discord => self.settings_discord(ui),
                Tab::Data => self.settings_data(ui),
                Tab::Diagnostics => self.settings_diagnostics(ui),
                Tab::About => self.settings_about(ui),
            }
            ui.add_space(24.0);
        });
    }

    fn settings_playback(&mut self, ui: &mut Ui) {
        kit::tab_header(ui, ic::PLAY_CIRCLE, 160.0, "Воспроизведение", "Что происходит, когда музыка заканчивается, запускается или меняется устройство.");
        kit::gap(ui);
        kit::card(ui, "Очередь", "", None, |ui| {
            kit::setting(ui, "Автовоспроизведение", "Когда очередь закончится, продолжить похожими треками", |s| s.autoplay, |s, v| s.autoplay = v);
            let fade = state::get().settings.read().unwrap().crossfade.round();
            let hint = if fade > 0.0 { format!("{} {fade} {}", crate::i18n::t("Следующий трек вступает за"), crate::i18n::t("с до конца текущего")) } else { crate::i18n::t("Выключен: следующий трек готовится заранее и начинается сразу, без паузы") };
            kit::row(ui, "Плавный переход", &hint, |ui| {
                let label = if fade > 0.0 { format!("{fade} с") } else { crate::i18n::t("выкл") };
                ui.add_sized(vec2(64.0, 20.0), egui::Label::new(egui::RichText::new(label).font(theme::body(12.5)).color(theme::ink3())));
                if let Some(v) = kit::dial(ui, 160.0, fade, 0.0, 12.0, 1.0) {
                    set_settings(|s| s.crossfade = v);
                }
            });
            kit::setting(ui, "Продолжать с места", "При запуске вернуть очередь и позицию — останется только нажать «Играть»", |s| s.resume_on_start, |s, v| s.resume_on_start = v);
            kit::setting(ui, "Запуск двойным кликом", "Одиночный клик по треку только выделяет его — удобно, если часто промахиваетесь", |s| s.double_click_to_play, |s, v| s.double_click_to_play = v);
        });
        kit::card(ui, "Устройства", "", None, |ui| {
            kit::setting(ui, "Пауза при отключении наушников", "Если пропадёт устройство вывода, музыка остановится, а не заиграет из колонок", |s| s.pause_on_device_change, |s, v| s.pause_on_device_change = v);
        });
        kit::card(ui, "Поиск и тексты", "", None, |ui| {
            let src = state::get().settings.read().unwrap().default_search_source;
            let sel = match src {
                SearchSource::All => 0,
                SearchSource::Soundcloud => 1,
                SearchSource::Youtube => 2,
            };
            kit::row(ui, "Где искать по умолчанию", "", |ui| {
                if let Some(i) = kit::segmented(ui, &["Везде", "SoundCloud", "YouTube"], sel) {
                    set_settings(|s| s.default_search_source = [SearchSource::All, SearchSource::Soundcloud, SearchSource::Youtube][i]);
                }
            });
            kit::setting(ui, "Запасные тексты", "Если в LRCLIB нет текста, взять обычный (без синхронизации) с genius.com, а если и там нет — с lyrics.ovh", |s| s.genius_fallback, |s, v| s.genius_fallback = v);
        });
        kit::card(ui, "Окно", "", None, |ui| {
            kit::setting(ui, "Закрытие прячет в трей", "Крестик убирает окно к часам, музыка продолжает играть. Выйти — через меню значка", |s| s.close_to_tray, |s, v| s.close_to_tray = v);
            kit::setting(ui, "Сворачивать в трей", "Свёрнутое окно не занимает место на панели задач", |s| s.minimize_to_tray, |s, v| s.minimize_to_tray = v);
        });
    }

    fn settings_sound(&mut self, ui: &mut Ui) {
        kit::tab_header(ui, ic::EQ, 140.0, "Звук и эквалайзер", "Подстройте звучание под наушники и вкус. Скорость, тон и реверберация — в кнопке «Звук» у плеера.");
        kit::gap(ui);
        kit::card(ui, "", "", None, |ui| self.equalizer_ui(ui));
    }

    fn settings_look(&mut self, ui: &mut Ui) {
        kit::tab_header(ui, "@palette", 300.0, "Внешний вид", "Фон, свечение и текст песен.");
        kit::gap(ui);
        kit::card(ui, "Язык", "", None, |ui| {
            let lang = state::get().settings.read().unwrap().language;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let english = crate::i18n::is_english();
                for (l, label, eng, flag) in [(Language::Auto, "Как в системе", "Same as the system", "auto"), (Language::Ru, "Русский", "Russian", "ru"), (Language::En, "English", "English", "gb")] {
                    // the names stay as they are: each language is named in its own words
                    let text = if l == Language::Auto && english { eng.to_string() } else if l == Language::Auto { label.to_string() } else { label.to_string() };
                    let _ = eng;
                    let paint = move |ui: &Ui, r: Rect| paint_flag(ui, r, flag);
                    if kit::chip_sized(ui, &text, lang == l, 36.0, Some(&paint)).clicked() {
                        set_settings(|s| s.language = l);
                        crate::app::apply_language(&state::get().settings());
                    }
                }
            });
        });
        kit::card(ui, "Экономия ресурсов", "", None, |ui| {
            kit::setting(ui, "Режим экономии памяти", "Без живого фона, свечения, размытия и анимаций; спрятанное окно освобождает память через 4 секунды. Поиск, плейлисты, музыка и мини-плеер работают как обычно", |s| s.memory_saver, |s, v| s.memory_saver = v);
            self.dont_keep(ui);
        });
        kit::card(ui, "Фон и обложка", "", None, |ui| {
            kit::setting(ui, "Живой фон из обложки", "Медленно переливающийся фон в цветах трека. Выключите на слабом компьютере", |s| s.animated_backdrop, |s, v| s.animated_backdrop = v);
            kit::setting(ui, "Панель «Далее»", "Очередь справа на экране «Сейчас играет». Можно скрыть, если не хотите знать, что будет дальше", |s| s.show_queue, |s, v| s.show_queue = v);
            kit::setting(ui, "Свечение обложки", "Мягкий ореол вокруг большой обложки на экране «Сейчас играет»", |s| s.cover_glow, |s, v| s.cover_glow = v);
        });
        kit::card(ui, "Текст песни", "", None, |ui| {
            kit::setting(ui, "Размывать дальние строки", "Текущая строка резкая, остальные чуть размыты", |s| s.lyrics_blur, |s, v| s.lyrics_blur = v);
            let size = state::get().settings.read().unwrap().lyrics_size;
            let sel = match size {
                LyricsSize::S => 0,
                LyricsSize::M => 1,
                LyricsSize::L => 2,
            };
            kit::row(ui, "Размер текста", "", |ui| {
                if let Some(i) = kit::segmented(ui, &["Меньше", "Обычный", "Крупнее"], sel) {
                    set_settings(|s| s.lyrics_size = [LyricsSize::S, LyricsSize::M, LyricsSize::L][i]);
                }
            });
        });
        kit::note(ui, "Анимации и фон сами останавливаются, когда окно свёрнуто или спрятано в трей.");
    }

    /// "Не сохранять": what EvPlayer should not remember, each with what it takes now
    fn dont_keep(&mut self, ui: &mut Ui) {
        let stale = self.pages.dont_keep.as_ref().is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(5));
        if stale {
            let kv = &state::get().kv;
            let cache = crate::app::cache_dir();
            let covers = dir_size(&cache.join("covers"));
            let service = dir_size(&cache).saturating_sub(covers);
            let sizes = [covers, service, kv.size("evplayer.loudness.v1") as u64, crate::stats::bytes() as u64, kv.size(crate::state::HISTORY) as u64];
            self.pages.dont_keep = Some((std::time::Instant::now(), sizes));
        }
        let sizes = self.pages.dont_keep.as_ref().map(|d| d.1).unwrap_or_default();
        ui.add_space(6.0);
        ui.painter().hline(ui.available_rect_before_wrap().x_range(), ui.cursor().top(), Stroke::new(1.0, theme::edge()));
        ui.add_space(8.0);
        kit::eyebrow(ui, "Не сохранять");
        ui.add_space(4.0);
        let s = state::get().settings();
        let items: [(&str, &str, bool, fn(&mut crate::store::state::Settings, bool)); 5] = [
            ("Обложки и картинки", "Не копятся на диске — скачиваются заново. Включается полностью после перезапуска", s.no_cache, |s, v| s.no_cache = v),
            ("Ответы сервисов", "Рекомендации, похожие треки и тексты песен ищутся каждый раз заново", s.no_service_cache, |s, v| s.no_service_cache = v),
            ("Громкость треков", "«Выравнивать громкость» не запоминает, насколько громкий каждый трек", s.no_loudness_memory, |s, v| s.no_loudness_memory = v),
            ("Статистика", "Топы, графики и умные плейлисты перестают пополняться", s.no_stats, |s, v| s.no_stats = v),
            ("История", "«Недавно слушали» на главной больше не пополняется", s.no_history, |s, v| s.no_history = v),
        ];
        for (i, (title, hint, on, set)) in items.into_iter().enumerate() {
            if let Some(v) = kit::check_row(ui, title, hint, on, &bytes_text(sizes[i])) {
                set_settings(|s| set(s, v));
            }
        }
    }
}

/// the flags of the language chips (src/ui/components/Flag.tsx), 18 by 13
fn paint_flag(ui: &Ui, r: Rect, code: &str) {
    let f = Rect::from_center_size(r.center(), vec2(18.0, 13.0));
    let p = ui.painter();
    let sx = f.width() / 24.0;
    let sy = f.height() / 17.0;
    let at = |x: f32, y: f32| pos2(f.left() + x * sx, f.top() + y * sy);
    match code {
        "ru" => {
            p.rect_filled(f, 2, Color32::from_rgb(0xd5, 0x2b, 0x1e));
            p.rect_filled(Rect::from_min_max(f.min, pos2(f.right(), f.top() + 11.4 * sy)), CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, Color32::from_rgb(0x1c, 0x57, 0xa5));
            p.rect_filled(Rect::from_min_max(f.min, pos2(f.right(), f.top() + 5.7 * sy)), CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, Color32::WHITE);
        }
        "gb" => {
            p.rect_filled(f, 2, Color32::from_rgb(0x1b, 0x3a, 0x7a));
            let clip = p.with_clip_rect(f.shrink(0.5));
            let white = Color32::WHITE;
            let red = Color32::from_rgb(0xcf, 0x14, 0x2b);
            for (w, c) in [(3.4, white), (1.2, red)] {
                clip.line_segment([at(0.0, 0.0), at(24.0, 17.0)], Stroke::new(w * sx, c));
                clip.line_segment([at(24.0, 0.0), at(0.0, 17.0)], Stroke::new(w * sx, c));
            }
            for (w, c) in [(5.6, white), (3.2, red)] {
                clip.line_segment([at(12.0, 0.0), at(12.0, 17.0)], Stroke::new(w * sx, c));
                clip.line_segment([at(0.0, 8.5), at(24.0, 8.5)], Stroke::new(w * sy, c));
            }
        }
        _ => {
            let c = theme::ink2();
            p.rect_stroke(f, 2, Stroke::new(1.0, c), egui::StrokeKind::Inside);
            p.circle_stroke(at(12.0, 8.5), 4.2 * sx, Stroke::new(0.9, c));
            p.line_segment([at(7.8, 8.5), at(16.2, 8.5)], Stroke::new(0.8, c));
            p.line_segment([at(12.0, 4.3), at(12.0, 12.7)], Stroke::new(0.8, c));
        }
    }
}
