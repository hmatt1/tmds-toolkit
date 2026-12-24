//! Which of the game's cameras goes with the car, and what it does by itself: the list that "Behind the car" becomes
//! when it is chosen, and the same in the card with the keys for whoever drives.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::pieces::Environment;
use tmds_session::{CameraChoose, Cameras, CarCamera, Change, Habits, Placed, Studio, When};

use super::garage::Car;
use super::{DataState, TracksView};
use crate::widgets::{Choice, Widgets};

/// In the picture, when the camera on board is chosen.
pub(super) const ON_BOARD: &str =
    "The view from the car's bumper, as in the game. It can't be turned or moved.";

/// The same while the physics lab is open, which has its own way.
pub(super) const IN_THE_LAB: &str =
    "While the physics lab is open, the camera stays behind the car, so that you see the arrows.";

/// Its name, as the button has it, and what there is to know about it.
pub(super) fn words(c: CarCamera) -> (&'static str, &'static str) {
    match c {
        CarCamera::Near => ("Behind the car", "The game begins with this one."),
        CarCamera::Bumper => (
            "On board",
            "From the car's bumper. You don't see the car itself.",
        ),
        CarCamera::Far => ("Far behind", "Farther away, and always level"),
    }
}

/// Something that a camera does by itself.
struct Habit {
    text: &'static str,
    hover: &'static str,
    is_on: fn(&Habits) -> bool,
    set: fn(&mut CameraChoose, bool),
}

const HABITS: [Habit; 5] = [
    Habit {
        text: "On board in loops",
        hover: "In a loop you look from the front of the car, and then from behind it again.",
        is_on: |h| h.loops,
        set: |c, on| c.loops = Change::To(on),
    },
    Habit {
        text: "Steady in jumps",
        hover: "In the air it keeps looking the same way, however the car turns. In long jumps it rises.",
        is_on: |h| h.jumps,
        set: |c, on| c.jumps = Change::To(on),
    },
    Habit {
        text: "Wider on boosts",
        hover: "On a boost you see more to the sides for a moment.",
        is_on: |h| h.boosts,
        set: |c, on| c.boosts = Change::To(on),
    },
    Habit {
        text: "Stays at the finish",
        hover: "It stops at the finish and moves back a little, while the car drives away.",
        is_on: |h| h.finish,
        set: |c, on| c.finish = Change::To(on),
    },
    Habit {
        text: "Turns when reversing",
        hover: "After a second of driving backwards it goes round to the front of the car.",
        is_on: |h| h.reversing,
        set: |c, on| c.reversing = Change::To(on),
    },
];

/// The button of the chosen camera, which opens the list. `when`: whose habits it shows.
pub(super) fn camera_menu(ui: &mut egui::Ui, studio: &Studio, when: When) {
    let (text, _) = words(studio.read().stage.cameras.camera);
    let hover = "Choose another camera of the game, and what it does by itself";
    Widgets::new(ui, studio).chosen_list(text, hover, |w| games_cameras(w, when));
}

/// What is in that list.
pub(super) fn games_cameras(w: &mut Widgets<'_>, when: When) {
    let (now, in_the_lab) = {
        let s = w.studio().read();
        (s.stage.cameras, s.is_in_the_lab())
    };
    let (habits, usual) = match when {
        When::Driving => (now.driving, "The game does all of this."),
        When::Watching => (
            now.watching,
            "The game does all of this while you drive, but in its replay only the last.",
        ),
    };
    w.ui.set_max_width(250.0);
    for c in CarCamera::ALL {
        let (text, hover) = words(c);
        let choice = Choice {
            text,
            chosen: now.camera == c,
            disabled: None,
            hover: Some(hover),
        };
        w.choice(choice, || CameraChoose {
            camera: Some(c.into()),
            ..CameraChoose::of()
        });
    }
    w.ui.separator();
    for h in &HABITS {
        w.checkbox_with((h.is_on)(&habits), h.text.into(), h.hover, |on| {
            let mut set = CameraChoose {
                when: Some(when),
                ..CameraChoose::of()
            };
            (h.set)(&mut set, on);
            set
        });
    }
    w.ui.weak(usual);
    if in_the_lab {
        w.ui.weak(IN_THE_LAB);
    }
}

impl TracksView {
    /// The ghosts' cars, without the one that the camera is on.
    pub(super) fn cars_in_view(&self) -> Vec<Placed> {
        let mut cars = self.ghost_cars();
        if self.on_board && !self.is_driving() {
            let own = self.playback.focus().map(|(key, _)| key);
            cars.retain(|c| Some(c.key) != own);
        }
        cars
    }

    /// The car of whoever drives, unless the camera is on it.
    pub(super) fn drivers_car_in_view(&self) -> Option<Car> {
        self.drivers_car().filter(|_| !self.on_board)
    }

    /// The game's numbers for the cameras of the open race.
    pub(super) fn bring_cameras(&self) {
        let (Some(rom), DataState::Ready(data)) = (&self.rom, &self.state) else {
            return;
        };
        let Some(env): Option<Environment> = self.playback.env() else {
            return;
        };
        let near = *data.library.chase1_params(env);
        let read = rom.with_views(|_, vfs| Cameras::from_vfs(vfs, near, env));
        match read.and_then(|r| r) {
            Ok(cameras) => self.playback.studio.bring_cameras(cameras),
            Err(e) => log::warn!("only the near camera is the game's: {e}"),
        }
    }
}
