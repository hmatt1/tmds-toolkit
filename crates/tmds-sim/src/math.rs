//! The console's arithmetic (`docs/formats/physics.md` 2): fx32 numbers (`1.0 = 4096`), with the rounding of each operation.
//!
//! Everything wraps, as on the console, and nothing can fail: a division by zero gives what the DS's divider gives. Two
//! formulas that are equal on paper are not equal here, so the callers keep the game's order of operations.

use tmds_core::tracks::Mtx43;
use tmds_core::tracks::fx;

/// An fx32 number as a plain one: `raw / 4096`. For showing; nothing in the simulation uses it.
pub use tmds_core::tracks::fx::to_f64;

/// A speed (fx32 u/s) as the game's speedometer shows it: whole km/h, cut off (`Speedometer::update`).
pub fn kmh(speed: i32) -> i32 {
    mul(speed, 14746) >> 12
}

/// Three fx32 numbers: x, y, z.
pub type Vec3 = [i32; 3];

/// 1.0.
pub const ONE: i32 = 0x1000;
/// The length of one step in seconds (0.0166).
pub const STEP_TIME: i32 = 0x44;

/// `a × b`, rounded to nearest, halves up.
#[inline(always)]
pub fn mul(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64 + 0x800) >> 12) as i32
}

/// The divider with a 64-bit numerator and a 32-bit denominator, cut toward 0. Dividing by zero gives 1 with the sign opposite
/// to the numerator's (physics.md 2.4).
#[inline(always)]
pub fn quotient(numerator: i64, denominator: i32) -> i64 {
    match denominator {
        0 if numerator < 0 => 1,
        0 => -1,
        d => numerator.wrapping_div(d as i64),
    }
}

/// `a / b`, rounded. 0 when `b` is 0: both where the game asks first and where it does not.
#[inline(always)]
pub fn div(a: i32, b: i32) -> i32 {
    (quotient((a as i64) << 32, b).wrapping_add(0x80000) >> 20) as i32
}

/// `1.0 / b` with 32 more fraction bits, not rounded. For [`mul_wide`].
#[inline(always)]
pub fn inverse_wide(b: i32) -> i64 {
    quotient((ONE as i64) << 32, b)
}

/// `v` times a number with 32 more fraction bits, rounded.
#[inline(always)]
pub fn mul_wide(v: i32, wide: i64) -> i32 {
    (wide.wrapping_mul(v as i64).wrapping_add(1 << 31) >> 32) as i32
}

#[inline(always)]
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[0].wrapping_add(b[0]),
        a[1].wrapping_add(b[1]),
        a[2].wrapping_add(b[2]),
    ]
}

#[inline(always)]
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[0].wrapping_sub(b[0]),
        a[1].wrapping_sub(b[1]),
        a[2].wrapping_sub(b[2]),
    ]
}

#[inline(always)]
pub fn neg(a: Vec3) -> Vec3 {
    a.map(i32::wrapping_neg)
}

/// Each component times `k`, each rounded.
#[inline(always)]
pub fn scale(a: Vec3, k: i32) -> Vec3 {
    [mul(a[0], k), mul(a[1], k), mul(a[2], k)]
}

/// The sum of the three products in 64 bits, not cut.
#[inline(always)]
pub fn dot_wide(a: Vec3, b: Vec3) -> i64 {
    (a[0] as i64 * b[0] as i64)
        .wrapping_add(a[1] as i64 * b[1] as i64)
        .wrapping_add(a[2] as i64 * b[2] as i64)
}

/// The dot product, rounded.
#[inline(always)]
pub fn dot(a: Vec3, b: Vec3) -> i32 {
    (dot_wide(a, b).wrapping_add(0x800) >> 12) as i32
}

/// The cross product, each component rounded.
#[inline(always)]
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    let part = |i: usize, j: usize| {
        ((a[i] as i64 * b[j] as i64)
            .wrapping_sub(a[j] as i64 * b[i] as i64)
            .wrapping_add(0x800)
            >> 12) as i32
    };
    [part(1, 2), part(2, 0), part(0, 1)]
}

/// The length of a vector, rounded.
#[inline]
pub fn length(v: Vec3) -> i32 {
    let square = dot_wide(v, v).wrapping_shl(2) as u64;
    (square.isqrt() as i32).wrapping_add(1) >> 1
}

/// The vector with length 1.0. (0, 0, 1.0) for the zero vector.
#[inline]
pub fn unit(v: Vec3) -> Vec3 {
    // Not `v == [0; 3]`: the compiler for graphics cards cannot compare arrays (docs/studio/gpu-experiment.md).
    if v[0] | v[1] | v[2] == 0 {
        return [0, 0, ONE];
    }
    let square = dot_wide(v, v);
    // The divider's 64-bit mode; only a square that wraps to 0 divides by zero.
    let inverse = if square == 0 {
        -1
    } else {
        (1i64 << 56).wrapping_div(square)
    };
    let factor = inverse.wrapping_mul((square.wrapping_shl(2) as u64).isqrt() as i64);
    v.map(|c| (factor.wrapping_mul(c as i64).wrapping_add(1 << 44) >> 45) as i32)
}

/// `v` without its part along the unit vector `n`; `v` itself when `n` is zero.
#[inline]
pub fn without_part_along(v: Vec3, n: Vec3) -> Vec3 {
    if n[0] | n[1] | n[2] == 0 {
        v
    } else {
        sub(v, scale(n, dot(n, v)))
    }
}

/// Where a car is and which way it faces: the rows of the game's matrix. Positions are in u (1 u = 1 m).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Frame {
    /// Towards the car's left.
    pub left: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub position: Vec3,
}

impl Frame {
    pub const LEVEL: Frame = Frame {
        left: [ONE, 0, 0],
        up: [0, ONE, 0],
        forward: [0, 0, ONE],
        position: [0; 3],
    };

    /// A direction in the car's axes, in the world's. **Cut**, not rounded.
    #[inline(always)]
    pub fn turn(&self, v: Vec3) -> Vec3 {
        let column = |c: usize| {
            ((v[0] as i64 * self.left[c] as i64)
                .wrapping_add(v[1] as i64 * self.up[c] as i64)
                .wrapping_add(v[2] as i64 * self.forward[c] as i64)
                >> 12) as i32
        };
        [column(0), column(1), column(2)]
    }

    /// A point of the car, in the world.
    #[inline(always)]
    pub fn place(&self, v: Vec3) -> Vec3 {
        add(self.turn(v), self.position)
    }

    /// The same directions, turned by `turn` (its position is not used).
    #[inline]
    pub fn turned_by(&self, turn: &Frame) -> Frame {
        Frame {
            left: turn.turn(self.left),
            up: turn.turn(self.up),
            forward: turn.turn(self.forward),
            position: self.position,
        }
    }

    /// The matrix that undoes this one. A matrix that cannot be undone gives itself: the game's function then writes nothing
    /// over the copy it works on.
    #[inline]
    pub fn undone(&self) -> Frame {
        Mtx43::from(*self).inverse().map_or(*self, Frame::from)
    }

    /// A turn by `angle` (radians) about `axis`.
    #[inline]
    pub fn turn_about(axis: Vec3, angle: i32) -> Frame {
        // Fails only for the most negative angle, where the game would read outside its table. No step makes one.
        let (sin, cos) = fx::sin_cos_folded(angle).unwrap_or((0, ONE));
        Frame::from(Mtx43::rot_axis(axis, sin, cos))
    }
}

impl From<Mtx43> for Frame {
    #[inline(always)]
    fn from(m: Mtx43) -> Self {
        let [left, up, forward, position] = m.m;
        Frame {
            left,
            up,
            forward,
            position,
        }
    }
}

impl From<Frame> for Mtx43 {
    #[inline(always)]
    fn from(f: Frame) -> Self {
        Mtx43 {
            m: [f.left, f.up, f.forward, f.position],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reproducible numbers of every size.
    fn numbers(count: usize) -> impl Iterator<Item = i32> {
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        (0..count).map(move |i| {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            let v = (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as i32;
            v >> (i % 28)
        })
    }

    #[test]
    fn the_functions_shared_with_tmds_core_agree() {
        let v: Vec<i32> = numbers(6000).collect();
        for c in v.as_chunks::<6>().0 {
            let (a, b) = ([c[0], c[1], c[2]], [c[3], c[4], c[5]]);
            assert_eq!(mul(a[0], b[0]), fx::mul(a[0], b[0]));
            assert_eq!(div(a[0], b[0]), fx::div(a[0], b[0]).unwrap_or(0));
            assert_eq!(cross(a, b), fx::cross(a, b));
            assert_eq!(length(a), fx::mag(a));
            if let Some(n) = fx::normalize(a) {
                assert_eq!(unit(a), n, "{a:?}");
            }
        }
    }

    #[test]
    fn halves_round_up_and_zero_divides() {
        assert_eq!((mul(-0x800, 1), mul(0x800, 1)), (0, 1));
        assert_eq!((div(5, 0), div(-5, 0), div(0, 0)), (0, 0, 0));
        assert_eq!((quotient(5, 0), quotient(-5, 0)), (-1, 1));
        assert_eq!(quotient(i64::MIN, -1), i64::MIN);
        assert_eq!(mul_wide(3 << 12, inverse_wide(2 << 12)), 3 << 11);
        assert_eq!(unit([0; 3]), [0, 0, ONE]);
        // A square that wraps to 0 divides by zero in the 64-bit mode; no panic.
        let _ = unit([i32::MIN, 0, 0]);
    }

    #[test]
    fn frames_turn_and_place() {
        let quarter = Frame::turn_about([0, ONE, 0], 0x1922);
        let f = Frame {
            position: [5, 6, 7],
            ..Frame::LEVEL.turned_by(&quarter)
        };
        let p = f.place([0, 0, ONE]);
        assert!((p[0] - 5 - ONE).abs() < 16 && p[1] == 6, "{p:?}");
        let back = f.undone().place(p);
        assert!(back[2] > ONE - 16 && back[0].abs() < 16, "{back:?}");
        assert_eq!(Frame::default().undone(), Frame::default());
    }
}
