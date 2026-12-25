//! What a block in the real game has room for, beside what this one takes: quietly, since the studio shows larger ones, too.
//!
//! The numbers were measured in the game (own-blocks' page `real-ds.md` 3): what its own blocks have, and what is left of the memory in a race.

use std::collections::BTreeSet;

use tmds_render::formula::polygon_count;
use tmds_render::{RenderModel, RgbaTexture};

use super::compare::{is_same, names, pictures};
use super::objects::without_number;
use super::{Opened, Origin, ds};
use crate::things::Thing;
use crate::write::Layer;

/// About as many triangles or squares as half of the game's own blocks have at most, near and in the distance.
const NEAR: usize = 120;
const FAR: usize = 50;
/// A picture of one's own.
const SIDE: u32 = 64;
const COLOURS: usize = 16;
/// More are not counted.
const MANY: usize = 256;

/// In sentences. **Names can be a stranger's.** `original`: the game's block that it was made from.
pub fn in_the_real_game(o: &Opened, original: Option<&Thing>) -> Vec<String> {
    let [near, far] = [Layer::Seen, Layer::Distance].map(|l| ds::polygons(o, l));
    let mut has = format!("This one has about {near}");
    if let Some(t) = original {
        has.push_str(&format!("; the game's own has {}", polygons(t)));
    }
    has.push_str(&match far {
        0 => ". It has no model of its own for the distance.".to_owned(),
        n => format!(". In the distance it has about {n}."),
    });
    let mut out = vec![
        "With the command line: \"tmds blocks make\" makes a block of your own out of it, and that can go into a copy of your game.".to_owned(),
        format!("A block there has about {NEAR} triangles or squares, and {FAR} in the distance."),
        has,
    ];

    let models = original.iter().flat_map(|t| &t.shapes);
    let theirs: Vec<&RgbaTexture> = models.flat_map(|s| &s.model.textures).collect();
    let all = pictures(&o.document);
    let own = all.iter().filter(|p| !theirs.iter().any(|t| is_same(t, p)));
    let own: Vec<&&RgbaTexture> = own.collect();
    let largest = own.iter().max_by_key(|p| p.width * p.height);
    // Of one of the game's blocks nobody can say without the game which pictures are new.
    let is_known = original.is_some() || o.origin == Origin::Elsewhere;
    if let Some(p) = largest.filter(|_| is_known) {
        let colours = match colours(p) {
            None => format!("more than {MANY}"),
            Some(n) => n.to_string(),
        };
        let is = match own.len() {
            1 => "1 picture is new:".to_owned(),
            n => format!("{n} pictures are new. The largest has"),
        };
        out.push(format!(
            "{is} {} x {} in {colours} colours. There is room for about {SIDE} x {SIDE} in {COLOURS}. One from another block there costs nothing.",
            p.width, p.height
        ));
    } else if is_known && !all.is_empty() {
        out.push("Its pictures are the game's, and cost nothing there.".into());
    }

    // The game gives all of a track's materials its own colours when it loads them.
    let models = o.document.nodes.iter().filter(|n| n.layer == Layer::Seen);
    let models = models.filter_map(|n| o.document.models.get(n.model?));
    let materials = models.flat_map(|m| &m.materials);
    let lost: BTreeSet<&str> = materials
        .filter(|m| m.light_mask != 0)
        .map(|m| without_number(&m.name))
        .filter(|name| {
            let looks = o.in_file.get(*name).map(|m| &m.looks);
            looks.is_some_and(|l| l.iter().any(|(colour, ..)| *colour != [31; 3]))
        })
        .collect();
    if !lost.is_empty() {
        let all = names(lost);
        out.push(format!(
            "The game gives materials its own colours, so there that of {all} has to be in a picture or in the corners."
        ));
    }
    out
}

/// As the DS counts them: a square is one.
fn polygons(t: &Thing) -> usize {
    let of = |m: &RenderModel| -> usize {
        let seen = m.meshes.iter();
        let seen = seen.filter(|q| m.materials.get(q.material).is_some_and(|m| m.alpha > 0));
        let all = seen.flat_map(|q| &q.primitives);
        all.map(|p| polygon_count(p.kind, p.vertices.len())).sum()
    };
    let parts = t.parts.iter().filter(|p| p.layer == Layer::Seen);
    let shapes = parts.filter_map(|p| t.shapes.get(p.shape?));
    shapes.map(|s| of(&s.model)).sum()
}

/// How many different ones the DS would see, or `None` for very many.
fn colours(p: &RgbaTexture) -> Option<usize> {
    let mut all = BTreeSet::new();
    for c in p.rgba.as_chunks::<4>().0 {
        // What cannot be seen is one of them.
        let seen = (c[3] > 0).then(|| [c[0] >> 3, c[1] >> 3, c[2] >> 3]);
        if all.insert(seen) && all.len() > MANY {
            return None;
        }
    }
    Some(all.len())
}
