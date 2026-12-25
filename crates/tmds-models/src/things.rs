//! What can be saved, put together out of the game's files: a model, a block, a car, a whole track (`docs/studio/models.md` 5).

use std::collections::HashMap;

use serde_json::{Value, json};
use tmds_core::cars::{self, CarLibrary, CarParts, Look, Part as CarPart, PoseSource};
use tmds_core::hzc::{Hzc, SurfaceType};
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Catalog, Environment, Piece, collision_file, low_model, model_file};
use tmds_core::tracks::{self as core, Mtx43, Track, TrackSource, TriggerKind, fx};
use tmds_render::math::{length, normalize};
use tmds_render::presets::{Lamps, Preset, apply_lamps};
use tmds_render::{
    Camera, Material, Mesh, ModelTransform, Primitive, PrimitiveKind, RenderModel, Rgb5, Scene,
    Vertex, surface_color, track as sky,
};

use crate::adapter::{self, AdaptCache, LampRule};
use crate::convert::{Converter, Spec, Use, race_config};
use crate::place::{Bounds, extend_box, fx3, transform, turned};
use crate::set::load_set;
use crate::stand::{bounds, remove_stand};
use crate::write::{Export, Layer, Light, Part, WriteError, Written, write};

/// Reads a game file by its path in the game.
pub type Read<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// One thing in a file.
#[derive(Clone, Debug)]
pub struct Placed {
    pub name: String,
    /// Which of the shapes. `None`: only a place with a name.
    pub shape: Option<usize>,
    pub transform: ModelTransform,
    /// What it is listed under; empty for nothing.
    pub group: &'static str,
    pub layer: Layer,
    /// What it is, for whoever reads the file again (`docs/studio/models.md` 2).
    pub note: Value,
}

/// A model with a name that says what it is, and not where it is.
#[derive(Clone, Debug)]
pub struct Shape {
    pub name: String,
    pub model: RenderModel,
}

/// What the game's lights are called in a file (`lit_as`).
pub(crate) const LIT_AS_RACE: &str = "race";
pub(crate) const LIT_AS_NEUTRAL: &str = "neutral";
pub(crate) const LIT_AS_CAR: &str = "car";

/// Something that can be saved.
#[derive(Clone, Debug)]
pub struct Thing {
    pub name: String,
    /// What all of it is, if it has several parts.
    note: Value,
    /// Each once, however often it is there.
    pub shapes: Vec<Shape>,
    pub parts: Vec<Placed>,
    /// The game's light for it.
    preset: Preset,
    /// The box around what is seen first, without a track's landscape.
    bounds: Option<Bounds>,
    /// What of it could not be read, and is missing.
    pub problems: Vec<String>,
}

impl Thing {
    fn new(name: String, preset: Preset, note: Value) -> Self {
        Self {
            name,
            note,
            shapes: Vec::new(),
            parts: Vec::new(),
            preset,
            bounds: None,
            problems: Vec::new(),
        }
    }

    /// A single model that somebody has converted.
    pub fn of_model(name: String, model: RenderModel, preset: Preset) -> Self {
        let mut out = Self::new(name.clone(), preset, Value::Null);
        let shape = Shape {
            name: name.clone(),
            model,
        };
        let (at, note) = (ModelTransform::default(), json!({"role": "model"}));
        out.add(name, shape, at, Layer::Seen, note);
        out
    }

    /// Adds a shape with its first place.
    fn add(&mut self, name: String, shape: Shape, at: ModelTransform, layer: Layer, note: Value) {
        self.shapes.push(shape);
        self.put(name, self.shapes.len() - 1, at, ("", layer), note);
    }

    /// Adds a layer of a block, called after the thing. `raised`: which of its models above the ground.
    fn add_block(
        &mut self,
        (env, id): (Environment, u8),
        raised: Option<usize>,
        at: ModelTransform,
        layer: Layer,
        model: RenderModel,
    ) {
        let role = if layer == Layer::Seen {
            "block"
        } else {
            layer.role()
        };
        let mut note = json!({"role": role, "block": block_name(env, id), "turn": turn(&at)});
        if let Some(i) = raised {
            note["raised"] = i.into();
        }
        let name = format!("{}{}", self.name, layer.ending());
        let shape = Shape {
            name: name.clone(),
            model,
        };
        self.add(name, shape, at, layer, note);
    }

    fn put(
        &mut self,
        name: String,
        shape: usize,
        at: ModelTransform,
        (group, layer): (&'static str, Layer),
        note: Value,
    ) {
        let is_landscape = matches!(
            note["role"].as_str(),
            Some("surroundings" | "ground" | "sky")
        );
        if layer == Layer::Seen
            && !is_landscape
            && let Some(b) = bounds(&self.shapes[shape].model)
        {
            extend_box(&mut self.bounds, b, &at);
        }
        self.parts.push(Placed {
            name,
            shape: Some(shape),
            transform: at,
            group,
            layer,
            note,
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
        let shape = |i: usize| (self.shapes[i].name.as_str(), &self.shapes[i].model);
        let parts = self.parts.iter().map(|p| Part {
            name: p.name.clone(),
            model: p.shape.map(shape),
            transform: p.transform,
            group: p.group,
            layer: p.layer,
            note: p.note.clone(),
        });
        write(&Export {
            name: &self.name,
            parts: parts.collect(),
            light,
            scene: &self.scene(from),
            lit_as: match self.preset {
                Preset::Race(_) => LIT_AS_RACE,
                Preset::Neutral => LIT_AS_NEUTRAL,
                Preset::CarViewer => LIT_AS_CAR,
            },
            note: self.note.clone(),
        })
    }
}

/// `Tracks/Sta/Road` is called `Road`.
pub(crate) fn short(model: &str) -> &str {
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
    /// Also the simpler one that the game shows from far away.
    pub distance: bool,
    /// Also the shape that cars drive on.
    pub collision: bool,
}

/// The name of a block for programs, as every command has it: `sta/0x07`.
fn block_name(env: Environment, id: u8) -> String {
    format!("{}/0x{id:02x}", env.short_name().to_ascii_lowercase())
}

/// How often something is turned by 90 degrees, as the game counts it. `None` for anything in between.
fn turn(at: &ModelTransform) -> Option<u32> {
    let degrees = turned(&at.rotation)?;
    (degrees % 90 == 0).then_some(degrees / 90)
}

/// The file of the simpler model of the one with this name. `None`: it has none.
pub(crate) fn low_path(base: &str, read: Read<'_>) -> Option<String> {
    let path = model_file(&low_model(base)).to_ascii_lowercase();
    read(&path).map(|_| path)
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
    let above = raised.as_ref().and(look.raised);
    let base = raised
        .or_else(|| piece.ground_model(env))
        .ok_or("this block has no model")?;
    let name = short(&base);
    let mut out = Thing::new(name.to_owned(), preset, Value::Null);
    let mut add = |layer: Layer, model: RenderModel| {
        out.add_block((env, id), above, at, layer, model);
    };
    let path = model_file(&base).to_ascii_lowercase();
    let seen = convert(&path, &preset, LampRule::ByKind, read)?;
    add(Layer::Seen, seen);
    if look.collision {
        add(Layer::Collision, collision(&base, read)?);
    }
    if look.distance {
        let path = low_path(&base, read).ok_or("this block has no simpler model")?;
        let simple = convert(&path, &preset, LampRule::ByKind, read)?;
        add(Layer::Distance, simple);
    }
    Ok(out)
}

/// A block that somebody has changed here: as [`block`], but with these models, near and in the distance. `model`: the game's that it was, by name.
pub(crate) fn changed_block(
    of: (Environment, u8),
    (model, raised): (&str, Option<usize>),
    at: ModelTransform,
    preset: Preset,
    [near, far]: [Option<RenderModel>; 2],
) -> Thing {
    let mut out = Thing::new(short(model).to_owned(), preset, Value::Null);
    for (layer, model) in [(Layer::Seen, near), (Layer::Distance, far)] {
        if let Some(model) = model {
            out.add_block(of, raised, at, layer, model);
        }
    }
    out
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

/// The looks of a car: their names for programs, and what is behind the car's name.
pub(crate) const LOOKS: [(&str, Look, &str); 4] = [
    ("race", Look::RaceNear, ""),
    ("others", Look::RaceFar, " (as others see it)"),
    ("shop", Look::Shop, " (shop)"),
    ("choose", Look::SkinSelect, " (choosing a skin)"),
];

/// What a car in a race is called.
pub(crate) fn car_name(car: Environment, skin: u8) -> String {
    format!("{} car, skin {}", car.name(), skin + 1)
}

/// Which of a car's models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CarLook {
    /// With the stand that belongs to [`Look::SkinSelect`].
    pub stand: bool,
    /// Beside the one of a race also the simpler one, which the game shows of all others.
    pub distance: bool,
}

/// A car in one of its 16 skins, from 0 on, on the ground at 0. The one of a race has its wheels as parts, which turn around their own middle. Its shadow is no
/// surface, but a space in which the console darkens the ground, so it is left out.
///
/// # Errors
/// There is no such skin, or a file cannot be read.
pub fn car(
    (car, skin, look): (Environment, u8, Look),
    with: CarLook,
    preset: Preset,
    library: &CarLibrary,
    read: Read<'_>,
) -> Result<Thing, String> {
    let is_race = |look| matches!(look, Look::RaceNear | Look::RaceFar);
    let at = if is_race(look) {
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
    let words = LOOKS.iter().find(|l| l.1 == look);
    let (word, _, ending) = words.ok_or("there is no such look")?;
    let name = format!("{}{ending}", car_name(car, skin));
    let which = format!("{}/{}", car.name().to_ascii_lowercase(), skin + 1);
    let note = |role: &str| json!({"role": role, "car": which, "look": word});
    let mut out = Thing::new(name.clone(), preset, note("car"));
    let mut files: Vec<String> = Vec::new();
    let mut add = |look: Look, layer: Layer| -> Result<(), String> {
        for p in cars::look_parts(car, skin, look).map_err(|e| e.to_string())? {
            let (role, which) = match p.part {
                CarPart::Shadow => continue,
                CarPart::Body if layer == Layer::Seen => ("body", None),
                CarPart::Body => (layer.role(), None),
                CarPart::Wheel(w) => ("wheel", Some(w.name())),
                CarPart::Hub(w) => ("hub", Some(w.name())),
            };
            let mut note = note(role);
            if let Some(which) = which {
                note["which"] = which.into();
            }
            let path = model_file(&p.model).to_ascii_lowercase();
            let place = transform(at.matrix(p.part));
            if let Some(known) = files.iter().position(|f| *f == path) {
                out.put(p.part.name(), known, place, ("", layer), note);
                continue;
            }
            let mut model = convert(&path, &preset, LampRule::None, read)?;
            if is_race(look) {
                let lamps = Lamps::race_car_at_rest(car == Environment::Desert);
                apply_lamps(&lamps, &mut model.materials);
            } else if look == Look::SkinSelect && !with.stand {
                remove_stand(&mut model);
            }
            // The left wheels share a shape, and so do the right ones.
            let shape = match p.part {
                CarPart::Body => format!("{name}{}", layer.ending()),
                _ => format!("{} {}", car.name(), short(&path)),
            };
            files.push(path);
            let shape = Shape { name: shape, model };
            out.add(p.part.name(), shape, place, layer, note);
        }
        Ok(())
    };
    add(look, Layer::Seen)?;
    if with.distance && look == Look::RaceNear {
        add(Look::RaceFar, Layer::Distance)?;
    }
    Ok(out)
}

/// Which of a track's models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackLook {
    /// Also the simpler ones that the game shows from far away, where a block has one.
    pub distance: bool,
    /// Also the shapes that cars drive on.
    pub collision: bool,
    /// Also the ground, the sky and what stands around the track. They are far larger than it: a program that begins with all of a file in view shows a tiny
    /// track then.
    pub landscape: bool,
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
    /// `shape`: what it is called in the file. `None`: it cannot be read, which is said once.
    fn model(&mut self, name: &str, usage: Use, shape: String) -> Option<usize> {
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
                self.out.shapes.push(Shape {
                    name: shape,
                    model: c.model,
                });
                Some(self.out.shapes.len() - 1)
            }
            Err(e) => {
                self.out.problems.push(e);
                None
            }
        };
        self.known.insert(spec, i);
        i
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
    let mut note = json!({"role": "track", "time_of_day": scene.time_of_day.name()});
    // Only one of the game's. Of a person's own nothing is said.
    let source = on.source.name();
    if TrackSource::parse(&source).is_some() {
        note["track"] = source.into();
    }
    let mut s = Stock {
        out: Thing::new(name, Preset::Race(config), note),
        known: HashMap::new(),
        converter: Converter::default(),
        colours: (config, Rgb5::new(r, g, b)),
        read,
    };
    let mut shapes: HashMap<String, Option<usize>> = HashMap::new();
    // By their numbers in the track's file.
    let mut pieces: Vec<(usize, &core::PlacedPiece)> =
        on.placement.pieces.iter().enumerate().collect();
    pieces.sort_by_key(|(_, p)| p.file_index);
    let mut pillars = 0;
    for (i, p) in pieces {
        let of = block_name(on.table.environment, p.id);
        let number = p.file_index + 1;
        // What is somebody's own is a file of its own already.
        let (model, low) = p.games_models();
        let mut all = vec![(model, low, &p.matrix, &p.collision_name, "Blocks", number)];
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
        for (model, low, matrix, drives_on, group, own_number) in all {
            let is_block = group == "Blocks";
            let at = transform(matrix);
            let put = |s: &mut Stock<'_>, shape: Option<usize>, layer: Layer| {
                let Some(shape) = shape else { return };
                let role = match (layer, is_block) {
                    (Layer::Seen, true) => "block",
                    (Layer::Seen, false) => "pillar",
                    _ => layer.role(),
                };
                // Of a pillar: the block that stands on it.
                let mut note =
                    json!({"role": role, "block": of, "turn": p.rotation, "number": number});
                if !is_block {
                    note["pillar"] = own_number.into();
                }
                let group = if layer == Layer::Seen { group } else { "" };
                let name = format!("{} {own_number:03}{}", short(model), layer.ending());
                s.out.put(name, shape, at, (group, layer), note);
            };
            let is_start = is_block && on.placement.start == Some(i);
            let usage = if is_start { Use::StartGate } else { Use::Model };
            let shape = s.model(model, usage, short(model).to_owned());
            put(&mut s, shape, Layer::Seen);
            if let Some(drives_on) = drives_on.as_ref().filter(|_| look.collision) {
                let shape = *shapes.entry(drives_on.clone()).or_insert_with(|| {
                    let made = collision(drives_on, read);
                    let model = made.map_err(|e| s.out.problems.push(e)).ok()?;
                    let name = format!("{}{}", short(drives_on), Layer::Collision.ending());
                    s.out.shapes.push(Shape { name, model });
                    Some(s.out.shapes.len() - 1)
                });
                put(&mut s, shape, Layer::Collision);
            }
            if let Some(low) = low.as_ref().filter(|_| look.distance) {
                let name = format!("{}{}", short(model), Layer::Distance.ending());
                let shape = s.model(low, Use::Model, name);
                put(&mut s, shape, Layer::Distance);
            }
        }
    }
    if look.landscape {
        landscape(&mut s, scene);
    }
    s.out.parts.extend(lines(on));
    s.out
}

fn landscape(s: &mut Stock<'_>, scene: &core::Scene) {
    let (lo, hi) = s.out.bounds.unwrap_or_default();
    // In the game the sky goes along with the camera. Here it is around the middle of the track.
    let middle = [(lo[0] + hi[0]) * 0.5, 0.0, (lo[2] + hi[2]) * 0.5];
    let (sin, cos) = fx::sin_cos_folded(scene.sky.start_angle).unwrap_or((0, 4096));
    let around = scene.surroundings.iter().enumerate().map(|(i, w)| {
        let (name, at) = (short(&w.model), transform(&w.matrix));
        let of = (&w.model, Use::Model, name.to_owned());
        (
            of,
            format!("{name} {}", i + 1),
            at,
            "Surroundings",
            "surroundings",
        )
    });
    let still = ModelTransform::default();
    let ground = (&scene.ground.texture_model, Use::Ground, "Ground".into());
    let dome = (&scene.sky.model, Use::Sky, "Sky".into());
    let turned = sky::sky_transform(middle, sin, cos);
    let both = [
        (ground, "Ground".into(), still, "", "ground"),
        (dome, "Sky".into(), turned, "", "sky"),
    ];
    let all: Vec<_> = around.chain(both).collect();
    for ((model, usage, shape), name, at, group, role) in all {
        if let Some(shape) = s.model(model, usage, shape) {
            let note = json!({"role": role});
            s.out.put(name, shape, at, (group, Layer::Seen), note);
        }
    }
}

/// How far a line reaches to each side, up and down, in lengths of its matrix's rows (`tracks.md` 5.2).
const REACH: f32 = 0.55;

/// The start, the checkpoints and the finish, by the numbers that the app shows.
fn lines(on: &Track) -> Vec<Placed> {
    let place = |name: String, m: &Mtx43, note: Value| {
        let mut at = transform(m);
        at.rotation = at.rotation.map(normalize);
        Placed {
            name,
            shape: None,
            transform: at,
            group: "Lines",
            layer: Layer::Seen,
            note,
        }
    };
    let mut out: Vec<Placed> = Vec::new();
    if let Some(s) = &on.start {
        let note = json!({"role": "line", "line": "start"});
        out.push(place("Start".into(), &s.matrix, note));
    }
    let mut finishes = 0;
    for t in &on.placement.triggers {
        // Its rows are as long as the line is wide and high. As a stretched object nobody could work with it, so the note says it, to the millimetre.
        let metres = |row: usize| {
            let long = 2.0 * REACH * length(fx3(t.matrix.m[row]));
            f64::from((long * 1000.0).round()) / 1000.0
        };
        let (name, line, number) = match t.kind {
            TriggerKind::Checkpoint { number } => {
                let number = u32::from(number) + 1;
                (format!("Checkpoint {number}"), "checkpoint", number)
            }
            TriggerKind::Finish => {
                finishes += 1;
                let name = match finishes {
                    1 => "Finish".to_owned(),
                    n => format!("Finish {n}"),
                };
                (name, "finish", finishes)
            }
        };
        let note = json!({
            "role": "line", "line": line, "number": number, "width_m": metres(0), "height_m": metres(1),
        });
        out.push(place(name, &t.matrix, note));
    }
    out
}
