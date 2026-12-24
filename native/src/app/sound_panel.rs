//! Speed, pitch and reverb, as the panel over the player and the sound page show them.

use super::*;

/// the panel "Звук, скорость и тон" (src/ui/components/SoundPanel.tsx); true when changed
pub fn sound_panel(ui: &mut Ui) -> bool {
    use crate::store::state::Effects;
    let fx = state::get().effects.read().unwrap().clone();
    let mut next = fx.clone();
    const SPEEDS: [f64; 6] = [0.8, 0.9, 1.0, 1.15, 1.25, 1.35];
    let labels: Vec<String> = SPEEDS.iter().map(|p| if *p == 1.0 { "×1.0".into() } else { format!("×{p}") }).collect();
    let on = SPEEDS.iter().position(|p| (fx.speed - p).abs() < 0.001);
    if let Some(i) = widgets::preset_row(ui, &labels, on) {
        next.speed = SPEEDS[i];
    }
    if let Some(v) = widgets::stepper(ui, "Скорость", fx.speed, &format!("×{:.2}", fx.speed), 0.5, 2.0, 0.01, false) {
        next.speed = (v * 100.0).round() / 100.0;
    }
    // linked: the pitch is the speed's own shift, shown and not set
    let pitch = if fx.linked { 12.0 * fx.speed.log2() } else { fx.pitch };
    let label = if fx.linked { "Тон (идёт за скоростью)" } else { "Тон" };
    let shown = format!("{}{:.1} пт", if pitch > 0.0 { "+" } else { "" }, pitch);
    if let Some(v) = widgets::stepper(ui, label, (pitch * 10.0).round() / 10.0, &shown, -12.0, 12.0, 0.1, fx.linked) {
        next.pitch = (v * 10.0).round() / 10.0;
    }
    if let Some(v) = widgets::toggle_row(ui, "Тон вместе со скоростью", "Как пластинка: быстрее — выше, медленнее — ниже", fx.linked, true) {
        next.linked = v;
    }
    if let Some(v) = widgets::toggle_row(ui, "Оставлять для следующих треков", "Иначе всё сбросится, когда начнётся новый трек", fx.keep, true) {
        next.keep = v;
    }
    if let Some(v) = widgets::toggle_row(ui, "Реверберация", "Объём и пространство, как в зале", fx.reverb, true) {
        next.reverb = v;
    }
    if fx.reverb {
        let pct = (fx.reverb_amount * 100.0).round();
        if let Some(v) = widgets::stepper(ui, "Сила реверберации", pct, &format!("{pct:.0}%"), 0.0, 100.0, 1.0, false) {
            next.reverb_amount = (v / 100.0).clamp(0.0, 1.0);
        }
    }
    if ui.add(egui::Label::new(egui::RichText::new(crate::i18n::t("Сбросить")).font(theme::body(12.5)).color(theme::ink3())).sense(Sense::click())).clicked() {
        next = Effects { speed: 1.0, pitch: 0.0, linked: false, reverb: false, ..next };
    }
    if next != fx {
        state::get().set_effects(|e| *e = next);
        true
    } else {
        false
    }
}
