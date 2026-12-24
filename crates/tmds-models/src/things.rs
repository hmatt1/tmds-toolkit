//! What can be saved, put together out of the game's files: a model, a block, a car, a whole track (`docs/studio/models.md` 5).

use std::collections::HashMap;

use tmds_core::cars::{self, CarLibrary, CarParts, Look, Part as CarPart, PoseSource};
use tmds_core::hzc::{Hzc, SurfaceType};
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Catalog, Environment, Piece, collision_file, low_model, model_file};
use tmds_core::tracks::{self as core, Mtx43, Track, TriggerKind, fx};
use tmds_render::math::normalize;
use tmds_render::presets::{Lamps, Preset, apply_lamps};
use tmds_render::{
    Camera, Material, Mesh, ModelTransform, Primitive, PrimitiveKind, RenderModel, Rgb5, Scene,
    Vertex, surface_color, track as sky,
};

use crate::adapter::{self, AdaptCache, LampRule};
use crate::convert::{Converter, Spec, Use, race_config};
use crate::place::{Bounds, extend_box, fx3, transform};
use crate::set::load_set;
use crate::stand::{bounds, remove_stand};
use crate::write::{Export, Light, Part, WriteError, Written, write};

/// Reads a game file by its path in the game.
pub type Read<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// One thing in a file.
#[derive(Clone, Debug)]
pub struct Placed {
    pub name: String,
    /// Which of the models. `None`: only a place with a name.
    pub model: Option<usize>,
    pub transform: ModelTransform,
    /// What it is listed under; empty for nothing.
    pub group: &'static str,
    /// Not shown at first.
    pub aside: bool,
}

/// Something that can be saved.
#[derive(Clone, Debug)]
pub struct Thing {
    pub name: String,
    /// Each once, however often it is there.
    pub models: Vec<RenderModel>,
    pub parts: Vec<Placed>,
    /// The game's light for it.
    pub preset: Preset,
    /// The box around it, without a track's sky and ground.
    pub bounds: Option<Bounds>,
    /// What of it could not be read, and is missing.
    pub problems: Vec<String>,
}

/// Behind the name of a simpler model.
const DISTANCE: &str = " (distance)";
/// Behind the name of what a car drives on.
const COLLISION: &str = " collision";

impl Thing {
    fn new(name: String, preset: Preset) -> Self {
        Self {
            name,
            models: Vec::new(),
            parts: Vec::new(),
            preset,
            bounds: None,
            problems: Vec::new(),
        }
    }

    /// A single model that somebody has converted.
    pub fn of_model(name: String, model: RenderModel, preset: Preset) -> Self {
        let mut out = Self::new(name.clone(), preset);
        out.add(name, model, ModelTransform::default());
        out
    }

    /// Adds a model with its one place.
    fn add(&mut self, name: String, model: RenderModel, at: ModelTransform) {
        if let Some(b) = bounds(&model) {
            extend_box(&mut self.bounds, b, &at);
        }
        self.models.push(model);
        self.place(name, self.models.len() - 1, at, "");
    }

    fn place(&mut self, name: String, model: usize, at: ModelTransform, group: &'static str) {
        self.parts.push(Placed {
            name,
            model: Some(model),
            transform: at,
            group,
            aside: false,
        });
    }

    /// Where the app looks from first.
    pub fn first_look(&self) -> Camera {
        // As the app's `Orbit`.
        let (yaw, pitch, fov_y) = (0.6f32, 0.35f32, 45f32.to_radians());
        let (lo, hi) = self.bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
        let half: [f32; 3] = std::array::from_fn(|k| (hi[k] - lo[k]) * 0.5);
        let radius = tmds_render::math::length(half).max(1e-3);
        let far = radius / (fov_y * 0.5).sin() * 1.05;
        let target: [f32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5);
        let back = [
            pitch.cos() * yaw.sin(),
            pitch.sin(),
            pitch.cos() * yaw.cos(),
        ];
        Camera {
            eye: std::array::from_fn(|k| target[k] + back[k] * far),
            target,
            fov_y,
            near: far * 0.01,
            far: far + radius * 4.0,
            ..Camera::default()
        }
    }

    /// The game's lights for a camera.
    pub fn scene(&self, camera: Camera) -> Scene {
        let mut s = self.preset.scene(camera);
        self.preset.update(&mut s);
        s
    }

    /// The `.glb`, with light and reflections as they are seen from there.
    ///
    /// # Errors
    /// Those of [`write()`].
    pub fn write(&self, light: Light, from: Camera) -> Result<Written, WriteError> {
        let parts = self.parts.iter().map(|p| Part {
            name: p.name.clone(),
            model: p.model.map(|m| &self.models[m]),
            transform: p.transform,
            group: p.group,
            aside: p.aside,
        });
        write(&Export {
            name: &self.name,
            parts: parts.collect(),
            light,
            scene: &self.scene(from),
        })
    }
}

/// `Tracks/Sta/Road` is called `Road`.
fn short(model: &str) -> &str {
    let name = model.rsplit(['/', '\\']).next().unwrap_or(model);
    name.strip_suffix(".nsbmd").unwrap_or(name)
}

fn convert(
    path: &str,
    preset: &Preset,
    lamps: LampRule,
    read: Read<'_>,
) -> Result<RenderModel, String> {
    let fail = |e: String| format!("{path}: {e}");
    let bytes = read(path).ok_or_else(|| fail("not in the game's files".into()))?;
    let set = load_set(path, &bytes, read)?;
    let (none, cache) = (HashMap::new(), &mut AdaptCache::default());
    let a = adapter::adapt_with(&set.files(), preset, lamps, &none, cache);
    let a = a.map_err(|e| fail(e.to_string()))?;
    match a.errors.first().or(set.missing.first()) {
        Some(e) => Err(fail(e.clone())),
        None => Ok(a.model),
    }
}

/// One of the game's model files, by its path.
///
/// # Errors
/// It is not there, or cannot be read.
pub fn model(path: &str, preset: Preset, read: Read<'_>) -> Result<Thing, String> {
    let render = convert(path, &preset, LampRule::ByKind, read)?;
    // Its own name has large and small letters.
    let name = read(path).and_then(|b| Some(Nsbmd::parse(&b).ok()?.model().ok()?.name.to_text()));
    let name = name.filter(|n| !n.is_empty());
    Ok(Thing::of_model(
        name.unwrap_or_else(|| short(path).to_owned()),
        render,
        preset,
    ))
}

/// Which of a block's models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockLook {
    /// As it is built above the ground, with one of its pictures: only balloons have more than one. A block that has no such model stays as it is.
    pub raised: Option<usize>,
    /// The simpler one that the game shows from far away.
    pub distance: bool,
    /// With the shape that cars drive on.
    pub collision: bool,
}

/// A block, its cell's middle at 0. `at`: how it is turned.
///
/// # Errors
/// There is no such block, no such model of it, or a file cannot be read.
pub fn block(
    (env, id): (Environment, u8),
    look: BlockLook,
    at: ModelTransform,
    preset: Preset,
    catalog: &Catalog,
    read: Read<'_>,
) -> Result<Thing, String> {
    let piece: Option<&Piece> = catalog.env(env).pieces.get(&id);
    let piece = piece.ok_or_else(|| format!("{} has no block 0x{id:02x}", env.name()))?;
    let raised = look
        .raised
        .and_then(|i| piece.raised_models(env).into_iter().nth(i));
    let base = raised
        .or_else(|| piece.ground_model(env))
        .ok_or("this block has no model")?;
    let mut name = short(&base).to_owned();
    let mut path = model_file(&base).to_ascii_lowercase();
    if look.distance {
        path = model_file(&low_model(&base)).to_ascii_lowercase();
        if read(&path).is_none() {
            return Err("this block has no simpler model for the distance".into());
        }
        name += DISTANCE;
    }
    let render = convert(&path, &preset, LampRule::ByKind, read)?;
    let mut out = Thing::new(name.clone(), preset);
    if look.collision {
        let shape = collision(&base, read)?;
        out.models.push(shape);
        out.parts.push(aside(short(&base), 0, at));
    }
    out.add(name, render, at);
    Ok(out)
}

fn aside(name: &str, model: usize, at: ModelTransform) -> Placed {
    Placed {
        name: format!("{name}{COLLISION}"),
        model: Some(model),
        transform: at,
        group: "",
        aside: true,
    }
}

/// The shape that cars drive on, for the model with this name. Its colours say what a car feels there; they are ours.
fn collision(model: &str, read: Read<'_>) -> Result<RenderModel, String> {
    let path = collision_file(model).to_ascii_lowercase();
    let bytes = read(&path).ok_or_else(|| format!("{path}: not in the game's files"))?;
    let shape = Hzc::parse(&bytes).map_err(|e| format!("{path}: {e}"))?;
    Ok(collision_model(&shape))
}

fn collision_model(shape: &Hzc) -> RenderModel {
    let mut out = RenderModel::default();
    let mut kinds: Vec<i16> = Vec::new();
    for (t, corners) in shape.triangles.iter().enumerate() {
        let kind = shape.surface(t);
        let i = kinds.iter().position(|k| *k == kind).unwrap_or_else(|| {
            let name = SurfaceType::from_value(kind).map_or("No surface", SurfaceType::name);
            kinds.push(kind);
            out.materials.push(Material {
                name: name.into(),
                light_mask: 0,
                emission: Rgb5::BLACK,
                render_back: true,
                ..Material::default()
            });
            out.meshes.push(Mesh {
                name: name.into(),
                material: kinds.len() - 1,
                primitives: vec![Primitive {
                    kind: PrimitiveKind::Triangles,
                    vertices: Vec::new(),
                }],
                ..Mesh::default()
            });
            kinds.len() - 1
        });
        let [r, g, b, _] = surface_color(kind).map(|v| v >> 3);
        let vertices = corners.map(|c| Vertex {
            position: fx3(shape
                .vertices
                .get(usize::from(c))
                .copied()
                .unwrap_or_default()),
            color: Some(Rgb5::new(r, g, b)),
            ..Vertex::default()
        });
        out.meshes[i].primitives[0].vertices.extend(vertices);
    }
    out
}

/// What is behind a car's name in each of its looks.
fn look_name(look: Look) -> &'static str {
    match look {
        Look::RaceNear => "",
        Look::RaceFar => DISTANCE,
        Look::Shop => " (shop)",
        Look::SkinSelect => " (choosing a skin)",
    }
}

/// A car in one of its 16 skins, from 0 on, on the ground at 0. The one of a race has its wheels as parts, which turn around their own middle. Its shadow is no
/// surface, but a space in which the console darkens the ground, so it is left out. `stand`: with the one that belongs to [`Look::SkinSelect`].
///
/// # Errors
/// There is no such skin, or a file cannot be read.
pub fn car(
    (car, skin, look): (Environment, u8, Look),
    stand: bool,
    preset: Preset,
    library: &CarLibrary,
    read: Read<'_>,
) -> Result<Thing, String> {
    let is_race = matches!(look, Look::RaceNear | Look::RaceFar);
    let at = if is_race {
        let rest = library.rest_pose(car).map_err(|e| e.to_string())?;
        let pose = rest.pose(rest.level_matrix([0; 3]));
        let parts = library.rig(car).assemble(&pose, PoseSource::Physics);
        parts.map_err(|e| e.to_string())?
    } else {
        CarParts {
            body: Mtx43::IDENTITY,
            ..CarParts::default()
        }
    };
    let name = format!("{} car, skin {}{}", car.name(), skin + 1, look_name(look));
    let mut out = Thing::new(name, preset);
    let mut files: Vec<String> = Vec::new();
    for p in cars::look_parts(car, skin, look).map_err(|e| e.to_string())? {
        if p.part == CarPart::Shadow {
            continue;
        }
        let path = model_file(&p.model).to_ascii_lowercase();
        let place = transform(at.matrix(p.part));
        if let Some(known) = files.iter().position(|f| *f == path) {
            out.place(p.part.name(), known, place, "");
            continue;
        }
        let mut render = convert(&path, &preset, LampRule::None, read)?;
        if is_race {
            let lamps = Lamps::race_car_at_rest(car == Environment::Desert);
            apply_lamps(&lamps, &mut render.materials);
        } else if look == Look::SkinSelect && !stand {
            remove_stand(&mut render);
        }
        files.push(path);
        out.add(p.part.name(), render, place);
    }
    Ok(out)
}

/// Which of a track's models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackLook {
    /// The simpler ones that the game shows from far away, where a block has one.
    pub distance: bool,
    /// With the shapes that cars drive on.
    pub collision: bool,
}

/// The models of a track, each once.
struct Stock<'a> {
    out: Thing,
    known: HashMap<Spec, Option<usize>>,
    converter: Converter,
    colours: (tmds_render::presets::RaceConfig, Rgb5),
    read: Read<'a>,
}

impl Stock<'_> {
    /// `None`: it cannot be read, which is said once.
    fn model(&mut self, name: &str, usage: Use) -> Option<usize> {
        let spec = Spec {
            path: model_file(name).to_ascii_lowercase(),
            usage,
        };
        if let Some(known) = self.known.get(&spec) {
            return *known;
        }
        let made = self.converter.convert(self.colours, &spec, self.read);
        let i = match made {
            Ok(c) => {
                self.out.problems.extend(c.problems);
                self.out.models.push(c.model);
                Some(self.out.models.len() - 1)
            }
            Err(e) => {
                self.out.problems.push(e);
                None
            }
        };
        self.known.insert(spec, i);
        i
    }

    fn put(&mut self, name: String, model: Option<usize>, at: ModelTransform, group: &'static str) {
        if let Some(m) = model {
            self.out.place(name, m, at, group);
        }
    }
}

/// A whole track at a time of day, each block an object at its place. Blocks of a kind share their model.
pub fn track(
    name: String,
    on: &Track,
    scene: &core::Scene,
    look: TrackLook,
    read: Read<'_>,
) -> Thing {
    let config = race_config(&scene.preset);
    let [r, g, b] = scene.ground.color5;
    let mut s = Stock {
        out: Thing::new(name, Preset::Race(config)),
        known: HashMap::new(),
        converter: Converter::default(),
        colours: (config, Rgb5::new(r, g, b)),
        read,
    };
    if look.distance {
        s.out.name += DISTANCE;
    }
    let still = ModelTransform::default();
    let mut shapes: HashMap<String, Option<usize>> = HashMap::new();
    let mut under: Vec<Placed> = Vec::new();
    // By their numbers in the track's file.
    let mut pieces: Vec<(usize, &core::PlacedPiece)> =
        on.placement.pieces.iter().enumerate().collect();
    pieces.sort_by_key(|(_, p)| p.file_index);
    let mut pillars = 0;
    for (i, p) in pieces {
        let mut all = vec![(
            &p.model,
            &p.low_model,
            &p.matrix,
            &p.collision_name,
            "Blocks",
            0,
        )];
        for q in &p.pillars {
            pillars += 1;
            all.push((
                &q.model,
                &q.low_model,
                &q.matrix,
                &q.collision_name,
                "Pillars",
                pillars,
            ));
        }
        for (model, low, matrix, drives_on, group, number) in all {
            let is_block = group == "Blocks";
            let number = if is_block { p.file_index + 1 } else { number };
            let name = format!("{} {number:03}", short(model));
            let at = transform(matrix);
            let low = low.as_ref().filter(|_| look.distance);
            // Only the full model has lamps.
            let is_start = is_block && on.placement.start == Some(i) && low.is_none();
            let usage = if is_start { Use::StartGate } else { Use::Model };
            let m = s.model(low.unwrap_or(model), usage);
            if let Some(b) = m.and_then(|m| bounds(&s.out.models[m])) {
                extend_box(&mut s.out.bounds, b, &at);
            }
            s.put(name.clone(), m, at, group);
            let Some(drives_on) = drives_on.as_ref().filter(|_| look.collision) else {
                continue;
            };
            let shape = *shapes.entry(drives_on.clone()).or_insert_with(|| {
                let made = collision(drives_on, read);
                let made = made.map_err(|e| s.out.problems.push(e)).ok()?;
                s.out.models.push(made);
                Some(s.out.models.len() - 1)
            });
            under.extend(shape.map(|m| aside(&name, m, at)));
        }
    }
    s.out.parts.extend(under);
    for (i, w) in scene.surroundings.iter().enumerate() {
        let name = format!("{} {}", short(&w.model), i + 1);
        let m = s.model(&w.model, Use::Model);
        s.put(name, m, transform(&w.matrix), "Surroundings");
    }
    let ground = s.model(&scene.ground.texture_model, Use::Ground);
    s.put("Ground".into(), ground, still, "");
    // In the game it goes along with the camera. Here it is around the middle of the track.
    let (lo, hi) = s.out.bounds.unwrap_or_default();
    let middle = [(lo[0] + hi[0]) * 0.5, 0.0, (lo[2] + hi[2]) * 0.5];
    let (sin, cos) = fx::sin_cos_folded(scene.sky.start_angle).unwrap_or((0, 4096));
    let dome = s.model(&scene.sky.model, Use::Sky);
    s.put("Sky".into(), dome, sky::sky_transform(middle, sin, cos), "");
    s.out.parts.extend(lines(on));
    s.out
}

/// The start, the checkpoints and the finish, by the numbers that the app shows.
fn lines(on: &Track) -> Vec<Placed> {
    let place = |name: String, m: &Mtx43| {
        let mut at = transform(m);
        // Their rows are as long as the line is wide and high.
        at.rotation = at.rotation.map(normalize);
        Placed {
            name,
            model: None,
            transform: at,
            group: "Lines",
            aside: false,
        }
    };
    let start = on.start.as_ref();
    let mut out: Vec<Placed> = start
        .map(|s| place("Start".into(), &s.matrix))
        .into_iter()
        .collect();
    let mut finishes = 0;
    for t in &on.placement.triggers {
        let name = match t.kind {
            TriggerKind::Checkpoint { number } => format!("Checkpoint {}", u32::from(number) + 1),
            TriggerKind::Finish => {
                finishes += 1;
                match finishes {
                    1 => "Finish".to_owned(),
                    n => format!("Finish {n}"),
                }
            }
        };
        out.push(place(name, &t.matrix));
    }
    out
}
