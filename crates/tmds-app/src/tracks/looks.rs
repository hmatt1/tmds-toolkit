//! What a frame of the view shows of the game's effects, as the session tells it: the cars' lamps and tyre smoke (`docs/formats/car-effects.md`),
//! and what lies over the picture (`docs/formats/race-display.md`).

use tmds_core::cars::CarParts;
use tmds_core::tracks::fx;
use tmds_session::{Audience, Placed, Puff, StartSign};

use super::TracksView;
use super::garage::Car;
use super::held_over::PictureDraw;
use super::smoke::PuffDraw;

/// Where the puffs of a car are in the world.
/// `solid`: how solid it is, in percent, and so is its smoke.
fn puffs(parts: &CarParts, all: &[Puff], solid: u8) -> impl Iterator<Item = PuffDraw> {
    all.iter().filter_map(move |p| {
        let wheel = parts.wheels.get(p.wheel)?.wheel.m[3];
        Some(PuffDraw {
            at: [0, 1, 2].map(|k| fx::to_f64(wheel[k].wrapping_add(p.at[k])) as f32),
            size: fx::to_f64(p.size) as f32,
            alpha: (u32::from(p.alpha) * u32::from(solid)).div_ceil(100) as u8,
            place: p.place,
        })
    })
}

impl TracksView {
    /// What the game draws over the picture of this moment, for the frame. Its display and its fades are only there for whoever drives, or while the
    /// camera goes with a ghost: from afar it is no picture of the game.
    pub(super) fn over(&mut self) -> Vec<PictureDraw> {
        let against = self.playback.versus().map(|(k, _)| k);
        let mut now = self.playback.state().over(against, Audience::Person);
        if !self.is_driving() && !self.mode.needs_ghost() {
            (now.display, now.white) = (None, 0);
        }
        self.foreground.draws(&now, &mut self.screen)
    }

    /// Whether whoever drives has the game's display, and not the app's own.
    pub(super) fn has_games_display(&self) -> bool {
        self.foreground.has_display() && self.playback.state().race_display(None).is_some()
    }

    /// See [`super::foreground::Foreground::plain`].
    pub(super) fn plain_sign(&self) -> Option<StartSign> {
        self.foreground.plain(self.playback.state().start_sign())
    }

    /// The ghosts' cars for the frame, with their lamps, and the smoke of all cars. Of cars with the same rank the last of the list comes first, so
    /// that the best medal lies over the others.
    pub(super) fn cars_and_smoke(&self, placed: &[Placed]) -> (Vec<Car>, Vec<PuffDraw>) {
        self.want_looks();
        let s = self.playback.state();
        let shown = s.looked_at();
        let mut smoke = Vec::new();
        let cars = placed.iter().rev().map(|p| {
            let mut car = Car::from(p);
            if shown.contains(&p.key) {
                let looks = s.looks_of(p.key);
                car.lamps = looks.lamps.map(|l| [l.brake, l.reverse]);
                smoke.extend(puffs(&p.parts, &looks.puffs, p.solid));
            }
            car
        });
        let cars = cars.collect();
        // On board there is no smoke of the own car, as there is no car (`playerCarSetLod`). A ghost that the camera is on is not among `placed`.
        if !self.on_board
            && let Some(rig) = self.rig()
            && let Some(parts) = s.drive.wheel().and_then(|w| w.car(rig))
        {
            smoke.extend(puffs(&parts, &s.looks_of_the_driver().puffs, 100));
        }
        (cars, smoke)
    }

    /// Has the session work out what the ghosts show, once the race has moved: a track that is only looked at needs nothing of that.
    fn want_looks(&self) {
        let keys = {
            let s = self.playback.state();
            let t = &s.stage.transport;
            let has_moved = t.playing || t.moment() > s.start();
            // A camera that goes by what the wheels stand on has watched the car since before the start.
            if !has_moved && !s.cameras().watching.need_the_ground() {
                return;
            }
            s.looked_at()
        };
        if !keys.is_empty() {
            self.playback.studio.want_sounds(&keys);
        }
    }
}
