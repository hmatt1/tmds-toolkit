//! Driving yourself, in the Tracks view: the button beside Play, the bar and the race display while somebody drives, the keys, and what can
//! be done with a drive afterwards. The car and the clock are the session's (`tmds-session`, `drive.rs`), the keys `crate::keys`'.

#![forbid(clippy::disallowed_methods)]

use eframe::egui::{self, Align2, Color32, FontId};
use tmds_core::tracks::HudTime;
use tmds_session::{
    Change, Check, Does, DrivePause, DriveRestart, DriveResume, DriveSetKeys, DriveStart,
    DriveStop, DriveTakeOver, Driving, GhostKey, GhostsFollow, Grade, Moment, PlaybackSeek, Status,
    Wheel, gap, point_name,
};

use super::camera::Mode;
use super::garage::Car;
use super::ghost_ui::{gap_color, raw_time};
use super::{Opened, TracksView};
use crate::keys::{Chosen, back};
use crate::save::{Kind, Saver};
use crate::viewers::on_a_phone;
use crate::widgets::Widgets;

/// Steps for which the last checkpoint stays on the screen, and the "Go!".
const SPLIT_SHOWN: i64 = 200;
const GO_SHOWN: i64 = 50;
/// Late updates in a second from which on it is said that the race is too slow.
const TOO_LATE: u32 = 6;
/// Squared distances from the driver's car (u): nearer than the first, another car is not drawn, nearer than the second it has no
/// shadow. The game's rule for the medals round the player (`docs/formats/ghosts.md` 5.5).
const HIDE: f64 = 0x19A as f64 / 4096.0;
const NO_SHADOW: f64 = 0x5000 as f64 / 4096.0;

/// What of driving is the view's own.
#[derive(Default)]
pub struct DriveView {
    /// A driving key or a pad has been used. Until then the keys are shown with every drive: a phone has none.
    knows_keys: bool,
    /// They are shown now.
    keys_open: bool,
    /// Waits for a key to be pressed for this.
    changing: Option<Does>,
    /// Stop was pressed: what is to become of the drive?
    stopping: bool,
    /// The camera from before.
    before: Option<Mode>,
    was_on: bool,
    /// The drive that was kept last, until somebody has read that.
    kept: Option<GhostKey>,
    pub saver: Saver,
}

/// What a finish is worth, in words, and how much was missing for more.
fn result(time: i32, won: Option<Grade>, goals: &[(Grade, u32)]) -> (String, Option<String>) {
    let title = match won {
        Some(Grade::Author) => "Author medal!",
        Some(Grade::Gold) => "Gold medal!",
        Some(Grade::Silver) => "Silver medal!",
        Some(Grade::Bronze) => "Bronze medal!",
        None => "No medal this time",
    };
    // As fast as a medal's time is not enough, as in the game.
    let missed = goals.iter().find(|(_, goal)| time.unsigned_abs() >= *goal);
    let more = missed.map(|(g, goal)| {
        let by = HudTime::from_raw((time.unsigned_abs() - goal).min(i32::MAX as u32) as i32);
        format!("{by} slower than {}", g.name())
    });
    (title.to_owned(), more)
}

/// Where a drive is kept, said plainly: nobody should lose one by surprise.
const KEPT_UNTIL: &str = if cfg!(target_arch = "wasm32") {
    "It stays until you close this page. Save it as a file to have it longer."
} else {
    "It stays until you close the program. Save it as a file to have it longer."
};

/// What is done, in the words of the list of keys, and what there is to know about it.
fn words(d: Does) -> (&'static str, &'static str) {
    match d {
        Does::Left => ("Steer left", ""),
        Does::Right => ("Steer right", ""),
        Does::Accelerate => ("Accelerate", "A on the console"),
        Does::Brake => (
            "Brake, reverse",
            "B on the console. In the air it slows the car, too.",
        ),
        Does::AirBrake => (
            "Slow down in the air only",
            "Down on the console. It does nothing on the ground, so you can hold it for a landing without braking.",
        ),
        Does::Respawn => (
            "Back to the last checkpoint",
            "X on the console. The clock runs on. Before the first checkpoint it is a restart.",
        ),
        Does::Horn => (
            "Horn (no sound yet)",
            "R on the console. A kept drive has it all the same.",
        ),
        Does::Restart => ("Restart", "From the countdown, also after the finish"),
        Does::Back => (
            "Back 2 seconds",
            "Undoes a mistake. What was driven since is gone.",
        ),
        Does::Pause => ("Pause", "Any driving key goes on"),
    }
}

/// Text that can be read on any ground.
fn say(p: &egui::Painter, at: egui::Pos2, anchor: Align2, text: &str, size: f32, color: Color32) {
    let font = FontId::proportional(size);
    let shadow = Color32::from_black_alpha(200);
    let by = (size / 16.0).max(1.0);
    p.text(at + egui::vec2(by, by), anchor, text, font.clone(), shadow);
    p.text(at, anchor, text, font, color);
}

/// A card in the middle of the picture.
fn card(ui: &egui::Ui, rect: egui::Rect, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    let width = (rect.width() - 24.0).clamp(200.0, 460.0);
    egui::Area::new(egui::Id::unique(name))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(rect.center())
        .constrain_to(rect)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(width);
                add(ui);
            });
        });
}

impl TracksView {
    pub(super) fn is_driving(&self) -> bool {
        self.playback.state().drive.is_on()
    }

    /// Beside Play. It is on every race, and only there: this bar is.
    pub(super) fn drive_button(&self, w: &mut Widgets<'_>) {
        let text = egui::RichText::new("Drive").size(18.0).strong();
        let button = egui::Button::new(text).min_size(egui::vec2(72.0, 30.0));
        let hover = "Drive this track yourself, against the ghosts that are shown";
        w.button(button, hover, DriveStart::of);
    }

    /// Somebody has got to the wheel, or left it, since the last frame.
    fn follow_the_drive(&mut self, ctx: &egui::Context) {
        let (is_on, is_persons, ended) = {
            let s = self.playback.state();
            let is_persons = s.drive.who() == Some(tmds_session::Caller::Person);
            (s.drive.is_on(), is_persons, s.ended.clone())
        };
        if is_on == self.driving.was_on {
            return;
        }
        self.driving.was_on = is_on;
        self.driving.stopping = false;
        self.driving.changing = None;
        self.driving.saver.clear();
        if is_on {
            self.driving.kept = None;
            self.driving.before = Some(self.mode);
            self.driving.keys_open = is_persons && !self.driving.knows_keys;
            self.set_mode(Mode::Follow);
            return;
        }
        if let Some(id) = self.view_id {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.driving.kept = ended.and_then(|e| e.ghost);
        let before = self.driving.before.take();
        // A kept drive is followed from where it ended.
        if let Some(mode) = before.filter(|_| self.driving.kept.is_none()) {
            self.set_mode(mode);
        }
    }

    /// The whole view while somebody drives: the picture, and a small bar. Whether somebody does.
    pub(super) fn drive_ui(&mut self, ui: &mut egui::Ui) -> bool {
        self.follow_the_drive(ui.ctx());
        if !self.is_driving() {
            return false;
        }
        self.screen.load(super::LOAD_BUDGET);
        let loads_track = self.screen.picture.loading.is_some();
        let loads_cars = self.step_ghosts(ui.ctx());
        egui::Panel::bottom("tracks_drive").show(ui, |ui| self.drive_bar(ui));
        let rect = ui.available_rect_before_wrap();
        self.viewport(ui);
        self.drive_over(ui, rect);
        let waits = {
            let s = self.playback.state();
            let begun = s.drive.wheel().is_some_and(Wheel::has_begun);
            if !loads_track && !loads_cars && s.is_ready() && !self.driving.keys_open {
                self.playback.studio.tell_ready_to_drive();
            }
            !begun && !self.driving.keys_open
        };
        // On a lost device nothing is loaded any more, and nothing begins.
        if waits && !self.screen.device_lost() {
            ui.ctx().request_repaint();
        }
        true
    }

    /// The driver's car, for the picture.
    pub(super) fn drivers_car(&self) -> Option<Car> {
        let s = self.playback.state();
        let w = s.drive.wheel()?;
        if !self.screen.picture.garage.has_paint(w.skin) {
            return None;
        }
        Some(Car {
            skin: w.skin,
            parts: w.car(self.rig()?)?,
            shadow: true,
        })
    }

    /// Whether a ghost's car is drawn beside the driver's, and with its shadow. `at`: its place, raw.
    pub(super) fn beside_the_driver(&self, at: [i32; 3]) -> (bool, bool) {
        let s = self.playback.state();
        let Some(w) = s.drive.wheel().filter(|_| self.playback.hide_overlaps) else {
            return (true, true);
        };
        let me = w.position();
        let apart = |k: usize| (f64::from(at[k]) / 4096.0 - f64::from(me[k])).powi(2);
        let apart = apart(0) + apart(1) + apart(2);
        (apart > HIDE, apart >= NO_SHADOW)
    }

    // --- the bar --------------------------------------------------------------------------------------------

    fn drive_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let keys = self.playback.state().keys.clone();
        let hint = |d: Does| {
            let (_, more) = words(d);
            let key = keys.of(d).first().map_or("", String::as_str);
            format!("{more}. Key: {}", crate::keys::label(key))
        };
        let (paused, over, began) = {
            let s = self.playback.state();
            let status = s.drive.wheel().map(Wheel::status);
            let began = s.drive.wheel().is_some_and(Wheel::has_begun);
            (
                began && status == Some(Status::Paused),
                matches!(status, Some(Status::Over | Status::Full)),
                began,
            )
        };
        let mut open_keys = false;
        let mut stop = false;
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let button = |t: &str| egui::Button::new(t.to_owned()).min_size(egui::vec2(72.0, 30.0));
            w.enabled = began && !over;
            if paused {
                w.button(button("Resume"), "Drive on", || DriveResume {});
            } else {
                w.button(button("Pause"), &hint(Does::Pause), || DrivePause {});
            }
            w.enabled = began;
            w.button(button("Restart"), &hint(Does::Restart), DriveRestart::of);
            w.button_for_all(button("Back 2 s"), &hint(Does::Back), back());
            w.enabled = true;
            let hover = "Stop driving, and choose what becomes of this drive";
            stop = w.button_here(button("Stop"), hover);
            open_keys = w.button_here(button("Keys"), "Which keys do what, and choosing others");
        });
        if stop {
            if began {
                self.playback.studio.send(DrivePause {});
                self.driving.stopping = true;
            } else {
                self.playback.studio.send(DriveStop::of());
            }
        }
        if open_keys {
            self.driving.keys_open = !self.driving.keys_open;
            self.driving.changing = None;
            if self.driving.keys_open && began && !over {
                self.playback.studio.send(DrivePause {});
            }
        }
        ui.add_space(4.0);
    }

    // --- over the picture -----------------------------------------------------------------------------------

    fn drive_over(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let touched = {
            let s = self.playback.state();
            s.drive.wheel().is_some_and(|w| w.touched && !w.has_begun())
        };
        // Whoever has pressed a driving key knows them, and goes on with one, too.
        let runs = {
            let s = self.playback.state();
            let w = s.drive.wheel();
            self.driving.knows_keys |= w.is_some_and(|w| w.touched);
            w.is_some_and(Wheel::is_running)
        };
        if (touched || runs) && self.driving.changing.is_none() {
            self.driving.keys_open = false;
        }
        self.driving.stopping &= !runs;
        self.race_display(ui, rect);
        if self.driving.keys_open {
            return self.keys_card(ui, rect);
        }
        let status = self.playback.state().drive.wheel().map(Wheel::status);
        let refused = self
            .playback
            .state()
            .drive
            .wheel()
            .and_then(Wheel::refused)
            .is_some();
        if matches!(status, Some(Status::Over | Status::Full)) || self.driving.stopping {
            self.end_card(ui, rect);
        } else if refused {
            self.refused_card(ui, rect);
        }
    }

    /// Time, speed, lap, the last checkpoint and the countdown. Plain numbers; the game's own pictures come later.
    fn race_display(&self, ui: &egui::Ui, rect: egui::Rect) {
        let p = ui.painter().with_clip_rect(rect);
        let s = self.playback.state();
        let Driving::At(w) = &s.drive else {
            say(
                &p,
                rect.center(),
                Align2::CENTER_CENTER,
                "Getting the car ready.",
                20.0,
                Color32::WHITE,
            );
            return;
        };
        let small = rect.width() < 520.0;
        let (big, mid) = if small { (24.0, 16.0) } else { (34.0, 20.0) };
        let below = rect.bottom() - 10.0;
        let left = egui::pos2(rect.left() + 14.0, below);
        say(
            &p,
            left,
            Align2::LEFT_BOTTOM,
            &w.clock().to_string(),
            big,
            Color32::WHITE,
        );
        let speed = format!("{} km/h", w.kmh());
        let right = egui::pos2(rect.right() - 14.0, below);
        say(&p, right, Align2::RIGHT_BOTTOM, &speed, big, Color32::WHITE);
        let (lap, laps) = w.lap();
        if laps > 1 {
            let at = egui::pos2(left.x, below - big * 1.25);
            let lap = format!("Lap {lap} of {laps}");
            say(&p, at, Align2::LEFT_BOTTOM, &lap, mid, Color32::WHITE);
        }
        let step = w.step_now();
        let middle = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.28);
        if let Some(n) = w.countdown() {
            let n = n.to_string();
            say(
                &p,
                middle,
                Align2::CENTER_CENTER,
                &n,
                big * 2.6,
                Color32::WHITE,
            );
        } else if step < GO_SHOWN {
            let go = Color32::from_rgb(120, 230, 120);
            say(&p, middle, Align2::CENTER_CENTER, "Go!", big * 2.0, go);
        }
        // The last checkpoint, against the ghost that is raced.
        let top = egui::pos2(rect.center().x, rect.top() + 12.0);
        let race = s.race.as_ref();
        let last = w.last_split().filter(|(_, at)| step - at < SPLIT_SHOWN);
        if let Some((split, _)) = last.filter(|_| w.finish_raw().is_none()) {
            let said = format!("{}  {}", point_name(split.point), raw_time(split.time_raw));
            say(&p, top, Align2::CENTER_TOP, &said, mid, Color32::WHITE);
            let rival = w.against.and_then(|k| Some((k, race?.driver(k)?)));
            if let Some((k, d)) = rival
                && let Some(gap) = gap(&split, d)
            {
                let at = top + egui::vec2(0.0, mid * 1.4);
                let said = format!("{gap} to {}", self.playback.name_inside(k));
                say(&p, at, Align2::CENTER_TOP, &said, mid, gap_color(&gap));
            }
        }
        if let Some(time) = w.finish_raw()
            && w.status() != Status::Over
        {
            let goals = race.map(|r| r.goals()).unwrap_or_default();
            let (title, _) = result(time, race.and_then(|r| r.grade(time)), &goals);
            say(
                &p,
                middle,
                Align2::CENTER_CENTER,
                "Finish!",
                big * 1.6,
                Color32::WHITE,
            );
            let at = middle + egui::vec2(0.0, big * 1.5);
            say(
                &p,
                at,
                Align2::CENTER_CENTER,
                &title,
                mid * 1.2,
                Color32::WHITE,
            );
        }
        let is_waiting = crate::keys::is_waiting(w);
        if is_waiting && !self.driving.stopping && !self.driving.keys_open && w.refused().is_none()
        {
            let center = rect.center();
            say(
                &p,
                center,
                Align2::CENTER_CENTER,
                "Paused",
                big,
                Color32::WHITE,
            );
            let at = center + egui::vec2(0.0, big);
            let how = "Any driving key goes on.";
            say(&p, at, Align2::CENTER_CENTER, how, mid, Color32::WHITE);
        }
        if w.late() > TOO_LATE {
            let at = egui::pos2(rect.center().x, below);
            let slow = "This computer is busy: the race runs slower.";
            say(&p, at, Align2::CENTER_BOTTOM, slow, 14.0, Color32::WHITE);
        }
    }

    /// Where the simulation cannot go on, because the game itself would do something nobody can know.
    fn refused_card(&self, ui: &egui::Ui, rect: egui::Rect) {
        card(ui, rect, "tracks_refused", |ui| {
            ui.label(
                "It cannot go on from here: too many blocks are close to the car, and the real game would go wrong at this place.",
            );
            ui.add_space(6.0);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let text = egui::RichText::new("Go back 2 seconds").strong();
            w.button_for_all(
                egui::Button::new(text),
                "Then any driving key goes on",
                back(),
            );
        });
    }

    /// After the finish, or after Stop.
    fn end_card(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let s = self.playback.state();
        let Some(w) = s.drive.wheel() else { return };
        let race = s.race.as_ref();
        let goals = race.map(|r| r.goals()).unwrap_or_default();
        let (title, lines) = match w.finish_raw() {
            Some(time) => {
                let won = race.and_then(|r| r.grade(time));
                let (title, more) = result(time, won, &goals);
                let mut lines = vec![HudTime::from_raw(time).to_string()];
                lines.extend(more);
                (title, lines)
            }
            None if w.step_now() <= 0 => ("Not started yet".to_owned(), Vec::new()),
            None => (
                "Stopped before the finish".to_owned(),
                vec![format!("At {}", w.clock())],
            ),
        };
        let can_keep = w.drive().record_count() > 0;
        let can_go_on = w.status() == Status::Paused;
        drop(s);
        let mut go_on = false;
        card(ui, rect, "tracks_drive_end", |ui| {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(title).size(24.0).strong());
                for (i, l) in lines.iter().enumerate() {
                    let size = if i == 0 { 20.0 } else { 14.0 };
                    let text = egui::RichText::new(l).size(size);
                    ui.label(if i == 0 { text.strong() } else { text });
                }
            });
            ui.add_space(8.0);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let button = |t: &str| {
                    egui::Button::new(egui::RichText::new(t).size(16.0))
                        .min_size(egui::vec2(96.0, 32.0))
                };
                w.enabled = can_keep;
                let hover =
                    "Makes a ghost of this drive, with its buttons. Ctrl+Z takes it away again.";
                w.button(button("Keep it"), hover, || DriveStop {
                    keep: true,
                    ..DriveStop::of()
                });
                w.enabled = true;
                let hover =
                    "From the countdown. This drive is gone then, unless you keep it first.";
                w.button(button("Drive again"), hover, DriveRestart::of);
                w.enabled = can_keep;
                let hover = "Keeps it, too, so that there is something to watch";
                let watch = [
                    DriveStop {
                        keep: true,
                        ..DriveStop::of()
                    }
                    .into(),
                    PlaybackSeek::of(Moment::Step(0.0)).into(),
                    crate::keys::play().into(),
                ];
                w.button_for_all(button("Watch it"), hover, watch);
                w.enabled = true;
                if can_go_on {
                    go_on = w.button_here(button("Drive on"), "It was not meant that way");
                }
                w.button(button("Leave"), "Without keeping it", DriveStop::of);
            });
        });
        if go_on {
            self.playback.studio.send(DriveResume {});
        }
    }

    /// Which keys do what. It comes up with the first drive, and the race waits for it.
    fn keys_card(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let keys = self.playback.state().keys.clone();
        let changing = &mut self.driving.changing;
        let studio = &self.playback.studio;
        if let Some(d) = *changing {
            match crate::keys::chosen(ui.ctx()) {
                Chosen::NotYet => {}
                Chosen::Never => *changing = None,
                Chosen::Key(key) => {
                    studio.send(DriveSetKeys::of(d, vec![key]));
                    *changing = None;
                }
            }
        }
        let begins = {
            let s = self.playback.state();
            s.drive.wheel().is_none_or(|w| !w.has_begun())
        };
        let mut close = false;
        card(ui, rect, "tracks_keys", |ui| {
            ui.label(egui::RichText::new("How to drive").size(20.0).strong());
            if on_a_phone(ui) {
                ui.label(
                    "Driving needs a keyboard or a gamepad. Buttons for the finger come later.",
                );
            }
            egui::ScrollArea::vertical()
                .max_height((rect.height() - 130.0).max(60.0))
                .show(ui, |ui| {
                    egui::Grid::new("tracks_keys_grid")
                        .num_columns(3)
                        .striped(true)
                        .show(ui, |ui| {
                            for d in Does::ALL {
                                let (what, more) = words(d);
                                let label = ui.label(what);
                                if !more.is_empty() {
                                    label.on_hover_text(more);
                                }
                                let of: Vec<String> =
                                    keys.of(d).iter().map(|k| crate::keys::label(k)).collect();
                                let text = match *changing == Some(d) {
                                    true => "press a key".to_owned(),
                                    false if of.is_empty() => "none".to_owned(),
                                    false => of.join("  or  "),
                                };
                                ui.strong(text);
                                let w = &mut Widgets::new(ui, studio);
                                let button = egui::Button::new("Change").small();
                                if w.button_here(button, "Then press the key you want for this") {
                                    *changing = Some(d);
                                }
                                ui.end_row();
                            }
                        });
                });
            ui.weak("Gamepad: the stick or the cross steers, A or the right trigger accelerates, B, X or the left trigger brakes, Y goes back to the \
                     checkpoint, Start pauses.");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, studio);
                let text = if begins { "Start" } else { "Close" };
                let text = egui::RichText::new(text).size(16.0).strong();
                let button = egui::Button::new(text).min_size(egui::vec2(96.0, 32.0));
                close = w.button_here(button, "Or press any driving key");
                if keys != tmds_session::Keys::default() {
                    let usual = Does::ALL.map(|d| DriveSetKeys::of(d, Change::Reset).into());
                    let hover = "Every key as it was in the beginning";
                    w.button_for_all(egui::Button::new("Usual keys"), hover, usual);
                }
                if begins {
                    w.button(
                        egui::Button::new("Not now"),
                        "Back to watching",
                        DriveStop::of,
                    );
                }
            });
        });
        if close {
            self.driving.keys_open = false;
            self.driving.changing = None;
        }
    }

    // --- afterwards -----------------------------------------------------------------------------------------

    /// Above the bar, after a drive was kept: what became of it, and what now.
    pub(super) fn kept_line(&mut self, ui: &mut egui::Ui) {
        let Some(key) = self.driving.kept else { return };
        let name = self.playback.name(key);
        let GhostKey::Number(n) = key else { return };
        let is_there = self.playback.state().doc.has(n);
        if !is_there {
            // Ctrl+Z.
            self.driving.kept = None;
            return;
        }
        let mut close = false;
        egui::Panel::bottom("tracks_kept").show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("Kept as {name}."));
                ui.label(KEPT_UNTIL);
            });
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let watch = [
                    GhostsFollow::of(key).into(),
                    PlaybackSeek::of(Moment::Step(0.0)).into(),
                    crate::keys::play().into(),
                ];
                w.button_for_all(egui::Button::new("Watch it"), "From the start", watch);
                w.button(egui::Button::new("Drive again"), "", || DriveStart {
                    against: Some(key.into()),
                    ..DriveStart::of()
                });
                self.save_button(ui, n, &name);
                let w = &mut Widgets::new(ui, &self.playback.studio);
                close = w.button_here(egui::Button::new("OK"), "Hides this line; the ghost stays");
            });
            self.driving.saver.show_message(ui);
            ui.add_space(2.0);
        });
        if close {
            self.driving.kept = None;
        }
    }

    fn save_button(&mut self, ui: &mut egui::Ui, number: u32, name: &str) {
        if self.driving.saver.button(ui, "Save as a file", true) {
            let file = self.playback.state().file_of(number);
            match file {
                Some(bytes) => self.driving.saver.start(ui.ctx(), name, Kind::Ghost, bytes),
                None => self.driving.saver.fail("This ghost is gone.".into()),
            }
        }
    }

    /// In the details: what can be done with the followed ghost if it is one of the project's.
    pub(super) fn own_ghost(&mut self, ui: &mut egui::Ui) {
        let Some((key @ GhostKey::Number(n), _)) = self.playback.focus() else {
            return;
        };
        let (check, has_buttons, can, step) = {
            let s = self.playback.state();
            let has = s.doc.file(n).is_some_and(|f| f.block().is_some());
            let step = s.stage.transport.ticks();
            (
                s.checks.get(&n).cloned(),
                has,
                s.can_take_over(key).is_ok(),
                step,
            )
        };
        let said = match &check {
            _ if !has_buttons => {
                "This ghost has no buttons: it can be watched, not driven on.".to_owned()
            }
            None | Some(Check::Checking(_)) => "Trying its buttons.".to_owned(),
            Some(Check::Same) => {
                "Its buttons are in it, and they give exactly this drive.".to_owned()
            }
            Some(Check::Differs { step, why }) => {
                let at = f64::from(tmds_core::ghosts::TICK) * *step as f64 / 4096.0;
                format!("Its buttons give another drive from about {at:.1} s on: {why}.")
            }
            Some(Check::NotChecked(why)) => format!("Its buttons could not be tried: {why}."),
        };
        ui.add_space(4.0);
        ui.label(said);
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.enabled = can;
            let hover =
                "Takes the wheel at this moment. Everything before it stays as it was driven.";
            w.button(egui::Button::new("Drive from here"), hover, || {
                DriveTakeOver::of(GhostKey::Number(n), Moment::Step(step))
            });
            let name = self.playback.name(key);
            self.save_button(ui, n, &name);
        });
        if self.driving.kept.is_none() {
            self.driving.saver.show_message(ui);
        }
    }

    /// Tells the session how the open track can be driven on, with the balloons it is shown with.
    pub(super) fn bring_grounds(&self) {
        let balloon = self.options.balloon_variant;
        self.playback.studio.bring_grounds(balloon, self.grounds());
    }

    /// The balloons decide a collision shape on some tracks.
    fn grounds(&self) -> Option<tmds_session::Grounds> {
        let (Some(rom), super::DataState::Ready(data), Some(Opened { track, .. })) =
            (self.rom.clone(), &self.state, &self.opened)
        else {
            return None;
        };
        let (library, source) = (std::rc::Rc::clone(&data.library), track.source);
        Some(Box::new(move |balloon_variant| {
            let made = rom.with_views(|_, vfs| {
                let options = tmds_core::tracks::PlaceOptions { balloon_variant };
                let track = library.load(vfs, &source, options);
                let track = track.map_err(|e| e.to_string())?;
                let cars = tmds_core::cars::CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
                tmds_session::World::load(vfs, &library, &cars, &track).map_err(|e| e.to_string())
            });
            made.and_then(|w| w)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_says_what_was_missing() {
        let goals = [
            (Grade::Bronze, 30 * 4096),
            (Grade::Silver, 27 * 4096),
            (Grade::Gold, 25 * 4096),
        ];
        let said = |s: i32, won| result(s * 4096, won, &goals);
        assert_eq!(said(20, Some(Grade::Gold)), ("Gold medal!".into(), None));
        let (title, more) = said(26, Some(Grade::Silver));
        assert_eq!(title, "Silver medal!");
        assert_eq!(more.as_deref(), Some("0:01.00 slower than gold"));
        let (title, more) = said(30, None);
        assert_eq!(title, "No medal this time");
        // As fast as bronze is not bronze.
        assert_eq!(more.as_deref(), Some("0:00.00 slower than bronze"));
    }
}
