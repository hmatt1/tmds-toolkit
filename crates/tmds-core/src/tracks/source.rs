//! The track sources: the built-in ones (`docs/formats/tracks.md` §1), i.e. the 135 scenes and the 3 editor prebuilds,
//! their kinds, script names, display names and order; and custom tracks (`docs/formats/custom-tracks.md` §2.5).

use crate::pieces::Environment;

/// The environment's short name as the game writes it in paths (`raceSetupGetEnvironmentShortName`).
pub fn env_short(e: Environment) -> &'static str {
    match e {
        Environment::Stadium => "sta",
        Environment::Desert => "des",
        Environment::Rally => "ral",
    }
}

/// The ground name (`raceSetupGetGroundName`).
pub fn ground_name(e: Environment) -> &'static str {
    match e {
        Environment::Stadium => "stadiumGrass",
        Environment::Desert => "desertSand",
        Environment::Rally => "rallyGrass",
    }
}

/// `RaceSetup::difficulty` 0..5 (6, `custom`, is a saved track and never a file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Difficulty {
    Practice,
    Easy,
    Medium,
    Hard,
    Extreme,
    Bonus,
}

impl Difficulty {
    pub const ALL: [Difficulty; 6] = [
        Difficulty::Practice,
        Difficulty::Easy,
        Difficulty::Medium,
        Difficulty::Hard,
        Difficulty::Extreme,
        Difficulty::Bonus,
    ];

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn from_index(i: i64) -> Option<Self> {
        usize::try_from(i)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    /// `raceSetupGetDifficultyName`.
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Practice => "practice",
            Difficulty::Easy => "easy",
            Difficulty::Medium => "medium",
            Difficulty::Hard => "hard",
            Difficulty::Extreme => "extreme",
            Difficulty::Bonus => "bonus",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|d| s.eq_ignore_ascii_case(d.name()))
    }

    /// The letter of the display name, `'A' + difficulty` (`getTrackName`).
    pub fn letter(self) -> char {
        char::from(b'A' + self.index())
    }
}

/// `TrackInfo::timeOfDay` / `RaceSetup::timeOfDay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimeOfDay {
    Rise,
    Day,
    Set,
}

impl TimeOfDay {
    pub const ALL: [TimeOfDay; 3] = [TimeOfDay::Rise, TimeOfDay::Day, TimeOfDay::Set];

    pub fn index(self) -> u8 {
        self as u8
    }

    pub fn from_index(i: i64) -> Option<Self> {
        usize::try_from(i)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    /// `raceSetupGetTimeOfDayName`.
    pub fn name(self) -> &'static str {
        match self {
            TimeOfDay::Rise => "rise",
            TimeOfDay::Day => "day",
            TimeOfDay::Set => "set",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| s.eq_ignore_ascii_case(t.name()))
    }
}

/// What a source is (§1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrackKind {
    /// `<env>/<difficulty>/<n>`, n 0..4: campaign and Quick Race.
    Race,
    /// `pla/<difficulty>/<n>`, difficulties practice..extreme, n 0..2.
    Platform,
    /// `puz/<difficulty>/<n>`: the fixed pieces of a puzzle.
    Puzzle,
    /// `puz/<difficulty>/<n>-Layout`: the puzzle's editor palette and stock; no `Track` table.
    PuzzleLayout,
    /// `tracks/prebuild<env>`: the editor's starting track.
    Prebuild,
}

impl TrackKind {
    pub fn name(self) -> &'static str {
        match self {
            TrackKind::Race => "race",
            TrackKind::Platform => "platform",
            TrackKind::Puzzle => "puzzle",
            TrackKind::PuzzleLayout => "puzzle layout",
            TrackKind::Prebuild => "prebuild",
        }
    }

    /// The `RaceSetup::mode` that plays it: 1 (campaign; Quick Race is 3), 8, 7, 7, 6.
    pub fn mode(self) -> u8 {
        match self {
            TrackKind::Race => 1,
            TrackKind::Platform => 8,
            TrackKind::Puzzle | TrackKind::PuzzleLayout => 7,
            TrackKind::Prebuild => 6,
        }
    }
}

/// Where a custom track comes from, or which one it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CustomSource {
    /// A slot of a save file, 0..59 (`docs/formats/save.md` §3).
    Slot(u8),
    /// A bare packed track.
    PackedFile,
    /// Wherever it comes from: the one with this fingerprint ([`crate::ghosts::TrackLayout::fingerprint`]). A slot is no name, since another save has another
    /// track there. Ghosts belong to this.
    Layout([u8; 20]),
    /// A puzzle of the game with blocks that somebody has placed: which one, and the fingerprint of all of it. Other rules and goals hold than on a race with
    /// the same blocks, so that is another track.
    Solution {
        difficulty: Difficulty,
        number: u8,
        layout: [u8; 20],
    },
}

impl CustomSource {
    /// `slot 12` or `packed track`: what messages call the track. Never the name its author gave it.
    pub fn name(self) -> String {
        match self {
            CustomSource::Slot(n) => format!("slot {n}"),
            CustomSource::PackedFile => "packed track".to_owned(),
            CustomSource::Layout(_) => "a track of your own".to_owned(),
            CustomSource::Solution { .. } => "a solution of a puzzle".to_owned(),
        }
    }
}

/// [`TrackSource::number`] of a custom track that is not named by its slot; no slot has it.
const PACKED_FILE_NUMBER: u8 = 0xFF;

/// One source: built-in, or a custom track ([`TrackSource::custom`]), which is a race or platform track without a
/// difficulty. That is how the game has it too: mode 1 or 8 with difficulty 6, `custom` (`StartRaceState::enter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackSource {
    pub kind: TrackKind,
    /// Races: the folder's environment. Prebuilds: the environment of `prebuild<n>`. Platform and puzzle
    /// sources have none in their name (the file's `Environment` row decides). Custom tracks: the stored one.
    pub folder_environment: Option<Environment>,
    /// `None` for prebuilds and custom tracks.
    pub difficulty: Option<Difficulty>,
    /// The track number n (races 0..4, platform and puzzle 0..2, prebuilds the environment index, saved tracks the
    /// slot).
    pub number: u8,
    /// Only [`CustomSource::Layout`] and [`CustomSource::Solution`].
    pub layout: Option<[u8; 20]>,
}

/// What the names of layouts begin with.
const OWN: &str = "own";
/// And those of puzzles.
const PUZ: &str = "puz";

/// Races per environment and difficulty.
pub const RACES_PER_DIFFICULTY: u8 = 5;
/// Platform and puzzle tracks per difficulty.
pub const CHALLENGES_PER_DIFFICULTY: u8 = 3;
/// Difficulties of platform and puzzle tracks (practice..extreme).
pub const CHALLENGE_DIFFICULTIES: usize = 5;

impl TrackSource {
    /// The source of a custom track. A solution is a puzzle, whatever `is_platform` says, and like the puzzle itself it has no environment in its name.
    pub fn custom(from: CustomSource, environment: Environment, is_platform: bool) -> TrackSource {
        if let CustomSource::Solution {
            difficulty,
            number,
            layout,
        } = from
        {
            return TrackSource {
                kind: TrackKind::Puzzle,
                folder_environment: None,
                difficulty: Some(difficulty),
                number,
                layout: Some(layout),
            };
        }
        TrackSource {
            kind: if is_platform {
                TrackKind::Platform
            } else {
                TrackKind::Race
            },
            folder_environment: Some(environment),
            difficulty: None,
            number: match from {
                CustomSource::Slot(n) => n,
                _ => PACKED_FILE_NUMBER,
            },
            layout: match from {
                CustomSource::Layout(print) => Some(print),
                _ => None,
            },
        }
    }

    /// Where a custom track comes from, `None` for a built-in one.
    pub fn as_custom(&self) -> Option<CustomSource> {
        if self.kind == TrackKind::Puzzle {
            return Some(CustomSource::Solution {
                difficulty: self.difficulty?,
                number: self.number,
                layout: self.layout?,
            });
        }
        let custom =
            matches!(self.kind, TrackKind::Race | TrackKind::Platform) && self.difficulty.is_none();
        custom.then_some(match (self.layout, self.number) {
            (Some(print), _) => CustomSource::Layout(print),
            (None, PACKED_FILE_NUMBER) => CustomSource::PackedFile,
            (None, n) => CustomSource::Slot(n),
        })
    }

    /// The puzzle as it is given, if this is one or a solution of one.
    pub fn puzzle(&self) -> Option<TrackSource> {
        let is_puzzle = self.kind == TrackKind::Puzzle;
        is_puzzle.then_some(TrackSource {
            layout: None,
            ..*self
        })
    }

    /// The solution of this puzzle with this fingerprint. `None`: it is no puzzle.
    pub fn solved_by(&self, layout: [u8; 20]) -> Option<TrackSource> {
        let puzzle = self.puzzle()?;
        Some(TrackSource {
            layout: Some(layout),
            ..puzzle
        })
    }

    /// Every built-in source in [`TrackSource::order`]: 90 races, 15 platform tracks, 15 puzzles, 15 puzzle
    /// layouts, 3 prebuilds (138; the first 135 are the `Scenes/**.dcsc` files).
    pub fn all() -> Vec<TrackSource> {
        let mut v = Vec::with_capacity(138);
        for d in Difficulty::ALL {
            for e in Environment::ALL {
                for n in 0..RACES_PER_DIFFICULTY {
                    v.push(TrackSource {
                        kind: TrackKind::Race,
                        folder_environment: Some(e),
                        difficulty: Some(d),
                        number: n,
                        layout: None,
                    });
                }
            }
        }
        for kind in [
            TrackKind::Platform,
            TrackKind::Puzzle,
            TrackKind::PuzzleLayout,
        ] {
            for d in &Difficulty::ALL[..CHALLENGE_DIFFICULTIES] {
                for n in 0..CHALLENGES_PER_DIFFICULTY {
                    v.push(TrackSource {
                        kind,
                        folder_environment: None,
                        difficulty: Some(*d),
                        number: n,
                        layout: None,
                    });
                }
            }
        }
        for e in Environment::ALL {
            v.push(TrackSource {
                kind: TrackKind::Prebuild,
                folder_environment: Some(e),
                difficulty: None,
                number: e.index() as u8,
                layout: None,
            });
        }
        v.sort_by_key(|s| s.order());
        v
    }

    /// The sources that hold a `Track` table (123: every one except the 15 layouts).
    pub fn with_track_table() -> Vec<TrackSource> {
        Self::all()
            .into_iter()
            .filter(|s| s.has_track_table())
            .collect()
    }

    /// Whether its script has a `Track` table: not a puzzle layout, and not a custom track, which has no script.
    pub fn has_track_table(&self) -> bool {
        self.kind != TrackKind::PuzzleLayout && self.as_custom().is_none()
    }

    /// The script name the game loads (`raceTrackLoad`, `TrackEditor::enter`): `sta/practice/0`,
    /// `pla/easy/1`, `puz/hard/2`, `puz/hard/2-Layout`, `tracks/prebuild0`. For a custom track, which has no script, its
    /// [`CustomSource::name`], and for a layout `own/race/stadium/` with the fingerprint in hex, or for the solution of a puzzle that of the puzzle with the
    /// fingerprint, `puz/easy/0/...`. [`TrackSource::parse_own`] reads both.
    pub fn name(&self) -> String {
        if let Some(print) = self.layout {
            let print: String = print.iter().map(|b| format!("{b:02x}")).collect();
            if let Some(puzzle) = self.puzzle() {
                return format!("{}/{print}", puzzle.name());
            }
            let e = self.folder_environment.map_or("?", Environment::name);
            let e = e.to_ascii_lowercase();
            return format!("{OWN}/{}/{e}/{print}", self.kind.name());
        }
        if let Some(c) = self.as_custom() {
            return c.name();
        }
        let d = self.difficulty.map_or("", |d| d.name());
        match self.kind {
            TrackKind::Race => format!(
                "{}/{d}/{}",
                self.folder_environment.map_or("?", env_short),
                self.number
            ),
            TrackKind::Platform => format!("pla/{d}/{}", self.number),
            TrackKind::Puzzle => format!("puz/{d}/{}", self.number),
            TrackKind::PuzzleLayout => format!("puz/{d}/{}-Layout", self.number),
            TrackKind::Prebuild => format!("tracks/prebuild{}", self.number),
        }
    }

    /// Parses a [`TrackSource::name`] (any case). Only built-in sources parse.
    pub fn parse(name: &str) -> Option<TrackSource> {
        let lower = name.trim().to_ascii_lowercase();
        Self::all()
            .into_iter()
            .find(|s| s.name().to_ascii_lowercase() == lower)
    }

    /// Parses the [`TrackSource::name`] of a layout or of a solution (any case).
    pub fn parse_own(name: &str) -> Option<TrackSource> {
        let lower = name.trim().to_ascii_lowercase();
        let [first, kind, env, print] = lower.split('/').collect::<Vec<_>>()[..] else {
            return None;
        };
        let is_hex = print.len() == 40 && print.bytes().all(|b| b.is_ascii_hexdigit());
        let mut bytes = [0; 20];
        for (i, b) in bytes.iter_mut().enumerate().filter(|_| is_hex) {
            *b = u8::from_str_radix(&print[2 * i..2 * i + 2], 16).ok()?;
        }
        if first == PUZ && is_hex {
            return Self::parse(&format!("{PUZ}/{kind}/{env}"))?.solved_by(bytes);
        }
        if first != OWN {
            return None;
        }
        let is_platform = [TrackKind::Race, TrackKind::Platform]
            .into_iter()
            .find(|k| k.name() == kind)?
            == TrackKind::Platform;
        let env = Environment::ALL
            .into_iter()
            .find(|e| e.name().eq_ignore_ascii_case(env))?;
        let layout = CustomSource::Layout(bytes);
        is_hex.then(|| TrackSource::custom(layout, env, is_platform))
    }

    /// The VFS paths `ScriptFile::load` tries, in order (§1.1): `scripts/N.lua`, `scripts/N.luac`,
    /// `scenes/N.dcs`, `scenes/N.dcsc`.
    pub fn script_candidates(&self) -> [String; 4] {
        script_candidates(&self.name())
    }

    /// The `RaceSetup::mode` that loads it.
    pub fn mode(&self) -> u8 {
        self.kind.mode()
    }

    /// The text key of the display name (`getTrackName`): the environment's (`StadiumEnvironment`, ...) for
    /// races, `PlatformMode` / `PuzzleMode` for platform and puzzle sources (by mode, whatever their
    /// environment). Prebuilds have none (the editor shows the saved track's name), nor have custom tracks: theirs is
    /// [`crate::custom::TrackHeader::track_name`].
    pub fn display_key(&self) -> Option<&'static str> {
        if self.as_custom().is_some() {
            return None;
        }
        match self.kind {
            TrackKind::Race => self.folder_environment.map(|e| match e {
                Environment::Stadium => "StadiumEnvironment",
                Environment::Desert => "DesertEnvironment",
                Environment::Rally => "RallyEnvironment",
            }),
            TrackKind::Platform => Some("PlatformMode"),
            TrackKind::Puzzle | TrackKind::PuzzleLayout => Some("PuzzleMode"),
            TrackKind::Prebuild => None,
        }
    }

    /// The part `getTrackName` appends to the text: `'A' + difficulty` and `n + 1` (`"%s%c%d"`), e.g. `A1`.
    pub fn display_suffix(&self) -> Option<String> {
        self.difficulty
            .map(|d| format!("{}{}", d.letter(), u32::from(self.number) + 1))
    }

    /// The display name given the text of [`TrackSource::display_key`] (Latin-1 bytes as the text table holds
    /// them): text + suffix, decoded as Latin-1. Prebuilds: `Prebuild (<Environment>)`. Custom tracks:
    /// [`CustomSource::name`]; the solution of a puzzle after the puzzle's.
    pub fn display_name(&self, key_text: &[u8]) -> String {
        if let (Some(puzzle), Some(_)) = (self.puzzle(), self.layout) {
            return format!("{}, a solution", puzzle.display_name(key_text));
        }
        if let Some(c) = self.as_custom() {
            return c.name();
        }
        match (self.display_key(), self.display_suffix()) {
            (Some(_), Some(suffix)) => format!("{}{suffix}", crate::lua::latin1(key_text)),
            _ => format!(
                "Prebuild ({})",
                self.folder_environment.map_or("?", |e| e.name())
            ),
        }
    }

    /// Progress index (§1.3): races `difficulty × 15 + environment × 5 + n` (`RaceSetup::trackOrder`),
    /// platform and puzzle `n + difficulty × 3`. `None` for prebuilds.
    pub fn progress_index(&self) -> Option<u8> {
        // Checked: the fields are public, so a hand-built source may hold any number.
        let d = self.difficulty?.index();
        match self.kind {
            TrackKind::Race => {
                let e = self.folder_environment?.index() as u8;
                (d * 15 + e * RACES_PER_DIFFICULTY).checked_add(self.number)
            }
            TrackKind::Platform | TrackKind::Puzzle | TrackKind::PuzzleLayout => {
                self.number.checked_add(d * CHALLENGES_PER_DIFFICULTY)
            }
            TrackKind::Prebuild => None,
        }
    }

    /// Sort key for listing: kind (race, platform, puzzle, layout, prebuild), then the progress index (races in
    /// the game's track order), then the number.
    pub fn order(&self) -> (TrackKind, u8, u8) {
        (
            self.kind,
            self.progress_index().unwrap_or(self.number),
            self.number,
        )
    }

    /// The medal ghost files of a race (§2.5): `ghosts/<env>/<difficulty>/<n>/{bronze,silver,gold}.bin`, in
    /// ghost index order 0, 1, 2. `None` for other kinds.
    pub fn ghost_paths(&self) -> Option<[String; 3]> {
        if self.kind != TrackKind::Race {
            return None;
        }
        let e = env_short(self.folder_environment?);
        let d = self.difficulty?.name();
        Some(
            ["bronze", "silver", "gold"].map(|m| format!("ghosts/{e}/{d}/{}/{m}.bin", self.number)),
        )
    }
}

/// [`TrackSource::script_candidates`] for any script name.
pub fn script_candidates(name: &str) -> [String; 4] {
    [
        format!("scripts/{name}.lua"),
        format!("scripts/{name}.luac"),
        format!("scenes/{name}.dcs"),
        format!("scenes/{name}.dcsc"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_count_and_names() {
        let all = TrackSource::all();
        assert_eq!(all.len(), 138);
        assert_eq!(TrackSource::with_track_table().len(), 123);
        let count = |k| all.iter().filter(|s| s.kind == k).count();
        assert_eq!(count(TrackKind::Race), 90);
        assert_eq!(count(TrackKind::Platform), 15);
        assert_eq!(count(TrackKind::Puzzle), 15);
        assert_eq!(count(TrackKind::PuzzleLayout), 15);
        assert_eq!(count(TrackKind::Prebuild), 3);
        assert_eq!(all[0].name(), "sta/practice/0");
        assert_eq!(all[5].name(), "des/practice/0");
        assert_eq!(all[15].name(), "sta/easy/0");
        let p = TrackSource::parse("PUZ/Easy/2-layout").unwrap();
        assert_eq!(p.name(), "puz/easy/2-Layout");
        assert_eq!(
            TrackSource::parse("tracks/prebuild1")
                .unwrap()
                .script_candidates()[1],
            "scripts/tracks/prebuild1.luac"
        );
        assert!(TrackSource::parse("pla/bonus/0").is_none());
        let names: std::collections::BTreeSet<String> = all.iter().map(|s| s.name()).collect();
        assert_eq!(names.len(), 138);
    }

    #[test]
    fn indices_and_display() {
        let s = TrackSource::parse("ral/hard/4").unwrap();
        assert_eq!(s.progress_index(), Some(3 * 15 + 2 * 5 + 4));
        assert_eq!(s.display_key(), Some("RallyEnvironment"));
        assert_eq!(s.display_suffix().as_deref(), Some("D5"));
        assert_eq!(s.display_name(b"Rally "), "Rally D5");
        let p = TrackSource::parse("pla/extreme/2").unwrap();
        assert_eq!(p.progress_index(), Some(2 + 4 * 3));
        assert_eq!(s.ghost_paths().unwrap()[2], "ghosts/ral/hard/4/gold.bin");
        assert!(p.ghost_paths().is_none());
    }

    #[test]
    fn custom_sources() {
        for (from, name) in [
            (CustomSource::Slot(0), "slot 0"),
            (CustomSource::Slot(59), "slot 59"),
            (CustomSource::PackedFile, "packed track"),
        ] {
            for platform in [false, true] {
                let s = TrackSource::custom(from, Environment::Desert, platform);
                assert_eq!(s.as_custom(), Some(from));
                assert_eq!(s.name(), name);
                assert_eq!(s.display_name(b"Desert"), name);
                assert_eq!(s.mode(), if platform { 8 } else { 1 });
                // No script, no ghosts, no place among the built-in tracks' records.
                assert!(!s.has_track_table());
                assert_eq!(s.ghost_paths(), None);
                assert_eq!(s.progress_index(), None);
                assert_eq!(s.display_key(), None);
                assert_eq!(TrackSource::parse(&s.name()), None);
            }
        }
        assert!(TrackSource::all().iter().all(|s| s.as_custom().is_none()));
    }

    /// Like the puzzle in all that counts, and no track of the game.
    #[test]
    fn a_solution_is_named_after_its_puzzle() {
        let print: [u8; 20] = std::array::from_fn(|i| 0xF0 - i as u8);
        let mut names = std::collections::BTreeSet::new();
        for puzzle in TrackSource::all() {
            let solution = puzzle.solved_by(print);
            if puzzle.kind != TrackKind::Puzzle {
                assert_eq!((solution, puzzle.puzzle()), (None, None));
                continue;
            }
            let s = solution.expect("a solution");
            assert_eq!((puzzle.puzzle(), s.puzzle()), (Some(puzzle), Some(puzzle)));
            assert_eq!(s.solved_by(print), Some(s));
            let from = s.as_custom().expect("it is none of the game's");
            assert_eq!(TrackSource::custom(from, Environment::Rally, true), s);
            assert!(!s.has_track_table() && s.ghost_paths().is_none());
            assert_eq!((s.mode(), s.kind), (7, TrackKind::Puzzle));
            assert_eq!(TrackSource::parse(&s.name()), None);
            for name in [s.name(), s.name().to_uppercase()] {
                assert_eq!(TrackSource::parse_own(&name), Some(s), "{name}");
            }
            assert_eq!(TrackSource::parse_own(&puzzle.name()), None);
            names.insert(s.name());
        }
        assert_eq!(names.len(), 15);
        let s = TrackSource::parse("puz/easy/0").unwrap();
        let s = s.solved_by(print).unwrap();
        assert!(s.name().starts_with("puz/easy/0/f0ef"), "{}", s.name());
        assert_eq!(s.display_name(b"Puzzle "), "Puzzle B1, a solution");
        let hex = &s.name()[11..];
        for bad in [
            format!("puz/easy/9/{hex}"),
            format!("puz/bonus/0/{hex}"),
            format!("pla/easy/0/{hex}"),
            format!("sta/easy/0/{hex}"),
            format!("puz/easy/0/{}", &hex[1..]),
            format!("puz/easy/0/{hex}/"),
            format!("puz/easy/0-Layout/{hex}"),
            format!("own/puzzle/stadium/{hex}"),
        ] {
            assert_eq!(TrackSource::parse_own(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_layout_has_a_name_that_can_be_read() {
        let print: [u8; 20] = std::array::from_fn(|i| 7 * i as u8 + 3);
        for e in Environment::ALL {
            for platform in [false, true] {
                let s = TrackSource::custom(CustomSource::Layout(print), e, platform);
                assert_eq!(s.as_custom(), Some(CustomSource::Layout(print)));
                assert_eq!(TrackSource::parse_own(&s.name()), Some(s));
                let loud = s.name().to_uppercase();
                assert_eq!(TrackSource::parse_own(&loud), Some(s));
                assert_eq!(TrackSource::parse(&s.name()), None);
                assert!(!s.has_track_table() && s.ghost_paths().is_none());
                // No slot, and no layout of another kind.
                let others = [CustomSource::PackedFile, CustomSource::Slot(3)];
                assert!(
                    others
                        .iter()
                        .all(|o| TrackSource::custom(*o, e, platform) != s)
                );
                assert_ne!(
                    TrackSource::custom(CustomSource::Layout(print), e, !platform),
                    s
                );
            }
        }
        let hex = "0a".repeat(20);
        assert!(TrackSource::parse_own(&format!("own/race/desert/{hex}")).is_some());
        for bad in [
            format!("own/race/desert/{hex}0"),
            format!("own/race/desert/{}", &hex[1..]),
            format!("own/puzzle/desert/{hex}"),
            format!("own/race/moon/{hex}"),
            format!("own/race/desert/{}", "+a".repeat(20)),
            format!("own/race/desert/{}", "\u{e4}".repeat(20)),
            format!("own/race/{hex}"),
            "sta/easy/0".into(),
            "own".into(),
            String::new(),
        ] {
            assert_eq!(TrackSource::parse_own(&bad), None, "{bad}");
        }
    }
}
