//! The camera behind a ghost: what the game shows in the replay of your last race, with its default camera (`Chase1Camera`)
//! and the parameters of `config/cameras`, in `f32`.
//!
//! In that replay the car is only a recording, for the game as for this view. Nothing is known of its wheels, so the camera
//! takes it to be on the road all the time (`Player::isInAir`). While you drive yourself, more happens: in the air the camera
//! hardly turns any more and rises on long jumps (`LocalPlayer::isInAir`), loops are seen from on board
//! (`LocalPlayer::update`), and boost pads widen the view (`CarPhysics::updateSurface`).
//!
//! The camera lags behind its car, so where it is depends on what the car did before. It is therefore led along the
//! recording. After a jump on the timeline it starts [`RUN_UP`] records early, long enough to forget how it started: a moment
//! looks the same however it was reached.

use tmds_core::ghosts::{Ghost, RECORDS_PER_SECOND};
use tmds_core::tracks::{Chase1Params, Mtx43};

use crate::names::GhostKey;
use crate::vec3::{V, cross, dot, length, normalize, sub};

/// Records the camera is led along before a moment that was jumped to. Nothing takes longer than the swing round a car that
/// reverses, about 145.
const RUN_UP: usize = 300;

/// Distance added per u/s, up to the longest the parameters allow, and the share of a change that one record brings.
const DISTANCE_PER_SPEED: f32 = 0.05;
const DISTANCE_SHARE: f32 = 1.0 / 16.0;

/// A car reverses from this speed backwards (u/s), until it goes forwards at the other one.
const REVERSE_FROM: f32 = 2.55;
const REVERSE_UNTIL: f32 = 0.15;
/// The records it has to reverse for before the camera swings to its front, and the angle it swings by per record.
const REVERSE_PATIENCE: u32 = 60;
const SWING: f32 = 0.0371;

/// Neither the camera nor what it looks at goes lower (u).
const LOWEST_EYE: f32 = 0.85;
const LOWEST_LOOK: f32 = 0.35;

/// A camera's place, what it looks at, and its up direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub eye: V,
    pub look: V,
    pub up: V,
}

impl View {
    /// `t` of the way to another view.
    pub(crate) fn towards(&self, to: &Self, t: f32) -> Self {
        Self {
            eye: lerp(self.eye, to.eye, t),
            look: lerp(self.look, to.look, t),
            up: lerp(self.up, to.up, t),
        }
    }
}

fn fx(v: i32) -> f32 {
    v as f32 / 4096.0
}

/// `a + b · s`.
fn along(a: V, b: V, s: f32) -> V {
    std::array::from_fn(|k| a[k] + b[k] * s)
}

fn lerp(a: V, b: V, t: f32) -> V {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

/// `v` turned about the unit vector `axis`; about +y a positive angle turns +z towards +x.
pub fn turn(v: V, axis: V, angle: f32) -> V {
    let (sin, cos) = angle.sin_cos();
    let kept = v.map(|x| x * cos);
    let sideways = along(kept, cross(axis, v), sin);
    along(sideways, axis, dot(axis, v) * (1.0 - cos))
}

/// The share of the way to its goal that a damped direction goes per record.
fn share(damp: i32) -> f32 {
    if damp == 0 { 0.0 } else { 1.0 / fx(damp) }
}

/// Where a car is and how it stands.
#[derive(Clone, Copy)]
struct Car {
    side: V,
    up: V,
    ahead: V,
    at: V,
}

impl Car {
    fn at(g: &Ghost, record: usize) -> Option<Self> {
        Some(Self::placed(&g.records().get(record)?.matrix()))
    }

    fn placed(m: &Mtx43) -> Self {
        let [side, up, ahead, at] = m.m.map(|r| r.map(fx));
        Self {
            side,
            up,
            ahead,
            at,
        }
    }
}

/// The camera at one record: it hangs on a pole behind the car, and pole and car are joined softly.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pole {
    foot: V,
    /// The way it points, from the camera to the car.
    heading: V,
    up: V,
    length: f32,
    /// For how many records the car has been reversing.
    reversing: Option<u32>,
    /// How far it has swung round to the car's front (radians).
    swung: f32,
}

impl Pole {
    /// Right behind a car that stands still.
    fn behind(p: &Chase1Params, car: &Car) -> Self {
        Self {
            foot: car.at,
            heading: car.ahead,
            up: car.up,
            length: fx(p.distance),
            reversing: None,
            swung: 0.0,
        }
    }

    /// One record later, with the car at `car` and going at `velocity` (u/s).
    fn led(self, p: &Chase1Params, car: &Car, velocity: V) -> Self {
        let reversing = self.still_reversing(dot(velocity, car.ahead));
        let patient = reversing.is_none_or(|records| records <= REVERSE_PATIENCE);
        let swing = if patient { -SWING } else { SWING };
        let longest = fx(p.distance) * fx(p.distance_multiplier);
        let wanted = fx(p.distance) + length(velocity) * DISTANCE_PER_SPEED;
        Self {
            foot: car.at,
            heading: self.heading_after(p, car),
            up: self.up_after(p, car),
            length: self.length + (wanted.min(longest) - self.length) * DISTANCE_SHARE,
            reversing,
            swung: (self.swung + swing).clamp(0.0, std::f32::consts::PI),
        }
    }

    /// Follows the way the car faces. When the car has turned by more than a right angle, the pole is at its side at once.
    fn heading_after(&self, p: &Chase1Params, car: &Car) -> V {
        let heading = normalize(lerp(self.heading, car.ahead, share(p.direction_damp)));
        if dot(heading, car.ahead) >= 0.0 {
            heading
        } else if dot(heading, car.side) < 0.0 {
            car.side.map(|x| -x)
        } else {
            car.side
        }
    }

    /// Follows half of the car's tilt, less what the parameters take off to keep the picture level.
    fn up_after(&self, p: &Chase1Params, car: &Car) -> V {
        let [x, y, z] = car.up;
        let half = normalize([x / 2.0, y, z / 2.0]);
        let up = normalize(lerp(self.up, half, share(p.up_damp)));
        lerp(up, [0.0, 1.0, 0.0], fx(p.roll_damp))
    }

    fn still_reversing(&self, forwards: f32) -> Option<u32> {
        match self.reversing {
            Some(records) if forwards <= REVERSE_UNTIL => Some(records + 1),
            None if forwards < -REVERSE_FROM => Some(1),
            _ => None,
        }
    }

    /// What the camera at its end sees.
    fn view(&self, p: &Chase1Params) -> View {
        let heading = turn(self.heading, self.up, self.swung);
        let top = along(self.foot, self.up, fx(p.height));
        let eye = along(top, heading, -self.length);
        let mut look = along(eye, heading, fx(p.look_at_offset));
        look[1] = look[1].max(LOWEST_LOOK);
        let eye = if eye[1] < LOWEST_EYE {
            // Lifted, and as far from what it looks at as before.
            let down = normalize(sub(look, [eye[0], LOWEST_EYE, eye[2]]));
            along(look, down, -length(sub(look, eye)))
        } else {
            eye
        };
        View {
            eye,
            look,
            up: self.up,
        }
    }
}

/// How far the camera has been led.
#[derive(Clone, Copy, Debug)]
struct Led {
    ghost: GhostKey,
    record: usize,
    here: Pole,
    /// At the record after it.
    next: Pole,
}

/// The camera behind a ghost of a race. It depends on where it was before, so whoever draws has one of its own.
#[derive(Clone, Debug)]
pub struct Chase {
    params: Chase1Params,
    led: Option<Led>,
}

impl Chase {
    pub fn new(params: Chase1Params) -> Self {
        Self { params, led: None }
    }

    /// Vertical field of view of the DS screen, in radians.
    pub fn fov_y(&self) -> f32 {
        fx(self.params.fov).to_radians()
    }

    /// The pole at `record`, which `pole` has just been led to the one before of.
    fn lead(&self, g: &Ghost, pole: Pole, record: usize) -> Pole {
        let Some(car) = Car::at(g, record) else {
            return pole;
        };
        if g.is_jump(record) {
            // Put back at a checkpoint: from there the camera starts anew.
            return Pole::behind(&self.params, &car);
        }
        let before = record.checked_sub(1).and_then(|i| Car::at(g, i));
        let step = before.map_or([0.0; 3], |b| sub(car.at, b.at));
        let velocity = step.map(|x| x * RECORDS_PER_SECOND as f32);
        pole.led(&self.params, &car, velocity)
    }

    /// The camera at `record` of the ghost `m`, from where it is now if that is not far behind.
    fn lead_to(&self, m: GhostKey, g: &Ghost, record: usize) -> Option<Led> {
        let near = |l: &Led| l.ghost == m && (l.record..=l.record + RUN_UP).contains(&record);
        let mut led = match self.led.filter(near) {
            Some(led) => led,
            None => {
                let from = record.saturating_sub(RUN_UP);
                let here = self.lead(g, Pole::behind(&self.params, &Car::at(g, from)?), from);
                Led {
                    ghost: m,
                    record: from,
                    here,
                    next: self.lead(g, here, from + 1),
                }
            }
        };
        while led.record < record {
            led.record += 1;
            led.here = led.next;
            led.next = self.lead(g, led.here, led.record + 1);
        }
        Some(led)
    }

    /// The view behind the ghost `m`, which is `g`, at a clock time; `smooth`: between two records, too. `None` for a ghost
    /// without records.
    pub fn view(&mut self, m: GhostKey, g: &Ghost, ticks: f64, smooth: bool) -> Option<View> {
        let led = self.lead_to(m, g, g.shown_record(ticks)?)?;
        self.led = Some(led);
        let a = led.here.view(&self.params);
        let t = (ticks - led.record as f64) as f32;
        if !smooth || t <= 0.0 || t >= 1.0 || g.is_jump(led.record + 1) {
            return Some(a);
        }
        let b = led.next.view(&self.params);
        Some(a.towards(&b, t))
    }
}

/// The same camera behind a car that is being driven: led by one update at a time, and copied to go back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LiveChase(Pole);

impl LiveChase {
    /// Right behind a car that stands still.
    pub fn behind(p: &Chase1Params, car: Mtx43) -> Self {
        Self(Pole::behind(p, &Car::placed(&car)))
    }

    /// One update later, with the car there.
    pub fn led(self, p: &Chase1Params, car: Mtx43) -> Self {
        let car = Car::placed(&car);
        let step = sub(car.at, self.0.foot);
        let velocity = step.map(|x| x * RECORDS_PER_SECOND as f32);
        Self(self.0.led(p, &car, velocity))
    }

    pub fn view(&self, p: &Chase1Params) -> View {
        self.0.view(p)
    }
}

#[cfg(test)]
mod tests {
    use tmds_core::ghosts::Medal;

    use super::*;
    use crate::made_up::{Drive, ghost as made_up};
    use tmds_core::tracks::chase1_at_rest;

    const M: GhostKey = GhostKey::Medal(Medal::Gold);

    fn near(a: V, b: V, by: f32) -> bool {
        length(sub(a, b)) < by
    }

    #[test]
    fn at_rest_it_is_the_games_start_camera() {
        let p = Chase1Params::default();
        let g = made_up(Drive::Straight, 50);
        let core = chase1_at_rest(&p, &g.records()[0].matrix()).expect("a camera");
        let v = Chase::new(p).view(M, &g, 0.0, false).expect("records");
        let f = |v: [i32; 3]| v.map(fx);
        assert!(near(v.eye, f(core.eye), 0.01), "{v:?} {:?}", f(core.eye));
        assert!(near(v.look, f(core.target), 0.01), "{v:?}");
        assert!(near(v.up, f(core.up), 0.01), "{v:?}");
    }

    #[test]
    fn a_moment_looks_the_same_however_it_is_reached() {
        let p = Chase1Params::default();
        let g = made_up(Drive::Circle, 1200);
        let mut played = Chase::new(p);
        for i in 0..=900 {
            played.view(M, &g, f64::from(i), false);
        }
        let there = played.view(M, &g, 900.0, false).expect("records");
        let mut jumped = Chase::new(p);
        jumped.view(M, &g, 1190.0, false);
        let back = jumped.view(M, &g, 900.0, false).expect("records");
        assert!(near(there.eye, back.eye, 1e-3), "{there:?} {back:?}");
        assert!(near(there.look, back.look, 1e-3));
        // Behind the car, and looking at it.
        let car = Car::at(&g, 900).expect("a record");
        let to = sub(car.at, there.eye);
        assert!(dot(to, car.ahead) > 3.0 && dot(to, sub(there.look, there.eye)) > 0.0);

        // In slow motion it glides from one record's view to the next one's.
        let a = jumped.view(M, &g, 900.0, true).expect("records");
        let b = jumped.view(M, &g, 901.0, true).expect("records");
        let half = jumped.view(M, &g, 900.5, true).expect("records");
        assert!(near(half.eye, lerp(a.eye, b.eye, 0.5), 1e-3));
        assert_eq!(jumped.view(M, &g, 900.5, false), Some(a), "else it holds");
    }

    #[test]
    fn another_ghost_is_another_camera() {
        let (gold, silver) = (made_up(Drive::Circle, 400), made_up(Drive::Straight, 400));
        let p = Chase1Params::default();
        let mut c = Chase::new(p);
        c.view(M, &gold, 200.0, false);
        let other = GhostKey::Medal(Medal::Silver);
        let after = c.view(other, &silver, 200.0, false);
        let alone = Chase::new(p).view(other, &silver, 200.0, false);
        assert_eq!(after, alone);
    }

    #[test]
    fn it_swings_round_a_car_that_reverses() {
        let g = made_up(Drive::Backwards, 400);
        let mut c = Chase::new(Chase1Params::default());
        let ahead = |c: &mut Chase, t| {
            let v = c.view(M, &g, t, false).expect("records");
            let car = Car::at(&g, t as usize).expect("a record");
            dot(sub(car.at, v.eye), car.ahead) > 0.0
        };
        assert!(ahead(&mut c, 30.0));
        assert!(!ahead(&mut c, 300.0), "it looks at the front");
    }
}
