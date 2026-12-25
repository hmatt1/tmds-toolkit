//! Another ground for single fields: grass, a boost (`docs/studio/block-editor.md` 2.4).
//!
//! **Rule 1 of the ground is permanent,** as the lifting rule is, and has a number of its own: whoever gets only the recipe has to come to the same file, to the byte. Permanent
//! is all of this file, and that a side which closes a gap keeps the ground of its edge.
//!
//! - A field is 4 x 4 m, seen from above. What reaches beyond the footprint belongs to the last one.
//! - The block is cut along each line on which the ground changes anywhere, all the way through it: else there would be cracks.
//! - In a field everything that looks up and is flatter than 60 degrees gets its ground, at any height: road, kerb, what lies above a tunnel. The game has hardly any face near 60
//!   degrees, and many between 40 and 55.
//! - **The order:** cut, decide the ground, close the sides, lift. So a field that is lifted to a steep wall is still ground, and a side has the surface that its edge had before.
//! - A loop stays a loop: the game holds the car to it by its surface.

use super::{Corner, FIELD, FIELDS, HALF, LONGEST, LiftError, Line, Piece, div, dot, front};
use crate::hzc::SurfaceType;

/// The rule that is written here.
pub const GROUND_RULE: u32 = 1;

/// What a field can be. Dirt, wood and stone drive like a road, so they are only looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ground {
    Road,
    Grass,
    Gravel,
    Sand,
    /// Full throttle and more, as long as one wheel is on it, whichever way the car goes.
    Boost,
    /// The game's *speed trap*: once a wheel has touched it the engine is off, **until the next boost, or the next checkpoint that was not passed yet.** It is no brake.
    EngineOff,
}

impl Ground {
    pub const ALL: [Self; 6] = [
        Self::Road,
        Self::Grass,
        Self::Gravel,
        Self::Sand,
        Self::Boost,
        Self::EngineOff,
    ];

    pub fn surface(self) -> i16 {
        let surface = match self {
            Self::Road => SurfaceType::Tarmac,
            Self::Grass => SurfaceType::Grass,
            Self::Gravel => SurfaceType::Gravel,
            Self::Sand => SurfaceType::Sand,
            Self::Boost => SurfaceType::SpeedBoost,
            Self::EngineOff => SurfaceType::SpeedTrap,
        };
        surface as i16
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Road => "road",
            Self::Grass => "grass",
            Self::Gravel => "gravel",
            Self::Sand => "sand",
            Self::Boost => "boost",
            Self::EngineOff => "engine-off",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.name() == s)
    }
}

/// A ground for each field, or what is there already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grounds {
    fields: [usize; 2],
    from: [i64; 2],
    all: Vec<Option<Ground>>,
}

/// How many fields a footprint of so many cells has.
pub fn fields(cells: [u8; 2]) -> usize {
    cells.map(|c| usize::from(c) * FIELDS).iter().product()
}

impl Grounds {
    /// `all`: by x, then by z, from the lower side on, as the heights; [`fields`] of them.
    ///
    /// # Errors
    /// [`LiftError::Fields`].
    pub fn new(cells: [u8; 2], all: &[Option<Ground>]) -> Result<Self, LiftError> {
        if cells.iter().any(|c| !(1..=LONGEST).contains(c)) || all.len() != fields(cells) {
            return Err(LiftError::Fields {
                cells,
                found: all.len(),
            });
        }
        Ok(Self {
            fields: cells.map(|c| usize::from(c) * FIELDS),
            from: [HALF - 2 * HALF * i64::from(cells[0]), -HALF],
            all: all.to_vec(),
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.all.iter().all(Option::is_none)
    }

    /// Where the first field begins by an axis.
    pub(super) fn begins(&self, axis: usize) -> i64 {
        self.from[axis]
    }

    /// By the numbers of the fields; what is beyond the first or the last belongs to that one.
    pub(super) fn nearest(&self, k: [i64; 2]) -> Option<Ground> {
        let k = |axis: usize| k[axis].clamp(0, self.fields[axis] as i64 - 1) as usize;
        self.field(k(0), k(1))
    }

    fn field(&self, i: usize, j: usize) -> Option<Ground> {
        self.all[i * self.fields[1] + j]
    }

    /// The lines on which it changes.
    pub(super) fn lines(&self) -> Vec<Line> {
        let mut out = Vec::new();
        for axis in 0..2 {
            let of = |k: usize, m: usize| {
                let (i, j) = if axis == 0 { (k, m) } else { (m, k) };
                self.field(i, j)
            };
            for k in 1..self.fields[axis] {
                if (0..self.fields[1 - axis]).any(|m| of(k - 1, m) != of(k, m)) {
                    out.push(Line::Straight(axis, self.from[axis] + k as i64 * FIELD));
                }
            }
        }
        out
    }

    /// What a piece gets that was cut along those lines, before it is lifted.
    pub(super) fn on<const N: usize>(&self, p: &Piece<N>) -> Option<Ground> {
        let looks = front(p);
        let up = i128::from(looks[1]);
        // The cosine of 60 degrees is a half.
        if up <= 0 || 4 * up * up < dot(looks, looks) {
            return None;
        }
        self.at(p)
    }

    /// What stands at the field in which the middle of a piece is, seen from above.
    pub(super) fn at<const N: usize>(&self, p: &Piece<N>) -> Option<Ground> {
        let n = p.corners.len() as i64;
        let [i, j] = [0, 1].map(|axis| {
            let of = |c: &Corner<N>| i64::from(c.at[2 * axis]);
            let middle = div(p.corners.iter().map(of).sum(), n);
            let k = (middle - self.from[axis]).div_euclid(FIELD);
            k.clamp(0, self.fields[axis] as i64 - 1) as usize
        });
        self.field(i, j)
    }
}

/// The surface of a triangle that had `before`.
pub(super) fn surface(before: i16, ground: Option<Ground>) -> i16 {
    const LOOPS: [i16; 2] = [SurfaceType::LoopDeLoop as i16, SurfaceType::HalfLoop as i16];
    match ground {
        Some(ground) if !LOOPS.contains(&before) => ground.surface(),
        _ => before,
    }
}
