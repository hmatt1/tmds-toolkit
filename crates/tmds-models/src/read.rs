//! Reads a `.glb` that [`crate::write()`] has made, and checks the format's rules on the way. What we never write is an error.
//! Files from elsewhere: [`crate::open()`].

use serde_json::Value;
use tmds_render::math::{IDENTITY3, IDENTITY4, Mat3, length};
use tmds_render::{
    Material, MaterialTexture, Mesh, ModelTransform, Primitive, PrimitiveKind, RenderModel, Rgb5,
    RgbaTexture, TexGen, Vertex,
};

use crate::colour::from_linear;
use crate::write::{Layer, VERSION};
use crate::{glb, png};

/// Whose eyes to read with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// With what we have written beside it for ourselves: the DS's materials, light and reflections.
    Ours,
    /// As any other program: only what the format says. The colours are shown as they are, without any light.
    Others,
}

/// A file that was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub name: String,
    /// What the object with that name is, if it is not itself a part: see [`Node::note`].
    pub note: Value,
    /// Its parts, each at its place in the world.
    pub nodes: Vec<Node>,
    pub models: Vec<RenderModel>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    /// Which of the models. `None`: only a place.
    pub model: Option<usize>,
    pub transform: ModelTransform,
    /// What it is listed under.
    pub group: String,
    pub layer: Layer,
    /// What we have written about it: its `role`, and more for some. `null` for nothing.
    pub note: Value,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ReadError(pub(crate) String);

type Result<T> = std::result::Result<T, ReadError>;

fn bad<T>(what: impl Into<String>) -> Result<T> {
    Err(ReadError(what.into()))
}

/// # Errors
/// A damaged file, one that breaks a rule of glTF, or one with something that we do not write.
pub fn read(bytes: &[u8], with: Reading) -> Result<Document> {
    let (text, bin) = chunks(bytes)?;
    let json: Value =
        serde_json::from_slice(text).map_err(|e| ReadError(format!("the description: {e}")))?;
    let f = File { json, bin };
    if f.json["asset"]["version"] != "2.0" {
        return bad("not glTF 2.0");
    }
    let version = &f.json["asset"]["extras"]["tmds"]["version"];
    if version.as_u64().is_some_and(|v| v > VERSION) {
        return bad("it is from a newer version of this toolkit, so it takes that one to read it");
    }
    let Some([buffer]) = f.json["buffers"].as_array().map(Vec::as_slice) else {
        return bad("not one block of bytes");
    };
    if number(buffer, "byteLength")? != bin.len() {
        return bad("the length of the block of bytes");
    }
    let mut d = Document::default();
    for m in f.list("meshes") {
        d.models.push(f.model(m, with)?);
    }
    if number(&f.json, "scene")? != 0 || f.list("scenes").len() > Layer::ALL.len() {
        return bad("scenes that we do not write");
    }
    for (i, scene) in f.list("scenes").iter().enumerate() {
        let [root] = whole(&scene["nodes"])?[..] else {
            return bad("not one thing in the scene");
        };
        let root = f.item("nodes", root)?;
        let role = scene["extras"]["tmds"]["role"].as_str();
        let layer = Layer::ALL.into_iter().find(|l| Some(l.role()) == role);
        let layer = layer.ok_or_else(|| ReadError("a scene that we do not write".into()))?;
        if (i == 0) != (layer == Layer::Seen) {
            return bad("the scenes in another order");
        }
        if i == 0 {
            d.name = text_of(root, "name")?;
            if root.get("children").is_some() {
                d.note = root["extras"]["tmds"].clone();
            }
        }
        f.nodes(root, None, layer, &mut d)?;
    }
    Ok(d)
}

/// The description and the block of bytes.
fn chunks(bytes: &[u8]) -> Result<(&[u8], &[u8])> {
    let word = |at: usize| -> Result<[u8; 4]> {
        let b = bytes.get(at..at + 4).and_then(|b| b.try_into().ok());
        b.ok_or_else(|| ReadError("cut off".into()))
    };
    let len = |at| word(at).map(|b| u32::from_le_bytes(b) as usize);
    if word(0)? != glb::MAGIC || len(4)? != 2 {
        return bad("not a .glb file");
    }
    if len(8)? != bytes.len() {
        return bad("the file's length is not the one it says");
    }
    let mut at = 12;
    let mut next = |kind| -> Result<&[u8]> {
        let size = len(at)?;
        if word(at + 4)? != kind || !size.is_multiple_of(4) {
            return bad("a bad chunk");
        }
        let data = bytes.get(at + 8..).and_then(|b| b.get(..size));
        at += 8 + size;
        data.ok_or_else(|| ReadError("cut off".into()))
    };
    let both = (next(glb::JSON)?, next(glb::BIN)?);
    if at != bytes.len() {
        return bad("something behind the end");
    }
    Ok(both)
}

fn number(v: &Value, key: &str) -> Result<usize> {
    let n = v[key].as_u64().and_then(|n| usize::try_from(n).ok());
    n.ok_or_else(|| ReadError(format!("no number: {key}")))
}

/// The most letters of a name. Ours are far shorter, and one is there for each piece that it belongs to: a stranger's of 3 MB on ten thousand pieces would
/// be 30 GB.
pub(crate) const LONGEST_NAME: usize = 100;

pub(crate) fn cut(name: &str) -> String {
    name.chars().take(LONGEST_NAME).collect()
}

fn text_of(v: &Value, key: &str) -> Result<String> {
    let t = v[key].as_str().map(cut);
    t.ok_or_else(|| ReadError(format!("no text: {key}")))
}

/// A list of whole numbers.
fn whole(v: &Value) -> Result<Vec<usize>> {
    let all = v.as_array().and_then(|l| {
        let all = l.iter().map(|n| usize::try_from(n.as_u64()?).ok());
        all.collect::<Option<Vec<_>>>()
    });
    all.ok_or_else(|| ReadError("not a list of whole numbers".into()))
}

fn floats<const N: usize>(v: &Value) -> Result<[f32; N]> {
    let all = v.as_array().and_then(|l| {
        let all = l.iter().map(|n| Some(n.as_f64()? as f32));
        all.collect::<Option<Vec<_>>>()?.try_into().ok()
    });
    all.ok_or_else(|| ReadError(format!("not {N} numbers")))
}

fn node(n: &Value, models: usize) -> Result<Node> {
    let mut transform = ModelTransform::default();
    if let Some(t) = n.get("translation") {
        transform.translation = floats(t)?;
    }
    if let Some(s) = n.get("scale") {
        transform.scale = floats(s)?;
    }
    if let Some(r) = n.get("rotation") {
        transform.rotation = turn(floats(r)?)?;
    }
    let model = match n.get("mesh") {
        Some(_) => Some(number(n, "mesh")?),
        None => None,
    };
    if model.is_some_and(|m| m >= models) {
        return bad("a part without its model");
    }
    Ok(Node {
        name: text_of(n, "name")?,
        model,
        transform,
        group: String::new(),
        layer: Layer::Seen,
        note: n["extras"]["tmds"].clone(),
    })
}

/// A quaternion as a matrix for points on its left.
fn turn([x, y, z, w]: [f32; 4]) -> Result<Mat3> {
    if ((x * x + y * y + z * z + w * w).sqrt() - 1.0).abs() > 1e-4 {
        return bad("a turn whose length is not 1");
    }
    let mut m = IDENTITY3;
    m[0] = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + z * w),
        2.0 * (x * z - y * w),
    ];
    m[1] = [
        2.0 * (x * y - z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + x * w),
    ];
    m[2] = [
        2.0 * (x * z + y * w),
        2.0 * (y * z - x * w),
        1.0 - 2.0 * (x * x + y * y),
    ];
    Ok(m)
}

struct File<'a> {
    json: Value,
    bin: &'a [u8],
}

impl File<'_> {
    /// An object, or everything in it: `within` which group. Ours are never deeper than that, so an object that is inside of itself is refused.
    fn nodes(&self, n: &Value, within: Option<&str>, layer: Layer, d: &mut Document) -> Result<()> {
        let Some(children) = n.get("children") else {
            let node = node(n, d.models.len())?;
            d.nodes.push(Node {
                group: within.unwrap_or_default().to_owned(),
                layer,
                ..node
            });
            return Ok(());
        };
        for child in whole(children)? {
            let child = self.item("nodes", child)?;
            if child.get("children").is_none() {
                self.nodes(child, within, layer, d)?;
            } else if within.is_none() {
                self.nodes(child, Some(&text_of(child, "name")?), layer, d)?;
            } else {
                return bad("objects in objects that we do not write");
            }
        }
        Ok(())
    }

    fn list(&self, key: &str) -> &[Value] {
        self.json[key].as_array().map_or(&[], Vec::as_slice)
    }

    fn item(&self, key: &str, i: usize) -> Result<&Value> {
        let v = self.list(key).get(i);
        v.ok_or_else(|| ReadError(format!("{key}: there is no {i}")))
    }

    fn view(&self, i: usize) -> Result<&[u8]> {
        let v = self.item("bufferViews", i)?;
        let (at, len) = (number(v, "byteOffset")?, number(v, "byteLength")?);
        if !at.is_multiple_of(4) || len == 0 {
            return bad("a view that begins in the middle of a number, or is empty");
        }
        let bytes = self.bin.get(at..).and_then(|b| b.get(..len));
        bytes.ok_or_else(|| ReadError("a view outside the file".into()))
    }

    /// The bytes of an accessor that has to be of this type, and how many there are.
    fn accessor(
        &self,
        i: usize,
        kind: &str,
        component: u32,
        size: usize,
    ) -> Result<(&[u8], usize)> {
        let a = self.item("accessors", i)?;
        let count = number(a, "count")?;
        if a["type"] != kind || number(a, "componentType")? != component as usize {
            return bad(format!("accessor {i} is not {kind} of {component}"));
        }
        let bytes = self.view(number(a, "bufferView")?)?;
        if count == 0 || Some(bytes.len()) != count.checked_mul(size) {
            return bad(format!("accessor {i} does not fit its view"));
        }
        Ok((bytes, count))
    }

    fn vectors<const N: usize>(&self, i: usize) -> Result<Vec<[f32; N]>> {
        let (bytes, _) = self.accessor(i, &format!("VEC{N}"), glb::F32, 4 * N)?;
        let numbers: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        if numbers.iter().any(|v| !v.is_finite()) {
            return bad("a number that is none");
        }
        Ok(numbers.as_chunks::<N>().0.to_vec())
    }

    /// The model of a glTF mesh, with only the materials and pictures that it uses.
    fn model(&self, m: &Value, with: Reading) -> Result<RenderModel> {
        let mut out = RenderModel::default();
        // Which image became which texture.
        let mut pictures: Vec<(usize, usize)> = Vec::new();
        let primitives = m["primitives"].as_array().filter(|p| !p.is_empty());
        for p in primitives.ok_or_else(|| ReadError("an empty mesh".into()))? {
            let material = self.item("materials", number(p, "material")?)?;
            let notes = &p["extras"]["tmds"];
            let picture = material["pbrMetallicRoughness"].get("baseColorTexture");
            let picture = match picture {
                None => None,
                Some(t) => {
                    let t = self.item("textures", number(t, "index")?)?;
                    let image = number(t, "source")?;
                    let slot = pictures.iter().find(|(i, _)| *i == image);
                    let slot = match slot {
                        Some((_, s)) => *s,
                        None => {
                            out.textures.push(self.image(image)?);
                            pictures.push((image, out.textures.len() - 1));
                            out.textures.len() - 1
                        }
                    };
                    let sampler = self.item("samplers", number(t, "sampler")?)?;
                    Some(texture(slot, sampler)?)
                }
            };
            let size = picture.as_ref().map(|t| {
                let i = &out.textures[t.texture];
                [i.width as f32, i.height as f32]
            });
            let read = match with {
                Reading::Ours => ours(material, picture)?,
                Reading::Others => {
                    let (mut m, cut) = others(material, picture)?;
                    // Its own copy, since another material can use the same picture in another way.
                    if let Some(t) = m.texture.as_mut() {
                        let mut image = out.textures[t.texture].clone();
                        let alphas = image.rgba.iter_mut().skip(3).step_by(4);
                        alphas.for_each(|a| *a = cut(*a));
                        t.texture = out.textures.len();
                        out.textures.push(image);
                    }
                    m
                }
            };
            let vertices = self.corners(p, notes, &read, size, with)?;
            let mut indices = self.indices(number(p, "indices")?, vertices.len())?;
            if with == Reading::Ours && !read.render_front {
                indices
                    .as_chunks_mut::<3>()
                    .0
                    .iter_mut()
                    .for_each(|t| t.swap(1, 2));
            }
            out.meshes.push(Mesh {
                name: cut(notes["shape"].as_str().unwrap_or_default()),
                material: out.materials.len(),
                matrix: IDENTITY4,
                normal_matrix: IDENTITY3,
                billboard: false,
                primitives: vec![Primitive {
                    kind: PrimitiveKind::Triangles,
                    vertices: indices.iter().map(|&i| vertices[i as usize]).collect(),
                }],
            });
            out.materials.push(read);
        }
        Ok(out)
    }

    fn image(&self, i: usize) -> Result<RgbaTexture> {
        let v = self.item("images", i)?;
        if v["mimeType"] != "image/png" {
            return bad("a picture that is not a PNG");
        }
        let png = png::read(self.view(number(v, "bufferView")?)?);
        let (width, height, rgba) = png.map_err(|e| ReadError(format!("a picture: {e}")))?;
        Ok(RgbaTexture {
            name: text_of(v, "name")?,
            width,
            height,
            rgba,
        })
    }

    fn indices(&self, i: usize, corners: usize) -> Result<Vec<u32>> {
        let small = self.item("accessors", i)?["componentType"] == glb::U16;
        let all: Vec<u32> = if small {
            let (b, _) = self.accessor(i, "SCALAR", glb::U16, 2)?;
            let b = b.as_chunks::<2>().0.iter();
            b.map(|b| u16::from_le_bytes(*b).into()).collect()
        } else {
            let (b, _) = self.accessor(i, "SCALAR", glb::U32, 4)?;
            let b = b.as_chunks::<4>().0.iter();
            b.map(|b| u32::from_le_bytes(*b)).collect()
        };
        if !all.len().is_multiple_of(3) || all.iter().any(|&i| i as usize >= corners) {
            return bad("a triangle without its corners");
        }
        Ok(all)
    }

    fn corners(
        &self,
        p: &Value,
        notes: &Value,
        material: &Material,
        size: Option<[f32; 2]>,
        with: Reading,
    ) -> Result<Vec<Vertex>> {
        let a = &p["attributes"];
        let at = number(a, "POSITION")?;
        let places = self.vectors::<3>(at)?;
        let count = places.len();
        // Both ends have to be exactly the ones of the numbers.
        let accessor = self.item("accessors", at)?;
        for (key, pick) in [("min", f32::min as fn(f32, f32) -> f32), ("max", f32::max)] {
            let said = floats::<3>(&accessor[key])?;
            let is = places
                .iter()
                .copied()
                .reduce(|a, b| std::array::from_fn(|k| pick(a[k], b[k])));
            if is != Some(said) {
                return bad(format!("a wrong {key}"));
            }
        }
        let normals = match a.get("NORMAL") {
            Some(_) => Some(self.vectors::<3>(number(a, "NORMAL")?)?),
            None => None,
        };
        if normals
            .iter()
            .flatten()
            .any(|n| (length(*n) - 1.0).abs() > 0.006)
        {
            return bad("a direction whose length is not 1");
        }
        let pictures = match size {
            Some(_) => Some(self.vectors::<2>(number(a, "TEXCOORD_0")?)?),
            None => None,
        };
        let colours = match a.get("COLOR_0") {
            Some(_) => {
                let (b, _) = self.accessor(number(a, "COLOR_0")?, "VEC4", glb::U16, 8)?;
                let half = |b: &[u8; 8], k: usize| u16::from_le_bytes([b[2 * k], b[2 * k + 1]]);
                let b = b.as_chunks::<8>().0.iter();
                let all = b.map(|b| from_linear([half(b, 0), half(b, 1), half(b, 2)]));
                Some(all.collect::<Vec<_>>())
            }
            None => None,
        };
        let counts = [
            normals.as_ref().map(Vec::len),
            pictures.as_ref().map(Vec::len),
            colours.as_ref().map(Vec::len),
        ];
        if counts.into_iter().flatten().any(|n| n != count) {
            return bad("not as much of everything for each corner");
        }
        let mut out: Vec<Vertex> = places
            .into_iter()
            .enumerate()
            .map(|(i, position)| Vertex {
                position,
                normal: normals.as_ref().map(|n| n[i]),
                lit: false,
                color: Some(colours.as_ref().map_or(Rgb5::WHITE, |c| c[i])),
                texcoord: pictures
                    .as_ref()
                    .zip(size)
                    .map(|(p, s)| [p[i][0] * s[0], p[i][1] * s[1]]),
            })
            .collect();
        if with == Reading::Others {
            return Ok(out);
        }
        let colour = text_of(notes, "colour")?;
        let lifted = notes["lifted"].as_f64().unwrap_or(0.0) as f32;
        let reflects = material.texture.as_ref().is_some_and(|t| t.envmap);
        for v in &mut out {
            if let Some(n) = v.normal {
                v.position = std::array::from_fn(|k| v.position[k] - n[k] * lifted);
            }
            match colour.as_str() {
                "light" => (v.lit, v.color) = (true, None),
                "own" => {}
                "material" => v.color = None,
                _ => return bad("a kind of colour that we do not write"),
            }
            if reflects {
                v.texcoord = None;
            }
        }
        if let Some(none) = notes.get("no_direction") {
            for i in whole(none)? {
                let Some(v) = out.get_mut(i) else {
                    return bad("no such corner");
                };
                v.normal = Some([0.0; 3]);
            }
        }
        Ok(out)
    }
}

/// How a picture goes on beyond its edges.
pub(crate) fn texture(slot: usize, sampler: &Value) -> Result<MaterialTexture> {
    let wrap = |key| match number(sampler, key)? {
        33071 => Ok((false, false)),
        10497 => Ok((true, false)),
        33648 => Ok((true, true)),
        _ => bad("a way to go on beyond the edges that glTF does not have"),
    };
    let ((repeat_s, flip_s), (repeat_t, flip_t)) = (wrap("wrapS")?, wrap("wrapT")?);
    Ok(MaterialTexture {
        texture: slot,
        repeat_s,
        repeat_t,
        flip_s,
        flip_t,
        texgen: TexGen::None,
        matrix: IDENTITY4,
        envmap: false,
        orig_size: [0, 0],
    })
}

/// The DS's own material, from our notes.
pub(crate) fn ours(m: &Value, texture: Option<MaterialTexture>) -> Result<Material> {
    let notes = &m["extras"]["tmds"];
    let register = |key| -> Result<u32> {
        let n = number(notes, key)?;
        u32::try_from(n).map_err(|_| ReadError(format!("too large: {key}")))
    };
    let mut out = Material {
        name: text_of(m, "name")?,
        texture,
        ..Material::default()
    };
    out.set_dif_amb(register("dif_amb")?);
    out.set_spe_emi(register("spe_emi")?);
    out.set_polygon_attr(register("polygon_attr")?);
    if let (Some(size), Some(t)) = (notes.get("reflection"), out.texture.as_mut()) {
        let [w, h] = whole(size)?[..] else {
            return bad("no size of a reflection");
        };
        (t.envmap, t.texgen) = (true, TexGen::Normal);
        t.orig_size = [w as u32, h as u32];
    }
    Ok(out)
}

/// What a program makes of a texel's transparency.
type Cut = fn(u8) -> u8;

/// What another program makes of it, and what it does with the transparency of the picture.
fn others(m: &Value, texture: Option<MaterialTexture>) -> Result<(Material, Cut)> {
    let base = &m["pbrMetallicRoughness"];
    let alpha = match base.get("baseColorFactor") {
        Some(f) => floats::<4>(f)?[3],
        None => 1.0,
    };
    let (alpha, cut): (f32, Cut) = match m["alphaMode"].as_str() {
        Some("OPAQUE") => (1.0, |_| 255),
        Some("MASK") => (1.0, |a| if a < 128 { 0 } else { 255 }),
        Some("BLEND") => (alpha, |a| a),
        _ => return bad("a kind of transparency that glTF does not have"),
    };
    let both = m["doubleSided"].as_bool().unwrap_or(false);
    let material = Material {
        name: text_of(m, "name")?,
        light_mask: 0,
        render_back: both,
        alpha: (alpha * 31.0).round() as u8,
        texture,
        ..Material::default()
    };
    Ok((material, cut))
}
