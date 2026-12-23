//! The buttons held in one update (`docs/formats/physics.md` 5). They are all the simulation is steered by.

/// A set of held buttons, with the console's bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Buttons(pub u16);

impl Buttons {
    pub const NONE: Buttons = Buttons(0);
    /// A: accelerate.
    pub const ACCELERATE: Buttons = Buttons(0x001);
    /// B: brake, drive backwards; in the air, slow down.
    pub const BRAKE: Buttons = Buttons(0x002);
    pub const RIGHT: Buttons = Buttons(0x010);
    pub const LEFT: Buttons = Buttons(0x020);
    /// Does nothing itself, but can cancel [`Buttons::DOWN`].
    pub const UP: Buttons = Buttons(0x040);
    /// In the air, slows down like the brake.
    pub const DOWN: Buttons = Buttons(0x080);
    /// R: the horn, when pressed ([`crate::Events::horn`]). It changes nothing in the drive.
    pub const HORN: Buttons = Buttons(0x100);
    /// X: back to the last checkpoint.
    pub const RESPAWN: Buttons = Buttons(0x400);
    /// Y: back to the start.
    pub const RESTART: Buttons = Buttons(0x800);

    /// Everything a drive can use.
    pub const ALL: Buttons = Buttons(0xDF3);

    /// Whether these can be held in one update: nothing but [`Buttons::ALL`], and never left with right or up with down.
    /// [`Buttons::from_pad`] makes them so.
    pub fn is_possible(self) -> bool {
        let both = |a, b| self.has(a) && self.has(b);
        self.0 & !Buttons::ALL.0 == 0
            && !both(Buttons::LEFT, Buttons::RIGHT)
            && !both(Buttons::UP, Buttons::DOWN)
    }

    /// Whether any of `these` is held.
    #[inline(always)]
    pub fn has(self, these: Buttons) -> bool {
        self.0 & these.0 != 0
    }

    #[inline(always)]
    pub fn with(self, these: Buttons) -> Buttons {
        Buttons(self.0 | these.0)
    }

    #[inline(always)]
    pub fn without(self, these: Buttons) -> Buttons {
        Buttons(self.0 & !these.0)
    }

    /// Whether any of `these` is held now and none of them was in the update `before`.
    #[inline(always)]
    pub fn pressed(self, before: Buttons, these: Buttons) -> bool {
        self.has(these) && !before.has(these)
    }

    /// What the game makes of the buttons of a real pad or keyboard (`PadTouchInput::update`): of two opposite directions the
    /// one held longer counts, and two pressed at the same moment cancel. `before` is this function's result for the update
    /// before. When both were held before, which this function never leaves, both stay.
    pub fn from_pad(held: Buttons, before: Buttons) -> Buttons {
        let one_of = |held: Buttons, a: Buttons, b: Buttons| {
            if !(held.has(a) && held.has(b)) {
                return held;
            }
            match (before.has(a), before.has(b)) {
                (true, false) => held.without(b),
                (false, true) => held.without(a),
                (false, false) => held.without(a.with(b)),
                (true, true) => held,
            }
        };
        let held = one_of(held, Buttons::UP, Buttons::DOWN);
        one_of(held, Buttons::LEFT, Buttons::RIGHT)
    }
}

impl std::ops::BitOr for Buttons {
    type Output = Buttons;
    fn bitor(self, other: Buttons) -> Buttons {
        self.with(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_directions() {
        let both = Buttons::LEFT | Buttons::RIGHT | Buttons::ACCELERATE;
        assert_eq!(
            Buttons::from_pad(both, Buttons::NONE),
            Buttons::ACCELERATE,
            "pressed together"
        );
        assert_eq!(
            Buttons::from_pad(both, Buttons::LEFT),
            Buttons::LEFT | Buttons::ACCELERATE,
            "held longer"
        );
        assert_eq!(
            Buttons::from_pad(Buttons::UP | Buttons::DOWN, Buttons::UP),
            Buttons::UP,
            "up cancels down"
        );
        assert!(!both.is_possible() && Buttons::from_pad(both, Buttons::NONE).is_possible());
        assert!(!(Buttons::UP | Buttons::DOWN).is_possible() && !Buttons(0x200).is_possible());
        let x = Buttons::RESPAWN;
        assert!(x.pressed(Buttons::NONE, x) && !x.pressed(x, x));
    }
}
