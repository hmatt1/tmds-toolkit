//! A changed block in the place of the game's, wherever that stands on a track. Only its look: what cars drive on is the game's.

use std::collections::HashMap;

use tmds_core::pieces::{Catalog, Environment, model_file};
use tmds_render::formula::polygon_iter;
use tmds_render::math::{Mat3, transform_dir, transform_point};
use tmds_render::{
    Material, Mesh, ModelTransform, Primitive, PrimitiveKind, RenderModel, RgbaTexture, Vertex,
    limits,
};

use super::objects::without_number;
use super::original::{Game, block_at};
use super::{Opened, Subject};
use crate::place::{Bounds, apply, extend};
use crate::read::Document;
use crate::things::Thing;
use crate::write::Layer;

/// Which of the game's blocks a changed one stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct StandsFor {
    pub environment: Environment,
    pub id: u8,
    /// The files of the game's models that it is there for, as [`crate::Spec`] has them. Above the ground many blocks have another one than on it; a balloon has
    /// three, of which the game takes one by chance, and a changed one stands for all of them.
    pub models: Vec<String>,
    /// Where it stood when it was saved.
    saved_at: ModelTransform,
}

impl StandsFor {
    /// `None`: it is no block, or not one of this game.
    pub fn new(subject: &Subject, catalog: &Catalog) -> Option<Self> {
        let Subject::Block {
            environment,
            id,
            turn,
            raised,
        } = *subject
        else {
            return None;
        };
        let piece = catalog.env(environment).pieces.get(&id)?;
        let models = match raised {
            Some(_) => piece.raised_models(environment),
            None => piece.ground_model(environment).into_iter().collect(),
        };
        let file = |m: &String| model_file(m).to_ascii_lowercase();
        Some(Self {
            environment,
            id,
            models: models.iter().map(file).collect(),
            saved_at: block_at(catalog, piece, turn),
        })
    }

    pub(super) fn seen_from(self, saved_at: ModelTransform) -> Self {
        Self { saved_at, ..self }
    }

    pub(super) fn saved_at(&self) -> &ModelTransform {
        &self.saved_at
    }

    /// All that is seen of it as few models as can be, seen from the block's own place: see [`joined`].
    pub fn models(&self, o: &Opened) -> Vec<RenderModel> {
        joined(&o.document, &self.saved_at)
    }
}

/// What makes two materials one, but for their matrices: by this the few that can be the same are found.
type Alike = (String, [u32; 3], Option<usize>);

fn alike(m: &Material) -> Alike {
    let values = [m.dif_amb(), m.spe_emi(), m.polygon_attr()];
    (
        m.name.clone(),
        values,
        m.texture.as_ref().map(|t| t.texture),
    )
}

/// A model that others are put into.
#[derive(Default)]
struct Joining {
    model: RenderModel,
    materials: HashMap<Alike, Vec<usize>>,
    textures: HashMap<(u32, u32, u32), Vec<usize>>,
    texels: usize,
}

impl Joining {
    /// Which of its pictures it is, after it was put in if it was not there. `None`: there is no room.
    fn texture(&mut self, t: &RgbaTexture) -> Option<usize> {
        let key = (t.width, t.height, crc32fast::hash(&t.rgba));
        let all = self.textures.entry(key).or_default();
        let known = all.iter().copied();
        let mut known = known.filter(|&i| self.model.textures[i].rgba == t.rgba);
        if let Some(i) = known.next() {
            return Some(i);
        }
        let texels = self.texels + t.rgba.len() / 4;
        let new = self.model.textures.len();
        if new >= limits::MAX_TEXTURES || texels > limits::MAX_TOTAL_TEXELS {
            return None;
        }
        self.texels = texels;
        all.push(new);
        self.model.textures.push(t.clone());
        Some(new)
    }

    /// The piece for a material, which is a new one if there was none. `None`: there is no room.
    fn mesh(&mut self, name: &str, m: Material) -> Option<&mut Mesh> {
        let all = self.materials.entry(alike(&m)).or_default();
        let known = all.iter().find(|&&i| self.model.materials[i] == m);
        let at = match known {
            Some(i) => *i,
            None => {
                let new = self.model.materials.len();
                if new >= limits::MAX_MESHES {
                    return None;
                }
                all.push(new);
                self.model.materials.push(m);
                self.model.meshes.push(Mesh {
                    name: name.to_owned(),
                    material: new,
                    ..Mesh::default()
                });
                new
            }
        };
        self.model.meshes.get_mut(at)
    }
}

/// Every object with a place of its own would be drawn by itself, at each place of the block. Here all that has one material is one piece of one model. Only what does
/// not fit into one goes into another.
pub(super) fn joined(d: &Document, seen: &ModelTransform) -> Vec<RenderModel> {
    let mut done = Vec::new();
    let mut now = Joining::default();
    for n in d.nodes.iter().filter(|n| n.layer == Layer::Seen) {
        let Some(model) = n.model.and_then(|m| d.models.get(m)) else {
            continue;
        };
        let part = seen_from(seen, &n.transform);
        for mesh in &model.meshes {
            let Some(material) = model.materials.get(mesh.material) else {
                continue;
            };
            let put = |now: &mut Joining| -> Option<()> {
                let mut material = material.clone();
                if let Some(t) = &mut material.texture {
                    t.texture = now.texture(model.textures.get(t.texture)?)?;
                }
                let into = now.mesh(&mesh.name, material)?;
                for p in &mesh.primitives {
                    let moved = p.vertices.iter().map(|v| moved(v, &part));
                    match into.primitives.last_mut() {
                        Some(q)
                            if p.kind == PrimitiveKind::Triangles
                                && q.kind == PrimitiveKind::Triangles =>
                        {
                            q.vertices.extend(moved);
                        }
                        _ => into.primitives.push(Primitive {
                            kind: p.kind,
                            vertices: moved.collect(),
                        }),
                    }
                }
                Some(())
            };
            if put(&mut now).is_none() {
                done.push(std::mem::take(&mut now).model);
                // What does not fit into an empty one does not fit at all: the reader has let nothing like that through.
                let _ = put(&mut now);
            }
        }
    }
    done.push(now.model);
    done.retain(|m| !m.meshes.is_empty());
    done
}

fn moved(v: &Vertex, by: &ModelTransform) -> Vertex {
    if *by == ModelTransform::default() {
        return *v;
    }
    Vertex {
        position: apply(by, v.position),
        normal: v.normal.map(|n| transform_dir(n, &by.rotation)),
        ..*v
    }
}

/// The box around what has this material, whatever case its name is in.
pub fn box_of(models: &[RenderModel], material: &str) -> Option<Bounds> {
    let mut out = None;
    for model in models {
        for mesh in &model.meshes {
            let m = model.materials.get(mesh.material);
            if m.is_none_or(|m| !without_number(&m.name).eq_ignore_ascii_case(material)) {
                continue;
            }
            for v in mesh.primitives.iter().flat_map(|p| &p.vertices) {
                let [x, y, z, _] = transform_point(v.position, &mesh.matrix);
                extend(&mut out, [x, y, z]);
            }
        }
    }
    out
}

/// What moves and stretches one box onto the other. It knows nothing of turns.
pub fn onto(from: Bounds, to: Bounds) -> ModelTransform {
    let far = |a: [f32; 3], b: [f32; 3]| (0..3).any(|k| (a[k] - b[k]).abs() > 1e-3);
    if !far(from.0, to.0) && !far(from.1, to.1) {
        return ModelTransform::default();
    }
    let size = |(lo, hi): Bounds| -> [f32; 3] { std::array::from_fn(|k| hi[k] - lo[k]) };
    let middle = |(lo, hi): Bounds| -> [f32; 3] { std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0) };
    let (old, new) = (size(from), size(to));
    // Rounding is no stretching, and what is flat cannot be stretched along that side.
    let scale: [f32; 3] = std::array::from_fn(|k| {
        let is_flat = old[k] < 0.01 || (new[k] - old[k]).abs() < 1e-3;
        if is_flat { 1.0 } else { new[k] / old[k] }
    });
    let (old, new) = (middle(from), middle(to));
    ModelTransform {
        scale,
        translation: std::array::from_fn(|k| new[k] - old[k] * scale[k]),
        ..ModelTransform::default()
    }
}

fn times(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

pub(super) fn turned(v: [f32; 3], by: &Mat3) -> [f32; 3] {
    std::array::from_fn(|j| (0..3).map(|k| v[k] * by[k][j]).sum())
}

/// Files round. What is as good as a whole number is one, so that a block nobody has moved stands exactly where the game's does.
fn whole(v: f32) -> f32 {
    if (v - v.round()).abs() < 1e-5 {
        v.round()
    } else {
        v
    }
}

/// Where `at` is, seen from a place that is only turned and moved.
pub(super) fn seen_from(place: &ModelTransform, at: &ModelTransform) -> ModelTransform {
    let r = &place.rotation;
    let back: Mat3 = std::array::from_fn(|i| std::array::from_fn(|j| r[j][i]));
    let t: [f32; 3] = std::array::from_fn(|k| at.translation[k] - place.translation[k]);
    ModelTransform {
        rotation: times(&at.rotation, &back).map(|r| r.map(whole)),
        translation: turned(t, &back).map(whole),
        ..*at
    }
}

/// The other way round: where a part is in the world if its block stands at `place`.
pub fn placed(part: &ModelTransform, place: &ModelTransform) -> ModelTransform {
    let t = turned(part.translation, &place.rotation);
    ModelTransform {
        rotation: times(&part.rotation, &place.rotation),
        translation: std::array::from_fn(|k| t[k] + place.translation[k]),
        ..*part
    }
}

// --- what is driven on ----------------------------------------------------------------------------------------

/// This much farther away than the game's own surface, in metres, and one sees that a car does not drive on it.
const MOVED: f32 = 0.1;
/// Where the game's own surface is farther away than this from what is driven on, nobody has seen that before either.
const SEEN: f32 = 0.5;
/// About how far the places are apart that are looked at, in metres, and how many there are at most.
const APART: f32 = 2.0;
const MOST: usize = 800;

type Triangle = [[f32; 3]; 3];

impl Opened {
    /// Whether what one sees is no longer where cars drive and bump into things: that stays as the game has it.
    ///
    /// # Errors
    /// The game's block cannot be read. One without such a shape is one, too.
    pub fn road_has_moved(&self, subject: &Subject, game: &Game<'_>) -> Result<bool, String> {
        let original = subject.with_all(game)?;
        let driven = of_thing(&original, Layer::Collision);
        let old = of_thing(&original, Layer::Seen);
        let mut new = Vec::new();
        let mut corners = Vec::new();
        super::each_corner(&self.document, Layer::Seen, |_, p| corners.push(p));
        new.extend(corners.as_chunks::<3>().0.iter().copied());
        Ok(has_moved(&driven, &old, &new))
    }
}

fn of_thing(t: &Thing, layer: Layer) -> Vec<Triangle> {
    let mut out = Vec::new();
    for p in t.parts.iter().filter(|p| p.layer == layer) {
        let Some(model) = p.shape.and_then(|s| t.shapes.get(s)) else {
            continue;
        };
        for m in &model.model.meshes {
            for q in &m.primitives {
                for polygon in polygon_iter(q.kind, q.vertices.len()) {
                    out.extend(polygon.triangles().map(|t| {
                        t.map(|i| {
                            let [x, y, z, _] = transform_point(q.vertices[i].position, &m.matrix);
                            apply(&p.transform, [x, y, z])
                        })
                    }));
                }
            }
        }
    }
    out
}

fn has_moved(driven: &[Triangle], old: &[Triangle], new: &[Triangle]) -> bool {
    let places: Vec<[f32; 3]> = driven.iter().flat_map(places).collect();
    let step = places.len().div_ceil(MOST).max(1);
    let (old, new) = (Boxed::all(old), Boxed::all(new));
    places.into_iter().step_by(step).any(|p| {
        let Some(far) = nearest(p, &old, SEEN) else {
            return false;
        };
        !new.iter().any(|t| t.is_within(p, far + MOVED))
    })
}

/// Places on a triangle, none of them on its edges.
fn places([a, b, c]: &Triangle) -> Vec<[f32; 3]> {
    let far = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>();
    let longest = far(a, b).max(far(b, c)).max(far(a, c)).sqrt();
    let n = ((longest / APART).ceil() as usize).clamp(1, 16);
    let mut out = Vec::with_capacity(n * n);
    for i in 0..n {
        for j in 0..n - i {
            let (u, v) = (
                (i as f32 + 1.0 / 3.0) / n as f32,
                (j as f32 + 1.0 / 3.0) / n as f32,
            );
            out.push(std::array::from_fn(|k| {
                a[k] + u * (b[k] - a[k]) + v * (c[k] - a[k])
            }));
        }
    }
    out
}

/// A triangle in its box, which nearly always says that it is too far away.
struct Boxed {
    of: Triangle,
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Boxed {
    fn all(all: &[Triangle]) -> Vec<Self> {
        let one = |of: &Triangle| {
            let mut b = None;
            of.iter().for_each(|p| extend(&mut b, *p));
            let (lo, hi) = b.unwrap_or_default();
            Self { of: *of, lo, hi }
        };
        all.iter().map(one).collect()
    }

    fn is_within(&self, p: [f32; 3], far: f32) -> bool {
        (0..3).all(|k| p[k] >= self.lo[k] - far && p[k] <= self.hi[k] + far)
            && distance(p, &self.of) <= far
    }
}

/// How far the nearest one is, if that is not farther than `most`.
fn nearest(p: [f32; 3], all: &[Boxed], most: f32) -> Option<f32> {
    let near = all.iter().filter(|t| t.is_within(p, most));
    near.map(|t| distance(p, &t.of)).min_by(f32::total_cmp)
}

/// From a point to a triangle: to its plane if the point is over it, else to the nearest edge.
fn distance(p: [f32; 3], t: &Triangle) -> f32 {
    let sub = |a: [f32; 3], b: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| a[k] - b[k]) };
    let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let edges = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let long = dot(n, n);
    let is_over = |(a, b): ([f32; 3], [f32; 3])| dot(cross(sub(b, a), sub(p, a)), n) >= 0.0;
    if long > 0.0 && edges.into_iter().all(is_over) {
        return dot(sub(p, t[0]), n).abs() / long.sqrt();
    }
    let to_edge = |(a, b): ([f32; 3], [f32; 3])| {
        let (e, d) = (sub(b, a), sub(p, a));
        let along = dot(e, e);
        let s = if along > 0.0 {
            (dot(d, e) / along).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let off: [f32; 3] = std::array::from_fn(|k| d[k] - s * e[k]);
        dot(off, off)
    };
    edges
        .into_iter()
        .map(to_edge)
        .fold(f32::INFINITY, f32::min)
        .sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of 32 m at a height, in two triangles.
    fn square(y: f32) -> Vec<Triangle> {
        let [a, b, c, d] =
            [[0.0, 0.0], [32.0, 0.0], [32.0, 32.0], [0.0, 32.0]].map(|[x, z]| [x, y, z]);
        vec![[a, b, c], [a, c, d]]
    }

    #[test]
    fn a_road_that_has_moved_is_seen() {
        let road = square(0.0);
        // The game draws it a little higher than it is driven on.
        let old = square(0.05);
        assert!(!has_moved(&road, &old, &old));
        assert!(!has_moved(&road, &old, &square(0.1)));
        assert!(has_moved(&road, &old, &square(0.4)));
        // Half of it is gone.
        assert!(has_moved(&road, &old, &old[..1]));
        // The same in other triangles, and with something on top.
        let [a, b, c] = old[0];
        let m = std::array::from_fn(|k| (a[k] + b[k]) / 2.0);
        let mut other = vec![[a, m, c], [m, b, c], old[1]];
        other.extend(square(3.0));
        assert!(!has_moved(&road, &old, &other));
        // What nobody has ever seen cannot be missed.
        assert!(!has_moved(&road, &square(2.0), &[]));
    }

    #[test]
    fn parts_go_along_with_their_block() {
        let quarter = |t: [f32; 3]| ModelTransform {
            rotation: [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            translation: t,
            ..ModelTransform::default()
        };
        // Nobody has touched it but a program that rounds.
        let saved = quarter([16.0, 0.0, 0.0]);
        let mut read = saved;
        read.rotation[0][0] = 4e-8;
        read.translation[0] = 15.999_999;
        let part = seen_from(&saved, &read);
        assert_eq!(part, ModelTransform::default());
        let there = quarter([320.0, 8.0, 64.0]);
        assert_eq!(placed(&part, &there), there);
        // A part that has been moved, on a block that is turned otherwise.
        let mut moved = saved;
        moved.translation = [16.0, 2.0, 5.0];
        moved.scale = [2.0, 1.0, 1.0];
        let part = seen_from(&saved, &moved);
        let back = placed(&part, &saved);
        assert_eq!(back, moved);
        let p = [1.0, 2.0, 3.0];
        let still = ModelTransform::default();
        assert_eq!(apply(&placed(&part, &still), p), apply(&part, p));
    }
}
