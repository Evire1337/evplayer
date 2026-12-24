//! What the screens of the recap look like: the words, the entrances, the slides, the card.

use super::*;

pub(super) fn tr(ru: &str, en: &str) -> String {
    if crate::i18n::is_english() { en.into() } else { ru.into() }
}

/// "трек", "трека", "треков" (or the English singular and plural)
pub(super) fn plural(n: u64, ru: [&str; 3], en: [&str; 2]) -> String {
    if crate::i18n::is_english() {
        return en[(n != 1) as usize].into();
    }
    let (a, b) = (n % 10, n % 100);
    ru[if a == 1 && b != 11 { 0 } else if (2..=4).contains(&a) && !(12..=14).contains(&b) { 1 } else { 2 }].into()
}

pub(super) fn minutes_word(n: u64) -> String {
    plural(n, ["минута", "минуты", "минут"], ["minute", "minutes"])
}

pub(super) fn times_word(n: u64) -> String {
    plural(n, ["раз", "раза", "раз"], ["time", "times"])
}

/// 12345 → "12 345"
pub(super) fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

pub(super) fn day(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    const RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
    const EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    if crate::i18n::is_english() { format!("{} {}", EN[d.month0() as usize], d.day()) } else { format!("{} {}", d.day(), RU[d.month0() as usize]) }
}

/// "8 суток и 13 часов", "13 часов и 20 минут", "20 минут"
pub(super) fn nonstop(ms: f64) -> String {
    let min = (ms / 60_000.0).round() as u64;
    let (d, h, m) = (min / 1440, min / 60 % 24, min % 60);
    let days = |n| format!("{n} {}", plural(n, ["сутки", "суток", "суток"], ["day", "days"]));
    let hours = |n| format!("{n} {}", plural(n, ["час", "часа", "часов"], ["hour", "hours"]));
    let mins = |n| format!("{n} {}", minutes_word(n));
    let and = tr(" и ", " and ");
    match (d, h, m) {
        (0, 0, m) => mins(m),
        (0, h, 0) => hours(h),
        (0, h, m) => format!("{}{and}{}", hours(h), mins(m)),
        (d, 0, _) => days(d),
        (d, h, _) => format!("{}{and}{}", days(d), hours(h)),
    }
}

// ---- movement ------------------------------------------------------------------------------------

/// fast at first, soft at the end
pub(super) fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// how far the `i`-th line has come in after `t` seconds: 90 ms apart, half a second each
pub(super) fn enter(t: f32, i: f32) -> f32 {
    ease((t - 0.1 - i * 0.09) / 0.5)
}

pub(super) fn count_up(t: f32, to: f64) -> u64 {
    (to * ease((t - 0.2) / 1.2) as f64).round() as u64
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// a round spot of light: `color` in the middle, nothing at the edge
pub(super) fn spot(p: &Painter, c: Pos2, r: f32, color: Color32, strength: f32) {
    let at = |k: f32| color.gamma_multiply(strength * (1.0 - k * k).powi(2));
    const RINGS: usize = 10;
    const N: usize = 40;
    let mut m = Mesh::default();
    m.colored_vertex(c, at(0.0));
    for ring in 1..=RINGS {
        let k = ring as f32 / RINGS as f32;
        for i in 0..N {
            let a = i as f32 / N as f32 * std::f32::consts::TAU;
            m.colored_vertex(c + vec2(a.cos(), a.sin()) * r * k, at(k));
        }
    }
    let idx = |ring: usize, i: usize| (1 + (ring - 1) * N + i % N) as u32;
    for i in 0..N {
        m.add_triangle(0, idx(1, i), idx(1, i + 1));
        for ring in 1..RINGS {
            m.add_triangle(idx(ring, i), idx(ring + 1, i), idx(ring + 1, i + 1));
            m.add_triangle(idx(ring, i), idx(ring + 1, i + 1), idx(ring, i + 1));
        }
    }
    p.add(Shape::mesh(m));
}

/// the background: the dark colour, three big spots drifting over it, darker at the bottom
pub(super) fn ground(p: &Painter, r: Rect, dark: Color32, light: Color32, drift: f32) {
    p.rect_filled(r, 0, mix(dark, Color32::BLACK, 0.35));
    let big = r.width().max(r.height());
    let w = |speed: f32, phase: f32| (drift * speed + phase).sin();
    let warm = mix(light, Color32::WHITE, 0.12);
    spot(p, pos2(r.left() + r.width() * (0.16 + 0.08 * w(0.21, 0.0)), r.top() + r.height() * (0.10 + 0.10 * w(0.17, 1.0))), big * 0.62, light, 0.55);
    spot(p, pos2(r.left() + r.width() * (0.92 + 0.07 * w(0.16, 2.0)), r.top() + r.height() * (0.42 + 0.14 * w(0.23, 0.5))), big * 0.46, mix(dark, light, 0.55), 0.75);
    spot(p, pos2(r.left() + r.width() * (0.55 + 0.12 * w(0.13, 4.0)), r.top() + r.height() * (1.04 + 0.06 * w(0.19, 3.0))), big * 0.44, warm, 0.34);
}

// ---- pieces --------------------------------------------------------------------------------------

/// what the screens draw with: the painter, the size of things, the pictures, the time
pub(super) struct Pen<'a> {
    pub(super) p: Painter,
    pub(super) images: &'a mut Images,
    /// one unit: 1 on a window about 800 high
    pub(super) u: f32,
    pub(super) t: f32,
    pub(super) drift: f32,
}

impl Pen<'_> {
    /// text sliding in as the `i`-th line; returns its rect at rest
    pub(super) fn text(&self, i: f32, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
        let k = enter(self.t, i);
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
        job.wrap = egui::text::TextWrapping { max_width: width.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let g = self.p.layout_job(job);
        let r = align.anchor_size(pos, g.size());
        let mut p = self.p.clone();
        p.multiply_opacity(k);
        p.galley(r.min + vec2(0.0, (1.0 - k) * 34.0 * self.u), g, color);
        r
    }

    /// the biggest size up to `size` at which `text` fits `width`
    pub(super) fn fit(&self, text: &str, size: f32, width: f32) -> FontId {
        let w = self.p.layout_no_wrap(text.to_string(), theme::heavy(size), Color32::WHITE).size().x;
        theme::heavy(if w > width { (size * width / w).max(16.0 * self.u) } else { size })
    }

    /// text in up to `rows` lines
    pub(super) fn lines(&self, i: f32, pos: Pos2, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Rect {
        let k = enter(self.t, i);
        let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, width);
        job.wrap.max_rows = rows;
        job.wrap.overflow_character = Some('…');
        let g = self.p.layout_job(job);
        let r = Rect::from_min_size(pos, g.size());
        let mut p = self.p.clone();
        p.multiply_opacity(k);
        p.galley(r.min + vec2(0.0, (1.0 - k) * 34.0 * self.u), g, color);
        r
    }

    pub(super) fn picture(&mut self, src: Option<&str>, r: Rect, round: f32, k: f32) {
        let mut p = self.p.clone();
        p.multiply_opacity(k);
        let ppp = p.pixels_per_point();
        let round = CornerRadius::same(round.min(255.0) as u8);
        match src.and_then(|s| self.images.get(s, r.width(), ppp)) {
            Some(tex) => {
                p.add(egui::epaint::RectShape::filled(r, round, Color32::WHITE).with_texture(tex, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
            }
            None => {
                p.rect_filled(r, round, Color32::from_white_alpha(28));
                crate::ui::icons::paint(&p, "music", Rect::from_center_size(r.center(), r.size() * 0.36), Color32::from_white_alpha(120));
            }
        }
    }

    pub(super) fn shadow(&self, r: Rect, round: f32, k: f32) {
        let mut p = self.p.clone();
        p.multiply_opacity(k);
        p.add(egui::Shadow { offset: [0, (22.0 * self.u) as i8], blur: (60.0 * self.u).min(255.0) as u8, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(r, CornerRadius::same(round.min(255.0) as u8)));
    }
}

pub(super) fn soft() -> Color32 {
    Color32::from_white_alpha(190)
}

pub(super) fn eyebrow(pen: &Pen, i: f32, at: Pos2, text: &str, w: f32) -> Rect {
    pen.text(i, at, Align2::LEFT_TOP, text, theme::medium(20.0 * pen.u), soft(), w)
}

/// the covers of the year behind a screen: columns drifting up and down, fading toward the text
pub(super) fn cover_wall(pen: &mut Pen, r: Rect, songs: &[recap::Song]) {
    let arts: Vec<String> = { let t: Vec<Track> = songs.iter().map(|s| s.track.clone()).collect(); covers_of(&t, 24) };
    if arts.len() < 4 {
        return;
    }
    let size = 118.0 * pen.u;
    let step = size + 14.0 * pen.u;
    let cols = ((r.width() * 0.5) / step).ceil() as usize;
    let rows = (r.height() / step).ceil() as i32 + 2;
    for c in 0..cols {
        let x = r.right() - (cols - c) as f32 * step + 8.0 * pen.u;
        let dir = if c % 2 == 0 { 1.0 } else { -1.0 };
        let shift = (pen.drift * 9.0 * pen.u * dir).rem_euclid(step);
        // fainter toward the words on the left
        let fade = 0.16 + 0.62 * ((c + 1) as f32 / cols as f32);
        for row in -1..rows {
            // which picture is here stays the same while the column slides by whole steps
            let slid = (pen.drift * 9.0 * pen.u * dir / step).floor() as i32;
            let n = ((row - slid).rem_euclid(arts.len() as i32) as usize * 5 + c * 7) % arts.len();
            let y = r.top() + row as f32 * step + shift;
            let q = Rect::from_min_size(pos2(x, y), vec2(size, size));
            if q.intersects(r) {
                let k = enter(pen.t, 1.0 + (cols - c) as f32) * fade;
                pen.picture(Some(&arts[n].clone()), q, 16.0 * pen.u, k);
            }
        }
    }
}

pub(super) fn covers_of(tracks: &[Track], n: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in tracks.iter().filter_map(artwork_of) {
        if !out.contains(&a) {
            out.push(a);
        }
        if out.len() == n {
            break;
        }
    }
    out
}

// ---- the screens ---------------------------------------------------------------------------------

pub(super) fn draw_slide(pen: &mut Pen, r: Rect, d: &Recap, slide: Slide) {
    let u = pen.u;
    // the words' column: left, a third of the height down, not wider than reads well
    let x = r.left() + (r.width() * 0.09).max(36.0 * u);
    let w = (r.width() - (x - r.left()) * 2.0).max(100.0);
    let white = Color32::WHITE;
    match slide {
        Slide::Start => {
            let c = pos2(r.center().x, r.center().y - 30.0 * u);
            // rings like a record's grooves, breathing slowly
            for i in 0..7 {
                let k = enter(pen.t, i as f32 * 0.6);
                let rad = (150.0 + 62.0 * i as f32 + 5.0 * (pen.drift * 0.8 - i as f32 * 0.5).sin()) * u;
                pen.p.circle_stroke(c, rad * (0.8 + 0.2 * k), Stroke::new(1.5 * u, Color32::from_white_alpha((46.0 * k * (1.0 - i as f32 / 8.0)) as u8)));
            }
            let k = enter(pen.t, 0.0);
            let logo = vec2(84.0, 68.0) * u;
            crate::ui::icons::paint(&pen.p, "logo", Rect::from_center_size(c - vec2(0.0, 118.0 * u), logo), Color32::from_white_alpha((255.0 * k) as u8));
            pen.text(1.0, c - vec2(0.0, 44.0 * u), Align2::CENTER_CENTER, &tr("Ваш", "Your"), theme::medium(34.0 * u), soft(), w);
            pen.text(2.0, c + vec2(0.0, 56.0 * u), Align2::CENTER_CENTER, &d.year.to_string(), theme::heavy(176.0 * u), white, w);
            pen.text(3.5, c + vec2(0.0, 172.0 * u), Align2::CENTER_CENTER, &tr("в EvPlayer", "in EvPlayer"), theme::medium(34.0 * u), soft(), w);
            if let Some(since) = d.partial_since() {
                let s = format!("{} {}", tr("EvPlayer считает с", "Counted since"), day(since));
                pen.text(5.0, pos2(c.x, r.bottom() - 74.0 * u), Align2::CENTER_CENTER, &s, theme::body(17.0 * u), Color32::from_white_alpha(150), w);
            }
        }
        Slide::Time => {
            // bars like an equalizer along the bottom
            let n = (r.width() / (26.0 * u)) as usize;
            for i in 0..n {
                let f = i as f32;
                let wave = (0.5 + 0.5 * (pen.drift * 1.7 + f * 0.55).sin()) * (0.45 + 0.55 * (pen.drift * 0.9 + f * 0.21).sin().abs());
                let h = (18.0 + 150.0 * wave) * u * enter(pen.t, f * 0.12);
                let bx = r.left() + (f + 0.5) * r.width() / n as f32;
                pen.p.rect_filled(Rect::from_min_max(pos2(bx - 6.0 * u, r.bottom() - h), pos2(bx + 6.0 * u, r.bottom() + 10.0)), (6.0 * u) as u8, Color32::from_white_alpha(36));
            }
            let y = r.top() + r.height() * 0.24;
            eyebrow(pen, 0.0, pos2(x, y), &tr("В этом году вы слушали музыку", "This year you listened to music for"), w);
            let min = (d.ms / 60_000.0).round();
            let size = pen.fit(&grouped(min as u64), 190.0 * u, w);
            let big = pen.text(1.0, pos2(x - 6.0 * u, y + 30.0 * u), Align2::LEFT_TOP, &grouped(count_up(pen.t, min)), size, white, w);
            let r2 = pen.text(2.0, pos2(x, big.bottom() - 4.0 * u), Align2::LEFT_TOP, &minutes_word(min as u64), theme::heavy(46.0 * u), white, w);
            let r3 = pen.lines(4.0, pos2(x, r2.bottom() + 22.0 * u), &format!("{} {} {}", tr("Это", "That is"), nonstop(d.ms), tr("без остановки", "non-stop")), theme::medium(25.0 * u), soft(), w, 2);
            let facts = [
                (d.active_days as u64, plural(d.active_days as u64, ["день с музыкой", "дня с музыкой", "дней с музыкой"], ["day with music", "days with music"])),
                (d.plays as u64, plural(d.plays as u64, ["прослушивание", "прослушивания", "прослушиваний"], ["play", "plays"])),
            ];
            let mut fx = x;
            for (i, (n, word)) in facts.iter().enumerate() {
                let a = pen.text(6.0 + i as f32, pos2(fx, r3.bottom() + 34.0 * u), Align2::LEFT_TOP, &grouped(count_up(pen.t - 0.3, *n as f64)), theme::heavy(46.0 * u), white, w / 2.0);
                let full = pen.p.layout_no_wrap(grouped(*n), theme::heavy(46.0 * u), white).size().x;
                let b = pen.text(6.0 + i as f32, pos2(fx, a.bottom()), Align2::LEFT_TOP, word, theme::body(18.0 * u), soft(), w / 2.0);
                fx += full.max(b.width()) + 56.0 * u;
            }
        }
        Slide::Songs => {
            cover_wall(pen, r, &d.songs);
            // the bars and the window's buttons stay readable over the covers
            pen.p.add(covers::linear_gradient(pen.p.pixels_per_point(), Rect::from_min_size(r.min, vec2(r.width(), 130.0)), 0.0, 180.0, &[(Color32::from_black_alpha(170), 0.0), (Color32::from_black_alpha(90), 0.5), (Color32::TRANSPARENT, 1.0)]));
            let y = r.top() + r.height() * 0.22;
            eyebrow(pen, 0.0, pos2(x, y), &tr("За год у вас прозвучало", "In a year you played"), w);
            let a = pen.text(1.0, pos2(x - 5.0 * u, y + 28.0 * u), Align2::LEFT_TOP, &grouped(count_up(pen.t, d.unique as f64)), theme::heavy(170.0 * u), white, w);
            let b = pen.text(2.0, pos2(x, a.bottom() - 4.0 * u), Align2::LEFT_TOP, &plural(d.unique as u64, ["разная песня", "разные песни", "разных песен"], ["different song", "different songs"]), theme::heavy(42.0 * u), white, w);
            let c = pen.text(4.0, pos2(x, b.bottom() + 24.0 * u), Align2::LEFT_TOP, &format!("{} {}", grouped(d.artist_count as u64), plural(d.artist_count as u64, ["исполнитель", "исполнителя", "исполнителей"], ["artist", "artists"])), theme::medium(28.0 * u), soft(), w);
            if let Some(n) = d.discoveries.filter(|n| *n > 0) {
                let s = format!("{} {} {}", tr("из них", "of them"), grouped(n as u64), plural(n as u64, ["песню вы открыли впервые", "песни вы открыли впервые", "песен вы открыли впервые"], ["song you heard for the first time", "songs you heard for the first time"]));
                pen.text(5.0, pos2(x, c.bottom() + 8.0 * u), Align2::LEFT_TOP, &s, theme::medium(22.0 * u), soft(), w * 0.6);
            }
        }
        Slide::TopSong => {
            let s = &d.songs[0];
            let art = (r.height() * 0.46).min(r.width() * 0.36);
            let k = enter(pen.t, 0.5);
            let q = Rect::from_center_size(pos2(r.right() - r.width() * 0.09 - art * 0.62, r.center().y), vec2(art, art));
            // the record looking out from behind the cover, turning
            let c = q.center() - vec2(art * 0.42 * ease((pen.t - 0.7) / 0.9), 0.0);
            pen.p.circle_filled(c, art * 0.47, Color32::from_rgb(12, 10, 10));
            for i in 1..6 {
                pen.p.circle_stroke(c, art * (0.18 + 0.05 * i as f32), Stroke::new(1.0, Color32::from_white_alpha(20)));
            }
            for i in 0..2 {
                let a = pen.drift * 1.4 + i as f32 * std::f32::consts::PI;
                let arc: Vec<Pos2> = (0..=10).map(|j| c + egui::Vec2::angled(a + j as f32 * 0.05) * art * 0.4).collect();
                pen.p.add(Shape::line(arc, Stroke::new(art * 0.09, Color32::from_white_alpha(10))));
            }
            pen.p.circle_filled(c, art * 0.14, rgba(0xff9f43, 1.0));
            pen.p.circle_filled(c, art * 0.02, Color32::BLACK);
            pen.shadow(q, 28.0 * u, k);
            pen.picture(artwork_of(&s.track).as_deref(), q, 28.0 * u, k);
            let w = (q.left() - art * 0.42 - 20.0 * u - x).max(220.0 * u);
            let y = r.top() + r.height() * 0.27;
            eyebrow(pen, 0.0, pos2(x, y), &tr("Песня года", "Song of the year"), w);
            let a = pen.lines(2.0, pos2(x, y + 38.0 * u), &s.track.title, theme::heavy(58.0 * u), white, w, 3);
            let b = pen.text(3.0, pos2(x, a.bottom() + 10.0 * u), Align2::LEFT_TOP, &s.track.artist_line(), theme::medium(27.0 * u), soft(), w);
            let c = pen.text(5.0, pos2(x, b.bottom() + 34.0 * u), Align2::LEFT_TOP, &format!("{} {}", count_up(pen.t - 0.3, s.plays as f64), times_word(s.plays as u64)), theme::heavy(46.0 * u), white, w);
            let min = (s.ms / 60_000.0).round() as u64;
            let mut line = format!("{} {}", grouped(min), minutes_word(min));
            if let Some(f) = s.first {
                use chrono::Datelike;
                line = format!("{line} · {} {}", tr("впервые —", "first on"), day(f));
                // heard long before this year
                if f.year() != d.year {
                    line = format!("{line} {}", f.year());
                }
            }
            pen.text(6.0, pos2(x, c.bottom() + 4.0 * u), Align2::LEFT_TOP, &line, theme::body(20.0 * u), soft(), w);
        }
        Slide::TopSongs | Slide::TopArtists => {
            let songs = slide == Slide::TopSongs;
            let w = w.min(1060.0 * u);
            let y = r.top() + r.height() * 0.13;
            pen.text(0.0, pos2(x, y), Align2::LEFT_TOP, &if songs { tr("Топ-5 песен", "Top 5 songs") } else { tr("Топ-5 исполнителей", "Top 5 artists") }, theme::heavy(50.0 * u), white, w);
            let top = y + 88.0 * u;
            let row = ((r.bottom() - 64.0 * u - top) / 5.0).min(104.0 * u);
            let most = d.artists.iter().take(5).map(|a| a.ms).fold(1.0, f64::max);
            let n = if songs { d.songs.len() } else { d.artists.len() }.min(5);
            // from the fifth up to the first, as such lists are read out
            for i in 0..n {
                let order = 1.0 + (n - 1 - i) as f32 * 2.2;
                let k = enter(pen.t, order);
                let ry = top + i as f32 * row;
                let mid = ry + row / 2.0;
                pen.text(order, pos2(x + 22.0 * u, mid), Align2::CENTER_CENTER, &(i + 1).to_string(), theme::heavy(if i == 0 { 52.0 } else { 38.0 } * u), if i == 0 { white } else { Color32::from_white_alpha(150) }, 60.0 * u);
                let side = row - 22.0 * u;
                let q = Rect::from_min_size(pos2(x + 62.0 * u, mid - side / 2.0 + (1.0 - k) * 34.0 * u), vec2(side, side));
                let (src, name, sub, right) = if songs {
                    let s = &d.songs[i];
                    (artwork_of(&s.track), s.track.title.clone(), s.track.artist_line(), format!("{} {}", grouped(s.plays as u64), times_word(s.plays as u64)))
                } else {
                    let a = &d.artists[i];
                    (a.cover.clone(), a.name.clone(), String::new(), nonstop(a.ms))
                };
                pen.picture(src.as_deref(), q, if songs { 14.0 * u } else { side / 2.0 }, k);
                let tx = q.right() + 20.0 * u;
                let right_r = pen.text(order, pos2(x + w, if songs { mid } else { mid - 14.0 * u }), Align2::RIGHT_CENTER, &right, theme::medium(20.0 * u), soft(), w * 0.4);
                let tw = right_r.left() - 20.0 * u - tx;
                pen.text(order, pos2(tx, mid - 14.0 * u), Align2::LEFT_CENTER, &name, theme::heavy(26.0 * u), white, tw);
                if songs {
                    pen.text(order, pos2(tx, mid + 17.0 * u), Align2::LEFT_CENTER, &sub, theme::body(18.0 * u), soft(), tw);
                } else {
                    let share = (d.artists[i].ms / most) as f32;
                    let bar = Rect::from_min_size(pos2(tx, mid + 13.0 * u), vec2(x + w - tx, 9.0 * u));
                    pen.p.rect_filled(bar, (5.0 * u) as u8, Color32::from_white_alpha((34.0 * k) as u8));
                    let grown = ease((pen.t - 0.4 - order * 0.09) / 0.9);
                    pen.p.rect_filled(Rect::from_min_size(bar.min, vec2((bar.width() * share * grown).max(9.0 * u * k), bar.height())), (5.0 * u) as u8, Color32::from_white_alpha((235.0 * k) as u8));
                }
            }
        }
        Slide::TopArtist => {
            let a = &d.artists[0];
            let size = (r.height() * 0.40).min(r.width() * 0.32);
            let c = pos2(r.center().x, r.top() + r.height() * 0.37);
            // sound spreading from the picture
            for i in 0..4 {
                let k = (pen.drift * 0.28 + i as f32 * 0.25).fract();
                pen.p.circle_stroke(c, size / 2.0 + k * 170.0 * u, Stroke::new(2.0 * u, Color32::from_white_alpha((70.0 * (1.0 - k) * enter(pen.t, 3.0)) as u8)));
            }
            let k = enter(pen.t, 1.0);
            let s = size * (0.86 + 0.14 * k);
            let q = Rect::from_center_size(c, vec2(s, s));
            pen.shadow(q, s / 2.0, k);
            pen.picture(a.cover.as_deref(), q, s / 2.0, k);
            pen.text(0.0, pos2(c.x, r.top() + 62.0 * u), Align2::CENTER_CENTER, &tr("Исполнитель года", "Artist of the year"), theme::medium(22.0 * u), soft(), w);
            let font = pen.fit(&a.name, 76.0 * u, w);
            let y = c.y + size / 2.0 + 62.0 * u;
            pen.text(2.5, pos2(c.x, y), Align2::CENTER_CENTER, &a.name, font, white, w);
            pen.text(4.0, pos2(c.x, y + 62.0 * u), Align2::CENTER_CENTER, &nonstop(a.ms), theme::heavy(30.0 * u), white, w);
            let share = (a.plays as f64 / d.plays.max(1) as f64 * 100.0).round() as u64;
            let line = if share >= 1 { format!("{share}% {}", tr("всего, что вы включали", "of everything you played")) } else { format!("{} {}", grouped(a.plays as u64), times_word(a.plays as u64)) };
            pen.text(5.0, pos2(c.x, y + 98.0 * u), Align2::CENTER_CENTER, &line, theme::body(20.0 * u), soft(), w);
        }
        Slide::Calendar => {
            let y = r.top() + r.height() * 0.12;
            pen.text(0.0, pos2(x, y), Align2::LEFT_TOP, &tr("Год по месяцам", "The year by month"), theme::heavy(50.0 * u), white, w);
            let chart = Rect::from_min_max(pos2(x, y + 92.0 * u), pos2(x + w.min(1000.0 * u), r.top() + r.height() * 0.60));
            let most = d.months.iter().copied().fold(1.0, f64::max);
            const RU: [&str; 12] = ["янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
            const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let step = chart.width() / 12.0;
            for (i, ms) in d.months.iter().enumerate() {
                let bx = chart.left() + step * i as f32;
                let floor = chart.bottom() - 30.0 * u;
                let grown = ease((pen.t - 0.3 - i as f32 * 0.05) / 0.8);
                let h = ((floor - chart.top()) * (*ms / most) as f32 * grown).max(5.0 * u);
                let top = *ms == most && *ms > 1.0;
                pen.p.rect_filled(Rect::from_min_max(pos2(bx + step * 0.14, floor - h), pos2(bx + step * 0.86, floor)), (9.0 * u).min(step * 0.3) as u8, if top { white } else { Color32::from_white_alpha(if *ms > 0.0 { 110 } else { 34 }) });
                pen.p.text(pos2(bx + step / 2.0, chart.bottom()), Align2::CENTER_BOTTOM, tr(RU[i], EN[i]), theme::medium(15.0 * u), if top { white } else { Color32::from_white_alpha(150) });
            }
            let fy = chart.bottom() + 44.0 * u;
            let half = (w.min(1000.0 * u)) / 2.0 - 10.0 * u;
            if let Some((date, ms)) = d.best_day {
                let a = pen.text(4.0, pos2(x, fy), Align2::LEFT_TOP, &tr("Самый музыкальный день", "The day with the most music"), theme::medium(19.0 * u), soft(), half);
                let b = pen.text(4.5, pos2(x, a.bottom() + 6.0 * u), Align2::LEFT_TOP, &day(date), theme::heavy(42.0 * u), white, half);
                pen.text(5.0, pos2(x, b.bottom() + 2.0 * u), Align2::LEFT_TOP, &nonstop(ms), theme::body(20.0 * u), soft(), half);
            }
            let sx = x + half + 20.0 * u;
            let a = pen.text(5.0, pos2(sx, fy), Align2::LEFT_TOP, &tr("Музыка подряд", "Music in a row"), theme::medium(19.0 * u), soft(), half);
            let b = pen.text(5.5, pos2(sx, a.bottom() + 6.0 * u), Align2::LEFT_TOP, &format!("{} {}", d.streak, plural(d.streak as u64, ["день", "дня", "дней"], ["day", "days"])), theme::heavy(42.0 * u), white, half);
            pen.text(6.0, pos2(sx, b.bottom() + 2.0 * u), Align2::LEFT_TOP, &tr("самая длинная серия", "the longest run"), theme::body(20.0 * u), soft(), half);
        }
        Slide::Character => {
            let [ru, ru2, en, en2] = d.character.words();
            // a burst of rays behind the name
            let c = pos2(r.right() - r.width() * 0.16, r.top() + r.height() * 0.34);
            for i in 0..36 {
                let a = i as f32 / 36.0 * std::f32::consts::TAU + pen.drift * 0.05;
                let k = enter(pen.t, (i % 6) as f32 * 0.5);
                let len = (210.0 + 90.0 * (pen.drift * 1.1 + i as f32 * 1.7).sin()) * u * k;
                let from = c + egui::Vec2::angled(a) * 86.0 * u;
                pen.p.line_segment([from, from + egui::Vec2::angled(a) * len], Stroke::new(5.0 * u, Color32::from_white_alpha(38)));
            }
            let y = r.top() + r.height() * 0.26;
            eyebrow(pen, 0.0, pos2(x, y), &tr("Ваш музыкальный характер", "Your music character"), w);
            let name = tr(ru, en);
            let font = pen.fit(&name, 128.0 * u, w);
            let a = pen.text(2.0, pos2(x - 4.0 * u, y + 34.0 * u), Align2::LEFT_TOP, &name, font, white, w);
            let b = pen.lines(4.0, pos2(x, a.bottom() + 12.0 * u), &tr(ru2, en2), theme::medium(29.0 * u), soft(), w * 0.7, 3);
            let per_day = if d.active_days > 0 { d.ms / d.active_days as f64 } else { 0.0 };
            let facts = [
                (format!("{:.0}%", d.songs.first().map(|s| s.plays as f64 / d.plays.max(1) as f64 * 100.0).unwrap_or(0.0)), tr("любимая песня", "favourite song")),
                (format!("{:.0}%", d.artists.first().map(|a| a.plays as f64 / d.plays.max(1) as f64 * 100.0).unwrap_or(0.0)), tr("любимый исполнитель", "favourite artist")),
                (nonstop(per_day), tr("в день с музыкой", "on a day with music")),
            ];
            let mut fx = x;
            for (i, (n, word)) in facts.iter().enumerate() {
                let a = pen.text(6.0 + i as f32, pos2(fx, b.bottom() + 52.0 * u), Align2::LEFT_TOP, n, theme::heavy(34.0 * u), white, w * 0.5);
                let b = pen.text(6.0 + i as f32, pos2(fx, a.bottom() + 2.0 * u), Align2::LEFT_TOP, word, theme::body(17.0 * u), soft(), w * 0.4);
                fx += a.width().max(b.width()) + 46.0 * u;
            }
        }
        Slide::Card => {
            let h = (r.height() - 170.0 * u).min((r.width() - 60.0 * u) * 16.0 / 9.0);
            let q = Rect::from_center_size(pos2(r.center().x, r.top() + 34.0 * u + h / 2.0), vec2(h * 9.0 / 16.0, h));
            let k = enter(pen.t, 0.0);
            let q = q.translate(vec2(0.0, (1.0 - k) * 40.0 * u));
            pen.shadow(q, 26.0 * u, k);
            draw_card(pen, q, d, 26.0 * u);
        }
    }
}

/// The card to share: a 9:16 picture, on the last screen and in the saved file (drawn there at
/// 1080×1920). Everything on it is sized by its width.
pub(super) fn draw_card(pen: &mut Pen, r: Rect, d: &Recap, round: f32) {
    let s = r.width() / 360.0;
    let (u, t) = (pen.u, pen.t);
    (pen.u, pen.t) = (s, 99.0);
    let (dark, light) = Slide::Card.colors();
    let clip = pen.p.clip_rect();
    if round > 0.0 {
        pen.p.add(covers::linear_gradient(pen.p.pixels_per_point(), r, round, 160.0, &[(mix(dark, light, 0.32), 0.0), (mix(dark, Color32::BLACK, 0.30), 0.55), (rgba(0x06201d, 1.0), 1.0)]));
    } else {
        let was = pen.p.clip_rect();
        pen.p.set_clip_rect(r);
        ground(&pen.p, r, dark, light, 2.0);
        pen.p.set_clip_rect(was);
    }
    let white = Color32::WHITE;
    let x = r.left() + 26.0 * s;
    let w = r.width() - 52.0 * s;
    crate::ui::icons::paint(&pen.p, "logo", Rect::from_min_size(pos2(x, r.top() + 27.0 * s), vec2(30.0, 24.0) * s), white);
    pen.text(0.0, pos2(x + 40.0 * s, r.top() + 39.0 * s), Align2::LEFT_CENTER, "EvPlayer", theme::heavy(17.0 * s), white, w);
    pen.text(0.0, pos2(r.right() - 26.0 * s, r.top() + 39.0 * s), Align2::RIGHT_CENTER, &tr("Итоги года", "Year in review"), theme::medium(12.5 * s), soft(), w);
    // the year over the song's cover
    let art = 150.0 * s;
    let q = Rect::from_min_size(pos2(x, r.top() + 72.0 * s), vec2(art, art));
    pen.picture(d.songs.first().and_then(|s| artwork_of(&s.track)).as_deref(), q, 18.0 * s, 1.0);
    let rx = q.right() + 18.0 * s;
    let rw = r.right() - 26.0 * s - rx;
    pen.text(0.0, pos2(rx, q.top() - 8.0 * s), Align2::LEFT_TOP, &d.year.to_string(), pen.fit(&d.year.to_string(), 62.0 * s, rw), white, rw);
    let min = (d.ms / 60_000.0).round() as u64;
    pen.text(0.0, pos2(rx, q.top() + 78.0 * s), Align2::LEFT_TOP, &grouped(min), pen.fit(&grouped(min), 32.0 * s, rw), white, rw);
    pen.text(0.0, pos2(rx, q.top() + 116.0 * s), Align2::LEFT_TOP, &format!("{} {}", minutes_word(min), tr("музыки", "of music")), theme::medium(13.5 * s), soft(), rw);
    let mut y = q.bottom() + 22.0 * s;
    let label = |pen: &Pen, y: f32, text: String| {
        pen.text(0.0, pos2(x, y), Align2::LEFT_TOP, &text, theme::medium(12.0 * s), soft(), w);
    };
    if let Some(a) = d.artists.first() {
        label(pen, y, tr("Исполнитель года", "Artist of the year"));
        pen.text(0.0, pos2(x, y + 15.0 * s), Align2::LEFT_TOP, &a.name, pen.fit(&a.name, 28.0 * s, w), white, w);
        y += 62.0 * s;
    }
    label(pen, y, tr("Топ песен", "Top songs"));
    y += 20.0 * s;
    for (i, song) in d.songs.iter().take(5).enumerate() {
        let mid = y + 17.0 * s;
        pen.text(0.0, pos2(x + 6.0 * s, mid), Align2::CENTER_CENTER, &(i + 1).to_string(), theme::heavy(15.0 * s), Color32::from_white_alpha(if i == 0 { 255 } else { 150 }), 30.0 * s);
        let c = Rect::from_min_size(pos2(x + 20.0 * s, mid - 15.0 * s), vec2(30.0, 30.0) * s);
        pen.picture(artwork_of(&song.track).as_deref(), c, 7.0 * s, 1.0);
        let n = pen.text(0.0, pos2(r.right() - 26.0 * s, mid), Align2::RIGHT_CENTER, &song.plays.to_string(), theme::medium(13.0 * s), soft(), 60.0 * s);
        let tw = n.left() - 10.0 * s - c.right() - 11.0 * s;
        pen.text(0.0, pos2(c.right() + 11.0 * s, mid - 8.0 * s), Align2::LEFT_CENTER, &song.track.title, theme::medium(13.5 * s), white, tw);
        pen.text(0.0, pos2(c.right() + 11.0 * s, mid + 8.5 * s), Align2::LEFT_CENTER, &song.track.artist_line(), theme::body(11.0 * s), soft(), tw);
        y += 38.0 * s;
    }
    let foot = Rect::from_min_max(pos2(x, r.bottom() - 92.0 * s), pos2(r.right() - 26.0 * s, r.bottom() - 26.0 * s));
    pen.p.rect_filled(foot, (18.0 * s).min(255.0) as u8, Color32::from_white_alpha(26));
    let [ru, _, en, _] = d.character.words();
    pen.text(0.0, foot.min + vec2(16.0, 13.0) * s, Align2::LEFT_TOP, &tr("Музыкальный характер", "Music character"), theme::medium(11.5 * s), soft(), foot.width() * 0.6);
    pen.text(0.0, foot.min + vec2(16.0, 28.0) * s, Align2::LEFT_TOP, &tr(ru, en), pen.fit(&tr(ru, en), 21.0 * s, foot.width() * 0.62), white, foot.width() * 0.62);
    pen.text(0.0, pos2(foot.right() - 16.0 * s, foot.top() + 13.0 * s), Align2::RIGHT_TOP, &tr("Песен", "Songs"), theme::medium(11.5 * s), soft(), 90.0 * s);
    pen.text(0.0, pos2(foot.right() - 16.0 * s, foot.top() + 28.0 * s), Align2::RIGHT_TOP, &grouped(d.unique as u64), theme::heavy(21.0 * s), white, 90.0 * s);
    pen.p.set_clip_rect(clip);
    (pen.u, pen.t) = (u, t);
}

/// the card as a 1080×1920 PNG, drawn by the processor away from the window (blocking)
pub(super) fn save_card(d: &Recap, path: &std::path::Path, cache: Option<std::path::PathBuf>, covers: std::path::PathBuf) -> Result<(), String> {
    const W: usize = 1080;
    const H: usize = 1920;
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut images = Images::new(cache, covers);
    let mut renderer = crate::ui::soft::SoftRenderer::new(0x06201d);
    let mut px = vec![0u32; W * H];
    let since = Instant::now();
    // the covers come from the disk or the network: a few passes until they are all here
    let mut done = 0;
    while done < 2 && since.elapsed() < Duration::from_secs(12) {
        images.begin_frame(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
        let input = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
        let out = ctx.run_ui(input, |ui| {
            let mut pen = Pen { p: ui.painter().clone(), images: &mut images, u: 1.0, t: 99.0, drift: 2.0 };
            draw_card(&mut pen, rect, d, 0.0);
        });
        let prims = ctx.tessellate(out.shapes, 1.0);
        renderer.set_textures(&out.textures_delta);
        renderer.render(&prims, 1.0, &mut px, W, H, true);
        renderer.free_textures(&out.textures_delta);
        let mut delta = out.textures_delta;
        delta.clear();
        done = if images.loading() { 0 } else { done + 1 };
        std::thread::sleep(Duration::from_millis(40));
    }
    let rgb: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    image::save_buffer_with_format(path, &rgb, W as u32, H as u32, image::ColorType::Rgb8, image::ImageFormat::Png).map_err(|e| e.to_string())
}

// ---- the window's part ---------------------------------------------------------------------------
