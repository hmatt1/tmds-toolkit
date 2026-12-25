//! Ghost files in the library: what one is told by, what is said about it, and which races it fits (`docs/studio/library.md` 5.2). Only
//! the game's own part is read (`docs/formats/ghosts.md`); what lies behind it is kept with the file. Of our own block there, only what every
//! version of it has is looked at, and the track's fingerprint (`docs/formats/studio-ghost.md` 2.1, 2.2). Pure.

use std::cell::RefCell;
use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tmds_core::ghosts::{Ghost, Medal, MedalGhost, StreamEnd, TICK, flags, load_ghost};
use tmds_core::tracks::{HUD_MAX_TIME, TrackKind, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_session::{Retries, Score};
use tmds_sim::ghost::{Extra, read_extra};

use super::block_facts::{BlockFacts, OnBlocks};
use super::laid_out::given_away;

/// Four times as much as the longest drive that anything of ours records (30 minutes).
const MAX_LEN: usize = 8 << 20;
/// The game stores laps and checkpoints of a track in a byte each.
const MAX_COUNT: u32 = 255;
/// A second: less is no drive.
const MIN_RECORDS: usize = 60;
/// Records in which the car does something. An empty record is a single 0, so a file full of zeros has as many as one likes.
const MIN_MOVES: usize = 30;
/// Raw. The game's map reaches from 0 to 640 u; the medal ghosts go from -47 to 656.
const FAR: u32 = 4096 << 12;
/// How many records may follow the finish where the header's size is wrong. The game stops after 99.
const RUN_OUT: usize = 200;
/// Raw. The medal ghosts of a track begin at most 22 apart; other tracks with as many laps and checkpoints begin 1 u (4096) away or more.
const SAME_START: u32 = 256;

/// Whether two cars begin at the same place, both raw. The 15 puzzles all begin somewhere else, whatever somebody has built there.
pub fn is_same_start(a: [i32; 3], b: [i32; 3]) -> bool {
    let near = |(a, b): (i32, i32)| a.abs_diff(b) <= SAME_START;
    a.into_iter().zip(b).all(near)
}

/// How our own block begins, right behind the records.
const MARK: &[u8] = b"\xFFTMDSg\r\n";
/// Mark, version and length, and the check value at the end.
const MIN_BLOCK: usize = 16 + 20;

/// Whether our own block begins here, and is whole: then the file is a ghost, however short its drive is. Its last 20 bytes are the SHA-1 of
/// everything before them, the game's part included.
fn has_our_block(file: &[u8], at: usize) -> bool {
    let Some(block) = file.get(at..).filter(|b| b.len() >= MIN_BLOCK) else {
        return false;
    };
    let (rest, check) = file.split_at(file.len() - 20);
    block.starts_with(MARK)
        && block[12..16] == (block.len() as u32).to_le_bytes()
        && sha1_smol::Sha1::from(rest).digest().bytes() == check
}

/// The fingerprint of a track: the SHA-1 of its layout (`docs/formats/studio-ghost.md` 2.5). Written as 40 digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Print(pub [u8; 20]);

impl Serialize for Print {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let text: String = self.0.iter().map(|b| format!("{b:02x}")).collect();
        s.serialize_str(&text)
    }
}

impl<'de> Deserialize<'de> for Print {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let bad = || serde::de::Error::custom("no fingerprint");
        if !super::index::is_hash(&text) {
            return Err(bad());
        }
        let mut print = [0; 20];
        for (i, b) in print.iter_mut().enumerate() {
            *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
        }
        Ok(Self(print))
    }
}

/// Where the first version of our block has the fingerprint.
fn print_of(block: &[u8]) -> Option<Print> {
    let is_known = block.get(8..10) == Some(&[1, 0]);
    let print = block.get(16..36).filter(|_| is_known)?;
    Some(Print(print.try_into().ok()?))
}

/// The retries of a drive on a platform track (`docs/formats/studio-ghost.md` 2.2: its kind and its respawns). They are what counts there.
fn retries_of(block: &[u8]) -> Option<u32> {
    const PLATFORM: u8 = 1;
    let is_known = block.get(8..10) == Some(&[1, 0]) && block.get(36) == Some(&PLATFORM);
    let n = block.get(44..48).filter(|_| is_known)?;
    Some(u32::from_le_bytes(n.try_into().ok()?))
}

/// By which rules a ghost was driven, and so what it is rated by. A race that somebody has built can have the same blocks as a puzzle, and the same fingerprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RaceKind {
    Race,
    Platform,
    Puzzle,
}

impl RaceKind {
    /// Whether a drive of this kind can be of such a track.
    pub fn is_of(self, track: TrackKind) -> bool {
        let of = match self {
            Self::Race => TrackKind::Race,
            Self::Platform => TrackKind::Platform,
            Self::Puzzle => TrackKind::Puzzle,
        };
        of == track
    }
}

/// The kind in our own part of the file (`docs/formats/studio-ghost.md` 2.2).
fn kind_of(block: &[u8]) -> Option<RaceKind> {
    let is_known = block.get(8..10) == Some(&[1, 0]);
    match block.get(36).filter(|_| is_known)? {
        0 => Some(RaceKind::Race),
        1 => Some(RaceKind::Platform),
        2 => Some(RaceKind::Puzzle),
        _ => None,
    }
}

/// One that this version does not know is as good as none, and no reason to lose the rest.
fn known_kind<'de, D: Deserializer<'de>>(d: D) -> Result<Option<RaceKind>, D::Error> {
    let written = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(written).ok())
}

/// In [`Facts::more`]: our mark is in the file, but what is behind it is broken, or only a newer version can read it. Versions before that keep both like anything
/// they don't know.
const BROKEN: &str = "broken";
const NEWER: &str = "newer";

/// Why nobody here can tell from our own part of the file which track it was driven on.
fn unreadable(file: &[u8], ghost: &Ghost) -> Option<&'static str> {
    match read_extra(file, ghost) {
        Extra::Damaged(_) => Some(BROKEN),
        Extra::Newer { .. } => Some(NEWER),
        Extra::None | Extra::Good(_) => None,
    }
}

/// What the list says about a ghost. All of it can be read from its file again.
///
/// Versions from before platform tracks could be driven write back only what they know of this: with them the retries go, how it was driven, by which rules and on which blocks. [`super::index::Edit::Know`] brings all of that back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// The finish time, raw. 0: it does not finish.
    pub time: u32,
    pub laps: u32,
    /// Per lap.
    pub checkpoints: u32,
    /// Where the car stands when the clock starts, raw.
    pub start: [i32; 3],
    /// Which track it was driven on. With it, the file has the buttons as well. Only ghosts that were driven in the toolkit have that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<Print>,
    /// Why it was not driven in one go, as its file says ([`tmds_sim::ghost::Block::not_in_one_go`]; `Some(0)`: it was). `None`: the file does not say, or a version
    /// before there was this has made the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub going: Option<u32>,
    /// How often the car was put back, on a platform track, if our own part of the file says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<u32>,
    /// By which rules it was driven, if our own part of the file says it. A list that an earlier version has written does not have it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_kind"
    )]
    pub kind: Option<RaceKind>,
    /// The blocks of one's own that it was driven on, and which track that is without them.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::block_facts::if_known"
    )]
    pub own: Option<OnBlocks>,
    /// What a newer version has written there.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Ghost(Facts),
    /// It is one, but its drive breaks off in the middle.
    Damaged,
    No,
}

/// Whether a file is a ghost of the game. It has no mark of its own, so everything in it has to fit: the version, the counts, times that
/// the game can show, and above all the records. Each of them is written again by the game's rules and compared, up to the size that the
/// header names; and there has to be a drive in them.
pub fn look(file: &[u8]) -> Look {
    if file.len() > MAX_LEN {
        return Look::No;
    }
    // Checks the version, and that the tables fit into the file.
    let Ok(ghost) = Ghost::decode(file) else {
        return Look::No;
    };
    let h = ghost.header();
    let in_time = |t: u32| t <= HUD_MAX_TIME.unsigned_abs();
    let times = ghost.checkpoint_times();
    if h.lap_count > MAX_COUNT
        || h.checkpoint_count > MAX_COUNT
        || !in_time(h.finish_time)
        || !times.iter().all(|t| in_time(*t))
    {
        return Look::No;
    }
    let records = ghost.records();
    let Some(first) = records.first() else {
        return Look::No;
    };
    let start = first.position();
    let moves = records.iter().filter(|r| r.flags() != 0).count();
    // The first record says where the car is; without it, it would be in the corner of the map.
    let is_a_drive = records.len() >= MIN_RECORDS
        && moves >= MIN_MOVES
        && first.flags() & flags::MOVED != 0
        && start.iter().all(|p| p.unsigned_abs() < FAR);
    let behind = ghost.stream_offset() + ghost.stream_len();
    let is_ours = *ghost.end() == StreamEnd::Declared && has_our_block(file, behind);
    if !is_a_drive && !is_ours {
        return Look::No;
    }
    let is_whole = match ghost.end() {
        StreamEnd::Declared => true,
        // Two of the game's own files name a size that is too large, and nothing is missing.
        StreamEnd::CheckStopped(s) => {
            let finish = ghost.finish_record().unwrap_or(0);
            finish >= MIN_RECORDS && s.record - finish <= RUN_OUT
        }
        StreamEnd::Damaged(_) => false,
    };
    if !is_whole {
        return Look::Damaged;
    }
    let unreadable = unreadable(file, &ghost);
    let more = unreadable.map(|why| (why.to_owned(), true.into()));
    let is_read = is_ours && unreadable.is_none();
    let behind_it = match read_extra(file, &ghost) {
        Extra::Good(b) if is_read => Some(b),
        _ => None,
    };
    Look::Ghost(Facts {
        time: h.finish_time,
        laps: h.lap_count,
        checkpoints: h.checkpoint_count,
        start,
        track: is_read.then(|| print_of(&file[behind..])).flatten(),
        going: behind_it.as_ref().and_then(|b| b.not_in_one_go()),
        own: behind_it.as_ref().and_then(|b| OnBlocks::of(b)),
        retries: is_read.then(|| retries_of(&file[behind..])).flatten(),
        kind: is_read.then(|| kind_of(&file[behind..])).flatten(),
        more: more.into_iter().collect(),
    })
}

/// What only our own part of a ghost's file says. A version that does not know it leaves it out of the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Learnt {
    /// As [`Facts::retries`].
    pub retries: Option<u32>,
    /// As [`Facts::going`].
    pub going: Option<u32>,
    /// As [`Facts::kind`].
    pub kind: Option<RaceKind>,
    /// As [`Facts::own`].
    pub own: Option<OnBlocks>,
    /// As [`super::laid_out::given_away`].
    pub given_away: Option<String>,
}

impl Learnt {
    /// Whether the list can learn something from it.
    pub fn is_more_than(&self, facts: &Facts) -> bool {
        facts.retries.is_none() && self.retries.is_some()
            || facts.going.is_none() && self.going.is_some()
            || facts.kind.is_none() && self.kind.is_some()
            || facts.own.is_none() && self.own.is_some()
            || given_away(facts).is_none() && self.given_away.is_some()
    }
}

impl Facts {
    pub fn known(&self) -> Learnt {
        Learnt {
            retries: self.retries,
            going: self.going,
            kind: self.kind,
            own: self.own.clone(),
            given_away: given_away(self).map(str::to_owned),
        }
    }

    /// It was driven in the toolkit, and by which rules is not on the list: a version that does not know that has written it, and with the rules the blocks are gone, too.
    pub fn lacks_kind(&self) -> bool {
        self.track.is_some() && self.kind.is_none()
    }

    /// Whether this drive needs the block to be watched, or nobody can say that from the list.
    pub fn may_need(&self, block: &BlockFacts) -> bool {
        let is_unreadable = [BROKEN, NEWER].iter().any(|k| self.more.contains_key(*k));
        match &self.own {
            Some(on) => on.blocks.iter().any(|k| block.is_of(k)),
            None => self.lacks_kind() || is_unreadable,
        }
    }

    /// Its finish, if it has one, by which it is compared with others on this track ([`Score::rank`]).
    pub fn score_on(&self, track: &TrackSource) -> Option<Score> {
        self.score(Retries::on(track, self.retries))
    }

    fn score(&self, retries: Retries) -> Option<Score> {
        let time_raw = i32::try_from(self.time).ok().filter(|t| *t >= TICK)?;
        Some(Score { time_raw, retries })
    }

    pub fn has_finished(&self) -> bool {
        self.score(Retries::DontCount).is_some()
    }

    /// "1:02.18", on a platform track "2 retries, 1:02.18", or that it does not finish.
    pub fn time_text(&self) -> String {
        // The game shows a time that has just begun as 0:00.00; that is none.
        let retries = self.retries.map_or(Retries::DontCount, Retries::Known);
        self.score(retries)
            .map_or("not finished".into(), Score::text)
    }
}

/// Finds out the fingerprint of a race. That takes some milliseconds: it is placed for that.
pub type Prints = Box<dyn Fn(&TrackSource) -> Option<Print>>;

/// Where the game's 90 races begin, with their laps and checkpoints: as its own ghosts have them. Its platform tracks and puzzles have none, so a drive
/// there is known by its fingerprint alone.
pub struct Races {
    all: Vec<(TrackSource, Facts)>,
    prints: Prints,
    known: RefCell<HashMap<TrackSource, Option<Print>>>,
}

impl Races {
    /// Reads the gold ghosts, 27 ms for all.
    pub fn read(vfs: &Vfs<'_>, prints: Prints) -> Self {
        let gold = MedalGhost::all().into_iter();
        let gold = gold.filter(|g| g.medal == Medal::Gold);
        let races = gold.filter_map(|g| {
            let ghost = load_ghost(vfs, &g).ok()?;
            let (h, first) = (ghost.header(), ghost.records().first()?);
            let facts = Facts {
                time: h.finish_time,
                laps: h.lap_count,
                checkpoints: h.checkpoint_count,
                start: first.position(),
                track: None,
                going: None,
                retries: None,
                kind: None,
                own: None,
                more: serde_json::Map::new(),
            };
            Some((g.source, facts))
        });
        Self::new(races.collect(), prints)
    }

    fn new(all: Vec<(TrackSource, Facts)>, prints: Prints) -> Self {
        Self {
            all,
            prints,
            known: RefCell::default(),
        }
    }

    /// The tracks that a ghost can be of. Nearly always one; two of the 90 races have the same start, laps and checkpoints, and only a fingerprint
    /// tells them apart. None: it is of a platform track or a puzzle and does not say so, of a track that somebody has built, or it was made up.
    /// **None as well if its own part is broken, or of a newer version:** it was driven in the toolkit, perhaps on one of the game's tracks with other blocks on it, and
    /// laps and checkpoints would name the game's.
    pub fn places(&self, ghost: &Facts) -> Vec<TrackSource> {
        if [BROKEN, NEWER].iter().any(|k| ghost.more.contains_key(*k)) {
            return Vec::new();
        }
        let fits = |f: &Facts| {
            (f.laps, f.checkpoints) == (ghost.laps, ghost.checkpoints)
                && is_same_start(f.start, ghost.start)
        };
        let is_it = |t: &TrackSource| {
            let Some(print) = ghost.track else {
                return true;
            };
            let mut known = self.known.borrow_mut();
            *known.entry(*t).or_insert_with(|| (self.prints)(t)) == Some(print)
        };
        let all = self.all.iter().filter(|(_, f)| fits(f));
        let races: Vec<TrackSource> = all.map(|(t, _)| *t).filter(is_it).collect();
        if !races.is_empty() || ghost.track.is_none() {
            return races;
        }
        // Those without ghosts of the game.
        let mut others = TrackSource::with_track_table();
        others.retain(|t| matches!(t.kind, TrackKind::Platform | TrackKind::Puzzle));
        others.into_iter().filter(is_it).collect()
    }

    /// The race or platform track with this fingerprint. `ghost`: a drive that begins like those there, which saves placing all of them; its own start can be another one, since a block of
    /// one's own can be the start.
    pub fn with_print(&self, print: Print, ghost: &Facts) -> Option<TrackSource> {
        let like = Facts {
            track: Some(print),
            ..ghost.clone()
        };
        let is_driven = |t: &TrackSource| matches!(t.kind, TrackKind::Race | TrackKind::Platform);
        let first = self.places(&like).into_iter().find(is_driven);
        first.or_else(|| {
            let mut all = TrackSource::with_track_table().into_iter();
            all.find(|t| {
                let mut known = self.known.borrow_mut();
                is_driven(t) && *known.entry(*t).or_insert_with(|| (self.prints)(t)) == Some(print)
            })
        })
    }
}

/// The track with this name in the files, if it can be driven here.
pub fn race(name: &str) -> Option<TrackSource> {
    TrackSource::parse(name).filter(tmds_session::can_drive)
}

/// "Stadium E4 or Stadium E5"
pub fn names(places: &[TrackSource]) -> String {
    let names: Vec<String> = places.iter().map(race_name).collect();
    names.join(" or ")
}

/// As the list of tracks calls it in English.
pub fn race_name(t: &TrackSource) -> String {
    tmds_session::track_title(t)
}

/// What is said of the drives that Ctrl+Z has taken away, with the track where that is not the open one; what two buttons are called, and what the second
/// one does.
pub fn undone(s: &tmds_session::State) -> Option<(String, [&'static str; 3])> {
    let here = s.race.as_ref().map(|r| r.source);
    let all = s.undone.iter().filter_map(|u| {
        let name = &u.was.as_ref()?.1;
        let elsewhere = Some(u.track).filter(|t| Some(*t) != here);
        let on = elsewhere.map(|t| format!(" ({})", race_name(&t)));
        Some(format!("{name}{}", on.unwrap_or_default()))
    });
    let numbers = || s.undone.iter().filter_map(|u| u.was.as_ref()).map(|w| w.0);
    let is_safe = numbers().all(|n| s.is_binned(n) || s.is_still_kept(n));
    let more = match (is_safe, numbers().any(|n| s.is_still_kept(n))) {
        (true, false) => " In the recycle bin.",
        (true, true) if s.undone.len() == 1 => " Still in your library.",
        (true, true) => " None of them is lost.",
        (false, _) => "",
    };
    let (go, hover) = match is_safe {
        true => (["OK"; 2], "Hides this line"),
        false => (
            ["Let it go", "Let them go"],
            "Then nobody can bring back what is neither saved as a file nor in the recycle bin",
        ),
    };
    match &all.collect::<Vec<_>>()[..] {
        [] => None,
        [one] => {
            let text = format!("{one} was undone.{more}");
            Some((text, ["Bring it back", go[0], hover]))
        }
        [some @ .., last] => {
            let text = format!("{} and {last} were undone.{more}", some.join(", "));
            Some((text, ["Bring them back", go[1], hover]))
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "ghost_tests.rs"]
mod tests;
