//! Checkpoint times, laps and differences, all from the header as the HUD has them (`docs/formats/ghosts.md` 6).

use super::GhostError;
use super::file::Ghost;
use crate::tracks::HudTime;

/// A place where the clock is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SplitPoint {
    /// A checkpoint by its number, which is **not** its place in the driving order. Laps count from 0.
    Checkpoint {
        lap: u32,
        checkpoint: u32,
    },
    /// The start line at the end of a lap that is not the last.
    LapEnd {
        lap: u32,
    },
    Finish,
}

/// A point with its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub point: SplitPoint,
    /// Race time, fx32 raw seconds.
    pub time_raw: u32,
}

/// A race time compared with a ghost's, as the HUD shows it at a checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitDifference {
    /// Time - the ghost's time, fx32 raw seconds. Negative or 0: ahead.
    pub raw: i32,
}

impl SplitDifference {
    /// The HUD shows a tie as ahead, "-0:00.00".
    pub fn is_ahead(self) -> bool {
        self.raw <= 0
    }

    /// The digits under the sign: cut off, not rounded.
    pub fn digits(self) -> HudTime {
        HudTime::from_raw(self.raw.saturating_abs())
    }
}

impl std::fmt::Display for SplitDifference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}",
            if self.is_ahead() { '-' } else { '+' },
            self.digits()
        )
    }
}

/// `raceHudShowSplitGhost`: a race time (fx32 raw seconds) minus the ghost's.
pub fn split_difference(time_raw: u32, ghost_time_raw: u32) -> SplitDifference {
    SplitDifference {
        raw: time_raw.wrapping_sub(ghost_time_raw) as i32,
    }
}

/// Two ghosts at one point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitComparison {
    pub point: SplitPoint,
    pub time_raw: u32,
    pub other_time_raw: u32,
    /// The first ghost's time minus the other's.
    pub difference: SplitDifference,
}

/// `ghost` against `other` at every point both have a time for, in `ghost`'s driving order.
///
/// # Errors
/// [`GhostError::Mismatch`] when their laps or checkpoint counts differ: they are of different tracks.
pub fn compare_splits(ghost: &Ghost, other: &Ghost) -> Result<Vec<SplitComparison>, GhostError> {
    let shape = |g: &Ghost| (g.header().lap_count, g.header().checkpoint_count);
    let (a, b) = (shape(ghost), shape(other));
    if a != b {
        return Err(GhostError::Mismatch(format!(
            "ghosts of different tracks: {} laps with {} checkpoints against {} with {}",
            a.0, a.1, b.0, b.1
        )));
    }
    Ok(ghost
        .splits()
        .into_iter()
        .filter_map(|s| {
            let other_time_raw = other.time_at(s.point)?;
            Some(SplitComparison {
                point: s.point,
                time_raw: s.time_raw,
                other_time_raw,
                difference: split_difference(s.time_raw, other_time_raw),
            })
        })
        .collect())
}

impl Ghost {
    /// `getCheckpointTime`: fx32 raw seconds, 0 for a time that is not set or not in the table. `lap` counts from 0 and
    /// is the lap **after** crossing: at the start line of a multilap track the lap has already moved on, and the last
    /// checkpoint number means the lap before.
    pub fn checkpoint_time(&self, checkpoint: u32, lap: u32) -> u32 {
        let count = self.header().checkpoint_count;
        let row = if checkpoint == count.wrapping_sub(1) && lap != 0 {
            lap - 1
        } else {
            lap
        };
        let i = row.wrapping_mul(count).wrapping_add(checkpoint);
        self.table_entry(i)
    }

    fn table_entry(&self, i: u32) -> u32 {
        let i = crate::bytes::usize_from(i);
        self.checkpoint_times().get(i).copied().unwrap_or(0)
    }

    /// Whether the last checkpoint of each lap is the start line, which decides what [`Ghost::splits`] calls a lap's end.
    ///
    /// The file does not say so. After [`Ghost::with_track`] it is the track's; before, it is a guess: the time of the last
    /// lap's end is never stored, so that entry is 0. The guess is right for all medal ghosts, but a recording that ends
    /// before its last checkpoint would look the same.
    pub fn is_multilap(&self) -> bool {
        self.multilap
    }

    /// The time at a point, `None` when it is not set or not on this track.
    pub fn time_at(&self, point: SplitPoint) -> Option<u32> {
        self.time_if(point, self.is_multilap())
    }

    pub(super) fn time_if(&self, point: SplitPoint, multilap: bool) -> Option<u32> {
        let h = self.header();
        let line = h.checkpoint_count.wrapping_sub(1);
        let entry = |lap: u32, checkpoint: u32| {
            (lap < h.lap_count && checkpoint < h.checkpoint_count)
                .then(|| self.table_entry(lap * h.checkpoint_count + checkpoint))
        };
        let time = match point {
            SplitPoint::Finish => Some(h.finish_time),
            // The last lap ends at the finish.
            SplitPoint::LapEnd { lap } if multilap && lap < h.lap_count.saturating_sub(1) => {
                entry(lap, line)
            }
            SplitPoint::LapEnd { .. } => None,
            SplitPoint::Checkpoint { checkpoint, .. } if multilap && checkpoint == line => None,
            SplitPoint::Checkpoint { lap, checkpoint } => entry(lap, checkpoint),
        };
        time.filter(|&t| t != 0)
    }

    /// Every time that is set, in driving order (sorted by time), the finish included.
    pub fn splits(&self) -> Vec<Split> {
        let h = self.header();
        let multilap = self.is_multilap();
        let points = (0..h.lap_count)
            .flat_map(|lap| (0..h.checkpoint_count).map(move |c| (lap, c)))
            // One per table entry, so hostile counts end here.
            .take(self.checkpoint_times().len())
            .map(|(lap, checkpoint)| {
                if multilap && checkpoint + 1 == h.checkpoint_count {
                    SplitPoint::LapEnd { lap }
                } else {
                    SplitPoint::Checkpoint { lap, checkpoint }
                }
            })
            .chain([SplitPoint::Finish]);
        let mut splits: Vec<Split> = points
            .filter_map(|point| {
                Some(Split {
                    point,
                    time_raw: self.time_at(point)?,
                })
            })
            .collect();
        splits.sort_by_key(|s| s.time_raw);
        splits
    }

    /// How long each lap took, fx32 raw seconds: the last one ends at the finish. Empty when a lap's end is not set.
    pub fn lap_times(&self) -> Vec<u32> {
        let mut ends: Vec<u32> = Vec::new();
        if self.is_multilap() {
            for lap in 0..self.header().lap_count.saturating_sub(1) {
                match self.time_at(SplitPoint::LapEnd { lap }) {
                    Some(t) => ends.push(t),
                    None => return Vec::new(),
                }
            }
        }
        ends.extend(self.time_at(SplitPoint::Finish));
        let starts = std::iter::once(0).chain(ends.iter().copied());
        ends.iter()
            .zip(starts)
            .map(|(e, s)| e.saturating_sub(s))
            .collect()
    }
}
