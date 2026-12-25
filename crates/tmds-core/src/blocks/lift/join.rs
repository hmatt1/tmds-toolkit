//! How the end of a lifted block meets what is beside it (`docs/studio/block-editor.md` 3). **Only words for the person:** nothing here changes a shape, so nothing of it is
//! permanent.

use std::fmt;

use super::{FIELDS, Lift};

/// So high a step may be, in centimetres: each car gets up it at every speed that was tried. At 40 Stadium's stops dead (`tmds-sim/tests/trial_corpus.rs`).
pub const SMALL_STEP: i32 = 30;
/// A layer of blocks.
const LAYER: i32 = 800;

/// A border of a block, in its own directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Border {
    LessX,
    MoreX,
    LessZ,
    MoreZ,
}

impl Border {
    /// Where a car leaves a block, by the way it goes ([`super::Ready::turn`]).
    pub fn ahead(turn: u8) -> Self {
        match turn % 4 {
            0 => Self::LessZ,
            1 => Self::MoreX,
            2 => Self::MoreZ,
            _ => Self::LessX,
        }
    }

    /// And where it comes in.
    pub fn behind(turn: u8) -> Self {
        Self::ahead(turn.wrapping_add(2))
    }
}

impl Lift {
    /// The heights along one cell of a border, in centimetres, from less x or less z on. `None`: there are not so many cells.
    pub fn border(&self, border: Border, cell: usize) -> Option<[i16; FIELDS + 1]> {
        let axis = usize::from(matches!(border, Border::LessZ | Border::MoreZ));
        let is_far = matches!(border, Border::MoreX | Border::MoreZ);
        let k = if is_far { self.fields[axis] } else { 0 };
        let first = cell.checked_mul(FIELDS)?;
        (first + FIELDS <= self.fields[1 - axis])
            .then(|| std::array::from_fn(|m| self.along(axis, k, first + m)))
    }
}

/// How two ends meet, seen from the first one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Join {
    /// So many layers higher or lower the other block has to stand for that.
    pub layers: i32,
    /// How far this one is above the other somewhere, in centimetres, and how far below it. 0 and 0: they meet.
    pub above: i32,
    pub below: i32,
}

impl Join {
    /// `theirs`: the heights of the other one at the same places, all 0 for a block of the game with a level road there.
    pub fn of(ours: &[i16; FIELDS + 1], theirs: &[i16; FIELDS + 1]) -> Self {
        let apart = |k: usize| i32::from(ours[k]) - i32::from(theirs[k]);
        let layers = (2 * apart(FIELDS / 2) + LAYER).div_euclid(2 * LAYER);
        let all = (0..=FIELDS).map(|k| apart(k) - layers * LAYER);
        let (low, high) = all.fold((0, 0), |(low, high), a| (low.min(a), high.max(a)));
        Self {
            layers,
            above: high,
            below: -low,
        }
    }

    pub fn meets(self) -> bool {
        self.above == 0 && self.below == 0
    }

    /// Nobody is stopped by it, in either direction.
    pub fn is_small(self) -> bool {
        self.above.max(self.below) <= SMALL_STEP
    }
}

/// For the person, behind *This end*: "is 2.0 m higher than the road there: from there a car hits it".
impl fmt::Display for Join {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = |cm: i32| format!("{}.{} m", (cm + 5) / 100, (cm + 5) % 100 / 10);
        let on = match self.layers {
            0 => "the road there".to_owned(),
            1 => "the road one level up".into(),
            -1 => "the road one level down".into(),
            n => format!(
                "the road {} levels {}",
                n.abs(),
                if n > 0 { "up" } else { "down" }
            ),
        };
        if self.meets() {
            return write!(f, "meets {on}");
        }
        if self.is_small() {
            let cm = self.above.max(self.below);
            return write!(f, "is up to {cm} cm off {on}: a car drives over that");
        }
        // What is higher here is a wall for whoever comes from there, and the other way round.
        let is_wall = |cm: i32| cm > SMALL_STEP;
        match (is_wall(self.above), is_wall(self.below)) {
            (true, false) => write!(
                f,
                "is {} higher than {on}: from there a car hits it",
                m(self.above)
            ),
            (false, _) => write!(
                f,
                "is {} lower than {on}: from here a car hits that",
                m(self.below)
            ),
            _ => write!(
                f,
                "is up to {} higher and up to {} lower than {on}: a car hits it from both sides",
                m(self.above),
                m(self.below)
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, points};
    use super::*;

    #[test]
    fn what_is_said() {
        const LEVEL: [i16; FIELDS + 1] = [0; FIELDS + 1];
        let says = |ours, theirs| Join::of(&ours, &theirs).to_string();
        assert_eq!(says(LEVEL, LEVEL), "meets the road there");
        assert_eq!(says([800; 9], LEVEL), "meets the road one level up");
        assert_eq!(says([200; 9], [200; 9]), "meets the road there");
        assert_eq!(
            says([30; 9], LEVEL),
            "is up to 30 cm off the road there: a car drives over that"
        );
        assert_eq!(
            says([200; 9], LEVEL),
            "is 2.0 m higher than the road there: from there a car hits it"
        );
        assert_eq!(
            says(LEVEL, [31; 9]),
            "is 0.3 m lower than the road there: from here a car hits that"
        );
        assert_eq!(
            says([750; 9], LEVEL),
            "is 0.5 m lower than the road one level up: from here a car hits that"
        );
        // A bank that goes on: the other way round it does not fit.
        let bank: [i16; 9] = std::array::from_fn(|k| 25 * k as i16);
        let turned: [i16; 9] = std::array::from_fn(|k| 25 * (8 - k as i16));
        assert_eq!(says(bank, bank), "meets the road there");
        assert_eq!(
            says(bank, turned),
            "is up to 2.0 m higher and up to 2.0 m lower than the road there: a car hits it from both sides"
        );
    }

    #[test]
    fn where_the_ends_are() {
        // Higher by x and by z, so that each border is another one.
        let cells = [1, 2];
        let cm: Vec<i16> = (0..points(cells))
            .map(|n| (n / 17 * 100 + n % 17) as i16)
            .collect();
        let lift = Lift::new(cells, &cm).unwrap();
        let of = |b, cell| lift.border(b, cell).map(|h| (h[0], h[8]));
        assert_eq!(of(Border::LessX, 0), Some((0, 8)));
        assert_eq!(of(Border::MoreX, 1), Some((808, 816)));
        assert_eq!(of(Border::LessZ, 0), Some((0, 800)));
        assert_eq!(of(Border::MoreZ, 0), Some((16, 816)));
        assert_eq!([of(Border::MoreX, 2), of(Border::LessZ, 1)], [None, None]);
        // A ramp is high at its end: there it is shut again, one point before it is not.
        for turn in 0..4 {
            let ramp = Lift::new([1, 1], &Kind::Ramp.usual(turn).heights([1, 1])).unwrap();
            for b in [Border::ahead(turn), Border::behind(turn)] {
                assert_eq!(ramp.border(b, 0), Some([0; 9]));
            }
        }
    }
}
