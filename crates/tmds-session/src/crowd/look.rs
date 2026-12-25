//! How a crowd looks: a colour for each try by one of the numbers in its row, and whether their lines are driven.

use serde::{Deserialize, Serialize};

use super::Crowd;
use crate::lines::{Gradient, PRESETS, RAMP};

/// What the colours of a crowd stand for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrowdBy {
    /// The better, the brighter.
    #[default]
    Rank,
    /// When in the training: the later, the brighter.
    Training,
    /// The race time: the faster, the brighter. Whoever has not finished is grey.
    Time,
    /// The more points, the brighter.
    Points,
    /// As they are painted.
    Paint,
}

pub const CROWD_BY: [CrowdBy; 5] = [
    CrowdBy::Rank,
    CrowdBy::Training,
    CrowdBy::Time,
    CrowdBy::Points,
    CrowdBy::Paint,
];

/// Of whoever has no value.
const NONE: [u8; 3] = [95, 95, 105];

/// How a crowd is shown. It is not undone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrowdLook {
    pub by: CrowdBy,
    /// Whether the ways they drive are drawn.
    pub lines: bool,
}

/// How the person likes trainings to be shown: the next one that is opened begins like this. Their own, whatever is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrowdTaste {
    pub look: CrowdLook,
    /// How many tries; `None`: the usual number, also after somebody has chosen all of a small training.
    pub most: Option<usize>,
}

/// From 0 for the lowest value to 1 for the highest. The outermost ones share their colours, or a single try that is far off would take them from all others.
fn shares(values: &[Option<f64>]) -> Vec<Option<f32>> {
    let mut there: Vec<f64> = values.iter().flatten().copied().collect();
    there.sort_by(f64::total_cmp);
    let at = |share: f64| {
        let i = (there.len().saturating_sub(1)) as f64 * share;
        there.get(i.round() as usize).copied().unwrap_or(0.0)
    };
    let (low, high) = (at(0.01), at(0.99));
    let share = |v: f64| {
        if high > low {
            ((v - low) / (high - low)).clamp(0.0, 1.0) as f32
        } else {
            1.0
        }
    };
    values.iter().map(|v| v.map(share)).collect()
}

impl CrowdBy {
    /// In a list of choices.
    pub fn name(self) -> &'static str {
        match self {
            Self::Rank => "Best to worst",
            Self::Training => "Early to late",
            Self::Time => "Race time",
            Self::Points => "Points",
            Self::Paint => "Their paint",
        }
    }

    /// What the darkest and the brightest colour stand for; `None` without colours.
    pub fn ends(self) -> Option<[&'static str; 2]> {
        Some(match self {
            Self::Rank => ["worst", "best"],
            Self::Training => ["first", "last"],
            Self::Time => ["slowest", "fastest"],
            Self::Points => ["fewest", "most"],
            Self::Paint => return None,
        })
    }

    /// The colours from the lowest value to the highest. They get brighter all the way, so everybody can read them.
    pub fn ramp() -> [[u8; 3]; RAMP] {
        let gradient = Gradient {
            stops: PRESETS[2].stops(),
            ..Gradient::default()
        };
        gradient.ramp()
    }

    /// A colour for each try of the pack; empty for their paint.
    pub(super) fn colours(self, c: &Crowd) -> Vec<[u8; 3]> {
        let rows = c.pack.rows();
        let last = rows.len().saturating_sub(1).max(1) as f32;
        let numbers = 0..rows.len() as u32;
        let shares = match self {
            Self::Rank => numbers
                .map(|i| Some(1.0 - c.rank(i) as f32 / last))
                .collect(),
            Self::Training => numbers.map(|i| Some(i as f32 / last)).collect(),
            Self::Time => {
                let time = |r: &tmds_sim::pack::Row| r.finish_time.map(|t| -f64::from(t));
                shares(&rows.iter().map(time).collect::<Vec<_>>())
            }
            Self::Points => {
                let points = |r: &tmds_sim::pack::Row| Some(f64::from(r.points));
                shares(&rows.iter().map(points).collect::<Vec<_>>())
            }
            Self::Paint => return Vec::new(),
        };
        let ramp = Self::ramp();
        let colour = |s: Option<f32>| match s {
            Some(s) => ramp[(s * (RAMP - 1) as f32).round() as usize],
            None => NONE,
        };
        shares.into_iter().map(colour).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_is_far_off_takes_no_colours_from_the_others() {
        let mut values: Vec<Option<f64>> = (0..1000).map(|i| Some(f64::from(i))).collect();
        values.push(Some(1.0e9));
        values.push(None);
        let all = shares(&values);
        assert_eq!((all[0], all[1000], all[1001]), (Some(0.0), Some(1.0), None));
        let middle = all[500].expect("a value");
        assert!((middle - 0.5).abs() < 0.02, "{middle}");
        // All the same, or none at all.
        assert_eq!(shares(&[Some(3.0); 3]), [Some(1.0); 3]);
        assert_eq!(shares(&[None; 2]), [None; 2]);
    }
}
