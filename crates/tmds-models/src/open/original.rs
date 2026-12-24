//! The thing of the game that a file was made from, to stand beside it.

use std::collections::BTreeSet;

use tmds_core::cars::{CarLibrary, Look, SKINS};
use tmds_core::pieces::{Catalog, Environment};
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{
    Material, Mesh, ModelTransform, Primitive, PrimitiveKind, RenderModel, Rgb5, Vertex,
};

use super::objects::without_number;
use super::{Opened, Subject};
use crate::place::{fx3, turned};
use crate::things::{self, BlockLook, CarLook, Read, Thing};
use crate::write::Layer;

/// What of an open game is needed.
pub struct Game<'a> {
    pub catalog: &'a Catalog,
    pub cars: &'a CarLibrary,
    /// The race's colours in each environment ([`crate::race_colours`]).
    pub colours: &'a [RaceConfig; 3],
    pub read: Read<'a>,
}

/// What a file without our notes is, by what it is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ByName {
    /// Nothing of the game.
    No,
    One(Subject),
    /// So many blocks have this name and these materials.
    Several(usize),
}

/// More things of one name are not looked at one by one.
const MOST: usize = 16;

impl Opened {
    /// Which thing of the game it is by its names, where the notes are gone: one of its objects or shapes, and with it a material or a picture. A single word
    /// is not enough, since a stranger's town has a `Road`, too.
    pub fn subject_by_name(&self, game: &Game<'_>) -> ByName {
        let names = self.names();
        let is = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
        let nodes = self.document.nodes.iter();
        let mut seen = nodes.filter(|n| n.layer == Layer::Seen);
        let degrees = seen.find_map(|n| turned(&n.transform.rotation));
        let turn = degrees.map_or(0, |d| ((d + 45) / 90 % 4) as u8);
        let mut found = Vec::new();
        for environment in Environment::ALL {
            for (id, piece) in &game.catalog.env(environment).pieces {
                let ground = piece.ground_model(environment).map(|m| (None, m));
                let raised = piece.raised_models(environment).into_iter().enumerate();
                let all = ground.into_iter().chain(raised.map(|(i, m)| (Some(i), m)));
                let mut all = all.filter(|(_, m)| is(things::short(m)));
                if let Some((raised, _)) = all.next() {
                    found.push(Subject::Block {
                        environment,
                        id: *id,
                        turn,
                        raised,
                    });
                }
            }
            for skin in 0..SKINS {
                if is(&things::car_name(environment, skin)) {
                    found.push(Subject::Car {
                        car: environment,
                        skin,
                        look: Look::RaceNear,
                    });
                }
            }
        }
        found.truncate(MOST);
        found.retain(|s| s.original(game).is_ok_and(|t| self.shares_with(&t)));
        match found.len() {
            0 => ByName::No,
            1 => found.pop().map_or(ByName::No, ByName::One),
            n => ByName::Several(n),
        }
    }

    /// Whether a material or a picture in it is called like one of the original's.
    fn shares_with(&self, original: &Thing) -> bool {
        let own = |m: &RenderModel| -> Vec<String> {
            let materials = m.materials.iter().map(|m| &m.name);
            let all = materials.chain(m.textures.iter().map(|t| &t.name));
            let all = all.map(|n| without_number(n).to_ascii_lowercase());
            all.filter(|n| !n.is_empty()).collect()
        };
        let theirs = original.shapes.iter().flat_map(|s| own(&s.model));
        let theirs: BTreeSet<String> = theirs.collect();
        let mut all = self.document.models.iter().flat_map(own);
        all.any(|n| theirs.contains(&n))
    }
}

impl Subject {
    pub fn environment(&self) -> Environment {
        match self {
            Self::Block { environment, .. } => *environment,
            Self::Car { car, .. } => *car,
        }
    }

    /// The original, in the game's light, turned as it was saved.
    ///
    /// # Errors
    /// In words: the game has no such thing, or it cannot be read.
    pub fn original(&self, game: &Game<'_>) -> Result<Thing, String> {
        let race = Preset::Race(game.colours[self.environment().index()]);
        match self {
            Self::Block {
                environment,
                id,
                turn,
                raised,
            } => {
                let piece = game.catalog.env(*environment).pieces.get(id);
                let none = || format!("{} has no block 0x{id:02x}", environment.name());
                let piece = piece.ok_or_else(none)?;
                let (sin, cos) =
                    [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][usize::from(*turn % 4)];
                let at = ModelTransform {
                    rotation: [[cos, 0.0, -sin], [0.0, 1.0, 0.0], [sin, 0.0, cos]],
                    translation: fx3(game.catalog.model_offset(piece, *turn % 4)),
                    ..ModelTransform::default()
                };
                let look = BlockLook {
                    raised: *raised,
                    ..BlockLook::default()
                };
                things::block((*environment, *id), look, at, race, game.catalog, game.read)
            }
            Self::Car { car, skin, look } => {
                let light = match look {
                    Look::RaceNear | Look::RaceFar => race,
                    Look::Shop | Look::SkinSelect => Preset::CarViewer,
                };
                let with = CarLook::default();
                things::car((*car, *skin, *look), with, light, game.cars, game.read)
            }
        }
    }
}

/// A car of the game for the size, in the light of a race.
///
/// # Errors
/// It cannot be read.
pub fn car_for_size(environment: Environment, game: &Game<'_>) -> Result<Thing, String> {
    Subject::Car {
        car: environment,
        skin: 0,
        look: Look::RaceNear,
    }
    .original(game)
}

/// About as wide, high and long as a car, in metres, where there is no game to take one from.
const CAR: [f32; 3] = [2.0, 1.4, 4.0];

/// A plain box as large as a car, on the ground.
pub fn box_for_size() -> Thing {
    let [w, h, l] = CAR;
    let mut vertices = Vec::new();
    for axis in 0..3 {
        for side in [-1.0f32, 1.0] {
            // The two other directions, in the order that has the front outside.
            let (a, b) = if side > 0.0 {
                ((axis + 1) % 3, (axis + 2) % 3)
            } else {
                ((axis + 2) % 3, (axis + 1) % 3)
            };
            let mut normal = [0.0; 3];
            normal[axis] = side;
            for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let mut p = normal;
                (p[a], p[b]) = (u, v);
                vertices.push(Vertex {
                    position: [p[0] * w / 2.0, (p[1] + 1.0) * h / 2.0, p[2] * l / 2.0],
                    normal: Some(normal),
                    lit: true,
                    ..Vertex::default()
                });
            }
        }
    }
    let race = RaceConfig::default();
    let model = RenderModel {
        meshes: vec![Mesh {
            name: "box".into(),
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices,
            }],
            ..Mesh::default()
        }],
        materials: vec![Material {
            name: "box".into(),
            diffuse: race.track_slot.diffuse,
            ambient: race.track_slot.ambient,
            specular: Rgb5::BLACK,
            emission: Rgb5::BLACK,
            vertex_color: false,
            shininess_table: false,
            light_mask: race.track_slot.light_mask,
            ..Material::default()
        }],
        textures: Vec::new(),
    };
    Thing::of_model("box".into(), model, Preset::Race(race))
}
