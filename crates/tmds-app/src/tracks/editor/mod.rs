//! The editor of a ghost's buttons, under the picture (`docs/studio/editor.md`): what can be done, what it comes to, and the timeline
//! ([`timeline`]). A run and what it drives are the session's (`tmds-session`, `runs.rs`). It reads the state and sends commands; what is chosen,
//! copied and seen on the timeline is this window's.

#![forbid(clippy::disallowed_methods)]

mod clip;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
mod timeline;

use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use tmds_core::ghosts::{Split, SplitPoint, TICK};
use tmds_render::Camera;
use tmds_session::{
    Buttons, Command, DriveStart, DriveTakeOver, Driven, Driver, EditUndo, Ending, GhostKey,
    LineBy, MAX_STEPS, Moment, OwnMoment, PlaybackPause, PlaybackSeek, PlaybackSet, PlaybackStep,
    Rewrite, RunsDeleteSteps, RunsDiscard, RunsEdit, RunsInsertSteps, RunsKeep, SPEEDS,
    TimelineClose, TimelineOpen, gap, point_name, to_make,
};

use self::clip::Clip;
use self::timeline::{Chosen, Places, START, Scene, Timeline, Wish, name_of};
use super::ghost_ui::{gap_color, raw_time};
use super::{TracksView, scene};
use crate::keys::EditorKey;
use crate::widgets::{Choice, Widgets};

/// Narrower than this there are buttons instead of drawing.
const SIMPLE: f32 = 860.0;
/// From here on all that is said about a run fits one line.
const ONE_LINE: f32 = 1180.0;
/// Steps that go in, or that a press has, if nothing says how many: a sixth of a second.
const SOME: usize = 10;

/// The timeline's surface, which the keys ask for.
pub fn surface_id() -> egui::Id {
    egui::Id::unique("tracks_editor")
}

/// Numbers of a drive that are worked out once.
#[derive(Default)]
struct Curves {
    of: Option<Arc<Driver>>,
    speeds: Vec<f32>,
    /// -1 to 1.
    steering: Vec<f32>,
}

impl Curves {
    fn follow(&mut self, d: Option<&Arc<Driver>>) {
        let same = match (&self.of, d) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.of = d.cloned();
        self.speeds = d.map(|d| d.values(LineBy::Speed)).unwrap_or_default();
        self.steering = d.map_or(Vec::new(), |d| {
            let raw = d.ghost.records().iter();
            let raw: Vec<f32> = raw.map(|r| r.state().steering_raw() as f32).collect();
            let most = raw.iter().fold(1.0f32, |a, b| a.max(b.abs()));
            raw.into_iter().map(|v| v / most).collect()
        });
    }
}

/// Room of a height that depends on nothing but the width: what is said there changes with every change, and the timeline must not move away under
/// the finger that makes it.
fn room(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    let size = egui::vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    inside.set_clip_rect(rect.intersect(ui.clip_rect()));
    inside.horizontal_wrapped(add);
}

/// A text that is only read.
fn say(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).selectable(false))
}

/// What of the editor is this window's.
#[derive(Default)]
pub struct Editor {
    /// Whose timeline this is about.
    of: Option<GhostKey>,
    line: Timeline,
    own: Curves,
    other: Curves,
    copied: Option<Clip>,
    /// A button for it was pressed in this frame.
    zoom_by: Option<f32>,
}

/// What a run has come to, in words.
struct Outcome {
    title: String,
    /// What was won or lost at the finish.
    gap: Option<String>,
    more: String,
}

/// The race time at a step.
fn at_step(step: i64) -> String {
    if step < 0 {
        return "the countdown".into();
    }
    let raw = step.saturating_mul(i64::from(TICK));
    scene::time_text(i32::try_from(raw).unwrap_or(i32::MAX))
}

fn outcome_of(d: &Driven, original: &str) -> Outcome {
    let is_finish = |p: SplitPoint| p == SplitPoint::Finish;
    let had_finished = d.original().splits.iter().any(|s| is_finish(s.point));
    let title = match d.ending() {
        Ending::Finished { time_raw } => format!("Finish {}", raw_time(time_raw.unsigned_abs())),
        Ending::Driving => "Driving it again.".into(),
        Ending::NoMoreButtons { step } if had_finished => {
            format!(
                "It does not reach the finish: the buttons end at {}.",
                at_step(step)
            )
        }
        Ending::NoMoreButtons { step } => format!("The buttons end at {}.", at_step(step)),
        Ending::TooManyPieces { step } => format!(
            "It ends at {}: too many blocks are close to the car there, and the real game would go wrong.",
            at_step(step)
        ),
        Ending::BackToStart { step } => format!(
            "It ends at {}: before the first checkpoint, X goes back to the start.",
            at_step(step)
        ),
    };
    let last = d.splits().last().filter(|(s, _)| is_finish(s.point));
    let gap = last.and_then(|(s, _)| gap_there(s, d.original()));
    let missed = d.missed();
    let missed = missed.iter().find(|s| !is_finish(s.point));
    let missed = missed.map(|s| format!("{} is not reached any more. ", point_name(s.point)));
    let same = match (d.parted(), d.run().changed_from()) {
        (Some(step), _) if step <= d.last_step() => {
            format!("Not the same as {original} from {} on.", at_step(step))
        }
        (Some(_), _) => format!("As far as it goes, the same as {original}."),
        (None, Some(_)) => format!("Other buttons, but the same drive as {original}."),
        (None, None) => format!("Still the same as {original}."),
    };
    let more = missed.unwrap_or_default() + &same;
    Outcome { title, gap, more }
}

/// What is won or lost at a place against another drive; nothing where there is nothing to tell.
fn gap_there(s: &Split, other: &Driver) -> Option<String> {
    gap(s, other).filter(|g| g.trim_start_matches(['-', '+']) != "0:00.00")
}

/// A mark's word in the ruler, where there is little room.
fn short_name(p: SplitPoint) -> String {
    match p {
        SplitPoint::Checkpoint { checkpoint, .. } => (checkpoint + 1).to_string(),
        SplitPoint::LapEnd { lap } => format!("Lap {}", lap + 1),
        SplitPoint::Finish => "Finish".into(),
    }
}

/// What is known of the ghost for one frame.
struct Now {
    key: GhostKey,
    held: Option<Arc<[Buttons]>>,
    /// Its buttons can be changed.
    is_run: bool,
    marks: Vec<(usize, String, Option<String>)>,
    end: usize,
    parted: Option<usize>,
    cursor: usize,
    playing: bool,
    outcome: Option<Outcome>,
    can_drive_on: bool,
}

impl Now {
    fn scene<'a>(&'a self, own: &'a Curves, other: &'a Curves) -> Scene<'a> {
        Scene {
            held: self.held.as_deref(),
            steering: &own.steering,
            speeds: &own.speeds,
            other_speeds: &other.speeds,
            marks: &self.marks,
            end: self.end,
            parted: self.parted,
            cursor: self.cursor,
        }
    }

    fn len(&self) -> usize {
        self.held.as_ref().map_or(0, |h| h.len())
    }
}

/// An update as a step of the ghost, and back.
fn step(update: usize) -> i32 {
    i32::try_from(update).unwrap_or(i32::MAX) - START as i32
}

fn update(step: i32) -> usize {
    usize::try_from(i64::from(step) + START as i64).unwrap_or(0)
}

impl TracksView {
    pub(super) fn is_editing(&self) -> bool {
        self.playback.state().stage.timeline.is_some()
    }

    /// Opens the editor for the followed ghost: with its buttons, or with its steering.
    pub(super) fn editor_button(&self, w: &mut Widgets<'_>) {
        let was = w.enabled;
        let followed = self.playback.focus().map(|f| f.0);
        w.enabled = followed.is_some();
        // Without a ghost it is there all the same, so that nothing moves when one is switched on.
        self.edit_button(w, followed.unwrap_or(self.playback.versus));
        w.enabled = was;
    }

    /// The same for one ghost. It keeps its width whatever it says.
    pub(super) fn edit_button(&self, w: &mut Widgets<'_>, key: GhostKey) {
        let (can_edit, has_buttons) = {
            let s = self.playback.state();
            (s.can_take_over(key).is_ok(), s.buttons(key).is_some())
        };
        let button = |text| egui::Button::new(text).min_size(egui::vec2(66.0, 0.0));
        if can_edit {
            let hover = "See which buttons were pressed, and change them. You see at once how the drive changes. The ghost itself stays as it is.";
            w.button(button("Edit"), hover, || RunsEdit::of(key));
        } else {
            let (text, hover) = if has_buttons {
                ("Buttons", "See which buttons were pressed")
            } else {
                ("Steering", "See how this ghost was steered")
            };
            w.button(button(text), hover, || TimelineOpen::of(key));
        }
    }

    /// The run whose timeline is open, and the ghost it was made of.
    pub(super) fn edited(&self) -> Option<(GhostKey, GhostKey)> {
        let s = self.playback.state();
        let key @ GhostKey::Number(n) = s.stage.timeline? else {
            return None;
        };
        Some((key, GhostKey::Number(s.doc.run(n)?.of)))
    }

    fn now(&mut self) -> Option<Now> {
        let s = self.playback.state();
        let key = s.stage.timeline?;
        let number = match key {
            GhostKey::Number(n) => Some(n),
            GhostKey::Medal(_) => None,
        };
        let run = number.and_then(|n| s.doc.run(n));
        let driven = number.and_then(|n| s.driven(n));
        let own = s.race.as_ref().and_then(|r| r.driver(key));
        let original = driven.map(Driven::original);
        self.editor.own.follow(own);
        self.editor.other.follow(original);
        let held: Option<Arc<[Buttons]>> = match run {
            Some(r) => Some(Arc::clone(&r.buttons)),
            None => s.buttons(key).map(Into::into),
        };
        let marks = own.map_or(Vec::new(), |d| {
            let mark = |s| {
                let at = START + d.tick_of(s).max(0.0) as usize;
                (
                    at,
                    short_name(s.point),
                    original.and_then(|o| gap_there(s, o)),
                )
            };
            d.splits.iter().map(mark).collect()
        });
        let end = match driven {
            Some(d) => usize::try_from(d.last_step() + 1 + START as i64).unwrap_or(0),
            None => own.map_or(0, |d| START + d.ghost.records().len()),
        };
        let outcome = driven.zip(run).map(|(d, r)| {
            let name = s.doc.name(GhostKey::Number(r.of));
            outcome_of(d, name.unwrap_or("the original"))
        });
        let parted = driven.and_then(|d| d.parted().filter(|p| *p <= d.last_step()));
        let ticks = s.own_ticks(key);
        let is_before_the_finish = s.finish_step(key).is_none_or(|f| ticks < f);
        Some(Now {
            key,
            held,
            is_run: run.is_some(),
            marks,
            end,
            parted: parted.map(|p| START + p as usize),
            cursor: (ticks.floor() + START as f64).max(0.0) as usize,
            playing: s.stage.transport.playing,
            outcome,
            can_drive_on: s.can_take_over(key).is_ok() && is_before_the_finish,
        })
    }

    /// The panel under the picture, in place of the bar.
    pub(super) fn editor_panel(&mut self, ui: &mut egui::Ui) {
        let Some(now) = self.now() else { return };
        if self.editor.of != Some(now.key) {
            self.editor.of = Some(now.key);
            self.editor.line = Timeline::default();
            if let Some((_, of)) = self.edited() {
                self.playback.versus = of;
            }
        }
        self.editor.line.check(now.held.as_deref());
        if now.is_run {
            for k in crate::keys::editor(ui.ctx(), surface_id(), self.view_id) {
                self.editor_key(ui.ctx(), &now, k);
            }
        }
        egui::Panel::bottom("tracks_editor").show(ui, |ui| {
            ui.add_space(4.0);
            let simple = ui.available_width() < SIMPLE;
            self.tools(ui, &now, simple);
            let lines = match ui.available_width() {
                w if w < SIMPLE => 66.0,
                w if w < ONE_LINE => 44.0,
                _ => 24.0,
            };
            room(ui, lines, |ui| self.outcome(ui, &now));
            self.surface(ui, &now, simple);
            if now.is_run {
                let height = if simple { 34.0 } else { 24.0 };
                room(ui, height, |ui| self.chosen_line(ui, &now, simple));
            }
            ui.add_space(3.0);
        });
    }

    /// What makes `want` out of the buttons there are. `is_drag`: all until it is let go is one step.
    fn make(&self, now: &Now, want: &[Buttons], is_drag: bool) {
        let Some(held) = &now.held else { return };
        if want.len() > MAX_STEPS {
            return;
        }
        let (set, cut) = to_make(now.key, held, want);
        let cut = cut.map(Command::from);
        for c in set.map(Command::from).into_iter().chain(cut) {
            if is_drag {
                self.playback.studio.send_drag(c);
            } else {
                self.playback.studio.send(c);
            }
        }
    }

    /// Goes to an update of the ghost, as far as there is a race.
    fn seek_to(&self, key: GhostKey, update: usize) -> PlaybackSeek {
        let s = self.playback.state();
        let offset = s.stage.transport.ticks() - s.own_ticks(key);
        let to = f64::from(step(update)) + offset;
        PlaybackSeek::of(Moment::Step(to.clamp(s.start(), s.end().max(s.start()))))
    }

    // --- what the keys and buttons do -----------------------------------------------------------------------

    fn editor_key(&mut self, ctx: &egui::Context, now: &Now, key: EditorKey) {
        match key {
            EditorKey::Delete => self.delete(now),
            EditorKey::Copy => self.copy(ctx, now),
            EditorKey::Cut => {
                self.copy(ctx, now);
                self.delete(now);
            }
            EditorKey::Paste(text) => {
                // Something else in the clipboard: then what was copied here last.
                if let Some(clip) = Clip::read(&text) {
                    self.editor.copied = Some(clip);
                }
                self.paste(now);
            }
            EditorKey::All => {
                self.editor.line.chosen = (now.len() > 0).then(|| Chosen::Time(0..now.len()));
            }
            EditorKey::Nothing => self.editor.line.chosen = None,
        }
    }

    fn copy(&mut self, ctx: &egui::Context, now: &Now) {
        let (Some(held), Some(chosen)) = (&now.held, &self.editor.line.chosen) else {
            return;
        };
        if let Some(clip) = Clip::of(held, chosen.updates(), chosen.buttons()) {
            ctx.copy_text(clip.text());
            self.editor.copied = Some(clip);
        }
    }

    /// At the cursor.
    fn paste(&mut self, now: &Now) {
        let (Some(held), Some(clip)) = (&now.held, &self.editor.copied) else {
            return;
        };
        let r = now.cursor..now.cursor.saturating_add(clip.steps());
        if r.end > MAX_STEPS {
            return;
        }
        self.make(now, &clip.put(held, now.cursor), false);
        self.editor.line.chosen = Some(match clip.only() {
            Some(b) => Chosen::Press(b, r),
            None => Chosen::Time(r),
        });
    }

    /// What is pressed there; the time stays.
    fn delete(&mut self, now: &Now) {
        let (Some(held), Some(chosen)) = (&now.held, &self.editor.line.chosen) else {
            return;
        };
        let r = chosen.updates();
        let change = Rewrite::Set {
            from: r.start.min(held.len()),
            to: r.end.min(held.len()),
            buttons: chosen.buttons(),
            presses: Vec::new(),
        };
        self.make(now, &change.apply(held), false);
        self.editor.line.chosen = None;
    }

    fn tools(&mut self, ui: &mut egui::Ui, now: &Now, simple: bool) {
        ui.horizontal_wrapped(|ui| {
            let studio = self.playback.studio.clone();
            let w = &mut Widgets::new(ui, &studio);
            let play = |t| egui::Button::new(t).min_size(egui::vec2(52.0, 0.0));
            if now.playing {
                w.button(play("Pause"), "Space", || PlaybackPause {});
            } else {
                w.button(play("Play"), "Space", crate::keys::play);
            }
            for (text, steps, hover) in [
                ("<", -1, "One step back (left arrow)"),
                (">", 1, "One step on (right arrow)"),
            ] {
                w.button(egui::Button::new(text), hover, || PlaybackStep { steps });
            }
            let speed = studio.read().stage.transport.speed;
            for (each, text) in SPEEDS.into_iter().filter(|(s, _)| *s <= 1.0) {
                let choice = Choice {
                    text,
                    chosen: each == speed,
                    disabled: None,
                    hover: None,
                };
                w.choice(choice, || PlaybackSet {
                    speed: Some(each),
                    ..PlaybackSet::of()
                });
            }
            w.ui.separator();
            for (text, by, hover) in [
                ("-", 0.5, "See more of the run"),
                ("+", 2.0, "See single steps. The mouse wheel does it, too."),
            ] {
                let button = egui::Button::new(text).min_size(egui::vec2(22.0, 0.0));
                if w.button_here(button, hover) {
                    self.editor.zoom_by = Some(by);
                }
            }
            if w.button_here(egui::Button::new("All"), "See the whole run") {
                self.editor.line.show_all();
            }
            w.ui.separator();
            if now.is_run {
                self.run_tools(w, now, simple);
                w.ui.separator();
            }
            self.last_tools(w, now);
        });
    }

    fn run_tools(&mut self, w: &mut Widgets<'_>, now: &Now, simple: bool) {
        let ghost = now.key;
        w.enabled = now.can_drive_on;
        let hover = if now.can_drive_on {
            "Takes the wheel at this moment. What you drive then replaces the rest of this run."
        } else {
            "Go to a moment before the finish first."
        };
        w.button(egui::Button::new("Drive from here"), hover, || {
            let at = OwnMoment {
                ghost: ghost.into(),
                step: f64::from(step(now.cursor)),
            };
            DriveTakeOver::of(ghost, Moment::Of(at))
        });
        w.enabled = true;
        w.button(egui::Button::new("Undo"), "Ctrl+Z", || EditUndo {});
        let line = &mut self.editor.line;
        if !simple {
            let draw = egui::Button::selectable(!line.choosing, "Draw");
            let hover = "Drag in a row to press its button, or pull the end of a bar";
            if w.button_here(draw, hover) {
                line.choosing = false;
            }
            let select = egui::Button::selectable(line.choosing, "Select");
            let hover = "Drag over a stretch of time to copy it, delete it or take it out. Dragging with Shift does it, too.";
            if w.button_here(select, hover) {
                line.choosing = true;
            }
        }
        let chosen = line.chosen.clone();
        w.enabled = chosen.is_some();
        if w.button_here(egui::Button::new("Copy"), "Ctrl+C") {
            let ctx = w.ui.ctx().clone();
            self.copy(&ctx, now);
        }
        w.enabled = self.editor.copied.is_some();
        if w.button_here(egui::Button::new("Paste"), "At the white line (Ctrl+V)") {
            self.paste(now);
        }
        w.enabled = chosen.is_some();
        let hover = "Lets go of what is pressed there. The time stays. (Delete)";
        if w.button_here(egui::Button::new("Delete"), hover) {
            self.delete(now);
        }
        w.enabled = true;
        if simple {
            return;
        }
        let stretch = match &chosen {
            Some(Chosen::Time(r)) => Some(r.start..r.end.min(now.len())),
            _ => None,
        };
        let stretch = stretch.filter(|r| !r.is_empty());
        let r = stretch.clone().unwrap_or(now.cursor..now.cursor + SOME);
        w.enabled = r.start <= now.len() && now.len() + r.len() <= MAX_STEPS;
        let hover = "Makes room for as much time as is selected, or for 10 steps at the white line. What is behind it happens later.";
        w.button(egui::Button::new("Insert time"), hover, || {
            RunsInsertSteps::of(ghost, step(r.start), r.len() as i32)
        });
        // A run needs its countdown and one step more.
        let cut = stretch.filter(|r| now.len() - r.len() > START);
        w.enabled = cut.is_some();
        let hover = "Takes the selected stretch out, with what is pressed in it. What is behind it happens earlier.";
        let r = cut.unwrap_or(0..1);
        w.button(egui::Button::new("Take time out"), hover, || {
            RunsDeleteSteps::of(ghost, step(r.start), step(r.end))
        });
        w.enabled = true;
    }

    fn last_tools(&self, w: &mut Widgets<'_>, now: &Now) {
        let key = now.key;
        if now.is_run {
            let keep = egui::RichText::new("Keep as a ghost").strong();
            let hover =
                "Makes an ordinary ghost of it, with these buttons. You can edit that again.";
            w.button(egui::Button::new(keep), hover, || RunsKeep::of(key));
            let discard = egui::Button::new("Discard");
            w.button(discard, "Ctrl+Z brings it back", || RunsDiscard::of(key));
        }
        let hover = "It stays in the list of ghosts";
        w.button(egui::Button::new("Close"), hover, || TimelineClose {});
    }

    /// What it has come to, always there and in one place.
    fn outcome(&self, ui: &mut egui::Ui, now: &Now) {
        let Some(o) = &now.outcome else {
            return self.why_not(ui, now);
        };
        say(ui, egui::RichText::new(&o.title).size(17.0).strong());
        if let Some(gap) = &o.gap {
            let text = egui::RichText::new(gap).size(17.0).monospace();
            say(ui, text.color(gap_color(gap))).on_hover_text("- is faster, + is slower");
        }
        say(ui, &o.more);
    }

    /// Of a ghost that cannot be edited.
    fn why_not(&self, ui: &mut egui::Ui, now: &Now) {
        let name = self.playback.name(now.key);
        if now.is_run {
            say(ui, "Getting the track ready.");
            return;
        }
        if now.held.is_some() {
            let why = "They cannot be edited, because they do not give exactly this drive here.";
            say(
                ui,
                format!("These are the buttons in the file of {name}. {why}"),
            );
            return;
        }
        let why = "The game does not record which buttons were pressed, so there are none to edit.";
        say(ui, format!("How {name} was steered. {why}"));
        let w = &mut Widgets::new(ui, &self.playback.studio);
        let hover = "Drive this track yourself and keep the drive. Then press Edit.";
        let button = egui::Button::new("Drive your own and edit it");
        w.button(button, hover, DriveStart::of);
    }

    fn surface(&mut self, ui: &mut egui::Ui, now: &Now, simple: bool) {
        let size = egui::vec2(ui.available_width(), Places::height(simple));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let places = Places::new(rect, simple);
        let Editor {
            line,
            own,
            other,
            zoom_by,
            ..
        } = &mut self.editor;
        let scene = now.scene(own, other);
        line.follow(&places, &scene);
        if let Some(by) = zoom_by.take() {
            line.zoom_here(&places, &scene, by);
        }
        let held = now.held.as_deref().filter(|_| now.is_run);
        let mut wishes = Vec::new();
        let studio = self.playback.studio.clone();
        let w = &mut Widgets::new(ui, &studio);
        let on = w.surface((surface_id(), rect), "The buttons of this ghost", |t| {
            wishes = line.touch(&places, &scene, held, simple, t);
        });
        if let Some(at) = on.pointer {
            if on.zoom != 1.0 {
                line.zoom(&places, &scene, on.zoom, at.x);
            }
            if on.along != 0.0 {
                line.go_along(&places, &scene, on.along);
            }
            ui.ctx()
                .set_cursor_icon(line.cursor_icon(&places, held, at));
        }
        line.paint(ui, &places, &scene);
        if on.focused {
            let stroke = ui.visuals().selection.stroke;
            let outside = egui::StrokeKind::Outside;
            ui.painter().rect_stroke(rect, 2.0, stroke, outside);
        }
        for wish in wishes {
            match wish {
                Wish::Seek(update) if update != now.cursor => {
                    studio.send_drag(self.seek_to(now.key, update));
                }
                Wish::Seek(_) => {}
                Wish::Make(want) => self.make(now, &want, true),
            }
        }
    }

    /// The chosen press in numbers, and how it is done.
    fn chosen_line(&mut self, ui: &mut egui::Ui, now: &Now, simple: bool) {
        let Some(held) = now.held.as_deref().filter(|_| now.is_run) else {
            return;
        };
        let studio = self.playback.studio.clone();
        let w = &mut Widgets::new(ui, &studio);
        match self.editor.line.chosen.clone() {
            Some(Chosen::Press(button, r)) => {
                say(w.ui, egui::RichText::new(name_of(button)).strong());
                let new = if simple {
                    self.small_steps(w, &r)
                } else {
                    number_fields(w, &r)
                };
                say(
                    w.ui,
                    egui::RichText::new(format!("{} steps", r.len())).weak(),
                );
                let Some(new) = new else { return };
                let all = r.start.min(new.start)..r.end.max(new.end);
                if let Wish::Make(want) = self.editor.line.set(button, all, new, held) {
                    self.make(now, &want, true);
                }
            }
            Some(Chosen::Time(r)) => {
                let (from, to, n) = (step(r.start), step(r.end), r.len());
                say(w.ui, format!("Selected: step {from} to {to}, {n} steps"));
            }
            None if simple => self.press_here(w, now, held),
            None => {
                let how = "Each bar is a button that is held down. Drag in a row to draw one, or pull its end: the car drives it again at once.";
                say(w.ui, egui::RichText::new(how).weak());
            }
        }
    }

    /// With a finger: a step more or less at each end.
    fn small_steps(&self, w: &mut Widgets<'_>, r: &Range<usize>) -> Option<Range<usize>> {
        let mut new = r.clone();
        let button = |w: &mut Widgets<'_>, text: &str, hover: &str| {
            let big = egui::Button::new(text).min_size(egui::vec2(66.0, 30.0));
            w.button_here(big, hover)
        };
        if button(w, "Start -", "Pressed one step earlier") {
            new.start = new.start.saturating_sub(1);
        }
        if button(w, "Start +", "Pressed one step later") {
            new.start = (new.start + 1).min(new.end - 1);
        }
        if button(w, "End -", "Let go one step earlier") {
            new.end = (new.end - 1).max(new.start + 1);
        }
        if button(w, "End +", "Let go one step later") {
            new.end += 1;
        }
        if new == *r {
            return None;
        }
        // Every tap is a step of its own.
        self.playback.studio.begin_drag();
        Some(new)
    }

    fn press_here(&mut self, w: &mut Widgets<'_>, now: &Now, held: &[Buttons]) {
        let Some(button) = self.editor.line.row else {
            let how = "Tap a bar to change it, or a row to press its button there.";
            say(w.ui, egui::RichText::new(how).weak());
            return;
        };
        let text = format!("Press {} here", name_of(button));
        let big = egui::Button::new(text).min_size(egui::vec2(120.0, 30.0));
        if w.button_here(big, "At the white line, for 10 steps") {
            let r = now.cursor..now.cursor + SOME;
            self.playback.studio.begin_drag();
            if let Wish::Make(want) = self.editor.line.set(button, r.clone(), r, held) {
                self.make(now, &want, true);
            }
        }
    }

    // --- in the picture -------------------------------------------------------------------------------------

    /// Where the run and its original part.
    pub(super) fn editor_marks(&self, ui: &egui::Ui, rect: egui::Rect, camera: &Camera) {
        let s = self.playback.state();
        let Some(GhostKey::Number(n)) = s.stage.timeline.filter(|_| !s.drive.is_on()) else {
            return;
        };
        let place = s.driven(n).and_then(|d| {
            let at = usize::try_from(d.parted()?).ok()?;
            Some(d.result()?.ghost.records().get(at)?.position())
        });
        let Some(at) = place.map(|p| p.map(|v| v as f32 / 4096.0)) else {
            return;
        };
        let Some(p) = super::over::project(rect, camera, at) else {
            return;
        };
        let ring = egui::Stroke::new(2.0, egui::Color32::WHITE);
        let inside = egui::Color32::from_black_alpha(120);
        ui.painter()
            .with_clip_rect(rect)
            .circle(p, 6.0, inside, ring);
        let beside = p + egui::vec2(0.0, 20.0);
        super::over::draw_label(ui, rect, beside, "Not the same from here", [255; 3], &[]);
    }
}

/// The steps of a press, to be typed: the new ones, if somebody has.
fn number_fields(w: &mut Widgets<'_>, r: &Range<usize>) -> Option<Range<usize>> {
    let (start, end) = (step(r.start), step(r.end));
    let hover = "The step in which it is pressed. 0 is where the clock starts.";
    let from = w.step_field("from step", hover, start, (step(0), end - 1));
    let hover = "The step in which it is up again";
    let to = w.step_field("to", hover, end, (start + 1, step(MAX_STEPS)));
    let new = from.map_or(r.start, update)..to.map_or(r.end, update);
    (new != *r && !new.is_empty()).then_some(new)
}
