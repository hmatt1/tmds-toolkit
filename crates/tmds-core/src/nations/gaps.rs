//! What is missing in a track that was made here out of one of theirs, and which block of the game comes nearest to it (`docs/studio/tmnf-import.md` 3).
//!
//! **Nothing is put in by itself.** This only says what could go on from the roads that end there.

use std::collections::VecDeque;

use super::{Kind, PLAIN_ROAD};
use crate::build::{Block, Cells, End, Fits, Layout, MAX_BLOCKS, Rules};

/// So many are kept with a track. One with more is hardly there.
pub const MAX_GAPS: usize = 500;
/// The platform that is one cell wide.
const PLATFORM: u8 = 0x73;
/// The height of a cell in u.
const ROW: f32 = 8.0;

/// A place where one of their blocks stood that has none here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// As their game calls it.
    pub name: String,
    pub kind: Kind,
    /// The cell by which their game names it. A large block took more than this one, and nobody knows here which.
    pub cell: [u8; 3],
    /// Which form of the block it was: [`crate::gbx::Placed::variant`].
    pub variant: u8,
}

impl Gap {
    /// Whether nothing stands there yet.
    pub fn is_open(&self, cells: &Cells) -> bool {
        cells.get(self.cell).is_none()
    }

    /// The blocks that could stand for it, the likeliest first.
    fn could_be(&self) -> impl Iterator<Item = u8> {
        let platform = (self.kind == Kind::OpenPlatform).then_some(PLATFORM);
        // Straight on, a corner, a T and a cross.
        platform.into_iter().chain([0x02, 0x01, 0x06, 0x03])
    }

    /// The form of plain road that its name and form speak for, if theirs has the same forms.
    fn hint(&self) -> Option<u8> {
        let is_road = self.name == "StadiumRoadDirt";
        let form = PLAIN_ROAD.iter().find(|(v, _)| *v == self.variant);
        form.filter(|_| is_road).map(|(_, id)| *id)
    }
}

/// For each of these gaps the shortest row of them that begins where a road ends and leads to it: by their places in `gaps`, itself last. Only itself where a road leads there already, and
/// empty where none could. Whether blocks go on along the whole row, only [`nearest`] with just these knows.
pub fn rows(rules: &Rules<'_>, fits: &Fits, layout: &Layout, gaps: &[Gap]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); gaps.len()];
    let Ok(cells) = rules.cells(layout) else {
        return out;
    };
    let ends = fits.ends(layout, rules);
    let mut next: VecDeque<usize> = VecDeque::new();
    for (i, gap) in gaps.iter().enumerate() {
        let is_one = gap.is_open(&cells);
        if is_one && find(rules, fits, (layout, &cells), &ends, gaps, gap).is_some() {
            out[i] = vec![i];
            next.push_back(i);
        }
    }
    while let Some(i) = next.pop_front() {
        let [x, y, z] = gaps[i].cell;
        for (k, gap) in gaps.iter().enumerate() {
            let beside = gap.cell[0].abs_diff(x) + gap.cell[2].abs_diff(z) == 1;
            let is_near = beside && gap.cell[1].abs_diff(y) <= 1;
            if is_near && out[k].is_empty() && gap.is_open(&cells) {
                let row = out[i].iter().copied().chain([k]).collect();
                out[k] = row;
                next.push_back(k);
            }
        }
    }
    out
}

/// The best block for one gap, if a road leads there now.
fn find(
    rules: &Rules<'_>,
    fits: &Fits,
    (layout, cells): (&Layout, &Cells),
    ends: &[End],
    gaps: &[Gap],
    gap: &Gap,
) -> Option<(i32, Block)> {
    let toward = |square: [i32; 2]| {
        let is_it = |g: &&Gap| {
            [g.cell[0], g.cell[2]].map(i32::from) == square && g.cell[1].abs_diff(gap.cell[1]) <= 1
        };
        gaps.iter().filter(is_it).any(|g| g.is_open(cells))
    };
    best(rules, fits, (layout, cells), ends, gap, toward)
}

/// For each of these gaps the block that goes on best from the roads around it, or `None` where none does. They are found one after the other, as if each were put down: so a row of gaps is
/// closed from its end on. `is_meant`: the others stay open, and a road may lead there.
pub fn nearest(
    rules: &Rules<'_>,
    fits: &Fits,
    layout: &Layout,
    gaps: &[Gap],
    is_meant: impl Fn(&Gap) -> bool,
) -> Vec<Option<Block>> {
    let mut out = vec![None; gaps.len()];
    let mut layout = layout.clone();
    let Ok(mut cells) = rules.cells(&layout) else {
        return out;
    };
    let mut ends = fits.ends(&layout, rules);
    let find = |layout: &Layout, cells: &Cells, ends: &[End], gap: &Gap| {
        find(rules, fits, (layout, cells), ends, gaps, gap)
    };
    let mut could: Vec<Option<(i32, Block)>> = gaps
        .iter()
        .map(|g| {
            let is_one = is_meant(g) && g.is_open(&cells);
            is_one.then(|| find(&layout, &cells, &ends, g)).flatten()
        })
        .collect();
    while layout.len() < MAX_BLOCKS {
        let all = could.iter().enumerate();
        let all = all.filter_map(|(i, c)| c.map(|(score, block)| (score, i, block)));
        // Of equal ones the first.
        let Some((_, i, block)) = all.max_by_key(|(score, i, _)| (*score, std::cmp::Reverse(*i)))
        else {
            break;
        };
        could[i] = None;
        layout.put(block);
        out[i] = Some(block);
        let Ok(now) = rules.cells(&layout) else { break };
        cells = now;
        ends = fits.ends(&layout, rules);
        // Only those beside it can go on otherwise now; and nothing stands twice in one cell.
        for (gap, could) in gaps.iter().zip(&mut could) {
            let is_near = gap.cell[0].abs_diff(block.cell[0]) <= 1
                && gap.cell[2].abs_diff(block.cell[2]) <= 1;
            if is_near && is_meant(gap) {
                let open = gap.is_open(&cells);
                *could = open.then(|| find(&layout, &cells, &ends, gap)).flatten();
            }
        }
    }
    out
}

fn best(
    rules: &Rules<'_>,
    fits: &Fits,
    (layout, cells): (&Layout, &Cells),
    ends: &[End],
    gap: &Gap,
    leads_to_a_gap: impl Fn([i32; 2]) -> bool,
) -> Option<(i32, Block)> {
    let env = layout.environment();
    let is_there = |e: &&End| {
        let [dx, dz] = e.onwards();
        let next = [i32::from(e.cell[0]) + dx, i32::from(e.cell[2]) + dz];
        next == [gap.cell[0], gap.cell[2]].map(i32::from)
            && (e.at()[1] - f32::from(gap.cell[1]) * ROW).abs() < ROW
    };
    let waiting = ends.iter().filter(is_there).count() as i32;
    if waiting == 0 {
        return None;
    }
    let mut best: Option<(i32, Block)> = None;
    for id in gap.could_be() {
        for turn in 0..4 {
            let block = Block {
                id,
                cell: gap.cell,
                turn,
                own: None,
            };
            let fits_in = rules.can_stand(env, block).is_ok()
                && matches!(rules.is_free(layout, cells, block), Ok(true));
            if !fits_in {
                continue;
            }
            let (met, open) = fits.would_meet(layout, cells, rules, block);
            if met == 0 {
                continue;
            }
            let met = met as i32;
            let to_gaps = open.iter().filter(|s| leads_to_a_gap(**s)).count() as i32;
            let nowhere = open.len() as i32 - to_gaps;
            let left = (waiting - met).max(0);
            let mut score = 8 * met + 2 * to_gaps - 4 * nowhere - 4 * left;
            score += i32::from(gap.hint() == Some(id));
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, block));
            }
        }
    }
    best
}
