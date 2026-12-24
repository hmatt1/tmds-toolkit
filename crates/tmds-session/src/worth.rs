//! What a finish is worth beside another one, and in which words. **Whoever compares two of the person's drives asks here,** and nowhere else are their times
//! compared. On a platform track the fewest retries count before the time: `score.rs` (`docs/studio/more-tracks.md` 1) takes the place of this as soon as
//! both are here, with [`Worth::rank`] and with the words.

use tmds_core::tracks::HudTime;

use crate::drive::{Grade, Wheel};
use crate::race::Race;

/// A medal that was missed by less is worth a word: half a second.
const NEAR: u32 = 2048;
/// What the display shows at least: a hundredth. Nobody reads that they were faster by nothing.
const HUNDREDTH: u32 = 41;

/// A finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Worth {
    pub time_raw: u32,
}

impl Worth {
    /// As the list of the library has it. `None`: it has not finished.
    pub fn of(time_raw: u32) -> Option<Self> {
        (time_raw > 0).then_some(Self { time_raw })
    }

    /// Less is better. Of two that are alike the earlier one stays the best, which is for whoever has them in their order.
    pub fn rank(self) -> (u32, u32) {
        (0, self.time_raw)
    }

    /// The medal that it has won.
    pub fn grade(self, race: &Race) -> Option<Grade> {
        race.grade(i32::try_from(self.time_raw).ok()?)
    }

    /// "0:17.58".
    pub fn text(self) -> String {
        display(self.time_raw).to_string()
    }

    /// "0:00.42 faster", "0:00.18 slower". `None`: they are alike.
    pub fn beside(self, other: Self) -> Option<String> {
        let by = self.time_raw.abs_diff(other.time_raw);
        let word = match self.rank().cmp(&other.rank()) {
            std::cmp::Ordering::Less => "faster",
            std::cmp::Ordering::Equal => return None,
            std::cmp::Ordering::Greater => "slower",
        };
        Some(format!("{} {word}", display(by.max(HUNDREDTH))))
    }

    /// "0:00.05 to gold", if only so little is missing to the next medal. `goals` as [`Race::goals`] has them.
    pub fn nearly(self, goals: &[(Grade, u32)]) -> Option<String> {
        // As fast as a medal's time is not enough, as in the game.
        let (grade, goal) = goals.iter().find(|(_, goal)| self.time_raw >= *goal)?;
        let missing = Some(self.time_raw - goal).filter(|m| *m < NEAR)?;
        let missing = display(missing.max(HUNDREDTH));
        Some(format!("{missing} to {}", grade.name()))
    }
}

fn display(raw: u32) -> HudTime {
    HudTime::from_raw(i32::try_from(raw).unwrap_or(i32::MAX))
}

/// What is said of one that is worth as much as the best.
pub const AS_GOOD: &str = "As fast as your best";
/// How the best ones of all tracks are called together: "your ten fastest".
pub const BEST_ONES: &str = "fastest";

impl Wheel {
    /// The finish of this drive, if it has got there.
    pub fn worth(&self) -> Option<Worth> {
        let time = self.finish_raw()?;
        Some(Worth {
            time_raw: time.unsigned_abs(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn less_time_is_better_and_is_told() {
        let of = |time_raw| Worth { time_raw };
        let some = |s: &str| Some(s.to_owned());
        assert!(of(1).rank() < of(2).rank());
        assert_eq!((Worth::of(0), Worth::of(7)), (None, Some(of(7))));
        assert_eq!(of(20 * 4096).text(), "0:20.00");
        assert_eq!(of(1000).beside(of(2720)), some("0:00.41 faster"));
        assert_eq!(of(4096).beside(of(0)), some("0:01.00 slower"));
        // By less than the display shows.
        assert_eq!(of(1).beside(of(2)), some("0:00.01 faster"));
        assert_eq!(of(2).beside(of(2)), None);
        let goals = [
            (Grade::Bronze, 30 * 4096),
            (Grade::Silver, 27 * 4096),
            (Grade::Gold, 25 * 4096),
        ];
        let near = |time| of(time).nearly(&goals);
        assert_eq!(near(40 * 4096), None);
        assert_eq!(near(26 * 4096), None);
        assert_eq!(near(25 * 4096 + 205), some("0:00.05 to gold"));
        assert_eq!(near(24 * 4096), None);
        // As fast is not enough, and nobody reads that nothing is missing.
        assert_eq!(near(30 * 4096), some("0:00.01 to bronze"));
        assert_eq!(near(30 * 4096 + 2048), None);
    }
}
