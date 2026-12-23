//! Two widgets that `crate::widgets` does not have yet: a slider and a colour. Like those they show a value of the state and send a command,
//! and tell the view nothing. **They belong there**, beside the others, as soon as that file can take them; then this one goes. Until then it
//! is the only file of the lines that uses egui's own widgets and input.

use std::ops::RangeInclusive;

use eframe::egui;
use tmds_session::{Command, Studio};

/// What a slider goes through.
pub struct Scale {
    pub limits: (f64, f64),
    /// Small values get as much room as large ones.
    pub logarithmic: bool,
    pub decimals: usize,
    pub unit: &'static str,
}

#[cfg(test)]
use crate::widgets::note;
#[cfg(not(test))]
fn note(_: &egui::Response) {}

/// Sends what a gesture makes: all of it is one undo step, from the press until it is let go. A key is a step by itself.
fn send(ui: &egui::Ui, studio: &Studio, is_held: bool, command: Option<Command>) {
    if is_held && ui.input(|i| i.pointer.any_pressed()) {
        studio.begin_drag();
    }
    match command {
        Some(c) if is_held => studio.send_drag(c),
        Some(c) => studio.send(c),
        None => {}
    }
}

/// How many decimals show `now` as it is: a program can choose what the slider itself would not.
fn decimals_of(now: f64, usual: usize) -> usize {
    let is_shown = |d: &usize| (egui::emath::round_to_decimals(now, *d) - now).abs() < 1.0e-6;
    (usual..=3).find(is_shown).unwrap_or(usual)
}

/// What the box with the number takes at most, with the space before it.
fn number_width(ui: &egui::Ui, now: f64, scale: &Scale) -> f32 {
    let (least, most) = scale.limits;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let usual = scale.decimals;
    let all = [
        (least, usual),
        (most, usual),
        (now, decimals_of(now, usual)),
    ];
    let widest = all.map(|(v, decimals)| {
        let text = format!("{v:.decimals$}{}", scale.unit);
        let text = ui
            .painter()
            .layout_no_wrap(text, font.clone(), egui::Color32::WHITE);
        text.size().x
    });
    let space = ui.spacing();
    let least = space.interact_size.x;
    let text = widest.into_iter().fold(0.0, f32::max) + 2.0 * space.button_padding.x;
    text.max(least) + 2.0 * space.item_spacing.x
}

/// A slider that shows `now`, with its name before it and the number behind it, which can be typed as well. What it shows it leaves as it is,
/// also outside `scale` or with more decimals: only a person changes it, and only that keeps to the scale.
pub fn slider<C: Into<Command>>(
    ui: &mut egui::Ui,
    studio: &Studio,
    (name, hover): (&str, &str),
    now: f64,
    scale: &Scale,
    make: impl Fn(f64) -> C,
) {
    ui.horizontal(|ui| {
        let label = ui.label(name);
        let mut v = now;
        let (least, most) = scale.limits;
        let limits: RangeInclusive<f64> = least..=most;
        let slider = egui::Slider::new(&mut v, limits.clone())
            .logarithmic(scale.logarithmic)
            .max_decimals(scale.decimals)
            .clamping(egui::SliderClamping::Edits)
            .show_value(false);
        let room = ui.available_width() - number_width(ui, now, scale);
        ui.spacing_mut().slider_width = room.clamp(40.0, 180.0);
        let rail = ui.add(slider).labelled_by(label.id).on_hover_text(hover);
        // The number is a widget by itself, which can be dragged and typed.
        let number = egui::DragValue::new(&mut v)
            .range(limits)
            .clamp_existing_to_range(false)
            .speed((most - least) / 300.0)
            .max_decimals(decimals_of(now, scale.decimals))
            .suffix(scale.unit)
            .update_while_editing(false);
        let number = ui.add(number).labelled_by(label.id).on_hover_text(hover);
        let mut is_held = false;
        for r in [&rail, &number] {
            note(r);
            is_held |= r.is_pointer_button_down_on() || r.drag_stopped();
        }
        send(ui, studio, is_held, (v != now).then(|| make(v).into()));
    });
}

/// A colour that shows `now`, and opens a card to choose another one.
pub fn colour<C: Into<Command>>(
    ui: &mut egui::Ui,
    studio: &Studio,
    hover: &str,
    now: [u8; 3],
    make: impl Fn([u8; 3]) -> C,
) {
    let mut c = now;
    let r = egui::color_picker::color_edit_button_srgb(ui, &mut c).on_hover_text(hover);
    note(&r);
    // It goes through another kind of colour and back in every frame, which alone is no choice.
    let is_chosen = r.changed() && c != now;
    // The card is a place of its own: what is dragged there does not belong to the button.
    let pointer = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    let is_held = pointer && egui::Popup::is_any_open(ui.ctx());
    send(ui, studio, is_held, is_chosen.then(|| make(c).into()));
}
