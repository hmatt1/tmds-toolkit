//! *What fits here* against where cars really go: every place at which the 270 medal ghosts cross from one block into the next
//! (`docs/studio/track-builder.md` 3, whose two tables these tests print). Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test --release -p tmds-core --test fit_corpus -- --include-ignored --nocapture`. Without `TMDS_ROM` they fail.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use tmds_core::build::{Block, Fits, Layout, Rules};
use tmds_core::ghosts::{MedalGhost, load_ghost};
use tmds_core::hzc::Hzc;
use tmds_core::pieces::{Environment, PieceList, collision_file};
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, PlacedPiece, Track, TrackError, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;

const SIDES: [[i32; 2]; 4] = [[0, 1], [1, 0], [0, -1], [-1, 0]];

/// A car goes out of a block at a side of one of its columns, into the next one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Link {
    track: usize,
    from: [u8; 5],
    column: [u8; 2],
    side: u8,
    to: [u8; 5],
}

fn row(p: &PlacedPiece) -> [u8; 5] {
    [p.id, p.cell[0], p.cell[1], p.cell[2], p.rotation]
}

fn block([id, x, y, z, turn]: [u8; 5]) -> Block {
    Block {
        id,
        cell: [x, y, z],
        turn,
        own: None,
    }
}

struct Game {
    library: TrackLibrary,
    tracks: Vec<Track>,
    layouts: Vec<Layout>,
    links: BTreeSet<Link>,
    meshes: HashMap<String, Arc<Hzc>>,
}

/// The heights of a block's ground at a point, in u.
fn ground(mesh: &Hzc, p: &PlacedPiece, x: f32, z: f32) -> Vec<f32> {
    let f = |v: i32| v as f32 / 4096.0;
    let m = p.matrix.m.map(|r| r.map(f));
    let at = |i: u16| -> [f32; 3] {
        let v = mesh.vertices[usize::from(i)].map(f);
        std::array::from_fn(|k| v[0] * m[0][k] + v[1] * m[1][k] + v[2] * m[2][k] + m[3][k])
    };
    let mut out = Vec::new();
    for t in &mesh.triangles {
        let [a, b, c] = t.map(at);
        let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
        if d.abs() < 1e-6 {
            continue;
        }
        let p = ((b[2] - c[2]) * (x - c[0]) + (c[0] - b[0]) * (z - c[2])) / d;
        let q = ((c[2] - a[2]) * (x - c[0]) + (a[0] - c[0]) * (z - c[2])) / d;
        if p >= -1e-4 && q >= -1e-4 && p + q <= 1.0 + 1e-4 {
            out.push(p * a[1] + q * b[1] + (1.0 - p - q) * c[1]);
        }
    }
    out
}

fn links_of(
    n: usize,
    track: &Track,
    meshes: &HashMap<String, Arc<Hzc>>,
    vfs: &Vfs<'_>,
    out: &mut BTreeSet<Link>,
) {
    let pieces = &track.placement.pieces;
    let ghosts = MedalGhost::all()
        .into_iter()
        .filter(|g| g.source == track.source);
    for g in ghosts {
        let ghost = load_ghost(vfs, &g).expect("a medal ghost");
        let mut last: Option<(usize, [i32; 2], usize)> = None;
        for (i, r) in ghost.records().iter().enumerate() {
            let p = r.position().map(|v| v as f32 / 4096.0);
            let column = [p[0], p[2]].map(|v| (v / 32.0).round() as i32);
            let under = |k: usize| {
                let in_it = |c: &[u8; 3]| [i32::from(c[0]), i32::from(c[2])] == column;
                if !pieces[k].footprint_cells.iter().any(in_it) {
                    return None;
                }
                let mesh = &meshes[&collision_file(&pieces[k].model).to_ascii_lowercase()];
                let away = ground(mesh, &pieces[k], p[0], p[2]).into_iter();
                let away = away.map(|y| (p[1] - y).abs()).filter(|d| *d < 1.4);
                away.min_by(f32::total_cmp)
            };
            let best = (0..pieces.len()).filter_map(|k| Some((k, under(k)?)));
            let Some((k, _)) = best.min_by(|a, b| a.1.total_cmp(&b.1)) else {
                continue;
            };
            if let Some((from, was, at)) = last
                && from != k
                && i - at <= 3
                && let Some(side) = SIDES
                    .iter()
                    .position(|d| [was[0] + d[0], was[1] + d[1]] == column)
            {
                out.insert(Link {
                    track: n,
                    from: row(&pieces[from]),
                    column: was.map(|v| v as u8),
                    side: side as u8,
                    to: row(&pieces[k]),
                });
            }
            last = Some((k, column, i));
        }
    }
}

fn game() -> &'static Game {
    static G: OnceLock<Game> = OnceLock::new();
    G.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM").filter(|p| !p.is_empty());
        let path = path.expect("TMDS_ROM is not set: see docs/development.md");
        let bytes = std::fs::read(path).expect("the ROM can be read");
        let rom = Rom::open(&bytes).expect("the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let library = TrackLibrary::from_rom(&rom, &vfs).expect("library");
        let mut meshes = HashMap::new();
        for env in Environment::ALL {
            let offered = library.catalog.env(env).pieces.values();
            for p in offered.filter(|p| p.list == PieceList::TopFolder) {
                for m in p.models(env) {
                    let path = collision_file(&m).to_ascii_lowercase();
                    if let Ok(b) = vfs.read_path(&path) {
                        meshes.insert(path, Arc::new(Hzc::parse(&b).expect("a mesh")));
                    }
                }
            }
        }
        let load = |s: &TrackSource| library.load(&vfs, s, PlaceOptions::default());
        let tracks: Vec<Track> = TrackSource::with_track_table()
            .iter()
            .map(|s| load(s).expect("a track"))
            .collect();
        let layout = |t: &Track| {
            let all: Vec<Block> = t.placement.pieces.iter().map(|p| block(row(p))).collect();
            Layout::from_blocks(t.placement.environment, &all).expect("126 at most")
        };
        let layouts = tracks.iter().map(layout).collect();
        let mut links = BTreeSet::new();
        for (n, t) in tracks.iter().enumerate() {
            if t.source.ghost_paths().is_some() {
                links_of(n, t, &meshes, &vfs, &mut links);
            }
        }
        Game {
            library,
            tracks,
            layouts,
            links,
            meshes,
        }
    })
}

fn fits(env: Environment) -> Fits {
    let g = game();
    let mesh = |path: &str| {
        let found = g.meshes.get(&path.to_ascii_lowercase());
        found.cloned().ok_or_else(|| TrackError::Math(path.into()))
    };
    Fits::new(&g.library.catalog, &g.library.code, env, &mesh).unwrap_or_else(|e| panic!("{e}"))
}

/// In percent, how often the real next block is offered, and how often it is among the first 5, 8 and 12. Each track is judged by what
/// was learned from the others.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_really_comes_next_is_offered() {
    let g = game();
    let rules = Rules::new(&g.library.catalog);
    for env in Environment::ALL {
        let began = Instant::now();
        let mut known = fits(env);
        let cut = began.elapsed();
        let began = Instant::now();
        known.learn(&g.layouts, &rules);
        let learned = began.elapsed();
        let mut took = std::time::Duration::ZERO;
        let (mut total, mut no_end, mut offered) = (0, BTreeMap::new(), 0);
        let mut pairs: BTreeSet<(usize, u8, bool, u8)> = BTreeSet::new();
        let mut first = [0usize; 3];
        let mut many = Vec::new();
        let mut others: Option<(usize, Fits)> = None;
        for l in &g.links {
            if g.tracks[l.track].placement.environment != env {
                continue;
            }
            total += 1;
            let mut alone = Layout::new(env);
            alone.put(block(l.from));
            let ends = known.ends(&alone, &rules);
            let is_it =
                |e: &&tmds_core::build::End| ([e.cell[0], e.cell[2]], e.side) == (l.column, l.side);
            let Some(end) = ends.iter().find(is_it) else {
                let name = g.library.catalog.env(env).pieces[&l.from[0]]
                    .tp_name
                    .clone();
                *no_end.entry(name.unwrap_or_default()).or_insert(0) += 1;
                continue;
            };
            if others.as_ref().is_none_or(|(n, _)| *n != l.track) {
                let mut f = known.clone();
                let rest = g.layouts.iter().enumerate();
                f.learn(rest.filter(|(n, _)| *n != l.track).map(|(_, l)| l), &rules);
                others = Some((l.track, f));
            }
            let Some((_, f)) = &others else { continue };
            let began = Instant::now();
            let all = f.offers(&alone, end, &rules);
            took += began.elapsed();
            many.push(all.len());
            let place = all.iter().position(|o| o.id == l.to[0]);
            let is_right = place.is_some_and(|i| all[i].ways.contains(&block(l.to)));
            offered += usize::from(is_right);
            if pairs.insert((l.track, l.from[0], l.from[2] > 0, l.to[0])) {
                for (n, most) in first.iter_mut().zip([5, 8, 12]) {
                    *n += usize::from(place.is_some_and(|p| p < most));
                }
            }
        }
        many.sort_unstable();
        // A little below what it was when this was written.
        let [at_least, of_first_8] = match env {
            Environment::Stadium => [96, 58],
            Environment::Desert => [94, 72],
            Environment::Rally => [99, 63],
        };
        let missing: usize = no_end.values().sum();
        let share = first.map(|n| n * 100 / pairs.len());
        println!(
            "{}: offered {offered} of {total}, no end {missing} {no_end:?}; {} at the middle end; first 5, 8, 12: {share:?} % of {}; cut in {cut:?}, \
             learned in {learned:?}, {:?} for one end",
            env.name(),
            many[many.len() / 2],
            pairs.len(),
            took / many.len() as u32
        );
        assert!(total > 800, "{total}");
        assert!(offered * 100 >= at_least * total, "{offered} of {total}");
        assert!(share[1] >= of_first_8, "{share:?}");
    }
}

/// How many ends each kind of block has: a straight has two, a junction three, a crossing four.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_road_ends_where_one_would_say() {
    let g = game();
    let rules = Rules::new(&g.library.catalog);
    for env in Environment::ALL {
        let mut f = fits(env);
        f.learn(&g.layouts, &rules);
        let mut by_count: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for p in g.library.catalog.env(env).pieces_in_walk_order() {
            if p.list != PieceList::TopFolder {
                continue;
            }
            for y in [0, 3] {
                let mut l = Layout::new(env);
                let b = Block {
                    id: p.id,
                    cell: [10, y, 8],
                    turn: 0,
                    own: None,
                };
                if rules.can_stand(env, b).is_err() {
                    continue;
                }
                l.put(b);
                let n = f.ends(&l, &rules).len();
                let name = p.tp_name.as_deref().unwrap_or("").trim_start_matches("TP_");
                let up = if y > 0 { "^" } else { "" };
                by_count.entry(n).or_default().push(format!("{name}{up}"));
            }
        }
        for (n, names) in &by_count {
            println!("{} with {n}: {}", env.name(), names.join(" "));
        }
        // By the names in the game's files, on the ground and raised (^).
        let known = |words: &[&str]| -> BTreeSet<usize> {
            let is_it = |name: &&String| words.contains(&name.trim_end_matches('^'));
            let with = by_count
                .iter()
                .filter(|(_, names)| names.iter().any(|n| is_it(&n)));
            with.map(|(n, _)| *n).collect()
        };
        let of = |n: usize| BTreeSet::from([n]);
        assert_eq!(
            known(&["StandardGameplayLineStart", "StandardGameplayLineFinish"]),
            of(1)
        );
        let two = [
            "StandardBasicStraight",
            "StandardBasicCorner",
            "StandardGameplayLineMultilap",
        ];
        assert_eq!(known(&two), of(2));
        assert_eq!(known(&["StandardGameplayCheckpointRoad"]), of(2));
        assert_eq!(known(&["StandardBasicT"]), of(3));
        assert_eq!(known(&["StandardBasicX"]), of(4));
        // What nobody drives on has none.
        let beside = [
            "SpecialTrees1",
            "SpecialHouse1",
            "SpecialMetalSculpture1",
            "SpecialNatureCactii",
        ];
        assert!(known(&beside).iter().all(|n| *n == 0));
    }
}
