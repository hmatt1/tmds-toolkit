//! The thing of the game that a file was made from, to stand beside it.

use std::collections::BTreeSet;

use tmds_core::cars::{CarLibrary, Look, SKINS};
use tmds_core::pieces::{Catalog, Environment, Piece};
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{
    Material, Mesh, ModelTransform, Primitive, PrimitiveKind, RenderModel, Rgb5, Vertex,
};

use super::objects::without_number;
use super::{Opened, Subject};
use crate::place::{fx3, turned};
use crate::things::{
    self, BlockLook, CarLook, LIT_AS_CAR, LIT_AS_NEUTRAL, LIT_AS_RACE, Read, Thing,
};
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
    /// So many blocks have the model with this name.
    Several(usize),
}

/// More things of one name are not looked at one by one.
const MOST: usize = 16;

impl Opened {
    /// Which thing of the game it is by its names, where the notes are gone: one of its objects or shapes, and with it a material or a picture. A single word
    /// is not enough, since a stranger's town has a `Road`, too.
    pub fn subject_by_name(&self, game: &Game<'_>) -> ByName {
        if self.is_a_track() {
            return ByName::No;
        }
        let names = self.names();
        let is = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
        let nodes = self.document.nodes.iter();
        let mut seen = nodes.filter(|n| n.layer == Layer::Seen);
        let degrees = seen.find_map(|n| turned(&n.transform.rotation));
        let turn = degrees.map_or(0, |d| ((d + 45) / 90 % 4) as u8);
        // Each with the model that has the name.
        let mut found: Vec<(Subject, String)> = Vec::new();
        for environment in Environment::ALL {
            for (id, piece) in &game.catalog.env(environment).pieces {
                let ground = piece.ground_model(environment).map(|m| (None, m));
                let raised = piece.raised_models(environment).into_iter().enumerate();
                let all = ground.into_iter().chain(raised.map(|(i, m)| (Some(i), m)));
                let mut all = all.filter(|(_, m)| is(things::short(m)));
                if let Some((raised, model)) = all.next() {
                    let subject = Subject::Block {
                        environment,
                        id: *id,
                        turn,
                        raised,
                    };
                    found.push((subject, model.to_ascii_lowercase()));
                }
            }
            for skin in 0..SKINS {
                let name = things::car_name(environment, skin);
                if is(&name) {
                    let subject = Subject::Car {
                        car: environment,
                        skin,
                        look: Look::RaceNear,
                    };
                    found.push((subject, name));
                }
            }
        }
        found.truncate(MOST);
        found.retain(|(s, _)| s.original(game).is_ok_and(|t| self.shares_with(&t)));
        // Several of one model are one thing that nobody can name. Several of different ones are a track, or something put together.
        let is_one_model = found.windows(2).all(|w| w[0].1 == w[1].1);
        match found.len() {
            1 => found.pop().map_or(ByName::No, |(s, _)| ByName::One(s)),
            n if n > 1 && is_one_model => ByName::Several(n),
            _ => ByName::No,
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

    /// The original in the game's light, turned as it was saved.
    ///
    /// # Errors
    /// In words: the game has no such thing, or it cannot be read.
    pub fn original(&self, game: &Game<'_>) -> Result<Thing, String> {
        let is_shown = matches!(
            self,
            Self::Car {
                look: Look::Shop | Look::SkinSelect,
                ..
            }
        );
        let light = if is_shown { LIT_AS_CAR } else { LIT_AS_RACE };
        self.thing(game, light, false)
    }

    /// The same in the light with this name in files, and with all that a file can have, for [`super::compare`].
    pub fn as_saved(&self, game: &Game<'_>, lit_as: &str) -> Option<Thing> {
        self.thing(game, lit_as, true).ok()
    }

    /// The original with the shape that cars drive on, if it has one.
    pub(super) fn with_all(&self, game: &Game<'_>) -> Result<Thing, String> {
        self.thing(game, LIT_AS_RACE, true)
    }

    fn thing(&self, game: &Game<'_>, lit_as: &str, all: bool) -> Result<Thing, String> {
        let light = match lit_as {
            LIT_AS_RACE => Preset::Race(game.colours[self.environment().index()]),
            LIT_AS_NEUTRAL => Preset::Neutral,
            LIT_AS_CAR => Preset::CarViewer,
            _ => return Err("the game has no such light".into()),
        };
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
                let at = block_at(game.catalog, piece, *turn);
                let look = |distance, collision| BlockLook {
                    raised: *raised,
                    distance,
                    collision,
                };
                let make = |look| {
                    let what = (*environment, *id);
                    things::block(what, look, at, light, game.catalog, game.read)
                };
                if !all {
                    return make(look(false, false));
                }
                // Not every block has both.
                let kinds = [(true, true), (false, true), (true, false)];
                let mut made = kinds.into_iter().map(|(d, c)| make(look(d, c)));
                made.find_map(Result::ok)
                    .map_or_else(|| make(look(false, false)), Ok)
            }
            Self::Car { car, skin, look } => {
                let with = CarLook {
                    distance: all && *look == Look::RaceNear,
                    ..CarLook::default()
                };
                things::car((*car, *skin, *look), with, light, game.cars, game.read)
            }
        }
    }
}

/// Where a block stands in a file that was saved with this turn.
pub(crate) fn block_at(catalog: &Catalog, piece: &Piece, turn: u8) -> ModelTransform {
    let quarters = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)];
    let (sin, cos) = quarters[usize::from(turn % 4)];
    ModelTransform {
        rotation: [[cos, 0.0, -sin], [0.0, 1.0, 0.0], [sin, 0.0, cos]],
        translation: fx3(catalog.model_offset(piece, turn % 4)),
        ..ModelTransform::default()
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
