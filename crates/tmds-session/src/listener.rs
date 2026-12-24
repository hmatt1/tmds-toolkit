//! Where a sound is, for ears that are where a camera is: how far, and on which side, in the game's whole numbers
//! (`docs/formats/race-sound.md` 5). The game listens from its own camera, which is [`crate::Rig`]'s.

use tmds_core::tracks::fx;
use tmds_sim::Frame;
use tmds_sim::math::{Vec3, div, dot_wide, length};

use crate::cameras::look;

/// The camera of a picture as the ears: where it is, and what it looks at, in u.
pub fn seen_from(v: &crate::chase::View) -> Frame {
    let whole = |v: [f32; 3]| v.map(|c| (f64::from(c) * 4096.0).round() as i32);
    let ahead: [f32; 3] = std::array::from_fn(|i| v.look[i] - v.eye[i]);
    look(whole(v.eye), whole(ahead), whole(v.up))
}

/// `FX_Atan2Idx`: an angle in 65 536ths of a turn.
fn atan2_index(y: i32, x: i32) -> i32 {
    // The table's entry for a / b, which is at most 1: 129 of them, rounded.
    let small = |a: i32, b: i32| {
        let ratio = f64::from(div(a, b) >> 5) / 128.0;
        (ratio.atan() * 32768.0 / std::f64::consts::PI).round() as i32
    };
    let (ay, ax) = (y.wrapping_abs(), x.wrapping_abs());
    // From the x axis, within the first quarter.
    let first = match (ay, ax) {
        (0, _) => 0,
        (_, 0) => 0x4000,
        _ if ax == ay => 0x2000,
        _ if ax > ay => small(ay, ax),
        _ => 0x4000 - small(ax, ay),
    };
    let half = if x < 0 { 0x8000 - first } else { first };
    (if y < 0 { -half } else { half }) & 0xFFFF
}

/// A place as heard: how far it is, in whole u, and how far to the side, -127 (left) to 127.
pub(crate) fn heard_from(camera: &Frame, at: Vec3) -> (i32, i32) {
    // `WorldSounds::setListenerFromCamera` and `MTX_MultVec43`: both sums are cut, each by itself.
    let from = camera.position.map(i32::wrapping_neg);
    let part = |axis: Vec3| {
        ((dot_wide(at, axis) >> 12) as i32).wrapping_add((dot_wide(from, axis) >> 12) as i32)
    };
    let p = [part(camera.left), part(camera.up), part(camera.forward)];
    let side = fx::sin_cos_idx(atan2_index(p[2].wrapping_abs(), p[0].wrapping_neg()))
        .map_or(0, |(_, cos)| (cos * 127) >> 12);
    (length(p) >> 12, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_are_the_games() {
        for (y, x, want) in [
            (0, 5, 0),
            (5, 5, 0x2000),
            (5, 0, 0x4000),
            (5, -5, 0x6000),
            (0, -5, 0x8000),
            (-5, -5, 0xA000),
            (-5, 0, 0xC000),
            (0, 0, 0),
        ] {
            assert_eq!(atan2_index(y, x), want, "{y} {x}");
        }
        // 30 degrees, as near as steps of 1/128 allow.
        assert!((atan2_index(4096, 7094) - 5461).abs() < 60);
    }

    #[test]
    fn a_place_is_heard_on_its_side() {
        let camera = Frame {
            position: [10 << 12, 0, 0],
            ..Frame::LEVEL
        };
        let at = |x: i32, z: i32| heard_from(&camera, [x << 12, 0, z << 12]);
        assert_eq!(at(10, 7), (7, 0));
        // +x is to the left of somebody who looks towards +z.
        assert_eq!(at(20, 0), (10, -127));
        assert_eq!(at(0, 0), (10, 127));
        assert_eq!(at(10, -3), (3, 0), "behind is like in front");
    }
}
