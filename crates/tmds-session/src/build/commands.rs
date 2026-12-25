//! The commands and queries about tracks that are built here. Their parameters and documentation are with all others in `commands.rs`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};
use tmds_core::build::{Block, Cannot, End, Layout, MAX_BLOCKS};
use tmds_core::custom::{CustomError, Missing, WornTrack};
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::Environment;
use tmds_core::tracks::{
    DupOutcome, GRID_SIZE, PlaceOptions, Track, TrackKind, TrackSource, place_wearing,
};

use super::own::{OwnRef, only_the_games, tidy};
use super::{
    BlockKit, Building, BuiltTrack, LAPS, MAX_TRACKS, Record, block_name, parse_block_name,
    track_key,
};
use crate::commands::{
    Around, BuildClose, BuildCopy, BuildEnds, BuildFits, BuildGet, BuildGoBack, BuildList,
    BuildMove, BuildNew, BuildOpen, BuildPlace, BuildRemove, BuildSet, Done, Edit, View, ViewCx,
    within,
};
use crate::document::{Document, EditCx, Part, Value};
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::names::{TrackName, seconds};
use crate::own::clean_name;
use crate::session::{Session, State};
use crate::shape::Shape;

/// A track as a command names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackRef {
    Number(u32),
    /// The one that the caller has made last.
    Last,
}

impl Shape for TrackRef {
    fn schema() -> Json {
        json!({ "type": "string",
            "description": "A track that is built here, like `t4`, or `last`: the one that you have made last." })
    }
}

fn object(fields: &Json, required: &[&str]) -> Json {
    json!({ "type": "object", "properties": fields, "required": required, "additionalProperties": false })
}

fn block_schema() -> Json {
    json!({ "type": "string", "description": "Which block, like `sta/0x07`." })
}

fn cell_schema() -> Json {
    json!({ "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 19 }, "minItems": 3, "maxItems": 3,
        "description": "x, y and z, each from 0 to 19. y is the height, with the ground at 0." })
}

/// A block that is to be put somewhere.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewBlock {
    pub block: String,
    pub cell: [i32; 3],
    #[serde(default)]
    pub rotation: i32,
    /// A block of one's own in place of the game's.
    #[serde(default)]
    pub own: Option<OwnRef>,
}

impl NewBlock {
    pub fn of(env: Environment, b: Block) -> Self {
        Self {
            block: block_name(env, b.id),
            cell: b.cell.map(i32::from),
            rotation: b.turn.into(),
            own: b.own.map(OwnRef::Key),
        }
    }

    /// `layout`: gets the block of one's own that it names.
    fn read(&self, kit: &BlockKit, layout: &mut Layout) -> Result<Block, Error> {
        let own = self.own.as_ref().map(|o| kit.own_of(layout, o));
        let own = own.transpose()?;
        Ok(Block {
            id: known_name(layout.environment(), &self.block)?,
            cell: read_cell(self.cell)?,
            turn: read_rotation(self.rotation)?,
            own,
        })
    }
}

impl Shape for NewBlock {
    fn schema() -> Json {
        let rotation = json!({ "type": "integer", "minimum": 0, "maximum": 3, "description": "Quarter turns; 0 if it is left out." });
        object(
            &json!({ "block": block_schema(), "cell": cell_schema(), "rotation": rotation, "own": OwnRef::schema() }),
            &["block", "cell"],
        )
    }
}

/// A block that is there, by what it is and its cell: if there is another one by now, it is not meant.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockAt {
    pub block: String,
    pub cell: [i32; 3],
}

impl BlockAt {
    pub fn of(env: Environment, b: Block) -> Self {
        Self {
            block: block_name(env, b.id),
            cell: b.cell.map(i32::from),
        }
    }

    pub(super) fn find(&self, layout: &Layout) -> Result<usize, Error> {
        let id = known_name(layout.environment(), &self.block)?;
        let cell = read_cell(self.cell)?;
        let mut all = layout.blocks();
        let found = all.find(|(_, b)| (b.id, b.cell) == (id, cell));
        found.map(|(place, _)| place).ok_or_else(|| {
            let text = format!("there is no {} at {:?} any more", self.block, self.cell);
            Error::new(Kind::NotFound, text)
        })
    }
}

impl Shape for BlockAt {
    fn schema() -> Json {
        object(
            &json!({ "block": block_schema(), "cell": cell_schema() }),
            &["block", "cell"],
        )
    }
}

/// An open end, by the cell in which the road ends and the side it leaves it on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndAt {
    pub cell: [i32; 3],
    pub side: SideName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SideName {
    #[serde(rename = "+z")]
    Z,
    #[serde(rename = "+x")]
    X,
    #[serde(rename = "-z")]
    BackZ,
    #[serde(rename = "-x")]
    BackX,
}

impl SideName {
    const ALL: [Self; 4] = [Self::Z, Self::X, Self::BackZ, Self::BackX];
}

impl EndAt {
    pub fn of(e: &End) -> Self {
        Self {
            cell: e.cell.map(i32::from),
            side: SideName::ALL[usize::from(e.side) % 4],
        }
    }
}

impl Shape for EndAt {
    fn schema() -> Json {
        let side =
            json!({ "enum": ["+z", "+x", "-z", "-x"], "description": "Where the road goes on." });
        object(
            &json!({ "cell": cell_schema(), "side": side }),
            &["cell", "side"],
        )
    }
}

/// Where a car is put down, and which way it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceAt {
    pub cell: [i32; 3],
    #[serde(default)]
    pub rotation: i32,
}

impl PlaceAt {
    pub(crate) fn read(self) -> Result<tmds_sim::Place, Error> {
        Ok(tmds_sim::Place {
            cell: read_cell(self.cell)?,
            turn: read_rotation(self.rotation)?,
        })
    }
}

impl Shape for PlaceAt {
    fn schema() -> Json {
        let rotation = json!({ "type": "integer", "minimum": 0, "maximum": 3,
            "description": "As a start block that is turned so: 0 looks towards -z, 1 towards -x, 2 towards +z, 3 towards +x. 0 if it is left out." });
        object(
            &json!({ "cell": cell_schema(), "rotation": rotation }),
            &["cell"],
        )
    }
}

fn known_name(env: Environment, name: &str) -> Result<u8, Error> {
    let bad = |text: &str| Error::invalid(text).with("field", "block");
    let (e, id) = parse_block_name(name).ok_or_else(|| bad("a block is named like sta/0x07"))?;
    if e == env {
        Ok(id)
    } else {
        let e = bad("this track is of another environment than the block");
        Err(e.with("why", "environment"))
    }
}

fn read_cell(cell: [i32; 3]) -> Result<[u8; 3], Error> {
    let most = i32::from(GRID_SIZE) - 1;
    if cell.iter().all(|c| (0..=most).contains(c)) {
        Ok(cell.map(|c| c as u8))
    } else {
        Err(Error::out_of_range("each number of a cell", 0.0, most.into()).with("field", "cell"))
    }
}

fn read_rotation(r: i32) -> Result<u8, Error> {
    let r = within("rotation", r.into(), (0.0, 3.0)).map_err(|e| e.with("field", "rotation"))?;
    Ok(r as u8)
}

/// Why a block can't be there, for a script and for a person.
pub(super) fn cannot(why: Cannot) -> Error {
    let word = match why {
        Cannot::Full => return Error::too_large("blocks in a track", tmds_core::build::MAX_BLOCKS),
        Cannot::Unknown(_) => {
            return Error::new(Kind::NotFound, why.to_string()).with("field", "block");
        }
        Cannot::Turn(_) => "rotation",
        Cannot::Outside => "outside",
        Cannot::TooHigh(_) => "too_high",
        Cannot::OnlyGround => "only_ground",
        Cannot::OnlyRaised => "only_raised",
        Cannot::NotCarried => "stands_for_another",
    };
    Error::invalid(why.to_string()).with("why", word)
}

pub(super) fn kit(b: &Building) -> Result<&Arc<BlockKit>, Error> {
    let text = "the blocks are in the game: open that first";
    b.kit().ok_or_else(|| Error::needs("game", text))
}

impl Session {
    /// A track that somebody has built, for whoever wants it as it is: `t4`, `last`, or the one that is open or built here by the name it has when it is open,
    /// `own/race/stadium/...`. `None`: this names no such track.
    pub fn own_track(&self, name: &str, who: Caller) -> Option<Result<WornTrack, Error>> {
        let s = self.state();
        let packed = |number: u32| {
            let record = s.building.record(number);
            let track = s.doc.built(number).zip(record);
            let track = track.ok_or_else(|| Error::new(Kind::Internal, "a track is gone"));
            track.and_then(|(t, record)| kit(&s.building)?.to_place(t, record))
        };
        if let Ok(track) = serde_json::from_value::<TrackRef>(json!(name)) {
            let number = s.building.number(&s.doc, Some(track), who);
            return Some(number.and_then(packed));
        }
        let is = TrackSource::parse_own(name)?;
        let found = s.built_as(is).map(|(n, _)| n);
        let open = s.race.as_ref().and_then(|r| r.track.as_ref());
        // One with blocks of one's own that is built here has all that they are made of.
        let has_own = |t: &Track| t.placement.has_own_ground();
        let open = open.filter(|t| t.identity() == is && (found.is_none() || !has_own(t)));
        if let Some(open) = open {
            let layout = TrackLayout::of(open);
            let track = layout.to_track(is.kind == TrackKind::Platform);
            let track = track.map(|mut t| {
                t.header.time_of_day = Some(open.table.time_of_day);
                WornTrack::from(t)
            });
            return Some(track.map_err(|e| match e {
                CustomError::OwnBlocks => only_the_games(&e.to_string()),
                e => Error::new(Kind::Internal, e.to_string()),
            }));
        }
        let found = found.and_then(|n| packed(n).ok());
        let text = "that track is not open here, and none that is built here is laid out like it";
        Some(found.ok_or_else(|| Error::new(Kind::NotFound, text)))
    }
}

impl Building {
    /// Which track is meant, and that it is there.
    pub(super) fn number(
        &self,
        doc: &Document,
        track: Option<TrackRef>,
        who: Caller,
    ) -> Result<u32, Error> {
        let number = match track {
            Some(TrackRef::Number(n)) => Some(n),
            Some(TrackRef::Last) => {
                let mine = self.records.iter().filter(|(_, r)| r.made_by == Some(who));
                mine.map(|(n, _)| *n).max()
            }
            None => self.open,
        };
        let Some(number) = number else {
            let text = "no track is in the builder: say which one with `track`";
            return Err(Error::needs("track", text));
        };
        if doc.built(number).is_none() {
            let text = format!("there is no track {}", track_key(number));
            return Err(Error::new(Kind::NotFound, text));
        }
        Ok(number)
    }
}

/// Changes one track. `change` makes the new one of the old one. A solution of a puzzle has to stay one.
pub(super) fn change(
    cx: &mut EditCx,
    around: &Around<'_>,
    track: Option<TrackRef>,
    change: impl FnOnce(&BlockKit, &Record, &mut BuiltTrack) -> Result<(), Error>,
) -> Result<u32, Error> {
    let Around(_, building, who) = around;
    let kit = kit(building)?;
    let number = building.number(cx.doc(), track, *who)?;
    let (Some(old), Some(record)) = (cx.doc().built(number).cloned(), building.record(number))
    else {
        return Err(Error::new(Kind::Internal, "a track without a record"));
    };
    if !record.may_change(*who) {
        let text = "this track is the person's: work on a copy (`build.copy`), or ask them to let you build in it";
        return Err(Error::new(Kind::NotAllowed, text).with("why", "persons_track"));
    }
    let mut new = (*old).clone();
    let puzzle = kit.puzzle_of(record)?;
    change(kit, record, &mut new)?;
    if let Some(puzzle) = puzzle {
        kit.is_solution(puzzle, &new.layout)?;
    }
    tidy(&mut new.layout)?;
    if new != *old {
        cx.set(Part::Track(number), Some(Value::Track(Arc::new(new))));
    }
    Ok(number)
}

impl BlockKit {
    /// Whether the game could load it: it tells blocks of a kind that touch each other apart by nine numbers (`docs/formats/tracks.md` 3.5), so one
    /// with nine such neighbours gets none. Only a large block has room for so many.
    fn has_too_many_alike(&self, layout: &Layout) -> bool {
        let table = layout
            .to_track(1, false)
            .and_then(|t| t.table("built", None));
        let library = self.library();
        // They count by what is driven on there.
        let wears = layout.wears(&|own| self.shapes_of(own));
        let placed = table.ok().zip(wears.ok()).and_then(|(t, wears)| {
            let options = PlaceOptions::default();
            place_wearing(
                "built",
                &t,
                &library.catalog,
                &library.code,
                options,
                &|_| false,
                &wears,
            )
            .ok()
        });
        placed.is_some_and(|p| {
            let mut all = p.pieces.iter();
            all.any(|p| p.dup.outcome == DupOutcome::Exhausted)
        })
    }

    /// Puts a block somewhere, new or moved from its place, and says what it takes the place of.
    ///
    /// # Errors
    /// Why it can't be there; `occupied` if something is there and `replace` is not set.
    pub fn put(
        &self,
        layout: &Layout,
        block: Block,
        moved: Option<usize>,
        replace: bool,
    ) -> Result<(Layout, Vec<Block>), Error> {
        let placed = self.rules().place(layout, block, moved).map_err(cannot)?;
        let (new, placed) = placed;
        let gone: Vec<Block> = placed.replaced.into_iter().map(|(_, b)| b).collect();
        if !replace && !gone.is_empty() {
            let env = layout.environment();
            let by: Vec<Json> = gone.iter().map(|b| told(env, *b)).collect();
            let text = match gone.len() {
                1 => "another block is there: `replace` takes it away".to_owned(),
                n => format!("{n} other blocks are there: `replace` takes them away"),
            };
            return Err(Error::new(Kind::Occupied, text).with("by", by));
        }
        self.is_loaded_as_before(layout, &new)?;
        Ok((new, gone))
    }

    /// Whether the game can load a changed track, if it could do so before.
    pub(super) fn is_loaded_as_before(&self, was: &Layout, new: &Layout) -> Result<(), Error> {
        if self.has_too_many_alike(new) && !self.has_too_many_alike(was) {
            let text = "the game can't load a block with so many of its own kind around it";
            return Err(Error::invalid(text).with("why", "too_many_alike"));
        }
        Ok(())
    }
}

/// A block in an answer.
fn told(env: Environment, b: Block) -> Json {
    let mut out = json!({ "block": block_name(env, b.id), "cell": b.cell, "rotation": b.turn });
    if let Some(own) = b.own {
        out["own"] = own.to_string().into();
    }
    out
}

fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

/// What was put somewhere, and what had to go for it.
#[derive(Serialize)]
pub struct Put {
    pub track: String,
    pub replaced: Vec<Json>,
}

impl Edit for BuildPlace {
    type Out = Put;

    fn words(&self) -> String {
        format!("Put down {}", count(self.blocks.len(), "block"))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Put, Error> {
        let mut replaced = Vec::new();
        if self.blocks.is_empty() {
            return Err(Error::invalid("name at least one block").with("field", "blocks"));
        }
        let number = change(cx, around, self.track, |kit, record, t| {
            let env = t.layout.environment();
            let puzzle = kit.puzzle_of(record)?.map(|p| &**p);
            for b in &self.blocks {
                let b = b.read(kit, &mut t.layout)?;
                let (new, gone) = kit.put_in(puzzle, &t.layout, b, None, self.replace)?;
                t.layout = new;
                replaced.extend(gone.into_iter().map(|b| told(env, b)));
            }
            Ok(())
        })?;
        Ok(Put {
            track: track_key(number),
            replaced,
        })
    }
}

impl Edit for BuildMove {
    type Out = Put;

    fn words(&self) -> String {
        "Move a block".to_owned()
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Put, Error> {
        if self.cell.is_none() && self.rotation.is_none() {
            return Err(Error::invalid("say `cell`, `rotation` or both"));
        }
        let mut replaced = Vec::new();
        let number = change(cx, around, self.track, |kit, record, t| {
            let env = t.layout.environment();
            let puzzle = kit.puzzle_of(record)?.map(|p| &**p);
            let place = self.block.find(&t.layout)?;
            kit.may_take(puzzle, place)?;
            let Some(mut b) = t.layout.get(place) else {
                return Ok(());
            };
            let old = b;
            if let Some(cell) = self.cell {
                b.cell = read_cell(cell)?;
            }
            if let Some(r) = self.rotation {
                b.turn = read_rotation(r)?;
            }
            if b == old {
                return Ok(());
            }
            let (new, gone) = kit.put_in(puzzle, &t.layout, b, Some(place), self.replace)?;
            t.layout = new;
            replaced.extend(gone.into_iter().map(|b| told(env, b)));
            Ok(())
        })?;
        Ok(Put {
            track: track_key(number),
            replaced,
        })
    }
}

impl Edit for BuildRemove {
    type Out = Done;

    fn words(&self) -> String {
        format!("Take away {}", count(self.blocks.len(), "block"))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.track, |kit, record, t| {
            let puzzle = kit.puzzle_of(record)?.map(|p| &**p);
            for b in &self.blocks {
                let place = b.find(&t.layout)?;
                kit.may_take(puzzle, place)?;
                t.layout.take(place);
            }
            Ok(())
        })?;
        Ok(Done {})
    }
}

impl Edit for BuildSet {
    type Out = Done;

    fn words(&self) -> String {
        match (&self.name, self.laps) {
            (Some(_), None) => "Rename the track".to_owned(),
            (None, Some(n)) => format!("Set {}", count(n.max(0) as usize, "lap")),
            _ => "Change the track".to_owned(),
        }
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.track, |_, record, t| {
            if let Some(name) = &self.name {
                t.name = clean_name(name).map_err(|e| e.with("field", "name"))?;
            }
            if self.laps.is_some() && record.solves().is_some() {
                let e = Error::invalid("a puzzle has one lap").with("field", "laps");
                return Err(e.with("why", "puzzle"));
            }
            if let Some(laps) = self.laps {
                let limits = (LAPS.0.into(), LAPS.1.into());
                let laps = within("laps", laps.into(), limits);
                t.laps = laps.map_err(|e| e.with("field", "laps"))? as u8;
            }
            Ok(())
        })?;
        Ok(Done {})
    }
}

impl Edit for BuildGoBack {
    type Out = Done;

    fn words(&self) -> String {
        "Go back to how the track was before".to_owned()
    }

    fn goes_back(&self) -> bool {
        true
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.track, |kit, record, t| {
            let mut all = record.before.iter();
            let state = all.find(|b| b.when == u64::from(self.when));
            let state = state.ok_or_else(|| {
                Error::new(Kind::NotFound, "there is no state of that moment any more")
            })?;
            // A file is only looked at as far as its track goes.
            kit.check(&state.layout)?;
            (t.layout, t.laps) = (state.layout.clone(), state.laps);
            Ok(())
        })?;
        Ok(Done {})
    }
}

/// The track that was made.
#[derive(Serialize)]
pub struct Made {
    pub track: String,
}

impl Session {
    /// Puts a track into the project. That is no step: undo never makes one vanish.
    pub(crate) fn add_track(&mut self, track: BuiltTrack, record: Record) -> Result<u32, Error> {
        let number = self.next_ghost();
        let value = Value::Track(Arc::new(track));
        self.edit_at_start("A track", |cx| {
            cx.set(Part::Track(number), Some(value));
            Ok(())
        })?;
        self.took_number(number);
        let building = &mut self.state_mut().building;
        let version = building.next_version();
        building
            .records
            .insert(number, Record { version, ..record });
        Ok(number)
    }

    /// `rest`: what its file says besides.
    pub(super) fn made_track(
        &mut self,
        track: BuiltTrack,
        rest: Map<String, Json>,
        by: By,
        open: bool,
    ) -> Result<Made, Error> {
        // Only for new ones: what is stored, or what two windows have made of one, is never turned away.
        if self.state().doc.all_built().count() >= MAX_TRACKS {
            return Err(Error::too_large("tracks in a project", MAX_TRACKS));
        }
        let building = &mut self.state_mut().building;
        let record = Record {
            id: Some(building.new_id()),
            changed: building.now,
            // There was nothing before it that somebody could want back.
            is_state_kept: true,
            made_by: Some(by.who),
            rest,
            ..Record::default()
        };
        let number = self.add_track(track, record)?;
        if open {
            self.state_mut().building.open = Some(number);
        }
        Ok(Made {
            track: track_key(number),
        })
    }
}

impl BuildNew {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Made, Error> {
        let env = self.environment.core();
        let kit = kit(&s.state().building)?.clone();
        let name = match &self.name {
            Some(n) => clean_name(n).map_err(|e| e.with("field", "name"))?,
            None => free_name(&s.state().doc, "My track"),
        };
        let mut layout = Layout::new(env);
        // Farther back than in the game's own new track, with the whole length of the grid before it: whoever builds straight on has time to think of a curve.
        let start = kit.first_start(env).map(|id| Block {
            id,
            cell: [8, 0, 17],
            turn: 0,
            own: None,
        });
        if let Some(start) = start {
            layout = kit.put(&layout, start, None, false)?.0;
        }
        let laps = LAPS.0 + 1;
        s.made_track(BuiltTrack { name, layout, laps }, Map::new(), by, self.open)
    }
}

/// The first of *My track*, *My track 2* and so on that no track has.
pub(super) fn free_name(doc: &Document, wanted: &str) -> Arc<str> {
    let is_free = |n: &str| doc.all_built().all(|(_, t)| &*t.name != n);
    if is_free(wanted) {
        return wanted.into();
    }
    // Among one more than there are tracks one is free.
    let numbered = (2..=MAX_TRACKS + 2).map(|i| format!("{wanted} {i}"));
    let mut free = numbered.filter(|n| is_free(n));
    free.next().map_or_else(|| wanted.into(), Into::into)
}

impl BuildCopy {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Made, Error> {
        let state = s.state();
        let doc = &state.doc;
        let (copy, wanted, rest) = match self.of {
            Some(_) if self.track.is_some() => {
                return Err(Error::invalid("say `track` or `of`, not both").with("field", "of"));
            }
            Some(TrackName(of)) => begin_with(state, of)?,
            None => {
                let number = state.building.number(doc, self.track, by.who)?;
                let Some(old) = doc.built(number) else {
                    return Err(Error::new(Kind::Internal, "a track that was there is not"));
                };
                let short: String = old.name.chars().take(crate::own::MAX_NAME - 12).collect();
                let record = state.building.record(number);
                // What it is stays; whose it is, and its goals, are the other one's.
                (
                    (**old).clone(),
                    format!("{} (copy)", short.trim_end()),
                    what_stays(record),
                )
            }
        };
        let name = match &self.name {
            Some(n) => clean_name(n).map_err(|e| e.with("field", "name"))?,
            None => free_name(doc, &wanted),
        };
        s.made_track(BuiltTrack { name, ..copy }, rest, by, self.open)
    }
}

/// What a copy has of the file of the other track, besides its blocks and laps.
const STAYS: [&str; 5] = ["kind", "solves", "time_of_day", "difficulty", "begun_from"];
/// The same of one that was made out of a track of another game: it stays its author's work.
const STAYS_OF_THEIRS: [&str; 2] = ["author", super::nations::SOURCE];

fn what_stays(of: Option<&Record>) -> Map<String, Json> {
    let is_theirs = of.is_some_and(Record::is_converted);
    let stays = |k: &str| STAYS.contains(&k) || is_theirs && STAYS_OF_THEIRS.contains(&k);
    let all = of.into_iter().flat_map(|r| &r.rest);
    let all = all.filter(|(k, _)| stays(k));
    all.map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// The blocks of a track that was not built here: one of the game, or whatever is open. What it could be called, and what its file says besides.
fn begin_with(
    state: &State,
    of: TrackSource,
) -> Result<(BuiltTrack, String, Map<String, Json>), Error> {
    let kit = kit(&state.building)?;
    // One with blocks of one's own knows what they are made of only where it is built, and one out of another game what is missing in it, and whose it is.
    let record = |n: u32| state.building.record(n);
    let is_known_there = |(n, t): &(u32, &Arc<BuiltTrack>)| {
        t.layout.has_own() || record(*n).is_some_and(Record::is_converted)
    };
    if let Some((number, built)) = state.built_as(of).filter(is_known_there) {
        let rest = what_stays(record(number));
        return Ok(((**built).clone(), "Copy of a track".to_owned(), rest));
    }
    let open = state.race.as_ref().and_then(|r| r.track.as_ref());
    let mut open = state.building.shown.iter().chain(open);
    let is_it = |t: &&Arc<Track>| t.source == of || t.identity() == of;
    let read;
    let track = match open.find(is_it) {
        Some(t) => &**t,
        None => {
            read = kit.game_track(of).ok_or_else(|| {
                let text = "that track is not open here: open it, then build on it";
                Error::new(Kind::NotFound, text).with("field", "of")
            })?;
            &read
        }
    };
    if track.placement.has_own_ground() {
        let text = "this track has blocks of somebody's own, which a copy of it can't keep";
        return Err(only_the_games(text).with("field", "of"));
    }
    let blocks = track.table.pieces.iter().map(|p| Block {
        id: p.id,
        cell: p.cell,
        turn: p.rotation,
        own: None,
    });
    let blocks: Vec<Block> = blocks.collect();
    let layout = Layout::from_blocks(track.table.environment, &blocks);
    let layout = layout.ok_or_else(|| Error::too_large("blocks in a track", MAX_BLOCKS))?;
    kit.check(&layout)?;
    let is_games = track.source.as_custom().is_none();
    let from = is_games.then(|| track.source.name());
    let wanted = match is_games {
        true => format!("Copy of {}", crate::names::track_title(&track.source)),
        false => "Copy of a track".to_owned(),
    };
    let is_platform = track.source.kind == TrackKind::Platform;
    let rest = [
        ("kind", Json::from(super::file::kind_word(is_platform))),
        (
            "time_of_day",
            super::file::time_word(track.table.time_of_day).into(),
        ),
    ];
    let copy = BuiltTrack {
        name: "".into(),
        // The game's editor knows 2 to 50. What a track without a multilap start has is for later, should it get one.
        laps: match track.table.lap_count {
            0 | 1 if !kit.starts_multilap(&layout) => LAPS.0 + 1,
            n => n.clamp(LAPS.0, LAPS.1),
        },
        layout,
    };
    // Only a hint for the person: what is the game's is found by comparing (track-builder.md 4.6). The layout tells whether the copy is still as it was.
    let print = super::file::to_hex(&kit.fingerprint(&copy));
    let hint = ("begun_from", json!({ "track": from, "layout": print }));
    let rest = rest.into_iter().chain([hint]);
    let rest = rest.map(|(k, v)| (k.to_owned(), v)).collect();
    Ok((copy, wanted, rest))
}

impl State {
    /// The first track built here that is this one, for whoever drives on it.
    fn built_as(&self, is: TrackSource) -> Option<(u32, &Arc<BuiltTrack>)> {
        let kit = self.building.kit()?;
        let is_it = |(n, t): &(u32, &Arc<BuiltTrack>)| {
            let record = self.building.record(*n);
            record.is_some_and(|r| kit.source(t, r) == is)
        };
        self.doc.all_built().find(is_it)
    }

    /// The first copy of this track that is still as it was made, its name included: whoever wants to build on that track once more goes on there. `name`: what
    /// copies of it are called, if not as `build.copy` calls them.
    pub fn untouched_copy(&self, of: TrackSource, name: Option<&str>) -> Option<u32> {
        let (copy, wanted, rest) = begin_with(self, of).ok()?;
        let name = name.unwrap_or(&wanted);
        // As it is, or with the number that a second one gets.
        let is_named_so = |n: &str| {
            let number = n.strip_prefix(name).and_then(|n| n.strip_prefix(' '));
            n == name || number.is_some_and(|n| n.parse::<u32>().is_ok())
        };
        let is_it = |(number, t): &(u32, &Arc<BuiltTrack>)| {
            let record = self.building.record(*number);
            let same = record.is_some_and(|r| rest.iter().all(|(k, v)| r.rest.get(k) == Some(v)));
            same && is_named_so(&t.name) && (&t.layout, t.laps) == (&copy.layout, copy.laps)
        };
        let mut all = self.doc.all_built();
        all.find(is_it).map(|(number, _)| number)
    }
}

impl View for BuildOpen {
    type Out = Done;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        let number = cx.building.number(cx.sight.doc, Some(self.track), cx.by)?;
        cx.building.open = Some(number);
        Ok(Done {})
    }
}

impl View for BuildClose {
    type Out = Done;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.building.open = None;
        Ok(Done {})
    }
}

// --- queries ------------------------------------------------------------------------------------------------

/// A track in the list.
#[derive(Serialize)]
pub struct TrackLine {
    pub track: String,
    /// It can be personal: only for who asks for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub environment: String,
    /// The puzzle that it is a solution of, like `puz/easy/0`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solves: Option<String>,
    pub blocks: usize,
    /// It is in the builder.
    pub open: bool,
    /// Whether the caller may change it.
    pub may_change: bool,
}

#[derive(Serialize)]
pub struct TrackList {
    pub tracks: Vec<TrackLine>,
}

fn line(s: &Session, number: u32, t: &BuiltTrack, names: bool) -> TrackLine {
    let building = &s.state().building;
    TrackLine {
        track: track_key(number),
        name: names.then(|| t.name.to_string()),
        environment: t.layout.environment().name().to_lowercase(),
        solves: building
            .record(number)
            .and_then(Record::solves)
            .map(|p| p.name()),
        blocks: t.layout.len(),
        open: building.open == Some(number),
        may_change: building
            .record(number)
            .is_some_and(|r| r.may_change(s.asker())),
    }
}

impl BuildList {
    pub(crate) fn get(self, s: &Session) -> Result<TrackList, Error> {
        let all = s.state().doc.all_built();
        Ok(TrackList {
            tracks: all.map(|(n, t)| line(s, n, t, self.names)).collect(),
        })
    }
}

/// Everything about a track.
#[derive(Serialize)]
pub struct TrackIs {
    #[serde(flatten)]
    pub line: TrackLine,
    /// In the game's order.
    pub list: Vec<Json>,
    /// Those of one's own that stand on it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<Json>,
    pub most_blocks: usize,
    /// How often one drives round it: 1 without a multilap start.
    pub laps: u8,
    /// What it still needs to be raced to the end. Whether the road leads there nobody has looked.
    pub missing: Vec<&'static str>,
    /// The best time on exactly this layout.
    pub best_s: Option<f64>,
    /// Whether it was driven in one go, without going back in time. Such a time comes before every other.
    pub best_in_one_go: Option<bool>,
    /// Seconds since 1970, for `build.go_back`.
    pub before: Vec<Json>,
    /// Of a solution of a puzzle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puzzle: Option<super::solve::Solving>,
    /// Its file says that it is a solution, and this speaks against it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_solution: Option<String>,
}

pub(crate) fn missing_word(m: Missing) -> &'static str {
    match m {
        Missing::Blocks | Missing::Start => "start",
        Missing::SingleStart(_) => "single_start",
        Missing::Finish => "finish",
        Missing::SeparateFinish => "no_other_finish",
        Missing::Checkpoint => "checkpoint",
        Missing::Laps => "laps",
        Missing::AuthorRun => "drive",
    }
}

/// The track that a query is about.
pub(super) fn asked(
    s: &Session,
    track: Option<TrackRef>,
) -> Result<(u32, &Arc<BuiltTrack>), Error> {
    let state = s.state();
    let number = state.building.number(&state.doc, track, s.asker())?;
    let track = state.doc.built(number);
    Ok((
        number,
        track.ok_or_else(|| Error::new(Kind::Internal, "a track that was there is not"))?,
    ))
}

impl BuildGet {
    pub(crate) fn get(self, s: &Session) -> Result<TrackIs, Error> {
        let kit = kit(&s.state().building)?;
        let (number, t) = asked(s, self.track)?;
        let record = s.state().building.record(number);
        let best = record.and_then(|r| r.best(kit.fingerprint(t)));
        let env = t.layout.environment();
        let state = |b: &super::Before| json!({ "when": b.when, "blocks": b.layout.len() });
        Ok(TrackIs {
            line: line(s, number, t, self.names),
            list: t.layout.blocks().map(|(_, b)| told(env, b)).collect(),
            own: super::own::told(&t.layout, self.names),
            most_blocks: tmds_core::build::MAX_BLOCKS,
            laps: t.laps_driven(kit),
            missing: record
                .map_or_else(|| kit.missing(t), |r| kit.missing_in(t, r))
                .into_iter()
                .map(missing_word)
                .collect(),
            best_s: best.map(|b| seconds(b.time_raw)),
            best_in_one_go: best.map(crate::build::BestTime::is_one_go),
            before: record.map_or_else(Vec::new, |r| r.before.iter().map(state).collect()),
            puzzle: record.and_then(|r| super::solve::Solving::of(kit, t, r)),
            no_solution: record.and_then(Record::no_solution).map(str::to_owned),
        })
    }
}

/// An open end in an answer.
#[derive(Serialize)]
pub struct EndIs {
    pub cell: [u8; 3],
    pub side: SideName,
    /// The block whose road ends there.
    pub block: String,
}

#[derive(Serialize)]
pub struct Ends {
    pub ends: Vec<EndIs>,
}

pub(super) fn not_yet() -> Error {
    let text = "what goes with what is still being worked out";
    Error::new(Kind::NotReady, text)
}

impl BuildEnds {
    pub(crate) fn get(self, s: &Session) -> Result<Ends, Error> {
        let kit = kit(&s.state().building)?;
        let (_, t) = asked(s, self.track)?;
        let env = t.layout.environment();
        let ends = kit.ends(&t.layout).ok_or_else(not_yet)?;
        let end = |e: End| {
            let at = EndAt::of(&e);
            EndIs {
                cell: e.cell,
                side: at.side,
                block: t
                    .layout
                    .get(e.place)
                    .map_or_else(String::new, |b| block_name(env, b.id)),
            }
        };
        Ok(Ends {
            ends: ends.into_iter().map(end).collect(),
        })
    }
}

/// A block that goes on from an end.
#[derive(Serialize)]
pub struct Fit {
    pub block: String,
    /// The ways to put it there, the smoothest first.
    pub ways: Vec<Json>,
    /// In how many of the game's tracks it follows that kind of block.
    pub often: u32,
}

#[derive(Serialize)]
pub struct FitList {
    pub fits: Vec<Fit>,
    /// How many there are in all.
    pub total: usize,
}

impl BuildFits {
    pub(crate) fn get(self, s: &Session) -> Result<FitList, Error> {
        let kit = kit(&s.state().building)?;
        let (number, t) = asked(s, self.track)?;
        let record = s.state().building.record(number);
        let puzzle = record.map(|r| kit.puzzle_of(r)).transpose()?.flatten();
        let env = t.layout.environment();
        let limit = within("limit", self.limit.unwrap_or(8).into(), (1.0, 200.0))
            .map_err(|e| e.with("field", "limit"))? as usize;
        let ends = kit.ends(&t.layout).ok_or_else(not_yet)?;
        let end = ends.iter().find(|e| EndAt::of(e) == self.end);
        let end = end.ok_or_else(|| {
            let text = "no road ends there: `build.ends` has them";
            Error::new(Kind::NotFound, text)
        })?;
        let all = kit.offers_in(puzzle.map(|p| &**p), &t.layout, end);
        let all = all.ok_or_else(not_yet)?;
        let total = all.len();
        let way = |b: &Block| json!({ "cell": b.cell, "rotation": b.turn });
        let fit = |o: tmds_core::build::Offer| Fit {
            block: block_name(env, o.id),
            ways: o.ways.iter().map(way).collect(),
            often: o.often,
        };
        Ok(FitList {
            fits: all.into_iter().take(limit).map(fit).collect(),
            total,
        })
    }
}
