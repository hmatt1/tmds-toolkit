//! Opens a `.glb` from anywhere: one of ours, one of ours that somebody has changed in Blender, or a stranger's (`docs/studio/model-import.md`). It finds out by
//! itself which one it is, and says in words what is different here from the file.
//!
//! **Every number in such a file can be a lie.** Everything is counted before memory is taken for it, pictures are unpacked one at a time, and nothing in a file
//! can name another one that is opened then.

mod compare;
mod ds;
mod file;
mod from_game;
mod in_place;
mod nsbmd;
mod objects;
mod of_a_block;
mod original;
mod pictures;
mod room;
mod shapes;
mod strips;
#[cfg(test)]
mod tests;
mod together;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;
use tmds_core::cars::Look;
use tmds_core::pieces::Environment;
use tmds_render::presets::{RaceConfig, SlotColors};
use tmds_render::{Material, ModelTransform, Rgb5, validate_model};

use crate::place::{Bounds, apply, extend};
use crate::read::{Document, LONGEST_NAME, Node, ReadError, Reading, read};
use crate::stand::bounds;
use crate::wanted::What;
use crate::write::{GENERATOR, Layer, VERSION};
pub use compare::{InLight, Told, compare};
pub use ds::{
    DsCorner, DsLight, DsLook, DsMaterial, DsModel, DsPicture, OwnPictures, Wrap, for_the_ds,
};
pub use file::MAX_FILE;
use file::{File, index, needed};
pub use from_game::{FromGame, GamesLooks, PictureFrom, ShapeFrom, Whose};
pub use in_place::{StandsFor, box_of, onto, placed};
pub use nsbmd::{GameLook, LOOK_WRITER, LookAt, game_look, write};
use objects::{note, without_number};
pub use of_a_block::{
    BlockLook, NoLook, block_looks, drawn, ds_looks, is_lifted, look_stands_for, not_as_seen,
};
pub(crate) use original::block_at;
pub use original::{ByName, Game, box_for_size, car_for_size};
pub use room::in_the_real_game;
use shapes::{FARTHEST, InFile, MAX_CORNERS, Maker, Pictures};
pub use together::{NotTogether, Pictures as PicturesTogether, pictures_together};

type Result<T> = std::result::Result<T, ReadError>;

fn error(what: impl Into<String>) -> ReadError {
    ReadError(what.into())
}

fn bad<T>(what: impl Into<String>) -> Result<T> {
    Err(error(what))
}

/// What the DS draws in one frame, triangles or squares, for all that is in it.
const DS_POLYGONS: usize = 2048;

/// How much of a frame of the DS so many triangles take. **It counts a square as one, and nobody can tell from a file which two triangles would be one,** so this
/// is the most it can be.
pub fn on_a_ds(triangles: usize) -> String {
    let all = format!(
        "the {DS_POLYGONS} triangles or squares that one frame there holds for everything in it"
    );
    if triangles <= DS_POLYGONS {
        let share = (triangles * 100).div_ceil(DS_POLYGONS);
        return format!("At most {share} % of {all}.");
    }
    let is_more = triangles.div_ceil(2) > DS_POLYGONS;
    let can = if is_more { "More" } else { "Perhaps more" };
    let game = "The game's own largest model has 2714";
    format!("{can} than {all}: it has {triangles} triangles, and two can be one square. {game}.")
}

/// The most pieces of shapes, counted for each object that shows them. The renderer takes twice as many in one picture, and there is more in it than a file.
const MAX_PIECES: usize = 1 << 14;

/// Where a file comes from, as far as it tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Ours, as we have written it.
    Ours,
    /// Ours, saved again by another program.
    Changed,
    /// Without a note of ours.
    Elsewhere,
}

/// What of the game somebody has saved and changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// `turn`: quarters. `raised`: which of its models above the ground.
    Block {
        environment: Environment,
        id: u8,
        turn: u8,
        raised: Option<usize>,
    },
    /// The skin counts from 0.
    Car {
        car: Environment,
        skin: u8,
        look: Look,
    },
}

/// How a file is to be read.
#[derive(Clone, Debug)]
pub struct Opening {
    /// The game's colours for what has no values of the DS of its own, under the game's light.
    pub slot: SlotColors,
    /// The colours at the corners stay even where our note says that they have the game's light in them. Else that is worked out anew.
    pub leaves_colours: bool,
    /// The same for the materials with these names only: somebody has painted them ([`Opened::beside`]).
    pub painted: BTreeSet<String>,
    /// The original's materials as they are where the file is shown ([`Opening::as_beside`]). It can have been saved in another light, with other values.
    pub originals: BTreeMap<String, Material>,
}

impl Opening {
    /// So that what is the game's looks as it does with these materials of the original.
    pub fn as_beside<'m>(mut self, original: impl IntoIterator<Item = &'m Material>) -> Self {
        let mut twice = BTreeSet::new();
        for m in original {
            let m = Material {
                texture: None,
                ..m.clone()
            };
            let other = self.originals.insert(m.name.clone(), m.clone());
            if other.is_some_and(|o| light_of(&o) != light_of(&m)) {
                twice.insert(m.name);
            }
        }
        // Nobody could say which one.
        twice.iter().for_each(|n| {
            self.originals.remove(n);
        });
        self
    }

    /// A material from a note of ours, with the light that falls on it here.
    fn as_in_the_game(&self, m: Material) -> Material {
        match self.originals.get(without_number(&m.name)) {
            Some(o) => Material {
                diffuse: o.diffuse,
                ambient: o.ambient,
                specular: o.specular,
                emission: o.emission,
                light_mask: o.light_mask,
                shininess_table: o.shininess_table,
                vertex_color: o.vertex_color,
                ..m
            },
            None => m,
        }
    }
}

fn light_of(m: &Material) -> (u32, u32, u8) {
    (m.dif_amb(), m.spe_emi(), m.light_mask)
}

impl Default for Opening {
    fn default() -> Self {
        Self {
            slot: RaceConfig::default().track_slot,
            leaves_colours: false,
            painted: BTreeSet::new(),
            originals: BTreeMap::new(),
        }
    }
}

/// A file that was opened. **Its names and `credits` can be a stranger's:** whoever shows them cleans them first.
#[derive(Clone, Debug)]
pub struct Opened {
    pub origin: Origin,
    pub document: Document,
    /// What is different here from the file, in sentences of ours.
    pub different: Vec<String>,
    /// The game's light was in its colours, so [`Opening::leaves_colours`] makes a difference.
    pub has_light_in_it: bool,
    /// Whose it is, as the file says.
    pub credits: Vec<String>,
    /// What the file says of its materials, by their names. Empty for one of ours that nobody has touched.
    in_file: BTreeMap<String, InFile>,
    /// See [`Maker::colours`].
    colours: Vec<Vec<Vec<[u8; 3]>>>,
    /// See [`Maker::tints`].
    tints: Vec<Vec<Rgb5>>,
    /// For [`Opened::again`].
    pictures: Pictures,
}

/// What is said about a file, gathered while it is read.
#[derive(Default)]
struct Said {
    left_out: BTreeSet<&'static str>,
    /// From which size to which.
    sizes: Vec<([u32; 2], [u32; 2])>,
    smooth: bool,
    moves: bool,
    hidden: bool,
    other_scenes: bool,
    /// An object is in two scenes.
    twice: bool,
    colours_for_light: bool,
    has_light_in_it: bool,
    lost_picture: bool,
    unknown: Vec<String>,
}

impl Said {
    fn sentences(&self, leaves_colours: bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if self.has_light_in_it {
            out.push(if leaves_colours {
                "The game's light is in its colours, and stays there as it was when it was saved."
                    .into()
            } else {
                "The game's light was in its colours. It is worked out anew here.".into()
            });
        }
        let largest = self.sizes.iter().max_by_key(|(from, _)| from[0] * from[1]);
        if let Some(([w, h], [x, y])) = largest {
            out.push(match self.sizes.len() {
                1 => format!("1 picture has another size here: {w} x {h} became {x} x {y}."),
                n => format!(
                    "{n} pictures have other sizes here. The largest, {w} x {h}, became {x} x {y}."
                ),
            });
        }
        if self.smooth {
            out.push("Pictures are drawn in whole pixels, as on the DS, without smoothing.".into());
        }
        if self.colours_for_light {
            out.push(
                "Where the corners have colours of their own there is no light: the DS has one or the other."
                    .into(),
            );
        }
        let all: Vec<&str> = self.left_out.iter().copied().collect();
        if !all.is_empty() {
            out.push(format!("Left out: {}.", all.join(", ")));
        }
        for (is_so, text) in [
            (self.moves, "It stands still here: movement is left out."),
            (
                self.lost_picture,
                "A picture is left out, since the file does not say where on the shape it goes.",
            ),
            (self.hidden, "Hidden objects are left out."),
            (
                self.other_scenes,
                "Only the first scene is here: others in the file are left out.",
            ),
        ] {
            if is_so {
                out.push(text.into());
            }
        }
        if !self.unknown.is_empty() {
            let all = self.unknown.join(", ");
            out.push(format!("It uses something that is not known here: {all}."));
        }
        out
    }
}

/// Opens a file.
///
/// # Errors
/// In words that go on after "It can't be opened: ". They hold nothing from the file but numbers and the names of extensions.
pub fn open(bytes: &[u8], how: &Opening) -> Result<Opened> {
    open_with(bytes, how, Pictures::new(), true)
}

impl Opened {
    /// The same file once more, in another way. Its pictures are not unpacked again.
    ///
    /// # Errors
    /// None that [`open`] has not had.
    pub fn again(&self, bytes: &[u8], how: &Opening) -> Result<Opened> {
        open_with(bytes, how, self.pictures.clone(), true)
    }

    /// The same file as it is to be seen beside its original, and what is different. **What somebody has changed is what they see:** a material that is painted
    /// keeps its colours, and all others get the game's light anew.
    ///
    /// # Errors
    /// Those of [`Opened::again`].
    pub fn beside(
        &self,
        bytes: &[u8],
        how: &Opening,
        original: InLight<'_>,
    ) -> Result<(Self, Told)> {
        let mut opened = self.again(bytes, how)?;
        let mut told = compare(original, &opened);
        if opened.has_light_in_it && !how.leaves_colours && !told.painted.is_empty() {
            let how = Opening {
                painted: told.painted.iter().cloned().collect(),
                ..how.clone()
            };
            opened = self.again(bytes, &how)?;
            let keep = match told.painted.len() {
                1 => "It keeps",
                _ => "They keep",
            };
            let is_it = |t: &&mut String| t.starts_with(compare::PAINTED);
            if let Some(t) = told.different.iter_mut().find(is_it) {
                t.push_str(&format!(
                    " {keep} your colours; the rest is in the game's light."
                ));
            }
        }
        Ok((opened, told))
    }
}

/// `is_strict`: one of ours that nobody has touched is read as such, and comes back exactly.
fn open_with(bytes: &[u8], how: &Opening, known: Pictures, is_strict: bool) -> Result<Opened> {
    let f = File::new(bytes)?;
    is_not_newer(&f)?;
    let mut said = Said {
        unknown: extensions(&f)?,
        ..Said::default()
    };
    said.moves = !f.list("animations").is_empty();
    let all = objects::all(&f, &mut said)?;
    // Counted for each object that shows a shape: a small file can show one ten thousand times.
    let mut counted: HashMap<usize, [usize; 2]> = HashMap::new();
    let mut sum = [0usize; 2];
    for o in &all {
        let n = match counted.get(&o.mesh) {
            Some(n) => *n,
            None => *counted.entry(o.mesh).or_insert(shapes::count(&f, o.mesh)?),
        };
        sum = std::array::from_fn(|k| sum[k].saturating_add(n[k]));
    }
    is_not_too_much(sum)?;
    let materials = f.list("materials");
    let is_ours = materials.iter().any(|m| note(m)["dif_amb"].is_number())
        || all.iter().any(|o| o.note["role"].is_string());
    let credits = credits(&f);
    // The strict reader takes all there is, so there must be nothing that was passed over here.
    let is_all = !(said.hidden || said.other_scenes || said.twice);
    if is_strict
        && is_all
        && is_untouched(&f)?
        && let Ok(mut document) = read(bytes, Reading::Ours)
    {
        for m in document.models.iter_mut().flat_map(|m| &mut m.materials) {
            *m = how.as_in_the_game(std::mem::take(m));
        }
        can_be_drawn(&document)?;
        return Ok(Opened {
            origin: Origin::Ours,
            document,
            different: said.sentences(false),
            has_light_in_it: false,
            credits,
            in_file: BTreeMap::new(),
            colours: Vec::new(),
            tints: Vec::new(),
            pictures: Pictures::new(),
        });
    }
    let mut maker = Maker::new(&f, how, said, known);
    let mut document = Document::default();
    // Which of our models a shape in the file has become, if its place is not worked into it.
    let mut made: HashMap<usize, Option<usize>> = HashMap::new();
    for o in all {
        let plain = o.place.plain();
        let known = plain.and_then(|_| made.get(&o.mesh).copied());
        let model = match known {
            Some(m) => m,
            None => {
                let place = plain.is_none().then_some(&o.place);
                maker.is_seen = o.layer == Layer::Seen;
                let model = maker.model(o.mesh, place)?;
                let i = model.map(|m| {
                    document.models.push(m);
                    document.models.len() - 1
                });
                if plain.is_some() {
                    made.insert(o.mesh, i);
                }
                i
            }
        };
        let Some(model) = model else { continue };
        document.nodes.push(Node {
            name: o.name,
            model: Some(model),
            transform: plain.unwrap_or_default(),
            group: o.group,
            layer: o.layer,
            note: o.note,
        });
    }
    if document.nodes.iter().all(|n| n.layer != Layer::Seen) {
        return bad("there is nothing in it that can be seen");
    }
    can_be_drawn(&document)?;
    let scene = f.list("scenes").get(index(&f.json, "scene")?.unwrap_or(0));
    document.name = scene.map(objects::name).unwrap_or_default();
    let Maker {
        said,
        in_file,
        colours,
        tints,
        pictures,
        ..
    } = maker;
    Ok(Opened {
        origin: if is_ours {
            Origin::Changed
        } else {
            Origin::Elsewhere
        },
        document,
        different: said.sentences(how.leaves_colours),
        has_light_in_it: said.has_light_in_it,
        credits,
        in_file,
        colours,
        tints,
        pictures,
    })
}

/// Corners and pieces, of all objects together.
fn is_not_too_much([corners, pieces]: [usize; 2]) -> Result<()> {
    if corners > MAX_CORNERS {
        return bad(format!(
            "it has {} triangles. At most {} can be shown",
            corners / 3,
            MAX_CORNERS / 3
        ));
    }
    if pieces > MAX_PIECES {
        return bad(format!(
            "it has {pieces} pieces. At most {MAX_PIECES} can be shown"
        ));
    }
    Ok(())
}

/// What has come out, whichever way: not more than was counted before, nothing endlessly far away, and what the renderer takes.
fn can_be_drawn(d: &Document) -> Result<()> {
    let mut known: Vec<Option<([usize; 2], Bounds)>> = Vec::with_capacity(d.models.len());
    for m in &d.models {
        if validate_model(m).is_err() {
            return bad("a shape in it is too large to be drawn");
        }
        let corners = m.meshes.iter().flat_map(|m| &m.primitives);
        let corners = corners.map(|p| p.vertices.len()).sum();
        known.push(bounds(m).map(|b| ([corners, m.meshes.len()], b)));
    }
    let mut sum = [0usize; 2];
    for n in &d.nodes {
        let known = n.model.and_then(|m| known.get(m).copied().flatten());
        let Some((count, bounds)) = known else {
            continue;
        };
        sum = std::array::from_fn(|k| sum[k].saturating_add(count[k]));
        let corners = crate::place::corners(bounds);
        let mut all = corners.iter().flat_map(|c| apply(&n.transform, *c));
        // Also for what is no number.
        if !all.all(|v| v.abs() < FARTHEST as f32) {
            return bad(shapes::TOO_FAR);
        }
    }
    is_not_too_much(sum)
}

/// Our notes have versions, wherever they are: a program can have taken a single object out of a file.
fn is_not_newer(f: &File<'_>) -> Result<()> {
    let of = ["nodes", "materials"].iter().flat_map(|k| f.list(k));
    let all = of.map(note).chain([note(&f.json["asset"])]);
    let mut versions = all.filter_map(|n| n["version"].as_u64());
    if versions.any(|v| v > VERSION) {
        return bad("it is from a newer version of this toolkit, so it takes that one to read it");
    }
    Ok(())
}

/// The extensions that the file uses and that are not known here. One that it cannot do without is an error.
fn extensions(f: &File<'_>) -> Result<Vec<String>> {
    const KNOWN: [&str; 5] = [
        "KHR_texture_transform",
        "KHR_mesh_quantization",
        "KHR_node_visibility",
        "KHR_lights_punctual",
        "KHR_xmp_json_ld",
    ];
    let names = |key: &str| {
        let all = f.list(key).iter().filter_map(Value::as_str);
        let is_letter = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
        // Of a stranger's text only what a name of an extension has.
        let clean = |n: &str| n.chars().filter(is_letter).take(60).collect::<String>();
        let all = all.map(clean).filter(|n| {
            !n.is_empty() && !KNOWN.contains(&n.as_str()) && !n.starts_with("KHR_materials_")
        });
        all.take(5).collect::<Vec<_>>()
    };
    if let Some(needs) = names("extensionsRequired").first() {
        let is_packed = ["draco", "meshopt"].iter().any(|p| needs.contains(p));
        return bad(if is_packed {
            format!("its shapes are packed ({needs}). Save it without compression")
        } else {
            format!("it needs {needs}, which is not known here")
        });
    }
    Ok(names("extensionsUsed"))
}

/// Whether we have written it, each piece of each shape still has its note, and all of it is as small as it says, so that [`read()`] can take it as a whole.
fn is_untouched(f: &File<'_>) -> Result<bool> {
    // Some programs keep all notes, also those that have changed something else.
    if f.json["asset"]["generator"] != GENERATOR {
        return Ok(false);
    }
    let is_long = |v: &Value| v.as_str().is_some_and(|n| n.len() > LONGEST_NAME);
    let mut all = ["nodes", "meshes", "materials", "images"]
        .iter()
        .flat_map(|k| f.list(k));
    if all.any(|v| is_long(&v["name"])) {
        return Ok(false);
    }
    let mut numbers = 0usize;
    let mut pixels = 0usize;
    for mesh in f.list("meshes") {
        let mut images = BTreeSet::new();
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            if !note(p)["colour"].is_string() || is_long(&note(p)["shape"]) {
                return Ok(false);
            }
            let attributes = p["attributes"].as_object().into_iter().flatten();
            let attributes = attributes.map(|(_, i)| i.as_u64());
            for i in attributes.chain([p["indices"].as_u64()]) {
                let Some(i) = i.and_then(|i| usize::try_from(i).ok()) else {
                    return Ok(false);
                };
                let count = needed(f.item("accessors", i)?, "count")?;
                numbers = numbers.saturating_add(count);
            }
            let Some(m) = index(p, "material")? else {
                return Ok(false);
            };
            let m = f.item("materials", m)?;
            let on = &m["pbrMetallicRoughness"]["baseColorTexture"];
            if let Some(t) = index(on, "index")? {
                images.extend(index(f.item("textures", t)?, "source")?);
            }
        }
        for i in images {
            let view = index(f.item("images", i)?, "bufferView")?;
            let Some(view) = view else { return Ok(false) };
            let (png, _) = f.view(view)?;
            let side = |at: usize| {
                let b = png.get(at..at + 4).and_then(|b| b.try_into().ok());
                b.map_or(usize::MAX, |b| u32::from_be_bytes(b) as usize)
            };
            let size = side(16).saturating_mul(side(20)).max(png.len());
            pixels = pixels.saturating_add(size);
        }
    }
    Ok(numbers <= 6 * MAX_CORNERS && pixels <= 1 << 24)
}

/// Whose it is: glTF's own field, and what Sketchfab writes beside it.
fn credits(f: &File<'_>) -> Vec<String> {
    let asset = &f.json["asset"];
    let more = &asset["extras"];
    let all = [&more["author"], &more["license"], &asset["copyright"]];
    let short = |t: &str| t.chars().take(200).collect::<String>();
    let all = all.iter().filter_map(|v| v.as_str()).map(short);
    all.filter(|t| !t.trim().is_empty()).collect()
}

/// How large something is, and how much there is of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub triangles: usize,
    /// Different ones.
    pub pictures: usize,
    pub pixels: usize,
    /// The box around it.
    pub bounds: Option<Bounds>,
}

impl Size {
    /// How wide, high and long, in metres.
    pub fn metres(&self) -> [f32; 3] {
        let (lo, hi) = self.bounds.unwrap_or_default();
        std::array::from_fn(|k| hi[k] - lo[k])
    }
}

impl Opened {
    /// What is in one of the layers.
    pub fn size(&self, layer: Layer) -> Size {
        size(&self.document, layer)
    }

    /// Whether its notes say that it is a whole track, or came out of one: there each block has a number.
    pub fn is_a_track(&self) -> bool {
        let nodes = self.document.nodes.iter();
        nodes.map(|n| &n.note).any(|n| n["number"].is_u64())
    }

    /// Which thing of the game it is, if its notes speak of one only. A track is none.
    pub fn subject(&self) -> Option<Subject> {
        let all = self.document.nodes.iter().map(|n| &n.note);
        let mut all = all.chain([&self.document.note]).filter_map(subject);
        let first = all.next()?;
        // The turn of a copy may be another one.
        let is_same = |s: &Subject| match (s, &first) {
            (
                Subject::Block {
                    environment, id, ..
                },
                Subject::Block {
                    environment: e,
                    id: i,
                    ..
                },
            ) => (environment, id) == (e, i),
            (a, b) => a == b,
        };
        (!self.is_a_track() && all.all(|s| is_same(&s))).then_some(first)
    }

    /// What its objects and shapes are called, without the numbers that Blender puts behind them. The game's models have such names, and people often save
    /// without our notes.
    pub fn names(&self) -> BTreeSet<&str> {
        let nodes = self.document.nodes.iter();
        let nodes = nodes.filter(|n| n.layer == Layer::Seen);
        let shapes = nodes.clone().filter_map(|n| {
            let model = self.document.models.get(n.model?)?;
            Some(model.meshes.first()?.name.as_str())
        });
        nodes
            .map(|n| n.name.as_str())
            .chain(shapes)
            .map(without_turn)
            .collect()
    }
}

/// Without a number of Blender's, and without what we put behind a shape's name: `Road, turned 90.001`.
fn without_turn(name: &str) -> &str {
    let name = without_number(name);
    name.split(", turned ").next().unwrap_or(name)
}

fn subject(note: &Value) -> Option<Subject> {
    if let Some(name) = note["block"].as_str() {
        let What::Block(environment, id) = What::parse(name)? else {
            return None;
        };
        return Some(Subject::Block {
            environment,
            id,
            turn: note["turn"].as_u64().map_or(0, |t| (t % 4) as u8),
            raised: note["raised"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok()),
        });
    }
    let look = note["look"].as_str().unwrap_or("race");
    let name = format!("{}/{look}", note["car"].as_str()?);
    let What::Car(car, skin, look) = What::parse(&name)? else {
        return None;
    };
    Some(Subject::Car { car, skin, look })
}

/// Counts what is in a layer of a document.
pub(crate) fn size(d: &Document, layer: Layer) -> Size {
    let mut out = Size {
        triangles: 0,
        pictures: 0,
        pixels: 0,
        bounds: None,
    };
    let mut pictures = BTreeSet::new();
    each_corner(d, layer, |i, p| {
        out.triangles += usize::from(i % 3 == 0);
        extend(&mut out.bounds, p);
    });
    for n in d.nodes.iter().filter(|n| n.layer == layer) {
        let model = n.model.and_then(|m| d.models.get(m));
        for t in model.into_iter().flat_map(|m| &m.textures) {
            if pictures.insert((t.width, t.height, crc32fast::hash(&t.rgba))) {
                out.pixels += t.rgba.len() / 4;
            }
        }
    }
    out.pictures = pictures.len();
    out
}

/// Goes through the corners of a layer's triangles, each with its number in its piece and its place in the world.
fn each_corner(d: &Document, layer: Layer, mut see: impl FnMut(usize, [f32; 3])) {
    for n in d.nodes.iter().filter(|n| n.layer == layer) {
        let model = n.model.and_then(|m| d.models.get(m));
        each_corner_of(model, &n.transform, &mut see);
    }
}

/// The same for one model. What the reader makes, and what this is used for, has its triangles one by one.
fn each_corner_of(
    model: Option<&tmds_render::RenderModel>,
    at: &ModelTransform,
    see: &mut impl FnMut(usize, [f32; 3]),
) {
    for m in model.into_iter().flat_map(|m| &m.meshes) {
        for p in &m.primitives {
            for (i, v) in p.vertices.iter().enumerate() {
                see(i, apply(at, v.position));
            }
        }
    }
}
