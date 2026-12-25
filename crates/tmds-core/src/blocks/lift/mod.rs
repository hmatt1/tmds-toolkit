//! The lifting rule (`docs/studio/block-editor.md` 2): a block of the game, and how high it is lifted at each point, give a new block. **What is seen and what is driven
//! on go through the same function,** so they stay together.
//!
//! **Rule 1 is permanent.** Whoever gets only the heights makes the shape anew out of their own game, and it has to be the same file to the byte: every stored drive on
//! it hangs on that. So there are only whole numbers here, everything has one fixed order, and `tests/data/lifted-*.hzc` never change. Whatever should come out
//! otherwise is rule 2, beside this one.
//!
//! Permanent are: all of this file, `block.rs` (which file of the game is the base, and in which form it stands), [`Shape::by_writer_1`], and what these are given:
//! [`isqrt_u64`], [`Hzc::parse`] with [`Hzc::surface`], and what [`forms`] and the footprint read from the catalogue (`name1`, `name2`, the names of the models, `sx` and
//! `sz`). **The look goes through this
//! file as well, so its pieces are as permanent;** what `look.rs` does with them may get better, as no drive hangs on it.

mod block;
mod ground;
mod hole;
mod join;
mod look;
mod picture;
mod ready;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use super::shape::too_many;
use super::{MAX_TRIANGLES, Shape, ShapeError};
use crate::hzc::Hzc;
use crate::tracks::fx::isqrt_u64;

pub use block::*;
pub use ground::{GROUND_RULE, Ground, Grounds, fields};
pub use hole::{Fields, HOLE_RULE, Holes};
pub use join::{Border, Join, SMALL_STEP};
pub use look::*;
pub use picture::{Along, GroundPicture};
pub use ready::{Kind, LENGTH_STEP, Ready};

/// The rule that is written here.
pub const LIFT_RULE: u32 = 1;
/// Fields along each side of a cell, 4 m each. There is one point more than fields.
pub const FIELDS: usize = 8;
/// How low a point may be, and how high, in centimetres. Above 12 m the game does not find the block under the car any more.
pub const LOWEST: i16 = -500;
pub const HIGHEST: i16 = 1100;

const ONE: i64 = 4096;
/// Half a cell: 16 m.
const HALF: i64 = 16 * ONE;
/// The size of a field.
const FIELD: i64 = 2 * HALF / FIELDS as i64;
/// The longest side of a footprint in the game, in cells.
const LONGEST: u8 = 7;
/// What is nearer to a line counts as on it: 2 cm. Otherwise there would be pieces nobody can see, or hit.
const NEAR: i64 = 82;
/// Two triangles are one square if the fourth corner is no further from their plane: 2 mm.
const FLAT: i64 = 8;
/// An edge is a foot, with which the block stands on the ground or in it, if it is no higher than 5 cm. Many are sunk into it by 25 cm.
const FOOT: i32 = 205;
/// The first field behind an end that meets a road is steep if it goes up or down by more than half a metre. Then the block is cut at its border, and what reaches beyond is
/// level with that road.
const STEEP: u16 = 50;
/// A layer of blocks, in centimetres: an end so high meets the road one level up.
const LAYER: i16 = 800;
/// The most pieces a block is cut into. A shape has fewer; and a small file of a stranger can't ask for millions.
const MOST: usize = 4 * MAX_TRIANGLES;

/// Why something cannot be lifted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LiftError {
    #[error(
        "a point is {} m high; it can be {} to {} m",
        f64::from(*.0) / 100.0,
        LOWEST / 100,
        HIGHEST / 100
    )]
    Height(i16),
    #[error("{found} heights for {} x {} cells: there have to be {}", .cells[0], .cells[1], points(*.cells))]
    Points { cells: [u8; 2], found: usize },
    #[error("{found} grounds for {} x {} cells: there have to be {}", .cells[0], .cells[1], fields(*.cells))]
    Fields { cells: [u8; 2], found: usize },
    #[error("it would have more than {MOST} pieces: lift it more evenly, or take a plainer block")]
    TooMany,
    /// Its number.
    #[error(
        "it was lifted by rule {0}, and this version only knows rule 1: a newer toolkit can make it"
    )]
    Rule(u32),
    /// Its number.
    #[error(
        "its ground was made by rule {0}, and this version only knows rule 1: a newer toolkit can make it"
    )]
    GroundRule(u32),
    /// Its number.
    #[error(
        "its holes were made by rule {0}, and this version only knows rule 1: a newer toolkit can make it"
    )]
    HoleRule(u32),
    #[error("there is nothing left of it")]
    NothingLeft,
    #[error("there is no block {0:#04x} there")]
    NoSuchBlock(u8),
    /// The game's file, and why.
    #[error("{0}: {1}")]
    File(String, String),
    #[error(transparent)]
    Shape(#[from] ShapeError),
}

/// How high a block is lifted: a point every 4 m, in whole centimetres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lift {
    /// By x and by z, in the block's own directions, not turned.
    fields: [usize; 2],
    /// Where the first point is. The block's own place is the middle of its last cell by x and of its first by z.
    from: [i64; 2],
    /// The size of a field: 4 m, and 8 m for the look in the distance.
    step: i64,
    /// By x, then by z, both from the lower side on.
    cm: Vec<i16>,
}

/// A corner: its place in 1/4096 m, and what else belongs to it (a colour, a place on the picture), which is shared out along an edge that is cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Corner<const N: usize> {
    pub at: [i32; 3],
    pub with: [i32; N],
}

/// A flat piece with its corners anticlockwise as seen from its front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece<const N: usize> {
    /// Its material or its surface: whatever it is, it stays.
    pub of: usize,
    pub corners: Vec<Corner<N>>,
    /// It was added to close a side, down to the ground.
    pub is_side: bool,
    /// The ground that its field has got.
    pub ground: Option<Ground>,
}

/// How many points a footprint of so many cells has.
pub fn points(cells: [u8; 2]) -> usize {
    cells.map(|c| usize::from(c) * FIELDS + 1).iter().product()
}

fn div(a: i64, b: i64) -> i64 {
    (2 * a + b).div_euclid(2 * b)
}

/// A line along which something is cut: how far a place is from it, by x and z.
#[derive(Clone, Copy)]
enum Line {
    /// Across the axis (0 for x, 1 for z), at this place.
    Straight(usize, i64),
    /// Through two corners of the field that begins there: up by both, or up by x and down by z.
    Slanted([i64; 2], bool, i64),
}

impl Line {
    fn from<const N: usize>(self, c: &Corner<N>) -> i64 {
        let p = [i64::from(c.at[0]), i64::from(c.at[2])];
        match self {
            Line::Straight(axis, at) => p[axis] - at,
            Line::Slanted(at, true, _) => (p[0] - at[0]) - (p[1] - at[1]),
            Line::Slanted(at, false, step) => (p[0] - at[0]) + (p[1] - at[1]) - step,
        }
    }
}

impl Lift {
    /// `cells`: the footprint by x and by z. `cm`: by x, then by z, from the lower side on; [`points`] of them.
    ///
    /// # Errors
    /// [`LiftError::Height`] and [`LiftError::Points`].
    pub fn new(cells: [u8; 2], cm: &[i16]) -> Result<Self, LiftError> {
        if cells.iter().any(|c| !(1..=LONGEST).contains(c)) || cm.len() != points(cells) {
            return Err(LiftError::Points {
                cells,
                found: cm.len(),
            });
        }
        match cm.iter().find(|h| !(LOWEST..=HIGHEST).contains(*h)) {
            Some(h) => Err(LiftError::Height(*h)),
            None => Ok(Self {
                fields: cells.map(|c| usize::from(c) * FIELDS),
                from: [HALF - 2 * HALF * i64::from(cells[0]), -HALF],
                step: FIELD,
                cm: cm.to_vec(),
            }),
        }
    }

    /// As a form of the block has it: one that stands on the ground has nothing below it, since the game has a floor there.
    fn for_form(&self, is_on_the_ground: bool) -> Self {
        if !is_on_the_ground {
            return self.clone();
        }
        Self {
            cm: self.cm.iter().map(|h| (*h).max(0)).collect(),
            ..*self
        }
    }

    /// For the look in the distance: every other point.
    pub fn for_the_distance(&self) -> Self {
        let fields = self.fields.map(|f| f / 2);
        let points = (0..=fields[0]).flat_map(|i| (0..=fields[1]).map(move |j| (2 * i, 2 * j)));
        Self {
            fields,
            step: 2 * self.step,
            cm: points.map(|(i, j)| self.point(i, j)).collect(),
            ..*self
        }
    }

    pub fn is_level(&self) -> bool {
        self.cm.iter().all(|t| *t == 0)
    }

    fn point(&self, i: usize, j: usize) -> i16 {
        self.cm[i * (self.fields[1] + 1) + j]
    }

    /// The four heights of a field: here, one on by x, one on by z, one on by both.
    fn four(&self, i: usize, j: usize) -> [i64; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| self.point(i + a, j + b).into())
    }

    /// Whether a field is no plane, and then which way it is folded: from here to the far corner, or between the two others. Along the more level way; if both are the same,
    /// so that a hill comes out the same on all four sides.
    fn fold(&self, i: usize, j: usize) -> Option<bool> {
        let [a, b, c, d] = self.four(i, j);
        let (up, across) = ((a - d).abs(), (b - c).abs());
        let is_plane = a + d == b + c;
        (!is_plane).then(|| up < across || up == across && (i + j).is_multiple_of(2))
    }

    /// In which field a place is, by one axis, and how far in. What reaches beyond the footprint belongs to the last field, and is further in than that is long, or less
    /// than 0: many blocks reach 16 cm into their neighbours. Behind an end that meets a road with a steep field it counts as on the border.
    fn field(&self, axis: usize, p: i64) -> (usize, i64) {
        let (n, p) = (self.fields[axis], p - self.from[axis]);
        let end = n as i64 * self.step;
        let p = match p {
            p if p < 0 && self.is_steep_beside(axis, 0) => 0,
            p if p > end && self.is_steep_beside(axis, n) => end,
            p => p,
        };
        let i = p.div_euclid(self.step).clamp(0, n as i64 - 1);
        (i as usize, p - i * self.step)
    }

    /// A height by one axis, `k`, and the other one.
    fn along(&self, axis: usize, k: usize, beside: usize) -> i16 {
        let (i, j) = if axis == 0 { (k, beside) } else { (beside, k) };
        self.point(i, j)
    }

    /// Whether a border (0 or the last line) is level with a road behind it, all of it at 0 or a whole layer up, and the field before it goes up or down steeply. What reaches beyond it would
    /// become a lip or a notch, up to 44 cm; a gentle slope makes 2 cm at most, and is not worth a cut. Nor is it in the distance.
    fn is_steep_beside(&self, axis: usize, border: usize) -> bool {
        let next = if border == 0 { 1 } else { border - 1 };
        let mut all = 0..=self.fields[1 - axis];
        let level = self.along(axis, border, 0);
        self.step == FIELD
            && [0, LAYER].contains(&level)
            && all.clone().all(|m| self.along(axis, border, m) == level)
            && all.any(|m| self.along(axis, next, m).abs_diff(level) > STEEP)
    }

    /// How much a place is lifted, in 1/4096 m.
    pub fn at(&self, x: i32, z: i32) -> i32 {
        let ((i, u), (j, v)) = (self.field(0, x.into()), self.field(1, z.into()));
        let step = self.step;
        let [a, b, c, d] = self.four(i, j);
        let is_inside = |p: i64| (0..=step).contains(&p);
        // Each triangle of a folded field is a plane through three of its corners. Beyond the footprint the slopes simply go on: a bend at the border would be one more line to
        // cut along, or a crack.
        let sum = match self.fold(i, j) {
            Some(_) if !is_inside(u) || !is_inside(v) => {
                let (near, far) = (a * (step - u) + b * u, c * (step - u) + d * u);
                div(near * (step - v) + far * v, step)
            }
            Some(true) if u >= v => a * step + (b - a) * u + (d - b) * v,
            Some(true) => a * step + (d - c) * u + (c - a) * v,
            Some(false) if u + v > step => d * step + (c - d) * (step - u) + (b - d) * (step - v),
            _ => a * step + (b - a) * u + (c - a) * v,
        };
        div(sum * ONE, step * 100) as i32
    }

    /// How steep it is there by x and by z, for the light: evenly from point to point, so that a round hill looks round. In 1/4096.
    fn steepness(&self, x: i32, z: i32) -> [i64; 2] {
        let ((i, u), (j, v)) = (self.field(0, x.into()), self.field(1, z.into()));
        let (u, v) = (u.clamp(0, self.step), v.clamp(0, self.step));
        let one = |axis: usize, i: usize, j: usize| {
            let (n, beside) = (self.fields[axis], self.fields[1 - axis]);
            let (k, other) = if axis == 0 { (i, j) } else { (j, i) };
            let p = |k: usize| i64::from(self.along(axis, k, other));
            // At a border that is level, the road behind it is level too.
            let is_level =
                (0..beside).all(|m| self.along(axis, k, m) == self.along(axis, k, m + 1));
            let (from, to) = (k.saturating_sub(1), (k + 1).min(n));
            match to - from {
                1 if is_level => 0,
                w => div((p(to) - p(from)) * ONE * ONE, w as i64 * self.step * 100),
            }
        };
        let step = self.step;
        [0, 1].map(|axis| {
            let of = |a, b| one(axis, i + a, j + b);
            let near = of(0, 0) * (step - u) + of(1, 0) * u;
            let far = of(0, 1) * (step - u) + of(1, 1) * u;
            div(near * (step - v) + far * v, step * step)
        })
    }

    /// The lines between the points along which it bends anywhere. They go through all of the block: cut on one side of an edge only, there would be cracks.
    fn lines(&self) -> Vec<Line> {
        let mut out = Vec::new();
        for axis in 0..2 {
            let (n, beside) = (self.fields[axis], self.fields[1 - axis]);
            let at = |k: usize| Line::Straight(axis, self.from[axis] + k as i64 * self.step);
            if self.is_steep_beside(axis, 0) {
                out.push(at(0));
            }
            for k in 1..n {
                let p = |a: usize, b: usize| i64::from(self.along(axis, a, b));
                let bends = (0..=beside).any(|m| p(k - 1, m) + p(k + 1, m) != 2 * p(k, m));
                let is_folded = (0..beside).any(|m| {
                    let fold = |a: usize| {
                        let (i, j) = if axis == 0 { (a, m) } else { (m, a) };
                        self.fold(i, j).is_some()
                    };
                    fold(k - 1) || fold(k)
                });
                if bends || is_folded {
                    out.push(at(k));
                }
            }
            if self.is_steep_beside(axis, n) {
                out.push(at(n));
            }
        }
        out
    }

    /// Cuts the pieces where the block bends, lifts every corner, and closes the sides that would show a gap to the ground. What is not cut comes back with its own corners
    /// and in its own order; two triangles of one plane that are cut are cut as one. `is_on_the_ground`: only then there is a ground to close it to.
    fn apply<const N: usize>(
        &self,
        pieces: &[Piece<N>],
        fields: Fields<'_>,
        is_on_the_ground: bool,
        unseen: i64,
    ) -> Result<Vec<Piece<N>>, LiftError> {
        self.apply_if(pieces, fields, is_on_the_ground, unseen, &|_| Ok(()))
    }

    /// The same, if `fits` finds nothing against the lifted pieces before their sides are looked for: that takes the square of their number. It has to refuse only what would be
    /// refused with sides as well.
    fn apply_if<const N: usize>(
        &self,
        pieces: &[Piece<N>],
        fields: Fields<'_>,
        is_on_the_ground: bool,
        unseen: i64,
        fits: &dyn Fn(&[Piece<N>]) -> Result<(), LiftError>,
    ) -> Result<Vec<Piece<N>>, LiftError> {
        let fields = fields.for_form(is_on_the_ground);
        if is_on_the_ground && self.cm.iter().any(|h| *h < 0) {
            let form = self.for_form(true);
            return form.apply_if(pieces, fields, true, unseen, fits);
        }
        if self.is_level() && fields.is_empty() {
            return Ok(pieces.to_vec());
        }
        let mut lines = self.lines();
        let Fields { grounds, holes } = fields;
        lines.extend(grounds.iter().flat_map(|g| g.lines()));
        lines.extend(holes.iter().flat_map(|h| h.fields().lines()));
        let mut cut = Vec::new();
        for (whole, parts) in squares(pieces) {
            let mut now = vec![whole.clone()];
            for line in &lines {
                now = now.iter().flat_map(|p| split(p, *line)).collect();
            }
            now = now
                .iter()
                .flat_map(|p| self.split_folded(p, unseen))
                .collect();
            for p in &mut now {
                p.ground = grounds.and_then(|g| g.on(p));
            }
            let is_whole = now.len() == 1;
            now.retain(|p| !holes.is_some_and(|h| h.takes(p)));
            match &now[..] {
                [one] if is_whole => cut.extend(parts.into_iter().map(|p| Piece {
                    ground: one.ground,
                    ..p.clone()
                })),
                _ => cut.extend(now),
            }
            if cut.len() > MOST {
                return Err(LiftError::TooMany);
            }
        }
        let mut lifted = cut.clone();
        for c in lifted.iter_mut().flat_map(|p| &mut p.corners) {
            c.at[1] += self.at(c.at[0], c.at[2]);
        }
        fits(&lifted)?;
        if is_on_the_ground {
            lifted.extend(self.sides(&cut));
        }
        Ok(lifted)
    }

    /// A piece inside of one field, along the field's fold.
    fn split_folded<const N: usize>(&self, piece: &Piece<N>, unseen: i64) -> Vec<Piece<N>> {
        let n = piece.corners.len() as i64;
        let middle = |k: usize| div(piece.corners.iter().map(|c| i64::from(c.at[k])).sum(), n);
        let (i, j) = (self.field(0, middle(0)).0, self.field(1, middle(2)).0);
        let [a, b, c, d] = self.four(i, j);
        let up = self.fold(i, j);
        let Some(up) = up.filter(|_| (a + d - b - c).abs() > unseen) else {
            return vec![piece.clone()];
        };
        let from = [(0, i), (1, j)].map(|(axis, k)| self.from[axis] + k as i64 * self.step);
        split(piece, Line::Slanted(from, up, self.step))
    }

    /// Down to where it stood, below each lower edge that has nothing beside it.
    fn sides<const N: usize>(&self, pieces: &[Piece<N>]) -> Vec<Piece<N>> {
        let mut out = Vec::new();
        let mut done = BTreeSet::new();
        for p in pieces {
            for (k, a) in p.corners.iter().enumerate() {
                let b = &p.corners[(k + 1) % p.corners.len()];
                let (high_a, high_b) = (self.at(a.at[0], a.at[2]), self.at(b.at[0], b.at[2]));
                let stands = a.at[1] <= FOOT && b.at[1] <= FOOT;
                // What is still in the ground shows no gap.
                let is_out = a.at[1] + high_a > 0 || b.at[1] + high_b > 0;
                if !stands || !is_out || high_a <= 0 && high_b <= 0 || is_closed(p, a, b, pieces) {
                    continue;
                }
                // The same edge of two pieces, one behind the other.
                if !done.insert((a.at, b.at)) {
                    continue;
                }
                let up = |c: &Corner<N>, by: i32| {
                    let mut c = *c;
                    c.at[1] += by;
                    c
                };
                let all = [up(b, high_b), up(a, high_a), *a, *b];
                let mut corners: Vec<Corner<N>> = Vec::new();
                for c in all {
                    if corners.last() != Some(&c) && corners.first() != Some(&c) {
                        corners.push(c);
                    }
                }
                if corners.len() > 2 {
                    out.push(Piece {
                        of: p.of,
                        corners,
                        is_side: true,
                        ground: None,
                    });
                }
            }
        }
        out
    }
}

/// Which way a piece looks, not of any length.
fn front<const N: usize>(p: &Piece<N>) -> [i64; 3] {
    let at = |k: usize| p.corners[k].at.map(i64::from);
    let mut sum = [0; 3];
    for k in 1..p.corners.len().saturating_sub(1) {
        let one = across(at(0), at(k), at(k + 1));
        for (to, by) in sum.iter_mut().zip(one) {
            *to += by;
        }
    }
    sum
}

/// Whether the block goes on at this edge of a piece: another one shares it. The back of a sign shares all of its edges and is no going on.
fn goes_on<const N: usize>(p: &Piece<N>, a: &Corner<N>, b: &Corner<N>, q: &Piece<N>) -> bool {
    let n = q.corners.len();
    let shares = (0..n).any(|k| {
        let (c, d) = (q.corners[k].at, q.corners[(k + 1) % n].at);
        (c, d) == (b.at, a.at) || (c, d) == (a.at, b.at)
    });
    if !shares || std::ptr::eq(p, q) {
        return false;
    }
    let (u, v) = (front(p), front(q));
    let (along, long) = (dot(u, v), dot(u, u).saturating_mul(dot(v, v)));
    // Back to back, or twice the same one.
    let is_same_plane = along.saturating_mul(along).saturating_mul(50) >= long.saturating_mul(49);
    !(is_same_plane && along < 0)
}

fn dot(a: [i64; 3], b: [i64; 3]) -> i128 {
    let each = (0..3).map(|k| i128::from(a[k]) * i128::from(b[k]));
    each.sum()
}

fn across(a: [i64; 3], b: [i64; 3], c: [i64; 3]) -> [i64; 3] {
    let [u, v]: [[i64; 3]; 2] = [b, c].map(|p| std::array::from_fn(|k| p[k] - a[k]));
    std::array::from_fn(|k| {
        let (l, m) = ((k + 1) % 3, (k + 2) % 3);
        // Up to 2^21 for each corner, so there is room.
        (u[l] * v[m] - u[m] * v[l]) >> 8
    })
}

/// Whether this foot of a piece is closed already. Seen from above, 10 cm beside it is something of the block that comes down to the ground as well; or something at any height,
/// and the block goes on at this edge, as a road does into its kerb. A roof above it hides no gap, and nor does an upright face that ends the block there: nothing is behind it.
fn is_closed<const N: usize>(p: &Piece<N>, a: &Corner<N>, b: &Corner<N>, all: &[Piece<N>]) -> bool {
    let flat = |c: &Corner<N>| [i64::from(c.at[0]), i64::from(c.at[2])];
    let (from, to) = (flat(a), flat(b));
    let along = [to[0] - from[0], to[1] - from[1]];
    let long = isqrt_u64((along[0] * along[0] + along[1] * along[1]) as u64);
    if i64::from(long) <= NEAR {
        return true;
    }
    // Away from the piece; for an upright one to where its front looks.
    let area = area(&p.corners.iter().map(flat).collect::<Vec<_>>());
    let sign = if area > 0 { 1 } else { -1 };
    let out = [along[1] * sign, -along[0] * sign];
    let at = [0, 1].map(|k| div(from[k] + to[k], 2) + div(out[k] * ONE / 10, long.into()));
    let is_there = |q: &Piece<N>| {
        // Most are somewhere else.
        let is_far = |k: usize| {
            let from = |c: &Corner<N>| i64::from(c.at[2 * k]) - at[k];
            q.corners.iter().all(|c| from(c) < 0) || q.corners.iter().all(|c| from(c) > 0)
        };
        if is_far(0) || is_far(1) {
            return false;
        }
        let c: Vec<[i64; 2]> = q.corners.iter().map(flat).collect();
        let sides = (0..c.len()).map(|k| turn(c[k], c[(k + 1) % c.len()], at));
        let sides: Vec<i64> = sides.collect();
        self::area(&c) != 0 && (sides.iter().all(|s| *s >= 0) || sides.iter().all(|s| *s <= 0))
    };
    let is_low = |q: &Piece<N>| q.corners.iter().any(|c| c.at[1] <= FOOT);
    let has_low = all.iter().any(|q| is_low(q) && is_there(q));
    has_low || all.iter().any(is_there) && all.iter().any(|q| goes_on(p, a, b, q))
}

fn turn(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> i64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Twice the area, by x and z.
fn area(c: &[[i64; 2]]) -> i64 {
    let each = (1..c.len().saturating_sub(1)).map(|k| turn(c[0], c[k], c[k + 1]));
    each.sum()
}

/// A piece on both sides of a line. One that it does not cross stays whole.
fn split<const N: usize>(piece: &Piece<N>, line: Line) -> Vec<Piece<N>> {
    let far: Vec<i64> = piece.corners.iter().map(|c| line.from(c)).collect();
    if far.iter().all(|f| *f >= -NEAR) || far.iter().all(|f| *f <= NEAR) {
        return vec![piece.clone()];
    }
    let mut sides = [Vec::new(), Vec::new()];
    for (k, c) in piece.corners.iter().enumerate() {
        let next = (k + 1) % far.len();
        if far[k] <= NEAR {
            sides[0].push(*c);
        }
        if far[k] >= -NEAR {
            sides[1].push(*c);
        }
        if far[k] < -NEAR && far[next] > NEAR || far[k] > NEAR && far[next] < -NEAR {
            let on = between((c, far[k]), (&piece.corners[next], far[next]), line);
            sides.iter_mut().for_each(|s| s.push(on));
        }
    }
    let parts = sides.into_iter().filter(|c| c.len() > 2);
    parts.map(|corners| Piece { corners, ..*piece }).collect()
}

/// Where an edge crosses a line. The same from both sides: two pieces that share it get the same corner.
fn between<const N: usize>(a: (&Corner<N>, i64), b: (&Corner<N>, i64), line: Line) -> Corner<N> {
    let ((a, from), (b, to)) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let (part, all) = (from.abs(), from.abs() + to.abs());
    let on =
        |a: i32, b: i32| (i64::from(a) + div((i64::from(b) - i64::from(a)) * part, all)) as i32;
    let mut at = std::array::from_fn(|k| on(a.at[k], b.at[k]));
    if let Line::Straight(axis, place) = line {
        at[2 * axis] = place as i32;
    }
    Corner {
        at,
        with: std::array::from_fn(|k| on(a.with[k], b.with[k])),
    }
}

/// The pieces, two triangles as one square where they share an edge and lie in one plane; and what each is made of.
fn squares<const N: usize>(pieces: &[Piece<N>]) -> Vec<(Piece<N>, Vec<&Piece<N>>)> {
    let mut is_left = vec![true; pieces.len()];
    let mut out = Vec::new();
    for i in 0..pieces.len() {
        if !std::mem::take(&mut is_left[i]) {
            continue;
        }
        let p = &pieces[i];
        let mut found = None;
        if p.corners.len() == 3 {
            let others = (i + 1..pieces.len()).filter(|j| is_left[*j]);
            found = others
                .into_iter()
                .find_map(|j| Some((j, square(p, &pieces[j])?)));
        }
        match found {
            Some((j, whole)) => {
                is_left[j] = false;
                out.push((whole, vec![p, &pieces[j]]));
            }
            None => out.push((p.clone(), vec![p])),
        }
    }
    out
}

fn square<const N: usize>(p: &Piece<N>, q: &Piece<N>) -> Option<Piece<N>> {
    if q.corners.len() != 3 || p.of != q.of {
        return None;
    }
    let (a, b) = (&p.corners, &q.corners);
    let edges = (0..3).flat_map(|e| (0..3).map(move |f| (e, f)));
    let (e, f) = edges
        .into_iter()
        .find(|&(e, f)| a[e] == b[(f + 1) % 3] && a[(e + 1) % 3] == b[f])?;
    let mut corners = a.clone();
    corners.insert(e + 1, b[(f + 2) % 3]);
    let at = |k: usize| corners[k % 4].at.map(i64::from);
    let front: [i64; 3] = across(
        a[0].at.map(i64::from),
        a[1].at.map(i64::from),
        a[2].at.map(i64::from),
    );
    let long = isqrt_u64(u64::try_from(dot(front, front) >> 8).ok()?);
    let away: [i64; 3] = std::array::from_fn(|k| at(e + 1)[k] - at(e)[k]);
    // In one plane, and a corner at each of the four.
    let is_flat = dot(away, front).abs() <= i128::from(FLAT) * i128::from(long) * 16;
    let is_round = (0..4).all(|k| dot(across(at(k), at(k + 1), at(k + 2)), front) > 0);
    (is_flat && is_round && long > 0 && is_even(a, &b[(f + 2) % 3], front))
        .then_some(Piece { corners, ..*p })
}

/// Whether the colours and the picture go on over the edge as they were: a square has no fold in them.
fn is_even<const N: usize>(a: &[Corner<N>], other: &Corner<N>, front: [i64; 3]) -> bool {
    let k = (0..3).max_by_key(|k| front[*k].abs()).unwrap_or(0);
    let flat = |c: &Corner<N>| [i64::from(c.at[(k + 1) % 3]), i64::from(c.at[(k + 2) % 3])];
    let ([p, q, r], o) = ([flat(&a[0]), flat(&a[1]), flat(&a[2])], flat(other));
    let all = turn(p, q, r);
    let parts = [turn(o, q, r), turn(p, o, r), turn(p, q, o)];
    all != 0
        && (0..N).all(|n| {
            let sum: i64 = (0..3).map(|k| parts[k] * i64::from(a[k].with[n])).sum();
            (sum - all * i64::from(other.with[n])).abs() <= 16 * all.abs()
        })
}

/// The triangles of a piece, all from its first corner in their order, so that it does not matter with which one it begins.
fn triangles<const N: usize>(p: &Piece<N>) -> impl Iterator<Item = [Corner<N>; 3]> + '_ {
    let n = p.corners.len();
    let first = (0..n).min_by_key(|k| p.corners[*k]).unwrap_or(0);
    let at = move |k: usize| p.corners[(first + k) % n];
    (1..n.saturating_sub(1)).map(move |k| [at(0), at(k), at(k + 1)])
}

/// Each triangle of a shape, with its surface, one more than its number.
fn pieces_of(base: &Hzc) -> Vec<Piece<0>> {
    let corner = |c: &u16| Corner {
        at: base.vertices[usize::from(*c)],
        with: [],
    };
    let of = |t: usize| usize::try_from(base.surface(t) + 1).unwrap_or(0);
    let pieces = base.triangles.iter().enumerate();
    pieces
        .map(|(t, names)| Piece {
            of: of(t),
            corners: names.iter().map(corner).collect(),
            is_side: false,
            ground: None,
        })
        .collect()
}

/// What is driven on, lifted by rule 1, as [`Shape::by_writer_1`] writes it: nothing but these three things decides what comes out. `base`: the shape as it was.
/// [`lift_block`] knows which one that is, and in which form it stands.
///
/// # Errors
/// [`LiftError::Shape`], if what comes out of it is no shape: too many triangles, for one; and [`LiftError::TooMany`].
pub fn lift_ground(base: &Hzc, lift: &Lift, is_on_the_ground: bool) -> Result<Shape, LiftError> {
    change_ground(base, lift, Fields::default(), is_on_the_ground)
}

/// The same, and with another ground on some fields, and some taken out: by rule 1 of the lifts, of the ground and of the holes.
///
/// # Errors
/// As [`lift_ground`], and [`LiftError::NothingLeft`].
pub fn change_ground(
    base: &Hzc,
    lift: &Lift,
    fields: Fields<'_>,
    is_on_the_ground: bool,
) -> Result<Shape, LiftError> {
    let fits = |lifted: &[Piece<0>]| {
        let all = lifted.iter().flat_map(triangles);
        match too_many(all.map(|t| t.map(|c| c.at))) {
            Some(n) => Err(ShapeError::TooManyTriangles(n).into()),
            None => Ok(()),
        }
    };
    let lifted = lift.apply_if(&pieces_of(base), fields, is_on_the_ground, 0, &fits)?;
    if lifted.is_empty() {
        return Err(LiftError::NothingLeft);
    }
    let (mut corners, mut all) = (Vec::new(), Vec::new());
    for p in &lifted {
        for t in triangles(p) {
            let n = corners.len() as u32;
            corners.extend(t.map(|c| c.at));
            let surface = ground::surface(p.of as i16 - 1, p.ground);
            all.push(([n, n + 1, n + 2], surface));
        }
    }
    Ok(Shape::by_writer_1(&corners, &all)?.0)
}
