//! Where a block can stand, and what it takes the place of: the rules of the game's editor (`src/overlay2/ov002_editor_grid.cpp`,
//! `src/editor/track_editor.cpp`).
//!
//! **As raced.** The game's editor keeps its grid up to date by hand, and it can lose sight of a Rally block 57 below a 45
//! (`docs/formats/custom-tracks.md` 2.3). Here the grid always comes from the blocks alone, as the race makes it.

use super::layout::{Block, Layout, MAX_BLOCKS};
use crate::pieces::{Catalog, Environment, Piece, RotatedGrid};
use crate::tracks::{GRID_CELLS, GRID_SIZE, RALLY_FIRST_ID, RALLY_PILLAR_STOP_ID};

/// The highest row from which pillars go down (`trackPieceCreatePillars`).
const PILLARS_UP_TO: u8 = 15;
/// Rows of the grid that a block with pillars may use in the editor (`trackPieceMaxHeight`).
const ROWS_WITH_PILLARS: u8 = 16;

/// Why a block can't stand somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum Cannot {
    #[error("this game has no block {0} there")]
    Unknown(u8),
    #[error("a block can be turned 0 to 3 times, not {0}")]
    Turn(u8),
    #[error("it would stick out of the building area")]
    Outside,
    /// The highest row it can stand in.
    #[error("it can't stand higher than row {0}")]
    TooHigh(u8),
    #[error("it only stands on the ground")]
    OnlyGround,
    #[error("it only stands above the ground")]
    OnlyRaised,
    #[error("the game takes no more than {MAX_BLOCKS} blocks")]
    Full,
    #[error("the track doesn't have this block of your own, or it stands for another one")]
    NotCarried,
}

/// What came of putting a block somewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// Where it is in the list.
    pub place: usize,
    /// What had to go for it, in the order in which the game takes it away.
    pub replaced: Vec<(usize, Block)>,
}

/// Which block is in which cell, pillars included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cells(Vec<Option<u8>>);

impl Cells {
    fn index([x, y, z]: [i32; 3]) -> Option<usize> {
        let inside = |v: i32| usize::try_from(v).ok().filter(|v| *v < GRID_SIZE.into());
        let n = usize::from(GRID_SIZE);
        Some((inside(y)? * n + inside(x)?) * n + inside(z)?)
    }

    fn at(&self, cell: [i32; 3]) -> Option<usize> {
        self.0[Self::index(cell)?].map(usize::from)
    }

    /// The place of the block in a cell. `None` too for a cell outside the grid.
    pub fn get(&self, cell: [u8; 3]) -> Option<usize> {
        self.at(cell.map(i32::from))
    }
}

/// The rules for the blocks of one game.
#[derive(Clone, Copy)]
pub struct Rules<'a> {
    catalog: &'a Catalog,
}

impl<'a> Rules<'a> {
    pub fn new(catalog: &'a Catalog) -> Self {
        Self { catalog }
    }

    fn piece(&self, env: Environment, id: u8) -> Result<&'a Piece, Cannot> {
        let piece = self.catalog.env(env).pieces.get(&id);
        piece.ok_or(Cannot::Unknown(id))
    }

    fn turned(&self, env: Environment, block: Block) -> Result<RotatedGrid, Cannot> {
        let shape = self.catalog.shape(self.piece(env, block.id)?);
        let shape = shape.ok_or(Cannot::Unknown(block.id))?;
        shape.rotate(block.turn).ok_or(Cannot::Turn(block.turn))
    }

    /// How many cells a block reaches along x, y and z as it is turned.
    ///
    /// # Errors
    /// [`Cannot::Unknown`], [`Cannot::Turn`].
    pub fn size(&self, env: Environment, block: Block) -> Result<[u8; 3], Cannot> {
        Ok(self.turned(env, block)?.size)
    }

    /// The lowest and the highest row a block can stand in.
    ///
    /// # Errors
    /// [`Cannot::Unknown`].
    pub fn rows(&self, env: Environment, id: u8) -> Result<(u8, u8), Cannot> {
        let piece = self.piece(env, id)?;
        let shape = self.catalog.shape(piece).ok_or(Cannot::Unknown(id))?;
        let top = if piece.name2.is_none() {
            0
        } else if piece.combo_parts.is_some() {
            ROWS_WITH_PILLARS.saturating_sub(shape.sy())
        } else {
            GRID_SIZE.saturating_sub(shape.sy())
        };
        Ok((u8::from(piece.name1.is_none()), top))
    }

    /// Whether a block can stand where it is, whatever else is there.
    ///
    /// # Errors
    /// Why not: first what is wrong with the block, then sideways, then the height.
    pub fn can_stand(&self, env: Environment, block: Block) -> Result<(), Cannot> {
        let [w, _, depth] = self.turned(env, block)?.size;
        let [x, y, z] = block.cell;
        // `editorGridFits`: it reaches from its own cell towards lower x and higher z.
        if x >= GRID_SIZE || x + 1 < w || z.saturating_add(depth) > GRID_SIZE {
            return Err(Cannot::Outside);
        }
        let (low, top) = self.rows(env, block.id)?;
        if y > top {
            return Err(if top == 0 {
                Cannot::OnlyGround
            } else {
                Cannot::TooHigh(top)
            });
        }
        if y < low {
            return Err(Cannot::OnlyRaised);
        }
        Ok(())
    }

    /// Whether it stands there in its raised form.
    ///
    /// # Errors
    /// [`Cannot::Unknown`].
    pub fn is_raised(&self, env: Environment, block: Block) -> Result<bool, Cannot> {
        Ok(block.cell[1] > 0 && self.piece(env, block.id)?.name2.is_some())
    }

    /// Whether a block takes no other's place. `cells` are those of the layout.
    ///
    /// # Errors
    /// As [`Rules::footprint`].
    pub fn is_free(&self, layout: &Layout, cells: &Cells, block: Block) -> Result<bool, Cannot> {
        Ok(self.overlap(layout, cells, block, None)?.is_none())
    }

    /// Whether pillars go down from it. The race gives them to every raised block that has parts for them, and looks only then what is
    /// below (`trackPieceCreatePillars`).
    fn has_pillars(&self, env: Environment, block: Block) -> Result<bool, Cannot> {
        let piece = self.piece(env, block.id)?;
        Ok(self.is_raised(env, block)?
            && piece.combo_parts.is_some()
            && block.cell[1] <= PILLARS_UP_TO)
    }

    /// The cells of a block's own shape, without pillars, in the game's order.
    ///
    /// # Errors
    /// [`Cannot::Unknown`], [`Cannot::Turn`], or [`Cannot::Outside`] if one of them is.
    pub fn footprint(&self, env: Environment, block: Block) -> Result<Vec<[u8; 3]>, Cannot> {
        let turned = self.turned(env, block)?;
        let [x, y, z] = block.cell.map(i32::from);
        let cells = turned.occupied().into_iter().map(|(dx, dy, dz, _)| {
            let cell = [x + dx, y + dy, z + dz];
            Cells::index(cell).ok_or(Cannot::Outside)?;
            Ok(cell.map(|v| v as u8))
        });
        cells.collect()
    }

    /// Which block is in which cell, as the race fills its grid (`raceTrackFillGrid`): a later block takes a cell from an earlier one.
    ///
    /// # Errors
    /// The place of a block that is not all inside the grid or that this game doesn't have, and which of both.
    pub fn cells(&self, layout: &Layout) -> Result<Cells, (usize, Cannot)> {
        let env = layout.environment();
        let is_first = |b: Block| env == Environment::Rally && b.id == RALLY_FIRST_ID;
        let mut cells = Cells(vec![None; GRID_CELLS]);
        for first in [true, false] {
            for (place, block) in layout.blocks().filter(|(_, b)| is_first(*b) == first) {
                self.fill(layout, &mut cells, place, block)
                    .map_err(|why| (place, why))?;
            }
        }
        Ok(cells)
    }

    fn fill(
        &self,
        layout: &Layout,
        cells: &mut Cells,
        place: usize,
        block: Block,
    ) -> Result<(), Cannot> {
        let env = layout.environment();
        let mine = Some(place as u8);
        let own = self.footprint(env, block)?;
        if self.has_pillars(env, block)? {
            // The pillars have the cells of the block's lowest layer, all the way down.
            let below = own.iter().filter(|c| c[1] == block.cell[1]);
            for &[x, _, z] in below {
                for y in 0..block.cell[1] {
                    let cell = [x, y, z].map(i32::from);
                    let stops =
                        stops_pillars(env, block, cells.at(cell).and_then(|p| layout.get(p)));
                    if let Some(i) = Cells::index(cell).filter(|_| !stops) {
                        cells.0[i] = mine;
                    }
                }
            }
        }
        for cell in own {
            if let Some(i) = Cells::index(cell.map(i32::from)) {
                cells.0[i] = mine;
            }
        }
        Ok(())
    }

    /// The first block that is in the way of `block` (`editorGridFindOverlap`): the whole shape is moved down row by row if it has
    /// pillars. `except`: the block itself where it stood before.
    fn overlap(
        &self,
        layout: &Layout,
        cells: &Cells,
        block: Block,
        except: Option<usize>,
    ) -> Result<Option<usize>, Cannot> {
        let env = layout.environment();
        let own = self.footprint(env, block)?;
        let down = if self.has_pillars(env, block)? {
            block.cell[1]
        } else {
            0
        };
        for lower in 0..=down {
            for &[x, y, z] in &own {
                let Some(place) = cells.get([x, y - lower, z]) else {
                    continue;
                };
                if lower > 0 && stops_pillars(env, block, layout.get(place)) {
                    return Ok(None);
                }
                if except != Some(place) {
                    return Ok(Some(place));
                }
            }
        }
        Ok(None)
    }

    /// The layout with `block` in it (`TrackEditor::placeNewPiece`), and what had to go. `moved`: the block's place until now, if it
    /// is there already (`TrackEditor::commitMove`); it gets a new one like any other.
    ///
    /// One thing is better than in the game: a full track takes a block that replaces another.
    ///
    /// # Errors
    /// Why it can't stand there. Nothing has changed then.
    pub fn place(
        &self,
        layout: &Layout,
        block: Block,
        moved: Option<usize>,
    ) -> Result<(Layout, Placed), Cannot> {
        self.can_stand(layout.environment(), block)?;
        if !layout.has_own_of(block) {
            return Err(Cannot::NotCarried);
        }
        let mut new = layout.clone();
        let mut replaced = Vec::new();
        // Each time anew: when a 57 goes, the 45 above it gets longer pillars, which can be in the way as well.
        loop {
            let cells = self.cells(&new).map_err(|(_, why)| why)?;
            let Some(place) = self.overlap(&new, &cells, block, moved)? else {
                break;
            };
            let Some(gone) = new.take(place) else { break };
            replaced.push((place, gone));
        }
        if let Some(from) = moved {
            new.take(from);
        }
        let place = new.put(block).ok_or(Cannot::Full)?;
        Ok((new, Placed { place, replaced }))
    }
}

/// Rally: the pillars of a 45 end on a 57.
fn stops_pillars(env: Environment, above: Block, below: Option<Block>) -> bool {
    env == Environment::Rally
        && above.id == RALLY_PILLAR_STOP_ID
        && below.is_some_and(|b| b.id == RALLY_FIRST_ID)
}

#[cfg(test)]
#[path = "rules_tests.rs"]
pub(super) mod tests;
