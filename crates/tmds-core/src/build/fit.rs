//! What fits at the end of a road (`docs/studio/track-builder.md` 3).
//!
//! The game has no list of which block goes with which. So this compares what the car drives on: each block, on the ground and raised, in
//! every turn, is cut along the outer borders of its cells. Two blocks fit where the ground of both is at the same height for long enough.
//!
//! **Which borders are ends** and which are only the side of a road, the shapes alone do not tell: two roads side by side meet as well. The
//! game's own tracks do: an end nearly always goes on there, a side hardly ever does. They also tell what goes on how often. All of that is
//! worked out from the game's files on the spot.

mod road;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::layout::{Block, Layout};
use super::rules::{Cells, Rules};
use crate::hzc::Hzc;
use crate::pieces::{Catalog, Environment, PieceList, collision_file};
use crate::tracks::{
    GRID_SIZE, Mtx43, PieceRow, PlaceOptions, TrackCode, TrackError, TrackLibrary, TrackSource,
    evaluate_chunk, fx, place, read, read_track_table, resolve_script,
};
use crate::vfs::Vfs;
pub use road::{MOST_FOLLOWED, Meeting, Rests, Road, Roads, Standing, Stop};

/// Places along a border where the ground is looked for, 2 u apart.
const SAMPLES: usize = 15;
/// How far inside the block, in u, and how much farther for the slope: shapes often end a little before the border.
const INSET: f32 = 1.5;
const DEEPER: f32 = 2.0;
/// The ground of two blocks is one within this many u.
const LEVEL: f32 = 0.6;
/// As many places side by side have to agree: 8 u, about the width of two cars.
const ENOUGH: usize = 4;
/// Steeper than this is a wall (the y of its normal).
const GROUND: f32 = 0.35;
/// Of all the times a border is in the game's tracks, as many have to go on for it to be an end. Nearly all of them are below 0.2 or above
/// 0.6; between are the sides of slopes on wide ground, which are left out.
const IS_AN_END: f32 = 0.4;
/// What counts how much for the order: a track in which a block follows this very kind of block 1, and one in which it follows another whose end looks
/// the same this. Tried from 0.02 to 2: any of them is better than none, and none much better than the others.
const ALIKE: f32 = 0.2;
/// A row in u.
const ROW: f32 = 8.0;

/// Towards higher z, higher x, lower z, lower x.
const DIRECTIONS: [[i32; 2]; 4] = [[0, 1], [1, 0], [0, -1], [-1, 0]];

/// Ground at the border: how high, and how steeply it rises towards the outside.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ground {
    y: f32,
    rise: f32,
}

/// The ground along a border, at each place from low to high. Heights are from the block's own row.
type Profile = Vec<Vec<Ground>>;

#[derive(Debug, Clone)]
struct Border {
    /// Its cell, from the block's own, as x and z.
    column: [i32; 2],
    /// The side of that cell: one of [`DIRECTIONS`].
    side: usize,
    profile: Profile,
    /// Which one it is when the block is not turned: this number and the block's form name it in every turn.
    number: usize,
}

/// A block as it can stand somewhere: which, on the ground or raised.
type Form = (u8, bool);
/// A border of a form, by its number.
type BorderId = (Form, usize);

#[derive(Debug, Clone)]
struct Shape {
    form: Form,
    turn: u8,
    borders: Vec<Border>,
}

/// An end of a road where nothing goes on yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct End {
    /// The block it is the end of, by its place in the layout.
    pub place: usize,
    /// Its cell there: x, the row of the block, z.
    pub cell: [u8; 3],
    /// The side of that cell, 0 to 3: towards higher z, higher x, lower z, lower x.
    pub side: u8,
    /// Where the road ends, in u: the middle of its width.
    at: [i32; 3],
}

impl End {
    /// The middle of the road where it ends, in u.
    pub fn at(&self) -> [f32; 3] {
        self.at.map(|v| v as f32 / 16.0)
    }

    /// One step on from there, as x and z.
    pub fn onwards(&self) -> [i32; 2] {
        DIRECTIONS[usize::from(self.side) % 4]
    }
}

/// A block that goes on from an end, and how.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub id: u8,
    /// Ways to put it there, the smoothest first. Never empty.
    pub ways: Vec<Block>,
    /// In how many of the game's tracks it follows this kind of block.
    pub often: u32,
}

/// What is known of the blocks of one environment.
#[derive(Debug, Clone)]
pub struct Fits {
    environment: Environment,
    shapes: Vec<Shape>,
    by_block: HashMap<(Form, u8), usize>,
    /// The borders that are ends, by the form and their number.
    ends: BTreeSet<BorderId>,
    /// How many of the game's tracks have the second form behind an end of the first.
    follows: BTreeMap<(Form, Form), u32>,
    /// The same behind any end that looks alike, whatever block it is of. It tells more where a block is rare, as a start is.
    follows_alike: BTreeMap<(Look, Form), u32>,
}

/// A mesh by the name of its file.
pub type Meshes<'a> = &'a dyn Fn(&str) -> Result<Arc<Hzc>, TrackError>;

impl Fits {
    /// Everything about one environment, out of the game's files: its blocks, and what its own tracks make of them.
    ///
    /// # Errors
    /// A block or a track that cannot be read.
    pub fn from_game(
        library: &TrackLibrary,
        vfs: &Vfs<'_>,
        environment: Environment,
    ) -> Result<Self, TrackError> {
        let known: RefCell<HashMap<String, Arc<Hzc>>> = RefCell::default();
        let mesh = |path: &str| {
            if let Some(m) = known.borrow().get(path) {
                return Ok(Arc::clone(m));
            }
            let bytes = read(vfs, path)?;
            let mesh = Hzc::parse(&bytes).map_err(|source| TrackError::Hzc {
                path: path.to_owned(),
                source,
            })?;
            let mesh = Arc::new(mesh);
            known
                .borrow_mut()
                .insert(path.to_owned(), Arc::clone(&mesh));
            Ok(mesh)
        };
        let mut out = Self::new(&library.catalog, &library.code, environment, &mesh)?;
        let mut tracks = Vec::new();
        for source in TrackSource::with_track_table() {
            // A race's folder says of which environment it is, other tracks have to be looked into.
            if source.folder_environment.is_some_and(|e| e != environment) {
                continue;
            }
            let Some(path) = resolve_script(vfs, &source.name()) else {
                continue;
            };
            let table = read_track_table(&evaluate_chunk(&path, &read(vfs, &path)?)?, &path)?;
            if table.environment != environment {
                continue;
            }
            let block = |p: &PieceRow| Block {
                id: p.id,
                cell: p.cell,
                turn: p.rotation,
                own: None,
            };
            let blocks: Vec<Block> = table.pieces.iter().map(block).collect();
            tracks.extend(Layout::from_blocks(environment, &blocks));
        }
        out.learn(&tracks, &Rules::new(&library.catalog));
        Ok(out)
    }

    /// Cuts every block the editor offers. [`Fits::learn`] then has to tell the ends; until then every border with ground is one.
    ///
    /// # Errors
    /// A block that cannot be placed, or whose shape cannot be read.
    pub fn new(
        catalog: &Catalog,
        code: &TrackCode,
        environment: Environment,
        meshes: Meshes<'_>,
    ) -> Result<Self, TrackError> {
        let mut out = Self {
            environment,
            shapes: Vec::new(),
            by_block: HashMap::new(),
            ends: BTreeSet::new(),
            follows: BTreeMap::new(),
            follows_alike: BTreeMap::new(),
        };
        // Far enough from every edge of the grid for the largest block.
        const AT: [u8; 2] = [10, 8];
        const RAISED: u8 = 5;
        let offered = catalog.env(environment).pieces.values();
        for p in offered.filter(|p| p.list == PieceList::TopFolder) {
            for raised in [false, true] {
                if (raised && p.name2.is_none()) || (!raised && p.name1.is_none()) {
                    continue;
                }
                let form = (p.id, raised);
                for turn in 0..4 {
                    let row = if raised { RAISED } else { 0 };
                    let block = Block {
                        id: p.id,
                        cell: [AT[0], row, AT[1]],
                        turn,
                        own: None,
                    };
                    let mut one = Layout::new(environment);
                    one.put(block);
                    let table = one.to_track(1, false).and_then(|t| t.table("block", None));
                    let table = table.map_err(|e| TrackError::Math(e.to_string()))?;
                    let options = PlaceOptions::default();
                    let placed = place("block", &table, catalog, code, options, &|_| false)?;
                    let Some(piece) = placed.pieces.first() else {
                        continue;
                    };
                    let mesh = meshes(&collision_file(&piece.model))?;
                    let ground = in_the_world(&mesh, &piece.matrix);
                    let columns: BTreeSet<[i32; 2]> = piece
                        .footprint_cells
                        .iter()
                        .map(|c| [i32::from(c[0]), i32::from(c[2])])
                        .collect();
                    let base = f32::from(row) * ROW;
                    let mut borders = Vec::new();
                    for column in &columns {
                        for (side, to) in DIRECTIONS.iter().enumerate() {
                            if columns.contains(&[column[0] + to[0], column[1] + to[1]]) {
                                continue;
                            }
                            borders.push(Border {
                                column: [
                                    column[0] - i32::from(AT[0]),
                                    column[1] - i32::from(AT[1]),
                                ],
                                side,
                                profile: profile(&ground, *column, side, base),
                                number: 0,
                            });
                        }
                    }
                    number(turn, &mut borders);
                    borders.retain(|b| longest(&b.profile) >= ENOUGH);
                    for b in &borders {
                        out.ends.insert((form, b.number));
                    }
                    out.by_block.insert((form, turn), out.shapes.len());
                    out.shapes.push(Shape {
                        form,
                        turn,
                        borders,
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn environment(&self) -> Environment {
        self.environment
    }

    fn shape_of(&self, block: Block, rules: &Rules<'_>) -> Option<&Shape> {
        let raised = rules.is_raised(self.environment, block).ok()?;
        let at = self.by_block.get(&((block.id, raised), block.turn))?;
        self.shapes.get(*at)
    }

    /// Learns from tracks that are finished which borders are ends, and what follows what. Every track counts once for each pair.
    pub fn learn<'l>(&mut self, tracks: impl IntoIterator<Item = &'l Layout>, rules: &Rules<'_>) {
        // How often a border is there, and how often something goes on from it.
        let mut seen: BTreeMap<BorderId, [u32; 2]> = BTreeMap::new();
        let mut follows: BTreeMap<(Form, Form), u32> = BTreeMap::new();
        let mut links: Vec<BTreeSet<(BorderId, BorderId)>> = Vec::new();
        for l in tracks {
            if l.environment() != self.environment {
                continue;
            }
            let Ok(cells) = rules.cells(l) else { continue };
            let mut pairs = BTreeSet::new();
            for (_, block) in l.blocks() {
                let Some(shape) = self.shape_of(block, rules) else {
                    continue;
                };
                for b in &shape.borders {
                    let next = self.goes_on(l, &cells, rules, block, b);
                    let count = seen.entry((shape.form, b.number)).or_default();
                    count[0] += 1;
                    count[1] += u32::from(next.is_some());
                    pairs.extend(next.map(|n| ((shape.form, b.number), n)));
                }
            }
            links.push(pairs);
        }
        let share = |c: &[u32; 2]| c[1] as f32 / c[0].max(1) as f32;
        // One that is in no track is an end if it looks like others that are.
        let mut alike: HashMap<Look, [u32; 2]> = HashMap::new();
        let unturned = |s: &&Shape| s.turn == 0;
        for s in self.shapes.iter().filter(unturned) {
            for b in &s.borders {
                if let Some(c) = seen.get(&(s.form, b.number)) {
                    let all = alike.entry(looks(&b.profile)).or_default();
                    (all[0], all[1]) = (all[0] + c[0], all[1] + c[1]);
                }
            }
        }
        // On the ground and raised a block has the same borders, though not all of them have ground in both.
        let of = |id: u8, number: usize| {
            let both = [false, true].map(|up| seen.get(&((id, up), number)));
            let both = both.into_iter().flatten();
            both.fold([0, 0], |a, c| [a[0] + c[0], a[1] + c[1]])
        };
        const OFTEN: u32 = 3;
        let well_known: BTreeSet<u8> = seen
            .keys()
            .filter(|((id, _), number)| of(*id, *number)[0] >= OFTEN)
            .map(|((id, _), _)| *id)
            .collect();
        self.ends.clear();
        for s in self.shapes.iter().filter(unturned) {
            for b in &s.borders {
                let own = of(s.form.0, b.number);
                let is_end = if own[0] >= OFTEN {
                    share(&own) >= IS_AN_END
                } else if well_known.contains(&s.form.0) {
                    false
                } else {
                    let like = alike.get(&looks(&b.profile));
                    like.is_none_or(|c| share(c) >= IS_AN_END)
                };
                if is_end {
                    self.ends.insert((s.form, b.number));
                }
            }
        }
        let mut look_of: HashMap<BorderId, Look> = HashMap::new();
        for s in self.shapes.iter().filter(unturned) {
            for b in &s.borders {
                look_of.insert((s.form, b.number), looks(&b.profile));
            }
        }
        let mut follows_alike: BTreeMap<(Look, Form), u32> = BTreeMap::new();
        for pairs in links {
            let ends = pairs.iter().filter(|(a, _)| self.ends.contains(a));
            for pair in ends
                .clone()
                .map(|(a, b)| (a.0, b.0))
                .collect::<BTreeSet<_>>()
            {
                *follows.entry(pair).or_default() += 1;
            }
            let alike = ends.filter_map(|(a, b)| Some((look_of.get(a)?.clone(), b.0)));
            for pair in alike.collect::<BTreeSet<_>>() {
                *follows_alike.entry(pair).or_default() += 1;
            }
        }
        (self.follows, self.follows_alike) = (follows, follows_alike);
    }

    /// The block that goes on from a border, as its form and the number of its own border.
    fn goes_on(
        &self,
        layout: &Layout,
        cells: &Cells,
        rules: &Rules<'_>,
        block: Block,
        border: &Border,
    ) -> Option<BorderId> {
        let [dx, dz] = DIRECTIONS[border.side];
        let x = i32::from(block.cell[0]) + border.column[0] + dx;
        let z = i32::from(block.cell[2]) + border.column[1] + dz;
        let (x, z) = (u8::try_from(x).ok()?, u8::try_from(z).ok()?);
        // Everything that stands in the next column, each once.
        let there: BTreeSet<usize> = (0..GRID_SIZE)
            .filter_map(|y| cells.get([x, y, z]))
            .collect();
        there.into_iter().find_map(|place| {
            let other = layout.get(place)?;
            let shape = self.shape_of(other, rules)?;
            let column = [
                i32::from(x) - i32::from(other.cell[0]),
                i32::from(z) - i32::from(other.cell[2]),
            ];
            let facing = (border.side + 2) % 4;
            let up = f32::from(other.cell[1]) - f32::from(block.cell[1]);
            let mut its = shape.borders.iter();
            its.find(|b| {
                (b.column, b.side) == (column, facing)
                    && meets(&border.profile, &b.profile, up * ROW).is_some()
            })
            .map(|b| (shape.form, b.number))
        })
    }

    /// Whether the road through a block is the same if it is turned by so many quarters: its ends are in the same places, at the same heights. How it goes from one to the other this
    /// doesn't compare.
    pub(crate) fn has_same_ends(&self, id: u8, by: u8) -> bool {
        let of = |turn: u8| {
            let find = |raised| self.by_block.get(&((id, raised), turn));
            self.shapes.get(*find(true).or_else(|| find(false))?)
        };
        let (Some(a), Some(b)) = (of(0), of(by % 4)) else {
            return false;
        };
        let ends = |s: &Shape| -> Vec<([i32; 2], usize, Profile)> {
            let form = s.form;
            let all = s.borders.iter();
            let all = all.filter(|b| self.ends.contains(&(form, b.number)));
            all.map(|b| (b.column, b.side, b.profile.clone())).collect()
        };
        let (a, b) = (ends(a), ends(b));
        let has = |(column, side, p): &([i32; 2], usize, Profile)| {
            let mut all = b.iter();
            all.any(|(c, s, q)| (c, s) == (column, side) && is_level(p, q))
        };
        !a.is_empty() && a.len() == b.len() && a.iter().all(has)
    }

    /// How the ends of a block would go together with what is there: how many would meet another road, and the squares behind the others, as x and z.
    pub(crate) fn would_meet(
        &self,
        layout: &Layout,
        cells: &Cells,
        rules: &Rules<'_>,
        block: Block,
    ) -> (usize, Vec<[i32; 2]>) {
        let Some(shape) = self.shape_of(block, rules) else {
            return (0, Vec::new());
        };
        let ends = shape.borders.iter();
        let ends = ends.filter(|b| self.ends.contains(&(shape.form, b.number)));
        let (mut met, mut open) = (0, Vec::new());
        for b in ends {
            match self.goes_on(layout, cells, rules, block, b) {
                Some(_) => met += 1,
                None => {
                    let [dx, dz] = DIRECTIONS[b.side];
                    let at = |i: usize, d: i32| i32::from(block.cell[i]) + d;
                    open.push([at(0, b.column[0] + dx), at(2, b.column[1] + dz)]);
                }
            }
        }
        (met, open)
    }

    /// The ends of the roads where nothing goes on, in the order of their blocks. One whose next column is outside the grid is left out, and
    /// so is one that something else stands in front of.
    pub fn ends(&self, layout: &Layout, rules: &Rules<'_>) -> Vec<End> {
        self.find_ends(layout, rules, false)
    }

    /// The ends of roads that lead out of the building area: nothing can ever go on there.
    pub fn dead_ends(&self, layout: &Layout, rules: &Rules<'_>) -> Vec<End> {
        self.find_ends(layout, rules, true)
    }

    /// Whether a block looks the same in two places, as far as the road goes: a straight does when it is turned half round. Which way it works, as a boost
    /// does, this doesn't know.
    pub fn is_alike(&self, a: Block, b: Block, rules: &Rules<'_>) -> bool {
        if (a.id, a.cell[1]) != (b.id, b.cell[1]) {
            return false;
        }
        let env = self.environment;
        let cells = |b: Block| -> Option<BTreeSet<[u8; 3]>> {
            Some(rules.footprint(env, b).ok()?.into_iter().collect())
        };
        let (Some(p), Some(q)) = (self.shape_of(a, rules), self.shape_of(b, rules)) else {
            return false;
        };
        let place = |of: Block, b: &Border| {
            let x = i32::from(of.cell[0]) + b.column[0];
            (x, i32::from(of.cell[2]) + b.column[1], b.side)
        };
        let has = |one: &Border| {
            let mut all = q.borders.iter();
            all.any(|o| place(b, o) == place(a, one) && is_level(&one.profile, &o.profile))
        };
        cells(a).is_some()
            && cells(a) == cells(b)
            && p.borders.len() == q.borders.len()
            && p.borders.iter().all(has)
    }

    fn find_ends(&self, layout: &Layout, rules: &Rules<'_>, dead: bool) -> Vec<End> {
        let Ok(cells) = rules.cells(layout) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (place, block) in layout.blocks() {
            let Some(shape) = self.shape_of(block, rules) else {
                continue;
            };
            let ends = shape.borders.iter();
            for b in ends.filter(|b| self.ends.contains(&(shape.form, b.number))) {
                let x = i32::from(block.cell[0]) + b.column[0];
                let z = i32::from(block.cell[2]) + b.column[1];
                let [dx, dz] = DIRECTIONS[b.side];
                let inside = |v: i32| (0..i32::from(GRID_SIZE)).contains(&v);
                let is_dead = !inside(x + dx) || !inside(z + dz);
                if is_dead != dead {
                    continue;
                }
                if !dead && self.goes_on(layout, &cells, rules, block, b).is_some() {
                    continue;
                }
                let (along, y) = middle(&b.profile);
                let y = y + f32::from(block.cell[1]) * ROW;
                let row = (y / ROW + 0.2).floor().max(0.0) as i32;
                let is_taken = || {
                    let next = [(x + dx) as u8, row as u8, (z + dz) as u8];
                    cells.get(next).is_some()
                };
                if !dead && (row >= i32::from(GRID_SIZE) || is_taken()) {
                    continue;
                }
                let edge =
                    |c: i32, d: i32| c as f32 * 32.0 + if d == 0 { along } else { d as f32 * 16.0 };
                out.push(End {
                    place,
                    cell: [x as u8, block.cell[1], z as u8],
                    side: b.side as u8,
                    at: [edge(x, dx), y, edge(z, dz)].map(|v| (v * 16.0) as i32),
                });
            }
        }
        out
    }

    /// The blocks that go on from an end and take no other's place: those that do it most often in the game's tracks first, then the
    /// smoothest.
    pub fn offers(&self, layout: &Layout, end: &End, rules: &Rules<'_>) -> Vec<Offer> {
        let env = self.environment;
        let Some(block) = layout.get(end.place) else {
            return Vec::new();
        };
        let (Ok(cells), Some(mine)) = (rules.cells(layout), self.shape_of(block, rules)) else {
            return Vec::new();
        };
        let column = [
            i32::from(end.cell[0]) - i32::from(block.cell[0]),
            i32::from(end.cell[2]) - i32::from(block.cell[2]),
        ];
        let side = usize::from(end.side) % 4;
        let border = mine.borders.iter();
        let border = border
            .into_iter()
            .find(|b| (b.column, b.side) == (column, side));
        let Some(border) = border else {
            return Vec::new();
        };
        let [dx, dz] = DIRECTIONS[side];
        // Smoothness, and whether it is an end that is met, of every way.
        let mut ways: BTreeMap<u8, Vec<(bool, f32, Block)>> = BTreeMap::new();
        for s in &self.shapes {
            let facing = |b: &&Border| b.side == (side + 2) % 4;
            for b in s.borders.iter().filter(facing) {
                let x = i32::from(end.cell[0]) + dx - b.column[0];
                let z = i32::from(end.cell[2]) + dz - b.column[1];
                let (Ok(x), Ok(z)) = (u8::try_from(x), u8::try_from(z)) else {
                    continue;
                };
                for up in rows_that_could_meet(&border.profile, &b.profile) {
                    let Ok(y) = u8::try_from(i32::from(block.cell[1]) + up) else {
                        continue;
                    };
                    let new = Block {
                        id: s.form.0,
                        cell: [x, y, z],
                        turn: s.turn,
                        own: None,
                    };
                    if rules.is_raised(env, new) != Ok(s.form.1)
                        || rules.can_stand(env, new).is_err()
                    {
                        continue;
                    }
                    let Some(bend) = meets(&border.profile, &b.profile, up as f32 * ROW) else {
                        continue;
                    };
                    if !matches!(rules.is_free(layout, &cells, new), Ok(true)) {
                        continue;
                    }
                    let is_end = self.ends.contains(&(s.form, b.number));
                    ways.entry(new.id).or_default().push((!is_end, bend, new));
                }
            }
        }
        let raised = mine.form;
        let look = looks(&border.profile);
        let often = |id: u8| -> (u32, f32) {
            let forms = [(id, false), (id, true)];
            let own = |f| self.follows.get(&(raised, f)).copied().unwrap_or(0);
            let alike = |f| self.follows_alike.get(&(look.clone(), f)).copied();
            let own: u32 = forms.map(own).iter().sum();
            let alike: u32 = forms.map(|f| alike(f).unwrap_or(0)).iter().sum();
            (own, own as f32 + ALIKE * alike as f32)
        };
        let mut all: Vec<((f32, bool, f32), Offer)> = ways
            .into_iter()
            .map(|(id, mut ways)| {
                ways.sort_by(|a, b| {
                    (a.0.cmp(&b.0))
                        .then(a.1.total_cmp(&b.1))
                        .then(a.2.turn.cmp(&b.2.turn))
                });
                let (often, likely) = often(id);
                let best = (likely, ways[0].0, ways[0].1);
                let mut blocks: Vec<Block> = Vec::new();
                for (_, _, b) in ways {
                    if !blocks.contains(&b) {
                        blocks.push(b);
                    }
                }
                let offer = Offer {
                    id,
                    ways: blocks,
                    often,
                };
                (best, offer)
            })
            .collect();
        all.sort_by(|(p, a), (q, b)| {
            (q.0.total_cmp(&p.0))
                .then(p.1.cmp(&q.1))
                .then(p.2.total_cmp(&q.2))
                .then(a.id.cmp(&b.id))
        });
        all.into_iter().map(|(_, o)| o).collect()
    }
}

/// Whether the ground is the same all along two borders.
fn is_level(a: &Profile, b: &Profile) -> bool {
    let same = |a: &Vec<Ground>, b: &Vec<Ground>| {
        let near = |(a, b): (&Ground, &Ground)| (a.y - b.y).abs() < LEVEL;
        a.len() == b.len() && a.iter().zip(b).all(near)
    };
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
}

/// Corners in the world, and how much it faces upwards.
type Triangle = ([[f32; 3]; 3], f32);

fn in_the_world(mesh: &Hzc, m: &Mtx43) -> Vec<Triangle> {
    let to_f32 = |v: i32| fx::to_f64(v) as f32;
    let m = m.m.map(|row| row.map(to_f32));
    let vertex = |v: &[i32; 3]| -> [f32; 3] {
        let v = v.map(to_f32);
        std::array::from_fn(|k| v[0] * m[0][k] + v[1] * m[1][k] + v[2] * m[2][k] + m[3][k])
    };
    let v: Vec<[f32; 3]> = mesh.vertices.iter().map(vertex).collect();
    let corner = |i: u16| v.get(usize::from(i)).copied();
    let triangles = mesh.triangles.iter().filter_map(|t| {
        let (a, b, c) = (corner(t[0])?, corner(t[1])?, corner(t[2])?);
        let u: [f32; 3] = std::array::from_fn(|k| b[k] - a[k]);
        let w: [f32; 3] = std::array::from_fn(|k| c[k] - a[k]);
        let n = [
            u[1] * w[2] - u[2] * w[1],
            u[2] * w[0] - u[0] * w[2],
            u[0] * w[1] - u[1] * w[0],
        ];
        let long = n.iter().map(|v| v * v).sum::<f32>().sqrt();
        (long > 0.0 && n[1] / long >= GROUND).then_some(([a, b, c], n[1] / long))
    });
    triangles.collect()
}

/// The heights of everything one could drive on at a point.
fn heights(ground: &[Triangle], x: f32, z: f32) -> Vec<f32> {
    const EDGE: f32 = -1e-4;
    let mut out: Vec<f32> = Vec::new();
    for ([a, b, c], _) in ground {
        let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
        if d.abs() < 1e-6 {
            continue;
        }
        let p = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / d;
        let q = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / d;
        let r = 1.0 - p - q;
        if p >= EDGE && q >= EDGE && r >= EDGE {
            let y = p * a[1] + q * b[1] + r * c[1];
            if !out.iter().any(|o| (o - y).abs() < 0.05) {
                out.push(y);
            }
        }
    }
    out.sort_by(f32::total_cmp);
    out
}

/// Numbers the borders of a block in the order they have when it is not turned.
fn number(turn: u8, borders: &mut [Border]) {
    let back = |[x, z]: [i32; 2]| match turn {
        0 => [x, z],
        1 => [-z, x],
        2 => [-x, -z],
        _ => [z, -x],
    };
    // Turned back, the columns are where they were, up to an offset that all of them share: their order is the same.
    let place = |b: &Border| {
        let side = (b.side + 4 - usize::from(turn)) % 4;
        (back(b.column), side)
    };
    let mut order: Vec<usize> = (0..borders.len()).collect();
    order.sort_by_key(|i| place(&borders[*i]));
    for (number, i) in order.into_iter().enumerate() {
        borders[i].number = number;
    }
}

fn along(i: usize) -> f32 {
    (i as f32 - (SAMPLES / 2) as f32) * 2.0
}

fn profile(ground: &[Triangle], column: [i32; 2], side: usize, base: f32) -> Profile {
    let [dx, dz] = DIRECTIONS[side];
    // Only what is near the border: a large block has many triangles.
    let near = |inset: f32, c: i32, d: i32, k: usize, t: &Triangle| {
        let (lo, hi) = if d == 0 {
            (c as f32 * 32.0 - 16.0, c as f32 * 32.0 + 16.0)
        } else {
            let v = c as f32 * 32.0 + d as f32 * (16.0 - inset);
            (v - inset, v + inset)
        };
        t.0.iter().any(|p| p[k] >= lo) && t.0.iter().any(|p| p[k] <= hi)
    };
    let wide = INSET + DEEPER;
    let ground: Vec<Triangle> = ground
        .iter()
        .filter(|t| near(wide, column[0], dx, 0, t) && near(wide, column[1], dz, 2, t))
        .copied()
        .collect();
    let at = |i: usize, inset: f32| {
        let point = |c: i32, d: i32| {
            c as f32 * 32.0
                + if d == 0 {
                    along(i)
                } else {
                    d as f32 * (16.0 - inset)
                }
        };
        heights(&ground, point(column[0], dx), point(column[1], dz))
    };
    let sample = |i| {
        let inner = at(i, INSET + DEEPER);
        let outer = at(i, INSET).into_iter();
        let ground = outer.map(|y| {
            let steps = inner.iter().map(|v| y - v).filter(|d| d.abs() < 3.0);
            let step = steps.min_by(|a, b| a.abs().total_cmp(&b.abs()));
            let rise = step.unwrap_or(0.0) / DEEPER;
            Ground {
                y: y + rise * INSET - base,
                rise,
            }
        });
        ground.collect()
    };
    (0..SAMPLES).map(sample).collect()
}

/// As many places side by side have ground.
fn longest(p: &Profile) -> usize {
    let (mut run, mut best) = (0, 0);
    for g in p {
        run = if g.is_empty() { 0 } else { run + 1 };
        best = best.max(run);
    }
    best
}

/// The middle of the ground along a border, and its height there: the lowest ground counts, since what is above it is a roof or a rail.
fn middle(p: &Profile) -> (f32, f32) {
    let with: Vec<usize> = (0..p.len()).filter(|i| !p[*i].is_empty()).collect();
    let Some(&i) = with.get(with.len() / 2) else {
        return (0.0, 0.0);
    };
    (along(i), p[i][0].y)
}

/// See [`looks`].
type Look = Vec<u32>;

/// Equal for borders that look the same, from whichever end one looks along them.
fn looks(p: &Profile) -> Look {
    let one = |g: &Vec<Ground>| {
        let y = g.first().map_or(-999.0, |g| g.y);
        (y * 2.0).round() as i32 as u32
    };
    let there: Look = p.iter().map(one).collect();
    let back: Look = there.iter().rev().copied().collect();
    there.min(back)
}

/// Whether the ground of two borders is one, the second standing `up` u higher, and then the bend between them: 0 is smooth.
fn meets(a: &Profile, b: &Profile, up: f32) -> Option<f32> {
    let one = |(p, q): (&Vec<Ground>, &Vec<Ground>)| {
        let pairs = p.iter().flat_map(|x| q.iter().map(move |y| (x, y)));
        let level = pairs.map(|(x, y)| ((x.y - y.y - up).abs(), (x.rise + y.rise).abs()));
        level
            .filter(|(d, _)| *d < LEVEL)
            .min_by(|l, r| l.0.total_cmp(&r.0))
            .map(|(_, bend)| bend)
    };
    let bends: Vec<Option<f32>> = a.iter().zip(b).map(one).collect();
    let whole = |w: &[Option<f32>]| {
        let mut most = 0.0f32;
        for v in w {
            most = most.max((*v)?);
        }
        Some(most)
    };
    bends
        .windows(ENOUGH)
        .filter_map(whole)
        .min_by(f32::total_cmp)
}

/// By how many rows the second would have to stand higher for any of the ground to be level.
fn rows_that_could_meet(a: &Profile, b: &Profile) -> BTreeSet<i32> {
    let mut out = BTreeSet::new();
    for (p, q) in a.iter().zip(b) {
        for x in p {
            for y in q {
                let rows = (x.y - y.y) / ROW;
                if (rows - rows.round()).abs() * ROW < LEVEL {
                    out.insert(rows.round() as i32);
                }
            }
        }
    }
    out
}
