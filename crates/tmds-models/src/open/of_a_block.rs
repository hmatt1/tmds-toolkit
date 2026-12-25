//! All looks of a block's file in the game's own form, for a copy of the game (`docs/studio/own-blocks.md` 7).

use std::sync::Arc;

use tmds_core::blocks::seen::{Beside, beside};
use tmds_core::blocks::{BlockFile, Corners, Finding, Footprint, triangles_of};
use tmds_core::game_copy::DsLooks;
use tmds_core::hzc::Hzc;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Environment, collision_file, model_file};
use tmds_render::formula::polygon_iter;
use tmds_render::math::transform_point;
use tmds_render::{RenderModel, Rgb5};

use super::nsbmd::{game_look_of, place_of};
use crate::convert::{Converter, Spec, Use};
use crate::lifted::LiftedBase;

use super::{ByName, Game, LOOK_WRITER, LookAt, Opened, OwnPictures, StandsFor, Subject};

/// One look of a block as a file of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockLook {
    pub raised: bool,
    pub far: bool,
    pub bytes: Arc<[u8]>,
    /// Which writer made it: this one, or a newer one whose work is in the block's file.
    pub writer: u32,
    /// What is different there, in sentences. **Names can be a stranger's.**
    pub said: Vec<String>,
    /// As [`super::GameLook::has_the_games_lamps`].
    pub has_the_games_lamps: bool,
    /// So many triangles and squares the DS draws, and so many corners it is sent for them: in Stadium's races these run out first.
    pub polygons: usize,
    pub corners: usize,
}

/// Why there is none, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoLook {
    pub raised: bool,
    pub far: bool,
    /// Goes on after "It can't be put into the game: ". **Names can be a stranger's.**
    pub why: String,
}

/// Makes every look that the file has: near ones, and one for the distance wherever the game has a model for that. **A ready one in the file is only taken if a newer writer made it:** what
/// this writer would make is made here, so nobody has to believe a stranger's file.
///
/// # Errors
/// [`NoLook`]: the first one that cannot be made.
pub fn block_looks(file: &BlockFile, game: &Game<'_>) -> Result<Vec<BlockLook>, NoLook> {
    let mut out = Vec::new();
    for (raised, far) in [(false, false), (false, true), (true, false), (true, true)] {
        let made = one_look(file, raised, far, game);
        out.extend(made.map_err(|why| NoLook { raised, far, why })?);
    }
    Ok(out)
}

/// `None`: the file has none there, or the game has no use for one.
fn one_look(
    file: &BlockFile,
    raised: bool,
    far: bool,
    game: &Game<'_>,
) -> Result<Option<BlockLook>, String> {
    let block = &file.block;
    let Some(look) = block.look_at(raised, far) else {
        return Ok(None);
    };
    let at = LookAt {
        environment: block.environment,
        id: block.stands_for,
        raised,
        far,
    };
    let is_only_far = far && block.part(raised).far.is_some();
    let made = game_look_of(look.bytes(), at, game, OwnPictures::default(), is_only_far);
    // Where the game has no model for the distance, it has a use for none.
    if made.as_ref().is_ok_and(|l| l.replaces.is_empty()) {
        return Ok(None);
    }
    let newer = file.ready_look(raised, far);
    let newer = newer.filter(|(w, _)| *w > LOOK_WRITER);
    let newer = newer.and_then(|(w, b)| Some((w, b, counted(b)?)));
    if let Some((writer, bytes, [polygons, corners])) = newer {
        return Ok(Some(BlockLook {
            polygons,
            corners,
            raised,
            far,
            bytes: bytes.clone(),
            writer,
            said: vec![
                "A newer version of the toolkit has made it ready, and it is taken as it is."
                    .into(),
            ],
            has_the_games_lamps: false,
        }));
    }
    let made = made?;
    Ok(Some(BlockLook {
        raised,
        far,
        bytes: made.bytes.into(),
        writer: LOOK_WRITER,
        said: made.said,
        has_the_games_lamps: made.has_the_games_lamps,
        polygons: made.polygons,
        corners: made.corners,
    }))
}

/// For which block of the game a look of a block's file is there, and from where it is seen in that file: in the same place as [`super::game_look`] has it. `None`: the game has no such
/// block, or not at this height.
pub fn look_stands_for(o: &Opened, at: LookAt, game: &Game<'_>) -> Option<StandsFor> {
    let block = Subject::Block {
        environment: at.environment,
        id: at.id,
        turn: 0,
        raised: at.raised.then_some(0),
    };
    let there = StandsFor::new(&block, game.catalog).filter(|s| !s.models.is_empty())?;
    let made_from = o.subject().or_else(|| match o.subject_by_name(game) {
        ByName::One(s) => Some(s),
        ByName::No | ByName::Several(_) => None,
    });
    let place = place_of(made_from.as_ref(), &there, game);
    Some(there.seen_from(place))
}

/// What is seen of a block against what is driven on (own-blocks.md 5.2), on the ground and raised, wherever the file has something: its own look or the game's over its own shape or the game's.
/// What the game's own block has as well is left out.
///
/// `None`: there is nothing of its own to be seen at this height, so [`tmds_core::blocks::apart`] says it. **For a block that only has a recipe** it is the game's look, lifted, as the window shows it.
///
/// # Errors
/// In words, for one height: it cannot be compared.
pub fn not_as_seen(file: &BlockFile, game: &Game<'_>) -> [Option<Result<Vec<Finding>, String>>; 2] {
    [false, true].map(|raised| {
        let look = match one_look(file, raised, false, game) {
            Err(why) => return Some(Err(format!("it can't be made ready for the game: {why}"))),
            Ok(None) if !is_lifted(file, raised) => return None,
            Ok(look) => look,
        };
        Some(at_one_height(file, raised, look.as_ref(), game))
    })
}

/// Only the recipe says how it looks, and its shape is still what came out of that.
pub fn is_lifted(file: &BlockFile, raised: bool) -> bool {
    let part = file.block.part(raised);
    let recipe = file.recipe().and_then(Result::ok);
    let has_made = |s| recipe.is_some_and(|r| r.is_understood() && r.has_made(raised, s));
    part.look.is_none() && part.shape.as_ref().is_some_and(has_made)
}

fn at_one_height(
    file: &BlockFile,
    raised: bool,
    look: Option<&BlockLook>,
    game: &Game<'_>,
) -> Result<Vec<Finding>, String> {
    let name = file.stands_for();
    let (e, catalog) = (name.environment, game.catalog);
    let piece = catalog.env(e).pieces.get(&name.id);
    let piece = piece.ok_or("the game has no such block")?;
    let ground = piece.ground_model(e);
    let above = piece.raised_models(e).into_iter().next();
    let there = if raised {
        above.or(ground)
    } else {
        ground.or(above)
    };
    let there = there.ok_or("the game has no such block")?;
    let on = Footprint::of(catalog, piece).ok_or("the game has no such block")?;
    // Raised there is nothing below it.
    let has_floor = !raised && piece.name1.is_some();
    let colours = (game.colours[e.index()], Rgb5::default());
    let path = model_file(&there).to_ascii_lowercase();
    let model = |own| in_place_of(&path, own, e, game);
    let games_shape = || -> Result<Vec<Corners>, String> {
        let bytes = (game.read)(&collision_file(&there)).ok_or("the game's block has no shape")?;
        Ok(triangles_of(
            &Hzc::parse(&bytes).map_err(|e| e.to_string())?,
        ))
    };
    let compare = |driven: &[Corners], seen: &RenderModel| -> Result<Beside, String> {
        let seen = drawn(std::slice::from_ref(seen));
        let both = beside(driven, &seen, &on, has_floor);
        both.ok_or_else(|| "its look has too many large triangles for that".into())
    };
    let seen = match look {
        Some(look) => model(Some(&look.bytes))?,
        None => {
            let recipe = file
                .recipe()
                .and_then(Result::ok)
                .ok_or("it has no recipe")?;
            let base = LiftedBase::new(name, raised, catalog, colours, game.read)?;
            base.model(&recipe, game.read)?
        }
    };
    let own = file.block.part(raised).shape.as_ref();
    let mine = match own {
        Some(shape) => compare(&triangles_of(shape.mesh()), &seen)?,
        None => compare(&games_shape()?, &seen)?,
    };
    if mine == Beside::default() {
        return Ok(Vec::new());
    }
    // Some of the game's have no shape. Then there is nothing to leave out.
    let games = games_shape().and_then(|s| compare(&s, &model(None)?)).ok();
    Ok(mine.findings(games.as_ref()))
}

/// A model of the game, or `own` in its place: where the game would read its own file it gets that.
fn in_place_of(
    path: &str,
    own: Option<&[u8]>,
    environment: Environment,
    game: &Game<'_>,
) -> Result<RenderModel, String> {
    let read = |p: &str| match own {
        Some(own) if p == path => Some(own.to_vec()),
        _ => (game.read)(p),
    };
    let spec = Spec {
        path: path.to_owned(),
        usage: Use::Model,
    };
    let colours = (game.colours[environment.index()], Rgb5::default());
    Ok(Converter::default().convert(colours, &spec, &read)?.model)
}

/// A look as the game draws it, in the block's own place.
pub(super) fn as_a_model(look: &BlockLook, game: &Game<'_>) -> Result<RenderModel, String> {
    // Any path there is: it only says which pictures are at hand.
    const ANY: &str = "graphics/tracks/sta/straightground.nsbmd";
    in_place_of(ANY, Some(&look.bytes), Environment::Stadium, game)
}

/// 16 km, raw: whatever is farther away is as good as there, and with larger numbers areas could not be worked out any more.
const FARTHEST: f32 = (1 << 26) as f32;

/// Every triangle that is drawn of these models, seen from the block's own place, as [`tmds_core::blocks::seen::beside`] takes them: raw, by the way it is seen from, and twice if it is seen from
/// both sides.
pub fn drawn(models: &[RenderModel]) -> Vec<Corners> {
    let mut out = Vec::new();
    for model in models {
        for mesh in &model.meshes {
            let Some(m) = model.materials.get(mesh.material) else {
                continue;
            };
            if m.alpha == 0 {
                continue;
            }
            for p in &mesh.primitives {
                for q in polygon_iter(p.kind, p.vertices.len()) {
                    for t in q.triangles() {
                        let t: Corners = t.map(|i| {
                            let [x, y, z, _] =
                                transform_point(p.vertices[i].position, &mesh.matrix);
                            [x, y, z]
                                .map(|v| (v * 4096.0).round().clamp(-FARTHEST, FARTHEST) as i32)
                        });
                        if m.render_front {
                            out.push(t);
                        }
                        if m.render_back {
                            out.push([t[0], t[2], t[1]]);
                        }
                    }
                }
            }
        }
    }
    out
}

/// The same for [`tmds_core::game_copy::changes`].
pub fn ds_looks(all: &[BlockLook]) -> DsLooks {
    let mut out = DsLooks::default();
    for l in all {
        out.0[usize::from(l.raised)][usize::from(l.far)] = Some(l.bytes.clone());
    }
    out
}

/// How many polygons and corners a ready file says it has. `None`: it is not whole, and the game reads such a file without looking whether it is one.
fn counted(bytes: &[u8]) -> Option<[usize; 2]> {
    let file = Nsbmd::parse(bytes).ok()?;
    let info = &file.model().ok()?.info;
    let is_whole = file.accounting().is_complete();
    is_whole.then(|| [info.num_polygon, info.num_vertex].map(usize::from))
}
