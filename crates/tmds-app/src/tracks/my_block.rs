//! A block of somebody's own on the track: theirs is drawn wherever it stands, in the track's own light. It is a `.glb` out of Blender (`docs/studio/model-import.md` 13), or a whole
//! `.tmdsblock` (`docs/studio/own-blocks.md` 8). **With another look alone** the track stays the game's, and with it what cars drive on, medals, ghosts and times.
//!
//! **Which pieces wear it, the placed track says** (`Track::wearing` and `Placement::own_part`, own-blocks.md 2): nothing here decides that.
//!
//! The line above the picture and its buttons are in `my_block_ui.rs`: nothing here knows of a window.
//!
//! How it is drawn belongs to the picture. So a film has it as the window does, and it stays when the track is placed anew, as with another picture
//! of the balloon.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use tmds_core::blocks::{BlockFile, BlockName, Look, OwnBlock, Part, Recipe};
use tmds_core::pieces::{Catalog, model_file};
use tmds_core::tracks::{PlacedPiece, Placement, Track, TrackLibrary};
use tmds_models::lifted::LiftedBase;
use tmds_models::open::{Opened, Opening, StandsFor, Subject, box_of, onto, placed};
use tmds_models::{Spec, Use, with_lamps};
use tmds_render::presets::{RaceConfig, is_lamp_material};
use tmds_render::{DrawInstance, GpuModel, Material, ModelTransform, RenderModel, Renderer};

use super::order::Order;
use super::scene::{Bounds, Converter, Lamp, Motion, Plan, extend_box};
use super::stage::Loaded;
use crate::cars::draw::Read;

/// A `.glb` that is to be shown on the track, as its page has it.
pub struct ChangedBlock {
    pub bytes: Vec<u8>,
    pub opened: Rc<Opened>,
    pub subject: Subject,
    /// Somebody wants all colours as they are in the file, or has painted these materials.
    pub leaves_colours: bool,
    pub painted: BTreeSet<String>,
}

/// It on the graphics card, in one light, seen from the block's own place.
struct Held {
    light: RaceConfig,
    models: Vec<GpuModel>,
    /// For those with lamps: with the red one lit, the amber one, the green one.
    lamps: Vec<Option<[Vec<Material>; 3]>>,
    /// How the red lamp of the start has been moved. `None`: somebody has taken it away.
    red_lamp: Option<ModelTransform>,
    /// Of all of its models together.
    pieces: usize,
    bounds: Option<Bounds>,
}

/// The lamps that the file lacks, out of the game's block: a saved one only has the red one. They go where that has gone.
#[derive(Clone)]
struct GamesLamps {
    of: Rc<Loaded>,
    materials: Rc<[Vec<Material>; 3]>,
}

/// What a look is made of.
#[derive(Clone)]
pub enum Source {
    Glb(Rc<ChangedBlock>, StandsFor),
    /// The game's own, lifted as somebody has done it in the block editor. The file has no look then.
    Lifted {
        name: BlockName,
        is_raised: bool,
        recipe: Rc<Recipe>,
        /// The way its road goes, for the arrows of a boost.
        turn: u8,
        library: Arc<TrackLibrary>,
    },
}

/// How the block looks at one height.
#[derive(Clone)]
pub struct Seen {
    from: Source,
    held: Option<Rc<Held>>,
    games_lamps: Option<GamesLamps>,
}

/// The block that is shown in place of the game's. A copy for a film shares what is on the graphics card.
#[derive(Clone)]
pub struct MyBlock {
    /// What the track wears.
    pub block: Arc<OwnBlock>,
    /// On the ground, and raised where the game has another one for that. `None`: one sees the game's.
    seen: [Option<Seen>; 2],
    /// The file it is out of. `None`: only a `.glb`, which has no name of its own.
    pub file: Option<Rc<BlockFile>>,
    /// Else the game's is, for the moment.
    pub is_shown: bool,
    pub road_has_moved: bool,
    /// In one of them.
    pub triangles: usize,
    /// Why it cannot be shown. Then the game's is.
    pub error: Option<String>,
    /// In what light, and at how many places, that was, or where it is shown now. At others it is tried again.
    tried: Option<(RaceConfig, usize)>,
    /// Nobody has found it on any of the game's tracks.
    pub is_nowhere: bool,
}

impl MyBlock {
    pub fn new(
        file: Rc<ChangedBlock>,
        stands_for: StandsFor,
        catalog: &Catalog,
        road_has_moved: bool,
    ) -> Self {
        let (environment, id) = (stands_for.environment, stands_for.id);
        let look = Part {
            look: Some(Look::new(&file.bytes)),
            ..Part::default()
        };
        let mut block = OwnBlock {
            environment,
            stands_for: id,
            ground: Part::default(),
            raised: Part::default(),
        };
        // Where the game has one for both heights, that is the one on the ground.
        let piece = catalog.env(environment).pieces.get(&id);
        let has_one = piece.is_none_or(|p| p.has_one_shape());
        let is_raised = saved_raised(&file.subject) && !has_one;
        if is_raised {
            block.raised = look;
        } else {
            block.ground = look;
        }
        let mut seen = [None, None];
        seen[usize::from(is_raised)] = Some(Source::Glb(file, stands_for));
        Self {
            road_has_moved,
            ..Self::with(Arc::new(block), seen)
        }
    }

    fn with(block: Arc<OwnBlock>, seen: [Option<Source>; 2]) -> Self {
        let triangles = |s: &Source| match s {
            Source::Glb(file, _) => file.opened.size(tmds_models::Layer::Seen).triangles,
            // One of the game with some more corners.
            Source::Lifted { .. } => 0,
        };
        Self {
            block,
            triangles: seen.iter().flatten().map(triangles).max().unwrap_or(0),
            seen: seen.map(|s| {
                s.map(|from| Seen {
                    from,
                    held: None,
                    games_lamps: None,
                })
            }),
            file: None,
            is_shown: true,
            road_has_moved: false,
            error: None,
            tried: None,
            is_nowhere: false,
        }
    }

    /// A whole block out of a file. `seen`: how it looks on the ground and raised. `None`: as the game's.
    pub fn of_file(file: Rc<BlockFile>, seen: [Option<Source>; 2]) -> Self {
        Self {
            file: Some(Rc::clone(&file)),
            ..Self::with(Arc::clone(&file.block), seen)
        }
    }

    /// Whether cars drive on it. Then a track with it is another track.
    pub fn has_shape(&self) -> bool {
        let parts = [&self.block.ground, &self.block.raised];
        parts.iter().any(|p| p.shape.is_some())
    }

    /// Whether another one is seen at the same places: its next version.
    pub fn is_in_place_of(&self, other: &Self) -> bool {
        let of = |b: &Self| (b.block.environment, b.block.stands_for);
        let at = |b: &Self| [&b.block.ground, &b.block.raised].map(|p| *p != Part::default());
        of(self) == of(other) && at(self) == at(other)
    }

    /// Whether a piece is this one and not the game's, as the placed track says it. It can be only its shape that is.
    pub fn is_worn_by(&self, on: &Placement, p: &PlacedPiece) -> bool {
        let own = on.own_part(p);
        own.is_some_and(|(block, part)| Arc::ptr_eq(block, &self.block) && *part != Part::default())
    }

    /// Whether there is one for above the ground and none for the ground.
    pub fn is_raised(&self) -> bool {
        self.block.ground == Part::default()
    }

    /// Whether one drives on its shape somewhere here and sees the game's block there.
    pub fn is_unseen(&self, on: &Placement) -> bool {
        let mut mine = on.pieces.iter().filter(|p| self.is_worn_by(on, p));
        mine.any(|p| self.seen[usize::from(p.is_on_raised_shape)].is_none())
    }

    /// Which of a plan's draws it is drawn for: on the ground, and raised. Not those of pillars, which are parts of their own.
    pub fn places(&self, track: &Track, plan: &Plan) -> [Vec<usize>; 2] {
        let mut out = [Vec::new(), Vec::new()];
        for (n, d) in plan.draws.iter().enumerate() {
            let Order::Piece(i) = d.order else { continue };
            let Some(p) = track.placement.pieces.get(i) else {
                continue;
            };
            let at = usize::from(p.is_on_raised_shape);
            let path = &plan.specs[d.spec].path;
            if self.seen[at].is_some()
                && self.is_worn_by(&track.placement, p)
                && model_file(p.games_models().0).eq_ignore_ascii_case(path)
            {
                out[at].push(n);
            }
        }
        out
    }

    /// Who draws it at those places. Nobody, while the game's is to be there.
    pub fn stands<'a>(
        &'a self,
        places: &'a [Vec<usize>; 2],
    ) -> impl Iterator<Item = (&'a Seen, &'a [usize])> {
        let is_drawn = self.is_drawn();
        let both = self.seen.iter().zip(places);
        let there = both.filter_map(|(s, p)| Some((s.as_ref()?, p.as_slice())));
        there.filter(move |(s, p)| is_drawn && s.held.is_some() && !p.is_empty())
    }

    /// On how many places it stands, and on how many more there is the same block in its other form.
    pub fn count(&self, track: &Track) -> [usize; 2] {
        let on = &track.placement;
        let is_same = |p: &&PlacedPiece| {
            (on.environment, p.id) == (self.block.environment, self.block.stands_for)
        };
        let same = on.pieces.iter().filter(is_same);
        let (mine, others): (Vec<_>, Vec<_>) = same.partition(|p| self.is_worn_by(on, p));
        [mine.len(), others.len()]
    }

    /// Gets it onto the graphics card in this light, if it is not there. `places`: as [`MyBlock::places`] has them.
    pub fn light(
        &mut self,
        colours: (RaceConfig, tmds_render::Rgb5),
        places: &[Vec<usize>; 2],
        converter: &mut Converter,
        read: Read<'_>,
        renderer: &mut Renderer,
    ) {
        if !self.is_shown {
            return;
        }
        let now = Some((colours.0, places.iter().map(Vec::len).sum()));
        if self.tried != now {
            self.tried = now;
            self.error = None;
        }
        for (seen, places) in self.seen.iter_mut().zip(places) {
            let Some(seen) = seen.as_mut().filter(|_| !places.is_empty()) else {
                continue;
            };
            let is_there = seen.held.as_ref().is_some_and(|h| h.light == colours.0);
            if self.error.is_some() || is_there {
                continue;
            }
            match seen.made(colours, converter, read, renderer) {
                Ok(held) => seen.held = Some(Rc::new(held)),
                Err(e) => {
                    seen.held = None;
                    log::warn!("a changed block on the track: {e}");
                    let said = "Your block can't be drawn here, so the game's is shown.";
                    self.error = Some(said.into());
                }
            }
        }
    }

    fn fail(&mut self, why: &str, said: String) {
        log::warn!("a changed block on the track: {why}");
        self.error = Some(said);
    }

    /// With it there is more in the picture than can be. `why`: for the log.
    pub fn is_too_much(&mut self, why: &str, places: usize) {
        let held = self.seen.iter().flatten().filter_map(|s| s.held.as_ref());
        let pieces = held.map(|h| h.pieces).max().unwrap_or(0);
        let said = format!(
            "Your block has {pieces} materials and stands here {places} times. That is too much for one picture, so the game's is shown."
        );
        self.fail(why, said);
    }

    /// Makes the materials with the lamps that a file lacks. `gate`: the game's start piece, and whether it stands raised.
    pub fn prepare(&mut self, gate: Option<(&Rc<Loaded>, bool)>) {
        if let Some((gate, is_raised)) = gate
            && let Some(seen) = &mut self.seen[usize::from(is_raised)]
        {
            seen.prepare(gate);
        }
    }

    /// Adds what it takes up at these places to the box around the track.
    pub fn extend(&self, world: &mut Option<Bounds>, plan: &Plan, places: &[Vec<usize>; 2]) {
        for (seen, places) in self.stands(places) {
            let bounds = seen.held.as_ref().and_then(|h| h.bounds);
            for i in places {
                if let (Some(bounds), Motion::Fixed(at)) = (bounds, &plan.draws[*i].motion) {
                    extend_box(world, bounds, at);
                }
            }
        }
    }

    /// Whether it stands there instead of the game's.
    pub fn is_drawn(&self) -> bool {
        let mut seen = self.seen.iter().flatten();
        self.is_shown && self.error.is_none() && seen.any(|s| s.held.is_some())
    }

    /// On the web it is known only later that something did not fit. Whether it is so.
    pub fn drop_failed(&mut self) -> bool {
        let mut why = None;
        for seen in self.seen.iter_mut().flatten() {
            let held = seen.held.iter().flat_map(|h| &h.models);
            if let Some(e) = held.filter_map(|m| m.work().error()).next() {
                (seen.held, why) = (None, Some(e));
            }
        }
        let Some(e) = why else { return false };
        self.fail(
            &e,
            "Your block does not fit on the graphics card, so the game's is shown.".into(),
        );
        true
    }
}

impl Seen {
    fn made(
        &self,
        colours: (RaceConfig, tmds_render::Rgb5),
        converter: &mut Converter,
        read: Read<'_>,
        renderer: &mut Renderer,
    ) -> Result<Held, String> {
        let (file, stands_for) = match &self.from {
            Source::Glb(file, stands_for) => (file, stands_for),
            Source::Lifted {
                name,
                is_raised,
                recipe,
                turn,
                library,
            } => {
                let mut base = LiftedBase::new(*name, *is_raised, &library.catalog, colours, read)?;
                base.turn = *turn;
                // All of the game's lamps are in it.
                return Held::new(colours.0, &[base.model(recipe, read)?], None, renderer);
            }
        };
        // With the values that the game's own block has at this time of day.
        let original = stands_for.models.first().ok_or("no model")?;
        let original = Spec {
            path: original.clone(),
            usage: Use::Model,
        };
        let original = converter.convert(colours, &original, read)?.model;
        let how = Opening {
            slot: colours.0.track_slot,
            leaves_colours: file.leaves_colours,
            painted: file.painted.clone(),
            ..Opening::default()
        };
        let how = how.as_beside(&original.materials);
        let opened = file.opened.again(&file.bytes, &how);
        let opened = opened.map_err(|e| e.to_string())?;
        let models = stands_for.models(&opened);
        let red = |all: &[RenderModel]| box_of(all, "StartRed");
        let red_lamp = match (red(&[original]), red(&models)) {
            // The Desert's multilap block has an amber part and no red one.
            (None, _) => Some(ModelTransform::default()),
            (Some(old), Some(new)) => Some(onto(old, new)),
            (Some(_), None) => None,
        };
        Held::new(colours.0, &models, red_lamp, renderer)
    }

    /// Makes the materials with the lamps that the file lacks. `gate`: the game's start piece.
    fn prepare(&mut self, gate: &Rc<Loaded>) {
        let is_there = |g: &GamesLamps| Rc::ptr_eq(&g.of, gate);
        if self.games_lamps.as_ref().is_some_and(is_there) {
            return;
        }
        let (Some(held), Some(gpu), Some([amber, green])) = (&self.held, &gate.gpu, &gate.lit)
        else {
            return;
        };
        let own = held.lamps.iter().flatten().flat_map(|l| &l[0]);
        let own: BTreeSet<String> = own.map(|m| m.name.to_ascii_lowercase()).collect();
        let is_missing = |m: &Material| {
            let name = m.name.to_ascii_lowercase();
            ["startamber", "startgreen"].contains(&name.as_str()) && !own.contains(&name)
        };
        let only = |all: &[Material]| -> Vec<Material> {
            let mut all = all.to_vec();
            let others = all.iter_mut().filter(|m| !is_missing(m));
            others.for_each(|m| m.alpha = 0);
            all
        };
        self.games_lamps = Some(GamesLamps {
            of: Rc::clone(gate),
            materials: Rc::new([only(gpu.materials()), only(amber), only(green)]),
        });
    }

    /// Its draws at a place of the game's block. `gate`: that is the start, whose lamps go on and off.
    pub fn instances(
        &self,
        at: ModelTransform,
        gate: Option<(&Rc<Loaded>, Lamp)>,
    ) -> Vec<DrawInstance<'_>> {
        let Some(held) = &self.held else {
            return Vec::new();
        };
        let lit = |lamp: Lamp| match lamp {
            Lamp::Red => 0,
            Lamp::Amber => 1,
            Lamp::Green => 2,
        };
        let models = held.models.iter().zip(&held.lamps);
        let models = models.map(|(m, lamps)| DrawInstance {
            materials: lamps
                .as_ref()
                .zip(gate)
                .map(|(all, (_, lamp))| all[lit(lamp)].as_slice()),
            ..DrawInstance::new(m, at)
        });
        let mut out: Vec<DrawInstance<'_>> = models.collect();
        if let Some((gate, lamp)) = gate
            // Whoever has taken the red one away wants no lamps.
            && let Some(moved) = &held.red_lamp
            && let Some(g) = &self.games_lamps
            && Rc::ptr_eq(&g.of, gate)
            && let Some(model) = &g.of.gpu
        {
            out.push(DrawInstance {
                materials: Some(&g.materials[lit(lamp)]),
                ..DrawInstance::new(model, placed(moved, &at))
            });
        }
        out
    }
}

impl Held {
    fn new(
        light: RaceConfig,
        models: &[RenderModel],
        red_lamp: Option<ModelTransform>,
        renderer: &mut Renderer,
    ) -> Result<Self, String> {
        let mut bounds = None;
        for b in models.iter().filter_map(tmds_models::bounds) {
            extend_box(&mut bounds, b, &ModelTransform::default());
        }
        let has_lamps = |m: &Material| is_lamp_material(&m.name);
        let lamps = models.iter().map(|m| {
            let has = m.materials.iter().any(has_lamps);
            has.then(|| with_lamps(&m.materials))
        });
        let lamps = lamps.collect();
        let mut up = Vec::with_capacity(models.len());
        for m in models {
            let m = renderer.upload(m).map_err(|e| e.to_string())?;
            if let Some(e) = m.work().error() {
                return Err(e);
            }
            up.push(m);
        }
        Ok(Self {
            light,
            models: up,
            lamps,
            red_lamp,
            pieces: models.iter().map(|m| m.meshes.len()).sum(),
            bounds,
        })
    }
}

/// Whether it was saved from above the ground.
fn saved_raised(s: &Subject) -> bool {
    matches!(
        s,
        Subject::Block {
            raised: Some(_),
            ..
        }
    )
}
