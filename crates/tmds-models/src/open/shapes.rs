//! The shapes of a `.glb` from anywhere, with their materials and pictures, as the DS would have them.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;
use tmds_render::math::{IDENTITY3, IDENTITY4};
use tmds_render::{
    Material, MaterialTexture, Mesh, Primitive, PrimitiveKind, RenderModel, Rgb5, RgbaTexture,
    TexGen, Vertex, limits,
};

use super::file::{File, Numbers, floats, index, needed};
use super::objects::{Place, cross, dot, name, note, without_number};
use super::pictures::{self, MAX_PIXELS, Picture, size_here};
use super::{Opening, Result, Said, bad};
use crate::colour::from_linear;
use crate::read::{cut, ours};

/// The most corners of all objects together, each triangle with its own three: what the renderer takes for one model.
pub const MAX_CORNERS: usize = limits::MAX_VERTICES;
/// The most pixels of all pictures here, counted for each shape that has them.
const MAX_TEXELS: usize = 1 << 24;
/// Nothing is farther away than this, in metres.
pub const FARTHEST: f64 = 1e6;
pub const TOO_FAR: &str = "a corner in it is farther away than 1000 km";

/// What becomes of the transparency of a picture's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clear {
    /// It stays.
    Kept,
    /// There is none.
    Solid,
    /// All or nothing, from this share on (of 255).
    Holes(u8),
}

/// A picture that is unpacked, and how large it is in the file.
#[derive(Debug)]
pub struct Unpacked {
    picture: RgbaTexture,
    from: [u32; 2],
}

/// By their places in the file.
pub type Pictures = HashMap<(usize, Clear), Arc<Unpacked>>;

/// What the file itself says of the materials with one name, whatever becomes of that here: by this it is compared with the original.
#[derive(Clone, Debug, Default)]
pub struct InFile {
    /// Its colour, how solid it is (of 31), whether both sides are seen, and whether it is cut out.
    pub looks: BTreeSet<([u8; 3], u8, bool, bool)>,
    /// Our note says that the colours at its corners are the light; which one, and seen from where.
    pub is_light: bool,
    pub lit_as: Option<String>,
    pub from: Option<[f32; 3]>,
    /// The DS's own values for its colours, as they were saved.
    pub values: BTreeSet<[u64; 2]>,
}

/// Whose colour the corners have.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Colour {
    /// The game's light's.
    Light,
    /// That in the file.
    Own,
    /// The material's.
    Material,
}

/// A picture on a material.
struct On {
    image: usize,
    clear: Clear,
    /// Which of the places at the corners.
    set: usize,
    /// How it is moved, turned and stretched: two rows.
    moved: [[f64; 3]; 2],
    texture: MaterialTexture,
}

/// A material as it is read.
struct Look {
    /// In [`Maker::in_file`].
    name: String,
    material: Material,
    on: Option<On>,
    colour: Colour,
    /// What the corners' colours are multiplied with, as light.
    tint: [f64; 3],
    /// It is a stranger's and lit: one colour for all corners can become the material's.
    can_tint: bool,
    /// What the material's colours were multiplied with.
    by: Rgb5,
}

pub struct Maker<'f, 'a> {
    f: &'f File<'a>,
    how: &'f Opening,
    pub said: Said,
    /// How many pixels may still be unpacked, and kept.
    room: usize,
    texels: usize,
    pub pictures: Pictures,
    /// Those that are in what has been made.
    used: HashSet<(usize, Clear)>,
    /// Of what is seen, and not of simple models for the distance: those have materials with the same names.
    pub in_file: BTreeMap<String, InFile>,
    pub is_seen: bool,
    /// For each model and each of its shapes the colours at the corners as the file has them, if it has any.
    pub colours: Vec<Vec<Vec<[u8; 3]>>>,
    /// The same of the shape that is being made.
    raw: Vec<[u8; 3]>,
    /// For each model and each of its shapes the colour that somebody has given to its material, if it is not in the corners.
    pub tints: Vec<Vec<Rgb5>>,
}

/// How many corners a shape has once each triangle has its own three, and how many pieces, those without a surface as well.
pub fn count(f: &File<'_>, mesh: usize) -> Result<[usize; 2]> {
    let mut all = 0usize;
    let pieces = primitives(f.item("meshes", mesh)?)?;
    for p in pieces {
        let n = match index(p, "indices")? {
            Some(i) => needed(f.item("accessors", i)?, "count")?,
            None => needed(
                f.item("accessors", needed(&p["attributes"], "POSITION")?)?,
                "count",
            )?,
        };
        let n = match index(p, "mode")?.unwrap_or(4) {
            4 => n,
            5 | 6 => n.saturating_sub(2).saturating_mul(3),
            _ => 0,
        };
        all = all.saturating_add(n);
    }
    Ok([all, pieces.len()])
}

/// "Show the colours as they are."
fn is_unlit(m: &Value) -> bool {
    m["extensions"].get("KHR_materials_unlit").is_some()
}

fn primitives(mesh: &Value) -> Result<&[Value]> {
    match mesh["primitives"].as_array() {
        Some(all) if !all.is_empty() => Ok(all),
        _ => bad("a shape in it is empty"),
    }
}

fn shown([r, g, b]: [f64; 3]) -> Rgb5 {
    from_linear([r, g, b].map(|v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16))
}

/// `c`, with `by` over it as the DS lays a colour over another.
fn over(c: Rgb5, by: Rgb5) -> Rgb5 {
    let of = |a: u8, b: u8| ((u32::from(a) * u32::from(b) + 15) / 31) as u8;
    Rgb5::new(of(c.r, by.r), of(c.g, by.g), of(c.b, by.b))
}

fn unit(v: [f64; 3]) -> Option<[f32; 3]> {
    let long = dot(v, v).sqrt();
    // The longest direction that the DS has is 511/512. Such a one stays as it is.
    if (long - 1.0).abs() < 0.006 {
        return Some(v.map(|x| x as f32));
    }
    (long.is_finite() && long > 1e-12).then(|| v.map(|x| (x / long) as f32))
}

impl<'f, 'a> Maker<'f, 'a> {
    pub fn new(f: &'f File<'a>, how: &'f Opening, said: Said, known: Pictures) -> Self {
        Self {
            f,
            how,
            said,
            room: MAX_PIXELS,
            texels: MAX_TEXELS,
            pictures: known,
            used: HashSet::new(),
            in_file: BTreeMap::new(),
            is_seen: true,
            colours: Vec::new(),
            raw: Vec::new(),
            tints: Vec::new(),
        }
    }

    /// Whether the colours at the corners of this material stay as they are.
    fn leaves(&self, name: &str) -> bool {
        self.how.leaves_colours || self.how.painted.contains(name)
    }

    /// A shape. `place`: is worked into its corners. `None`: nothing of it can be seen.
    pub fn model(&mut self, mesh: usize, place: Option<&Place>) -> Result<Option<RenderModel>> {
        let mesh = self.f.item("meshes", mesh)?;
        let title = name(mesh);
        let mut all = primitives(mesh)?.iter();
        self.said.moves |= all.any(|p| p.get("targets").is_some());
        let mut out = RenderModel::default();
        let mut colours = Vec::new();
        let mut tints = Vec::new();
        let mut used: Vec<(usize, Clear, usize)> = Vec::new();
        // Blender has one set of colours for all of a shape. If some of it says that they are the light, they are so under a new material, too.
        let mut light_is_in = false;
        for p in primitives(mesh)? {
            let has_colours = index(&p["attributes"], "COLOR_0")?.is_some();
            if let Some(m) = index(p, "material")?.filter(|_| has_colours) {
                let m = self.f.item("materials", m)?;
                light_is_in |= is_unlit(m) && note(m)["colour"] == "light";
            }
        }
        for p in primitives(mesh)? {
            let has_colours = index(&p["attributes"], "COLOR_0")?.is_some();
            let mut look = match index(p, "material")? {
                Some(m) => self.look(self.f.item("materials", m)?, has_colours)?,
                None => self.look(&Value::Null, has_colours)?,
            };
            if look.can_tint && light_is_in {
                look.can_tint = false;
                if self.leaves(&look.name) {
                    look.colour = Colour::Own;
                    look.material.light_mask = 0;
                }
            }
            let mut size = None;
            if let Some(on) = &mut look.on {
                let slot = used
                    .iter()
                    .find(|(i, c, _)| (*i, *c) == (on.image, on.clear));
                on.texture.texture = match slot {
                    Some((_, _, slot)) => *slot,
                    None => {
                        out.textures.push(self.picture(on.image, on.clear)?);
                        let texels = out.textures.iter().map(|t| t.rgba.len() / 4);
                        if out.textures.len() > limits::MAX_TEXTURES
                            || texels.sum::<usize>() > limits::MAX_TOTAL_TEXELS
                        {
                            return bad(format!(
                                "one shape in it has too many pictures. At most {} can be shown on one, or 16 of 512 x 512",
                                limits::MAX_TEXTURES
                            ));
                        }
                        used.push((on.image, on.clear, out.textures.len() - 1));
                        out.textures.len() - 1
                    }
                };
                let t = &out.textures[on.texture.texture];
                size = Some([t.width, t.height]);
            }
            let Some(vertices) = self.corners(p, &mut look, size, place)? else {
                continue;
            };
            colours.push(std::mem::take(&mut self.raw));
            tints.push(match look.colour {
                Colour::Own => Rgb5::WHITE,
                Colour::Light | Colour::Material => look.by,
            });
            let mut material = look.material;
            material.texture = look.on.map(|on| on.texture);
            out.meshes.push(Mesh {
                name: title.clone(),
                material: out.materials.len(),
                matrix: IDENTITY4,
                normal_matrix: IDENTITY3,
                billboard: false,
                primitives: vec![Primitive {
                    kind: PrimitiveKind::Triangles,
                    vertices,
                }],
            });
            out.materials.push(material);
        }
        if out.meshes.is_empty() {
            return Ok(None);
        }
        self.colours.push(colours);
        self.tints.push(tints);
        Ok(Some(out))
    }

    // --- materials --------------------------------------------------------------------------------------------

    fn look(&mut self, m: &Value, has_colours: bool) -> Result<Look> {
        if self.is_seen {
            self.remember(m)?;
        }
        // A note that somebody has changed so that it makes no sense is none.
        let noted = note(m)["dif_amb"].is_number().then(|| ours(m, None));
        match noted {
            Some(Ok(material)) => self.noted(m, material, has_colours),
            _ => self.elsewhere(m, has_colours),
        }
    }

    /// See [`InFile`].
    fn remember(&mut self, m: &Value) -> Result<()> {
        let base = &m["pbrMetallicRoughness"];
        let [r, g, b, alpha] = floats::<4>(base, "baseColorFactor")?.unwrap_or([1.0; 4]);
        let is_thin = m["alphaMode"] == "BLEND";
        let alpha = if is_thin { alpha } else { 1.0 };
        let solid = (alpha.clamp(0.0, 1.0) * 31.0).round() as u8;
        let all = self.in_file.entry(name_of(m)).or_default();
        let colour = shown([r, g, b]).to_array();
        let is_cut_out = m["alphaMode"] == "MASK";
        all.looks
            .insert((colour, solid, m["doubleSided"] == true, is_cut_out));
        let note = note(m);
        all.is_light |= note["colour"] == "light";
        if let Ok(Some(from)) = floats::<3>(note, "seen_from") {
            all.from = unit(from);
        }
        if let Some(lit_as) = note["lit_as"].as_str() {
            all.lit_as = Some(cut(lit_as));
        }
        if let [Some(a), Some(b)] = ["dif_amb", "spe_emi"].map(|k| note[k].as_u64()) {
            all.values.insert([a, b]);
        }
        Ok(())
    }

    /// One of the game's: the DS's values from our note, and what somebody has changed since.
    fn noted(&mut self, m: &Value, material: Material, has_colours: bool) -> Result<Look> {
        let material = self.how.as_in_the_game(material);
        let is_unlit = is_unlit(m);
        let base = &m["pbrMetallicRoughness"];
        let [r, g, b, alpha] = floats::<4>(base, "baseColorFactor")?.unwrap_or([1.0; 4]);
        let alpha = match m["alphaMode"].as_str() {
            Some("BLEND") => alpha,
            _ => 1.0,
        };
        let mut material = Material {
            // In the file a surface has its front where it is seen.
            render_front: true,
            render_back: m["doubleSided"] == true,
            // What lies on another surface was lifted off it. That stays, so it is in front by itself.
            depth_equal: false,
            ..material
        };
        if (alpha - f64::from(material.alpha) / 31.0).abs() > 0.5 / 31.0 {
            material.alpha = (alpha.clamp(0.0, 1.0) * 31.0).round() as u8;
        }
        let light_is_in = is_unlit && has_colours;
        let name = name_of(m);
        let leaves = self.leaves(&name);
        let colour = match note(m)["colour"].as_str() {
            Some("light") if light_is_in => {
                self.said.has_light_in_it = true;
                if leaves { Colour::Own } else { Colour::Light }
            }
            Some("light") => Colour::Light,
            Some("material") if !(light_is_in && leaves) => Colour::Material,
            // Nobody has said that light is in it, so it stays as it is.
            _ if has_colours => Colour::Own,
            _ => Colour::Material,
        };
        let tint = [r, g, b];
        let by = shown(tint);
        if by != Rgb5::WHITE && colour != Colour::Own {
            for c in [
                &mut material.diffuse,
                &mut material.ambient,
                &mut material.specular,
                &mut material.emission,
            ] {
                *c = over(*c, by);
            }
        }
        let mut on = self.on(&base["baseColorTexture"], Clear::Kept)?;
        if let (Some(on), Some([w, h])) =
            (&mut on, note(m)["reflection"].as_array().map(|l| &l[..]))
        {
            let side = |v: &Value| v.as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(8);
            (on.texture.envmap, on.texture.texgen) = (true, TexGen::Normal);
            on.texture.orig_size = [side(w), side(h)];
        }
        Ok(Look {
            name,
            material,
            on,
            colour,
            tint,
            // Saved for the light of another program, and somebody has painted it: there is no light in that.
            can_tint: has_colours && !is_unlit && colour == Colour::Light,
            by,
        })
    }

    /// A stranger's, or a new one: what glTF says, as near as the DS gets to it.
    fn elsewhere(&mut self, m: &Value, has_colours: bool) -> Result<Look> {
        let older = &m["extensions"]["KHR_materials_pbrSpecularGlossiness"];
        let base = &m["pbrMetallicRoughness"];
        let (factor, picture) = if older.is_object() {
            ("diffuseFactor", &older["diffuseTexture"])
        } else {
            ("baseColorFactor", &base["baseColorTexture"])
        };
        let from = if older.is_object() { older } else { base };
        let [r, g, b, alpha] = floats::<4>(from, factor)?.unwrap_or([1.0; 4]);
        let tint = [r, g, b];
        let is_unlit = is_unlit(m);
        let (alpha, clear) = match m["alphaMode"].as_str() {
            Some("MASK") => {
                let from = m["alphaCutoff"].as_f64().unwrap_or(0.5);
                let share = if alpha > 0.0 { from / alpha } else { 1.1 };
                (
                    1.0,
                    Clear::Holes((share * 255.0).ceil().clamp(0.0, 255.0) as u8),
                )
            }
            Some("BLEND") => (alpha, Clear::Kept),
            _ => (1.0, Clear::Solid),
        };
        self.left_out(m);
        let glow = floats::<3>(m, "emissiveFactor")?.unwrap_or_default();
        let has_picture_of_it = m.get("emissiveTexture").is_some();
        let glow = if has_picture_of_it { [0.0; 3] } else { glow };
        let slot = &self.how.slot;
        let by = shown(tint);
        let material = Material {
            name: name(m),
            diffuse: over(slot.diffuse, by),
            ambient: over(slot.ambient, by),
            specular: Rgb5::BLACK,
            emission: shown(glow),
            vertex_color: false,
            shininess_table: false,
            light_mask: if is_unlit { 0 } else { slot.light_mask },
            render_back: m["doubleSided"] == true,
            far_plane: true,
            fog: true,
            alpha: (alpha.clamp(0.0, 1.0) * 31.0).round() as u8,
            ..Material::default()
        };
        let on = self.on(picture, clear)?;
        Ok(Look {
            name: name_of(m),
            material,
            on,
            colour: if is_unlit { Colour::Own } else { Colour::Light },
            tint,
            can_tint: has_colours && !is_unlit,
            by,
        })
    }

    /// What the DS has nothing for.
    fn left_out(&mut self, m: &Value) {
        let base = &m["pbrMetallicRoughness"];
        let more = |key: &str| m["extensions"].get(key).is_some();
        let shines = [
            "KHR_materials_specular",
            "KHR_materials_clearcoat",
            "KHR_materials_sheen",
            "KHR_materials_transmission",
            "KHR_materials_iridescence",
            "KHR_materials_anisotropy",
        ];
        let is_metal = base["metallicFactor"].as_f64().is_some_and(|v| v > 0.0);
        let has = |key: &str| m.get(key).is_some_and(Value::is_object);
        for (is_there, what) in [
            (
                is_metal
                    || base.get("metallicRoughnessTexture").is_some()
                    || shines.iter().any(|s| more(s)),
                "shine",
            ),
            (has("normalTexture"), "bumps"),
            (has("occlusionTexture"), "shadows as a picture"),
            (has("emissiveTexture"), "glow as a picture"),
        ] {
            if is_there {
                self.said.left_out.insert(what);
            }
        }
    }

    fn on(&mut self, t: &Value, clear: Clear) -> Result<Option<On>> {
        let Some(i) = index(t, "index")? else {
            return Ok(None);
        };
        let texture = self.f.item("textures", i)?;
        let Some(image) = index(texture, "source")? else {
            return bad("it has a picture that is neither PNG nor JPEG. Save it with one of these");
        };
        let none = Value::Null;
        let sampler = match index(texture, "sampler")? {
            Some(s) => self.f.item("samplers", s)?,
            None => &none,
        };
        self.said.smooth |= index(sampler, "magFilter")? != Some(9728);
        let wrap = |key| -> Result<(bool, bool)> {
            Ok(match index(sampler, key)? {
                Some(33071) => (false, false),
                Some(33648) => (true, true),
                _ => (true, false),
            })
        };
        let ((repeat_s, flip_s), (repeat_t, flip_t)) = (wrap("wrapS")?, wrap("wrapT")?);
        let more = &t["extensions"]["KHR_texture_transform"];
        let [dx, dy] = floats::<2>(more, "offset")?.unwrap_or_default();
        let [w, h] = floats::<2>(more, "scale")?.unwrap_or([1.0; 2]);
        let (sin, cos) = more["rotation"].as_f64().unwrap_or(0.0).sin_cos();
        let set = match index(more, "texCoord")? {
            Some(s) => s,
            None => index(t, "texCoord")?.unwrap_or(0),
        };
        Ok(Some(On {
            image,
            clear,
            set,
            moved: [[cos * w, sin * h, dx], [-sin * w, cos * h, dy]],
            texture: MaterialTexture {
                texture: 0,
                repeat_s,
                repeat_t,
                flip_s,
                flip_t,
                texgen: TexGen::None,
                matrix: IDENTITY4,
                envmap: false,
                orig_size: [0, 0],
            },
        }))
    }

    // --- pictures ---------------------------------------------------------------------------------------------

    /// Each is unpacked once, whatever uses it, and made smaller before the next one.
    fn picture(&mut self, image: usize, clear: Clear) -> Result<RgbaTexture> {
        let key = (image, clear);
        let known = self.pictures.get(&key).cloned();
        let out = match known {
            Some(p) => p,
            None => {
                let p = Arc::new(self.unpack(image, clear)?);
                self.pictures.insert(key, Arc::clone(&p));
                p
            }
        };
        let to = [out.picture.width, out.picture.height];
        if self.used.insert(key) && out.from != to {
            self.said.sizes.push((out.from, to));
        }
        match self.texels.checked_sub(out.picture.rgba.len() / 4) {
            Some(rest) => self.texels = rest,
            None => return bad("its pictures are too large together"),
        }
        Ok(out.picture.clone())
    }

    fn unpack(&mut self, image: usize, clear: Clear) -> Result<Unpacked> {
        let v = self.f.item("images", image)?;
        let Some(view) = index(v, "bufferView")? else {
            return bad("its pictures are in other files. Save it as one .glb file");
        };
        let (bytes, _) = self.f.view(view)?;
        let mut p = pictures::read(bytes, &mut self.room)?;
        if clear == Clear::Solid {
            alphas(&mut p, |_| 255);
        }
        let from = [p.width, p.height];
        let size = size_here(p.width, p.height);
        if size != from {
            p = p.resized(size);
        }
        if let Clear::Holes(from) = clear {
            alphas(&mut p, |a| if a < from { 0 } else { 255 });
        }
        let picture = RgbaTexture {
            name: name(v),
            width: p.width,
            height: p.height,
            rgba: p.rgba,
        };
        Ok(Unpacked { picture, from })
    }

    // --- corners ----------------------------------------------------------------------------------------------

    fn corners(
        &mut self,
        p: &Value,
        look: &mut Look,
        size: Option<[u32; 2]>,
        place: Option<&Place>,
    ) -> Result<Option<Vec<Vertex>>> {
        let f = self.f;
        let a = &p["attributes"];
        let places = f.numbers(needed(a, "POSITION")?, 3)?;
        let numbers = |key: &str, width: usize| -> Result<Option<Numbers<'_>>> {
            index(a, key)?.map(|i| f.numbers(i, width)).transpose()
        };
        let directions = numbers("NORMAL", 3)?;
        let colours = numbers("COLOR_0", 3)?;
        let on_picture = match (&look.on, size) {
            (Some(on), Some(_)) if !on.texture.envmap => {
                let found = numbers(&format!("TEXCOORD_{}", on.set), 2)?;
                if found.is_none() {
                    // It can't be said where it goes.
                    self.said.lost_picture = true;
                    look.on = None;
                }
                found
            }
            _ => None,
        };
        let list = index(p, "indices")?.map(|i| f.numbers(i, 1)).transpose()?;
        let count = list.as_ref().map_or(places.count, |l| l.count);
        let corner = |k: usize| list.as_ref().map_or(k, |l| l.get::<1>(k)[0] as usize);
        let mode = index(p, "mode")?.unwrap_or(4);
        let triangles = match mode {
            4 => count / 3,
            5 | 6 => count.saturating_sub(2),
            _ => {
                self.said.left_out.insert("points and lines");
                return Ok(None);
            }
        };
        let of_triangle = |t: usize| match mode {
            4 => [3 * t, 3 * t + 1, 3 * t + 2],
            // Every other one is the wrong way round.
            5 if t % 2 == 1 => [t + 1, t, t + 2],
            5 => [t, t + 1, t + 2],
            _ => [0, t + 1, t + 2],
        };
        if let Some(c) = colours.as_ref().filter(|_| look.can_tint) {
            // The DS has light or colours at the corners, not both. One colour for all can be the material's.
            let all = (0..triangles).flat_map(of_triangle).map(corner);
            let mut all = all.map(|i| c.get::<3>(i));
            let first = all.next().unwrap_or([1.0; 3]);
            if all.all(|c| c == first) {
                let by = shown(first);
                look.material.diffuse = over(look.material.diffuse, by);
                look.material.ambient = over(look.material.ambient, by);
                look.by = over(look.by, by);
            } else {
                look.colour = Colour::Own;
                look.material.light_mask = 0;
                self.said.colours_for_light = true;
            }
        }
        if let Some(c) = colours.as_ref().filter(|c| c.width == 4) {
            let mut all = (0..triangles).flat_map(of_triangle).map(corner);
            if all.any(|i| c.get::<4>(i)[3] < 0.99) {
                let what = "transparency at the corners";
                self.said.left_out.insert(what);
            }
        }
        let is_mirrored = place.is_some_and(Place::is_mirrored);
        let [w, h] = size.unwrap_or_default().map(f64::from);
        let mut out = Vec::new();
        self.raw.clear();
        for t in 0..triangles {
            let mut three = of_triangle(t).map(corner);
            if three.iter().any(|&i| i >= places.count) {
                return bad("a triangle in it has no corners");
            }
            if is_mirrored {
                three.swap(1, 2);
            }
            let at = three.map(|i| {
                let p = places.get::<3>(i);
                place.map_or(p, |m| m.of_point(p))
            });
            if !at.iter().flatten().all(|v| v.abs() < FARTHEST) {
                return bad(TOO_FAR);
            }
            let at = at.map(|p| p.map(|v| v as f32));
            // A line or a point.
            if at[0] == at[1] || at[1] == at[2] || at[0] == at[2] {
                continue;
            }
            let [a, b, c] = at.map(|p| p.map(f64::from));
            let to = |p: [f64; 3]| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
            let face = unit(cross(to(b), to(c)));
            for (&i, position) in three.iter().zip(at) {
                let direction = directions.as_ref().and_then(|d| {
                    let n = d.get::<3>(i);
                    unit(place.map_or(n, |m| m.of_direction(n)))
                });
                let normal = direction.or(face).or(Some([0.0, 1.0, 0.0]));
                let own = || {
                    let c = colours.as_ref().map_or([1.0; 3], |c| c.get::<3>(i));
                    shown(std::array::from_fn(|k| c[k] * look.tint[k]))
                };
                let texcoord = match (&look.on, &on_picture) {
                    (Some(on), Some(all)) => {
                        let [u, v] = all.get::<2>(i);
                        let [s, t] = on.moved.map(|r| r[0] * u + r[1] * v + r[2]);
                        let texel = [(s * w) as f32, (t * h) as f32];
                        let is_finite = texel.iter().all(|v| v.is_finite());
                        Some(if is_finite { texel } else { [0.0; 2] })
                    }
                    _ => None,
                };
                if let Some(c) = &colours {
                    self.raw.push(shown(c.get::<3>(i)).to_array());
                }
                out.push(Vertex {
                    position,
                    normal,
                    lit: look.colour == Colour::Light,
                    color: (look.colour == Colour::Own).then(own),
                    texcoord,
                });
            }
        }
        Ok((!out.is_empty()).then_some(out))
    }
}

/// What a material is called, without a number of Blender's.
fn name_of(m: &Value) -> String {
    without_number(&name(m)).to_owned()
}

fn alphas(p: &mut Picture, of: impl Fn(u8) -> u8) {
    p.rgba
        .iter_mut()
        .skip(3)
        .step_by(4)
        .for_each(|a| *a = of(*a));
}
