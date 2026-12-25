//! What a finished drive is rated by: its time, or on a platform track how often the car was put back (`docs/studio/more-tracks.md` 1). Whoever compares
//! two drives asks here, so that a platform track is nowhere rated by its time alone.

use tmds_core::tracks::{HudTime, Medals, TrackKind, TrackSource};
use tmds_sim::{Buttons, World};

use crate::document::Document;
use crate::drive::{COUNTDOWN, Grade, Wheel};
use crate::kept::LastDrive;
use crate::names::GhostKey;
use crate::race::{Driver, Race};
use crate::runs::Driven;

/// A medal that was missed by less is worth a word: half a second.
const NEAR: u32 = 2048;
/// What the display shows at least: a hundredth. Nobody reads that they were faster by nothing.
pub(crate) const HUNDREDTH: u32 = 41;

/// A finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score {
    pub time_raw: i32,
    pub retries: Retries,
}

/// How often X put the car back to a checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retries {
    /// A track that is rated by time.
    DontCount,
    /// A platform track, and nobody knows them: a file without our part.
    Unknown,
    Known(u32),
}

impl Retries {
    pub fn on(track: &TrackSource, known: Option<u32>) -> Self {
        match (track.kind, known) {
            (TrackKind::Platform, Some(n)) => Self::Known(n),
            (TrackKind::Platform, None) => Self::Unknown,
            _ => Self::DontCount,
        }
    }

    pub fn known(self) -> Option<u32> {
        match self {
            Self::Known(n) => Some(n),
            _ => None,
        }
    }
}

impl Score {
    /// `retries`: `None` on a track that is rated by time.
    pub(crate) fn of(time_raw: i32, retries: Option<u32>) -> Self {
        let retries = retries.map_or(Retries::DontCount, Retries::Known);
        Self { time_raw, retries }
    }

    /// Less is better: fewer retries, and of as many the faster drive. The game knows only the first; the second is ours. One whose retries nobody
    /// knows is behind every other.
    pub fn rank(self) -> (u64, i32) {
        let first = match self.retries {
            Retries::DontCount => 0,
            Retries::Known(n) => n.into(),
            Retries::Unknown => u64::MAX,
        };
        (first, self.time_raw)
    }

    /// What it would have won, by the game's rule: a time has to be less than the goal, retries as few. `goals` as [`goals_of`] has them.
    pub fn grade(self, goals: &[(Grade, u32)]) -> Option<Grade> {
        let is_won = |goal: u32| match self.retries {
            Retries::DontCount => u32::try_from(self.time_raw).is_ok_and(|t| t < goal),
            Retries::Known(n) => n <= goal,
            Retries::Unknown => false,
        };
        let won = goals.iter().filter(|(_, goal)| is_won(*goal));
        won.map(|(g, _)| *g).max()
    }

    /// "0:42.10", or on a platform track "2 retries, 0:42.10".
    pub fn text(self) -> String {
        let time = HudTime::from_raw(self.time_raw);
        match self.retries {
            Retries::Known(n) => format!("{}, {time}", retries_text(n)),
            _ => time.to_string(),
        }
    }

    /// What was missing for the next medal: "0:01.00 slower than gold", "1 retry fewer is silver". `goals` as [`Race::goals`] has them.
    pub fn missing(self, goals: &[(Grade, u32)]) -> Option<String> {
        if self.retries == Retries::DontCount {
            // As fast as a medal's time is not enough, as in the game.
            let time = self.time_raw.unsigned_abs();
            let (g, goal) = goals.iter().find(|(_, goal)| time >= *goal)?;
            let by = i32::try_from(time - goal).unwrap_or(i32::MAX);
            return Some(format!(
                "{} slower than {}",
                HudTime::from_raw(by),
                g.name()
            ));
        }
        let retries = self.retries.known()?;
        let (g, goal) = goals.iter().find(|(_, goal)| retries > *goal)?;
        let by = match retries - goal {
            1 => "1 retry".to_owned(),
            n => format!("{n} retries"),
        };
        Some(format!("{by} fewer is {}", g.name()))
    }

    /// "0:00.42 faster", "0:00.18 slower", on a platform track "1 retry fewer" or "2 retries more". `None`: they are alike.
    pub fn beside(self, other: Self) -> Option<String> {
        if let (Some(own), Some(others)) = (self.retries.known(), other.retries.known())
            && own != others
        {
            let word = if own < others { "fewer" } else { "more" };
            return Some(format!("{} {word}", retries_text(own.abs_diff(others))));
        }
        let by = self.time_raw.abs_diff(other.time_raw);
        let word = match self.rank().cmp(&other.rank()) {
            std::cmp::Ordering::Less => "faster",
            std::cmp::Ordering::Equal => return None,
            std::cmp::Ordering::Greater => "slower",
        };
        Some(format!("{} {word}", display(by.max(HUNDREDTH))))
    }

    /// "0:00.05 to gold", or on a platform track "1 retry to gold", if only so little is missing to the next medal. `goals` as [`Race::goals`] has them.
    pub fn nearly(self, goals: &[(Grade, u32)]) -> Option<String> {
        let (missing, grade) = match self.retries {
            Retries::Unknown => return None,
            Retries::Known(n) => {
                let (grade, goal) = goals.iter().find(|(_, goal)| n > *goal)?;
                if n - goal > 1 {
                    return None;
                }
                (retries_text(1), grade)
            }
            Retries::DontCount => {
                // As fast as a medal's time is not enough, as in the game.
                let time = self.time_raw.unsigned_abs();
                let (grade, goal) = goals.iter().find(|(_, goal)| time >= *goal)?;
                let missing = Some(time - goal).filter(|m| *m < NEAR)?;
                (display(missing.max(HUNDREDTH)).to_string(), grade)
            }
        };
        Some(format!("{missing} to {}", grade.name()))
    }

    /// What is said of one that is worth as much as the best.
    pub fn as_good(self) -> &'static str {
        match self.retries {
            Retries::DontCount => "As fast as your best",
            _ => "As good as your best",
        }
    }
}

fn display(raw: u32) -> HudTime {
    HudTime::from_raw(i32::try_from(raw).unwrap_or(i32::MAX))
}

impl LastDrive {
    /// Its finish, if it has got there.
    pub fn score(&self) -> Option<Score> {
        let retries = Retries::on(&self.track, self.retries);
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

/// What to beat on a track, from bronze up, as far as it is known: times in the game's units, or on a platform track retries.
pub fn goals_of(m: Medals) -> Vec<(Grade, u32)> {
    graded(goals(m))
}

pub(crate) fn graded(goals: [Option<u32>; 4]) -> Vec<(Grade, u32)> {
    let grades = [Grade::Bronze, Grade::Silver, Grade::Gold, Grade::Author];
    let known = grades.into_iter().zip(goals);
    known.filter_map(|(g, t)| Some((g, t?))).collect()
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

    /// Whether the game shows the time at a checkpoint: neither on a platform track nor in a puzzle (`raceHudOnCheckpoint`).
    pub fn has_times_at_checkpoints(&self) -> bool {
        self.source.kind == TrackKind::Race
    }

    /// What a finish would have won ([`Score::grade`]).
    pub fn grade_of(&self, score: Score) -> Option<Grade> {
        score.grade(&self.goals())
    }
}

fn is_platform(w: &World) -> bool {
    w.track.id.as_ref().is_some_and(|id| id.is_platform)
}

/// So many respawns as retries. `None` on a track that is rated by time.
pub(crate) fn counted(w: &World, respawns: u32) -> Option<u32> {
    is_platform(w).then_some(respawns)
}

impl Driven {
    /// The retries of a run, as far as it has got. `None` on a track that is rated by time.
    pub fn retries(&self) -> Option<u32> {
        let d = self.drive();
        counted(d.world(), d.state().race.respawn_count)
    }
}

impl Wheel {
    /// The retries that count, where the drive waits. `None` on a track that is rated by time.
    pub fn retries(&self) -> Option<u32> {
        let retries = counted(self.world(), self.respawns_at_the_end());
        // In the middle of a track nothing counts.
        retries.filter(|_| !self.is_from_here())
    }

    /// The finish of this drive, if it has got there.
    pub fn score(&self) -> Option<Score> {
        let of = |time_raw| Score::of(time_raw, self.retries());
        self.finish_raw().map(of)
    }
}

/// The retries of a ghost of any track, open or not, all of them: its file says it, if it has our part, and a run is driven here. `driver`: what a run
/// has come to.
pub(crate) fn retries_of(doc: &Document, driver: Option<&Driver>, key: GhostKey) -> Option<u32> {
    let GhostKey::Number(n) = key else {
        return None;
    };
    if doc.track_of(n)?.kind != TrackKind::Platform {
        return None;
    }
    if doc.run(n).is_some() {
        return driver?.retries;
    }
    Some(doc.file(n)?.block()?.respawns)
}

/// The records in which the car was put back to a checkpoint by X, by the buttons of a drive from the first step of its countdown on. Before the first
/// checkpoint X begins the drive again, and what was before that is in no file; behind the finish it does nothing. Whoever has all retries of the drive
/// compares: another number means that one of them was something else.
pub(crate) fn put_backs(buttons: &[Buttons]) -> impl Iterator<Item = i64> {
    let pressed = |w: &[Buttons]| w[1].pressed(w[0], Buttons::RESPAWN);
    let all = buttons.windows(2).enumerate();
    all.filter(move |(_, w)| pressed(w))
        // That of a record, which holds the car after its update: there the recording jumps.
        .map(|(i, _)| i as i64 + 1 - COUNTDOWN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_retries_are_behind_all_others() {
        let of = |time_raw, retries| Score { time_raw, retries }.rank();
        let known = |n| Retries::Known(n);
        assert!(of(900, known(0)) < of(100, known(1)));
        assert!(of(100, known(1)) < of(101, known(1)));
        assert!(of(i32::MAX, known(u32::MAX)) < of(1, Retries::Unknown));
        assert!(of(1, Retries::DontCount) < of(2, Retries::DontCount));
        let track = |name| TrackSource::parse(name).expect("a track");
        assert_eq!(Retries::on(&track("pla/easy/0"), None), Retries::Unknown);
        assert_eq!(Retries::on(&track("pla/easy/0"), Some(3)), known(3));
        // X in a race costs nothing but time.
        assert_eq!(
            Retries::on(&track("sta/easy/0"), Some(3)),
            Retries::DontCount
        );
        // Nobody says what was missing for a medal if nobody knows what there was.
        let unknown = Score {
            time_raw: 1,
            retries: Retries::Unknown,
        };
        assert_eq!(unknown.missing(&[(Grade::Gold, 0)]), None);
    }

    #[test]
    fn x_counts_where_it_is_pressed() {
        let mut held = vec![Buttons::NONE; 300];
        // Held for some steps it is one, and with others it is one, too.
        held[190..195].fill(Buttons::RESPAWN);
        held[250] = Buttons::RESPAWN | Buttons::LEFT;
        held[252] = Buttons::RESPAWN;
        assert_eq!(put_backs(&held).collect::<Vec<_>>(), [9, 69, 71]);
        assert_eq!(put_backs(&[]).count(), 0);
    }
}

#[cfg(test)]
mod words {
    use super::*;

    const GOALS: [(Grade, u32); 3] = [
        (Grade::Bronze, 30 * 4096),
        (Grade::Silver, 27 * 4096),
        (Grade::Gold, 25 * 4096),
    ];

    fn some(s: &str) -> Option<String> {
        Some(s.to_owned())
    }

    /// As in the game: as fast as a goal is not enough, as few retries are.
    #[test]
    fn a_finish_wins_a_medal() {
        let of = |time_raw, retries| Score { time_raw, retries };
        let timed = |t| of(t, Retries::DontCount).grade(&GOALS);
        assert_eq!(timed(30 * 4096), None);
        assert_eq!(timed(30 * 4096 - 1), Some(Grade::Bronze));
        assert_eq!(timed(1), Some(Grade::Gold));
        let goals = goals_of(Medals::Platform {
            gold_retries: Some(0),
            silver_retries: None,
            bronze_retries: Some(5),
        });
        assert_eq!(goals, [(Grade::Bronze, 5), (Grade::Gold, 0)]);
        let tried = |n| of(1, Retries::Known(n)).grade(&goals);
        assert_eq!(
            [0, 1, 5, 6].map(tried),
            [
                Some(Grade::Gold),
                Some(Grade::Bronze),
                Some(Grade::Bronze),
                None
            ]
        );
        assert_eq!(of(1, Retries::Unknown).grade(&goals), None);
    }

    #[test]
    fn less_time_is_told() {
        let of = |time_raw| Score {
            time_raw,
            retries: Retries::DontCount,
        };
        assert_eq!(of(1000).beside(of(2720)), some("0:00.41 faster"));
        assert_eq!(of(4096).beside(of(0)), some("0:01.00 slower"));
        // By less than the display shows.
        assert_eq!(of(1).beside(of(2)), some("0:00.01 faster"));
        assert_eq!(of(2).beside(of(2)), None);
        assert_eq!(of(2).as_good(), "As fast as your best");
        let near = |time| of(time).nearly(&GOALS);
        assert_eq!(near(40 * 4096), None);
        assert_eq!(near(26 * 4096), None);
        assert_eq!(near(25 * 4096 + 205), some("0:00.05 to gold"));
        assert_eq!(near(24 * 4096), None);
        // As fast is not enough, and nobody reads that nothing is missing.
        assert_eq!(near(30 * 4096), some("0:00.01 to bronze"));
        assert_eq!(near(30 * 4096 + 2048), None);
    }

    /// Fewer retries come before less time, in the order and in the words.
    #[test]
    fn fewer_retries_are_told() {
        let of = |n, time_raw| Score {
            time_raw,
            retries: Retries::Known(n),
        };
        assert_eq!(of(1, 900).beside(of(2, 100)), some("1 retry fewer"));
        assert_eq!(of(5, 100).beside(of(2, 900)), some("3 retries more"));
        assert_eq!(of(2, 4096).beside(of(2, 8192)), some("0:01.00 faster"));
        assert_eq!(of(2, 100).beside(of(2, 100)), None);
        assert_eq!(of(2, 100).as_good(), "As good as your best");
        let goals = [(Grade::Bronze, 8), (Grade::Silver, 4), (Grade::Gold, 0)];
        let near = |n| of(n, 1).nearly(&goals);
        assert_eq!(near(9), some("1 retry to bronze"));
        assert_eq!(near(5), some("1 retry to silver"));
        assert_eq!(near(1), some("1 retry to gold"));
        // As few as the goal is enough.
        assert_eq!(
            [near(0), near(4), near(8), near(10)],
            [None, None, None, None]
        );
        let unknown = Score {
            time_raw: 1,
            retries: Retries::Unknown,
        };
        assert_eq!(unknown.nearly(&goals), None);
    }
}
