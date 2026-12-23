//! L2 for M4: tmds-core's `tracks` against the game's own track code host-built from the decompilation
//! (`tmds_oracle::tracks`), over every `Track` table of the ROM and over generated tables.
//!
//! The game's side reads the ROM's scripts through the game's Lua, its catalog through `loadLayout`/`loadPieceData`, its
//! collision meshes through `CollisionMesh::load`, and the ROM's sine table; tmds-core parses the same files on its own (both
//! get their bytes through tmds-core's `Rom` and `Vfs`).
//! What is compared, and what is not run, is listed in `docs/oracle.md`, "M4".
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

use common::rom_bytes;
use tmds_core::hzc::Hzc;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{
    self, Difficulty, DropSurface, Grid, HudTime, Medals, Mtx43, Pillar, PlaceOptions, PlacedPiece,
    Placement, Scene, Sky, TimeOfDay, Track, TrackError, TrackKind, TrackLibrary, TrackSource,
    TrackTable, TriggerKind,
};
use tmds_core::vfs::Vfs;
use tmds_oracle::tracks::{
    DivMode, GamePiece, GameSurface, Setup, TrackFiles, TrackGame, divider_unit,
    game_custom_medal_times, game_hud_digits, game_race_medal, sqrt_unit,
};
use tmds_oracle::{OracleError, game_code_built};

type Files = Vec<(String, Option<Vec<u8>>)>;

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    ROM.get_or_init(|| {
        Rom::open(BYTES.get_or_init(rom_bytes)).unwrap_or_else(|e| panic!("ROM: {e}"))
    })
}

fn vfs() -> Vfs<'static> {
    Vfs::from_rom(rom()).unwrap_or_else(|e| panic!("VFS: {e}"))
}

fn library() -> &'static TrackLibrary {
    static L: OnceLock<TrackLibrary> = OnceLock::new();
    L.get_or_init(|| {
        TrackLibrary::from_rom(rom(), &vfs()).unwrap_or_else(|e| panic!("TrackLibrary: {e}"))
    })
}

/// The ROM's `FX_SinCosTable_` (ARM9 0x020D438C), as stored.
fn sine_table() -> &'static [u8] {
    let arm9 = rom().arm9().expect("ARM9");
    &arm9[0xD_438C..0xD_438C + tmds_oracle::tracks::SIN_COS_TABLE_BYTES]
}

/// Every VFS path, with the contents of those `wanted` picks.
fn vfs_files(wanted: impl Fn(&str) -> bool) -> Files {
    let vfs = vfs();
    vfs.files()
        .map(|node| {
            let p = vfs.index().path(node);
            let data = wanted(&p.to_ascii_lowercase()).then(|| {
                vfs.read(node)
                    .unwrap_or_else(|e| panic!("{p}: {e}"))
                    .into_owned()
            });
            (p, data)
        })
        .collect()
}

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

/// The whole VFS, gated once per process.
fn rom_files() -> &'static TrackFiles {
    static F: OnceLock<TrackFiles> = OnceLock::new();
    F.get_or_init(|| {
        let files = vfs_files(|p| {
            [".luac", ".dcsc", ".hzc", ".bin"]
                .iter()
                .any(|e| p.ends_with(e))
        });
        let f = TrackFiles::new(files, sine_table()).unwrap_or_else(|e| panic!("files: {e}"));
        assert_eq!(f.refused(), [], "the gate refuses no ROM file");
        assert_eq!(f.track_tables(), 123, "gated Track tables");
        f
    })
}

fn open(files: &TrackFiles) -> TrackGame<'_> {
    TrackGame::open(files).unwrap_or_else(|e| panic!("session: {e}"))
}

/// The ROM's tracks as tmds-core loads them.
fn core_tracks() -> &'static [Track] {
    static T: OnceLock<Vec<Track>> = OnceLock::new();
    T.get_or_init(|| {
        let vfs = vfs();
        let all: Vec<Track> = TrackSource::with_track_table()
            .iter()
            .map(|s| {
                library()
                    .load(&vfs, s, PlaceOptions::default())
                    .unwrap_or_else(|e| panic!("{}: {e}", s.name()))
            })
            .collect();
        assert_eq!(all.len(), 123);
        all
    })
}

fn setup(s: &TrackSource, table: &TrackTable, random: i32) -> Setup {
    Setup {
        mode: i32::from(s.mode()),
        difficulty: s.difficulty.map_or(0, |d| i32::from(d.index())),
        track_number: i32::from(s.number),
        environment: table.environment.index() as i32,
        time_of_day: i32::from(table.time_of_day.index()),
        random,
    }
}

/// Runs a track through the game up to `load`: `raceTrackLoad` for races and platform tracks, the editor's way for
/// puzzles and prebuilds.
fn game_load(g: &mut TrackGame<'_>, s: &TrackSource, table: &TrackTable, random: i32) {
    let what = s.name();
    g.begin(setup(s, table, random))
        .unwrap_or_else(|e| panic!("{what}: begin: {e}"));
    let r = match s.kind {
        TrackKind::Race | TrackKind::Platform => g.load_race(),
        _ => g.load_editor(&what),
    };
    r.unwrap_or_else(|e| panic!("{what}: load: {e}"));
}

/// A `NameId`'s text for a name: lower case, `\`.
fn name_id(s: &str) -> String {
    s.to_ascii_lowercase().replace('/', "\\")
}

fn v3(a: [u8; 3]) -> [i32; 3] {
    a.map(i32::from)
}

/// Counts of what a comparison covered, so that no test can pass with nothing compared.
#[derive(Debug, Default, PartialEq, Eq)]
struct Compared {
    tracks: usize,
    pieces: usize,
    raised: usize,
    low_models: usize,
    pillar_parts: usize,
    dup_nonzero: usize,
    phantom_reads: usize,
    checkpoints: usize,
    finish_lines: usize,
}

/// The game's placed track against tmds-core's `Placement`, after `restart`.
fn same_placement(what: &str, g: &TrackGame<'_>, p: &Placement, n: &mut Compared) {
    let state = g.state().unwrap_or_else(|e| panic!("{what}: state: {e}"));
    let pieces = g.pieces().unwrap_or_else(|e| panic!("{what}: pieces: {e}"));
    assert_eq!(pieces.len(), p.pieces.len(), "{what}: piece count");
    for (i, (a, b)) in pieces.iter().zip(&p.pieces).enumerate() {
        let at = format!("{what}: piece {i} (id {}, rotation {})", b.id, b.rotation);
        assert_eq!(
            (a.id, a.rotation, a.position),
            (i32::from(b.id), i32::from(b.rotation), b.position),
            "{at}: id, rotation, position (the order of 3.3)"
        );
        assert_eq!(a.grid_pos, v3(b.grid_pos), "{at}: gridPos");
        assert_eq!(a.shape_id, i32::from(b.shape_id), "{at}: shape");
        assert_eq!(a.raised, b.raised, "{at}: raised");
        assert_eq!(a.matrix, b.matrix.m, "{at}: matrix");
        assert_eq!(a.model, b.model, "{at}: model path");
        assert_eq!(
            a.low_model.as_ref().map(|(name, _)| name),
            b.low_model.as_ref(),
            "{at}: low model"
        );
        if let Some((_, m)) = &a.low_model {
            assert_eq!(*m, b.matrix.m, "{at}: low model matrix");
            n.low_models += 1;
        }
        assert_eq!(a.dup_index, i32::from(b.dup.index), "{at}: dup index");
        assert_eq!(
            a.collision_name,
            b.collision_name.as_deref().map(name_id),
            "{at}: collision name"
        );
        assert_eq!(
            a.checkpoint_number,
            i32::from(b.checkpoint_number.unwrap_or(0xFF)),
            "{at}: checkpoint number"
        );
        same_pillars(&at, a, b, n);
        n.pieces += 1;
        n.raised += usize::from(b.raised);
        n.dup_nonzero += usize::from(b.dup.index != 0);
    }
    assert_eq!(g.grid().unwrap(), p.grid.cells, "{what}: grid");
    let phantom: usize = p.pieces.iter().map(|x| x.dup.phantom.reads as usize).sum();
    assert_eq!(
        state.phantom_reads as usize, phantom,
        "{what}: pieces[255] reads"
    );
    assert_eq!(state.phantom_refused, 0, "{what}");
    n.phantom_reads += phantom;

    assert_eq!(
        usize::try_from(state.start_piece).ok(),
        p.start,
        "{what}: start piece"
    );
    assert_eq!(
        state.finishes as usize,
        p.finish.len(),
        "{what}: finish pieces"
    );
    assert_eq!(
        state.checkpoint_count,
        i32::from(p.checkpoint_count),
        "{what}: checkpointCount"
    );
    let triggers = g
        .triggers()
        .unwrap_or_else(|e| panic!("{what}: triggers: {e}"));
    assert_eq!(triggers.len(), p.triggers.len(), "{what}: trigger count");
    for (a, b) in triggers.iter().zip(&p.triggers) {
        assert_eq!(a.name, b.name, "{what}: trigger order and names");
        assert_eq!(a.matrix, b.matrix.m, "{what}: trigger {} matrix", b.name);
        match b.kind {
            TriggerKind::Checkpoint { number } => {
                assert_eq!(a.piece, Some(b.piece as i32), "{what}: {}'s piece", b.name);
                assert_eq!(a.name, format!("cp{number}"));
                n.checkpoints += 1;
            }
            TriggerKind::Finish => {
                assert!(!a.checkpoint);
                n.finish_lines += 1;
            }
        }
    }
    n.tracks += 1;
}

fn same_pillars(at: &str, a: &GamePiece, b: &tracks::PlacedPiece, n: &mut Compared) {
    assert_eq!(a.pillars.len(), b.pillars.len(), "{at}: pillar parts");
    for (k, (x, y)) in a.pillars.iter().zip(&b.pillars).enumerate() {
        let at = format!("{at}: pillar {k}");
        assert_eq!(
            (x.id, x.rotation, x.position),
            (i32::from(y.id), i32::from(b.rotation), y.position),
            "{at}: id, rotation, position"
        );
        assert_eq!(x.raised, y.raised, "{at}: raised");
        assert_eq!(x.matrix, y.matrix.m, "{at}: matrix");
        assert_eq!(x.model, y.model, "{at}: model path");
        assert_eq!(
            x.low_model.as_ref().map(|(name, _)| name),
            y.low_model.as_ref(),
            "{at}: low model"
        );
        assert_eq!(
            x.collision_name,
            y.collision_name.as_deref().map(name_id),
            "{at}: collision name"
        );
        n.pillar_parts += 1;
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn headers_and_loader_rows_agree() {
    built();
    let mut g = open(rom_files());
    let (mut rows, mut no_laps, mut no_time) = (0, 0, 0);
    for t in core_tracks() {
        let (name, table) = (t.source.name(), &t.table);
        // raceSetupReadTrackInfo, as the menus use it.
        let info = g
            .read_track_info(&name)
            .unwrap_or_else(|e| panic!("{name}: read_track_info: {e}"));
        assert_eq!(
            info,
            (
                table.environment.index() as i32,
                i32::from(table.time_of_day.index()),
                table
                    .has_lap_count_row
                    .then_some(i32::from(table.lap_count)),
                table.author_time_or_zero(),
            ),
            "{name}: raceSetupReadTrackInfo"
        );
        no_laps += usize::from(info.2.is_none());
        no_time += usize::from(table.author_time.is_none());
        // trackLoaderLoadTrack: every piece in file order, then the header it left.
        g.begin(setup(&t.source, table, 0))
            .unwrap_or_else(|e| panic!("{name}: begin: {e}"));
        let got = g
            .loader_rows(&name)
            .unwrap_or_else(|e| panic!("{name}: loader: {e}"));
        let mut want: Vec<_> = t.placement.pieces.iter().collect();
        want.sort_by_key(|p| p.file_index);
        assert_eq!(got.len(), want.len(), "{name}: rows");
        for (r, (a, b)) in got.iter().zip(want).enumerate() {
            assert_eq!(b.file_index, r);
            assert_eq!(
                (a.id, a.rotation, a.position),
                (i32::from(b.id), i32::from(b.rotation), b.position),
                "{name}: row {r}"
            );
            rows += 1;
        }
        game_load(&mut g, &t.source, table, 0);
        let s = g.state().unwrap();
        assert_eq!(
            (
                s.info_environment,
                s.info_time_of_day,
                s.info_lap_count,
                s.info_author_time,
                s.info_medals,
                s.info_has_author_name,
            ),
            (
                table.environment.index() as i32,
                i32::from(table.time_of_day.index()),
                i32::from(table.lap_count),
                table.author_time_or_zero(),
                tracks::custom_medal_times(table.author_time_or_zero()),
                false,
            ),
            "{name}: TrackInfo"
        );
        if matches!(t.source.kind, TrackKind::Race | TrackKind::Platform) {
            // Only raceTrackLoad copies the laps to the race; the editor's modes set them in the test drive.
            assert_eq!(s.lap_count, i32::from(table.lap_count), "{name}: laps");
            assert_eq!(s.multilap, table.lap_count != 1, "{name}: multilap");
        }
    }
    assert_eq!((rows, no_laps, no_time), (6478, 1, 9));
    eprintln!(
        "headers: 123 tables (raceSetupReadTrackInfo, TrackInfo), {rows} loader rows identical"
    );
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn placement_agrees_on_every_rom_track() {
    built();
    let mut g = open(rom_files());
    let mut n = Compared::default();
    let mut fixed = 0;
    for t in core_tracks() {
        let name = t.source.name();
        game_load(&mut g, &t.source, &t.table, 0);
        g.restart()
            .unwrap_or_else(|e| panic!("{name}: restart: {e}"));
        same_placement(&name, &g, &t.placement, &mut n);
        if matches!(t.source.kind, TrackKind::Race | TrackKind::Platform) {
            // In the editor's modes TrackEditor::enter does this, which is not run.
            assert!(
                g.state().unwrap().start_model_is_start_piece,
                "{name}: raceTrackLoad gives the scene the start piece's model"
            );
        }
        fixed += g.pieces().unwrap().iter().filter(|p| p.fixed).count();
    }
    eprintln!("placement: {n:?}; {fixed} locked puzzle pieces");
    // tracks.md 6.1: 123 tables, 6478 pieces, 4238 raised. The ROM is fixed, so the rest is too.
    assert_eq!(
        n,
        Compared {
            tracks: 123,
            pieces: 6478,
            raised: 4238,
            low_models: 6051,
            pillar_parts: 1001,
            dup_nonzero: 1430,
            phantom_reads: 1_855_610,
            checkpoints: 502,
            // 120 tables with one, 3 with two.
            finish_lines: 126,
        }
    );
    let puzzle_pieces: usize = core_tracks()
        .iter()
        .filter(|t| t.source.kind == TrackKind::Puzzle)
        .map(|t| t.placement.pieces.len())
        .sum();
    assert_eq!(fixed, puzzle_pieces, "only a puzzle's pieces are locked");
}

/// A parsed collision mesh of the ROM, kept for the process.
fn mesh(path: &str) -> &'static Hzc {
    static M: Mutex<BTreeMap<String, &'static Hzc>> = Mutex::new(BTreeMap::new());
    let mut m = M.lock().unwrap_or_else(|e| e.into_inner());
    m.entry(path.to_ascii_lowercase()).or_insert_with(|| {
        let bytes = vfs()
            .read_path(path)
            .unwrap_or_else(|e| panic!("{path}: {e}"))
            .into_owned();
        Box::leak(Box::new(
            Hzc::parse(&bytes).unwrap_or_else(|e| panic!("{path}: {e}")),
        ))
    })
}

/// tmds-core's collision bodies for a track's start: matrix and mesh per body.
fn start_meshes(p: &Placement) -> Vec<(Mtx43, &'static Hzc)> {
    tracks::start_bodies(p, p.start.expect("start piece"))
        .iter()
        .map(|b| (b.matrix, mesh(&b.hzc_path)))
        .collect()
}

/// What sampled drops hit, and where the two sides differ.
#[derive(Debug, Default)]
struct Drops {
    total: usize,
    /// Starts that stand on pillars (their meshes are in the collision world too).
    pillared: usize,
    on: BTreeMap<String, usize>,
    wrong: Vec<String>,
}

impl Drops {
    /// `count` drops around `base`: half within 24 units of it, half within 48 (a cell and a half), from 14 units above to
    /// 6 below (down to the ground when it stands on pillars); every fourth on whole units (cell borders and mesh edges).
    fn sample(
        &mut self,
        what: &str,
        g: &TrackGame<'_>,
        base: [i32; 3],
        p: &Placement,
        rng: &mut Rng,
        count: usize,
    ) {
        let meshes = start_meshes(p);
        let mut below = 0x6000;
        if meshes.len() > 1 {
            self.pillared += 1;
            below = below.max(base[1]);
        }
        for i in 0..count {
            let side = if i % 2 == 0 { 0x18000 } else { 0x30000 };
            let mut d = [
                rng.below(2 * side) as i32 - side as i32,
                rng.below((below + 0xE000) as u32) as i32 - below,
                rng.below(2 * side) as i32 - side as i32,
            ];
            if i % 4 < 2 && i % 8 < 4 {
                d = d.map(|v| v & !0xFFF);
            }
            let from = [base[0] + d[0], base[1] + d[1], base[2] + d[2]];
            self.total += 1;
            match same_drop(what, g, from, &meshes) {
                Ok(hit) => self.count(hit),
                Err(e) => self.wrong.push(e),
            }
        }
    }

    fn count(&mut self, hit: Option<(GameSurface, Option<usize>)>) {
        let on = hit.map(|(on, _)| on);
        *self.on.entry(format!("{on:?}")).or_default() += 1;
    }

    fn check(&self) {
        eprintln!(
            "sampled drops: {} compared, {} differ; hits on {:?}; {} starts on pillars",
            self.total,
            self.wrong.len(),
            self.on,
            self.pillared
        );
        assert!(
            self.wrong.is_empty(),
            "{} of {} differ:\n{}",
            self.wrong.len(),
            self.total,
            self.wrong[..self.wrong.len().min(20)].join("\n")
        );
    }
}

fn core_surface(s: DropSurface) -> GameSurface {
    match s {
        DropSurface::Ground => GameSurface::Ground,
        DropSurface::Mesh { body: 0, .. } => GameSurface::StartPiece,
        DropSurface::Mesh { body, .. } => GameSurface::Pillar(body as i32 - 1),
    }
}

fn core_triangle(s: DropSurface) -> Option<usize> {
    match s {
        DropSurface::Ground => None,
        DropSurface::Mesh { triangle, .. } => Some(triangle),
    }
}

/// One drop, both ways; what it hit: `None`, or the surface and the mesh's triangle.
fn same_drop(
    what: &str,
    g: &TrackGame<'_>,
    from: [i32; 3],
    meshes: &[(Mtx43, &Hzc)],
) -> Result<Option<(GameSurface, Option<usize>)>, String> {
    let game = g
        .drop_from(from)
        .unwrap_or_else(|e| panic!("{what}: drop from {from:?}: {e}"))
        .map(|h| (h.on, h.triangle, h.distance, h.point));
    let core = tracks::drop_start(from, meshes).hit.map(|h| {
        (
            core_surface(h.surface),
            core_triangle(h.surface),
            h.distance,
            h.point,
        )
    });
    if game == core {
        Ok(game.map(|h| (h.0, h.1)))
    } else {
        Err(format!(
            "{what}: from {from:?}: game {game:?}, tmds-core {core:?}"
        ))
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn start_and_drop_agree_on_every_rom_track() {
    built();
    let mut g = open(rom_files());
    let mut on: BTreeMap<String, usize> = BTreeMap::new();
    let mut surfaces: BTreeMap<(usize, i32), usize> = BTreeMap::new();
    for t in core_tracks() {
        let name = t.source.name();
        let core = t
            .start
            .as_ref()
            .unwrap_or_else(|| panic!("{name}: no start"));
        game_load(&mut g, &t.source, &t.table, 0);
        g.restart()
            .unwrap_or_else(|e| panic!("{name}: restart: {e}"));
        let s = g.start().unwrap();
        assert_eq!(s.respawn_position, core.point.point, "{name}: S");
        assert_eq!(s.respawn_direction, core.point.direction, "{name}: D");
        assert_eq!(s.respawn_checkpoint as usize, core.point.piece, "{name}");
        assert_eq!(s.matrix[3], core.drop.point, "{name}: dropped point");
        assert_eq!(s.matrix, core.matrix.m, "{name}: start matrix");
        assert_eq!(
            s.shapes as usize,
            1 + core.bodies.len(),
            "{name}: the ground plane, the start piece and its pillars"
        );
        let hit = g
            .drop_from(core.point.point)
            .unwrap()
            .unwrap_or_else(|| panic!("{name}: the game's drop hits nothing"));
        let want = core
            .drop
            .hit
            .unwrap_or_else(|| panic!("{name}: tmds-core's drop hits nothing"));
        assert_eq!(
            (hit.on, hit.triangle, hit.distance, hit.point),
            (
                core_surface(want.surface),
                core_triangle(want.surface),
                want.distance,
                want.point
            ),
            "{name}: hit"
        );
        *on.entry(format!("{:?}", hit.on)).or_default() += 1;
        *surfaces
            .entry((t.table.environment.index(), hit.surface))
            .or_default() += 1;
    }
    assert_eq!(on.values().sum::<usize>(), 123);
    // What a waiting car stands on (SurfaceType): tarmac (0), and on 16 Rally tracks dirt (5) or wood (6). The car oracle's
    // rest pose relies on it.
    assert_eq!(
        surfaces,
        BTreeMap::from([
            ((0, 0), 41),
            ((1, 0), 41),
            ((2, 0), 25),
            ((2, 5), 11),
            ((2, 6), 5),
        ])
    );
    eprintln!(
        "starts: 123 respawn points, directions, drops and start matrices identical; hits on {on:?}"
    );
}

/// The drop from many points around each start piece, not only the one the race uses: shape order, equal distances and
/// misses. The mesh-grid walk moves along y only here (pieces turn about the vertical): see
/// [`drops_through_turned_meshes_agree`].
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn drops_from_sampled_points_agree() {
    built();
    let mut g = open(rom_files());
    let mut rng = Rng(0x4d34);
    let mut drops = Drops::default();
    let mut y_steps = 0;
    for t in core_tracks() {
        let name = t.source.name();
        game_load(&mut g, &t.source, &t.table, 0);
        g.restart()
            .unwrap_or_else(|e| panic!("{name}: restart: {e}"));
        let base = t.start.as_ref().unwrap().point.point;
        drops.sample(&name, &g, base, &t.placement, &mut rng, 400);
        let steps = g.walk_steps();
        assert_eq!(steps.iter().sum::<i32>(), steps[2], "{name}: y steps only");
        y_steps += steps[2];
    }
    assert!(y_steps > 1000);
    drops.check();
    assert_eq!(drops.total, 123 * 400);
    for s in ["Some(StartPiece)", "Some(Ground)", "None"] {
        assert!(drops.on.get(s).is_some_and(|&n| n > 1000), "{s}: {drops:?}");
    }
}

/// The matrix that turns a mesh so that its direction `m` (a unit vector) points down in the world, by `turn` about it, and
/// puts its point `p` at `at`. Only the test's input: both sides get the same rounded numbers.
fn pointing_down(m: [f64; 3], turn: f64, p: [i32; 3], at: [i32; 3]) -> Mtx43 {
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let up = m.map(|v| -v);
    let helper = if up[0].abs() < 0.8 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let c = cross(helper, up);
    let len = c.iter().map(|v| v * v).sum::<f64>().sqrt();
    let a = c.map(|v| v / len);
    let b = cross(a, up);
    let side: [f64; 3] = std::array::from_fn(|i| a[i] * turn.cos() + b[i] * turn.sin());
    let front = cross(side, up);
    // Row vectors: world = p.x * row 0 + p.y * row 1 + p.z * row 2 + row 3, so the columns are the mesh's directions of the
    // world's axes.
    let mut out = Mtx43::IDENTITY;
    for i in 0..3 {
        out.m[i] = [side[i], up[i], front[i]].map(|v| (v * 4096.0).round() as i32);
    }
    let moved = out.mul_vec43(p);
    out.m[3] = std::array::from_fn(|i| at[i] - moved[i]);
    out
}

/// The game's grid walk in every direction: the drop through the start piece's mesh turned about arbitrary axes (the game's
/// own trackPieceSetCollision steps with another matrix), aimed at triangles and at corners of the mesh's grid, where the
/// walk's distances tie.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn drops_through_turned_meshes_agree() {
    built();
    let mut g = open(rom_files());
    let mut rng = Rng(0x7475_726e);
    let mut steps = [0i64; 8];
    let mut drops = Drops::default();
    let mut triangles: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for t in core_tracks() {
        let name = t.source.name();
        game_load(&mut g, &t.source, &t.table, 0);
        g.restart()
            .unwrap_or_else(|e| panic!("{name}: restart: {e}"));
        let mut meshes = start_meshes(&t.placement);
        let mesh = meshes[0].1;
        let path = tracks::start_bodies(&t.placement, t.placement.start.unwrap())[0]
            .hzc_path
            .clone();
        let grid = mesh.grid.as_ref().expect("a start mesh with a grid");
        let cell: [f64; 3] =
            std::array::from_fn(|i| f64::from(grid.size[i]) / f64::from(grid.dims[i]));
        // Far above the ground plane and the piece's pillars.
        let base = t.start.as_ref().unwrap().point.point;
        let at = [base[0], base[1] + (100 << 12), base[2]];
        for i in 0..60 {
            let sign = |r: &mut Rng| if r.below(2) == 0 { -1.0 } else { 1.0 };
            // A direction in cells: along an axis, a face's diagonal, a cell's diagonal, or any.
            let cells: [f64; 3] = match i % 6 {
                0 => [1.0, 0.0, 0.0],
                1 => [0.0, 0.0, 1.0],
                2 => [0.0, 1.0, 1.0],
                3 | 4 => [1.0, 1.0, 1.0],
                _ => std::array::from_fn(|_| f64::from(rng.below(1000) + 1)),
            };
            let m: [f64; 3] = std::array::from_fn(|k| cells[k] * cell[k] * sign(&mut rng));
            let len = m.iter().map(|v| v * v).sum::<f64>().sqrt();
            let target = if i % 2 == 0 {
                let tri = mesh.triangles[rng.below(mesh.triangles.len() as u32) as usize];
                let v = tri.map(|k| mesh.vertices[usize::from(k)]);
                std::array::from_fn(|k| (v[0][k] + v[1][k] + v[2][k]) / 3)
            } else {
                std::array::from_fn(|k| {
                    let corner = f64::from(rng.below(grid.dims[k] + 1)) * cell[k];
                    grid.min[k] + corner.round() as i32
                })
            };
            let turn = f64::from(rng.below(6284)) / 1000.0;
            let matrix = pointing_down(m.map(|v| v / len), turn, target, at);
            g.turn_start(matrix.m)
                .unwrap_or_else(|e| panic!("{name}: turn {matrix:?}: {e}"));
            meshes[0].0 = matrix;
            for _ in 0..3 {
                // The drop is 10 units long and passes the target.
                let from = [at[0], at[1] + rng.below(0xA000) as i32, at[2]];
                drops.total += 1;
                match same_drop(&name, &g, from, &meshes) {
                    Ok(hit) => {
                        drops.count(hit);
                        if let Some((_, Some(k))) = hit {
                            triangles.entry(path.clone()).or_default().insert(k);
                        }
                    }
                    Err(e) => drops.wrong.push(format!("{matrix:?} {e}")),
                }
            }
        }
        for (n, k) in steps.iter_mut().zip(g.walk_steps()) {
            *n += i64::from(k);
        }
    }
    let hit: usize = triangles.values().map(BTreeSet::len).sum();
    let [_, x, y, xy, z, xz, yz, xyz] = steps;
    eprintln!(
        "turned drops: grid steps along x {x}, y {y}, z {z}, y and z {yz}, all three {xyz}, x and y {xy}, x and z {xz}; {hit} \
         different triangles of {} meshes hit",
        triangles.len()
    );
    drops.check();
    assert_eq!(drops.total, 123 * 60 * 3);
    assert!(x > 1000 && y > 1000 && z > 1000 && yz > 100 && xyz > 100);
    // walkGridSegment's other two ties cannot happen: a tie of x with y (or of z with x) that is the smallest is taken by the
    // plain x (or z) step before.
    assert_eq!((xy, xz), (0, 0));
    assert!(
        drops.on["Some(StartPiece)"] > 5000 && hit > 200,
        "{drops:?}"
    );
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn balloon_variants_agree() {
    built();
    let vfs = vfs();
    let mut g = open(rom_files());
    let mut changed = 0;
    let exists = tracks::vfs_model_exists(&vfs);
    for t in core_tracks() {
        // The game draws a variant in modes 1 and 8 only.
        if !matches!(t.source.kind, TrackKind::Race | TrackKind::Platform)
            || !t
                .placement
                .pieces
                .iter()
                .any(|p| p.raised && (p.model.contains("balloon") || p.model.contains("zeppelin")))
        {
            continue;
        }
        let name = t.source.name();
        let chunk = vfs.read_path(&t.path).unwrap();
        for random in [1, 2, 3, 0x7FFF_FFFF] {
            game_load(&mut g, &t.source, &t.table, random);
            g.restart().unwrap();
            let variant = (random % 3) as u8;
            let s = g.scene().unwrap();
            assert_eq!((s.balloon_variant, s.random_calls), (i32::from(variant), 1));
            let (_, p) = library()
                .place_chunk(
                    &t.path,
                    &chunk,
                    PlaceOptions {
                        balloon_variant: variant,
                    },
                    &exists,
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            same_placement(
                &format!("{name}, variant {variant}"),
                &g,
                &p,
                &mut Compared::default(),
            );
            changed += p
                .pieces
                .iter()
                .zip(&t.placement.pieces)
                .filter(|(a, b)| a.model != b.model)
                .count();
        }
    }
    eprintln!("balloon variants: {changed} pieces with a variant's model identical");
    // 29 raised balloon or zeppelin pieces; variants 1, 2, 0 and 1 change the model in three of four runs.
    assert_eq!(changed, 29 * 3);
}

fn rgb(c: [i32; 4]) -> [i32; 3] {
    [c[0], c[1], c[2]]
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn scene_agrees_in_every_environment_and_time() {
    built();
    let mut g = open(rom_files());
    let mut scenes = 0;
    for env in Environment::ALL {
        for tod in TimeOfDay::ALL {
            let what = tracks::preset_key(env, tod);
            g.begin(Setup {
                mode: 3,
                difficulty: 0,
                track_number: 0,
                environment: env.index() as i32,
                time_of_day: i32::from(tod.index()),
                random: 0,
            })
            .unwrap_or_else(|e| panic!("{what}: begin: {e}"));
            let s = g.scene().unwrap_or_else(|e| panic!("{what}: scene: {e}"));
            let core: Scene = library().scene(env, tod).unwrap();
            let p = &core.preset;
            assert!(p.from_config, "{what}");

            // config/tracks (4.2), and what trackSceneSetLights hands on (4.6).
            assert_eq!(rgb(s.fog_color), p.fog_color, "{what}: fog");
            let slot0 = [
                p.material0_ambient,
                p.material0_diffuse,
                p.material0_specular,
            ];
            let slot1 = [
                p.material1_ambient,
                p.material1_diffuse,
                p.material1_specular,
            ];
            assert_eq!(s.material0.map(rgb), slot0, "{what}: slot 0");
            assert_eq!(s.material1.map(rgb), slot1, "{what}: slot 1");
            assert_eq!(rgb(s.ground_color), p.ground_color, "{what}: ground");
            assert_eq!(s.sky_spin_speed, p.sky_spin_speed, "{what}: sky spin");
            assert_eq!(s.sky_angle, p.sky_angle, "{what}: sky angle");
            let alphas = [s.fog_color, s.ground_color].map(|c| c[3]);
            assert_eq!(alphas, [0x1000; 2], "{what}: alpha stays 1.0");
            assert_eq!(s.slots[0].0, i32::from(tracks::SLOT0_LIGHT_MASK));
            assert_eq!(s.slots[1].0, i32::from(tracks::SLOT1_LIGHT_MASK));
            assert_eq!(s.slots[0].1, s.material0, "{what}: setMaterialColors 0");
            assert_eq!(s.slots[1].1, s.material1, "{what}: setMaterialColors 1");
            assert_eq!(
                s.fog,
                (1, s.fog_color, tracks::FOG_SLOPE, tracks::FOG_OFFSET),
                "{what}: setFog"
            );
            assert_eq!(s.lights.map(|l| l.direction), core.lights, "{what}: lights");
            assert!(
                s.lights
                    .iter()
                    .all(|l| l.color == [0x1000; 4] && l.sets == 1)
            );

            // Sky, ground, surroundings, clip planes, the models loaded (4.1-4.5).
            assert_eq!(s.sky_model, name_id(&core.sky.model), "{what}: sky model");
            assert_eq!(s.sky_scale, core.sky.scale, "{what}: sky scale");
            assert_eq!(s.sky_draw_order, i32::from(core.sky.draw_order));
            assert_eq!(s.ground_model, name_id(&core.ground.texture_model));
            assert_eq!(s.ground_draw_order, i32::from(core.ground.draw_order));
            assert_eq!(s.surroundings.len(), 4);
            for (a, b) in s.surroundings.iter().zip(&core.surroundings) {
                assert_eq!(
                    (a.0.clone(), a.1, a.2),
                    (name_id(&b.model), i32::from(b.draw_order), b.matrix.m),
                    "{what}: surrounding"
                );
            }
            assert_eq!((s.near_clip, s.far_clip), (core.near_clip, core.far_clip));
            assert_eq!(s.ground_plane.0, [0, 0x1000, 0], "{what}: collision plane");
            let mut loaded = s.loaded.clone();
            loaded.dedup();
            loaded.sort();
            loaded.dedup();
            let mut want: Vec<String> = core.models().iter().map(|m| name_id(m)).collect();
            want.sort();
            assert_eq!(loaded, want, "{what}: models loaded");
            assert!(s.kept.contains(&name_id(&core.texture_batch)), "{what}");

            // trackSceneUpdate: the sky's turn and place, lights 1 and 2 for a camera looking along `d`.
            let mut angle = p.sky_angle;
            for (k, d) in [[0, 0, -0x1000], [0xB50, -0x200, 0xB50], [-0xFFF, 0xF00, 3]]
                .into_iter()
                .enumerate()
            {
                let mut camera = Mtx43::IDENTITY;
                camera.m[2] = d;
                camera.m[3] = [0x12345 * (k as i32 + 1), 0x8000, -0x4321];
                g.update_scene(camera.m).unwrap();
                angle = core.sky.next_angle(angle);
                let s = g.scene().unwrap();
                assert_eq!(s.sky_angle, angle, "{what}: angle after {} frames", k + 1);
                assert_eq!(
                    s.sky_matrix,
                    Sky::matrix(angle, camera.m[3]).unwrap().m,
                    "{what}: sky matrix"
                );
                let l = tracks::camera_lights(&camera).unwrap();
                for (i, (dir, grey)) in l.into_iter().enumerate() {
                    assert_eq!(s.lights[i + 1].direction, dir, "{what}: light {}", i + 1);
                    assert_eq!(rgb(s.lights[i + 1].color), [grey; 3]);
                }
            }
            scenes += 1;
        }
    }
    assert_eq!(scenes, 9);
    eprintln!("scene: 9 presets, lights, fog, sky, ground, surroundings identical; 3 updates each");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn medals_agree_in_every_mode() {
    built();
    let (mut ghosts, mut graded, mut challenges) = (0, 0, 0);
    let vfs = vfs();
    let mut short = Vec::new();
    let mut grades = Vec::new();
    // The session holds the lock that game_race_medal takes below: it ends with this block.
    {
        let mut g = open(rom_files());
        for t in core_tracks() {
            let (name, s) = (t.source.name(), &t.source);
            match t.medals {
                Medals::Race {
                    author,
                    gold,
                    silver,
                    bronze,
                } => {
                    let paths = s.ghost_paths().expect("ghost paths");
                    let mut times = [0u32; 3];
                    for (time, (path, want)) in times
                        .iter_mut()
                        .zip(paths.iter().zip([bronze, silver, gold]))
                    {
                        let r = g
                            .ghost(path)
                            .unwrap_or_else(|e| panic!("{path}: {e}"))
                            .unwrap_or_else(|| panic!("{path}: the game reads nothing"));
                        assert_eq!(Some(r.finish_time), want, "{path}: finishTime");
                        assert_eq!(r.lap_count, u32::from(t.table.lap_count), "{path}: laps");
                        let len = vfs.read_path(path).unwrap().len();
                        let times_len = 4 * (r.lap_count * r.checkpoint_count) as usize;
                        if 20 + times_len + r.data_size as usize > len {
                            short.push(path.clone());
                        }
                        *time = r.finish_time;
                        ghosts += 1;
                    }
                    grades.push((name, author, times));
                }
                Medals::Platform {
                    gold_retries,
                    silver_retries,
                    bronze_retries,
                } => {
                    let want = [gold_retries, silver_retries, bronze_retries]
                        .map(|r| r.expect("a built-in track has every goal"));
                    challenges += same_targets(&mut g, &name, 8, s, want);
                }
                Medals::Puzzle {
                    gold,
                    silver,
                    bronze,
                } => challenges += same_targets(&mut g, &name, 7, s, [gold, silver, bronze]),
                Medals::None => assert_eq!(s.kind, TrackKind::Prebuild, "{name}"),
            }
        }
    }
    // tmds-core has no grade function: this compares the game with the rule as tracks.md 2.5 states it, written out here.
    // Strict on every threshold: < author 4, < gold 3, < silver 2, < bronze 1, else 0.
    for (name, author, times) in &grades {
        let limits = [*author, times[2] as i32, times[1] as i32, times[0] as i32];
        for limit in limits {
            for time in [limit - 1, limit, limit + 1] {
                let want = limits
                    .iter()
                    .position(|&l| time < l)
                    .map_or(0, |k| 4 - k as i32);
                let got = game_race_medal(*author, *times, time).unwrap();
                assert_eq!(got, want, "{name}: medal for {time} with limits {limits:?}");
                graded += 1;
            }
        }
    }
    eprintln!(
        "medals: {ghosts} ghosts, {challenges} platform and puzzle targets identical; the game's grade follows tracks.md 2.5 \
         in {graded} cases (tmds-core has no grade to compare)"
    );
    assert_eq!((ghosts, graded, challenges), (270, 90 * 12, 30));
    // Two gold ghosts declare more frame data than their file holds (nothing compared here depends on it).
    assert_eq!(
        short,
        [
            "ghosts/sta/practice/0/gold.bin",
            "ghosts/sta/practice/4/gold.bin"
        ]
    );
}

fn same_targets(
    g: &mut TrackGame<'_>,
    name: &str,
    mode: i32,
    s: &TrackSource,
    want: [i32; 3],
) -> usize {
    let d = s.difficulty.expect("difficulty");
    let r = g
        .medal_targets(mode, i32::from(d.index()), i32::from(s.number))
        .unwrap_or_else(|e| panic!("{name}: targets: {e}"));
    assert_eq!(r.targets, want, "{name}: targets");
    let p = &library().progression;
    let required = if mode == 8 {
        p.platform(d, s.number).map(|r| r.required_medals)
    } else {
        p.puzzle(d, s.number).map(|r| r.required_medals)
    };
    assert_eq!(Some(r.required), required, "{name}: medals required");
    1
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn times_agree() {
    built();
    let mut rng = Rng(0x7151);
    let mut values = vec![
        i32::MIN,
        -1,
        0,
        1,
        0x176_FFD6,
        0x176_FFD7,
        0x176_FFD8,
        i32::MAX,
    ];
    values.extend((0..4096).map(|i| (59 << 12) + i));
    values.extend((0..20_000).map(|_| rng.below(0x180_0000) as i32));
    values.extend((0..2_000).map(|_| rng.next() as i32));
    for t in core_tracks() {
        values.push(t.table.author_time_or_zero());
    }
    for &v in &values {
        assert_eq!(
            game_hud_digits(v).unwrap(),
            HudTime::from_raw(v).digits().map(i32::from),
            "HUD digits of {v}"
        );
        assert_eq!(
            game_custom_medal_times(v).unwrap(),
            tracks::custom_medal_times(v),
            "setAuthorTime({v})"
        );
    }
    assert_eq!(values.len(), 8 + 4096 + 22_000 + 123);
    eprintln!(
        "times: {} values through the HUD's digits and setAuthorTime identical",
        values.len()
    );
}

// ---- generated tables ----

/// xorshift; the seeds are fixed, so every run sees the same tables.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }

    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    id: u8,
    rotation: u8,
    cell: [u8; 3],
}

const LOADK: u32 = 1;
const SETGLOBAL: u32 = 7;
const NEWTABLE: u32 = 10;
const RETURN: u32 = 27;
const SETLIST: u32 = 31;

fn abx(op: u32, a: u32, bx: u32) -> u32 {
    op | (bx << 6) | (a << 24)
}

/// The constants of a chunk under construction, encoded.
#[derive(Default)]
struct Constants {
    count: u32,
    bytes: Vec<u8>,
}

impl Constants {
    fn number(&mut self, raw: i32) -> u32 {
        self.bytes.push(3);
        self.bytes.extend(raw.to_le_bytes());
        self.count += 1;
        self.count - 1
    }

    fn string(&mut self, s: &str) -> u32 {
        self.bytes.push(4);
        self.bytes.extend((s.len() as u32 + 1).to_le_bytes());
        self.bytes.extend(s.as_bytes());
        self.bytes.push(0);
        self.count += 1;
        self.count - 1
    }
}

/// A compiled chunk of our own bytes: the header of the ROM's chunks and one main function.
fn chunk(constants: &Constants, code: &[u32]) -> Vec<u8> {
    let mut b = b"\x1bLua".to_vec();
    b.extend([0x50, 1, 4, 4, 4, 6, 8, 9, 9, 4]);
    b.extend(31_415_926i32.to_le_bytes());
    b.extend(8u32.to_le_bytes());
    b.extend(b"=(none)\0");
    b.extend(0u32.to_le_bytes());
    b.extend([0, 0, 0, 48]);
    b.extend([0; 12]);
    b.extend(constants.count.to_le_bytes());
    b.extend(&constants.bytes);
    b.extend(0u32.to_le_bytes());
    b.extend((code.len() as u32).to_le_bytes());
    b.extend(code.iter().flat_map(|i| i.to_le_bytes()));
    b
}

/// A chunk that sets global `name` to an empty table.
fn empty_table_chunk(name: &str) -> Vec<u8> {
    let mut k = Constants::default();
    let name = k.string(name);
    chunk(
        &k,
        &[
            abx(NEWTABLE, 0, 0),
            abx(SETGLOBAL, 0, name),
            RETURN | (1 << 15),
        ],
    )
}

/// A chunk setting global `Track` to these rows, in the shape of the ROM's scenes: each row is built in registers, 32 rows
/// per SETLIST.
fn track_chunk(environment: u8, rows: &[Row]) -> Vec<u8> {
    let whole = |r: &Row| [r.cell[0], r.cell[1], r.cell[2]].map(|c| i32::from(c) << 12);
    let raw: Vec<(Row, [i32; 3])> = rows.iter().map(|r| (*r, whole(r))).collect();
    track_chunk_raw(environment, &raw)
}

/// [`track_chunk`] with the cells as raw fx32 numbers.
fn track_chunk_raw(environment: u8, rows: &[(Row, [i32; 3])]) -> Vec<u8> {
    let fx = |v: u8| i32::from(v) << 12;
    let header = [
        ("Environment", vec![fx(environment)]),
        ("TimeOfDay", vec![fx(1)]),
        ("AuthorTime", vec![0x12345]),
        ("LapCount", vec![fx(1)]),
    ];
    let pieces = rows.iter().map(|(r, cell)| {
        let mut n = vec![fx(r.id), fx(r.rotation)];
        n.extend(cell);
        ("TrackPiece", n)
    });
    let total = header.len() + rows.len();
    let mut k = Constants::default();
    let mut code = vec![abx(NEWTABLE, 0, 0)];
    for (i, (kind, numbers)) in header.into_iter().chain(pieces).enumerate() {
        let r = 1 + (i % 32) as u32;
        code.push(abx(NEWTABLE, r, 0));
        code.push(abx(LOADK, r + 1, k.string(kind)));
        for (j, n) in numbers.iter().enumerate() {
            code.push(abx(LOADK, r + 2 + j as u32, k.number(*n)));
        }
        code.push(abx(SETLIST, r, numbers.len() as u32));
        if i % 32 == 31 || i + 1 == total {
            code.push(abx(SETLIST, 0, i as u32));
        }
    }
    code.push(abx(SETGLOBAL, 0, k.string("Track")));
    code.push(RETURN | (1 << 15));
    chunk(&k, &code)
}

fn start_id(e: Environment, rng: &mut Rng) -> u8 {
    let roles = &library().catalog.env(e).roles;
    let ids: Vec<u8> = roles.start.iter().chain(&roles.multilap).copied().collect();
    ids[rng.below(ids.len() as u32) as usize]
}

/// Pieces of a few kinds packed into a small block of the grid, so that same-id neighbours, overlaps, pillars and (Rally)
/// pieces 45 and 57 meet; footprints may stick out of the grid, which both sides must refuse.
fn random_rows(e: Environment, rng: &mut Rng) -> Vec<Row> {
    let catalog = library().catalog.env(e);
    let all: Vec<u8> = catalog.pieces.keys().copied().collect();
    let combos: Vec<u8> = catalog
        .pieces
        .values()
        .filter(|p| p.combo_parts.is_some())
        .map(|p| p.id)
        .collect();
    let mut kinds: Vec<u8> = (0..1 + rng.below(5))
        .map(|_| all[rng.below(all.len() as u32) as usize])
        .collect();
    if e == Environment::Rally {
        kinds.extend([45, 57, 57]);
        kinds.push(combos[rng.below(combos.len() as u32) as usize]);
    }
    let low = 2 + rng.below(8) as u8;
    let span = 2 + rng.below(8);
    let mut rows = vec![Row {
        id: start_id(e, rng),
        rotation: rng.below(4) as u8,
        cell: [low + 1, rng.below(4) as u8, low + 1],
    }];
    for _ in 0..rng.below(100) {
        let top = if rng.below(4) == 0 { 18 } else { 6 };
        rows.push(Row {
            id: kinds[rng.below(kinds.len() as u32) as usize],
            rotation: rng.below(4) as u8,
            cell: [
                low + rng.below(span) as u8,
                rng.below(top) as u8,
                low + rng.below(span) as u8,
            ],
        });
    }
    // The start piece at a random place in the file order.
    let at = rng.below(rows.len() as u32) as usize;
    rows.swap(0, at);
    rows
}

/// Many pieces of one wide kind overlapping in a small area: each keeps a few cells, so one touches many of its kind and
/// the variants go up (the ROM's highest is 5).
fn dense_rows(e: Environment, rng: &mut Rng) -> Vec<Row> {
    let lib = library();
    let wide: Vec<u8> = lib
        .catalog
        .env(e)
        .pieces
        .values()
        .filter(|p| {
            lib.catalog
                .shape(p)
                .is_some_and(|s| s.sx() >= 3 && s.sz() >= 3)
        })
        .map(|p| p.id)
        .collect();
    let id = wide[rng.below(wide.len() as u32) as usize];
    let span = 5 + rng.below(3);
    let mut rows = vec![Row {
        id: start_id(e, rng),
        rotation: 0,
        cell: [2, 0, 2],
    }];
    rows.extend((0..60 + rng.below(66)).map(|_| Row {
        id,
        rotation: rng.below(4) as u8,
        cell: [
            9 + rng.below(span) as u8,
            rng.below(2) as u8,
            5 + rng.below(span) as u8,
        ],
    }));
    rows
}

/// A Rally piece 45 at row `height` over a column of 57s up to row `top` (none for `None`), the 45 first in the file.
fn column_45_on_57(height: u8, top: Option<u8>, rotation: u8, rng: &mut Rng) -> Vec<Row> {
    let mut rows = vec![Row {
        id: 45,
        rotation,
        cell: [9, height, 9],
    }];
    if let Some(top) = top {
        for y in 0..=top {
            rows.push(Row {
                id: 57,
                rotation,
                cell: [9, y, 9],
            });
        }
    }
    rows.push(Row {
        id: start_id(Environment::Rally, rng),
        rotation: 0,
        cell: [16, 0, 3],
    });
    rows
}

/// The catalog scripts and the names of every file, for sessions over generated tables.
fn base_files() -> &'static Files {
    static F: OnceLock<Files> = OnceLock::new();
    F.get_or_init(|| {
        vfs_files(|p| {
            p.starts_with("scripts/config/tracks.")
                || (p.starts_with("scripts/screens/") && p.ends_with(".luac"))
                || p.ends_with(".hzc")
        })
    })
}

/// The start of a placed track, both ways; the respawn point.
fn same_start(what: &str, g: &TrackGame<'_>, p: &Placement) -> [i32; 3] {
    let start = library()
        .start(p, &|b| Ok(mesh(&b.hzc_path).clone()))
        .unwrap_or_else(|e| panic!("{what}: start: {e}"))
        .expect("a start piece");
    let s = g.start().unwrap();
    assert_eq!(s.respawn_position, start.point.point, "{what}: S");
    assert_eq!(s.respawn_direction, start.point.direction, "{what}: D");
    assert_eq!(s.matrix, start.matrix.m, "{what}: start matrix");
    assert_eq!(s.shapes as usize, 1 + start.bodies.len(), "{what}: shapes");
    start.point.point
}

/// Whether both sides refused a table for a cell outside the grid.
fn both_outside(core: &TrackError, game: &OracleError) -> bool {
    matches!((core, game), (TrackError::Placement { reason, .. }, OracleError::TracksFault(why))
        if reason.contains("outside the grid") && why.contains("outside the 20 x 20 x 20"))
}

struct Generated {
    source: Setup,
    path: String,
    chunk: Vec<u8>,
}

/// Runs generated tables through both; every table is either placed identically or refused by both for a cell outside the
/// grid. Returns (placed, refused) and what was compared.
fn run_generated(tables: Vec<(Environment, Vec<Row>)>) -> (usize, usize, Compared, Vec<Placement>) {
    let mut files = base_files().clone();
    let generated: Vec<Generated> = tables
        .into_iter()
        .enumerate()
        .map(|(i, (e, rows))| {
            // Track numbers no built-in race has.
            let number = 100 + i as i32;
            let path = format!("scenes/{}/easy/{number}.dcsc", tracks::env_short(e));
            Generated {
                source: Setup {
                    mode: 3,
                    difficulty: i32::from(Difficulty::Easy.index()),
                    track_number: number,
                    environment: e.index() as i32,
                    time_of_day: 1,
                    random: 0,
                },
                path,
                chunk: track_chunk(e.index() as u8, &rows),
            }
        })
        .collect();
    files.extend(
        generated
            .iter()
            .map(|t| (t.path.clone(), Some(t.chunk.clone()))),
    );
    let files = TrackFiles::new(files, sine_table()).unwrap();
    assert_eq!(files.refused(), []);
    assert_eq!(files.track_tables(), generated.len());
    let vfs = vfs();
    let exists = tracks::vfs_model_exists(&vfs);
    let mut g = open(&files);
    let mut n = Compared::default();
    let (mut refused, mut placements) = (0, Vec::new());
    let mut rng = Rng(0xD209);
    let mut drops = Drops::default();
    for t in &generated {
        let core = library().place_chunk(&t.path, &t.chunk, PlaceOptions::default(), &exists);
        g.begin(t.source).unwrap();
        let game = g.load_race();
        match (core, game) {
            (Ok((_, p)), Ok(())) => {
                g.restart()
                    .unwrap_or_else(|e| panic!("{}: restart: {e}", t.path));
                same_placement(&t.path, &g, &p, &mut n);
                let start = same_start(&t.path, &g, &p);
                drops.sample(&t.path, &g, start, &p, &mut rng, 40);
                placements.push(p);
            }
            (Err(a), Err(b)) if both_outside(&a, &b) => refused += 1,
            (core, game) => panic!(
                "{}: tmds-core {:?}, game {game:?}",
                t.path,
                core.map(|(_, p)| p.pieces.len())
            ),
        }
    }
    drops.check();
    assert!(drops.total > 0);
    (generated.len() - refused, refused, n, placements)
}

/// 600 random tables; the seed is fixed, so they are.
fn random_tables() -> Vec<(Environment, Vec<Row>)> {
    let mut rng = Rng(0x0057_0045);
    (0..600)
        .map(|i| {
            // Rally twice as often: pillars, the 57-first order and the 45-on-57 rule are its own.
            let e = [
                Environment::Stadium,
                Environment::Rally,
                Environment::Desert,
                Environment::Rally,
            ][i % 4];
            let rows = if i % 10 == 9 {
                dense_rows(e, &mut rng)
            } else {
                random_rows(e, &mut rng)
            };
            (e, rows)
        })
        .collect()
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn placement_agrees_on_generated_tracks() {
    built();
    let (placed, refused, n, placements) = run_generated(random_tables());
    let max_dup = placements.iter().map(Placement::max_dup_index).max();
    let exhausted = placements
        .iter()
        .flat_map(|p| &p.pieces)
        .filter(|p| p.dup.outcome == tracks::DupOutcome::Exhausted)
        .count();
    let rebuilt = placements
        .iter()
        .flat_map(|p| &p.pieces)
        .filter(|p| p.pillar_rebuilds > 0)
        .count();
    let shortened = placements
        .iter()
        .flat_map(|p| &p.pieces)
        .filter(|p| p.pillar_rebuilds > 0 && p.pillars.first().is_some_and(|q| q.base > 0))
        .count();
    eprintln!(
        "generated: {placed} tables placed, {refused} refused by both (cells outside the grid); {n:?}; highest dup \
         {max_dup:?}, {exhausted} exhausted; pillars rebuilt over 57s: {rebuilt}, shortened: {shortened}"
    );
    // The seed is fixed, so the tables are.
    assert_eq!((placed, refused), (507, 93));
    assert_eq!(
        n,
        Compared {
            tracks: 507,
            pieces: 26_469,
            raised: 14_388,
            low_models: 24_845,
            pillar_parts: 7885,
            dup_nonzero: 6010,
            phantom_reads: 9_565_415,
            checkpoints: 996,
            finish_lines: 644,
        }
    );
    assert_eq!((rebuilt, shortened), (375, 70));
    // A piece whose neighbours take all nine variants would need far more neighbours of its kind than 126 pieces give
    // here; that branch (no variant, index 0) is not exercised.
    assert_eq!((max_dup, exhausted), (Some(6), 0));
}

/// Every height of a 45 with every column of 57s below it: (row of the 45, highest row of the 57s).
fn column_cases() -> Vec<(u8, Option<u8>)> {
    let mut cases = Vec::new();
    for height in 0..=17u8 {
        cases.push((height, None));
        cases.extend((0..height).map(|top| (height, Some(top))));
    }
    cases
}

fn column_tables(cases: &[(u8, Option<u8>)]) -> Vec<(Environment, Vec<Row>)> {
    let mut rng = Rng(0x4539);
    cases
        .iter()
        .enumerate()
        .map(|(i, &(h, top))| {
            (
                Environment::Rally,
                column_45_on_57(h, top, (i % 4) as u8, &mut rng),
            )
        })
        .collect()
}

/// The Rally rule for a 45 above a 57 column, every height and gap: the ROM only has gaps of 0, where no pillar is left.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn pillars_of_45_on_57_agree_for_every_height_and_gap() {
    built();
    let cases = column_cases();
    let (placed, refused, _, placements) = run_generated(column_tables(&cases));
    assert_eq!((placed, refused), (cases.len(), 0));
    // What the comparison covered, by the pillars left: a full stack, a shortened one, none.
    let mut left: BTreeMap<&str, usize> = BTreeMap::new();
    for (p, (height, top)) in placements.iter().zip(&cases) {
        let piece = p.pieces.iter().find(|p| p.id == 45).unwrap();
        let cells: u32 = piece.pillars.iter().map(|q| u32::from(q.height)).sum();
        let base = piece.pillars.first().map(|q| q.base);
        *left
            .entry(match base {
                None => "none",
                Some(0) => "full",
                Some(_) => "shortened",
            })
            .or_default() += 1;
        if let Some(b) = base.filter(|&b| b > 0) {
            // The scan stops at the highest cell a 57 holds in the column (a 57 is more than one cell tall).
            let highest = (0..i32::from(*height))
                .rev()
                .find(|&y| {
                    let cell = usize::from(p.grid.get(9, y, 9).unwrap());
                    p.pieces.get(cell).is_some_and(|q| q.id == 57)
                })
                .expect("a 57 in the column");
            assert_eq!(b, highest + 1, "height {height}, 57s to {top:?}");
            assert_eq!(cells as i32, i32::from(*height) - b);
        }
    }
    eprintln!("45 on 57: {} columns identical: {left:?}", cases.len());
    assert_eq!(
        left,
        BTreeMap::from([("full", 15), ("none", 78), ("shortened", 78)])
    );
}

// ---- the editor's route: a known limit of tmds-core ----

/// The pillars the game makes for a Rally 45 in the editor's modes when `raceTrackFillGrid` rebuilds them:
/// `trackPieceCreatePillars` scans the editor's finished grid (whose cells hold what `race.grid` holds) down from the 45 for
/// the first 57.
fn pillars_from_finished_grid(
    race: &Placement,
    q: &PlacedPiece,
    exists: &dyn Fn(&str) -> bool,
) -> Vec<Pillar> {
    let [x, height, z] = v3(q.grid_pos);
    let below = (0..=height).rev().find_map(|y| {
        let piece = race
            .pieces
            .get(usize::from(race.grid.get(x, y, z).unwrap()))?;
        (piece.id == tracks::RALLY_FIRST_ID).then_some((y, piece.position[1]))
    });
    let (mut base, cells) = match below {
        None => (0, height),
        Some((y, top)) => {
            if y == 1 || top + tracks::CELL_Y >= q.position[1] || height - y == 1 {
                return Vec::new();
            }
            (y + 1, height - y - 1)
        }
    };
    let catalog = &library().catalog;
    let parts = catalog.env(race.environment).pieces[&q.id]
        .combo_parts
        .expect("a 45 has pillars");
    let mut out = Vec::new();
    for bit in (0..4u8).filter(|bit| cells >> bit & 1 == 1) {
        let part = &catalog.env(race.environment).pieces[&parts[usize::from(bit)]];
        let mut position = q.position;
        position[1] = base * tracks::CELL_Y + tracks::BASE_Y;
        let raised = position[1] > tracks::RAISED_ABOVE && part.name2.is_some();
        let name = if raised { &part.name2 } else { &part.name1 };
        let model = format!(
            "Tracks/{}/{}",
            tracks::env_short(race.environment),
            name.as_deref().expect("a model name")
        );
        let low = tmds_core::pieces::low_model(&model);
        let mut matrix = q.matrix;
        matrix.m[3] = tracks::fx::add3(position, catalog.model_offset(part, q.rotation));
        out.push(Pillar {
            id: part.id,
            bit,
            base,
            height: 1 << bit,
            position,
            raised,
            low_model: exists(&low).then_some(low),
            model,
            matrix,
            collision_name: None,
        });
        base += 1 << bit;
    }
    out
}

/// Whether the editor's route differs for this piece at all: a Rally 45 above a 57.
fn is_45_over_57(race: &Placement, q: &PlacedPiece) -> bool {
    let is = race.environment == Environment::Rally
        && q.id == tracks::RALLY_PILLAR_STOP_ID
        && !q.cells_over_57.is_empty();
    assert_eq!(is, q.pillar_rebuilds > 0);
    is
}

/// What the game makes of a track loaded through the editor's grid, from tmds-core's placement of it as a race. Two rules:
///
/// 1. `editorGridAddPiece` has applied the 45-over-57 rule before `raceTrackFillGrid` runs. A 45 it left without pillars gets
///    no pillar layers in the race's grid.
/// 2. `raceTrackFillGrid` rebuilds the pillars of the others from the editor's finished grid
///    ([`pillars_from_finished_grid`]).
///
/// The collision variants then follow from the grid (tracks.md 3.5). Everything else stays.
fn as_the_editor_loads_it(race: &Placement, exists: &dyn Fn(&str) -> bool) -> Placement {
    let mut p = race.clone();
    p.grid = Grid::default();
    let cell = |[x, y, z]: [u8; 3]| (usize::from(y) * 20 + usize::from(x)) * 20 + usize::from(z);
    for (i, q) in race.pieces.iter().enumerate() {
        let over = is_45_over_57(race, q);
        if over && q.pillars.is_empty() {
            p.pieces[i].pillar_cells.clear();
        } else if over {
            p.pieces[i].pillars = pillars_from_finished_grid(race, q, exists);
        }
        for &c in p.pieces[i].pillar_cells.iter().chain(&q.footprint_cells) {
            p.grid.cells[cell(c)] = i as u8;
        }
    }
    // The game picks the variants in piece order; until then a piece has 0.
    for q in &mut p.pieces {
        q.dup.index = 0;
    }
    for i in 0..p.pieces.len() {
        let (id, y) = (p.pieces[i].id, p.pieces[i].grid_pos[1]);
        let mut seen = [false; tracks::DUP_SLOTS];
        let (mut found, mut empty) = (false, 0);
        for x in 0..20u8 {
            for z in 0..20u8 {
                let here = p.grid.cells[cell([x, y, z])];
                empty += u32::from(here == Grid::EMPTY);
                // Index 0 is skipped (the game takes it for an empty cell).
                if i == 0 || usize::from(here) != i {
                    continue;
                }
                let (x0, z0) = (x.saturating_sub(1), z.saturating_sub(1));
                for a in x0..=(x0 + 2).min(19) {
                    for b in z0..=(z0 + 2).min(19) {
                        let other = usize::from(p.grid.cells[cell([a, y, b])]);
                        if other != i && p.pieces.get(other).is_some_and(|o| o.id == id) {
                            found = true;
                            seen[usize::from(p.pieces[other].dup.index)] = true;
                        }
                    }
                }
            }
        }
        let index = if found {
            seen.iter().position(|s| !s).expect("a free variant") as u8
        } else {
            0
        };
        let q = &mut p.pieces[i];
        q.dup.index = index;
        q.dup.phantom.reads = if q.dup.same_id == 1 { 0 } else { empty };
        let name = |model: &str| Some(format!("{model}{index}_dup"));
        q.collision_name = name(&q.model);
        for part in &mut q.pillars {
            part.collision_name = name(&part.model);
        }
    }
    p
}

/// Two Rally tables by hand: a 57 with nothing below it but its own pillars, where the editor's route and the race's agree; and
/// the smallest case of rule 2, a 57 whose cells a later piece takes.
fn tables_by_hand() -> Vec<(Environment, Vec<Row>)> {
    let row = |id, cell| Row {
        id,
        rotation: 0,
        cell,
    };
    let start = row(31, [16, 0, 3]);
    let high = vec![start, row(57, [9, 4, 9]), row(45, [9, 6, 9])];
    let taken = vec![
        start,
        row(57, [9, 1, 9]),
        row(45, [9, 6, 9]),
        row(1, [9, 1, 9]),
        row(1, [9, 2, 9]),
    ];
    [high, taken].map(|rows| (Environment::Rally, rows)).into()
}

/// A piece's pillars: (bottom row, bit of the height) per part.
fn pillar_shape(q: &PlacedPiece) -> Vec<(i32, u8)> {
    q.pillars.iter().map(|k| (k.base, k.bit)).collect()
}

/// The pillars of the one piece 45.
fn pillars_of_45(p: &Placement) -> Vec<(i32, u8)> {
    pillar_shape(p.pieces.iter().find(|q| q.id == 45).expect("a 45"))
}

/// How a track loaded through the editor's grid differs from the same track loaded as a race.
#[derive(Debug, Default, PartialEq, Eq)]
struct EditorDifferences {
    placed: usize,
    refused: usize,
    /// Rule 1: cells, and the tables they are in; the collision variants that follow.
    cells: usize,
    cell_tables: usize,
    dups: usize,
    dup_tables: usize,
    /// Rule 2: 45s with other pillars.
    pillars: usize,
    pillar_tables: usize,
}

/// A known limit of tmds-core, pinned: it models a track as it is raced, and a table with a Rally 45 above a 57 loaded through
/// the editor's grid (modes 6 and 7) can differ from that. The game's result must be the race's with the two rules of
/// [`as_the_editor_loads_it`] applied, in every field [`same_placement`] compares, so any other difference fails.
/// The ROM's tables of this route are in [`placement_agrees_on_every_rom_track`], where they equal the race's.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn editor_route_differs_only_for_45_over_57() {
    built();
    // The two by hand as raced: run_generated compares the game's raceTrackLoad with tmds-core.
    let (placed, refused, _, placements) = run_generated(tables_by_hand());
    assert_eq!((placed, refused), (2, 0));
    let raced: Vec<_> = placements.iter().map(pillars_of_45).collect();
    assert_eq!(raced, [vec![], vec![(3, 0), (4, 1)]]);

    let mut tables = random_tables();
    tables.extend(column_tables(&column_cases()));
    tables.extend(tables_by_hand());
    let mut files = base_files().clone();
    let named: Vec<(String, Environment, Vec<u8>)> = tables
        .iter()
        .enumerate()
        .map(|(i, (e, rows))| {
            let name = format!("{}/easy/{}", tracks::env_short(*e), 100 + i);
            (name, *e, track_chunk(e.index() as u8, rows))
        })
        .collect();
    files.extend(
        named
            .iter()
            .map(|(name, _, chunk)| (format!("scenes/{name}.dcsc"), Some(chunk.clone()))),
    );
    let files = TrackFiles::new(files, sine_table()).unwrap();
    assert_eq!(files.refused(), []);
    let vfs = vfs();
    let exists = tracks::vfs_model_exists(&vfs);
    let mut g = open(&files);
    for mode in [6, 7] {
        let mut d = EditorDifferences::default();
        let mut by_hand = Vec::new();
        for (i, (name, e, chunk)) in named.iter().enumerate() {
            let what = format!("mode {mode}, {name}");
            let core = library().place_chunk(
                &format!("scenes/{name}.dcsc"),
                chunk,
                PlaceOptions::default(),
                &exists,
            );
            g.begin(Setup {
                mode,
                difficulty: i32::from(Difficulty::Easy.index()),
                track_number: 0,
                environment: e.index() as i32,
                time_of_day: 1,
                random: 0,
            })
            .unwrap();
            let race = match (core, g.load_editor(name)) {
                (Ok((_, p)), Ok(())) => p,
                (Err(a), Err(b)) if both_outside(&a, &b) => {
                    d.refused += 1;
                    continue;
                }
                (core, game) => panic!("{what}: tmds-core {:?}, game {game:?}", core.is_ok()),
            };
            g.restart()
                .unwrap_or_else(|e| panic!("{what}: restart: {e}"));
            let editor = as_the_editor_loads_it(&race, &exists);
            same_placement(&what, &g, &editor, &mut Compared::default());
            same_start(&what, &g, &editor);
            assert!(g.pieces().unwrap().iter().all(|p| p.fixed == (mode == 7)));

            // Where that is not the race's placement, and that it is only what the two rules say.
            d.placed += 1;
            let cells: Vec<u8> = (race.grid.cells.iter().zip(&editor.grid.cells))
                .filter(|(a, b)| a != b)
                .map(|(a, _)| *a)
                .collect();
            for &holder in &cells {
                let q = &race.pieces[usize::from(holder)];
                assert!(is_45_over_57(&race, q) && q.pillars.is_empty(), "{what}");
            }
            let pairs = || race.pieces.iter().zip(&editor.pieces);
            let dups = pairs().filter(|(a, b)| a.dup.index != b.dup.index).count();
            assert!(dups == 0 || !cells.is_empty(), "{what}: dup without rule 1");
            let mut pillars = 0;
            for (a, _) in pairs().filter(|(a, b)| pillar_shape(a) != pillar_shape(b)) {
                pillars += 1;
                // Only with overlapping pieces: another piece holds a cell a 57 wrote, below the 45.
                let taken = race.overlaps.iter().any(|o| {
                    let id = |k: &usize| race.pieces[*k].id;
                    [o.cell[0], o.cell[2]] == [a.grid_pos[0], a.grid_pos[2]]
                        && o.cell[1] < a.grid_pos[1]
                        && o.pieces.iter().any(|k| id(k) == tracks::RALLY_FIRST_ID)
                        && o.pieces.last().map(id) != Some(tracks::RALLY_FIRST_ID)
                });
                assert!(is_45_over_57(&race, a) && taken, "{what}: {a:?}");
            }
            d.cells += cells.len();
            d.cell_tables += usize::from(!cells.is_empty());
            d.dups += dups;
            d.dup_tables += usize::from(dups > 0);
            d.pillars += pillars;
            d.pillar_tables += usize::from(pillars > 0);
            if i + 2 >= named.len() {
                by_hand.push((pillars_of_45(&race), pillars_of_45(&editor)));
            }
        }
        eprintln!(
            "editor's route, mode {mode}: {d:?}, all as the two rules for a 45 over a 57 say"
        );
        assert_eq!(
            d,
            EditorDifferences {
                placed: 680,
                refused: 93,
                cells: 227,
                cell_tables: 52,
                dups: 33,
                dup_tables: 16,
                pillars: 25,
                pillar_tables: 19,
            }
        );
        // As raced (the game's own, above) and through the editor's grid.
        assert_eq!(
            by_hand,
            [
                (raced[0].clone(), vec![]),
                (raced[1].clone(), vec![(1, 0), (2, 2)])
            ]
        );
    }
}

/// Negative control: the sine table really is the one given at run time. With the cosine of table entry 1023 (rotation 1)
/// changed, exactly the pieces and parts of rotation 1 get another matrix.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_wrong_sine_entry_is_noticed() {
    built();
    let mut sine = sine_table().to_vec();
    sine[1023 * 4 + 2] ^= 1;
    let mut files = base_files().clone();
    let t = &core_tracks()[0];
    let chunk = vfs().read_path(&t.path).unwrap().into_owned();
    for (p, d) in &mut files {
        if p.eq_ignore_ascii_case(&t.path) {
            *d = Some(chunk.clone());
        }
    }
    let files = TrackFiles::new(files, &sine).unwrap();
    let mut g = open(&files);
    game_load(&mut g, &t.source, &t.table, 0);
    let (mut same, mut different) = (0, 0);
    for (a, b) in g.pieces().unwrap().iter().zip(&t.placement.pieces) {
        assert_eq!(a.matrix != b.matrix.m, b.rotation == 1, "{b:?}");
        if b.rotation == 1 {
            different += 1;
        } else {
            same += 1;
        }
    }
    assert!(same > 0 && different > 0, "{same} {different}");
}

/// The gate and the guards refuse, and say why; nothing here reaches a comparison.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn gates_refuse_what_the_game_cannot_take() {
    built();
    let start = Row {
        id: 4,
        rotation: 0,
        cell: [9, 0, 9],
    };
    let table = |rows: &[Row]| track_chunk(0, rows);
    let mut files = base_files().clone();
    let piece = |id, rotation, x| Row {
        id,
        rotation,
        cell: [x, 0, 9],
    };
    let too_many = vec![start; 128];
    let catalog = &library().catalog;
    let wide = catalog
        .env(Environment::Stadium)
        .pieces
        .values()
        .find(|p| catalog.shape(p).is_some_and(|s| s.sx() >= 3))
        .expect("a wide piece")
        .id;
    for (n, chunk) in [
        (1, table(&[start, piece(1, 4, 9)])),
        (2, table(&[start, piece(1, 0, 20)])),
        (3, table(&too_many)),
        (4, table(&[start, piece(250, 0, 9)])),
        (5, table(&[piece(1, 0, 9)])),
        (6, track_chunk(3, &[start])),
        // 9.5 and 19.5: raceTrackGetPieceAt rounds, so 19.5 would index row 20.
        (8, track_chunk_raw(0, &[(start, [0x9800, 0, 0x9000])])),
        (9, track_chunk_raw(0, &[(start, [0x9000, 0, 0x13800])])),
        // LuaRef::first on an empty table leaves Lua's stack below its start.
        (10, empty_table_chunk("Track")),
        // A piece whose footprint leaves the grid.
        (11, table(&[start, piece(wide, 0, 0)])),
    ] {
        files.push((format!("scenes/sta/easy/{}.dcsc", 100 + n), Some(chunk)));
    }
    let files = TrackFiles::new(files, sine_table()).unwrap();
    let refused: Vec<&str> = files.refused().iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(
        refused,
        [1, 2, 3, 6, 8, 9, 10].map(|n| format!("scenes/sta/easy/{}.dcsc", 100 + n))
    );
    let mut g = open(&files);
    let at = |n: i32| Setup {
        mode: 1,
        difficulty: 1,
        track_number: 100 + n,
        environment: 0,
        time_of_day: 1,
        random: 0,
    };
    for n in [1, 4, 7, 8, 9, 10] {
        g.begin(at(n)).unwrap();
        assert!(
            matches!(g.load_race(), Err(OracleError::TracksRejected(_))),
            "{}: refused, unknown id, or missing",
            100 + n
        );
    }
    // The glue's guard, on both ways into the race: raceTrackFillGrid's cells and editorGridAddPiece's.
    let outside = |r| matches!(r, Err(OracleError::TracksFault(why)) if why.contains("outside the 20 x 20 x 20"));
    g.begin(at(11)).unwrap();
    assert!(outside(g.load_race()));
    for mode in [6, 7] {
        g.begin(Setup { mode, ..at(11) }).unwrap();
        assert!(outside(g.load_editor("sta/easy/111")), "mode {mode}");
    }
    g.begin(at(5)).unwrap();
    g.load_race().unwrap();
    assert!(
        matches!(g.restart(), Err(OracleError::TracksRejected(_))),
        "no start piece"
    );
    // Out of order.
    assert!(g.load_race().is_err() && g.start().is_err());
    g.begin(at(5)).unwrap();
    assert!(g.state().is_err() && g.restart().is_err());
}

/// The files `call` needs, without `script`'s contents in three ways; each must be refused before any game code runs.
fn refused_without(script: &str, call: impl Fn(&mut TrackGame<'_>) -> Result<(), OracleError>) {
    built();
    let all = vfs_files(|p| {
        (p.starts_with("scripts/config/") || p.starts_with("scripts/screens/"))
            && p.ends_with(".luac")
    });
    let is_it = |p: &str| p.eq_ignore_ascii_case(script);
    let run = |files: Files| {
        let files = TrackFiles::new(files, sine_table()).unwrap();
        let refused = files.refused().iter().any(|(p, _)| is_it(p));
        let result = call(&mut open(&files));
        (refused, result)
    };
    let with = |data: Option<Vec<u8>>| -> Files {
        all.iter()
            .map(|(p, d)| (p.clone(), if is_it(p) { data.clone() } else { d.clone() }))
            .collect()
    };
    assert_eq!(all.iter().filter(|(p, _)| is_it(p)).count(), 1, "{script}");
    assert_eq!(
        run(all.clone()),
        (false, Ok(())),
        "{script}: with every file"
    );
    let missing = all.iter().filter(|(p, _)| !is_it(p)).cloned().collect();
    for (what, files, gate_refused) in [
        ("missing", missing, false),
        ("given by name only", with(None), false),
        ("not a chunk", with(Some(b"not a chunk".to_vec())), true),
        // Runs in Lua, but sets none of the globals the game reads; as a layout it is allowed and leaves an empty catalog,
        // which PieceData then does not fit.
        (
            "without its globals",
            with(Some(empty_table_chunk("other"))),
            !script.ends_with("Layout.luac"),
        ),
    ] {
        let (refused, result) = run(files);
        assert_eq!(
            refused, gate_refused,
            "{script} {what}: refused by the gate"
        );
        assert!(
            matches!(result, Err(OracleError::TracksRejected(_))),
            "{script} {what}: {result:?}"
        );
    }
}

fn begin_rally(g: &mut TrackGame<'_>) -> Result<(), OracleError> {
    g.begin(Setup {
        mode: 1,
        difficulty: 0,
        track_number: 0,
        environment: Environment::Rally.index() as i32,
        time_of_day: 1,
        random: 0,
    })
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_scene_needs_config_tracks() {
    refused_without("Scripts/config/tracks.luac", begin_rally);
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_scene_needs_the_piece_layout() {
    refused_without("Scripts/screens/ral/TrackPieceLayout.luac", begin_rally);
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_scene_needs_the_piece_data() {
    refused_without("Scripts/screens/ral/PieceData.luac", begin_rally);
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn targets_need_the_platform_progression() {
    refused_without("Scripts/config/PlatformProgression.luac", |g| {
        g.medal_targets(7, 0, 0).map(|_| ())
    });
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn targets_need_the_race_progression() {
    refused_without("Scripts/config/RaceProgression.luac", |g| {
        g.medal_targets(8, 0, 0).map(|_| ())
    });
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn targets_need_the_puzzle_progression() {
    refused_without("Scripts/config/PuzzleProgression.luac", |g| {
        g.medal_targets(8, 0, 0).map(|_| ())
    });
}

/// Tables the game walks with `LuaRef::first`, empty; and two paths that are one file to the game.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn empty_tables_and_double_paths_are_refused() {
    built();
    for (path, global) in [
        ("scripts/config/tracks.luac", "tracks"),
        ("scripts/screens/sta/trackpiecelayout.luac", "TopFolder"),
        ("scripts/screens/sta/trackpiecelayout.luac", "PillarList"),
        ("scenes/sta/easy/0.dcsc", "Track"),
    ] {
        let files = vec![(path.to_owned(), Some(empty_table_chunk(global)))];
        let files = TrackFiles::new(files, sine_table()).unwrap();
        assert!(
            matches!(files.refused(), [(_, why)] if why.contains("is empty")),
            "{path}: {:?}",
            files.refused()
        );
    }
    let twice = vec![("a/b.hzc".to_owned(), None), ("A\\B.hzc".to_owned(), None)];
    assert!(matches!(
        TrackFiles::new(twice, sine_table()),
        Err(OracleError::TracksRejected(_))
    ));
}

/// The glue's divider and square-root units against GBATEK, "DS Maths" (4000280h DIVCNT to 40002B8h SQRT_PARAM,
/// <https://problemkaputt.de/gbatek-ds-maths.htm>). The expected values are its rules worked out by hand: "DIV0: REMAIN=NUMER,
/// RESULT=+/-1 (with sign opposite of NUMER)", "-MAX/-1: RESULT=-MAX", and in 32bit/32bit mode "the upper 32bit of the
/// sign-expanded 32bit result are inverted" on both.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn divider_and_square_root_units_follow_gbatek() {
    use DivMode::{Div32By32, Div64By32, Div64By64};
    built();
    let min32 = i64::from(i32::MIN);
    for (mode, numer, denom, quotient, remainder) in [
        // Signed division; the remainder has the numerator's sign.
        (Div64By64, 7, 2, 3, 1),
        (Div64By64, -7, 2, -3, -1),
        (Div64By64, 7, -2, -3, 1),
        (Div64By64, -7, -2, 3, -1),
        (Div64By64, 1 << 56, 3, 24_019_198_012_642_645, 1),
        (Div64By32, -(1 << 40), 1 << 12, -(1 << 28), 0),
        (Div32By32, -100, 7, -14, -2),
        (Div64By64, 0, 5, 0, 0),
        // Division by zero.
        (Div64By64, 5, 0, -1, 5),
        (Div64By64, -5, 0, 1, -5),
        (Div64By32, 5, 0, -1, 5),
        (Div64By32, -5, 0, 1, -5),
        (Div32By32, 5, 0, 0x0000_0000_FFFF_FFFF, 5),
        (Div32By32, -5, 0, 0xFFFF_FFFF_0000_0001_u64 as i64, -5),
        // The largest negative number over -1.
        (Div64By64, i64::MIN, -1, i64::MIN, 0),
        (Div64By32, i64::MIN, -1, i64::MIN, 0),
        (Div32By32, min32, -1, 0x0000_0000_8000_0000, 0),
        // Not an overflow in the 64-bit modes.
        (Div64By32, min32, -1, 0x0000_0000_8000_0000, 0),
        // The 32-bit modes ignore the operands' upper words.
        (Div64By32, 10, 0x1_0000_0003, 3, 1),
        (Div32By32, 0x7_0000_000A, 3, 3, 1),
    ] {
        assert_eq!(
            divider_unit(mode, numer, denom).unwrap(),
            (quotient, remainder),
            "{mode:?}: {numer} / {denom}"
        );
    }
    // GBATEK gives 0 / 0 no sign; the glue takes the numerator as positive.
    assert_eq!(divider_unit(Div64By64, 0, 0).unwrap(), (-1, 0));

    // "Unsigned 64bit parameter, and unsigned 32bit result". The rounding (down) is the glue's reading.
    let mut params = vec![
        0,
        1,
        2,
        3,
        4,
        8,
        9,
        u64::MAX,
        1 << 63,
        1 << 62,
        (1 << 62) - 1,
    ];
    let mut rng = Rng(0x5151);
    for bits in 1..=64 {
        let v = (u64::from(rng.next()) << 32 | u64::from(rng.next())) >> (64 - bits);
        let r = v.isqrt();
        params.extend([v, r * r, (r * r).wrapping_sub(1)]);
    }
    for v in params {
        assert_eq!(u64::from(sqrt_unit(v).unwrap()), v.isqrt(), "sqrt {v}");
    }
}
