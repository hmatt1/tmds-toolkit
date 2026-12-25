//! Other models in the place of the game's, at some of a track's pieces, drawn in the track's own light and order. **Whoever has made them:** a `.glb` of somebody's own
//! ([`super::my_block`]), or a model that is made here and is another one in each picture ([`Worn`]).

use std::rc::Rc;

use tmds_render::{DrawInstance, GpuModel, Material, ModelTransform, RenderModel, Renderer};

use super::my_block::Seen;
use super::order::Order;
use super::scene::{Bounds, Lamp, Motion, Plan, extend_box};
use super::stage::{Loaded, faint};

/// Something that can be drawn in the place of a model of the game.
pub trait InPlace {
    /// Its draws where the game's model would be. `gate`: that one is the start, with the lamp that is lit now.
    fn instances(
        &self,
        at: ModelTransform,
        gate: Option<(&Rc<Loaded>, Lamp)>,
    ) -> Vec<DrawInstance<'_>>;

    /// The same while the piece is only held where it would stand ([`super::stage::Stage::held`]).
    fn held(&self, at: ModelTransform) -> Vec<DrawInstance<'_>> {
        self.instances(at, None)
    }
}

impl InPlace for Seen {
    fn instances(
        &self,
        at: ModelTransform,
        gate: Option<(&Rc<Loaded>, Lamp)>,
    ) -> Vec<DrawInstance<'_>> {
        Seen::instances(self, at, gate)
    }
}

/// Who stands in the place of which of a plan's draws. **Each place has a model of its own that way:** a block can have one look for the ground and one for raised, and several blocks
/// can be there at once. If two want the same place, the first has it.
#[derive(Clone, Copy)]
pub struct Stand<'a> {
    pub who: &'a dyn InPlace,
    pub draws: &'a [usize],
}

/// A model that was made here, on the graphics card. Its materials are for one light: at another time of day it has to be made again.
pub struct OwnModel {
    gpu: GpuModel,
    /// Its materials while it is only held.
    faint: Vec<Material>,
    bounds: Option<Bounds>,
}

impl OwnModel {
    /// `model`: seen from the block's own place, as the game's are.
    ///
    /// # Errors
    /// It does not fit on the graphics card, or is no good model. In a browser the first is known only later ([`super::picture::TrackPicture::drop_failed`]).
    pub fn new(model: &RenderModel, renderer: &mut Renderer) -> Result<Self, String> {
        let gpu = renderer.upload(model).map_err(|e| e.to_string())?;
        match gpu.work().error() {
            Some(e) => Err(e),
            None => Ok(Self {
                faint: faint(gpu.materials()),
                gpu,
                bounds: tmds_models::bounds(model),
            }),
        }
    }

    /// Why the graphics card has not taken it, once that is known.
    pub fn error(&self) -> Option<String> {
        self.gpu.work().error()
    }
}

impl InPlace for OwnModel {
    /// A start has only its red lamp in it.
    fn instances(
        &self,
        at: ModelTransform,
        _: Option<(&Rc<Loaded>, Lamp)>,
    ) -> Vec<DrawInstance<'_>> {
        vec![DrawInstance::new(&self.gpu, at)]
    }

    fn held(&self, at: ModelTransform) -> Vec<DrawInstance<'_>> {
        vec![DrawInstance {
            materials: Some(&self.faint),
            ..DrawInstance::new(&self.gpu, at)
        }]
    }
}

/// Such a model, and which pieces of the track wear it.
#[derive(Clone)]
pub struct Worn {
    /// By their places in the track's placement.
    pub pieces: Rc<[usize]>,
    /// The model of the game in whose place it is, as [`tmds_models::Spec::path`] has it. A piece can have others besides, and they stay.
    pub instead_of: String,
    pub model: Rc<OwnModel>,
}

impl Worn {
    /// Which of a plan's draws are its.
    pub fn draws(&self, plan: &Plan) -> Vec<usize> {
        let all = plan.draws.iter().enumerate();
        let its = all.filter(|(_, d)| match d.order {
            Order::Piece(i) => {
                self.pieces.contains(&i) && plan.specs[d.spec].path == self.instead_of
            }
            Order::Backdrop(_) => false,
        });
        its.map(|(i, _)| i).collect()
    }

    /// Adds what it takes up there to the box around the track.
    pub fn extend(&self, world: &mut Option<Bounds>, plan: &Plan, draws: &[usize]) {
        for i in draws {
            if let (Some(b), Motion::Fixed(at)) = (self.model.bounds, &plan.draws[*i].motion) {
                extend_box(world, b, at);
            }
        }
    }

    /// Why the graphics card has not taken it, once that is known.
    pub fn error(&self) -> Option<String> {
        self.model.error()
    }
}
