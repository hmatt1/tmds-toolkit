//! The ready shapes of the tool *Shape*: a hill with one click (`docs/studio/block-editor.md` 1.3).
//!
//! **Nothing of this is permanent.** A recipe has only the heights that came out of it, so a shape can get better at any time, and no drive hangs on it. Nor does the recipe
//! say which one it was: [`Ready::find`] sees that from the heights.

use super::{FIELDS, HIGHEST, LOWEST, points};

/// Lengths go in steps of two fields, so that there is a point in the middle. In metres.
pub const LENGTH_STEP: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Flat,
    /// Round.
    Hill,
    /// Evenly up, and down again within the last field: a car flies off its end.
    Ramp,
    /// Evenly up to an edge, and evenly down: a slope to land on.
    Jump,
    /// One hill after the other, all along the block.
    Waves,
    /// Up, level on top, down.
    Table,
    /// One side goes up. Level at both ends.
    Bank,
    /// Down, level, and up again. Only one level up: on the ground it stays level.
    Dip,
}

impl Kind {
    /// In the order in which they are offered.
    pub const ALL: [Self; 8] = [
        Self::Hill,
        Self::Ramp,
        Self::Jump,
        Self::Waves,
        Self::Table,
        Self::Bank,
        Self::Dip,
        Self::Flat,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Hill => "hill",
            Self::Ramp => "ramp",
            Self::Jump => "jump",
            Self::Waves => "waves",
            Self::Table => "table",
            Self::Bank => "bank",
            Self::Dip => "dip",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == s)
    }

    /// What a first click makes. **On the plain straight of each environment each car gets over it at all three speeds of the trial, and its body never touches the road**
    /// (`tmds-sim/tests/trial_corpus.rs`). `turn`: the way the car goes.
    pub fn usual(self, turn: u8) -> Ready {
        let (height, length) = match self {
            Self::Flat => (0, 32),
            Self::Hill | Self::Ramp | Self::Table | Self::Dip => (100, 32),
            Self::Jump | Self::Bank => (150, 32),
            Self::Waves => (50, 16),
        };
        Ready {
            kind: self,
            height,
            length,
            turn,
        }
    }

    /// The highest it can be, and the deepest for a dip, in centimetres.
    pub fn most(self) -> i16 {
        match self {
            Self::Flat => 0,
            Self::Dip => -LOWEST,
            _ => HIGHEST,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ready {
    pub kind: Kind,
    /// How high, or how deep for a dip, in centimetres. A ramp of 1 m becomes 98 cm, so that it is straight.
    pub height: i16,
    /// How long, in metres; of waves each one. It stands in the middle of the block.
    pub length: u8,
    /// The way a car goes over it, in quarters: towards less z, more x, more z, less x. The turn with which the block stands for the trial car
    /// (`tmds_sim::trial::Place::turn`). A bank goes up on the right.
    pub turn: u8,
}

/// `high * part / all`, to the nearest.
fn share(high: i32, part: i32, all: i32) -> i32 {
    (2 * high * part + all) / (2 * all)
}

/// The same with a round foot and a round top.
fn smooth(high: i32, k: i32, n: i32) -> i32 {
    share(high, k * k * (3 * n - 2 * k), n * n * n)
}

impl Ready {
    /// The heights of the points, as [`super::Lift::new`] takes them. What it can't be becomes the nearest that it can: a length that is no step or longer than the block,
    /// for one.
    pub fn heights(&self, cells: [u8; 2]) -> Vec<i16> {
        let n = cells.map(|c| i32::from(c) * FIELDS as i32);
        // How far along and how far to the right.
        let place = |i: i32, j: i32| match self.turn % 4 {
            0 => (n[1] - j, i),
            1 => (i, j),
            2 => (j, n[0] - i),
            _ => (n[0] - i, n[1] - j),
        };
        let axis = if self.turn.is_multiple_of(2) { 1 } else { 0 };
        let (all, wide) = (n[axis], n[1 - axis]);
        let long = (i32::from(self.length) / i32::from(LENGTH_STEP) * 2).clamp(2, all);
        let high = i32::from(self.height.clamp(0, self.kind.most()));
        // Waves fill the block.
        let whole = match self.kind {
            Kind::Waves => all / long * long,
            _ => long,
        };
        let from = (all - whole) / 2;
        // The slopes of a table, a bank and a dip.
        let slope = (3 * long / 8).max(1);
        // Straight slopes rise by a whole number of centimetres from point to point. Rounded one by one, each point would be a bend, and four times as many polygons.
        let even = |k: i32, steps: i32| {
            let most = i32::from(self.kind.most()) / steps;
            let least = i32::from(high > 0);
            k * share(high, 1, steps).clamp(least, most.max(least))
        };
        let one = |(k, right): (i32, i32)| {
            let k = k - from;
            if k <= 0 || k >= whole {
                return 0;
            }
            let k = k % long;
            // From the nearer end.
            let near = k.min(long - k);
            match self.kind {
                Kind::Flat => 0,
                Kind::Hill | Kind::Waves => smooth(high, 2 * near, long),
                Kind::Ramp => even(k, long - 1),
                Kind::Jump => even(near, long / 2),
                Kind::Table => even(near.min(slope), slope),
                Kind::Bank => share(smooth(high, near.min(slope), slope), right, wide),
                Kind::Dip => -smooth(high, near.min(slope), slope),
            }
        };
        let all = (0..=n[0]).flat_map(|i| (0..=n[1]).map(move |j| (i, j)));
        all.map(|(i, j)| one(place(i, j)) as i16).collect()
    }

    /// Which ready shape these heights are, if any: so the sliders for height and length are right again when somebody comes back to a block. `turn`: the one to say where it
    /// makes no difference.
    pub fn find(cells: [u8; 2], heights: &[i16], turn: u8) -> Option<Self> {
        Self::find_after(cells, heights, turn, &|h| h)
    }

    /// The same for whoever does something more to the heights of a shape, such as holding an end down where another road comes in.
    pub fn find_after(
        cells: [u8; 2],
        heights: &[i16],
        turn: u8,
        more: &dyn Fn(Vec<i16>) -> Vec<i16>,
    ) -> Option<Self> {
        if heights.len() != points(cells) {
            return None;
        }
        let high = heights.iter().map(|h| h.unsigned_abs()).max()?;
        let height = i16::try_from(high).ok()?;
        if height == 0 {
            return Some(Kind::Flat.usual(turn));
        }
        // The usual length first: where two shapes are the same, that one is meant.
        let lengths = |kind: Kind| {
            let most = cells.into_iter().max().unwrap_or(1) * 32;
            let steps = (1..=most / LENGTH_STEP).rev().map(|n| n * LENGTH_STEP);
            std::iter::once(kind.usual(0).length).chain(steps)
        };
        let all = Kind::ALL.into_iter().flat_map(|kind| {
            lengths(kind).flat_map(move |length| {
                (turn..turn + 4).map(move |turn| Self {
                    kind,
                    height,
                    length,
                    turn: turn % 4,
                })
            })
        });
        all.into_iter().find(|r| more(r.heights(cells)) == heights)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Lift;
    use super::*;

    const ONE: [u8; 2] = [1, 1];

    /// By how far along the car is, in the middle of the road.
    fn along(kind: Kind, height: i16, length: u8) -> Vec<i16> {
        let ready = Ready {
            kind,
            height,
            length,
            turn: 1,
        };
        let all = ready.heights(ONE);
        (0..=FIELDS).map(|i| all[i * (FIELDS + 1) + 4]).collect()
    }

    #[test]
    fn how_they_go() {
        let is = |kind, height, length, all: [i16; 9]| {
            assert_eq!(along(kind, height, length), all, "{kind:?} {length}");
        };
        is(Kind::Hill, 100, 32, [0, 16, 50, 84, 100, 84, 50, 16, 0]);
        is(Kind::Hill, 100, 16, [0, 0, 0, 50, 100, 50, 0, 0, 0]);
        is(Kind::Ramp, 70, 32, [0, 10, 20, 30, 40, 50, 60, 70, 0]);
        is(Kind::Ramp, 90, 16, [0, 0, 0, 30, 60, 90, 0, 0, 0]);
        is(Kind::Jump, 100, 32, [0, 25, 50, 75, 100, 75, 50, 25, 0]);
        is(Kind::Waves, 50, 16, [0, 25, 50, 25, 0, 25, 50, 25, 0]);
        is(Kind::Waves, 50, 24, [0, 0, 13, 37, 50, 37, 13, 0, 0]);
        is(Kind::Table, 90, 32, [0, 30, 60, 90, 90, 90, 60, 30, 0]);
        is(
            Kind::Dip,
            100,
            32,
            [0, -26, -74, -100, -100, -100, -74, -26, 0],
        );
        // In the middle of the road a bank is half as high.
        is(Kind::Bank, 100, 32, [0, 13, 37, 50, 50, 50, 37, 13, 0]);
        is(Kind::Flat, 100, 32, [0; 9]);
        // Straight, and as near to what was asked as that goes.
        is(Kind::Ramp, 100, 32, [0, 14, 28, 42, 56, 70, 84, 98, 0]);
        is(Kind::Jump, 150, 32, [0, 38, 76, 114, 152, 114, 76, 38, 0]);
        is(
            Kind::Table,
            1100,
            32,
            [0, 366, 732, 1098, 1098, 1098, 732, 366, 0],
        );
        is(Kind::Ramp, 1, 32, [0, 1, 2, 3, 4, 5, 6, 7, 0]);
    }

    /// Where a ramp is highest, and the side on which a bank goes up: to the right of the car.
    #[test]
    fn which_way() {
        let highest = |kind: Kind, turn: u8| {
            let all = kind.usual(turn).heights(ONE);
            let top = all.iter().max().unwrap();
            let at = (0..81).filter(|n| all[*n] == *top).map(|n| [n / 9, n % 9]);
            at.collect::<Vec<_>>()
        };
        let row = |f: &dyn Fn(usize) -> [usize; 2]| (0..9).map(f).collect::<Vec<_>>();
        assert_eq!(highest(Kind::Ramp, 0), row(&|m| [m, 1]));
        assert_eq!(highest(Kind::Ramp, 1), row(&|m| [7, m]));
        assert_eq!(highest(Kind::Ramp, 2), row(&|m| [m, 7]));
        assert_eq!(highest(Kind::Ramp, 3), row(&|m| [1, m]));
        assert_eq!(highest(Kind::Bank, 0), [[8, 3], [8, 4], [8, 5]]);
        assert_eq!(highest(Kind::Bank, 1), [[3, 8], [4, 8], [5, 8]]);
        assert_eq!(highest(Kind::Bank, 2), [[0, 3], [0, 4], [0, 5]]);
        assert_eq!(highest(Kind::Bank, 3), [[3, 0], [4, 0], [5, 0]]);
    }

    /// Every one can be lifted, is level at both ends, and is known again.
    #[test]
    fn all_of_them() {
        for cells in [[1, 1], [2, 1], [1, 3], [7, 7]] {
            for kind in Kind::ALL {
                for (height, length) in [(50, 8), (100, 16), (100, 32), (2000, 200), (-5, 0)] {
                    for turn in 0..4 {
                        let ready = Ready {
                            kind,
                            height,
                            length,
                            turn,
                        };
                        let heights = ready.heights(cells);
                        assert!(Lift::new(cells, &heights).is_ok());
                        let along = usize::from(turn % 2 == 0);
                        let n = cells.map(|c| usize::from(c) * FIELDS);
                        for (at, h) in heights.iter().enumerate() {
                            let place = [at / (n[1] + 1), at % (n[1] + 1)];
                            assert!(*h == 0 || (1..n[along]).contains(&place[along]));
                        }
                        let found = Ready::find(cells, &heights, turn).expect("one of them");
                        assert_eq!(found.heights(cells), heights);
                    }
                }
                let usual = kind.usual(1);
                let found = Ready::find(cells, &usual.heights(cells), 1).unwrap();
                assert_eq!((found.kind, found.length), (kind, usual.length));
                assert!((found.height - usual.height).abs() <= 2 && found.turn == 1);
                assert_eq!(Kind::parse(kind.name()), Some(kind));
            }
        }
        let mut pulled = Kind::Hill.usual(1).heights(ONE);
        pulled[40] += 1;
        assert_eq!(Ready::find(ONE, &pulled, 1), None);
        assert_eq!(Ready::find(ONE, &[0; 4], 1), None);
    }
}
