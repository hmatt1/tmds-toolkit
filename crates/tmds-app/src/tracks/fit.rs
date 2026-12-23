//! What a free camera needs that the game's never does: a sky large enough to hold the whole scene when it is seen from outside, and clip
//! planes to go with it.

use tmds_render::math;
use tmds_render::track::{RACE_FAR_CLIP, RACE_NEAR_CLIP};

use super::scene::{Bounds, corners};

/// How a frame's sky and clip planes fit its camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Extra scale of the sky on top of the game's (1 = as the game).
    pub sky: f32,
    pub near: f32,
    pub far: f32,
}

/// The sky and clip planes for a camera at `eye` seeing the scene box `world`. `sky_radius`: the horizontal
/// radius of the sky as the game scales it.
///
/// The game's sky is an ordinary model about 1150 units around the camera, depth-tested like the rest (§4.3), and its
/// far plane is at 1400. That holds everything a car can see, but a camera looking at the track from outside is
/// farther than that from the scenery on the other side, which the sky would then hide. So outside the game's own
/// camera the sky is scaled up (about the point under the camera, where it is centred, so its picture keeps its
/// direction) until the whole scene is inside it, and the far plane follows. `game`: the start camera, never
/// changed.
pub fn fit(eye: [f32; 3], world: Option<Bounds>, sky_radius: f32, game: bool) -> Fit {
    let plain = Fit {
        sky: 1.0,
        near: RACE_NEAR_CLIP,
        far: RACE_FAR_CLIP,
    };
    let Some(world) = world.filter(|_| !game && sky_radius > 1.0) else {
        return plain;
    };
    let farthest = corners(world)
        .into_iter()
        .map(|c| math::length(math::sub(c, eye)))
        .fold(0.0f32, f32::max);
    if !farthest.is_finite() {
        return plain;
    }
    // The sky is a ring of flat polygons: its walls come closer than its corners.
    let sky = (farthest / (sky_radius * SKY_WALL)).max(1.0);
    // Outside the scene's box nothing is nearer than the box, so the near plane can move out: more depth precision
    // when everything is far away.
    let outside: [f32; 3] =
        std::array::from_fn(|k| (world.0[k] - eye[k]).max(eye[k] - world.1[k]).max(0.0));
    Fit {
        sky,
        near: (math::length(outside) * 0.5).max(RACE_NEAR_CLIP),
        far: (sky_radius * sky * 1.5).max(RACE_FAR_CLIP),
    }
}

/// How close the sky's walls come, as a share of its corner radius (a square box seen from its centre, the worst
/// case: 1/√2).
const SKY_WALL: f32 = std::f32::consts::FRAC_1_SQRT_2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_holds_the_scene() {
        let world = ([-400.0, 0.0, -400.0], [1040.0, 100.0, 1040.0]);
        let radius = 1150.0;
        // The game's camera is never touched.
        let eye = [320.0, 900.0, 1400.0];
        assert_eq!(fit(eye, Some(world), radius, true).sky, 1.0);
        assert_eq!(fit(eye, None, radius, false).sky, 1.0);
        let f = fit(eye, Some(world), radius, false);
        let farthest = corners(world)
            .into_iter()
            .map(|c| math::length(math::sub(c, eye)))
            .fold(0.0f32, f32::max);
        assert!(f.sky > 1.0 && f.sky * radius * SKY_WALL >= farthest - 0.1);
        assert!(f.far > f.sky * radius);
        // Outside the box the near plane stays in front of it; inside it is the game's.
        assert!(f.near > 1.0 && f.near < 800.0);
        assert_eq!(
            fit([320.0, 5.0, 320.0], Some(world), radius, false).near,
            1.0
        );
    }
}
