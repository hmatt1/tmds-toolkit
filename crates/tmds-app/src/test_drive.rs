//! For tests, also those in a real browser: a whole race that ends with a gold medal, driven in a moment. Only its buttons are here, which were found for these
//! tests: what is held, in the console's bits, and for how many steps, the countdown included. It is for Stadium A1 (`sta/practice/0`).

use serde_json::json;
use tmds_session::{Buttons, Caller, Picture, Report, Session, Wheel};

const PRESSES: &str = include_str!("../tests/browser/a-gold-drive.txt");
/// Everything can be seen.
const SEEN: Report = Report {
    picture: Some(Picture::Shown),
    held: false,
    ready_to_drive: true,
    no_room_for_the_lab: false,
};
/// Its finish, as the game writes it.
#[cfg(test)]
pub const TIME: &str = "0:16.70";

/// The same by commands, step by step, for whoever has begun just now: what a program does.
#[cfg(test)]
pub fn steps(s: &mut Session, who: Caller) {
    for word in PRESSES.split_whitespace() {
        let (bits, steps) = word.split_once('*').expect("bits*steps");
        let bits = Buttons(u16::from_str_radix(bits, 16).expect("a number"));
        let hold = json!({
            "left": bits.has(Buttons::LEFT), "right": bits.has(Buttons::RIGHT),
            "accelerate": bits.has(Buttons::ACCELERATE), "brake": bits.has(Buttons::BRAKE),
        });
        s.call(who, "drive.hold", hold).expect("holds");
        for _ in 0..steps.parse().expect("a number") {
            s.call(who, "drive.step", json!({ "steps": 1 }))
                .expect("steps");
            let wheel = s.state().drive.wheel();
            if wheel.and_then(Wheel::finish_raw).is_some() {
                return;
            }
        }
    }
    panic!("never gets to the finish");
}

/// The person at the wheel begins again and drives to just behind the line in real time, as somebody does with the keys. The car still rolls then. `n`: the horn sounds at this step of
/// the countdown, so that no two of them have the same file. `lifts`: so many steps without the gas on the last straight, which costs a little time. Whether
/// it got there.
pub fn to_the_line(s: &mut Session, n: usize, lifts: usize) -> bool {
    drives(s, n, lifts, false)
}

/// The same, but shortly before the end somebody goes back a little and drives that bit again.
#[cfg(test)]
pub fn to_the_line_with_going_back(s: &mut Session, n: usize) -> bool {
    drives(s, n, 0, true)
}

/// Only so many steps of it, the countdown included, with the gas let go for a moment: somebody who has given up on the way.
#[cfg(test)]
pub fn on_the_way(s: &mut Session, steps: usize) {
    let mut held = held();
    held.truncate(steps);
    for b in &mut held[300..306] {
        *b = b.without(Buttons::ACCELERATE);
    }
    assert!(!follow(s, &held, None), "it is not at the finish");
}

/// What is held in each step.
fn held() -> Vec<Buttons> {
    let mut held = Vec::new();
    for word in PRESSES.split_whitespace() {
        let (bits, steps) = word.split_once('*').expect("bits*steps");
        let bits = u16::from_str_radix(bits, 16).expect("a number");
        let steps: usize = steps.parse().expect("a number");
        held.extend(std::iter::repeat_n(Buttons(bits), steps));
    }
    held
}

fn drives(s: &mut Session, n: usize, lifts: usize, goes_back: bool) -> bool {
    let mut held = held();
    held[20 + n % 150] = held[20 + n % 150] | Buttons::HORN;
    // Where the last straight begins.
    let straight = held.len() - 112;
    for b in &mut held[straight..straight + lifts] {
        *b = b.without(Buttons::ACCELERATE);
    }
    follow(s, &held, goes_back.then_some(straight - 100))
}

/// Buttons by their names, each so often, as `drive_of` of the platform tests has them.
#[cfg(test)]
pub fn buttons(all: &[(usize, Vec<String>)]) -> Vec<Buttons> {
    let of = |name: &String| match name.as_str() {
        "a" => Buttons::ACCELERATE,
        "b" => Buttons::BRAKE,
        "left" => Buttons::LEFT,
        "right" => Buttons::RIGHT,
        "x" => Buttons::RESPAWN,
        "-" => Buttons::NONE,
        other => panic!("{other}"),
    };
    let one = |names: &[String]| names.iter().map(of).fold(Buttons::NONE, |a, b| a | b);
    let all = all.iter().map(|(n, names)| vec![one(names); *n]);
    all.collect::<Vec<_>>().concat()
}

/// The person at the wheel begins again and holds these buttons, one entry for each step from the first of the countdown on, until they are behind the line.
/// `goes_back`: at this step they go back a little and drive that bit again.
pub fn follow(s: &mut Session, held: &[Buttons], mut goes_back: Option<usize>) -> bool {
    let call = |s: &mut Session, name: &str, params: serde_json::Value| {
        let done = s.call(Caller::Person, name, params);
        if let Err(e) = &done {
            log::error!("{name}: {e}");
        }
        done.is_ok()
    };
    if !call(s, "drive.restart", json!({})) || !call(s, "drive.resume", json!({})) {
        return false;
    }
    s.let_go(false);
    let first = s.state().drive.wheel().map_or(0, Wheel::step_now);
    // The list has the way behind the line as well. A picture has one step at most.
    for _ in 0..3 * held.len() {
        let Some(w) = s.state().drive.wheel() else {
            return false;
        };
        if w.finish_raw().is_some() {
            return true;
        }
        let at = usize::try_from(w.step_now() - first).unwrap_or(0);
        let Some(now) = held.get(at) else {
            return false;
        };
        if goes_back == Some(at) {
            goes_back = None;
            if !call(s, "drive.back", json!({ "steps": 5 })) || !call(s, "drive.resume", json!({}))
            {
                return false;
            }
            continue;
        }
        let before = w.held();
        s.release(before.without(*now));
        s.press(now.without(before));
        s.advance(1.0 / 60.0, SEEN);
    }
    false
}
