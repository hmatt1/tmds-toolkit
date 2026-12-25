//! Blocks of one's own beside the game's (`docs/studio/own-blocks.md` 3.1): whether counting neighbours by **kind** is what the game does when a block of
//! its own is replaced, and when one is added.
//!
//! The game gets such blocks by its own catalog: in a copy of `TrackPieceLayout`, in memory, spare blocks of the same footprint get other models. Then a
//! hill has a number and files of its own there, as if it had been added. The other side is `tmds-core`, where the hill wears the number of the block it stands
//! for. All shapes that are driven on are made up from seeds.
//!
//! Ignored by default; fails (never passes) without `TMDS_ROM` and a build with `TMDS_DECOMP_DIR`.

mod common;
#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;
#[path = "common/placement.rs"]
mod placement;
#[path = "common/sim.rs"]
mod sim;

use std::collections::HashMap;
use std::sync::Arc;

use placement::{Compared, name_id};
use sim::*;
use tmds_core::blocks::{OwnBlock, Part, Shape};
use tmds_core::custom::{CustomError, CustomTrack, PackedTrack};
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::{Environment, Piece, PieceList, Role, collision_file};
use tmds_core::tracks::{
    CustomSource, Medals, PlaceOptions, Placement, ShapeSource, Track, TrackSource, Wears,
    place_wearing, vfs_model_exists,
};
use tmds_oracle::tracks::{SIN_COS_TABLE_BYTES, Setup, TrackFiles, TrackGame};
use tmds_sim::{Buttons, Frame, NO_PIECE, TrackMap};

// ---- the game with other blocks ----

/// The game's files with other names in the catalog of an environment, `(from, to)` each. `None` if a name is not there just once. The shapes are there under the new
/// names, too: the game stops where one is missing under the start.
fn files_with(env: Environment, names: &[(String, String)]) -> Option<TrackFiles> {
    let layout = env.layout_path().to_ascii_lowercase();
    let wanted = [".luac", ".dcsc", ".hzc", ".bin"];
    let mut files = Vec::new();
    for node in vfs().files() {
        let path = vfs().index().path(node);
        let lower = path.to_ascii_lowercase();
        let mut bytes = wanted
            .iter()
            .any(|e| lower.ends_with(e))
            .then(|| vfs().read(node).unwrap().into_owned());
        if lower == layout {
            for (from, to) in names {
                bytes = Some(renamed(bytes.as_deref()?, from, to)?);
            }
        }
        files.push((path, bytes));
    }
    for (from, to) in names {
        let file = |name: &str| format!("graphics/Tracks/{}/{name}.hzc", env.short_name());
        // Unless it is one of the game's names: then the game has the file.
        if let Ok(bytes) = vfs().read_path(&file(from))
            && vfs().find(&file(to)).is_none()
        {
            files.push((file(to), Some(bytes.into_owned())));
        }
    }
    let arm9 = rom().arm9().expect("ARM9");
    let sine = &arm9[0xD_438C..0xD_438C + SIN_COS_TABLE_BYTES];
    let files = TrackFiles::new(files, sine).unwrap_or_else(|e| panic!("files: {e}"));
    let refused = files
        .refused()
        .iter()
        .find(|(p, _)| p.eq_ignore_ascii_case(&layout));
    assert!(refused.is_none(), "{refused:?}");
    Some(files)
}

/// A string constant of a compiled Lua chunk changed: its length with the 0 at its end, its bytes, the 0.
fn renamed(chunk: &[u8], from: &str, to: &str) -> Option<Vec<u8>> {
    let constant = |s: &str| {
        let mut b = (s.len() as u32 + 1).to_le_bytes().to_vec();
        b.extend(s.bytes().chain([0]));
        b
    };
    let old = constant(from);
    let mut places = chunk.windows(old.len()).enumerate().filter(|w| w.1 == old);
    let (at, _) = places.next()?;
    if places.next().is_some() {
        return None;
    }
    Some([&chunk[..at], &constant(to), &chunk[at + old.len()..]].concat())
}

/// A block and two others with the same footprint and the same role, if any, with or without pillars.
struct Three {
    env: Environment,
    ids: [u8; 3],
    /// Ground and raised model of the first.
    models: [String; 2],
    names: [[String; 2]; 3],
    /// The models of the four pillar parts, in Rally. In the game most blocks have parts of their own there.
    parts: [Vec<String>; 3],
}

fn all_blocks(env: Environment) -> Vec<&'static Piece> {
    let catalog = tracks().catalog.env(env);
    let is_plain = |p: &&Piece| {
        // The balloons are known by the names of their models.
        let names = [&p.name1, &p.name2].into_iter().flatten();
        let mut names = names.map(|n| n.to_ascii_lowercase());
        p.list == PieceList::TopFolder
            && !names.any(|n| n == "balloon" || n == "zeppelin")
            // Rally's two with rules of their own.
            && !(env == Environment::Rally && matches!(p.id, 0x39 | 0x2D))
    };
    catalog.pieces.values().filter(is_plain).collect()
}

/// Those without a role, with a shape for each height.
fn plain_blocks(env: Environment) -> Vec<&'static Piece> {
    let catalog = tracks().catalog.env(env);
    let is_plain = |p: &&Piece| catalog.roles_of(p.id).is_empty() && !p.has_one_shape();
    all_blocks(env).into_iter().filter(is_plain).collect()
}

/// Such threes of plain blocks.
fn threes(env: Environment) -> Vec<Three> {
    threes_of(env, &plain_blocks(env), 3)
}

/// Those with a role, or with one shape for both heights.
fn special_blocks(env: Environment) -> Vec<&'static Piece> {
    let mut all = all_blocks(env);
    let plain = plain_blocks(env);
    all.retain(|p| !plain.iter().any(|q| q.id == p.id));
    all
}

/// Each block with a role alone, and some with one shape: enough for one that is replaced.
fn special_ones(env: Environment) -> Vec<Three> {
    let catalog = tracks().catalog.env(env);
    let (roles, others): (Vec<_>, Vec<_>) = special_blocks(env)
        .into_iter()
        .partition(|p| !catalog.roles_of(p.id).is_empty());
    let all = roles.into_iter().chain(others.into_iter().step_by(9));
    all.flat_map(|p| threes_of(env, &[p], 1)).collect()
}

/// Some threes out of these blocks, those with pillars first.
fn threes_of(env: Environment, blocks: &[&'static Piece], least: usize) -> Vec<Three> {
    let catalog = tracks().catalog.env(env);
    let mut groups: Vec<Vec<&Piece>> = Vec::new();
    for &p in blocks {
        // Nothing else of a block matters for where it stands.
        let of = |q: &Piece| {
            let models = [q.name1.is_some(), q.name2.is_some(), q.has_one_shape()];
            let roles = catalog.roles_of(q.id);
            (q.shape_id, q.combo_parts.is_some(), models, roles)
        };
        let same = |q: &Piece| of(p) == of(q);
        match groups.iter_mut().find(|g| same(g[0])) {
            Some(g) => g.push(p),
            None => groups.push(vec![p]),
        }
    }
    groups.retain(|g| g.len() >= least);
    groups.sort_by_key(|g| (g[0].combo_parts.is_none(), usize::MAX - g.len()));
    let names = |p: &Piece| {
        let (a, b) = (p.name1.as_ref(), p.name2.as_ref());
        [a.or(b).unwrap().clone(), b.or(a).unwrap().clone()]
    };
    let parts = |p: &Piece| -> Vec<String> {
        let ids = p.combo_parts.iter().flatten();
        let models = ids.map(|id| &catalog.pieces[id]);
        models
            .map(|p| p.name1.clone().or_else(|| p.name2.clone()).unwrap())
            .collect()
    };
    let threes = groups.iter().map(|g| Three {
        env,
        parts: [0, 1, 2].map(|i| parts(g[i % g.len()])),
        ids: [0, 1, 2].map(|i| g[i % g.len()].id),
        models: names(g[0]),
        names: [0, 1, 2].map(|i| names(g[i % g.len()])),
    });
    threes.collect()
}

impl Three {
    /// The game with the second and the third as own kinds 1 and 2 of the first, **on the same pillars as that,** as a block has that is added to the real game
    /// (`tmds_core::game_copy::beside`).
    fn added(&self) -> Option<TrackFiles> {
        let pillars = [1, 2].map(|n: usize| {
            let theirs = self.parts[n].iter().cloned();
            theirs.zip(self.parts[0].iter().cloned())
        });
        let names = [1, 2].map(|n: usize| {
            [0, 1].map(|h| {
                let own = format!("own-{n}-{}", self.models[h]);
                (self.names[n][h].clone(), own)
            })
        });
        let names = names.into_iter().flatten();
        self.renamed(names.chain(pillars.into_iter().flatten()))
    }

    /// The game with the first one replaced, as in a copy with other files for it: its pillars are what they were.
    fn replaced(&self) -> Option<TrackFiles> {
        let own = |name: &String| (name.clone(), format!("own-1-{name}"));
        self.renamed(self.models.iter().map(own))
    }

    fn renamed(&self, names: impl Iterator<Item = (String, String)>) -> Option<TrackFiles> {
        let mut all: Vec<(String, String)> = Vec::new();
        for (from, to) in names.filter(|n| !n.0.eq_ignore_ascii_case(&n.1)) {
            // One model for both heights is there once.
            match all.iter().find(|n| n.0.eq_ignore_ascii_case(&from)) {
                Some(n) if n.1.eq_ignore_ascii_case(&to) => {}
                Some(_) => return None,
                None => all.push((from, to)),
            }
        }
        files_with(self.env, &all)
    }
}

// ---- made-up blocks ----

/// A field of quarters, every corner at another height and every triangle with another surface, over all of a footprint.
fn field(size: [i32; 2], lift: i32, rng: &mut Rng) -> Shape {
    let n = 6 + rng.below(6) as i32;
    let high = rng.pick(&[0, 0x800, 0x1400, 0x3000]);
    let at = |i: i32, k: usize| (32 * size[k] * 4096 / n) * i - 16 * size[k] * 4096;
    let mut corners = Vec::new();
    for x in 0..=n {
        for z in 0..=n {
            corners.push([at(x, 0), lift + rng.range(0, high), at(z, 1)]);
        }
    }
    let mut triangles = Vec::new();
    for x in 0..n {
        for z in 0..n {
            let a = (x * (n + 1) + z) as u32;
            let (b, c, d) = (a + 1, a + n as u32 + 2, a + n as u32 + 1);
            triangles.push(([a, b, c], rng.range(0, 11) as i16));
            triangles.push(([a, c, d], rng.range(-1, 11) as i16));
        }
    }
    Shape::build(&corners, &triangles, None).unwrap().0
}

fn block(
    env: Environment,
    stands_for: u8,
    ground: Option<Shape>,
    raised: Option<Shape>,
) -> Arc<OwnBlock> {
    let part = |shape| Part {
        shape,
        ..Part::default()
    };
    Arc::new(OwnBlock {
        environment: env,
        stands_for,
        ground: part(ground),
        raised: part(raised),
    })
}

/// Blocks that stand for one of the game's: with shapes for both heights, for one, and two with the same.
fn blocks(env: Environment, id: u8, rng: &mut Rng) -> Vec<Arc<OwnBlock>> {
    let catalog = &tracks().catalog;
    let piece = &catalog.env(env).pieces[&id];
    let shape = catalog.shape(piece).unwrap();
    let size = [shape.sx().into(), shape.sz().into()];
    let [a, b, c, d] = [0, 0x1000, 0x400, 0x1000].map(|lift| field(size, lift, rng));
    let of = |g: Option<&Shape>, r: Option<&Shape>| block(env, id, g.cloned(), r.cloned());
    if piece.has_one_shape() {
        let all = [
            vec![of(Some(&a), None), of(Some(&b), None)],
            vec![of(Some(&a), None), of(Some(&a), None), of(None, None)],
        ];
        return all[rng.below(2) as usize].clone();
    }
    let all = [
        vec![of(Some(&a), Some(&b)), of(Some(&c), Some(&d))],
        vec![of(Some(&a), None), of(Some(&c), Some(&b))],
        vec![of(None, Some(&b)), of(Some(&a), None)],
        // Of one shape: one kind. And one that is only seen.
        vec![
            of(Some(&a), Some(&b)),
            of(Some(&a), Some(&b)),
            of(None, None),
        ],
        // The same on the ground: one kind where none of them stands raised.
        vec![of(Some(&a), Some(&b)), of(Some(&a), Some(&d))],
    ];
    all[rng.below(all.len() as u64) as usize].clone()
}

// ---- tracks ----

/// Many blocks close together: a start, then this many of `ids` and of any others.
///
/// `added`: in the game's catalog of [`Three::added`], where the pillars of the second and the third are others. Some of the game's other numbers have the same ones and are left out.
fn crowd(three: &Three, ids: &[u8], count: usize, added: bool, rng: &mut Rng) -> Vec<[u8; 5]> {
    let env = three.env;
    let catalog = tracks().catalog.env(env);
    let start = *catalog
        .roles
        .get(Role::Start)
        .iter()
        // Not one that is something else in the game's catalog now.
        .find(|i| catalog.pieces.contains_key(i) && !three.ids[1..].contains(i))
        .unwrap_or(&three.ids[0]);
    // Not those that are something else in the game's catalog now.
    let mut others = plain_blocks(env);
    others.retain(|p| !three.ids.contains(&p.id));
    let is_renamed = |id: &u8| {
        let part = &catalog.pieces[id];
        let mut names = [&part.name1, &part.name2].into_iter().flatten();
        names.any(|n| {
            let is_it = |p: &String| p.eq_ignore_ascii_case(n);
            three.parts[1..].iter().flatten().any(is_it) && !three.parts[0].iter().any(is_it)
        })
    };
    others.retain(|p| !(added && p.combo_parts.iter().flatten().any(is_renamed)));
    let wide = rng.range(2, 5) as u8;
    let mut out = vec![[start, 0, 3, 0, 3]];
    for _ in 0..count {
        let id = if rng.chance(8) {
            others[rng.below(others.len() as u64) as usize].id
        } else {
            rng.pick(ids)
        };
        let cell = |rng: &mut Rng| 6 + rng.below(wide.into()) as u8;
        let y = rng.pick(&[0, 0, 0, 1, 1, 2, 3, 5]);
        out.push([id, rng.range(0, 3) as u8, cell(rng), y, cell(rng)]);
    }
    out
}

fn packed(env: Environment, pieces: Vec<[u8; 5]>) -> Vec<u8> {
    let packed = custom::Packed {
        environment: env.index() as u8,
        pieces,
        ..custom::Packed::race()
    };
    packed.pack()
}

/// A track of ours with these blocks on it. `None`: something sticks out of the grid.
fn ours(env: Environment, pieces: &[[u8; 5]], wears: &Wears) -> Option<Track> {
    let track = PackedTrack::decode(&packed(env, pieces.to_vec())).unwrap();
    let table = track.table("made up", None).unwrap();
    let library = tracks();
    let exists = vfs_model_exists(vfs());
    let options = PlaceOptions::default();
    let placed = place_wearing(
        "made up",
        &table,
        &library.catalog,
        &library.code,
        options,
        &exists,
        wears,
    );
    let source = TrackSource::custom(CustomSource::PackedFile, env, false);
    Some(Track {
        source,
        path: "made up".into(),
        table,
        placement: placed.ok()?,
        start: None,
        medals: Medals::None,
    })
}

/// The game's own `raceTrackLoad` of these pieces.
fn game_loads(g: &mut TrackGame<'_>, env: Environment, pieces: Vec<[u8; 5]>) {
    g.begin(Setup {
        mode: 1,
        difficulty: tmds_oracle::tracks::CUSTOM,
        track_number: 0,
        environment: env.index() as i32,
        time_of_day: 1,
        random: 0,
    })
    .unwrap();
    g.load_custom(&packed(env, pieces)).unwrap();
}

/// The game's pieces against ours: places, pillars, variants, names of the shapes, and the grid.
fn same_pieces(
    what: &str,
    g: &TrackGame<'_>,
    p: &Placement,
    ids: impl Fn(u8, u8) -> u8,
    n: &mut Compared,
) {
    let game = g.pieces().unwrap();
    assert_eq!(game.len(), p.pieces.len(), "{what}");
    for (i, (a, b)) in game.iter().zip(&p.pieces).enumerate() {
        let at = format!("{what}: piece {i}, id {}, kind {}", b.id, b.kind);
        assert_eq!(a.id, i32::from(ids(b.id, b.kind)), "{at}");
        assert_eq!((a.position, a.matrix), (b.position, b.matrix.m), "{at}");
        assert_eq!(a.raised, b.raised, "{at}");
        assert_eq!(a.dup_index, i32::from(b.dup.index), "{at}: variant");
        let ours = b.collision_name.as_deref().map(name_id);
        assert_eq!(a.collision_name, ours, "{at}: shape");
        // Whatever numbers the parts have: which model, where, and whose mesh.
        assert_eq!(a.pillars.len(), b.pillars.len(), "{at}: pillars");
        for (x, y) in a.pillars.iter().zip(&b.pillars) {
            assert_eq!((x.position, x.matrix), (y.position, y.matrix.m), "{at}");
            // The game's in every way, below a block of one's own, too.
            assert_eq!(
                x.model.to_ascii_lowercase(),
                y.model.to_ascii_lowercase(),
                "{at}"
            );
            let ours = y.collision_name.as_deref().map(name_id);
            assert_eq!(x.collision_name, ours, "{at}: whose mesh a pillar has");
            n.pillar_parts += 1;
        }
        n.pieces += 1;
        n.dup_nonzero += usize::from(b.dup.index != 0);
    }
    assert_eq!(g.grid().unwrap(), p.grid.cells, "{what}: grid");
    n.tracks += 1;
}

/// How often a piece of an own kind that has no shape of its own at its height lies beside the game's block with the same variant. Had its shape the game's
/// name there, both would share one mesh, and one of the two would lose its ground.
fn would_share(p: &Placement) -> usize {
    let of = |i: usize| p.pieces[i].collision_name.as_deref().unwrap_or("");
    let is_near = |a: [u8; 3], b: [u8; 3]| {
        a[1] == b[1] && a[0].abs_diff(b[0]) <= 1 && a[2].abs_diff(b[2]) <= 1
    };
    let mut n = 0;
    for (i, a) in p.pieces.iter().enumerate().filter(|a| a.1.kind != 0) {
        let ShapeSource::Game(file) = p.shape_source(of(i)) else {
            continue;
        };
        let is_beside = |(j, b): (usize, &tmds_core::tracks::PlacedPiece)| {
            b.kind == 0
                && is_near(a.grid_pos, b.grid_pos)
                && a.dup.index == b.dup.index
                && collision_file(of(j)).eq_ignore_ascii_case(&file)
        };
        n += usize::from(p.pieces.iter().enumerate().any(is_beside));
    }
    n
}

/// A mesh is in one place at a time, so two pieces may share the one of their shape only as those of one number do in the game: never two kinds.
fn each_kind_has_its_meshes(what: &str, p: &Placement) {
    let mut of: HashMap<String, (u8, u8)> = HashMap::new();
    for piece in &p.pieces {
        let Some(name) = &piece.collision_name else {
            continue;
        };
        let me = (piece.id, piece.kind);
        let first = *of.entry(name.to_ascii_lowercase()).or_insert(me);
        let are_the_games = (first.1, me.1) == (0, 0);
        assert!(
            first == me || are_the_games,
            "{first:?} {me:?} {what}: (number, kind) of two pieces with the mesh {name}"
        );
    }
}

/// A block of the game replaced everywhere: every piece of its number is one kind, whatever height it stands at, and the game counts one number.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn one_replaced_number_is_one_kind() {
    let mut rng = Rng(0x0E_4B1D);
    let mut n = Compared::default();
    let mut blocks_tried = 0;
    for env in Environment::ALL {
        let special = special_ones(env);
        for (i, three) in threes(env).iter().take(3).chain(&special).enumerate() {
            let Some(files) = three.replaced() else {
                continue;
            };
            let mut g = TrackGame::open(&files).unwrap();
            blocks_tried += 1;
            let mut made = 0;
            let most = if i < 3 { 150 } else { 40 };
            while made < most {
                let count = rng.pick(&[3, 8, 20, 60, 110]);
                let pieces = crowd(three, &three.ids[..1], count, false, &mut rng);
                let one = &blocks(env, three.ids[0], &mut rng)[..1];
                let Some(track) = ours(env, &pieces, &Wears::default()) else {
                    continue;
                };
                let track = track.wearing(tracks(), vfs(), one).unwrap();
                let p = &track.placement;
                if !p.has_own_ground() || p.has_block_without_shape() {
                    // Nobody is driven on it; or a block without a shape, which stops the game.
                    made += 1;
                    continue;
                }
                assert_eq!(p.own.kinds().len(), 1);
                game_loads(&mut g, env, pieces);
                same_pieces(&format!("{env:?} {made}"), &g, p, |id, _| id, &mut n);
                made += 1;
            }
        }
    }
    eprintln!("{blocks_tried} blocks replaced: {n:?}");
    assert!(blocks_tried >= 6 && n.tracks > 600 && n.dup_nonzero > 3000 && n.pillar_parts > 500);
}

/// The numbers of Rally that have their pillars in common, `0x2d` with its rule of its own among them, and the `0x39` that this rule is about.
const SAME_PILLARS: [&[u8]; 2] = [&[0x2D, 0x38, 0x3F, 0x4C], &[0x5E, 0x5F]];
const CROSSOVER: u8 = 0x39;

/// Two pieces near each other, one of them of an own kind and the other of another number or of another kind, whose pillars have a mesh in common.
fn pairs_on_one_pillar(p: &Placement) -> Vec<(usize, usize)> {
    let names = |i: usize| -> Vec<&str> {
        let pillars = p.pieces[i].pillars.iter();
        pillars
            .filter_map(|l| l.collision_name.as_deref())
            .collect()
    };
    let mut out = Vec::new();
    for (i, a) in p.pieces.iter().enumerate().filter(|a| a.1.kind != 0) {
        let is_other = |b: &tmds_core::tracks::PlacedPiece| (b.id, b.kind) != (a.id, a.kind);
        for (j, b) in p.pieces.iter().enumerate().filter(|b| is_other(b.1)) {
            let is_near = [0, 2]
                .iter()
                .all(|k| a.grid_pos[*k].abs_diff(b.grid_pos[*k]) <= 2);
            let same = |n: &&str| names(j).iter().any(|m| m.eq_ignore_ascii_case(n));
            if is_near && names(i).iter().any(same) {
                out.push((i, j));
            }
        }
    }
    out
}

/// **A replaced block takes pillars from others, and loses some to them, as in a real copy:** in Rally some numbers have the same pillars. Here they stand close together.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn replaced_blocks_share_pillars_as_in_a_copy() {
    let env = Environment::Rally;
    let mut rng = Rng(0x9111A2);
    let mut n = Compared::default();
    let catalog = tracks().catalog.env(env);
    let (mut pairs, mut otherwise) = (0, 0);
    for group in SAME_PILLARS {
        for id in group.iter().chain([&CROSSOVER]) {
            let three = &threes_of(env, &[&catalog.pieces[id]], 1)[0];
            let files = three.replaced().unwrap_or_else(|| panic!("{id:#x}"));
            let mut g = TrackGame::open(&files).unwrap();
            let mut made = 0;
            while made < 150 {
                let start = *catalog.roles.get(Role::Start).iter().next().unwrap();
                let mut pieces = vec![[start, 0, 2, 0, 2]];
                for _ in 0..rng.pick(&[4, 8, 16]) {
                    let ids = [group, &[*id, CROSSOVER][..]].concat();
                    let cell = |rng: &mut Rng| 6 + rng.below(5) as u8;
                    let y = rng.pick(&[0, 1, 2, 3, 4, 5, 6]);
                    let (x, z) = (cell(&mut rng), cell(&mut rng));
                    pieces.push([rng.pick(&ids), rng.range(0, 3) as u8, x, y, z]);
                }
                let one = &blocks(env, *id, &mut rng)[..1];
                let Some(track) = ours(env, &pieces, &Wears::default()) else {
                    continue;
                };
                made += 1;
                let track = track.wearing(tracks(), vfs(), one).unwrap();
                let p = &track.placement;
                if !p.has_own_ground() || p.has_block_without_shape() {
                    continue;
                }
                game_loads(&mut g, env, pieces);
                same_pieces(&format!("{id:#x} {made}"), &g, p, |id, _| id, &mut n);
                pairs += pairs_on_one_pillar(p).len();
                otherwise += usize::from(
                    p.pieces
                        .iter()
                        .any(|q| q.id == 0x2D && !q.cells_over_57.is_empty()),
                );
            }
        }
    }
    eprintln!(
        "blocks with the same pillars: {n:?}; {pairs} times an own kind and another number have one pillar's mesh; {otherwise} tracks with a 0x2d over a 0x39"
    );
    assert!(n.tracks > 600 && pairs > 1000 && otherwise > 50);
}

/// The same on the game's own tracks, wherever two such blocks are near each other: one of the two is replaced. The pieces as the game loads them, and drives with
/// both of them near, onto the blocks and into their pillars.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn replaced_blocks_on_the_games_tracks_agree() {
    let env = Environment::Rally;
    let mut rng = Rng(0x29_4B1D);
    let (mut n, mut compared) = (Counts::default(), Compared::default());
    let catalog = tracks().catalog.env(env);
    let (mut pairs, mut on) = (0, std::collections::BTreeSet::new());
    let mut sources = TrackSource::with_track_table();
    sources.retain(tmds_drivable);
    for id in SAME_PILLARS.concat() {
        let three = &threes_of(env, &[&catalog.pieces[&id]], 1)[0];
        let files = three.replaced().unwrap();
        for source in &sources {
            let track = tracks()
                .load(vfs(), source, PlaceOptions::default())
                .unwrap();
            if track.placement.environment != env {
                continue;
            }
            let of = |p: &tmds_core::tracks::PlacedPiece| p.id == id && p.raised;
            if !track.placement.pieces.iter().any(of) {
                continue;
            }
            // One with a shape for each height that it has.
            let piece = &catalog.pieces[&id];
            let shape = tracks().catalog.shape(piece).unwrap();
            let size = [shape.sx().into(), shape.sz().into()];
            let [ground, raised] = [0, 0x1000].map(|lift| Some(field(size, lift, &mut rng)));
            let raised = raised.filter(|_| !piece.has_one_shape());
            let own = [block(env, id, ground, raised)];
            let worn = track.wearing(tracks(), vfs(), &own).unwrap();
            let p = &worn.placement;
            let near = pairs_on_one_pillar(p);
            let rows = worn.table.pieces.iter();
            let pieces = rows
                .map(|r| [r.id, r.rotation, r.cell[0], r.cell[1], r.cell[2]])
                .collect();
            let what = format!("{} with another {id:#x}", source.name());
            {
                // Only one of the two builds of the game's code can be open at a time.
                let mut loaded = TrackGame::open(&files).unwrap();
                game_loads(&mut loaded, env, pieces);
                same_pieces(&what, &loaded, p, |id, _| id, &mut compared);
            }
            if near.is_empty() {
                continue;
            }
            pairs += near.len();
            on.insert(source.name());
            // The same track where every kind has its pillars for itself: how often that would be another drive.
            let mut apart = worn.clone();
            for q in apart.placement.pieces.iter_mut().filter(|q| q.kind != 0) {
                for l in &mut q.pillars {
                    let (folder, name) = l
                        .collision_name
                        .as_deref()
                        .unwrap()
                        .rsplit_once('/')
                        .unwrap();
                    l.collision_name = Some(format!("{folder}/own-1-{name}"));
                }
            }
            let apart = Course::of(apart, "apart".into());
            let files = files_of(p);
            let course = Course::of(worn, what);
            let map = &course.world.track;
            let mut g = open_with(files.into_iter().collect());
            for (i, j) in near {
                for moment in 0..60 {
                    g.track(&course.game, 0).unwrap();
                    let (a, b) = if moment % 2 == 0 { (i, j) } else { (j, i) };
                    let both = [a as u8, b as u8];
                    let mut s = course.world.start(Buttons::NONE);
                    s.near = near_of(map, &both, both[1]);
                    s.car = random_car(&course, rng.pick(&both), &mut rng);
                    s.race.shown = s.car.body;
                    let r = &mut s.race;
                    (r.waiting_for_start, r.counting_down, r.started) = (false, false, true);
                    set_game(&course.world, &s, &mut g);
                    let mut t = s;
                    t.near = near_of(&apart.world.track, &both, both[1]);
                    let (mut driver, mut is_same) = (Driver::new(rng.next(), Vec::new()), true);
                    for u in 0..120 {
                        let raw = driver.next(&s);
                        if is_same {
                            let b = Buttons::from_pad(raw, t.buttons_before);
                            is_same = tmds_sim::step(&apart.world, &mut t, b, &mut ()).is_ok();
                        }
                        let taken = s.near.shapes().iter().any(|m| {
                            let [a, b] = [m.body, m.placed_as].map(|b| &map.bodies[usize::from(b)]);
                            map.pieces[usize::from(a.piece)].id
                                != map.pieces[usize::from(b.piece)].id
                        });
                        match step_both(&course, &mut s, raw, &mut g, &mut ()) {
                            Ok(true) => {}
                            Ok(false) => break,
                            Err(e) => panic!(
                                "{}, pieces {i} and {j}, moment {moment}, update {u}: {e}",
                                course.name
                            ),
                        }
                        n.add("updates");
                        if taken {
                            n.add("updates with a pillar that is where another block's is");
                        }
                        is_same &= s.car == t.car;
                    }
                    n.add("moments");
                    if !is_same {
                        n.add("moments that come out otherwise with pillars of one's own");
                    }
                }
            }
        }
    }
    n.print(&format!(
        "replaced blocks on the game's tracks: {compared:?}, {pairs} pairs on {on:?}"
    ));
    // 29 pairs, each with one of the two replaced and then the other.
    assert_eq!((pairs, on.len()), (58, 10));
    n.at_least(&[
        ("updates", 300_000),
        (
            "updates with a pillar that is where another block's is",
            100_000,
        ),
        (
            "moments that come out otherwise with pillars of one's own",
            20,
        ),
    ]);
}

/// What can wear own blocks so far.
fn tmds_drivable(s: &TrackSource) -> bool {
    use tmds_core::tracks::TrackKind;
    matches!(s.kind, TrackKind::Race | TrackKind::Platform)
}

/// The bytes of its layout, read again and placed with the same blocks, give the same track. With the game's blocks alone it is the plain one, and without the
/// blocks it is refused.
fn known_by_its_layout(track: &Track, blocks: &[Arc<OwnBlock>]) {
    let layout = TrackLayout::of(track);
    let read = TrackLayout::parse(layout.bytes());
    assert_eq!(read.as_ref(), Some(&layout));
    let kinds = track.placement.own.kinds();
    let sums: Vec<_> = kinds.iter().map(|k| k.sums()).collect();
    assert_eq!(layout.own_kinds(), sums);
    let options = PlaceOptions::default();
    let load = |l: &TrackLayout, blocks| {
        CustomTrack::load_layout(tracks(), vfs(), l, false, options, blocks)
    };
    let again = load(&layout, blocks).unwrap().track;
    let of = |t: &Track| -> Vec<_> {
        let pieces = t.placement.pieces.iter();
        pieces
            .map(|p| (p.kind, p.collision_name.clone(), p.dup.index, p.matrix))
            .collect()
    };
    assert!(of(&again) == of(track) && again.placement.own.kinds() == kinds);
    assert_eq!(
        TrackLayout::of(&load(&layout.plain(), &[]).unwrap().track),
        layout.plain()
    );
    if !kinds.is_empty() {
        let missing = CustomError::MissingBlock(kinds[0].stands_for);
        assert_eq!(load(&layout, &[]).unwrap_err(), missing);
    }
}

/// The hill beside the straight, and two hills beside each other: two kinds, and two numbers in the game to which they were added.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn two_numbers_are_two_kinds() {
    let mut rng = Rng(0x2_04B1D);
    let mut n = Compared::default();
    let (mut blocks_tried, mut by_kinds, mut otherwise, mut share) = (0, [0; 3], 0, 0);
    let mut on_one_pillar = 0;
    for env in Environment::ALL {
        let special = threes_of(env, &special_blocks(env), 3);
        for three in threes(env).iter().take(3).chain(&special) {
            let Some(files) = three.added() else {
                continue;
            };
            let mut g = TrackGame::open(&files).unwrap();
            blocks_tried += 1;
            let mut made = 0;
            while made < 200 {
                let count = rng.pick(&[3, 8, 20, 60, 110]);
                let mut pieces = crowd(three, &three.ids[..1], count, true, &mut rng);
                let all = blocks(env, three.ids[0], &mut rng);
                let mut wear = |p: &[u8; 5]| {
                    let block = rng.below(all.len() as u64 + 1) as usize;
                    (p[0] == three.ids[0] && block < all.len()).then_some(block)
                };
                let of = pieces.iter().map(&mut wear).collect();
                let wears = Wears::new(all.clone(), of);
                let Some(track) = ours(env, &pieces, &wears) else {
                    continue;
                };
                made += 1;
                let p = &track.placement;
                by_kinds[p.own.kinds().len()] += 1;
                if p.has_block_without_shape() {
                    continue;
                }
                share += would_share(p);
                on_one_pillar += pairs_on_one_pillar(p).len();
                each_kind_has_its_meshes(&format!("{env:?} {made}"), p);
                known_by_its_layout(&track, &all);
                // Nothing but the number of a kind goes over to the game.
                for piece in &p.pieces {
                    if piece.kind != 0 {
                        pieces[piece.file_index][0] = three.ids[usize::from(piece.kind)];
                    }
                }
                let ids = |id, kind: u8| {
                    if kind == 0 {
                        id
                    } else {
                        three.ids[usize::from(kind)]
                    }
                };
                game_loads(&mut g, env, pieces.clone());
                same_pieces(&format!("{env:?} {made}"), &g, p, ids, &mut n);
                // Counting by the number of the game's block alone would often give other variants.
                for piece in &p.pieces {
                    if piece.kind != 0 {
                        pieces[piece.file_index][0] = three.ids[0];
                    }
                }
                let plain = ours(env, &pieces, &Wears::default())
                    .expect("as before")
                    .placement;
                let variants =
                    |p: &Placement| -> Vec<u8> { p.pieces.iter().map(|p| p.dup.index).collect() };
                otherwise += usize::from(variants(&plain) != variants(p));
            }
        }
    }
    eprintln!(
        "{blocks_tried} blocks with others beside them: {n:?}; tracks with 0, 1, 2 own kinds: {by_kinds:?}"
    );
    eprintln!(
        "counted by the number alone {otherwise} tracks come out otherwise; {share} times a mesh would be shared by the game's name; {on_one_pillar} times two kinds have one pillar's mesh"
    );
    assert!(blocks_tried >= 6 && n.tracks > 800 && by_kinds[1] > 200 && by_kinds[2] > 300);
    assert!(otherwise > 100 && share > 20 && n.pillar_parts > 500 && on_one_pillar > 500);
}

/// Own shapes under the start and under checkpoints: where the car is put at first, and where it is put back to. **Both are a drop onto the shape,** which the
/// game's own code does here, and the drives go on from there.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn starts_and_checkpoints_on_own_shapes_agree() {
    let mut rng = Rng(0x57_4B1D);
    let mut n = Counts::default();
    let mut blocks_tried = std::collections::BTreeSet::new();
    for env in Environment::ALL {
        let catalog = tracks().catalog.env(env);
        let of = |roles: &[Role]| -> Vec<&'static Piece> {
            let is_it = |p: &&Piece| roles.iter().any(|r| catalog.roles.get(*r).contains(&p.id));
            all_blocks(env).into_iter().filter(is_it).collect()
        };
        let (starts, checkpoints) = (of(&[Role::Start, Role::Multilap]), of(&[Role::Checkpoint]));
        let mut made = 0;
        while made < 120 {
            let start = starts[made % starts.len()];
            // Each twice, so that some of them share a mesh, and one is beside the start.
            let two = [0, 1].map(|_| checkpoints[rng.below(checkpoints.len() as u64) as usize]);
            let height = |rng: &mut Rng| rng.pick(&[0, 0, 1, 2, 4]);
            let mut pieces = vec![[start.id, rng.range(0, 3) as u8, 8, height(&mut rng), 8]];
            for (i, p) in two.iter().chain(&two).enumerate() {
                let [x, z] = [[8, 11], [11, 8], [12, 12], [5, 8]][i];
                pieces.push([p.id, rng.range(0, 3) as u8, x, height(&mut rng), z]);
            }
            let mut all = Vec::new();
            for p in [start, two[0], two[1]] {
                all.extend(blocks(env, p.id, &mut rng));
            }
            let mut wear = |p: &[u8; 5]| {
                let fit: Vec<usize> = (0..all.len())
                    .filter(|i| all[*i].stands_for == p[0])
                    .collect();
                (!rng.chance(6)).then(|| rng.pick(&fit))
            };
            let of = pieces.iter().map(&mut wear).collect();
            let Some(mut track) = ours(env, &pieces, &Wears::new(all.clone(), of)) else {
                continue;
            };
            made += 1;
            if track.placement.has_block_without_shape() {
                continue;
            }
            let p = &track.placement;
            let mesh = |name: &str| match p.shape_source(name) {
                ShapeSource::Own(shape) => shape.mesh().clone(),
                ShapeSource::Game(path) => tmds_core::hzc::Hzc::parse(&read(&path)).unwrap(),
            };
            let from = tracks()
                .start(p, &|b| Ok(mesh(&b.collision_name)))
                .unwrap()
                .unwrap();
            let is_on_own = |i: usize| {
                let name = p.pieces[i].collision_name.as_deref().unwrap();
                matches!(p.shape_source(name), ShapeSource::Own(_))
            };
            let hit = from.drop.hit.map(|h| h.surface);
            let on_mesh = matches!(
                hit,
                Some(tmds_core::tracks::DropSurface::Mesh { body: 0, .. })
            );
            if is_on_own(p.start.unwrap()) {
                n.add(if on_mesh {
                    "starts on an own shape"
                } else {
                    "starts over an own shape that the drop misses"
                });
                blocks_tried.insert((env.index(), start.id));
            }
            let own: Vec<bool> = (0..p.pieces.len()).map(is_on_own).collect();
            let files = files_of(p);
            track.start = Some(from.clone());
            let map = TrackMap::load(vfs(), tracks(), &track).unwrap_or_else(|e| panic!("{e}"));
            let course = Course::made(track, format!("{} with own starts {made}", env.name()), map);
            let map = &course.world.track;
            let first = map.pieces[usize::from(map.start)].respawn.unwrap();
            assert_eq!(first, Frame::from(from.matrix), "{}", course.name);
            let mut g = open_with(files.into_iter().collect());

            g.track(&course.game, 0).unwrap();
            let start = course.world.start(Buttons::NONE);
            let mut s = start;
            same_state(&course.world, &s, &mut g)
                .unwrap_or_else(|e| panic!("{}: {e}", course.name));
            drive(&course, &mut s, 700, &mut g, &mut rng, &mut n);
            for piece in 0..map.pieces.len() as u8 {
                if map.pieces[usize::from(piece)].respawn.is_none() {
                    continue;
                }
                g.track(&course.game, 0).unwrap();
                let mut s = start;
                let r = &mut s.race;
                (r.waiting_for_start, r.counting_down, r.started) = (false, false, true);
                if piece != map.start {
                    (r.respawn_piece, r.last_checkpoint_piece) = (piece, piece);
                    r.checkpoints_passed = 1;
                }
                s.near = near_of(map, &[piece], NO_PIECE);
                set_game(&course.world, &s, &mut g);
                let done = step_both(&course, &mut s, Buttons::RESPAWN, &mut g, &mut ());
                assert_eq!(done, Ok(true), "{}: back to piece {piece}", course.name);
                drive(&course, &mut s, 250, &mut g, &mut rng, &mut n);
                if own[usize::from(piece)] {
                    n.add("put back onto an own shape");
                    blocks_tried.insert((env.index(), map.pieces[usize::from(piece)].id));
                }
            }
        }
    }
    n.print("own shapes under starts and checkpoints:");
    eprintln!("  blocks: {}", blocks_tried.len());
    n.at_least(&[
        ("starts on an own shape", 150),
        ("put back onto an own shape", 500),
        ("updates on an own kind", 100_000),
    ]);
    assert!(blocks_tried.len() >= 25);
}

/// The files of all shapes of a track, under the names that the game asks for.
fn files_of(p: &Placement) -> HashMap<String, Vec<u8>> {
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    for piece in &p.pieces {
        let names = piece.pillars.iter().map(|l| &l.collision_name);
        for name in names.chain([&piece.collision_name]).flatten() {
            let bytes = match p.shape_source(name) {
                ShapeSource::Own(shape) => shape.bytes().to_vec(),
                ShapeSource::Game(path) => read(&path),
            };
            files.insert(collision_file(name).to_ascii_lowercase(), bytes);
        }
    }
    files
}

/// Drives over such tracks, the game's own race code against the simulation, in every number of every update.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn drives_over_own_kinds_agree() {
    let mut rng = Rng(0xD1_4B1D);
    let mut n = Counts::default();
    let mut made = 0;
    while made < 300 {
        let env = Environment::ALL[made % 3];
        let all = threes(env);
        let three = &all[rng.below(all.len().min(4) as u64) as usize];
        let count = rng.pick(&[8, 20, 40]);
        let pieces = crowd(three, &three.ids[..1], count, false, &mut rng);
        let of_mine = blocks(env, three.ids[0], &mut rng);
        let mut wear = |p: &[u8; 5]| {
            let block = rng.below(of_mine.len() as u64 + 1) as usize;
            (p[0] == three.ids[0] && block < of_mine.len()).then_some(block)
        };
        let of = pieces.iter().map(&mut wear).collect();
        let Some(track) = ours(env, &pieces, &Wears::new(of_mine.clone(), of)) else {
            continue;
        };
        let p = &track.placement;
        if p.has_block_without_shape() || !p.has_own_ground() {
            continue;
        }
        let files = files_of(p);
        let map = TrackMap::load(vfs(), tracks(), &track);
        let map = map.unwrap_or_else(|e| panic!("track {made}: {e}"));
        let own: Vec<u8> = (0..p.pieces.len())
            .filter(|i| p.pieces[*i].kind != 0)
            .map(|i| i as u8)
            .collect();
        let kinds = p.own.kinds().len();
        let course = Course::made(track, format!("track {made} of {}", env.name()), map);
        let mut g = open_with(files.into_iter().collect());
        made += 1;
        n.add(format!("tracks with {kinds} own kinds"));

        g.track(&course.game, 0).unwrap();
        let mut s = course.world.start(Buttons::NONE);
        same_state(&course.world, &s, &mut g).unwrap_or_else(|e| panic!("{}: {e}", course.name));
        drive(&course, &mut s, 1500, &mut g, &mut rng, &mut n);
        for _ in 0..40 {
            g.track(&course.game, 0).unwrap();
            let piece = rng.pick(&own);
            let mut s = course.world.start(Buttons::NONE);
            let current = if rng.chance(2) { piece } else { NO_PIECE };
            s.near = near_of(&course.world.track, &[piece], current);
            s.car = random_car(&course, piece, &mut rng);
            s.race.shown = s.car.body;
            let r = &mut s.race;
            (r.waiting_for_start, r.counting_down, r.started) = (false, false, true);
            set_game(&course.world, &s, &mut g);
            drive(&course, &mut s, 150, &mut g, &mut rng, &mut n);
            n.add("moments");
        }
    }
    n.print("drives over own kinds:");
    n.at_least(&[
        ("updates", 1_500_000),
        ("updates on an own kind", 300_000),
        ("updates on two kinds or on one and the game's", 5000),
        (
            "updates with a pillar that is where another kind's is",
            10_000,
        ),
        ("tracks with 2 own kinds", 100),
    ]);
}

fn drive(
    course: &Course,
    s: &mut tmds_sim::State,
    updates: usize,
    g: &mut tmds_oracle::sim::SimGame<'_>,
    rng: &mut Rng,
    n: &mut Counts,
) {
    let mut driver = Driver::new(rng.next(), Vec::new());
    driver.respawn_one_in = 200;
    let placed = &course.track.placement.pieces;
    for u in 0..updates {
        let raw = driver.next(s);
        let mut on = On {
            map: &course.world.track,
            pieces: Vec::new(),
        };
        // A pillar's mesh that lies where a block of the same number but of another kind has it.
        let map = &course.world.track;
        let of = |b: u16| {
            let piece = &placed[usize::from(map.bodies[usize::from(b)].piece)];
            (piece.id, piece.kind)
        };
        let is_taken = s.near.shapes().iter().any(|m| {
            let (a, b) = (of(m.body), of(m.placed_as));
            a.0 == b.0 && a.1 != b.1
        });
        if is_taken {
            n.add("updates with a pillar that is where another kind's is");
        }
        match step_both(course, s, raw, g, &mut on) {
            Ok(true) => {}
            Ok(false) => {
                n.add("ends");
                return;
            }
            Err(e) => panic!("{}, update {u}: {e}", course.name),
        }
        n.add("updates");
        let mut kinds: Vec<(u8, u8)> = on
            .pieces
            .iter()
            .map(|p| (placed[*p].id, placed[*p].kind))
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        if kinds.iter().any(|k| k.1 != 0) {
            n.add("updates on an own kind");
            if kinds.len() > 1 {
                n.add("updates on two kinds or on one and the game's");
            }
        }
    }
}

/// The pieces whose own shapes were hit in an update, by a wheel or the body.
struct On<'a> {
    map: &'a TrackMap,
    pieces: Vec<usize>,
}

impl tmds_sim::Trace for On<'_> {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &tmds_sim::Detail<'_>) {
        use tmds_sim::{Detail, Target};
        let hit = match d {
            Detail::Corner(c) => &c.hit,
            Detail::Hit {
                hit, used: true, ..
            } => hit,
            _ => return,
        };
        if let Target::Mesh { body, .. } = hit.target {
            let body = &self.map.bodies[usize::from(body)];
            if body.pillar.is_none() {
                self.pieces.push(body.piece.into());
            }
        }
    }
}
