//! A block of the game that somebody has changed in Blender, on the track: theirs is drawn wherever it stands, in the track's own light. **Only its look:** the track
//! stays the game's, and with it what cars drive on, medals, ghosts and times (`docs/studio/model-import.md` 13).
//!
//! The line above the picture and its buttons are in `my_block_ui.rs`: nothing here knows of a window.
//!
//! It belongs to the picture and not to the placed track. So a film has it as the window does, and it stays when the track is placed anew, as with another picture
//! of the balloon.

use std::collections::BTreeSet;
use std::rc::Rc;

use tmds_core::pieces::Environment;
use tmds_core::tracks::{PlacedPiece, Track};
use tmds_models::open::{Opened, Opening, StandsFor, Subject, placed};
use tmds_models::{Spec, Use, with_lamps};
use tmds_render::presets::{RaceConfig, is_lamp_material};
use tmds_render::{DrawInstance, GpuModel, Material, ModelTransform, Renderer};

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

/// It on the graphics card, in one light.
struct Held {
    light: RaceConfig,
    models: Vec<GpuModel>,
    /// For those with lamps: with the red one lit, the amber one, the green one.
    lamps: Vec<Option<[Vec<Material>; 3]>>,
    /// Which model is where, seen from the block's own place.
    parts: Vec<(usize, ModelTransform)>,
    bounds: Option<Bounds>,
}

/// The lamps that the file lacks, out of the game's block: a saved one only has those that were lit.
#[derive(Clone)]
struct GamesLamps {
    of: Rc<Loaded>,
    materials: Rc<[Vec<Material>; 3]>,
}

/// The block that is shown in place of the game's. A copy for a film shares what is on the graphics card.
#[derive(Clone)]
pub struct MyBlock {
    file: Rc<ChangedBlock>,
    pub stands_for: StandsFor,
    /// Else the game's is, for the moment.
    pub is_shown: bool,
    pub road_has_moved: bool,
    pub triangles: usize,
    held: Option<Rc<Held>>,
    games_lamps: Option<GamesLamps>,
    /// Why it cannot be shown. Then the game's is.
    pub error: Option<String>,
}

impl MyBlock {
    pub fn new(file: Rc<ChangedBlock>, stands_for: StandsFor, road_has_moved: bool) -> Self {
        Self {
            triangles: file.opened.size(tmds_models::Layer::Seen).triangles,
            file,
            stands_for,
            is_shown: true,
            road_has_moved,
            held: None,
            games_lamps: None,
            error: None,
        }
    }

    /// **The one place that says which pieces have this look.** Once a placed track knows itself what its pieces wear (`Placement::own_look`, own-blocks.md 2), it is
    /// asked here.
    pub fn is_worn_by(&self, environment: Environment, p: &PlacedPiece) -> bool {
        let model = tmds_core::pieces::model_file(&p.model);
        let is_it = |m: &String| m.eq_ignore_ascii_case(&model);
        (environment, p.id) == (self.stands_for.environment, self.stands_for.id)
            && self.stands_for.models.iter().any(is_it)
    }

    /// Which of a plan's draws it is drawn for. Not those of pillars, which are parts of their own.
    pub fn places(&self, track: &Track, plan: &Plan) -> Vec<usize> {
        let is_mine = |i: usize| {
            let piece = track.placement.pieces.get(i);
            piece.is_some_and(|p| self.is_worn_by(track.table.environment, p))
        };
        let all = plan.draws.iter().enumerate();
        let all = all.filter(|(_, d)| match d.order {
            Order::Piece(i) => {
                is_mine(i) && self.stands_for.models.contains(&plan.specs[d.spec].path)
            }
            Order::Backdrop(_) => false,
        });
        all.map(|(i, _)| i).collect()
    }

    /// On how many places it stands, and on how many more there is the same block in its other form.
    pub fn count(&self, track: &Track) -> [usize; 2] {
        let environment = track.table.environment;
        let same = track.placement.pieces.iter();
        let same = same
            .filter(|p| (environment, p.id) == (self.stands_for.environment, self.stands_for.id));
        let (mine, others): (Vec<_>, Vec<_>) = same.partition(|p| self.is_worn_by(environment, p));
        [mine.len(), others.len()]
    }

    /// Gets it onto the graphics card in this light, if it is not there. Whether anything has changed.
    pub fn light(
        &mut self,
        colours: (RaceConfig, tmds_render::Rgb5),
        converter: &mut Converter,
        read: Read<'_>,
        renderer: &mut Renderer,
    ) -> bool {
        let is_there = self.held.as_ref().is_some_and(|h| h.light == colours.0);
        if !self.is_shown || self.error.is_some() || is_there {
            return false;
        }
        match self.made(colours, converter, read, renderer) {
            Ok(held) => self.held = Some(Rc::new(held)),
            Err(e) => {
                log::warn!("a changed block on the track: {e}");
                self.held = None;
                self.error = Some("Your block can't be drawn here, so the game's is shown.".into());
            }
        }
        true
    }

    fn made(
        &self,
        colours: (RaceConfig, tmds_render::Rgb5),
        converter: &mut Converter,
        read: Read<'_>,
        renderer: &mut Renderer,
    ) -> Result<Held, String> {
        // With the values that the game's own block has at this time of day.
        let original = self.stands_for.models.first().ok_or("no model")?;
        let original = Spec {
            path: original.clone(),
            usage: Use::Model,
        };
        let original = converter.convert(colours, &original, read)?.model;
        let how = Opening {
            slot: colours.0.track_slot,
            leaves_colours: self.file.leaves_colours,
            painted: self.file.painted.clone(),
            ..Opening::default()
        };
        let how = how.as_beside(&original.materials);
        let opened = self.file.opened.again(&self.file.bytes, &how);
        let opened = opened.map_err(|e| e.to_string())?;
        let parts = self.stands_for.parts(&opened);
        let models = &opened.document.models;
        let mut bounds = None;
        for (m, at) in &parts {
            if let Some(b) = models.get(*m).and_then(tmds_models::bounds) {
                extend_box(&mut bounds, b, at);
            }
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
        Ok(Held {
            light: colours.0,
            models: up,
            lamps,
            parts,
            bounds,
        })
    }

    /// Makes the materials with the lamps that the file lacks. `gate`: the game's start piece, if it is this block's.
    pub fn prepare(&mut self, gate: Option<&Rc<Loaded>>) {
        let Some(gate) = gate else { return };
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
        // A saved block has the red one. If that is gone, somebody has taken it away.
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
        let Some(held) = self.held.as_ref().filter(|_| self.is_shown) else {
            return Vec::new();
        };
        let lit = |lamp: Lamp| match lamp {
            Lamp::Red => 0,
            Lamp::Amber => 1,
            Lamp::Green => 2,
        };
        let parts = held.parts.iter().filter_map(|(m, part)| {
            let lamps = held.lamps.get(*m)?.as_ref().zip(gate);
            Some(DrawInstance {
                materials: lamps.map(|(all, (_, lamp))| all[lit(lamp)].as_slice()),
                ..DrawInstance::new(held.models.get(*m)?, placed(part, &at))
            })
        });
        let mut out: Vec<DrawInstance<'_>> = parts.collect();
        if let Some((gate, lamp)) = gate
            && let Some(g) = &self.games_lamps
            && Rc::ptr_eq(&g.of, gate)
            && let Some(model) = &g.of.gpu
        {
            out.push(DrawInstance {
                materials: Some(&g.materials[lit(lamp)]),
                ..DrawInstance::new(model, at)
            });
        }
        out
    }

    /// Adds what it takes up at these places to the box around the track.
    pub fn extend(&self, world: &mut Option<Bounds>, plan: &Plan, places: &[usize]) {
        let bounds = self.held.as_ref().and_then(|h| h.bounds);
        let Some(bounds) = bounds.filter(|_| self.is_shown) else {
            return;
        };
        for i in places {
            if let Motion::Fixed(at) = &plan.draws[*i].motion {
                extend_box(world, bounds, at);
            }
        }
    }

    /// Whether it stands there instead of the game's.
    pub fn is_drawn(&self) -> bool {
        self.is_shown && self.held.is_some()
    }

    /// On the web it is known only later that something did not fit. Whether it is so.
    pub fn drop_failed(&mut self) -> bool {
        let held = self.held.iter().flat_map(|h| &h.models);
        let Some(e) = held.filter_map(|m| m.work().error()).next() else {
            return false;
        };
        log::warn!("a changed block on the track: {e}");
        self.held = None;
        self.error =
            Some("Your block does not fit on the graphics card, so the game's is shown.".into());
        true
    }
}
