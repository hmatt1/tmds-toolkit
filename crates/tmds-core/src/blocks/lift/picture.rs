//! Which picture of the game a ground is seen with. **Only the look, so nothing here is permanent.** Every one is out of the person's own game; where an environment has none,
//! it is another one's.

use super::{Ground, ONE};
use crate::pieces::Environment;

/// How a picture lies on the road.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Along {
    /// Its right side is where the car goes.
    Right,
    /// Its upper side is.
    Up,
}

/// A part of a picture, repeated all over the ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundPicture {
    /// A model of the game that has it, by name.
    pub model: &'static str,
    pub picture: &'static str,
    /// In texels: from the left, from the top, how wide and how high. The DS can repeat sizes like 32 and 64.
    pub part: [u16; 4],
    /// How large that is on the ground, in metres.
    pub metres: [u8; 2],
    pub along: Along,
    /// Every other one is upside down: half an arrow becomes a whole one, and an edge that does not fit is none.
    pub is_mirrored: bool,
}

impl GroundPicture {
    pub fn of(environment: Environment, ground: Ground) -> Self {
        use Environment::{Desert, Rally, Stadium};
        let (model, picture, part, metres, along, is_mirrored) = match (ground, environment) {
            (Ground::Road, Stadium) => (
                "Tracks/Sta/StraightGround",
                "StaRoadD",
                [0, 0, 128, 256],
                [16, 32],
                Along::Up,
                false,
            ),
            (Ground::Road, Desert) => (
                "Tracks/Des/StraightGround",
                "SpeedAsphalt",
                [32, 0, 64, 64],
                [4, 4],
                Along::Up,
                false,
            ),
            (Ground::Road, Rally) => (
                "Tracks/Ral/RoadLowStraight",
                "DirtRoad",
                [0, 0, 64, 128],
                [4, 8],
                Along::Up,
                false,
            ),
            (Ground::Grass, Stadium) => (
                "misc/stadiumGrass/stadiumGrass",
                "grass",
                [0, 0, 128, 128],
                [8, 8],
                Along::Up,
                false,
            ),
            (Ground::Grass, Desert | Rally) => (
                "Tracks/Ral/RoadLowStraight",
                "RallyGrass",
                [0, 0, 64, 64],
                [4, 4],
                Along::Up,
                false,
            ),
            // The lower half of a verge.
            (Ground::Gravel, _) => (
                "Tracks/Ral/Turbo",
                "grassBorder1",
                [0, 32, 64, 32],
                [4, 2],
                Along::Up,
                true,
            ),
            (Ground::Sand, _) => (
                "misc/desertSand/desertSand",
                "desertsand",
                [0, 0, 128, 128],
                [8, 8],
                Along::Up,
                false,
            ),
            (Ground::Boost, Stadium) => (
                "Tracks/Sta/SpeedBoostGround",
                "StaRoadTurboD",
                [0, 0, 128, 32],
                [4, 2],
                Along::Right,
                true,
            ),
            (Ground::Boost, Desert) => (
                "Tracks/Des/Turbo_Ground",
                "SpeedTurbo",
                [96, 0, 64, 64],
                [4, 4],
                Along::Up,
                false,
            ),
            (Ground::Boost, Rally) => (
                "Tracks/Ral/Turbo",
                "turbo",
                [0, 64, 64, 64],
                [4, 4],
                Along::Right,
                false,
            ),
            (Ground::EngineOff, Stadium) => (
                "Tracks/Sta/SpeedTrapAir",
                "StaRoadTrapD",
                [0, 0, 32, 64],
                [2, 4],
                Along::Up,
                false,
            ),
            (Ground::EngineOff, Desert) => (
                "Tracks/Des/FW_Ground",
                "SpeedFreeWheelin",
                [32, 0, 64, 32],
                [4, 2],
                Along::Up,
                false,
            ),
            (Ground::EngineOff, Rally) => (
                "Tracks/Ral/FWGround",
                "SpeedKill",
                [16, 32, 32, 64],
                [2, 4],
                Along::Up,
                false,
            ),
        };
        Self {
            model,
            picture,
            part,
            metres,
            along,
            is_mirrored,
        }
    }

    /// Which place of the part lies at a corner, in 1/16 texel as in [`super::ON`]. `turn`: the way the car goes, as [`super::Ready::turn`]. A field begins where the part does.
    pub fn place(&self, at: [i32; 3], turn: u8) -> [i32; 2] {
        let (x, z) = (i64::from(at[0]), i64::from(at[2]));
        let (ahead, right) = match turn % 4 {
            0 => (-z, x),
            1 => (x, z),
            2 => (z, -x),
            _ => (-x, -z),
        };
        let (u, v) = match self.along {
            Along::Right => (ahead, right),
            Along::Up => (right, -ahead),
        };
        let of = |p: i64, k: usize| {
            (p * i64::from(self.part[2 + k]) * 16 / (i64::from(self.metres[k]) * ONE)) as i32
        };
        [of(u, 0), of(v, 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_that_can_be_repeated() {
        for env in Environment::ALL {
            for ground in Ground::ALL {
                let p = GroundPicture::of(env, ground);
                assert!(p.part[2..].iter().all(|n| n.is_power_of_two() && *n >= 8));
                // A field of 4 m has a whole one, or several, or it goes on evenly in the next one.
                let of = |x: i32, z: i32, turn| p.place([x * 4096, 0, z * 4096], turn);
                assert_eq!(of(0, 0, 1), [0, 0]);
                let (one, other) = (of(4, 0, 1), of(-4, 0, 3));
                assert_eq!(one, other);
                assert_eq!(of(0, -4, 0), of(4, 0, 1));
                assert_eq!(of(0, 4, 2), of(4, 0, 1));
            }
        }
        // An arrow goes with the car: to the right on its picture, or up.
        let p = |env| GroundPicture::of(env, Ground::Boost).place([4 * 4096, 0, 0], 1);
        assert_eq!(p(Environment::Stadium), [128 * 16, 0]);
        assert_eq!(p(Environment::Desert), [0, -64 * 16]);
    }
}
