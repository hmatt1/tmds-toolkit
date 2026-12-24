//! A block of one's own (`docs/studio/own-blocks.md` 1).

use std::sync::Arc;

use super::Shape;
use crate::pieces::Environment;
use crate::rom::sha1;

/// How something looks: the `.glb` as it came. It is never looked into here.
#[derive(Clone, PartialEq, Eq)]
pub struct Look(Arc<[u8]>);

/// Not megabytes.
impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

impl Look {
    pub fn new(glb: &[u8]) -> Self {
        Self(glb.into())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn sum(&self) -> [u8; 20] {
        sha1(&self.0)
    }
}

/// A block as it stands on the ground, or raised. **What is not here is the game's.**
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Part {
    /// What is driven on.
    pub shape: Option<Shape>,
    pub look: Option<Look>,
    /// In the distance. Without it the near look is shown there, too.
    pub far: Option<Look>,
}

/// A block that wears the number of one of the game's: from that one it has its footprint, its role, its pillars and where a car is put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnBlock {
    pub environment: Environment,
    /// The number of the game's block.
    pub stands_for: u8,
    /// For both heights, where the game has only one shape ([`crate::pieces::Piece::has_one_shape`]).
    pub ground: Part,
    pub raised: Part,
}

impl OwnBlock {
    pub fn part(&self, is_raised: bool) -> &Part {
        if is_raised {
            &self.raised
        } else {
            &self.ground
        }
    }
}
