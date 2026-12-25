//! Which block of TrackMania Nations Forever becomes which one here, and how much of a track that makes (`docs/studio/tmnf-import.md` 2 to 4).
//!
//! **By name only.** The shapes of the two games have not been compared. So what is said of a track's road says as well how many of its ends meet. What becomes a track here makes
//! [`convert`]; what is missing in it, and what could be put there, knows [`Gap`].

mod convert;
mod gaps;
mod ways;

use std::collections::{BTreeMap, HashSet};

use crate::build::{Block, Fits, MOST_FOLLOWED, Rests, Rules, Standing};
use crate::gbx::{Challenge, Placed};
use crate::pieces::{Catalog, Environment, Role};
use crate::tracks::GRID_SIZE;

pub use convert::{Converted, LEAST_DRIVEN, Part, Spot, SpotKind, convert};
pub use gaps::{Gap, MAX_GAPS, nearest, rows};
pub use ways::{Ways, ways};

/// The most blocks that a track here can have.
pub const MOST_BLOCKS: usize = crate::build::MAX_BLOCKS;

/// The block that stands here for one of theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Partner {
    /// Its number in the Stadium of the DS.
    pub id: u8,
    /// Their names agree, but another height is known, or they can hardly be the same.
    pub is_unsure: bool,
    /// Nobody drives on it.
    pub is_scenery: bool,
}

/// Blocks without a partner, by what they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    OpenPlatform,
    Dirt,
    Trench,
    Bridge,
    Tube,
    Fabric,
    Water,
    /// A road or a platform like those that have one.
    Road,
    Scenery,
    /// None that is known here: from another environment, from an extension, or of somebody's own.
    Unknown,
}

impl Kind {
    /// For people, in the plural.
    pub fn words(self) -> &'static str {
        match self {
            Self::OpenPlatform => "open platforms and their borders",
            Self::Dirt => "dirt",
            Self::Trench => "trenches",
            Self::Bridge => "sculpture bridges",
            Self::Tube => "tubes",
            Self::Fabric => "fabric",
            Self::Water => "water",
            Self::Road => "special roads and platforms",
            Self::Scenery => "scenery",
            Self::Unknown => "blocks that are not known here",
        }
    }

    /// One of them, for people.
    pub fn word(self) -> &'static str {
        match self {
            Self::OpenPlatform => "open platform",
            Self::Dirt => "dirt",
            Self::Trench => "trench",
            Self::Bridge => "sculpture bridge",
            Self::Tube => "tube",
            Self::Fabric => "fabric",
            Self::Water => "water",
            Self::Road => "special road",
            Self::Scenery => "scenery",
            Self::Unknown => "unknown block",
        }
    }

    /// The one with this [`Kind::code`].
    pub fn parse(code: &str) -> Option<Self> {
        let all = [
            Self::OpenPlatform,
            Self::Dirt,
            Self::Trench,
            Self::Bridge,
            Self::Tube,
            Self::Fabric,
            Self::Water,
            Self::Road,
            Self::Scenery,
            Self::Unknown,
        ];
        all.into_iter().find(|k| k.code() == code)
    }

    /// For programs. These never change.
    pub fn code(self) -> &'static str {
        match self {
            Self::OpenPlatform => "open_platform",
            Self::Dirt => "dirt",
            Self::Trench => "trench",
            Self::Bridge => "bridge",
            Self::Tube => "tube",
            Self::Fabric => "fabric",
            Self::Water => "water",
            Self::Road => "road",
            Self::Scenery => "scenery",
            Self::Unknown => "unknown",
        }
    }
}

/// Where a race begins: the start, and the one that is the finish as well.
const START: u8 = 0x04;
const MULTILAP: u8 = 0x17;

/// Plain road is one name there. Which block it is, its variant says: these are for 2 to 5. 0 and 1 are a single square and a dead end, which are not here.
const PLAIN_ROAD: [(u8, u8); 4] = [(2, 0x01), (3, 0x02), (4, 0x06), (5, 0x03)];

/// Of these the names agree, and so do the footprints as far as anybody has described them. Without `Stadium` in front.
const SURE: &[(&str, u8)] = &[
    // Curves, S-curves and forks.
    ("RoadMainGTCurve2", 0x0b),
    ("RoadMainGTCurve3", 0x0c),
    ("RoadMainGTCurve4", 0x0d),
    ("RoadMainGTCurve5", 0x0e),
    ("RoadMainGTDiag2x2", 0x0f),
    ("RoadMainGTDiag3x2", 0x10),
    ("RoadMainGTDiag4x3", 0x11),
    ("RoadMainGTDiag2x2Mirror", 0x12),
    ("RoadMainGTDiag3x2Mirror", 0x13),
    ("RoadMainGTDiag4x3Mirror", 0x14),
    ("RoadMainYShapedCurve2", 0x15),
    ("RoadMainYShapedDiag2", 0x16),
    // Start, finish, checkpoints; boost and engine off.
    ("RoadMainStart", 0x04),
    ("RoadMainFinish", 0x07),
    ("RoadMainStartFinish", 0x17),
    ("RoadMainCheckpoint", 0x18),
    ("RoadMainCheckpointUp", 0x66),
    ("RoadMainCheckpointDown", 0x67),
    ("RoadMainCheckpointLeft", 0x6f),
    ("RoadMainCheckpointRight", 0x70),
    ("GrassCheckpoint", 0x19),
    ("RoadMainTurbo", 0x08),
    ("RoadMainTurboUp", 0x68),
    ("RoadMainTurboDown", 0x69),
    ("RoadMainTurboLeft", 0x71),
    ("RoadMainTurboRight", 0x72),
    ("RoadMainFW", 0x09),
    // Obstacles.
    ("HolePillar", 0x1a),
    ("HolePillar2Front", 0x1b),
    ("HolePillar2Line", 0x1c),
    ("HolePillar3", 0x1d),
    ("HolePillarSlope", 0x3c),
    ("HolePillarTilt", 0x40),
    ("Hole", 0x1e),
    ("HoleSlope", 0x3d),
    ("HoleTilt", 0x41),
    ("Stretch", 0x1f),
    ("StretchSlope", 0x3e),
    ("StretchTilt", 0x42),
    ("LoopLeft", 0x23),
    ("LoopRight", 0x24),
    // Slopes.
    ("RoadMainSlopeBase", 0x59),
    ("RoadMainSlopeBase2", 0x05),
    ("RoadMainSlopeStraight", 0x58),
    ("RoadMainSlopeUBottom", 0x5a),
    ("RoadMainBiSlopeStart", 0x5b),
    ("RoadMainBiSlopeEnd", 0x5d),
    ("RoadMainGTDiag2x2Slope", 0x5e),
    ("RoadMainGTDiag3x2Slope", 0x5f),
    ("RoadMainGTDiag4x3Slope", 0x60),
    ("RoadMainGTDiag2x2SlopeMirror", 0x61),
    ("RoadMainGTDiag3x2SlopeMirror", 0x62),
    ("RoadMainGTDiag4x3SlopeMirror", 0x63),
    // Banked road.
    ("RoadTiltStraight", 0x6a),
    ("RoadTiltCorner", 0x44),
    ("RoadTiltGTCurve2", 0x45),
    ("RoadTiltGTCurve3", 0x46),
    ("RoadTiltGTCurve4", 0x47),
    ("RoadMainGTDiag2x2Tilt", 0x6b),
    ("RoadMainGTDiag3x2Tilt", 0x6c),
    ("RoadMainGTDiag2x2TiltMirror", 0x6d),
    ("RoadMainGTDiag3x2TiltMirror", 0x6e),
    ("RoadTiltTransition1Right", 0x48),
    ("RoadTiltTransition1Left", 0x49),
    ("RoadTiltTransition2Right", 0x4a),
    ("RoadTiltTransition2Left", 0x4b),
    ("RoadTiltCornerDownLeft", 0x4c),
    ("RoadTiltCornerDownRight", 0x4d),
    ("RoadTiltCornerUpRight", 0x4e),
    ("RoadTiltCornerUpLeft", 0x4f),
    ("RoadTiltGTCurve2DownLeft", 0x50),
    ("RoadTiltGTCurve2DownRight", 0x51),
    ("RoadTiltGTCurve2UpRight", 0x52),
    ("RoadTiltGTCurve2UpLeft", 0x53),
    ("RoadTiltTransition2CurveRight", 0x54),
    ("RoadTiltTransition2CurveLeft", 0x55),
    ("RoadTiltTransition2DiagLeft", 0x56),
    ("RoadTiltTransition2DiagRight", 0x57),
];

/// Of these the names agree, and another height is known or likely, or one there is two here.
const UNSURE: &[(&str, u8)] = &[
    ("RoadMainYShapedDiag2SlopeUp", 0x64),
    ("RoadMainYShapedDiag2SlopeDown", 0x65),
    ("RoadMainSlopeUTop", 0x5c),
    // Here there are two of each, for both ways.
    ("RoadMainFWSlope", 0xc7),
    ("RoadMainFWTilt", 0xc9),
    ("Bump", 0x20),
    ("BumpSlope", 0x3f),
    ("BumpTilt", 0x43),
    ("Ramp", 0x22),
    ("RampLow", 0x21),
    ("PlatformGridStraight", 0x73),
    ("PlatformSlope2Straight", 0x74),
    ("PlatformBiSlope2Start", 0x75),
    ("PlatformBiSlope2End", 0x76),
    ("PlatformToRoad", 0x77),
    ("PlatformToRoadMain", 0x78),
    ("PlatformToRoad2", 0x79),
    ("PlatformToRoad2Mirror", 0x7a),
    ("PlatformCheckpoint", 0x7b),
    ("PlatformCheckpointUp", 0x7c),
    ("PlatformCheckpointDown", 0x7d),
    ("PlatformCheckpointLeft", 0x7e),
    ("PlatformCheckpointRight", 0x7f),
    ("PlatformTurbo", 0x82),
    ("PlatformTurboUp", 0x83),
    ("PlatformTurboDown", 0x84),
    ("PlatformTurboLeft", 0x85),
    ("PlatformTurboRight", 0x86),
    ("PlatformLoopStart", 0x87),
    ("PlatformLoopEnd", 0x88),
    ("PlatformWallBorder", 0x89),
    ("PlatformWall1", 0x8b),
    ("PlatformWall2", 0x8c),
    ("PlatformWall4", 0x8d),
    ("CheckpointRingV", 0x80),
    ("CheckpointRingH", 0x81),
];

/// Nobody drives on them.
const SCENERY: &[(&str, u8)] = &[
    ("Airship", 0x94),
    ("SculptA", 0xaa),
    ("SculptB", 0xab),
    ("SculptC", 0xac),
];

/// What the rest is, by how the name begins. The first one that fits counts.
const KINDS: &[(&str, Kind)] = &[
    ("Circuit", Kind::OpenPlatform),
    ("RoadDirt", Kind::Dirt),
    ("Dirt", Kind::Dirt),
    ("Trench", Kind::Trench),
    ("SculptBridge", Kind::Bridge),
    ("SculptArch", Kind::Bridge),
    ("Tube", Kind::Tube),
    ("Fabric", Kind::Fabric),
    ("Water", Kind::Water),
    ("Pool", Kind::Water),
    ("Road", Kind::Road),
    ("Platform", Kind::Road),
    ("CheckpointRing", Kind::Road),
    ("Bump", Kind::Road),
    ("Inflatable", Kind::Scenery),
    ("Deco", Kind::Scenery),
    ("Control", Kind::Scenery),
    ("Podium", Kind::Scenery),
    ("Airship", Kind::Scenery),
    ("Sculpt", Kind::Scenery),
    ("Grass", Kind::Scenery),
];

/// The name as the tables have it. Parts and blocks of that game are not always spelled alike (`FreeWheeling` and `FW`, `Start` and `StartLine`), so both are taken.
fn key(name: &str) -> Option<String> {
    let name = name.strip_prefix("Stadium")?;
    let mut key = name
        .replace("FreeWheeling", "FW")
        .replace("MultiLap", "StartFinish");
    for line in ["StartFinish", "Finish", "Start"] {
        if key.strip_suffix("Line").is_some_and(|k| k.ends_with(line)) {
            key.truncate(key.len() - "Line".len());
        }
    }
    // Obstacles are called with or without the road that they stand on.
    for part in [
        "HolePillar",
        "Hole",
        "Stretch",
        "Bump",
        "LoopLeft",
        "LoopRight",
    ] {
        for road in ["RoadMain", "Road"] {
            if key.strip_prefix(road).is_some_and(|k| k.starts_with(part)) {
                key.drain(..road.len());
            }
        }
    }
    if let Some(rest) = key.strip_prefix("Bump1") {
        key = format!("Bump{rest}");
    }
    if key == "CheckpointRingHRoad" {
        key.truncate("CheckpointRingH".len());
    }
    Some(key)
}

/// The name of a block as it can be repeated. In a file it can be any words of a stranger: only what looks like a name of the game is one.
pub fn plain_name(name: &str) -> &str {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    match name.len() <= 64 && !name.is_empty() && name.chars().all(is_name) {
        true => name,
        false => "(another name)",
    }
}

/// The block that stands here for this one, or what kind it is if there is none.
///
/// # Errors
/// What it is, if nothing here stands for it.
pub fn partner(name: &str, variant: u8) -> Result<Partner, Kind> {
    let key = key(name).ok_or(Kind::Unknown)?;
    let of = |id, is_unsure, is_scenery| Partner {
        id,
        is_unsure,
        is_scenery,
    };
    if key == "RoadMain" {
        let plain = PLAIN_ROAD.iter().find(|(v, _)| *v == variant);
        return plain.map(|(_, id)| of(*id, false, false)).ok_or(Kind::Road);
    }
    let find = |all: &[(&str, u8)]| all.iter().find(|(k, _)| *k == key).map(|(_, id)| *id);
    if let Some(id) = find(SURE) {
        return Ok(of(id, false, false));
    }
    if let Some(id) = find(UNSURE) {
        return Ok(of(id, true, false));
    }
    if let Some(id) = find(SCENERY) {
        return Ok(of(id, true, true));
    }
    let kind = KINDS.iter().find(|(begins, _)| key.starts_with(begins));
    Err(kind.map_or(Kind::Unknown, |(_, kind)| *kind))
}

/// The other way round: what their game calls the block that has this one as its partner, and in which form. For whoever writes a track as theirs, as tests do.
pub fn their_name(id: u8) -> Option<(String, u8)> {
    if let Some((variant, _)) = PLAIN_ROAD.iter().find(|(_, i)| *i == id) {
        return Some(("StadiumRoadMain".to_owned(), *variant));
    }
    // Of two pairs only one is named.
    let id = match id {
        0xc8 => 0xc7,
        0xca => 0xc9,
        id => id,
    };
    let mut all = SURE.iter().chain(UNSURE).chain(SCENERY);
    let found = all.find(|(_, i)| *i == id)?;
    Some((format!("Stadium{}", found.0), 0))
}

/// How a block is turned here. One quarter leads the other way round there. `rest`: how it is turned here if it is not turned there.
pub fn turn(there: u8, rest: u8) -> u8 {
    (4 - there % 4 + rest) % 4
}

/// How each kind of block is turned here if it is not turned there, by its number here.
///
/// The two games don't mean the same by *not turned*, and it differs from block to block. No description says it for each, so it is worked out of the tracks themselves ([`Rests`]).
pub type Turns = BTreeMap<u8, u8>;

/// Works out [`Turns`] from tracks of Stadium. The more there are, the more kinds are certain.
pub fn turns<'a>(tracks: impl IntoIterator<Item = &'a Challenge>, here: Here<'_>) -> Turns {
    seen(tracks, here).settle(usual_turn)
}

fn seen<'a>(tracks: impl IntoIterator<Item = &'a Challenge>, here: Here<'_>) -> Rests {
    let rules = Rules::new(here.catalog);
    let mut rests = Rests::default();
    for track in tracks {
        let of = |b: &Placed| {
            let p = partner(&b.name, b.variant()).ok()?;
            let way = |rest| standing(rules, p.id, b, rest).0;
            (!p.is_scenery && !b.is_added_by_the_game()).then(|| [0, 1, 2, 3].map(way))
        };
        let blocks: Vec<[Standing; 4]> = track.blocks.iter().filter_map(of).collect();
        rests.see(here.fits, &blocks);
    }
    rests
}

/// As long as no track says more. A guess: half round for the start and all that is built like it here, a quarter for the rest.
fn usual_turn(id: u8) -> u8 {
    let is_like_the_start = [START, MULTILAP, 0x07, 0x18, 0x19].contains(&id);
    if is_like_the_start { 2 } else { 3 }
}

/// Where a block stands here, and how many cells it takes so.
fn standing(rules: Rules<'_>, id: u8, b: &Placed, rest: u8) -> (Standing, [u8; 3]) {
    let turn = turn(b.turn, rest);
    let block = Block {
        id,
        cell: [0; 3],
        turn,
        own: None,
    };
    let size = rules.size(Environment::Stadium, block).unwrap_or([1; 3]);
    let cell = cell(b.cell, size);
    (Standing { id, cell, turn }, size)
}

/// The cell by which a block is named here. There it is the one with the lowest x and z of all that it takes, here the one with the highest x and the lowest z; and the
/// ground is one row lower. `size`: as it is turned.
pub fn cell(there: [u8; 3], size: [u8; 3]) -> [i32; 3] {
    let [x, y, z] = there.map(i32::from);
    [x + i32::from(size[0]) - 1, y - 1, z]
}

/// What one of their blocks becomes here.
enum Becomes {
    /// The game there has put it down by itself.
    Added,
    /// It has no partner.
    Nothing(Kind),
    /// It has one, which can't stand at that height.
    NotAtThatHeight(Kind),
    /// `size`: how many cells it takes. Without the game it is 1.
    Stands {
        partner: Partner,
        at: Standing,
        size: [u8; 3],
    },
}

fn becomes(b: &Placed, rules: Option<(Rules<'_>, &Turns)>) -> Becomes {
    if b.is_added_by_the_game() {
        return Becomes::Added;
    }
    let partner = match partner(&b.name, b.variant()) {
        Ok(p) => p,
        Err(kind) => return Becomes::Nothing(kind),
    };
    let id = partner.id;
    let Some((rules, turns)) = rules else {
        let cell = cell(b.cell, [1; 3]);
        return Becomes::Stands {
            partner,
            at: Standing { id, cell, turn: 0 },
            size: [1; 3],
        };
    };
    let rest = turns.get(&id).copied().unwrap_or(usual_turn(id));
    let (at, size) = standing(rules, id, b, rest);
    let (low, top) = rules.rows(Environment::Stadium, id).unwrap_or((1, 0));
    if !(i32::from(low)..=i32::from(top)).contains(&at.cell[1]) {
        return Becomes::NotAtThatHeight(match partner.is_scenery {
            true => Kind::Scenery,
            false => Kind::Road,
        });
    }
    Becomes::Stands { partner, at, size }
}

/// Which cells it reaches along x, y and z, both ends included.
fn reach(cell: [i32; 3], size: [u8; 3]) -> [[i32; 2]; 3] {
    let [w, h, d] = size.map(i32::from);
    [
        [cell[0] - w + 1, cell[0]],
        [cell[1], cell[1] + h - 1],
        [cell[2], cell[2] + d - 1],
    ]
}

/// Blocks of one name that have no partner, or that can't stand where they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub name: String,
    pub count: usize,
    pub kind: Kind,
}

/// How far one gets on the road, over jumps as well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoadFound {
    /// How many blocks it has from the start on.
    pub blocks: usize,
    /// How many times it goes on only behind a place where nothing stands: a jump, or a large block that is missing.
    pub jumps: usize,
    /// How many checkpoints are on it, and how many blocks with one the track has.
    pub checkpoints: [usize; 2],
    pub has_finish: bool,
    /// Where it stops, if there is no finish on it.
    pub stop: Option<StopFound>,
    /// Of all blocks with a partner: how many ends of a road lead into another one, and how many stop at one that is beside them.
    pub meets: u32,
    pub misses: u32,
    /// The same for each name with more misses than others: the block here may look another way, or be another one.
    pub doubtful: Vec<(String, u32, u32)>,
}

impl RoadFound {
    /// Whether the blocks go together so well that what is said of the road can be believed: for one end that misses the road beside it, 6 meet. So it is on all 31 Stadium tracks of the
    /// DS, and on 4 of them if each kind of block is turned some wrong way.
    pub fn is_likely(&self) -> bool {
        self.meets >= 6 * self.misses
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopFound {
    /// So many blocks from the start on, that one included.
    pub after: usize,
    /// The last block, as the file has it: its name and cell.
    pub last: (String, [u8; 3]),
    /// A block without a partner that stands behind it. Only the cell is known by which the file names it, so a large one may be there and not be found.
    pub missing: Option<String>,
}

/// What can be said about a track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    /// Without those that the game has added by itself.
    pub blocks: usize,
    pub added_by_the_game: usize,
    /// How many have a partner, and can stand where they are if that is known.
    pub fit: usize,
    /// How many of these are not sure.
    pub unsure: usize,
    /// Those without one, the most frequent first.
    pub left: Vec<Left>,
    /// Those that have one which can't stand there: only on the ground, only above it, or not so high. `None`: nobody can say without the game.
    pub misplaced: Option<Vec<Left>>,
    /// How many of those that fit are driven on.
    pub driven_on: usize,
    /// How many cells those reach along x, y and z. Without the game it is at least as many.
    pub size: [u32; 3],
    /// `None`: nobody can say without the game.
    pub road: Option<RoadFound>,
    /// It has no start.
    pub has_start: bool,
    pub skins: usize,
}

impl Counted {
    /// Whether nothing that is driven on is missing.
    pub fn is_whole(&self) -> bool {
        let all = self.left.iter().chain(self.misplaced.iter().flatten());
        self.blocks > 0 && all.into_iter().all(|l| l.kind == Kind::Scenery)
    }

    /// Whether what is driven on has room here. Without the game a track can only be too large for certain.
    pub fn has_room(&self) -> bool {
        self.driven_on <= MOST_BLOCKS && self.size.iter().all(|v| *v <= GRID_SIZE.into())
    }
}

/// What is known of the DS game, for whoever has it.
#[derive(Clone, Copy)]
pub struct Here<'a> {
    pub catalog: &'a Catalog,
    /// Of Stadium.
    pub fits: &'a Fits,
}

/// Counts what of a track there is here. Only for tracks of Stadium. With the game, `turns` says how blocks are turned.
pub fn count(track: &Challenge, here: Option<(Here<'_>, &Turns)>) -> Counted {
    let mut left: BTreeMap<(&str, Kind), usize> = BTreeMap::new();
    let mut misplaced: BTreeMap<(&str, Kind), usize> = BTreeMap::new();
    let mut out = Counted {
        blocks: 0,
        added_by_the_game: 0,
        fit: 0,
        unsure: 0,
        left: Vec::new(),
        misplaced: None,
        driven_on: 0,
        size: [0; 3],
        road: None,
        has_start: false,
        skins: 0,
    };
    let rules = here.map(|(h, turns)| (Rules::new(h.catalog), turns));
    let mut bounds: Option<[[i32; 2]; 3]> = None;
    let mut roads: Vec<(Standing, &Placed)> = Vec::new();
    let mut gaps: Vec<&Placed> = Vec::new();
    for b in &track.blocks {
        let is = becomes(b, rules);
        if matches!(is, Becomes::Added) {
            out.added_by_the_game += 1;
            continue;
        }
        out.blocks += 1;
        out.skins += usize::from(b.has_skin);
        let (p, at, size) = match is {
            Becomes::Added => continue,
            Becomes::Nothing(kind) => {
                *left.entry((&b.name, kind)).or_default() += 1;
                gaps.push(b);
                continue;
            }
            Becomes::NotAtThatHeight(kind) => {
                *misplaced.entry((&b.name, kind)).or_default() += 1;
                gaps.push(b);
                continue;
            }
            Becomes::Stands { partner, at, size } => (partner, at, size),
        };
        out.fit += 1;
        out.unsure += usize::from(p.is_unsure);
        if p.is_scenery {
            continue;
        }
        out.driven_on += 1;
        let reach = reach(at.cell, size);
        let all = bounds.get_or_insert(reach);
        for (all, one) in all.iter_mut().zip(reach) {
            *all = [all[0].min(one[0]), all[1].max(one[1])];
        }
        out.has_start |= [START, MULTILAP].contains(&p.id);
        roads.push((at, b));
    }
    if let Some([x, y, z]) = bounds {
        let long = |[from, to]: [i32; 2]| (to - from + 1).unsigned_abs();
        // It can't be moved up or down: rows are counted from the ground.
        out.size = [long(x), long([y[0].min(0), y[1]]), long(z)];
    }
    let sorted = |all: BTreeMap<(&str, Kind), usize>| {
        let one = |((name, kind), count): ((&str, Kind), usize)| Left {
            name: name.to_owned(),
            count,
            kind,
        };
        let mut all: Vec<Left> = all.into_iter().map(one).collect();
        all.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        all
    };
    out.left = sorted(left);
    if let Some((here, _)) = here {
        out.misplaced = Some(sorted(misplaced));
        out.road = road(&roads, &gaps, here);
    }
    out
}

fn road(standing: &[(Standing, &Placed)], gaps: &[&Placed], here: Here<'_>) -> Option<RoadFound> {
    let blocks: Vec<Standing> = standing.iter().map(|(s, _)| *s).collect();
    let env = here.catalog.env(Environment::Stadium);
    let is = |i: usize, role| env.roles_of(blocks[i].id).contains(&role);
    let all = || 0..blocks.len();
    if blocks.len() > MOST_FOLLOWED {
        return None;
    }
    let start = all().find(|i| [START, MULTILAP].contains(&blocks[*i].id))?;
    let roads = here.fits.roads(&blocks);
    let holes: HashSet<[i32; 2]> = gaps
        .iter()
        .map(|b| [b.cell[0], b.cell[2]].map(i32::from))
        .collect();
    let is_hole = |square| holes.contains(&square);
    let found = roads.from(start, is_hole);
    let mut names: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
    for (m, (_, b)) in roads.meeting().iter().zip(standing) {
        let of = names.entry(&b.name).or_default();
        *of = [of[0] + m.meets, of[1] + m.misses];
    }
    let sum = |i: usize| names.values().map(|v| v[i]).sum();
    let doubtful = names.iter().filter(|(_, [meets, misses])| misses > meets);
    let doubtful = doubtful.map(|(n, [meets, misses])| ((*n).to_owned(), *meets, *misses));
    // On a track with laps the start is the finish as well, if the road comes back to it.
    let is_lap = is(start, Role::Multilap) && roads.comes_back(start, is_hole);
    let has_finish = is_lap || found.blocks.iter().any(|i| is(*i, Role::Finish));
    let stop = found.stops.first().filter(|_| !has_finish).map(|s| {
        let (_, last) = standing[s.block];
        let there = |b: &&&Placed| [b.cell[0], b.cell[2]].map(i32::from) == s.behind;
        // The one that is nearest in height.
        let missing = gaps.iter().filter(there);
        let missing = missing.min_by_key(|b| b.cell[1].abs_diff(last.cell[1]));
        StopFound {
            after: s.after,
            last: (last.name.to_string(), last.cell),
            missing: missing.map(|b| b.name.to_string()),
        }
    });
    Some(RoadFound {
        blocks: found.blocks.len(),
        jumps: found.jumps,
        checkpoints: [
            found
                .blocks
                .iter()
                .filter(|i| is(**i, Role::Checkpoint))
                .count(),
            all().filter(|i| is(*i, Role::Checkpoint)).count(),
        ],
        has_finish,
        stop,
        meets: sum(0),
        misses: sum(1),
        doubtful: doubtful.collect(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn names_lead_to_blocks() {
        let id = |name: &str, variant| partner(name, variant).map(|p| p.id);
        // One name, five blocks.
        let plain = [0, 1, 2, 3, 4, 5, 6].map(|v| id("StadiumRoadMain", v).ok());
        let is = [
            None,
            None,
            Some(0x01),
            Some(0x02),
            Some(0x06),
            Some(0x03),
            None,
        ];
        assert_eq!(plain, is);
        // Both spellings, with and without the road.
        for (a, b, is) in [
            ("StadiumRoadMainFW", "StadiumRoadMainFreeWheeling", 0x09),
            ("StadiumRoadMainStartLine", "StadiumRoadMainStart", 0x04),
            ("StadiumRoadMainFinishLine", "StadiumRoadMainFinish", 0x07),
            (
                "StadiumRoadMainStartFinishLine",
                "StadiumRoadMainMultiLap",
                0x17,
            ),
            ("StadiumBump1Slope", "StadiumRoadMainBumpSlope", 0x3f),
            ("StadiumRoadStretch", "StadiumRoadMainStretch", 0x1f),
            (
                "StadiumHolePillar2Front",
                "StadiumRoadMainHolePillar2Front",
                0x1b,
            ),
            ("StadiumLoopLeft", "StadiumRoadLoopLeft", 0x23),
            ("StadiumCheckpointRingHRoad", "StadiumCheckpointRingH", 0x81),
        ] {
            assert_eq!((id(a, 0), id(b, 0)), (Ok(is), Ok(is)), "{a}, {b}");
        }
        // What only begins alike is another one.
        for (name, kind) in [
            ("StadiumRoadMainGTCurve6", Kind::Road),
            ("StadiumRoadMainTurboRoulette", Kind::Road),
            ("StadiumCircuitBase", Kind::OpenPlatform),
            ("StadiumRoadDirtHigh", Kind::Dirt),
            ("StadiumSculptBridgeStraight", Kind::Bridge),
            ("StadiumInflatableCastle", Kind::Scenery),
            ("StadiumSomething", Kind::Unknown),
            ("DesertRoad", Kind::Unknown),
            ("", Kind::Unknown),
        ] {
            assert_eq!(id(name, 3), Err(kind), "{name}");
        }
    }

    /// No name is there twice, no block stands for two, and all 124 of the DS are there.
    #[test]
    fn the_table_is_whole() {
        let all = || SURE.iter().chain(UNSURE).chain(SCENERY);
        let names: BTreeSet<&str> = all().map(|(n, _)| *n).collect();
        let mut ids: BTreeSet<u8> = all().map(|(_, id)| *id).collect();
        assert_eq!((names.len(), ids.len()), (all().count(), all().count()));
        ids.extend(PLAIN_ROAD.map(|(_, id)| id));
        // Of two pairs only one is named.
        ids.extend([0xc8, 0xca]);
        assert_eq!(ids.len(), 124);
        for (name, id) in all() {
            let found = partner(&format!("Stadium{name}"), 0).expect(name);
            assert_eq!(found.id, *id, "{name}");
        }
    }

    #[test]
    fn turns_and_cells_are_named_otherwise() {
        assert_eq!([0, 1, 2, 3].map(|t| turn(t, 0)), [0, 3, 2, 1]);
        assert_eq!([0, 1, 2, 3].map(|t| turn(t, 3)), [3, 2, 1, 0]);
        // A curve of 3 x 2 squares on the ground: it takes x 10 to 12 and z 5 to 6.
        assert_eq!(cell([10, 1, 5], [3, 1, 2]), [12, 0, 5]);
        assert_eq!(cell([0, 0, 0], [1, 1, 1]), [0, -1, 0], "below the ground");
    }
}

#[cfg(test)]
#[path = "nations_rom_tests.rs"]
mod rom_tests;
