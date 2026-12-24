//! The menu of a song.

use super::*;

impl App {
    /// The menu of a song (trackMenu.tsx and ContextMenu.tsx): the same entries in the same
    /// order, "Добавить в плейлист" opening its list at the side, kept on screen, scrolling
    /// when longer than 70% of the window. Closes on a press outside, Escape or leaving the window.
    pub fn track_menu(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.menu else { return };
        let track = m.track.clone();
        let at = m.at;
        let item = m.playlist_item.clone();
        let queue_index = m.queue_index;
        let mut sub_open = m.sub;
        let files_page = m.files_page;
        #[derive(Clone, Copy, PartialEq)]
        enum A {
            Next,
            Queue,
            Radio,
            Like,
            AddTo,
            Stats,
            Artist,
            Download,
            Forget,
            Copy,
            Open,
            Reveal,
            Unqueue,
            Unlist,
            Tags,
            Unfile,
        }
        let together = crate::jam::engine::get().is_some_and(|j| j.view().status == crate::jam::engine::JamStatus::Live);
        let liked = self.is_liked(&track.id);
        let mut items: Vec<(&str, String, bool, A)> = vec![
            ("next", crate::i18n::t("Играть следующим"), false, A::Next),
            (if together { "jam" } else { "queue" }, crate::i18n::t(if together { "В общую очередь" } else { "Добавить в очередь" }), false, A::Queue),
            ("radio", crate::i18n::t("Радио по треку"), false, A::Radio),
            (if liked { "heartFill" } else { "heart" }, crate::i18n::t(if liked { "Убрать из понравившихся" } else { "Нравится" }), false, A::Like),
            ("listPlus", crate::i18n::t("Добавить в плейлист"), false, A::AddTo),
            ("chart", crate::i18n::t("Статистика прослушиваний"), false, A::Stats),
        ];
        // the first artist, on a service or by name (artistTarget)
        let artist = track.artists.first().cloned();
        if let Some(a) = &artist {
            items.push(("user", format!("{}: {}", crate::i18n::t("Исполнитель"), a.name), false, A::Artist));
        }
        if track.source != crate::model::Source::Local {
            if self.downloads.is_saved(&track.id) {
                items.push(("trash", crate::i18n::t("Удалить скачанное"), false, A::Forget));
            } else {
                items.push(("download", crate::i18n::t("Скачать для офлайн"), false, A::Download));
            }
        }
        if track.permalink.is_some() {
            items.push(("link", crate::i18n::t("Скопировать ссылку"), false, A::Copy));
            items.push(("disc", crate::i18n::t(if track.source == crate::model::Source::Youtube { "Открыть на YouTube" } else { "Открыть на SoundCloud" }), false, A::Open));
        }
        if track.source == crate::model::Source::Local {
            items.push(("pencil", crate::i18n::t("Изменить теги и обложку"), false, A::Tags));
            items.push(("folder", crate::i18n::t("Показать в папке"), false, A::Reveal));
        }
        if queue_index.is_some() {
            items.push(("trash", crate::i18n::t("Убрать из очереди"), true, A::Unqueue));
        }
        if item.is_some() {
            items.push(("trash", crate::i18n::t("Убрать из этого плейлиста"), true, A::Unlist));
        }
        if files_page && track.source == crate::model::Source::Local {
            items.push(("trash", crate::i18n::t("Убрать из EvPlayer (файл останется)"), true, A::Unfile));
        }
        let lists: Vec<(String, String)> = state::get().library.read().unwrap().playlists.iter().map(|p| (p.id.clone(), p.title.clone())).collect();

        // .menu: 220 to 300 wide, padding 6, rounded 16, entries 13.5 px with 16 px icons
        let screen = ctx.content_rect();
        let width_of = |labels: &mut dyn Iterator<Item = String>, icons: bool, more: bool| -> f32 {
            let widest = ctx.fonts_mut(|f| labels.map(|l| f.layout_no_wrap(l, egui::FontId::new(13.5, theme::medium500()), INK).size().x).fold(0.0, f32::max));
            (widest + 20.0 + if icons { 26.0 } else { 0.0 } + if more { 20.0 } else { 0.0 } + 12.0).clamp(220.0, 300.0)
        };
        let main_w = width_of(&mut items.iter().map(|i| i.1.clone()), true, true);
        let max_h = screen.height() * 0.7;
        let row_h = 36.0;
        let menu_frame = egui::Frame::new()
            .fill(egui::Color32::from_rgba_unmultiplied(6, 18, 20, 235))
            .stroke(egui::Stroke::new(1.0, theme::edge()))
            .corner_radius(16)
            .inner_margin(6)
            .shadow(egui::Shadow { offset: [0, 18], blur: 50, spread: 0, color: egui::Color32::from_black_alpha(128) });
        // one entry; true when pressed; the row's rect comes back for the side list
        let entry = |ui: &mut Ui, icon: Option<&str>, text: &str, danger: bool, open: bool, more: bool, w: f32| -> (bool, bool, Rect) {
            let (rect, r) = ui.allocate_exact_size(vec2(w, row_h), egui::Sense::click());
            if r.hovered() || open {
                ui.painter().rect_filled(rect, 10, theme::hover());
            }
            let color = if danger { theme::DANGER } else { INK };
            let mut x = rect.left() + 10.0;
            if let Some(i) = icon {
                crate::ui::icons::paint(ui.painter(), i, Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0)), if danger { theme::DANGER } else { theme::ink2() });
                x += 26.0;
            }
            let tw = rect.right() - 10.0 - x - if more { 16.0 } else { 0.0 };
            let g = widgets::clipped(ui, text, egui::FontId::new(13.5, theme::medium500()), color, tw);
            ui.painter().galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
            if more {
                ui.painter().text(pos2(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, "›", theme::body(15.0), theme::ink3());
            }
            (r.clicked(), r.hovered(), rect)
        };
        let mut chosen: Option<A> = None;
        let mut add_row: Option<Rect> = None;
        let main = egui::Area::new(egui::Id::unique("track-menu")).order(egui::Order::Foreground).fixed_pos(at).constrain_to(screen.shrink(10.0)).show(ctx, |ui| {
            menu_frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical().id_salt("track-menu-scroll").max_height(max_h).show(ui, |ui| {
                    for (icon, label, danger, a) in &items {
                        let more = *a == A::AddTo;
                        let (pressed, hovered, rect) = entry(ui, Some(icon), label, *danger, more && sub_open, more, main_w - 12.0);
                        if more {
                            add_row = Some(rect);
                            if hovered || pressed {
                                sub_open = true;
                            }
                        } else if hovered {
                            sub_open = false;
                        }
                        if pressed && !more {
                            chosen = Some(*a);
                        }
                    }
                });
            });
        });
        // the playlists at the side of "Добавить в плейлист": right of it, or left when there is no room
        let mut sub_rect = None;
        let mut add_to: Option<Option<(String, String)>> = None;
        if let (true, Some(row)) = (sub_open, add_row) {
            let sub_w = width_of(&mut std::iter::once(crate::i18n::t("Новый плейлист…")).chain(lists.iter().map(|l| l.1.clone())), true, false);
            let x = if row.right() + 4.0 + sub_w <= screen.right() - 10.0 { row.right() + 4.0 } else { (row.left() - 4.0 - sub_w).max(10.0) };
            let r = egui::Area::new(egui::Id::unique("track-menu-sub")).order(egui::Order::Foreground).fixed_pos(pos2(x, row.top() - 6.0)).constrain_to(screen.shrink(10.0)).show(ctx, |ui| {
                menu_frame.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    egui::ScrollArea::vertical().id_salt("track-menu-sub-scroll").max_height(max_h).show(ui, |ui| {
                        if entry(ui, Some("plus"), &crate::i18n::t("Новый плейлист…"), false, false, false, sub_w - 12.0).0 {
                            add_to = Some(None);
                        }
                        for (id, title) in &lists {
                            if entry(ui, None, title, false, false, false, sub_w - 12.0).0 {
                                add_to = Some(Some((id.clone(), title.clone())));
                            }
                        }
                    });
                });
            });
            sub_rect = Some(r.response.rect);
        }
        let mut close = chosen.is_some() || add_to.is_some();
        match add_to {
            Some(None) => self.dialog = Some(Dialog::NewPlaylist { title: String::new(), description: String::new(), add: vec![track.clone()] }),
            Some(Some((id, title))) => {
                let n = state::get().update_library(|l| l.add_to_playlist(&id, std::slice::from_ref(&track)));
                self.toast(&if n > 0 { format!("{} «{title}»", crate::i18n::t("Добавлено в")) } else { format!("{} «{title}»", crate::i18n::t("Уже есть в")) });
            }
            None => {}
        }
        match chosen {
            Some(A::Next) => {
                self.player.add(track.clone(), true);
                self.toast("Будет следующим");
            }
            Some(A::Queue) => {
                self.player.add(track.clone(), false);
                self.toast("Добавлено в очередь");
            }
            Some(A::Radio) => self.player.start_radio(track.clone()),
            Some(A::Like) => self.toggle_like(&track),
            Some(A::Stats) => self.dialog = Some(Dialog::TrackStats { track: track.clone(), range: 1 }),
            Some(A::Artist) => {
                if let Some(a) = &artist {
                    self.go(Page::Artist(artist::artist_page_id(a)));
                }
            }
            Some(A::Download) => {
                self.download(std::slice::from_ref(&track));
                self.toast("Скачиваю для офлайн");
            }
            Some(A::Forget) => {
                self.forget_saved(std::slice::from_ref(&track.id));
                self.toast("Копия для офлайн удалена");
            }
            Some(A::Copy) => {
                if let Some(link) = &track.permalink {
                    ctx.copy_text(link.clone());
                    self.toast("Ссылка скопирована");
                }
            }
            Some(A::Open) => {
                if let Some(link) = &track.permalink {
                    crate::dialogs::open_path(std::path::Path::new(link));
                }
            }
            Some(A::Reveal) => {
                if let Some(rec) = self.library.get(&track.id) {
                    crate::dialogs::reveal(std::path::Path::new(&rec.path));
                }
            }
            Some(A::Unqueue) => {
                if let Some(i) = queue_index {
                    self.player.remove(i);
                }
            }
            Some(A::Unlist) => {
                if let Some((pid, item_id)) = &item {
                    if pid == "likes" {
                        self.toggle_like(&track);
                    } else {
                        state::get().update_library(|l| l.remove_from_playlist(pid, item_id));
                    }
                }
            }
            Some(A::Tags) => self.open_tag_editor(&track),
            Some(A::Unfile) => {
                self.library.remove(std::slice::from_ref(&track.id));
                crate::app::cache::files_changed();
            }
            Some(A::AddTo) | None => {}
        }
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let inside = pointer.is_some_and(|p| main.response.rect.contains(p) || sub_rect.is_some_and(|r| r.contains(p)));
        let pressed_away = ctx.input(|i| i.pointer.any_pressed()) && !inside;
        let left_window = ctx.input(|i| !i.focused);
        if pressed_away || left_window || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.menu = None;
        } else if let Some(m) = self.menu.as_mut() {
            m.sub = sub_open;
        }
    }
}
