//! The commands and queries about changed blocks. Their parameters and documentation are with all others in `commands.rs`.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use tmds_core::blocks::lift::{FIELDS, HIGHEST, Kind, LENGTH_STEP};
use tmds_core::blocks::{BlockName, Ground};
use tmds_sim::trial::{Verdict, kmh};

use super::{
    BlockRecord, Ends, MAX_BLOCKS, MAX_WIDTH, MadeBlock, Pull, Stored, USUAL_WIDTH, block_key,
    made_of,
};
use crate::build::{BlockKit, Building};
use crate::commands::{
    Around, Done, Edit, OwnClose, OwnDelete, OwnGet, OwnGround, OwnLift, OwnNew, OwnOpen, OwnSet,
    OwnShape, OwnTry, View, ViewCx, within,
};
use crate::document::{Document, EditCx, Part, Value};
use crate::error::{Error, Kind as Why};
use crate::history::{By, Caller};
use crate::own::clean_name;
use crate::session::Session;
use crate::shape::Shape;

/// A changed block as a command names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockRef {
    Number(u32),
    /// The one that the caller has made last.
    Last,
}

impl Shape for BlockRef {
    fn schema() -> Json {
        json!({ "type": "string",
            "description": "A block that is changed here, like `b2`, or `last`: the one that you have made last." })
    }
}

/// A ready shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeName {
    Hill,
    Ramp,
    Jump,
    Waves,
    Table,
    Bank,
    Dip,
    Flat,
}

impl From<Kind> for ShapeName {
    fn from(k: Kind) -> Self {
        match k {
            Kind::Hill => Self::Hill,
            Kind::Ramp => Self::Ramp,
            Kind::Jump => Self::Jump,
            Kind::Waves => Self::Waves,
            Kind::Table => Self::Table,
            Kind::Bank => Self::Bank,
            Kind::Dip => Self::Dip,
            Kind::Flat => Self::Flat,
        }
    }
}

impl ShapeName {
    fn core(self) -> Kind {
        match self {
            Self::Hill => Kind::Hill,
            Self::Ramp => Kind::Ramp,
            Self::Jump => Kind::Jump,
            Self::Waves => Kind::Waves,
            Self::Table => Kind::Table,
            Self::Bank => Kind::Bank,
            Self::Dip => Kind::Dip,
            Self::Flat => Kind::Flat,
        }
    }
}

/// A point of a block: by x and by z, from the lower side on, one for every 4 m.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct PointAt(pub [i32; 2]);

impl Shape for PointAt {
    fn schema() -> Json {
        json!({ "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 56 }, "minItems": 2, "maxItems": 2 })
    }
}

/// A field of 4 x 4 m of a block: by x and by z, from the lower side on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct FieldAt(pub [i32; 2]);

impl Shape for FieldAt {
    fn schema() -> Json {
        json!({ "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 55 }, "minItems": 2, "maxItems": 2 })
    }
}

/// What can be painted so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroundName {
    AsItWas,
    Grass,
    Boost,
}

impl GroundName {
    pub const ALL: [Self; 3] = [Self::AsItWas, Self::Grass, Self::Boost];

    pub fn core(self) -> Option<Ground> {
        match self {
            Self::AsItWas => None,
            Self::Grass => Some(Ground::Grass),
            Self::Boost => Some(Ground::Boost),
        }
    }
}

fn kit(b: &Building) -> Result<&Arc<BlockKit>, Error> {
    let text = "the blocks are in the game: open that first";
    b.kit().ok_or_else(|| Error::needs("game", text))
}

fn ends(kit: &BlockKit, block: &MadeBlock) -> Result<Ends, Error> {
    let text = "where its roads end is still being worked out";
    kit.ends_of(block)
        .ok_or_else(|| Error::new(Why::NotReady, text))
}

fn below_the_ground() -> Error {
    let text = "this block has no form of its own one level up, and on the ground the game has a floor: nothing can be lower than the road there";
    Error::invalid(text).with("why", "below_the_ground")
}

/// Metres as somebody writes them, in whole centimetres.
fn cm(what: &'static str, metres: f64, (min, max): (f64, f64)) -> Result<i32, Error> {
    let m = within(what, metres, (min, max)).map_err(|e| e.with("field", what))?;
    Ok((m * 100.0).round() as i32)
}

impl Building {
    /// Which block is meant, and that it is there.
    fn block(&self, doc: &Document, block: Option<BlockRef>, who: Caller) -> Result<u32, Error> {
        let number = match block {
            Some(BlockRef::Number(n)) => Some(n),
            Some(BlockRef::Last) => {
                let all = self.blocks.records.iter();
                all.filter(|(_, r)| r.made_by == who).map(|(n, _)| *n).max()
            }
            None => self.blocks.open,
        };
        let Some(number) = number else {
            let text = "no block is in the editor: say which one with `block`";
            return Err(Error::needs("block", text));
        };
        if doc.own_block(number).is_none() {
            let text = format!("there is no block {}", block_key(number));
            return Err(Error::new(Why::NotFound, text));
        }
        Ok(number)
    }
}

/// Changes one block. `change` makes the new one of the old one.
fn change(
    cx: &mut EditCx,
    around: &Around<'_>,
    block: Option<BlockRef>,
    change: impl FnOnce(&BlockKit, &mut MadeBlock) -> Result<(), Error>,
) -> Result<Done, Error> {
    let Around(_, building, who) = around;
    let kit = kit(building)?;
    let number = building.block(cx.doc(), block, *who)?;
    let found = cx.doc().own_block(number).cloned();
    let Some((old, record)) = found.zip(building.blocks.record(number)) else {
        return Err(Error::new(Why::Internal, "a block without a record"));
    };
    if !record.may_change(*who) {
        let text = "this block is the person's: make one of your own with `own.new`";
        return Err(Error::new(Why::NotAllowed, text).with("why", "persons_block"));
    }
    let mut new = (*old).clone();
    change(kit, &mut new)?;
    if new != *old {
        cx.set(Part::Block(number), Some(Value::Block(Arc::new(new))));
    }
    Ok(Done {})
}

impl Edit for OwnShape {
    type Out = Done;

    fn words(&self) -> String {
        made_of(self.kind.core()).to_owned()
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.block, |kit, b| {
            let kind = self.kind.core();
            if kind == Kind::Dip && kit.lowest(b.base) == 0 {
                return Err(below_the_ground());
            }
            let ends = ends(kit, b)?;
            let turn = match self.turn {
                Some(t) => {
                    let t = within("turn", t.into(), (0.0, 3.0));
                    t.map_err(|e| e.with("field", "turn"))? as u8
                }
                None => ends.turn(),
            };
            let mut ready = kind.usual(turn);
            if let Some(m) = self.height_m.filter(|_| kind != Kind::Flat) {
                let most = f64::from(kind.most()) / 100.0;
                ready.height = cm("height_m", m, (0.01, most))? as i16;
            }
            if let Some(m) = self.length_m {
                let most = i32::from(b.cells[usize::from(turn.is_multiple_of(2))]) * 32;
                let step = i32::from(LENGTH_STEP);
                let m = within("length_m", m.into(), (step.into(), most.into()))
                    .map_err(|e| e.with("field", "length_m"))? as i32;
                if m % step != 0 {
                    let text = "a length goes in steps of 8 m";
                    return Err(Error::invalid(text).with("field", "length_m"));
                }
                ready.length = m as u8;
            }
            b.heights = b.shaped(ready, &ends).into();
            Ok(())
        })
    }
}

impl Edit for OwnLift {
    type Out = Done;

    fn words(&self) -> String {
        match self.points.as_ref().map(Vec::len) {
            Some(1) => "Pull a point".to_owned(),
            Some(n) => format!("Pull {n} points"),
            None => "Change the heights".to_owned(),
        }
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.block, |kit, b| {
            let ends = ends(kit, b)?;
            let lowest = kit.lowest(b.base);
            let limits = (f64::from(lowest) / 100.0, f64::from(HIGHEST) / 100.0);
            let too_low = |e: Error, m: f64| {
                if m < limits.0 && lowest == 0 {
                    below_the_ground()
                } else {
                    e
                }
            };
            let is_shut = || {
                let text = "a road ends there: those points stay where they are, so that it meets the next block";
                Error::invalid(text).with("why", "end_is_shut")
            };
            let (points, heights) = match (self.points, self.heights_cm) {
                (Some(p), None) => (p, None),
                (None, Some(h)) => (Vec::new(), Some(h)),
                _ => return Err(Error::invalid("say either `points` or `heights_cm`")),
            };
            if let Some(all) = heights {
                if all.len() != b.heights.len() {
                    let text = format!("this block has {} points", b.heights.len());
                    return Err(Error::invalid(text).with("field", "heights_cm"));
                }
                for (n, h) in all.iter().enumerate() {
                    // What came out of a file like that may stay so.
                    if *h == i32::from(b.heights[n]) {
                        continue;
                    }
                    let m = f64::from(*h) / 100.0;
                    cm("heights_cm", m, limits).map_err(|e| too_low(e, m))?;
                    if *h != 0 && ends.has(n) {
                        return Err(is_shut().with("field", "heights_cm"));
                    }
                }
                b.heights = all.into_iter().map(|h| h as i16).collect();
                return Ok(());
            }
            let wide = usize::from(b.cells[1]) * FIELDS + 1;
            let place = |PointAt([i, j]): &PointAt| {
                let most = b.cells.map(|c| i32::from(c) * FIELDS as i32);
                let is_there = (0..=most[0]).contains(i) && (0..=most[1]).contains(j);
                let n = is_there.then(|| *i as usize * wide + *j as usize);
                n.ok_or_else(|| {
                    let text = format!("its points go from [0, 0] to {most:?}");
                    Error::invalid(text).with("field", "points")
                })
            };
            let points = points.iter().map(place).collect::<Result<Vec<_>, _>>()?;
            if points.is_empty() {
                return Err(Error::invalid("name at least one point").with("field", "points"));
            }
            if points.iter().any(|p| ends.has(*p)) {
                return Err(is_shut().with("field", "points"));
            }
            let how = match (self.by_m, self.to_m) {
                (Some(by), None) => {
                    let by = cm("by_m", by, (-16.0, 16.0))?;
                    for p in &points {
                        let m = f64::from(i32::from(b.heights[*p]) + by) / 100.0;
                        cm("by_m", m, limits).map_err(|e| too_low(e, m))?;
                    }
                    Pull::By(by)
                }
                (None, Some(to)) => Pull::To(cm("to_m", to, limits).map_err(|e| too_low(e, to))?),
                _ => return Err(Error::invalid("say either `by_m` or `to_m`")),
            };
            let width = self.width_m.unwrap_or(USUAL_WIDTH);
            let width = within("width_m", width.into(), (8.0, MAX_WIDTH.into()));
            let width = width.map_err(|e| e.with("field", "width_m"))? as i32;
            b.heights = b.pulled(&points, how, width, &ends, lowest).into();
            Ok(())
        })
    }
}

impl Edit for OwnGround {
    type Out = Done;

    fn words(&self) -> String {
        match self.ground {
            GroundName::AsItWas => "Take paint away",
            GroundName::Grass => "Paint grass",
            GroundName::Boost => "Paint a boost",
        }
        .to_owned()
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.block, |_, b| {
            let mut grounds = b.grounds.to_vec();
            let most = b.cells.map(|c| i32::from(c) * FIELDS as i32 - 1);
            match self.fields {
                None => grounds.fill(self.ground.core()),
                Some(all) => {
                    for FieldAt([i, j]) in all {
                        if !(0..=most[0]).contains(&i) || !(0..=most[1]).contains(&j) {
                            let text = format!("its fields go from [0, 0] to {most:?}");
                            return Err(Error::invalid(text).with("field", "fields"));
                        }
                        grounds[(i * (most[1] + 1) + j) as usize] = self.ground.core();
                    }
                }
            }
            b.grounds = grounds.into();
            Ok(())
        })
    }
}

impl Edit for OwnSet {
    type Out = Done;

    fn words(&self) -> String {
        "Rename the block".to_owned()
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.block, |_, b| {
            if let Some(name) = &self.name {
                b.name = clean_name(name).map_err(|e| e.with("field", "name"))?;
            }
            Ok(())
        })
    }
}

/// The block that was made.
#[derive(Serialize)]
pub struct NewOne {
    pub block: String,
}

/// The first of *My block*, *My block 2* and so on that no block has.
fn free_name(doc: &Document, stored: &BTreeMap<BlockName, Vec<Stored>>) -> Arc<str> {
    let taken: Vec<&str> = stored.values().flatten().map(|s| &*s.name).collect();
    const NAME: &str = "My block";
    let is_free = |n: &str| doc.own_blocks().all(|(_, b)| &*b.name != n) && !taken.contains(&n);
    if is_free(NAME) {
        return NAME.into();
    }
    // Among one more than there are blocks one is free.
    let mut all = (2..=MAX_BLOCKS + taken.len() + 2).map(|i| format!("{NAME} {i}"));
    all.find(|n| is_free(n))
        .map_or_else(|| NAME.into(), Into::into)
}

impl OwnNew {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<NewOne, Error> {
        let state = s.state();
        let bad = |text: &str| Error::invalid(text).with("field", "of");
        let base =
            BlockName::parse(&self.of).ok_or_else(|| bad("a block is named like sta/0x02"))?;
        let name = match &self.name {
            Some(n) => clean_name(n).map_err(|e| e.with("field", "name"))?,
            None => free_name(&state.doc, &state.building.blocks.stored),
        };
        let block = kit(&state.building)?.to_change(base, name);
        let block = block.ok_or_else(|| {
            let text = format!("the game has no block {base}");
            Error::new(Why::NotFound, text).with("field", "of")
        })?;
        let number = s.add_block(Arc::new(block), BlockRecord::new(by.who), self.open)?;
        Ok(NewOne {
            block: block_key(number),
        })
    }
}

impl OwnDelete {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        let state = s.state();
        let number = state.building.block(&state.doc, self.block, by.who)?;
        let record = state.building.blocks.record(number);
        if !record.is_some_and(|r| r.may_change(by.who)) {
            let text = "this block is the person's: only they can remove it";
            return Err(Error::new(Why::NotAllowed, text).with("why", "persons_block"));
        }
        s.edit_as(by, "Remove the block", |cx| {
            cx.set(Part::Block(number), None);
            Ok(())
        })?;
        let blocks = &mut s.state_mut().building.blocks;
        blocks.open = blocks.open.filter(|n| *n != number);
        s.turned();
        Ok(Done {})
    }
}

impl View for OwnOpen {
    type Out = Done;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        let number = cx.building.block(cx.sight.doc, Some(self.block), cx.by)?;
        cx.building.blocks.open = Some(number);
        Ok(Done {})
    }
}

impl View for OwnClose {
    type Out = Done;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.building.blocks.open = None;
        Ok(Done {})
    }
}

// --- queries ------------------------------------------------------------------------------------------------

/// The ready shape that a block has.
#[derive(Serialize)]
pub struct ShapeIs {
    pub kind: &'static str,
    pub height_m: f64,
    pub length_m: u8,
    pub turn: u8,
}

#[derive(Serialize)]
pub struct BlockIs {
    pub block: String,
    /// It can be personal: only for who asks for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The game's block that is changed.
    pub of: String,
    /// It is in the editor.
    pub open: bool,
    /// Whether the caller may change it.
    pub may_change: bool,
    /// Whether anything of it can be below the level of the road.
    pub can_dip: bool,
    /// The way of a road that goes straight through it.
    pub way: Option<u8>,
    pub shape: Option<ShapeIs>,
    /// How many points there are by x and by z.
    pub points: [usize; 2],
    /// A row for each point by x, in it one for each by z.
    pub heights_cm: Vec<Vec<i16>>,
    /// Points that stay where they are.
    pub shut: Vec<[usize; 2]>,
    /// If anything is painted: a row for each field by x, in it one for each by z, `None` where it is as the game has it.
    pub grounds: Option<Vec<Vec<Option<&'static str>>>>,
}

/// The block that a query is about.
fn asked(s: &Session, block: Option<BlockRef>) -> Result<(u32, &Arc<MadeBlock>), Error> {
    let state = s.state();
    let number = state.building.block(&state.doc, block, s.asker())?;
    let block = state.doc.own_block(number);
    let gone = || Error::new(Why::Internal, "a block that was there is not");
    Ok((number, block.ok_or_else(gone)?))
}

impl OwnGet {
    pub(crate) fn get(self, s: &Session) -> Result<BlockIs, Error> {
        let building = &s.state().building;
        let kit = kit(building)?;
        let (number, b) = asked(s, self.block)?;
        let ends = ends(kit, b)?;
        let points = b.cells.map(|c| usize::from(c) * FIELDS + 1);
        let shape = b.ready(&ends).map(|r| ShapeIs {
            kind: r.kind.name(),
            height_m: f64::from(r.height) / 100.0,
            length_m: r.length,
            turn: r.turn,
        });
        let record = building.blocks.record(number);
        Ok(BlockIs {
            block: block_key(number),
            name: self.names.then(|| b.name.to_string()),
            of: b.base.to_string(),
            open: building.blocks.open == Some(number),
            may_change: record.is_some_and(|r| r.may_change(s.asker())),
            can_dip: kit.lowest(b.base) < 0,
            way: ends.way,
            shape,
            points,
            heights_cm: b.heights.chunks(points[1]).map(<[_]>::to_vec).collect(),
            shut: ends
                .points()
                .map(|n| [n / points[1], n % points[1]])
                .collect(),
            grounds: b.is_painted().then(|| {
                let rows = b.grounds.chunks(points[1] - 1);
                rows.map(|r| r.iter().map(|g| g.map(Ground::name)).collect())
                    .collect()
            }),
        })
    }
}

/// What became of one car.
#[derive(Serialize)]
pub struct CarIs {
    pub speed_km_h: i32,
    /// One of the same few words.
    pub verdict: &'static str,
    /// Behind the block.
    pub speed_behind_km_h: i32,
    pub longest_flight_steps: u32,
    /// Where its body hit something, from where the block begins, and how hard.
    pub hits: Vec<Json>,
}

fn word(v: Verdict) -> &'static str {
    match v {
        Verdict::Rolls => "rolls",
        Verdict::LandsWell => "lands_well",
        Verdict::Bumps => "bumps",
        Verdict::HitsHard => "hits_hard",
        Verdict::BesideTheRoad => "beside_the_road",
        Verdict::OffTheRoad => "off_the_road",
        Verdict::OnItsRoof => "on_its_roof",
        Verdict::Stuck => "stuck",
        Verdict::Unknown => "unknown",
    }
}

#[derive(Serialize)]
pub struct Tries {
    /// From the slowest one on. None, if no road goes straight through the block.
    pub cars: Vec<CarIs>,
    /// The game may not find the block under a car up there any more.
    pub too_high: bool,
}

impl OwnTry {
    pub(crate) fn get(self, s: &Session) -> Result<Tries, Error> {
        let kit = kit(&s.state().building)?;
        let (_, b) = asked(s, self.block)?;
        let out = kit.try_out(b, self.raised).ok_or_else(|| {
            let text = "the trial cars are only in the block editor here";
            Error::unavailable("no_trial", text)
        })?;
        let out = out.map_err(|e| Error::new(Why::Failed, format!("{e}.")))?;
        let m = |v: i32| f64::from(v) / 4096.0;
        let car = |t: &tmds_sim::trial::Trial| CarIs {
            speed_km_h: kmh(t.speed_before),
            verdict: word(t.verdict()),
            speed_behind_km_h: kmh(t.speed_behind),
            longest_flight_steps: t.longest_flight,
            hits: t
                .hits
                .iter()
                .map(|h| json!({ "at_m": m(h.at[0]), "speed_m_s": m(h.speed) }))
                .collect(),
        };
        Ok(Tries {
            cars: out.cars.iter().map(|(_, t)| car(t)).collect(),
            too_high: out.told.is_too_high,
        })
    }
}
