//! What somebody has changed on a thing of the game, in words.

use std::collections::{BTreeMap, HashSet};

use tmds_render::formula::polygon_iter;
use tmds_render::math::transform_point;
use tmds_render::{RenderModel, RgbaTexture};

use super::objects::without_number;
use super::{Opened, each_corner};
use crate::place::apply;
use crate::things::Thing;
use crate::write::Layer;

/// Corners nearer to each other than this, in metres, are at the same place.
const NEAR: f32 = 0.004;

/// The box of a grid that a place is in.
fn cell(p: [f32; 3]) -> [i64; 3] {
    p.map(|v| (v / NEAR).round() as i64)
}

/// Whether there is one at this place or right beside it: numbers are rounded on their way through a file.
fn has(cells: &HashSet<[i64; 3]>, p: [f32; 3]) -> bool {
    let [x, y, z] = cell(p);
    let near =
        || (-1..=1).flat_map(|a| (-1..=1).flat_map(move |b| (-1..=1).map(move |c| (a, b, c))));
    near().any(|(a, b, c)| cells.contains(&[x + a, y + b, z + c]))
}

fn count(n: usize, one: &str, more: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {more}"),
    }
}

/// What is different from the original, in sentences. Empty: nothing that one could see. **Names of materials and pictures can be a stranger's.**
pub fn compare(original: &Thing, changed: &Opened) -> Vec<String> {
    let d = &changed.document;
    let mut out = Vec::new();

    let (mut old, mut old_triangles) = (HashSet::new(), 0);
    let mut old_materials = BTreeMap::new();
    let mut old_pictures: Vec<&RgbaTexture> = Vec::new();
    for p in original.parts.iter().filter(|p| p.layer == Layer::Seen) {
        let Some(model) = p.shape.and_then(|s| original.shapes.get(s)) else {
            continue;
        };
        let model = &model.model;
        for m in model.meshes.iter().filter(|m| is_drawn(model, m.material)) {
            old_materials.insert(model.materials[m.material].name.as_str(), ());
            for q in &m.primitives {
                for t in polygon_iter(q.kind, q.vertices.len())
                    .flat_map(|q| q.triangles().collect::<Vec<_>>())
                {
                    let at = t.map(|i| {
                        let [x, y, z, _] = transform_point(q.vertices[i].position, &m.matrix);
                        apply(&p.transform, [x, y, z])
                    });
                    if at[0] != at[1] && at[1] != at[2] && at[0] != at[2] {
                        old.extend(at.map(cell));
                        old_triangles += 1;
                    }
                }
            }
        }
        old_pictures.extend(&model.textures);
    }

    let (mut new, mut moved, mut triangles) = (HashSet::new(), HashSet::new(), 0);
    each_corner(d, Layer::Seen, |i, p| {
        triangles += usize::from(i % 3 == 0);
        if new.insert(cell(p)) && !has(&old, p) {
            moved.insert(cell(p));
        }
    });
    if triangles != old_triangles {
        out.push(format!(
            "It has {}. The original has {old_triangles}.",
            count(triangles, "triangle", "triangles")
        ));
    }
    if !moved.is_empty() {
        let is = if moved.len() == 1 { "is" } else { "are" };
        out.push(format!(
            "{} {is} where the original has none.",
            count(moved.len(), "corner", "corners")
        ));
    }

    let mut materials = BTreeMap::new();
    let mut pictures: Vec<&RgbaTexture> = Vec::new();
    for n in d.nodes.iter().filter(|n| n.layer == Layer::Seen) {
        let Some(model) = n.model.and_then(|m| d.models.get(m)) else {
            continue;
        };
        for m in &model.meshes {
            materials.insert(without_number(&model.materials[m.material].name), ());
        }
        for t in &model.textures {
            if !pictures.contains(&t) {
                pictures.push(t);
            }
        }
    }
    let names = |of: &BTreeMap<&str, ()>, not_in: &BTreeMap<&str, ()>| {
        let all = of.keys().filter(|k| !not_in.contains_key(*k));
        all.map(|k| (*k).to_owned()).collect::<Vec<_>>()
    };
    let new = names(&materials, &old_materials);
    if !new.is_empty() {
        out.push(format!("New material: {}.", new.join(", ")));
    }
    let gone = names(&old_materials, &materials);
    if !gone.is_empty() {
        out.push(format!(
            "No longer there: the material {}.",
            gone.join(", ")
        ));
    }
    let same = |a: &RgbaTexture, b: &RgbaTexture| {
        // Of a pixel that cannot be seen the colour does not matter, and no program keeps it for certain.
        let pairs = a
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.rgba.as_chunks::<4>().0);
        (a.width, a.height) == (b.width, b.height)
            && pairs
                .into_iter()
                .all(|(a, b)| a == b || a[3] == 0 && b[3] == 0)
    };
    let others = pictures
        .iter()
        .filter(|p| !old_pictures.iter().any(|o| same(o, p)));
    let others: Vec<&str> = others.map(|p| without_number(&p.name)).collect();
    if !others.is_empty() {
        let all = others.join(", ");
        out.push(match others.len() {
            1 => format!("Another picture: {all}."),
            n => format!("{n} other pictures: {all}."),
        });
    }
    out
}

/// Lamps that are off are in no file.
fn is_drawn(model: &RenderModel, material: usize) -> bool {
    let m = model.materials.get(material);
    m.is_some_and(|m| m.alpha > 0 && (m.render_front || m.render_back))
}
