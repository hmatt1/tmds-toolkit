//! A ghost's path through its track's triggers, by the game's race rules (`docs/formats/ghosts.md` 6, 7.2;
//! `docs/formats/tracks.md` 5.6): which record passes which checkpoint, and how that agrees with the ghost's own times.

use super::file::Ghost;
use super::splits::SplitPoint;
use super::{GhostError, REFRESH_RATE, TICK};
use crate::pieces::{Environment, Role};
use crate::tracks::fx::{self, Mtx43};
use crate::tracks::{Track, TriggerKind};

/// `triggerLookAhead`: a trigger is tested at a point this far ahead of the car, along its movement (fx32 raw u).
pub fn trigger_look_ahead(environment: Environment) -> i32 {
    match environment {
        Environment::Stadium => 0x3000,
        Environment::Desert => 0x3800,
        Environment::Rally => 0x2000,
    }
}

/// The path passes a point of the race.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crossing {
    pub point: SplitPoint,
    /// The first record whose test point is past the trigger. The car itself is still 2 to 3.5 u before it.
    pub record: usize,
    /// The ghost's own time for the point (fx32 raw seconds), if it has one.
    pub time_raw: Option<u32>,
}

impl Crossing {
    /// By how many ticks the ghost's own time is later than its car.
    pub fn clock_ahead_ticks(&self) -> Option<i64> {
        let ticks = i64::from(self.time_raw? / TICK as u32);
        Some(ticks - i64::try_from(self.record).ok()?)
    }
}

/// What a ghost's path does on its track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackRun {
    /// In driving order. The finish, if reached, is the last.
    pub crossings: Vec<Crossing>,
}

impl TrackRun {
    /// The crossing that ends the race. `None`: the recording ends before the car reaches the finish.
    pub fn finish(&self) -> Option<&Crossing> {
        self.crossings
            .last()
            .filter(|c| c.point == SplitPoint::Finish)
    }

    /// How far the ghost's times run ahead of its car at the last point it reaches, in ticks: that much earlier than
    /// its own time it arrives there when played as the game does. 0 or -1 for most ghosts; nine medal ghosts have a
    /// clock that drifts away (7.3).
    pub fn clock_ahead_ticks(&self) -> Option<i64> {
        self.crossings.last()?.clock_ahead_ticks()
    }
}

/// `FX_Sqrt`.
fn sqrt(x: i32) -> i32 {
    match u64::try_from(x) {
        Ok(x) => ((u64::from(fx::isqrt_u64(x << 32)) + 0x200) >> 10) as i32,
        Err(_) => 0,
    }
}

/// `FxVec3::dot`.
fn dot(a: [i32; 3], b: [i32; 3]) -> i32 {
    let sum = (0..3).fold(0i64, |s, i| {
        s.wrapping_add(i64::from(a[i]).wrapping_mul(i64::from(b[i])))
    });
    (sum.wrapping_add(0x800) >> 12) as i32
}

/// `mtxInvert43`: the identity for a (nearly) singular matrix.
fn invert(m: &Mtx43) -> Mtx43 {
    let longest = (0..3).map(|r| dot(m.m[r], m.m[r])).max().unwrap_or(0);
    let scale = sqrt(longest);
    let inv_scale = match fx::div(fx::ONE, scale) {
        Some(s) if scale >= 4 => s,
        _ => return Mtx43::IDENTITY,
    };
    let [a, b, c] = [0, 1, 2].map(|r: usize| fx::scale3(m.m[r], inv_scale));
    let minor = |p: i32, q: i32, r: i32, s: i32| fx::mul(p, q).wrapping_sub(fx::mul(r, s));
    // Column 0 first: the determinant is made from it.
    let i00 = minor(b[1], c[2], c[1], b[2]);
    let i10 = minor(b[2], c[0], b[0], c[2]);
    let i20 = minor(b[0], c[1], c[0], b[1]);
    let det = fx::mul(a[0], i00)
        .wrapping_add(fx::mul(a[1], i10))
        .wrapping_add(fx::mul(a[2], i20));
    let inv_det = match fx::div(inv_scale, det) {
        Some(d) if det.wrapping_abs() >= 4 => d,
        _ => return Mtx43::IDENTITY,
    };
    let rows = [
        [
            i00,
            minor(c[1], a[2], a[1], c[2]),
            minor(a[1], b[2], b[1], a[2]),
        ],
        [
            i10,
            minor(a[0], c[2], c[0], a[2]),
            minor(b[0], a[2], a[0], b[2]),
        ],
        [
            i20,
            minor(c[0], a[1], a[0], c[1]),
            minor(a[0], b[1], b[0], a[1]),
        ],
    ]
    .map(|r| fx::scale3(r, inv_det));
    let t = m.m[3];
    let back = std::array::from_fn(|col| {
        fx::mul(rows[0][col], t[0])
            .wrapping_neg()
            .wrapping_sub(fx::mul(rows[1][col], t[1]))
            .wrapping_sub(fx::mul(rows[2][col], t[2]))
    });
    Mtx43 {
        m: [rows[0], rows[1], rows[2], back],
    }
}

/// `TriggerPlane` with the inside flag of `CheckpointTrigger::testPoint`.
struct Plane {
    centre: [i32; 3],
    normal: [i32; 3],
    distance: i32,
    radius: i32,
    inverse: Mtx43,
    side: i32,
    inside: bool,
}

impl Plane {
    fn new(m: &Mtx43) -> Option<Self> {
        let normal = fx::normalize(m.m[2])?;
        let centre = m.m[3];
        let half = |r: usize| fx::mul(fx::mag(m.m[r]), 0x800);
        Some(Self {
            centre,
            normal,
            distance: dot(normal, centre).wrapping_neg(),
            radius: fx::mag([half(0), half(1), 0]),
            inverse: invert(m),
            side: 0,
            inside: false,
        })
    }

    fn side_of(&self, p: [i32; 3]) -> i32 {
        self.distance.wrapping_add(dot(self.normal, p)).signum()
    }

    /// `recordSide`, by `resetPoint`.
    fn reset(&mut self, p: [i32; 3]) {
        self.side = self.side_of(p);
        self.inside = false;
    }

    /// `testPoint`: whether `onEnter` runs.
    fn enters(&mut self, p: [i32; 3]) -> bool {
        let side = self.side_of(p);
        let changed = side != self.side;
        self.side = side;
        // FX32_CONST(0.55).
        let half = 2253;
        let crossed = changed && fx::mag(fx::sub3(self.centre, p)) <= self.radius && {
            let q = self.inverse.mul_vec43(p);
            q[0].wrapping_abs() < half && q[1].wrapping_abs() < half
        };
        let enter = crossed && !self.inside;
        self.inside = crossed;
        enter
    }
}

/// The point `triggerListUpdate` tests for a car that moved from `from` to `to`.
fn test_point(from: [i32; 3], to: [i32; 3], look_ahead: i32) -> Option<[i32; 3]> {
    let velocity = fx::scale3(fx::sub3(to, from), REFRESH_RATE);
    Some(fx::add3(
        to,
        fx::scale3(fx::normalize(velocity)?, look_ahead),
    ))
}

/// Whether the track's start is a line that also ends each lap.
///
/// # Errors
/// [`GhostError::Mismatch`] when the ghost's laps or checkpoints are not the track's.
fn multilap(ghost: &Ghost, track: &Track) -> Result<bool, GhostError> {
    let placement = &track.placement;
    let h = ghost.header();
    let (laps, count) = (h.lap_count, h.checkpoint_count);
    let (track_laps, track_count) = (
        u32::from(track.table.lap_count),
        u32::from(placement.checkpoint_count),
    );
    if (laps, count) != (track_laps, track_count) {
        return Err(GhostError::Mismatch(format!(
            "the ghost has {laps} laps with {count} checkpoints, {} has {track_laps} with {track_count}",
            track.source.name()
        )));
    }
    Ok(placement
        .start
        .and_then(|i| placement.pieces.get(i))
        .is_some_and(|p| p.has_role(Role::Multilap)))
}

impl Ghost {
    /// The same ghost with [`Ghost::is_multilap`] taken from its track instead of guessed. Do this wherever the track is
    /// at hand, before asking for splits or laps.
    ///
    /// # Errors
    /// [`GhostError::Mismatch`] when the ghost's laps or checkpoints are not the track's.
    pub fn with_track(mut self, track: &Track) -> Result<Self, GhostError> {
        self.multilap = multilap(&self, track)?;
        Ok(self)
    }
}

/// Drives a ghost through its track's triggers: `triggerListUpdate`, `RaceState::onCheckpoint` and `onFinishLine`, in the
/// game's fixed-point arithmetic. The recorded positions are up to 15 raw off the real car's, so a crossing can be one
/// record off.
///
/// The car comes from the track's start matrix, so record 0 is tested along the small step from there. A car that has not moved
/// looks towards +z, whichever way it faces.
///
/// A jump ([`Ghost::is_jump`]) is a return to a checkpoint: `LocalPlayer::reset` stops the car and records on which side of every
/// trigger it now stands. So jumping past a trigger does not count. In the same update the car makes a first step, and the game
/// tests the triggers along it. That step is the **next** record, because the game records before it moves the car: the
/// jump's own record is a place where nothing is tested. A return of less than a jump looks like driving.
///
/// # Errors
/// [`GhostError::Mismatch`] when the ghost's laps or checkpoints are not the track's.
pub fn run_track(ghost: &Ghost, track: &Track) -> Result<TrackRun, GhostError> {
    let multilap = multilap(ghost, track)?;
    let placement = &track.placement;
    let (laps, count) = (ghost.header().lap_count, ghost.header().checkpoint_count);
    let look_ahead = trigger_look_ahead(placement.environment);

    struct Armed {
        plane: Plane,
        kind: TriggerKind,
        armed: bool,
    }
    let mut triggers = placement
        .triggers
        .iter()
        .map(|t| {
            Some(Armed {
                plane: Plane::new(&t.matrix)?,
                kind: t.kind,
                armed: true,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            GhostError::Mismatch(format!("{}: a trigger has no plane", track.source.name()))
        })?;

    let mut crossings = Vec::new();
    let Some(first) = ghost.records().first() else {
        return Ok(TrackRun { crossings });
    };
    // Where the car comes from: `Player::reset` puts it on the start matrix.
    let mut before = track
        .start
        .as_ref()
        .map_or(first.position(), |s| s.matrix.m[3]);
    for t in &mut triggers {
        t.plane.reset(before);
    }

    let mut passed = 0u32;
    let mut lap = 0u32;
    // `skipFinishLine`: the first crossing only leaves the start.
    let mut skip = true;
    for (record, here) in ghost.positions().enumerate() {
        if ghost.is_jump(record) {
            for t in &mut triggers {
                t.plane.reset(here);
            }
            before = here;
            continue;
        }
        let point = test_point(before, here, look_ahead);
        before = here;
        let Some(point) = point else { continue };
        for k in 0..triggers.len() {
            if !triggers[k].plane.enters(point) {
                continue;
            }
            let mut cross = |point| {
                crossings.push(Crossing {
                    point,
                    record,
                    time_raw: ghost.time_if(point, multilap),
                });
            };
            match triggers[k].kind {
                TriggerKind::Checkpoint { number } => {
                    if std::mem::take(&mut triggers[k].armed) {
                        passed += 1;
                        cross(SplitPoint::Checkpoint {
                            lap,
                            checkpoint: u32::from(number),
                        });
                    }
                }
                TriggerKind::Finish if !multilap => {
                    if passed == count {
                        cross(SplitPoint::Finish);
                        return Ok(TrackRun { crossings });
                    }
                }
                TriggerKind::Finish => {
                    if std::mem::take(&mut skip) {
                        continue;
                    }
                    let missed = triggers
                        .iter()
                        .any(|t| t.armed && matches!(t.kind, TriggerKind::Checkpoint { .. }));
                    if missed {
                        continue;
                    }
                    if lap + 1 >= laps {
                        cross(SplitPoint::Finish);
                        return Ok(TrackRun { crossings });
                    }
                    cross(SplitPoint::LapEnd { lap });
                    lap += 1;
                    for t in &mut triggers {
                        t.armed = true;
                    }
                }
            }
        }
    }
    Ok(TrackRun { crossings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_roots() {
        for (x, want) in [(-1, 0), (0, 0), (0x1000, 0x1000), (0x4000, 0x2000)] {
            assert_eq!(sqrt(x), want);
        }
        assert_eq!(
            sqrt(i32::MAX),
            (f64::from(i32::MAX) / 4096.0).sqrt().mul_add(4096.0, 0.5) as i32
        );
    }

    #[test]
    fn inverses_undo_their_matrix() {
        let (s, c) = fx::sin_cos(0x900).unwrap();
        let mut m = Mtx43::rot_y(s, c);
        m.m[0] = fx::scale3(m.m[0], 0x8000);
        m.m[1] = fx::scale3(m.m[1], 0x4000);
        m.m[3] = [0x12345, 0x6789, -0x23456];
        let p = m.mul_vec43([0x400, -0x300, 0]);
        let q = invert(&m).mul_vec43(p);
        for (a, b) in q.iter().zip([0x400, -0x300, 0]) {
            assert!((a - b).abs() < 0x20, "{q:?}");
        }
        assert_eq!(invert(&Mtx43::default()), Mtx43::IDENTITY);
        let mut flat = Mtx43::IDENTITY;
        flat.m[1] = flat.m[0];
        assert_eq!(invert(&flat), Mtx43::IDENTITY);
    }

    #[test]
    fn a_plane_is_entered_once_per_crossing_and_only_inside() {
        // 8 u wide and high, facing +Z, at the origin.
        let mut m = Mtx43::IDENTITY;
        m.m[0][0] = 0x8000;
        m.m[1][1] = 0x8000;
        let mut p = Plane::new(&m).unwrap();
        p.reset([0, 0, -0x1000]);
        assert!(!p.enters([0, 0, -0x800]));
        assert!(p.enters([0, 0, 0x800]));
        // Straight back: still counted as inside from the record before. After a record without a change it counts.
        assert!(!p.enters([0, 0, -0x800]));
        assert!(!p.enters([0, 0, -0x900]));
        assert!(p.enters([0, 0, 0x800]));
        // 0.55 of the width is 4.4 u.
        p.reset([0x4500, 0, -1]);
        assert!(p.enters([0x4500, 0, 1]));
        p.reset([0x4700, 0, -1]);
        assert!(!p.enters([0x4700, 0, 1]));
    }
}
