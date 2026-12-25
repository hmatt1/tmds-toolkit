//! The widgets of views that have moved to the session. Each shows a value of the state and sends a command; none tells the view
//! what was clicked, so a view cannot act on it in another way (`docs/studio/session.md` §4).
//!
//! Only this file, `keys.rs` and the views that have not moved yet may use egui's own widgets and input: `clippy.toml` forbids it
//! elsewhere. In tests each widget notes the command it sends, and [`check`] looks for widgets that did not.

#![allow(clippy::disallowed_methods)]

use std::ops::RangeInclusive;

use eframe::egui;
use tmds_session::{Command, Studio};

use crate::model_view::camera::{Orbit, Pointer};

/// Where a view puts its widgets: a place in the window, and the session their commands go to.
pub struct Widgets<'a> {
    pub ui: &'a mut egui::Ui,
    studio: &'a Studio,
    /// Whether the buttons that come next can be pressed.
    pub enabled: bool,
}

/// One of several choices.
pub struct Choice<'a> {
    pub text: &'a str,
    pub chosen: bool,
    /// Why it cannot be chosen, if so.
    pub disabled: Option<&'a str>,
    pub hover: Option<&'a str>,
}

/// What there is to paint of a timeline.
pub struct Rail {
    /// Where the moments are: the first at the left, the last at the right.
    pub rect: egui::Rect,
    /// The moment to show: the one that is just being chosen, or the clock's.
    pub at: f64,
    pub focused: bool,
    pub look: egui::style::WidgetVisuals,
    response: egui::Response,
}

impl Rail {
    /// Where the pointer is.
    pub fn pointer(&self) -> Option<egui::Pos2> {
        self.response.hover_pos()
    }

    pub fn tooltip(self, text: String) {
        self.response.on_hover_text_at_pointer(text);
    }
}

/// What a slider goes through, whatever it is for.
pub struct Scale {
    pub limits: (f64, f64),
    /// Small values get as much room as large ones.
    pub logarithmic: bool,
    pub decimals: usize,
    pub unit: &'static str,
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

/// How far a press on a surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Moved,
    Up,
}

/// How something in a list was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// It alone.
    Only,
    /// With Ctrl: it as well, or not any more.
    Also,
    /// With Shift: all up to it.
    UpTo,
}

/// The mouse or a finger on a surface.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub at: egui::Pos2,
    pub phase: Phase,
    /// With the end: it has not moved on the way.
    pub clicked: bool,
    pub shift: bool,
}

/// What else is done on a surface.
pub struct On {
    /// Where the pointer is.
    pub pointer: Option<egui::Pos2>,
    /// The wheel: 1 is nothing, more is nearer; and how many points to go along.
    pub zoom: f32,
    pub along: f32,
    pub focused: bool,
}

/// What somebody does over a picture in which they build.
pub struct Over {
    /// Where the mouse is. A finger is nowhere once it is lifted.
    pub pointer: Option<egui::Pos2>,
    /// A click of the main button, or a tap.
    pub clicked: Option<egui::Pos2>,
    /// The mouse holds its main button: where that went down, and where it is now.
    pub held: Option<[egui::Pos2; 2]>,
    pub by_touch: bool,
    /// How far the view is turned and moved, in points.
    pub turn: egui::Vec2,
    pub pan: egui::Vec2,
    /// In wheel points, and where the wheel or the fingers are.
    pub zoom: f32,
    pub zoom_at: Option<egui::Pos2>,
    pub shift: bool,
    /// Seconds: the time of this frame, and since the last one.
    pub now: f64,
    pub dt: f32,
    pub response: egui::Response,
}

/// The sign of what opens a list or a card, on its button. Painted, because egui's fonts show a box instead.
fn small_arrow(ui: &egui::Ui, at: egui::Pos2, color: egui::Color32, on: &egui::Response) {
    let color = match on.enabled() {
        true => color,
        false => ui.visuals().disable(color),
    };
    let corners = [(-3.5, -2.0), (3.5, -2.0), (0.0, 2.5)];
    let corners = corners.map(|(x, y)| at + egui::vec2(x, y));
    let none = egui::Stroke::NONE;
    ui.painter()
        .add(egui::Shape::convex_polygon(corners.into(), color, none));
}

/// A link to a page of the project, as high as a finger needs it. It changes nothing here.
pub fn link(ui: &mut egui::Ui, text: &str, page: crate::site::Page, hover: &str) {
    let color = ui.visuals().hyperlink_color;
    let words = egui::RichText::new(text).color(color);
    let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
    let button = egui::Button::new(words).frame(false).min_size(least);
    let link = ui.add(button).on_hover_text(hover);
    link.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, text));
    if link
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        ui.ctx().open_url(egui::OpenUrl::new_tab(page.url()));
    }
}

/// A button that opens a list or a panel, with a small arrow, for what only this window has. `wide`: at most.
pub fn opens(ui: &mut egui::Ui, text: &str, is_open: bool, wide: f32) -> egui::Response {
    let padding = ui.spacing().button_padding.x;
    let r = ui.scope(|ui| {
        ui.set_max_width(wide);
        // Room for the arrow.
        let text = format!("{text}    ");
        ui.add(egui::Button::new(text).selected(is_open).truncate())
    });
    let r = r.inner;
    let color = ui.style().interact_selectable(&r, is_open).text_color();
    let at = r.rect.right_center() - egui::vec2(padding, 0.0);
    small_arrow(ui, at, color, &r);
    r
}

/// The room at both ends of a timeline, for its knob.
const KNOB: f32 = 9.0;

impl<'a> Widgets<'a> {
    pub fn new(ui: &'a mut egui::Ui, studio: &'a Studio) -> Self {
        Self {
            ui,
            studio,
            enabled: true,
        }
    }

    /// Whose commands these are.
    pub fn studio(&self) -> &'a Studio {
        self.studio
    }

    /// Everything that can be dragged calls this in every frame it is held, whether it sends something or not: what it sends with
    /// [`Studio::send_drag`] until it is let go is one undo step.
    fn held(&self) {
        if self.ui.input(|i| i.pointer.any_pressed()) {
            self.studio.begin_drag();
        }
    }

    /// A button.
    pub fn button<C: Into<Command>>(
        &mut self,
        button: egui::Button<'_>,
        hover: &str,
        make: impl Fn() -> C,
    ) -> egui::Rect {
        let r = self.add(button, hover);
        if r.clicked() {
            self.studio.send(make());
        }
        r.rect
    }

    /// The same. Whether the next click or key is likely to be meant for it: it is held, or has the keyboard.
    pub fn button_near<C: Into<Command>>(
        &mut self,
        button: egui::Button<'_>,
        hover: &str,
        make: impl Fn() -> C,
    ) -> bool {
        let r = self.add(button, hover);
        if r.clicked() {
            self.studio.send(make());
        }
        r.hovered() || r.is_pointer_button_down_on() || r.has_focus()
    }

    fn add(&mut self, button: egui::Button<'_>, hover: &str) -> egui::Response {
        let mut r = self.ui.add_enabled(self.enabled, button);
        if !hover.is_empty() {
            r = r.on_hover_text(hover).on_disabled_hover_text(hover);
        }
        note(&r);
        r
    }

    /// Only the room for a button that is not there now, so that nothing moves when it comes.
    pub fn room_for(&mut self, button: egui::Button<'_>) {
        note(&self.ui.add_visible(false, button));
    }

    /// A button that does several things, one after the other.
    pub fn button_for_all(
        &mut self,
        button: egui::Button<'_>,
        hover: &str,
        commands: impl IntoIterator<Item = Command>,
    ) {
        if self.add(button, hover).clicked() {
            for c in commands {
                self.studio.send(c);
            }
        }
    }

    /// A button for something that only this window has, like opening a card. Whether it was pressed.
    pub fn button_here(&mut self, button: egui::Button<'_>, hover: &str) -> bool {
        self.add(button, hover).clicked()
    }

    /// The same, and where it is.
    pub fn button_at(&mut self, button: egui::Button<'_>, hover: &str) -> (egui::Rect, bool) {
        let r = self.add(button, hover);
        (r.rect, r.clicked())
    }

    /// A small button with an arrow down, which opens a card. `name`: for whoever does not see where it is. Whether it was pressed.
    pub fn arrow_here(&mut self, size: egui::Vec2, is_open: bool, name: &str, hover: &str) -> bool {
        let button = egui::Button::new("").selected(is_open).min_size(size);
        let before = std::mem::replace(&mut self.ui.spacing_mut().button_padding.x, 0.0);
        let r = self.add(button, hover);
        self.ui.spacing_mut().button_padding.x = before;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_open, name));
        let color = self
            .ui
            .style()
            .interact_selectable(&r, is_open)
            .text_color();
        small_arrow(self.ui, r.rect.center(), color, &r);
        r.clicked()
    }

    /// Another name for something: a button, and then a field with `typed` in it, at first `now`. Enter or the button beside it sends what
    /// is there; Escape leaves it as it was.
    pub fn rename<C: Into<Command>>(
        &mut self,
        typed: &mut Option<String>,
        now: &str,
        most: usize,
        make: impl Fn(String) -> C,
    ) {
        let Some(text) = typed else {
            if self.add(egui::Button::new("Rename"), "").clicked() {
                *typed = Some(now.to_owned());
            }
            return;
        };
        let is_new = text == now;
        let edit = egui::TextEdit::singleline(text)
            .char_limit(most)
            .desired_width(180.0);
        let r = self.ui.add(in_the_middle(self.ui, edit));
        note(&r);
        if is_new && !r.has_focus() && !r.lost_focus() {
            r.request_focus();
        }
        let key = |k| self.ui.input(|i| i.key_pressed(k));
        let (enter, escape) = (key(egui::Key::Enter), key(egui::Key::Escape));
        let entered = r.lost_focus() && enter;
        let has_name = !text.trim().is_empty();
        let save = self
            .ui
            .add_enabled(has_name, egui::Button::new("Save name"));
        note(&save);
        let cancel = self.ui.button("Cancel");
        note(&cancel);
        if has_name && (entered || save.clicked()) {
            self.studio.send(make(text.clone()));
            *typed = None;
        } else if cancel.clicked() || escape {
            *typed = None;
        }
    }

    /// A checkbox that shows `now`.
    pub fn checkbox<C: Into<Command>>(
        &mut self,
        now: bool,
        text: String,
        make: impl Fn(bool) -> C,
    ) {
        self.checkbox_with(now, text, "", make);
    }

    /// The same with an explanation.
    pub fn checkbox_with<C: Into<Command>>(
        &mut self,
        now: bool,
        text: String,
        hover: &str,
        make: impl Fn(bool) -> C,
    ) {
        let mut on = now;
        let mut r = self.ui.checkbox(&mut on, text);
        if !hover.is_empty() {
            r = r.on_hover_text(hover);
        }
        note(&r);
        if on != now {
            self.studio.send(make(on));
        }
    }

    /// The button of what is chosen among others: it opens a list, which stays until somebody clicks beside it. Opening it is this window's own
    /// business. It is no wider than a button with that text alone, so that nothing moves when a button becomes one of these.
    pub fn chosen_list(&mut self, text: &str, hover: &str, add: impl FnOnce(&mut Widgets<'_>)) {
        self.opens_list(text, hover, [true, false], add);
    }

    /// The same for a list of things to do, of which none is chosen.
    pub fn menu(&mut self, text: &str, hover: &str, add: impl FnOnce(&mut Widgets<'_>)) {
        self.opens_list(text, hover, [false, false], add);
    }

    /// The same for a list of which somebody wants one thing: a camera, or something that is done. `is_chosen`: `text` is what is chosen now. On a phone it
    /// closes with the first click, since it covers the picture there.
    pub fn list(
        &mut self,
        text: &str,
        hover: &str,
        is_chosen: bool,
        add: impl FnOnce(&mut Widgets<'_>),
    ) {
        let closes = crate::phone::held(self.ui.ctx()) != crate::phone::Held::No;
        self.opens_list(text, hover, [is_chosen, closes], add);
    }

    fn opens_list(
        &mut self,
        text: &str,
        hover: &str,
        [is_chosen, closes]: [bool; 2],
        add: impl FnOnce(&mut Widgets<'_>),
    ) {
        let before = self.ui.spacing().clone();
        let wide = before.button_padding.x;
        self.ui.spacing_mut().button_padding.x = wide * 0.375;
        // Room for the arrow.
        let least = egui::vec2(crate::phone::at_least(self.ui, 0.0), 0.0);
        let button = egui::Button::new(format!("{text}   "))
            .selected(is_chosen)
            .min_size(least);
        let r = self.add(button, hover);
        *self.ui.spacing_mut() = before;
        let at = r.rect.right_center() - egui::vec2(wide * 0.375 + 4.0, 0.0);
        let color = self.ui.style().interact_selectable(&r, is_chosen);
        small_arrow(self.ui, at, color.text_color(), &r);
        let studio = self.studio;
        let closes = match closes {
            true => egui::PopupCloseBehavior::CloseOnClick,
            false => egui::PopupCloseBehavior::CloseOnClickOutside,
        };
        egui::Popup::menu(&r).close_behavior(closes).show(|ui| {
            crate::phone::dress_list(ui);
            crate::phone::scrolls(ui, |ui| add(&mut Widgets::new(ui, studio)));
        });
    }

    /// One for something that only this window has.
    pub fn checkbox_here(&mut self, on: &mut bool, text: &str, hover: &str) {
        let r = self.ui.checkbox(on, text);
        note(&r.on_hover_text(hover));
    }

    /// One for something that only this window has. Whether it was chosen just now; the list closes then.
    pub fn choice_here(&mut self, chosen: bool, text: &str) -> bool {
        let r = self.ui.add(egui::Button::selectable(chosen, text));
        note(&r);
        if r.clicked() {
            self.ui.close();
        }
        r.clicked()
    }

    pub fn choice<C: Into<Command>>(&mut self, c: Choice<'_>, make: impl Fn() -> C) {
        let least = egui::vec2(crate::phone::at_least(self.ui, 0.0), 0.0);
        let button = egui::Button::selectable(c.chosen, c.text).min_size(least);
        let can = self.enabled && c.disabled.is_none();
        let mut r = self.ui.add_enabled(can, button);
        if let Some(why) = c.disabled {
            r = r.on_disabled_hover_text(why);
        }
        if let Some(hover) = c.hover {
            r = r.on_hover_text(hover);
        }
        note(&r);
        if r.clicked() {
            self.studio.send(make());
        }
    }

    /// A timeline from `start` to `end` in the place `rect`. Pressing it goes there and holds the clock. While it has the keyboard, the
    /// arrow keys are its own (`keys.rs`).
    pub fn timeline<C: Into<Command>>(
        &mut self,
        (id, rect): (egui::Id, egui::Rect),
        now: f64,
        (start, end): (f64, f64),
        make: impl Fn(f64) -> C,
    ) -> Rail {
        let sense = if end > start {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::hover()
        };
        let r = self.ui.interact(rect, id, sense);
        note(&r);
        let rail = rect.shrink2(egui::vec2(KNOB, 0.0));
        let mut at = now;
        if r.is_pointer_button_down_on() {
            self.held();
            self.studio.tell_held();
            r.request_focus();
            if let Some(p) = r.interact_pointer_pos() {
                let share = f64::from((p.x - rail.left()) / rail.width().max(1.0));
                at = (start + share * (end - start)).round().clamp(start, end);
                // Held still, it says nothing: the clock is there already.
                if at != now {
                    self.studio.send_drag(make(at));
                }
            }
        }
        if r.has_focus() {
            let filter = egui::EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            };
            self.ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        r.widget_info(|| {
            let seconds = at * f64::from(tmds_core::ghosts::TICK) / 4096.0;
            egui::WidgetInfo::slider(end > start, seconds, "Time")
        });
        Rail {
            rect: rail,
            at,
            focused: r.has_focus(),
            look: *self.ui.style().interact(&r),
            response: r,
        }
    }

    /// A slider that shows `now`, with its name before it if it has one, and the number behind it, which can be typed as well. All of a drag is one undo
    /// step, and a key is one by itself. What it shows it leaves as it is, also outside `scale` or with more decimals: only a person changes it,
    /// and only that keeps to the scale. (egui's own slider rounds in every frame what it is given, which would be a change that nobody has made.)
    pub fn slider<C: Into<Command>>(
        &mut self,
        (name, hover): (&str, &str),
        now: f64,
        scale: &Scale,
        make: impl Fn(f64) -> C,
    ) {
        let (studio, enabled) = (self.studio, self.enabled);
        self.ui.horizontal(|ui| {
            let label = (!name.is_empty()).then(|| ui.label(name).id);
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
            let mut rail = ui.add_enabled(enabled, slider).on_hover_text(hover);
            // The number is a widget by itself, which can be dragged and typed.
            let number = egui::DragValue::new(&mut v)
                .range(limits)
                .clamp_existing_to_range(false)
                .speed((most - least) / 300.0)
                .max_decimals(decimals_of(now, scale.decimals))
                .suffix(scale.unit)
                .update_while_editing(false);
            let mut number = ui.add_enabled(enabled, number).on_hover_text(hover);
            if let Some(label) = label {
                (rail, number) = (rail.labelled_by(label), number.labelled_by(label));
            }
            let mut is_held = false;
            for r in [&rail, &number] {
                note(r);
                is_held |= r.is_pointer_button_down_on() || r.drag_stopped();
            }
            let w = Widgets::new(ui, studio);
            w.send_held(is_held, (v != now).then(|| make(v).into()));
        });
    }

    /// A colour that shows `now`, and opens a card to choose another one.
    pub fn colour<C: Into<Command>>(
        &mut self,
        hover: &str,
        now: [u8; 3],
        make: impl Fn([u8; 3]) -> C,
    ) {
        let mut c = now;
        let r = egui::color_picker::color_edit_button_srgb(self.ui, &mut c).on_hover_text(hover);
        note(&r);
        // It goes through another kind of colour and back in every frame, which alone is no choice.
        let is_chosen = r.changed() && c != now;
        // The card is a place of its own: what is dragged there does not belong to the button.
        let input = |i: &egui::InputState| i.pointer.any_down() || i.pointer.any_released();
        let is_held = self.ui.input(input) && egui::Popup::is_any_open(self.ui.ctx());
        self.send_held(is_held, is_chosen.then(|| make(c).into()));
    }

    /// Sends what a gesture makes: all of it is one undo step, from the press until it is let go. A key is a step by itself.
    fn send_held(&self, is_held: bool, command: Option<Command>) {
        if is_held {
            self.held();
        }
        match command {
            Some(c) if is_held => self.studio.send_drag(c),
            Some(c) => self.studio.send(c),
            None => {}
        }
    }

    /// A place of a list that is clicked on to select what it shows. `make` is told how. Whether the pointer is on it.
    pub fn pick<C: Into<Command>>(
        &mut self,
        (id, rect): (egui::Id, egui::Rect),
        name: &str,
        selected: bool,
        make: impl Fn(Pick) -> C,
    ) -> bool {
        let r = self.ui.interact(rect, id, egui::Sense::click());
        note(&r);
        if r.clicked() {
            let m = self.ui.input(|i| i.modifiers);
            self.studio.send(make(match (m.shift, m.command || m.ctrl) {
                (true, _) => Pick::UpTo,
                (_, true) => Pick::Also,
                _ => Pick::Only,
            }));
        }
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, name)
        });
        r.hovered()
    }

    /// A box without a text in the middle of a place of its own. `name`: for whoever does not see where it is.
    pub fn switch<C: Into<Command>>(
        &mut self,
        (id, rect): (egui::Id, egui::Rect),
        now: bool,
        name: &str,
        make: impl Fn(bool) -> C,
    ) {
        let r = self.ui.interact(rect, id, egui::Sense::click());
        note(&r);
        if r.clicked() {
            self.studio.send(make(!now));
        }
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, now, name));
        let look = *self.ui.style().interact(&r);
        let at = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(15.0));
        let p = self.ui.painter();
        p.rect(
            at,
            3.0,
            look.bg_fill,
            look.bg_stroke,
            egui::StrokeKind::Inside,
        );
        if now {
            let point = |x: f32, y: f32| at.min + egui::vec2(x, y);
            let way = vec![point(3.5, 7.5), point(6.5, 11.0), point(11.5, 4.0)];
            p.add(egui::Shape::line(
                way,
                egui::Stroke::new(1.8, look.fg_stroke.color),
            ));
        }
    }

    /// One of several of which one is chosen, as a circle.
    pub fn circle<C: Into<Command>>(
        &mut self,
        (id, rect): (egui::Id, egui::Rect),
        now: bool,
        (name, hover): (&str, &str),
        make: impl Fn() -> C,
    ) {
        let r = self
            .ui
            .interact(rect, id, egui::Sense::click())
            .on_hover_text(hover);
        note(&r);
        if r.clicked() && !now {
            self.studio.send(make());
        }
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, now, name));
        let look = *self.ui.style().interact(&r);
        let p = self.ui.painter();
        let edge = egui::Stroke::new(1.0, self.ui.visuals().weak_text_color());
        p.circle(rect.center(), 7.0, look.bg_fill, edge);
        if now {
            let fill = self.ui.visuals().selection.stroke.color;
            p.circle_filled(rect.center(), 4.0, fill);
        }
    }

    /// A field for a text that only this window has, like what to look for.
    pub fn field_here(&mut self, id: egui::Id, width: f32, hint: &str, text: &mut String) {
        let field = egui::TextEdit::singleline(text)
            .id(id)
            .desired_width(width)
            .char_limit(64)
            .hint_text(hint);
        note(&self.ui.add(in_the_middle(self.ui, field)));
    }

    /// The name of something, to be typed over. It is sent when somebody is done with it: with Enter, or by going elsewhere. Escape leaves it as it
    /// was, and so does an empty one. `id`: another one for each thing that has a name.
    pub fn name_field<C: Into<Command>>(
        &mut self,
        (id, width): (egui::Id, f32),
        now: &str,
        hover: &str,
        make: impl Fn(String) -> C,
    ) {
        let typed = self.ui.data(|d| d.get_temp::<String>(id));
        let mut text = typed.unwrap_or_else(|| now.to_owned());
        let field = egui::TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(width)
            .char_limit(64);
        let r = self.ui.add(in_the_middle(self.ui, field));
        let r = r.on_hover_text(hover);
        note(&r);
        if r.has_focus() {
            self.ui.data_mut(|d| d.insert_temp(id, text));
            return;
        }
        if r.lost_focus() {
            let is_left = self.ui.input(|i| i.key_pressed(egui::Key::Escape));
            let name = text.trim();
            if !is_left && !name.is_empty() && name != now {
                self.studio.send(make(name.to_owned()));
            }
        }
        self.ui.data_mut(|d| d.remove::<String>(id));
    }

    /// A place that somebody draws on with the mouse or a finger. `touch` is told what they do, and what comes of that is to be sent with
    /// [`Studio::send_drag`]: all of it from the press until it is let go is one undo step. The clock is held meanwhile. While it has the
    /// keyboard, the arrow keys are its own (`keys.rs`). `tip`: what is said about a place on it, if anything.
    pub fn surface<'t>(
        &mut self,
        (id, rect): (egui::Id, egui::Rect),
        name: &str,
        tip: impl Fn(egui::Pos2) -> Option<&'t str>,
        mut touch: impl FnMut(Touch),
    ) -> On {
        let mut r = self.ui.interact(rect, id, egui::Sense::click_and_drag());
        if let Some(tip) = r.hover_pos().and_then(tip) {
            r = r.on_hover_text_at_pointer(tip);
        }
        note(&r);
        let is_down = r.is_pointer_button_down_on();
        let is_up = r.drag_stopped() || r.clicked();
        if is_down || is_up {
            self.held();
            let with_shift = |e: &egui::Event| matches!(e, egui::Event::PointerButton { modifiers, .. } if modifiers.shift);
            let input = |i: &egui::InputState| {
                let shift = i.modifiers.shift || i.events.iter().any(with_shift);
                (i.pointer.any_pressed(), shift)
            };
            let (pressed, shift) = self.ui.input(input);
            if let Some(at) = r.interact_pointer_pos() {
                let phase = match (is_up, pressed) {
                    (true, _) => Phase::Up,
                    (_, true) => Phase::Down,
                    _ => Phase::Moved,
                };
                touch(Touch {
                    at,
                    phase,
                    clicked: r.clicked(),
                    shift,
                });
            }
        }
        if is_down {
            self.studio.tell_held();
            r.request_focus();
        }
        if r.has_focus() {
            let filter = egui::EventFilter {
                horizontal_arrows: true,
                escape: true,
                ..Default::default()
            };
            self.ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, name));
        let pointer = r.hover_pos();
        let (scrolled, zoomed) = match pointer {
            Some(_) => self.ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta())),
            None => (egui::Vec2::ZERO, 1.0),
        };
        On {
            pointer,
            // Shift makes egui turn the wheel sideways.
            zoom: zoomed * (scrolled.y * 0.006).exp(),
            along: scrolled.x,
            focused: r.has_focus(),
        }
    }

    /// A picture that is a button. `paint` draws it, on the ground that the button has. Whether it was pressed.
    pub fn picture_here(
        &mut self,
        size: egui::Vec2,
        chosen: bool,
        name: &str,
        hover: &str,
        paint: impl FnOnce(&egui::Painter, egui::Rect),
    ) -> bool {
        let (rect, r) = self.ui.allocate_exact_size(size, egui::Sense::click());
        note(&r);
        if self.ui.is_rect_visible(rect) {
            let look = self.ui.style().interact_selectable(&r, chosen);
            self.ui.painter().rect_filled(rect, 6.0, look.bg_fill);
            if chosen || r.has_focus() || r.hovered() {
                let edge = if chosen {
                    look.fg_stroke
                } else {
                    look.bg_stroke
                };
                let inside = egui::StrokeKind::Inside;
                self.ui.painter().rect_stroke(rect, 6.0, edge, inside);
            }
            paint(self.ui.painter(), rect);
        }
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
        let clicked = r.clicked();
        if !hover.is_empty() {
            r.on_hover_text(hover);
        }
        clicked
    }

    /// A picture in which somebody builds. Only a click builds: dragging turns the view, or moves it with the middle button or Shift. With a finger, one
    /// turns, and two move and zoom. It has the keyboard as long as nothing else has.
    pub fn building_place(&mut self, (id, rect): (egui::Id, egui::Rect), name: &str) -> Over {
        use egui::PointerButton::{Primary, Secondary};
        let r = self.ui.interact(rect, id, egui::Sense::click_and_drag());
        note(&r);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, name));
        if r.is_pointer_button_down_on() || self.ui.memory(|m| m.focused()).is_none() {
            r.request_focus();
        }
        // Whoever clicks beside an open menu closes it, and wants nothing else.
        let beside_menu = id.with("beside a menu");
        if self.ui.input(|i| i.pointer.any_pressed()) {
            let is_open = egui::Popup::is_any_open(self.ui.ctx());
            self.ui.data_mut(|d| d.insert_temp(beside_menu, is_open));
        }
        let of_last_touch = id.with("by touch");
        let was = self.ui.data(|d| d.get_temp(of_last_touch)).unwrap_or(false);
        let (by_touch, fingers, shift, wheel, now, dt) = self.ui.input(|i| {
            let has = |f: fn(&egui::Event) -> bool| i.events.iter().any(f);
            let touched = i.any_touches() || has(|e| matches!(e, egui::Event::Touch { .. }));
            // A finger is told as a mouse, too, so only a move without a touch is one of a mouse.
            let moved = has(|e| matches!(e, egui::Event::PointerMoved(_)));
            let d = i.smooth_scroll_delta;
            // Shift turns the wheel sideways; a pinch (or Ctrl + wheel) is a factor.
            let wheel = if d.y == 0.0 { d.x } else { d.y };
            let wheel = wheel + i.zoom_delta().max(1e-3).ln() * 500.0;
            let shift = i.modifiers.shift;
            let by_touch = touched || was && !moved;
            (by_touch, i.multi_touch(), shift, wheel, i.time, i.stable_dt)
        });
        self.ui.data_mut(|d| d.insert_temp(of_last_touch, by_touch));
        let hover = r.hover_pos();
        let zero = egui::Vec2::ZERO;
        let (mut turn, mut pan) = (zero, zero);
        if let Some(f) = fingers {
            pan = f.translation_delta;
        } else if (r.dragged_by(Secondary) || r.dragged_by(Primary)) && !shift {
            turn = r.drag_delta();
        } else if r.dragged() {
            pan = r.drag_delta();
        }
        let clicked = r.clicked().then(|| r.interact_pointer_pos()).flatten();
        let is_free = !self.ui.data(|d| d.get_temp(beside_menu)).unwrap_or(false);
        let clicked = clicked.filter(|_| is_free);
        let is_held = is_free && !by_touch && r.is_pointer_button_down_on();
        let held = is_held.then(|| {
            let of = |i: &egui::InputState| i.pointer.press_origin().zip(i.pointer.latest_pos());
            self.ui
                .input(|i| of(i).filter(|_| i.pointer.primary_down()))
        });
        Over {
            pointer: hover.filter(|_| !by_touch),
            clicked: clicked.filter(|p| rect.contains(*p)),
            held: held.flatten().map(|(from, now)| [from, now]),
            by_touch,
            turn,
            pan,
            zoom: if hover.is_some() || fingers.is_some() {
                wheel
            } else {
                0.0
            },
            zoom_at: fingers.map(|f| f.center_pos).or(hover),
            shift,
            now,
            dt: dt.clamp(0.0, 0.1),
            response: r,
        }
    }

    /// A whole number that is typed or pulled: the new one, if it is another. What is to come of it is sent with
    /// [`Studio::send_drag`], as for [`Widgets::surface`]. A number outside its limits is shown as it is and stays until somebody changes it:
    /// showing something is no edit.
    pub fn step_field(
        &mut self,
        name: &str,
        hover: &str,
        now: i32,
        (least, most): (i32, i32),
    ) -> Option<i32> {
        let label = self.ui.add(egui::Label::new(name).selectable(false));
        let mut v = now;
        let field = egui::DragValue::new(&mut v)
            .range(least..=most.max(least))
            .clamp_existing_to_range(false)
            .speed(0.2)
            .update_while_editing(false);
        let r = self.ui.add(field).labelled_by(label.id);
        let r = r.on_hover_text(hover);
        note(&r);
        let is_new = r.changed() && v != now;
        if r.is_pointer_button_down_on() || r.drag_stopped() {
            self.held();
        } else if is_new {
            // Typed: a step by itself.
            self.studio.begin_drag();
        }
        is_new.then_some(v)
    }

    /// Turns a camera that goes round something, by dragging `response`, the wheel and the arrow keys. It starts from how the camera is
    /// now, and sends how it should be.
    pub fn turn<C: Into<Command>>(
        &mut self,
        response: &egui::Response,
        now: Orbit,
        make: impl Fn(Orbit) -> C,
    ) {
        if response.is_pointer_button_down_on() {
            self.held();
        }
        let pointer = Pointer::read(self.ui, response);
        let mut o = now;
        let keys = o.apply_keys(self.ui, response);
        // Any button turns: the camera stays with its car.
        let round = Pointer {
            turning: pointer.turning || pointer.panning,
            panning: false,
            ..pointer
        };
        if o.apply(&round, 0.7, 1.0) || keys.turned || keys.zoomed {
            self.studio.send_drag(make(o));
        }
    }
}

/// [`Widgets::button_here`] where there is nothing to send.
pub fn button_here(ui: &mut egui::Ui, text: &str, hover: &str) -> bool {
    let r = ui.button(text).on_hover_text(hover);
    note(&r);
    r.clicked()
}

/// Whoever presses the mouse somewhere else is done with the field they were typing in, with the press and not only when they let go: what they have typed
/// comes before what the button does that they press. To be called before all of them are there.
pub fn end_typing_elsewhere(ui: &egui::Ui) {
    let ctx = ui.ctx();
    let Some(field) = ctx
        .memory(|m| m.focused())
        .filter(|_| ctx.text_edit_focused())
    else {
        return;
    };
    let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()));
    let Some(at) = pressed.flatten() else { return };
    let is_there = ctx
        .read_response(field)
        .is_some_and(|r| r.rect.contains(at));
    if !is_there {
        ctx.memory_mut(|m| m.surrender_focus(field));
    }
}

/// The picture has the keyboard while somebody drives, unless they have gone to a button with Tab: else the arrow keys would look for one.
pub fn keep_the_keyboard(ui: &egui::Ui, picture: &egui::Response) {
    if ui.memory(|m| m.focused()).is_none() {
        picture.request_focus();
    }
    let filter = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        escape: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(picture.id, filter));
}

/// Runs what was sent in this pass, for the picture that is about to be drawn: a drag is seen in the same frame. **The one place
/// where that is allowed.** The panels that were painted before show it in the next frame.
pub fn before_the_picture(ui: &egui::Ui, studio: &Studio) {
    if studio.apply_before_the_picture() {
        ui.ctx().request_repaint();
    }
}

/// egui's time, for what is over in a moment.
pub fn time(ctx: &egui::Context) -> f64 {
    ctx.input(|i| i.time)
}

/// Lies over everything that is in `ui`, so that nothing there can be pressed. It is not seen.
pub fn cover(ui: &egui::Ui) {
    let id = ui.scope_id().with("covered");
    ui.interact(ui.min_rect(), id, egui::Sense::click_and_drag());
}

/// Whether nobody can see the window: it is minimised, or something covers all of it. Not every system tells.
#[cfg(not(target_arch = "wasm32"))]
pub fn window_is_hidden(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().visible()) == Some(false)
}

#[cfg(test)]
pub use check::note;

#[cfg(not(test))]
fn note(_: &egui::Response) {}

/// Tests only: which widgets of a pass send commands.
#[cfg(test)]
pub mod check {
    use std::cell::RefCell;
    use std::collections::HashSet;

    use super::egui;

    thread_local! {
        static NOTED: RefCell<HashSet<egui::Id>> = RefCell::new(HashSet::new());
    }

    /// This widget sends a command.
    pub fn note(r: &egui::Response) {
        NOTED.with(|n| n.borrow_mut().insert(r.id));
    }

    /// The widgets of the last pass that react to clicks or drags inside `place` and have not been noted. Not only those with a
    /// name: a piece of the window that reacts can also have none.
    ///
    /// Labels react, too, so that their text can be selected. They are the ones that the Tab key leaves out and that lie exactly on a
    /// text, of which `texts` are all that were painted. Either alone would not do: windows and scrolled areas are left out by the Tab
    /// key as well, and so is a widget that somebody has made that way.
    pub fn strangers(ctx: &egui::Context, place: egui::Rect, texts: &[egui::Rect]) -> Vec<String> {
        let noted = NOTED.with(|n| n.borrow().clone());
        let on = |a: egui::Rect, b: egui::Rect| {
            (a.min - b.min).length() < 1.5 && (a.max - b.max).length() < 1.5
        };
        let is_label =
            |w: &egui::WidgetRect| !w.sense.is_focusable() && texts.iter().any(|t| on(*t, w.rect));
        ctx.viewport(|v| {
            let all = v.prev_pass.widgets.layers().flat_map(|(_, w)| w);
            // What is scrolled out of sight cannot be clicked.
            all.filter(|w| w.sense.interactive() && w.interact_rect.is_positive())
                .filter(|w| place.contains(w.rect.center()))
                .filter(|w| !noted.contains(&w.id) && !is_label(w))
                .map(|w| format!("{:?} at {:?}", w.sense, w.rect))
                .collect()
        })
    }

    pub fn forget() {
        NOTED.with(|n| n.borrow_mut().clear());
    }
}

/// A field of one line for a phone. egui makes it as high as a button, and leaves the text at its top: here it is in the middle.
pub fn in_the_middle<'t>(ui: &egui::Ui, field: egui::TextEdit<'t>) -> egui::TextEdit<'t> {
    if !crate::phone::is_for_fingers(ui.ctx()) {
        return field;
    }
    let space = ui.spacing();
    let row = ui.text_style_height(&egui::TextStyle::Body);
    let above = ((space.interact_size.y - row) / 2.0).max(space.button_padding.y);
    field.margin(egui::vec2(space.button_padding.x, above))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::Window;

    /// What is typed, and what stands there before, is in the middle of the field, however high a phone makes it.
    #[test]
    fn a_field_has_its_text_in_the_middle() {
        for size in [[1280, 800], [390, 844], [844, 390]] {
            for typed in ["", "curve"] {
                let mut w = Window::new(None, size);
                if size[0] != 1280 {
                    crate::phone::has_no_mouse(&w.ctx);
                }
                let host = crate::host::Host::new(&w.ctx);
                let studio = host.studio();
                let [id, name] = ["a field", "a name"].map(egui::Id::unique);
                let mut text = typed.to_owned();
                for _ in 0..4 {
                    crate::phone::dress(&w.ctx);
                    w.frame(Vec::new(), |ui| {
                        ui.horizontal(|ui| {
                            let _ = ui.button("Beside");
                            let w = &mut Widgets::new(ui, &studio);
                            w.field_here(id, 150.0, "Search", &mut text);
                            w.name_field((name, 90.0), "Anna", "", |_| tmds_session::EditUndo {});
                        });
                    });
                }
                let shown = if typed.is_empty() { "Search" } else { typed };
                for (id, shown) in [(id, shown), (name, "Anna")] {
                    let field = w.ctx.read_response(id).expect("a field").rect;
                    let at = w.find(shown).expect("its text");
                    let off = (at.center().y - field.center().y).abs();
                    assert!(off < 1.5, "{size:?} {shown:?}: {off} beside the middle");
                    let high = w.ctx.global_style().spacing.interact_size.y;
                    assert!((field.height() - high).abs() < 2.5, "{size:?}: {field:?}");
                }
            }
        }
    }
}
