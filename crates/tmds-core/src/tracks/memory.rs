//! How much memory the original game has left for a track (`docs/formats/custom-tracks.md` §5.1).
//!
//! The game takes all memory from one block and does not look whether there is any left. A track that needs too much freezes it, while it is loaded or at the
//! finish. The figure here was made from 113 made-up tracks whose memory was read in the running game; they are the test below.

use super::place::Placement;
use crate::pieces::Environment;

/// Below so many KB left ([`GameMemory::left_kb`]) a person should be warned. Of the measured tracks none that had this much left froze the game; the figure
/// was wrong by 22 KB at most.
pub const WARN_BELOW_KB: i32 = 40;

/// What to say then.
pub const MEMORY_WARNING: &str =
    "This track may be too much for the original game: it can freeze, also at the finish.";

/// What a track needs of the game's memory, as far as it can be told beforehand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameMemory {
    /// Likely left at the finish, where the game needs most. Below 0: it is likely to freeze.
    pub left_kb: i32,
}

impl GameMemory {
    /// `bytes`: [`Placement::bytes_to_load`]. `blocks`: how many the track has. `pillars`: how many blocks the game puts below raised ones.
    pub fn estimate(environment: Environment, bytes: usize, blocks: usize, pillars: usize) -> Self {
        // What is left for a track of nothing. The environments bring different scenery and cars.
        let room = match environment {
            Environment::Stadium => 1117,
            Environment::Desert => 1193,
            Environment::Rally => 1178,
        };
        // A file takes more room in memory than on the card.
        let used = bytes as i64 * 1221 / 1000 + blocks as i64 * 654 + pillars as i64 * 1181;
        let left = (room * 1024 - used).div_euclid(1024);
        Self {
            left_kb: i32::try_from(left).unwrap_or(i32::MIN),
        }
    }

    /// Whether the person should be warned. It is a warning and never a reason to refuse a track: this toolkit has no trouble with it.
    pub fn is_tight(self) -> bool {
        self.left_kb < WARN_BELOW_KB
    }

    /// [`MEMORY_WARNING`] if there is reason to.
    pub fn warning(self) -> Option<&'static str> {
        self.is_tight().then_some(MEMORY_WARNING)
    }
}

impl Placement {
    /// How much memory the original game likely has left for this track. `size`: of one of the game's files, by its path, as in
    /// [`Placement::bytes_to_load`].
    pub fn game_memory(&self, size: &dyn Fn(&str) -> usize) -> GameMemory {
        let pillars = self.pieces.iter().map(|p| p.pillars.len()).sum();
        let bytes = self.bytes_to_load(size);
        GameMemory::estimate(self.environment, bytes, self.pieces.len(), pillars)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Environment::{Desert as D, Rally as R, Stadium as S};

    /// Environment, bytes to load, blocks, pillars, and the KB that were left at the finish: read from `moreCoreUsed` after loading, less the 8 KB the results
    /// take. `None`: the game froze while it loaded the track. Measured in an emulator on 2026-12-24, each from a new start, nothing raced before.
    const MEASURED: [(Environment, usize, usize, usize, Option<i32>); 113] = [
        (S, 166946, 18, 0, Some(904)),
        (S, 467042, 38, 0, Some(544)),
        (S, 662617, 55, 0, Some(280)),
        (S, 683608, 69, 0, Some(256)),
        (S, 712181, 99, 0, Some(188)),
        (S, 730404, 54, 0, Some(224)),
        (S, 750573, 74, 0, Some(184)),
        (S, 772257, 78, 0, Some(140)),
        (S, 776416, 98, 0, Some(140)),
        (S, 799192, 65, 0, Some(128)),
        (S, 805098, 70, 0, Some(104)),
        (S, 817943, 86, 0, Some(80)),
        (S, 826575, 91, 0, Some(72)),
        (S, 835854, 111, 0, Some(44)),
        (S, 844574, 82, 0, Some(52)),
        (S, 844574, 84, 0, Some(48)),
        (S, 850378, 75, 0, Some(48)),
        (S, 854912, 115, 0, Some(32)),
        (S, 861066, 86, 0, Some(32)),
        (S, 865691, 76, 0, Some(52)),
        (S, 867072, 78, 0, Some(32)),
        (S, 880932, 112, 0, Some(0)),
        (S, 881998, 80, 0, Some(4)),
        (S, 891795, 88, 0, None),
        (S, 892063, 105, 0, None),
        (S, 900208, 89, 0, Some(0)),
        (S, 901234, 126, 0, None),
        (S, 912375, 112, 0, None),
        (S, 912681, 121, 0, None),
        (S, 915641, 89, 0, None),
        (S, 915641, 90, 0, None),
        (S, 927453, 91, 0, None),
        (S, 932361, 114, 0, None),
        (S, 942180, 80, 0, None),
        (S, 942585, 80, 0, None),
        (S, 950555, 92, 0, None),
        (S, 951841, 93, 0, None),
        (S, 961753, 90, 0, None),
        (S, 965169, 102, 0, None),
        (S, 965247, 94, 0, None),
        (S, 976521, 126, 0, None),
        (S, 987730, 76, 0, None),
        (S, 991451, 95, 0, None),
        (S, 1009903, 98, 0, None),
        (S, 1010435, 106, 0, None),
        (D, 656961, 54, 0, Some(364)),
        (D, 683751, 71, 0, Some(340)),
        (D, 710307, 100, 0, Some(280)),
        (D, 729224, 71, 0, Some(272)),
        (D, 752030, 75, 0, Some(256)),
        (D, 776839, 111, 0, Some(196)),
        (D, 802848, 126, 0, Some(148)),
        (D, 803558, 81, 0, Some(184)),
        (D, 805804, 82, 0, Some(180)),
        (D, 806869, 78, 0, Some(188)),
        (D, 816181, 97, 0, Some(148)),
        (D, 820778, 126, 0, Some(120)),
        (D, 825724, 91, 0, Some(160)),
        (D, 827042, 126, 0, Some(120)),
        (D, 850153, 77, 0, Some(132)),
        (D, 852974, 123, 0, Some(88)),
        (D, 866578, 97, 0, Some(100)),
        (D, 870782, 77, 0, Some(96)),
        (D, 888595, 126, 0, Some(60)),
        (D, 896142, 87, 0, Some(60)),
        (D, 900463, 101, 0, Some(48)),
        (D, 909190, 94, 0, Some(56)),
        (D, 925540, 122, 0, Some(20)),
        (D, 927782, 109, 0, Some(12)),
        (D, 931421, 89, 0, Some(40)),
        (D, 940176, 78, 0, Some(12)),
        (D, 940364, 90, 0, Some(20)),
        (D, 957013, 125, 0, None),
        (D, 963230, 100, 0, None),
        (D, 965707, 95, 0, Some(-4)),
        (D, 982270, 96, 0, None),
        (D, 993551, 96, 0, None),
        (D, 996676, 125, 0, None),
        (D, 1004360, 119, 0, None),
        (D, 1006990, 100, 0, None),
        (R, 525794, 126, 0, Some(480)),
        (R, 544247, 126, 0, Some(456)),
        (R, 544522, 126, 0, Some(456)),
        (R, 577643, 126, 42, Some(364)),
        (R, 608959, 126, 0, Some(376)),
        (R, 610214, 126, 0, Some(360)),
        (R, 625211, 126, 0, Some(352)),
        (R, 648447, 126, 0, Some(320)),
        (R, 653833, 126, 0, Some(312)),
        (R, 666723, 126, 0, Some(304)),
        (R, 668291, 126, 0, Some(300)),
        (R, 675877, 126, 0, Some(296)),
        (R, 688268, 126, 0, Some(272)),
        (R, 716157, 126, 42, Some(192)),
        (R, 726925, 87, 45, Some(208)),
        (R, 732042, 126, 75, Some(148)),
        (R, 748955, 106, 33, Some(180)),
        (R, 767141, 126, 53, Some(124)),
        (R, 772234, 126, 81, Some(84)),
        (R, 790676, 126, 29, Some(128)),
        (R, 791175, 79, 38, Some(140)),
        (R, 800770, 97, 63, Some(76)),
        (R, 823439, 101, 54, Some(76)),
        (R, 827429, 126, 41, Some(64)),
        (R, 833027, 126, 31, Some(72)),
        (R, 833485, 109, 35, Some(52)),
        (R, 844752, 110, 22, Some(76)),
        (R, 847823, 100, 28, Some(64)),
        (R, 850575, 109, 31, Some(64)),
        (R, 896634, 126, 40, None),
        (R, 897608, 114, 62, None),
        (R, 903496, 126, 94, None),
        (R, 950708, 126, 54, None),
    ];

    #[test]
    fn as_the_running_game_had_it() {
        let (mut hopeful, mut careful, mut warned) = (0, 0, 0);
        for (environment, bytes, blocks, pillars, left) in MEASURED {
            let m = GameMemory::estimate(environment, bytes, blocks, pillars);
            let what = format!("{environment:?}, {bytes} bytes, {blocks} blocks: {m:?}");
            match left {
                Some(left) => {
                    hopeful = hopeful.max(m.left_kb - left);
                    careful = careful.max(left - m.left_kb);
                    warned += usize::from(m.is_tight());
                    // One was loaded and froze the game at the finish.
                    assert!(left >= 0 || m.is_tight(), "{what}");
                }
                None => assert!(m.left_kb < 0 && m.warning().is_some(), "{what}"),
            }
        }
        // So a warning at 40 KB comes in time, and 13 of the 81 that were loaded are warned of.
        assert!(hopeful <= 22 && careful <= 17, "{hopeful} {careful}");
        assert_eq!(warned, 13);
    }

    #[test]
    fn any_number_gives_a_figure() {
        for environment in Environment::ALL {
            let nothing = GameMemory::estimate(environment, 0, 0, 0);
            assert!(nothing.left_kb > 1000 && nothing.warning().is_none());
            let much = GameMemory::estimate(environment, u32::MAX as usize, 1 << 20, 1 << 20);
            assert!(much.left_kb < -1_000_000);
        }
    }
}
