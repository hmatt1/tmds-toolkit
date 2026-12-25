//! The look of a block of the game that somebody has lifted (`docs/studio/block-editor.md` 2): the game's own model with other heights, other ground on some fields, and holes. Nothing of it is
//! kept anywhere: a block's file has the recipe, and whoever opens it has the game.

use std::cell::RefCell;

use tmds_core::blocks::lift::{
    self, Corner, Fields, GROUND_RULE, Ground, GroundPicture, Grounds, HOLE_RULE, Holes, LIFT_RULE,
    Lift, LookPiece, change_look, forms, look_pieces,
};
use tmds_core::blocks::{BlockName, Recipe};
use tmds_core::hzc::Hzc;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Catalog, collision_file, model_file};
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{
    MaterialTexture, Mesh, Primitive, PrimitiveKind, RenderModel, Rgb5, RgbaTexture, Vertex,
};

use crate::convert::{Converter, Spec, Use};
use crate::open::{
    DsModel, Game, Opening, OwnPictures, Subject, block_at, for_the_ds, open, write,
};
use crate::things::{Read, Thing, changed_block, low_path};
use crate::write::Light;

/// One form of a block of the game, ready to be lifted. Its materials are for one light: another time of day needs another one.
pub struct LiftedBase {
    name: BlockName,
    colours: (RaceConfig, Rgb5),
    /// The game's model that it is made from, as [`Spec::path`] has it.
    pub path: String,
    /// The way the road goes, as [`tmds_core::blocks::lift::Ready::turn`]: the arrows of a boost go along it. 1, if nobody has said so.
    pub turn: u8,
    is_on_the_ground: bool,
    /// A pillar of the game is below it, which stays as it is.
    has_a_pillar: bool,
    /// The simple model that is shown some cells away.
    is_far: bool,
    model: RenderModel,
    pieces: Vec<LookPiece>,
    driven: Hzc,
    /// The pictures of other grounds, as far as somebody has asked for them.
    painted: RefCell<Vec<(Ground, RgbaTexture)>>,
}

impl LiftedBase {
    /// `colours`: those of the track's light at its time of day.
    ///
    /// # Errors
    /// In words: there is no such block, or no such form of it, or it cannot be read.
    pub fn new(
        name: BlockName,
        is_raised: bool,
        catalog: &Catalog,
        colours: (RaceConfig, Rgb5),
        read: Read<'_>,
    ) -> Result<Self, String> {
        let near = Self::of(name, is_raised, false, catalog, colours, read)?;
        near.ok_or_else(|| "the block cannot be read".into())
    }

    /// The same with the block's simple model for the distance. `None`: it has none, and the near one is shown there.
    ///
    /// # Errors
    /// Those of [`LiftedBase::new`].
    pub fn for_the_distance(
        name: BlockName,
        is_raised: bool,
        catalog: &Catalog,
        colours: (RaceConfig, Rgb5),
        read: Read<'_>,
    ) -> Result<Option<Self>, String> {
        Self::of(name, is_raised, true, catalog, colours, read)
    }

    fn of(
        name: BlockName,
        is_raised: bool,
        is_far: bool,
        catalog: &Catalog,
        colours: (RaceConfig, Rgb5),
        read: Read<'_>,
    ) -> Result<Option<Self>, String> {
        let piece = catalog.env(name.environment).pieces.get(&name.id);
        let piece = piece.ok_or("the game has no such block")?;
        let [ground, raised] = forms(name.environment, piece);
        let form = if is_raised { raised } else { ground };
        let form = form.ok_or("the block has no such form")?;
        let path = match is_far {
            false => model_file(&form.model).to_ascii_lowercase(),
            true => match low_path(&form.model, read) {
                Some(path) => path,
                None => return Ok(None),
            },
        };
        let file =
            |path: &str| read(path).ok_or_else(|| format!("{path}: not in the game's files"));
        let look = Nsbmd::parse(&file(&path)?).map_err(|e| format!("{path}: {e}"))?;
        let driven = Hzc::parse(&file(&collision_file(&form.model))?);
        Ok(Some(Self {
            name,
            colours,
            is_on_the_ground: form.is_on_the_ground,
            has_a_pillar: lift::stands_on_a_pillar(piece, &form),
            is_far,
            turn: 1,
            model: converted(&path, colours, read)?,
            pieces: look_pieces(&look).map_err(|e| format!("{path}: {e}"))?,
            driven: driven.map_err(|e| e.to_string())?,
            painted: RefCell::default(),
            path,
        }))
    }

    /// The look by this recipe, seen from the block's own place, as the game's is. `read`: for the pictures of other grounds.
    ///
    /// # Errors
    /// In words: it is not a recipe for this block, or for a newer version.
    pub fn model(&self, recipe: &Recipe, read: Read<'_>) -> Result<RenderModel, String> {
        let is = |rule: Option<u32>, known: u32| rule.is_none_or(|r| r == known);
        let grounds = recipe.grounds.as_ref();
        let holes = recipe.holes.as_ref();
        if !recipe.is_understood()
            || recipe.lift_rule != LIFT_RULE
            || !is(grounds.map(|g| g.0), GROUND_RULE)
            || !is(holes.map(|h| h.0), HOLE_RULE)
        {
            return Err("a newer version of the toolkit has made this recipe".into());
        }
        let words = |e: lift::LiftError| e.to_string();
        let cells = recipe.cells;
        let lift = Lift::new(cells, &recipe.heights).map_err(words)?;
        let lift = match self.is_far {
            true => lift.for_the_distance(),
            false => lift,
        };
        let grounds = grounds.map(|(_, all)| Grounds::new(cells, all));
        let grounds = grounds.transpose().map_err(words)?;
        let holes = holes.map(|(_, all)| Holes::new(cells, all));
        let holes = holes.transpose().map_err(words)?;
        let fields = Fields {
            grounds: grounds.as_ref(),
            holes: holes.as_ref(),
        };
        let (base, driven) = (&self.pieces, &self.driven);
        let all = change_look(base, driven, &lift, fields, self.is_on_the_ground);
        let mut all = all.map_err(words)?;
        if self.has_a_pillar {
            all.extend(lift::down_to_its_pillar(&all, &lift));
        }
        let paint = |ground| self.paint(ground, read);
        model_of(&self.model, &all, self.turn, &paint)
    }

    fn paint(
        &self,
        ground: Ground,
        read: Read<'_>,
    ) -> Result<(GroundPicture, RgbaTexture), String> {
        let picture = GroundPicture::of(self.name.environment, ground);
        let known = self
            .painted
            .borrow()
            .iter()
            .find(|p| p.0 == ground)
            .cloned();
        if let Some((_, texture)) = known {
            return Ok((picture, texture));
        }
        let path = model_file(picture.model).to_ascii_lowercase();
        let texture = cut_out(&converted(&path, self.colours, read)?, &picture)
            .ok_or_else(|| format!("{path}: it has no such picture"))?;
        self.painted.borrow_mut().push((ground, texture.clone()));
        Ok((picture, texture))
    }
}

/// The look of one form by this recipe as a `.glb`, near and in the distance, with our notes: what a block's file has for it, and what [`crate::open::block_looks`] makes the DS's form of.
/// **It has the game's shape and pictures in it:** it is for the person's own computer. `turn`: as [`LiftedBase::turn`].
///
/// # Errors
/// In words: those of [`LiftedBase::model`], or it cannot be written.
pub fn look_file(
    name: BlockName,
    is_raised: bool,
    recipe: &Recipe,
    turn: u8,
    game: &Game<'_>,
) -> Result<Vec<u8>, String> {
    LiftedLook::of(name, is_raised, recipe, turn, game)?.write()
}

/// [`look_file`] in two halves that take about as long, for whoever has pictures to draw in between.
pub struct LiftedLook(Thing);

impl LiftedLook {
    /// # Errors
    /// Those of [`LiftedBase::model`].
    pub fn of(
        name: BlockName,
        is_raised: bool,
        recipe: &Recipe,
        turn: u8,
        game: &Game<'_>,
    ) -> Result<Self, String> {
        let (catalog, read) = (game.catalog, game.read);
        let config = game.colours[name.environment.index()];
        let colours = (config, Rgb5::default());
        let mut near = LiftedBase::new(name, is_raised, catalog, colours, read)?;
        let mut far = LiftedBase::for_the_distance(name, is_raised, catalog, colours, read)?;
        near.turn = turn;
        if let Some(far) = &mut far {
            far.turn = turn;
        }
        let far = far.map(|f| f.model(recipe, read)).transpose()?;
        let piece = catalog.env(name.environment).pieces.get(&name.id);
        let piece = piece.ok_or("the game has no such block")?;
        Ok(Self(changed_block(
            (name.environment, name.id),
            (&near.path, is_raised.then_some(0)),
            block_at(catalog, piece, 0),
            Preset::Race(config),
            [Some(near.model(recipe, read)?), far],
        )))
    }

    /// # Errors
    /// In words: it cannot be written.
    pub fn write(self) -> Result<Vec<u8>, String> {
        let written = self.0.write(Light::Game, self.0.first_look());
        Ok(written.map_err(|e| e.to_string())?.bytes)
    }
}

/// Triangles and squares, and the corners that are sent for them.
pub type Drawn = [usize; 2];

/// What a DS draws of a look that [`look_file`] has made, near and in the distance. `None`: the game has no simple model there, and shows the near one.
///
/// These are the numbers of [`crate::open::block_looks`]. That one also looks which pictures the environment has already, through all of its blocks, which takes thirty times as long.
///
/// # Errors
/// In words: it is not such a look.
pub fn drawn_on_the_ds(
    glb: &[u8],
    name: BlockName,
    is_raised: bool,
    game: &Game<'_>,
) -> Result<(Drawn, Option<Drawn>), String> {
    let mut alone = game.catalog.clone();
    for env in &mut alone.envs {
        let is_its = env.env == name.environment;
        env.pieces.retain(|id, _| is_its && *id == name.id);
    }
    let game = Game {
        catalog: &alone,
        ..*game
    };
    let how = Opening {
        slot: game.colours[name.environment.index()].track_slot,
        ..Opening::default()
    };
    let opened = open(glb, &how).map_err(|e| e.to_string())?;
    let subject = Subject::Block {
        environment: name.environment,
        id: name.id,
        turn: 0,
        raised: is_raised.then_some(0),
    };
    let ds = for_the_ds(&opened, &subject, &game, OwnPictures::default())?;
    let count = |m: &DsModel| write(m, &[]).map(|l| [l.polygons, l.corners]);
    let far = ds.far.as_ref().map(count).transpose()?;
    Ok((count(&ds.near)?, far))
}

fn converted(
    path: &str,
    colours: (RaceConfig, Rgb5),
    read: Read<'_>,
) -> Result<RenderModel, String> {
    let spec = Spec {
        path: path.to_owned(),
        usage: Use::Model,
    };
    Ok(Converter::default().convert(colours, &spec, read)?.model)
}

const LOST: &str = "a piece of the look belongs to nothing";

type Paint<'a> = &'a dyn Fn(Ground) -> Result<(GroundPicture, RgbaTexture), String>;

/// The model anew, of such pieces. `turn`: the way the road goes. `paint`: for a ground its picture, cut out.
///
/// # Errors
/// Those of `paint`, or a piece is of a mesh that the model does not have.
pub fn model_of(
    from: &RenderModel,
    all: &[LookPiece],
    turn: u8,
    paint: Paint<'_>,
) -> Result<RenderModel, String> {
    let (mut materials, mut textures) = (from.materials.clone(), from.textures.clone());
    let mut painted: Vec<(Ground, usize, GroundPicture)> = Vec::new();
    let mut meshes: Vec<Mesh> = from
        .meshes
        .iter()
        .map(|m| Mesh {
            material: m.material,
            billboard: m.billboard,
            ..Mesh::default()
        })
        .collect();
    for p in all {
        let has = |what: usize| p.of & what != 0;
        let vertex = |c: &Corner<{ lift::NUMBERS }>| {
            let w = |k: usize| c.with[k] as f32;
            Vertex {
                position: c.at.map(|v| v as f32 / 4096.0),
                normal: has(lift::HAS_DIRECTION)
                    .then(|| std::array::from_fn(|k| w(lift::DIRECTION + k) / 512.0)),
                lit: has(lift::IS_LIT),
                color: has(lift::HAS_COLOUR).then(|| {
                    let c = |k: usize| ((c.with[lift::COLOUR + k] + 8) / 16) as u8;
                    Rgb5::new(c(0), c(1), c(2))
                }),
                texcoord: has(lift::IS_ON_THE_PICTURE)
                    .then(|| [w(lift::ON) / 16.0, w(lift::ON + 1) / 16.0]),
            }
        };
        let mut v: Vec<Vertex> = p.corners.iter().map(vertex).collect();
        let mut mesh = p.of / 16;
        if let Some(ground) = p.ground {
            if !painted.iter().any(|q| q.0 == ground) {
                let (picture, texture) = paint(ground)?;
                let old = meshes.get(mesh).and_then(|m| materials.get(m.material));
                let mut material = old.ok_or(LOST)?.clone();
                material.texture = Some(MaterialTexture {
                    texture: textures.len(),
                    repeat_s: true,
                    repeat_t: true,
                    flip_s: false,
                    flip_t: picture.is_mirrored,
                    texgen: tmds_render::TexGen::TexCoord,
                    matrix: tmds_render::math::IDENTITY4,
                    envmap: false,
                    orig_size: [texture.width, texture.height],
                });
                textures.push(texture);
                materials.push(material);
                meshes.push(Mesh {
                    material: materials.len() - 1,
                    ..Mesh::default()
                });
                painted.push((ground, meshes.len() - 1, picture));
            }
            let found = painted.iter().find(|q| q.0 == ground);
            let (_, own, picture) = found.ok_or(LOST)?;
            mesh = *own;
            for (v, c) in v.iter_mut().zip(&p.corners) {
                v.texcoord = Some(picture.place(c.at, turn).map(|t| t as f32 / 16.0));
            }
        }
        let (kind, vertices) = match v.len() {
            4 => (PrimitiveKind::Quads, v),
            n => (
                PrimitiveKind::Triangles,
                (1..n.saturating_sub(1))
                    .flat_map(|k| [v[0], v[k], v[k + 1]])
                    .collect(),
            ),
        };
        let mesh = meshes.get_mut(mesh).ok_or(LOST)?;
        mesh.primitives.push(Primitive { kind, vertices });
    }
    Ok(RenderModel {
        meshes,
        materials,
        textures,
    })
}

/// The part of a picture that is repeated.
pub fn cut_out(model: &RenderModel, picture: &GroundPicture) -> Option<RgbaTexture> {
    let mut all = model.textures.iter();
    let whole = all.find(|t| t.name.eq_ignore_ascii_case(picture.picture))?;
    let [x, y, w, h] = picture.part.map(usize::from);
    let row = |y: usize| {
        let from = (y * whole.width as usize + x) * 4;
        whole.rgba.get(from..from + w * 4)
    };
    let rows: Option<Vec<&[u8]>> = (y..y + h).map(row).collect();
    Some(RgbaTexture {
        name: whole.name.clone(),
        width: w as u32,
        height: h as u32,
        rgba: rows?.concat(),
    })
}
