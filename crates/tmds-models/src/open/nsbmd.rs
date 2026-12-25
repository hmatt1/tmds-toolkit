//! A block's look in the game's own form: an `.nsbmd` with the pictures that are not the game's (`docs/studio/model-import.md` 14). Bytes in, bytes out: no window, no
//! graphics card and no file.

use std::collections::BTreeMap;

use tmds_core::nsbmd::{Nsbmd, ResName};
use tmds_core::pieces::Environment;
use tmds_render::formula::{polygon_iter, texgen_texcoord};
use tmds_render::math::{transform_dir, transform_point};
use tmds_render::presets::is_lamp_material;
use tmds_render::{ModelTransform, RenderModel, Rgb5, TexGen};

use super::ds::{
    self, DsCorner, DsLight, DsMaterial, DsModel, DsPicture, Known, OwnPictures, Wrap,
};
use super::in_place::{onto, turned};
use super::original::{Game, block_at};
use super::strips::strips;
use super::{ByName, Opened, Opening, StandsFor, Subject, open};
use crate::dict::{dict, dict_size, pad4};
use crate::place::{Bounds, apply, extend};
use crate::write::Layer;

/// **Goes up whenever the same file gives other bytes than before:** a look that is kept ready says which writer made it (own-blocks.md 1). A test holds bytes that
/// must not change without that.
pub const LOOK_WRITER: u32 = 2;

/// What one picture of the DS holds, for everything in it.
const POLYGONS: usize = 2048;
const CORNERS: usize = 6144;
/// The most polygons that a block of the game has, near and in the distance, by environment (real-ds.md 3.1).
const LARGEST: [[usize; 2]; 3] = [[366, 132], [542, 282], [354, 181]];
/// The same of the corners that are sent, by the numbers in their files.
const MOST_CORNERS: [[usize; 2]; 3] = [[912, 480], [1288, 1053], [1226, 540]];
/// About how many bytes of pictures are left in a race, for all new blocks of a track (real-ds.md 3.2).
pub(super) const ROOM: [usize; 3] = [34_800, 47_920, 17_392];

/// Where a look is to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookAt {
    pub environment: Environment,
    /// The number of the game's block.
    pub id: u8,
    /// Above the ground, where most blocks have another model than on it.
    pub raised: bool,
    /// The simple model that is shown some cells away.
    pub far: bool,
}

/// A look as a file of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameLook {
    pub bytes: Vec<u8>,
    /// The game's files that it stands for, as its archive has them, whatever case that is in. **Empty: the game has no model for the distance there** and shows the near one.
    pub replaces: Vec<String>,
    pub polygons: usize,
    /// So many are sent. In Stadium's races these run out first.
    pub corners: usize,
    /// What its own pictures take of the memory for pictures, without their colours. The same picture in several blocks takes that once.
    pub picture_bytes: usize,
    /// What is different there, in sentences. **Names can be a stranger's.**
    pub said: Vec<String>,
    /// Lamps of the game's own block are in it, which are not in the `.glb`. So it is not given away with that.
    pub has_the_games_lamps: bool,
}

/// Makes the look of a block out of a `.glb`: one of ours that somebody has changed, or anybody's. **The same file gives the same bytes,** whatever it was called.
///
/// - Where the file knows how it was turned when it was saved, it is turned back. Else 0 is the middle of the block's first cell, on its ground.
/// - `at.far`: what the file has for the distance. If it has nothing, all of it is shown there, too.
///
/// # Errors
/// In words that go on after "It can't be put into the game: ".
pub fn game_look(
    glb: &[u8],
    at: LookAt,
    game: &Game<'_>,
    own: OwnPictures,
) -> Result<GameLook, String> {
    game_look_of(glb, at, game, own, false)
}

/// `is_only_far`: the file is there for the distance alone, so nothing in it has to be marked as that.
pub(super) fn game_look_of(
    glb: &[u8],
    at: LookAt,
    game: &Game<'_>,
    own: OwnPictures,
    is_only_far: bool,
) -> Result<GameLook, String> {
    let block = Subject::Block {
        environment: at.environment,
        id: at.id,
        turn: 0,
        raised: at.raised.then_some(0),
    };
    let stands_for = StandsFor::new(&block, game.catalog).filter(|s| !s.models.is_empty());
    let stands_for = stands_for.ok_or("the game has no such block")?;
    let first = open(glb, &Opening::default()).map_err(|e| e.to_string())?;
    let made_from = first
        .subject()
        .or_else(|| match first.subject_by_name(game) {
            ByName::One(s) => Some(s),
            ByName::No | ByName::Several(_) => None,
        });
    let o = as_on_a_track(glb, &first, made_from.as_ref(), at.environment, game)?;
    let known = Known::of(&stands_for, game, &o)?;
    let place = place_of(made_from.as_ref(), &stands_for, game);

    let (mut near, mut said) = ds::layer(&o, Layer::Seen, &place, &known, own)?;
    if near.polygons() == 0 {
        return Err("nothing of it is large enough for the DS".into());
    }
    let [near_there, far_there] = &known.models;
    let mut has_lamps = add_lamps(&mut near, near_there.as_ref());
    let (model, is_all_of_it) = if at.far {
        let (mut far, more) = ds::layer(&o, Layer::Distance, &place, &known, own)?;
        if far.polygons() == 0 {
            (near, true)
        } else {
            said = more;
            has_lamps = add_lamps(&mut far, far_there.as_ref());
            let (far, has_new) = with_new_pictures(far, &near, &known);
            if has_new {
                said.push(
                    "Your new pictures are in the simple model for the distance, too.".into(),
                );
            }
            (far, false)
        }
    } else {
        (near, false)
    };
    let mut out = written(&model, &known, at)?;
    out.has_the_games_lamps = has_lamps;
    if is_all_of_it && !is_only_far {
        said.push(format!(
            "Nothing in it is marked as the simple model for the distance, so all of it is shown there: {} triangles or squares.",
            out.polygons
        ));
    }
    let e = at.environment.index();
    let largest = LARGEST[e][usize::from(at.far)];
    if out.polygons > largest {
        said.push(format!(
            "It has {} triangles or squares. The largest of the game's here has {largest}, and a picture holds {POLYGONS} for all that is in it.",
            out.polygons
        ));
    }
    let most = MOST_CORNERS[e][usize::from(at.far)];
    if out.corners > most {
        said.push(format!(
            "It has {} corners. The most that one of the game's here has are {most}, and a picture holds {CORNERS} for all that is in it.",
            out.corners
        ));
    }
    if out.picture_bytes > ROOM[e] {
        said.push(format!(
            "Its pictures take {} bytes. In a race about {} are left, and what does not fit has no picture.",
            out.picture_bytes, ROOM[e]
        ));
    }
    said.append(&mut out.said);
    out.said = said;
    out.replaces = known.paths[usize::from(at.far)].clone();
    Ok(out)
}

/// Opened in the light of a race, with what somebody has painted.
fn as_on_a_track(
    glb: &[u8],
    first: &Opened,
    made_from: Option<&Subject>,
    environment: Environment,
    game: &Game<'_>,
) -> Result<Opened, String> {
    let how = Opening {
        slot: game.colours[environment.index()].track_slot,
        ..Opening::default()
    };
    let original = made_from.and_then(|s| Some((s, s.original(game).ok()?)));
    let opened = match original {
        Some((s, t)) => {
            let how = how.as_beside(t.shapes.iter().flat_map(|s| &s.model.materials));
            let both = first.beside(glb, &how, &|light| s.as_saved(game, light));
            both.map(|(o, _)| o)
        }
        None => first.again(glb, &how),
    };
    opened.map_err(|e| e.to_string())
}

/// From where the block is seen in the file. One that was made from another block stands in the same cell as that did.
pub(super) fn place_of(
    made_from: Option<&Subject>,
    stands_for: &StandsFor,
    game: &Game<'_>,
) -> ModelTransform {
    let here = *stands_for.saved_at();
    let there = match made_from {
        Some(Subject::Block {
            environment,
            id,
            turn,
            ..
        }) => {
            let piece = game.catalog.env(*environment).pieces.get(id);
            piece.map(|p| [0, *turn].map(|t| block_at(game.catalog, p, t)))
        }
        _ => None,
    };
    let Some([level, saved]) = there else {
        return here;
    };
    let by = std::array::from_fn(|k| level.translation[k] - here.translation[k]);
    let by = turned(by, &saved.rotation);
    ModelTransform {
        translation: std::array::from_fn(|k| saved.translation[k] - by[k]),
        ..saved
    }
}

// --- what comes from the game's block ---------------------------------------------------------------------------

fn box_around<'a>(all: impl Iterator<Item = &'a DsMaterial>) -> Option<Bounds> {
    let mut out = None;
    for c in all.flat_map(|m| &m.polygons).flatten() {
        extend(&mut out, c.at.map(|v| v as f32 / 4096.0));
    }
    out
}

/// A saved start holds only the red lamp. The game lights the other two by their names, so they have to be there. They go where the red one has gone, and whoever has
/// taken that away wants none. The Desert's multilap block has an amber part and no red one: that stays where it is. Whether any were added.
fn add_lamps(mine: &mut DsModel, game: Option<&RenderModel>) -> bool {
    let Some(game) = game else { return false };
    let is = |m: &DsMaterial, name: &str| m.name.eq_ignore_ascii_case(name);
    let red = mine.materials.iter().filter(|m| is(m, "StartRed"));
    let old = of_the_game(game, |name| name.eq_ignore_ascii_case("StartRed"));
    let by = match (box_around(old.materials.iter()), box_around(red)) {
        (None, _) => ModelTransform::default(),
        (Some(old), Some(new)) => onto(old, new),
        (Some(_), None) => return false,
    };
    let has = |name: &str| mine.materials.iter().any(|m| is(m, name));
    let missing = ["StartAmber", "StartGreen"].map(|n| (n, has(n)));
    let missing = |name: &str| {
        let mut all = missing.iter();
        all.any(|(n, has)| !has && n.eq_ignore_ascii_case(name))
    };
    let mut more = of_the_game(game, missing);
    for m in &mut more.materials {
        for c in m.polygons.iter_mut().flatten() {
            let at = apply(&by, c.at.map(|v| v as f32 / 4096.0));
            c.at = at.map(|v| (f64::from(v) * 4096.0).round() as i32);
        }
        m.picture = m
            .picture
            .map(|p| put(&mut mine.pictures, &more.pictures[p]));
    }
    let has_any = !more.materials.is_empty();
    mine.materials.append(&mut more.materials);
    has_any
}

fn put(all: &mut Vec<DsPicture>, p: &DsPicture) -> usize {
    all.iter().position(|q| q == p).unwrap_or_else(|| {
        all.push(p.clone());
        all.len() - 1
    })
}

/// Some materials of a model of the game, with its own polygons.
fn of_the_game(model: &RenderModel, wanted: impl Fn(&str) -> bool) -> DsModel {
    let mut out = DsModel::default();
    for mesh in &model.meshes {
        let Some(m) = model.materials.get(mesh.material) else {
            continue;
        };
        if !wanted(&m.name) {
            continue;
        }
        let on = m.texture.as_ref();
        let picture = on.and_then(|t| model.textures.get(t.texture));
        let picture = picture.map(|t| DsPicture::Game {
            name: t.name.clone(),
            size: [t.width as u16, t.height as u16],
        });
        let corner = |v: &tmds_render::Vertex| {
            let [x, y, z, _] = transform_point(v.position, &mesh.matrix);
            let part = ModelTransform::default();
            let mut v = *v;
            v.position = [x, y, z];
            v.normal = v.normal.map(|n| transform_dir(n, &mesh.normal_matrix));
            if let Some(t) = on.filter(|t| t.texgen == TexGen::TexCoord && !t.envmap) {
                v.texcoord = v.texcoord.map(|st| texgen_texcoord(st, &t.matrix));
            }
            ds::corner(&v, &part, m, true, [1.0; 2])
        };
        let mut polygons = Vec::new();
        for p in &mesh.primitives {
            for q in polygon_iter(p.kind, p.vertices.len()) {
                let corners = q.indices().iter().map(|&i| corner(&p.vertices[i]));
                polygons.extend(corners.collect::<Option<Vec<DsCorner>>>());
            }
        }
        out.materials.push(DsMaterial {
            name: m.name.clone(),
            is_the_games: true,
            polygon_attr: m.polygon_attr(),
            picture: picture.map(|p| put(&mut out.pictures, &p)),
            reflects: on.is_some_and(|t| t.envmap),
            wrap: ds::wrap_of(on),
            polygons,
        });
    }
    out
}

/// Whoever puts a picture on the road does that on what they see, and forgets the simple model. So a new picture goes there as well, wherever the one was that it
/// stands for. Not if that is still in use, or has become two.
fn with_new_pictures(mut far: DsModel, near: &DsModel, known: &Known) -> (DsModel, bool) {
    let Some(game) = &known.models[0] else {
        return (far, false);
    };
    let was = |name: &str| -> Option<&str> {
        let m = game.materials.iter().find(|m| m.name == name)?;
        let t = m.texture.as_ref().filter(|t| !t.envmap)?;
        Some(game.textures.get(t.texture)?.name.as_str())
    };
    // `None`: nobody can say which.
    let mut new: BTreeMap<&str, Option<usize>> = BTreeMap::new();
    for m in near.materials.iter().filter(|m| m.is_the_games) {
        let (Some(old), Some(p)) = (was(&m.name), m.picture) else {
            continue;
        };
        let is_old = matches!(&near.pictures[p], DsPicture::Game { name, .. } if name == old);
        let now = (!is_old).then_some(p);
        let known = new.entry(old).or_insert(now);
        if *known != now {
            *known = None;
        }
    }
    let mut has_new = false;
    for m in &mut far.materials {
        let Some(p) = m.picture.filter(|_| !m.reflects) else {
            continue;
        };
        let DsPicture::Game { name, size } = &far.pictures[p] else {
            continue;
        };
        let Some(Some(to)) = new.get(name.as_str()) else {
            continue;
        };
        let (from, to) = (*size, &near.pictures[*to]);
        let size = to.size();
        for c in m.polygons.iter_mut().flatten() {
            c.on = std::array::from_fn(|k| {
                (f64::from(c.on[k]) * f64::from(size[k]) / f64::from(from[k])).round() as i32
            });
        }
        m.picture = Some(put(&mut far.pictures, to));
        has_new = true;
    }
    (far, has_new)
}

// --- the file ---------------------------------------------------------------------------------------------------

/// A corner as the commands have it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Corner {
    at: [i16; 3],
    light: DsLight,
    mirror: Option<[i16; 3]>,
    on: Option<[i16; 2]>,
}

fn u16s(all: &[u16]) -> Vec<u8> {
    all.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn u32s(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn two(a: i16, b: i16) -> u32 {
    u32::from(a as u16) | u32::from(b as u16) << 16
}

fn three(v: [i16; 3]) -> u32 {
    let ten = |v: i16| u32::from(v as u16 & 0x3FF);
    ten(v[0]) | ten(v[1]) << 10 | ten(v[2]) << 20
}

/// The commands of one shape, and which kinds of them there are, as the shape's head says it.
#[derive(Default)]
struct Commands {
    all: Vec<(u8, [u32; 2], usize)>,
    kinds: u32,
    at: Option<[i16; 3]>,
    light: Option<DsLight>,
    normal: Option<[i16; 3]>,
    on: Option<[i16; 2]>,
}

impl Commands {
    fn put(&mut self, op: u8, with: &[u32]) {
        let mut both = [0; 2];
        both[..with.len()].copy_from_slice(with);
        self.all.push((op, both, with.len()));
    }

    fn direction(&mut self, n: [i16; 3]) {
        self.put(0x21, &[three(n)]);
        self.normal = Some(n);
        self.light = Some(DsLight::Normal(n));
        self.kinds |= 1;
    }

    fn corner(&mut self, c: &Corner) {
        if let Some(n) = c.mirror
            && self.normal != Some(n)
        {
            self.direction(n);
        }
        // Only what is different from the last one. Where the place on the picture is worked out from the direction, that comes with it.
        if self.light != Some(c.light) {
            match c.light {
                DsLight::Normal(n) => self.direction(n),
                DsLight::Colour(colour) => {
                    self.put(0x20, &[u32::from(colour.to_gx())]);
                    self.kinds |= 2;
                }
                DsLight::Material => {}
            }
            self.light = Some(c.light);
        }
        if let Some(on) = c.on.filter(|_| self.on != c.on) {
            self.put(0x22, &[two(on[0], on[1])]);
            self.on = Some(on);
            self.kinds |= 4;
        }
        let [x, y, z] = c.at;
        let is_short = |v: i32| (-512..512).contains(&v);
        let steps = self.at.map(|[a, b, c]| {
            [(x, a), (y, b), (z, c)].map(|(now, last)| i32::from(now) - i32::from(last))
        });
        match (self.at, steps) {
            (Some([a, _, _]), _) if a == x => self.put(0x27, &[two(y, z)]),
            (Some([_, b, _]), _) if b == y => self.put(0x26, &[two(x, z)]),
            (Some([_, _, c]), _) if c == z => self.put(0x25, &[two(x, y)]),
            (_, Some(s)) if s.iter().all(|v| is_short(*v)) => {
                self.put(0x28, &[three(s.map(|v| v as i16))]);
            }
            _ if c.at.iter().all(|v| v % 64 == 0) => {
                self.put(0x24, &[three(c.at.map(|v| v / 64))]);
            }
            _ => self.put(0x23, &[two(x, y), two(z, 0)]),
        }
        self.at = Some(c.at);
    }

    /// Four at a time: what they are, and then what belongs to them. A word of nothing ends it, as in the game's files.
    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for four in self.all.chunks(4) {
            let mut ops = [0; 4];
            four.iter().zip(&mut ops).for_each(|((op, ..), o)| *o = *op);
            out.extend(ops);
            for (_, with, n) in four {
                out.extend(u32s(&with[..*n]));
            }
        }
        out.extend([0; 4]);
        out
    }
}

/// The smallest power of two by which numbers as large as this fit into 16 bits.
fn scale_for(most: i64) -> Option<u32> {
    (0..=12u32).find(|k| most <= i64::from(i16::MAX) << k)
}

fn shrunk(v: i32, by: u32) -> i16 {
    (f64::from(v) / f64::from(1u32 << by)).round() as i16
}

/// The polygons of a material as the commands have them, and how many have their picture more often than can be said.
fn corners_of(m: &DsMaterial, scale: u32, size: Option<[u16; 2]>) -> (Vec<Vec<Corner>>, usize) {
    let mut too_often = 0;
    let has_place = m.picture.is_some() && !m.reflects;
    let mut out = Vec::with_capacity(m.polygons.len());
    for p in &m.polygons {
        // A picture that is there again and again is the same some times further on.
        let mut back = [0i32; 2];
        for k in 0..2 {
            let all = p.iter().map(|c| c.on[k]);
            let (lo, hi) = (all.clone().min().unwrap_or(0), all.max().unwrap_or(0));
            if !has_place || (lo >= i32::from(i16::MIN) && hi <= i32::from(i16::MAX)) {
                continue;
            }
            let side = i32::from(size.map_or(8, |s| s[k])) * 16;
            let every = match m.wrap[k] {
                Wrap::Once => 0,
                Wrap::Again => side,
                Wrap::Mirrored => 2 * side,
            };
            let middle = ((i64::from(lo) + i64::from(hi)) / 2) as i32;
            back[k] = middle.checked_div(every).unwrap_or(0) * every;
            let is_in = |v: i32| i16::try_from(v.saturating_sub(back[k])).is_ok();
            too_often += usize::from(!is_in(lo) || !is_in(hi));
        }
        let short = |v: i32, back: i32| {
            v.saturating_sub(back)
                .clamp(i16::MIN.into(), i16::MAX.into()) as i16
        };
        let mut corners: Vec<Corner> = p
            .iter()
            .map(|c| Corner {
                at: c.at.map(|v| shrunk(v, scale)),
                light: c.light,
                mirror: c.mirror.filter(|_| m.reflects),
                on: has_place.then(|| [short(c.on[0], back[0]), short(c.on[1], back[1])]),
            })
            .collect();
        // Two that have become one.
        let mut k = 0;
        while k < corners.len() && corners.len() > 1 {
            if corners[k].at == corners[(k + 1) % corners.len()].at {
                corners.remove(k);
            } else {
                k += 1;
            }
        }
        if corners.len() >= 3 {
            out.push(corners);
        }
    }
    (out, too_often)
}

/// What stands for a colour of a material, which the game writes over: as in most of its own files.
const COLOURS: u32 = 0xE739;
const ATTR_MASK: u32 = 0x3F1F_F8FF;
/// Which sides are seen, and how solid it is.
const SIDES_AND_ALPHA: u32 = 0x001F_00C0;
/// Every colour is the material's own, and nothing moves its picture.
const PLAIN: u16 = 0x1FCE;

/// One material: that of the game's block, with what somebody has changed, or a new one.
fn material(m: &DsMaterial, size: Option<[u16; 2]>, games: &[Nsbmd]) -> Result<Vec<u8>, String> {
    let of = |f: &Nsbmd| -> Option<Vec<u8>> {
        let all = &f.model().ok()?.materials.materials;
        let theirs = all.iter().find(|t| t.name.to_text() == m.name)?;
        let bytes = f.bytes().get(theirs.offset..)?;
        Some(bytes.get(..usize::from(theirs.size).max(44))?.to_vec())
    };
    let theirs = games.iter().find_map(|f| of(f).filter(|_| m.is_the_games));
    let word = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let mut repeats = 0;
    for (k, w) in m.wrap.iter().enumerate() {
        repeats |= u32::from(*w != Wrap::Once) << (16 + k);
        repeats |= u32::from(*w == Wrap::Mirrored) << (18 + k);
    }
    let [w, h] = size.unwrap_or([8, 8]);
    let mut out = match theirs {
        Some(b) => b,
        None => {
            // The rest of its values is the game's to give: light, haze.
            let attr = m.polygon_attr & (SIDES_AND_ALPHA | 0x0830) | 1;
            let mut b = u32s(&[44 << 16, COLOURS, 0, attr, ATTR_MASK, 0, u32::MAX]);
            b.extend(u16s(&[0, PLAIN, w, h]));
            b.extend(u32s(&[0x1000, 0x1000]));
            b
        }
    };
    // Lamps are switched on and off by the game.
    if !is_lamp_material(&m.name) {
        let attr = word(&out, 12) & !SIDES_AND_ALPHA | m.polygon_attr & SIDES_AND_ALPHA;
        out[12..16].copy_from_slice(&attr.to_le_bytes());
    }
    let image = word(&out, 20) & !0x000F_0000 | repeats;
    if m.reflects {
        out[20..24].copy_from_slice(&image.to_le_bytes());
        return Ok(out);
    }
    // Where its picture lies is worked into the corners already.
    out.truncate(44);
    out[2..4].copy_from_slice(&44u16.to_le_bytes());
    out[20..24].copy_from_slice(&(image & 0x3FFF_FFFF).to_le_bytes());
    let flag = u16::from_le_bytes([out[30], out[31]]) & !0x200F | 0x000E;
    out[30..32].copy_from_slice(&flag.to_le_bytes());
    if size.is_some() {
        out[32..36].copy_from_slice(&u16s(&[w, h]));
    }
    Ok(out)
}

fn name16(name: &str) -> Result<String, String> {
    ResName::new(name)
        .map(|_| name.to_owned())
        .ok_or_else(|| "a name in it is too long for the game".into())
}

/// The file itself. What it replaces, and most of what is said, comes later.
fn written(model: &DsModel, known: &Known, at: LookAt) -> Result<GameLook, String> {
    // The form's own file first: it has the values of its materials.
    let files = known.paths[usize::from(at.far)].iter();
    let files = files.chain(&known.paths[usize::from(!at.far)]);
    let files = files.filter_map(|p| Nsbmd::parse(known.files.get(p)?).ok());
    write(model, &files.collect::<Vec<_>>())
}

/// Writes a model. `games`: the files of the game's block, for what only they say of its materials.
///
/// # Errors
/// In words: it is more than the DS can have.
pub fn write(model: &DsModel, games: &[Nsbmd]) -> Result<GameLook, String> {
    let all = model.materials.iter().flat_map(|m| &m.polygons).flatten();
    let most = all.flat_map(|c| c.at).map(|v| i64::from(v).abs()).max();
    let scale = scale_for(most.unwrap_or(0)).ok_or("it is larger than the DS can count")?;
    let size_of = |m: &DsMaterial| m.picture.map(|p| model.pictures[p].size());

    // --- shapes
    let mut lists = Vec::new();
    let (mut polygons, mut corners, mut squares, mut too_often) = (0, 0, 0, 0);
    let mut bounds: Option<([i32; 3], [i32; 3])> = None;
    let mut used = Vec::new();
    for m in &model.materials {
        let (all, often) = corners_of(m, scale, size_of(m));
        if all.is_empty() {
            continue;
        }
        too_often += often;
        polygons += all.len();
        if polygons > POLYGONS {
            return Err(format!(
                "it has more than {POLYGONS} triangles or squares, which is all that a picture of the DS holds"
            ));
        }
        for c in all.iter().flatten() {
            let (lo, hi) = bounds.get_or_insert((c.at.map(i32::from), c.at.map(i32::from)));
            for k in 0..3 {
                lo[k] = lo[k].min(c.at[k].into());
                hi[k] = hi[k].max(c.at[k].into());
            }
        }
        squares += all.iter().filter(|p| p.len() == 4).count();
        let mut strips = strips(&all);
        // What has no light of its own has the colour from before the list, so it comes first.
        strips.sort_by_key(|(_, c)| !c.iter().any(|c| c.light == DsLight::Material));
        let mut list = Commands::default();
        for (kind, all) in &strips {
            list.put(0x40, &[*kind as u32]);
            all.iter().for_each(|c| list.corner(c));
            list.put(0x41, &[]);
            corners += all.len();
        }
        used.push(m);
        lists.push((list.kinds, list.bytes()));
    }
    if corners > CORNERS {
        return Err(format!(
            "it has {corners} corners, and a picture of the DS holds {CORNERS} for all that is in it"
        ));
    }
    let n = used.len();
    let mut shapes = dict(
        &(0..n).map(|i| format!("polygon{i}")).collect::<Vec<_>>(),
        4,
        &(0..n)
            .map(|i| u32s(&[(dict_size(n, 4) + 16 * i) as u32]))
            .collect::<Vec<_>>(),
    );
    let mut from = 16 * n;
    for (i, (kinds, list)) in lists.iter().enumerate() {
        shapes.extend(u32s(&[
            16 << 16,
            *kinds,
            (from - 16 * i) as u32,
            list.len() as u32,
        ]));
        from += list.len();
    }
    lists.iter().for_each(|(_, list)| shapes.extend(list));

    // --- materials, and which picture is whose
    let names = used.iter().map(|m| name16(&m.name));
    let names = names.collect::<Result<Vec<_>, _>>()?;
    let mut pictures: Vec<(&DsPicture, Vec<u8>)> = Vec::new();
    for (i, m) in used.iter().enumerate() {
        let Some(p) = m.picture else { continue };
        let p = &model.pictures[p];
        match pictures.iter_mut().find(|(q, _)| q.name() == p.name()) {
            Some((_, whose)) => whose.push(i as u8),
            None => pictures.push((p, vec![i as u8])),
        }
    }
    let titles = pictures.iter().map(|(p, _)| name16(p.name()));
    let titles = titles.collect::<Result<Vec<_>, _>>()?;
    let palettes: Vec<String> = titles.iter().map(|t| palette_of(t)).collect();
    let on = dict_size(pictures.len(), 4);
    let first = 4 + dict_size(n, 4);
    let mut whose: Vec<u8> = Vec::new();
    let mut entries = Vec::new();
    for (_, all) in &pictures {
        let at = first + 2 * on + whose.len();
        entries.push([u16s(&[at as u16]), vec![all.len() as u8, 0]].concat());
        whose.extend(all);
    }
    let mut values = Vec::new();
    let mut offsets = Vec::new();
    let start = (first + 2 * on + whose.len()).next_multiple_of(4);
    for m in &used {
        offsets.push(u32s(&[(start + values.len()) as u32]));
        values.extend(material(m, size_of(m), games)?);
    }
    let mut materials = u16s(&[first as u16, (first + on) as u16]);
    materials.extend(dict(&names, 4, &offsets));
    materials.extend(dict(&titles, 4, &entries));
    materials.extend(dict(&palettes, 4, &entries));
    materials.extend(whose);
    pad4(&mut materials);
    materials.extend(values);

    // --- the model around them
    let mut order = vec![0x26, 0, 0, 0, 0, 0x02, 0, 1, 0x0B];
    for (i, m) in used.iter().enumerate() {
        let i = i as u8;
        order.extend([0x04, i]);
        if m.reflects {
            order.extend([0x0C, i, 0]);
        }
        order.extend([0x05, i]);
    }
    order.extend([0x2B, 1]);
    pad4(&mut order);
    let mut node = dict(
        &["world_root".to_owned()],
        4,
        &[u32s(&[dict_size(1, 4) as u32])],
    );
    node.extend(u16s(&[7, 0x1000]));
    let to_order = 0x40 + node.len();
    let to_materials = to_order + order.len();
    let to_shapes = to_materials + materials.len();
    let size = to_shapes + shapes.len();
    let mut out = u32s(&[size, to_order, to_materials, to_shapes, size].map(|v| v as u32));
    out.extend([0, 0, 0, 1, n as u8, n as u8, 1, 0]);
    out.extend(u32s(&[0x1000 << scale, 0x1000 >> scale]));
    let count = |v: usize| u16::try_from(v).unwrap_or(u16::MAX);
    out.extend(u16s(
        &[corners, polygons, polygons - squares, squares].map(count),
    ));
    // The box, by which the game leaves out what is not in the picture. It can be twice as wide as a corner can be far. It begins at the largest z, as in all of the
    // game's blocks (nsbmd.md 5).
    let (lo, hi) = bounds.unwrap_or_default();
    let is_wide = (0..3).any(|k| hi[k] - lo[k] > i32::from(i16::MAX));
    let more = u32::from(is_wide);
    let low = lo.map(|v| v.div_euclid(1 << more));
    let high = hi.map(|v| -(-v).div_euclid(1 << more));
    for v in [low[0], low[1], high[2]] {
        out.extend((v as i16).to_le_bytes());
    }
    for k in 0..3 {
        out.extend(((high[k] - low[k]) as i16).to_le_bytes());
    }
    out.extend(u32s(&[0x1000 << (scale + more), 0x1000 >> (scale + more)]));
    for part in [&node, &order, &materials, &shapes] {
        out.extend(part);
    }
    let title = games
        .first()
        .and_then(|f| Some(f.model().ok()?.name.to_text()));
    let title = title.unwrap_or_else(|| "own".into());
    let head = dict(&[title], 4, &[u32s(&[8 + dict_size(1, 4) as u32])]);
    let mut block = b"MDL0".to_vec();
    block.extend(u32s(&[(8 + head.len() + out.len()) as u32]));
    block.extend(head);
    block.extend(out);

    let is_own = |p: &DsPicture| matches!(p, DsPicture::Own { .. });
    let has_own = pictures.iter().any(|(p, _)| is_own(p));
    let (textures, picture_bytes) = match has_own {
        true => textures(&pictures, &titles, &palettes)?,
        false => (Vec::new(), 0),
    };
    let blocks = 1 + usize::from(has_own);
    let first = 16 + 4 * blocks;
    let mut bytes = b"BMD0".to_vec();
    bytes.extend(u16s(&[0xFEFF, 2]));
    bytes.extend(u32s(&[(first + block.len() + textures.len()) as u32]));
    bytes.extend(u16s(&[16, blocks as u16]));
    bytes.extend(u32s(&[first as u32]));
    if has_own {
        bytes.extend(u32s(&[(first + block.len()) as u32]));
    }
    bytes.extend(block);
    bytes.extend(textures);
    // Nobody gets a file that we could not read ourselves.
    let back = Nsbmd::parse(&bytes).map_err(|e| format!("what came out of it is damaged ({e})"))?;
    if !back.accounting().is_complete() {
        return Err("what came out of it is damaged".into());
    }
    let mut said = Vec::new();
    if too_often > 0 {
        said.push(format!(
            "A picture is there too often on {too_often} triangles or squares, and is torn there. Divide them, or let it be there less often."
        ));
    }
    Ok(GameLook {
        bytes,
        replaces: Vec::new(),
        polygons,
        corners,
        picture_bytes,
        said,
        has_the_games_lamps: false,
    })
}

/// How the game calls the colours of a picture, as far as 16 letters go.
fn palette_of(name: &str) -> String {
    ResName::new(name).map_or_else(String::new, |n| n.game_palette_name().to_text())
}

/// The pictures. If a model has any, the game takes all of its pictures from here, by their number: so all are named, in the model's order. Those of the game are loaded
/// already and are found by their names. In their place there is a grey one of 8 x 8, once for all.
fn textures(
    pictures: &[(&DsPicture, Vec<u8>)],
    titles: &[String],
    palettes: &[String],
) -> Result<(Vec<u8>, usize), String> {
    let has_games = pictures
        .iter()
        .any(|(p, _)| matches!(p, DsPicture::Game { .. }));
    let (mut texels, mut colours) = match has_games {
        true => (vec![0u8; 16], u16s(&[0x4210; 4])),
        false => (Vec::new(), Vec::new()),
    };
    let (mut entries, mut palette_entries) = (Vec::new(), Vec::new());
    let mut own = 0;
    for (p, _) in pictures {
        let DsPicture::Own {
            size: [w, h],
            colours: list,
            has_holes,
            texels: which,
            ..
        } = p
        else {
            entries.push(u32s(&[2 << 26, 8 | 8 << 11 | 1 << 31]));
            palette_entries.push(u16s(&[0, 1]));
            continue;
        };
        // 4, 16 or 256 colours: 2, 4 or 8 bits for each pixel.
        let (format, bits, most) = match list.len() {
            0..=4 => (2u32, 2, 4),
            5..=16 => (3, 4, 16),
            _ => (4, 8, 256),
        };
        let side = |v: u16| (v / 8).trailing_zeros();
        let at = u32::try_from(texels.len() / 8).unwrap_or(u32::MAX);
        if at > 0xFFFF {
            return Err("its pictures are larger together than a file of the game can have".into());
        }
        let holes = u32::from(*has_holes) << 29;
        entries.push(u32s(&[
            at | side(*w) << 20 | side(*h) << 23 | format << 26 | holes,
            u32::from(*w) | u32::from(*h) << 11 | 1 << 31,
        ]));
        let before = texels.len();
        for some in which.chunks(8 / bits) {
            let some = some.iter().enumerate();
            texels.push(some.fold(0, |all, (k, c)| all | c << (k * bits)));
        }
        own += texels.len() - before;
        let is_four = u16::from(format == 2);
        palette_entries.push(u16s(&[(colours.len() / 8) as u16, is_four]));
        let all = list.iter().map(|c: &Rgb5| c.to_gx());
        let all: Vec<u16> = all.chain(std::iter::repeat(0)).take(most).collect();
        colours.extend(u16s(&all));
    }
    if texels.len() / 8 > 0xFFFF {
        return Err("its pictures are larger together than a file of the game can have".into());
    }
    let n = pictures.len();
    let to_palettes = 0x3C + dict_size(n, 8);
    let to_texels = to_palettes + dict_size(n, 4);
    let to_colours = to_texels + texels.len();
    let size = to_colours + colours.len();
    let mut out = b"TEX0".to_vec();
    out.extend(u32s(&[size as u32, 0]));
    out.extend(u16s(&[(texels.len() / 8) as u16, 0x3C, 0, 0]));
    out.extend(u32s(&[to_texels as u32, 0]));
    out.extend(u16s(&[0, 0x3C, 0, 0]));
    out.extend(u32s(&[to_colours as u32, to_colours as u32, 0]));
    out.extend(u16s(&[
        (colours.len() / 8) as u16,
        0,
        to_palettes as u16,
        0,
    ]));
    out.extend(u32s(&[to_colours as u32]));
    out.extend(dict(titles, 8, &entries));
    out.extend(dict(palettes, 4, &palette_entries));
    out.extend(texels);
    out.extend(colours);
    Ok((out, own))
}
