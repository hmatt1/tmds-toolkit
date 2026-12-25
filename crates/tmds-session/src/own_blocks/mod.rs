//! Blocks of the game that somebody changes here (`docs/studio/block-editor.md`): what is undone of them, and what commands do with them. So far that is how
//! high they are lifted, and which ground is where.
//!
//! **What undo is about** is one value of the document for a whole block, [`MadeBlock`], as for a track that is built here. What else is in its file is in its
//! [`BlockRecord`], and so is what the host has stored of it (`keeping.rs`).

mod commands;
mod keeping;
#[cfg(test)]
mod tests;
mod trial;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer};
use tmds_core::blocks::lift::{FIELDS, HIGHEST, Kind, LOWEST, Ready, can_dip, fields, points};
use tmds_core::blocks::{BlockName, GROUND_RULE, Ground, Recipe};
use tmds_core::build::{Block, Layout};
use tmds_core::pieces::Piece;

use crate::build::BlockKit;
use crate::document::{Document, Part, Value};

pub use commands::{BlockRef, FieldAt, GroundName, PointAt, ShapeName};
pub use keeping::{BlockKept, BlockRecord, Item, LeftBlock, OnTheDs, Stored};
pub use trial::{Made, TriedOut, TryOut, try_out};

/// Changed blocks in a project.
pub const MAX_BLOCKS: usize = 200;
/// How wide a pulled point's foot is if nobody says so, in metres.
pub const USUAL_WIDTH: i32 = 16;
/// The widest one.
pub const MAX_WIDTH: i32 = 64;
/// A field, in metres.
const FIELD: i32 = 4;

/// A changed block as undo knows it.
#[derive(Clone, PartialEq, Eq)]
pub struct MadeBlock {
    pub name: Arc<str>,
    /// The block of the game that is changed.
    pub base: BlockName,
    /// Its footprint, by x and by z.
    pub cells: [u8; 2],
    /// How high each point is lifted, as [`tmds_core::blocks::Lift::new`] takes it.
    pub heights: Arc<[i16]>,
    /// The ground of each field, by x and then by z, as [`tmds_core::blocks::Grounds::new`] takes it. `None`: as the game has it.
    pub grounds: Arc<[Option<Ground>]>,
    /// What it was opened with, out of its file: the holes in there stay, though nothing here changes them yet.
    pub(crate) opened: Option<Arc<Recipe>>,
}

/// Without the name, which can be personal.
impl fmt::Debug for MadeBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let highest = self.heights.iter().max().copied().unwrap_or(0);
        write!(f, "{} up to {highest} cm", self.base)
    }
}

/// How far a point is pulled, in centimetres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pull {
    By(i32),
    To(i32),
}

impl MadeBlock {
    pub(crate) fn size(&self) -> usize {
        // All blocks that come from one file have the same recipe, but nobody has to know that here.
        let grounds = size_of_val(&*self.grounds);
        let opened = self.opened.as_ref().map_or(0, |_| 4 * self.heights.len());
        let heights = size_of_val(&*self.heights);
        self.name.len() + size_of::<Self>() + heights + grounds + opened
    }

    /// Whether it is still as the game has it.
    pub fn is_level(&self) -> bool {
        let holes = self.opened.iter().filter_map(|r| r.holes.as_ref());
        let has_holes = holes.flat_map(|(_, all)| all).any(|is_one| *is_one);
        !has_holes && !self.is_painted() && self.heights.iter().all(|h| *h == 0)
    }

    /// Whether any field has another ground.
    pub fn is_painted(&self) -> bool {
        self.grounds.iter().any(Option::is_some)
    }

    pub fn has_ground(&self, ground: Ground) -> bool {
        self.grounds.contains(&Some(ground))
    }

    /// For the block's file, and for making its shapes.
    pub fn recipe(&self) -> Recipe {
        let heights = self.heights.to_vec();
        let mut recipe = match &self.opened {
            None => Recipe::new(self.base, self.cells, heights),
            Some(opened) => {
                let mut recipe = Recipe::clone(opened);
                recipe.heights = heights;
                // What came out of it was made of others.
                recipe.made.clear();
                recipe
            }
        };
        // One whose paint was taken away is as one that was never painted.
        let grounds = self.is_painted().then(|| self.grounds.to_vec());
        recipe.grounds = grounds.map(|all| (GROUND_RULE, all));
        recipe
    }

    /// A ready shape on it. The ends stay where they are.
    pub fn shaped(&self, ready: Ready, ends: &Ends) -> Vec<i16> {
        ends.shut(ready.heights(self.cells))
    }

    /// Which ready shape it has now, if any: for the sliders.
    pub fn ready(&self, ends: &Ends) -> Option<Ready> {
        let shut = |h| ends.shut(h);
        Ready::find_after(self.cells, &self.heights, ends.turn(), &shut)
    }

    /// The heights once some of its points are pulled, with their neighbours. `width_m`: how wide that is, down to the foot on both sides. The ends stay, and
    /// nothing gets lower than `lowest`, nor higher than it can be.
    pub fn pulled(
        &self,
        all: &[usize],
        how: Pull,
        width_m: i32,
        ends: &Ends,
        lowest: i16,
    ) -> Vec<i16> {
        let wide = usize::from(self.cells[1]) * FIELDS + 1;
        let place = |n: usize| [(n / wide) as i32, (n % wide) as i32];
        // From the point to its foot, in fields.
        let reach = (width_m / 2 / FIELD).max(1);
        let share = |far: i32| {
            let k = (reach - far).max(0);
            k * k * (3 * reach - 2 * k)
        };
        let whole = share(0) * share(0);
        let by = |n: usize| match how {
            Pull::By(cm) => cm,
            Pull::To(cm) => cm - i32::from(self.heights[n]),
        };
        let new = |(n, old): (usize, &i16)| {
            let at = place(n);
            // Of several points the one that takes it along most.
            let near = all.iter().map(|p| {
                let p_at = place(*p);
                let far = [0, 1].map(|i| (at[i] - p_at[i]).abs());
                (share(far[0]) * share(far[1]), by(*p))
            });
            let (part, by) = near.max_by_key(|(part, _)| *part).unwrap_or((0, 0));
            // Half a centimetre goes away from 0 in both directions, so that whoever pulls a point back has what was there.
            let (part, whole) = (i64::from(part), i64::from(whole));
            let far = (2 * i64::from(by.abs()) * part + whole) / (2 * whole);
            let more = by.signum() * far as i32;
            if ends.has(n) || more == 0 {
                return *old;
            }
            // Within an i16 by its limits.
            (i32::from(*old) + more).clamp(lowest.into(), HIGHEST.into()) as i16
        };
        self.heights.iter().enumerate().map(new).collect()
    }
}

/// Where the roads of a block end. **These points stay where they are,** so that a changed block meets whatever the game's block met.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    points: BTreeSet<usize>,
    /// The way of a road that goes straight through, as [`Ready::turn`] has it.
    pub way: Option<u8>,
    /// How many roads end there.
    pub count: usize,
}

impl Ends {
    pub fn has(&self, point: usize) -> bool {
        self.points.contains(&point)
    }

    pub fn points(&self) -> impl Iterator<Item = usize> + '_ {
        self.points.iter().copied()
    }

    /// The way in which a ready shape is put there.
    pub fn turn(&self) -> u8 {
        self.way.unwrap_or(1)
    }

    fn shut(&self, mut heights: Vec<i16>) -> Vec<i16> {
        for p in &self.points {
            if let Some(h) = heights.get_mut(*p) {
                *h = 0;
            }
        }
        heights
    }
}

impl BlockKit {
    pub(crate) fn piece(&self, of: BlockName) -> Option<&Piece> {
        self.library()
            .catalog
            .env(of.environment)
            .pieces
            .get(&of.id)
    }

    /// A block of the game to change, still as it is. `None`: there is none of that name.
    pub fn to_change(&self, base: BlockName, name: Arc<str>) -> Option<MadeBlock> {
        let shape = self.library().catalog.shape(self.piece(base)?)?;
        let cells = [shape.sx(), shape.sz()];
        Some(MadeBlock {
            name,
            base,
            cells,
            heights: vec![0; points(cells)].into(),
            grounds: vec![None; fields(cells)].into(),
            opened: None,
        })
    }

    /// How low its points can be, in centimetres. Below the ground the game has its floor, so that is 0 for a block that has no form of its own one level up.
    pub fn lowest(&self, base: BlockName) -> i16 {
        let can = self
            .piece(base)
            .is_some_and(|p| can_dip(base.environment, p));
        if can { LOWEST } else { 0 }
    }

    /// Where the roads of a block end, in its own directions. `None`: nobody has worked it out yet ([`BlockKit::fits`]).
    pub fn ends_of(&self, block: &MadeBlock) -> Option<Ends> {
        /// Room for the largest footprint on both sides.
        const AT: u8 = 10;
        let BlockName { environment, id } = block.base;
        let (low, _) = self.rules().rows(environment, id).ok()?;
        let alone = Block {
            id,
            cell: [AT, low, AT],
            turn: 0,
            own: None,
        };
        let layout = Layout::from_blocks(environment, &[alone])?;
        let all = self.ends(&layout)?;
        // Which cell of the footprint: its own place is the last one by x and the first by z.
        let cells: Vec<([usize; 2], u8)> = all
            .iter()
            .filter_map(|e| {
                let x = (e.cell[0] + block.cells[0]).checked_sub(AT + 1)?;
                let z = e.cell[2].checked_sub(AT)?;
                Some(([x, z].map(usize::from), e.side % 4))
            })
            .collect();
        let wide = usize::from(block.cells[1]) * FIELDS + 1;
        let borders: BTreeSet<&([usize; 2], u8)> = cells.iter().collect();
        let mut out = Ends {
            count: borders.len(),
            ..Ends::default()
        };
        for ([x, z], side) in &cells {
            for along in 0..=FIELDS {
                let [i, j] = match side {
                    0 => [x * FIELDS + along, (z + 1) * FIELDS],
                    1 => [(x + 1) * FIELDS, z * FIELDS + along],
                    2 => [x * FIELDS + along, z * FIELDS],
                    _ => [x * FIELDS, z * FIELDS + along],
                };
                out.points.insert(i * wide + j);
            }
        }
        let through = |axis: usize, sides: [u8; 2]| {
            let has =
                |side: u8, row: usize| cells.iter().any(|(c, s)| (c[axis], *s) == (row, side));
            (0..7).any(|row| sides.iter().all(|s| has(*s, row)))
        };
        out.way = if through(1, [1, 3]) {
            Some(1)
        } else {
            through(0, [0, 2]).then_some(2)
        };
        Some(out)
    }
}

/// The changed blocks of a project beside its document.
#[derive(Default)]
pub struct OwnBlocks {
    pub(crate) records: BTreeMap<u32, BlockRecord>,
    /// The one in the editor.
    pub(crate) open: Option<u32>,
    pub(crate) can_undo: bool,
    pub(crate) can_redo: bool,
    /// The blocks in the host's storage, by what they were made of.
    pub(crate) stored: BTreeMap<BlockName, Vec<Stored>>,
}

impl OwnBlocks {
    /// The number of the block in the editor.
    pub fn open(&self) -> Option<u32> {
        self.open
    }

    /// Whether Ctrl+Z would take back something in the block in the editor.
    pub fn can_undo(&self) -> bool {
        self.can_undo
    }

    pub fn can_redo(&self) -> bool {
        self.can_redo
    }

    pub fn record(&self, block: u32) -> Option<&BlockRecord> {
        self.records.get(&block)
    }
}

impl Document {
    /// A block that is changed here.
    pub fn own_block(&self, number: u32) -> Option<&Arc<MadeBlock>> {
        match self.get(Part::Block(number))? {
            Value::Block(b) => Some(b),
            _ => None,
        }
    }

    pub fn own_blocks(&self) -> impl Iterator<Item = (u32, &Arc<MadeBlock>)> {
        let all = self.range(Part::Block(0)..=Part::Block(u32::MAX));
        all.filter_map(|(p, v)| match (p, v) {
            (Part::Block(n), Value::Block(b)) => Some((n, b)),
            _ => None,
        })
    }
}

/// A block's own name in commands: `b2`.
pub(crate) fn block_key(number: u32) -> String {
    format!("b{number}")
}

impl<'de> Deserialize<'de> for BlockRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        let digits = text.strip_prefix('b').unwrap_or_default();
        let plain = digits.bytes().all(|b| b.is_ascii_digit()) && !digits.starts_with('0');
        let number = digits.parse().ok().filter(|_| plain).map(Self::Number);
        let last = (text == "last").then_some(Self::Last);
        number
            .or(last)
            .ok_or_else(|| serde::de::Error::custom("a changed block is named like b2, or last"))
    }
}

/// "Make a hill".
fn made_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Flat => "Make it flat",
        Kind::Hill => "Make a hill",
        Kind::Ramp => "Make a ramp",
        Kind::Jump => "Make a jump",
        Kind::Waves => "Make waves",
        Kind::Table => "Make a table",
        Kind::Bank => "Make a bank",
        Kind::Dip => "Make a dip",
    }
}
