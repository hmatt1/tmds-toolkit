//! Driving yourself, in the Tracks view: the button beside Play, the bar and the race display while somebody drives, the keys, and what can
//! be done with a drive afterwards. The car and the clock are the session's (`tmds-session`, `drive.rs`), the keys `crate::keys`'.

#![forbid(clippy::disallowed_methods)]

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId};
use tmds_core::hzc::Hzc;
use tmds_core::tracks::HudTime;
use tmds_session::{
    Change, Check, Does, DriveBringBack, DriveKeepLast, DrivePause, DriveResume, DriveSetKeys,
    DriveStart, DriveStop, DriveTakeOver, Driving, GhostKey, GhostsFollow, GhostsRemove, GhostsSet,
    Grade, LastDrive, Moment, PlaybackSeek, PlaybackSet, StartSign, Status, Stored, Wheel, Wish,
    World, gap, point_name,
};
use tmds_sim::{CarModel, SetupError, TrackMap};

use super::camera::Mode;
use super::garage::Car;
use super::ghost_ui::{gap_color, raw_time};
use super::{Opened, TracksView};
use crate::keys::{Chosen, GOES_ON, again, back};
use crate::save::{Kind, Saver};
use crate::viewers::on_a_phone;
use crate::widgets::Widgets;

/// Steps for which the last checkpoint stays on the screen.
const SPLIT_SHOWN: i64 = 200;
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
    /// What [`tmds_session::State::kept_last`] has said before.
    last: Option<(u64, u32)>,
    /// Those of the held drives that the person does not want to be told of any more.
    not_wanted: Vec<usize>,
    /// The kept drive that is being saved as a file.
    saving: Option<u32>,
    /// If that is a run: what of it is being saved. It may be changed before the file is there.
    saving_run: Option<std::sync::Arc<tmds_session::Run>>,
    /// The one that was saved last: what is in its file is said below it.
    told_file: Option<u32>,
    /// The followed ghost is being given another name: which one, and what has been typed.
    renaming: Option<(GhostKey, Option<String>)>,
    /// Ctrl or the like was pressed for this.
    refused_key: bool,
    pub saver: Saver,
}

/// Letters of a name, as the library takes them.
const NAME: usize = crate::library::rules::MAX_NAME;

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

/// What becomes of a run if a drive goes into it that is one's own from this step on, or all of it.
fn into_the_run(driven_from: Option<i64>) -> String {
    let what = match driven_from {
        Some(step) => {
            let raw = step
                .max(0)
                .saturating_mul(i64::from(tmds_core::ghosts::TICK));
            let at = HudTime::from_raw(i32::try_from(raw).unwrap_or(i32::MAX));
            format!("From {at} on the run is what you have driven; what it had there is gone.")
        }
        None => "You have begun again, so this drive replaces the whole run.".to_owned(),
    };
    format!("{what} Ctrl+Z brings the old one back.")
}

/// What becomes of a drive that is in the library. There is no original of it elsewhere, and a browser can clear what it keeps.
const KEPT_HERE: &str = if cfg!(target_arch = "wasm32") {
    "You find it on this track the next time, and in the library. But your browser may clear what it keeps: save a drive that you care about as a \
     file."
} else {
    "You find it on this track the next time, and in the library."
};

/// What becomes of a drive that is only here, said plainly: nobody should lose one by surprise.
const ONLY_HERE: &str = if cfg!(target_arch = "wasm32") {
    "It stays until you close this page. Save it as a file: \"Add file\" opens it again."
} else {
    "It stays until you close the program. Save it as a file: \"Add file\" opens it again."
};

/// How long chosen keys last if they cannot be stored.
const KEYS_LAST: &str = if cfg!(target_arch = "wasm32") {
    "Keys you choose last until you close this page."
} else {
    "Keys you choose last until you close the program."
};

/// What a gamepad does, where there can be one.
const PAD: &str = if cfg!(any(windows, target_os = "macos", target_arch = "wasm32")) {
    "Gamepad: the stick or the cross steers, A or the right trigger accelerates, B, X or the left trigger brakes, Y goes back to the \
     checkpoint, Start pauses."
} else {
    "Gamepads don't work in this program on Linux yet. They do in the browser version."
};
/// Browsers know the buttons of some pads only by their numbers.
const PAD_LIMIT: &str = if cfg!(target_arch = "wasm32") {
    " If nothing happens, your browser doesn't know this pad's buttons, and it can't be used here."
} else {
    ""
};

/// "2026-12-23", from days since 1970-01-01 ([the rule](https://howardhinnant.github.io/date_algorithms.html#civil_from_days)).
fn date(days: u32) -> String {
    let z = u64::from(days) + 719_468;
    let (era, of_era) = (z / 146_097, z % 146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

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
            "Horn",
            "R on the console. A kept drive has it, too, whether the sound is on or not.",
        ),
        Does::Restart => ("Restart", "From the countdown, also after the finish"),
        Does::Back => (
            "Back 2 seconds",
            "Undoes a mistake. What was driven since is gone.",
        ),
        Does::Pause => ("Pause", GOES_ON),
    }
}

/// Text that can be read on any ground.
pub(super) fn say(
    p: &egui::Painter,
    at: egui::Pos2,
    anchor: Align2,
    text: &str,
    size: f32,
    color: Color32,
) {
    let font = FontId::proportional(size);
    let shadow = Color32::from_black_alpha(200);
    let by = (size / 16.0).max(1.0);
    p.text(at + egui::vec2(by, by), anchor, text, font.clone(), shadow);
    p.text(at, anchor, text, font, color);
}

/// Below this width of the picture there is no room for things beside each other.
const NARROW: f32 = 520.0;

/// The signs of the start in plain numbers, where the game's own pictures cannot be shown.
pub(super) fn plain_start_sign(p: &egui::Painter, rect: egui::Rect, sign: StartSign) {
    let big = if rect.width() < NARROW { 24.0 } else { 34.0 };
    let middle = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.28);
    let (size, color) = match sign {
        StartSign::Go => (big * 2.0, Color32::from_rgb(120, 230, 120)),
        _ => (big * 2.6, Color32::WHITE),
    };
    say(p, middle, Align2::CENTER_CENTER, sign.text(), size, color);
}

fn keep(fastest: bool) -> DriveKeepLast {
    DriveKeepLast {
        fastest,
        ..DriveKeepLast::of()
    }
}

/// A card in the middle of the picture.
pub(super) fn card(ui: &egui::Ui, rect: egui::Rect, name: &str, add: impl FnOnce(&mut egui::Ui)) {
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

/// A line above the bar with what can be done, and OK. Whether that was pressed.
/// `ok`: the last button, and what it does.
fn line(
    ui: &mut egui::Ui,
    id: &'static str,
    text: &str,
    ok: [&str; 2],
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut close = false;
    egui::Panel::bottom(id).show(ui, |ui| {
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.strong(text);
            add(ui);
            close = crate::widgets::button_here(ui, ok[0], ok[1]);
        });
        ui.add_space(2.0);
    });
    close
}

impl TracksView {
    pub(super) fn is_driving(&self) -> bool {
        self.playback.state().drive.is_on()
    }

    /// Beside Play. It is on every race, and only there: this bar is.
    pub(super) fn drive_button(&self, w: &mut Widgets<'_>, has_room: bool) {
        let (size, wide) = if has_room { (18.0, 72.0) } else { (16.0, 54.0) };
        let text = egui::RichText::new("Drive").size(size).strong();
        let button = egui::Button::new(text).min_size(egui::vec2(wide, 30.0));
        let hover = "Drive this track yourself, against the ghosts that are shown";
        w.button(button, hover, DriveStart::of);
    }

    /// Pictures between the steps: for whoever watches, and for whoever drives.
    pub(super) fn smooth_option(&self, ui: &mut egui::Ui, text: &str, hover: &str) {
        let smooth = self.playback.state().stage.transport.smooth;
        let w = &mut Widgets::new(ui, &self.playback.studio);
        w.checkbox_with(smooth, text.into(), hover, |on| PlaybackSet {
            smooth: Some(on),
            ..PlaybackSet::of()
        });
    }

    /// Somebody has got to the wheel, or left it, since the last frame.
    fn follow_the_drive(&mut self, ctx: &egui::Context) {
        crate::keys::learn_all(ctx);
        let last = self.playback.state().kept_last();
        if !self.is_driving() {
            // One that undo has taken away and that is there again is told of again, too.
            if let Some((_, n)) = last.filter(|_| last != self.driving.last) {
                self.driving.kept = Some(GhostKey::Number(n));
            }
            self.driving.last = last;
        }
        let (is_on, is_persons) = {
            let s = self.playback.state();
            let is_persons = s.drive.who() == Some(tmds_session::Caller::Person);
            (s.drive.is_on(), is_persons)
        };
        if is_on == self.driving.was_on {
            return;
        }
        self.driving.was_on = is_on;
        self.driving.stopping = false;
        self.driving.changing = None;
        self.sound_open.set(false);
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
        if self.has_lab() {
            self.lab_side(ui);
        }
        let rect = ui.available_rect_before_wrap();
        self.viewport(ui);
        self.drive_over(ui, rect);
        let waits = {
            let s = self.playback.state();
            let begun = s.drive.wheel().is_some_and(Wheel::has_begun);
            let is_covered = self.driving.keys_open || self.sound_open.get();
            if !loads_track && !loads_cars && s.is_ready() && !is_covered {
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
        let lamps = s.looks_of_the_driver().lamps;
        Some(Car {
            lamps: lamps.map(|l| [l.brake, l.reverse]),
            skin: w.skin,
            parts: w.car(self.rig()?)?,
            shadow: true,
            solid: 100,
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
        let ctx = ui.ctx().clone();
        let keys = self.playback.state().keys.clone();
        let hint = |d: Does| {
            let (_, more) = words(d);
            let key = keys.of(d).first().map_or("", String::as_str);
            format!("{more}. Key: {}", crate::keys::label(&ctx, key))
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
        let looks_back = crate::keys::looks_back(&self.playback.state());
        let mut open_keys = false;
        let mut open_sound = false;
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
            w.button_for_all(button("Restart"), &hint(Does::Restart), again());
            let hover = if looks_back {
                "Looks 2 seconds further back. Your drive stays whole.".into()
            } else {
                hint(Does::Back)
            };
            w.button_for_all(button("Back 2 s"), &hover, back(looks_back));
            w.enabled = true;
            let hover = "Stop driving, and choose what becomes of this drive";
            stop = w.button_here(button("Stop"), hover);
            open_keys = w.button_here(button("Keys"), "Which keys do what, and choosing others");
            let is_open = self.sound_open.get();
            let studio = &self.playback.studio;
            open_sound = crate::sounds::panel::button_with_card(w, studio, is_open, 30.0);
            // Nobody can look into a step while the next ones are driven.
            self.lab_button(w, 30.0, paused || over);
            // A finished drive that a restart has taken away.
            for (which, time, _, fastest) in self.held_here() {
                let text = format!("Keep the {which} drive ({time})");
                let hover = "You have finished it and not kept it";
                w.button(button(&text), hover, || keep(fastest));
            }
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
            self.sound_open.set(false);
        }
        if open_sound {
            self.sound_open.set(!self.sound_open.get());
            self.driving.keys_open = false;
        }
        let opened = open_keys && self.driving.keys_open || open_sound && self.sound_open.get();
        if opened && began && !over {
            self.playback.studio.send(DrivePause {});
        }
        ui.add_space(4.0);
    }

    /// The finished drives on this track that are held and not kept: the last one, and the fastest if that is another. What each is called, its time, what
    /// tells it from others, and whether it is the fastest.
    fn held_here(&self) -> Vec<(&'static str, HudTime, usize, bool)> {
        let s = self.playback.state();
        let here = s.race.as_ref().map(|r| r.source);
        let (last, fastest) = s.held();
        let all = [("last", last, false), ("fastest", fastest, true)];
        let of = |(which, d, is_fastest): (&'static str, Option<&LastDrive>, bool)| {
            let d = d.filter(|d| Some(d.track) == here)?;
            Some((which, HudTime::from_raw(d.time_raw?), d.id(), is_fastest))
        };
        all.into_iter().filter_map(of).collect()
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
        if touched || runs {
            self.sound_open.set(false);
        }
        self.driving.stopping &= !runs;
        self.race_display(ui, rect);
        if self.driving.keys_open {
            return self.keys_card(ui, rect);
        }
        if self.sound_open.get() {
            return self.sound_card(ui, rect);
        }
        self.sound_trouble(ui, rect);
        let status = self.playback.state().drive.wheel().map(Wheel::status);
        let refused = self
            .playback
            .state()
            .drive
            .wheel()
            .and_then(Wheel::refused)
            .is_some();
        // Whoever looks back into a drive that is over wants to see that.
        let looks_back = crate::keys::looks_back(&self.playback.state());
        let is_over = matches!(status, Some(Status::Over | Status::Full)) && !looks_back;
        if is_over || self.driving.stopping {
            self.end_card(ui, rect);
        } else if refused && !looks_back {
            self.refused_card(ui, rect);
        }
    }

    /// Time, speed, lap and the last checkpoint in words, unless the game's own display is there; and what that one does not say.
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
        let small = rect.width() < NARROW;
        let (big, mid) = if small { (24.0, 16.0) } else { (34.0, 20.0) };
        let below = rect.bottom() - 10.0;
        if let Some(sign) = self.plain_sign() {
            plain_start_sign(&p, rect, sign);
        }
        if !self.has_games_display() {
            self.own_display(&p, rect, (big, mid), w);
        }
        let is_waiting = crate::keys::is_waiting(w);
        if is_waiting
            && !self.driving.stopping
            && !self.driving.keys_open
            && !self.sound_open.get()
            // The arrows are there.
            && !self.has_lab()
            && w.refused().is_none()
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
            say(&p, at, Align2::CENTER_CENTER, GOES_ON, mid, Color32::WHITE);
        }
        // With the lab open its panel says so. At the top, under the game's own display: below it covers the names of places.
        if w.looks_back().is_some() && !self.has_lab() {
            let under = if self.has_games_display() { 0.2 } else { 0.02 };
            let at = egui::pos2(rect.center().x, rect.top() + rect.height() * under + 12.0);
            let said = "Looking back. Your drive waits at its end.";
            say(&p, at, Align2::CENTER_TOP, said, mid * 0.8, Color32::WHITE);
        }
        if w.late() > TOO_LATE {
            let at = egui::pos2(rect.center().x, below);
            let slow = "This computer is busy: the race runs slower.";
            say(&p, at, Align2::CENTER_BOTTOM, slow, 14.0, Color32::WHITE);
        }
    }

    /// The app's own race display, for whoever does not want the game's.
    fn own_display(&self, p: &egui::Painter, rect: egui::Rect, (big, mid): (f32, f32), w: &Wheel) {
        let below = rect.bottom() - 10.0;
        let left = egui::pos2(rect.left() + 14.0, below);
        say(
            p,
            left,
            Align2::LEFT_BOTTOM,
            &w.clock().to_string(),
            big,
            Color32::WHITE,
        );
        let speed = format!("{} km/h", w.kmh());
        let right = egui::pos2(rect.right() - 14.0, below);
        say(p, right, Align2::RIGHT_BOTTOM, &speed, big, Color32::WHITE);
        let (lap, laps) = w.lap();
        if laps > 1 {
            let at = egui::pos2(left.x, below - big * 1.25);
            let lap = format!("Lap {lap} of {laps}");
            say(p, at, Align2::LEFT_BOTTOM, &lap, mid, Color32::WHITE);
        }
        let step = w.step_shown();
        let middle = egui::pos2(rect.center().x, rect.top() + rect.height() * 0.28);
        // The last checkpoint, against the ghost that is raced.
        let top = egui::pos2(rect.center().x, rect.top() + 12.0);
        let s = self.playback.state();
        let race = s.race.as_ref();
        let last = w.last_split().filter(|(_, at)| step - at < SPLIT_SHOWN);
        if let Some((split, _)) = last.filter(|_| w.finish_shown().is_none()) {
            let said = format!("{}  {}", point_name(split.point), raw_time(split.time_raw));
            say(p, top, Align2::CENTER_TOP, &said, mid, Color32::WHITE);
            let rival = w.against.and_then(|k| Some((k, race?.driver(k)?)));
            if let Some((k, d)) = rival
                && let Some(gap) = gap(&split, d)
            {
                let at = top + egui::vec2(0.0, mid * 1.4);
                let said = format!("{gap} to {}", self.playback.name_inside(k));
                say(p, at, Align2::CENTER_TOP, &said, mid, gap_color(&gap));
            }
        }
        if let Some(time) = w.finish_shown()
            && w.status() != Status::Over
        {
            let goals = race.map(|r| r.goals()).unwrap_or_default();
            let (title, _) = result(time, race.and_then(|r| r.grade(time)), &goals);
            say(
                p,
                middle,
                Align2::CENTER_CENTER,
                "Finish!",
                big * 1.6,
                Color32::WHITE,
            );
            let at = middle + egui::vec2(0.0, big * 1.5);
            say(
                p,
                at,
                Align2::CENTER_CENTER,
                &title,
                mid * 1.2,
                Color32::WHITE,
            );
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
            w.button_for_all(egui::Button::new(text), GOES_ON, back(false));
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
                vec![format!("At {}", w.clock_at_the_end())],
            ),
        };
        // With the countdown, if that is wanted.
        let start = s.start();
        let can_keep = w.drive().record_count() > 0;
        let can_go_on = w.status() == Status::Paused;
        let finished = w.finish_raw().is_some();
        // What it replaces if it goes into the run it was taken over from.
        let into_run = w.run.map(|_| into_the_run(w.driven_from()));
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
                let (keep, hover) = match &into_run {
                    Some(hover) => ("Put it into the run", hover.as_str()),
                    None => ("Keep it", "Makes a ghost of this drive, with its buttons. Ctrl+Z takes it away again."),
                };
                w.button(button(keep), hover, || DriveStop {
                    keep: true,
                    ..DriveStop::of()
                });
                w.enabled = true;
                let hover = if into_run.is_some() {
                    "From the countdown. If you put that drive into the run, it replaces all of it."
                } else if finished {
                    "From the countdown. You can still keep this drive then: \"Keep the last drive\"."
                } else {
                    "From the countdown. This drive is gone then, unless you keep it first."
                };
                w.button_for_all(button("Drive again"), hover, again());
                w.enabled = can_keep;
                let hover = "Keeps it, too, so that there is something to watch";
                let watch = [
                    DriveStop {
                        keep: true,
                        ..DriveStop::of()
                    }
                    .into(),
                    PlaybackSeek::of(Moment::Step(start)).into(),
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
        let smooth = self.playback.state().stage.transport.smooth;
        let keys_last = self.playback.state().keys_last;
        let changing = &mut self.driving.changing;
        let refused_key = &mut self.driving.refused_key;
        let studio = &self.playback.studio;
        if let Some(d) = *changing {
            match crate::keys::chosen(ui.ctx()) {
                Chosen::NotYet => {}
                Chosen::System => *refused_key = true,
                Chosen::Never => *changing = None,
                Chosen::Key(key) => {
                    studio.send(DriveSetKeys::of(d, vec![key]));
                    *changing = None;
                }
            }
        }
        if changing.is_none() {
            *refused_key = false;
        }
        let begins = {
            let s = self.playback.state();
            s.drive.wheel().is_none_or(|w| !w.has_begun())
        };
        let mut close = false;
        // Beside each other they need more than a phone has.
        let is_narrow = rect.width() < NARROW;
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
                        .num_columns(if is_narrow { 1 } else { 3 })
                        .striped(true)
                        .show(ui, |ui| {
                            for d in Does::ALL {
                                let (what, more) = words(d);
                                let name = |ui: &mut egui::Ui| {
                                    let label = ui.label(what);
                                    if !more.is_empty() {
                                        label.on_hover_text(more);
                                    }
                                };
                                let of: Vec<String> = keys
                                    .of(d)
                                    .iter()
                                    .map(|k| crate::keys::label(ui.ctx(), k))
                                    .collect();
                                let text = match *changing == Some(d) {
                                    true if *refused_key => "not that one, press another".into(),
                                    true => "press a key".to_owned(),
                                    false if of.is_empty() => "none".to_owned(),
                                    false => of.join("  or  "),
                                };
                                let its_keys = |ui: &mut egui::Ui| {
                                    ui.strong(text);
                                    let w = &mut Widgets::new(ui, studio);
                                    let button = egui::Button::new("Change").small();
                                    if w.button_here(button, "Then press the key you want for this")
                                    {
                                        *changing = Some(d);
                                    }
                                };
                                if is_narrow {
                                    ui.vertical(|ui| {
                                        name(ui);
                                        ui.horizontal_wrapped(its_keys);
                                    });
                                } else {
                                    name(ui);
                                    its_keys(ui);
                                }
                                ui.end_row();
                            }
                        });
                    let last = if keys_last {
                        "Keys you choose are kept on this device."
                    } else {
                        KEYS_LAST
                    };
                    ui.weak(format!("Letters go by their place on the keyboard. {last}"));
                    ui.weak(format!("{PAD}{PAD_LIMIT}"));
                    let w = &mut Widgets::new(ui, studio);
                    let hover = "The car glides from step to step on screens that show more than 60 pictures a second. You see it a sixtieth of a second later \
                                 then. The drive itself stays the same.";
                    w.checkbox_with(smooth, "Smoother picture".into(), hover, |on| PlaybackSet {
                        smooth: Some(on),
                        ..PlaybackSet::of()
                    });
                });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, studio);
                let text = if begins { "Start" } else { "Close" };
                let text = egui::RichText::new(text).size(16.0).strong();
                let button = egui::Button::new(text).min_size(egui::vec2(96.0, 32.0));
                close = w.button_here(button, "Or steer, accelerate or brake");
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

    /// Above the bar: what became of a drive, and what now.
    pub(super) fn kept_line(&mut self, ui: &mut egui::Ui) {
        self.has_been_saved();
        self.undone_line(ui);
        self.last_line(ui);
        let Some(key) = self.driving.kept else { return };
        let GhostKey::Number(n) = key else { return };
        let is_here = {
            let s = self.playback.state();
            let there = s.race.as_ref().is_some_and(|r| r.entry(key).is_some());
            there && s.doc.file(n).is_some()
        };
        if !is_here {
            // Ctrl+Z, after which a run that was kept is one again, or another track.
            if self.playback.state().doc.file(n).is_none() {
                self.driving.kept = None;
            }
            return;
        }
        let name = self.playback.name(key);
        let (start, _) = self.playback.ends();
        let stored = self.playback.state().stored(n);
        let mut close = false;
        egui::Panel::bottom("tracks_kept").show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| match stored {
                Some(Stored::Kept) => {
                    ui.strong(format!("{name} is kept on this device."));
                    ui.label(KEPT_HERE);
                }
                Some(Stored::Waits) => {
                    ui.strong(format!("{name} is a ghost now."));
                }
                Some(Stored::Open { .. }) | None => {
                    ui.strong(format!(
                        "{name} is a ghost now, and not kept on this device."
                    ));
                    ui.label(ONLY_HERE);
                }
            });
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let watch = [
                    GhostsFollow::of(key).into(),
                    PlaybackSeek::of(Moment::Step(start)).into(),
                    crate::keys::play().into(),
                ];
                w.button_for_all(egui::Button::new("Watch it"), "From the start", watch);
                w.button(egui::Button::new("Drive again"), "", || DriveStart {
                    against: Some(key.into()),
                    ..DriveStart::of()
                });
                self.save_button(ui, n, &name);
                self.keep_button(ui, n, stored);
                let w = &mut Widgets::new(ui, &self.playback.studio);
                self.edit_button(w, key);
                close = w.button_here(egui::Button::new("OK"), "Hides this line; the ghost stays");
            });
            self.driving.saver.show_message(ui);
            ui.add_space(2.0);
        });
        if close {
            self.driving.kept = None;
        }
    }

    /// A finished drive that nobody has kept.
    fn last_line(&mut self, ui: &mut egui::Ui) {
        let held = self.held_here();
        let ids: Vec<usize> = held.iter().map(|h| h.2).collect();
        if ids.iter().all(|id| self.driving.not_wanted.contains(id)) {
            return;
        }
        let text = match held[..] {
            [(_, last, ..), (_, best, ..)] => {
                format!("Your last drive, {last}, and your fastest, {best}, are not kept.")
            }
            [(_, time, ..), ..] => format!("Your last drive, {time}, is not kept."),
            [] => return,
        };
        let studio = &self.playback.studio;
        let ok = ["OK", "Hides this line"];
        let close = line(ui, "tracks_last", &text, ok, |ui| {
            let w = &mut Widgets::new(ui, studio);
            let hover = "Makes a ghost of it, with its buttons";
            for (which, _, _, fastest) in held {
                let text = format!("Keep the {which} drive");
                w.button(egui::Button::new(text), hover, || keep(fastest));
            }
        });
        if close {
            self.driving.not_wanted = ids;
        }
    }

    /// Kept drives that Ctrl+Z has taken away, of whichever track: they are nowhere else.
    fn undone_line(&mut self, ui: &mut egui::Ui) {
        let count = self.playback.state().undone.len();
        let undone = crate::library::ghost::undone(&self.playback.state());
        let Some((text, [back, go])) = undone else {
            return;
        };
        let studio = &self.playback.studio;
        let ok = [go, "Then nobody can bring back what is not saved as a file"];
        let close = line(ui, "tracks_undone", &text, ok, |ui| {
            let w = &mut Widgets::new(ui, studio);
            let hover = "A ghost again, with its buttons and its name";
            let all = (0..count).map(|_| DriveBringBack {}.into());
            w.button_for_all(egui::Button::new(back), hover, all);
        });
        if close {
            studio.let_undone_go();
        }
    }

    /// The file that was asked for is there. In a browser nobody can say that ([`crate::save::Saver::is_saved`]).
    fn has_been_saved(&mut self) {
        if self.driving.saver.is_saved()
            && let Some(n) = self.driving.saving.take()
        {
            match self.driving.saving_run.take() {
                Some(run) => self.playback.studio.tell_run_saved(n, &run),
                None => self.playback.studio.tell_saved(n),
            }
        }
    }

    /// What goes along with a drive when somebody passes its file on, if there is anything besides the drive.
    fn in_the_file(&self, number: u32) -> Option<String> {
        let s = self.playback.state();
        let block = s.doc.file(number)?.block()?;
        let day = s.day_of(number).map_or("no day".into(), |d| {
            format!("the day of the drive ({}, UTC)", date(d))
        });
        let name = match block.about.driver {
            Some(_) => "a driver's name",
            None => "no name",
        };
        Some(format!(
            "Besides the drive, its file holds its buttons, its paint, {day}, and {name}."
        ))
    }

    fn save_button(&mut self, ui: &mut egui::Ui, number: u32, name: &str) {
        self.driving.saver.poll();
        let hover = self.in_the_file(number).unwrap_or_default();
        let is_busy = self.driving.saver.is_busy();
        let w = &mut Widgets::new(ui, &self.playback.studio);
        w.enabled = !is_busy;
        if w.button_here(egui::Button::new("Save as a file"), &hover) {
            self.driving.told_file = Some(number);
            let file = self.playback.state().file_of(number);
            let run = self.playback.state().doc.run(number).cloned();
            match file {
                Some(bytes) => {
                    self.driving.saving = Some(number);
                    self.driving.saving_run = run;
                    self.driving.saver.start(ui.ctx(), name, Kind::Ghost, bytes);
                }
                None if run.is_some() => {
                    let why = "There is no whole drive to save: this run is still being driven, or it ends in the countdown.";
                    self.driving.saver.fail(why.into());
                }
                None => self.driving.saver.fail("This ghost is gone.".into()),
            }
        }
    }

    /// Whether it is there the next time is the library's matter: only the app can do that.
    fn keep_button(&self, ui: &mut egui::Ui, number: u32, stored: Option<Stored>) {
        let studio = &self.playback.studio;
        let w = &mut Widgets::new(ui, studio);
        let (text, hover, wish) = match stored {
            Some(Stored::Kept) => (
                "Don't keep it",
                "It stays here until you leave, and is not there the next time",
                Wish::DontKeep(number),
            ),
            Some(Stored::Open { can: true }) => (
                "Keep it on this device",
                "Then it is on this track the next time, too",
                Wish::Keep(number),
            ),
            _ => return,
        };
        if w.button_here(egui::Button::new(text), hover) {
            studio.wish(wish);
        }
    }

    /// Below the list: what can be done with the ghost that is selected, or else followed, if it is one of the project's.
    pub(super) fn own_ghost(&mut self, ui: &mut egui::Ui) {
        let Some(key @ GhostKey::Number(n)) = self.chosen_ghost() else {
            return;
        };
        self.has_been_saved();
        let has_finished = {
            let s = self.playback.state();
            let finish = s.finish_step(key);
            finish.is_some_and(|f| s.own_ticks(key) >= f)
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
        let (is_run, copy, is_locked) = {
            let s = self.playback.state();
            let whose = tmds_session::Whose::Own(n);
            (
                s.doc.run(n).is_some(),
                s.doc.copy_of(n),
                s.doc.locked(whose),
            )
        };
        let said = match &check {
            _ if is_run => "Its buttons can be changed.".to_owned(),
            _ if let Some((_, medal)) = copy => format!("A copy of the game's {} ghost.", medal.name()),
            _ if !has_buttons => {
                "This ghost has no buttons in it. You can watch it and race against it, but not take the wheel.".to_owned()
            }
            None | Some(Check::Checking(_)) => "Trying its buttons.".to_owned(),
            Some(Check::Same) => {
                "Checked: its buttons give exactly this drive.".to_owned()
            }
            Some(Check::Differs { to_step, what, .. }) => {
                let at = f64::from(tmds_core::ghosts::TICK) * *to_step as f64 / 4096.0;
                let why = Check::words(what);
                format!("Its buttons give another drive from about {at:.1} s on: {why}.")
            }
            Some(Check::NotChecked(why)) => format!("Its buttons could not be tried: {why}."),
        };
        ui.strong(self.playback.name(key));
        ui.label(said);
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.enabled = can && !has_finished;
            let hover = if can && has_finished {
                "It has finished by then. Go back to a moment before the finish first."
            } else {
                "Takes the wheel at this moment. Everything before it stays as it was driven."
            };
            w.button(egui::Button::new("Drive from here"), hover, || {
                DriveTakeOver::of(GhostKey::Number(n), Moment::Step(step))
            });
            let name = self.playback.name(key);
            if copy.is_none() {
                self.save_button(ui, n, &name);
            }
        });
        let stored = self.playback.state().stored(n);
        ui.horizontal_wrapped(|ui| {
            if is_locked {
                ui.weak("It is locked: unlock it to change it.");
                return self.keep_button(ui, n, stored);
            }
            // Of this ghost only.
            let (of, typed) = self.driving.renaming.get_or_insert((key, None));
            if *of != key {
                (*of, *typed) = (key, None);
            }
            let name = self.playback.name(key);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            w.rename(typed, &name, NAME, |name| GhostsSet {
                name: name.into(),
                ..GhostsSet::of(key)
            });
            if typed.is_some() {
                return;
            }
            self.keep_button(ui, n, stored);
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let (text, hover) = match stored {
                Some(Stored::Kept) => (
                    "Forget it",
                    "Takes it off this track and out of the library. Ctrl+Z brings it back.",
                ),
                _ => (
                    "Remove it",
                    "Takes it off this track. Ctrl+Z brings it back.",
                ),
            };
            w.button(egui::Button::new(text), hover, || GhostsRemove::of(key));
        });
        if self.driving.kept.is_none() {
            self.driving.saver.show_message(ui);
        }
        // For whoever has no mouse to hold over the button.
        let was_saved = self.driving.told_file == Some(n);
        if let Some(text) = self.in_the_file(n).filter(|_| was_saved) {
            ui.weak(text);
        }
        ui.separator();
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
        let (library, shown) = (Arc::clone(&data.library), Arc::clone(track));
        let shown_with = self.options.balloon_variant;
        Some(Box::new(move |balloon_variant| {
            let read = rom.with_views(|_, vfs| {
                let track = if balloon_variant == shown_with {
                    Arc::clone(&shown)
                } else {
                    let options = tmds_core::tracks::PlaceOptions { balloon_variant };
                    let track = library.load(vfs, &shown.source, options);
                    Arc::new(track.map_err(|e| e.to_string())?)
                };
                let cars = tmds_core::cars::CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
                let env = track.placement.environment;
                let car = CarModel::load(vfs, &cars, env).map_err(|e| e.to_string())?;
                let mut files = HashMap::new();
                for path in track.collision_files() {
                    let bytes = vfs.read_path(&path).map_err(|e| format!("{path}: {e}"))?;
                    files.insert(path.to_ascii_lowercase(), bytes.to_vec());
                }
                Ok::<_, String>((track, car, files))
            });
            let (track, car, files) = read.and_then(|r| r)?;
            let library = Arc::clone(&library);
            // The shapes are made of the files where nobody waits for them.
            Ok(Box::new(move || {
                let map = TrackMap::new(&track, &library.catalog, &mut |path| {
                    let fail = |e: String| SetupError::File(path.to_owned(), e);
                    let bytes = files.get(&path.to_ascii_lowercase());
                    let bytes = bytes.ok_or_else(|| fail("not in the game's files".into()))?;
                    Hzc::parse(bytes).map_err(|e| fail(e.to_string()))
                });
                let map = map.map_err(|e| e.to_string())?;
                Ok(World::new(Arc::new(map), Arc::new(car)))
            }))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_said_what_of_a_run_is_replaced() {
        let from = into_the_run(Some(120));
        assert!(from.starts_with("From 0:01.99 on"), "{from}");
        assert!(into_the_run(Some(-40)).starts_with("From 0:00.00 on"));
        assert!(into_the_run(None).contains("replaces the whole run"));
    }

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

#[cfg(test)]
mod date_tests {
    #[test]
    fn days_have_dates() {
        for (days, date) in [
            (0, "1970-01-01"),
            (59, "1970-03-01"),
            (19_782, "2024-02-29"),
            (20_454, "2026-01-01"),
            (20_810, "2026-12-23"),
        ] {
            assert_eq!(super::date(days), date);
        }
    }
}
