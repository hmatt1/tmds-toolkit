//! What is around the picture of the block editor: the way back, undo and *Test drive* above, the shapes with their height and length beside it, and one sentence below.

#![forbid(clippy::disallowed_methods)]

use std::sync::Arc;

use eframe::egui::{self, Color32};
use tmds_core::blocks::lift::{FIELDS, Kind, LENGTH_STEP, Ready};
use tmds_session::own_blocks::{BlockKept, MAX_WIDTH, OnTheDs};
use tmds_session::{EditRedo, EditUndo, OwnClose, OwnDelete, OwnSet, Studio};

use super::place::{CARS, is_bad};
use super::{Act, STEP, Tool, TracksView, Work, anew, words};
use crate::widgets::Widgets;

/// The one large button, as in the builder.
const DRIVE: Color32 = Color32::from_rgb(0, 96, 150);
const WARNS: Color32 = Color32::from_rgb(255, 196, 80);
const GOOD: Color32 = Color32::from_rgb(120, 230, 150);

/// A shape as seen from the side, on the ground that its button has.
fn profile(p: &egui::Painter, rect: egui::Rect, kind: Kind, color: Color32) {
    let heights = kind.usual(1).heights([1, 1]);
    // A bank is seen from behind: its right side is up.
    let of = |k: usize| match kind {
        Kind::Bank => heights[4 * (FIELDS + 1) + k],
        _ => heights[k * (FIELDS + 1) + FIELDS / 2],
    };
    let room = rect.shrink2(egui::vec2(8.0, 6.0));
    let foot = match kind {
        Kind::Dip => room.top() + room.height() * 0.25,
        _ => room.bottom() - 2.0,
    };
    let high = room.height() * 0.72 / 150.0;
    let at = |k: usize| {
        let x = room.left() + room.width() * k as f32 / FIELDS as f32;
        egui::pos2(x, foot - f32::from(of(k)) * high * boost(kind))
    };
    let line: Vec<egui::Pos2> = (0..=FIELDS).map(at).collect();
    p.add(egui::Shape::line(line, egui::Stroke::new(2.5, color)));
}

/// The small ones are drawn higher, so that the pictures tell them apart.
fn boost(kind: Kind) -> f32 {
    match kind {
        Kind::Waves => 1.8,
        Kind::Jump | Kind::Bank => 1.0,
        _ => 1.3,
    }
}

/// "− 1.5 m +", and which of the two was pressed.
fn stepper(w: &mut Widgets<'_>, name: &str, now: &str, can: [bool; 2], hover: &str) -> Option<i32> {
    let mut by = None;
    let before = w.enabled;
    let row = egui::vec2(w.ui.available_width(), w.ui.spacing().interact_size.y);
    let left = egui::Layout::left_to_right(egui::Align::Center);
    let studio = w.studio();
    w.ui.allocate_ui_with_layout(row, left, |ui| {
        let name = egui::Label::new(name).selectable(false).truncate();
        let least = crate::phone::at_least(ui, 24.0);
        let right = 2.0 * least + 62.0 + 3.0 * ui.spacing().item_spacing.x;
        let wide = (ui.available_width() - right).max(20.0);
        ui.allocate_ui_with_layout(egui::vec2(wide, row.y), left, |ui| {
            ui.set_min_width(wide);
            ui.add(name);
        });
        let mut w = Widgets::new(ui, studio);
        for (text, step, can) in [("-", -1, can[0]), ("+", 1, can[1])] {
            w.enabled = before && can;
            let text = egui::RichText::new(text).strong().size(16.0);
            let button = egui::Button::new(text).min_size(egui::vec2(least, 0.0));
            if w.button_here(button, hover) {
                by = Some(step);
            }
            if step < 0 {
                let now = egui::RichText::new(now).strong();
                let now = match before {
                    true => now,
                    false => now.weak(),
                };
                w.ui.add_sized([58.0, row.y], egui::Label::new(now).selectable(false));
            }
        }
    });
    by
}

/// Which tool it is. On a phone on its side they are above, as each row beside the picture counts there.
fn tabs(w: &mut Widgets<'_>, now: Tool, acts: &mut Vec<Act>) {
    let least = egui::vec2(0.0, crate::phone::at_least(w.ui, 0.0));
    for (tool, text, hover) in [
        (Tool::Shape, "Shape", "How high the block is"),
        (
            Tool::Ground,
            "Ground",
            "Grass and boosts: what one sees there is what one drives on",
        ),
    ] {
        let button = egui::Button::selectable(now == tool, text).min_size(least);
        if w.button_here(button, hover) {
            acts.push(Act::Tool(tool));
        }
    }
}
impl Work {
    /// Another height for the ready shape that is there: up or down to the next half metre.
    fn higher(&self, now: Ready, by: i32) -> Ready {
        let to = words::about(now.height);
        let to = match by > 0 {
            true => to.div_euclid(STEP) * STEP + STEP,
            false => -((-to).div_euclid(STEP) * STEP + STEP),
        };
        Ready {
            height: to.clamp(STEP, now.kind.most().into()) as i16,
            ..now
        }
    }
}

impl TracksView {
    pub(super) fn shaper_top(&mut self, ui: &mut egui::Ui, is_small: bool, acts: &mut Vec<Act>) {
        let studio = self.playback.studio.clone();
        let Some(w) = &self.shaper.work else { return };
        let (name, can_undo, can_redo, is_open, is_kept) = {
            let s = self.playback.state();
            let (b, kept) = (&s.building.blocks, s.block_kept(w.number));
            let is_open = matches!(kept, Some(BlockKept::Open(_) | BlockKept::Deleted));
            let is_kept = kept == Some(BlockKept::Kept);
            let name = s.block_name(w.number).unwrap_or(&w.block.name);
            let name = name.to_string();
            (name, b.can_undo(), b.can_redo(), is_open, is_kept)
        };
        let base = w.block.base;
        let (can_drive, tool) = (matches!(w.tried, Some(Ok(_))), w.tool);
        let in_builder = self.builder.is_open();
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            if is_small {
                ui.spacing_mut().button_padding.x = 7.0;
            }
            let (back, hover) = match (is_small, in_builder) {
                (true, _) => ("<", "Back. "),
                (_, true) => ("< Track", "Back to building. "),
                _ => ("< Back", "Back to where you were. "),
            };
            let stays = match is_open {
                true => "This block is not stored: it goes with this window",
                false => "This block is stored by itself",
            };
            let hover = format!("{hover}{stays}");
            let least = egui::vec2(crate::phone::at_least(ui, 0.0), 0.0);
            let back = egui::Button::new(back).min_size(least);
            Widgets::new(ui, &studio).button(back, &hover, || OwnClose {});
            if !is_small {
                ui.separator();
            }
            if crate::phone::held(ui.ctx()) == crate::phone::Held::Lying {
                tabs(&mut Widgets::new(ui, &studio), tool, acts);
            }
            // From the right, so that the name has what is left.
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                let mut w = Widgets::new(ui, &studio);
                w.enabled = can_drive;
                let size = if is_small { 13.0 } else { 16.0 };
                let drive = egui::RichText::new("Test drive").strong().size(size);
                let hover = "Enter. At full speed, one second before the block; Esc leads back";
                if w.button_here(egui::Button::new(drive).fill(DRIVE), hover) {
                    acts.push(Act::TestDrive);
                }
                w.enabled = can_redo;
                w.button(egui::Button::new("Redo"), "Ctrl+Y", || EditRedo {});
                w.enabled = can_undo;
                w.button(egui::Button::new("Undo"), "Ctrl+Z", || EditUndo {});
                w.enabled = true;
                w.menu("More", "Another name, another block", |w| {
                    if is_small {
                        self.rename_block(w, &name);
                        // Below the picture there is only a sentence about the worst of them.
                        let speed = self.shaper.speed();
                        if let Some(work) = &self.shaper.work {
                            self.cars_say(w.ui, &studio, work, speed, acts);
                        }
                    }
                    let another = egui::Button::new("Begin another one");
                    let hover = "A second block, made of the same one of the game";
                    w.button(another, hover, || anew(base));
                    let remove = egui::Button::new("Remove this block");
                    let hover = match is_kept {
                        true => {
                            "Out of this list only: it stays in your library. Undo brings it back"
                        }
                        false => "Undo brings it back",
                    };
                    w.button(remove, hover, OwnDelete::of);
                    w.ui.set_max_width(260.0);
                    w.ui.vertical(|ui| {
                        ui.weak(format!(
                            "Made of the game's block {base}. That one stays as it is."
                        ));
                    });
                });
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| {
                    if !is_small && self.shaper.typed.is_some() {
                        self.rename_block(&mut Widgets::new(ui, &studio), &name);
                        return;
                    }
                    if is_small && ui.available_width() < 48.0 {
                        return;
                    }
                    let title = egui::RichText::new(&name).strong().size(17.0);
                    ui.add(egui::Label::new(title).truncate().selectable(false));
                    if is_small && crate::phone::held(ui.ctx()) != crate::phone::Held::Lying {
                        // It is below the picture.
                        return;
                    }
                    if !is_small {
                        self.rename_block(&mut Widgets::new(ui, &studio), &name);
                    }
                    let (text, color) = match (is_open, is_kept) {
                        (true, _) => ("Not stored", ui.visuals().warn_fg_color),
                        (_, true) => ("Stored on this device", ui.visuals().weak_text_color()),
                        _ => return,
                    };
                    let text = egui::RichText::new(text).color(color);
                    ui.add(egui::Label::new(text).truncate().selectable(false));
                });
            });
        });
        ui.add_space(3.0);
    }

    /// Whoever begins with a block of the game that they have changed another day: perhaps they want to go on with that one.
    pub(super) fn made_before(&mut self, ui: &mut egui::Ui) {
        /// So many are offered. All are in the library.
        const MOST: usize = 3;
        const LONGEST: usize = 24;
        let Some(number) = self.shaper.work.as_ref().map(|w| w.number) else {
            return;
        };
        if self.shaper.begins_anew == Some(number) {
            return;
        }
        let all: Vec<(String, String)> = {
            let s = self.playback.state();
            let all = s.made_before(number).iter().take(MOST);
            all.map(|b| (b.item.0.clone(), b.name.clone())).collect()
        };
        if all.is_empty() {
            return;
        }
        let studio = self.playback.studio.clone();
        egui::Panel::top("shaper_before").show(ui, |ui| {
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong("You have changed this block before.");
                let mut w = Widgets::new(ui, &studio);
                for (id, name) in all {
                    let short: String = name.chars().take(LONGEST).collect();
                    let more = if short.len() < name.len() {
                        "\u{2026}"
                    } else {
                        ""
                    };
                    let text = format!("Go on with \"{short}{more}\"");
                    let hover = "It is in your library, with all others that you have made";
                    if w.button_here(egui::Button::new(text), hover) {
                        self.shaper.goes_on = Some(id);
                    }
                }
                let hover = "A second one. The other stays as it is";
                if w.button_here(egui::Button::new("Begin a new one"), hover) {
                    self.shaper.begins_anew = Some(number);
                }
            });
            ui.add_space(3.0);
        });
    }

    fn rename_block(&mut self, w: &mut Widgets<'_>, now: &str) {
        w.rename(&mut self.shaper.typed, now, 64, |name| OwnSet {
            name: Some(name),
            ..OwnSet::of()
        });
    }

    /// The tools: so far *Shape* and *Ground*. `below`: under the picture of a phone, where each row counts.
    pub(super) fn shaper_tools(&mut self, ui: &mut egui::Ui, below: bool, acts: &mut Vec<Act>) {
        let studio = self.playback.studio.clone();
        ui.add_space(4.0);
        if below {
            return self.shapes_and_sizes(ui, &studio, true, acts);
        }
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        area.show(ui, |ui| self.shapes_and_sizes(ui, &studio, false, acts));
    }

    fn shapes_and_sizes(
        &mut self,
        ui: &mut egui::Ui,
        studio: &Studio,
        below: bool,
        acts: &mut Vec<Act>,
    ) {
        let width = self.shaper.width();
        let speed = self.shaper.speed();
        let Some(work) = &self.shaper.work else {
            return;
        };
        if crate::phone::held(ui.ctx()) != crate::phone::Held::Lying {
            ui.horizontal(|ui| tabs(&mut Widgets::new(ui, studio), work.tool, acts));
            ui.add_space(4.0);
        }
        let ready = work.ready();
        match work.tool {
            Tool::Shape => {
                self.shape_buttons(ui, studio, ready.map(|r| r.kind), below, acts);
                ui.add_space(4.0);
            }
            Tool::Ground => self.ground_buttons(ui, studio, work, self.shaper.by_finger, acts),
        }
        let mut w = Widgets::new(ui, studio);
        if work.tool == Tool::Shape {
            self.sizes(&mut w, work, ready, width, below, acts);
        }
        let has_both = work.heights == [true, true];
        w.ui.horizontal(|ui| {
            let mut w = Widgets::new(ui, studio);
            let least = egui::vec2(crate::phone::at_least(w.ui, 0.0), 0.0);
            for (raised, text) in [(false, "On the ground"), (true, "One level up")] {
                let is_so = work.is_raised == raised;
                w.enabled = has_both || is_so;
                let hover = match w.enabled {
                    true => {
                        "At which height you see it and the trial cars drive. The block has both"
                    }
                    false => "This block of the game stands at one height only",
                };
                let button = egui::Button::selectable(is_so, text).min_size(least);
                if w.button_here(button, hover) && !is_so {
                    acts.push(Act::Raised(raised));
                }
            }
        });
        if !below {
            w.ui.add_space(6.0);
            self.cars_say(w.ui, studio, work, speed, acts);
        }
        ui.add_space(4.0);
    }

    fn shape_buttons(
        &self,
        ui: &mut egui::Ui,
        studio: &Studio,
        now: Option<Kind>,
        below: bool,
        acts: &mut Vec<Act>,
    ) {
        let gap = ui.spacing().item_spacing.x;
        let wide = (ui.available_width() - 3.0 * gap) / 4.0;
        let is_low = crate::phone::held(ui.ctx()) == crate::phone::Held::Lying;
        let high = match (below, is_low) {
            (_, true) => crate::phone::FINGER,
            (true, _) => 46.0,
            _ => 52.0,
        };
        for row in Kind::ALL.chunks(4) {
            ui.horizontal(|ui| {
                let mut w = Widgets::new(ui, studio);
                for kind in row {
                    let (name, is_now) = (words::name(*kind), now == Some(*kind));
                    let size = egui::vec2(wide.floor(), high);
                    let color = match is_now {
                        true => Color32::WHITE,
                        false => Color32::from_gray(200),
                    };
                    let paint = |p: &egui::Painter, rect: egui::Rect| {
                        let (mut picture, mut text) = (rect, rect);
                        picture.max.y -= 16.0;
                        text.min.y = picture.max.y - 2.0;
                        profile(p, picture, *kind, color);
                        let font = egui::FontId::proportional(12.0);
                        let middle = egui::Align2::CENTER_CENTER;
                        p.text(text.center(), middle, name, font, color);
                    };
                    if w.picture_here(size, is_now, name, words::hint(*kind), paint) {
                        acts.push(Act::Ready(*kind));
                    }
                }
            });
        }
    }

    /// Height and length of a ready shape, or the height of the point that is chosen and how far it takes its neighbours along.
    fn sizes(
        &self,
        w: &mut Widgets<'_>,
        work: &Work,
        ready: Option<Ready>,
        width: i32,
        below: bool,
        acts: &mut Vec<Act>,
    ) {
        if let Some(point) = work.chosen {
            let now = work.block.heights[point];
            let can = [now > work.lowest(), now < tmds_core::blocks::lift::HIGHEST];
            let hover = "Page up and Page down; with Shift in small steps";
            let by = stepper(w, "This point", &words::metres(now.into()), can, hover);
            acts.extend(by.map(|by| Act::Pull(by * STEP)));
            let can = [width > 8, width < MAX_WIDTH.min(32)];
            let hover = "How wide a point's hill gets when you pull it. 8 m is the point alone, and that makes a spike";
            let by = stepper(w, "Points move", &format!("{width} m"), can, hover);
            acts.extend(by.map(|by| Act::Width(width + 8 * by)));
            return;
        }
        let shape = ready.filter(|r| r.kind != Kind::Flat);
        if shape.is_none() && !below {
            let held = crate::phone::held(w.ui.ctx());
            let by_finger = held != crate::phone::Held::No || crate::touch::is_used(w.ui.ctx());
            let text = match (ready, by_finger) {
                (Some(_), false) => "Click on a shape, or drag a point of the block.",
                (Some(_), true) => "Tap a shape, or a point of the block.",
                (None, false) => {
                    "A shape of your own. A click on a picture replaces it; Undo brings it back."
                }
                (None, true) => {
                    "A shape of your own. Tap a picture to replace it; Undo brings it back."
                }
            };
            w.ui.weak(text);
            return;
        }
        w.enabled = shape.is_some();
        let r = shape.unwrap_or(Kind::Hill.usual(1));
        let most = r.kind.most();
        let height = shape.map_or("-".into(), |r| words::metres(words::about(r.height)));
        let name = if r.kind == Kind::Dip {
            "Depth"
        } else {
            "Height"
        };
        let can = [i32::from(r.height) > STEP, r.height < most];
        let by = stepper(w, name, &height, can, "Half a metre");
        acts.extend(by.map(|by| Act::Shape(work.higher(r, by))));
        let along = usize::from(r.turn.is_multiple_of(2));
        let longest = work.block.cells[along] * 32;
        let length = shape.map_or("-".into(), |r| format!("{} m", r.length));
        let can = [r.length > LENGTH_STEP, r.length < longest];
        let hover = "Shorter is steeper";
        let by = stepper(w, "Length", &length, can, hover);
        acts.extend(by.map(|by| {
            let length = match by > 0 {
                true => r.length + LENGTH_STEP,
                false => r.length - LENGTH_STEP,
            };
            Act::Shape(Ready { length, ..r })
        }));
        w.enabled = true;
    }

    /// What becomes of the three trial cars. A click on one makes it the one whose place somebody takes.
    fn cars_say(
        &self,
        ui: &mut egui::Ui,
        studio: &Studio,
        work: &Work,
        speed: usize,
        acts: &mut Vec<Act>,
    ) {
        let Some(Ok(tried)) = &work.tried else { return };
        if tried.cars.is_empty() {
            return;
        }
        ui.strong("Three trial cars")
            .on_hover_text("They drive straight on with the accelerator down. Dashed: in the air. A red cross: hits hard");
        for (n, (_, trial)) in tried.cars.iter().enumerate() {
            let is_painted = work.block.is_painted();
            let text = egui::RichText::new(words::of_a_car(trial, is_painted));
            let text = text.color(if is_bad(trial) { WARNS } else { CARS[n % 3] });
            let button = egui::Button::selectable(n == speed, text);
            let hover = format!(
                "{}: at this speed you take the wheel in the test drive",
                n + 1
            );
            if Widgets::new(ui, studio).button_here(button, &hover) {
                acts.push(Act::Speed(n));
            }
        }
    }

    /// The most important sentence, with a button if a click can help, and how much of it a DS would have to draw.
    pub(super) fn shaper_line(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let studio = self.playback.studio.clone();
        let Some(w) = &self.shaper.work else { return };
        let mut lower = None;
        // Work that is stored nowhere comes before anything about how it drives.
        let (trouble, stored) = match self.playback.state().block_kept(w.number) {
            Some(BlockKept::Open(why)) => {
                let why = why.unwrap_or(words::NOT_STORED).to_owned();
                (Some(why), Some("Not stored"))
            }
            Some(BlockKept::Deleted) => (Some(words::DELETED.to_owned()), Some("Not stored")),
            Some(BlockKept::Kept) => (None, Some("Stored")),
            _ => (None, None),
        };
        let is_small = crate::viewers::on_a_phone(ui)
            || crate::phone::held(ui.ctx()) != crate::phone::Held::No;
        let ends = w.ends.as_ref().map(|e| e.count).filter(|_| !is_small);
        let (text, color) = match (&w.said, &w.tried) {
            (Some(said), _) => (said.clone(), WARNS),
            (_, Some(Err(e))) => (format!("This can't be made: {e}."), WARNS),
            _ if trouble.is_some() => (trouble.clone().unwrap_or_default(), WARNS),
            (_, Some(Ok(tried))) => {
                let about = words::About {
                    block: &w.block,
                    is_level_here: w.is_level_here(),
                    ends,
                    paints: w.tool == Tool::Ground,
                };
                let (text, warns) = words::sentence(tried, &about);
                let hits = tried.cars.iter().any(|(_, t)| is_bad(t));
                lower = w.ready().filter(|_| hits).and_then(words::tamer);
                (text, if warns { WARNS } else { GOOD })
            }
            _ => ("Getting the block…".to_owned(), GOOD),
        };
        let (counts, is_level) = (w.counts, w.block.is_level());
        let (name, on_the_ds) = {
            let s = self.playback.state();
            let name = Arc::clone(s.block_name(w.number).unwrap_or(&w.block.name));
            (name, s.on_the_ds(w.number).cloned())
        };
        // A copy of the game is made out of the stored file.
        let copy = match &on_the_ds {
            _ if is_level => words::InACopy::AsItIs,
            _ if trouble.is_some() => words::InACopy::NotSeen(words::NOT_IN_A_FILE),
            None => words::InACopy::AsItIs,
            Some(OnTheDs::Seen(all)) => words::InACopy::Seen(*all),
            Some(OnTheDs::NotSeen(why)) => words::InACopy::NotSeen(why),
        };
        // On its side a phone has no room for a second row, and needs none.
        let is_above = crate::viewers::on_a_phone(ui);
        ui.add_space(2.0);
        if is_above {
            ui.add(egui::Label::new(egui::RichText::new(&text).color(color)).wrap());
        }
        ui.horizontal(|ui| {
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                if let Some(counts) = counts {
                    let text = words::real_ds(counts, &copy);
                    let hover = "Only if you want to put the block into a copy of the real game. Here it makes no difference";
                    let before = ui.visuals().override_text_color;
                    let weak = ui.visuals().weak_text_color();
                    // Grey also if it is rich: yellow is for whoever makes a copy of the real game.
                    ui.visuals_mut().override_text_color = Some(weak);
                    let mut w = Widgets::new(ui, &studio);
                    w.menu(text, hover, |w| {
                        w.ui.visuals_mut().override_text_color = None;
                        w.ui.set_max_width(280.0);
                        w.ui.vertical(|ui| {
                            if let Some(first) = words::real_ds_first(&copy) {
                                ui.strong(first);
                            }
                            for line in words::real_ds_more(counts, &copy) {
                                ui.label(line);
                            }
                        });
                    });
                    w.ui.visuals_mut().override_text_color = before;
                }
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| {
                    if !is_above {
                        let text = egui::RichText::new(&text).color(color);
                        let help = lower.as_ref().map_or(0.0, |(_, t)| 40.0 + 7.0 * t.len() as f32);
                        let wide = (ui.available_width() - help).max(80.0);
                        let label = egui::Label::new(text).wrap();
                        ui.scope(|ui| {
                            ui.set_max_width(wide);
                            ui.add(label);
                        });
                    }
                    if let Some((r, text)) = lower {
                        let hover = "Like that every car gets over it well on a plain road";
                        if Widgets::new(ui, &studio).button_here(egui::Button::new(text), hover) {
                            acts.push(Act::Shape(r));
                        }
                    }
                    if is_above {
                        // Above the picture there is only room for the beginning of it.
                        let wide = ui.available_width() - if stored.is_some() { 72.0 } else { 0.0 };
                        ui.scope(|ui| {
                            ui.set_max_width(wide.max(24.0));
                            let name = egui::RichText::new(&*name).weak();
                            ui.add(egui::Label::new(name).truncate());
                        });
                        if let Some(stored) = stored {
                            let text = egui::RichText::new(stored);
                            ui.label(match trouble.is_some() {
                                true => text.color(ui.visuals().warn_fg_color),
                                false => text.weak(),
                            });
                        }
                    }
                });
            });
        });
        ui.add_space(2.0);
    }
}
