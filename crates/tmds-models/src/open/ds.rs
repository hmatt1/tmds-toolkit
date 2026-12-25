//! What the real game could have of a changed block: polygons in whole numbers, light or colours at the corners, and pictures with few colours
//! (`docs/studio/model-import.md` 12). How it is packed is in `nsbmd.rs`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;

use tmds_render::math::transform_dir;
use tmds_render::presets::NO_SPECULAR;
use tmds_render::{Material, MaterialTexture, ModelTransform, RenderModel, Rgb5, RgbaTexture};

use super::compare::is_same;
use super::in_place::seen_from;
use super::objects::without_number;
use super::original::Game;
use super::pictures::Picture;
use super::{Opened, StandsFor, Subject};
use crate::convert::{Converter, Spec, Use};
use crate::place::apply;
use crate::write::Layer;

/// 1 m.
const ONE: f64 = 4096.0;
/// So far off, in 1/4096 m, a corner can be from the plane of the other three: 1.6 cm. The game's own squares are twisted a little in its curves; with this, all its
/// blocks together have 1 % more polygons than there (`tests/game.rs`).
const FLAT: f64 = 64.0;
/// And so far, in 1/16 of a pixel, from where the picture would lie there: a square has it stretched evenly over all of it.
const EVEN: f64 = 16.0;
/// So many neighbours of a triangle are looked at on each of its sides. More than one is unusual, and thousands are a file that is to keep a computer busy.
const NEIGHBOURS: usize = 4;
/// A model counts its materials in one byte.
const MOST_MATERIALS: usize = 255;
/// And a picture its colours, from 0.
const MOST_COLOURS: usize = 256;
/// The longest name in a file of the game.
const LONGEST: usize = 16;
/// Before the names of what is not the game's. It treats some names in a way of its own, and none of them begins like this.
const OWN: &str = "own_";

/// How large a picture of one's own can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnPictures {
    pub longest_side: u16,
    /// At most 256. One of them is the hole, if there are any.
    pub colours: usize,
}

impl Default for OwnPictures {
    /// What there is room for, about (`real-ds.md` 3).
    fn default() -> Self {
        Self {
            longest_side: 64,
            colours: 16,
        }
    }
}

/// A block as the DS can have it.
#[derive(Clone, Debug, PartialEq)]
pub struct DsLook {
    pub near: DsModel,
    /// `None`: the file has no simple model for the distance.
    pub far: Option<DsModel>,
    /// What is different then, in sentences. **Names can be a stranger's.**
    pub said: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DsModel {
    pub materials: Vec<DsMaterial>,
    pub pictures: Vec<DsPicture>,
}

impl DsModel {
    pub fn polygons(&self) -> usize {
        self.materials.iter().map(|m| m.polygons.len()).sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DsMaterial {
    /// The game's block's own, or a new one that begins with `own_`, or one of the names by which the game knows what does not shine. At most 16 letters, and each only once in a model.
    pub name: String,
    /// It is one of the game's block's. What is not here can be taken from there: which palette, how it reflects.
    pub is_the_games: bool,
    pub polygon_attr: u32,
    /// In [`DsModel::pictures`].
    pub picture: Option<usize>,
    /// It shows its picture as a mirror does, by the directions of its corners ([`DsCorner::mirror`]). Only the game's do.
    pub reflects: bool,
    /// Across and down.
    pub wrap: [Wrap; 2],
    /// Three or four corners each, the front where they go round against the clock.
    pub polygons: Vec<Vec<DsCorner>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    #[default]
    Once,
    Again,
    /// Again, and every other time the other way round.
    Mirrored,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DsCorner {
    /// Seen from the block's own place, in 1/4096 m.
    pub at: [i32; 3],
    pub light: DsLight,
    /// Its direction in 1/512, if the material reflects: it can have a colour of its own as well.
    pub mirror: Option<[i16; 3]>,
    /// Where on the picture, in 1/16 of its pixels. It can be more than the 16 bits of a command hold.
    pub on: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DsLight {
    /// The game lights it. A direction in 1/512.
    Normal([i16; 3]),
    /// A colour of its own, without light.
    Colour(Rgb5),
    /// Neither is there, as in some of the game's: it has the colour of the material.
    Material,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DsPicture {
    /// One of the game's, by its name there.
    Game { name: String, size: [u16; 2] },
    Own {
        /// Made out of what is in it. So the same picture has the same name, wherever it is.
        name: String,
        size: [u16; 2],
        colours: Vec<Rgb5>,
        /// The first of the colours is a hole.
        has_holes: bool,
        /// Which of the colours, row by row.
        texels: Vec<u8>,
    },
}

impl DsPicture {
    pub fn name(&self) -> &str {
        match self {
            Self::Game { name, .. } | Self::Own { name, .. } => name,
        }
    }

    pub fn size(&self) -> [u16; 2] {
        match self {
            Self::Game { size, .. } | Self::Own { size, .. } => *size,
        }
    }
}

/// What of the game a file can have.
#[derive(Default)]
pub(super) struct Known {
    /// The materials of the block, near and in the distance.
    pub materials: BTreeSet<String>,
    /// Of all blocks of the environment, if one of the file's is not this block's.
    pub pictures: Vec<RgbaTexture>,
    /// The block's models, and their files: near, and in the distance.
    pub models: [Option<RenderModel>; 2],
    pub paths: [Vec<String>; 2],
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Known {
    fn picture(&self, t: &RgbaTexture) -> Option<&RgbaTexture> {
        self.pictures.iter().find(|k| is_same(k, t))
    }

    pub fn of(stands_for: &StandsFor, game: &Game<'_>, o: &Opened) -> Result<Self, String> {
        let environment = stands_for.environment;
        // The simple model for the distance, if there is one.
        let low = |m: &str| -> Option<String> {
            let low = format!("{}_low.nsbmd", m.strip_suffix(".nsbmd")?);
            (game.read)(&low).is_some().then_some(low)
        };
        let mut known = Self::default();
        let mut converter = Converter::default();
        let colours = (game.colours[environment.index()], Rgb5::default());
        let mut read = |path: &str| -> Result<RenderModel, String> {
            let spec = Spec {
                path: path.to_owned(),
                usage: Use::Model,
            };
            Ok(converter.convert(colours, &spec, game.read)?.model)
        };
        let add = |known: &mut Self, all: Vec<RgbaTexture>| {
            for t in all {
                if known.picture(&t).is_none() {
                    known.pictures.push(t);
                }
            }
        };
        for m in &stands_for.models {
            for (far, path) in [Some(m.clone()), low(m)].into_iter().enumerate() {
                let Some(path) = path else { continue };
                let model = read(&path)?;
                let names = model.materials.iter().map(|m| m.name.clone());
                known.materials.extend(names);
                add(&mut known, model.textures.clone());
                known.models[far].get_or_insert(model);
                let file = (game.read)(&path).ok_or("the game's block cannot be read")?;
                known.files.insert(path.clone(), file);
                known.paths[far].push(path);
            }
        }
        let mut all = o.document.models.iter().flat_map(|m| &m.textures);
        if all.any(|t| known.picture(t).is_none()) {
            // The landscape's ground is loaded before any block, and stays (`trackSceneLoad`): whoever has its picture on a block gets it for nothing.
            let ground = tmds_core::tracks::ground_name(environment);
            let ground = tmds_core::pieces::model_file(&format!("misc/{ground}/{ground}"));
            if let Ok(model) = read(&ground.to_ascii_lowercase()) {
                add(&mut known, model.textures);
            }
            // One of another block of the environment costs nothing, either.
            let others = game.catalog.env(environment).pieces.values();
            let others = others.flat_map(|p| {
                let ground = p.ground_model(environment);
                ground.into_iter().chain(p.raised_models(environment))
            });
            let others: BTreeSet<String> = others
                .map(|m| tmds_core::pieces::model_file(&m).to_ascii_lowercase())
                .collect();
            for m in others.iter().filter(|m| !stands_for.models.contains(m)) {
                for path in [Some(m.clone()), low(m)].into_iter().flatten() {
                    // A picture that cannot be read is not the same as any.
                    if let Ok(model) = read(&path) {
                        add(&mut known, model.textures);
                    }
                }
            }
        }
        Ok(known)
    }
}

/// What the DS can have of a block. `o`: opened in the light of a race, as the block is shown on a track.
///
/// # Errors
/// In words: it is no block of the game, the game's cannot be read, or it is larger than the DS can count.
pub fn for_the_ds(
    o: &Opened,
    block: &Subject,
    game: &Game<'_>,
    own: OwnPictures,
) -> Result<DsLook, String> {
    let stands_for = StandsFor::new(block, game.catalog).ok_or("it is no block of the game")?;
    let known = Known::of(&stands_for, game, o)?;
    made(o, stands_for.saved_at(), &known, own)
}

/// What goes on while a file is taken apart.
struct Work<'a> {
    o: &'a Opened,
    known: &'a Known,
    own: OwnPictures,
    /// Materials that are not the game's, and whose colour is in a picture now.
    in_pictures: BTreeSet<String>,
    glows: BTreeSet<String>,
    smaller: BTreeSet<String>,
    fewer_colours: BTreeSet<String>,
    thin: BTreeSet<String>,
    /// They do not shine here, and there is no name left by which the game would know that.
    shines: BTreeSet<String>,
    too_small: usize,
}

pub(super) fn made(
    o: &Opened,
    saved_at: &ModelTransform,
    known: &Known,
    own: OwnPictures,
) -> Result<DsLook, String> {
    let (near, mut said) = layer(o, Layer::Seen, saved_at, known, own)?;
    if near.polygons() == 0 {
        return Err("nothing of it is large enough for the DS".into());
    }
    let (far, more) = layer(o, Layer::Distance, saved_at, known, own)?;
    said.extend(
        more.into_iter()
            .filter(|t| !said.contains(t))
            .collect::<Vec<_>>(),
    );
    let far = (far.polygons() > 0).then_some(far);
    if far.is_none() {
        said.push("It has no simple model for the distance.".into());
    }
    Ok(DsLook { near, far, said })
}

/// One layer of a file, which can be empty, and what is different there, in sentences.
pub(super) fn layer(
    o: &Opened,
    layer: Layer,
    saved_at: &ModelTransform,
    known: &Known,
    own: OwnPictures,
) -> Result<(DsModel, Vec<String>), String> {
    let mut w = Work {
        o,
        known,
        own,
        in_pictures: BTreeSet::new(),
        glows: BTreeSet::new(),
        smaller: BTreeSet::new(),
        fewer_colours: BTreeSet::new(),
        thin: BTreeSet::new(),
        shines: BTreeSet::new(),
        too_small: 0,
    };
    let model = w.model(layer, saved_at)?;
    let mut said = Vec::new();
    let mut say = |all: &BTreeSet<String>, what: &str| {
        if !all.is_empty() {
            let all = super::compare::names(all.iter().map(String::as_str));
            said.push(format!("{what}: {all}."));
        }
    };
    say(
        &w.in_pictures,
        "The game gives materials its own colours, so these colours are in pictures now",
    );
    say(&w.glows, "These do not glow there");
    say(&w.shines, "These shine a little there");
    say(&w.smaller, "These pictures are smaller there");
    say(&w.fewer_colours, "These pictures have fewer colours there");
    say(
        &w.thin,
        "These pictures are half transparent in places, and have holes or none there",
    );
    if w.too_small > 0 {
        said.push(format!(
            "Triangles that are too small for the DS are left out: {}.",
            w.too_small
        ));
    }
    Ok((model, said))
}

pub(super) fn wrap_of(on: Option<&MaterialTexture>) -> [Wrap; 2] {
    let wrap = |again, mirrored| match (again, mirrored) {
        (false, _) => Wrap::Once,
        (true, false) => Wrap::Again,
        (true, true) => Wrap::Mirrored,
    };
    on.map_or([Wrap::Once; 2], |t| {
        [wrap(t.repeat_s, t.flip_s), wrap(t.repeat_t, t.flip_t)]
    })
}

/// What makes two materials one.
#[derive(PartialEq)]
struct Kind {
    /// As it is in the file.
    name: String,
    polygon_attr: u32,
    picture: Option<usize>,
    reflects: bool,
    wrap: [Wrap; 2],
}

impl Work<'_> {
    fn model(&mut self, layer: Layer, saved_at: &ModelTransform) -> Result<DsModel, String> {
        let o = self.o;
        let mut pictures = Vec::new();
        let mut kinds: Vec<(Kind, Vec<[DsCorner; 3]>)> = Vec::new();
        // Each picture is made ready once for each colour that lies over it.
        let mut ready = HashMap::new();
        for n in o.document.nodes.iter().filter(|n| n.layer == layer) {
            let Some((i, model)) = n.model.and_then(|m| Some((m, o.document.models.get(m)?)))
            else {
                continue;
            };
            let part = seen_from(saved_at, &n.transform);
            for (k, mesh) in model.meshes.iter().enumerate() {
                let material = &model.materials[mesh.material];
                let tint = o.tints.get(i).and_then(|t| t.get(k));
                let tint = tint.copied().unwrap_or(Rgb5::WHITE);
                let name = without_number(&material.name).to_owned();
                let is_the_games = self.known.materials.contains(&name);
                if !is_the_games && material.emission != Rgb5::BLACK {
                    self.glows.insert(name.clone());
                }
                let on = material.texture.as_ref();
                let texture = on.and_then(|t| model.textures.get(t.texture));
                let key = (i, on.map(|t| t.texture), tint.to_gx());
                let (picture, scale) = *ready
                    .entry(key)
                    .or_insert_with(|| self.picture(&name, texture, tint, &mut pictures));
                let kind = Kind {
                    name,
                    polygon_attr: material.polygon_attr(),
                    picture,
                    reflects: on.is_some_and(|t| t.envmap),
                    wrap: wrap_of(on),
                };
                let list = match kinds.iter().position(|(k, _)| *k == kind) {
                    Some(at) => at,
                    None => {
                        if kinds.len() == MOST_MATERIALS {
                            return Err(format!(
                                "it has more than {MOST_MATERIALS} materials, and a model of the DS can't have more"
                            ));
                        }
                        kinds.push((kind, Vec::new()));
                        kinds.len() - 1
                    }
                };
                for p in &mesh.primitives {
                    let corners = p
                        .vertices
                        .iter()
                        .map(|v| corner(v, &part, material, is_the_games, scale));
                    let corners = corners.collect::<Option<Vec<DsCorner>>>();
                    let corners = corners.ok_or("it is larger than the DS can count")?;
                    for t in corners.as_chunks::<3>().0 {
                        if is_flat(t) {
                            self.too_small += 1;
                        } else {
                            kinds[list].1.push(*t);
                        }
                    }
                }
            }
        }
        kinds.retain(|(_, t)| !t.is_empty());
        let mut names = BTreeSet::new();
        // The game's have their names first.
        for (k, _) in &kinds {
            if self.known.materials.contains(&k.name) {
                names.insert(k.name.to_ascii_lowercase());
            }
        }
        // Which materials do not shine the game knows by their names alone, so a new one made of such a one gets another name of these.
        let is_dull = |name: &str| NO_SPECULAR.iter().any(|n| n.eq_ignore_ascii_case(name));
        let theirs = self.known.materials.iter().map(|n| n.to_ascii_lowercase());
        names.extend(theirs.filter(|n| is_dull(n)));
        let shines = &mut self.shines;
        let mut given = BTreeSet::new();
        let materials = kinds.into_iter().map(|(k, triangles)| {
            // One of the game's in two looks: only one can have the name.
            let is_the_games =
                self.known.materials.contains(&k.name) && given.insert(k.name.clone());
            DsMaterial {
                name: match is_the_games {
                    true => k.name,
                    false => {
                        let mut free = NO_SPECULAR.iter().filter(|_| is_dull(&k.name));
                        match free.find(|n| names.insert(n.to_ascii_lowercase())) {
                            Some(n) => (*n).to_owned(),
                            None => {
                                if is_dull(&k.name) {
                                    shines.insert(k.name.clone());
                                }
                                own_name(&k.name, &mut names)
                            }
                        }
                    }
                },
                is_the_games,
                polygon_attr: k.polygon_attr,
                picture: k.picture,
                reflects: k.reflects,
                wrap: k.wrap,
                polygons: joined(&triangles),
            }
        });
        Ok(DsModel {
            materials: materials.collect(),
            pictures,
        })
    }

    /// Which picture a material has there, and how much smaller it is.
    fn picture(
        &mut self,
        material: &str,
        t: Option<&RgbaTexture>,
        tint: Rgb5,
        all: &mut Vec<DsPicture>,
    ) -> (Option<usize>, [f64; 2]) {
        let same = [1.0; 2];
        let is_tinted = tint != Rgb5::WHITE;
        let known = t.filter(|_| !is_tinted).and_then(|t| self.known.picture(t));
        let (new, scale) = match (t, known) {
            (None, _) if !is_tinted => return (None, same),
            (_, Some(t)) => {
                let size = [t.width as u16, t.height as u16];
                let name = t.name.clone();
                (DsPicture::Game { name, size }, same)
            }
            (t, None) => {
                if is_tinted {
                    self.in_pictures.insert(material.to_owned());
                }
                let title = t.map_or(material, |t| without_number(&t.name)).to_owned();
                let mut p = match t {
                    Some(t) => Picture {
                        width: t.width,
                        height: t.height,
                        rgba: t.rgba.clone(),
                    },
                    None => Picture {
                        width: 8,
                        height: 8,
                        rgba: vec![255; 8 * 8 * 4],
                    },
                };
                // Before it is made smaller: that makes edges half transparent by itself.
                let is_thin = |c: &[u8; 4]| (17..239).contains(&c[3]);
                if p.rgba.as_chunks::<4>().0.iter().any(is_thin) {
                    self.thin.insert(title.clone());
                }
                let from = [p.width, p.height];
                let most = u32::from(self.own.longest_side.max(8));
                let shrink = p.width.max(p.height).div_ceil(most).max(1);
                let size = from.map(|s| (s / shrink.next_power_of_two()).max(8));
                if size != from {
                    p = p.resized(size);
                    self.smaller.insert(title.clone());
                }
                let colours = self.own.colours.clamp(1, MOST_COLOURS);
                let (own, had) = with_few_colours(&p, tint, colours);
                if had > colours {
                    self.fewer_colours.insert(title);
                }
                let scale = std::array::from_fn(|k| f64::from(size[k]) / f64::from(from[k]));
                (own, scale)
            }
        };
        let at = all.iter().position(|p| *p == new).unwrap_or_else(|| {
            all.push(new);
            all.len() - 1
        });
        (Some(at), scale)
    }
}

/// `None`: a number is too large.
pub(super) fn corner(
    v: &tmds_render::Vertex,
    part: &ModelTransform,
    material: &Material,
    is_the_games: bool,
    scale: [f64; 2],
) -> Option<DsCorner> {
    let whole = |v: f64| {
        let v = v.round();
        (v.abs() < f64::from(i32::MAX)).then_some(v as i32)
    };
    let [x, y, z] = apply(part, v.position).map(|v| whole(f64::from(v) * ONE));
    let normal = v.normal.map(|n| {
        let n = transform_dir(n, &part.rotation);
        n.map(|v| (v * 512.0).round().clamp(-512.0, 511.0) as i16)
    });
    let light = match (v.lit, normal, v.color) {
        (true, Some(n), _) if material.light_mask != 0 => DsLight::Normal(n),
        (false, _, Some(c)) => DsLight::Colour(c),
        _ if is_the_games => DsLight::Material,
        _ if material.vertex_color => DsLight::Colour(material.diffuse),
        _ => DsLight::Colour(Rgb5::WHITE),
    };
    let on = v.texcoord.unwrap_or_default();
    let [s, t]: [_; 2] = std::array::from_fn(|k| whole(f64::from(on[k]) * scale[k] * 16.0));
    Some(DsCorner {
        at: [x?, y?, z?],
        light,
        mirror: normal.filter(|_| material.texture.as_ref().is_some_and(|t| t.envmap)),
        on: [s?, t?],
    })
}

/// A name for something that is not the game's: letters that it can write, and new.
fn own_name(name: &str, taken: &mut BTreeSet<String>) -> String {
    let letters = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_');
    let letters: String = letters.take(LONGEST - OWN.len()).collect();
    let mut out = format!("{OWN}{letters}");
    let mut n = 2;
    while !taken.insert(out.to_ascii_lowercase()) {
        let end = format!("_{n}");
        out = format!("{OWN}{letters}");
        out.truncate(LONGEST - end.len());
        out.push_str(&end);
        n += 1;
    }
    out
}

// --- squares --------------------------------------------------------------------------------------------------

type Point = [f64; 3];

fn point(c: &DsCorner) -> Point {
    c.at.map(f64::from)
}

fn to(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| b[k] - a[k])
}

fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn is_flat(t: &[DsCorner; 3]) -> bool {
    let [a, b, c] = [0, 1, 2].map(|k| point(&t[k]));
    cross(to(a, b), to(a, c)) == [0.0; 3]
}

/// Two triangles that are one square to the DS become one. Those that follow each other in the file first: that is how a square is taken apart.
fn joined(all: &[[DsCorner; 3]]) -> Vec<Vec<DsCorner>> {
    let mut edges: HashMap<(DsCorner, DsCorner), Vec<usize>> =
        HashMap::with_capacity(all.len() * 3);
    for (i, t) in all.iter().enumerate() {
        for k in 0..3 {
            edges.entry((t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    let mut out: Vec<Option<Vec<DsCorner>>> = vec![None; all.len()];
    let mut is_used = vec![false; all.len()];
    for only_next in [true, false] {
        for (i, t) in all.iter().enumerate() {
            if is_used[i] {
                continue;
            }
            let found = (0..3).find_map(|k| {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let square = |o: usize| {
                    let other = all.get(o).filter(|_| o != i && !is_used[o])?;
                    let mut sides =
                        (0..3).map(|k| (other[k], other[(k + 1) % 3], other[(k + 2) % 3]));
                    let (_, _, d) = sides.find(|(x, y, _)| (*x, *y) == (b, a))?;
                    let square = [a, d, b, c];
                    is_square(&square).then_some((o, square))
                };
                if only_next {
                    return square(i + 1);
                }
                let others = edges.get(&(b, a))?.iter().take(NEIGHBOURS);
                others.copied().find_map(square)
            });
            if let Some((o, square)) = found {
                (is_used[i], is_used[o]) = (true, true);
                out[i] = Some(square.to_vec());
            }
        }
    }
    for (i, t) in all.iter().enumerate() {
        if !is_used[i] {
            out[i] = Some(t.to_vec());
        }
    }
    out.into_iter().flatten().collect()
}

/// Whether four corners lie in one plane, turn the same way at each, and their places on the picture do so, too, or have it spread evenly: it can be stretched, as in
/// the game's curves, but not folded. The first and the third are where the square is divided.
fn is_square(q: &[DsCorner; 4]) -> bool {
    let p = [0, 1, 2, 3].map(|k| point(&q[k]));
    let (e, f) = (to(p[0], p[2]), to(p[0], p[3]));
    let n = cross(e, f);
    let long = dot(n, n);
    let d = to(p[0], p[1]);
    if dot(d, n).abs() > FLAT * long.sqrt() {
        return false;
    }
    let turns = |k: usize| {
        let (a, b, c) = (p[(k + 3) % 4], p[k], p[(k + 1) % 4]);
        dot(cross(to(a, b), to(b, c)), n) > 0.0
    };
    if !(0..4).all(turns) {
        return false;
    }
    let on = [0, 1, 2, 3].map(|k| q[k].on.map(f64::from));
    let bend = |k: usize| {
        let (a, b, c) = (on[(k + 3) % 4], on[k], on[(k + 1) % 4]);
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
    };
    if (0..4).all(|k| bend(k) > 0.0) || (0..4).all(|k| bend(k) < 0.0) {
        return true;
    }
    // The second corner by the way from the first to the others: d = s e + t f.
    let (s, t) = (dot(cross(d, f), n) / long, dot(cross(e, d), n) / long);
    (0..2).all(|k| {
        let [o, a, b, c] = on.map(|p| p[k]);
        (o + s * (b - o) + t * (c - o) - a).abs() <= EVEN
    })
}

/// How many polygons the DS would have of a layer.
pub(super) fn polygons(o: &Opened, layer: Layer) -> usize {
    let mut sum = 0;
    for n in o.document.nodes.iter().filter(|n| n.layer == layer) {
        let Some(model) = n.model.and_then(|m| o.document.models.get(m)) else {
            continue;
        };
        for mesh in &model.meshes {
            let material = &model.materials[mesh.material];
            for p in &mesh.primitives {
                let all = p.vertices.iter();
                let all = all.filter_map(|v| corner(v, &n.transform, material, true, [1.0; 2]));
                let all: Vec<DsCorner> = all.collect();
                let all = all.as_chunks::<3>().0.iter();
                let all: Vec<[DsCorner; 3]> = all.filter(|t| !is_flat(t)).copied().collect();
                sum += joined(&all).len();
            }
        }
    }
    sum
}

// --- colours --------------------------------------------------------------------------------------------------

/// The picture with so many colours at most, and how many it had. `tint` lies over all of it.
fn with_few_colours(p: &Picture, tint: Rgb5, most: usize) -> (DsPicture, usize) {
    let by = tint.to_array();
    let seen = |c: &[u8; 4]| -> Option<[u8; 3]> {
        (c[3] >= 128).then(|| {
            std::array::from_fn(|k| ((u32::from(c[k] >> 3) * u32::from(by[k]) + 15) / 31) as u8)
        })
    };
    let texels: Vec<Option<[u8; 3]>> = p.rgba.as_chunks::<4>().0.iter().map(seen).collect();
    let mut counted: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    for c in texels.iter().flatten() {
        *counted.entry(*c).or_default() += 1;
    }
    let has_holes = texels.contains(&None);
    let holes = usize::from(has_holes);
    let had = counted.len() + holes;
    let few = few(&counted, most.saturating_sub(holes).max(1));
    let nearest: BTreeMap<[u8; 3], u8> = counted
        .keys()
        .map(|c| {
            let far = |o: &[u8; 3]| -> u32 {
                (0..3).map(|k| u32::from(c[k].abs_diff(o[k])).pow(2)).sum()
            };
            let at = (0..few.len()).min_by_key(|&i| far(&few[i])).unwrap_or(0);
            (*c, (at + holes) as u8)
        })
        .collect();
    let texels: Vec<u8> = texels
        .iter()
        .map(|c| c.map_or(0, |c| nearest[&c]))
        .collect();
    let hole = has_holes.then_some(Rgb5::BLACK);
    let colours = few.iter().map(|[r, g, b]| Rgb5::new(*r, *g, *b));
    let colours: Vec<Rgb5> = hole.into_iter().chain(colours).collect();
    let size = [p.width as u16, p.height as u16];
    let mut all = vec![u8::from(has_holes)];
    all.extend(size.iter().flat_map(|s| s.to_le_bytes()));
    all.extend(colours.iter().flat_map(|c| c.to_array()));
    all.extend(&texels);
    let own = DsPicture::Own {
        name: format!("{OWN}{:08x}", crc32fast::hash(&all)),
        size,
        colours,
        has_holes,
        texels,
    };
    (own, had)
}

/// The colours themselves, if they are few enough. Else those that differ most are taken apart, again and again, and each heap has its middle.
fn few(counted: &BTreeMap<[u8; 3], usize>, most: usize) -> Vec<[u8; 3]> {
    if counted.len() <= most {
        return counted.keys().copied().collect();
    }
    let mut heaps: Vec<Vec<([u8; 3], usize)>> =
        vec![counted.iter().map(|(c, n)| (*c, *n)).collect()];
    // The side on which a heap is widest, and how wide.
    let widest = |heap: &[([u8; 3], usize)]| {
        let wide = |k: usize| {
            let all = heap.iter().map(|(c, _)| c[k]);
            all.clone().max().unwrap_or(0) - all.min().unwrap_or(0)
        };
        (0..3).map(|k| (wide(k), k)).max().unwrap_or((0, 0))
    };
    while heaps.len() < most {
        let worth = |h: &[([u8; 3], usize)]| {
            usize::from(widest(h).0).pow(2) * h.iter().map(|(_, n)| n).sum::<usize>()
        };
        let Some(at) = (0..heaps.len())
            .filter(|&i| heaps[i].len() > 1)
            .max_by_key(|&i| worth(&heaps[i]))
        else {
            break;
        };
        let mut heap = heaps.swap_remove(at);
        let (_, k) = widest(&heap);
        heap.sort_by_key(|(c, _)| c[k]);
        let all: usize = heap.iter().map(|(_, n)| n).sum();
        let mut sum = 0;
        let half = heap.iter().position(|(_, n)| {
            sum += n;
            2 * sum >= all
        });
        let half = half.map_or(1, |h| h + 1).clamp(1, heap.len() - 1);
        let rest = heap.split_off(half);
        heaps.push(heap);
        heaps.push(rest);
    }
    let middle = |heap: &Vec<([u8; 3], usize)>| {
        let all: usize = heap.iter().map(|(_, n)| n).sum();
        std::array::from_fn(|k| {
            let sum: usize = heap.iter().map(|(c, n)| usize::from(c[k]) * n).sum();
            ((sum + all / 2) / all.max(1)) as u8
        })
    };
    let mut out: Vec<[u8; 3]> = heaps.iter().map(middle).collect();
    out.sort_unstable();
    out.dedup();
    out
}
