//! A track as a file for others (`docs/studio/track-builder.md` 4.6): without what is the game's, and without what is the person's own business.
//!
//! **What goes along is a list of what may,** never the stored file less something: no id, no earlier states, no times, no hint of where it was begun, and nothing
//! that this version does not know. Names and ghosts go along only if the person says so.
//!
//! A file from somebody else becomes a track like any other: what it lacks comes out of the reader's own game, and it is stored in the plain form ([`super::file`]).

use std::collections::BTreeSet;
use std::fmt;
use std::marker::PhantomData;

use serde::de::{IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value as Json, json};
use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::build::shared::{Found, GameTrack, NotWhole, Part, Row, Shared, Shift, Worn};
use tmds_core::build::shared::{find, pack, unpack};
use tmds_core::build::{Block, Carried, Layout, MAX_BLOCKS, MAX_OWN};
use tmds_core::ghosts::Ghost;
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Difficulty, KindSums, TimeOfDay, TrackKind, TrackSource};
use tmds_sim::ghost::{Extra, Kind as Driven, read_extra, write_to_share};

use super::commands::{free_name, kit};
use super::file::{self, FORMAT, KINDS, WITH_OWN, refused};
use super::nations::SOURCE;
use super::own::{cannot_be_read, told};
use super::{BlockKit, BuiltTrack, LAPS, Record, block_name, parse_block_name, track_key};
use crate::commands::{BuildExport, BuildImport, Target};
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::names::{GhostKey, track_title};
use crate::own::{MAX_NAME, clean_name, clean_text, from_base64, to_base64};
use crate::rival::Whence;
use crate::session::{Session, State};

/// What the shared form needs. A version that knows only solutions would take the runs for broken blocks. With blocks of one's own on the track it is [`WITH_OWN`], as in the plain form.
pub(super) const SHARED: u32 = 3;
/// Of a shared file with ghosts. Without any it takes one or two KB.
pub const MAX_SHARED_FILE: usize = 3 << 20;
/// Ghosts that go along with a track.
pub const MAX_SHARED_GHOSTS: usize = 10;
/// Blocks of one's own that go along with them.
const MAX_SHARED_BLOCKS: usize = 4;
/// With fewer blocks of one's own, or fewer taken away, it is still the game's track.
const LEAST_CHANGED: usize = 5;
/// Each round takes out 8 blocks at least, and one more finds a small puzzle.
const MAX_PARTS: usize = MAX_BLOCKS / 8 + 1;
/// What a track is called that has come without a name.
const NO_NAME: &str = "Track from a friend";

/// A list out of a file that cannot be longer than this, whatever the file says.
struct Few<T, const N: usize>(Vec<T>);

impl<T, const N: usize> Default for Few<T, N> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Serialize, const N: usize> Serialize for Few<T, N> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for Few<T, N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct List<T, const N: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for List<T, N> {
            type Value = Vec<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a list of at most {N}")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut all: A) -> Result<Vec<T>, A::Error> {
                let mut out = Vec::new();
                while let Some(one) = all.next_element()? {
                    if out.len() == N {
                        return Err(serde::de::Error::invalid_length(N + 1, &self));
                    }
                    out.push(one);
                }
                Ok(out)
            }
        }
        d.deserialize_seq(List::<T, N>(PhantomData)).map(Self)
    }
}

/// What tells which of the forms it is. Everything else is passed over.
#[derive(Deserialize)]
struct Head {
    format: String,
    needs: u64,
    #[serde(default)]
    from: Option<IgnoredAny>,
}

#[derive(Serialize, Deserialize)]
struct WrittenPart {
    track: String,
    moved: [i8; 3],
    rotation: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum WrittenRow {
    /// Which of `from`, the first block, how many.
    Run(usize, usize, usize),
    /// Name of the block, x, y, z, rotation.
    Own(String, u8, u8, u8, u8),
}

#[derive(Serialize, Deserialize)]
struct Written {
    format: String,
    version: u32,
    needs: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    environment: String,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    solves: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time_of_day: Option<String>,
    laps: u8,
    /// The fingerprint of the whole track.
    layout: String,
    #[serde(default)]
    from: Few<WrittenPart, MAX_PARTS>,
    blocks: Few<WrittenRow, MAX_BLOCKS>,
    /// Which places of the whole list wear a block of one's own, those of runs included: the first, how many, which of `own`.
    #[serde(default, skip_serializing_if = "is_empty")]
    wears: Few<(usize, usize, usize), MAX_BLOCKS>,
    /// Those blocks, each as what was done to one of the game's ([`Carried::to_give`]).
    #[serde(default, skip_serializing_if = "is_empty")]
    own: Few<Json, MAX_OWN>,
    /// In base64.
    #[serde(default, skip_serializing_if = "is_empty")]
    ghosts: Few<String, MAX_SHARED_GHOSTS>,
    /// `.tmdsblock` files in base64.
    #[serde(default, skip_serializing_if = "is_empty")]
    own_blocks: Few<String, MAX_SHARED_BLOCKS>,
}

fn is_empty<T, const N: usize>(all: &Few<T, N>) -> bool {
    all.0.is_empty()
}

/// What the person wants to go along with the blocks.
#[derive(Clone, Default)]
pub struct GoesAlong {
    /// The track's name.
    pub name: bool,
    /// Who has built it, as they want to be called.
    pub author: Option<String>,
    /// What the blocks of one's own on it are called, and who has made them. Where their makers have to be named, that goes along in any case ([`Carried::names_its_makers`]).
    pub block_names: bool,
    /// Whole ghost files that were driven on this layout.
    pub ghosts: Vec<Vec<u8>>,
    /// Whole `.tmdsblock` files, for the ghosts that were driven on them. **Whether they may be given away the host has asked.**
    pub blocks: Vec<Vec<u8>>,
}

/// What of a track is the game's.
pub struct GamesPart {
    found: Found,
    /// The tracks of the game that it goes on from, the largest part first, each once.
    pub tracks: Vec<TrackSource>,
}

/// A file to give away.
pub struct SharedTrack {
    pub bytes: Vec<u8>,
    /// See [`GamesPart::tracks`].
    pub goes_on_from: Vec<TrackSource>,
    /// The game's blocks in whose place a ghost has driven on one that is not in the file.
    pub missing_blocks: Vec<String>,
}

/// A track out of somebody's file, put together with the reader's own game and not in any project yet.
#[derive(Clone)]
pub struct TrackFromFile {
    pub track: BuiltTrack,
    /// Whether the name is out of the file.
    pub has_name: bool,
    pub author: Option<String>,
    pub goes_on_from: Vec<TrackSource>,
    /// Whole files, cleaned as if we had made them.
    pub ghosts: Vec<Vec<u8>>,
    /// The blocks of somebody's own that these ghosts were driven on.
    pub blocks: Vec<Vec<u8>>,
    /// See [`SharedTrack::missing_blocks`].
    pub missing_blocks: Vec<String>,
    /// So many ghosts and blocks in it are damaged, or have nothing to do with the track. They are left out.
    pub left_out: usize,
    record: Record,
}

impl TrackFromFile {
    pub(super) fn record(&self) -> &Record {
        &self.record
    }

    pub fn kind(&self) -> TrackKind {
        self.record.kind()
    }

    pub fn solves(&self) -> Option<TrackSource> {
        self.record.solves()
    }

    /// Which track it is, for whoever drives on it.
    pub fn source(&self, kit: &BlockKit) -> TrackSource {
        kit.source(&self.track, &self.record)
    }
}

/// The kinds of blocks of one's own that a ghost was driven on and the track does not have, if it was driven on this layout and by these rules. **On a track with blocks of its own only the
/// very same layout counts:** with other hills in the same places it is another track.
fn driven_here(ghost: &[u8], print: [u8; 20], kind: TrackKind) -> Option<Vec<KindSums>> {
    let read = Ghost::decode(ghost).ok()?;
    let Extra::Good(b) = read_extra(ghost, &read) else {
        return None;
    };
    let is_as_rated = match kind {
        TrackKind::Platform => b.kind == Driven::Platform,
        TrackKind::Puzzle => b.kind == Driven::Puzzle,
        _ => b.kind == Driven::Race,
    };
    if !is_as_rated {
        return None;
    }
    if b.track.fingerprint == print {
        return Some(Vec::new());
    }
    // No track with blocks of its own has the fingerprint of a plain one.
    let own = b.own_ground.filter(|own| own.plain == print);
    own.map(|own| own.kinds)
}

/// Those of the kinds that none of these blocks has, by the game's block in whose place they stand.
fn missing(env: Environment, kinds: &[KindSums], blocks: &[BlockFile]) -> Vec<String> {
    let is_there = |k: &KindSums| {
        let is_it = |b: &BlockFile| b.block.environment == env && k.found_in(&b.block).is_some();
        blocks.iter().any(is_it)
    };
    let gone = kinds.iter().filter(|k| !is_there(k));
    let mut names: Vec<String> = gone.map(|k| block_name(env, k.stands_for)).collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn is_wanted(block: &BlockFile, env: Environment, kinds: &[KindSums]) -> bool {
    let is_it = |k: &KindSums| k.found_in(&block.block).is_some();
    block.block.environment == env && kinds.iter().any(is_it)
}

pub(super) fn text(from: &str) -> Option<String> {
    let short: String = clean_text(from).chars().take(MAX_NAME).collect();
    Some(clean_text(&short)).filter(|t| !t.is_empty())
}

/// `{ "track": "sta/easy/0" }` and so on, each game track once.
fn each_once(all: impl Iterator<Item = TrackSource>) -> Vec<TrackSource> {
    let mut out = Vec::new();
    for t in all {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

fn names(all: &[TrackSource]) -> Vec<String> {
    all.iter().map(TrackSource::name).collect()
}

impl BlockKit {
    /// The game's own tracks, for telling what of a track is the game's. `None`: nobody has read them yet.
    fn games_tracks(&self) -> Result<&[GameTrack], Error> {
        let text = "the tracks of the game are still being read";
        let not_yet = || Error::new(Kind::NotReady, text);
        self.games.get().map(Vec::as_slice).ok_or_else(not_yet)
    }

    /// See [`GameTrack::all`].
    pub fn set_games_tracks(&self, all: Vec<GameTrack>) {
        // Twice would be the same.
        let _ = self.games.set(all);
    }

    /// What of a track is the game's, and that the rest is enough to be given away.
    ///
    /// # Errors
    /// `why`: `converted`, `empty`, `block_stays` with the block's `own`, `the_games` with the `track`, or `nothing_placed` in a puzzle.
    pub fn games_part(&self, of: &BuiltTrack, record: &Record) -> Result<GamesPart, Error> {
        let no = |why: &'static str, text: String| Err(Error::invalid(text).with("why", why));
        if record.is_converted() {
            let text = "this track was made out of somebody's track for TrackMania Nations Forever. It is their work, so it can't be shared from here";
            return no("converted", text.into());
        }
        if of.layout.is_empty() {
            return no("empty", "there is no block on this track yet".into());
        }
        to_give(&of.layout, false)?;
        let games = self.games_tracks()?;
        let (solves, begun_from) = (record.solves(), record.begun_from());
        let found = find(&self.rules(), &of.layout, games, solves, begun_from);
        let tracks = each_once(found.parts.iter().map(|(p, _)| p.track));
        if let Some(puzzle) = self.puzzle_of(record)? {
            // What the game has there anybody has, and one's own blocks are the solution, however few they are.
            if of.layout.len() <= puzzle.given.len() {
                let title = track_title(&puzzle.source);
                let text = format!("nothing of yours is on {title} yet, so there is no solution");
                return no("nothing_placed", text);
            }
            // Its given blocks are the game's, whatever else is found.
            let given = found
                .parts
                .first()
                .filter(|(p, _)| p.track == puzzle.source);
            if given.map(|(_, same)| same.len()) != Some(puzzle.given.len()) {
                let text = format!(
                    "{} is not among the tracks of this game",
                    track_title(&puzzle.source)
                );
                return Err(Error::new(Kind::Internal, text));
            }
            return Ok(GamesPart { found, tracks });
        }
        if let (Some(n), Some(first)) =
            (found.changed.filter(|n| *n < LEAST_CHANGED), tracks.first())
        {
            let but = match n {
                0 => String::new(),
                1 => ", but for 1 block".to_owned(),
                n => format!(", but for {n} blocks"),
            };
            let text = format!(
                "this is {} as the game has it{but}. Everybody who has the game has it already. Change {LEAST_CHANGED} blocks or more, and it can be shared",
                track_title(first)
            );
            let e = Error::invalid(text).with("why", "the_games");
            return Err(e.with("track", first.name()));
        }
        Ok(GamesPart { found, tracks })
    }

    /// The file of a track for others. It has been read again when this returns.
    ///
    /// # Errors
    /// Those of [`BlockKit::games_part`]; `other_layout` for a ghost of another track or state; `too_large`.
    pub fn share(
        &self,
        of: &BuiltTrack,
        record: &Record,
        with: &GoesAlong,
    ) -> Result<SharedTrack, Error> {
        let GamesPart { found, tracks } = self.games_part(of, record)?;
        // From here on nothing knows of the blocks as they are in the project.
        let of = &BuiltTrack {
            layout: to_give(&of.layout, with.block_names)?,
            ..of.clone()
        };
        let (env, print, kind) = (of.layout.environment(), self.fingerprint(of), record.kind());
        if with.ghosts.len() > MAX_SHARED_GHOSTS {
            return Err(Error::too_large(
                "ghosts in a shared track",
                MAX_SHARED_GHOSTS,
            ));
        }
        let (mut ghosts, mut kinds) = (Vec::new(), Vec::new());
        for g in &with.ghosts {
            let on = driven_here(g, print, kind);
            let clean = write_to_share(g).zip(on);
            let (clean, on) = clean.ok_or_else(|| {
                let text = "this ghost was not driven on the track as it is now";
                Error::invalid(text).with("why", "other_layout")
            })?;
            kinds.extend(on);
            ghosts.push(to_base64(&clean));
        }
        let mut blocks: Vec<(BlockFile, &Vec<u8>)> = Vec::new();
        for bytes in &with.blocks {
            let block = BlockFile::read(bytes)
                .map_err(|e| refused("block_file", format!("this block can't be read: {e}")))?;
            if is_wanted(&block, env, &kinds) {
                blocks.push((block, bytes));
            }
        }
        if blocks.len() > MAX_SHARED_BLOCKS {
            return Err(Error::too_large(
                "blocks of one's own in a shared track",
                MAX_SHARED_BLOCKS,
            ));
        }
        let own_blocks = blocks.iter().map(|(_, bytes)| to_base64(bytes)).collect();
        let read: Vec<BlockFile> = blocks.into_iter().map(|(b, _)| b).collect();
        let missing_blocks = missing(env, &kinds, &read);
        let author = with.author.as_deref().and_then(text);
        let bytes = if found.parts.is_empty() && ghosts.is_empty() {
            plain(of, record, with.name, author)
        } else {
            let packed = pack(&of.layout, &found);
            let part = |p: &Part| WrittenPart {
                track: p.track.name(),
                moved: p.shift.moved,
                rotation: p.shift.rotation,
            };
            let row = |r: &Row| match *r {
                Row::Run { of, first, len } => WrittenRow::Run(of, first, len),
                Row::Own(b) => {
                    let [x, y, z] = b.cell;
                    WrittenRow::Own(block_name(env, b.id), x, y, z, b.turn)
                }
            };
            let needs = match packed.own.is_empty() {
                true => SHARED,
                false => WITH_OWN,
            };
            let w = Written {
                format: FORMAT.to_owned(),
                version: needs,
                needs,
                name: with.name.then(|| of.name.to_string()),
                author,
                environment: file::env_word(env),
                kind: file::kind_name(kind).to_owned(),
                solves: record.solves().map(|p| p.name()),
                time_of_day: Some(file::time_word(record.time_of_day()).to_owned()),
                laps: of.laps,
                layout: file::to_hex(&print),
                from: Few(packed.from.iter().map(part).collect()),
                blocks: Few(packed.rows.iter().map(row).collect()),
                wears: Few(packed
                    .wears
                    .iter()
                    .map(|w| (w.first, w.len, w.of))
                    .collect()),
                own: Few(packed.own.iter().map(|o| o.json().clone()).collect()),
                ghosts: Few(ghosts),
                own_blocks: Few(own_blocks),
            };
            // Strings, numbers and lists: there is nothing in it that could not be written.
            serde_json::to_vec(&w).unwrap_or_default()
        };
        let again = self.read_shared(&bytes)?;
        if self.fingerprint(&again.track) != print
            || again.track.layout.own() != of.layout.own()
            || (again.ghosts.len(), again.left_out) != (with.ghosts.len(), 0)
        {
            return Err(Error::new(
                Kind::Internal,
                "the track is not whole in its file",
            ));
        }
        Ok(SharedTrack {
            bytes,
            goes_on_from: tracks,
            missing_blocks,
        })
    }

    /// Reads a track that somebody has given away, in either form, and puts it together. Nothing in it is trusted, and nothing is put right: what is wrong with the
    /// track refuses it.
    ///
    /// # Errors
    /// `too_large`, or `refused_file`: `not_recognised`, `newer`, `damaged`, `block`, or `other_game` if this game cannot give what the file lacks.
    pub fn read_shared(&self, bytes: &[u8]) -> Result<TrackFromFile, Error> {
        let head = head(bytes)?;
        if head.needs != u64::from(SHARED) && head.from.is_none() {
            return self.read_plain(bytes);
        }
        let damaged = || refused("damaged", "this track is damaged");
        let w: Written = serde_json::from_slice(bytes).map_err(|_| damaged())?;
        let mut all = Environment::ALL.into_iter();
        let env = all.find(|e| file::env_word(*e) == w.environment);
        let env = env.ok_or_else(damaged)?;
        let kind = KINDS.into_iter().find(|k| file::kind_name(*k) == w.kind);
        kind.ok_or_else(damaged)?;
        let layout: [u8; 20] = file::hex(&w.layout).ok_or_else(damaged)?;
        if !(1..=LAPS.1).contains(&w.laps) {
            return Err(damaged());
        }
        let part = |p: &WrittenPart| {
            let track = TrackSource::parse(&p.track).filter(|t| t.has_track_table());
            let (rotation, moved) = (p.rotation, p.moved);
            let shift = Shift { rotation, moved };
            Some(Part {
                track: track?,
                shift,
            })
        };
        let from: Option<Vec<Part>> = w.from.0.iter().map(part).collect();
        let other_game = |what: &str| {
            let text = format!(
                "this track goes on from one that is not in your game as it was in the game of whoever built it ({what})"
            );
            refused("other_game", text)
        };
        let from = from.ok_or_else(damaged)?;
        let goes_on_from = each_once(from.iter().map(|p| p.track));
        let rows = w.blocks.0.iter().map(|r| match r {
            WrittenRow::Run(of, first, len) => Ok(Row::Run {
                of: *of,
                first: *first,
                len: *len,
            }),
            WrittenRow::Own(name, x, y, z, turn) => {
                own_block(env, name, [*x, *y, *z], *turn).map(Row::Own)
            }
        });
        // Before that number nobody has written any: a version that doesn't know them doesn't see them either.
        let has_own = w.needs >= WITH_OWN;
        let own = w.own.0.iter().filter(|_| has_own).map(|j| {
            let own = Carried::read(j).map_err(|e| cannot_be_read(&e))?;
            Ok(std::sync::Arc::new(own.only_known()))
        });
        let wears = w.wears.0.iter().filter(|_| has_own);
        let wears = wears.map(|&(first, len, of)| Worn { first, len, of });
        let shared = Shared {
            environment: env,
            from,
            rows: rows.collect::<Result<_, _>>()?,
            own: own.collect::<Result<_, Error>>()?,
            wears: wears.collect(),
        };
        let games: &[GameTrack] = match shared.from.is_empty() {
            true => &[],
            false => self.games_tracks()?,
        };
        let whole = unpack(&self.rules(), &shared, games).map_err(|e| match e {
            NotWhole::NoPart | NotWhole::Turn(_) | NotWhole::TooMany | NotWhole::Worn => damaged(),
            e => other_game(&e.to_string()),
        })?;
        let named = w.name.as_deref().and_then(text);
        let track = BuiltTrack {
            name: named.as_deref().unwrap_or(NO_NAME).into(),
            layout: whole,
            laps: w.laps,
        };
        if self.fingerprint(&track) != layout {
            return Err(other_game("the blocks are others"));
        }
        let mut rest = Map::new();
        let time = w.time_of_day.as_deref();
        let fields = [
            ("kind", Some(w.kind.as_str())),
            ("solves", w.solves.as_deref()),
            ("time_of_day", time),
        ];
        rest.extend(fields.into_iter().filter_map(|(k, v)| {
            let v = v.filter(|v| is_known(k, v))?;
            Some((k.to_owned(), Json::from(v)))
        }));
        let mut out = self.checked(track, rest, named.is_some(), w.author.as_deref())?;
        out.goes_on_from = goes_on_from;
        self.add_ghosts(&mut out, &w.ghosts.0, &w.own_blocks.0);
        Ok(out)
    }

    /// The plain form: a track without anything of the game, or one that somebody has taken out of an exported library.
    fn read_plain(&self, bytes: &[u8]) -> Result<TrackFromFile, Error> {
        #[derive(Deserialize)]
        struct Names {
            #[serde(default)]
            name: Option<String>,
            #[serde(default)]
            author: Option<Json>,
        }
        let (track, record) = file::read(bytes)?;
        let layout = track.layout.with_each_own(Carried::only_known);
        let damaged = |_| refused("damaged", "this track is damaged");
        let n: Names = serde_json::from_slice(bytes).map_err(damaged)?;
        let has_name = n.name.as_deref().and_then(text).is_some();
        let name = if has_name { &*track.name } else { NO_NAME };
        let track = BuiltTrack {
            name: name.into(),
            layout,
            ..track
        };
        let mut rest = record.rest;
        // One that somebody has converted without the app, or taken out of their library, keeps its gaps.
        let source = rest.get(SOURCE).and_then(super::nations::cleaned);
        rest.retain(|k, v| v.as_str().is_some_and(|v| is_known(k, v)));
        rest.extend(source.map(|s| (SOURCE.to_owned(), s)));
        self.checked(
            track,
            rest,
            has_name,
            n.author.as_ref().and_then(Json::as_str),
        )
    }

    /// The track against this game.
    pub(super) fn checked(
        &self,
        mut track: BuiltTrack,
        mut rest: Map<String, Json>,
        has_name: bool,
        author: Option<&str>,
    ) -> Result<TrackFromFile, Error> {
        self.check(&track.layout)?;
        let author = author.and_then(text);
        if let Some(a) = &author {
            rest.insert("author".to_owned(), a.as_str().into());
        }
        let mut record = Record {
            rest,
            ..Record::default()
        };
        // What a race without a multilap start has is for later, as for a copy.
        track.laps = track.laps.clamp(LAPS.0, LAPS.1);
        self.settle(&mut track, &mut record);
        Ok(TrackFromFile {
            track,
            has_name,
            author,
            goes_on_from: Vec::new(),
            ghosts: Vec::new(),
            blocks: Vec::new(),
            missing_blocks: Vec::new(),
            left_out: 0,
            record,
        })
    }

    /// What is wrong with a ghost or a block is no reason to refuse the track.
    fn add_ghosts(&self, to: &mut TrackFromFile, ghosts: &[String], blocks: &[String]) {
        let (print, kind) = (self.fingerprint(&to.track), to.kind());
        let env = to.track.layout.environment();
        let mut kinds = Vec::new();
        for g in ghosts {
            let clean = from_base64(g).and_then(|g| write_to_share(&g));
            let on = clean.and_then(|g| Some((driven_here(&g, print, kind)?, g)));
            match on {
                Some((on, g)) if !to.ghosts.contains(&g) => {
                    kinds.extend(on);
                    to.ghosts.push(g);
                }
                _ => to.left_out += 1,
            }
        }
        let mut read = Vec::new();
        for bytes in blocks {
            let bytes = from_base64(bytes);
            let block = bytes.and_then(|b| Some((BlockFile::read(&b).ok()?, b)));
            let fits = |b: &BlockFile| {
                is_wanted(b, env, &kinds) && b.fits(&self.library().catalog).is_ok()
            };
            match block.filter(|(b, _)| fits(b)) {
                Some((block, bytes)) => {
                    read.push(block);
                    to.blocks.push(bytes);
                }
                None => to.left_out += 1,
            }
        }
        to.missing_blocks = missing(env, &kinds, &read);
    }
}

/// What a shared track says of itself besides its blocks and laps: these fields, with these words and no others. Anything else could be somebody's own text.
fn is_known(field: &str, word: &str) -> bool {
    match field {
        "kind" => KINDS.iter().any(|k| file::kind_name(*k) == word),
        "solves" => {
            TrackSource::parse(word).is_some_and(|t| t.puzzle() == Some(t) && t.name() == word)
        }
        "time_of_day" => TimeOfDay::ALL.iter().any(|t| file::time_word(*t) == word),
        "difficulty" => Difficulty::ALL
            .iter()
            .any(|d| d.name().to_lowercase() == word),
        _ => false,
    }
}

/// The layout as others get it.
///
/// # Errors
/// `why`: `block_stays`, with which of its own blocks that is. Its name is not said: that can be personal.
fn to_give(layout: &Layout, with_names: bool) -> Result<Layout, Error> {
    layout.to_give(with_names).map_err(|(key, why)| {
        let of = layout.carried(key).map(|o| o.stands_for().to_string());
        let of = missing_in_words(of.as_slice());
        let text = format!(
            "a block of your own on this track, in place of {of}, can't be given to others: {why}. Without it this would be another track"
        );
        let e = Error::invalid(text).with("why", "block_stays");
        e.with("own", key.to_string())
    })
}

/// A track with nothing of the game in it, in the form that every version reads.
fn plain(of: &BuiltTrack, record: &Record, name: bool, author: Option<String>) -> Vec<u8> {
    let rest = record.rest.iter();
    let rest = rest.filter(|(k, v)| v.as_str().is_some_and(|v| is_known(k, v)));
    let author = author.map(|a| ("author".to_owned(), a.into()));
    let less = Record {
        rest: rest
            .map(|(k, v)| (k.clone(), v.clone()))
            .chain(author)
            .collect(),
        ..Record::default()
    };
    let track = BuiltTrack {
        name: if name { of.name.clone() } else { "".into() },
        ..of.clone()
    };
    file::write(&track, &less)
}

fn head(bytes: &[u8]) -> Result<Head, Error> {
    if bytes.len() > MAX_SHARED_FILE {
        let what = "bytes in a shared track";
        return Err(file::too_long(bytes, what, MAX_SHARED_FILE));
    }
    let head = serde_json::from_slice::<Head>(bytes).ok();
    let head = head.filter(|h| h.format == FORMAT);
    let not_ours = || refused("not_recognised", "this is no track of TMDS Studio");
    let head = head.ok_or_else(not_ours)?;
    if head.needs > WITH_OWN.into() {
        return Err(file::is_newer());
    }
    Ok(head)
}

/// Whether this version knows the form of a file. What is in it only a game can tell.
///
/// # Errors
/// `too_large`, or `refused_file`: `not_recognised`, `newer`.
pub fn can_be_read(bytes: &[u8]) -> Result<(), Error> {
    head(bytes).map(drop)
}

/// Whether bytes say of themselves that they are a track of ours, in whatever form, and whatever else is wrong with them: for files that somebody adds.
pub fn is_a_track(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Format {
        format: String,
    }
    let looks_like_json = bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{');
    looks_like_json
        && bytes.len() <= file::MAX_LOOKED_AT
        && serde_json::from_slice::<Format>(bytes).is_ok_and(|h| h.format == FORMAT)
}

/// Whether it fits into the building area the rules say with all others.
fn own_block(env: Environment, name: &str, cell: [u8; 3], turn: u8) -> Result<Block, Error> {
    let named = parse_block_name(name).filter(|(e, _)| *e == env);
    let (_, id) = named.ok_or_else(|| {
        let text = "this track has a block that this version doesn't know";
        refused("block", text)
    })?;
    if turn > 3 || cell.iter().any(|c| *c >= tmds_core::tracks::GRID_SIZE) {
        let text = "this track has a block outside the building area";
        return Err(refused("block", text));
    }
    Ok(Block {
        id,
        cell,
        turn,
        own: None,
    })
}

/// The game's block in whose place a block of one's own stands, for a person: `Stadium 0x02`.
pub fn missing_in_words(names: &[String]) -> String {
    let word = |n: &String| match BlockName::parse(n) {
        Some(b) => format!("{} 0x{:02x}", b.environment.name(), b.id),
        None => n.clone(),
    };
    names.iter().map(word).collect::<Vec<_>>().join(", ")
}

impl Session {
    /// The file of a track for others.
    ///
    /// # Errors
    /// `not_found`, `no_game`, and those of [`BlockKit::share`].
    pub fn share_track(&self, number: u32, with: &GoesAlong) -> Result<SharedTrack, Error> {
        let s = self.state();
        let track = s.doc.built(number).zip(s.building.record(number));
        let text = "there is no such track";
        let (track, record) = track.ok_or_else(|| Error::new(Kind::NotFound, text))?;
        kit(&s.building)?.share(track, record, with)
    }

    /// Puts a track into the project that somebody has given. If one that is laid out and driven like it is there already, that is the one: its number, and whether
    /// it is new. `name`: what it is called if the file does not say.
    ///
    /// # Errors
    /// `too_large` if there are too many.
    pub fn bring_shared(
        &mut self,
        one: &TrackFromFile,
        name: Option<&str>,
        who: Caller,
    ) -> Result<(u32, bool), Error> {
        let s = self.state();
        let game = kit(&s.building)?;
        let is = one.source(game);
        let there = s.doc.all_built().find(|(n, t)| {
            let record = s.building.record(*n);
            record.is_some_and(|r| r.may_change(who) && game.source(t, r) == is)
        });
        if let Some((number, _)) = there {
            return Ok((number, false));
        }
        let given = name.filter(|_| !one.has_name).and_then(text);
        let wanted = given.unwrap_or_else(|| one.track.name.to_string());
        let name = free_name(&s.doc, &wanted);
        // With a number behind it, it can be too long.
        let name = clean_name(&name).unwrap_or_else(|_| free_name(&s.doc, NO_NAME));
        let track = BuiltTrack {
            name,
            ..one.track.clone()
        };
        let made = self.made_track(track, one.record.rest.clone(), By::from(who), false)?;
        let number = made.track.trim_start_matches('t').parse();
        let number = number.map_err(|_| Error::new(Kind::Internal, "a track has no number"))?;
        let record = self.state_mut().building.records.get_mut(&number);
        if let Some(r) = record {
            r.no_solution.clone_from(&one.record.no_solution);
        }
        Ok((number, true))
    }
}

/// A track as a file for others.
#[derive(Serialize)]
pub struct TrackExported {
    pub track: String,
    /// In base64.
    pub bytes: String,
    /// The tracks of the game that it goes on from: that part is not in the file.
    pub goes_on_from: Vec<String>,
    /// The blocks of one's own that are on it and go along.
    pub own: Vec<Json>,
    /// So many ghosts are in it.
    pub ghosts: usize,
    /// Those of them that somebody else has driven, or of which nobody has said whose they are.
    pub not_yours: Vec<String>,
    /// The game's blocks in whose place a ghost has driven on one of somebody's own, which is not in the file.
    pub missing_blocks: Vec<String>,
}

/// Whether a ghost was driven here, by the person or a program, or the host knows that the person has driven it. **An unchanged copy that was kept is the drive of whoever drove
/// its original,** whoever has made the copy. `seen`: those that were asked about already.
fn is_from_here(state: &State, number: u32, seen: &mut BTreeSet<u32>) -> bool {
    if !seen.insert(number) {
        return false;
    }
    if state.whence(number) == Whence::Mine {
        return true;
    }
    if let Some(original) = state.same_drive_as(number) {
        let mut all = state.doc.own_ghosts();
        return all.any(|(n, f)| f.bytes == *original && is_from_here(state, n, seen));
    }
    state.drives.contains(&number)
        || state.is_by_program(number)
        || state.whence(number) == Whence::Program
}

impl BuildExport {
    pub(crate) fn get(self, s: &Session) -> Result<TrackExported, Error> {
        let Target::Return = self.to;
        let state = s.state();
        let number = state.building.number(&state.doc, self.track, s.asker())?;
        let (mut ghosts, mut not_yours) = (Vec::new(), Vec::new());
        for g in &self.ghosts {
            let GhostKey::Number(n) = g.key else {
                let text = "a medal ghost belongs to the game, and is on none of these tracks";
                return Err(Error::invalid(text).with("field", "ghosts"));
            };
            let file = state.file_of(n).filter(|_| state.doc.copy_of(n).is_none());
            let text = "there is no such ghost, or it has no file yet";
            ghosts.push(file.ok_or_else(|| Error::new(Kind::NotFound, text))?);
            if !is_from_here(state, n, &mut BTreeSet::new()) {
                not_yours.push(g.key.to_string());
            }
        }
        if !not_yours.is_empty() && !self.ghosts_of_others {
            let text = "somebody else has driven these ghosts, or nobody has said whose they are. Ask whoever it was; with `ghosts_of_others` they go along";
            let e = Error::invalid(text).with("why", "not_yours");
            return Err(e.with("ghosts", not_yours));
        }
        let author = self.author.map(|a| clean_name(&a)).transpose();
        let author = author.map_err(|e| e.with("field", "author"))?;
        let with = GoesAlong {
            name: self.name,
            author: author.map(|a| a.to_string()),
            block_names: self.block_names,
            ghosts,
            blocks: Vec::new(),
        };
        let shared = s.share_track(number, &with)?;
        let layout = state.doc.built(number).map(|t| &t.layout);
        Ok(TrackExported {
            own: layout.map_or_else(Vec::new, |l| told(l, self.block_names)),
            track: track_key(number),
            bytes: to_base64(&shared.bytes),
            goes_on_from: names(&shared.goes_on_from),
            ghosts: with.ghosts.len(),
            not_yours,
            missing_blocks: shared.missing_blocks,
        })
    }
}

/// A track that has come out of a file.
#[derive(Serialize)]
pub struct TrackImported {
    pub track: String,
    /// Otherwise one that is laid out like it was there already.
    pub is_new: bool,
    pub goes_on_from: Vec<String>,
    /// The blocks of somebody's own that have come with it, each made with this game.
    pub own: Vec<Json>,
    /// So many ghosts are in the file.
    pub ghosts: usize,
    pub missing_blocks: Vec<String>,
    /// So many ghosts and blocks in it could not be used.
    pub left_out: usize,
    /// For `ghosts.import`, once the track is open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ghost_files: Option<Vec<Json>>,
}

impl BuildImport {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<TrackImported, Error> {
        let name = self.name.map(|n| clean_name(&n)).transpose();
        let name = name.map_err(|e| e.with("field", "name"))?;
        let game = std::sync::Arc::clone(kit(&s.state().building)?);
        let mut one = game.read_shared(&self.from.0)?;
        if let Some(name) = name {
            (one.track.name, one.has_name) = (name, true);
        }
        let (number, is_new) = s.bring_shared(&one, None, by.who)?;
        if self.open {
            s.state_mut().building.open = Some(number);
        }
        let file = |g: &Vec<u8>| json!({ "bytes": to_base64(g) });
        Ok(TrackImported {
            track: track_key(number),
            is_new,
            goes_on_from: names(&one.goes_on_from),
            own: told(&one.track.layout, false),
            ghosts: one.ghosts.len(),
            missing_blocks: one.missing_blocks,
            left_out: one.left_out,
            ghost_files: self
                .with_ghosts
                .then(|| one.ghosts.iter().map(file).collect()),
        })
    }
}

#[cfg(test)]
#[path = "share_tests.rs"]
mod tests;
