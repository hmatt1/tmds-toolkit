//! Playback: clock, poses, interpolation, speed and path (`docs/formats/ghosts.md` 2.5, 4, 5, 8). Nothing here allocates
//! except [`Ghost::distances_u`].

use std::ops::RangeInclusive;

use super::file::{Ghost, GhostRecord};
use super::record::{flags, shown_matrix};
use super::{RECORDS_PER_SECOND, REFRESH_RATE, TICK};
use crate::cars::CarPose;
use crate::tracks::fx;

/// Longer steps between two records are jumps (a return to a checkpoint), never interpolated: 4 u, fx32 raw. An
/// empirical limit (860 km/h).
pub const MAX_INTERPOLATED_STEP: i32 = 4 << 12;
/// The same for the up and forward rows: a row that changes by more than this between two records (2048 raw, 29 degrees)
/// is a jump too, because a return to a checkpoint can be a short step with a large turn. Also empirical, twice the ROM's
/// largest change. With [`super::MAX_ROW_DOT`] it keeps every matrix in between far from collapsing.
pub const MAX_INTERPOLATED_TURN: i32 = 2048;
/// `FX32_CONST(3.6)`, the speedometer's u/s to km/h.
const KMH: i32 = 14746;

/// What to show between two records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Interpolation {
    /// The last record, as the game.
    #[default]
    Off,
    /// An addition of this toolkit, for slow motion: straight lines between records, except across jumps.
    Linear,
}

/// The clock after `seconds` of real time at a playback `speed` (1 = the game's, negative = backwards), kept within
/// `range`: usually 0 to the longest [`Ghost::last_tick`]. All ghosts of a race share one clock.
///
/// The result is always finite and in the range, whatever comes in: a clock that is `NaN` starts again at the range's start,
/// a step that is `NaN` counts as none, and a range that is empty or `NaN` is its start (or 0).
pub fn advance_ticks(ticks: f64, seconds: f64, speed: f64, range: RangeInclusive<f64>) -> f64 {
    let (start, end) = (*range.start(), *range.end());
    let start = if start.is_finite() { start } else { 0.0 };
    // `max` and `min` ignore a NaN.
    let end = end.min(f64::MAX).max(start);
    let end = if range.end().is_nan() { start } else { end };
    let within = |t: f64| {
        if t.is_nan() {
            start
        } else {
            t.clamp(start, end)
        }
    };
    let step = seconds * speed * RECORDS_PER_SECOND;
    within(within(ticks) + if step.is_nan() { 0.0 } else { step })
}

/// The turn of each wheel (fx32 raw radians, for [`CarPose::spin`]) after rolling `distance_u`, with the radii of
/// [`crate::cars::CarRig::radius`] (fx32 raw u). **Not what the game shows** in a replay, where wheels turn backwards at a
/// fixed rate: an addition for a detailed view, to be labelled as one.
///
/// Feed it from [`Ghost::distances_u`], between two records by interpolating the distances. Those only grow, so a car that
/// reverses still rolls forwards. A radius of 0 or less, or a distance that is not finite, gives 0.
pub fn roll_wheels(distance_u: f64, radius: [i32; 4]) -> [i32; 4] {
    radius.map(|r| {
        let angle = distance_u / fx::to_f64(r);
        if r <= 0 || !angle.is_finite() {
            return 0;
        }
        let raw = (angle.rem_euclid(std::f64::consts::TAU) * 4096.0) as i32;
        raw.min(fx::TWO_PI - 1)
    })
}

/// The speed the game computes from two positions one update apart (`Player::update`), fx32 raw u/s.
pub fn speed_between(from: [i32; 3], to: [i32; 3]) -> i32 {
    fx::mag(fx::scale3(fx::sub3(to, from), REFRESH_RATE))
}

/// The distance between two positions in u, without the console's overflow.
fn distance_u(a: [i32; 3], b: [i32; 3]) -> f64 {
    let sq = |i: usize| (fx::to_f64(b[i]) - fx::to_f64(a[i])).powi(2);
    (sq(0) + sq(1) + sq(2)).sqrt()
}

fn lerp(a: i32, b: i32, t: f64) -> i32 {
    // The cast saturates.
    (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as i32
}

fn lerp3(a: [i32; 3], b: [i32; 3], t: f64) -> [i32; 3] {
    std::array::from_fn(|i| lerp(a[i], b[i], t))
}

impl GhostRecord {
    /// How far the end of the up or the forward row moves to the next record, whichever is more; 1 = a row's length.
    fn largest_turn(&self, next: &Self) -> f64 {
        let (a, b) = (self.state().packed.m, next.state().packed.m);
        distance_u(a[1], b[1]).max(distance_u(a[2], b[2]))
    }

    /// The car as recorded. Use it with [`crate::cars::PoseSource::Recording`]. The wheels' turn is not recorded: this is
    /// the game's fixed, backward rate. For wheels that roll with the road, replace [`CarPose::spin`] by [`roll_wheels`].
    /// See [`Ghost::has_detail`] for recordings without suspension.
    pub fn pose(&self) -> CarPose {
        let s = self.state();
        CarPose::recorded(
            self.matrix(),
            s.lean_raw(),
            s.steering_raw(),
            s.wheel_angle,
            s.compressions,
        )
    }
}

impl Ghost {
    /// The pose of a record, `None` past the end.
    pub fn pose(&self, record: usize) -> Option<CarPose> {
        self.records().get(record).map(GhostRecord::pose)
    }

    /// The record on screen at a clock time: the first before 0, the last after the end. `None` only for a ghost without
    /// records.
    pub fn shown_record(&self, ticks: f64) -> Option<usize> {
        let last = self.records().len().checked_sub(1)?;
        // The cast takes NaN and negative values to 0 and saturates.
        Some((ticks as usize).min(last))
    }

    /// The clock time of the last record, in ticks: from there on the car stands still. 0 for a ghost without records.
    pub fn last_tick(&self) -> f64 {
        self.records().len().saturating_sub(1) as f64
    }

    /// Whether the clock has gone past the last record, so that the car only stands where the recording ends.
    pub fn is_past_end(&self, ticks: f64) -> bool {
        self.records().is_empty() || ticks > self.last_tick()
    }

    /// The pose at a clock time in ticks. `None` only for a ghost without records.
    pub fn pose_at(&self, ticks: f64, interpolation: Interpolation) -> Option<CarPose> {
        let i = self.shown_record(ticks)?;
        let pose = self.pose(i)?;
        let t = ticks - i as f64;
        let between = interpolation == Interpolation::Linear && t > 0.0 && t < 1.0;
        let Some(next) = self.records().get(i + 1).filter(|_| between) else {
            return Some(pose);
        };
        if self.is_jump(i + 1) {
            return Some(pose);
        }
        let (a, b) = (self.records().get(i)?.state(), next.state());
        let row = |r: usize| lerp3(a.packed.m[r], b.packed.m[r], t);
        let to = next.pose();
        let turned = if next.flags() & flags::MOVED != 0 {
            // Backwards by less than one step, so one wrap is enough.
            let w = lerp(pose.spin[0], pose.spin[0] - 0x800, t);
            if w < 0 { w + fx::TWO_PI } else { w }
        } else {
            pose.spin[0]
        };
        Some(CarPose {
            matrix: shown_matrix(row(1), row(2), row(3)).unwrap_or(pose.matrix),
            body_roll: lerp(pose.body_roll, to.body_roll, t),
            steering: lerp(pose.steering, to.steering, t),
            spin: [turned; 4],
            compression: std::array::from_fn(|w| lerp(pose.compression[w], to.compression[w], t)),
        })
    }

    /// Whether the car jumps from the record before to this one: an absolute position, a step longer than
    /// [`MAX_INTERPOLATED_STEP`], or a turn of more than [`MAX_INTERPOLATED_TURN`]. False for record 0 and past the end.
    pub fn is_jump(&self, record: usize) -> bool {
        let Some([a, b]) = record
            .checked_sub(1)
            .and_then(|i| self.records().get(i..=record))
        else {
            return false;
        };
        b.flags() & flags::POSITION_ABSOLUTE != 0
            || distance_u(a.position(), b.position()) > fx::to_f64(MAX_INTERPOLATED_STEP)
            || a.largest_turn(b) > fx::to_f64(MAX_INTERPOLATED_TURN)
    }

    /// The race time of a clock time, fx32 raw seconds, in whole ticks. It stops at the finish time, or where the recording
    /// ends if that comes first: it never runs on while the car stands still.
    ///
    /// So a damaged ghost never shows its finish time here, nor do the two medal ghosts that are 1 and 16 records short of
    /// it ([`Ghost::reaches_finish_time`]). The official time is always [`super::GhostHeader::finish_time`].
    ///
    /// The game's own clock already shows one tick more while a record is on screen; its checkpoint and finish times do
    /// not.
    pub fn race_time_raw(&self, ticks: f64) -> i32 {
        let finish = match self.header().finish_time {
            0 => i32::MAX,
            t => i32::try_from(t).unwrap_or(i32::MAX),
        };
        // At most MAX_RECORDS ticks, which fit. `min` takes the last record for a NaN, so that goes first.
        let ticks = if ticks.is_nan() { 0.0 } else { ticks };
        ((ticks.min(self.last_tick()) as i32).max(0) * TICK).min(finish)
    }

    /// The record of a race time (fx32 raw seconds), whether the recording has it or not. 0 for negative times.
    pub fn record_at(time_raw: i32) -> usize {
        usize::try_from(time_raw / TICK).unwrap_or(0)
    }

    /// The speed at a record by the game's formula (fx32 raw u/s), from the step that led to it. 0 at record 0, where the
    /// game measures from the start line instead. `None` past the end.
    pub fn speed_raw(&self, record: usize) -> Option<i32> {
        let here = self.records().get(record)?;
        Some(match record.checked_sub(1) {
            None => 0,
            Some(i) => speed_between(self.records().get(i)?.position(), here.position()),
        })
    }

    /// What the game's speedometer shows at a record, km/h.
    pub fn speed_kmh(&self, record: usize) -> Option<i32> {
        self.speed_raw(record).map(|v| fx::mul(v, KMH) >> 12)
    }

    /// The driven path: the car's origin per record, fx32 raw u.
    pub fn positions(&self) -> impl ExactSizeIterator<Item = [i32; 3]> + '_ {
        self.records().iter().map(GhostRecord::position)
    }

    /// The distance driven up to each record, in u. Jumps do not count.
    pub fn distances_u(&self) -> Vec<f64> {
        let mut sum = 0.0;
        (0..self.records().len())
            .map(|i| {
                sum += self.step_u(i);
                sum
            })
            .collect()
    }

    /// The length of the whole path in u, the coasting after the finish included. Jumps do not count.
    pub fn length_u(&self) -> f64 {
        (0..self.records().len()).map(|i| self.step_u(i)).sum()
    }

    fn step_u(&self, record: usize) -> f64 {
        match record
            .checked_sub(1)
            .and_then(|i| self.records().get(i..=record))
        {
            Some([a, b]) if !self.is_jump(record) => distance_u(a.position(), b.position()),
            _ => 0.0,
        }
    }
}
