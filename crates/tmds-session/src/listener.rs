//! Where the game listens from: its own camera while you drive, in the game's whole numbers (`docs/formats/race-sound.md` 5).
//!
//! It is the chase camera of [`crate::Chase`] with what only a driven car has: it hardly turns in the air, rises on long jumps, goes on
//! board in loops, and stays behind at the finish. The picture may be seen from anywhere else; then that is where the ears are.

use tmds_core::lua::{self, Value};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{CAMERAS_PATH, Chase1Params, env_short, fx};
use tmds_core::vfs::Vfs;
use tmds_sim::math::{
    ONE, Vec3, add, cross, div, dot, dot_wide, length, mul, neg, scale, sub, unit,
};
use tmds_sim::{Frame, PutBack};

use crate::heard::Moment;

/// A step of the race clock.
const TICK: i32 = 0x44;

/// The camera on the car's bumper, which films loops (`CarMountedCamera`, kind 3), fx32 raw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bumper {
    /// Where it is and what it looks at, in the car's axes.
    pub at: Vec3,
    pub target: Vec3,
    pub up_damp: i32,
}

/// The two cameras of a kind of car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraParams {
    pub chase: Chase1Params,
    pub bumper: Bumper,
}

impl Default for CameraParams {
    /// What the game has without `config/cameras`.
    fn default() -> Self {
        Self {
            chase: Chase1Params::default(),
            bumper: Bumper {
                at: [0, 0, 0x259A],
                target: [0, 0, 0x2800],
                up_damp: 0,
            },
        }
    }
}

impl CameraParams {
    /// From `config/cameras`. `chase` is known already ([`tmds_core::tracks::TrackLibrary::chase1_params`]).
    ///
    /// # Errors
    /// The script is missing or has other values than the game reads.
    pub fn from_vfs(vfs: &Vfs<'_>, chase: Chase1Params, car: Environment) -> Result<Self, String> {
        let bytes = vfs.read_path(CAMERAS_PATH).map_err(|e| e.to_string())?;
        let chunk = lua::Chunk::parse(&bytes).map_err(|e| e.to_string())?;
        let ev = lua::evaluate(&chunk).map_err(|e| e.to_string())?;
        let field = |t, name: &str| {
            ev.entries(t).find_map(|(k, v)| match k {
                Value::String(s) if ev.str(s).eq_ignore_ascii_case(name.as_bytes()) => Some(v),
                _ => None,
            })
        };
        let Some(Value::Table(all)) = ev.global(b"cameras") else {
            return Err("config/cameras has no table cameras".into());
        };
        let Some(Value::Table(own)) = field(all, env_short(car)) else {
            return Err(format!("config/cameras has nothing for {}", car.name()));
        };
        let vector = |name: &str| -> Result<Vec3, String> {
            let Some(Value::Table(t)) = field(own, name) else {
                return Err(format!("config/cameras: {name} is not a list"));
            };
            let mut out = [0; 3];
            for (i, v) in out.iter_mut().enumerate() {
                let key = Value::Number((i as i32 + 1) << 12);
                match ev.entries(t).find(|(k, _)| *k == key) {
                    Some((_, Value::Number(n))) => *v = n,
                    _ => return Err(format!("config/cameras: {name} is not three numbers")),
                }
            }
            Ok(out)
        };
        let up_damp = match field(own, "BumperCamUpDamp") {
            Some(Value::Number(n)) => n,
            _ => 0,
        };
        Ok(Self {
            chase,
            bumper: Bumper {
                at: vector("BumperCamPos")?,
                target: vector("BumperCamTarget")?,
                up_damp,
            },
        })
    }
}

/// How much a camera counts, and how that changes (`CameraController`).
#[derive(Clone, Copy, Debug, Default)]
struct Weight {
    active: bool,
    now: i32,
    per_second: i32,
}

impl Weight {
    fn set(&mut self, on: bool) {
        *self = Self {
            active: on,
            now: if on { ONE } else { 0 },
            per_second: 0,
        };
    }

    fn fade(&mut self, per_second: i32) {
        self.per_second = per_second;
        self.active = true;
    }

    fn step(&mut self) {
        if self.per_second == 0 {
            return;
        }
        self.now += mul(TICK, self.per_second);
        if self.now <= 0 {
            *self = Self::default();
        } else if self.now >= ONE {
            (self.now, self.per_second) = (ONE, 0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Chase,
    Bumper,
}

/// See the module's text.
#[derive(Clone, Debug)]
pub struct GameCamera {
    params: CameraParams,
    // --- Chase1Camera ---
    forward: Option<Vec3>,
    up: Vec3,
    distance: i32,
    swing: i32,
    upside_down: i32,
    lift: i32,
    steps_in_air: i32,
    reverse_steps: i32,
    reversing: bool,
    chase: Weight,
    chase_matrix: Frame,
    // --- CarMountedCamera ---
    bumper: Weight,
    in_loop: bool,
    loop_time: i32,
    before_loop: Kind,
    main: Kind,
    /// Pulled back after the finish: how fast, and whether it still gets faster.
    pull_back: Option<PullBack>,
    matrix: Frame,
}

#[derive(Clone, Copy, Debug)]
struct PullBack {
    delay: i32,
    speed: i32,
    growing: bool,
}

/// `a / d` of `FxVec3`: times the inverse.
fn over(a: Vec3, d: i32) -> Vec3 {
    scale(a, div(ONE, d))
}

/// `mtxLookAt` and `mtxBasisFromDirection`.
fn look(at: Vec3, direction: Vec3, up: Vec3) -> Frame {
    let forward = unit(direction);
    let left = unit(cross(up, forward));
    Frame {
        left,
        up: cross(forward, left),
        forward,
        position: at,
    }
}

/// `FX_Sqrt`.
fn root(v: i32) -> i32 {
    if v <= 0 {
        return 0;
    }
    ((((v as u64) << 32).isqrt() + 0x200) >> 10) as i32
}

/// `mtxInterpolate43`.
fn between(a: &Frame, b: &Frame, t: i32) -> Frame {
    let (la, lb) = (dot(a.left, a.left), dot(b.left, b.left));
    let scaled = (ONE - la).abs() > 1 || (ONE - lb).abs() > 1;
    let size = root(la) + mul(root(lb) - root(la), t);
    let part = |a: Vec3, b: Vec3| add(scale(sub(b, a), t), a);
    let forward = unit(part(a.forward, b.forward));
    let mut up = part(a.up, b.up);
    let along = unit(forward);
    up = unit(sub(up, scale(along, dot(along, up))));
    let mut left = cross(up, forward);
    if dot(left, part(a.left, b.left)) < 0 {
        left = scale(left, -4095);
    }
    let sized = |v: Vec3| if scaled { scale(v, size) } else { v };
    Frame {
        left: sized(left),
        up: sized(up),
        forward: sized(forward),
        position: part(a.position, b.position),
    }
}

impl GameCamera {
    pub fn new(params: CameraParams) -> Self {
        let mut c = Self {
            params,
            forward: None,
            up: [0, ONE, 0],
            distance: 0,
            swing: 0,
            upside_down: 0,
            lift: 0,
            steps_in_air: 0,
            reverse_steps: 0,
            reversing: false,
            chase: Weight::default(),
            chase_matrix: Frame::LEVEL,
            bumper: Weight::default(),
            in_loop: false,
            loop_time: 0,
            before_loop: Kind::Chase,
            main: Kind::Chase,
            pull_back: None,
            matrix: Frame::LEVEL,
        };
        c.reset();
        c
    }

    /// A race begins with the car here (`raceTrackResetToStart`). The camera looks at it once before the car has settled on its
    /// wheels, and is not reset after that: its up direction keeps a trace of it for the whole race.
    pub fn start(&mut self, start: &Frame) {
        self.reset();
        self.step(start, [0; 3], false, false);
    }

    /// One update of the race later, behind this car. `start`: where a race begins.
    pub fn follow(&mut self, m: &Moment, start: &Frame) {
        match m.put_back {
            Some(PutBack::Start) => self.start(start),
            Some(PutBack::Checkpoint) => self.reset(),
            None => {}
        }
        self.step(&m.frame, m.velocity, m.in_air, m.on_loop);
        if m.finish {
            self.finish();
        }
    }

    /// The car was put back to a checkpoint.
    pub fn reset(&mut self) {
        self.forward = None;
        self.up = [0, ONE, 0];
        self.distance = self.params.chase.distance;
        self.swing = 0;
        self.upside_down = 0;
        self.lift = 0;
        self.steps_in_air = 0;
        self.reverse_steps = 0;
        self.reversing = false;
        self.chase.set(true);
        self.bumper.set(false);
        self.in_loop = false;
        self.pull_back = None;
    }

    /// The race is over: the camera stays where it is and then moves back slowly.
    pub fn finish(&mut self) {
        self.pull_back = Some(PullBack {
            delay: 0x19A,
            speed: 0,
            growing: true,
        });
    }

    /// The camera's own matrix.
    pub fn matrix(&self) -> &Frame {
        &self.matrix
    }

    /// One update of the race later. `velocity`: of the shown car. `on_loop`: a wheel is on a loop's surface.
    pub fn step(&mut self, car: &Frame, velocity: Vec3, in_air: bool, on_loop: bool) {
        // `LocalPlayer::update`.
        if on_loop && !self.in_loop {
            self.before_loop = self.main;
            self.chase.fade(-0x1800);
            self.bumper.fade(0x1800);
            self.in_loop = true;
            self.loop_time = 0x333;
        } else if self.in_loop && !on_loop {
            self.loop_time -= TICK;
            if self.loop_time < 0 {
                self.in_loop = false;
                let back = 0x20CD;
                match self.before_loop {
                    Kind::Chase => {
                        self.chase.fade(back);
                        self.bumper.fade(-back);
                    }
                    Kind::Bumper => {
                        self.bumper.fade(back);
                        if self.chase.active {
                            self.chase.fade(-back);
                        }
                    }
                }
            }
        }
        self.step_chase(car, velocity, in_air);
        self.bumper.step();
        if let Some(p) = &mut self.pull_back {
            if p.delay > 0 {
                p.delay -= TICK;
            } else {
                self.matrix.position =
                    sub(self.matrix.position, scale(self.matrix.forward, p.speed));
                p.speed += if p.growing { 0x14 } else { -4 };
                p.growing &= p.speed <= 0x148;
                p.speed = p.speed.max(0);
            }
            return;
        }
        let bumper = self.bumper.active.then(|| self.on_board(car));
        self.matrix = match (self.chase.active, bumper) {
            (true, Some(b)) => {
                let sum = self.chase.now + self.bumper.now;
                let t = if sum == 0 {
                    0
                } else {
                    div(self.bumper.now, sum)
                };
                between(&self.chase_matrix, &b, t)
            }
            (_, Some(b)) => b,
            (true, None) => self.chase_matrix,
            (false, None) => Frame::LEVEL,
        };
        self.main = if self.bumper.active && self.bumper.now > self.chase.now {
            Kind::Bumper
        } else {
            Kind::Chase
        };
    }

    /// `CarMountedCamera::update`.
    fn on_board(&self, car: &Frame) -> Frame {
        let b = &self.params.bumper;
        let mut at = car.place(b.at);
        let direction = sub(car.place(b.target), at);
        let mut up = car.up;
        if b.up_damp != 0 && !self.in_loop {
            up[1] = up[1].wrapping_add(b.up_damp);
            up = unit(up);
        }
        if self.in_loop {
            at = add(at, scale(up, 0x266));
        }
        if up[1] < 0 && at[1] < ONE {
            at[1] = ONE;
        }
        look(at, direction, up)
    }

    /// `Chase1Camera::update`.
    fn step_chase(&mut self, car: &Frame, velocity: Vec3, in_air: bool) {
        let p = self.params.chase;
        self.chase.step();
        let mut forward = match self.forward {
            Some(f) => f,
            None => {
                self.up = car.up;
                car.forward
            }
        };
        let damp = if in_air {
            p.direction_damp_in_air
        } else {
            p.direction_damp
        };
        forward = unit(add(forward, over(sub(car.forward, forward), damp)));
        if dot(forward, car.forward) < 0 {
            forward = if dot(car.left, forward) < 0 {
                neg(car.left)
            } else {
                car.left
            };
        }
        self.forward = Some(forward);
        let mut up = car.up;
        if up[1] < -0x132 && in_air {
            up = [0, ONE, 0];
            self.upside_down += 0xA4;
        } else {
            up = unit([up[0] / 2, up[1], up[2] / 2]);
            self.upside_down -= 0xF6;
        }
        self.upside_down = self.upside_down.clamp(0, 0x3000);
        self.up = unit(add(self.up, over(sub(up, self.up), p.up_damp)));
        if p.roll_damp != 0 {
            let [x, y, z] = self.up;
            let part = |v: i32| p.roll_damp.wrapping_mul(v) >> 12;
            self.up = [x + part(-x), y + part(ONE - y), z + part(-z)];
        }
        let wanted = p.distance + mul(length(velocity), 0xCD);
        let wanted = wanted.min(mul(p.distance, p.distance_multiplier));
        self.distance += mul(wanted - self.distance, 0x100);
        let forwards = dot(velocity, car.forward);
        if self.reversing && forwards > 0x266 {
            self.reversing = false;
        } else if !self.reversing && forwards < -0x28CC {
            self.reversing = true;
        }
        self.reverse_steps = if self.reversing {
            self.reverse_steps + 1
        } else {
            0
        };
        let turn = if self.reverse_steps > 60 { 0x98 } else { -0x98 };
        self.swing = (self.swing + turn).clamp(0, 0x3244);
        if self.chase.active {
            self.chase_matrix = self.behind(car, forward, in_air);
        }
        self.steps_in_air = (self.steps_in_air + if in_air { 1 } else { -1 }).clamp(0, 200);
    }

    fn behind(&mut self, car: &Frame, forward: Vec3, in_air: bool) -> Frame {
        let p = self.params.chase;
        let round = Frame::turn_about(self.up, self.swing);
        let behind = round.turn(scale(forward, -(self.distance + self.upside_down)));
        let mut at = add(car.position, add(behind, scale(self.up, p.height)));
        let ahead = round.turn(scale(forward, p.look_at_offset));
        let mut target = add(at, ahead);
        target[1] = target[1].max(0x59A);
        // As far from what it looks at as before, from another height.
        let lifted = |at: Vec3, y: i32| {
            let away = length(sub(target, at));
            let down = unit([target[0] - at[0], target[1] - y, target[2] - at[2]]);
            sub(target, scale(down, away))
        };
        if at[1] < 0xD9A {
            at = lifted(at, 0xD9A);
        }
        let is_high = in_air && self.steps_in_air > 15 && at[1] - p.height / 2 < car.position[1];
        self.lift = (self.lift + if is_high { 0x15C } else { -0x11F }).clamp(0, 0x2400);
        if self.lift != 0 {
            at = lifted(at, at[1] + self.lift);
        }
        look(at, sub(target, at), self.up)
    }
}

/// The camera of a picture as the ears: where it is, and what it looks at, in u.
pub fn seen_from(v: &crate::chase::View) -> Frame {
    let whole = |v: [f32; 3]| v.map(|c| (f64::from(c) * 4096.0).round() as i32);
    let ahead: [f32; 3] = std::array::from_fn(|i| v.look[i] - v.eye[i]);
    look(whole(v.eye), whole(ahead), whole(v.up))
}

/// `FX_Atan2Idx`: an angle in 65 536ths of a turn.
fn atan2_index(y: i32, x: i32) -> i32 {
    // The table's entry for a / b, which is at most 1: 129 of them, rounded.
    let small = |a: i32, b: i32| {
        let ratio = f64::from(div(a, b) >> 5) / 128.0;
        (ratio.atan() * 32768.0 / std::f64::consts::PI).round() as i32
    };
    let (ay, ax) = (y.wrapping_abs(), x.wrapping_abs());
    // From the x axis, within the first quarter.
    let first = match (ay, ax) {
        (0, _) => 0,
        (_, 0) => 0x4000,
        _ if ax == ay => 0x2000,
        _ if ax > ay => small(ay, ax),
        _ => 0x4000 - small(ax, ay),
    };
    let half = if x < 0 { 0x8000 - first } else { first };
    (if y < 0 { -half } else { half }) & 0xFFFF
}

/// A place as heard: how far it is, in whole u, and how far to the side, -127 (left) to 127.
pub(crate) fn heard_from(camera: &Frame, at: Vec3) -> (i32, i32) {
    // `WorldSounds::setListenerFromCamera` and `MTX_MultVec43`: both sums are cut, each by itself.
    let from = camera.position.map(i32::wrapping_neg);
    let part = |axis: Vec3| {
        ((dot_wide(at, axis) >> 12) as i32).wrapping_add((dot_wide(from, axis) >> 12) as i32)
    };
    let p = [part(camera.left), part(camera.up), part(camera.forward)];
    let side = fx::sin_cos_idx(atan2_index(p[2].wrapping_abs(), p[0].wrapping_neg()))
        .map_or(0, |(_, cos)| (cos * 127) >> 12);
    (length(p) >> 12, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_are_the_games() {
        for (y, x, want) in [
            (0, 5, 0),
            (5, 5, 0x2000),
            (5, 0, 0x4000),
            (5, -5, 0x6000),
            (0, -5, 0x8000),
            (-5, -5, 0xA000),
            (-5, 0, 0xC000),
            (0, 0, 0),
        ] {
            assert_eq!(atan2_index(y, x), want, "{y} {x}");
        }
        // 30 degrees, as near as steps of 1/128 allow.
        assert!((atan2_index(4096, 7094) - 5461).abs() < 60);
    }

    #[test]
    fn a_place_is_heard_on_its_side() {
        let camera = Frame {
            position: [10 << 12, 0, 0],
            ..Frame::LEVEL
        };
        let at = |x: i32, z: i32| heard_from(&camera, [x << 12, 0, z << 12]);
        assert_eq!(at(10, 7), (7, 0));
        // +x is to the left of somebody who looks towards +z.
        assert_eq!(at(20, 0), (10, -127));
        assert_eq!(at(0, 0), (10, 127));
        assert_eq!(at(10, -3), (3, 0), "behind is like in front");
    }

    #[test]
    fn at_rest_it_is_the_cores_start_camera() {
        use tmds_core::tracks::{Mtx43, chase1_at_rest};
        let car = Frame {
            position: [40_000, 9000, -70_000],
            ..Frame::LEVEL
        };
        let params = CameraParams::default();
        let mut c = GameCamera::new(params);
        c.step(&car, [0; 3], false, false);
        let core = chase1_at_rest(&params.chase, &Mtx43::from(car)).expect("a camera");
        assert_eq!(Mtx43::from(*c.matrix()), core.matrix);
    }
}
