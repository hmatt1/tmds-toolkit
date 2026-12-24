//! Gamepads, for driving. In a browser its own interface, on Windows and macOS `gilrs`. Not on Linux: `gilrs` needs the development files of
//! libudev there for every build, and Linux builds of this app need no such packages (as for sound, `Cargo.toml`).
//!
//! The pad is read once a frame. What its buttons do is fixed for now; the keyboard's keys can be chosen.

use tmds_session::{Buttons, Does};

/// A pad's buttons by their place, as browsers number them (the *standard gamepad*), and the left stick to the right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub south: bool,
    pub east: bool,
    pub west: bool,
    pub north: bool,
    pub left_shoulder: bool,
    pub right_shoulder: bool,
    pub left_trigger: bool,
    pub right_trigger: bool,
    pub select: bool,
    pub start: bool,
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub stick: f32,
}

/// How far the stick has to go, and how far back it may come before it is let go: the game knows only left, right and neither.
const STICK: (f32, f32) = (0.4, 0.3);
/// How far a trigger has to be pressed.
#[cfg_attr(
    any(test, not(any(windows, target_os = "macos", target_arch = "wasm32"))),
    expect(dead_code)
)]
const TRIGGER: f32 = 0.3;

impl Pad {
    /// The console's buttons it holds. `before`: those of the frame before.
    pub fn buttons(&self, before: Buttons) -> Buttons {
        let far = |held: Buttons| if before.has(held) { STICK.1 } else { STICK.0 };
        let mut out = Buttons::NONE;
        for (on, b) in [
            (self.south || self.right_trigger, Buttons::ACCELERATE),
            (self.east || self.west || self.left_trigger, Buttons::BRAKE),
            (self.left || self.stick < -far(Buttons::LEFT), Buttons::LEFT),
            (
                self.right || self.stick > far(Buttons::RIGHT),
                Buttons::RIGHT,
            ),
            (self.down, Buttons::DOWN),
            (self.north, Buttons::RESPAWN),
            // On the console it is R, which restarts here. Up does nothing there.
            (self.up, Buttons::HORN),
        ] {
            if on {
                out = out | b;
            }
        }
        out
    }

    /// What has just been pressed that is no button of the race.
    pub fn commands(&self, before: &Self) -> impl Iterator<Item = Does> + use<> {
        let new = [
            (self.start && !before.start, Does::Pause),
            // As on the console.
            (self.select && !before.select, Does::Camera),
            (self.left_shoulder && !before.left_shoulder, Does::Back),
            (self.right_shoulder && !before.right_shoulder, Does::Restart),
        ];
        new.into_iter().filter(|(on, _)| *on).map(|(_, d)| d)
    }

    /// What is printed on the button that does this, on a pad like the Xbox's, with the older name where people know that. Of what is no button
    /// of the race, and the checkpoint. The list of keys and `docs/app.md` have the same names.
    pub fn name(d: Does) -> Option<&'static str> {
        match d {
            Does::Respawn => Some("Y"),
            Does::Pause => Some("Menu (Start)"),
            Does::Camera => Some("View (Select)"),
            Does::Restart => Some("RB"),
            Does::Back => Some("LB"),
            _ => None,
        }
    }

    /// Two pads at once are one.
    #[cfg_attr(
        any(test, not(any(windows, target_os = "macos", target_arch = "wasm32"))),
        expect(dead_code)
    )]
    fn and(self, o: Self) -> Self {
        Self {
            south: self.south || o.south,
            east: self.east || o.east,
            west: self.west || o.west,
            north: self.north || o.north,
            left_shoulder: self.left_shoulder || o.left_shoulder,
            right_shoulder: self.right_shoulder || o.right_shoulder,
            left_trigger: self.left_trigger || o.left_trigger,
            right_trigger: self.right_trigger || o.right_trigger,
            select: self.select || o.select,
            start: self.start || o.start,
            up: self.up || o.up,
            down: self.down || o.down,
            left: self.left || o.left,
            right: self.right || o.right,
            stick: if o.stick.abs() > self.stick.abs() {
                o.stick
            } else {
                self.stick
            },
        }
    }
}

/// Reads all pads of this computer.
#[derive(Default)]
pub struct Pads {
    #[cfg(all(any(windows, target_os = "macos"), not(test)))]
    gilrs: Option<Option<gilrs::Gilrs>>,
    /// Tests put one here.
    #[cfg(test)]
    pub made_up: Option<Pad>,
}

impl Pads {
    /// Whether to look again soon. Nobody tells when a pad is plugged in, or touched.
    pub fn need_watching(&self, now: Option<Pad>) -> bool {
        let could_be = cfg!(any(windows, target_os = "macos", target_arch = "wasm32"));
        now.is_some() || could_be && !cfg!(test)
    }

    /// `None` if there is none.
    #[cfg(test)]
    pub fn read(&mut self) -> Option<Pad> {
        self.made_up
    }

    #[cfg(all(any(windows, target_os = "macos"), not(test)))]
    pub fn read(&mut self) -> Option<Pad> {
        use gilrs::{Axis, Button};
        // With the first drive: it starts a thread.
        let gilrs = self.gilrs.get_or_insert_with(|| {
            let all = gilrs::Gilrs::new();
            all.inspect_err(|e| log::warn!("gamepads cannot be read: {e}"))
                .ok()
        });
        let gilrs = gilrs.as_mut()?;
        while gilrs.next_event().is_some() {}
        let one = |g: gilrs::Gamepad<'_>| {
            let on = |b| g.is_pressed(b);
            let far = |b| g.button_data(b).is_some_and(|d| d.value() > TRIGGER);
            Pad {
                south: on(Button::South),
                east: on(Button::East),
                west: on(Button::West),
                north: on(Button::North),
                left_shoulder: on(Button::LeftTrigger),
                right_shoulder: on(Button::RightTrigger),
                left_trigger: far(Button::LeftTrigger2),
                right_trigger: far(Button::RightTrigger2),
                select: on(Button::Select),
                start: on(Button::Start),
                up: on(Button::DPadUp),
                down: on(Button::DPadDown),
                left: on(Button::DPadLeft),
                right: on(Button::DPadRight),
                stick: g.value(Axis::LeftStickX),
            }
        };
        gilrs.gamepads().map(|(_, g)| one(g)).reduce(Pad::and)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn read(&mut self) -> Option<Pad> {
        use wasm_bindgen::JsCast as _;
        use web_sys::{Gamepad, GamepadButton, GamepadMappingType};
        // A page is told of a pad only once something on it has been pressed.
        let all = web_sys::window()?.navigator().get_gamepads().ok()?;
        let pads = all.iter().filter_map(|p| p.dyn_into::<Gamepad>().ok());
        let one = |g: Gamepad| {
            let buttons = g.buttons();
            let value = |i: u32| {
                let b = buttons.get(i).dyn_into::<GamepadButton>();
                b.map_or(0.0, |b| if b.pressed() { 1.0 } else { b.value() as f32 })
            };
            let on = |i| value(i) > TRIGGER;
            let stick = g.axes().get(0).as_f64().unwrap_or(0.0) as f32;
            Pad {
                south: on(0),
                east: on(1),
                west: on(2),
                north: on(3),
                left_shoulder: on(4),
                right_shoulder: on(5),
                left_trigger: on(6),
                right_trigger: on(7),
                select: on(8),
                start: on(9),
                up: on(12),
                down: on(13),
                left: on(14),
                right: on(15),
                stick,
            }
        };
        // Others have their buttons in places that nobody knows.
        pads.filter(|g| g.connected() && g.mapping() == GamepadMappingType::Standard)
            .map(one)
            .reduce(Pad::and)
    }

    #[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32", test)))]
    pub fn read(&mut self) -> Option<Pad> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_is_left_right_or_neither() {
        let at = |stick, before| {
            let p = Pad {
                stick,
                ..Pad::default()
            };
            p.buttons(before)
        };
        let (l, r, none) = (Buttons::LEFT, Buttons::RIGHT, Buttons::NONE);
        assert_eq!((at(0.35, none), at(0.45, none)), (none, r));
        // It does not tremble at the edge.
        assert_eq!((at(0.35, r), at(0.25, r)), (r, none));
        assert_eq!((at(-0.9, none), at(-0.35, l), at(-0.35, r)), (l, l, none));
        assert_eq!(at(f32::NAN, none), none);
    }

    /// Every button of the race is on the pad, and pressing two for the same thing is that thing.
    #[test]
    fn a_pad_has_every_button() {
        let all = Pad {
            south: true,
            right_trigger: true,
            east: true,
            north: true,
            up: true,
            down: true,
            left: true,
            stick: 1.0,
            ..Pad::default()
        };
        let but = Buttons::UP | Buttons::RESTART;
        assert_eq!(all.buttons(Buttons::NONE), Buttons::ALL.without(but));
        let now = Pad {
            start: true,
            select: true,
            left_shoulder: true,
            right_shoulder: true,
            ..Pad::default()
        };
        assert_eq!(now.buttons(Buttons::NONE), Buttons::NONE, "nothing else");
        let did: Vec<Does> = now.commands(&Pad::default()).collect();
        assert_eq!(did, [Does::Pause, Does::Camera, Does::Back, Does::Restart]);
        assert_eq!(now.commands(&now).count(), 0, "held is not pressed again");
    }

    /// The names are those of the buttons that really do it.
    #[test]
    fn the_names_are_right() {
        let none = Pad::default();
        for (name, pad) in [
            (
                "Y",
                Pad {
                    north: true,
                    ..none
                },
            ),
            (
                "Menu (Start)",
                Pad {
                    start: true,
                    ..none
                },
            ),
            (
                "View (Select)",
                Pad {
                    select: true,
                    ..none
                },
            ),
            (
                "LB",
                Pad {
                    left_shoulder: true,
                    ..none
                },
            ),
            (
                "RB",
                Pad {
                    right_shoulder: true,
                    ..none
                },
            ),
        ] {
            let respawns = pad.buttons(Buttons::NONE).has(Buttons::RESPAWN);
            let does = pad.commands(&none).next();
            let does = does.or(respawns.then_some(Does::Respawn));
            assert_eq!(does.and_then(Pad::name), Some(name));
        }
    }
}
