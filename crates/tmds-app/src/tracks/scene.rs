//! The track view's model, without a GPU: which models a track draws and where, the scene's colours, the overlays
//! and labels, and the plain-language texts of the info panel, built from tmds-core's `tracks` with the rules of
//! `docs/formats/tracks.md`.
//!
//! - **What is drawn** ([`plan`]): the ground (§4.4), the sky (§4.3), the four surroundings (§4.5), then every piece
//!   and pillar part with its full model (§3.2, §3.7: a viewer draws level 0), drawn in the game's order
//!   ([`super::order`]). Each
//!   distinct model is converted and uploaded once ([`Spec`]); pieces share it.
//! - **Lamps** (§5.4): only the start piece has the lamp shader, so its model is a separate [`Spec`] when another
//!   piece uses the same file. It is red at first, then amber, then green ([`Converted::lit`]).
//! - **Units**: tmds-core's fx32 values become `f32` here (raw / 4096), after all of the game's arithmetic.

use std::collections::HashMap;
use std::rc::Rc;

use tmds_core::custom::{RetryGoals, TimeGoals, TrackHeader};
use tmds_core::hzc::Hzc;
use tmds_core::lua::{Evaluated, TableId, Value};
use tmds_core::nsbmd::{Nsbmd, bind};
use tmds_core::pieces::{CodeTables, Environment, Role, collision_file, model_file, parse_id};
use tmds_core::tracks::{
    self as core, Difficulty, HudTime, Medals, Mtx43, TimeOfDay, Track, TrackKind, TrackSource,
    TrackTable, TriggerKind,
};
use tmds_render::overlay::{LineOverlay, surface_color};
use tmds_render::presets::{Lamps, Preset, RaceConfig, SlotColors, apply_lamps, is_lamp_material};
use tmds_render::{self as tr, ModelTransform, Rgb5, track as rt};

use crate::blocks::scene::{CELL, CHECKPOINT_COLOR, FINISH_COLOR, OCCUPIED_COLOR};
use crate::model_view::adapter::{self, AdaptCache, LampRule, ModelFiles};

use super::order::{NoCull, Order, Rated};

/// Colour of the start marker.
pub const START_COLOR: [u8; 4] = [90, 230, 90, 255];
/// Colour of a grid cell that more than one block fills.
pub const OVERLAP_COLOR: [u8; 4] = [255, 80, 60, 255];

/// World bounds (min, max).
pub type Bounds = ([f32; 3], [f32; 3]);

fn fx(v: i32) -> f32 {
    v as f32 / 4096.0
}

fn fx3(v: [i32; 3]) -> [f32; 3] {
    v.map(fx)
}

/// A game matrix as the renderer's transform (rows 0-2, then the translation; scale 1).
pub fn transform(m: &Mtx43) -> ModelTransform {
    ModelTransform {
        rotation: [fx3(m.m[0]), fx3(m.m[1]), fx3(m.m[2])],
        translation: fx3(m.m[3]),
        scale: [1.0; 3],
        swap_culling: false,
    }
}

/// `v · Scale · R + t`.
pub fn apply(t: &ModelTransform, v: [f32; 3]) -> [f32; 3] {
    let v: [f32; 3] = std::array::from_fn(|k| v[k] * t.scale[k]);
    crate::blocks::scene::apply(t, v)
}

fn extend(b: &mut Option<Bounds>, p: [f32; 3]) {
    let (lo, hi) = b.get_or_insert((p, p));
    for k in 0..3 {
        lo[k] = lo[k].min(p[k]);
        hi[k] = hi[k].max(p[k]);
    }
}

/// The eight corners of a box.
pub fn corners((lo, hi): Bounds) -> [[f32; 3]; 8] {
    std::array::from_fn(|i| std::array::from_fn(|k| if i >> k & 1 != 0 { hi[k] } else { lo[k] }))
}

/// Adds a model's box, moved by `t`, to `b`.
pub fn extend_box(b: &mut Option<Bounds>, model: Bounds, t: &ModelTransform) {
    for c in corners(model) {
        extend(b, apply(t, c));
    }
}

// --- what is drawn ------------------------------------------------------------------------------------------

/// The race's colours for an environment and time of day (`config/tracks`, §4.2) as the renderer's preset input.
pub fn race_config(p: &core::ScenePreset) -> RaceConfig {
    let c = |v: [i32; 3]| Rgb5::from_fx(v[0], v[1], v[2]);
    RaceConfig {
        car_slot: SlotColors {
            ambient: c(p.material0_ambient),
            diffuse: c(p.material0_diffuse),
            specular: c(p.material0_specular),
            light_mask: core::SLOT0_LIGHT_MASK,
        },
        track_slot: SlotColors {
            ambient: c(p.material1_ambient),
            diffuse: c(p.material1_diffuse),
            specular: c(p.material1_specular),
            light_mask: core::SLOT1_LIGHT_MASK,
        },
        fog_color: c(p.fog_color),
    }
}

/// The race's colours of each environment by day, for showing single models and blocks. `read` gives a game file's
/// bytes by game path.
///
/// # Errors
/// `config/tracks` is missing or cannot be read.
pub fn race_colours(read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<[RaceConfig; 3], String> {
    let path = core::TRACKS_CONFIG_PATH;
    let bytes = read(path).ok_or_else(|| format!("{path}: not in the game's files"))?;
    let ev = core::evaluate_chunk(path, &bytes).map_err(|e| e.to_string())?;
    let mut out = [RaceConfig::default(); 3];
    for env in Environment::ALL {
        let p = core::read_preset(&ev, env, TimeOfDay::Day).map_err(|e| e.to_string())?;
        out[env.index()] = race_config(&p);
    }
    Ok(out)
}

/// How a model file is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Use {
    /// The sky.
    Sky,
    /// Only the file's widest texture, on the code-drawn ground (§4.4).
    Ground,
    /// Surroundings, pieces, pillars.
    Model,
    /// The start piece, with its lamps (§5.4).
    StartGate,
}

/// A model to convert and upload once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Spec {
    /// The `.nsbmd` game path, lower case.
    pub path: String,
    pub usage: Use,
}

/// Where a draw goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Under the camera, turned by the sky angle (§4.3).
    Sky,
    /// Sinks as the camera rises (§4.4).
    Ground,
    Fixed(ModelTransform),
}

/// One draw: an index into [`Plan::specs`], its place and when it comes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub spec: usize,
    pub motion: Motion,
    pub order: Order,
}

/// Everything a track draws at one time of day.
#[derive(Clone, Debug)]
pub struct Plan {
    pub specs: Vec<Spec>,
    /// In the order the game creates them, which decides ties: ground, sky, surroundings, then the pieces in file
    /// order (not [`core::Placement::pieces`]', which moves Rally's pieces 57 first), each before its pillar parts.
    pub draws: Vec<Draw>,
    /// What the pieces' draw order depends on, parallel to [`core::Placement::pieces`].
    pub pieces: Vec<Rated>,
    pub config: RaceConfig,
    pub ground_color: Rgb5,
    /// The sky's angle at the start and its turn per frame (fx32 radians).
    pub sky_angle: i32,
    pub sky_spin: i32,
}

/// Lists a track's models and draws for a scene (environment and time of day). `code` and `no_cull`: the game's piece
/// shapes and the pieces it never culls, for the draw order.
pub fn plan(track: &Track, scene: &core::Scene, code: &CodeTables, no_cull: &NoCull) -> Plan {
    let mut specs: Vec<Spec> = Vec::new();
    let mut index: HashMap<Spec, usize> = HashMap::new();
    let mut spec = |name: &str, usage: Use| -> usize {
        let s = Spec {
            path: model_file(name).to_ascii_lowercase(),
            usage,
        };
        *index.entry(s.clone()).or_insert_with(|| {
            specs.push(s);
            specs.len() - 1
        })
    };
    let mut draws = vec![
        Draw {
            spec: spec(&scene.ground.texture_model, Use::Ground),
            motion: Motion::Ground,
            order: Order::Backdrop(4),
        },
        Draw {
            spec: spec(&scene.sky.model, Use::Sky),
            motion: Motion::Sky,
            order: Order::Backdrop(11),
        },
    ];
    for s in &scene.surroundings {
        draws.push(Draw {
            spec: spec(&s.model, Use::Model),
            motion: Motion::Fixed(transform(&s.matrix)),
            order: Order::Backdrop(21),
        });
    }
    let mut created: Vec<(usize, &core::PlacedPiece)> =
        track.placement.pieces.iter().enumerate().collect();
    created.sort_by_key(|(_, p)| p.file_index);
    let pillars = |i: usize, spec: &mut dyn FnMut(&str, Use) -> usize| {
        let parts = track.placement.pieces[i].pillars.iter().map(|pl| Draw {
            spec: spec(&pl.model, Use::Model),
            motion: Motion::Fixed(transform(&pl.matrix)),
            order: Order::Piece(i),
        });
        parts.collect::<Vec<_>>()
    };
    for &(i, p) in &created {
        let usage = if track.placement.start == Some(i) {
            Use::StartGate
        } else {
            Use::Model
        };
        draws.push(Draw {
            spec: spec(&p.model, usage),
            motion: Motion::Fixed(transform(&p.matrix)),
            order: Order::Piece(i),
        });
        if p.pillar_rebuilds == 0 {
            draws.extend(pillars(i, &mut spec));
        }
    }
    // Pillars made again while the grid was filled (§3.4) are the newest.
    for (i, p) in track.placement.pieces.iter().enumerate() {
        if p.pillar_rebuilds > 0 {
            draws.extend(pillars(i, &mut spec));
        }
    }
    let [r, g, b] = scene.ground.color5;
    Plan {
        specs,
        draws,
        pieces: track
            .placement
            .pieces
            .iter()
            .map(|p| Rated::new(track, p, code, no_cull))
            .collect(),
        config: race_config(&scene.preset),
        ground_color: Rgb5::new(r, g, b),
        sky_angle: scene.sky.start_angle,
        sky_spin: scene.sky.spin_per_frame,
    }
}

/// Which lamp of the start is lit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lamp {
    #[default]
    Red,
    Amber,
    Green,
}

/// The start's lamps before the countdown and in its first two seconds, in the last one, and once the cars may go
/// (`RaceState::updateCountdown`).
const RED: Lamps = Lamps {
    lamp0: 13,
    lamp1: 0,
    lamp2: 0,
};
const AMBER: Lamps = Lamps {
    lamp0: 0,
    lamp1: 13,
    lamp2: 0,
};
const GREEN: Lamps = Lamps {
    lamp0: 0,
    lamp1: 0,
    lamp2: 13,
};

/// A converted model, ready to upload.
pub struct Converted {
    pub model: tr::RenderModel,
    /// A start piece with lamps (not every one has them): the model's materials with the amber lamp, and with the green one. The model
    /// itself has the red one.
    pub lit: Option<[Vec<tr::Material>; 2]>,
    /// Bounds in model space.
    pub bounds: Option<Bounds>,
    /// Problems worth showing (a shape that cannot be decoded, a texture not found, ...).
    pub problems: Vec<String>,
}

/// Parsed files of a load context, by name.
type Context = Rc<Vec<(String, Nsbmd)>>;

/// Converts models, keeping the parsed load-context files (an environment's texture batch) between them: every
/// piece of a track needs the same one.
#[derive(Default)]
pub struct Converter {
    contexts: HashMap<Vec<String>, Context>,
}

impl Converter {
    fn context(
        &mut self,
        path: &str,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<Context, String> {
        let names = bind::game_load_context(path);
        if let Some(c) = self.contexts.get(&names) {
            return Ok(Rc::clone(c));
        }
        let mut files = Vec::with_capacity(names.len());
        for n in &names {
            let p = format!("graphics/{n}.nsbmd");
            let bytes = read(&p).ok_or_else(|| format!("{p}: not in the game's files"))?;
            files.push((
                n.clone(),
                Nsbmd::parse(&bytes).map_err(|e| format!("{p}: {e}"))?,
            ));
        }
        // One environment's batch at a time: another track's environment replaces it.
        if !names.is_empty() {
            self.contexts.retain(|k, _| k.is_empty());
        }
        let c = Rc::new(files);
        self.contexts.insert(names, Rc::clone(&c));
        Ok(c)
    }

    /// Converts one model of a plan. `read` gives a game file's bytes by game path.
    ///
    /// # Errors
    /// A missing or unreadable file, or a model the renderer refuses.
    pub fn convert(
        &mut self,
        plan: &Plan,
        spec: &Spec,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<Converted, String> {
        let path = spec.path.as_str();
        let fail = |e: String| format!("{path}: {e}");
        let bytes = read(path).ok_or_else(|| fail("not in the game's files".into()))?;
        let file = Nsbmd::parse(&bytes).map_err(|e| fail(e.to_string()))?;
        let context = self.context(path, read)?;
        let lamps = if spec.usage == Use::StartGate {
            LampRule::StartGate
        } else {
            LampRule::None
        };
        let adapted = adapter::adapt_with(
            &ModelFiles {
                name: path,
                file: &file,
                context: context.as_slice(),
            },
            &Preset::Race(plan.config),
            lamps,
            &HashMap::new(),
            &mut AdaptCache::default(),
        )
        .map_err(|e| fail(e.to_string()))?;
        let mut lit = None;
        let mut model = adapted.model;
        let lamps = model.materials.iter().any(|m| is_lamp_material(&m.name));
        if spec.usage == Use::StartGate && lamps {
            lit = Some([AMBER, GREEN].map(|lamps| {
                let mut all = model.materials.clone();
                apply_lamps(&lamps, &mut all);
                all
            }));
            apply_lamps(&RED, &mut model.materials);
        }
        let mut problems: Vec<String> = adapted.errors.iter().map(|e| fail(e.clone())).collect();
        if adapted.errors_suppressed > 0 {
            problems.push(fail(format!("{} more errors", adapted.errors_suppressed)));
        }
        for t in &adapted.unresolved {
            problems.push(fail(format!("texture {} not found", t.to_text())));
        }
        if spec.usage != Use::Ground {
            return Ok(Converted {
                model,
                lit,
                bounds: adapted.bounds,
                problems,
            });
        }
        // The game takes the model's widest bound texture (`particleContextFindTexture`) and draws its own quads.
        let mut widest: Option<tr::RgbaTexture> = None;
        for t in model.textures {
            if widest.as_ref().is_none_or(|w| t.width > w.width) {
                widest = Some(t);
            }
        }
        if widest.is_none() {
            problems.push(fail("no texture for the ground".into()));
        }
        let model = rt::ground_model(widest, plan.ground_color);
        let mut bounds = None;
        for m in &model.meshes {
            for v in m.primitives.iter().flat_map(|p| &p.vertices) {
                let q = tr::math::transform_point(v.position, &m.matrix);
                extend(&mut bounds, [q[0], q[1], q[2]]);
            }
        }
        Ok(Converted {
            model,
            lit,
            bounds,
            problems,
        })
    }
}

/// The track's box in world units, from its grid cells (a cell is 32 × 8 × 32, centred on its x and z), so the
/// camera can frame a track before its models are converted. The whole grid's floor for an empty track.
pub fn track_bounds(track: &Track) -> Bounds {
    let (lo, hi) = track.placement.bounds().unwrap_or(([0, 0, 0], [19, 0, 19]));
    let hi = cell_corner(hi);
    (cell_corner(lo), std::array::from_fn(|k| hi[k] + CELL[k]))
}

/// The corners of every grid cell the blocks fill, for framing the track.
pub fn track_points(track: &Track) -> Vec<[f32; 3]> {
    let mut cells: Vec<[u8; 3]> = track
        .placement
        .pieces
        .iter()
        .flat_map(|p| p.footprint_cells.iter().chain(&p.pillar_cells))
        .copied()
        .collect();
    cells.sort_unstable();
    cells.dedup();
    cells
        .into_iter()
        .flat_map(|c| {
            let lo = cell_corner(c);
            corners((lo, std::array::from_fn(|k| lo[k] + CELL[k])))
        })
        .collect()
}

/// The lowest corner of a grid cell (cells are centred on their x and z).
fn cell_corner(c: [u8; 3]) -> [f32; 3] {
    [
        (f32::from(c[0]) - 0.5) * CELL[0],
        f32::from(c[1]) * CELL[1],
        (f32::from(c[2]) - 0.5) * CELL[2],
    ]
}

// --- overlays and labels ------------------------------------------------------------------------------------

/// A text drawn over the picture at a world point.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub at: [f32; 3],
    pub color: [u8; 4],
}

/// Half the side of a trigger rectangle along rows 0 and 1 (§5.2).
const TRIGGER_HALF: f32 = 0.55;

/// The start arrow, the checkpoint and finish rectangles (§5.2), and their labels. Checkpoints are labelled with the
/// game's numbers plus one; the game numbers them in file order (§5.1), which is not the order they are driven in
/// (the checkbox that shows them says so).
pub fn markers(track: &Track) -> (LineOverlay, Vec<Label>) {
    let mut o = LineOverlay::new();
    let mut labels = Vec::new();
    for t in &track.placement.triggers {
        let r = [fx3(t.matrix.m[0]), fx3(t.matrix.m[1])];
        let c = fx3(t.matrix.m[3]);
        let (color, text) = match t.kind {
            TriggerKind::Checkpoint { number } => {
                (CHECKPOINT_COLOR, (u32::from(number) + 1).to_string())
            }
            TriggerKind::Finish if track.placement.start == Some(t.piece) => {
                (FINISH_COLOR, "Start / Finish".to_owned())
            }
            TriggerKind::Finish => (FINISH_COLOR, "Finish".to_owned()),
        };
        let corner = |a: f32, b: f32| -> [f32; 3] {
            std::array::from_fn(|k| c[k] + TRIGGER_HALF * (a * r[0][k] + b * r[1][k]))
        };
        let q = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        for k in 0..4 {
            o.push(q[k], q[(k + 1) % 4], color);
        }
        o.push(q[0], q[2], color);
        o.push(q[1], q[3], color);
        labels.push(Label { text, at: c, color });
    }
    if let Some(s) = &track.start {
        // Row 2 of the start matrix is where the car faces, row 0 its side (§5.3).
        let (side, fwd, at) = (fx3(s.matrix.m[0]), fx3(s.matrix.m[2]), fx3(s.matrix.m[3]));
        let p = |f: f32, x: f32, up: f32| -> [f32; 3] {
            std::array::from_fn(|k| {
                at[k] + f * fwd[k] + x * side[k] + if k == 1 { up } else { 0.0 }
            })
        };
        // An arrow lying just above the road, outlined, from the start point forwards.
        let shape = [
            (0.0, -1.0),
            (14.0, -1.0),
            (14.0, -3.0),
            (22.0, 0.0),
            (14.0, 3.0),
            (14.0, 1.0),
            (0.0, 1.0),
        ];
        for k in 0..shape.len() {
            let (a, b) = (shape[k], shape[(k + 1) % shape.len()]);
            o.push(p(a.0, a.1, 0.3), p(b.0, b.1, 0.3), START_COLOR);
        }
        let has_label = labels.iter().any(|l| l.text == "Start / Finish");
        if !has_label {
            labels.push(Label {
                text: "Start".into(),
                at: p(0.0, 0.0, 4.0),
                color: START_COLOR,
            });
        }
    }
    (o, labels)
}

/// The grid cells the blocks fill (§3.4), one box each; cells filled more than once in another colour.
pub fn grid_overlay(track: &Track) -> LineOverlay {
    let mut o = LineOverlay::new();
    let shared: std::collections::HashSet<[u8; 3]> =
        track.placement.overlaps.iter().map(|c| c.cell).collect();
    let mut seen = std::collections::HashSet::new();
    for c in track
        .placement
        .pieces
        .iter()
        .flat_map(|p| p.footprint_cells.iter().chain(&p.pillar_cells))
    {
        // At most the grid's 8000 cells.
        if !seen.insert(*c) {
            continue;
        }
        let lo = cell_corner(*c);
        let hi = std::array::from_fn(|k| lo[k] + CELL[k]);
        let color = if shared.contains(c) {
            OVERLAP_COLOR
        } else {
            OCCUPIED_COLOR
        };
        o.add_box(lo, hi, color);
    }
    o
}

/// The collision meshes of every block and pillar, placed, coloured by surface type. Lines stop at the renderer's
/// overlay limit (checked while adding).
///
/// # Errors
/// A `.hzc` that is missing or cannot be read, or too many lines.
pub fn collision_overlay(
    track: &Track,
    read: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<LineOverlay, String> {
    let mut meshes: HashMap<String, Hzc> = HashMap::new();
    let mut o = LineOverlay::new();
    let bodies = track.placement.pieces.iter().flat_map(|p| {
        std::iter::once((&p.collision_name, &p.matrix))
            .chain(p.pillars.iter().map(|q| (&q.collision_name, &q.matrix)))
    });
    for (name, matrix) in bodies {
        let Some(name) = name else { continue };
        let path = collision_file(name).to_ascii_lowercase();
        if !meshes.contains_key(&path) {
            let bytes = read(&path).ok_or_else(|| format!("{path}: not in the game's files"))?;
            let mesh = Hzc::parse(&bytes).map_err(|e| format!("{path}: {e}"))?;
            meshes.insert(path.clone(), mesh);
        }
        let Some(mesh) = meshes.get(&path) else {
            continue;
        };
        let edges = mesh.edges();
        let max = tr::overlay::limits::MAX_OVERLAY_LINES;
        if o.lines.len().saturating_add(edges.len()) > max {
            return Err(format!("more than {max} collision lines"));
        }
        let t = transform(matrix);
        let v = |i: u16| {
            let p = mesh.vertices.get(usize::from(i)).copied().unwrap_or([0; 3]);
            apply(&t, fx3(p))
        };
        for (a, b, s) in edges {
            o.push(v(a), v(b), surface_color(s));
        }
    }
    Ok(o)
}

// --- words --------------------------------------------------------------------------------------------------

/// The time of day in words.
pub fn time_of_day_label(t: TimeOfDay) -> &'static str {
    match t {
        TimeOfDay::Rise => "Sunrise",
        TimeOfDay::Day => "Day",
        TimeOfDay::Set => "Sunset",
    }
}

/// The game's text key for a time of day (the menu's buttons).
pub fn time_of_day_key(t: TimeOfDay) -> &'static str {
    match t {
        TimeOfDay::Rise => "daytimesunrisebutton",
        TimeOfDay::Day => "daytimedaytimbutton",
        TimeOfDay::Set => "daytimesunsetbutton",
    }
}

/// When the game uses the time of day in a track's file (§1.2: campaign, platform, puzzle, Hot Seat and network races
/// take another; the editor the one picked in its menu).
pub fn time_of_day_hint(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Race => {
            "The game changes the time of day from race to race. Only Quick Race uses the one set in the track's \
             file."
        }
        TrackKind::Platform | TrackKind::Puzzle | TrackKind::PuzzleLayout => {
            "The game changes the time of day from race to race, and never uses the one set in this track's file."
        }
        TrackKind::Prebuild => {
            "In the track editor you pick the time of day yourself. The one set in this track's file isn't used."
        }
    }
}

/// The game's text key for a difficulty (the menu's buttons; the bonus tracks' is called "insane").
pub fn difficulty_key(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Practice => "difficultypracticebutton",
        Difficulty::Easy => "difficultyeasybutton",
        Difficulty::Medium => "difficultymediumbutton",
        Difficulty::Hard => "difficultyhardbutton",
        Difficulty::Extreme => "difficultyextremebutton",
        Difficulty::Bonus => "difficultyinsanebutton",
    }
}

/// The game's words for difficulties and times of day in one language, in English where a text is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    difficulties: [String; 6],
    times: [String; 3],
}

impl Words {
    pub fn new(text: &dyn Fn(&str) -> Option<String>) -> Self {
        let word = |key: &str, english: &str| {
            text(key)
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| english.to_owned())
        };
        Self {
            difficulties: Difficulty::ALL.map(|d| word(difficulty_key(d), difficulty_label(d))),
            times: TimeOfDay::ALL.map(|t| word(time_of_day_key(t), time_of_day_label(t))),
        }
    }

    pub fn difficulty(&self, d: Difficulty) -> &str {
        &self.difficulties[usize::from(d.index())]
    }

    pub fn time_of_day(&self, t: TimeOfDay) -> &str {
        &self.times[usize::from(t.index())]
    }
}

/// The difficulty in words.
pub fn difficulty_label(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Practice => "Practice",
        Difficulty::Easy => "Easy",
        Difficulty::Medium => "Medium",
        Difficulty::Hard => "Hard",
        Difficulty::Extreme => "Extreme",
        Difficulty::Bonus => "Bonus",
    }
}

/// What kind of track it is, in words.
pub fn kind_label(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Race => "Race",
        TrackKind::Platform => "Platform",
        TrackKind::Puzzle | TrackKind::PuzzleLayout => "Puzzle",
        TrackKind::Prebuild => "Editor starter track",
    }
}

/// One sentence on what this kind of track is.
pub fn kind_hint(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Race => "Drive from the start to the finish as fast as you can.",
        TrackKind::Platform => "Reach the finish with as few retries as possible.",
        TrackKind::Puzzle | TrackKind::PuzzleLayout => {
            "Only part of the track is here: you build the rest yourself, then race it."
        }
        TrackKind::Prebuild => "The small track the editor gives you when you start a new one.",
    }
}

/// A track's name as the game builds it (§1.3), from the text of its key, with a space before the letter and
/// number. Without the text (a language file that cannot be read): the English word.
pub fn track_name(source: &TrackSource, text: &dyn Fn(&str) -> Option<String>) -> String {
    let word = match source.display_key() {
        Some(k) => text(k).filter(|t| !t.is_empty()).unwrap_or_else(|| {
            source
                .folder_environment
                .map_or_else(|| kind_label(source.kind), Environment::name)
                .to_owned()
        }),
        None => {
            return format!(
                "{} starter track",
                source.folder_environment.map_or("", Environment::name)
            );
        }
    };
    match source.display_suffix() {
        Some(s) => format!("{} {s}", word.trim_end()),
        None => word,
    }
}

/// A name from the game's files with its words apart: `StandardBasicStraight` → `Standard Basic Straight`.
pub fn readable(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    let mut prev = ' ';
    for c in name.chars() {
        let c = if c == '_' { ' ' } else { c };
        if c.is_ascii_uppercase() && prev.is_ascii_lowercase() {
            out.push(' ');
        }
        out.push(c);
        prev = c;
    }
    out
}

/// A raw time as the game's timer shows it (§2.5).
pub fn time_text(raw: i32) -> String {
    HudTime::from_raw(raw).to_string()
}

/// The medals' colours, and the author's.
const AUTHOR: [u8; 3] = [90, 200, 120];
pub const GOLD: [u8; 3] = [240, 200, 60];
pub const SILVER: [u8; 3] = [190, 195, 205];
pub const BRONZE: [u8; 3] = [205, 135, 80];

/// A platform medal's goal. Only a track of the visitor's own can lack one.
fn retries(goal: Option<i32>) -> String {
    match goal {
        None => NOT_SET.to_owned(),
        Some(0) => "no retries".to_owned(),
        Some(1) => "1 retry or none".to_owned(),
        Some(n) => format!("{n} retries or fewer"),
    }
}

/// A goal that nobody has set.
const NOT_SET: &str = "not set";

/// A medal goal: name, what it takes, colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub medal: &'static str,
    pub text: String,
    pub color: [u8; 3],
}

/// The medal goals and a sentence on how they are judged. The game compares race and puzzle times strictly
/// (`RaceResultScreen::getRaceMedal`, `getPuzzleMedal`: `time < target`) and retries inclusively
/// (`getPlatformMedal`: `retries <= target`; `src/menus/race_result_screens.cpp:577-654`).
pub fn goals(m: &Medals) -> Option<(&'static str, Vec<Goal>)> {
    let goal = |medal, text, color| Goal { medal, text, color };
    match *m {
        Medals::Race {
            author,
            gold,
            silver,
            bronze,
        } => {
            let ghost = |v: Option<u32>| {
                v.map_or_else(
                    || "unknown".to_owned(),
                    |t| time_text(i32::try_from(t).unwrap_or(i32::MAX)),
                )
            };
            Some((
                RACE_GOALS,
                vec![
                    goal("Author", time_text(author), AUTHOR),
                    goal("Gold", ghost(gold), GOLD),
                    goal("Silver", ghost(silver), SILVER),
                    goal("Bronze", ghost(bronze), BRONZE),
                ],
            ))
        }
        Medals::Platform {
            gold_retries,
            silver_retries,
            bronze_retries,
        } => Some((
            PLATFORM_GOALS,
            vec![
                goal("Gold", retries(gold_retries), GOLD),
                goal("Silver", retries(silver_retries), SILVER),
                goal("Bronze", retries(bronze_retries), BRONZE),
            ],
        )),
        Medals::Puzzle {
            gold,
            silver,
            bronze,
        } => Some((
            "Finish your track faster than a time to win its medal.",
            vec![
                goal("Gold", time_text(gold), GOLD),
                goal("Silver", time_text(silver), SILVER),
                goal("Bronze", time_text(bronze), BRONZE),
            ],
        )),
        Medals::None => None,
    }
}

const RACE_GOALS: &str = "Finish faster than a time to win its medal.";
const PLATFORM_GOALS: &str =
    "Time doesn't matter here: medals count how often you go back to a checkpoint.";

/// The goals stored in a track of the visitor's own, as they are: the game never works them out again (custom-tracks.md §3).
/// `None` when there are none, because nobody has finished the track.
pub fn own_goals(h: &TrackHeader) -> Option<(&'static str, Vec<Goal>)> {
    let colors = [AUTHOR, GOLD, SILVER, BRONZE];
    let goals = |names: [&'static str; 4], texts: [String; 4]| {
        let all = names.into_iter().zip(texts).zip(colors);
        all.map(|((medal, text), color)| Goal { medal, text, color })
            .collect()
    };
    if h.medals() == Medals::None {
        return None;
    }
    let none = || NOT_SET.to_owned();
    if h.is_platform {
        let r = &h.retries;
        let best = RetryGoals::shown(r.author).map_or_else(none, |n| match n {
            0 => "no retries".into(),
            1 => "1 retry".into(),
            n => format!("{n} retries"),
        });
        let goal = |n| retries(RetryGoals::shown(n).map(i32::from));
        let texts = [best, goal(r.gold), goal(r.silver), goal(r.bronze)];
        let names = ["Author's best", "Gold", "Silver", "Bronze"];
        return Some((PLATFORM_GOALS, goals(names, texts)));
    }
    let t = &h.times;
    let texts = [t.author, t.gold, t.silver, t.bronze].map(|raw| {
        if raw < 0 {
            return format!("below zero (raw {raw})");
        }
        TimeGoals::shown(raw).map_or_else(none, |t| t.to_string())
    });
    Some((
        RACE_GOALS,
        goals(["Author", "Gold", "Silver", "Bronze"], texts),
    ))
}

/// What [`curiosities`] says of a track without a start.
pub const NO_START: &str = "This track has no start line.";

/// Things about a track worth pointing out: overlapping blocks, several finish lines, a one-lap circuit.
pub fn curiosities(track: &Track) -> Vec<String> {
    let p = &track.placement;
    let mut out = Vec::new();
    // A finish on the start piece is the usual circuit line; more than one line in all is unusual.
    if p.finish.len() > 1 {
        out.push(format!("This track has {} finish lines.", p.finish.len()));
    }
    if !p.overlaps.is_empty() {
        let mut blocks: Vec<usize> = p.overlaps.iter().flat_map(|c| c.pieces.clone()).collect();
        blocks.sort_unstable();
        blocks.dedup();
        out.push(format!(
            "{} blocks overlap: they fill the same {} of the building grid. The game draws them all, and so \
             does this view.",
            blocks.len(),
            if p.overlaps.len() == 1 {
                "space".to_owned()
            } else {
                format!("{} spaces", p.overlaps.len())
            }
        ));
    }
    let multilap_start = p
        .start
        .and_then(|i| p.pieces.get(i))
        .is_some_and(|s| s.has_role(Role::Multilap));
    if multilap_start && track.table.lap_count == 1 {
        out.push("It is built as a circuit, but the race is only one lap.".into());
    }
    if p.start.is_none() {
        out.push(NO_START.into());
    }
    out
}

/// What the list shows of a track without placing it: its table's header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub environment: Environment,
    pub laps: u8,
    pub blocks: usize,
    pub author_time: Option<i32>,
}

impl Header {
    pub fn new(t: &TrackTable) -> Self {
        Self {
            environment: t.environment,
            laps: t.lap_count,
            blocks: t.pieces.len(),
            author_time: t.author_time,
        }
    }

    /// The small line under a track's name.
    pub fn summary(&self, kind: TrackKind) -> String {
        let blocks = format!("{} blocks", self.blocks);
        match kind {
            TrackKind::Race => {
                let laps = if self.laps == 1 {
                    String::new()
                } else {
                    format!(" · {} laps", self.laps)
                };
                format!(
                    "author {}{laps} · {blocks}",
                    time_text(self.author_time.unwrap_or(0))
                )
            }
            TrackKind::Puzzle | TrackKind::PuzzleLayout => format!("{blocks} given"),
            TrackKind::Platform | TrackKind::Prebuild => blocks,
        }
    }
}

// --- a puzzle's blocks --------------------------------------------------------------------------------------

/// A block a puzzle gives the player, and how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stock {
    pub id: u8,
    pub count: i32,
}

/// Folder entries visited at most in a puzzle layout (as tmds-core's catalog walk).
const MAX_STOCK_ENTRIES: usize = tmds_core::pieces::MAX_ENTRY_VISITS;

/// The blocks of a puzzle's `-Layout` chunk (§1.4): its `TopFolder` walked depth first, entries
/// `{slot, block table or folder name, stock}` (track-pieces.md §1.2), `slot >> 12` and `stock >> 12`. Entries with
/// a negative slot or no stock are placeholders the editor bar never shows and are left out. The same block in two
/// places would be listed twice, as the editor keeps a stock per slot; none of the ROM's layouts has that (asserted in
/// `rom_tests`).
///
/// # Errors
/// No `TopFolder`, a malformed entry, or more folders or entries than the limits.
pub fn puzzle_stock(ev: &Evaluated) -> Result<Vec<Stock>, String> {
    let folder = |name: &[u8]| -> Option<TableId> {
        match ev.global(name) {
            Some(Value::Table(t)) => Some(t),
            _ => None,
        }
    };
    let top = folder(b"TopFolder").ok_or("no TopFolder table")?;
    let mut out = Vec::new();
    let mut stack = vec![(ev.entries(top), 0usize)];
    let mut visits = 0usize;
    while let Some((it, depth)) = stack.last_mut() {
        let depth = *depth;
        let Some((_, v)) = it.next() else {
            stack.pop();
            continue;
        };
        visits += 1;
        if visits > MAX_STOCK_ENTRIES {
            return Err(format!("more than {MAX_STOCK_ENTRIES} entries"));
        }
        let Value::Table(entry) = v else {
            return Err(format!("a folder entry is a {}", v.type_name()));
        };
        let field = |i: i32| {
            ev.entries(entry)
                .find(|(k, _)| *k == Value::Number(i << 12))
                .map_or(Value::Nil, |(_, v)| v)
        };
        match field(2) {
            Value::String(name) => {
                if depth >= tmds_core::pieces::MAX_FOLDER_DEPTH {
                    return Err("folders nested too deeply".into());
                }
                if let Some(t) = folder(ev.str(name)) {
                    stack.push((ev.entries(t), depth + 1));
                }
            }
            Value::Table(piece) => {
                let id = ev
                    .entries(piece)
                    .find(|(k, _)| *k == Value::Number(1 << 12));
                let Some((_, Value::String(id))) = id else {
                    return Err("a block entry has no id".into());
                };
                let id = parse_id(ev.str(id))?;
                let id = u8::try_from(id).map_err(|_| format!("block id {id} is over 255"))?;
                let (Value::Number(slot), Value::Number(stock)) = (field(1), field(3)) else {
                    return Err(format!("block 0x{id:02x} has no slot or stock"));
                };
                if slot >> 12 >= 0 && stock >> 12 > 0 {
                    out.push(Stock {
                        id,
                        count: stock >> 12,
                    });
                }
            }
            other => return Err(format!("a folder entry holds a {}", other.type_name())),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_and_transforms() {
        let t = ModelTransform {
            translation: [10.0, 0.0, 0.0],
            scale: [2.0, 1.0, 1.0],
            ..ModelTransform::default()
        };
        assert_eq!(apply(&t, [1.0, 2.0, 3.0]), [12.0, 2.0, 3.0]);
        let mut b = None;
        extend_box(&mut b, ([-1.0; 3], [1.0; 3]), &t);
        assert_eq!(b, Some(([8.0, -1.0, -1.0], [12.0, 1.0, 1.0])));
        // The table's quarter turn, not an exact one: (sin, cos) = (4096, 6).
        let m = Mtx43::rot_y(4096, 6);
        assert_eq!(transform(&m).rotation[0], [6.0 / 4096.0, 0.0, -1.0]);
        assert_eq!(
            transform(&m).rotation,
            tr::math::rot_y_fx(4096, 6),
            "tmds-core and tmds-render build the same rotation"
        );
    }

    #[test]
    fn medal_words() {
        let (_, g) = goals(&Medals::Platform {
            gold_retries: Some(0),
            silver_retries: Some(1),
            bronze_retries: Some(5),
        })
        .expect("platform goals");
        let texts: Vec<&str> = g.iter().map(|g| g.text.as_str()).collect();
        assert_eq!(
            texts,
            ["no retries", "1 retry or none", "5 retries or fewer"]
        );
        // A goal that is not there is no number.
        let (_, g) = goals(&Medals::Platform {
            gold_retries: None,
            silver_retries: Some(4),
            bronze_retries: None,
        })
        .expect("platform goals");
        let texts: Vec<&str> = g.iter().map(|g| g.text.as_str()).collect();
        assert_eq!(texts, ["not set", "4 retries or fewer", "not set"]);
        // Made-up times: 83 s, 90.5 s, and a ghost time past what the timer shows.
        let (_, g) = goals(&Medals::Race {
            author: 83 << 12,
            gold: Some((90 << 12) + 0x800),
            silver: None,
            bronze: Some(u32::MAX),
        })
        .expect("race goals");
        assert_eq!(g[0].text, "1:23.00");
        assert_eq!(g[1].text, "1:30.50");
        assert_eq!(g[2].text, "unknown");
        assert_eq!(g[3].text, time_text(i32::MAX));
        assert_eq!(goals(&Medals::None), None);
    }

    #[test]
    fn words_come_from_the_game_with_an_english_fallback() {
        // A made-up language that knows three of the keys.
        let text = |k: &str| match k {
            "difficultyinsanebutton" => Some("Extra ".to_owned()),
            "daytimedaytimbutton" => Some("Noon".to_owned()),
            "daytimesunsetbutton" => Some(String::new()),
            _ => None,
        };
        let w = Words::new(&text);
        assert_eq!(w.difficulty(Difficulty::Bonus), "Extra");
        assert_eq!(w.difficulty(Difficulty::Easy), "Easy");
        assert_eq!(w.time_of_day(TimeOfDay::Day), "Noon");
        assert_eq!(w.time_of_day(TimeOfDay::Set), "Sunset", "an empty text");
    }

    #[test]
    fn only_races_can_use_their_files_time_of_day() {
        let uses = |k| time_of_day_hint(k).contains("Only Quick Race uses");
        assert!(uses(TrackKind::Race));
        for k in [TrackKind::Platform, TrackKind::Puzzle, TrackKind::Prebuild] {
            assert!(!uses(k), "{k:?}");
        }
    }

    #[test]
    fn the_list_says_whose_time_it_shows() {
        let h = Header {
            environment: Environment::Stadium,
            laps: 3,
            blocks: 40,
            author_time: Some(83 << 12),
        };
        assert_eq!(
            h.summary(TrackKind::Race),
            "author 1:23.00 · 3 laps · 40 blocks"
        );
        assert!(!h.summary(TrackKind::Platform).contains("author"));
    }

    #[test]
    fn file_names_become_words() {
        assert_eq!(readable("StandardBasicStraight"), "Standard Basic Straight");
        assert_eq!(readable("PlatformConnector1_1"), "Platform Connector1 1");
        assert_eq!(readable("GTCurve3"), "GTCurve3");
    }

    #[test]
    fn names() {
        let s = |n: &str| TrackSource::parse(n).expect("a source");
        let text = |k: &str| (k == "DesertEnvironment").then(|| "Dunes ".to_owned());
        assert_eq!(track_name(&s("des/easy/2"), &text), "Dunes B3");
        // No text: the English word.
        assert_eq!(track_name(&s("sta/practice/0"), &text), "Stadium A1");
        assert_eq!(track_name(&s("pla/hard/1"), &text), "Platform D2");
        assert_eq!(
            track_name(&s("tracks/prebuild2"), &text),
            "Rally starter track"
        );
    }
}
