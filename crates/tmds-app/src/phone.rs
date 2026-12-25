//! Windows as small as a phone's, and sizes for whoever has no mouse (`docs/studio/touch.md`).

use eframe::egui;

use crate::viewers::Panels;

/// As high and wide as something has to be for a finger, in points.
pub const FINGER: f32 = 44.0;

/// How high a row is that has only text, and nothing to press: as egui has it.
pub const TEXT_ROW: f32 = 20.0;

/// How a phone is held: by the shape of the window, and by whether there is a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// There is room for everything, or there is a mouse, with which small things can be hit: no phone.
    No,
    Upright,
    /// On its side, as also a small tablet: there is hardly any height for rows that fingers can hit, so nothing may lie above the picture or below it that
    /// can be beside it.
    Lying,
}

/// Lower than this, rows of buttons for fingers leave too little for the picture: at 1024 x 560 it had 488 x 312 with them, and has 773 x 467 without. A
/// large phone on its side has 440 points, a small tablet 500 to 700.
const LOW: f32 = 700.0;
/// The editor of buttons needs this much, or it leaves only a strip of the picture: at 520 it was 40 points high, at 640 it is 150.
const FOR_THE_EDITOR: f32 = 640.0;

pub fn held(ctx: &egui::Context) -> Held {
    let size = ctx.content_rect().size();
    if size.x < Panels::ONE {
        Held::Upright
    } else if !has_mouse(ctx) && size.y < LOW && size.y < size.x {
        Held::Lying
    } else {
        Held::No
    }
}

fn fingers_id() -> egui::Id {
    egui::Id::unique("this device is used with fingers")
}

/// What the browser says: the device has no mouse, as phones and tablets. A laptop whose screen can be touched, too, has one.
#[cfg(any(target_arch = "wasm32", test))]
pub fn has_no_mouse(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(fingers_id(), true));
}

/// Whether somebody may have one, and keys: as long as nobody has said that there is none.
pub fn has_mouse(ctx: &egui::Context) -> bool {
    !ctx.data(|d| d.get_temp(fingers_id())).unwrap_or(false)
}

/// Whether fingers do it: things are larger then.
pub fn is_for_fingers(ctx: &egui::Context) -> bool {
    held(ctx) == Held::Upright || !has_mouse(ctx)
}

/// Whether there is no room for the editor of buttons, which a phone has that is turned upright.
pub fn is_too_low_to_edit(ctx: &egui::Context) -> bool {
    held(ctx) == Held::Lying && ctx.content_rect().height() < FOR_THE_EDITOR
}

fn said_id() -> egui::Id {
    egui::Id::unique("a phone has said something")
}

/// On a phone messages come one after the other, or nothing is left of the picture. This one is there in this turn.
pub fn says(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(said_id(), pass));
}

/// Whether another message has the place in this turn. Never where there is room for all of them.
pub fn has_said(ctx: &egui::Context) -> bool {
    let last: Option<u64> = ctx.data(|d| d.get_temp(said_id()));
    held(ctx) != Held::No && last == Some(ctx.cumulative_pass_nr())
}

fn wants_id() -> egui::Id {
    egui::Id::unique("a phone has to say that something is not stored")
}

/// The view that is shown has to say that something is not stored: before whatever only tells that something has worked.
pub fn wants(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(wants_id(), pass));
}

/// Whether it has, as of the last turn: the app speaks before the view.
pub fn is_wanted(ctx: &egui::Context) -> bool {
    let last: Option<u64> = ctx.data(|d| d.get_temp(wants_id()));
    last.is_some_and(|pass| ctx.cumulative_pass_nr() <= pass + 1)
}

/// What opens over the rest, as high as the window lets it be: the rest of it scrolls. With a mouse nothing is so high.
pub fn scrolls<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    scrolls_above(ui, 0.0, add)
}

/// The same, with so much below it that is always seen.
pub fn scrolls_above<R>(ui: &mut egui::Ui, below: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if !is_for_fingers(ui.ctx()) {
        return add(ui);
    }
    let most = (ui.ctx().content_rect().height() - 32.0 - below).max(60.0);
    let mut area = egui::ScrollArea::vertical().max_height(most);
    // It begins at the top each time it opens.
    let id = ui.scope_id().with("open since");
    let pass = ui.ctx().cumulative_pass_nr();
    let last: u64 = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    ui.data_mut(|d| d.insert_temp(id, pass));
    if last + 1 < pass {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show(ui, add).inner
}

/// Clicks count however long they take. egui forgets those of more than 0.8 seconds, by the pictures and not by the finger: a tap while a slow device was
/// loading something was lost. Nothing here means anything else by a long press.
pub fn is_patient(ctx: &egui::Context) {
    ctx.options_mut(|o| o.input_options.max_click_duration = f64::INFINITY);
}

/// This, or as large as a finger needs it.
pub fn at_least(ui: &egui::Ui, size: f32) -> f32 {
    if is_for_fingers(ui.ctx()) {
        size.max(FINGER)
    } else {
        size
    }
}

/// In a list that has opened: egui takes the room around a word away there.
pub fn dress_list(ui: &mut egui::Ui) {
    if is_for_fingers(ui.ctx()) {
        ui.spacing_mut().button_padding = ROOM;
    }
}

/// Around the words on a button, for a finger.
const ROOM: egui::Vec2 = egui::vec2(13.0, 4.0);

/// For views that count on the usual sizes: they are for looking into the game, and nobody needs them on the way to a race.
pub fn dress_usual(ui: &mut egui::Ui) {
    *ui.spacing_mut() = egui::style::Spacing::default();
}

/// For the editor of buttons, which is made for a large screen and has more of them than fit in this size.
pub fn dress_small(ui: &mut egui::Ui) {
    if held(ui.ctx()) == Held::No {
        return;
    }
    dress_usual(ui);
    // Where there is some height, a little more.
    if ui.ctx().content_rect().height() > 780.0 {
        ui.spacing_mut().interact_size.y = 30.0;
        ui.spacing_mut().button_padding = egui::vec2(6.0, 3.0);
    }
}

/// Lines of text only, in a row that wraps: as close to each other as text is.
pub fn dress_text(ui: &mut egui::Ui) {
    ui.spacing_mut().interact_size.y = TEXT_ROW;
}

/// Makes everything large enough for a finger, or as it was. To be called before each pass.
pub fn dress(ctx: &egui::Context) {
    let is_large = is_for_fingers(ctx);
    if (ctx.global_style().spacing.interact_size.y >= FINGER) == is_large {
        return;
    }
    let mut s = egui::style::Spacing::default();
    if is_large {
        s.interact_size.y = FINGER;
        s.button_padding = ROOM;
        s.item_spacing = egui::vec2(6.0, 4.0);
        (s.icon_width, s.icon_width_inner, s.icon_spacing) = (22.0, 13.0, 7.0);
    }
    ctx.all_styles_mut(|style| {
        style.spacing = s.clone();
        // A finger that is on a text wants to move the page.
        style.interaction.selectable_labels = !is_large;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_phone_is() {
        let ctx = egui::Context::default();
        let of = |w: f32, h: f32| {
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(w, h),
                    )),
                    ..Default::default()
                };
                dress(&ctx);
                ctx.run_ui(input, |_| {}).textures_delta.clear();
            }
            dress(&ctx);
            (held(&ctx), ctx.global_style().spacing.interact_size.y)
        };
        let usual = egui::style::Spacing::default().interact_size.y;
        assert_eq!(usual, TEXT_ROW);
        for (w, h) in [(360.0, 640.0), (390.0, 664.0), (430.0, 932.0)] {
            assert_eq!(of(w, h), (Held::Upright, FINGER), "{w} x {h}");
        }
        // A laptop with large letters has such a window, and a mouse: all is as usual.
        for (w, h) in [(844.0, 390.0), (910.0, 430.0)] {
            assert_eq!(of(w, h), (Held::No, usual), "{w} x {h}");
        }
        // And back: nothing of it stays.
        for (w, h) in [
            (1280.0, 400.0),
            (1000.0, 700.0),
            (820.0, 1180.0),
            (600.0, 500.0),
        ] {
            assert_eq!(of(w, h), (Held::No, usual), "{w} x {h}");
        }
    }
}
