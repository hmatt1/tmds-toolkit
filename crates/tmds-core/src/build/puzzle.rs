//! Puzzles that somebody solves: the blocks that stand there, those to build with, and whether a layout is a solution (`docs/studio/more-tracks.md` 3).
//!
//! **What is left of the stock is never stored.** The game keeps a number for each block and changes it at every step; here it is counted anew from the
//! layout, so it is right after any undo, and nobody can write a wrong one into a file.

use super::{Block, Cannot, Layout, Rules};
use crate::custom::{CustomError, CustomTrack};
use crate::ghosts::TrackLayout;
use crate::pieces::Environment;
use crate::tracks::{
    CustomSource, GRID_CELLS, GRID_SIZE, Medals, PlaceOptions, Stock, TimeOfDay, Track, TrackError,
    TrackKind, TrackLibrary, TrackSource, evaluate_chunk, read, read_track_table, resolve_script,
};
use crate::vfs::Vfs;

/// A puzzle of the game: all that whoever solves it has to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Puzzle {
    /// The puzzle as it is given, `puz/easy/0`.
    pub source: TrackSource,
    pub environment: Environment,
    pub time_of_day: TimeOfDay,
    /// The blocks that stand there, in the game's order. They come first in every solution, and nobody can take them away: the start, the finish and all checkpoints
    /// are among them.
    pub given: Vec<Block>,
    /// The blocks to build with, in the order of the game's bar.
    pub stock: Vec<Stock>,
    /// Its goals, which hold for every solution.
    pub medals: Medals,
}

/// Why a layout is no solution of a puzzle, finished or not. The places are those of [`Layout::get`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotThis {
    #[error("the puzzle is in another environment")]
    Environment,
    /// The given block that belongs there is missing, or was moved or turned.
    #[error("a block of the puzzle is missing or stands elsewhere")]
    Given(usize),
    #[error("it has a block that the puzzle does not give")]
    NotInStock(u8),
    #[error("it has more blocks of one kind than the puzzle gives")]
    TooMany(u8),
    #[error("a puzzle is solved with its own blocks")]
    OnesOwn(usize),
    #[error("a block stands where none can: {why}")]
    CannotStand { place: usize, why: Cannot },
    #[error("a block stands on one that belongs to the puzzle")]
    OnGiven(usize),
    /// In the game's editor a new block takes the place of what it covers.
    #[error("two blocks stand in each other")]
    InEachOther(usize),
}

/// Why there is no track to drive on.
#[derive(Debug, thiserror::Error)]
pub enum NoSolution {
    #[error("this does not solve the puzzle: {0}")]
    NotThis(#[from] NotThis),
    #[error(transparent)]
    Custom(#[from] CustomError),
    #[error(transparent)]
    Track(#[from] TrackError),
}

impl Puzzle {
    /// What somebody begins with.
    pub fn begin(&self) -> Layout {
        let given = Layout::from_blocks(self.environment, &self.given);
        // `TrackLibrary::puzzle` has seen to that.
        given.unwrap_or_else(|| Layout::new(self.environment))
    }

    /// Whether the block in this place of a solution stood there from the beginning: nobody can pick, move, turn or delete it.
    pub fn is_given(&self, place: usize) -> bool {
        place < self.given.len()
    }

    /// Whether a block that is put there, or moved there, stays clear of those of the puzzle, as `editorGridOverlapsFixed` has it: neither it nor, if pillars go down
    /// from it, the same cells in any row below may touch a given block or its pillars. The game asks this before anything of one's own is taken away.
    ///
    /// # Errors
    /// What is wrong with the block itself.
    pub fn is_clear_of_given(&self, rules: &Rules<'_>, block: Block) -> Result<bool, Cannot> {
        let given = self.begin();
        let cells = rules.cells(&given).map_err(|(_, why)| why)?;
        rules.is_free(&given, &cells, block)
    }

    /// **Whether a layout is a solution of this puzzle, finished or not, and what is left to build with:** the stock less one's own blocks. Nothing else decides
    /// that, whoever has built it and wherever it comes from. It is one if somebody could have built it in the game.
    ///
    /// # Errors
    /// The first thing that speaks against it.
    pub fn left(&self, rules: &Rules<'_>, layout: &Layout) -> Result<Vec<Stock>, NotThis> {
        if layout.environment() != self.environment {
            return Err(NotThis::Environment);
        }
        for (place, block) in self.given.iter().enumerate() {
            if layout.get(place) != Some(*block) {
                return Err(NotThis::Given(place));
            }
        }
        let mut left = self.stock.clone();
        let given = self.begin();
        let cells = rules.cells(&given).map_err(|_| NotThis::Environment)?;
        let mut filled = vec![false; GRID_CELLS];
        for (place, block) in layout.blocks().filter(|(p, _)| !self.is_given(*p)) {
            if block.own.is_some() {
                return Err(NotThis::OnesOwn(place));
            }
            let stock = left.iter_mut().find(|s| s.id == block.id);
            let stock = stock.ok_or(NotThis::NotInStock(block.id))?;
            stock.count = (stock.count.checked_sub(1)).ok_or(NotThis::TooMany(block.id))?;
            let cannot = |why| NotThis::CannotStand { place, why };
            rules.can_stand(self.environment, block).map_err(cannot)?;
            if !rules.is_free(&given, &cells, block).map_err(cannot)? {
                return Err(NotThis::OnGiven(place));
            }
            for cell in cells_of(rules, self.environment, block).map_err(cannot)? {
                if std::mem::replace(&mut filled[cell], true) {
                    return Err(NotThis::InEachOther(place));
                }
            }
        }
        Ok(left)
    }
}

/// All cells that a block fills if nothing else is there, its pillars included.
fn cells_of(rules: &Rules<'_>, env: Environment, block: Block) -> Result<Vec<usize>, Cannot> {
    let mut alone = Layout::new(env);
    alone.put(block);
    let cells = rules.cells(&alone).map_err(|(_, why)| why)?;
    // It fills nothing beside the columns of its own shape.
    let mut columns: Vec<[u8; 2]> = rules
        .footprint(env, block)?
        .into_iter()
        .map(|[x, _, z]| [x, z])
        .collect();
    columns.sort_unstable();
    columns.dedup();
    let n = usize::from(GRID_SIZE);
    let of = |[x, z]: [u8; 2]| (0..GRID_SIZE).map(move |y| [x, y, z]);
    let all = columns.into_iter().flat_map(of);
    let all = all.filter(|cell| cells.get(*cell).is_some());
    let index = |cell: [u8; 3]| {
        let [x, y, z] = cell.map(usize::from);
        (y * n + x) * n + z
    };
    Ok(all.map(index).collect())
}

impl TrackLibrary {
    /// All puzzles of the game. One whose files cannot be read is not among them.
    pub fn puzzles(&self, vfs: &Vfs<'_>) -> Vec<Puzzle> {
        let all = TrackSource::with_track_table().into_iter();
        let all = all.filter(|t| t.kind == TrackKind::Puzzle);
        all.filter_map(|t| self.puzzle(vfs, &t).ok()).collect()
    }

    /// Reads a puzzle, by its own name or by that of a solution. Nothing is placed for it.
    ///
    /// # Errors
    /// It is no puzzle, or its files cannot be read.
    pub fn puzzle(&self, vfs: &Vfs<'_>, of: &TrackSource) -> Result<Puzzle, TrackError> {
        let name = of.name();
        let schema = |reason: &str| TrackError::Schema {
            path: name.clone(),
            at: "Track".into(),
            reason: reason.into(),
        };
        let source = of.puzzle().ok_or_else(|| schema("it is no puzzle"))?;
        let name = source.name();
        let path = resolve_script(vfs, &name).ok_or_else(|| TrackError::NotFound {
            tried: source.script_candidates().join(", "),
            name,
        })?;
        let table = read_track_table(&evaluate_chunk(&path, &read(vfs, &path)?)?, &path)?;
        let given: Vec<Block> = table
            .pieces
            .iter()
            .map(|p| Block {
                id: p.id,
                cell: p.cell,
                turn: p.rotation,
                own: None,
            })
            .collect();
        let in_order = Layout::from_blocks(table.environment, &given);
        let in_order = in_order.ok_or_else(|| schema("it has too many blocks"))?;
        Ok(Puzzle {
            source,
            environment: table.environment,
            time_of_day: table.time_of_day,
            given: in_order.blocks().map(|(_, b)| b).collect(),
            stock: self.puzzle_stock(vfs, &source)?,
            medals: self.medals(&source, &table, &|_| None),
        })
    }

    /// The track to drive on: a solution, finished or not, with the puzzle's rules (its kind is a puzzle's), goals and time of day. With nothing placed it is the puzzle
    /// itself, and has its name.
    ///
    /// # Errors
    /// It is no solution ([`Puzzle::left`]), or the game's files cannot be read.
    pub fn solution(
        &self,
        vfs: &Vfs<'_>,
        puzzle: &Puzzle,
        layout: &Layout,
        options: PlaceOptions,
    ) -> Result<Track, NoSolution> {
        puzzle.left(&Rules::new(&self.catalog), layout)?;
        if layout.len() == puzzle.given.len() {
            return Ok(self.load(vfs, &puzzle.source, options)?);
        }
        let packed = layout.to_track(1, false)?;
        let (from, time) = (CustomSource::PackedFile, Some(puzzle.time_of_day));
        let placed = CustomTrack::load(self, vfs, from, &packed, time, options)?.track;
        let print = TrackLayout::of(&placed).fingerprint();
        let source = puzzle.source.solved_by(print);
        let source = source.ok_or(NotThis::Environment)?;
        Ok(Track {
            path: source.name(),
            source,
            medals: puzzle.medals,
            ..placed
        })
    }
}

#[cfg(test)]
#[path = "puzzle_tests.rs"]
mod tests;
