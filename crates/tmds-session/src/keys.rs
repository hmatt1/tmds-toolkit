//! Which keys do what while the person drives. A key is named by **its place**, with the name of what is there on an American keyboard: `W` is the
//! key above `A` and `S` on every keyboard, whatever is printed on it. Whoever reads the keyboard knows those names.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tmds_sim::Buttons;

/// What a key can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    Left,
    Right,
    Accelerate,
    /// On the ground it brakes and drives backwards, in the air it slows the car: the console's B.
    Brake,
    /// Slows the car in the air and does nothing on the ground: the console's Down.
    AirBrake,
    Respawn,
    Horn,
    Restart,
    Back,
    Pause,
    /// The next camera: the console's SELECT.
    Camera,
}

impl Does {
    pub const ALL: [Self; 11] = [
        Self::Left,
        Self::Right,
        Self::Accelerate,
        Self::Brake,
        Self::AirBrake,
        Self::Respawn,
        Self::Horn,
        Self::Restart,
        Self::Back,
        Self::Pause,
        Self::Camera,
    ];

    /// The console's button that it holds, or none if it is a command.
    pub fn button(self) -> Option<Buttons> {
        Some(match self {
            Self::Left => Buttons::LEFT,
            Self::Right => Buttons::RIGHT,
            Self::Accelerate => Buttons::ACCELERATE,
            Self::Brake => Buttons::BRAKE,
            Self::AirBrake => Buttons::DOWN,
            Self::Respawn => Buttons::RESPAWN,
            Self::Horn => Buttons::HORN,
            Self::Restart | Self::Back | Self::Pause | Self::Camera => return None,
        })
    }

    fn usual(self) -> &'static [&'static str] {
        match self {
            Self::Left => &["Left", "A"],
            Self::Right => &["Right", "D"],
            Self::Accelerate => &["Up", "W", "X"],
            Self::Brake => &["Down", "S", "C"],
            Self::AirBrake => &["V"],
            Self::Respawn => &["Backspace"],
            Self::Horn => &["H", "Space"],
            Self::Restart => &["R"],
            Self::Back => &["B"],
            Self::Pause => &["Escape", "P"],
            Self::Camera => &["F"],
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Keys for one thing, at most.
const MOST: usize = 4;

/// Held with another key it makes a shortcut, so nobody could drive with it.
pub fn is_modifier(key: &str) -> bool {
    ["Control", "Alt", "Super"]
        .iter()
        .any(|m| key.starts_with(m))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys([Vec<String>; 11]);

impl Default for Keys {
    fn default() -> Self {
        Self(Does::ALL.map(|d| d.usual().iter().map(|k| (*k).to_owned()).collect()))
    }
}

impl Keys {
    pub fn of(&self, d: Does) -> &[String] {
        &self.0[d.index()]
    }

    /// What this key does.
    pub fn does(&self, key: &str) -> Option<Does> {
        let has = |d: &Does| self.of(*d).iter().any(|k| k == key);
        Does::ALL.into_iter().find(has)
    }

    /// What is not as usual, for whoever stores it.
    pub fn chosen(&self) -> BTreeMap<Does, Vec<String>> {
        let usual = Self::default();
        let other = Does::ALL
            .into_iter()
            .filter(|d| self.of(*d) != usual.of(*d));
        other.map(|d| (d, self.of(d).to_vec())).collect()
    }

    /// The usual ones with these. What cannot be is left out.
    pub fn with(chosen: BTreeMap<Does, Vec<String>>) -> Self {
        let mut keys = Self::default();
        for (d, of) in chosen {
            // An error changes nothing.
            let _ = keys.set(d, Some(of));
        }
        keys
    }

    /// `None`: the usual ones. A key does one thing, so whatever else it has done it does no more.
    pub(crate) fn set(&mut self, d: Does, keys: Option<Vec<String>>) -> Result<(), &'static str> {
        let usual = || d.usual().iter().map(|k| (*k).to_owned()).collect();
        let keys: Vec<String> = keys.unwrap_or_else(usual);
        let is_name = |k: &String| {
            (1..=20).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric())
        };
        if keys.len() > MOST || !keys.iter().all(is_name) {
            return Err("name up to 4 keys, like Up or X");
        }
        if keys.iter().any(|k| is_modifier(k)) {
            return Err("Ctrl, Alt and the Windows or Command key are the system's");
        }
        for all in &mut self.0 {
            all.retain(|k| !keys.contains(k));
        }
        self.0[d.index()] = keys;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_does_one_thing() {
        let mut k = Keys::default();
        let all: Vec<&String> = Does::ALL.iter().flat_map(|d| k.of(*d)).collect();
        for name in &all {
            assert_eq!(all.iter().filter(|n| n == &name).count(), 1, "{name}");
        }
        assert_eq!((k.does("Up"), k.does("Q")), (Some(Does::Accelerate), None));
        let set = k.set(Does::Horn, Some(vec!["Up".into(), "Q".into()]));
        set.expect("sets");
        assert_eq!(k.does("Up"), Some(Does::Horn));
        assert_eq!(k.of(Does::Accelerate), ["W", "X"]);
        k.set(Does::Accelerate, None).expect("resets");
        assert_eq!(k.does("Up"), Some(Does::Accelerate));
        assert_eq!(k.of(Does::Horn), ["Q"]);
        for bad in [
            "",
            "a b",
            "\u{202e}",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "ControlLeft",
            "AltRight",
        ] {
            let set = k.set(Does::Horn, Some(vec![bad.into()]));
            assert!(set.is_err(), "{bad:?}");
        }
    }

    #[test]
    fn what_was_chosen_comes_back() {
        assert!(Keys::default().chosen().is_empty());
        let mut k = Keys::default();
        k.set(Does::Horn, Some(vec!["Up".into(), "Q".into()]))
            .expect("sets");
        k.set(Does::Pause, Some(Vec::new())).expect("sets");
        // Whoever has lost a key by that is among them.
        let all: Vec<Does> = k.chosen().into_keys().collect();
        assert_eq!(all, [Does::Accelerate, Does::Horn, Does::Pause]);
        assert_eq!(Keys::with(k.chosen()), k);
        let odd = BTreeMap::from([
            (Does::Left, vec!["ControlLeft".to_owned()]),
            (Does::Right, vec!["\u{202e}".to_owned()]),
            (Does::Brake, vec!["M".to_owned()]),
        ]);
        let k = Keys::with(odd);
        assert_eq!(k.of(Does::Left), ["Left", "A"]);
        assert_eq!(k.of(Does::Right), ["Right", "D"]);
        assert_eq!(k.of(Does::Brake), ["M"]);
    }

    /// Whatever can be held on the console can be held here: each button of a race has a key, and none of them is two buttons.
    #[test]
    fn every_button_of_the_game_can_be_held() {
        let mut held = Buttons::NONE;
        for b in Does::ALL.into_iter().filter_map(Does::button) {
            assert!(!held.has(b) && b.0.is_power_of_two());
            held = held | b;
        }
        // Up does nothing in a race. The key for a restart is ours, not Y: it works after the finish, too.
        assert_eq!(held, Buttons::ALL.without(Buttons::UP | Buttons::RESTART));
    }
}
