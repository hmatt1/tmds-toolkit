//! `name.tmdstrack` (`docs/studio/track-builder.md` 4.5): a track as JSON, in the library and as a file.
//!
//! What this version does not know is kept and written back. What it knows is checked like anything from a stranger.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use tmds_core::build::{Block, Layout, MAX_BLOCKS};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{GRID_SIZE, TimeOfDay, TrackKind};

use super::{
    Before, BestTime, BuiltTrack, DRIVE, MAX_BEFORE, MAX_TIMES, Record, block_name,
    parse_block_name,
};
use crate::error::{Error, Kind};
use crate::own::{MAX_NAME, clean_text};

pub(super) const FORMAT: &str = "tmds-track";
/// What this version writes, but for a solution. For others there is another form ([`super::share`]).
const VERSION: u32 = 1;
/// What a solution of a puzzle needs, and the newest of this form that this version can read. One that does not know them would let somebody move the puzzle's own blocks, and keep
/// a time as a race's.
pub(super) const WITH_PUZZLES: u32 = 2;
/// Of a file. With five states from before and fifty times one takes about 30 KB.
pub const MAX_TRACK_FILE: usize = 256 << 10;
/// What a track is called whose name nobody can read.
const NO_NAME: &str = "Track";

/// Name of the block, x, y, z, rotation.
type Row = (String, u8, u8, u8, u8);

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
fn layout_of(env: Environment, rows: &[Row]) -> Result<Layout, Error> {
    let mut blocks = Vec::with_capacity(rows.len().min(MAX_BLOCKS));
    for (name, x, y, z, turn) in rows {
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
        });
    }
    let too_many = || refused("block", format!("a track has at most {MAX_BLOCKS} blocks"));
    Layout::from_blocks(env, &blocks).ok_or_else(too_many)
}

fn rows_of(layout: &Layout) -> Vec<Row> {
    let env = layout.environment();
    let row = |b: Block| {
        let [x, y, z] = b.cell;
        (block_name(env, b.id), x, y, z, b.turn)
    };
    layout.blocks().map(|(_, b)| row(b)).collect()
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
    let is_short = bytes.len() <= MAX_TRACK_FILE;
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

pub(crate) fn read(bytes: &[u8]) -> Result<(BuiltTrack, Record), Error> {
    if bytes.len() > MAX_TRACK_FILE {
        return Err(Error::too_large("bytes in a track", MAX_TRACK_FILE));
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
    if needs > u64::from(WITH_PUZZLES) {
        return Err(is_newer());
    }
    let w: Written = serde_json::from_value(json).map_err(|_| damaged())?;
    let env = Environment::ALL
        .into_iter()
        .find(|e| env_word(*e) == w.environment)
        .ok_or_else(damaged)?;
    let layout = layout_of(env, &w.blocks)?;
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
        let b: WrittenBefore = serde_json::from_value(b.clone()).ok()?;
        Some(Before {
            when: b.when,
            laps: b.laps,
            layout: layout_of(env, &b.blocks).ok()?,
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
    let record = Record {
        id: w.id.as_deref().and_then(hex),
        changed: w.changed,
        before,
        times,
        rest: w.rest,
        other_times,
        other_before,
        ..Record::default()
    };
    Ok((track, record))
}

/// Strings, numbers and lists: there is nothing in it that could not be written.
fn json_of(v: &impl Serialize) -> Json {
    serde_json::to_value(v).unwrap_or_default()
}

/// The file as it is to be stored. If it would be too large for this version to read again, something goes, the oldest first: the drives of its times, then
/// times, then earlier states. The track itself comes before them. `spared`: the layouts to which somebody can go back. What belongs to them goes last.
///
/// # Errors
/// `too_large` if what a newer version has written there takes all the room.
pub(crate) fn write_to_store(
    track: &BuiltTrack,
    record: &Record,
    spared: &[[u8; 20]],
) -> Result<Vec<u8>, Error> {
    let mut less = record.clone();
    loop {
        let bytes = write(track, &less);
        if bytes.len() <= MAX_TRACK_FILE {
            return Ok(bytes);
        }
        let has_drive = |t: &BestTime| t.more.contains_key(DRIVE);
        let is_spared = |t: &BestTime| spared.contains(&t.layout);
        let all = || less.times.iter();
        let drive = all().position(|t| has_drive(t) && !is_spared(t));
        let time = all().position(|t| !is_spared(t));
        if let Some(i) = drive.or_else(|| all().position(has_drive)) {
            // Its time stays.
            less.times[i].more.remove(DRIVE);
        } else if let Some(i) = time {
            less.times.remove(i);
        } else if !less.before.is_empty() {
            less.before.remove(0);
        } else if !less.times.is_empty() {
            less.times.remove(0);
        } else {
            return Err(Error::too_large("bytes in a track", MAX_TRACK_FILE));
        }
    }
}

pub(super) fn env_word(env: Environment) -> String {
    env.name().to_lowercase()
}

pub(crate) fn write(track: &BuiltTrack, record: &Record) -> Vec<u8> {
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
    let version = match record.solves() {
        Some(_) => WITH_PUZZLES,
        None => VERSION,
    };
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
        before: record
            .before
            .iter()
            .map(|b| {
                json_of(&WrittenBefore {
                    when: b.when,
                    laps: b.laps,
                    blocks: rows_of(&b.layout),
                    more: b.more.clone(),
                })
            })
            .chain(record.other_before.iter().cloned())
            .collect(),
        rest,
    };
    // Strings, numbers and lists: there is nothing in it that could not be written.
    serde_json::to_vec(&w).unwrap_or_default()
}
