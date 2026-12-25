//! The quiet line in the picture that says which key helps, when somebody needs one: the car stands after a crash, lies on its roof, falls, or is
//! off the track.
//!
//! **When.** The limits come from 90 good drives, one on each race (`tools/emulator-trace`): no car lies on its roof in them, the longest jump takes
//! 2.8 s, and nobody is off the track for longer than 3.7 s, on a short cut. In three of them, all in Rally, the car hangs somewhere for 1.1 to
//! 2.7 s, in the others never for longer than 0.5 s.
//!
//! **How long.** Whoever is stuck tries one key after the other, so keys do not take it away. Going back to the checkpoint, beginning again and
//! going back in time do, at once; driving on does after three seconds.
//!
//! **How often.** Once in a try, from the countdown to the next restart, and three times as long as the window is open. Not any more once somebody
//! has gone back to the last checkpoint by themselves: then they know. Not while the physics lab is open.

use eframe::egui::{self, Align2, Color32, FontId};
use tmds_session::{Caller, Does, Status, Wheel};
use tmds_sim::NO_PIECE;

/// Steps, of which 59.8 are a second.
const STANDS: i64 = 90;
const LIES: i64 = 60;
const FALLS: i64 = 240;
const IS_LOST: i64 = 240;
/// It can be read for so long, whatever happens.
const STAYS: i64 = 180;
/// km/h, from which on a car has been driving, and drives again.
const DRIVES: i32 = 30;
/// It stands as long as it does not get farther than this, in u. One that is pushed against a wall trembles at 10 to 30 km/h.
const PLACE: f32 = 3.0;
const MOST: u32 = 3;

#[derive(Default)]
pub struct Hint {
    /// Somebody does not want it.
    pub off: bool,
    /// Since which step the car stands, lies, falls, is off the track.
    since: [Option<i64>; 4],
    /// What was seen last.
    step: i64,
    /// `None`: another drive begins, which may have some of the ghost's that it goes on from.
    respawns: Option<u32>,
    has_driven: bool,
    /// Where the car stands, if it does.
    place: [f32; 3],
    /// It has been there in this try.
    was_there: bool,
    /// Since which step it is there.
    there: Option<i64>,
    count: u32,
    /// Somebody has found the key.
    knows: bool,
}

impl Hint {
    /// Somebody gets to the wheel.
    pub fn begin(&mut self) {
        self.respawns = None;
        self.was_there = false;
    }

    /// Once in a frame. Whether it is to be seen. `may`: not while something else has the picture.
    pub fn follow(&mut self, w: &Wheel, may: bool) -> bool {
        let (step, respawns) = (w.step_now(), w.respawns());
        let before = self.respawns.replace(respawns);
        self.knows |= before.is_some_and(|b| respawns > b) && step >= self.step;
        if step < self.step || before != Some(respawns) {
            // Back, or anew.
            self.was_there &= step > 0;
            self.has_driven = false;
            self.there = None;
            self.since = [None; 4];
        }
        self.step = step;
        let kmh = w.kmh();
        self.has_driven |= kmh > DRIVES;
        let runs = may && w.status() == Status::Driving && w.finish_raw().is_none();
        if !runs || step <= 0 || w.who != Caller::Person {
            self.since = [None; 4];
            return false;
        }
        let state = w.drive().state();
        let car = &state.car;
        let at = w.position();
        let far = |k: usize| (at[k] - self.place[k]).powi(2);
        if far(0) + far(1) + far(2) > PLACE * PLACE {
            self.place = at;
            self.since[0] = None;
        }
        let is_lost = state.near.current == NO_PIECE && car.on_ground;
        let now = [
            (self.has_driven, STANDS),
            (car.upside_down, LIES),
            (!car.on_ground, FALLS),
            (is_lost, IS_LOST),
        ];
        let mut in_need = false;
        for (since, (is_so, limit)) in self.since.iter_mut().zip(now) {
            *since = is_so.then(|| since.unwrap_or(step));
            in_need |= since.is_some_and(|s| step - s >= limit);
        }
        if in_need && !self.was_there && !self.knows && self.count < MOST {
            (self.there, self.was_there) = (Some(step), true);
            self.count += 1;
        } else if self.there.is_some_and(|s| step - s >= STAYS) && kmh > DRIVES {
            self.there = None;
        }
        self.is_there()
    }

    /// As if somebody needed it.
    #[cfg(test)]
    pub fn is_there_now(&mut self) {
        self.there = Some(self.step);
    }

    /// Whether it is to be seen, as it was found last.
    pub fn is_there(&self) -> bool {
        self.there.is_some() && !self.off
    }
}

/// Whether the button for the last checkpoint puts the car back to the start, as in the game: before the first one, and behind a ring, which is none
/// to come back to.
pub fn goes_to_start(w: &Wheel) -> bool {
    let race = &w.drive().state().race;
    let last = usize::from(race.last_checkpoint_piece);
    let is_ring = w.world().track.pieces.get(last).is_some_and(|p| p.is_ring);
    race.checkpoints_passed == 0 || race.checkpoints_passed == 1 && is_ring
}

/// `Backspace: last checkpoint  ·  R: restart`. `key`: what the person has for it.
pub fn text(w: &Wheel, key: impl Fn(Does) -> Option<String>) -> String {
    let part = |d, what| Some(format!("{}: {what}", key(d)?));
    let checkpoint = part(Does::Respawn, "last checkpoint").filter(|_| !goes_to_start(w));
    let all = [checkpoint, part(Does::Restart, "restart")];
    all.into_iter().flatten().collect::<Vec<_>>().join("  ·  ")
}

/// At the lower edge, between the clock and the speed, or above them where there is no room. There it is below the car, and from the bumper or on
/// board over the road right in front of it: what comes is farther up. `taken`: how far the clock reaches from the left, the speed from the right, and
/// both upwards. `lift`: something else is there.
pub fn paint(p: &egui::Painter, rect: egui::Rect, text: String, taken: [f32; 3], lift: f32) {
    if text.is_empty() {
        return;
    }
    let color = Color32::from_gray(230);
    // On a narrow phone a long one has two lines: with its frame it is to be in the picture.
    let most = (rect.width() - 26.0).max(60.0);
    let text = p.layout(text, FontId::proportional(14.0), color, most);
    let up = height(rect.width(), text.size().x, taken) + lift;
    let at = egui::pos2(rect.center().x, rect.bottom() - up);
    let place = Align2::CENTER_BOTTOM.anchor_size(at, text.size());
    p.rect_filled(
        place.expand2(egui::vec2(9.0, 4.0)),
        5.0,
        Color32::from_black_alpha(130),
    );
    p.galley(place.min, text, color);
}

/// How far above the lower edge it is: see [`paint`].
fn height(width: f32, text: f32, [left, right, high]: [f32; 3]) -> f32 {
    // On each side of it, with its frame.
    let beside = (width - text) / 2.0 - 9.0;
    if beside > left.max(right) {
        14.0
    } else {
        high + 8.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::race_display::lower_edge;
    use super::*;

    /// The longest one with the usual keys is about 250 points wide, the shortest 60.
    #[test]
    fn it_covers_neither_the_clock_nor_the_speed() {
        for (width, high, has_laps, long, short) in [
            (1264.0, 737.0, true, 14.0, 14.0),
            (984.0, 637.0, false, 14.0, 14.0),
            (544.0, 604.0, false, 90.9, 14.0),
            (374.0, 747.0, false, 65.0, 14.0),
            (374.0, 747.0, true, 103.0, 14.0),
        ] {
            let taken = lower_edge(egui::vec2(width, high), has_laps);
            let up = [250.0, 60.0].map(|text| height(width, text, taken));
            assert!((up[0] - long).abs() < 1.0, "{width}: {up:?}");
            assert!((up[1] - short).abs() < 1.0, "{width}: {up:?}");
        }
    }
}
