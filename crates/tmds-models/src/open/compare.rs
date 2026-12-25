//! What somebody has changed on a thing of the game, in words.
//!
//! The original is saved and opened again in the very way of the file, in the light and from the side that the file names, and then the two are compared
//! triangle by triangle: places, materials and what they look like, where the pictures lie, shading, and the colours at the corners. Those have the game's light
//! in them unless somebody has painted over it, and Blender leaves them alone whatever else somebody does.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tmds_render::math::transform_dir;
use tmds_render::{Camera, RgbaTexture};

use super::objects::without_number;
use super::shapes::{InFile, Pictures};
use super::{Opened, Opening, Origin, open_with};
use crate::place::apply;
use crate::read::{Document, Node};
use crate::things::{LIT_AS_CAR, LIT_AS_NEUTRAL, LIT_AS_RACE, Thing};
use crate::write::{LIT_BY_PROGRAM, Layer, Light};

/// The boxes of a grid in which corners are looked for, in metres, and how far off the same corner can be: numbers are rounded on their way through a file.
const BOX: f32 = 0.004;
const NEAR: f32 = 0.001;
/// The same on a picture, in parts of it.
const NEAR_ON_IT: f32 = 0.002;
/// Two directions with less than this in common are two: some 18 degrees apart.
const ALIKE: f32 = 0.95;
/// So many names are said, and of the others only how many they are.
const NAMES: usize = 5;
/// Several files can have been put together. More kinds of light than this are not looked at.
const LIGHTS: usize = 4;

/// The original in the light that has this name in files (`lit_as`), with all that a file can have. `None`: there is no such light.
pub type InLight<'a> = &'a dyn Fn(&str) -> Option<Thing>;

/// What is different from the original.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// In sentences. **Names of materials, pictures and objects can be a stranger's.** Empty: nothing that can be told.
    pub different: Vec<String>,
    /// The materials whose corners somebody has painted.
    pub painted: Vec<String>,
    /// Nobody can tell whether the corners are painted, since the file does not say which light is in their colours.
    pub maybe_painted: bool,
}

impl Told {
    /// What is said if nothing is different: what was looked at, and no more.
    pub fn nothing(&self) -> &'static str {
        if self.maybe_painted {
            "Nothing is different in its shape, materials, pictures and shading."
        } else {
            "Nothing is different in its shape, materials, pictures, colours and shading."
        }
    }
}

/// How the sentence about [`Told::painted`] begins.
pub(super) const PAINTED: &str = "Painted:";

type Cell = [i64; 3];
type Colour = [u8; 3];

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

pub(super) fn names<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    let all: Vec<&str> = all.into_iter().collect();
    let first = all[..all.len().min(NAMES)].join(", ");
    match all.len().saturating_sub(NAMES) {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}

fn of_layer(d: &Document, layer: Layer) -> impl Iterator<Item = &Node> {
    d.nodes.iter().filter(move |n| n.layer == layer)
}

/// A corner as it is in the world.
#[derive(Clone, Copy)]
struct Corner {
    at: [f32; 3],
    /// Its place on the picture, in parts of it.
    on: Option<[f32; 2]>,
    normal: Option<[f32; 3]>,
    /// What the file has there, whatever is shown.
    colour: Option<Colour>,
}

struct Triangle<'a> {
    material: &'a str,
    corners: [Corner; 3],
}

fn each_triangle<'a>(o: &'a Opened, layer: Layer, mut see: impl FnMut(Triangle<'a>)) {
    let d = &o.document;
    for n in of_layer(d, layer) {
        let Some((i, model)) = n.model.and_then(|m| Some((m, d.models.get(m)?))) else {
            continue;
        };
        for (k, m) in model.meshes.iter().enumerate() {
            let material = &model.materials[m.material];
            let on = material.texture.as_ref().filter(|t| !t.envmap);
            let on = on.and_then(|t| model.textures.get(t.texture));
            let size = on.map(|t| [t.width as f32, t.height as f32]);
            let colours = o.colours.get(i).and_then(|m| m.get(k));
            let all: Vec<Corner> = m
                .primitives
                .iter()
                .flat_map(|p| &p.vertices)
                .enumerate()
                .map(|(c, v)| Corner {
                    at: apply(&n.transform, v.position),
                    on: v.texcoord.zip(size).map(|([s, t], [w, h])| [s / w, t / h]),
                    normal: v.normal.map(|d| transform_dir(d, &n.transform.rotation)),
                    colour: colours.and_then(|all| all.get(c).copied()),
                })
                .collect();
            for corners in all.as_chunks::<3>().0 {
                see(Triangle {
                    material: without_number(&material.name),
                    corners: *corners,
                });
            }
        }
    }
}

fn is_near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 2.0 * NEAR)
}

/// The original's triangles, to be found by their corners.
struct Shape<'a> {
    triangles: Vec<Triangle<'a>>,
    /// Which triangles have a corner here.
    corners: HashMap<Cell, Vec<usize>>,
}

/// The original's triangle that is where a changed one is.
struct Same<'s, 'a> {
    triangle: &'s Triangle<'a>,
    /// Which of its corners is which.
    corners: [usize; 3],
    /// Its number, and those of others that lie on it and are as good: they can have other colours.
    all: Vec<(usize, [usize; 3])>,
    /// All that have these corners. Blender keeps only one of several.
    there: Vec<(usize, [usize; 3])>,
}

impl<'a> Shape<'a> {
    fn of(o: &'a Opened, layer: Layer) -> Self {
        let mut out = Self {
            triangles: Vec::new(),
            corners: HashMap::new(),
        };
        each_triangle(o, layer, |t| {
            for c in &t.corners {
                let all = out.corners.entry(cell(c.at)).or_default();
                if all.last() != Some(&out.triangles.len()) {
                    all.push(out.triangles.len());
                }
            }
            out.triangles.push(t);
        });
        out
    }

    fn at(&self, p: [f32; 3]) -> impl Iterator<Item = usize> {
        let all = cells(p).filter_map(|c| self.corners.get(&c)).flatten();
        let has = move |t: &usize| self.triangles[*t].corners.iter().any(|c| is_near(c.at, p));
        all.copied().filter(has)
    }

    fn has_corner(&self, p: [f32; 3]) -> bool {
        self.at(p).next().is_some()
    }

    /// The one with these corners. If several lie on each other, the one that has most in common: the material, the side, the picture and the shading.
    fn same(&self, t: &Triangle<'_>) -> Option<Same<'_, 'a>> {
        const WAYS: [[usize; 3]; 6] = [
            [0, 1, 2],
            [1, 2, 0],
            [2, 0, 1],
            [0, 2, 1],
            [2, 1, 0],
            [1, 0, 2],
        ];
        let (mut most, mut all, mut there) = (0, Vec::new(), Vec::new());
        for number in self.at(t.corners[0].at) {
            let o = &self.triangles[number];
            for way in WAYS {
                let pairs = || way.iter().map(|&k| &o.corners[k]).zip(&t.corners);
                if !pairs().all(|(o, c)| is_near(o.at, c.at)) {
                    continue;
                }
                there.push((number, way));
                let is_same_side = (way[1] + 3 - way[0]) % 3 == 1;
                let worth = [
                    pairs().all(|(o, c)| is_shaded_alike(o, c)),
                    pairs().all(|(o, c)| is_on_the_same_place(o, c)),
                    is_same_side,
                    o.material == t.material,
                ];
                let worth = worth.iter().rev().fold(1, |sum, w| 2 * sum + u8::from(*w));
                if worth > most {
                    most = worth;
                    all.clear();
                }
                if worth == most {
                    all.push((number, way));
                }
            }
        }
        let (number, corners) = *all.first()?;
        Some(Same {
            triangle: &self.triangles[number],
            corners,
            all,
            there,
        })
    }
}

/// Also if one of them has no picture.
fn is_on_the_same_place(a: &Corner, b: &Corner) -> bool {
    let both = a.on.zip(b.on);
    both.is_none_or(|(a, b)| (0..2).all(|k| (a[k] - b[k]).abs() < NEAR_ON_IT))
}

fn is_shaded_alike(a: &Corner, b: &Corner) -> bool {
    let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
    a.normal.zip(b.normal).is_none_or(|(a, b)| {
        let long = (dot(a, a) * dot(b, b)).sqrt();
        long <= 0.0 || dot(a, b) >= ALIKE * long
    })
}

/// Which light a material has in its colours: its name, and from where it is seen.
type Lit = (String, [i32; 3]);

fn lit(m: &InFile) -> Option<Lit> {
    let from = m.from?;
    let name = m.lit_as.clone().filter(|n| n != LIT_BY_PROGRAM)?;
    Some((name, from.map(|v| (v * 1e6).round() as i32)))
}

/// The original in one light.
struct Baked {
    opened: Opened,
    /// The colours at the corners of each triangle.
    colours: Vec<[Option<Colour>; 3]>,
    /// The least and the most of each in all of it.
    range: Option<[Colour; 2]>,
}

fn saved_again(original: &Thing, lit: Option<&Lit>, is_strict: bool) -> Option<Opened> {
    let from = original.first_look();
    let from = match lit {
        Some((_, d)) => Camera {
            eye: [0.0; 3],
            target: d.map(|v| v as f32 / 1e6),
            ..from
        },
        None => from,
    };
    let file = original.write(Light::Game, from).ok()?;
    open_with(&file.bytes, &Opening::default(), Pictures::new(), is_strict).ok()
}

impl Baked {
    fn new(original: InLight<'_>, lit: &Lit) -> Option<Self> {
        // One that looks straight down has no upper side that we know.
        if lit.1[1].abs() > 999_990 {
            return None;
        }
        let opened = saved_again(&original(&lit.0)?, Some(lit), false)?;
        let mut colours = Vec::new();
        each_triangle(&opened, Layer::Seen, |t| {
            colours.push(t.corners.map(|c| c.colour));
        });
        let mut range: Option<[Colour; 2]> = None;
        for c in colours.iter().flatten().flatten() {
            let [lo, hi] = range.get_or_insert([*c, *c]);
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(c[k]), hi[k].max(c[k]));
            }
        }
        Some(Self {
            opened,
            colours,
            range,
        })
    }

    /// Whether a new corner's colour can have come out of the old ones, as where Blender divides an edge.
    fn has_between(&self, c: Colour) -> bool {
        self.range.is_some_and(|[lo, hi]| {
            (0..3).all(|k| c[k] + 1 >= lo[k] && c[k] <= hi[k].saturating_add(1))
        })
    }
}

/// Whether the DS's own values in the file are the original's in that light. Else the colours are of a light that is not known here.
fn has_its_values(n: &InFile, o: Option<&InFile>) -> bool {
    n.values.is_empty() || o.is_none_or(|o| n.values.is_subset(&o.values))
}

/// What is different from the original.
pub fn compare(original: InLight<'_>, changed: &Opened) -> Told {
    // Each light once, and what comes out of it.
    let mut lights: BTreeMap<Lit, Option<Baked>> = BTreeMap::new();
    for l in changed.in_file.values().filter_map(lit) {
        if lights.len() < LIGHTS {
            let baked = Baked::new(original, &l);
            lights.entry(l).or_insert(baked);
        }
    }
    // Shape, materials and pictures are the same in every light, but for lamps, of which some are out. If nobody says which light it was, it is the one that
    // fits best.
    let known = lights.keys().next().map(|(name, _)| name.as_str());
    let all = known.map_or(vec![LIT_AS_RACE, LIT_AS_NEUTRAL, LIT_AS_CAR], |l| vec![l]);
    let mut best: Option<Told> = None;
    for name in all {
        let Some(thing) = original(name) else {
            continue;
        };
        let told = compare_with(&thing, changed, &lights);
        if best
            .as_ref()
            .is_none_or(|b| told.different.len() < b.different.len())
        {
            best = Some(told);
        }
        if best.as_ref().is_some_and(|b| b.different.is_empty()) {
            break;
        }
    }
    best.unwrap_or_else(could_not)
}

fn could_not() -> Told {
    Told {
        different: vec!["It could not be compared with the original.".into()],
        ..Told::default()
    }
}

fn compare_with(thing: &Thing, changed: &Opened, lights: &BTreeMap<Lit, Option<Baked>>) -> Told {
    let only = match lights.len() {
        1 => lights.keys().next().cloned(),
        _ => None,
    };
    let Some(old) = saved_again(thing, None, changed.origin == Origin::Ours) else {
        return could_not();
    };
    let mut out = Vec::new();

    // Objects by their names, or their shapes': whoever gives an object another name leaves its shape's.
    let known = old.names();
    let now = &changed.document;
    let new = of_layer(now, Layer::Seen).filter(|n| {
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

    let before = Shape::of(&old, Layer::Seen);
    let old_materials: BTreeSet<&str> = before.triangles.iter().map(|t| t.material).collect();
    let mut materials: BTreeSet<&str> = BTreeSet::new();
    let (mut triangles, mut others, mut joined) = (0, 0, 0);
    let mut found = Found::new(&before);
    let (mut looked_at, mut moved) = (HashSet::new(), 0);
    let (mut elsewhere, mut shaded) = (HashSet::new(), HashSet::new());
    // The colours that are paint, by material; and whether there are some of which nobody knows. White alone is none: see below.
    let mut painted: BTreeSet<&str> = BTreeSet::new();
    let mut not_white: BTreeSet<&str> = BTreeSet::new();
    let mut maybe_painted = false;
    each_triangle(changed, Layer::Seen, |t| {
        triangles += 1;
        materials.insert(t.material);
        let mut has_all = true;
        for c in &t.corners {
            if looked_at.insert(cell(c.at)) {
                moved += usize::from(!before.has_corner(c.at));
            }
            has_all &= before.has_corner(c.at);
        }
        let same = before.same(&t);
        found.see(same.as_ref());
        let is_same_material = same
            .as_ref()
            .is_some_and(|s| s.triangle.material == t.material);
        joined += usize::from(has_all && same.is_none());
        others +=
            usize::from(same.is_some() && !is_same_material && old_materials.contains(t.material));
        let n = changed.in_file.get(t.material);
        // Its own light; else, as for a new material on old faces, the only one that there is.
        let own = n.and_then(lit).or_else(|| only.clone());
        let baked = own.as_ref().and_then(|l| lights.get(l)?.as_ref());
        let baked =
            baked.filter(|b| n.is_none_or(|n| has_its_values(n, b.opened.in_file.get(t.material))));
        let is_by_program = n.is_some_and(|n| n.lit_as.as_deref() == Some(LIT_BY_PROGRAM));
        for (k, c) in t.corners.iter().enumerate() {
            let was = same.as_ref().map(|s| &s.triangle.corners[s.corners[k]]);
            if let Some(was) = was {
                if is_same_material && !is_on_the_same_place(was, c) {
                    elsewhere.insert((cell(c.at), t.material));
                }
                let there = same.iter().flat_map(|s| &s.there);
                let mut there = there.map(|(n, way)| &before.triangles[*n].corners[way[k]]);
                if !there.any(|o| is_shaded_alike(o, c)) {
                    shaded.insert(cell(c.at));
                }
            }
            let Some(colour) = c.colour else { continue };
            if colour != [31; 3] {
                not_white.insert(t.material);
            }
            let near = |a: Colour| (0..3).all(|k| a[k].abs_diff(colour[k]) <= 1);
            let is_paint = match (&same, baked) {
                // No light was in it, so whatever is there is somebody's. Black is what some programs write for nothing.
                _ if is_by_program => Some(colour != [31; 3] && colour != [0; 3]),
                (Some(s), Some(b)) => {
                    let was = |(n, way): &(usize, [usize; 3])| b.colours.get(*n)?[way[k]];
                    let mut all = s.all.iter().filter_map(was).peekable();
                    all.peek().is_some().then(|| !all.any(near))
                }
                (None, Some(b)) => Some(!b.has_between(colour)),
                (Some(s), None) => {
                    // Colours of their own are the same in every light.
                    let is_light = |m: &str| old.in_file.get(m).is_none_or(|m| m.is_light);
                    let was = |(n, way): &(usize, [usize; 3])| {
                        before.triangles[*n].corners[way[k]].colour
                    };
                    let mut all = s.all.iter().filter_map(was).peekable();
                    let is_known = all.peek().is_some() && !is_light(s.triangle.material);
                    is_known.then(|| !all.any(near))
                }
                (None, None) => None,
            };
            match is_paint {
                Some(true) => {
                    painted.insert(t.material);
                }
                Some(false) => {}
                None => maybe_painted = true,
            }
        }
    });
    if changed.origin == Origin::Ours {
        // As we have written it: nobody has touched it.
        maybe_painted = false;
    }
    // Blender 5.2 loses the colours of some materials, and writes white for all of it. That is no paint, and who paints all white is not told so.
    painted.retain(|m| not_white.contains(m));

    if triangles != before.triangles.len() && !found.is_all(triangles) {
        out.push(format!(
            "It has {}. The original has {}.",
            count(triangles, "triangle", "triangles"),
            before.triangles.len()
        ));
    }
    if moved > 0 {
        let what = match moved {
            1 => "has moved or is new",
            _ => "have moved or are new",
        };
        out.push(format!("{} {what}.", count(moved, "corner", "corners")));
    }
    if joined > 0 {
        let what = count(joined, "triangle joins", "triangles join");
        out.push(format!("{what} the old corners in another way."));
    }
    let mut say = |what: &str, all: Vec<&str>| {
        if !all.is_empty() {
            out.push(format!("{what} {}.", names(all)));
        }
    };
    say(
        "New material:",
        materials.difference(&old_materials).copied().collect(),
    );
    say(
        "No longer there: the material",
        old_materials.difference(&materials).copied().collect(),
    );
    let other = materials.intersection(&old_materials).filter(|m| {
        let both = old.in_file.get(**m).zip(changed.in_file.get(**m));
        both.is_some_and(|(o, n)| !n.looks.is_subset(&o.looks))
    });
    say("Another look: the material", other.copied().collect());
    say(PAINTED, painted.iter().copied().collect());
    if others > 0 {
        let what = count(others, "triangle has", "triangles have");
        out.push(format!("{what} another material."));
    }
    if !elsewhere.is_empty() {
        let all = count(elsewhere.len(), "corner", "corners");
        out.push(format!("The picture lies otherwise at {all}."));
    }
    if !shaded.is_empty() {
        let all = count(shaded.len(), "corner", "corners");
        out.push(format!("Smoother or flatter at {all}."));
    }
    let old_pictures = pictures(&old.document);
    let new = pictures(now)
        .into_iter()
        .filter(|p| !old_pictures.iter().any(|o| is_same(o, p)));
    let new: Vec<&str> = new.map(|p| without_number(&p.name)).collect();
    match new.len() {
        0 => {}
        1 => out.push(format!("Another picture: {}.", names(new))),
        n => out.push(format!("{n} other pictures: {}.", names(new))),
    }
    for (layer, what) in [
        (
            Layer::Collision,
            "The shape that cars drive on is another one in the file.",
        ),
        (
            Layer::Distance,
            "The simple model for the distance is another one in the file.",
        ),
    ] {
        // Whoever has thrown it away has not changed it.
        if of_layer(now, layer).next().is_some() && is_another(&old, changed, layer) {
            out.push(what.into());
        }
    }
    Told {
        different: out,
        painted: painted.into_iter().map(str::to_owned).collect(),
        maybe_painted,
    }
}

/// Which of the original's triangles are still there.
struct Found {
    old: Vec<bool>,
    /// Something is not where the original has anything.
    has_new: bool,
}

impl Found {
    fn new(before: &Shape<'_>) -> Self {
        Self {
            old: vec![false; before.triangles.len()],
            has_new: false,
        }
    }

    fn see(&mut self, same: Option<&Same<'_, '_>>) {
        self.has_new |= same.is_none();
        for (n, _) in same.iter().flat_map(|s| &s.there) {
            self.old[*n] = true;
        }
    }

    /// Whether so many are all of them, but for some that lay exactly on others.
    fn is_all(&self, triangles: usize) -> bool {
        triangles <= self.old.len() && !self.has_new && self.old.iter().all(|f| *f)
    }
}

/// Places and materials of what is not seen.
fn is_another(old: &Opened, changed: &Opened, layer: Layer) -> bool {
    let before = Shape::of(old, layer);
    let (mut triangles, mut is_other) = (0, false);
    let mut found = Found::new(&before);
    each_triangle(changed, layer, |t| {
        triangles += 1;
        let same = before.same(&t);
        found.see(same.as_ref());
        is_other |= same.is_some_and(|s| s.triangle.material != t.material);
    });
    is_other || !found.is_all(triangles)
}

/// Each picture once.
pub(super) fn pictures(d: &Document) -> Vec<&RgbaTexture> {
    let mut known = HashSet::new();
    let models = of_layer(d, Layer::Seen).filter_map(|n| d.models.get(n.model?));
    let mut all: Vec<&RgbaTexture> = models.flat_map(|m| &m.textures).collect();
    all.retain(|t| known.insert((t.width, t.height, crc32fast::hash(&t.rgba))));
    all
}

pub(super) fn is_same(a: &RgbaTexture, b: &RgbaTexture) -> bool {
    // Of a pixel that cannot be seen the colour does not matter, and no program keeps it for certain.
    let pairs = a.rgba.as_chunks::<4>().0.iter();
    let mut pairs = pairs.zip(b.rgba.as_chunks::<4>().0);
    (a.width, a.height) == (b.width, b.height)
        && pairs.all(|(a, b)| a == b || a[3] == 0 && b[3] == 0)
}
