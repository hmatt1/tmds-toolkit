//! Tracks of TrackMania Nations Forever that somebody has, as tracks that are built here (`docs/studio/tmnf-import.md`). What is missing stays with the track as a list of places, in the
//! `source` of its file: **whether something stands there by now the blocks say, and nobody writes it down.** So undo needs to know nothing of it.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};
use tmds_core::build::{Block, Layout};
use tmds_core::gbx::{self, Challenge};
use tmds_core::nations::{
    self, Converted, Counted, Gap, Here, Kind as GapKind, MAX_GAPS, MOST_BLOCKS, Part, RoadFound,
};
use tmds_core::pieces::Environment;
use tmds_core::tracks::GRID_SIZE;

use super::commands::{asked, change, kit, not_yet};
use super::share::{TrackFromFile, text};
use super::{BlockKit, BuiltTrack, LAPS, Record, block_name, track_key};
use crate::commands::{Around, BuildCloseGaps, BuildGaps, BuildImportNations, BuildPreviewNations};
use crate::commands::{Edit, within};
use crate::document::EditCx;
use crate::error::{Error, Kind};
use crate::history::By;
use crate::own::clean_name;
use crate::session::Session;

/// In a track's file: where it is from.
pub(super) const SOURCE: &str = "source";
const GAME: &str = "tmnf";
/// What a track is called whose file has no name.
const NO_NAME: &str = "Track from Nations Forever";

/// What of a file can be opened here.
pub struct FromNations {
    pub name: Option<String>,
    /// As the person calls themselves. The name of their account is not even read.
    pub author: Option<String>,
    /// What becomes of it, or why nothing does: `why` is `locked`, `environment` or `nothing_fits`.
    pub converted: Result<Converted, Error>,
    pub has_mod: bool,
    /// Made with TMUnlimiter, which keeps the real track elsewhere in the file.
    pub is_extended: bool,
    laps: Option<u32>,
}

/// What can be put into a gap from here.
#[derive(Debug, Clone, PartialEq)]
pub struct Filler {
    pub block: Block,
    /// The gaps that are closed for it, by their places in the list: from where a road ends up to this one, which is the last. Nearly always it is the only one.
    pub row: Vec<usize>,
}

/// The list of missing blocks as a track's file has it.
#[derive(Serialize, Deserialize)]
struct Written {
    game: String,
    /// Each name with what kind of block it is.
    #[serde(default)]
    missing: Vec<(String, String)>,
    /// Which of `missing`, x, y, z, and which form of it.
    #[serde(default)]
    gaps: Vec<(usize, u8, u8, u8, u8)>,
}

fn written(gaps: &[Gap]) -> Json {
    let mut missing: Vec<(String, String)> = Vec::new();
    let rows = gaps.iter().take(MAX_GAPS).map(|g| {
        let is = (
            nations::plain_name(&g.name).to_owned(),
            g.kind.code().to_owned(),
        );
        let which = missing.iter().position(|m| *m == is).unwrap_or_else(|| {
            missing.push(is);
            missing.len() - 1
        });
        let [x, y, z] = g.cell;
        (which, x, y, z, g.variant)
    });
    let gaps = rows.collect();
    let w = Written {
        game: GAME.to_owned(),
        missing,
        gaps,
    };
    // Words and numbers: there is nothing in it that could not be written.
    serde_json::to_value(w).unwrap_or_default()
}

/// Everything in it is checked: the file can be somebody else's. What is wrong with one gap is no reason to lose the others.
fn read(source: &Json) -> Option<Vec<Gap>> {
    let w = Written::deserialize(source).ok()?;
    if w.game != GAME {
        return None;
    }
    let gap = |(which, x, y, z, variant): (usize, u8, u8, u8, u8)| {
        let (name, kind) = w.missing.get(which)?;
        let cell = [x, y, z];
        Some(Gap {
            name: nations::plain_name(name).to_owned(),
            kind: GapKind::parse(kind)?,
            cell: cell.iter().all(|c| *c < GRID_SIZE).then_some(cell)?,
            variant,
        })
    };
    let all = w.gaps.iter().copied().take(MAX_GAPS);
    Some(all.filter_map(gap).collect())
}

/// The same `source` with nothing in it but what this version writes. `None`: it is no such track.
pub(super) fn cleaned(source: &Json) -> Option<Json> {
    Some(written(&read(source)?))
}

impl Record {
    /// Whether it was made out of a track of another game, which is somebody's work.
    pub fn is_converted(&self) -> bool {
        self.rest.get(SOURCE).is_some_and(|s| read(s).is_some())
    }

    /// The places where a block was missing when it was made, whatever stands there now.
    pub fn gaps(&self) -> Vec<Gap> {
        let source = self.rest.get(SOURCE);
        source.and_then(read).unwrap_or_default()
    }
}

impl TrackFromFile {
    /// Whether it was made out of a track of another game. It wants to be looked at in the builder, whether it is whole or not.
    pub fn is_converted(&self) -> bool {
        self.record().is_converted()
    }

    /// As a file that can be added like any other of ours: for whoever converts without the app.
    pub fn to_file(&self) -> Vec<u8> {
        super::write(&self.track, self.record())
    }
}

/// Whether bytes are a file of a TrackMania game, whatever is wrong with it.
pub fn is_gbx(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GBX")
}

fn refused(why: &'static str, text: impl Into<String>) -> Error {
    Error::new(Kind::RefusedFile, text).with("why", why)
}

/// Reads such a file as far as its blocks. For whoever has no game yet, and wants to know whether it is one.
///
/// # Errors
/// `refused_file` with `why`: `not_recognised`. Nothing out of the file is repeated.
pub fn read_nations(bytes: &[u8]) -> Result<Challenge, Error> {
    gbx::read(bytes).map_err(|e| refused("not_recognised", e.to_string()))
}

impl BlockKit {
    /// What becomes of a track of Nations Forever here. `others`: more tracks of that game, which help to tell which way its blocks look.
    ///
    /// # Errors
    /// As [`read_nations`], and `not_ready` as long as nobody has worked out what goes with what.
    pub fn look_at_nations(
        &self,
        bytes: &[u8],
        others: &[Challenge],
    ) -> Result<FromNations, Error> {
        let track = read_nations(bytes)?;
        let is_of_stadium = |t: &&Challenge| t.environment.as_deref() == Some("Stadium");
        let converted = if track.is_locked {
            let text = "its author has locked this track with a password, and did not want it to be changed. So it isn't opened here";
            Err(refused("locked", text))
        } else if !is_of_stadium(&&track) {
            let text = "only tracks of Stadium can be opened. This one is of another environment, or doesn't say which";
            Err(refused("environment", text))
        } else {
            let fits = self.fits(Environment::Stadium).ok_or_else(not_yet)?;
            let here = Here {
                catalog: &self.library().catalog,
                fits,
            };
            let ways = nations::ways(&track, others.iter().filter(is_of_stadium), here);
            let converted = nations::convert(&track, here, &ways);
            match converted
                .parts
                .first()
                .is_some_and(|p| !p.layout.is_empty())
            {
                true => Ok(converted),
                false => {
                    let text = "none of the blocks that somebody drives on has one here that could stand for it";
                    Err(refused("nothing_fits", text))
                }
            }
        };
        Ok(FromNations {
            name: text(&track.name),
            author: track.author.as_deref().and_then(text),
            converted,
            has_mod: track.has_mod,
            is_extended: track.is_extended,
            laps: track.laps,
        })
    }

    /// One part of it as a track that can come into the project. `which` counts from 0.
    ///
    /// # Errors
    /// `not_found` if there is no such part, the reason why it can't be opened, or what the game says against its blocks.
    pub fn part_of_nations(&self, one: &FromNations, which: usize) -> Result<TrackFromFile, Error> {
        let converted = one.converted.as_ref().map_err(Clone::clone)?;
        let part = converted.parts.get(which).ok_or_else(|| {
            let text = format!("it has {} parts here", converted.parts.len());
            Error::new(Kind::NotFound, text).with("field", "part")
        })?;
        let name = one.name.clone().unwrap_or_else(|| NO_NAME.to_owned());
        let name = match which {
            0 => name,
            n => {
                let short: String = name.chars().take(crate::own::MAX_NAME - 10).collect();
                format!("{}, part {}", short.trim_end(), n + 1)
            }
        };
        let laps = one.laps.and_then(|n| u8::try_from(n).ok());
        let track = BuiltTrack {
            name: clean_name(&name).unwrap_or_else(|_| NO_NAME.into()),
            layout: part.layout.clone(),
            laps: laps.unwrap_or(LAPS.0 + 1),
        };
        let source = (SOURCE.to_owned(), written(&part.gaps));
        let rest = Map::from_iter([source]);
        // Its name is one of ours if the file has none: what the file is called says nothing then.
        self.checked(track, rest, true, one.author.as_deref())
    }

    /// The same of a track that is in no project yet.
    pub fn open_gaps_of(&self, one: &TrackFromFile) -> Vec<Gap> {
        self.open_gaps(&one.track.layout, one.record())
    }

    /// Puts the nearest blocks where one of this name is missing, for whoever converts without the app. How many.
    ///
    /// # Errors
    /// `not_found` if none of that name is, and `not_ready`.
    pub fn close_gaps(&self, one: &mut TrackFromFile, name: &str) -> Result<usize, Error> {
        let gaps = self.open_gaps_of(one);
        let is_meant = |g: &Gap| g.name == name;
        if !gaps.iter().any(is_meant) {
            let text = "no block of that name is missing there";
            return Err(Error::new(Kind::NotFound, text).with("field", "blocks"));
        }
        let put = self.put_nearest(&mut one.track.layout, &gaps, is_meant)?;
        Ok(put.len())
    }

    /// One that the game can't load there is left open, too.
    fn put_nearest(
        &self,
        layout: &mut Layout,
        gaps: &[Gap],
        is_meant: impl Fn(&Gap) -> bool,
    ) -> Result<Vec<Block>, Error> {
        let nearest = self.nearest(layout, gaps, is_meant);
        let mut put = Vec::new();
        for b in nearest.ok_or_else(not_yet)?.into_iter().flatten() {
            if let Ok((new, _)) = self.put(layout, b, None, false) {
                *layout = new;
                put.push(b);
            }
        }
        Ok(put)
    }

    /// What can be put into each of these gaps that is `wanted`, and what has to be closed with it. **It was tried:** whoever closes just the gaps of the row gets a block in all of
    /// them. `None` for all: nobody has worked out yet what goes with what.
    pub fn fillers(
        &self,
        layout: &Layout,
        gaps: &[Gap],
        wanted: impl Fn(usize) -> bool,
    ) -> Option<Vec<Option<Filler>>> {
        let fits = self.fits(layout.environment())?;
        let rows = nations::rows(&self.rules(), fits, layout, gaps);
        let filler = |(i, row): (usize, Vec<usize>)| {
            if row.is_empty() || !wanted(i) {
                return None;
            }
            let is_meant = |g: &Gap| row.iter().any(|k| gaps[*k].cell == g.cell);
            let put = self.put_nearest(&mut layout.clone(), gaps, is_meant).ok()?;
            let block = *put.iter().find(|b| b.cell == gaps[i].cell)?;
            (put.len() == row.len()).then_some(Filler { block, row })
        };
        Some(rows.into_iter().enumerate().map(filler).collect())
    }

    /// In how many of these gaps a block would be put, if all that are meant are to be closed at once.
    pub fn would_close(
        &self,
        layout: &Layout,
        gaps: &[Gap],
        is_meant: impl Fn(&Gap) -> bool,
    ) -> usize {
        let put = self.put_nearest(&mut layout.clone(), gaps, is_meant);
        put.map_or(0, |p| p.len())
    }

    /// Those places of missing blocks where nothing stands yet.
    pub fn open_gaps(&self, layout: &Layout, record: &Record) -> Vec<Gap> {
        self.still_open(layout, record.gaps())
    }

    /// Those of them where nothing stands in this layout.
    pub fn still_open(&self, layout: &Layout, mut all: Vec<Gap>) -> Vec<Gap> {
        if !all.is_empty() {
            match self.rules().cells(layout) {
                Ok(cells) => all.retain(|g| g.is_open(&cells)),
                Err(_) => all.clear(),
            }
        }
        all
    }

    /// For each gap the block that goes on best from the roads around it ([`nations::nearest`]). `None`: nobody has worked out yet what goes with what.
    fn nearest(
        &self,
        layout: &Layout,
        gaps: &[Gap],
        is_meant: impl Fn(&Gap) -> bool,
    ) -> Option<Vec<Option<Block>>> {
        let fits = self.fits(layout.environment())?;
        let rules = self.rules();
        Some(nations::nearest(&rules, fits, layout, gaps, is_meant))
    }
}

// --- commands -----------------------------------------------------------------------------------------------

/// What a file has, before anything is opened.
#[derive(Serialize)]
pub struct NationsIs {
    /// Others have written both.
    pub name: Option<String>,
    pub author: Option<String>,
    /// So many blocks, without those that the game there puts down by itself, and how many of them there are here.
    pub blocks: usize,
    pub fit: usize,
    /// So many of these not for certain: another height is known, or two blocks stand for one.
    pub unsure: usize,
    pub left: Vec<Json>,
    /// These have a partner that can't stand at that height.
    pub misplaced: Vec<Json>,
    /// The road from the start on, or `null` if there is none.
    pub road: Option<Json>,
    /// How many cells it takes along x, y and z, and how many blocks are driven on.
    pub size: [u32; 3],
    pub driven_on: usize,
    pub room: Json,
    pub has_room: bool,
    /// What can be opened: all of it, or one part after the other.
    pub parts: Vec<Json>,
    /// So many blocks that are driven on and have one here are in none of the parts.
    pub in_no_part: usize,
    /// Blocks of which nobody can say for certain which way they look here.
    pub unsure_ways: Vec<Json>,
    pub has_mod: bool,
    pub tmunlimiter: bool,
}

fn left(all: &[nations::Left]) -> Vec<Json> {
    // Several names that are no names of the game are one here.
    let mut by: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for l in all {
        *by.entry((nations::plain_name(&l.name), l.kind.code()))
            .or_default() += l.count;
    }
    let one = |((name, kind), count)| json!({ "block": name, "kind": kind, "count": count });
    by.into_iter().map(one).collect()
}

fn road(r: &RoadFound) -> Json {
    json!({
        "blocks": r.blocks, "jumps": r.jumps, "reaches_finish": r.has_finish, "likely": r.is_likely(),
        "missing": r.stop.as_ref().and_then(|s| s.missing.as_deref()).map(nations::plain_name),
    })
}

fn part((n, p): (usize, &Part)) -> Json {
    json!({
        "part": n + 1, "blocks": p.layout.len(), "begins_after": p.begins_after, "driven": p.driven,
        "has_start": p.has_start, "has_finish": p.has_finish, "gaps": p.gaps.len(), "crowded": p.crowded.len(),
    })
}

impl FromNations {
    /// For programs.
    ///
    /// # Errors
    /// Why nothing of it can be opened.
    pub fn told(&self) -> Result<NationsIs, Error> {
        let c = self.converted.as_ref().map_err(Clone::clone)?;
        let is: &Counted = &c.counted;
        let ways = c.unsure_ways.iter();
        let ways = ways
            .map(|(name, n)| json!({ "block": nations::plain_name(name), "count": n }))
            .collect();
        Ok(NationsIs {
            name: self.name.clone(),
            author: self.author.clone(),
            blocks: is.blocks,
            fit: is.fit,
            unsure: is.unsure,
            left: left(&is.left),
            misplaced: left(is.misplaced.as_deref().unwrap_or_default()),
            road: is.road.as_ref().map(road),
            size: is.size,
            driven_on: is.driven_on,
            room: json!({ "cells": [GRID_SIZE, GRID_SIZE, GRID_SIZE], "blocks": MOST_BLOCKS }),
            has_room: c.has_room,
            parts: c.parts.iter().enumerate().map(part).collect(),
            in_no_part: c.in_no_part,
            unsure_ways: ways,
            has_mod: self.has_mod,
            tmunlimiter: self.is_extended,
        })
    }
}

impl BuildPreviewNations {
    pub(crate) fn get(self, s: &Session) -> Result<NationsIs, Error> {
        kit(&s.state().building)?
            .look_at_nations(&self.from.0, &[])?
            .told()
    }
}

/// A track that was made out of such a file.
#[derive(Serialize)]
pub struct NationsImported {
    pub track: String,
    /// Otherwise one that is laid out like it was there already.
    pub is_new: bool,
    pub blocks: usize,
    /// Which part of how many.
    pub part: usize,
    pub parts: usize,
    /// So many places of missing blocks are open: `build.gaps` has them.
    pub gaps: usize,
    pub unsure_ways: Vec<Json>,
}

impl BuildImportNations {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<NationsImported, Error> {
        let name = self.name.map(|n| clean_name(&n)).transpose();
        let name = name.map_err(|e| e.with("field", "name"))?;
        let game = Arc::clone(kit(&s.state().building)?);
        let one = game.look_at_nations(&self.from.0, &[])?;
        let told = one.told()?;
        let part = self.part.unwrap_or(1).into();
        let most = told.parts.len() as f64;
        let part = within("part", part, (1.0, most)).map_err(|e| e.with("field", "part"))? as usize;
        let mut track = game.part_of_nations(&one, part - 1)?;
        if let Some(name) = name {
            track.track.name = name;
        }
        let (number, is_new) = s.bring_shared(&track, None, by.who)?;
        if self.open {
            s.state_mut().building.open = Some(number);
        }
        Ok(NationsImported {
            track: track_key(number),
            is_new,
            blocks: track.track.layout.len(),
            part,
            parts: told.parts.len(),
            gaps: game.open_gaps(&track.track.layout, track.record()).len(),
            unsure_ways: told.unsure_ways,
        })
    }
}

/// The places on a track where a block is missing.
#[derive(Serialize)]
pub struct GapList {
    pub track: String,
    /// Each with the name that their game has for it, its kind and its cell, and in `nearest` what could be put there; `with` has the cells that have to be closed together with it, if no
    /// road leads there yet.
    pub gaps: Vec<Json>,
    /// So many are closed by now.
    pub closed: usize,
}

impl BuildGaps {
    pub(crate) fn get(self, s: &Session) -> Result<GapList, Error> {
        let kit = kit(&s.state().building)?;
        let (number, t) = asked(s, self.track)?;
        let env = t.layout.environment();
        let record = s.state().building.record(number);
        let all = record.map_or(0, |r| r.gaps().len());
        let gaps = record.map_or_else(Vec::new, |r| kit.open_gaps(&t.layout, r));
        let fillers = match gaps.is_empty() {
            true => Vec::new(),
            false => kit
                .fillers(&t.layout, &gaps, |_| true)
                .ok_or_else(not_yet)?,
        };
        let one = |(g, o): (&Gap, Option<Filler>)| {
            let nearest = o.as_ref().map(|o| {
                let b = o.block;
                json!({ "block": block_name(env, b.id), "rotation": b.turn })
            });
            let row = o.map_or_else(Vec::new, |o| o.row);
            let others = row.iter().filter(|k| gaps[**k].cell != g.cell);
            let with: Vec<[u8; 3]> = others.map(|k| gaps[*k].cell).collect();
            json!({ "block": g.name, "kind": g.kind.code(), "cell": g.cell, "nearest": nearest, "with": with })
        };
        Ok(GapList {
            track: track_key(number),
            closed: all - gaps.len(),
            gaps: gaps.iter().zip(fillers).map(one).collect(),
        })
    }
}

/// What was put into the gaps.
#[derive(Serialize)]
pub struct GapsClosed {
    pub track: String,
    pub put: Vec<Json>,
    /// So many of those that were meant are still open: nothing goes on there.
    pub open: usize,
}

impl Edit for BuildCloseGaps {
    type Out = GapsClosed;

    fn words(&self) -> String {
        "Close gaps with the nearest blocks".to_owned()
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<GapsClosed, Error> {
        if self.blocks.is_empty() {
            let text = "name at least one kind of block, as `build.gaps` has them";
            return Err(Error::invalid(text).with("field", "blocks"));
        }
        let (mut put, mut open) = (Vec::new(), 0);
        let number = change(cx, around, self.track, |kit, record, t| {
            let env = t.layout.environment();
            let gaps = kit.open_gaps(&t.layout, record);
            let is_meant = |g: &Gap| {
                let cell = g.cell.map(i32::from);
                self.blocks.contains(&g.name)
                    && (self.cells.is_empty() || self.cells.contains(&cell))
            };
            let meant = gaps.iter().filter(|g| is_meant(g)).count();
            if meant == 0 {
                let text = "no block of that name is missing there any more";
                return Err(Error::new(Kind::NotFound, text).with("field", "blocks"));
            }
            let all = kit.put_nearest(&mut t.layout, &gaps, is_meant)?;
            let told = |b: &Block| json!({ "block": block_name(env, b.id), "cell": b.cell, "rotation": b.turn });
            put.extend(all.iter().map(told));
            open = meant - put.len();
            if put.is_empty() {
                let text = "no road leads to these places yet: close the ones before them first, or put blocks of your choice there";
                return Err(Error::invalid(text).with("why", "nothing_goes_on"));
            }
            Ok(())
        })?;
        Ok(GapsClosed {
            track: track_key(number),
            put,
            open,
        })
    }
}

#[cfg(test)]
#[path = "nations_tests.rs"]
mod tests;
