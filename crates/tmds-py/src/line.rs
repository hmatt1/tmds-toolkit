//! The line that progress is measured along (`docs/studio/training.md` 4).

use tmds_core::ghosts::trigger_look_ahead;
use tmds_core::tracks::TriggerKind;
use tmds_sim::math::{add, scale, sub, to_f64, unit};
use tmds_sim::{Buttons, World};

pub type V3 = [f32; 3];

/// A car is looked for on the line from this far behind the place where it was, to this far ahead of it. In one decision it drives 5 m at most.
const BEHIND_M: usize = 10;
const AHEAD_M: usize = 25;

/// A place on the line where the race counts something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gate {
    pub at_m: f32,
    pub lap: i32,
    pub what: Counts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counts {
    /// The checkpoint at this place in [`tmds_sim::TrackMap::triggers`].
    Checkpoint(usize),
    /// The end of a lap that is not the last.
    Lap,
    Finish,
}

/// Points one metre apart, from the start to a little behind the finish.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    points: Vec<V3>,
    directions: Vec<V3>,
    /// In the order of the line; the last one is the finish.
    pub gates: Vec<Gate>,
}

pub fn minus(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn plain(v: [i32; 3]) -> V3 {
    v.map(|c| to_f64(c) as f32)
}

impl Line {
    /// From the places somebody drove through, or would (fx32), any distance apart. The error says what is wrong with them.
    pub fn new(path: &[[i32; 3]], world: &World) -> Result<Self, String> {
        let raw = every_metre(path);
        if raw.len() < 2 {
            return Err("the line is shorter than 2 m".into());
        }
        let gates = gates(&raw, world)?;
        let points: Vec<V3> = raw.iter().map(|&p| plain(p)).collect();
        let last = points.len() - 1;
        let directions = (0..=last)
            .map(|i| {
                let d = minus(points[(i + 1).min(last)], points[i.saturating_sub(1)]);
                let long = dot(d, d).sqrt().max(1e-6);
                d.map(|c| c / long)
            })
            .collect();
        Ok(Self {
            points,
            directions,
            gates,
        })
    }

    /// Where the finish is: the most progress there is.
    pub fn finish_m(&self) -> f32 {
        self.gates.last().map_or(0.0, |g| g.at_m)
    }

    pub fn points(&self) -> &[V3] {
        &self.points
    }

    /// The place of the line at a distance from its start. Behind its end it goes straight on.
    pub fn place(&self, at_m: f32) -> V3 {
        let last = self.points.len() - 1;
        let i = (at_m.max(0.0) as usize).min(last);
        let rest = at_m.max(0.0) - i as f32;
        let (p, way) = if i < last {
            (self.points[i], minus(self.points[i + 1], self.points[i]))
        } else {
            (self.points[last], self.directions[last])
        };
        [0, 1, 2].map(|k| p[k] + way[k] * rest)
    }

    pub fn direction(&self, at_m: f32) -> V3 {
        self.directions[(at_m.max(0.0) as usize).min(self.points.len() - 1)]
    }

    /// The place of the line nearest to `p`, and how far away it is, looked for around `near_m` only.
    pub fn nearest(&self, p: V3, near_m: f32) -> (f32, f32) {
        let last = self.points.len() - 1;
        let near = (near_m.max(0.0) as usize).min(last);
        let (from, to) = (near.saturating_sub(BEHIND_M), (near + AHEAD_M).min(last));
        let far = |i: usize| {
            let d = minus(p, self.points[i]);
            dot(d, d)
        };
        let mut best = (from, far(from));
        for i in from + 1..=to {
            let d = far(i);
            if d < best.1 {
                best = (i, d);
            }
        }
        // Between the points: on the piece of the line before it, or behind it.
        let mut place = (best.0 as f32, best.1);
        for i in [best.0.wrapping_sub(1), best.0] {
            if i >= last {
                continue;
            }
            let way = minus(self.points[i + 1], self.points[i]);
            let t = (dot(minus(p, self.points[i]), way) / dot(way, way).max(1e-6)).clamp(0.0, 1.0);
            let d = minus(p, [0, 1, 2].map(|k| self.points[i][k] + way[k] * t));
            let d = dot(d, d);
            if d < place.1 {
                place = (i as f32 + t, d);
            }
        }
        (place.0, place.1.sqrt())
    }
}

/// The path with a point at every metre along it.
fn every_metre(path: &[[i32; 3]]) -> Vec<[i32; 3]> {
    let mut out: Vec<[i32; 3]> = path.first().copied().into_iter().collect();
    // What is left to the next point.
    let mut left = 1.0;
    for pair in path.windows(2) {
        let way = [0, 1, 2].map(|k| f64::from(pair[1][k]) - f64::from(pair[0][k]));
        let long = way.iter().map(|w| w * w).sum::<f64>().sqrt() / 4096.0;
        let mut at = left;
        while at <= long {
            out.push([0, 1, 2].map(|k| (f64::from(pair[0][k]) + way[k] * at / long) as i32));
            at += 1.0;
        }
        left = at - long;
    }
    out
}

/// Where the line passes the checkpoints and the finish, by the race's own rules (`docs/formats/physics.md` 8.1).
fn gates(path: &[[i32; 3]], world: &World) -> Result<Vec<Gate>, String> {
    let track = &*world.track;
    let start = world.start(Buttons::NONE);
    let mut lines: Vec<_> = start.race.triggers(track).to_vec();
    let ahead = trigger_look_ahead(track.environment);
    let (mut out, mut lap) = (Vec::new(), 0);
    let mut skip = track.multilap;
    let mut passed = 0;
    for (i, pair) in path.windows(2).enumerate() {
        let point = add(pair[1], scale(unit(sub(pair[1], pair[0])), ahead));
        for (k, trigger) in track.triggers.iter().enumerate() {
            let t = &mut lines[k];
            let side = trigger.side(point);
            let crossed = side != t.side && trigger.contains(point);
            let enters = crossed && !t.inside;
            (t.side, t.inside) = (side, crossed);
            if !enters {
                continue;
            }
            let mut gate = |what| {
                out.push(Gate {
                    at_m: (i + 1) as f32,
                    lap,
                    what,
                });
            };
            if trigger.kind != TriggerKind::Finish {
                if std::mem::take(&mut t.armed) {
                    passed += 1;
                    gate(Counts::Checkpoint(k));
                }
            } else if !track.multilap {
                if passed == track.checkpoint_count {
                    gate(Counts::Finish);
                    return Ok(out);
                }
            } else if !std::mem::take(&mut skip) && lines.iter().all(|t| !t.armed) {
                if lap + 1 == world.laps() {
                    gate(Counts::Finish);
                    return Ok(out);
                }
                gate(Counts::Lap);
                lap += 1;
                for (t, trigger) in lines.iter_mut().zip(&track.triggers) {
                    t.armed = trigger.is_checkpoint();
                }
            }
        }
    }
    Err(format!(
        "the line does not reach the finish: it passes {passed} checkpoints and ends {lap} laps of {}",
        world.laps()
    ))
}
