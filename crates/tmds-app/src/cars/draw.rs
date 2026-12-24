//! Drawing cars, without the view: what is uploaded for a car, and its draws for a pose.
//!
//! - [`CarModel`]: the models of one car in one look (`docs/formats/cars.md` §2, §3), uploaded once for all 16 skins:
//!   skins differ only in the picture on the body.
//! - [`Paint`]: that picture for one skin.
//! - [`draws`]: any number of cars, each with its part matrices (`tmds_core::cars::CarRig::assemble`), as draw
//!   instances in the game's draw order. A frame may use the same [`CarModel`] and [`Paint`] any number of times.

use std::collections::HashMap;

use tmds_core::cars::{self, CarParts, Look, Part, STAND_MATERIALS};
use tmds_core::nsbmd::Nsbmd;
use tmds_core::nsbmd::bind::{self, LoadedModel};
use tmds_core::pieces::{Environment, model_file};
use tmds_core::tracks::Mtx43;
use tmds_render::math::transform_point;
use tmds_render::presets::{Lamps, apply_lamps};
use tmds_render::{self as tr, DrawInstance, GpuImage, Preset, formula};

use crate::model_view::adapter::{self, AdaptCache, LampRule};
use crate::model_view::library::load_set;
use crate::tracks::scene::{Bounds, extend_box, transform};

/// Reads a game file by game path.
pub type Read<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// The material that wears the skin (cars.md §7: the only difference between two skins).
const PAINT_MATERIAL: &str = "matt";
/// The stand's floor disc: the car's reflection is below it.
const DISC_MATERIAL: &str = STAND_MATERIALS[1];

/// One model file of a car.
struct File {
    path: String,
    gpu: Option<tr::GpuModel>,
    /// The model's texture that a [`Paint`] replaces.
    paint: Option<usize>,
    bounds: Option<Bounds>,
    triangles: usize,
    /// Textures the game does not find for it: drawn without.
    missing_textures: Vec<String>,
    /// What keeps it, or something of it, out of the picture.
    problems: Vec<String>,
}

struct PartDraw {
    part: Part,
    order: u8,
    /// Index into the files: the two wheels of a side share one.
    file: usize,
}

/// A car in one look, for any skin.
pub struct CarModel {
    files: Vec<File>,
    /// In the game's draw order.
    parts: Vec<PartDraw>,
    /// The materials of cars that can be seen through: of all but the lamps, and of the lamps that are lit. In the models a lamp comes before the body, which
    /// would lie over it here, so the lamps are drawn after the car.
    glass: HashMap<Thin, [CarMaterials; 2]>,
}

/// How a car that can be seen through is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Glass {
    /// 1 to 30, as the console has it.
    alpha: u8,
    /// Two cars with the same one do not shine through each other.
    id: u8,
}

/// A car that can be seen through, with how bright its lamps for braking and for reverse gear are if they are not at rest.
pub type Thin = (Glass, Option<[u8; 2]>);

/// The polygon IDs of cars that can be seen through, two for each: the second one is for its lamps, which would not be drawn over a body with the same one. None
/// of them is used for a car, a shadow or a lamp (2, 3, 47 to 49) or for smoke (10 to 13).
const GLASS_IDS: std::ops::Range<u8> = 14..46;
/// Sets of materials that are kept. More are only there while somebody pulls a slider.
const MOST_GLASS: usize = 128;

impl Glass {
    /// `percent`: how solid it is; `None` if that is all of it. `number`: a car's among the others of the frame.
    pub fn new(percent: u8, number: usize) -> Option<Self> {
        let alpha = (u32::from(percent) * 31 + 50) / 100;
        let pairs = usize::from(GLASS_IDS.end - GLASS_IDS.start) / 2;
        (alpha < 31).then(|| Self {
            alpha: alpha.max(1) as u8,
            id: GLASS_IDS.start + 2 * (number % pairs) as u8,
        })
    }
}

impl CarModel {
    /// Makes the materials for these cars that are not there yet. `lit`: all lamps of a car with these two.
    pub fn need(&mut self, all: &[Thin], lit: impl Fn([u8; 2]) -> Lamps) {
        if self.glass.len() > MOST_GLASS {
            self.glass.retain(|g, _| all.contains(g));
        }
        for thin @ (g, lamps) in all {
            if self.glass.contains_key(thin) {
                continue;
            }
            let CarMaterials(mut files) = match lamps {
                Some(l) => self.materials_with(&lit(*l)),
                None => self.own_materials(),
            };
            for m in files.iter_mut().flatten() {
                let is_lamp = tr::presets::is_lamp_material(&m.name);
                // What is not drawn at all, such as a lamp that is off, stays so.
                if m.alpha > 0 {
                    m.alpha = (u32::from(m.alpha) * u32::from(g.alpha) / 31).max(1) as u8;
                }
                m.polygon_id = g.id + u8::from(is_lamp);
                m.translucent_depth_update = false;
                // It faces outwards. From the other side the car would hide it, and one that can be seen through hides nothing by its depth.
                m.render_back &= !is_lamp;
            }
            // Nothing is drawn with an alpha of 0.
            let only = |lamps: bool| {
                let some = |f: &Vec<tr::Material>| {
                    let mut f = f.clone();
                    let others = f.iter_mut();
                    let others = others.filter(|m| tr::presets::is_lamp_material(&m.name) != lamps);
                    others.for_each(|m| m.alpha = 0);
                    let is_seen = f.iter().any(|m| m.alpha > 0);
                    if is_seen { f } else { Vec::new() }
                };
                CarMaterials(files.iter().map(some).collect())
            };
            self.glass.insert(*thin, [only(false), only(true)]);
        }
    }

    /// Reads, converts and (with a renderer) uploads a look's models with the materials of `preset`. `stand`: with the
    /// display stand that is part of [`Look::SkinSelect`]'s model, and the reflection in it. What cannot be shown is
    /// left out and said by [`CarModel::problems`].
    pub fn load(
        car: Environment,
        look: Look,
        stand: bool,
        preset: &Preset,
        read: Read<'_>,
        mut renderer: Option<&mut tr::Renderer>,
    ) -> Self {
        let mut out = Self {
            files: Vec::new(),
            parts: Vec::new(),
            glass: HashMap::new(),
        };
        // Any skin has the same geometry and materials; 0 always exists, so there is no error.
        for p in cars::look_parts(car, 0, look).unwrap_or_default() {
            let path = model_file(&p.model).to_ascii_lowercase();
            let known = out.files.iter().position(|f| f.path == path);
            let file = known.unwrap_or_else(|| {
                let f = File::load(
                    path,
                    car,
                    look,
                    stand,
                    preset,
                    read,
                    renderer.as_deref_mut(),
                );
                out.files.push(f);
                out.files.len() - 1
            });
            out.parts.push(PartDraw {
                part: p.part,
                order: p.draw_order,
                file,
            });
        }
        out
    }

    /// Leaves out the files whose upload turned out to have failed (on the web that is known later). Whether there were
    /// any.
    pub fn drop_failed(&mut self) -> bool {
        let mut any = false;
        for f in &mut self.files {
            if let Some(e) = f.gpu.as_ref().and_then(|g| g.work().error()) {
                f.gpu = None;
                f.problems.push(format!("{}: {e}", f.path));
                any = true;
            }
        }
        if any {
            self.glass.clear();
        }
        any
    }

    /// What is missing from the picture and why.
    pub fn problems(&self) -> impl Iterator<Item = &str> {
        self.files
            .iter()
            .flat_map(|f| f.problems.iter().map(String::as_str))
    }

    /// Textures the game does not find when it loads these files.
    pub fn missing_textures(&self) -> impl Iterator<Item = &str> {
        self.files
            .iter()
            .flat_map(|f| f.missing_textures.iter().map(String::as_str))
    }

    /// Triangles drawn, without the shadow.
    pub fn triangles(&self) -> usize {
        self.solid().map(|p| self.files[p.file].triangles).sum()
    }

    fn solid(&self) -> impl Iterator<Item = &PartDraw> {
        self.parts.iter().filter(|p| p.part != Part::Shadow)
    }

    /// The body's lowest point, from the car's origin.
    pub fn body_bottom(&self) -> Option<f32> {
        let body = self.parts.iter().find(|p| p.part == Part::Body)?;
        Some(self.files[body.file].bounds?.0[1])
    }

    /// The box around the car in a pose, without its shadow.
    pub fn bounds(&self, parts: &CarParts) -> Option<Bounds> {
        let mut all = None;
        for p in self.solid() {
            if let Some(b) = self.files[p.file].bounds {
                extend_box(&mut all, b, &transform(parts.matrix(p.part)));
            }
        }
        all
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
impl CarModel {
    /// As if the first file's upload had failed.
    pub fn fail_first(&self, error: &str) {
        let gpu = self.files.first().and_then(|f| f.gpu.as_ref());
        gpu.expect("uploaded").work().fail(error.into());
    }

    /// The uploaded materials.
    pub fn materials(&self) -> impl Iterator<Item = &tr::Material> {
        let models = self.files.iter().filter_map(|f| f.gpu.as_ref());
        models.flat_map(|g| g.materials())
    }

    /// How many files there are.
    pub fn files(&self) -> usize {
        self.files.len()
    }

    /// Takes the shadow out of the parts, to compare pictures.
    pub fn take_shadow(&mut self) {
        let i = self.parts.iter().position(|p| p.part == Part::Shadow);
        self.parts.remove(i.expect("a shadow"));
    }

    /// The same for its lamps.
    pub fn take_lamps(&mut self) {
        for g in self.files.iter_mut().filter_map(|f| f.gpu.as_mut()) {
            let all = g.materials_mut().iter_mut();
            let lamps = all.filter(|m| tr::presets::is_lamp_material(&m.name));
            lamps.for_each(|m| m.alpha = 0);
        }
    }
}

impl File {
    fn load(
        path: String,
        car: Environment,
        look: Look,
        stand: bool,
        preset: &Preset,
        read: Read<'_>,
        renderer: Option<&mut tr::Renderer>,
    ) -> Self {
        let mut f = Self {
            path,
            gpu: None,
            paint: None,
            bounds: None,
            triangles: 0,
            missing_textures: Vec::new(),
            problems: Vec::new(),
        };
        let mut model = match f.convert(preset, read) {
            Ok(m) => m,
            Err(e) => {
                f.problems.push(format!("{}: {e}", f.path));
                return f;
            }
        };
        if matches!(look, Look::RaceNear | Look::RaceFar) {
            // Race cars have the lamps' shader whatever lights them here; the car screens have none.
            let lamps = Lamps::race_car_at_rest(car == Environment::Desert);
            apply_lamps(&lamps, &mut model.materials);
        }
        if look == Look::SkinSelect && !stand {
            remove_stand(&mut model);
            f.bounds = bounds(&model);
        }
        f.paint = paint_slot(&model);
        if let Some(t) = f.paint.and_then(|k| model.textures.get_mut(k)) {
            // Every car wears a paint, so skin 0's own needs no room here. Without one it is grey.
            *t = tr::RgbaTexture {
                name: std::mem::take(&mut t.name),
                width: 8,
                height: 8,
                rgba: vec![255; 8 * 8 * 4],
            };
        }
        match tr::validate_model(&model) {
            Ok(s) => f.triangles = s.triangles,
            Err(e) => {
                f.problems.push(format!("{}: {e}", f.path));
                return f;
            }
        }
        if let Some(r) = renderer {
            match r.upload(&model) {
                Ok(m) => f.gpu = Some(m),
                Err(e) => f.problems.push(format!("{}: {e}", f.path)),
            }
        }
        f
    }

    fn convert(&mut self, preset: &Preset, read: Read<'_>) -> Result<tr::RenderModel, String> {
        let bytes = read(&self.path).ok_or("not in the game's files")?;
        let set = load_set(&self.path, &bytes, read)?;
        self.problems.extend(set.missing.iter().cloned());
        let a = adapter::adapt_with(
            &set.files(),
            preset,
            LampRule::None,
            &HashMap::new(),
            &mut AdaptCache::default(),
        )
        .map_err(|e| e.to_string())?;
        let path = &self.path;
        self.problems
            .extend(a.errors.iter().map(|e| format!("{path}: {e}")));
        self.missing_textures = a.unresolved.iter().map(|n| n.to_text()).collect();
        self.bounds = a.bounds;
        Ok(a.model)
    }
}

/// The texture the skin's picture is drawn with.
fn paint_slot(model: &tr::RenderModel) -> Option<usize> {
    model
        .materials
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(PAINT_MATERIAL))
        .and_then(|m| Some(m.texture.as_ref()?.texture))
}

fn bounds(model: &tr::RenderModel) -> Option<Bounds> {
    let mut out: Option<Bounds> = None;
    for m in &model.meshes {
        for v in m.primitives.iter().flat_map(|p| &p.vertices) {
            let [x, y, z, _] = transform_point(v.position, &m.matrix);
            let p = [x, y, z];
            let (lo, hi) = out.get_or_insert((p, p));
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    out
}

/// Takes the display stand out of a `lod0` (cars.md §3.2): its two materials' meshes, and the polygons wholly below the
/// disc, which are the car's reflection.
fn remove_stand(model: &mut tr::RenderModel) {
    let name = |m: &tr::Mesh| {
        let material = model.materials.get(m.material);
        material.map_or("", |m| m.name.as_str())
    };
    let is = |m: &tr::Mesh, what: &str| name(m).eq_ignore_ascii_case(what);
    let y = |m: &tr::Mesh, v: &tr::Vertex| transform_point(v.position, &m.matrix)[1];
    let floor = model
        .meshes
        .iter()
        .filter(|m| is(m, DISC_MATERIAL))
        .flat_map(|m| m.primitives.iter().map(move |p| (m, p)))
        .flat_map(|(m, p)| p.vertices.iter().map(move |v| y(m, v)))
        .fold(f32::NEG_INFINITY, f32::max);
    let mut meshes = Vec::with_capacity(model.meshes.len());
    for m in &model.meshes {
        if STAND_MATERIALS.iter().any(|s| is(m, s)) {
            continue;
        }
        let mut kept = [
            (tr::PrimitiveKind::Triangles, Vec::new()),
            (tr::PrimitiveKind::Quads, Vec::new()),
        ];
        for p in &m.primitives {
            for poly in formula::polygon_iter(p.kind, p.vertices.len()) {
                let corners = || poly.indices().iter().map(|&i| p.vertices[i]);
                if corners().any(|v| y(m, &v) >= floor) {
                    kept[poly.indices().len() - 3].1.extend(corners());
                }
            }
        }
        let primitives = kept
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(kind, vertices)| tr::Primitive { kind, vertices })
            .collect();
        meshes.push(tr::Mesh {
            primitives,
            ..m.clone()
        });
    }
    model.meshes = meshes;
}

/// A skin's picture for the car's body. There are two sizes, which are not interchangeable (cars.md §3.2).
pub struct Paint {
    /// `None` without a GPU, or when it failed.
    pub image: Option<GpuImage>,
    pub error: Option<String>,
}

/// The look whose file holds the paint for `look`: skin select has its own, everything else borrows the race body's.
pub fn paint_source(look: Look) -> Look {
    match look {
        Look::SkinSelect => Look::SkinSelect,
        Look::Shop | Look::RaceNear | Look::RaceFar => Look::RaceNear,
    }
}

impl Paint {
    /// Reads and (with a renderer) uploads a skin's paint for a look.
    pub fn load(
        car: Environment,
        skin: u8,
        look: Look,
        read: Read<'_>,
        renderer: Option<&mut tr::Renderer>,
    ) -> Self {
        let up = read_paint(car, skin, look, read).and_then(|t| {
            let Some(r) = renderer else { return Ok(None) };
            r.upload_texture(&t).map(Some).map_err(|e| e.to_string())
        });
        let (image, error) = match up {
            Ok(image) => (image, None),
            Err(e) => (None, Some(e)),
        };
        let mut p = Self { image, error };
        p.drop_failed();
        p
    }

    /// Lets go of an image whose upload turned out to have failed. Whether it did.
    pub fn drop_failed(&mut self) -> bool {
        let error = self.image.as_ref().and_then(|i| i.work().error());
        let failed = error.is_some();
        if failed {
            self.image = None;
            self.error = error;
        }
        failed
    }
}

/// The texture the game binds to the body's paint material, read from the skin's own model (its name does not follow from
/// the skin's number: cars.md §7).
pub fn read_paint(
    car: Environment,
    skin: u8,
    look: Look,
    read: Read<'_>,
) -> Result<tr::RgbaTexture, String> {
    let model = cars::skin_model(car, skin, paint_source(look)).map_err(|e| e.to_string())?;
    let path = model_file(&model).to_ascii_lowercase();
    let fail = |e: String| format!("{path}: {e}");
    let bytes = read(&path).ok_or_else(|| fail("not in the game's files".into()))?;
    let file = Nsbmd::parse(&bytes).map_err(|e| fail(e.to_string()))?;
    let name = path.as_str();
    let loaded = LoadedModel { name, file: &file };
    let res = bind::resolve_textures(loaded, &[]).map_err(|e| fail(e.to_string()))?;
    let materials = &file.model().map_err(|e| fail(e.to_string()))?.materials;
    let bound = materials
        .materials
        .iter()
        .position(|m| m.name.to_text().eq_ignore_ascii_case(PAINT_MATERIAL))
        .and_then(|i| res.binding.as_ref()?.materials.get(i));
    let Some((texture, palette_of)) = bound.and_then(|b| Some((b.texture?, b.palette_of))) else {
        return Err(fail(format!(
            "no texture for the material {PAINT_MATERIAL}"
        )));
    };
    let d = res
        .manager
        .decode(&[], &file, texture, palette_of)
        .map_err(|e| fail(e.to_string()))?;
    Ok(tr::RgbaTexture {
        name: format!("{} skin {skin}", car.name()),
        width: d.width as u32,
        height: d.height as u32,
        rgba: d.rgba,
    })
}

/// The part matrices of the looks that are one model standing at the origin ([`Look::SkinSelect`], [`Look::Shop`]).
pub fn whole_car() -> CarParts {
    CarParts {
        body: Mtx43::IDENTITY,
        ..CarParts::default()
    }
}

/// The materials of one car among others that share a [`CarModel`]: by file, as many as the file's model has.
pub struct CarMaterials(Vec<Vec<tr::Material>>);

impl CarModel {
    /// The model's materials with other lamps (cars.md §2.6: a race car that brakes, or a ghost, which never does).
    pub fn materials_with(&self, lamps: &Lamps) -> CarMaterials {
        let CarMaterials(mut files) = self.own_materials();
        files.iter_mut().for_each(|own| apply_lamps(lamps, own));
        CarMaterials(files)
    }

    fn own_materials(&self) -> CarMaterials {
        let own = |f: &File| {
            let gpu = f.gpu.as_ref();
            gpu.map_or(Vec::new(), |g| g.materials().to_vec())
        };
        CarMaterials(self.files.iter().map(own).collect())
    }
}

/// One car to draw.
#[derive(Clone, Copy)]
pub struct CarDraw<'a, 'p> {
    pub model: &'a CarModel,
    /// Grey without one.
    pub paint: Option<&'a GpuImage>,
    /// Where its parts are ([`whole_car`] for the looks of the car screens).
    pub parts: &'p CarParts,
    /// Its own materials instead of the model's, which has the lamps of a car at rest.
    pub materials: Option<&'a CarMaterials>,
    /// With its shadow (if the look has one), which needs something to fall on.
    pub shadow: bool,
    /// It can be seen through ([`CarModel::need`]), and from where it is seen. Such a car is drawn whole, after everything else, and not part by part with
    /// the others. Only its shadow is where all shadows are: a shadow darkens no car, and goes by what was drawn before it. After a car that can be seen
    /// through it would leave out the ground behind that.
    pub glass: Option<(Thin, [f32; 3])>,
}

/// The order of what is drawn last.
const LAST: u8 = u8::MAX;

/// The draws of any number of cars in the game's order (cars.md §2.7), each with its `drawOrder`, by which a caller can put
/// them among other draws of the same layer. Cars at the same value keep the order they are given in.
pub fn draws<'a, 'p>(
    cars: impl IntoIterator<Item = CarDraw<'a, 'p>>,
) -> Vec<(u8, DrawInstance<'a>)> {
    let mut out = Vec::new();
    for c in cars {
        let glass = c.glass.and_then(|(g, _)| c.model.glass.get(&g));
        let mut parts: Vec<&PartDraw> = c.model.parts.iter().collect();
        if let Some((_, eye)) = c.glass {
            // Of such a car the first part at a place is the one that is seen, so the nearest comes first.
            parts.sort_by_cached_key(|p| {
                let at = c.parts.matrix(p.part).m[3].map(|v| v as f32 / 4096.0);
                let far: f32 = (0..3).map(|k| (at[k] - eye[k]).powi(2)).sum();
                (far * 1024.0) as i64
            });
        }
        for p in &parts {
            let f = &c.model.files[p.file];
            let shadow = p.part == Part::Shadow;
            let Some(gpu) = f.gpu.as_ref().filter(|_| c.shadow || !shadow) else {
                continue;
            };
            // Those of another model, or from before this one was loaded, are not for it.
            let whole = glass.map(|[whole, _]| whole);
            let own = whole.or(c.materials).and_then(|m| m.0.get(p.file));
            let materials = own.filter(|m| m.len() == gpu.materials().len());
            let is_last = glass.is_some() && !shadow;
            let instance = DrawInstance {
                materials: materials.map(Vec::as_slice),
                texture: f.paint.zip(c.paint),
                shadow,
                // It has no depth of its own, and a trail behind it would be painted over it.
                hides_ribbons: is_last,
                ..DrawInstance::new(gpu, transform(c.parts.matrix(p.part)))
            };
            out.push((if is_last { LAST } else { p.order }, instance));
        }
        for p in parts {
            let lamps = glass.and_then(|[_, lamps]| lamps.0.get(p.file));
            let gpu = c.model.files[p.file].gpu.as_ref();
            if let (Some(gpu), Some(lamps)) = (gpu, lamps)
                && lamps.len() == gpu.materials().len()
            {
                let instance = DrawInstance {
                    materials: Some(lamps),
                    ..DrawInstance::new(gpu, transform(c.parts.matrix(p.part)))
                };
                out.push((LAST, instance));
            }
        }
    }
    // Stable, as the game's.
    out.sort_by_key(|(order, _)| *order);
    out
}

/// A round plate at height 0 for a car to stand on and its shadow to fall on, seen from above only. Not from the game.
pub fn ground(radius: f32, color: tr::Rgb5) -> tr::RenderModel {
    const CORNERS: usize = 64;
    let vertices = (0..CORNERS * 3).map(|i| {
        // Triangles from the middle, counter-clockwise from above.
        let r = if i % 3 == 0 { 0.0 } else { radius };
        let step = i / 3 + usize::from(i % 3 == 2);
        let (s, c) = (step as f32 / CORNERS as f32 * std::f32::consts::TAU).sin_cos();
        tr::Vertex {
            position: [r * s, 0.0, r * c],
            color: Some(color),
            ..tr::Vertex::default()
        }
    });
    tr::RenderModel {
        meshes: vec![tr::Mesh {
            primitives: vec![tr::Primitive {
                kind: tr::PrimitiveKind::Triangles,
                vertices: vertices.collect(),
            }],
            ..tr::Mesh::default()
        }],
        materials: vec![tr::Material {
            name: "ground".into(),
            light_mask: 0,
            ..tr::Material::default()
        }],
        textures: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(material: usize, quads: &[[[f32; 3]; 4]]) -> tr::Mesh {
        let vertices = quads.iter().flatten().map(|p| tr::Vertex {
            position: *p,
            ..Default::default()
        });
        tr::Mesh {
            material,
            primitives: vec![tr::Primitive {
                kind: tr::PrimitiveKind::Quads,
                vertices: vertices.collect(),
            }],
            ..Default::default()
        }
    }

    fn wall(lo: f32, hi: f32) -> [[f32; 3]; 4] {
        [
            [0.0, lo, 0.0],
            [1.0, lo, 0.0],
            [1.0, hi, 0.0],
            [0.0, hi, 0.0],
        ]
    }

    #[test]
    fn the_stand_and_the_reflection_are_taken_out() {
        let material = |n: &str| tr::Material {
            name: n.into(),
            ..Default::default()
        };
        let disc = [
            [-3.0, 0.25, 3.0],
            [3.0, 0.25, 3.0],
            [3.0, 0.25, -3.0],
            [-3.0, 0.25, -3.0],
        ];
        let mut m = tr::RenderModel {
            materials: vec![
                material("White"),
                material("podiumshadow"),
                material("matt"),
            ],
            meshes: vec![
                mesh(0, &[wall(-1.0, 6.0)]),
                mesh(1, &[disc]),
                // The car, a part that reaches below the disc, and the reflection.
                mesh(2, &[wall(0.25, 1.0), wall(0.2, 0.5), wall(-0.5, 0.2)]),
            ],
            textures: Vec::new(),
        };
        remove_stand(&mut m);
        assert_eq!(m.meshes.len(), 1);
        assert_eq!(m.meshes[0].material, 2);
        assert_eq!(m.meshes[0].primitives.len(), 1);
        assert_eq!(m.meshes[0].primitives[0].vertices.len(), 8);
        assert_eq!(bounds(&m), Some(([0.0, 0.2, 0.0], [1.0, 1.0, 0.0])));
    }

    #[test]
    fn the_ground_faces_up() {
        let g = ground(5.0, tr::Rgb5::gray(10));
        assert!(tr::validate_model(&g).is_ok());
        let v = &g.meshes[0].primitives[0].vertices;
        for t in v.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|v| v.position);
            let n = tr::math::cross(tr::math::sub(b, a), tr::math::sub(c, a));
            assert!(n[1] > 0.0, "{t:?}");
        }
    }
}
