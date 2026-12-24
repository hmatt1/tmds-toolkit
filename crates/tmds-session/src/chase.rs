//! The camera that goes with a ghost: the game's own ones ([`Rig`]), led along a recording.
//!
//! The cameras lag behind their car, so where they are depends on what the car did before. They are led from the first record on, and how they were
//! is noted every [`APART`] records: a moment looks the same however it was reached, to the last bit.

use std::sync::Arc;

use tmds_core::ghosts::{Ghost, SplitPoint};

use crate::cameras::{CameraChoice, Cameras, Habits, Rig, Seen, Shot};
use crate::heard::{Moment, Motion, Worth};
use crate::names::GhostKey;
use crate::race::Driver;
use crate::session::State;
use crate::vec3::{V, cross, dot};

/// Records between two notes.
const APART: usize = 128;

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

/// A ghost that a camera goes with: [`State::watched`].
#[derive(Clone)]
pub struct Watched {
    pub driver: Arc<Driver>,
    /// What its wheels stood on, as far as that is known: without it the car is taken to be on the road all the time, as the game takes it.
    pub motion: Option<Arc<Motion>>,
}

impl Watched {
    fn ghost(&self) -> &Ghost {
        &self.driver.ghost
    }

    /// The record of the step in which it finished. That step's time is the one before it moved, so it is the record after the one at that time.
    fn finish(&self) -> Option<usize> {
        let split = self.driver.splits.iter();
        let mut finish = split.filter(|s| s.point == SplitPoint::Finish);
        let after = self.driver.tick_of(finish.next()?) as usize + 1;
        Some(after.min(self.ghost().records().len().checked_sub(1)?))
    }

    fn is_same_motion(&self, other: &Self) -> bool {
        match (&self.motion, &other.motion) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    /// How many records from the first on both have in common.
    fn in_common(&self, other: &Self) -> usize {
        if Arc::ptr_eq(&self.driver, &other.driver) {
            return usize::MAX;
        }
        let both = self.ghost().records().iter().zip(other.ghost().records());
        both.take_while(|(a, b)| a == b).count()
    }
}

impl State {
    /// This ghost for its camera; `None` if it is not there.
    pub fn watched(&self, key: GhostKey) -> Option<Watched> {
        let driver = self.race.as_ref()?.driver(key)?;
        Some(Watched {
            driver: Arc::clone(driver),
            motion: self.motions.get(key, driver).cloned(),
        })
    }

    /// Whether the physics lab is open and there is room for it.
    pub fn is_in_the_lab(&self) -> bool {
        self.stage.lab.is_open && !self.seen.no_room_for_the_lab
    }

    /// The cameras as they count now: the person's choice, but for the physics lab, which always has the car in its picture.
    pub fn cameras(&self) -> CameraChoice {
        let chosen = self.stage.cameras;
        if self.is_in_the_lab() {
            chosen.in_the_lab()
        } else {
            chosen
        }
    }

    /// What the chosen camera of the game sees with the car that is driven, in the step that the picture shows.
    pub fn driver_sees(&self) -> Option<Seen> {
        let w = self.drive.wheel()?;
        Some(w.seen(self.cameras().camera, self.is_in_the_lab()))
    }

    /// Whether the game's SELECT would change the camera of whoever drives now ([`Rig::can_change`]).
    pub fn can_change_camera(&self) -> bool {
        let wheel = self.drive.wheel();
        wheel.is_some_and(|w| w.rig(self.is_in_the_lab()).can_change())
    }
}

/// How far the cameras have been led.
#[derive(Clone, Copy, Debug)]
struct Led {
    record: usize,
    here: Rig,
    /// At the record after it.
    next: Rig,
}

/// The camera with a ghost of a race. It depends on where it was before, so whoever draws has one of its own.
#[derive(Clone)]
pub struct Chase {
    cameras: Cameras,
    of: Option<(Watched, Habits)>,
    /// How the cameras were at the records 0, [`APART`], twice that and so on.
    notes: Vec<Rig>,
    led: Option<Led>,
}

impl Chase {
    pub fn new(cameras: impl Into<Cameras>) -> Self {
        Self {
            cameras: cameras.into(),
            of: None,
            notes: Vec::new(),
            led: None,
        }
    }

    pub fn cameras(&self) -> &Cameras {
        &self.cameras
    }

    /// Goes with this ghost from now on. What was worked out stays as far as it is still so: somebody who changes a run changes only its end.
    fn go_with(&mut self, w: &Watched, habits: Habits) {
        let common = match &self.of {
            Some((before, h))
                if *h == habits && (before.is_same_motion(w) || !h.need_the_ground()) =>
            {
                let common = before.in_common(w);
                if common == usize::MAX {
                    return;
                }
                let is_same_finish = before.finish() == w.finish() || !habits.finish;
                if is_same_finish { common } else { 0 }
            }
            _ => 0,
        };
        self.notes.truncate(common.div_ceil(APART));
        self.led = self.led.filter(|l| l.record + 1 < common);
        self.of = Some((w.clone(), habits));
    }

    /// The cameras at `record`, which `before` is the record before of.
    fn lead(&self, w: &Watched, h: &Habits, before: &Rig, record: usize) -> Rig {
        let ghost = w.ghost();
        if record >= ghost.records().len() {
            return *before;
        }
        let known = w.motion.as_ref().filter(|_| h.need_the_ground());
        let is_exact = known.is_some_and(|all| all.worth == Worth::Exact);
        let known = known.and_then(|all| all.at(record as i64));
        if let Some(m) = known.filter(|_| is_exact) {
            // A recording has the car's directions only roughly.
            return before.after(&self.cameras, h, m);
        }
        let mut m = Moment::of_record(ghost, record as i64, None);
        if let Some(k) = known.filter(|_| m.put_back.is_none()) {
            (m.in_air, m.on_loop, m.boost) = (k.in_air, k.on_loop, k.boost);
        }
        m.finish = w.finish() == Some(record);
        // Put back at a checkpoint they start anew from there.
        before.after(&self.cameras, h, &m)
    }

    /// The cameras before record 0. In the game's replay they begin with it. As for a driver they have watched the car since the countdown, if that is
    /// known: they keep traces of it for the whole race.
    fn before(&self, w: &Watched, h: &Habits) -> Rig {
        let Some(m) = w
            .motion
            .as_ref()
            .filter(|m| m.first < 0 && h.need_the_ground())
        else {
            return Rig::new(&self.cameras);
        };
        let countdown = m.moments.iter().take(m.first.unsigned_abs() as usize);
        let start = Rig::behind(&self.cameras, h, m.start);
        countdown.fold(start, |rig, m| rig.after(&self.cameras, h, m))
    }

    fn lead_to(&mut self, w: &Watched, h: &Habits, record: usize) -> Led {
        let begun = self.led.filter(|l| l.record <= record);
        let note = (record / APART).min(self.notes.len().saturating_sub(1));
        let mut led = match (begun, self.notes.get(note)) {
            (Some(led), _) if led.record >= note * APART => led,
            (_, Some(here)) => Led {
                record: note * APART,
                here: *here,
                next: self.lead(w, h, here, note * APART + 1),
            },
            (_, None) => {
                let here = self.lead(w, h, &self.before(w, h), 0);
                self.notes.push(here);
                Led {
                    record: 0,
                    here,
                    next: self.lead(w, h, &here, 1),
                }
            }
        };
        while led.record < record {
            led.record += 1;
            led.here = led.next;
            if led.record == self.notes.len() * APART {
                self.notes.push(led.here);
            }
            led.next = self.lead(w, h, &led.here, led.record + 1);
        }
        led
    }

    /// Where the chosen camera is at a record, in the game's numbers. Before the first one it waits there, and after the last one, too.
    pub(crate) fn shot(&mut self, w: &Watched, choice: &CameraChoice, record: i64) -> Option<Shot> {
        let rig = self.rig(w, choice.watching, record)?;
        Some(rig.shot(&self.cameras, choice.camera))
    }

    pub(crate) fn rig(&mut self, w: &Watched, habits: Habits, record: i64) -> Option<Rig> {
        let last = w.ghost().records().len().checked_sub(1)?;
        let record = usize::try_from(record).unwrap_or(0).min(last);
        self.go_with(w, habits);
        let led = self.lead_to(w, &habits, record);
        self.led = Some(led);
        Some(led.here)
    }

    /// What is seen with the ghost at a clock time of its own; `smooth`: between two records, too. `None` for a ghost without records.
    pub fn view(
        &mut self,
        w: &Watched,
        choice: &CameraChoice,
        ticks: f64,
        smooth: bool,
    ) -> Option<Seen> {
        let record = w.ghost().shown_record(ticks)?;
        let habits = choice.watching;
        self.go_with(w, habits);
        let led = self.lead_to(w, &habits, record);
        self.led = Some(led);
        let a = led.here.seen(&self.cameras, choice.camera);
        let t = (ticks - led.record as f64) as f32;
        if !smooth || t <= 0.0 || t >= 1.0 || w.ghost().is_jump(led.record + 1) {
            return Some(a);
        }
        let b = led.next.seen(&self.cameras, choice.camera);
        Some(a.towards(&b, t))
    }
}

#[cfg(test)]
mod tests {
    use tmds_core::ghosts::Medal;
    use tmds_core::tracks::{Chase1Params, chase1_at_rest};
    use tmds_sim::math::{dot as whole_dot, sub as whole_sub};

    use tmds_sim::Frame;

    use super::*;
    use crate::CarCamera;
    use crate::made_up::{Drive, ghost as made_up};
    use crate::vec3::{length, sub};

    fn watched(drive: Drive, finish: u32) -> Watched {
        Watched {
            driver: Arc::new(Driver::new(made_up(drive, finish), None)),
            motion: None,
        }
    }

    fn chase() -> Chase {
        Chase::new(Chase1Params::default())
    }

    fn with(camera: CarCamera) -> CameraChoice {
        CameraChoice {
            camera,
            ..CameraChoice::default()
        }
    }

    fn near(a: V, b: V, by: f32) -> bool {
        length(sub(a, b)) < by
    }

    #[test]
    fn at_rest_it_is_the_games_start_camera() {
        let p = Chase1Params::default();
        let w = watched(Drive::Straight, 50);
        let car = w.ghost().records()[0].matrix();
        let core = chase1_at_rest(&p, &car).expect("a camera");
        let seen = chase().view(&w, &CameraChoice::default(), 0.0, false);
        let seen = seen.expect("records");
        let f = |v: [i32; 3]| v.map(|x| x as f32 / 4096.0);
        assert_eq!(seen.view.eye, f(core.eye));
        assert_eq!(seen.view.look, f(core.target));
        assert_eq!(seen.view.up, f(core.up));
        assert_eq!(seen.fov_y, f([p.fov; 3])[0].to_radians());
    }

    /// To the last bit, whichever camera it is.
    #[test]
    fn a_moment_looks_the_same_however_it_is_reached() {
        let w = watched(Drive::Circle, 1200);
        for camera in CarCamera::ALL {
            let choice = &with(camera);
            let mut played = chase();
            let all: Vec<Seen> = (0..1100)
                .map(|i| {
                    played
                        .view(&w, choice, f64::from(i), false)
                        .expect("records")
                })
                .collect();
            let mut jumped = chase();
            for i in [900, 899, 100, 128, 127, 1099, 0, 700, 701] {
                let there = jumped.view(&w, choice, i as f64, false);
                assert_eq!(there, Some(all[i]), "{camera:?} {i}");
            }
        }
    }

    /// Whenever the car glides between two records, every camera goes with it: seen from the car it does not tremble.
    #[test]
    fn every_camera_glides_with_the_car() {
        for drive in [Drive::Straight, Drive::Circle, Drive::Backwards] {
            let w = watched(drive, 400);
            for camera in CarCamera::ALL {
                let choice = &with(camera);
                let mut c = chase();
                let mut seen = |t: f64, smooth: bool| {
                    let s = c.view(&w, choice, t, smooth).expect("records");
                    let i = t.floor() as usize;
                    let at =
                        |i: usize| w.ghost().records()[i].position().map(|x| x as f32 / 4096.0);
                    let share = if smooth { t.fract() as f32 } else { 0.0 };
                    let car = lerp(at(i), at(i + 1), share);
                    (sub(s.view.eye, car), sub(s.view.look, car), s.view.up)
                };
                for i in 60..390 {
                    let t = f64::from(i);
                    let (a, b) = (seen(t, true), seen(t + 1.0, true));
                    for share in [0.25, 0.5, 0.75] {
                        let now = seen(t + share, true);
                        let s = share as f32;
                        for (now, a, b) in [(now.0, a.0, b.0), (now.1, a.1, b.1), (now.2, a.2, b.2)]
                        {
                            assert!(near(now, lerp(a, b, s), 2e-4), "{camera:?} {t} {share}");
                        }
                        // Without gliding both wait.
                        assert_eq!(seen(t + share, false), seen(t, false));
                    }
                }
            }
        }
    }

    #[test]
    fn another_ghost_is_another_camera() {
        let (gold, silver) = (watched(Drive::Circle, 400), watched(Drive::Straight, 400));
        let choice = &CameraChoice::default();
        let mut c = chase();
        c.view(&gold, choice, 200.0, false);
        let after = c.view(&silver, choice, 200.0, false);
        assert_eq!(after, chase().view(&silver, choice, 200.0, false));
    }

    /// A run that was changed behind this place costs nothing; one that was changed before it is followed anew.
    #[test]
    fn a_changed_run_is_followed_from_where_it_changed() {
        let choice = &CameraChoice::default();
        let (long, short) = (watched(Drive::Circle, 900), watched(Drive::Circle, 700));
        assert_eq!(long.in_common(&short), 750, "with the 50 behind the finish");
        let mut c = chase();
        c.view(&long, choice, 800.0, false);
        assert_eq!(c.notes.len(), 7);
        let there = c.view(&short, choice, 740.0, false);
        assert_eq!(c.notes.len(), 6, "what is the same is kept");
        assert_eq!(there, chase().view(&short, choice, 740.0, false));
    }

    #[test]
    fn it_swings_round_a_car_that_reverses_unless_it_is_told_not_to() {
        let w = watched(Drive::Backwards, 400);
        let mut choice = CameraChoice::default();
        let mut c = chase();
        let mut is_behind = |choice: &CameraChoice, t: f64| {
            let v = c.view(&w, choice, t, false).expect("records").view;
            let car: Frame = w.ghost().records()[t as usize].matrix().into();
            let eye = v.eye.map(|x| (x * 4096.0) as i32);
            whole_dot(whole_sub(car.position, eye), car.forward) > 0
        };
        assert!(is_behind(&choice, 30.0));
        assert!(!is_behind(&choice, 300.0), "it looks at the front");
        choice.watching.reversing = false;
        assert!(is_behind(&choice, 300.0));
    }

    /// What the game does only while somebody drives can be had for a ghost, too, as far as its wheels are known.
    #[test]
    fn a_ghost_can_have_what_a_driver_has() {
        let mut w = watched(Drive::Straight, 400);
        let ghost = w.ghost();
        let moments = (0..ghost.records().len()).map(|i| {
            let mut m = Moment::of_record(ghost, i as i64, None);
            m.on_loop = (100..160).contains(&i);
            m.boost = i == 200;
            m
        });
        let moments: Vec<Moment> = moments.collect();
        let car = tmds_core::pieces::Environment::Stadium;
        let motion = Motion {
            car,
            worth: crate::heard::Worth::WorkedOut,
            start: Frame::LEVEL,
            first: 0,
            looks: crate::Looks::of(car, &moments),
            moments,
        };
        w.motion = Some(Arc::new(motion));
        let game = CameraChoice::default();
        let mut all = game;
        all.watching = Habits::DRIVING;
        let at =
            |choice: &CameraChoice, t: f64| chase().view(&w, choice, t, false).expect("records");
        // The game's replay knows nothing of it.
        for t in [90.0, 150.0, 210.0, 440.0] {
            assert!(!at(&game, t).on_board);
            assert_eq!(at(&game, t).fov_y, at(&game, 0.0).fov_y, "{t}");
        }
        assert_eq!(at(&all, 90.0), at(&game, 90.0));
        // On the way on board it is still known what the camera behind the car sees, for whoever has turned that one.
        let half = at(&all, 115.0);
        assert!(half.share > 0.2 && half.share < 0.8 && half.behind != half.view);
        assert_eq!(half.behind, at(&game, 115.0).view);
        assert!(at(&all, 150.0).on_board && !at(&all, 260.0).on_board);
        assert!(at(&all, 210.0).fov_y > at(&game, 0.0).fov_y + 0.05);
        // It stays at the finish, and then draws back while the car drives on.
        let (end, later) = (at(&all, 401.0), at(&all, 440.0));
        let ahead = sub(end.view.look, end.view.eye);
        assert!(length(sub(later.view.eye, end.view.eye)) < 4.3);
        assert!(dot(sub(later.view.eye, end.view.eye), ahead) < -1.0);
        assert!((later.fov_y - 55f32.to_radians()).abs() < 0.05, "{later:?}");
        // The physics lab goes on with the car, and is on board of nothing.
        let lab = all.in_the_lab();
        assert!(!at(&lab, 150.0).on_board && at(&lab, 150.0).share == 0.0);
        let with_it = at(&lab, 440.0).view.eye;
        assert!(length(sub(with_it, later.view.eye)) > 10.0);
        let followed = at(&game, 440.0).view.eye;
        assert!(length(sub(followed, later.view.eye)) > 10.0);
    }

    #[test]
    #[ignore = "prints times, checks nothing"]
    fn times() {
        let w = watched(Drive::Circle, 18_000);
        let choice = &CameraChoice::default();
        let mut c = chase();
        for (what, t) in [
            ("to the end of five minutes", 17_999.0),
            ("back to the middle", 9_050.0),
            ("the same", 9_050.0),
            ("the next", 9_051.0),
        ] {
            let start = std::time::Instant::now();
            c.view(&w, choice, t, true);
            println!(">> {what}: {:?}", start.elapsed());
        }
        println!(">> all cameras of a step: {} bytes", size_of::<Rig>());
    }

    /// The medals are of the same track, so the followed one is told apart by itself and not by its name.
    #[test]
    fn the_session_knows_who_is_watched() {
        let mut s = crate::Session::default();
        s.open_race(Some(crate::made_up::race()));
        let gold = s.state().watched(Medal::Gold.into()).expect("there");
        assert!(gold.motion.is_none() && gold.finish() == Some(301));
        assert!(s.state().watched(GhostKey::Number(9)).is_none());
    }
}
