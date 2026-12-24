//! What somebody has changed on a thing of the game, in words.
//!
//! The original is saved and opened again in the very way of the file, and then the two are compared: places, what the materials look like, where the pictures
//! lie, and the colours at the corners, which have the game's light in them unless somebody has painted over it.

use std::collections::{BTreeSet, HashMap, HashSet};

use tmds_render::{Camera, RgbaTexture};

use super::objects::without_number;
use super::shapes::Pictures;
use super::{Opened, Opening, Origin, open_with};
use crate::place::apply;
use crate::read::{Document, Node};
use crate::things::Thing;
use crate::write::{Layer, Light};

/// The boxes of a grid in which corners are looked for, in metres, and how far off the same corner can be: numbers are rounded on their way through a file.
const BOX: f32 = 0.004;
const NEAR: f32 = 0.001;
/// The same on a picture, in parts of it.
const NEAR_ON_IT: f32 = 0.002;
/// So many names are said, and of the others only how many they are.
const NAMES: usize = 5;

/// What is different from the original.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// In sentences. **Names of materials, pictures and objects can be a stranger's.** Empty: nothing that can be told.
    pub different: Vec<String>,
    /// Nobody can tell whether the corners are painted, since the file does not say which light is in their colours.
    pub maybe_painted: bool,
}

type Cell = [i64; 3];

fn cell(p: [f32; 3]) -> Cell {
    p.map(|v| (v / BOX).round() as i64)
}

/// The box that a place is in, and those that it is right beside. Mostly there are none.
fn cells(p: [f32; 3]) -> impl Iterator<Item = Cell> {
    let own = cell(p);
    let sides: [[i64; 2]; 3] = std::array::from_fn(|k| {
        let off = p[k] / BOX - (p[k] / BOX).round();
        let near = 0.5 - NEAR / BOX;
        let side = i64::from(off > near) - i64::from(off < -near);
        [own[k], own[k].saturating_add(side)]
    });
    let is_at_an_edge = sides.iter().any(|s| s[0] != s[1]);
    let all = (1..8usize).filter(move |_| is_at_an_edge);
    let others = all.map(move |n| std::array::from_fn(|k| sides[k][n >> k & 1]));
    std::iter::once(own).chain(others)
}

fn count(n: usize, one: &str, more: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {more}"),
    }
}

fn names<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    let all: Vec<&str> = all.into_iter().collect();
    let first = all[..all.len().min(NAMES)].join(", ");
    match all.len().saturating_sub(NAMES) {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}

/// A corner as it is seen.
struct Corner<'a> {
    /// The first of a triangle.
    is_first: bool,
    at: [f32; 3],
    material: &'a str,
    /// Its place on the picture, in parts of it.
    on: Option<[f32; 2]>,
}

fn seen(d: &Document) -> impl Iterator<Item = &Node> {
    d.nodes.iter().filter(|n| n.layer == Layer::Seen)
}

fn each_corner<'a>(d: &'a Document, mut see: impl FnMut(Corner<'a>)) {
    for n in seen(d) {
        let Some(model) = n.model.and_then(|m| d.models.get(m)) else {
            continue;
        };
        for m in &model.meshes {
            let material = &model.materials[m.material];
            let on = material.texture.as_ref().filter(|t| !t.envmap);
            let on = on.and_then(|t| model.textures.get(t.texture));
            let size = on.map(|t| [t.width as f32, t.height as f32]);
            for (i, v) in m.primitives.iter().flat_map(|p| &p.vertices).enumerate() {
                let on = v.texcoord.zip(size);
                see(Corner {
                    is_first: i % 3 == 0,
                    at: apply(&n.transform, v.position),
                    material: without_number(&material.name),
                    on: on.map(|([s, t], [w, h])| [s / w, t / h]),
                });
            }
        }
    }
}

/// Each picture once.
fn pictures(d: &Document) -> Vec<&RgbaTexture> {
    let mut known = HashSet::new();
    let models = seen(d).filter_map(|n| d.models.get(n.model?));
    let mut all: Vec<&RgbaTexture> = models.flat_map(|m| &m.textures).collect();
    all.retain(|t| known.insert((t.width, t.height, crc32fast::hash(&t.rgba))));
    all
}

/// The original, saved and opened in the way of the file.
fn saved_again(original: &Thing, changed: &Opened) -> Option<Opened> {
    let files = || changed.in_file.values().filter(|m| m.is_light);
    // Lamps are never lit by another program.
    let light = if files().any(|m| !m.is_unlit) {
        Light::Program
    } else {
        Light::Game
    };
    let from = match files().find_map(|m| m.from) {
        // One that looks straight down has no upper side that we know.
        Some(from) if from[1].abs() < 0.999 => Camera {
            eye: [0.0; 3],
            target: from,
            ..original.first_look()
        },
        _ => original.first_look(),
    };
    let file = original.write(light, from).ok()?;
    let is_strict = changed.origin == Origin::Ours;
    open_with(&file.bytes, &Opening::default(), Pictures::new(), is_strict).ok()
}

/// What is different from the original.
pub fn compare(original: &Thing, changed: &Opened) -> Told {
    let Some(old) = saved_again(original, changed) else {
        return Told {
            different: vec!["It could not be compared with the original.".into()],
            maybe_painted: false,
        };
    };
    let (before, now) = (&old.document, &changed.document);
    let mut out = Vec::new();

    // Objects by their names, or their shapes': whoever gives an object another name leaves its shape's.
    let known = old.names();
    let new = seen(now).filter(|n| {
        let shape = n.model.and_then(|m| now.models.get(m)?.meshes.first());
        let shape = shape.map_or("", |m| m.name.as_str());
        let is_known = |n: &str| known.contains(super::without_turn(n));
        !(n.note["block"].is_string() || n.note["car"].is_string())
            && !is_known(&n.name)
            && !is_known(shape)
    });
    let new: BTreeSet<&str> = new.map(|n| without_number(&n.name)).collect();
    if !new.is_empty() {
        out.push(format!("New object: {}.", names(new)));
    }

    let mut corners: HashMap<Cell, Vec<Corner<'_>>> = HashMap::new();
    let mut old_triangles = 0;
    each_corner(before, |c| {
        old_triangles += usize::from(c.is_first);
        corners.entry(cell(c.at)).or_default().push(c);
    });
    let (mut looked_at, mut moved) = (HashSet::new(), 0);
    let (mut elsewhere, mut triangles) = (HashSet::new(), 0);
    each_corner(now, |c| {
        triangles += usize::from(c.is_first);
        let near = || cells(c.at).filter_map(|c| corners.get(&c)).flatten();
        if looked_at.insert(cell(c.at)) {
            moved += usize::from(near().next().is_none());
        }
        let Some(on) = c.on else { return };
        let mut same = near().filter(|o| o.material == c.material);
        let mut same = same.by_ref().filter_map(|o| o.on).peekable();
        let is_there = |o: [f32; 2]| (0..2).all(|k| (o[k] - on[k]).abs() < NEAR_ON_IT);
        if same.peek().is_some() && !same.any(is_there) {
            elsewhere.insert((cell(c.at), c.material));
        }
    });
    if triangles != old_triangles {
        out.push(format!(
            "It has {}. The original has {old_triangles}.",
            count(triangles, "triangle", "triangles")
        ));
    }
    if moved > 0 {
        let what = match moved {
            1 => "has moved or is new",
            _ => "have moved or are new",
        };
        out.push(format!("{} {what}.", count(moved, "corner", "corners")));
    }

    let of = |d: &'_ Document| -> BTreeSet<String> {
        let models = seen(d).filter_map(|n| d.models.get(n.model?));
        let all = models.flat_map(|m| m.meshes.iter().map(|q| &m.materials[q.material]));
        all.map(|m| without_number(&m.name).to_owned()).collect()
    };
    let (old_materials, materials) = (of(before), of(now));
    let mut say = |what: &str, all: Vec<&String>| {
        if !all.is_empty() {
            let all = names(all.into_iter().map(String::as_str));
            out.push(format!("{what} {all}."));
        }
    };
    say(
        "New material:",
        materials.difference(&old_materials).collect(),
    );
    say(
        "No longer there: the material",
        old_materials.difference(&materials).collect(),
    );
    let both = materials.intersection(&old_materials);
    let both = both.filter_map(|m| Some((m, old.in_file.get(m)?, changed.in_file.get(m)?)));
    let both: Vec<_> = both.collect();
    let other = both.iter().filter(|(_, o, n)| !n.looks.is_subset(&o.looks));
    say("Another look: the material", other.map(|m| m.0).collect());
    // Nobody knows which light it was, if the note is gone or of an older version.
    let is_unknown = |o: &super::InFile, n: &super::InFile| {
        o.is_light && !o.colours.is_empty() && !n.colours.is_empty() && n.from.is_none()
    };
    let maybe_painted = both.iter().any(|(_, o, n)| is_unknown(o, n));
    let painted = both.iter().filter(|(_, o, n)| {
        let near = |a: &[u8; 3], b: &[u8; 3]| (0..3).all(|k| a[k].abs_diff(b[k]) <= 1);
        let is_other = |c: &[u8; 3]| !o.colours.iter().any(|o| near(o, c));
        // Blender 5.2 loses the colours of some materials, and writes white for all of it. That is no paint, and who paints all white is not told so.
        let is_lost = n.colours.iter().all(|c| *c == [31; 3]);
        !is_unknown(o, n) && !is_lost && n.colours.iter().any(is_other)
    });
    let painted: Vec<&String> = painted.map(|m| m.0).collect();
    let is_hidden = changed.has_light_in_it && !changed.leaves_colours;
    if !painted.is_empty() {
        say("Painted at its corners: the material", painted);
        if is_hidden {
            let how =
                "The paint is not shown here. Tick \"Leave its colours as they are\" to see it.";
            out.push(how.into());
        }
    }

    if !elsewhere.is_empty() {
        let all = count(elsewhere.len(), "corner", "corners");
        out.push(format!("The picture lies otherwise at {all}."));
    }
    let old_pictures = pictures(before);
    let others = pictures(now)
        .into_iter()
        .filter(|p| !old_pictures.iter().any(|o| is_same(o, p)));
    let others: Vec<&str> = others.map(|p| without_number(&p.name)).collect();
    match others.len() {
        0 => {}
        1 => out.push(format!("Another picture: {}.", names(others))),
        n => out.push(format!("{n} other pictures: {}.", names(others))),
    }
    Told {
        different: out,
        maybe_painted,
    }
}

fn is_same(a: &RgbaTexture, b: &RgbaTexture) -> bool {
    // Of a pixel that cannot be seen the colour does not matter, and no program keeps it for certain.
    let pairs = a.rgba.as_chunks::<4>().0.iter();
    let mut pairs = pairs.zip(b.rgba.as_chunks::<4>().0);
    (a.width, a.height) == (b.width, b.height)
        && pairs.all(|(a, b)| a == b || a[3] == 0 && b[3] == 0)
}
