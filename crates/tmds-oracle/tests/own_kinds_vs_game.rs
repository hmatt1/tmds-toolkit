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
use tmds_sim::{Buttons, NO_PIECE, TrackMap};

// ---- the game with other blocks ----

/// The game's files with other names in the catalog of an environment, `(from, to)` each. `None` if a name is not there just once.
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

/// A block and two others with the same footprint, with or without pillars. None has a role.
struct Three {
    env: Environment,
    ids: [u8; 3],
    /// Ground and raised model of the first.
    models: [String; 2],
    names: [[String; 2]; 3],
    /// The models of the four pillar parts, in Rally: each block has parts of its own there.
    parts: [Vec<String>; 3],
}

fn plain_blocks(env: Environment) -> Vec<&'static Piece> {
    let catalog = tracks().catalog.env(env);
    let is_plain = |p: &&Piece| {
        p.list == PieceList::TopFolder
            && catalog.roles_of(p.id).is_empty()
            && !p.has_one_shape()
            // Rally's two with rules of their own.
            && !(env == Environment::Rally && matches!(p.id, 0x39 | 0x2D))
    };
    catalog.pieces.values().filter(is_plain).collect()
}

/// Some such threes of an environment, those with pillars first.
fn threes(env: Environment) -> Vec<Three> {
    let mut groups: Vec<Vec<&Piece>> = Vec::new();
    for p in plain_blocks(env) {
        // Nothing else of a block without a role matters for where it stands.
        let same = |q: &Piece| {
            (p.shape_id, p.combo_parts.is_some()) == (q.shape_id, q.combo_parts.is_some())
        };
        match groups.iter_mut().find(|g| same(g[0])) {
            Some(g) => g.push(p),
            None => groups.push(vec![p]),
        }
    }
    groups.retain(|g| g.len() >= 3);
    groups.sort_by_key(|g| (g[0].combo_parts.is_none(), usize::MAX - g.len()));
    let with_pillars = groups.iter().filter(|g| g[0].combo_parts.is_some()).count();
    assert!(
        !groups.is_empty() && (env != Environment::Rally || with_pillars > 0),
        "{env:?}"
    );
    let names = |p: &Piece| [p.name1.clone().unwrap(), p.name2.clone().unwrap()];
    let catalog = tracks().catalog.env(env);
    let parts = |p: &Piece| -> Vec<String> {
        let ids = p.combo_parts.iter().flatten();
        let models = ids.map(|id| &catalog.pieces[id]);
        models
            .map(|p| p.name1.clone().or_else(|| p.name2.clone()).unwrap())
            .collect()
    };
    let threes = groups.iter().map(|g| Three {
        env,
        parts: [parts(g[0]), parts(g[1]), parts(g[2])],
        ids: [g[0].id, g[1].id, g[2].id],
        models: names(g[0]),
        names: [names(g[0]), names(g[1]), names(g[2])],
    });
    threes.collect()
}

impl Three {
    /// The game with the second and the third as own kinds 1 and 2 of the first, on the first one's pillars.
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
        let names = names
            .into_iter()
            .flatten()
            .chain(pillars.into_iter().flatten());
        files_with(self.env, &names.collect::<Vec<_>>())
    }

    /// The game with the first one replaced.
    fn replaced(&self) -> Option<TrackFiles> {
        let names = [0, 1].map(|h| (self.models[h].clone(), format!("own-1-{}", self.models[h])));
        files_with(self.env, &names)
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
    let shape = catalog.shape(&catalog.env(env).pieces[&id]).unwrap();
    let size = [shape.sx().into(), shape.sz().into()];
    let [a, b, c, d] = [0, 0x1000, 0x400, 0x1000].map(|lift| field(size, lift, rng));
    let of = |g: Option<&Shape>, r: Option<&Shape>| block(env, id, g.cloned(), r.cloned());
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
fn crowd(three: &Three, ids: &[u8], count: usize, rng: &mut Rng) -> Vec<[u8; 5]> {
    let env = three.env;
    let catalog = tracks().catalog.env(env);
    let start = *catalog
        .roles
        .get(Role::Start)
        .iter()
        .find(|i| catalog.pieces.contains_key(i))
        .unwrap();
    // Not those that are something else in the game's catalog now.
    let mut others = plain_blocks(env);
    others.retain(|p| !three.ids.contains(&p.id));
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
            assert_eq!(
                x.model.to_ascii_lowercase(),
                y.model.to_ascii_lowercase(),
                "{at}"
            );
            let ours = y.collision_name.as_deref().map(name_id);
            assert_eq!(x.collision_name, ours, "{at}: a pillar's shape");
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

/// A block of the game replaced everywhere: every piece of its number is one kind, whatever height it stands at, and the game counts one number.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn one_replaced_number_is_one_kind() {
    let mut rng = Rng(0x0E_4B1D);
    let mut n = Compared::default();
    let mut blocks_tried = 0;
    for env in Environment::ALL {
        for three in threes(env).iter().take(3) {
            let Some(files) = three.replaced() else {
                continue;
            };
            let mut g = TrackGame::open(&files).unwrap();
            blocks_tried += 1;
            let mut made = 0;
            while made < 150 {
                let count = rng.pick(&[3, 8, 20, 60, 110]);
                let pieces = crowd(three, &three.ids[..1], count, &mut rng);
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
    for env in Environment::ALL {
        for three in threes(env).iter().take(3) {
            let Some(files) = three.added() else {
                continue;
            };
            let mut g = TrackGame::open(&files).unwrap();
            blocks_tried += 1;
            let mut made = 0;
            while made < 200 {
                let count = rng.pick(&[3, 8, 20, 60, 110]);
                let mut pieces = crowd(three, &three.ids[..1], count, &mut rng);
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
        "counted by the number alone {otherwise} tracks come out otherwise; {share} times a mesh would be shared by the game's name"
    );
    assert!(blocks_tried >= 6 && n.tracks > 800 && by_kinds[1] > 200 && by_kinds[2] > 300);
    assert!(otherwise > 100 && share > 20 && n.pillar_parts > 500);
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
        let pieces = crowd(three, &three.ids[..1], count, &mut rng);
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
        // The files of all shapes, under the names that the game asks for.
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
