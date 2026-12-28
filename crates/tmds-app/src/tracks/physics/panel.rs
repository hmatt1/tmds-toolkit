//! *Explain this step*, beside the picture: sentences first, then the parts of the step, and in each its rules with formulas and numbers for whoever wants
//! them.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::record::{Equation, Input, Part, Phase, Source};
use tmds_session::{
    DriveFromHere, DriveStart, Known, Overlays, PhysicsClose, PhysicsOpen, PhysicsSetOverlays,
    PhysicsStep, PhysicsStepStages, phase_line, phase_title, sentences, surface_name, text_of,
    with_unit,
};

use super::super::TracksView;
use super::super::finish_line::what_became_of_it;
use super::draw::{kmh, velocity};
use super::{differs_from_the_display, is_held_back, slide_angle, stages_between};
use crate::widgets::{Choice, Widgets};
use tmds_session::Wheel;

/// A word beside buttons. It cannot be selected, so that nothing but the buttons reacts there.
fn plain(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Label::new(egui::RichText::new(text).weak()).selectable(false))
}

/// A switch: what it says, what there is to know about it, and whether it is on.
type Toggle = (&'static str, &'static str, fn(&Overlays) -> bool);

const SWITCHES: [Toggle; 8] = [
    (
        "Forces",
        "What makes the car faster, slower or turns its way: how much its speed would change in a second. The game gives the car no weight.",
        |o| o.forces,
    ),
    (
        "Speed",
        "Where the car goes (white) and where it looks (grey). The angle between them is the slide. The number is the car's speed at that moment; the display shows how far it came in the step.",
        |o| o.speed,
    ),
    (
        "Contacts",
        "Green: where a wheel touches the road, and the triangle of the track it is on. Grey: the road is there, but out of reach. Red: what the car hit.",
        |o| o.contacts,
    ),
    (
        "Grip",
        "The bar over the car. Each half is the grip there is; the yellow part is needed now, and red is more than there is, with an arrow if it is more than twice as much. The game has one grip for the whole car.",
        |o| o.grip,
    ),
    (
        "Collision shapes",
        "What can be hit now, as the game has it: simpler than what you see. Only the front of each triangle can be hit.",
        |o| o.collision,
    ),
    (
        "Surfaces",
        "The same shapes, coloured by surface: road, grass, sand and so on",
        |o| o.surface,
    ),
    (
        "Checkpoints",
        "The planes of checkpoints and finish. Orange ones still count.",
        |o| o.checkpoints,
    ),
    (
        "Hit lines",
        "The car's hitbox is not a box: these lines are all it feels the track with. Orange: from inside the car to the corners of its body. If one meets something, that is a crash, and it is red from there on. Green or grey: down through the wheels. Violet: only in a loop and upside down.",
        |o| o.hit_lines,
    ),
];

fn switch(i: usize, on: bool) -> PhysicsSetOverlays {
    let mut c = PhysicsSetOverlays::of();
    let all = [
        &mut c.forces,
        &mut c.speed,
        &mut c.contacts,
        &mut c.grip,
        &mut c.collision,
        &mut c.surface,
        &mut c.checkpoints,
        &mut c.hit_lines,
    ];
    if let Some(field) = all.into_iter().nth(i) {
        *field = on.into();
    }
    c
}

const HOVER: &str = "What happens to the car in each step: forces in the picture, and explained in words and numbers";

impl TracksView {
    /// Opens and closes the lab.
    pub(in super::super) fn lab_button(&self, w: &mut Widgets<'_>, height: f32) {
        if !self.lab.has_room {
            return;
        }
        let is_open = self.playback.state().stage.lab.is_open;
        let button = egui::Button::new("Physics")
            .selected(is_open)
            .min_size(egui::vec2(0.0, height));
        if is_open {
            w.button(button, HOVER, PhysicsClose::of);
        } else {
            w.button(button, HOVER, PhysicsOpen::of);
        }
    }

    /// The panel's content.
    pub(in super::super) fn lab_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("tracks_physics")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.lab_head(ui);
                self.lab_steps(ui);
                self.lab_looks_back(ui);
                ui.add_space(4.0);
                match &self.lab.seen {
                    Some(Ok(_)) => {}
                    // At the start line.
                    Some(Err(_)) if self.is_driving() => {
                        ui.label("Nothing has happened yet. Drive off: every step you drive can be looked into.");
                    }
                    Some(Err(why)) => {
                        ui.label(format!("There is nothing to explain here: {why}."));
                    }
                    None => {
                        ui.weak("Nothing is shown yet.");
                    }
                }
                self.lab_sentences(ui);
                ui.add_space(6.0);
                self.lab_switches(ui);
                ui.add_space(6.0);
                self.lab_feels(ui);
                ui.add_space(6.0);
                self.lab_stages(ui);
            });
    }

    fn lab_head(&self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("This step");
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.button(egui::Button::new("Close"), "Closes the physics lab", || {
                PhysicsClose {}
            });
        });
        let Some(seen) = self.seen_step() else { return };
        ui.horizontal_wrapped(|ui| {
            ui.strong(self.whose(seen.who));
            match &seen.known {
                Known::Exact(_) => plain(ui, "exact").on_hover_text(
                    "The buttons of this drive are known, so every number here is the one the game reckoned with.",
                ),
                Known::Estimated(_) => plain(ui, "partly known").on_hover_text(
                    "Its place, its speed and its steering are recorded. What its wheels touch is estimated from there.",
                ),
            };
        });
    }

    /// How far the drive itself goes, for whoever looks into their own: the step it waits at, and how many steps before it the picture is.
    fn waits_at(&self) -> Option<(i64, usize)> {
        let s = self.playback.state();
        let w = s.drive.wheel()?;
        Some((w.step_now(), w.looks_back().unwrap_or(0)))
    }

    /// On and back, by whole steps.
    fn lab_steps(&self, ui: &mut egui::Ui) {
        let step = self.seen_step().map(|s| s.step);
        let waits = self.waits_at();
        let is_running = self
            .playback
            .state()
            .drive
            .wheel()
            .is_some_and(Wheel::is_running);
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let back = if waits.is_some() {
                "Looks at the step before. Your drive stays as it is."
            } else {
                "One step back"
            };
            w.button(egui::Button::new("< Step"), back, || PhysicsStep {
                steps: -1,
            });
            // Beyond its end nothing has been driven.
            w.enabled = is_running || waits.is_none_or(|(_, back)| back > 0);
            let on = if w.enabled {
                "One step on"
            } else {
                "This is the end of your drive"
            };
            w.button(egui::Button::new("Step >"), on, || PhysicsStep { steps: 1 });
            if let Some(step) = step {
                plain(w.ui, &format!("Step {step}"))
                    .on_hover_text("Steps since the race began. About 60 of them are a second.");
            }
        });
    }

    /// For whoever looks into their own drive: where it is meanwhile, and how it goes on.
    fn lab_looks_back(&self, ui: &mut egui::Ui) {
        let Some((end, back)) = self.waits_at() else {
            return;
        };
        if !self.playback.state().stands() {
            return;
        }
        const TURN: &str = "Drag in the picture to look from another side.";
        if back == 0 {
            ui.weak(format!("{} {TURN}", crate::keys::GOES_ON));
            return;
        }
        let has_finish = {
            let s = self.playback.state();
            s.drive.wheel().is_some_and(|w| w.finish_raw().is_some())
        };
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.add(egui::Label::new(
                egui::RichText::new(format!(
                    "You are looking back. Your drive is whole and waits at its end, step {end}."
                ))
                .strong(),
            ));
            ui.weak(TURN);
            let studio = &self.playback.studio;
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, studio);
                let steps = i32::try_from(back).unwrap_or(i32::MAX);
                let hover = "Shows the end of your drive again. It goes on from there.";
                w.button(egui::Button::new("To the end"), hover, || PhysicsStep {
                    steps,
                });
                let (is_stored, is_test, became) = {
                    let s = self.playback.state();
                    let is_test = s.drive.wheel().is_some_and(|w| w.is_test());
                    (s.stores_this_drive(), is_test, what_became_of_it(&s))
                };
                let of_it = format!(" {became}");
                let held = if has_finish && is_stored {
                    &of_it
                } else if has_finish && is_test {
                    " Your best time stays with the track."
                } else if has_finish {
                    " You can still keep the finished drive: \"Keep the last drive\"."
                } else {
                    ""
                };
                let hover = format!("Cuts your drive here. Then steer, accelerate or brake.{held}");
                let go = if back == 1 {
                    "Drive on from here (1 step goes)".to_owned()
                } else {
                    format!("Drive on from here ({back} steps go)")
                };
                w.button(egui::Button::new(go), &hover, || DriveFromHere {});
            });
        });
    }

    fn lab_sentences(&self, ui: &mut egui::Ui) {
        let Some(seen) = self.seen_step() else { return };
        if !self.playback.state().stands() {
            ui.label("The race is running. Pause it, or go on step by step, to read what happens in each step.");
            return;
        }
        let phase = self.playback.state().lab_phase();
        let mut all = sentences(seen);
        if differs_from_the_display(seen, phase) && !all.iter().any(|s| s.contains("The display")) {
            let mut text = "The display shows how far the car came in this step.".to_owned();
            let own = velocity(seen, phase).map_or(0.0, kmh);
            let shown = seen
                .record()
                .map_or(0, |r| tmds_sim::math::kmh(r.shown_speed));
            if f64::from(shown) < own && is_held_back(seen) {
                text.push_str(" It is still pushed away from what it hit, and that fades.");
            }
            all.push(text);
        }
        for s in all {
            ui.add(egui::Label::new(egui::RichText::new(s).size(15.0)).wrap());
        }
        let angle = slide_angle(seen, phase);
        if angle >= 3.0 {
            ui.label(format!("It goes {angle:.0} degrees beside where it looks."));
        }
        if matches!(seen.known, Known::Estimated(_)) {
            ui.add_space(4.0);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let hover = "Of your own drive everything is known. You can pause it at any time and look into every step.";
            let text = egui::RichText::new("Drive your own").strong();
            w.button(egui::Button::new(text), hover, DriveStart::of);
        }
    }

    fn lab_switches(&self, ui: &mut egui::Ui) {
        ui.strong("Shown in the picture");
        let now = self.playback.state().stage.lab.overlays;
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            for (i, (text, hover, is_on)) in SWITCHES.into_iter().enumerate() {
                w.checkbox_with(is_on(&now), text.into(), hover, |on| switch(i, on));
            }
        });
        if now.collision || now.surface {
            ui.weak("Shapes can only be hit from their front. The ground that goes on for ever at height 0 can be hit, too, and is not drawn.");
        }
    }

    /// The parts of the step, each with what happened in it: closed at first. The one that is looked at opens to its rules.
    fn lab_stages(&mut self, ui: &mut egui::Ui) {
        let (mut parts, mut details, mut sources) =
            (self.lab.parts, self.lab.details, self.lab.sources);
        let Some(seen) = self.seen_step() else { return };
        let Some(r) = seen.record() else { return };
        if !self.playback.state().stands() {
            return;
        }
        let now = self.playback.state().lab_phase();
        let studio = &self.playback.studio;
        ui.separator();
        let sign = if parts { "v" } else { ">" };
        let title = egui::RichText::new(format!("{sign} What the game works out")).strong();
        let hover =
            "The ten parts of a step, in the game's order, with their rules, formulas and numbers";
        let w = &mut Widgets::new(ui, studio);
        if w.button_here(egui::Button::new(title).selected(parts), hover) {
            parts = !parts;
            if !parts && now.is_some() {
                // The picture shows the whole step again, too.
                studio.send(PhysicsStep { steps: 0 });
            }
        }
        if let Some(p) = now {
            ui.add_space(3.0);
            let title = format!("Part {} of 10: {}", p as i32 + 1, phase_title(p));
            ui.add(egui::Label::new(egui::RichText::new(title).strong()).wrap());
            ui.weak("The car and its arrows are as this part leaves them. Clock, display, camera, lamps and smoke belong to the end of the step.");
        }
        if !parts {
            self.lab.parts = false;
            return;
        }
        ui.add_space(3.0);
        let is_at_the_end = self.waits_at().is_some_and(|(_, back)| back == 0);
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, studio);
            let back =
                "One part of the step back. The picture shows the car as that part leaves it.";
            w.button(egui::Button::new("< Part"), back, || PhysicsStepStages {
                stages: -1,
            });
            w.enabled = !(is_at_the_end && now.is_none_or(|p| p == Phase::Result));
            let on = if w.enabled {
                "One part of the step on. After the last one comes the next step."
            } else {
                "This is the end of your drive"
            };
            w.button(egui::Button::new("Part >"), on, || PhysicsStepStages {
                stages: 1,
            });
            w.enabled = now.is_some();
            let whole = egui::Button::new("The whole step");
            w.button(whole, "Shows the car after all ten parts", || {
                // To the same step, and to none of its parts.
                PhysicsStep { steps: 0 }
            });
            w.enabled = true;
            let button = egui::Button::new("Formulas").selected(details);
            if w.button_here(button, "Shows every rule as a formula, with its numbers") {
                details = !details;
                sources = None;
            }
        });
        for p in Phase::ALL {
            let is_open = now == Some(p);
            ui.add_space(3.0);
            let title = format!("{}. {}", p as i32 + 1, phase_title(p));
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let choice = Choice {
                text: &title,
                chosen: is_open,
                disabled: None,
                hover: Some("Shows this part in the picture, and its rules here"),
            };
            w.choice(choice, || PhysicsStepStages {
                stages: stages_between(now, p),
            });
            ui.add(egui::Label::new(phase_line(r, p)).wrap());
            if !is_open {
                continue;
            }
            let all = self.lab.equations.iter().enumerate();
            let mut any = false;
            for (i, e) in all.filter(|(_, e)| e.rule.phase() == p) {
                any = true;
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let show = Show {
                        details,
                        sources: sources == Some(i),
                        surface: r.surface.counted,
                        all: &self.lab.equations,
                    };
                    if show.equation(ui, e) {
                        sources = if sources == Some(i) { None } else { Some(i) };
                    }
                });
            }
            if !any && p != Phase::Input {
                ui.weak("No rule of the game had anything to do here.");
            }
        }
        (self.lab.parts, self.lab.details, self.lab.sources) = (parts, details, sources);
    }
}

struct Show<'a> {
    details: bool,
    sources: bool,
    surface: i32,
    all: &'a [Equation],
}

impl Show<'_> {
    /// One rule. Whether somebody wants to know where its numbers are from.
    fn equation(&self, ui: &mut egui::Ui, e: &Equation) -> bool {
        let text = text_of(e);
        let mut asked = false;
        ui.add(egui::Label::new(egui::RichText::new(&text.title).strong()).wrap());
        ui.add(egui::Label::new(e.rule.about()).wrap());
        if !self.details {
            ui.add(egui::Label::new(format!("= {}", text.result)).wrap());
            return false;
        }
        if !text.why.is_empty() {
            ui.add(egui::Label::new(format!("{}.", capital(&text.why))).wrap());
        }
        ui.add(egui::Label::new(egui::RichText::new(&text.formula).weak()).wrap());
        ui.add(egui::Label::new(egui::RichText::new(&text.numbers).monospace()).wrap());
        let result = egui::RichText::new(format!("= {}", text.result)).monospace();
        ui.add(egui::Label::new(result.strong()).wrap());
        if !e.inputs.is_empty() {
            let hover = "Lists the numbers of this rule and where the game has them from";
            asked = crate::widgets::button_here(ui, "Where from?", hover);
        }
        if self.sources {
            for i in &e.inputs {
                let of = i.part.filter(|_| e.part.is_none()).map(part_words);
                let of = of.map_or_else(String::new, |p| format!(", {p}"));
                let line = format!(
                    "{}{of}: {}. {}",
                    capital(tmds_session::record::quantity(i.name).1),
                    with_unit(i.name, i.value),
                    self.from(i)
                );
                ui.add(egui::Label::new(line).wrap());
            }
        }
        asked
    }

    /// Where a number is from.
    fn from(&self, i: &Input) -> String {
        match i.from {
            Source::Before => "As it was before this step.".into(),
            Source::Equation(n) => match self.all.get(n) {
                Some(e) => format!(
                    "Worked out in part {}: \"{}\".",
                    e.rule.phase() as i32 + 1,
                    text_of(e).title
                ),
                None => "Worked out before.".into(),
            },
            Source::SoFar => "As this step has left it so far.".into(),
            Source::Car(key) => format!("This car's own number, \"{key}\" in the game's files."),
            Source::Surface(key) => format!(
                "This car's number on {}, \"{key}\" in the game's files.",
                surface_name(self.surface)
            ),
            Source::Track => "From the shape of the track.".into(),
            Source::Ray => "This is how the game feels for the track there.".into(),
            Source::Constant => "The same everywhere in the game.".into(),
            Source::Button => "Held in this step.".into(),
        }
    }
}

fn part_words(p: Part) -> &'static str {
    const PLACES: [&str; 4] = ["front left", "front right", "rear left", "rear right"];
    match p {
        Part::Wheel(i) | Part::Corner(i) => PLACES.get(usize::from(i)).copied().unwrap_or("?"),
        Part::Roof => "roof",
        Part::Loop => "loop",
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}
