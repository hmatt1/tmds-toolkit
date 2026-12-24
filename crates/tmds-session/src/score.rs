//! What a finished drive is rated by: its time, or on a platform track how often the car was put back (`docs/studio/more-tracks.md` 1). Whoever compares
//! two drives asks here, so that a platform track is nowhere rated by its time alone.

use tmds_core::tracks::{HudTime, Medals, TrackKind, TrackSource};
use tmds_sim::World;

use crate::drive::{Grade, Wheel};
use crate::kept::LastDrive;
use crate::race::Race;
use crate::runs::Driven;

/// A finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score {
    pub time_raw: i32,
    /// How often X put the car back to a checkpoint. Only on a platform track, where that is what counts.
    pub retries: Option<u32>,
}

impl Score {
    /// Less is better: fewer retries, and of as many the faster drive. The game knows only the first; the second is ours.
    pub fn rank(self) -> (u32, i32) {
        (self.retries.unwrap_or(0), self.time_raw)
    }

    /// "0:42.10", or on a platform track "2 retries, 0:42.10".
    pub fn text(self) -> String {
        let time = HudTime::from_raw(self.time_raw);
        match self.retries {
            Some(n) => format!("{}, {time}", retries_text(n)),
            None => time.to_string(),
        }
    }

    /// What was missing for the next medal: "0:01.00 slower than gold", "1 retry fewer is silver". `goals` as [`Race::goals`] has them.
    pub fn missing(self, goals: &[(Grade, u32)]) -> Option<String> {
        let Some(retries) = self.retries else {
            // As fast as a medal's time is not enough, as in the game.
            let time = self.time_raw.unsigned_abs();
            let (g, goal) = goals.iter().find(|(_, goal)| time >= *goal)?;
            let by = i32::try_from(time - goal).unwrap_or(i32::MAX);
            return Some(format!(
                "{} slower than {}",
                HudTime::from_raw(by),
                g.name()
            ));
        };
        let (g, goal) = goals.iter().find(|(_, goal)| retries > *goal)?;
        let by = match retries - goal {
            1 => "1 retry".to_owned(),
            n => format!("{n} retries"),
        };
        Some(format!("{by} fewer is {}", g.name()))
    }
}

impl LastDrive {
    /// Its finish, if it has got there.
    pub fn score(&self) -> Option<Score> {
        let retries = self.retries;
        self.time_raw.map(|time_raw| Score { time_raw, retries })
    }
}

/// "no retries", "1 retry", "2 retries".
pub fn retries_text(n: u32) -> String {
    match n {
        0 => "no retries".into(),
        1 => "1 retry".into(),
        n => format!("{n} retries"),
    }
}

/// What the best drive of a track is called.
pub fn best_is_called(t: &TrackSource) -> &'static str {
    if t.kind == TrackKind::Platform {
        "best"
    } else {
        "fastest"
    }
}

/// The goals that a track itself has, from bronze up: times in the game's units, or retries.
pub(crate) fn goals(m: Medals) -> [Option<u32>; 4] {
    let not_below_0 = |v: i32| u32::try_from(v).ok();
    match m {
        Medals::Race {
            author,
            gold,
            silver,
            bronze,
        } => [bronze, silver, gold, not_below_0(author).filter(|t| *t > 0)],
        Medals::Platform {
            gold_retries,
            silver_retries,
            bronze_retries,
        } => {
            let of = |n: Option<i32>| n.and_then(not_below_0);
            [
                of(bronze_retries),
                of(silver_retries),
                of(gold_retries),
                None,
            ]
        }
        Medals::Puzzle {
            gold,
            silver,
            bronze,
        } => [
            not_below_0(bronze),
            not_below_0(silver),
            not_below_0(gold),
            None,
        ],
        Medals::None => [None; 4],
    }
}

impl Race {
    /// A platform track: fewer retries are better, whatever the time.
    pub fn is_platform(&self) -> bool {
        self.source.kind == TrackKind::Platform
    }

    /// What a finish would have won, by the game's rule: a time has to be less than the goal, retries as few.
    pub fn grade_of(&self, score: Score) -> Option<Grade> {
        let Some(retries) = score.retries else {
            return self.grade(score.time_raw);
        };
        let won = self
            .goals()
            .into_iter()
            .filter(|(_, goal)| retries <= *goal);
        won.map(|(g, _)| g).max()
    }
}

fn is_platform(w: &World) -> bool {
    w.track.id.as_ref().is_some_and(|id| id.is_platform)
}

impl Driven {
    /// The retries of a run, as far as it has got. `None` on a track that is rated by time.
    pub fn retries(&self) -> Option<u32> {
        let d = self.drive();
        is_platform(d.world()).then(|| d.state().race.respawn_count)
    }
}

impl Wheel {
    /// The retries that count, where the drive waits. `None` on a track that is rated by time.
    pub fn retries(&self) -> Option<u32> {
        is_platform(self.world()).then(|| self.respawns_at_the_end())
    }

    /// The finish of this drive, if it has got there.
    pub fn score(&self) -> Option<Score> {
        let retries = self.retries();
        let of = |time_raw| Score { time_raw, retries };
        self.finish_raw().map(of)
    }
}
