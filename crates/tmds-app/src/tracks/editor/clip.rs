//! Presses that were copied. As text they can go to another run or another window, and be written by hand or by a program.

#![forbid(clippy::disallowed_methods)]

use std::ops::Range;

use serde::{Deserialize, Serialize};
use tmds_session::{Buttons, MAX_STEPS, Press, Rewrite, RunButton, presses_of};

/// A pasted text is no longer than this. A minute with a press in every step takes half as much.
const LONGEST: usize = 1 << 20;

const ALL: [(RunButton, Buttons); 8] = [
    (RunButton::Left, Buttons::LEFT),
    (RunButton::Right, Buttons::RIGHT),
    (RunButton::Accelerate, Buttons::ACCELERATE),
    (RunButton::Brake, Buttons::BRAKE),
    (RunButton::Down, Buttons::DOWN),
    (RunButton::Up, Buttons::UP),
    (RunButton::Respawn, Buttons::RESPAWN),
    (RunButton::Horn, Buttons::HORN),
];

fn held_by(button: RunButton) -> Buttons {
    let found = ALL.iter().find(|(n, _)| *n == button);
    found.map_or(Buttons::NONE, |(_, b)| *b)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    /// The version, and a name that no other text has.
    tmds_presses: u32,
    /// How long the stretch is.
    steps: usize,
    /// What is replaced where it is pasted.
    buttons: Vec<RunButton>,
    /// From 0 on.
    presses: Vec<Press>,
}

impl Clip {
    /// What `only` these buttons do in a stretch.
    pub fn of(held: &[Buttons], r: &Range<usize>, only: Buttons) -> Option<Self> {
        let part = held.get(r.start..r.end.min(held.len()))?;
        let part: Vec<Buttons> = part.iter().map(|b| Buttons(b.0 & only.0)).collect();
        let press = |(b, from, to): (Buttons, usize, usize)| {
            Some(Press {
                button: ALL.iter().find(|(_, x)| *x == b)?.0,
                from_step: i32::try_from(from).ok()?,
                to_step: i32::try_from(to).ok()?,
            })
        };
        let buttons = ALL.iter().filter(|(_, b)| only.has(*b));
        let clip = Self {
            tmds_presses: 1,
            steps: part.len(),
            buttons: buttons.map(|(n, _)| *n).collect(),
            presses: presses_of(&part, 0, part.len())
                .into_iter()
                .filter_map(press)
                .collect(),
        };
        (clip.steps > 0).then_some(clip)
    }

    /// Whatever somebody has in their clipboard: only what is one of ours, and makes sense.
    pub fn read(text: &str) -> Option<Self> {
        if text.len() > LONGEST || !text.contains("tmds_presses") {
            return None;
        }
        let clip: Self = serde_json::from_str(text).ok()?;
        let steps = i32::try_from(clip.steps).ok()?;
        let is_sound = |p: &Press| {
            let inside = 0 <= p.from_step && p.from_step < p.to_step && p.to_step <= steps;
            inside && clip.buttons.contains(&p.button)
        };
        let sound = clip.tmds_presses == 1
            && (1..=MAX_STEPS).contains(&clip.steps)
            && !clip.buttons.is_empty()
            && clip.presses.iter().all(is_sound);
        sound.then_some(clip)
    }

    pub fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn steps(&self) -> usize {
        self.steps
    }

    /// The button, if it is about one.
    pub fn only(&self) -> Option<Buttons> {
        match self.buttons[..] {
            [one] => Some(held_by(one)),
            _ => None,
        }
    }

    /// The buttons with this in them from an update on.
    pub fn put(&self, held: &[Buttons], at: usize) -> Vec<Buttons> {
        let place = |step: i32| at + usize::try_from(step).unwrap_or(0);
        let presses = self.presses.iter();
        let presses = presses.map(|p| (held_by(p.button), place(p.from_step), place(p.to_step)));
        let mask = self.buttons.iter().map(|b| held_by(*b));
        let change = Rewrite::Set {
            from: at,
            to: at + self.steps,
            buttons: mask.fold(Buttons::NONE, |a, b| a | b),
            presses: presses.collect(),
        };
        change.apply(held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Buttons = Buttons::ACCELERATE;
    const L: Buttons = Buttons::LEFT;
    const R: Buttons = Buttons::RIGHT;

    #[test]
    fn copied_presses_are_text() {
        let held = [A, A | L, A | L, A, Buttons::NONE];
        let one = Clip::of(&held, &(1..3), L).expect("a press");
        assert_eq!(
            one.text(),
            r#"{"tmds_presses":1,"steps":2,"buttons":["left"],"presses":[{"button":"left","from_step":0,"to_step":2}]}"#
        );
        assert_eq!(Clip::read(&one.text()).as_ref(), Some(&one));
        assert_eq!(one.only(), Some(L));
        // Where it is pasted, the others stay, but for the one that cannot be held with it.
        assert_eq!(one.put(&[A | R; 4], 1), [A | R, A | L, A | L, A | R]);
        assert_eq!(one.put(&[A], 2), [A, Buttons::NONE, L, L]);
        // A whole stretch replaces everything.
        let all = Clip::of(&held, &(0..9), tmds_session::OF_A_RUN).expect("a stretch");
        assert_eq!((all.steps(), all.only()), (5, None));
        assert_eq!(all.put(&[R; 6], 0)[..5], held);
        assert_eq!(Clip::of(&held, &(5..9), L), None);
    }

    /// The clipboard is somebody else's.
    #[test]
    fn other_texts_are_not_pasted() {
        let with = |steps: &str, buttons: &str, press: &str| {
            Clip::read(&format!(
                r#"{{"tmds_presses":1,"steps":{steps},"buttons":[{buttons}],"presses":[{press}]}}"#
            ))
        };
        let left = r#"{"button":"left","from_step":0,"to_step":2}"#;
        assert!(with("5", r#""left""#, left).is_some());
        for (steps, buttons, press) in [
            ("1", r#""left""#, left),
            ("0", r#""left""#, ""),
            ("99999999999", r#""left""#, left),
            ("200000", r#""left""#, left),
            ("5", "", ""),
            ("5", r#""right""#, left),
            ("5", r#""restart""#, ""),
            (
                "5",
                r#""left""#,
                r#"{"button":"left","from_step":-1,"to_step":2}"#,
            ),
            (
                "5",
                r#""left""#,
                r#"{"button":"left","from_step":2,"to_step":2}"#,
            ),
        ] {
            assert_eq!(
                with(steps, buttons, press),
                None,
                "{steps} {buttons} {press}"
            );
        }
        for text in ["", "tmds_presses", "hello", "{\"tmds_presses\":2}"] {
            assert_eq!(Clip::read(text), None);
        }
    }
}
