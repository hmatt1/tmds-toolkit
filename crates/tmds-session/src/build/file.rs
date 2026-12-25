//! `name.tmdstrack` (`docs/studio/track-builder.md` 4.5): a track as JSON, in the library and as a file.
//!
//! What this version does not know is kept and written back. What it knows is checked like anything from a stranger.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use tmds_core::build::{Block, Carried, Layout, MAX_BLOCKS, NotCarried, OwnKey};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{GRID_SIZE, TimeOfDay, TrackKind};

use super::own::{ROOM, cannot_be_read, have_room};
use super::{
    Before, BestTime, BuiltTrack, DRIVE, MAX_BEFORE, MAX_TIMES, Record, block_name,
    parse_block_name,
};
use crate::error::{Error, Kind};
use crate::own::{MAX_NAME, clean_text};

pub(super) const FORMAT: &str = "tmds-track";
/// What this version writes, but for a solution and a track with blocks of one's own. For others there is another form ([`super::share`]).
const VERSION: u32 = 1;
/// What a solution of a puzzle needs. A version that does not know them would let somebody move the puzzle's own blocks, and keep
/// a time as a race's.
const WITH_PUZZLES: u32 = 2;
/// What a track with blocks of one's own needs, now or in a state from before, and the newest that this version can read. One that does not know them would show the game's blocks
/// there, and let somebody drive on those.
pub(super) const WITH_OWN: u32 = 4;
/// Where the blocks of one's own are in the file, and which places of `blocks` wear them.
const OWN: &str = "own";
const WEARS: &str = "wears";
/// Of a file. **Whoever wants to write a larger one needs a higher number,** so that this version says *newer* and not *too large*. There is room for the blocks of one's own
/// ([`super::own::ROOM`]) of the track and of each state from before, and for all else: so nothing goes for them. No more than that, since a browser on a phone has 5 MB for all that is
/// not stored yet when its tab goes, and a file for others has 3 MB with its ghosts.
pub const MAX_TRACK_FILE: usize = 1 << 20;
/// Of all else in it: blocks, times with their drives, states. With five states from before and fifty times that is about 30 KB. **A track without blocks of one's own is never
/// larger than this:** older versions don't read more.
pub(super) const BESIDES: usize = 256 << 10;
const _: () = assert!(BESIDES + (MAX_BEFORE + 1) * ROOM <= MAX_TRACK_FILE);
/// A longer file is not even asked whether it is a newer one.
pub(super) const MAX_LOOKED_AT: usize = 64 << 20;
/// What a track is called whose name nobody can read.
const NO_NAME: &str = "Track";

/// Name of the block, x, y, z, rotation. **Always the game's block:** what stands there of one's own is in `wears`.
type Row = (String, u8, u8, u8, u8);

/// From which place in `blocks`, how many, and which of `own`.
type Run = (usize, usize, usize);

/// The blocks of one's own in a file, those among them that can't be read.
type OwnRead = Vec<Result<Arc<Carried>, NotCarried>>;

#[derive(Serialize, Deserialize)]
struct Written {
    format: String,
    version: u32,
    needs: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    changed: u64,
    environment: String,
    laps: u8,
    blocks: Vec<Row>,
    /// Only written here: what an older version has kept under that name is none of this.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    wears: Option<Vec<Run>>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    own: Option<Vec<Json>>,
    #[serde(default)]
    times: Vec<Json>,
    #[serde(default)]
    before: Vec<Json>,
    #[serde(flatten)]
    rest: Map<String, Json>,
}

#[derive(Serialize, Deserialize)]
struct WrittenTime {
    layout: String,
    kind: String,
    time_raw: u32,
    #[serde(default)]
    retries: u32,
    #[serde(flatten)]
    more: Map<String, Json>,
}

#[derive(Serialize, Deserialize)]
struct WrittenBefore {
    when: u64,
    laps: u8,
    blocks: Vec<Row>,
    /// As in the track itself, and out of the same list.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    wears: Option<Vec<Run>>,
    #[serde(flatten)]
    more: Map<String, Json>,
}

pub(super) fn refused(why: &'static str, text: impl Into<String>) -> Error {
    Error::new(Kind::RefusedFile, text).with("why", why)
}

pub(super) fn time_word(t: TimeOfDay) -> &'static str {
    match t {
        TimeOfDay::Rise => "sunrise",
        TimeOfDay::Day => "day",
        TimeOfDay::Set => "sunset",
    }
}

pub(super) fn kind_word(is_platform: bool) -> &'static str {
    if is_platform { "platform" } else { "race" }
}

/// What can be built.
pub(super) const KINDS: [TrackKind; 3] = [TrackKind::Race, TrackKind::Platform, TrackKind::Puzzle];

pub(super) fn kind_name(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Puzzle => "puzzle",
        _ => kind_word(kind == TrackKind::Platform),
    }
}

pub(super) fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let plain = text.len() == 2 * N && text.bytes().all(|b| b.is_ascii_hexdigit());
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate().filter(|_| plain) {
        *b = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    plain.then_some(out)
}

pub(super) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The blocks of a list. Whether a game has them, and where they can be, is [`super::BlockKit::check`]'s to say.
fn layout_of(
    env: Environment,
    rows: &[Row],
    wears: Option<&Json>,
    own: &OwnRead,
) -> Result<Layout, Error> {
    let damaged = || refused("damaged", "this track is damaged");
    let runs = match wears {
        None | Some(Json::Null) => Vec::new(),
        Some(runs) => Vec::<Run>::deserialize(runs).map_err(|_| damaged())?,
    };
    let mut worn: Vec<Option<&Arc<Carried>>> = vec![None; rows.len()];
    for (first, count, which) in runs {
        let which = own.get(which).ok_or_else(damaged)?;
        let which = which.as_ref().map_err(cannot_be_read)?;
        let end = first.checked_add(count).filter(|_| count > 0);
        let places = end.and_then(|end| worn.get_mut(first..end));
        for place in places.ok_or_else(damaged)? {
            // Nobody writes one place twice.
            if place.replace(which).is_some() {
                return Err(damaged());
            }
        }
    }
    let mut blocks = Vec::with_capacity(rows.len().min(MAX_BLOCKS));
    for ((name, x, y, z, turn), worn) in rows.iter().zip(&worn) {
        let id = parse_block_name(name)
            .filter(|(e, _)| *e == env)
            .map(|(_, id)| id);
        let id = id.ok_or_else(|| {
            refused(
                "block",
                "this track has a block that this version doesn't know",
            )
        })?;
        if [x, y, z].into_iter().any(|c| *c >= GRID_SIZE) || *turn > 3 {
            let text = "this track has a block outside the building area";
            return Err(refused("block", text));
        }
        blocks.push(Block {
            id,
            cell: [*x, *y, *z],
            turn: *turn,
            own: worn.map(|o| o.key()),
        });
    }
    if blocks.len() > MAX_BLOCKS {
        let text = format!("a track has at most {MAX_BLOCKS} blocks");
        return Err(refused("block", text));
    }
    let own = worn.into_iter().flatten().map(Arc::clone);
    // One of them stands for another block than the one that it is worn by.
    let layout = Layout::with_own(env, &blocks, own).ok_or_else(damaged)?;
    have_room(&layout).map_err(|e| refused("own_block", e.message))?;
    Ok(layout)
}

fn rows_of(layout: &Layout) -> Vec<Row> {
    let env = layout.environment();
    let row = |b: Block| {
        let [x, y, z] = b.cell;
        (block_name(env, b.id), x, y, z, b.turn)
    };
    layout.blocks().map(|(_, b)| row(b)).collect()
}

/// The blocks of one's own that are being written, each once.
#[derive(Default)]
struct OwnWritten {
    all: Vec<Json>,
    at: BTreeMap<OwnKey, usize>,
}

impl OwnWritten {
    /// `kept`: a list that somebody else counts on, place by place.
    fn new(kept: &[Json]) -> Self {
        let read = kept.iter().enumerate();
        let read = read.filter_map(|(i, j)| Some((Carried::read(j).ok()?.key(), i)));
        Self {
            at: read.collect(),
            all: kept.to_vec(),
        }
    }

    fn wears(&mut self, layout: &Layout) -> Option<Vec<Run>> {
        let mut runs: Vec<Run> = Vec::new();
        for (i, (_, b)) in layout.blocks().enumerate() {
            let Some(own) = b.own.and_then(|key| layout.carried(key)) else {
                continue;
            };
            let which = *self.at.entry(own.key()).or_insert_with(|| {
                self.all.push(own.json().clone());
                self.all.len() - 1
            });
            match runs.last_mut() {
                Some((first, count, of)) if *of == which && *first + *count == i => *count += 1,
                _ => runs.push((i, 1, which)),
            }
        }
        Some(runs).filter(|r| !r.is_empty())
    }
}

/// What a track is called, out of its file.
pub fn name_of(bytes: &[u8]) -> Option<String> {
    let (track, _) = read(bytes).ok()?;
    Some(track.name.to_string())
}

/// Whether bytes say of themselves that they are a track of ours, whatever else is wrong with them. The library asks this of files that an
/// older version has put among the others.
pub fn is_ours(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Head {
        format: String,
    }
    let is_short = bytes.len() <= MAX_LOOKED_AT;
    let looks_like_json = bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{');
    is_short
        && looks_like_json
        && serde_json::from_slice::<Head>(bytes).is_ok_and(|h| h.format == FORMAT)
}

/// For whoever has a file that only a later version understands.
pub(super) fn is_newer() -> Error {
    let text = "this track was made with a newer version of TMDS Studio, which this one can't read";
    refused("newer", text)
}

/// Why a file that is too long for this version is not read. A later one can have more room, and says so by its number.
pub(super) fn too_long(bytes: &[u8], what: &'static str, limit: usize) -> Error {
    #[derive(Deserialize)]
    struct Head {
        format: String,
        needs: u64,
    }
    let head = Some(bytes).filter(|b| b.len() <= MAX_LOOKED_AT);
    let head = head.and_then(|b| serde_json::from_slice::<Head>(b).ok());
    let is_later = |h: Head| h.format == FORMAT && h.needs > u64::from(WITH_OWN);
    match head.is_some_and(is_later) {
        true => is_newer(),
        false => Error::too_large(what, limit),
    }
}

pub(crate) fn read(bytes: &[u8]) -> Result<(BuiltTrack, Record), Error> {
    if bytes.len() > MAX_TRACK_FILE {
        return Err(too_long(bytes, "bytes in a track", MAX_TRACK_FILE));
    }
    let not_ours = || refused("not_recognised", "this is no track of TMDS Studio");
    let damaged = || refused("damaged", "this track is damaged");
    let json: Json = serde_json::from_slice(bytes).map_err(|_| not_ours())?;
    if json.get("format").and_then(Json::as_str) != Some(FORMAT) {
        return Err(not_ours());
    }
    let needs = json
        .get("needs")
        .and_then(Json::as_u64)
        .ok_or_else(damaged)?;
    if needs == u64::from(super::share::SHARED) {
        let text = "this is a track that was made for others: add it as a file, and it is put together with your game";
        return Err(refused("shared", text));
    }
    if needs > u64::from(WITH_OWN) {
        return Err(is_newer());
    }
    let mut w: Written = serde_json::from_value(json).map_err(|_| damaged())?;
    // Before that nobody has written any, so what has this name is something else, and stays.
    let has_own = needs >= u64::from(WITH_OWN);
    let own = w.rest.get(OWN).filter(|_| has_own).cloned();
    let own_list = match own {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(all)) => all,
        Some(_) => return Err(damaged()),
    };
    let own: OwnRead = own_list
        .iter()
        .map(|j| Carried::read(j).map(Arc::new))
        .collect();
    let wears = w.rest.get(WEARS).filter(|_| has_own).cloned();
    if has_own {
        w.rest.remove(OWN);
        w.rest.remove(WEARS);
    }
    let env = Environment::ALL
        .into_iter()
        .find(|e| env_word(*e) == w.environment)
        .ok_or_else(damaged)?;
    let layout = layout_of(env, &w.blocks, wears.as_ref(), &own)?;
    let name: String = clean_text(&w.name).chars().take(MAX_NAME).collect();
    let name = clean_text(&name);
    let name = if name.is_empty() { NO_NAME } else { &name };
    let track = BuiltTrack {
        name: name.into(),
        layout,
        laps: w.laps,
    };
    // What is wrong with a time or a state from before is no reason to refuse the track. Nobody sees those, and they are written back.
    let time = |t: &Json| {
        let t: WrittenTime = serde_json::from_value(t.clone()).ok()?;
        let kind = KINDS.into_iter().find(|k| kind_name(*k) == t.kind)?;
        Some(BestTime {
            layout: hex(&t.layout)?,
            kind,
            time_raw: t.time_raw,
            retries: t.retries,
            more: t.more,
        })
    };
    let (mut times, mut other_times) = (Vec::new(), Vec::new());
    for t in w.times {
        match time(&t) {
            Some(t) => times.push(t),
            None => other_times.push(t),
        }
    }
    times.drain(..times.len().saturating_sub(MAX_TIMES));
    other_times.drain(..other_times.len().saturating_sub(MAX_TIMES));
    let state = |b: &Json| {
        let mut b: WrittenBefore = serde_json::from_value(b.clone()).ok()?;
        let wears = b.more.get(WEARS).filter(|_| has_own).cloned();
        if has_own {
            b.more.remove(WEARS);
        }
        Some(Before {
            when: b.when,
            laps: b.laps,
            layout: layout_of(env, &b.blocks, wears.as_ref(), &own).ok()?,
            more: b.more,
        })
    };
    let (mut before, mut other_before) = (Vec::new(), Vec::new());
    for b in w.before {
        match state(&b) {
            Some(b) => before.push(b),
            None => other_before.push(b),
        }
    }
    before.drain(..before.len().saturating_sub(MAX_BEFORE));
    other_before.drain(..other_before.len().saturating_sub(MAX_BEFORE));
    let other_own = match other_before.is_empty() {
        true => Vec::new(),
        false => own_list,
    };
    let record = Record {
        id: w.id.as_deref().and_then(hex),
        changed: w.changed,
        before,
        times,
        rest: w.rest,
        other_times,
        other_before,
        other_own,
        ..Record::default()
    };
    Ok((track, record))
}

/// Strings, numbers and lists: there is nothing in it that could not be written.
fn json_of(v: &impl Serialize) -> Json {
    serde_json::to_value(v).unwrap_or_default()
}

/// What of a track had no room in its file. **Whoever stores it says so.**
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// So many times are there without how they were driven.
    pub drives: usize,
    pub times: usize,
    /// States from before.
    pub states: usize,
}

/// The file as it is to be stored, and what had to go for it. If it would be too large for this version to read again, something goes, the oldest first: the drives of its times, then
/// times, then earlier states. The track itself comes before them. `spared`: the layouts to which somebody can go back. What belongs to them goes last. **Nothing goes for blocks of
/// one's own:** they have a room of their own, and an edit that needs more is refused.
///
/// # Errors
/// `too_large` if what a newer version has written there takes all the room.
pub(crate) fn write_to_store(
    track: &BuiltTrack,
    record: &Record,
    spared: &[[u8; 20]],
) -> Result<(Vec<u8>, LeftOut), Error> {
    let mut less = record.clone();
    let mut out = LeftOut::default();
    loop {
        let (bytes, own) = written(track, &less);
        let fits = bytes.len() - own <= BESIDES;
        if fits && bytes.len() <= MAX_TRACK_FILE {
            return Ok((bytes, out));
        }
        if fits {
            // Only out of a file that no version of ours has written: with more states, or more in the list than they need.
            if less.before.is_empty() {
                return Err(Error::too_large("bytes in a track", MAX_TRACK_FILE));
            }
            less.before.remove(0);
            out.states += 1;
            continue;
        }
        let has_drive = |t: &BestTime| t.more.contains_key(DRIVE);
        let is_spared = |t: &BestTime| spared.contains(&t.layout);
        let all = || less.times.iter();
        let drive = all().position(|t| has_drive(t) && !is_spared(t));
        let time = all().position(|t| !is_spared(t));
        if let Some(i) = drive.or_else(|| all().position(has_drive)) {
            // Its time stays.
            less.times[i].more.remove(DRIVE);
            out.drives += 1;
        } else if let Some(i) = time {
            less.times.remove(i);
            out.times += 1;
        } else if !less.before.is_empty() {
            less.before.remove(0);
            out.states += 1;
        } else if !less.times.is_empty() {
            less.times.remove(0);
            out.times += 1;
        } else {
            return Err(Error::too_large("bytes in a track", MAX_TRACK_FILE));
        }
    }
}

pub(super) fn env_word(env: Environment) -> String {
    env.name().to_lowercase()
}

pub(crate) fn write(track: &BuiltTrack, record: &Record) -> Vec<u8> {
    written(track, record).0
}

/// The file, and how much of it are blocks of one's own.
fn written(track: &BuiltTrack, record: &Record) -> (Vec<u8>, usize) {
    let mut rest = record.rest.clone();
    // What the game's own form has is there from the start, as it would be for a new track there.
    for (name, usual) in [
        ("author", Json::Null),
        ("source", Json::Null),
        ("begun_from", Json::Null),
        ("goals", Json::Null),
        ("kind", kind_word(false).into()),
        ("time_of_day", time_word(TimeOfDay::Day).into()),
        ("difficulty", "easy".into()),
    ] {
        rest.entry(name).or_insert(usual);
    }
    let mut own = OwnWritten::new(&record.other_own);
    let wears = own.wears(&track.layout);
    let before = record.before.iter();
    let before: Vec<_> = before.map(|b| (b, own.wears(&b.layout))).collect();
    let own = Some(own.all).filter(|all| !all.is_empty());
    let version = match record.solves() {
        _ if own.is_some() => WITH_OWN,
        Some(_) => WITH_PUZZLES,
        None => VERSION,
    };
    if own.is_some() {
        rest.remove(OWN);
        rest.remove(WEARS);
    }
    let w = Written {
        format: FORMAT.to_owned(),
        version,
        needs: version,
        id: record.id.map(|id| to_hex(&id)),
        name: track.name.to_string(),
        changed: record.changed,
        environment: env_word(track.layout.environment()),
        laps: track.laps,
        blocks: rows_of(&track.layout),
        wears,
        own,
        times: record
            .times
            .iter()
            .map(|t| {
                json_of(&WrittenTime {
                    layout: to_hex(&t.layout),
                    kind: kind_name(t.kind).to_owned(),
                    time_raw: t.time_raw,
                    retries: t.retries,
                    more: t.more.clone(),
                })
            })
            .chain(record.other_times.iter().cloned())
            .collect(),
        before: before
            .into_iter()
            .map(|(b, wears)| {
                let mut more = b.more.clone();
                if version == WITH_OWN {
                    more.remove(WEARS);
                }
                json_of(&WrittenBefore {
                    when: b.when,
                    laps: b.laps,
                    blocks: rows_of(&b.layout),
                    wears,
                    more,
                })
            })
            .chain(record.other_before.iter().cloned())
            .collect(),
        rest,
    };
    // Strings, numbers and lists: there is nothing in it that could not be written.
    let len = |all: &Vec<Json>| serde_json::to_vec(all).map_or(0, |b| b.len());
    let own = w.own.as_ref().map_or(0, len);
    (serde_json::to_vec(&w).unwrap_or_default(), own)
}
