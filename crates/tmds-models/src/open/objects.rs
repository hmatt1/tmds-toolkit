//! The objects of a `.glb` from anywhere: where each is in the world, and what it is.

use serde_json::Value;
use tmds_render::ModelTransform;

use super::file::{File, floats, index};
use super::{Result, Said, bad, error};
use crate::write::Layer;

/// The most objects with a shape. (Each has at least one piece to draw.)
const MAX_PARTS: usize = 4096;

/// Where something is, for points behind it: three rows, the fourth column moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place(pub [[f64; 4]; 3]);

impl Place {
    const HERE: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);

    /// First `inner`, then this.
    fn around(&self, inner: &Self) -> Self {
        let (a, b) = (&self.0, &inner.0);
        Self(std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                let sum: f64 = (0..3).map(|k| a[r][k] * b[k][c]).sum();
                if c == 3 { sum + a[r][3] } else { sum }
            })
        }))
    }

    pub fn of_point(&self, p: [f64; 3]) -> [f64; 3] {
        self.0
            .map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }

    fn column(&self, c: usize) -> [f64; 3] {
        self.0.map(|r| r[c])
    }

    /// Whether left and right change places.
    pub fn is_mirrored(&self) -> bool {
        dot(cross(self.column(0), self.column(1)), self.column(2)) < 0.0
    }

    /// A direction that stands on a surface, on the surface as it is then. Its length is another one.
    pub fn of_direction(&self, n: [f64; 3]) -> [f64; 3] {
        let [x, y, z] = [0, 1, 2].map(|c| self.column(c));
        let turned = [cross(y, z), cross(z, x), cross(x, y)];
        let side = if self.is_mirrored() { -1.0 } else { 1.0 };
        std::array::from_fn(|k| side * (0..3).map(|c| turned[c][k] * n[c]).sum::<f64>())
    }

    /// The same as the renderer has it, if it is turned, moved and made larger alike in all directions. Else it has to be worked into the corners.
    pub fn plain(&self) -> Option<ModelTransform> {
        let axes = [0, 1, 2].map(|c| self.column(c));
        let long = axes.map(|a| dot(a, a).sqrt());
        let scale = long[0];
        let is_alike = long.iter().all(|l| (l - scale).abs() <= 1e-4 * scale);
        if scale <= 1e-9 || !is_alike || self.is_mirrored() {
            return None;
        }
        let unit = axes.map(|a| a.map(|v| v / scale));
        let pairs = [(0, 1), (1, 2), (2, 0)];
        if pairs
            .iter()
            .any(|&(a, b)| dot(unit[a], unit[b]).abs() > 1e-4)
        {
            return None;
        }
        // Points stand before the renderer's matrices, so its rows are our columns.
        Some(ModelTransform {
            rotation: unit.map(|a| a.map(|v| v as f32)),
            translation: self.column(3).map(|v| v as f32),
            scale: [scale as f32; 3],
            swap_culling: false,
        })
    }
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// An object that is in the picture.
pub struct Object {
    pub name: String,
    /// What the one above it is called, if that is not the one above all.
    pub group: String,
    pub layer: Layer,
    pub note: Value,
    pub mesh: usize,
    pub place: Place,
}

/// Our note at something, or `null`.
pub fn note(v: &Value) -> &Value {
    &v["extras"]["tmds"]
}

/// A name as it is in the file, but not endless. **Whoever shows it cleans it first:** a stranger can have written it.
pub fn name(v: &Value) -> String {
    let name = v["name"].as_str().unwrap_or_default();
    name.chars().take(100).collect()
}

/// Without what Blender puts behind the name of a second one: `Road.001`.
pub fn without_number(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((first, n)) if n.len() >= 3 && n.bytes().all(|b| b.is_ascii_digit()) => first,
        _ => name,
    }
}

/// What does not belong to the first picture, by its note or, where that is gone, by its name.
fn layer(v: &Value) -> Option<Layer> {
    let role = note(v)["role"].as_str();
    let by_note = Layer::ALL.into_iter().find(|l| Some(l.role()) == role);
    let name = without_number(v["name"].as_str().unwrap_or_default());
    let others = [Layer::Collision, Layer::Distance];
    by_note.or_else(|| others.into_iter().find(|l| name.ends_with(l.ending())))
}

/// All objects with a shape.
pub fn all(f: &File<'_>, said: &mut Said) -> Result<Vec<Object>> {
    let nodes = f.list("nodes");
    let places = places(nodes)?;
    let shown = index(&f.json, "scene")?.unwrap_or(0);
    let scenes = f.list("scenes");
    let mut out = Vec::new();
    let mut seen = vec![false; nodes.len()];
    if scenes.is_empty() {
        let roots: Vec<usize> = places.roots.clone();
        walk(f, &places, &roots, true, &mut seen, &mut out, said)?;
    } else {
        // The first one that is shown, then what belongs to it.
        let first = scenes.get(shown).ok_or_else(|| error("it has no scene"))?;
        let others = scenes.iter().enumerate().filter(|(i, _)| *i != shown);
        let all = std::iter::once((shown, first)).chain(others);
        for (i, scene) in all {
            let roots = children(scene, "nodes")?;
            walk(f, &places, &roots, i == shown, &mut seen, &mut out, said)?;
        }
    }
    if out.iter().all(|o| o.layer != Layer::Seen) {
        return bad("there is nothing in it that can be seen");
    }
    Ok(out)
}

struct Places {
    world: Vec<Place>,
    roots: Vec<usize>,
}

fn children(v: &Value, key: &str) -> Result<Vec<usize>> {
    let Some(all) = v.get(key).filter(|c| !c.is_null()) else {
        return Ok(Vec::new());
    };
    let whole = |n: &Value| n.as_u64().and_then(|n| usize::try_from(n).ok());
    let all = all.as_array().and_then(|l| l.iter().map(whole).collect());
    all.ok_or_else(|| error("its objects make no sense"))
}

/// Where each object is. Each has one above it at most, and none is inside of itself.
fn places(nodes: &[Value]) -> Result<Places> {
    let mut above: Vec<Option<usize>> = vec![None; nodes.len()];
    let mut below: Vec<Vec<usize>> = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        let all = children(n, "children")?;
        for &c in &all {
            match above.get_mut(c) {
                Some(slot @ None) => *slot = Some(i),
                Some(_) => return bad("an object in it is in two others at once"),
                None => return bad("its objects make no sense"),
            }
        }
        below.push(all);
    }
    let roots: Vec<usize> = (0..nodes.len()).filter(|&i| above[i].is_none()).collect();
    let mut world = vec![Place::HERE; nodes.len()];
    let mut open = roots.clone();
    let mut count = 0;
    while let Some(i) = open.pop() {
        count += 1;
        let own = own_place(&nodes[i])?;
        world[i] = match above[i] {
            Some(a) => world[a].around(&own),
            None => own,
        };
        open.extend(&below[i]);
    }
    if count != nodes.len() {
        return bad("an object in it is inside of itself");
    }
    Ok(Places { world, roots })
}

fn own_place(n: &Value) -> Result<Place> {
    if let Some(m) = floats::<16>(n, "matrix")? {
        return Ok(Place(std::array::from_fn(|r| {
            std::array::from_fn(|c| m[c * 4 + r])
        })));
    }
    let moved = floats::<3>(n, "translation")?.unwrap_or_default();
    let scale = floats::<3>(n, "scale")?.unwrap_or([1.0; 3]);
    let q = floats::<4>(n, "rotation")?.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let long = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if long < 1e-6 {
        return bad("an object in it is turned by nothing at all");
    }
    let [x, y, z, w] = q.map(|v| v / long);
    let r = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    Ok(Place(std::array::from_fn(|i| {
        let [a, b, c] = r[i];
        [a * scale[0], b * scale[1], c * scale[2], moved[i]]
    })))
}

/// Goes through what is in these. `is_first`: the scene that is shown; of another one only what belongs to it is taken.
fn walk(
    f: &File<'_>,
    places: &Places,
    roots: &[usize],
    is_first: bool,
    seen: &mut [bool],
    out: &mut Vec<Object>,
    said: &mut Said,
) -> Result<()> {
    let nodes = f.list("nodes");
    // The object, how deep it is, and what the one above it says.
    let mut open: Vec<(usize, usize, Option<Layer>, String)> = Vec::new();
    open.extend(roots.iter().rev().map(|&i| (i, 0, None, String::new())));
    while let Some((i, depth, above, group)) = open.pop() {
        let n = nodes
            .get(i)
            .ok_or_else(|| error("its objects make no sense"))?;
        if std::mem::replace(&mut seen[i], true) {
            said.twice = true;
            continue;
        }
        if n["extensions"]["KHR_node_visibility"]["visible"] == false {
            said.hidden = true;
            continue;
        }
        let layer = layer(n).or(above);
        let name = name(n);
        if let Some(mesh) = index(n, "mesh")? {
            if layer.is_none_or(|l| l == Layer::Seen) && !is_first {
                said.other_scenes = true;
            } else if n.get("skin").is_some() {
                return bad("it has bones, which can't be read yet. Save it without them");
            } else if out.len() == MAX_PARTS {
                return bad(format!("it has more than {MAX_PARTS} objects"));
            } else {
                out.push(Object {
                    name: name.clone(),
                    group: group.clone(),
                    layer: layer.unwrap_or_default(),
                    note: note(n).clone(),
                    mesh,
                    place: places.world[i],
                });
            }
        }
        let within = if depth == 0 { String::new() } else { name };
        let all = children(n, "children")?;
        let all = all.into_iter().rev();
        open.extend(all.map(|c| (c, depth + 1, layer, within.clone())));
    }
    Ok(())
}
