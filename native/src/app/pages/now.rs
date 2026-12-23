//! Сейчас играет: the big cover and the controls, the lyrics line by line, and "Далее"
//! (the queue) at the side (src/pages/NowPlayingPage.tsx).

use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Ui};

use super::Loaded;
use crate::app::App;
use crate::player::Status;
use crate::services::lyrics::{self, Lyrics};
use crate::state;
use crate::ui::images::artwork_of;
use crate::ui::theme::{self, ic, ACCENT, INK};
use crate::ui::widgets;

/// a line shows a moment before it is sung, so it is read as the singer starts it
const LEAD_MS: f64 = 120.0;
/// after scrolling the lyrics by hand, they follow the song again this much later
const HAND_SCROLL_PAUSE: std::time::Duration = std::time::Duration::from_secs(4);
/// a press of "−" or "+" moves the text this much; the most it can be moved
const OFFSET_STEP_MS: f64 = 250.0;
const MAX_OFFSET_MS: f64 = 10_000.0;
/// the shifts of this many songs are remembered
const REMEMBERED: usize = 300;
/// the shifts as src/ui/lyricsTiming.ts keeps them: per song, + shows the text earlier
const OFFSETS_KEY: &str = "evplayer.lyricsOffset.v1";

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct LyricsOffsets {
    #[serde(rename = "byTrack", default)]
    by_track: serde_json::Map<String, serde_json::Value>,
}

/// the shift of a song's lyrics, ms (asked for every frame: the last answer is remembered)
fn lyrics_offset(id: &str) -> f64 {
    OFFSET.with(|o| {
        let mut o = o.borrow_mut();
        match o.as_ref() {
            Some((known, ms)) if known == id => *ms,
            _ => {
                let ms = crate::store::kv::read_state::<LyricsOffsets>(&state::get().kv, OFFSETS_KEY).and_then(|o| o.by_track.get(id).and_then(serde_json::Value::as_f64)).unwrap_or(0.0);
                *o = Some((id.to_string(), ms));
                ms
            }
        }
    })
}

/// where the lines of a song's lyrics were laid out in the last frame, and how far that text
/// scrolls: what the glide to the line being sung goes by
#[derive(Default)]
pub struct LaidLyrics {
    track: String,
    /// top (from the start of the text) and height
    lines: Vec<(f32, f32)>,
    max_scroll: f32,
}

/// When to look at the text again: half of what is left to the next line, so a song played
/// faster is not late for it, and the closer it is the more exactly it is met
fn until_line(left_ms: Option<f64>) -> std::time::Duration {
    std::time::Duration::from_millis((left_ms.unwrap_or(2000.0) / 2.0).clamp(20.0, 1000.0) as u64)
}

/// One step of the glide that brings the line being sung to the middle: where the text is
/// scrolled now, and whether another step follows. The text cannot scroll past its ends, so
/// neither does the target: the last lines stay below or above the middle and the glide still
/// comes to rest (chasing a place it can never reach kept the window drawing without end).
fn glide(now: f32, target: f32, max_scroll: f32, dt: f32, at_once: bool) -> (f32, bool) {
    let target = target.min(max_scroll).max(0.0);
    // 22 % of the way per sixtieth of a second, however often the monitor draws
    let next = now + (target - now) * (1.0 - 0.78f32.powf(dt * 60.0));
    if at_once || (target - next).abs() <= 0.5 { (target, false) } else { (next, true) }
}

/// "+0,25 с", "−1,5 с"
fn shift_text(ms: f64) -> String {
    let mut v = format!("{:.2}", (ms / 1000.0).abs());
    if v.ends_with('0') {
        v.pop();
    }
    let sign = if ms > 0.0 { "+" } else if ms < 0.0 { "−" } else { "" };
    let sep = if crate::i18n::is_english() { "." } else { "," };
    format!("{sign}{} {}", v.replace('.', sep), crate::i18n::t("с"))
}

thread_local! {
    static LYRICS: std::cell::RefCell<Loaded<Result<Option<Arc<Lyrics>>, String>>> = std::cell::RefCell::new(Loaded::default());
    /// the shift of the song asked about last
    static OFFSET: std::cell::RefCell<Option<(String, f64)>> = const { std::cell::RefCell::new(None) };
}

/// the page was opened: a text that could not be loaded is looked for again
pub fn retry_lyrics() {
    LYRICS.with(|l| l.borrow_mut().retry_if(std::time::Duration::ZERO, |r| r.is_err()));
}

fn find_lyrics(t: &crate::model::Track) -> Result<Option<Arc<Lyrics>>, String> {
    lyrics::find(t).map(|l| l.map(Arc::new))
}

impl App {
    pub fn now_playing(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let show_queue = self.pages.show_queue.unwrap_or_else(|| state::get().settings.read().unwrap().show_queue);
        let queue_w = if show_queue { 300.0 } else { 0.0 };
        let left_w = (full.width() * 0.34).clamp(300.0, 420.0);
        let left = Rect::from_min_size(full.min + vec2(28.0, 10.0), vec2(left_w, full.height() - 10.0));
        let queue = Rect::from_min_max(pos2(full.right() - queue_w, full.top() + 6.0), full.max);
        let middle = Rect::from_min_max(pos2(left.right() + 30.0, full.top()), pos2(queue.left() - 20.0, full.bottom()));
        let v = self.view.clone();
        let cur = v.current().cloned();

        // the cover and the controls
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Min)));
        let art = (left_w - 20.0).min(full.height() - 330.0).max(160.0);
        let src = cur.as_ref().and_then(artwork_of);
        lui.add_space(16.0);
        widgets::cover(&mut lui, &mut self.images, src.as_deref(), art, 26);
        lui.add_space(18.0);
        let (title, sub) = match &cur {
            Some(t) => (t.title.clone(), t.artist_line()),
            None => (crate::i18n::t("Ничего не играет"), crate::i18n::t("Выберите песню на главной или в поиске")),
        };
        // .now-title: 28 px, 800; .now-artist: 16 px
        // the version labels ("ремикс", "speed up") after the name, when it is not the original
        let pills = if cur.is_some() { widgets::version_pills_width(&lui, &title) } else { 0.0 };
        let g = widgets::clipped(&lui, &title, theme::heavy(28.0), INK, (art - pills).max(80.0));
        let title_w = g.size().x;
        let (r, _) = lui.allocate_exact_size(vec2(art, 34.0), Sense::hover());
        lui.painter().galley(r.min, g, INK);
        if pills > 0.0 {
            widgets::version_pills(&lui, &title, egui::pos2(r.left() + title_w + 10.0, r.center().y), art - title_w - 10.0);
        }
        let artist_resp = lui.add(egui::Label::new(egui::RichText::new(&sub).font(theme::body(16.0)).color(theme::ink2())).sense(Sense::click()).truncate());
        if let Some(a) = cur.as_ref().and_then(|t| t.artists.first()) {
            if artist_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.go(crate::app::Page::Artist(super::artist::artist_page_id(a)));
            }
        }
        // where the song is from, the copy playing instead, and what the sound is (.now-source:
        // "SoundCloud · играет копия с YouTube · opus 160 кбит/с")
        if v.status == Status::Error {
            if let Some(e) = &v.error {
                lui.label(egui::RichText::new(e).font(theme::body(12.5)).color(theme::DANGER));
            }
        } else if let Some(t) = &cur {
            let mut line = crate::i18n::t(match t.source {
                crate::model::Source::Soundcloud => "SoundCloud",
                crate::model::Source::Youtube => "YouTube Music",
                crate::model::Source::Local => "Мои файлы",
            });
            match v.route {
                Some(crate::model::Source::Soundcloud) => line.push_str(&format!(" · {}", crate::i18n::t("играет копия с SoundCloud"))),
                Some(crate::model::Source::Youtube) => line.push_str(&format!(" · {}", crate::i18n::t("играет копия с YouTube"))),
                _ => {}
            }
            if let Some(q) = &v.quality {
                line.push_str(&format!(" · {}", crate::i18n::t(q)));
            }
            let r = lui.label(egui::RichText::new(line).font(theme::body(12.5)).color(theme::ink3()));
            // which recording plays in its place: to tell a wrong copy at once
            if let Some(c) = &v.copy {
                r.on_hover_text(format!("{}: {} — {} ({})", crate::i18n::t("Играет"), c.artist_line(), c.title, widgets::time(c.duration_ms)));
            }
        }
        // a session on: who listens along
        lui.scope(|ui| {
            ui.set_width(art);
            self.jam_banner(ui);
        });
        lui.add_space(10.0);
        // the big progress (7 px), the times under it
        if let Some(f) = widgets::seek_bar_sized(&mut lui, art, (v.position_ms / v.duration_ms.max(1.0)) as f32, v.buffered, 7.0) {
            self.player.seek(f as f64 * v.duration_ms);
        }
        lui.horizontal(|ui| {
            ui.set_width(art);
            ui.label(egui::RichText::new(widgets::time(v.position_ms)).font(theme::body(11.5)).color(theme::ink3()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(format!("-{}", widgets::time((v.duration_ms - v.position_ms).max(0.0)))).font(theme::body(11.5)).color(theme::ink3()));
            });
        });
        lui.add_space(10.0);
        // the transport across the column (.transport.is-big: 46, 58, 78, space between)
        let (row, _) = lui.allocate_exact_size(vec2(art, 78.0), Sense::hover());
        let used = 46.0 * 2.0 + 58.0 * 2.0 + 78.0;
        let gap = ((art - used) / 4.0).max(4.0);
        let mut tui = lui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
        tui.spacing_mut().item_spacing.x = gap;
        self.transport(&mut tui, 46.0, 58.0, 78.0);
        lui.add_space(12.0);
        // .now-tools: the like, "Слушать вместе", the sound panel, the volume, "Далее"; 40 px
        // buttons 4 apart, centred under the transport
        let (row, _) = lui.allocate_exact_size(vec2(art, 40.0), Sense::hover());
        let n = if cur.is_some() { 5.0 } else { 4.0 };
        let tools_w = n * 40.0 + (n - 1.0) * 4.0;
        let tools = Rect::from_center_size(row.center(), vec2(tools_w, 40.0));
        let mut oui = lui.new_child(egui::UiBuilder::new().max_rect(tools).layout(egui::Layout::left_to_right(egui::Align::Center)));
        oui.spacing_mut().item_spacing.x = 4.0;
        if let Some(t) = &cur {
            let liked = self.is_liked(&t.id);
            if widgets::tool_button(&mut oui, if liked { ic::HEART_FILL } else { ic::HEART }, liked, if liked { "Убрать из понравившихся" } else { "Нравится" }).clicked() {
                let t = t.clone();
                self.toggle_like(&t);
            }
        }
        // the three of the player bar, in its order (it lays them out right to left)
        let three = 3.0 * 40.0 + 2.0 * 4.0;
        let (slot, _) = oui.allocate_exact_size(vec2(three, 40.0), Sense::hover());
        let mut pui = oui.new_child(egui::UiBuilder::new().max_rect(slot).layout(egui::Layout::right_to_left(egui::Align::Center)));
        pui.spacing_mut().item_spacing.x = 4.0;
        self.player_tools(&mut pui);
        if widgets::tool_button(&mut oui, ic::QUEUE, show_queue, if show_queue { "Скрыть «Далее»" } else { "Показать «Далее»" }).clicked() {
            self.pages.show_queue = Some(!show_queue);
            state::get().set_settings(|s| s.show_queue = !show_queue);
        }

        // the lyrics
        let mut mui = ui.new_child(egui::UiBuilder::new().max_rect(middle).layout(egui::Layout::top_down(egui::Align::Min)));
        self.lyrics_view(&mut mui, middle, cur.as_ref());

        // the queue
        if show_queue {
            self.queue_panel(ui, queue);
        }
    }

    /// Lyrics.tsx: the lines light up as they are sung and the current one is kept in the
    /// middle; a click jumps there. Scrolled by hand, the text stays where it was put for a few
    /// seconds, then glides back to the line being sung. The text can be shifted for a slightly
    /// different version of the song.
    fn lyrics_view(&mut self, ui: &mut Ui, rect: Rect, cur: Option<&crate::model::Track>) {
        let empty = |ui: &mut Ui, text: &str| {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, crate::i18n::t(text), theme::body(15.0), theme::ink3());
        };
        let Some(track) = cur.cloned() else {
            empty(ui, "Включите трек, и здесь появится его текст.");
            return;
        };
        let key = track.id.clone();
        let t2 = track.clone();
        let found = LYRICS.with(|l| l.borrow_mut().get(&key, move || find_lyrics(&t2)).cloned());
        let Some(found) = found else {
            empty(ui, "Ищем текст…");
            return;
        };
        let lyr = match found {
            Ok(Some(l)) => l,
            Ok(None) => return empty(ui, "Текста для этого трека пока нет."),
            Err(_) => return empty(ui, "Не получилось загрузить текст."),
        };
        let (mult, saver) = {
            let s = state::get().settings.read().unwrap();
            (
                match s.lyrics_size {
                    crate::store::state::LyricsSize::S => 0.8,
                    crate::store::state::LyricsSize::M => 1.0,
                    crate::store::state::LyricsSize::L => 1.25,
                },
                s.memory_saver,
            )
        };
        let w = rect.width();
        let synced = lyr.synced;
        // the text grows with the column it gets (.now-lyrics: --lyric-scale 5.4cqi)
        let size = if synced { (w * 0.054).clamp(24.0, 64.0) } else { (w * 0.054 * 0.75).clamp(20.0, 44.0) } * mult;
        let gap = (w * 0.017).clamp(12.0, 26.0);
        let wrap = (w * 0.94).min(size * 20.0);
        let offset = lyrics_offset(&track.id);
        // the sound heard is a little behind the position; a line shows a moment before it is sung
        let pos = self.view.position_ms - self.player.latency_ms() + LEAD_MS + offset;
        let active = if synced { lyrics::active_line(&lyr.lines, pos) } else { None };

        // a turn of the wheel over the text: it stops following the song for a while
        let over = ui.rect_contains_pointer(rect);
        let wheel = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. })));
        if over && wheel {
            self.pages.lyrics_hand = Some(std::time::Instant::now());
        }
        let by_hand = self.pages.lyrics_hand.is_some_and(|t| t.elapsed() < HAND_SCROLL_PAUSE);
        if let Some(t) = self.pages.lyrics_hand.filter(|_| by_hand) {
            ui.ctx().request_repaint_after(HAND_SCROLL_PAUSE.saturating_sub(t.elapsed()) + std::time::Duration::from_millis(20));
        }
        // where the line being sung was laid out last frame: the text glides to centre it.
        // Another song's text starts at its own top
        let laid = std::mem::take(&mut self.pages.lyrics_laid);
        let same_song = laid.track == track.id;
        if !same_song {
            self.pages.lyrics_y = 0.0;
        }
        let mut area = egui::ScrollArea::vertical().id_salt(("lyrics-scroll", &track.id)).auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let mut glided = None;
        if let (false, true, Some((top, h))) = (by_hand, same_song, active.and_then(|a| laid.lines.get(a))) {
            let target = top + h / 2.0 - rect.height() / 2.0;
            let now = self.pages.lyrics_y;
            let far = (target - now).abs() > rect.height() * 3.0;
            let dt = ui.input(|i| i.stable_dt).min(0.1);
            let (next, moving) = glide(now, target, laid.max_scroll, dt, saver || far);
            if moving {
                ui.ctx().request_repaint();
            }
            glided = Some(next);
            area = area.vertical_scroll_offset(next);
        }
        let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let mut seek_to = None;
        let mut positions = Vec::with_capacity(lyr.lines.len());
        let out = area.show(&mut sui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let pad = rect.height() * 0.35;
            let content_top = ui.min_rect().top();
            ui.add_space(pad);
            for (i, line) in lyr.lines.iter().enumerate() {
                if i > 0 {
                    ui.add_space(gap);
                }
                let text = if line.text.trim().is_empty() && synced { "♪".to_string() } else { line.text.clone() };
                let is_active = active == Some(i);
                let fs = if is_active { size * 1.06 } else { size };
                let font = if synced { theme::heavy(fs) } else { theme::heavy(fs) };
                let mut job = egui::text::LayoutJob::single_section(text, egui::TextFormat { font_id: font, color: Color32::PLACEHOLDER, line_height: Some(fs * 1.16), ..Default::default() });
                job.wrap.max_width = if is_active { wrap * 1.06 } else { wrap };
                let g = ui.painter().layout_job(job);
                let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y), if synced { Sense::click() } else { Sense::hover() });
                positions.push((r.top() - content_top, r.height()));
                // .lyric-line colours: sung white, the next ones brighter than the far ones,
                // the sung ones faint; plain text in ink
                let distance = active.map(|a| (i as i64 - a as i64).unsigned_abs()).unwrap_or(3);
                let mut alpha = if !synced {
                    1.0
                } else if is_active {
                    1.0
                } else if active.is_some_and(|a| i < a) {
                    0.28
                } else if distance == 1 {
                    0.55
                } else {
                    0.42
                };
                if synced && !is_active && resp.hovered() {
                    alpha = 0.7;
                }
                // the mask of the page: lines fade out at the top and bottom 18% of the box
                let y = r.center().y;
                let edge = rect.height() * 0.18;
                let fade = ((y - rect.top()) / edge).min((rect.bottom() - y) / edge).clamp(0.0, 1.0);
                let color = Color32::from_rgba_unmultiplied(if is_active { 255 } else { 238 }, if is_active { 255 } else { 247 }, if is_active { 255 } else { 244 }, (alpha * fade * 255.0) as u8);
                ui.painter().galley(r.min, g, color);
                if synced && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    seek_to = Some((line.time_ms - offset).max(0.0));
                }
            }
            ui.add_space(pad);
            ui.label(egui::RichText::new(format!("{} LRCLIB", crate::i18n::t("Текст:"))).font(theme::body(11.5)).color(theme::ink3()));
            ui.add_space(12.0);
        });
        self.pages.lyrics_y = glided.unwrap_or_else(|| out.state.clamped_offset().y);
        self.pages.lyrics_laid = LaidLyrics { track: track.id.clone(), lines: positions, max_scroll: (out.content_size.y - out.inner_rect.height()).max(0.0) };
        if let Some(ms) = seek_to {
            self.player.seek(ms);
            self.pages.lyrics_hand = None;
        }
        // the next line lights up on time, but only while the song goes on
        if synced && self.view.status == Status::Playing {
            let next = lyr.lines.get(active.map_or(0, |a| a + 1)).map(|l| l.time_ms - pos);
            ui.ctx().request_repaint_after(until_line(next));
        }
        // .lyrics-shift: "−", the shift, "+" at the bottom right, on hover or once used
        if synced && (over || offset != 0.0) {
            self.lyrics_shift(ui, rect, &track.id, offset);
        }
    }

    fn lyrics_shift(&mut self, ui: &mut Ui, rect: Rect, id: &str, offset: f64) {
        let value = if offset != 0.0 { format!("{} {}", crate::i18n::t("сдвиг"), shift_text(offset)) } else { crate::i18n::t("синхронно") };
        let g = ui.painter().layout_no_wrap(value, theme::body(12.0), Color32::PLACEHOLDER);
        let w = 3.0 + 28.0 + 2.0 + g.size().x + 20.0 + 2.0 + 28.0 + 3.0;
        let pill = Rect::from_min_size(pos2(rect.right() - 4.0 - w, rect.bottom() - 10.0 - 34.0), vec2(w, 34.0));
        ui.painter().rect(pill, 17, theme::glass_strong(), egui::Stroke::new(1.0, theme::edge()), egui::StrokeKind::Inside);
        let minus = Rect::from_min_size(pill.min + vec2(3.0, 3.0), vec2(28.0, 28.0));
        let mid = Rect::from_min_size(pos2(minus.right() + 2.0, pill.top() + 3.0), vec2(g.size().x + 20.0, 28.0));
        let plus = Rect::from_min_size(pos2(mid.right() + 2.0, pill.top() + 3.0), vec2(28.0, 28.0));
        let mut nudge = 0.0;
        for (r, text, tip, d) in [(minus, "−", "Текст позже", -OFFSET_STEP_MS), (plus, "+", "Текст раньше", OFFSET_STEP_MS)] {
            let resp = ui.interact(r, ui.scope_id().with(("lyrics-shift", text)), Sense::click());
            if resp.hovered() {
                ui.painter().circle_filled(r.center(), 14.0, theme::hover());
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, theme::heavy(17.0), if resp.hovered() { INK } else { theme::ink2() });
            if resp.on_hover_text(crate::i18n::t(tip)).clicked() {
                nudge = d;
            }
        }
        let resp = ui.interact(mid, ui.scope_id().with("lyrics-shift-value"), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(mid, 14, theme::hover());
        }
        let color = if offset != 0.0 { ACCENT } else if resp.hovered() { INK } else { theme::ink3() };
        ui.painter().galley(mid.center() - g.size() / 2.0, g, color);
        let reset = resp.on_hover_text(crate::i18n::t(if offset != 0.0 { "Сбросить сдвиг" } else { "Текст отстаёт или спешит? Сдвиньте его" })).clicked();
        if nudge != 0.0 || reset {
            let mut o: LyricsOffsets = crate::store::kv::read_state(&state::get().kv, OFFSETS_KEY).unwrap_or_default();
            let value = if reset { 0.0 } else { (o.by_track.get(id).and_then(serde_json::Value::as_f64).unwrap_or(0.0) + nudge).clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS) };
            o.by_track.remove(id);
            while o.by_track.len() >= REMEMBERED {
                let Some(k) = o.by_track.keys().next().cloned() else { break };
                o.by_track.remove(&k);
            }
            if value != 0.0 {
                o.by_track.insert(id.to_string(), serde_json::Value::from(value));
            }
            crate::store::kv::write_state(&state::get().kv, OFFSETS_KEY, &o, 0);
            OFFSET.with(|o| *o.borrow_mut() = None);
        }
    }

    /// "Далее" (QueuePanel.tsx): the songs already played above, dimmed, the current one lit, then
    /// up to 60 to come; opened at the current song. A song is pressed to play (the current one
    /// pauses), dragged to a new place, or given its menu. In a session it is "Общая очередь"
    /// with who added what.
    fn queue_panel(&mut self, ui: &mut Ui, rect: Rect) {
        /// what already played stays above, this many at most
        const PLAYED_SHOWN: usize = 30;
        /// .queue-item: 6 + 44 + 6, and 4 between
        const ROW_H: f32 = 56.0;
        const GAP: f32 = 4.0;
        // .queue: rounded 30, padding 20 14 20 20, glass
        ui.painter().rect_filled(rect, CornerRadius::same(30), theme::glass());
        ui.painter().rect_stroke(rect, CornerRadius::same(30), egui::Stroke::new(1.0, theme::edge()), egui::StrokeKind::Inside);
        let inner = Rect::from_min_max(rect.min + vec2(20.0, 20.0), rect.max - vec2(14.0, 20.0));
        let mut q = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        q.spacing_mut().item_spacing.y = 12.0;
        let view = self.view.clone();
        let (queue, index) = (&view.queue, view.index);
        let upcoming = queue.len().saturating_sub(index + 1).min(60);
        let first = index.saturating_sub(PLAYED_SHOWN);
        let end = (index + 61).min(queue.len());
        let autoplay = state::get().settings.read().unwrap().autoplay;
        let added_by = crate::jam::engine::get().map(|j| j.view()).filter(|v| v.status == crate::jam::engine::JamStatus::Live).map(|v| v.added_by);
        // .queue-head: the title, "Очистить" (while songs are to come) and "Скрыть"
        q.horizontal(|ui| {
            ui.label(egui::RichText::new(crate::i18n::t(if added_by.is_some() { "Общая очередь" } else { "Далее" })).font(theme::heavy(17.0)).color(INK));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let link = |ui: &mut Ui, text: &str| {
                    let id = ui.next_auto_id();
                    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
                    ui.add(egui::Label::new(egui::RichText::new(crate::i18n::t(text)).font(theme::body(12.5)).color(if hovered { INK } else { theme::ink3() })).sense(Sense::click())).clicked()
                };
                if link(ui, "Скрыть") {
                    self.pages.show_queue = Some(false);
                    state::get().set_settings(|s| s.show_queue = false);
                }
                if upcoming > 0 && link(ui, "Очистить") {
                    self.player.clear_upcoming();
                }
            });
        });
        if end.saturating_sub(first) <= 1 && upcoming == 0 {
            q.label(egui::RichText::new(crate::i18n::t(if autoplay { "Очередь пуста — после этого трека включатся похожие." } else { "Очередь пуста. Выберите трек на главной или в поиске." })).font(theme::body(12.5)).color(theme::ink3()));
            return;
        }
        // opened at the current song, again whenever another one plays
        let current_id = queue.get(index).map(|t| t.id.clone()).unwrap_or_default();
        let jump = self.pages.queue_at.as_ref() != Some(&(index, current_id.clone()));
        if jump {
            self.pages.queue_at = Some((index, current_id));
        }
        let mut area = egui::ScrollArea::vertical().id_salt("queue").auto_shrink([false, false]);
        if jump {
            area = area.vertical_scroll_offset((index - first) as f32 * (ROW_H + GAP));
        }
        let w = inner.width() - 6.0;
        area.show(&mut q, |ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            for at in first..end {
                let t = &queue[at];
                let (row, r) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click_and_drag());
                let played = at < index;
                let current = at == index;
                // .is-played: 0.42, 0.8 under the pointer
                let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(row));
                if played {
                    cui.multiply_opacity(if r.hovered() { 0.8 } else { 0.42 });
                }
                if current {
                    cui.painter().rect_filled(row, 14, theme::active());
                } else if r.hovered() {
                    cui.painter().rect_filled(row, 14, theme::hover());
                }
                let art = Rect::from_min_size(row.min + vec2(6.0, 6.0), vec2(44.0, 44.0));
                cui.painter().rect_filled(art, 12, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18));
                let src = artwork_of(t);
                if let Some(id) = src.as_deref().and_then(|s| self.images.get(s, 44.0, cui.ctx().pixels_per_point())) {
                    egui::Image::new(egui::load::SizedTexture::new(id, art.size())).corner_radius(12).paint_at(&cui, art);
                }
                let x = art.right() + 12.0;
                let tw = row.right() - 6.0 - x;
                let name_color = if current { ACCENT } else { INK };
                let g = widgets::clipped(&cui, &t.title, theme::medium(14.0), name_color, tw);
                cui.painter().galley(pos2(x, row.center().y - g.size().y - 1.0), g, name_color);
                let mut sub = format!("{} · {}", t.artist_line(), crate::i18n::t(match t.source {
                    crate::model::Source::Soundcloud => "SoundCloud",
                    crate::model::Source::Youtube => "YouTube Music",
                    crate::model::Source::Local => "Мои файлы",
                }));
                if let Some(name) = added_by.as_ref().and_then(|m| m.get(&t.id)) {
                    sub.push_str(&format!(" · {} {name}", crate::i18n::t("от")));
                }
                let g = widgets::clipped(&cui, &sub, theme::body(12.5), theme::ink3(), tw);
                cui.painter().galley(pos2(x, row.center().y + 1.0), g, theme::ink3());
                if r.clicked() {
                    if current {
                        self.player.toggle();
                    } else {
                        self.player.play_index(at);
                    }
                }
                if r.secondary_clicked() {
                    self.menu = Some(crate::app::Menu { track: t.clone(), at: ui.ctx().pointer_latest_pos().unwrap_or(row.center()), playlist_item: None, queue_index: Some(at), sub: false, files_page: false });
                }
                self.pages.reorder_row(ui, "queue", at, &r);
            }
            if upcoming == 0 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(crate::i18n::t(if autoplay { "Дальше включатся похожие треки." } else { "Дальше ничего нет." })).font(theme::body(12.5)).color(theme::ink3()));
                });
            }
        });
        if let Some((from, to)) = self.pages.reorder_end(ui.ctx(), "queue") {
            self.player.move_song(from, to);
        }
    }
}

/// The line being sung now, for the mini player's "Строка текста песни". The lyrics are looked
/// up once per song and shared with this page.
pub fn sung_line(track: &crate::model::Track, pos_ms: f64) -> Option<String> {
    let t = track.clone();
    LYRICS.with(|l| {
        let mut l = l.borrow_mut();
        let lyr = l.get(&track.id, move || find_lyrics(&t))?.as_ref().ok()?.as_ref()?;
        if !lyr.synced {
            return None;
        }
        let i = lyrics::active_line(&lyr.lines, pos_ms + LEAD_MS + lyrics_offset(&track.id))?;
        Some(lyr.lines[i].text.trim().to_string()).filter(|s| !s.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::{glide, until_line};

    #[test]
    fn the_text_wakes_for_the_next_line_and_not_in_between() {
        // a line four seconds away: a handful of looks, the last one within 20 ms of it
        let (mut left, mut looks) = (4000.0, 0);
        while left > 0.0 {
            left -= until_line(Some(left)).as_millis() as f64;
            looks += 1;
        }
        assert!(left > -20.0 && looks <= 12, "{looks} looks, {left} ms");
        assert_eq!(until_line(None).as_millis(), 1000);
    }

    /// how many frames until the glide rests, and where (None: it never does)
    fn rests(from: f32, target: f32, max: f32) -> Option<(usize, f32)> {
        let mut y = from;
        (1..1000).find_map(|n| {
            let (next, moving) = glide(y, target, max, 1.0 / 60.0, false);
            y = next;
            (!moving).then_some((n, y))
        })
    }

    #[test]
    fn the_lyrics_come_to_rest() {
        let (frames, y) = rests(0.0, 400.0, 1000.0).unwrap();
        assert!(frames > 5 && frames < 60, "{frames}");
        assert_eq!(y, 400.0);
        // the last lines: the middle is past the end of the text
        assert_eq!(rests(900.0, 1300.0, 1000.0).unwrap().1, 1000.0);
        // the first ones, and a text shorter than its box
        assert_eq!(rests(300.0, -200.0, 1000.0).unwrap().1, 0.0);
        assert_eq!(rests(0.0, 50.0, 0.0).unwrap(), (1, 0.0));
    }

    #[test]
    fn the_glide_is_as_fast_on_any_monitor() {
        let run = |hz: usize| (0..hz / 10).fold(0.0, |y, _| glide(y, 500.0, 1000.0, 1.0 / hz as f32, false).0);
        assert!((run(60) - run(140)).abs() < 5.0);
        assert_eq!(glide(0.0, 500.0, 1000.0, 0.016, true), (500.0, false));
    }
}
