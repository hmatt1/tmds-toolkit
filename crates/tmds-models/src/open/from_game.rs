//! Whether something of the game is in the look of a block, whatever its notes say (`docs/studio/own-blocks.md` 1.1): its pictures and its corners are compared with those of all models of the
//! game. **What is found is there; what is not found can be there all the same** ([`FromGame::LIMITS`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use tmds_core::blocks::{BlockName, COPIED_FROM, Corners, LIFTED_FROM};
use tmds_core::pieces::{Catalog, Environment, low_model, model_file};
use tmds_render::presets::{Preset, is_lamp_material};

use super::BlockLook;
use super::compare::is_same;
use super::file::{File, index};
use super::of_a_block::{as_a_model, drawn};
use super::original::Game;
use super::pictures::{self, MAX_PIXELS};
use crate::things::{self, Read};
use tmds_render::{RenderModel, RgbaTexture};

/// Pictures that are looked at in one file. A look can show 64 at once.
const MOST_PICTURES: usize = 256;
/// A picture is made into so many fields across and down, to be compared with others in whatever size.
const FIELDS: usize = 16;
/// Less difference between light and dark than this, and there is nothing in a picture by which one could know it: of 256.
const DULL: f32 = 4.0;
/// So much alike are two pictures of which one was made from the other. **Measured** with the game's 244: made larger, or with every pixel up to 20 lighter or darker, over nine in ten are
/// found again, in other colours most of them. Of 500 made-up ones only plain discs come as near, so this is said, and proves nothing.
const ALIKE: f32 = 0.98;
/// A corner of the look can be so far from the game's, raw: it was packed for the DS on the way. 2 mm.
const SAME_PLACE: i32 = 8;

/// Corners on such a net, a quarter of a metre wide, prove nothing: whoever builds something level has them where the simplest blocks of the game do. **Measured:** without this flat fields were
/// taken for one of the game's blocks.
const ROUND: i32 = 1024;

/// Of the game, where something is from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Whose {
    Block(BlockName),
    /// Any other model, by its path.
    File(String),
}

impl fmt::Display for Whose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Block(b) => write!(f, "the game's block {b}"),
            Self::File(path) => write!(f, "the game's file {path}"),
        }
    }
}

struct GamesPicture {
    of: Whose,
    texture: RgbaTexture,
    /// `None`: too dull to be known by.
    print: Option<Print>,
}

/// Light and dark in a picture, without how light it is as a whole.
struct Print([f32; FIELDS * FIELDS]);

impl Print {
    fn of(width: u32, height: u32, rgba: &[u8]) -> Option<Self> {
        let (w, h) = (width as usize, height as usize);
        let light = |x: usize, y: usize| {
            let p = rgba.get((y * w + x) * 4..)?.first_chunk::<4>()?;
            let [r, g, b, a] = p.map(f32::from);
            Some((0.3 * r + 0.59 * g + 0.11 * b) * a / 255.0)
        };
        let part = |i: usize, long: usize| {
            let from = i * long / FIELDS;
            from..((i + 1) * long).div_ceil(FIELDS).max(from + 1)
        };
        let mut all = [0.0; FIELDS * FIELDS];
        for (i, to) in all.iter_mut().enumerate() {
            let (across, down) = (part(i % FIELDS, w), part(i / FIELDS, h));
            let n = across.len() * down.len();
            for y in down {
                for x in across.clone() {
                    *to += light(x, y)? / n as f32;
                }
            }
        }
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        let long = all.iter().map(|v| (v - mean).powi(2)).sum::<f32>().sqrt();
        // For each field.
        if long / (FIELDS as f32) < DULL {
            return None;
        }
        Some(Self(all.map(|v| (v - mean) / long)))
    }

    /// 1: the same, whichever way it is turned or mirrored.
    fn like(&self, other: &Self) -> f32 {
        const LAST: usize = FIELDS - 1;
        let way = |way: usize| -> f32 {
            let at = |i: usize| {
                let (mut x, mut y) = (i % FIELDS, i / FIELDS);
                if way & 1 != 0 {
                    x = LAST - x;
                }
                if way & 2 != 0 {
                    y = LAST - y;
                }
                if way & 4 != 0 {
                    x * FIELDS + y
                } else {
                    y * FIELDS + x
                }
            };
            let pairs = self.0.iter().enumerate();
            pairs.map(|(i, v)| v * other.0[at(i)]).sum()
        };
        (0..8).map(way).fold(-1.0, f32::max)
    }
}

/// The corners of a model.
struct GamesShape {
    of: Whose,
    corners: usize,
    /// By the numbers of their corners, in rising order.
    triangles: HashSet<[u32; 3]>,
}

type Cell = [i32; 3];

/// All models of the game. That takes a second or two: once for all looks.
pub struct GamesLooks {
    pictures: Vec<GamesPicture>,
    shapes: Vec<GamesShape>,
    /// Corners by where they are: which shape, and which corner of it.
    places: HashMap<Cell, Vec<(u32, u32, [i32; 3])>>,
}

/// The side of a cell, raw. A corner looks into its neighbours' as well.
const CELL: i32 = 4 * SAME_PLACE;

/// Whether a corner lies on that net.
fn is_round(p: [i32; 3]) -> bool {
    p.iter()
        .all(|v| (v + SAME_PLACE).rem_euclid(ROUND) <= 2 * SAME_PLACE)
}

fn cell(p: [i32; 3]) -> Cell {
    p.map(|v| v.div_euclid(CELL))
}

impl GamesLooks {
    /// `paths`: of all files of the game. A model that cannot be read is left out.
    pub fn read(paths: impl Iterator<Item = String>, catalog: &Catalog, read: Read<'_>) -> Self {
        let mut blocks: BTreeMap<String, BlockName> = BTreeMap::new();
        for environment in Environment::ALL {
            for piece in catalog.env(environment).pieces.values() {
                let id = piece.id;
                let ground = piece.ground_model(environment);
                for m in ground.into_iter().chain(piece.raised_models(environment)) {
                    for m in [low_model(&m), m] {
                        let path = model_file(&m).to_ascii_lowercase();
                        blocks.entry(path).or_insert(BlockName { environment, id });
                    }
                }
            }
        }
        let mut out = Self {
            pictures: Vec::new(),
            shapes: Vec::new(),
            places: HashMap::new(),
        };
        let mut known: HashSet<(u32, u32, u32)> = HashSet::new();
        let models = paths.map(|p| p.to_ascii_lowercase());
        let mut models: Vec<String> = models.filter(|p| p.ends_with(".nsbmd")).collect();
        // The blocks first: a picture that several have is called after one of them.
        models.sort_by_key(|p| (!blocks.contains_key(p), p.ends_with("_low.nsbmd")));
        for path in models {
            let Ok(thing) = things::model(&path, Preset::Neutral, read) else {
                continue;
            };
            let block = blocks.get(&path).copied();
            let of = || block.map_or_else(|| Whose::File(path.clone()), Whose::Block);
            let models: Vec<RenderModel> = thing.shapes.into_iter().map(|s| s.model).collect();
            for t in models.iter().flat_map(|m| &m.textures) {
                if known.insert((t.width, t.height, crc32fast::hash(&t.rgba))) {
                    out.pictures.push(GamesPicture {
                        of: of(),
                        texture: t.clone(),
                        print: Print::of(t.width, t.height, &t.rgba),
                    });
                }
            }
            out.add_shape(of(), &drawn(&models));
        }
        out
    }

    fn add_shape(&mut self, of: Whose, all: &[Corners]) {
        let number = self.shapes.len() as u32;
        let mut corners: HashMap<[i32; 3], u32> = HashMap::new();
        let mut triangles = HashSet::new();
        for t in all.iter().filter(|t| !t.iter().all(|p| is_round(*p))) {
            let mut names = t.map(|p| {
                let next = corners.len() as u32;
                *corners.entry(p).or_insert_with(|| {
                    self.places
                        .entry(cell(p))
                        .or_default()
                        .push((number, next, p));
                    next
                })
            });
            names.sort_unstable();
            triangles.insert(names);
        }
        self.shapes.push(GamesShape {
            of,
            corners: corners.keys().filter(|p| !is_round(**p)).count(),
            triangles,
        });
    }

    /// Which corners of the game are here.
    fn at(&self, p: [i32; 3]) -> Vec<(u32, u32)> {
        let middle = cell(p);
        let near = |v: i32, c: i32| {
            let from = v - c * CELL;
            match from {
                _ if from < SAME_PLACE => c - 1..=c,
                _ if from >= CELL - SAME_PLACE => c..=c + 1,
                _ => c..=c,
            }
        };
        let [xs, ys, zs] = std::array::from_fn(|k| near(p[k], middle[k]));
        let mut out = Vec::new();
        for x in xs {
            for y in ys.clone() {
                for z in zs.clone() {
                    let all = self.places.get(&[x, y, z]).into_iter().flatten();
                    let same = all.filter(|(_, _, q)| {
                        (0..3).all(|k| p[k].abs_diff(q[k]) <= SAME_PLACE as u32)
                    });
                    out.extend(same.map(|(shape, corner, _)| (*shape, *corner)));
                }
            }
        }
        out
    }

    /// The model with the most triangles in common with these, or with the most corners, if it was made from it.
    pub fn copied_from(&self, all: &[Corners]) -> Option<ShapeFrom> {
        let mut known: HashMap<[i32; 3], Vec<(u32, u32)>> = HashMap::new();
        for p in all.iter().flatten() {
            known.entry(*p).or_insert_with(|| self.at(*p));
        }
        let mut corners: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for (p, there) in &known {
            for (shape, corner) in there {
                let all = corners.entry(*shape).or_default();
                if !is_round(*p) {
                    all.insert(*corner);
                }
            }
        }
        let own: HashSet<Corners> = all
            .iter()
            .map(|t| {
                let mut t = *t;
                t.sort_unstable();
                t
            })
            .collect();
        let mut same: BTreeMap<u32, usize> = BTreeMap::new();
        for t in &own {
            let [a, b, c] = t.map(|p| &known[&p]);
            let mut here = BTreeSet::new();
            for (shape, one) in a {
                let of = |all: &Vec<(u32, u32)>| -> Vec<u32> {
                    all.iter().filter(|q| q.0 == *shape).map(|q| q.1).collect()
                };
                for two in of(b) {
                    for three in of(c) {
                        let mut names = [*one, two, three];
                        names.sort_unstable();
                        if self.shapes[*shape as usize].triangles.contains(&names) {
                            here.insert(*shape);
                        }
                    }
                }
            }
            for shape in here {
                *same.entry(shape).or_default() += 1;
            }
        }
        let all = corners.iter().map(|(shape, corners)| {
            let games = &self.shapes[*shape as usize];
            ShapeFrom {
                of: games.of.clone(),
                same: same.get(shape).copied().unwrap_or(0),
                triangles: own.len(),
                corners: corners.len(),
                of_corners: games.corners,
            }
        });
        let is_from = |s: &ShapeFrom| {
            s.same >= COPIED_FROM || s.corners >= LIFTED_FROM && 2 * s.corners >= s.of_corners
        };
        all.filter(is_from).max_by_key(|s| (s.same, s.corners))
    }

    /// What is in a look's file, and in what is made of it for the game. `made`: those of [`super::block_looks`] for this file; none if they cannot be made, and then its shapes are not compared.
    pub fn compare(&self, glb: &[u8], made: &[&BlockLook], game: &Game<'_>) -> FromGame {
        let mut out = FromGame::default();
        let Ok(file) = File::new(glb) else {
            out.unread = 1;
            return out;
        };
        let mut room = MAX_PIXELS;
        let all = file.list("images");
        out.unread = all.len().saturating_sub(MOST_PICTURES);
        for v in all.iter().take(MOST_PICTURES) {
            let picture = index(v, "bufferView").and_then(|view| {
                let (bytes, _) = file.view(view.unwrap_or(usize::MAX))?;
                pictures::read(bytes, &mut room)
            });
            let Ok(p) = picture else {
                out.unread += 1;
                continue;
            };
            out.count += 1;
            let texture = RgbaTexture {
                name: v["name"].as_str().unwrap_or_default().to_owned(),
                width: p.width,
                height: p.height,
                rgba: p.rgba,
            };
            out.pictures.extend(self.picture_from(texture));
        }
        for look in made {
            let Ok(mut model) = as_a_model(look, game) else {
                continue;
            };
            if look.has_the_games_lamps {
                // Those are not in the file.
                let is_lamp = |i: usize| {
                    model
                        .materials
                        .get(i)
                        .is_some_and(|m| is_lamp_material(&m.name))
                };
                let meshes: Vec<_> = model
                    .meshes
                    .iter()
                    .filter(|m| !is_lamp(m.material))
                    .cloned()
                    .collect();
                model.meshes = meshes;
            }
            out.are_shapes_compared = true;
            let from = self.copied_from(&drawn(&[model]));
            out.shape = out.shape.max_by_same(from);
        }
        out
    }

    fn picture_from(&self, texture: RgbaTexture) -> Option<PictureFrom> {
        let print = Print::of(texture.width, texture.height, &texture.rgba)?;
        let known = self
            .pictures
            .iter()
            .filter_map(|k| Some((k, k.print.as_ref()?)));
        let (games, like) = known
            .map(|(k, p)| {
                (
                    k,
                    if is_same(&k.texture, &texture) {
                        2.0
                    } else {
                        print.like(p)
                    },
                )
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        (like >= ALIKE).then(|| PictureFrom {
            name: texture.name,
            of: games.of.clone(),
            games_name: games.texture.name.clone(),
            is_exact: like > 1.5,
        })
    }
}

/// A picture in a look that is one of the game's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PictureFrom {
    /// What it is called in the file. **It can be a stranger's.**
    pub name: String,
    /// Of several models that have it, one.
    pub of: Whose,
    pub games_name: String,
    /// Each pixel is the same. Else it only looks like it, and one may be made of the other.
    pub is_exact: bool,
}

/// The shape of a look that was made from one of the game's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapeFrom {
    pub of: Whose,
    /// So many triangles are the same.
    pub same: usize,
    /// Of so many in the look.
    pub triangles: usize,
    /// So many of the model's corners are here as well, without those on round numbers.
    pub corners: usize,
    pub of_corners: usize,
}

trait MaxBySame {
    fn max_by_same(self, other: Self) -> Self;
}

impl MaxBySame for Option<ShapeFrom> {
    fn max_by_same(self, other: Self) -> Self {
        self.into_iter()
            .chain(other)
            .max_by_key(|s| (s.same, s.corners))
    }
}

/// What of the game is in a look, as far as comparing tells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FromGame {
    /// So many pictures were compared, also those that nothing in the file shows.
    pub count: usize,
    /// So many could not be read.
    pub unread: usize,
    pub pictures: Vec<PictureFrom>,
    pub are_shapes_compared: bool,
    pub shape: Option<ShapeFrom>,
}

impl FromGame {
    /// What nobody finds in this way.
    pub const LIMITS: &str = "a picture that was cut out, put together from several or painted over is not found, nor one from the game's menus, nor a shape that was moved, turned, raised or made larger";

    /// Something of the game is in it for certain.
    pub fn is_certain(&self) -> bool {
        self.shape.is_some() || self.pictures.iter().any(|p| p.is_exact)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spots of light, others for each `seed`. `by`: what becomes of the light of a pixel.
    fn picture(size: u32, seed: u32, by: impl Fn(u32, u32, f32) -> f32) -> RgbaTexture {
        let at = |i: u32| crc32fast::hash(&(seed * 1000 + i).to_le_bytes()) % 997;
        let light = |x: u32, y: u32| {
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            let spot = |i: u32| {
                let [a, b] = [at(i), at(i + 50)].map(|v| v as f32 / 997.0);
                (-40.0 * ((u - a).powi(2) + (v - b).powi(2))).exp()
            };
            (0..9).map(spot).sum::<f32>() * 90.0
        };
        let pixels = (0..size * size).flat_map(|i| {
            let (x, y) = (i % size, i / size);
            let v = by(x, y, light(x, y)).clamp(0.0, 255.0) as u8;
            [v, v / 2, v, 255]
        });
        RgbaTexture {
            name: format!("{seed}"),
            width: size,
            height: size,
            rgba: pixels.collect(),
        }
    }

    fn games(all: Vec<RgbaTexture>) -> GamesLooks {
        let one = |t: RgbaTexture| GamesPicture {
            of: Whose::File(t.name.clone()),
            print: Print::of(t.width, t.height, &t.rgba),
            texture: t,
        };
        GamesLooks {
            pictures: all.into_iter().map(one).collect(),
            shapes: Vec::new(),
            places: HashMap::new(),
        }
    }

    /// The same pixels are the game's. A changed picture is said to look like it, whichever way it was changed; another one is not.
    #[test]
    fn a_changed_picture_looks_like_the_games() {
        let as_is = |_: u32, _: u32, v: f32| v;
        let games = games((1..=5).map(|seed| picture(64, seed, as_is)).collect());
        let is = |t: RgbaTexture| games.picture_from(t).map(|p| (p.of, p.is_exact));
        let third = |is_exact| Some((Whose::File("3".into()), is_exact));
        assert_eq!(is(picture(64, 3, as_is)), third(true));
        assert_eq!(is(picture(128, 3, as_is)), third(false), "larger");
        assert_eq!(
            is(picture(64, 3, |_, _, v| v * 0.7 + 20.0)),
            third(false),
            "paler"
        );
        let noisy = |x: u32, y: u32, v: f32| v + ((x * 31 + y * 17) % 21) as f32 - 10.0;
        assert_eq!(is(picture(64, 3, noisy)), third(false), "with noise");
        let mut turned = picture(64, 3, as_is);
        let pixels = turned.rgba.as_chunks::<4>().0.to_vec();
        let old = |i: usize| pixels[(i % 64) * 64 + 63 - i / 64];
        turned.rgba = (0..64 * 64).flat_map(old).collect();
        assert_eq!(is(turned), third(false), "turned");
        for seed in 6..60 {
            assert_eq!(is(picture(64, seed, as_is)), None, "{seed}");
        }
        // Whoever has a red surface has not taken it from anybody.
        assert_eq!(is(picture(64, 3, |_, _, _| 200.0)), None);
        assert!(Print::of(0, 0, &[]).is_none() && Print::of(9, 9, &[1, 2]).is_none());
        assert!(Print::of(1, 1, &[255; 4]).is_none());
    }
}
