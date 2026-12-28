//! A step as lines and triangles in the world: arrows, wheel contacts, the grip bar, the shapes that can be hit (`docs/studio/physics-lab.md` 5).
//! It knows no window and no clock: the same step and camera give the same picture, for the screen as for a file.

use tmds_core::tracks::{Track, TriggerKind};
use tmds_render::math::{
    cross as cross3, dot as dot3, length, normalize as normalize3, sub as sub3,
};
use tmds_render::{Camera, LineOverlay, surface_color};
use tmds_session::record::{Felt, Phase, StepRecord};
use tmds_session::{Force, Known, Overlays, Pull, SeenStep, forces};
use tmds_sim::{RayKind, Target};

pub type P = [f32; 3];
type Rgba = [u8; 4];

/// One metre of arrow is so many m/s².
pub const ACCELERATION_PER_METRE: f32 = 20.0;
/// And so many m/s, for the arrow of the speed.
pub const SPEED_PER_METRE: f32 = 10.0;
/// Longer arrows are cut and get a second head (m).
const LONGEST: f32 = 6.0;
/// Shorter ones are not drawn: they would be a dot in the car (m).
const SHORTEST: f32 = 0.05;
/// How thick an arrow is, as a share of the picture's height; the same near and far.
const THICK: f32 = 0.011;
const THIN: f32 = 0.006;
/// The dark rim, on each side.
const RIM: f32 = 0.0028;
const RIM_COLOR: [u8; 3] = [12, 12, 16];
/// What an earlier part of the step has done, while a later one is looked at.
const EARLIER: f32 = 0.4;
/// The grip bar: from the middle to each end that is the grip there is (m), and how thick it is, as a share of the picture's height.
const BAR: f32 = 1.4;
const BAR_THICK: f32 = 0.016;
/// Shapes are lifted off what they lie on, or the two would flicker (m).
const LIFT: f32 = 0.04;
/// The planes that a car goes through count a little beyond their edges.
const PLANE_HALF: f32 = 0.55;

/// What each arrow looks like. They differ in brightness, too, for whoever cannot tell the hues apart.
pub fn force_color(f: Force) -> [u8; 3] {
    match f {
        Force::Engine => [70, 215, 90],
        Force::Grip => [255, 214, 50],
        Force::Slowing => [225, 50, 50],
        Force::Drag => [165, 165, 180],
        Force::Gravity => [70, 120, 255],
        Force::Springs => [70, 225, 235],
        Force::Hit => [255, 90, 205],
        Force::Slide => [190, 255, 165],
        Force::Air => [205, 195, 255],
        Force::Loop => [175, 105, 255],
        Force::Edge => [255, 150, 60],
    }
}

pub const SPEED_COLOR: [u8; 3] = [255, 255, 255];
pub const HEADING_COLOR: [u8; 3] = [150, 155, 165];
pub const TOUCHES: [u8; 3] = [90, 235, 110];
const FELT: [u8; 3] = [170, 170, 170];
const STRUCK: [u8; 3] = [255, 60, 60];
/// The lines out to the corners of the body, and those that only a loop or the roof has.
pub const BODY_LINE: [u8; 3] = [255, 165, 70];
pub const SPECIAL_LINE: [u8; 3] = [190, 130, 255];
const SHAPE: [u8; 3] = [235, 240, 255];
const COUNTS: [u8; 3] = [255, 170, 40];
const DONE: [u8; 3] = [120, 125, 135];

/// The tip of something that has a name, for whoever writes names.
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub at: P,
    pub what: What,
    pub color: [u8; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// m/s², of all arrows of this kind together.
    Force(Force, f64),
    /// km/h, of the arrow itself. That is not always what the display shows: that is how far the car came in the step.
    Speed(f64),
}

/// Where the car goes after the step, or after a part of it.
pub fn velocity(seen: &SeenStep, phase: Option<Phase>) -> Option<[i32; 3]> {
    match &seen.known {
        // The game does not move a car that stands, whatever is left of its velocity.
        Known::Exact(r) if r.still => Some([0; 3]),
        Known::Exact(r) => Some(r.car_after(phase.unwrap_or(Phase::Result)).velocity),
        Known::Estimated(e) => e.velocity,
    }
}

pub fn kmh(velocity: [i32; 3]) -> f64 {
    f64::from(length(fx(velocity))) * 3.6
}

/// A step, drawn.
#[derive(Default)]
pub struct Drawing {
    /// Hidden by what is before it.
    pub behind: LineOverlay,
    /// Over everything.
    pub over: LineOverlay,
    pub tips: Vec<Tip>,
}

pub fn fx(v: [i32; 3]) -> P {
    v.map(|c| c as f32 / 4096.0)
}

fn real(v: [f64; 3]) -> P {
    v.map(|c| c as f32)
}

fn add3(a: P, b: P) -> P {
    std::array::from_fn(|k| a[k] + b[k])
}

fn scale3(a: P, by: f32) -> P {
    a.map(|v| v * by)
}

fn faded([r, g, b]: [u8; 3], by: f32) -> Rgba {
    [r, g, b, (255.0 * by) as u8]
}

/// Draws things that keep their size on the screen.
struct Pen<'a> {
    camera: &'a Camera,
    ahead: P,
}

impl<'a> Pen<'a> {
    fn new(camera: &'a Camera) -> Self {
        let ahead = normalize3(sub3(camera.target, camera.eye));
        Self { camera, ahead }
    }

    /// How long a share of the picture's height is at this place (m).
    fn size(&self, at: P, share: f32) -> f32 {
        let depth = dot3(sub3(at, self.camera.eye), self.ahead).max(0.1);
        share * 2.0 * depth * (self.camera.fov_y * 0.5).tan()
    }

    /// Across a line, as it is seen from the camera.
    fn across(&self, a: P, b: P) -> P {
        let side = cross3(sub3(b, a), sub3(self.camera.eye, a));
        if length(side) > 1.0e-4 {
            normalize3(side)
        } else {
            // Seen end on.
            normalize3(cross3(self.ahead, self.camera.up))
        }
    }

    /// A line as thick as this share of the picture's height.
    fn stroke(&self, o: &mut LineOverlay, a: P, b: P, share: f32, color: Rgba) {
        let side = self.across(a, b);
        let at = |p: P, by: f32| add3(p, scale3(side, by * self.size(p, share) * 0.5));
        let q = [at(a, 1.0), at(b, 1.0), at(b, -1.0), at(a, -1.0)];
        o.fill([q[0], q[1], q[2]], color);
        o.fill([q[0], q[2], q[3]], color);
    }

    /// The head of an arrow with its point at `to`.
    fn head(&self, o: &mut LineOverlay, from: P, to: P, share: f32, long: f32, color: Rgba) {
        let side = self.across(from, to);
        let back = scale3(normalize3(sub3(from, to)), long);
        let half = scale3(side, self.size(to, share) * 0.5);
        let foot = add3(to, back);
        o.fill([to, add3(foot, half), sub3(foot, half)], color);
    }

    fn arrow(
        &self,
        o: &mut LineOverlay,
        from: P,
        to: P,
        share: f32,
        [r, g, b, a]: Rgba,
        cut: bool,
    ) {
        let way = sub3(to, from);
        let long = length(way);
        if long < 1.0e-4 {
            return;
        }
        let along = scale3(way, 1.0 / long);
        let head = self.size(to, share * 3.4).min(long * 0.6);
        let neck = add3(from, scale3(along, long - head));
        let [dr, dg, db] = RIM_COLOR;
        // First all of the rim, then all of the arrow: they are drawn in this order.
        for (color, more) in [([dr, dg, db, a], RIM), ([r, g, b, a], 0.0)] {
            let beyond = self.size(to, more);
            let start = sub3(from, scale3(along, beyond));
            self.stroke(o, start, neck, share + 2.0 * more, color);
            let wide = share * 3.0 + 4.0 * more;
            let tip = add3(to, scale3(along, 1.6 * beyond));
            self.head(o, from, tip, wide, head + 2.6 * beyond, color);
            if cut {
                let first = sub3(tip, scale3(along, head * 0.75));
                self.head(o, from, first, wide, head + 2.6 * beyond, color);
            }
        }
    }

    fn dot(&self, o: &mut LineOverlay, at: P, share: f32, color: Rgba) {
        const CORNERS: usize = 12;
        let right = normalize3(cross3(self.ahead, self.camera.up));
        let up = cross3(right, self.ahead);
        let [dr, dg, db] = RIM_COLOR;
        for (color, share) in [([dr, dg, db, color[3]], share + 2.0 * RIM), (color, share)] {
            let r = self.size(at, share) * 0.5;
            let corner = |i: usize| {
                let (s, c) = (i as f32 / CORNERS as f32 * std::f32::consts::TAU).sin_cos();
                add3(at, add3(scale3(right, r * c), scale3(up, r * s)))
            };
            for i in 0..CORNERS {
                o.fill([at, corner(i), corner(i + 1)], color);
            }
        }
    }
}

fn quad(o: &mut LineOverlay, [a, b, c, d]: [P; 4], color: Rgba) {
    o.fill([a, b, c], color);
    o.fill([a, c, d], color);
}

/// Everything of a step but the shapes around the car ([`shapes`]) and the planes ([`planes`]).
///
/// `shift`: how far the car in the picture is from where the step has it, because it glides between two steps.
pub fn step(
    seen: &SeenStep,
    show: &Overlays,
    phase: Option<Phase>,
    camera: &Camera,
    shift: P,
) -> Drawing {
    let mut d = Drawing::default();
    let pen = Pen::new(camera);
    let body = seen.frame(phase);
    let up = fx(body.up);
    let at = add3(fx(body.position), shift);
    let middle = add3(at, scale3(up, 0.6));
    if show.contacts && phase.is_none_or(|p| p >= Phase::Contacts) {
        contacts(&mut d, &pen, seen);
    }
    if show.hit_lines && has_felt(phase) {
        hit_lines(&mut d.over, &pen, seen, shift);
    }
    if let Known::Exact(r) = &seen.known {
        if show.grip && phase.is_none_or(|p| p >= Phase::Grip) {
            grip_bar(&mut d.over, &pen, r, at, [fx(body.left), up]);
        }
        if show.forces {
            let all = forces(r, phase);
            let whole = |f: Force| {
                let of = all.iter().filter(|p| p.force == f);
                let sum = of.fold([0.0; 3], |s, p| [0, 1, 2].map(|k| s[k] + p.acceleration[k]));
                sum.iter().map(|v| v * v).sum::<f64>().sqrt()
            };
            let mut named = Vec::new();
            for p in &all {
                let from = match p.wheel.and_then(|w| seen.felt().get(usize::from(w))) {
                    Some(f) => add3(fx(f.ray.start), add3(shift, scale3(up, -0.9))),
                    None => middle,
                };
                let is_now = phase.is_none_or(|now| now == p.phase);
                let Some(tip) = pull(&mut d.over, &pen, p, from, is_now) else {
                    continue;
                };
                // All springs together have one name.
                if is_now && !named.contains(&p.force) {
                    named.push(p.force);
                    d.tips.push(Tip {
                        at: tip,
                        what: What::Force(p.force, whole(p.force)),
                        color: force_color(p.force),
                    });
                }
            }
        }
    }
    if show.speed {
        speed(&mut d, &pen, seen, phase, add3(at, scale3(up, 1.7)));
    }
    d
}

/// An arrow for a cause. Its tip, if it is long enough to be seen.
fn pull(o: &mut LineOverlay, pen: &Pen<'_>, p: &Pull, from: P, is_now: bool) -> Option<P> {
    let way = scale3(real(p.acceleration), 1.0 / ACCELERATION_PER_METRE);
    let long = length(way);
    if long < SHORTEST {
        return None;
    }
    let to = add3(from, scale3(way, long.min(LONGEST) / long));
    let share = if p.wheel.is_some() { THIN } else { THICK };
    let color = faded(force_color(p.force), if is_now { 1.0 } else { EARLIER });
    pen.arrow(o, from, to, share, color, long > LONGEST);
    Some(to)
}

/// Where the car goes, and where it looks: two arrows of one length, so that only the angle between them differs.
fn speed(d: &mut Drawing, pen: &Pen<'_>, seen: &SeenStep, phase: Option<Phase>, from: P) {
    let Some(velocity) = velocity(seen, phase) else {
        return;
    };
    let way = scale3(fx(velocity), 1.0 / SPEED_PER_METRE);
    let long = length(way);
    if long < SHORTEST {
        return;
    }
    let ahead = fx(seen.frame(phase).forward);
    // Backwards the car looks away from where it goes: the line then points there, too.
    let sign = if dot3(ahead, way) < 0.0 { -1.0 } else { 1.0 };
    let looks = add3(from, scale3(ahead, sign * long));
    pen.stroke(
        &mut d.over,
        from,
        looks,
        THIN + 2.0 * RIM,
        faded(RIM_COLOR, 1.0),
    );
    pen.stroke(&mut d.over, from, looks, THIN, faded(HEADING_COLOR, 1.0));
    let to = add3(from, way);
    pen.arrow(&mut d.over, from, to, THICK, faded(SPEED_COLOR, 1.0), false);
    d.tips.push(Tip {
        at: to,
        what: What::Speed(kmh(velocity)),
        color: SPEED_COLOR,
    });
}

/// The corners of what a ray has hit, if it is a triangle of the track, a little above it.
fn triangle(seen: &SeenStep, f: &Felt) -> Option<[P; 3]> {
    let Target::Mesh {
        placed_as,
        triangle,
        ..
    } = f.hit?.target
    else {
        return None;
    };
    let body = seen
        .world
        .as_ref()?
        .track
        .bodies
        .get(usize::from(placed_as))?;
    let t = body.triangles.get(usize::from(triangle))?;
    let lift = scale3(fx(t.normal), LIFT);
    let a = add3(fx(t.corner), lift);
    Some([a, add3(a, fx(t.edges[0])), add3(a, fx(t.edges[1]))])
}

fn contacts(d: &mut Drawing, pen: &Pen<'_>, seen: &SeenStep) {
    // The ray begins 1.5 m above the wheel's lowest point.
    let touches = |f: &Felt| f.hit.is_some_and(|h| h.distance < 0x1800);
    let mut filled: Vec<(Target, bool)> = Vec::new();
    for f in seen.felt() {
        let is_wheel = matches!(f.ray.kind, RayKind::Wheel(_));
        let is_corner = matches!(f.ray.kind, RayKind::Corner(_));
        let Some(hit) = f.hit.filter(|_| is_wheel || is_corner) else {
            continue;
        };
        let at = fx(hit.point);
        if is_wheel && !touches(f) {
            // It feels the road, but does not reach it: from the wheel's lowest point to there.
            let wheel = add3(fx(f.ray.start), scale3(fx(f.ray.direction), 1.5));
            pen.stroke(&mut d.over, wheel, at, THIN * 0.6, faded(FELT, 0.8));
            pen.dot(&mut d.over, at, THIN * 1.6, faded(FELT, 0.9));
            continue;
        }
        let color = if is_wheel { TOUCHES } else { STRUCK };
        // Two wheels on one triangle are one triangle, and one that a corner has hit is that first of all.
        match filled.iter_mut().find(|t| t.0 == hit.target) {
            Some(t) => t.1 |= is_corner,
            None => filled.push((hit.target, is_corner)),
        }
        pen.dot(&mut d.over, at, THICK * 1.5, faded(color, 1.0));
        if is_corner {
            // The way it pushes back.
            let out = add3(at, fx(hit.normal));
            pen.arrow(&mut d.over, at, out, THIN, faded(STRUCK, 1.0), false);
        }
    }
    for (target, is_struck) in filled {
        let of = seen
            .felt()
            .iter()
            .find(|f| f.hit.map(|h| h.target) == Some(target));
        let Some(t) = of.and_then(|f| triangle(seen, f)) else {
            continue;
        };
        let color = if is_struck { STRUCK } else { TOUCHES };
        d.behind.fill(t, faded(color, 0.28));
        d.behind.add_triangle(t[0], t[1], t[2], faded(color, 0.9));
    }
}

/// Whether the car has felt for the track yet in this part of the step.
pub fn has_felt(phase: Option<Phase>) -> bool {
    phase.is_none_or(|p| p >= Phase::Contacts)
}

/// The lines with which the car feels the track. They are all the hitbox it has. Of a ghost without buttons only those of its wheels: which others the
/// game sent, and what they met, nobody knows.
fn hit_lines(o: &mut LineOverlay, pen: &Pen<'_>, seen: &SeenStep, shift: P) {
    let line = |o: &mut LineOverlay, a: P, b: P, share: f32, color: [u8; 3]| {
        pen.stroke(o, a, b, share + 2.0 * RIM, faded(RIM_COLOR, 0.8));
        pen.stroke(o, a, b, share, faded(color, 1.0));
    };
    let body_line = |o: &mut LineOverlay, from: P, to: P, hit: Option<P>| {
        line(o, from, hit.unwrap_or(to), THIN, BODY_LINE);
        if let Some(hit) = hit {
            line(o, hit, to, THIN, STRUCK);
        }
        let color = if hit.is_some() { STRUCK } else { BODY_LINE };
        pen.dot(o, to, THICK * 1.3, faded(color, 1.0));
    };
    let deep = super::feels::deep(seen);
    for f in seen.felt() {
        let from = add3(fx(f.ray.start), shift);
        let way = fx(f.ray.direction);
        let along = |by: f32| add3(from, scale3(way, by));
        let long = f.ray.length as f32 / 4096.0;
        // What is behind a line's beginning counts, too: then all of it is beyond.
        let hit = f.hit.map(|h| (h.distance as f32 / 4096.0).clamp(0.0, long));
        match f.ray.kind {
            RayKind::Wheel(i) => {
                // The wheel's lowest point is 1.5 m down the line.
                let pressed = deep.get(usize::from(i)).copied().flatten();
                let color = if pressed.is_some() { TOUCHES } else { FELT };
                line(o, from, along(long), THIN * 0.5, color);
                if let Some(p) = pressed {
                    let spring = force_color(Force::Springs);
                    line(o, along(1.5 - p as f32), along(1.5), THICK, spring);
                }
            }
            RayKind::Corner(_) => body_line(o, from, along(long), hit.map(along)),
            RayKind::Roof | RayKind::Loop => line(o, from, along(long), THIN, SPECIAL_LINE),
        }
    }
}

/// How much of the grip there is is needed, if there is a limit to speak of. Below 0 it pushes to the left.
fn grip_needed(r: &StepRecord) -> Option<f32> {
    let f = r.friction?;
    // So slow a car cannot slide.
    let has_limit = r.car_before().speed >= 0x2000 && f.side_limit > 0;
    has_limit.then(|| f.side_speed as f32 / f.side_limit as f32)
}

/// The bar shows no more than so many times the grip there is.
const BAR_MOST: f32 = 2.0;

/// Whether more is needed than the bar can show.
pub fn is_grip_cut(r: &StepRecord) -> bool {
    grip_needed(r).is_some_and(|need| need.abs() > BAR_MOST)
}

/// Across the car, over its roof, where it is seen from behind and from every side: each half is the grip there is, filled as far as it is needed, and red beyond. The side that is filled is the one the
/// grip pushes to. It always turns its broad side to the camera.
fn grip_bar(o: &mut LineOverlay, pen: &Pen<'_>, r: &StepRecord, at: P, [left, up]: [P; 2]) {
    let Some(need) = grip_needed(r) else { return };
    let base = add3(at, scale3(up, 2.5));
    let at = |x: f32| add3(base, scale3(left, x));
    let mut bar = |from: f32, to: f32, share: f32, color: Rgba| {
        pen.stroke(o, at(from), at(to), share, color);
    };
    // It pushes against the side speed.
    let to = -need.signum();
    let need = need.abs();
    let end = to * BAR * need.clamp(1.0, BAR_MOST);
    let rim = BAR_THICK + 2.0 * RIM;
    bar(-BAR - 0.04, BAR + 0.04, rim, faded(RIM_COLOR, 1.0));
    if need > 1.0 {
        bar(to * BAR, end + to * 0.04, rim, faded(RIM_COLOR, 1.0));
    }
    bar(-BAR, BAR, BAR_THICK, [70, 74, 86, 255]);
    let grip = faded(force_color(Force::Grip), 1.0);
    bar(0.0, to * BAR * need.min(1.0), BAR_THICK, grip);
    if need > 1.0 {
        bar(to * BAR, end, BAR_THICK, faded(STRUCK, 1.0));
    }
    // The middle, and both limits.
    for x in [-BAR, 0.0, BAR] {
        bar(x - 0.02, x + 0.02, rim * 1.3, [255, 255, 255, 255]);
    }
    if need > BAR_MOST {
        // It is cut there: two heads, as on an arrow that is.
        for (by, wide, color) in [
            (0.0, 1.35, faded(RIM_COLOR, 1.0)),
            (0.05, 1.0, faded(STRUCK, 1.0)),
        ] {
            for x in [0.10, 0.36] {
                let foot = end + to * (x + by);
                let long = 0.24 * wide;
                let share = BAR_THICK * 1.9 * wide;
                pen.head(o, at(foot), at(foot + to * long), share, long, color);
            }
        }
    }
}

/// The shapes that can be hit in this step, as the game has them, not as they look. `fill`: coloured by surface.
pub fn shapes(seen: &SeenStep, lines: bool, fill: bool) -> LineOverlay {
    let mut o = LineOverlay::new();
    let (Some(world), Some(near)) = (&seen.world, seen.near()) else {
        return o;
    };
    for shape in near.shapes() {
        let Some(body) = world.track.bodies.get(usize::from(shape.placed_as)) else {
            continue;
        };
        for t in &body.triangles {
            let a = add3(fx(t.corner), scale3(fx(t.normal), LIFT * 0.5));
            let (b, c) = (add3(a, fx(t.edges[0])), add3(a, fx(t.edges[1])));
            let [r, g, b2, _] = surface_color(i16::try_from(t.surface).unwrap_or(-1));
            if fill {
                o.fill([a, b, c], [r, g, b2, 120]);
            }
            if lines {
                let color = if fill { [r, g, b2] } else { SHAPE };
                o.add_triangle(a, b, c, faded(color, 0.75));
            }
        }
    }
    o
}

/// The planes of checkpoints and finish lines. Orange ones still count, grey ones do not (any more). Of a ghost without buttons nobody knows, and all
/// are orange.
pub fn planes(o: &mut LineOverlay, seen: &SeenStep, track: &Track) {
    for t in &track.placement.triggers {
        let centre = t.matrix.m[3];
        let counts = match (&seen.known, &seen.world) {
            (Known::Exact(r), Some(world)) => {
                let race = &r.after.race;
                let map = &world.track;
                let is_it = |i: &usize| map.triggers[*i].centre == centre;
                let at = (0..map.triggers.len()).find(is_it);
                let armed = |i: usize| race.triggers(map).get(i).is_some_and(|t| t.armed);
                match t.kind {
                    TriggerKind::Checkpoint { .. } => at.is_none_or(armed),
                    // The finish counts once no checkpoint is left.
                    TriggerKind::Finish => {
                        !race.finished && !race.triggers(map).iter().any(|t| t.armed)
                    }
                }
            }
            _ => true,
        };
        let color = if counts { COUNTS } else { DONE };
        let (side, up, c) = (fx(t.matrix.m[0]), fx(t.matrix.m[1]), fx(centre));
        let at = |a: f32, b: f32| {
            let by = add3(scale3(side, a * PLANE_HALF), scale3(up, b * PLANE_HALF));
            add3(c, by)
        };
        let q = [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)];
        quad(o, q, faded(color, 0.16));
        for k in 0..4 {
            o.push(q[k], q[(k + 1) % 4], faded(color, 1.0));
        }
    }
}
