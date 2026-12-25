//! How much memory the original game has left for a track (`docs/formats/custom-tracks.md` §5.1).
//!
//! The game takes all memory from one block and does not look whether there is any left. A track that needs too much freezes it, while it is loaded or at the
//! finish. The figures here were made from 113 made-up tracks whose memory was read in the running game, 90 tracks also in a test drive of its editor. They
//! are the test below.

use super::place::Placement;
use crate::pieces::Environment;

/// Below so many KB left ([`GameMemory`]) a person should be warned. Of the 168 measured tracks none that had this much left froze the game; the
/// figure was too hopeful by 33 KB at most.
pub const WARN_BELOW_KB: i32 = 40;

/// What to say then.
pub const MEMORY_WARNING: &str =
    "This track may be too much for the original game: it can freeze, also at the finish.";

/// The same for a track that has to be driven in the game's editor first. The race may well have room for it.
pub const EDITOR_WARNING: &str =
    "This track may be too much for the original game's editor: it can freeze in the test drive.";

/// What a track needs of the game's memory, as far as it can be told beforehand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameMemory {
    /// Likely left at the finish of a race, where the game needs most. Below 0: it is likely to freeze.
    pub left_kb: i32,
    /// The same for a test drive in the game's editor, which stays in memory itself with all it has loaded. A track that nobody has driven needs
    /// one before it can be raced.
    pub left_in_editor_kb: i32,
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
        let editor = match environment {
            Environment::Stadium => 330,
            Environment::Desert => 414,
            Environment::Rally => 388,
        };
        let kb = |v| i32::try_from(v).unwrap_or(i32::MIN);
        Self {
            left_kb: kb(left),
            left_in_editor_kb: kb(left - editor),
        }
    }

    /// So many KB less than in a race there are in a test drive of the game's editor, whatever the track.
    pub fn taken_by_the_editor(environment: Environment) -> i32 {
        let of = Self::estimate(environment, 0, 0, 0);
        of.left_kb - of.left_in_editor_kb
    }

    /// What so many bytes of files take in the game's memory, in KB, rounded up.
    pub fn kb_of(bytes: usize) -> usize {
        (bytes * 1221 / 1000).div_ceil(1024)
    }

    /// What to warn a person of, if there is reason to. `is_driven`: whether somebody has driven the track to the finish already, so that the game
    /// races it at once; otherwise its editor comes first. It is a warning and never a reason to refuse a track: this toolkit has no trouble with it.
    pub fn warning(self, is_driven: bool) -> Option<&'static str> {
        if self.left_kb < WARN_BELOW_KB {
            Some(MEMORY_WARNING)
        } else {
            (!is_driven && self.left_in_editor_kb < WARN_BELOW_KB).then_some(EDITOR_WARNING)
        }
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

    /// The same tracks and smaller ones, driven in the editor: opened, the flag touched, and set down at the finish where that is reached. What was left
    /// when the game needed most, `None` if it froze.
    #[rustfmt::skip]
    const IN_THE_EDITOR: [(Environment, usize, usize, usize, Option<i32>); 90] = [
        (S, 166946, 18, 0, Some(566)),
        (S, 167111, 12, 0, Some(590)),
        (S, 201711, 29, 0, Some(514)),
        (S, 228422, 55, 0, Some(498)),
        (S, 252820, 20, 0, Some(466)),
        (S, 280359, 34, 0, Some(438)),
        (S, 302770, 61, 0, Some(394)),
        (S, 330805, 24, 0, Some(390)),
        (S, 368905, 40, 0, Some(322)),
        (S, 386666, 67, 0, Some(282)),
        (S, 417462, 31, 0, Some(262)),
        (S, 436379, 49, 0, Some(242)),
        (S, 474784, 67, 0, Some(162)),
        (S, 499346, 34, 0, Some(166)),
        (S, 524967, 54, 0, Some(126)),
        (S, 547829, 81, 0, Some(78)),
        (S, 575913, 41, 0, Some(82)),
        (S, 603920, 63, 0, Some(18)),
        (S, 636178, 95, 0, None),
        (S, 659878, 53, 0, None),
        (S, 730404, 54, 0, None),
        (S, 776416, 98, 0, None),
        (S, 867072, 78, 0, None),
        (S, 976521, 126, 0, None),
        (D, 166128, 11, 0, Some(570)),
        (D, 195970, 26, 0, Some(542)),
        (D, 219210, 62, 0, Some(470)),
        (D, 252395, 22, 0, Some(478)),
        (D, 276436, 34, 0, Some(430)),
        (D, 310318, 60, 0, Some(378)),
        (D, 332939, 32, 0, Some(366)),
        (D, 361783, 48, 0, Some(322)),
        (D, 395313, 72, 0, Some(266)),
        (D, 410899, 28, 0, Some(278)),
        (D, 440155, 50, 0, Some(238)),
        (D, 467621, 76, 0, Some(182)),
        (D, 497896, 36, 0, Some(166)),
        (D, 522254, 56, 0, Some(130)),
        (D, 554765, 80, 0, Some(62)),
        (D, 579071, 47, 0, Some(42)),
        (D, 605586, 72, 0, Some(6)),
        (D, 639969, 105, 0, None),
        (D, 656961, 54, 0, None),
        (D, 661865, 57, 0, None),
        (D, 683751, 71, 0, None),
        (D, 710307, 100, 0, None),
        (D, 752030, 75, 0, None),
        (D, 820778, 126, 0, None),
        (D, 825724, 91, 0, None),
        (D, 827042, 126, 0, None),
        (D, 850153, 77, 0, None),
        (D, 852974, 123, 0, None),
        (D, 866578, 97, 0, None),
        (D, 870782, 77, 0, None),
        (D, 888595, 126, 0, None),
        (D, 940364, 90, 0, None),
        (R, 169731, 16, 0, Some(582)),
        (R, 195686, 35, 0, Some(522)),
        (R, 216403, 63, 0, Some(490)),
        (R, 246532, 23, 12, Some(466)),
        (R, 273106, 40, 8, Some(426)),
        (R, 312037, 68, 13, Some(358)),
        (R, 333113, 27, 15, Some(350)),
        (R, 357386, 51, 26, Some(298)),
        (R, 387164, 70, 62, Some(238)),
        (R, 414900, 52, 0, Some(242)),
        (R, 436331, 62, 0, Some(218)),
        (R, 474431, 110, 0, Some(150)),
        (R, 494122, 56, 14, Some(134)),
        (R, 525396, 62, 20, Some(94)),
        (R, 544247, 126, 0, Some(50)),
        (R, 544522, 126, 0, Some(58)),
        (R, 552903, 99, 36, Some(22)),
        (R, 575902, 74, 46, Some(10)),
        (R, 577643, 126, 42, None),
        (R, 605862, 69, 41, None),
        (R, 610214, 126, 0, None),
        (R, 625211, 126, 0, None),
        (R, 632773, 80, 65, None),
        (R, 648447, 126, 0, None),
        (R, 653833, 126, 0, None),
        (R, 660173, 120, 0, None),
        (R, 716157, 126, 42, None),
        (R, 726925, 87, 45, None),
        (R, 748955, 106, 33, None),
        (R, 772234, 126, 81, None),
        (R, 800770, 97, 63, None),
        (R, 823439, 101, 54, None),
        (R, 827429, 126, 41, None),
        (R, 896634, 126, 40, None),
    ];

    #[test]
    fn as_the_games_editor_had_it() {
        let (mut hopeful, mut careful, mut froze) = (0, 0, 0);
        for (environment, bytes, blocks, pillars, left) in IN_THE_EDITOR {
            let m = GameMemory::estimate(environment, bytes, blocks, pillars);
            if let Some(left) = left {
                hopeful = hopeful.max(m.left_in_editor_kb - left);
                careful = careful.max(left - m.left_in_editor_kb);
            } else {
                froze += 1;
                assert!(
                    m.left_in_editor_kb < 0,
                    "{environment:?}, {bytes} bytes: {m:?}"
                );
                assert!(m.warning(false).is_some());
            }
        }
        // Again a warning at 40 KB comes in time.
        assert!(hopeful <= 22 && careful <= 27, "{hopeful} {careful}");
        assert_eq!(froze, 37);
        // One that is raced without trouble, but not in the editor.
        let m = GameMemory::estimate(D, 710_307, 100, 0);
        assert_eq!(
            (m.warning(true), m.warning(false)),
            (None, Some(EDITOR_WARNING))
        );
        let m = GameMemory::estimate(D, 1_006_990, 100, 0);
        assert_eq!(
            (m.warning(true), m.warning(false)),
            (Some(MEMORY_WARNING), Some(MEMORY_WARNING))
        );
    }

    /// Measured when the figure was there already: none of these had a part in it.
    #[rustfmt::skip]
    const MEASURED_LATER: [(Environment, usize, usize, usize, Option<i32>); 55] = [
        (S, 661210, 52, 0, Some(298)),
        (S, 685627, 75, 0, Some(238)),
        (S, 710220, 101, 0, Some(198)),
        (S, 733294, 58, 0, Some(214)),
        (S, 762171, 74, 0, Some(154)),
        (S, 785621, 108, 0, Some(98)),
        (S, 802501, 77, 0, Some(110)),
        (S, 828669, 93, 0, Some(66)),
        (S, 867702, 116, 0, Some(-10)),
        (S, 875150, 66, 0, Some(-2)),
        (S, 875195, 126, 0, None),
        (S, 897403, 99, 0, None),
        (D, 659391, 80, 0, Some(350)),
        (D, 680000, 74, 0, Some(334)),
        (D, 709576, 102, 0, Some(286)),
        (D, 732989, 61, 0, Some(274)),
        (D, 759535, 84, 0, Some(238)),
        (D, 783843, 111, 0, Some(190)),
        (D, 787523, 126, 0, Some(170)),
        (D, 804878, 82, 0, Some(186)),
        (D, 832027, 96, 0, Some(146)),
        (D, 860259, 123, 0, Some(82)),
        (D, 878635, 81, 0, Some(66)),
        (D, 900334, 99, 0, Some(42)),
        (R, 169731, 16, 0, Some(982)),
        (R, 195686, 35, 0, Some(934)),
        (R, 216403, 63, 0, Some(890)),
        (R, 246532, 23, 12, Some(866)),
        (R, 273106, 40, 8, Some(834)),
        (R, 312037, 68, 13, Some(754)),
        (R, 333113, 27, 15, Some(750)),
        (R, 357386, 51, 26, Some(694)),
        (R, 387164, 70, 62, Some(630)),
        (R, 414900, 52, 0, Some(646)),
        (R, 436331, 62, 0, Some(626)),
        (R, 474431, 110, 0, Some(554)),
        (R, 494122, 56, 14, Some(534)),
        (R, 525396, 62, 20, Some(494)),
        (R, 552903, 99, 36, Some(426)),
        (R, 571672, 126, 0, Some(414)),
        (R, 575902, 74, 46, Some(398)),
        (R, 599562, 126, 0, Some(378)),
        (R, 605862, 69, 41, Some(374)),
        (R, 632773, 80, 65, Some(314)),
        (R, 653895, 126, 0, Some(318)),
        (R, 656763, 126, 0, Some(310)),
        (R, 660173, 120, 0, Some(318)),
        (R, 698755, 126, 0, Some(266)),
        (R, 713711, 126, 0, Some(246)),
        (R, 730317, 126, 48, Some(166)),
        (R, 731829, 88, 36, Some(206)),
        (R, 751947, 95, 37, Some(178)),
        (R, 803707, 87, 67, Some(98)),
        (R, 804602, 126, 72, Some(62)),
        (R, 817902, 126, 64, Some(50)),
    ];

    #[test]
    fn tracks_the_figure_had_not_seen() {
        let (mut hopeful, mut careful) = (0, 0);
        for (environment, bytes, blocks, pillars, left) in MEASURED_LATER {
            let m = GameMemory::estimate(environment, bytes, blocks, pillars);
            let what = format!("{environment:?}, {bytes} bytes, {blocks} blocks: {m:?}");
            let Some(left) = left else {
                assert!(m.left_kb < 0, "{what}");
                continue;
            };
            hopeful = hopeful.max(m.left_kb - left);
            careful = careful.max(left - m.left_kb);
            assert!(left >= 0 || m.warning(true).is_some(), "{what}");
        }
        assert!(hopeful <= 33 && careful <= 30, "{hopeful} {careful}");
    }

    /// Measured in the editor when the figure was there already, chosen to lie around its limit.
    #[rustfmt::skip]
    const IN_THE_EDITOR_LATER: [(Environment, usize, usize, usize, Option<i32>); 57] = [
        (S, 446539, 28, 0, Some(246)),
        (S, 453299, 48, 0, Some(230)),
        (S, 462132, 74, 0, Some(174)),
        (S, 478098, 37, 0, Some(190)),
        (S, 497603, 54, 0, Some(158)),
        (S, 501398, 81, 0, Some(114)),
        (S, 505198, 46, 0, Some(158)),
        (S, 520337, 62, 0, Some(134)),
        (S, 535760, 82, 0, Some(74)),
        (S, 541432, 46, 0, Some(110)),
        (S, 559287, 86, 0, Some(50)),
        (S, 560879, 58, 0, Some(70)),
        (S, 573806, 46, 0, Some(78)),
        (S, 582499, 64, 0, Some(62)),
        (S, 598402, 86, 0, Some(18)),
        (S, 609613, 45, 0, Some(30)),
        (S, 624730, 66, 0, None),
        (S, 627274, 89, 0, None),
        (S, 636952, 51, 0, None),
        (D, 442340, 41, 0, Some(226)),
        (D, 453211, 51, 0, Some(206)),
        (D, 472657, 70, 0, Some(158)),
        (D, 477977, 37, 0, Some(174)),
        (D, 487715, 48, 0, Some(166)),
        (D, 503681, 87, 0, Some(126)),
        (D, 511118, 44, 0, Some(146)),
        (D, 516737, 59, 0, Some(126)),
        (D, 534207, 79, 0, Some(86)),
        (D, 541878, 52, 0, Some(98)),
        (D, 549640, 57, 0, Some(102)),
        (D, 564346, 99, 0, Some(42)),
        (D, 575248, 43, 0, Some(74)),
        (D, 592228, 63, 0, Some(30)),
        (D, 598106, 96, 0, Some(-2)),
        (D, 602117, 52, 0, Some(34)),
        (D, 619359, 60, 0, None),
        (D, 627829, 102, 0, None),
        (D, 641420, 52, 0, None),
        (R, 444714, 60, 0, Some(206)),
        (R, 456997, 90, 0, Some(178)),
        (R, 474024, 42, 20, Some(170)),
        (R, 475263, 94, 0, Some(142)),
        (R, 489099, 64, 23, Some(122)),
        (R, 506730, 94, 51, Some(82)),
        (R, 508197, 40, 34, Some(126)),
        (R, 517796, 70, 47, Some(86)),
        (R, 534525, 82, 57, Some(42)),
        (R, 544761, 90, 0, Some(78)),
        (R, 556834, 107, 0, Some(50)),
        (R, 570282, 78, 23, Some(34)),
        (R, 571094, 111, 0, Some(34)),
        (R, 580086, 84, 32, Some(6)),
        (R, 598583, 84, 48, None),
        (R, 605240, 60, 52, None),
        (R, 617945, 81, 40, None),
        (R, 634333, 100, 51, None),
        (R, 636248, 102, 0, None),
    ];

    #[test]
    fn tracks_the_editors_figure_had_not_seen() {
        let (mut hopeful, mut careful, mut froze) = (0, 0, 0);
        for (environment, bytes, blocks, pillars, left) in IN_THE_EDITOR_LATER {
            let m = GameMemory::estimate(environment, bytes, blocks, pillars);
            if let Some(left) = left {
                hopeful = hopeful.max(m.left_in_editor_kb - left);
                careful = careful.max(left - m.left_in_editor_kb);
            } else {
                froze += 1;
                assert_eq!(
                    m.warning(false),
                    Some(EDITOR_WARNING),
                    "{environment:?}, {bytes} bytes: {m:?}"
                );
            }
            // All of them can be raced.
            assert_eq!(m.warning(true), None);
        }
        assert!(hopeful <= 23 && careful <= 16, "{hopeful} {careful}");
        assert_eq!(froze, 11);
    }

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
                    warned += usize::from(m.warning(true).is_some());
                    // One was loaded and froze the game at the finish.
                    assert!(left >= 0 || m.warning(true).is_some(), "{what}");
                }
                None => assert!(m.left_kb < 0 && m.warning(true).is_some(), "{what}"),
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
            assert!(nothing.left_kb > 1000 && nothing.warning(false).is_none());
            let much = GameMemory::estimate(environment, u32::MAX as usize, 1 << 20, 1 << 20);
            assert!(much.left_kb < -1_000_000);
        }
    }
}
