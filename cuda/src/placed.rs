//! What all cars of an environment share, as the kernels find it: one block in the GPU's memory (`image.rs`).

use std::mem::offset_of;
use std::sync::Arc;

use tmds_py::episode::{Car, Given};
use tmds_py::kit::Kit;
use tmds_py::tree::Tree;
use tmds_py::way::Way;
use tmds_sim_gpu::{Buttons, World};

pub struct Placed {
    pub world: World,
    pub kit: Kit,
    pub way: Way,
    pub tree: Tree,
    pub first: Car,
    pub lead: Vec<Buttons>,
}

/// As `tmds_py::episode::LAYOUT`.
pub const LAYOUT: [usize; 8] = [
    // Kernels from another source than the module's are noticed by this one.
    tmds_py::SOURCE as usize,
    size_of::<Placed>(),
    offset_of!(Placed, world),
    offset_of!(Placed, kit),
    offset_of!(Placed, way),
    offset_of!(Placed, tree),
    offset_of!(Placed, first),
    offset_of!(Placed, lead),
];

impl Placed {
    /// Copies of everything, also of what the world's `Arc`s share.
    #[allow(dead_code)]
    pub fn new(given: Given<'_>) -> Self {
        let world = given.world;
        Self {
            world: World {
                track: Arc::new((*world.track).clone()),
                car: Arc::new((*world.car).clone()),
                rules: world.rules,
            },
            kit: given.kit.clone(),
            way: given.way.clone(),
            tree: given.tree.clone(),
            first: *given.first,
            lead: given.lead.to_vec(),
        }
    }

    #[allow(dead_code)]
    pub fn given(&self) -> Given<'_> {
        Given {
            world: &self.world,
            kit: &self.kit,
            way: &self.way,
            tree: &self.tree,
            first: &self.first,
            lead: &self.lead,
        }
    }
}
