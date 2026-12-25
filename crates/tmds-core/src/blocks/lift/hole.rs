//! Fields that are taken out (`docs/studio/block-editor.md` 2.5).
//!
//! **Rule 1 of the holes is permanent,** and has a number of its own, as the ground has:
//!
//! - The block is cut along each line between a hole and what is none, all the way through it, after the lines of the lift and of the ground.
//! - Then everything whose middle is in the field is taken out, at every height and whichever way it looks: road, kerb, what is under it and above it. What reaches beyond the
//!   footprint belongs to the last field.
//! - **An upright face on a line between two fields belongs to the one behind it,** on the side to which it does not look: so a box beside a hole keeps its wall towards the hole, and one
//!   in the hole goes with all of its walls. On a line is what is no further from it than 2 cm; upright is what has no area seen from above.
//! - **The rim gets no wall.** The game's own raised roads have none either, and a car that falls short by a little is lifted onto the road there; with a wall of 30 cm it
//!   crashes with full speed instead. What is seen of a rim is only look.
//! - **On the ground there are no holes:** the form that stands there stays as it was, since the game has a floor at 0.

use super::{Corner, FIELD, Ground, Grounds, LiftError, NEAR, Piece, area, div, front};

/// The rule that is written here.
pub const HOLE_RULE: u32 = 1;

/// Which fields are taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holes(Grounds);

impl Holes {
    /// `all`: by x, then by z, from the lower side on; [`super::fields`] of them.
    ///
    /// # Errors
    /// [`LiftError::Fields`].
    pub fn new(cells: [u8; 2], all: &[bool]) -> Result<Self, LiftError> {
        let all: Vec<Option<Ground>> = all.iter().map(|h| h.then_some(Ground::Road)).collect();
        Grounds::new(cells, &all).map(Self)
    }

    /// The same fields, to ask on which lines they end.
    pub(super) fn fields(&self) -> &Grounds {
        &self.0
    }

    pub(super) fn takes<const N: usize>(&self, p: &Piece<N>) -> bool {
        let flat = |c: &Corner<N>| [i64::from(c.at[0]), i64::from(c.at[2])];
        let flat: Vec<[i64; 2]> = p.corners.iter().map(flat).collect();
        if area(&flat) != 0 {
            return self.0.at(p).is_some();
        }
        let looks = front(p);
        let k = [0, 1].map(|axis| {
            let sum = flat.iter().map(|c| c[axis]).sum();
            let at = div(sum, flat.len() as i64) - self.0.begins(axis);
            let line = div(at, FIELD);
            let is_on_it = (at - line * FIELD).abs() <= NEAR;
            match looks[2 * axis].signum() {
                1 if is_on_it => line - 1,
                -1 if is_on_it => line,
                _ => at.div_euclid(FIELD),
            }
        });
        self.0.nearest(k).is_some()
    }
}

/// What has been done to the fields of a block, besides its lift.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fields<'a> {
    pub grounds: Option<&'a Grounds>,
    pub holes: Option<&'a Holes>,
}

impl<'a> Fields<'a> {
    /// As a form of the block has it.
    pub(super) fn for_form(self, is_on_the_ground: bool) -> Self {
        let holes = self.holes.filter(|h| !is_on_the_ground && !h.0.is_empty());
        Self {
            grounds: self.grounds.filter(|g| !g.is_empty()),
            holes,
        }
    }

    pub(super) fn is_empty(self) -> bool {
        self.grounds.is_none() && self.holes.is_none()
    }
}

impl<'a> From<&'a Grounds> for Fields<'a> {
    fn from(grounds: &'a Grounds) -> Self {
        Self {
            grounds: Some(grounds),
            holes: None,
        }
    }
}
