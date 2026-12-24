//! What the renderer draws as a `.glb` (`docs/studio/models.md`).
//!
//! Every formula is the renderer's own (`tmds_render::formula`), worked out here for each corner, as the DS does. What other
//! programs cannot know is written beside it as `extras.tmds`, so that nothing is lost when we read the file again.

use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};
use tmds_render::formula::{self, LightingMaterial};
use tmds_render::math::{
    IDENTITY3, Mat3, cross, length, look_at, mul3, normalize, sub, transform_dir, transform_point,
    upper3,
};
use tmds_render::{
    Material, MaterialTexture, Mesh, ModelTransform, PolygonMode, RenderModel, Rgb5, RgbaTexture,
    Scene, TexGen, Vertex, validate_model,
};

use crate::colour::to_linear;
use crate::glb::Bin;
use crate::{LIFT, png};

/// Something to save: one or several models, each at its place.
pub struct Export<'a> {
    pub name: &'a str,
    pub parts: Vec<Part<'a>>,
    pub light: Light,
    /// Its lights and its camera. The game's lights move with the camera, and so do reflections; in the file both stay as
    /// they are seen from here.
    pub scene: &'a Scene,
}

/// A model at a place. Parts with the same model share it in the file, too.
pub struct Part<'a> {
    pub name: String,
    /// `None`: only a place with a name.
    pub model: Option<&'a RenderModel>,
    pub transform: ModelTransform,
    /// What it is listed under. Empty: nothing.
    pub group: &'a str,
    /// Not shown at first: it is in a second scene of the file, which other programs keep apart or leave out.
    pub aside: bool,
}

/// Who lights the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    /// The game: its light is in the colours, so the model looks the same everywhere.
    Game,
    /// The program that opens the file. Only lamps, and what the game does not light, keep their colours.
    Program,
}

/// A finished file.
#[derive(Debug)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// What is different in it, in sentences.
    pub lost: Vec<String>,
    /// As they are drawn: a shared model counts for every part.
    pub triangles: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("{part}: {source}")]
    Model {
        part: String,
        source: tmds_render::RenderError,
    },
    #[error("{0} is mirrored or bent, which cannot be saved")]
    Transform(String),
    #[error("there is nothing in it that can be seen")]
    Empty,
    #[error("it is too large for a .glb file")]
    TooLarge,
}

/// Whose models they are, in every file.
const COPYRIGHT: &str = "The models and pictures belong to the makers of TrackMania DS.";

/// # Errors
/// A model that the renderer would refuse, a mirrored part, or nothing to see.
pub fn write(e: &Export<'_>) -> Result<Written, WriteError> {
    let mut w = Writer::new(e);
    let mut triangles = 0;
    let mut known: Vec<Known<'_>> = Vec::new();
    // What is seen first, and what is not.
    let mut scenes: [Vec<(&str, Value)>; 2] = [Vec::new(), Vec::new()];
    for p in &e.parts {
        let mut node = node(p).ok_or_else(|| WriteError::Transform(p.name.clone()))?;
        if let Some(model) = p.model {
            let r = p.transform.rotation;
            let same = known
                .iter()
                .find(|(m, turned, _)| std::ptr::eq(*m, model) && *turned == r);
            let mesh = if let Some((_, _, mesh)) = same {
                *mesh
            } else {
                validate_model(model).map_err(|source| WriteError::Model {
                    part: p.name.clone(),
                    source,
                })?;
                let mesh = w.model(&p.name, model, &p.transform);
                known.push((model, r, mesh));
                mesh
            };
            let Some((mesh, n)) = mesh else { continue };
            node["mesh"] = mesh.into();
            triangles += if p.aside { 0 } else { n };
        }
        scenes[usize::from(p.aside)].push((p.group, node));
    }
    if triangles == 0 {
        return Err(WriteError::Empty);
    }
    let mut nodes: Vec<Value> = Vec::new();
    let [seen, aside] = scenes;
    let mut roots = vec![json!({"name": e.name, "nodes": [tree(&mut nodes, e.name, seen)]})];
    if !aside.is_empty() {
        let name = format!("{} collision", e.name);
        roots.push(json!({"name": name, "nodes": [tree(&mut nodes, &name, aside)]}));
    }
    let lost: Vec<String> = w.lost.into_iter().collect();
    let mut d = json!({
        "asset": {
            "version": "2.0",
            "generator": "TrackMania DS toolkit",
            "copyright": COPYRIGHT,
            "extras": {"tmds": {"version": 1, "lost": lost}},
        },
        "scene": 0,
        "scenes": roots,
        "nodes": nodes,
        "meshes": w.meshes,
        "materials": w.materials,
    });
    // An empty list is against the rules.
    for (key, list) in [
        ("textures", w.textures),
        ("images", w.images),
        ("samplers", w.samplers),
    ] {
        if !list.is_empty() {
            d[key] = list.into();
        }
    }
    if w.unlit {
        d["extensionsUsed"] = json!([UNLIT]);
    }
    Ok(Written {
        bytes: w.bin.finish(d).ok_or(WriteError::TooLarge)?,
        lost,
        triangles,
    })
}

/// A model that is in the file, for each way it is turned, since light and reflections depend on that: its place there and its
/// triangles, or None if nothing of it can be seen.
type Known<'a> = (&'a RenderModel, Mat3, Option<(usize, usize)>);

/// Adds what is in a scene: everything under one object with its name, and what has a group under that. One thing alone at 0 is that object. Its number.
fn tree(nodes: &mut Vec<Value>, name: &str, all: Vec<(&str, Value)>) -> usize {
    let root = nodes.len();
    let is_still = |n: &Value| {
        ["translation", "rotation", "scale"]
            .iter()
            .all(|k| n.get(k).is_none())
    };
    if let [("", only)] = &all[..]
        && is_still(only)
    {
        let mut only = only.clone();
        only["name"] = name.into();
        nodes.push(only);
        return root;
    }
    nodes.push(Value::Null);
    // The groups, and which objects are in them.
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    let mut top = Vec::new();
    for (group, node) in all {
        nodes.push(node);
        let i = nodes.len() - 1;
        match groups.iter_mut().find(|(g, _)| *g == group) {
            _ if group.is_empty() => top.push(i),
            Some((_, members)) => members.push(i),
            None => groups.push((group, vec![i])),
        }
    }
    for (group, members) in groups {
        nodes.push(json!({"name": group, "children": members}));
        top.push(nodes.len() - 1);
    }
    nodes[root] = json!({"name": name, "children": top});
    root
}

/// The extension that says: show the colours as they are.
const UNLIT: &str = "KHR_materials_unlit";

/// A part's place. `None` if it is more than turned, moved and scaled.
fn node(p: &Part<'_>) -> Option<Value> {
    let t = &p.transform;
    let mut n = json!({"name": p.name});
    if t.translation != [0.0; 3] {
        n["translation"] = t.translation.to_vec().into();
    }
    if t.scale != [1.0; 3] {
        n["scale"] = t.scale.to_vec().into();
    }
    if t.rotation != IDENTITY3 {
        n["rotation"] = quaternion(&t.rotation)?.to_vec().into();
    }
    let finite = t.translation.iter().chain(&t.scale).all(|v| v.is_finite());
    (finite && !t.swap_culling).then_some(n)
}

/// A turn as glTF writes it (x, y, z, w). The game's matrices have rows for points on their left and are a little off, since its
/// numbers are whole. `None` for what is not a turn.
fn quaternion(m: &Mat3) -> Option<[f32; 4]> {
    let is_turn = (0..3).all(|k| (length(m[k]) - 1.0).abs() < 0.01)
        && length(sub(cross(m[0], m[1]), m[2])) < 0.01;
    if !is_turn {
        return None;
    }
    // Four times the square of each part; the largest is divided by.
    let squares = [
        1.0 + m[0][0] - m[1][1] - m[2][2],
        1.0 - m[0][0] + m[1][1] - m[2][2],
        1.0 - m[0][0] - m[1][1] + m[2][2],
        1.0 + m[0][0] + m[1][1] + m[2][2],
    ];
    let sums = [m[0][1] + m[1][0], m[0][2] + m[2][0], m[1][2] + m[2][1]];
    let differences = [m[1][2] - m[2][1], m[2][0] - m[0][2], m[0][1] - m[1][0]];
    let largest = (0..4).max_by(|&a, &b| squares[a].total_cmp(&squares[b]))?;
    let q = match largest {
        0 => [squares[0], sums[0], sums[1], differences[0]],
        1 => [sums[0], squares[1], sums[2], differences[1]],
        2 => [sums[1], sums[2], squares[2], differences[2]],
        _ => [differences[0], differences[1], differences[2], squares[3]],
    };
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    Some(q.map(|v| v / l))
}

/// Whose colour a mesh's corners have.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Colour {
    /// The light's.
    Light,
    /// Their own.
    Own,
    /// None of their own: the material's, or white.
    Material,
}

impl Colour {
    fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Own => "own",
            Self::Material => "material",
        }
    }
}

/// A corner as it is written.
struct Corner {
    place: [f32; 3],
    normal: Option<[f32; 3]>,
    /// The file has a direction for the light, and the game has none.
    no_direction: bool,
    picture: Option<[f32; 2]>,
    colour: Option<[u16; 3]>,
}

/// What two corners have in common if they are one.
type Same = (
    [u32; 3],
    Option<[u32; 3]>,
    Option<[u32; 2]>,
    Option<[u16; 3]>,
    bool,
);

struct Writer<'a> {
    e: &'a Export<'a>,
    /// From the world to the camera, directions only.
    view: Mat3,
    bin: Bin,
    meshes: Vec<Value>,
    materials: Vec<Value>,
    textures: Vec<Value>,
    images: Vec<Value>,
    samplers: Vec<Value>,
    /// The picture of each image, to find it again.
    pictures: Vec<&'a RgbaTexture>,
    lost: BTreeSet<String>,
    unlit: bool,
}

impl<'a> Writer<'a> {
    fn new(e: &'a Export<'a>) -> Self {
        let c = &e.scene.camera;
        Self {
            e,
            view: upper3(&look_at(c.eye, c.target, c.up)),
            bin: Bin::default(),
            meshes: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            images: Vec::new(),
            samplers: Vec::new(),
            pictures: Vec::new(),
            lost: BTreeSet::new(),
            unlit: false,
        }
    }

    /// A model's place in the file and its triangles; `None` if nothing of it can be seen.
    fn model(
        &mut self,
        name: &str,
        model: &'a RenderModel,
        transform: &ModelTransform,
    ) -> Option<(usize, usize)> {
        let mut primitives = Vec::new();
        let mut triangles = 0;
        for mesh in &model.meshes {
            let Some(material) = model.materials.get(mesh.material) else {
                continue;
            };
            let texture = material.texture.as_ref();
            let texture = texture.and_then(|t| Some((t, model.textures.get(t.texture)?)));
            if let Some((primitive, n)) = self.mesh(mesh, material, texture, transform) {
                primitives.push(primitive);
                triangles += n;
            }
        }
        if primitives.is_empty() {
            return None;
        }
        self.meshes
            .push(json!({"name": name, "primitives": primitives}));
        Some((self.meshes.len() - 1, triangles))
    }

    fn mesh(
        &mut self,
        mesh: &Mesh,
        material: &Material,
        texture: Option<(&MaterialTexture, &'a RgbaTexture)>,
        transform: &ModelTransform,
    ) -> Option<(Value, usize)> {
        let flipped = match (material.render_front, material.render_back) {
            (true, _) => false,
            (false, true) => true,
            (false, false) => return None,
        };
        if material.alpha == 0 {
            return None;
        }
        match material.polygon_mode {
            PolygonMode::Modulate | PolygonMode::Decal => {}
            PolygonMode::Shadow => {
                self.lose("Shadows are not in the file.");
                return None;
            }
            PolygonMode::Toon => self.lose("Cartoon shading is left out."),
        }
        if mesh.billboard {
            self.lose("A picture that always faces you in the game stands still.");
        }
        let all = || mesh.primitives.iter().flat_map(|p| &p.vertices);
        let first = all().next()?;
        let source = |v: &Vertex| match v {
            Vertex {
                lit: true,
                normal: Some(_),
                ..
            } => Colour::Light,
            Vertex { color: Some(_), .. } => Colour::Own,
            _ => Colour::Material,
        };
        let mut colour = source(first);
        if all().any(|v| source(v) != colour) {
            colour = Colour::Own;
            self.lose("A shape that is only partly lit has its light in its colours.");
        }
        let has_normals = all().all(|v| v.normal.is_some());
        // A lamp shines by itself, whoever lights the rest.
        let shines = material.emission != Rgb5::BLACK;
        let lit_here = colour == Colour::Light && self.e.light == Light::Program && !shines;
        let lift = material.depth_equal && has_normals;
        if lift {
            self.lose("What lies exactly on another surface is lifted 2 mm off it.");
        }

        let turned = mul3(&mesh.normal_matrix, &transform.rotation);
        let to_view = if mesh.billboard {
            IDENTITY3
        } else {
            mul3(&turned, &self.view)
        };
        let reflects = texture.is_some_and(|(t, _)| t.envmap);
        if reflects {
            self.lose("Reflections stand still. In the game they move with the view.");
        }
        let lights = self.lights();
        let mut corners: Vec<Corner> = Vec::new();
        let mut index: HashMap<Same, u32> = HashMap::new();
        let mut indices: Vec<u32> = Vec::new();
        for p in &mesh.primitives {
            for polygon in formula::polygon_iter(p.kind, p.vertices.len()) {
                for mut t in polygon.triangles() {
                    if flipped {
                        t.swap(1, 2);
                    }
                    let v = t.map(|i| &p.vertices[i]);
                    let [a, b, c] = v.map(|v| {
                        let [x, y, z, _] = transform_point(v.position, &mesh.matrix);
                        [x, y, z]
                    });
                    // A line or a point: strips have them to get from one place to another.
                    if a == b || b == c || a == c {
                        continue;
                    }
                    let face = normalize(cross(sub(b, a), sub(c, a)));
                    for (v, place) in v.into_iter().zip([a, b, c]) {
                        let raw = v.normal.filter(|_| has_normals);
                        let mut normal = raw.map(|n| transform_dir(n, &mesh.normal_matrix));
                        let no_direction = normal.is_some_and(|n| length(n) < 0.5);
                        if no_direction {
                            normal = Some(face);
                        } else if normal.is_some_and(|n| (length(n) - 1.0).abs() > 0.005) {
                            normal = normal.map(normalize);
                            self.lose("Directions for the light have the length 1.");
                        }
                        let light = || {
                            let n = transform_dir(v.normal.unwrap_or_default(), &to_view);
                            let m = lighting(material);
                            formula::light_vertex(n, &lights, &m, &self.e.scene.shininess_table)
                        };
                        let seen = match source(v) {
                            Colour::Light => light(),
                            Colour::Own => v.color.unwrap_or(Rgb5::WHITE),
                            Colour::Material if material.vertex_color => material.diffuse,
                            Colour::Material => Rgb5::WHITE,
                        };
                        let place = match normal {
                            Some(n) if lift => std::array::from_fn(|k| place[k] + n[k] * LIFT),
                            _ => place,
                        };
                        let picture = texture.map(|(t, image)| {
                            let [s, t] = coordinates(v, t, &to_view);
                            [s / image.width as f32, t / image.height as f32]
                        });
                        let corner = Corner {
                            place,
                            normal,
                            no_direction,
                            picture,
                            colour: (!lit_here).then(|| to_linear(seen)),
                        };
                        let bits = |v: [f32; 3]| v.map(f32::to_bits);
                        let same = (
                            bits(corner.place),
                            corner.normal.map(bits),
                            corner.picture.map(|p| p.map(f32::to_bits)),
                            corner.colour,
                            corner.no_direction,
                        );
                        let next = corners.len() as u32;
                        let i = *index.entry(same).or_insert(next);
                        if i == next {
                            corners.push(corner);
                        }
                        indices.push(i);
                    }
                }
            }
        }
        if corners.is_empty() {
            return None;
        }

        let material = self.material(material, texture, !lit_here);
        let mut attributes =
            json!({"POSITION": self.bin.floats(&each(&corners, |c| Some(c.place)), true)});
        if has_normals {
            let all = each(&corners, |c| c.normal);
            attributes["NORMAL"] = self.bin.floats(&all, false).into();
        }
        if texture.is_some() {
            let all = each(&corners, |c| c.picture);
            attributes["TEXCOORD_0"] = self.bin.floats(&all, false).into();
        }
        if !lit_here {
            let all = each(&corners, |c| c.colour);
            attributes["COLOR_0"] = self.bin.colours(&all).into();
        }
        let mut notes = json!({"colour": colour.name()});
        if !mesh.name.is_empty() {
            notes["shape"] = mesh.name.as_str().into();
        }
        if lift {
            notes["lifted"] = LIFT.into();
        }
        let none = corners.iter().enumerate().filter(|(_, c)| c.no_direction);
        let none: Vec<usize> = none.map(|(i, _)| i).collect();
        if !none.is_empty() {
            notes["no_direction"] = none.into();
        }
        let triangles = indices.len() / 3;
        let primitive = json!({
            "attributes": attributes,
            "indices": self.bin.indices(&indices, corners.len()),
            "material": material,
            "extras": {"tmds": notes},
        });
        Some((primitive, triangles))
    }

    fn lose(&mut self, what: &str) {
        self.lost.insert(what.to_owned());
    }

    /// The lights as the camera sees them.
    fn lights(&self) -> [([f32; 3], Rgb5); 4] {
        self.e
            .scene
            .lights
            .map(|l| (transform_dir(l.direction, &self.view), l.color))
    }

    /// A material's place in the file. `unlit`: its colours are shown as they are.
    fn material(
        &mut self,
        m: &Material,
        texture: Option<(&MaterialTexture, &'a RgbaTexture)>,
        unlit: bool,
    ) -> usize {
        let decal = m.polygon_mode == PolygonMode::Decal;
        let mut notes = json!({
            "dif_amb": m.dif_amb(), "spe_emi": m.spe_emi(), "polygon_attr": m.polygon_attr(),
        });
        let mut base = json!({"metallicFactor": 0.0, "roughnessFactor": 1.0});
        if m.alpha < 31 {
            let alpha = f32::from(m.alpha) / 31.0;
            base["baseColorFactor"] = json!([1.0, 1.0, 1.0, alpha]);
        }
        let (mut holes, mut partly) = (false, false);
        if let Some((t, image)) = texture {
            for p in image.rgba.as_chunks::<4>().0 {
                holes |= p[3] == 0;
                partly |= !matches!(p[3], 0 | 255);
            }
            if decal && (holes || partly) {
                self.lose("A picture laid over a colour hides that colour.");
            }
            base["baseColorTexture"] = json!({"index": self.texture(t, image)});
            if t.envmap {
                notes["reflection"] = t.orig_size.to_vec().into();
            }
        }
        // A picture laid over a colour is as solid as the material, whatever the picture says.
        let mode = if m.alpha < 31 || partly && !decal {
            "BLEND"
        } else if holes && !decal {
            "MASK"
        } else {
            "OPAQUE"
        };
        let mut out = json!({
            "name": m.name,
            "pbrMetallicRoughness": base,
            "alphaMode": mode,
            "doubleSided": m.render_front && m.render_back,
            "extras": {"tmds": notes},
        });
        if unlit {
            self.unlit = true;
            out["extensions"] = json!({UNLIT: {}});
        }
        place(&mut self.materials, out)
    }

    fn texture(&mut self, t: &MaterialTexture, image: &'a RgbaTexture) -> usize {
        let known = self.pictures.iter().position(|p| *p == image);
        let source = known.unwrap_or_else(|| {
            let png = png::write(image.width, image.height, &image.rgba);
            let view = self.bin.file(&png);
            self.images
                .push(json!({"name": image.name, "mimeType": "image/png", "bufferView": view}));
            self.pictures.push(image);
            self.pictures.len() - 1
        });
        let wrap = |repeat, flip| match (repeat, flip) {
            (false, _) => 33071,
            (true, false) => 10497,
            (true, true) => 33648,
        };
        // Whole texels, near and far, as on the DS.
        let sampler = json!({
            "magFilter": 9728, "minFilter": 9728,
            "wrapS": wrap(t.repeat_s, t.flip_s), "wrapT": wrap(t.repeat_t, t.flip_t),
        });
        let sampler = place(&mut self.samplers, sampler);
        place(
            &mut self.textures,
            json!({"source": source, "sampler": sampler}),
        )
    }
}

/// Where `v` is in the list; it is added if it is not there.
fn place(list: &mut Vec<Value>, v: Value) -> usize {
    list.iter().position(|o| *o == v).unwrap_or_else(|| {
        list.push(v);
        list.len() - 1
    })
}

fn each<T>(corners: &[Corner], what: impl Fn(&Corner) -> Option<T>) -> Vec<T> {
    corners.iter().filter_map(what).collect()
}

fn lighting(m: &Material) -> LightingMaterial {
    LightingMaterial {
        diffuse: m.diffuse,
        ambient: m.ambient,
        specular: m.specular,
        emission: m.emission,
        light_mask: m.light_mask,
        shininess_table: m.shininess_table,
    }
}

/// Where a corner is on its picture, in texels, as the shader has it (`texgen`).
fn coordinates(v: &Vertex, t: &MaterialTexture, to_view: &Mat3) -> [f32; 2] {
    let [w, h] = t.orig_size;
    if t.envmap {
        let st = v.texcoord.unwrap_or_else(|| formula::envmap_texcoord(w, h));
        let m = formula::envmap_matrix(w, h, to_view, &t.matrix);
        return v.normal.map_or(st, |n| formula::texgen_vector(n, &m, st));
    }
    let st = v.texcoord.unwrap_or_default();
    match (t.texgen, v.normal) {
        (TexGen::None, _) | (TexGen::Normal, None) => st,
        (TexGen::TexCoord, _) => formula::texgen_texcoord(st, &t.matrix),
        (TexGen::Normal, Some(n)) => formula::texgen_vector(n, &t.matrix, st),
        (TexGen::Vertex, _) => formula::texgen_vector(v.position, &t.matrix, st),
    }
}
