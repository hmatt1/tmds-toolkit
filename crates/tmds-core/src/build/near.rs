//! Places where many blocks are close together. The game keeps five blocks near the car and has no room for a sixth (`docs/formats/collision.md` 3.4),
//! so a drive can end there. Most of its own tracks have places where that is possible, and nobody ever meets it there: what is worth a word to
//! somebody who builds is only a place that is fuller than those ([`WORTH_A_WORD`]).

use super::layout::Layout;
use super::rules::Cells;
use crate::tracks::GRID_SIZE;

/// So many different blocks around one cell are worth a word. Ten of the game's 123 tracks have a place like that, and the one where random drives
/// often end so is among them (`tests/build_corpus.rs`).
pub const WORTH_A_WORD: usize = 11;

/// The place with the most blocks around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crowd {
    /// The cell in which the car would be.
    pub cell: [u8; 3],
    /// The blocks that are near it, by their places in the layout.
    pub places: Vec<usize>,
}

/// The cells that the game looks at around the car's (`raceTrackIsPieceNear`): one to each side, but from 0 to 2 at the edge.
fn window(c: u8) -> std::ops::RangeInclusive<u8> {
    let from = c.saturating_sub(1);
    from..=(from + 2).min(GRID_SIZE - 1)
}

fn near(cells: &Cells, [x, y, z]: [u8; 3]) -> Vec<usize> {
    let mut all = Vec::new();
    for x in window(x) {
        for y in window(y) {
            for z in window(z) {
                all.extend(cells.get([x, y, z]));
            }
        }
    }
    all.sort_unstable();
    all.dedup();
    all
}

/// Where the most blocks are near a car that is in a block's cell or just above it. `None` for a track without blocks.
pub fn fullest(layout: &Layout, cells: &Cells) -> Option<Crowd> {
    let mut found: Option<Crowd> = None;
    if layout.is_empty() {
        return None;
    }
    for x in 0..GRID_SIZE {
        for y in 0..GRID_SIZE {
            for z in 0..GRID_SIZE {
                let has = |y: u8| cells.get([x, y, z]).is_some();
                if !has(y) && (y == 0 || !has(y - 1)) {
                    continue;
                }
                let places = near(cells, [x, y, z]);
                if found.as_ref().is_none_or(|f| places.len() > f.places.len()) {
                    let cell = [x, y, z];
                    found = Some(Crowd { cell, places });
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_the_games() {
        assert_eq!(window(0), 0..=2);
        assert_eq!(window(1), 0..=2);
        assert_eq!(window(7), 6..=8);
        assert_eq!(window(19), 18..=19);
    }
}
