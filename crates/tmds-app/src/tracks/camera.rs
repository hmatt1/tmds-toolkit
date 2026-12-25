//! The track view's cameras: an orbit around the track (the model viewer's [`Orbit`], kept above the ground), free
//! flight, and the game's camera at the start line. What sky and clip planes they need is in [`super::fit`].

use eframe::egui;
use tmds_core::tracks::CameraPose;
use tmds_render::track::{RACE_ASPECT, RACE_FAR_CLIP, RACE_NEAR_CLIP};
use tmds_render::{Camera, math};
use tmds_session::{SeenView, View, turn};

use super::scene::Bounds;
use crate::model_view::camera::Orbit;

/// Lowest eye height, just above the ground plane (y ≈ 0.025).
const MIN_EYE_Y: f32 = 0.6;
/// How far from the track's centre the free camera may go on each axis: past the scenery (≈ 625 units out), so
/// nothing is out of reach and the position stays bounded.
const FLY_LIMIT: f32 = 1500.0;
/// The middle of the building grid (20 × 32 / 2).
const CENTRE: [f32; 3] = [320.0, 0.0, 320.0];
/// Flight speeds in units per second (a cell is 32 units; the default crosses one in about half a second).
pub const FLY_SPEEDS: std::ops::RangeInclusive<f32> = 5.0..=400.0;
pub const DEFAULT_FLY_SPEED: f32 = 60.0;
/// Shift multiplies the speed by this.
const FAST: f32 = 4.0;
/// Radians per pixel of a look drag.
const LOOK: f32 = 0.005;

/// Which camera is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Orbit around the whole track.
    Overview,
    /// Free flight.
    Fly,
    /// The game's default camera, waiting at the start line.
    Start,
    /// The game's camera that was chosen, with a ghost ([`tmds_session::Chase`]) or whoever drives. It can be turned round the ghost.
    Follow,
    /// Above a ghost.
    Above,
}

impl Mode {
    /// The cameras that need no ghost.
    pub const FREE: [Mode; 3] = [Mode::Overview, Mode::Fly, Mode::Start];
    /// The cameras that go with one.
    pub const GHOST: [Mode; 2] = [Mode::Follow, Mode::Above];

    pub fn needs_ghost(self) -> bool {
        Self::GHOST.contains(&self)
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Overview => "Overview",
            Mode::Fly => "Fly around",
            Mode::Start => "Start line",
            Mode::Follow => "Behind the car",
            Mode::Above => "Above the car",
        }
    }

    pub fn hover(self) -> &'static str {
        match self {
            Mode::Overview => "Look at the whole track and turn it around",
            Mode::Fly => "Move freely with the keyboard and the mouse",
            Mode::Start => {
                "What you see in the game just before the race starts, in the shape of the DS screen, with a ghost in \
                 place of your car"
            }
            Mode::Follow => "Follow a ghost with one of the game's own cameras",
            Mode::Above => "Follow a ghost from above",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Mode::Overview => {
                "Drag to turn, right-drag to move, wheel or pinch to zoom, double-click to see the whole track \
                 again. After a click, the arrow keys and + and - do the same. The sky is drawn larger than in the game so it doesn't hide the scenery."
            }
            Mode::Fly => {
                "Drag to look around. W A S D or the arrow keys to move, E and Q to go up and down, hold Shift to \
                 go faster. The wheel changes the speed. The sky is drawn larger than in the game so it doesn't \
                 hide the scenery."
            }
            Mode::Start => "The game's own camera at the start line. Drag to fly off from here.",
            Mode::Follow => {
                "Drag to look at the car from another side, wheel or pinch to go closer or farther, double-click to go back \
                 behind it. After a click, the arrow keys and + and - do the same."
            }
            Mode::Above => {
                "Drag to turn, wheel or pinch to zoom, double-click to look straight down again. After a click, the \
                 arrow keys and + and - do the same."
            }
        }
    }
}

impl Mode {
    /// The same for whoever has no mouse.
    pub fn help_for_fingers(self) -> &'static str {
        match self {
            Mode::Overview => {
                "Drag to turn, two fingers to move and zoom, tap twice to see the whole track again."
            }
            Mode::Fly => "Drag to look around.",
            Mode::Start => {
                "The game's own camera at the start line. Drag to look around from here."
            }
            Mode::Follow => {
                "Drag to look at the car from another side, two fingers to go closer or farther, tap twice to go back behind it."
            }
            Mode::Above => {
                "Drag to turn, two fingers to zoom, tap twice to look straight down again."
            }
        }
    }
}

/// An orbit framing a track from above, in a view `aspect` times as wide as high: centred on the blocks and as close
/// as they allow with a margin. `bounds` is the track's box, `points` the corners of what must be in view (the box
/// alone would leave room for the empty air above most of the track).
pub fn overview(bounds: Bounds, points: &[[f32; 3]], aspect: f32) -> Orbit {
    let mut o = Orbit::fitted(Some(bounds));
    o.pitch = OVERVIEW_PITCH;
    let back = math::normalize(math::sub(o.eye(), o.target));
    let right = math::normalize(math::cross([0.0, 1.0, 0.0], back));
    let up = math::cross(back, right);
    let ahead = math::normalize([-back[0], 0.0, -back[2]]);
    let tan_v = (o.fov_y * 0.5).tan() * OVERVIEW_FILL;
    let tan_h = tan_v * aspect.clamp(0.3, 4.0);
    // Offsets from the target: to the right, up the view, towards the camera.
    let offsets = |target: [f32; 3]| {
        points.iter().map(move |&p| {
            let d = math::sub(p, target);
            [math::dot(d, right), math::dot(d, up), math::dot(d, back)]
        })
    };
    // A point at depth `distance − towards` is in view when its offsets are within the depth times the tangents.
    let distance = |target: [f32; 3]| {
        offsets(target)
            .map(|[r, u, t]| t + (r.abs() / tan_h).max(u.abs() / tan_v))
            .fold(0.0f32, f32::max)
    };
    for _ in 0..4 {
        let d = distance(o.target);
        if !(d.is_finite() && d > 0.0) {
            return o;
        }
        o.distance = d.max(o.radius * 0.1);
        // Move along the ground until the picture is centred.
        let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for [r, u, t] in offsets(o.target) {
            let depth = (o.distance - t).max(1.0);
            for (k, v) in [r / depth, u / depth].into_iter().enumerate() {
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
        }
        let by_right = (lo[0] + hi[0]) * 0.5 * o.distance;
        // Going ahead by one unit moves the picture by sin(pitch).
        let by_ahead = (lo[1] + hi[1]) * 0.5 * o.distance / o.pitch.sin();
        for k in 0..3 {
            o.target[k] += right[k] * by_right + ahead[k] * by_ahead;
        }
    }
    o.distance = distance(o.target).max(o.radius * 0.1);
    o
}

/// Radians above the horizon.
pub const OVERVIEW_PITCH: f32 = 0.62;

/// A part of a view, as far as its edges are from the middle of the view, one unit ahead of the eye. The middle is in it.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub left: f32,
    pub right: f32,
    pub up: f32,
    pub down: f32,
}

/// An orbit from so many radians above the horizon, as near as it can be with all of `points` in a part of the view.
pub fn overview_in(bounds: Bounds, points: &[[f32; 3]], pitch: f32, part: Part) -> Orbit {
    let mut o = Orbit::fitted(Some(bounds));
    o.pitch = pitch;
    let back = math::normalize(math::sub(o.eye(), o.target));
    let right = math::normalize(math::cross([0.0, 1.0, 0.0], back));
    let up = math::cross(back, right);
    // A point is in view if it is no farther aside from the eye than its depth times the edge: r - eye_r <= edge * (eye_b - b). So each edge says how much
    // eye_r and eye_b have to be together, and each two of them how far back the eye is at least.
    let most = |along: [f32; 3], edge: f32| {
        let each = points.iter();
        each.map(|p| math::dot(*p, along) + edge * math::dot(*p, back))
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let two = |axis: [f32; 3], [plus, minus]: [f32; 2]| {
        let (a, b) = (most(axis, plus), most(axis.map(|v| -v), minus));
        let least = (a + b) / (plus + minus);
        // Once it is known how far back it is: as much room on both sides.
        let place = move |far: f32| ((a - plus * far) + (minus * far - b)) * 0.5;
        (least, place)
    };
    let (by_width, aside) = two(right, [part.right, part.left]);
    let (by_height, above) = two(up, [part.up, part.down]);
    let far = by_width.max(by_height);
    if !far.is_finite() {
        return o;
    }
    let (r, u) = (aside(far), above(far));
    let eye: [f32; 3] = std::array::from_fn(|i| right[i] * r + up[i] * u + back[i] * far);
    // It turns around what it looks at, at half the height of the track.
    o.distance = ((eye[1] - o.target[1]) / back[1]).max(1.0);
    o.target = std::array::from_fn(|i| eye[i] - back[i] * o.distance);
    o
}

/// Share of the view the track's box may fill in the overview.
const OVERVIEW_FILL: f32 = 0.85;

/// Keeps an orbit's eye and target above the ground.
pub fn keep_above_ground(o: &mut Orbit) {
    o.target[1] = o.target[1].max(0.0);
    let lowest = ((MIN_EYE_Y - o.target[1]) / o.distance.max(1e-3)).clamp(-1.0, 1.0);
    o.pitch = o.pitch.max(lowest.asin());
}

/// The free camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fly {
    pub pos: [f32; 3],
    /// Radians around +Y; 0 looks towards −Z.
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
    pub speed: f32,
}

impl Fly {
    /// Starts where another camera is, looking the same way.
    pub fn from_camera(c: &Camera, speed: f32) -> Self {
        let f = math::normalize(math::sub(c.target, c.eye));
        let mut fly = Self {
            pos: c.eye,
            yaw: (-f[0]).atan2(-f[2]),
            pitch: f[1].clamp(-1.0, 1.0).asin(),
            fov_y: c.fov_y,
            speed,
        };
        fly.clamp();
        fly
    }

    fn forward(&self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [-sy * cp, sp, -cy * cp]
    }

    fn clamp(&mut self) {
        for (p, c) in self.pos.iter_mut().zip(CENTRE) {
            let v = if p.is_finite() { *p } else { c };
            *p = v.clamp(c - FLY_LIMIT, c + FLY_LIMIT);
        }
        self.pos[1] = self.pos[1].max(MIN_EYE_Y);
        self.pitch = self.pitch.clamp(-1.5, 1.5);
        self.speed = self.speed.clamp(*FLY_SPEEDS.start(), *FLY_SPEEDS.end());
    }

    /// Turns by a drag of (dx, dy) pixels: the view follows the pointer, as if grabbed.
    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw + dx * LOOK) % std::f32::consts::TAU;
        self.pitch += dy * LOOK;
        self.clamp();
    }

    /// Moves for `dt` seconds: `dir` = (right, up, forward), each −1..1. Forward goes where the camera looks.
    pub fn step(&mut self, dir: [f32; 3], fast: bool, dt: f32) {
        let f = self.forward();
        let right = math::normalize(math::cross(f, [0.0, 1.0, 0.0]));
        let v: [f32; 3] = std::array::from_fn(|k| {
            dir[0] * right[k] + dir[2] * f[k] + if k == 1 { dir[1] } else { 0.0 }
        });
        let len = math::length(v);
        if len <= 0.0 || !len.is_finite() {
            return;
        }
        // A long pause (a tab in the background) must not become a jump.
        let d = self.speed * if fast { FAST } else { 1.0 } * dt.clamp(0.0, 0.1) / len.max(1.0);
        for (p, v) in self.pos.iter_mut().zip(v) {
            *p += v * d;
        }
        self.clamp();
    }

    /// Wheel: faster or slower.
    pub fn change_speed(&mut self, scroll: f32) {
        self.speed *= (scroll * 0.003).clamp(-2.0, 2.0).exp();
        self.clamp();
    }

    pub fn camera(&self) -> Camera {
        let f = self.forward();
        Camera {
            eye: self.pos,
            target: std::array::from_fn(|k| self.pos[k] + f[k]),
            up: [0.0, 1.0, 0.0],
            fov_y: self.fov_y,
            near: RACE_NEAR_CLIP,
            far: RACE_FAR_CLIP,
        }
    }
}

/// How the view behind a ghost has been turned by hand: `yaw`, `pitch` and `distance` are on top of the game's camera, which
/// has 0, 0 and 1.
pub fn behind() -> Orbit {
    Orbit {
        yaw: 0.0,
        pitch: 0.0,
        distance: 1.0,
        target: [0.0; 3],
        radius: 1.0,
        fov_y: 1.0,
    }
}

/// Straight above a ghost, a few blocks in view.
pub fn above() -> Orbit {
    Orbit {
        yaw: 0.0,
        pitch: 1.5,
        distance: 110.0,
        target: [0.0; 3],
        radius: 40.0,
        fov_y: 45f32.to_radians(),
    }
}

/// Keeps the distance of [`above`] useful.
pub fn limit_above(above: &mut Orbit) {
    above.distance = above.distance.clamp(15.0, 700.0);
    above.pitch = above.pitch.max(0.1);
}

/// A view from behind the car at `car`, turned round it.
fn turned(v: &View, car: [f32; 3], o: &Orbit) -> View {
    let pivot = [car[0], car[1] + 0.8, car[2]];
    let world_up = [0.0, 1.0, 0.0];
    let turned = |v: [f32; 3]| turn(v, world_up, o.yaw);
    let mut eye = turned(math::sub(v.eye, pivot));
    let mut look = turned(math::sub(v.look, pivot));
    let mut up = turned(v.up);
    if o.pitch != 0.0 {
        let back = math::normalize(eye);
        let height = back[1].clamp(-1.0, 1.0).asin();
        // Not under the road, nor over the top.
        let by = (height + o.pitch).clamp(height.min(0.03), height.max(1.5)) - height;
        let right = math::normalize(math::cross(world_up, back));
        for v in [&mut eye, &mut look, &mut up] {
            *v = turn(*v, right, -by);
        }
    }
    let place = |v: [f32; 3]| std::array::from_fn(|k| pivot[k] + v[k] * o.distance);
    let (mut eye, look): ([f32; 3], [f32; 3]) = (place(eye), place(look));
    eye[1] = eye[1].max(0.4);
    View { eye, look, up }
}

/// The game's camera, turned round its car by hand as `o` says ([`behind`]). On board nothing is turned, and on the way there less and less.
/// The field of view is that of the DS screen; in a view that is narrower than the screen, what the screen shows at the sides stays in view.
pub fn follow(seen: &SeenView, o: &Orbit, aspect: f32) -> Camera {
    let own = 1.0 - seen.share;
    let mut v = seen.view;
    if own > 0.0 && (o.yaw, o.pitch, o.distance) != (0.0, 0.0, 1.0) {
        // The shorter way round, so that it is untwisted on the way on board.
        let round = std::f32::consts::TAU;
        let less = Orbit {
            yaw: (o.yaw - (o.yaw / round).round() * round) * own,
            pitch: o.pitch * own,
            distance: 1.0 + (o.distance - 1.0) * own,
            ..*o
        };
        let turned = turned(&seen.behind, seen.car, &less);
        let more = |v: [f32; 3], from: [f32; 3], to: [f32; 3]| {
            std::array::from_fn(|k| v[k] + (to[k] - from[k]) * own)
        };
        v = View {
            eye: more(v.eye, seen.behind.eye, turned.eye),
            look: more(v.look, seen.behind.look, turned.look),
            up: more(v.up, seen.behind.up, turned.up),
        };
    }
    let narrow = (RACE_ASPECT / aspect.max(0.05)).max(1.0);
    Camera {
        eye: v.eye,
        target: v.look,
        up: v.up,
        fov_y: 2.0 * ((seen.fov_y * 0.5).tan() * narrow).atan(),
        near: RACE_NEAR_CLIP,
        far: RACE_FAR_CLIP,
    }
}

/// The game's start camera (tracks.md §5.5) with the race's clip planes (§4.1).
pub fn start_camera(p: &CameraPose) -> Camera {
    let v = |a: [i32; 3]| a.map(|x| x as f32 / 4096.0);
    Camera {
        eye: v(p.eye),
        target: v(p.target),
        up: v(p.up),
        fov_y: (p.fov as f32 / 4096.0).to_radians(),
        near: RACE_NEAR_CLIP,
        far: RACE_FAR_CLIP,
    }
}

/// The largest rectangle of the race's shape (4:3) in the middle of `view`: the start camera shows what the DS screen
/// shows, no more at the sides.
pub fn race_frame(view: egui::Rect) -> egui::Rect {
    let size = view.size();
    let width = size.x.min(size.y * RACE_ASPECT);
    egui::Rect::from_center_size(view.center(), egui::vec2(width, width / RACE_ASPECT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracks::scene::corners;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
    }

    #[test]
    fn flying_starts_where_the_other_camera_was() {
        let c = Camera {
            eye: [10.0, 20.0, 30.0],
            target: [13.0, 16.0, 30.0],
            ..Camera::default()
        };
        let f = Fly::from_camera(&c, 50.0).camera();
        assert_eq!(f.eye, c.eye);
        let dir = |c: &Camera| math::normalize(math::sub(c.target, c.eye));
        assert!(close(dir(&f), dir(&c)), "{:?} {:?}", dir(&f), dir(&c));
    }

    #[test]
    fn keys_move_the_way_the_camera_looks() {
        let mut f = Fly {
            pos: [320.0, 50.0, 320.0],
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 1.0,
            speed: 100.0,
        };
        f.step([0.0, 0.0, 1.0], false, 0.1);
        assert!(
            close(f.pos, [320.0, 50.0, 310.0]),
            "forward is -z: {:?}",
            f.pos
        );
        f.step([1.0, 0.0, 0.0], false, 0.1);
        assert!(
            close(f.pos, [330.0, 50.0, 310.0]),
            "right is +x: {:?}",
            f.pos
        );
        f.step([0.0, 1.0, 0.0], true, 0.1);
        assert!(close(f.pos, [330.0, 90.0, 310.0]), "up, fast: {:?}", f.pos);
        // Two keys are not faster than one; a long frame is not a jump.
        let p = f.pos;
        f.step([1.0, 0.0, 1.0], false, 60.0);
        assert!((math::length(math::sub(f.pos, p)) - 10.0).abs() < 1e-2);
        // Turned to the left (drag right pulls the view), forward is −x.
        f.yaw = std::f32::consts::FRAC_PI_2;
        let p = f.pos;
        f.step([0.0, 0.0, 1.0], false, 0.1);
        assert!(close(f.pos, [p[0] - 10.0, p[1], p[2]]));
    }

    #[test]
    fn flight_stays_bounded() {
        let mut f = Fly::from_camera(&Camera::default(), 1e9);
        assert_eq!(f.speed, *FLY_SPEEDS.end());
        for _ in 0..200 {
            f.step([0.0, -1.0, 1.0], true, 1.0);
            f.look(1e6, 1e6);
        }
        assert!(f.pos[1] >= MIN_EYE_Y && f.pitch <= 1.5);
        assert!((0..3).all(|k| (f.pos[k] - CENTRE[k]).abs() <= FLY_LIMIT));
        f.pos[0] = f32::NAN;
        f.look(0.0, 0.0);
        assert!(f.pos[0].is_finite());
        f.change_speed(-1e9);
        assert!(f.speed >= *FLY_SPEEDS.start());
    }

    #[test]
    fn the_start_camera_has_the_shape_of_the_ds_screen() {
        let view = |w, h| egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(w, h));
        for v in [view(1000.0, 300.0), view(300.0, 1000.0), view(400.0, 300.0)] {
            let f = race_frame(v);
            assert!((f.width() / f.height() - 4.0 / 3.0).abs() < 1e-3, "{f:?}");
            assert!(v.expand(0.01).contains_rect(f), "{f:?} in {v:?}");
            assert!((f.center() - v.center()).length() < 0.01);
            let fills =
                (f.width() - v.width()).abs() < 0.01 || (f.height() - v.height()).abs() < 0.01;
            assert!(fills, "{f:?} could be larger in {v:?}");
        }
    }

    #[test]
    fn the_view_behind_a_car_turns_round_it() {
        let car = [100.0, 5.0, 100.0];
        let v = View {
            eye: [100.0, 7.5, 95.0],
            look: [100.0, 7.5, 98.5],
            up: [0.0, 1.0, 0.0],
        };
        let mut seen = SeenView {
            view: v,
            behind: v,
            car,
            share: 0.0,
            fov_y: 1.2,
            on_board: false,
        };
        let far = |c: &Camera| math::length(math::sub(c.eye, [car[0], car[1] + 0.8, car[2]]));
        // Untouched it is the game's.
        let mut o = behind();
        let c = follow(&seen, &o, 1.5);
        assert!(close(c.eye, v.eye) && close(c.target, v.look), "{c:?}");
        assert!((c.fov_y - 1.2).abs() < 1e-5);
        // Half round it looks at the front, from as far away.
        o.yaw = std::f32::consts::PI;
        let front = follow(&seen, &o, 1.5);
        assert!((front.eye[2] - 105.0).abs() < 0.01 && (far(&front) - far(&c)).abs() < 1e-3);
        assert!(front.target[2] < front.eye[2]);
        // Up, but not over the top; down, but not under the road; closer.
        for (pitch, height) in [(9.0, 1.5f32), (-9.0, 0.03)] {
            let mut o = behind();
            o.pitch = pitch;
            let c = follow(&seen, &o, 1.5);
            assert!(
                (c.eye[1] - 5.8 - far(&c) * height.sin()).abs() < 0.02,
                "{pitch}: {c:?}"
            );
        }
        let mut o = behind();
        o.distance = 0.5;
        assert!((far(&follow(&seen, &o, 1.5)) * 2.0 - far(&c)).abs() < 1e-3);
        // A narrow view shows what the DS screen does at the sides.
        let narrow = follow(&seen, &behind(), 0.5);
        let side = |c: &Camera, aspect: f32| (c.fov_y * 0.5).tan() * aspect;
        assert!((side(&narrow, 0.5) - side(&c, RACE_ASPECT)).abs() < 1e-4);
        // On board it is the game's, however it is turned.
        let own = |c: &Camera| (c.eye, c.target, c.up);
        seen.view = View {
            eye: [100.0, 0.3, 102.0],
            look: [100.0, 0.3, 106.0],
            up: [0.0, 1.0, 0.0],
        };
        let board = seen.view;
        for yaw in [0.0, 1.0, 3.1, -3.1, 6.0] {
            let mut o = behind();
            (o.yaw, o.pitch, o.distance) = (yaw, 0.5, 4.0);
            (seen.view, seen.share) = (board, 1.0);
            let c = follow(&seen, &o, 1.5);
            assert_eq!(own(&c), (board.eye, board.look, board.up));
            // And on the way there it never jumps, nor looks at nothing.
            let mut before = None;
            for i in 0..=400 {
                let t = i as f32 / 400.0;
                let mix =
                    |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
                seen.share = t;
                seen.view.eye = mix(v.eye, board.eye);
                seen.view.look = mix(v.look, board.look);
                let c = follow(&seen, &o, 1.5);
                let ahead = math::sub(c.target, c.eye);
                assert!(math::length(ahead) > 0.4, "{yaw} {t}: {c:?}");
                let ahead = math::normalize(ahead);
                if let Some((eye, was)) = before.replace((c.eye, ahead)) {
                    let (far, turned) = (math::sub(c.eye, eye), math::sub(ahead, was));
                    assert!(math::length(far) < 0.35, "{yaw} {t}: {far:?}");
                    assert!(math::length(turned) < 0.12, "{yaw} {t}: {turned:?}");
                }
            }
        }
    }

    #[test]
    fn the_overview_stays_above_the_ground() {
        let mut o = overview(
            ([0.0; 3], [600.0, 40.0, 600.0]),
            &corners(([0.0; 3], [600.0, 40.0, 600.0])),
            1.5,
        );
        o.rotate(0.0, -10_000.0);
        o.target[1] = -50.0;
        keep_above_ground(&mut o);
        assert!(o.eye()[1] >= MIN_EYE_Y - 1e-2, "{:?}", o.eye());
        assert_eq!(o.target[1], 0.0);
    }

    #[test]
    fn the_overview_frames_the_whole_track() {
        // Flat, tall, long and tiny tracks, in wide and narrow windows: every corner in view, centred, and one near an
        // edge.
        for b in [
            ([0.0, 0.0, 0.0], [640.0, 16.0, 640.0]),
            ([100.0, 0.0, 100.0], [180.0, 150.0, 200.0]),
            ([240.0, 8.0, 0.0], [272.0, 16.0, 640.0]),
        ] {
            for aspect in [0.6, 1.0, 1.6, 2.4] {
                let c = overview(b, &corners(b), aspect).camera();
                let m = math::mul4(
                    &math::look_at(c.eye, c.target, c.up),
                    &math::perspective(c.fov_y, aspect, 1.0, 5000.0),
                );
                let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
                for p in corners(b) {
                    let q = math::transform_point(p, &m);
                    assert!(q[3] > 0.0, "{b:?}: behind the camera");
                    for k in 0..2 {
                        lo[k] = lo[k].min(q[k] / q[3]);
                        hi[k] = hi[k].max(q[k] / q[3]);
                    }
                }
                let reach = (0..2).map(|k| hi[k].max(-lo[k])).fold(0.0, f32::max);
                assert!((0.8..=0.86).contains(&reach), "{b:?} at {aspect}: {reach}");
                for k in 0..2 {
                    assert!(
                        (lo[k] + hi[k]).abs() < 0.12,
                        "{b:?} at {aspect}: {lo:?} {hi:?}"
                    );
                }
            }
        }
        // Nothing to frame: still a usable camera.
        let o = overview(([0.0; 3], [600.0, 8.0, 600.0]), &[], 1.5);
        assert!(o.distance.is_finite() && o.distance > 0.0);
    }

    #[test]
    fn a_track_fills_a_part_of_the_view() {
        let [left, right, up, down] = [0.4, 0.05, 0.1, 0.3];
        let part = Part {
            left,
            right,
            up,
            down,
        };
        for b in [
            ([0.0, 0.0, 0.0], [640.0, 16.0, 640.0]),
            ([240.0, 8.0, 0.0], [272.0, 16.0, 640.0]),
            ([100.0, 0.0, 100.0], [180.0, 150.0, 200.0]),
        ] {
            for pitch in [OVERVIEW_PITCH, 1.1] {
                let c = overview_in(b, &corners(b), pitch, part).camera();
                let view = math::look_at(c.eye, c.target, c.up);
                // How near the edge that each is nearest to: 1 is on it.
                let mut most = [0.0f32; 2];
                for p in corners(b) {
                    let q = math::transform_point(p, &view);
                    let (x, y) = (q[0] / -q[2], q[1] / -q[2]);
                    assert!(q[2] < 0.0, "{b:?}: behind the camera");
                    most[0] = most[0].max(x / right).max(-x / left);
                    most[1] = most[1].max(y / up).max(-y / down);
                }
                let reach = most[0].max(most[1]);
                assert!((0.999..1.001).contains(&reach), "{b:?} {pitch}: {most:?}");
            }
        }
        let o = overview_in(([0.0; 3], [600.0, 8.0, 600.0]), &[], 1.1, part);
        assert!(o.distance.is_finite() && o.distance > 0.0);
    }
}
