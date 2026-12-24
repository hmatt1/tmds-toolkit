//! For tests, also those in a real browser: a whole race that ends with a gold medal, driven in a moment. Only its buttons are here, which were found for these
//! tests: what is held, in the console's bits, and for how many steps, the countdown included. It is for Stadium A1 (`sta/practice/0`).

use serde_json::json;
use tmds_session::{Buttons, Caller, Session, Wheel};

const PRESSES: &str = include_str!("../tests/browser/a-gold-drive.txt");
/// Its finish, as the game writes it.
#[cfg(test)]
pub const TIME: &str = "0:16.70";
const NAMES: [(&str, Buttons); 5] = [
    ("left", Buttons::LEFT),
    ("right", Buttons::RIGHT),
    ("accelerate", Buttons::ACCELERATE),
    ("brake", Buttons::BRAKE),
    ("horn", Buttons::HORN),
];

/// The person at the wheel begins again and drives to just behind the line, where the car still rolls and the race waits. `n`: the horn sounds at this step of
/// the countdown, so that no two of them have the same file. `lifts`: so many steps without the gas on the last straight, which costs a little time. Whether
/// it got there.
pub fn to_the_line(s: &mut Session, n: usize, lifts: usize) -> bool {
    let call = |s: &mut Session, name: &str, params: serde_json::Value| {
        let done = s.call(Caller::Person, name, params);
        if let Err(e) = &done {
            log::error!("{name}: {e}");
        }
        done.is_ok()
    };
    if !call(s, "drive.pause", json!({})) || !call(s, "drive.restart", json!({})) {
        return false;
    }
    let mut held = Vec::new();
    for word in PRESSES.split_whitespace() {
        let (bits, steps) = word.split_once('*').expect("bits*steps");
        let bits = u16::from_str_radix(bits, 16).expect("a number");
        let steps: usize = steps.parse().expect("a number");
        held.extend(std::iter::repeat_n(Buttons(bits), steps));
    }
    held[20 + n % 150] = held[20 + n % 150] | Buttons::HORN;
    // Where the last straight begins.
    let straight = held.len() - 112;
    for b in &mut held[straight..straight + lifts] {
        *b = b.without(Buttons::ACCELERATE);
    }
    let mut before = None;
    for b in held {
        if before != Some(b) {
            let all = NAMES.map(|(name, button)| (name.to_owned(), b.has(button).into()));
            let all = serde_json::Map::from_iter(all);
            call(s, "drive.hold", all.into());
            before = Some(b);
        }
        call(s, "drive.step", json!({ "steps": 1 }));
        // The list has the way behind the line as well.
        let wheel = s.state().drive.wheel();
        if wheel.and_then(Wheel::finish_raw).is_some() {
            return true;
        }
    }
    false
}
