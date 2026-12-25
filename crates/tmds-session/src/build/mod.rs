//! Tracks that are built here (`docs/studio/track-builder.md`): what is undone of them, what is kept beside that, their file, and what
//! commands do with them.
//!
//! **What undo is about** is one value of the document for a whole track, [`BuiltTrack`]. **What it is not about** is a [`Record`]: the
//! track's id, its times, its states from before, and whatever else its file has. Both together are the file.

mod commands;
mod file;
mod into_game;
#[cfg(any(test, feature = "made-up"))]
pub mod made_up;
mod nations;
mod own;
#[cfg(test)]
mod own_tests;
mod share;
mod solve;
#[cfg(test)]
mod solve_tests;
mod tested;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value as Json};
use tmds_core::build::shared::GameTrack;
use tmds_core::build::{Block, End, Fits, Layout, Offer, Puzzle, Rules};
use tmds_core::custom::{Missing, PackedTrack, WornTrack, missing};
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::{Environment, Role};
use tmds_core::tracks::{TimeOfDay, Track, TrackKind, TrackLibrary, TrackSource, env_short};

use crate::document::{Document, Part, Value};
use crate::error::{Error, Kind};
use crate::history::Caller;
use crate::own_blocks::{MadeBlock, OwnBlocks, TriedOut, TryOut};
use crate::score::{Retries, Score};

pub use commands::{BlockAt, EndAt, NewBlock, PlaceAt, SideName, TrackRef};
pub use file::{LeftOut, MAX_TRACK_FILE, is_ours, name_of};
pub(crate) use file::{read, write, write_to_store};
pub use into_game::{DrivenHere, ForASave, GameFiles, has_own};
pub use nations::{Filler, FromNations, is_gbx, read_nations};
pub use own::{OwnRef, ReadFile};
pub use share::{
    GamesPart, GoesAlong, MAX_SHARED_FILE, MAX_SHARED_GHOSTS, SharedTrack, TrackFromFile,
    can_be_read, is_a_track, missing_in_words,
};
pub use solve::medal_of;
pub(crate) use tested::Tested;
pub use tested::{Finished, TestDrive};

/// Tracks in a project.
pub const MAX_TRACKS: usize = 500;
/// States from before that stay with a track.
pub const MAX_BEFORE: usize = 5;
/// Times that stay with a track, each of another layout or kind.
pub const MAX_TIMES: usize = 50;
/// The laps the game's editor offers for a track with a multilap start.
pub const LAPS: (u8, u8) = (2, 50);

/// A track as undo knows it.
#[derive(Clone, PartialEq, Eq)]
pub struct BuiltTrack {
    pub name: Arc<str>,
    pub layout: Layout,
    /// They only count with a multilap start.
    pub laps: u8,
}

/// Without the name, which can be personal.
impl fmt::Debug for BuiltTrack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} blocks, {} laps", self.layout.len(), self.laps)
    }
}

impl BuiltTrack {
    pub(crate) fn size(&self) -> usize {
        let own: usize = self.layout.own().iter().map(|(o, _)| o.size()).sum();
        let blocks = tmds_core::build::MAX_BLOCKS * size_of::<Block>();
        self.name.len() + size_of::<Self>() + blocks + own
    }

    /// The laps a race on it has: one without a multilap start.
    pub fn laps_driven(&self, game: &BlockKit) -> u8 {
        if game.starts_multilap(&self.layout) {
            self.laps.max(LAPS.0)
        } else {
            1
        }
    }
}

/// A state of the track that somebody can go back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Before {
    /// Seconds since 1970.
    pub when: u64,
    pub laps: u8,
    pub layout: Layout,
    /// What a newer version has written there.
    more: Map<String, Json>,
}

/// The best time on a layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BestTime {
    /// [`TrackLayout::fingerprint`].
    pub layout: [u8; 20],
    /// By which rules it was driven: a race, a platform track or a puzzle.
    pub kind: TrackKind,
    pub time_raw: u32,
    pub retries: u32,
    more: Map<String, Json>,
}

/// Where a time's drive is in the file.
const DRIVE: &str = "drive";
/// And why it was not driven in one go, if it was not: [`tmds_sim::ghost::WENT_BACK`] and the like.
const NOT_IN_ONE_GO: &str = "not_in_one_go";

impl BestTime {
    /// How it was driven, if that is known.
    pub fn drive(&self) -> Option<TestDrive> {
        TestDrive::read(self.more.get(DRIVE)?)
    }

    /// Whether somebody has driven it from the start to the finish without going back in time. Only such a time can become the author's.
    pub fn is_one_go(&self) -> bool {
        self.more.get(NOT_IN_ONE_GO).is_none_or(|bits| {
            let bits = bits.as_u64().and_then(|b| u32::try_from(b).ok());
            bits.is_some_and(tmds_sim::ghost::is_one_go)
        })
    }
}

/// Where a track is besides this window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrackKept {
    /// Only here, and gone with the window.
    #[default]
    Open,
    /// On its way into the storage.
    Waits,
    Kept,
}

/// What belongs to a track and is not undone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// Random, made once. It tells that two files are the same track.
    pub id: Option<[u8; 8]>,
    /// Seconds since 1970; 0 if nobody knows.
    pub changed: u64,
    /// The oldest first.
    pub before: Vec<Before>,
    /// The latest last.
    pub times: Vec<BestTime>,
    /// Every other field of the file, as it was.
    rest: Map<String, Json>,
    /// Times and states from before that this version can't read, as they were: a newer one may.
    other_times: Vec<Json>,
    other_before: Vec<Json>,
    /// The blocks of one's own as they were in the file, if there is such a state: it names them by their places in this list.
    other_own: Vec<Json>,
    /// The state at the beginning of this visit is among those from before, or there was none.
    pub(crate) is_state_kept: bool,
    /// Who has made it in this project. `None`: it came from the person's library or a file of theirs.
    pub(crate) made_by: Option<Caller>,
    /// Another one after every change of the track or of this, and in no other track: whoever stores tracks goes by it.
    pub(crate) version: u64,
    /// See [`TrackKept`], and the version of which it was said.
    pub(crate) kept: TrackKept,
    pub(crate) kept_version: u64,
    /// Programs that the person has let into it.
    pub(crate) let_in: BTreeSet<Caller>,
    /// See [`Record::no_solution`].
    pub(crate) no_solution: Option<String>,
}

impl Record {
    pub fn is_platform(&self) -> bool {
        self.rest.get("kind").and_then(Json::as_str) == Some("platform")
    }

    pub fn time_of_day(&self) -> TimeOfDay {
        let named = self.rest.get("time_of_day").and_then(Json::as_str);
        let mut all = TimeOfDay::ALL.into_iter();
        all.find(|t| Some(file::time_word(*t)) == named)
            .unwrap_or(TimeOfDay::Day)
    }

    /// Another one after every change of the track or of what belongs to it, and in no other track.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The track of the game that it says it was begun from. Only a hint: what is the game's is found by comparing.
    pub(crate) fn begun_from(&self) -> Option<TrackSource> {
        let from = self.rest.get("begun_from")?.get("track")?;
        TrackSource::parse(from.as_str()?)
    }

    /// Whether it is a copy of a track of the game that is still laid out as it was made.
    pub fn is_like_the_games(&self, kit: &BlockKit, of: &BuiltTrack) -> bool {
        let from = self.rest.get("begun_from");
        let field = |name| from.and_then(|f| f.get(name)).and_then(Json::as_str);
        field("track").is_some() && field("layout") == Some(&file::to_hex(&kit.fingerprint(of)))
    }

    /// The best time on a layout.
    pub fn best(&self, layout: [u8; 20]) -> Option<&BestTime> {
        let kind = self.kind();
        let mut all = self.times.iter();
        all.find(|t| (t.layout, t.kind) == (layout, kind))
    }

    /// Keeps a time if it is better than the one that is there. Whether it was. One that was driven in one go is always better than one that was not.
    /// `spared`: the layouts whose times stay when there are too many.
    pub fn add_time(&mut self, layout: [u8; 20], new: &Finished<'_>, spared: &[[u8; 20]]) -> bool {
        let kind = self.kind();
        let is_platform = kind == TrackKind::Platform;
        // What is better is for [`Score`] to say, here as everywhere.
        let rank = |is_one_go: bool, retries: u32, time: u32| {
            let retries = match is_platform {
                true => Retries::Known(retries),
                false => Retries::DontCount,
            };
            let time_raw = i32::try_from(time).unwrap_or(i32::MAX);
            (!is_one_go, Score { time_raw, retries }.rank())
        };
        let is_one_go = tmds_sim::ghost::is_one_go(new.not_in_one_go);
        let same = |t: &BestTime| (t.layout, t.kind) == (layout, kind);
        if let Some(at) = self.times.iter().position(same) {
            let old = &self.times[at];
            let best = rank(old.is_one_go(), old.retries, old.time_raw);
            if best <= rank(is_one_go, new.retries, new.time_raw) {
                return false;
            }
            self.times.remove(at);
        }
        let drive = new.drive.map(|d| (DRIVE.to_owned(), d.json()));
        let how = (!is_one_go).then(|| (NOT_IN_ONE_GO.to_owned(), new.not_in_one_go.into()));
        self.times.push(BestTime {
            layout,
            kind,
            time_raw: new.time_raw,
            retries: new.retries,
            more: drive.into_iter().chain(how).collect(),
        });
        while self.times.len() > MAX_TIMES {
            let mut all = self.times.iter();
            let at = all.position(|t| !spared.contains(&t.layout));
            self.times.remove(at.unwrap_or(0));
        }
        true
    }

    pub fn kept(&self) -> TrackKept {
        self.kept
    }

    /// Who has made it in this project. `None`: it came from the person's library or a file of theirs.
    pub fn made_by(&self) -> Option<Caller> {
        self.made_by
    }

    /// Whether somebody may change the track: the person always, a program its own and those it was let into.
    pub(crate) fn may_change(&self, who: Caller) -> bool {
        match who {
            Caller::Person | Caller::Start => true,
            Caller::Connection(_) => self.made_by == Some(who) || self.let_in.contains(&who),
        }
    }

    /// Whether somebody can go back to exactly this.
    pub(crate) fn has_state(&self, t: &BuiltTrack) -> bool {
        let same = |b: &Before| (&b.layout, b.laps) == (&t.layout, t.laps);
        self.before.iter().any(same)
    }

    /// Keeps a state, unless it is the newest one that is there. If one has to go for it, days are what counts: see [`too_many`].
    /// `drives`: which layouts a drive was made on. **Those states go last.**
    pub(crate) fn keep_state(&mut self, of: &BuiltTrack, when: u64, drives: &DrivenOn<'_>) {
        self.is_state_kept = true;
        let same = |b: &Before| (&b.layout, b.laps) == (&of.layout, of.laps);
        if self.before.last().is_some_and(same) {
            return;
        }
        self.before.push(Before {
            when,
            laps: of.laps,
            layout: of.layout.clone(),
            more: Map::new(),
        });
        while self.before.len() > MAX_BEFORE {
            let has_drive = |b: &Before| drives.are_on(&b.layout, b.laps);
            self.before.remove(too_many(&self.before, &has_drive));
        }
    }
}

/// Which of the states goes when there is one too many. Five short visits of one day must not push out how the track was yesterday: of the days that have
/// several, one goes that is neither the first of its day nor the newest of all, and that is the closest to the one before it. If each has a day of its
/// own, the oldest goes.
///
/// **One that a drive was made on only goes if all others have one, too:** without its state nobody can watch it any more, and what the track had of one's own is gone. The newest
/// stays in any case: whoever has kept it just now wants to go back there.
fn too_many(all: &[Before], has_drive: &dyn Fn(&Before) -> bool) -> usize {
    const DAY: u64 = 86_400;
    let gap = |i: usize| all[i].when.saturating_sub(all[i - 1].when);
    let same_day = |i: &usize| *i > 0 && all[*i].when / DAY == all[*i - 1].when / DAY;
    let old = 0..all.len().saturating_sub(1);
    let without: Vec<usize> = old.clone().filter(|i| !has_drive(&all[*i])).collect();
    let can_go = if without.is_empty() {
        old.collect()
    } else {
        without
    };
    let of_a_day = can_go.iter().copied().filter(same_day);
    let closest = of_a_day.min_by_key(|i| gap(*i));
    closest.or(can_go.first().copied()).unwrap_or(0)
}

/// The layouts that a drive was made on which somebody has, or can still keep.
pub(crate) struct DrivenOn<'a> {
    kit: Option<&'a BlockKit>,
    /// In the host's storage.
    stored: &'a BTreeSet<[u8; 20]>,
    here: BTreeSet<[u8; 20]>,
}

impl<'a> DrivenOn<'a> {
    pub fn new(
        kit: Option<&'a BlockKit>,
        stored: &'a BTreeSet<[u8; 20]>,
        here: impl Iterator<Item = TrackSource>,
    ) -> Self {
        let here = here.filter_map(|t| t.layout).collect();
        Self { kit, stored, here }
    }

    pub fn are_on(&self, layout: &Layout, laps: u8) -> bool {
        let is_on = |kit: &BlockKit| {
            let track = BuiltTrack {
                name: "".into(),
                layout: layout.clone(),
                laps,
            };
            let print = kit.fingerprint(&track);
            self.stored.contains(&print) || self.here.contains(&print)
        };
        // Most tracks are changed before anybody has driven there.
        !(self.stored.is_empty() && self.here.is_empty()) && self.kit.is_some_and(is_on)
    }
}

/// The blocks of the open game, and what is known of how they go together.
pub struct BlockKit {
    library: Arc<TrackLibrary>,
    fits: [OnceLock<Fits>; 3],
    /// Works out what goes with what when that is asked for the first time.
    work_out: Option<WorkOut>,
    /// Reads a track of the game.
    read_track: Option<ReadTrack>,
    puzzles: BTreeMap<TrackSource, Arc<Puzzle>>,
    /// The game's own tracks, to tell what of another one is theirs.
    games: OnceLock<Vec<GameTrack>>,
    /// What blocks of one's own are made with, and those that were made.
    shapes: own::Shapes,
    /// Drives the trial cars over a changed block.
    try_out: Option<TryOut>,
}

/// [`Fits::from_game`] of an environment, for whoever has the game's files.
pub type WorkOut = Box<dyn Fn(Environment) -> Option<Fits> + Send + Sync>;

/// A track of the game by its name, for whoever has the game's files. `None`: there is none of that name.
pub type ReadTrack = Box<dyn Fn(TrackSource) -> Option<Track> + Send + Sync>;

impl BlockKit {
    pub fn new(library: Arc<TrackLibrary>) -> Self {
        Self {
            library,
            fits: Default::default(),
            work_out: None,
            read_track: None,
            puzzles: BTreeMap::new(),
            games: OnceLock::new(),
            shapes: own::Shapes::default(),
            try_out: None,
        }
    }

    /// One that works out by itself what goes with what. That takes some hundredths of a second for each environment.
    pub fn with_game(library: Arc<TrackLibrary>, work_out: WorkOut) -> Self {
        Self {
            work_out: Some(work_out),
            ..Self::new(library)
        }
    }

    /// With the game's own tracks, to begin with one of them.
    pub fn with_tracks(self, read: ReadTrack) -> Self {
        Self {
            read_track: Some(read),
            ..self
        }
    }

    /// With the trial cars, for whoever has the game's files where the commands are.
    pub fn with_trials(self, try_out: TryOut) -> Self {
        Self {
            try_out: Some(try_out),
            ..self
        }
    }

    pub(crate) fn try_out(
        &self,
        block: &MadeBlock,
        is_raised: bool,
    ) -> Option<Result<TriedOut, String>> {
        let way = self.ends_of(block).and_then(|e| e.way);
        Some(self.try_out.as_ref()?(block, is_raised, way))
    }

    fn game_track(&self, of: TrackSource) -> Option<Track> {
        self.read_track.as_ref()?(of)
    }

    pub fn library(&self) -> &Arc<TrackLibrary> {
        &self.library
    }

    pub fn rules(&self) -> Rules<'_> {
        Rules::new(&self.library.catalog)
    }

    /// What goes on from where: `None` until the host has worked it out.
    pub fn fits(&self, env: Environment) -> Option<&Fits> {
        let known = &self.fits[env.index()];
        if known.get().is_none()
            && let Some(fits) = self.work_out.as_ref().and_then(|w| w(env))
        {
            self.set_fits(fits);
        }
        known.get()
    }

    pub fn set_fits(&self, fits: Fits) {
        // Twice would be the same.
        let _ = self.fits[fits.environment().index()].set(fits);
    }

    fn has(&self, env: Environment, role: Role, id: u8) -> bool {
        self.library.catalog.env(env).roles.get(role).contains(&id)
    }

    /// The first start block of an environment in the editor's order that is no multilap: what a new track begins with.
    pub fn first_start(&self, env: Environment) -> Option<u8> {
        let cat = self.library.catalog.env(env);
        let all = cat.pieces_in_walk_order();
        let mut ids = all.iter().map(|p| p.id);
        ids.find(|id| self.has(env, Role::Start, *id) && !self.has(env, Role::Multilap, *id))
    }

    /// What goes on from an end ([`Fits::offers`]). A second start, which no track may have, comes last. `None`: nobody has worked it out yet.
    pub fn offers(&self, layout: &Layout, end: &End) -> Option<Vec<Offer>> {
        let env = layout.environment();
        let is_start = |id| self.has(env, Role::Start, id) || self.has(env, Role::Multilap, id);
        let has_start = layout.blocks().any(|(_, b)| is_start(b.id));
        let mut all = self.fits(env)?.offers(layout, end, &self.rules());
        all.sort_by_key(|o| has_start && is_start(o.id));
        Some(all)
    }

    /// The open ends of a track ([`Fits::ends`]). `None`: nobody has worked it out yet.
    pub fn ends(&self, layout: &Layout) -> Option<Vec<End>> {
        Some(self.fits(layout.environment())?.ends(layout, &self.rules()))
    }

    /// Where a road leads out of the building area ([`Fits::dead_ends`]).
    pub fn dead_ends(&self, layout: &Layout) -> Vec<End> {
        let fits = self.fits(layout.environment());
        fits.map_or_else(Vec::new, |f| f.dead_ends(layout, &self.rules()))
    }

    /// Whether a block looks the same in both places. Without the game's own shapes nobody knows.
    pub fn is_alike(&self, env: Environment, a: Block, b: Block) -> bool {
        let fits = self.fits(env).filter(|_| a.own == b.own);
        fits.is_some_and(|f| f.is_alike(a, b, &self.rules()))
    }

    /// Whether the start of a track is its finish, too: the first start or multilap block counts.
    pub fn starts_multilap(&self, layout: &Layout) -> bool {
        let env = layout.environment();
        let is = |role, id| self.has(env, role, id);
        let mut all = layout.blocks().map(|(_, b)| b.id);
        let start = all.find(|id| is(Role::Start, *id) || is(Role::Multilap, *id));
        start.is_some_and(|id| is(Role::Multilap, id))
    }

    /// The track to place and to drive on, with its own blocks.
    ///
    /// # Errors
    /// One of its own blocks can't be made with this game.
    pub fn to_place(&self, of: &BuiltTrack, record: &Record) -> Result<WornTrack, Error> {
        Ok(WornTrack {
            packed: self.with_the_games(of, record)?,
            wears: of.layout.wears(&|own| self.shapes_of(own))?,
        })
    }

    /// The track for whatever has room for the game's blocks only, as a save.
    ///
    /// # Errors
    /// `why`: `own_blocks` if it has others. Nobody gets it without them.
    pub fn packed(&self, of: &BuiltTrack, record: &Record) -> Result<PackedTrack, Error> {
        if of.layout.has_own() {
            return Err(own::only_the_games(
                "it has blocks of your own, and your game has only its own blocks: it needs a copy of the game with yours in it. The toolkit's window makes both: More, Into the real game",
            ));
        }
        self.with_the_games(of, record)
    }

    fn with_the_games(&self, of: &BuiltTrack, record: &Record) -> Result<PackedTrack, Error> {
        let packed = of
            .layout
            .to_track(of.laps_driven(self), record.is_platform());
        let mut packed = packed.map_err(|e| Error::new(Kind::Internal, e.to_string()))?;
        packed.header.time_of_day = Some(record.time_of_day());
        Ok(packed)
    }

    /// What it still needs to be raced to the end, but for somebody who has done so.
    pub fn missing(&self, of: &BuiltTrack) -> Vec<Missing> {
        let Ok(packed) = of.layout.to_track(of.laps_driven(self), false) else {
            return Vec::new();
        };
        let mut all = missing(&packed, &self.library.catalog);
        all.retain(|m| *m != Missing::AuthorRun);
        all
    }

    /// Which track it is for a ghost.
    pub fn fingerprint(&self, of: &BuiltTrack) -> [u8; 20] {
        let (laps, catalog) = (of.laps_driven(self), &self.library.catalog);
        TrackLayout::of_layout(&of.layout, laps, catalog).fingerprint()
    }

    /// The layouts to which somebody can go back at any time: the present one, and those of the states from before. All that is needed to drive there is in the track.
    pub fn at_hand(&self, of: &BuiltTrack, record: &Record) -> Vec<[u8; 20]> {
        let before = record.before.iter().map(|b| BuiltTrack {
            name: Arc::clone(&of.name),
            layout: b.layout.clone(),
            laps: b.laps,
        });
        let before = before.map(|t| self.fingerprint(&t));
        before.chain([self.fingerprint(of)]).collect()
    }

    /// Every layout that the track is known to have had, the present one among them.
    pub fn had(&self, of: &BuiltTrack, record: &Record) -> Vec<[u8; 20]> {
        let driven = record.times.iter().map(|t| t.layout);
        self.at_hand(of, record).into_iter().chain(driven).collect()
    }

    /// Whether this game has every block, each where it can be, and can make those of one's own.
    ///
    /// # Errors
    /// `refused_file` with the block's name.
    pub fn check(&self, layout: &Layout) -> Result<(), Error> {
        let Err((place, why)) = self.rules().cells(layout) else {
            return self.can_make_all(layout);
        };
        let block = layout.get(place).map(|b| b.id).unwrap_or_default();
        let name = block_name(layout.environment(), block);
        let e = Error::new(
            Kind::RefusedFile,
            format!("this track has the block {name} where it can't be: {why}"),
        );
        Err(e.with("why", "block").with("block", name))
    }
}

/// `sta/0x07`.
pub fn block_name(env: Environment, id: u8) -> String {
    format!("{}/0x{id:02x}", env_short(env))
}

/// The block of a name like `sta/0x07`. Nothing else is one. What stands there of one's own is said beside it ([`OwnRef`]).
pub fn parse_block_name(name: &str) -> Option<(Environment, u8)> {
    let (env, id) = name.split_once("/0x")?;
    let env = Environment::ALL.into_iter().find(|e| env_short(*e) == env);
    let plain = id.len() == 2 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let id = u8::from_str_radix(id, 16).ok().filter(|_| plain)?;
    Some((env?, id))
}

/// The tracks of a project beside its document.
#[derive(Default)]
pub struct Building {
    pub(crate) kit: Option<Arc<BlockKit>>,
    pub(crate) records: BTreeMap<u32, Record>,
    /// The one in the builder.
    pub(crate) open: Option<u32>,
    /// The track that is looked at, wherever it is from. Unlike a race it need not have a start.
    pub(crate) shown: Option<Arc<Track>>,
    /// Seconds since 1970, as the host tells them.
    pub(crate) now: u64,
    /// The last [`Record::version`].
    pub(crate) versions: u64,
    /// For ids. The host brings it, since there is no chance in here.
    pub(crate) chance: u64,
    /// Whether the person's last step, or the last one they have undone, is about the track in the builder.
    pub(crate) can_undo: bool,
    pub(crate) can_redo: bool,
    /// See [`crate::Session::take_also_undone`].
    pub(crate) also_undone: Option<crate::Also>,
    /// The host stores tracks by itself.
    pub(crate) are_stored: bool,
    /// See [`crate::Session::set_driven`].
    pub(crate) driven: BTreeSet<[u8; 20]>,
    /// The blocks that are changed here.
    pub blocks: OwnBlocks,
}

impl Building {
    /// The blocks of the open game.
    pub fn kit(&self) -> Option<&Arc<BlockKit>> {
        self.kit.as_ref()
    }

    /// The random id of a track, which stays the same whatever becomes of it, as text.
    pub fn id_of(&self, number: u32) -> Option<String> {
        let id = self.record(number)?.id?;
        Some(id.iter().map(|b| format!("{b:02x}")).collect())
    }

    /// The track with this id, if it is here.
    pub fn with_id(&self, id: &str) -> Option<u32> {
        let mut all = self.records.keys().copied();
        all.find(|n| self.id_of(*n).as_deref() == Some(id))
    }

    /// See [`crate::Session::set_driven`].
    pub fn driven(&self) -> &BTreeSet<[u8; 20]> {
        &self.driven
    }

    /// The number of the track in the builder.
    pub fn open(&self) -> Option<u32> {
        self.open
    }

    /// Whether the host stores tracks by itself, as somebody has chosen.
    pub fn are_stored(&self) -> bool {
        self.are_stored
    }

    /// Whether Ctrl+Z would take back something in the track in the builder.
    pub fn can_undo(&self) -> bool {
        self.can_undo
    }

    pub fn can_redo(&self) -> bool {
        self.can_redo
    }

    pub fn record(&self, track: u32) -> Option<&Record> {
        self.records.get(&track)
    }

    /// The number of the next version of a track.
    pub(crate) fn next_version(&mut self) -> u64 {
        self.versions += 1;
        self.versions
    }

    /// The game is closed: its blocks go, and the tracks with the document.
    pub(crate) fn close(&mut self) {
        (self.kit, self.open, self.also_undone) = (None, None, None);
        self.shown = None;
        self.records.clear();
        self.blocks = OwnBlocks::default();
    }

    /// An id that nobody has had.
    pub(crate) fn new_id(&mut self) -> [u8; 8] {
        self.chance = self.chance.wrapping_add(1);
        let mut bytes = self.chance.to_le_bytes().to_vec();
        bytes.extend(self.now.to_le_bytes());
        let hash = tmds_core::rom::sha1(&bytes);
        std::array::from_fn(|i| hash[i])
    }
}

impl Document {
    /// A track that is built here.
    pub fn built(&self, number: u32) -> Option<&Arc<BuiltTrack>> {
        match self.get(Part::Track(number))? {
            Value::Track(t) => Some(t),
            _ => None,
        }
    }

    pub fn all_built(&self) -> impl Iterator<Item = (u32, &Arc<BuiltTrack>)> {
        let all = self.range(Part::Track(0)..=Part::Track(u32::MAX));
        all.filter_map(|(p, v)| match (p, v) {
            (Part::Track(n), Value::Track(t)) => Some((n, t)),
            _ => None,
        })
    }
}

/// How many blocks differ between two states: those of either that the other does not have.
pub(crate) fn blocks_between(a: &BuiltTrack, b: &BuiltTrack) -> usize {
    let mut left: Vec<Block> = b.layout.blocks().map(|(_, b)| b).collect();
    let mut only_here = 0;
    for (_, block) in a.layout.blocks() {
        match left.iter().position(|b| *b == block) {
            Some(at) => drop(left.swap_remove(at)),
            None => only_here += 1,
        }
    }
    only_here.max(left.len())
}

/// A track's own name in commands: `t4`.
pub(crate) fn track_key(number: u32) -> String {
    format!("t{number}")
}

impl<'de> Deserialize<'de> for TrackRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let digits = text.strip_prefix('t').unwrap_or_default();
        let plain = digits.bytes().all(|b| b.is_ascii_digit()) && !digits.starts_with('0');
        let number = digits.parse().ok().filter(|_| plain).map(Self::Number);
        let last = (text == "last").then_some(Self::Last);
        number
            .or(last)
            .ok_or_else(|| serde::de::Error::custom("a track built here is named like t4, or last"))
    }
}
