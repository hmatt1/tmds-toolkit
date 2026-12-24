//! The game's cameras of a race, in its whole numbers (`docs/formats/cameras.md`): near and far behind the car and on its bumper, and what the
//! game does by itself in loops and jumps, on boost pads, at the finish and when the car reverses.
//!
//! [`Rig`] is led by one step of the race at a time. It is copied to go back, and it follows the car for all three cameras at once: which one is
//! looked through is only asked for the picture ([`Rig::view`]), so changing the camera needs no step.

use serde::{Deserialize, Serialize};
use tmds_core::lua::{self, Value};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{CAMERAS_PATH, Chase1Params, env_short};
use tmds_core::vfs::Vfs;
use tmds_sim::Frame;
use tmds_sim::math::{ONE, Vec3, add, cross, div, dot, length, mul, neg, scale, sub, unit};

use crate::chase::View;
use crate::heard::Moment;

/// A step of the race clock.
const TICK: i32 = 0x44;
/// Neither the eye behind a car nor what it looks at goes lower.
const LOWEST_EYE: i32 = 0xD9A;
const LOWEST_LOOK: i32 = 0x59A;
/// Half round the car.
const HALF_ROUND: i32 = 0x3244;
/// The field of view of the camera at the finish.
const FINISH_FOV: i32 = 55 << 12;

/// Which camera goes with the car.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CarCamera {
    /// Behind it, the game's usual one.
    #[default]
    Near,
    Bumper,
    /// Farther behind it.
    Far,
}

impl CarCamera {
    /// In the order in which the game goes through them.
    pub const ALL: [Self; 3] = [Self::Near, Self::Bumper, Self::Far];

    pub fn next(self) -> Self {
        match self {
            Self::Near => Self::Bumper,
            Self::Bumper => Self::Far,
            Self::Far => Self::Near,
        }
    }

    /// The same in the physics lab, where nobody looks from the bumper ([`CameraChoice::in_the_lab`]): it would seem to do nothing.
    pub fn next_in_the_lab(self) -> Self {
        match self.next() {
            Self::Bumper => Self::Far,
            other => other,
        }
    }
}

/// What the camera does by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Habits {
    /// Goes on board in loops.
    pub loops: bool,
    /// Keeps its direction in jumps, and rises in long ones.
    pub jumps: bool,
    /// The view gets wider on boost pads.
    pub boosts: bool,
    /// Stops at the finish and draws back.
    pub finish: bool,
    /// Swings round a car that reverses.
    pub reversing: bool,
}

impl Habits {
    /// As in the game while you drive.
    pub const DRIVING: Self = Self {
        loops: true,
        jumps: true,
        boosts: true,
        finish: true,
        reversing: true,
    };
    /// As in the game's replay, where the car is only a recording.
    pub const WATCHING: Self = Self {
        loops: false,
        jumps: false,
        boosts: false,
        finish: false,
        reversing: true,
    };

    /// For the physics lab, whose arrows are at the car: the camera never goes on board, nor does it stay behind at the finish.
    #[must_use]
    pub fn in_the_lab(self) -> Self {
        Self {
            loops: false,
            finish: false,
            ..self
        }
    }

    /// Whether one of them needs to know what the wheels stand on.
    pub fn need_the_ground(&self) -> bool {
        self.loops || self.jumps || self.boosts
    }
}

/// The person's choice, whatever is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct CameraChoice {
    pub camera: CarCamera,
    pub driving: Habits,
    pub watching: Habits,
}

impl Default for CameraChoice {
    fn default() -> Self {
        Self {
            camera: CarCamera::Near,
            driving: Habits::DRIVING,
            watching: Habits::WATCHING,
        }
    }
}

impl CameraChoice {
    /// The same for the physics lab: near or far, and always at the car ([`Habits::in_the_lab`]).
    #[must_use]
    pub fn in_the_lab(self) -> Self {
        Self {
            camera: match self.camera {
                CarCamera::Bumper => CarCamera::Near,
                other => other,
            },
            driving: self.driving.in_the_lab(),
            watching: self.watching.in_the_lab(),
        }
    }
}

/// The camera on the car's bumper (`CarMountedCamera`), fx32 raw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bumper {
    /// Where it is and what it looks at, in the car's axes.
    pub at: Vec3,
    pub target: Vec3,
    pub up_damp: i32,
    pub fov: i32,
}

/// The far camera's numbers (`Chase2Camera`), fx32 raw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Far {
    pub height: i32,
    pub distance: i32,
    pub fov: i32,
    pub direction_damp: i32,
    pub direction_damp_in_air: i32,
    pub distance_multiplier: i32,
    pub look_at_offset: i32,
}

/// The numbers of all cameras of a kind of car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cameras {
    pub near: Chase1Params,
    pub far: Far,
    pub bumper: Bumper,
}

impl From<Chase1Params> for Cameras {
    /// The others as the game has them without `config/cameras`.
    fn from(near: Chase1Params) -> Self {
        let p = Chase1Params::default();
        Self {
            near,
            far: Far {
                height: p.height,
                distance: p.distance,
                fov: p.fov,
                direction_damp: p.direction_damp,
                direction_damp_in_air: p.direction_damp_in_air,
                distance_multiplier: p.distance_multiplier,
                look_at_offset: p.look_at_offset,
            },
            bumper: Bumper {
                at: [0, 0, 0x259A],
                target: [0, 0, 0x2800],
                up_damp: 0,
                fov: FINISH_FOV,
            },
        }
    }
}

impl Cameras {
    /// From `config/cameras`. `near` is known already.
    ///
    /// # Errors
    /// The script is missing or has other values than the game reads.
    pub fn from_vfs(vfs: &Vfs<'_>, near: Chase1Params, car: Environment) -> Result<Self, String> {
        let bytes = vfs.read_path(CAMERAS_PATH).map_err(|e| e.to_string())?;
        let chunk = lua::Chunk::parse(&bytes).map_err(|e| e.to_string())?;
        let ev = lua::evaluate(&chunk).map_err(|e| e.to_string())?;
        let field = |t, name: &str| {
            ev.entries(t).find_map(|(k, v)| match k {
                Value::String(s) if ev.str(s).eq_ignore_ascii_case(name.as_bytes()) => Some(v),
                _ => None,
            })
        };
        let own = match ev.global(b"cameras") {
            Some(Value::Table(all)) => field(all, env_short(car)),
            _ => None,
        };
        let Some(Value::Table(own)) = own else {
            return Err(format!("config/cameras has nothing for {}", car.name()));
        };
        let number = |name: &str| match field(own, name) {
            Some(Value::Number(n)) => Ok(n),
            None | Some(Value::Nil) => Ok(0),
            Some(_) => Err(format!("config/cameras: {name} is not a number")),
        };
        let vector = |name: &str| {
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
        Ok(Self {
            near,
            far: Far {
                height: number("Chase2Height")?,
                distance: number("Chase2Distance")?,
                fov: number("Chase2FOV")?,
                direction_damp: number("Chase2DirectionDamp")?,
                direction_damp_in_air: number("Chase2DirectionDampInAir")?,
                distance_multiplier: number("Chase2DistanceMultiplier")?,
                look_at_offset: number("Chase2LookAtOffset")?,
            },
            bumper: Bumper {
                at: vector("BumperCamPos")?,
                target: vector("BumperCamTarget")?,
                up_damp: number("BumperCamUpDamp")?,
                fov: number("BumperCamFOV")?,
            },
        })
    }
}

/// The cameras behind a car that is driven, and what they do by themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Following {
    pub cameras: Cameras,
    pub habits: Habits,
}

/// What a step of the race tells the cameras.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Met {
    pub car: Frame,
    /// How it moved in this step, u/s x 4096.
    pub velocity: Vec3,
    pub in_air: bool,
    /// A wheel is on a loop's surface.
    pub on_loop: bool,
    /// It gets onto a boost pad.
    pub boost: bool,
}

impl Met {
    /// A car on the road, of which nothing else is known.
    pub fn on_the_road(car: Frame, velocity: Vec3) -> Self {
        Self {
            car,
            velocity,
            in_air: false,
            on_loop: false,
            boost: false,
        }
    }
}

/// A camera's own matrix: `left`, `up`, `forward` and its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub matrix: Frame,
    /// What it looks at.
    pub target: Vec3,
    /// Up before it was put at right angles.
    pub up: Vec3,
    pub fov: i32,
    /// How much the bumper's camera counts in it: 0 to 4096.
    pub share: i32,
    /// It is on the bumper: the own car is not drawn.
    pub on_board: bool,
}

/// What a picture needs of a camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub view: View,
    /// The same without what of it is on board, for whoever turns it round the car.
    pub behind: View,
    /// Where the car is that it goes with, in u: at the finish it stays there.
    pub car: [f32; 3],
    /// How much of the view is on board, from 0 to 1.
    pub share: f32,
    /// Vertical field of view of the DS screen, in radians.
    pub fov_y: f32,
    /// It is on the bumper: the own car is not drawn.
    pub on_board: bool,
}

impl Seen {
    /// `t` of the way to another one.
    pub(crate) fn towards(&self, to: &Self, t: f32) -> Self {
        Self {
            view: self.view.towards(&to.view, t),
            behind: self.behind.towards(&to.behind, t),
            car: std::array::from_fn(|k| self.car[k] + (to.car[k] - self.car[k]) * t),
            share: self.share + (to.share - self.share) * t,
            fov_y: self.fov_y + (to.fov_y - self.fov_y) * t,
            on_board: if t < 0.5 { self.on_board } else { to.on_board },
        }
    }
}

/// All cameras of one car, after a step. See the module's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rig {
    car: Frame,
    /// Nothing has been followed yet.
    is_new: bool,
    // --- near ---
    forward: Vec3,
    up: Vec3,
    distance: i32,
    upside_down: i32,
    rise: i32,
    // --- far ---
    far_forward: Vec3,
    far_distance: i32,
    // --- both ---
    swing: i32,
    steps_in_air: i32,
    reverse_steps: i32,
    reversing: bool,
    // --- loops ---
    in_loop: bool,
    loop_time: i32,
    /// How much the bumper camera of a loop counts, and how that changes in a second.
    on_board: i32,
    fades: i32,
    // --- boost pads ---
    wider: i32,
    widens: bool,
    /// Steps since the finish, from which on nothing is followed.
    finished: Option<u16>,
}

/// `a / d` of the game's vectors: times the inverse.
fn over(a: Vec3, d: i32) -> Vec3 {
    scale(a, div(ONE, d))
}

/// Follows the way the car faces.
fn follow(forward: Vec3, car: &Frame, damp: i32) -> Vec3 {
    let forward = unit(add(forward, over(sub(car.forward, forward), damp)));
    if dot(forward, car.forward) >= 0 {
        forward
    } else if dot(car.left, forward) < 0 {
        neg(car.left)
    } else {
        car.left
    }
}

/// A sixteenth of the way to the distance for this speed.
fn nearer(now: i32, distance: i32, most: i32, by_speed: i32) -> i32 {
    let wanted = (distance + by_speed).min(mul(distance, most));
    now + mul(wanted - now, 0x100)
}

/// As far from what it looks at as before, from another height.
fn lifted(at: Vec3, target: Vec3, y: i32) -> Vec3 {
    let away = length(sub(target, at));
    let down = unit([target[0] - at[0], target[1] - y, target[2] - at[2]]);
    sub(target, scale(down, away))
}

/// An eye that is not in the road, and what it looks at.
fn above_the_road(at: Vec3, ahead: Vec3) -> (Vec3, Vec3) {
    let mut target = add(at, ahead);
    target[1] = target[1].max(LOWEST_LOOK);
    let is_low = at[1] < LOWEST_EYE;
    let at = if is_low {
        lifted(at, target, LOWEST_EYE)
    } else {
        at
    };
    (at, target)
}

/// `mtxBasisFromDirection`.
pub(crate) fn look(at: Vec3, direction: Vec3, up: Vec3) -> Frame {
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

/// `mtxInterpolate43`: `t` of the way from one camera to another.
fn between(a: &Frame, b: &Frame, t: i32) -> Frame {
    let (la, lb) = (dot(a.left, a.left), dot(b.left, b.left));
    let is_scaled = (ONE - la).abs() > 1 || (ONE - lb).abs() > 1;
    let size = root(la) + mul(root(lb) - root(la), t);
    let part = |a: Vec3, b: Vec3| add(scale(sub(b, a), t), a);
    let forward = unit(part(a.forward, b.forward));
    let up = part(a.up, b.up);
    let along = unit(forward);
    let up = unit(sub(up, scale(along, dot(along, up))));
    let mut left = cross(up, forward);
    if dot(left, part(a.left, b.left)) < 0 {
        left = scale(left, -4095);
    }
    let sized = |v: Vec3| if is_scaled { scale(v, size) } else { v };
    Frame {
        left: sized(left),
        up: sized(up),
        forward: sized(forward),
        position: part(a.position, b.position),
    }
}

impl Rig {
    /// Before a car is there: the next step finds it right in front.
    pub fn new(p: &Cameras) -> Self {
        Self {
            car: Frame::LEVEL,
            is_new: true,
            forward: [0, 0, ONE],
            up: [0, ONE, 0],
            distance: p.near.distance,
            upside_down: 0,
            rise: 0,
            far_forward: [0, 0, ONE],
            far_distance: p.far.distance,
            swing: 0,
            steps_in_air: 0,
            reverse_steps: 0,
            reversing: false,
            in_loop: false,
            loop_time: 0,
            on_board: 0,
            fades: 0,
            wider: 0,
            widens: false,
            finished: None,
        }
    }

    /// Anew behind a car that waits or was put back.
    pub fn behind(p: &Cameras, h: &Habits, car: Frame) -> Self {
        Self::new(p).led(p, h, &Met::on_the_road(car, [0; 3]))
    }

    /// One step later.
    #[must_use]
    pub fn led(mut self, p: &Cameras, h: &Habits, m: &Met) -> Self {
        self.widen(h.boosts && m.boost);
        if let Some(steps) = &mut self.finished {
            *steps = steps.saturating_add(1);
            return self;
        }
        self.lead_loop(h.loops && m.on_loop);
        let in_air = h.jumps && m.in_air;
        let car = &m.car;
        self.car = *car;
        if std::mem::take(&mut self.is_new) {
            (self.forward, self.up, self.far_forward) = (car.forward, car.up, car.forward);
        }
        self.lead_near(&p.near, m, in_air);
        let far = &p.far;
        let damp = if in_air {
            far.direction_damp_in_air
        } else {
            far.direction_damp
        };
        let speed = length(m.velocity);
        self.far_forward = follow(self.far_forward, car, damp);
        let by_speed = mul(speed, 0x19A);
        self.far_distance = nearer(
            self.far_distance,
            far.distance,
            far.distance_multiplier,
            by_speed,
        );
        self.swing_round(h.reversing, dot(m.velocity, car.forward));
        // Where its eye is, is only worked out while the picture is not wholly on board.
        if self.on_board < ONE {
            self.lead_rise(&p.near, in_air);
        }
        self.steps_in_air = (self.steps_in_air + if in_air { 1 } else { -1 }).clamp(0, 200);
        self
    }

    /// One step later, with everything that a moment of a race tells: also that the car was put back, and that it has finished.
    #[must_use]
    pub fn after(self, p: &Cameras, h: &Habits, m: &Moment) -> Self {
        let before = if m.put_back.is_some() {
            Self::new(p)
        } else {
            self
        };
        let mut rig = before.led(
            p,
            h,
            &Met {
                car: m.frame,
                velocity: m.velocity,
                in_air: m.in_air,
                on_loop: m.on_loop,
                boost: m.boost,
            },
        );
        if m.finish && h.finish {
            rig.finish();
        }
        rig
    }

    /// Whether SELECT does something: not from the beginning of a loop until the picture is behind the car again, nor after the finish.
    pub fn can_change(&self) -> bool {
        !self.in_loop && self.on_board == 0 && self.finished.is_none()
    }

    /// The race ended with this step.
    pub fn finish(&mut self) {
        self.finished = Some(0);
    }

    fn widen(&mut self, boost: bool) {
        self.widens |= boost;
        if self.widens {
            self.wider += 0xA66;
            self.widens = self.wider <= 0x9000;
        }
        self.wider = (self.wider - 0x10A).max(0);
    }

    /// `LocalPlayer::update` and `CameraController::update`.
    fn lead_loop(&mut self, on_loop: bool) {
        if on_loop && !self.in_loop {
            (self.in_loop, self.loop_time, self.fades) = (true, 0x333, 0x1800);
        } else if self.in_loop && !on_loop {
            self.loop_time -= TICK;
            if self.loop_time < 0 {
                (self.in_loop, self.fades) = (false, -0x20CD);
            }
        }
        if self.fades != 0 {
            self.on_board = (self.on_board + mul(TICK, self.fades)).clamp(0, ONE);
            if self.on_board == 0 || self.on_board == ONE {
                self.fades = 0;
            }
        }
    }

    fn lead_near(&mut self, p: &Chase1Params, m: &Met, in_air: bool) {
        let car = &m.car;
        let damp = if in_air {
            p.direction_damp_in_air
        } else {
            p.direction_damp
        };
        self.forward = follow(self.forward, car, damp);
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
        let by_speed = mul(length(m.velocity), 0xCD);
        self.distance = nearer(self.distance, p.distance, p.distance_multiplier, by_speed);
    }

    fn swing_round(&mut self, may: bool, forwards: i32) {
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
        let turn = if may && self.reverse_steps > 60 {
            0x98
        } else {
            -0x98
        };
        self.swing = (self.swing + turn).clamp(0, HALF_ROUND);
    }

    fn lead_rise(&mut self, p: &Chase1Params, in_air: bool) {
        let is_long = in_air && self.steps_in_air > 15;
        let is_below = || self.near(p).0[1] - p.height / 2 < self.car.position[1];
        let by = if is_long && is_below() { 0x15C } else { -0x11F };
        self.rise = (self.rise + by).clamp(0, 0x2400);
    }

    /// The near camera's eye before it rises, and what it looks at.
    fn near(&self, p: &Chase1Params) -> (Vec3, Vec3) {
        let round = Frame::turn_about(self.up, self.swing);
        let away = -(self.distance + self.upside_down);
        let behind = round.turn(scale(self.forward, away));
        let at = add(self.car.position, add(behind, scale(self.up, p.height)));
        above_the_road(at, round.turn(scale(self.forward, p.look_at_offset)))
    }

    fn near_shot(&self, p: &Chase1Params) -> Shot {
        let (mut at, target) = self.near(p);
        if self.rise != 0 {
            at = lifted(at, target, at[1] + self.rise);
        }
        Shot {
            matrix: look(at, sub(target, at), self.up),
            target,
            up: self.up,
            fov: p.fov,
            share: 0,
            on_board: false,
        }
    }

    fn far_shot(&self, p: &Far) -> Shot {
        let up = [0, ONE, 0];
        let round = Frame::turn_about(up, self.swing);
        let behind = round.turn(scale(self.far_forward, -self.far_distance));
        let at = add(self.car.position, add(behind, [0, p.height, 0]));
        let ahead = round.turn(scale(self.far_forward, p.look_at_offset));
        let (at, target) = above_the_road(at, ahead);
        Shot {
            matrix: look(at, sub(target, at), up),
            target,
            up,
            fov: p.fov,
            share: 0,
            on_board: false,
        }
    }

    fn bumper_shot(&self, p: &Cameras) -> Shot {
        let b = &p.bumper;
        let mut at = self.car.place(b.at);
        let direction = sub(self.car.place(b.target), at);
        let mut up = self.car.up;
        if self.in_loop {
            at = add(at, scale(up, 0x266));
        } else if b.up_damp != 0 {
            up[1] = up[1].wrapping_add(b.up_damp);
            up = unit(up);
        }
        if up[1] < 0 && at[1] < ONE {
            at[1] = ONE;
        }
        Shot {
            matrix: look(at, direction, up),
            target: add(at, direction),
            up,
            fov: p.bumper.fov,
            share: ONE,
            on_board: true,
        }
    }

    /// What this camera shows, in the game's numbers.
    pub fn shot(&self, p: &Cameras, camera: CarCamera) -> Shot {
        let mut s = match camera {
            CarCamera::Bumper => self.bumper_shot(p),
            _ if self.on_board == ONE => self.bumper_shot(p),
            CarCamera::Near => self.near_shot(&p.near),
            CarCamera::Far => self.far_shot(&p.far),
        };
        if !s.on_board && self.on_board > 0 {
            let (b, t) = (self.bumper_shot(p), self.on_board);
            let matrix = between(&s.matrix, &b.matrix, t);
            s = Shot {
                matrix,
                target: add(matrix.position, scale(matrix.forward, 4 * ONE)),
                up: matrix.up,
                fov: mul(s.fov, ONE - t) + mul(b.fov, t),
                share: t,
                on_board: t > ONE / 2,
            };
        }
        if let Some(steps) = self.finished.filter(|steps| *steps > 0) {
            let back = pulled_back(s.matrix.forward, steps);
            s.matrix.position = sub(s.matrix.position, back);
            s.target = sub(s.target, back);
            (s.fov, s.on_board) = (FINISH_FOV, false);
        }
        s.fov += self.wider;
        s
    }

    /// The same for a picture.
    pub fn seen(&self, p: &Cameras, camera: CarCamera) -> Seen {
        let s = self.shot(p, camera);
        let f = |v: Vec3| v.map(|c| c as f32 / ONE as f32);
        let view = |s: &Shot| View {
            eye: f(s.matrix.position),
            look: f(s.target),
            up: f(s.up),
        };
        let behind = match camera {
            CarCamera::Near if s.share > 0 => view(&self.near_shot(&p.near)),
            CarCamera::Far if s.share > 0 => view(&self.far_shot(&p.far)),
            _ => view(&s),
        };
        Seen {
            view: view(&s),
            behind,
            car: f(self.car.position),
            share: s.share as f32 / ONE as f32,
            fov_y: (s.fov as f32 / ONE as f32).to_radians(),
            on_board: s.on_board,
        }
    }
}

/// The cameras of a car that is driven, after a step: as the driver has them, and as the physics lab does. Both are led all the time, so that the lab can be
/// opened and closed in any moment, in the middle of a loop as well, and changes nothing of the driver's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rigs {
    own: Rig,
    lab: Rig,
}

impl Rigs {
    pub fn new(p: &Cameras) -> Self {
        let rig = Rig::new(p);
        Self { own: rig, lab: rig }
    }

    pub fn behind(f: &Following, car: Frame) -> Self {
        Self {
            own: Rig::behind(&f.cameras, &f.habits, car),
            lab: Rig::behind(&f.cameras, &f.habits.in_the_lab(), car),
        }
    }

    #[must_use]
    pub fn led(self, f: &Following, m: &Met) -> Self {
        Self {
            own: self.own.led(&f.cameras, &f.habits, m),
            lab: self.lab.led(&f.cameras, &f.habits.in_the_lab(), m),
        }
    }

    pub fn finish(&mut self) {
        self.own.finish();
    }

    pub fn of(&self, in_the_lab: bool) -> &Rig {
        if in_the_lab { &self.lab } else { &self.own }
    }
}

/// How far `PullBackCamera` has gone back so many steps after the finish.
fn pulled_back(forward: Vec3, steps: u16) -> Vec3 {
    let (mut wait, mut speed, mut grows) = (0x19A, 0, true);
    let mut back = [0; 3];
    for _ in 0..steps {
        if wait > 0 {
            wait -= TICK;
            continue;
        }
        back = add(back, scale(forward, speed));
        speed += if grows { 0x14 } else { -4 };
        grows &= speed <= 0x148;
        if speed <= 0 {
            break;
        }
    }
    back
}

#[cfg(test)]
mod game_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A car on a hilly circle that is upside down, in the air, on loops and on boost pads now and then.
    fn drive(steps: i32) -> impl Iterator<Item = Met> {
        let mut before = None;
        (0..steps).map(move |i| {
            let a = f64::from(i) / 90.0;
            let f = |v: f64| (v * 4096.0).round() as i32;
            let position = [
                300.0 + 60.0 * a.cos(),
                6.0 + 5.0 * (a * 3.0).sin(),
                300.0 + 60.0 * a.sin(),
            ]
            .map(f);
            let roll = if i % 700 > 600 {
                a * 9.0
            } else {
                0.2 * a.sin()
            };
            let forward = unit([f(-a.sin()), f(0.2 * (a * 3.0).cos()), f(a.cos())]);
            let left = unit(cross([0, ONE, 0], forward));
            let level = Frame {
                left,
                up: cross(forward, left),
                forward,
                position,
            };
            let car = level.turned_by(&Frame::turn_about(forward, f(roll).rem_euclid(0x6488)));
            let from = before.replace(position).unwrap_or(position);
            Met {
                car,
                velocity: scale(sub(position, from), tmds_core::ghosts::REFRESH_RATE),
                in_air: i % 700 > 590,
                on_loop: (300..380).contains(&(i % 900)),
                boost: i % 400 == 50,
            }
        })
    }

    /// Each habit alone, against a camera without any.
    #[test]
    fn a_habit_that_is_switched_off_does_nothing() {
        const NONE: Habits = Habits {
            loops: false,
            jumps: false,
            boosts: false,
            finish: false,
            reversing: false,
        };
        let p = Cameras::from(Chase1Params::default());
        let run = |h: Habits, m: &dyn Fn(&mut Met)| {
            let mut rig = Rig::new(&p);
            for mut met in drive(800) {
                (met.in_air, met.on_loop, met.boost) = (false, false, false);
                m(&mut met);
                rig = rig.led(&p, &h, &met);
            }
            CarCamera::ALL.map(|c| rig.shot(&p, c))
        };
        type Change = fn(&mut Met);
        let all: [(Habits, Change); 4] = [
            (
                Habits {
                    loops: true,
                    ..NONE
                },
                |m| m.on_loop = true,
            ),
            (
                Habits {
                    jumps: true,
                    ..NONE
                },
                |m| m.in_air = true,
            ),
            (
                Habits {
                    boosts: true,
                    ..NONE
                },
                |m| m.boost = true,
            ),
            (
                Habits {
                    reversing: true,
                    ..NONE
                },
                |m| m.velocity = neg(m.velocity),
            ),
        ];
        for (on, change) in all {
            let still = |m: &mut Met| {
                if on.reversing {
                    change(m);
                }
            };
            assert_eq!(run(NONE, &change), run(NONE, &still), "{on:?} is off");
            assert_ne!(run(on, &change), run(NONE, &change), "{on:?} is on");
        }
    }

    /// The physics lab has the car in every picture, and otherwise the driver's cameras: the same as without loops and without the finish.
    #[test]
    fn the_lab_is_never_on_board() {
        let f = Following {
            cameras: Chase1Params::default().into(),
            habits: Habits::DRIVING,
        };
        let without = Following {
            habits: Habits::DRIVING.in_the_lab(),
            ..f
        };
        let (mut both, mut plain) = (Rigs::new(&f.cameras), Rigs::new(&f.cameras));
        let mut on_board = 0;
        for (i, met) in drive(1800).enumerate() {
            (both, plain) = (both.led(&f, &met), plain.led(&without, &met));
            if i == 1500 {
                both.finish();
            }
            let choice = CameraChoice {
                camera: CarCamera::Bumper,
                ..CameraChoice::default()
            };
            assert_eq!(choice.in_the_lab().camera, CarCamera::Near);
            for camera in [CarCamera::Near, CarCamera::Far] {
                let lab = both.of(true).shot(&f.cameras, camera);
                assert_eq!(lab, plain.of(false).shot(&f.cameras, camera), "{i}");
                assert_eq!((lab.on_board, lab.share), (false, 0));
                let apart = length(sub(lab.matrix.position, met.car.position));
                assert!(apart < 12 * ONE, "{i}: {apart}");
            }
            assert!(both.of(true).can_change());
            let own = both.of(false).shot(&f.cameras, CarCamera::Near);
            on_board += usize::from(own.on_board);
        }
        assert!(on_board > 100, "{on_board}");
        assert!(!both.of(false).can_change());
    }

    /// `cameraManagerUpdateFov`: up for 16 steps, down for more than two seconds, and over at once for a car that was put back.
    #[test]
    fn the_view_grows_for_sixteen_steps() {
        let p = Cameras::from(Chase1Params::default());
        let mut rig = Rig::new(&p);
        let mut all = Vec::new();
        for i in 0..400 {
            let mut m = Moment::standing(Frame::LEVEL);
            m.boost = i == 5;
            rig = rig.after(&p, &Habits::DRIVING, &m);
            all.push(rig.wider);
        }
        assert_eq!((all[4], all[5]), (0, 0xA66 - 0x10A));
        let most = (0..400).max_by_key(|i| all[*i]).expect("one");
        assert_eq!(most, 5 + 15);
        let degrees = f64::from(all[most]) / 4096.0;
        assert!((9.0..9.7).contains(&degrees), "{degrees}");
        let gone = (most..400).find(|i| all[*i] == 0).expect("over");
        assert!((140..160).contains(&(gone - most)), "{gone}");
        // Put back while it still grows.
        let mut rig = Rig::new(&p);
        for i in 0..12 {
            let mut m = Moment::standing(Frame::LEVEL);
            m.boost = i == 5;
            m.put_back = (i == 10).then_some(tmds_sim::PutBack::Checkpoint);
            rig = rig.after(&p, &Habits::DRIVING, &m);
            assert_eq!(rig.wider > 0, (5..10).contains(&i), "{i}");
        }
    }

    #[test]
    fn the_choice_is_kept_in_plain_words() {
        let c = CameraChoice {
            camera: CarCamera::Bumper,
            ..CameraChoice::default()
        };
        let text = serde_json::to_value(c).expect("JSON");
        assert_eq!(text["camera"], "bumper");
        assert_eq!(text["watching"]["loops"], false);
        assert_eq!(
            serde_json::from_value::<CameraChoice>(text).expect("the same"),
            c
        );
    }
}
