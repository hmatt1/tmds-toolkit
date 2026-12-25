//! Track corpus tests against the user's own ROM: the 123 `Track` tables placed as the game places them,
//! reproducing the census of `docs/formats/tracks.md` §6 (the per-track part as the pinned SHA-1 of a text generated
//! from the ROM), the generated sine table against the ROM's, and every file a track needs. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test tracks_corpus -- --include-ignored`. When included and
//! `TMDS_ROM` is missing they fail, never pass. No value read from the ROM is written into this file except the
//! counts and anomalies the spec states.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::lua;
use tmds_core::pieces::{Environment, Role, model_file};
use tmds_core::rom::Rom;
use tmds_core::tracks::{
    self, DropSurface, HudTime, Medals, PlaceOptions, TimeOfDay, Track, TrackKind, TrackLibrary,
    TrackSource, fx,
};
use tmds_core::vfs::Vfs;

fn env_path(var: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("{var} is not set: corpus tests need the ROM ({var}); see docs/development.md"),
    }
}

fn rom_bytes() -> &'static [u8] {
    static ROM: OnceLock<Vec<u8>> = OnceLock::new();
    ROM.get_or_init(|| {
        let path = env_path("TMDS_ROM");
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading TMDS_ROM {}: {e}", path.display()))
    })
}

fn rom() -> Rom<'static> {
    Rom::open(rom_bytes()).expect("TMDS_ROM is the supported ROM")
}

fn vfs() -> Vfs<'static> {
    static R: OnceLock<Rom<'static>> = OnceLock::new();
    let r = R.get_or_init(rom);
    Vfs::from_rom(r).expect("VFS")
}

fn library() -> &'static TrackLibrary {
    static L: OnceLock<TrackLibrary> = OnceLock::new();
    L.get_or_init(|| {
        TrackLibrary::from_rom(&rom(), &vfs()).unwrap_or_else(|e| panic!("library: {e}"))
    })
}

fn tracks() -> &'static Vec<Track> {
    static T: OnceLock<Vec<Track>> = OnceLock::new();
    T.get_or_init(|| {
        let vfs = vfs();
        TrackSource::with_track_table()
            .iter()
            .map(|s| {
                library()
                    .load(&vfs, s, PlaceOptions::default())
                    .unwrap_or_else(|e| panic!("{}: {e}", s.name()))
            })
            .collect()
    })
}

/// SHA-1 of [`census_text`] on the supported ROM. The text is one line per track; it is generated from the ROM and
/// never stored in the repository. When it was pinned it was byte for byte the table the spec's own census (a
/// separate Python emulation) had produced.
const CENSUS_SHA1: &str = "1f5492b81f5c54322400bf4ffd238e8f653b0a3a";
/// SHA-1 of [`medal_text`] on the supported ROM.
const MEDALS_SHA1: &str = "f34706bebdf2490fc68833d69216ed168e9c56fa";

/// Fails with the generated text when its SHA-1 is not the pinned one.
fn assert_pinned(what: &str, text: &str, want: &str) {
    let got = tmds_core::rom::sha1_hex(text.as_bytes());
    assert!(
        got == want,
        "{what}: SHA-1 {got}, pinned {want}. To find the changed line, diff the text below against what this test \
         prints on the last passing commit (change the pinned hash there to make it print).\n{text}"
    );
}

/// The tracks in the census order: races by environment, then difficulty and number; then platform, puzzle and
/// prebuild.
fn census_order() -> Vec<&'static Track> {
    let mut v: Vec<&Track> = tracks().iter().collect();
    v.sort_by_key(|t| {
        let s = &t.source;
        (s.kind, s.folder_environment, s.difficulty, s.number)
    });
    v
}

/// The canonical census: per track ``| `name` | columns.. |`` with the environment, time of day, laps (`1*`: no
/// `LapCount` row), author time (HUD form and raw), piece rows, inclusive grid bounds x / y / z, the start piece's
/// role, checkpoint pieces, raised pieces (with pillars, balloon/zeppelin), highest dup index and notes.
fn census_text() -> String {
    census_order()
        .iter()
        .map(|t| {
            format!(
                "| `{}` | {} |\n",
                t.source.name(),
                census_row(t).join(" | ")
            )
        })
        .collect()
}

/// Per track: name and medal values (raw), author first for races.
fn medal_text() -> String {
    census_order()
        .iter()
        .map(|t| {
            let values = match t.medals {
                Medals::Race {
                    author,
                    gold,
                    silver,
                    bronze,
                } => format!("{author} {gold:?} {silver:?} {bronze:?}"),
                Medals::Platform {
                    gold_retries,
                    silver_retries,
                    bronze_retries,
                } => [gold_retries, silver_retries, bronze_retries]
                    .map(|n| n.expect("a built-in goal").to_string())
                    .join(" "),
                Medals::Puzzle {
                    gold,
                    silver,
                    bronze,
                } => format!("{gold} {silver} {bronze}"),
                Medals::None => "-".to_owned(),
            };
            format!("{} {values}\n", t.source.name())
        })
        .collect()
}

fn env_col(e: Environment) -> &'static str {
    match e {
        Environment::Stadium => "Sta",
        Environment::Desert => "Des",
        Environment::Rally => "Ral",
    }
}

/// The columns of [`census_text`] after the name.
fn census_row(t: &Track) -> Vec<String> {
    let p = &t.placement;
    let tab = &t.table;
    let laps = if tab.has_lap_count_row {
        tab.lap_count.to_string()
    } else {
        format!("{}*", tab.lap_count)
    };
    let author = match tab.author_time {
        None => "(none)".to_owned(),
        Some(0) => "0".to_owned(),
        Some(raw) => format!("{} ({raw})", HudTime::from_raw(raw)),
    };
    let (lo, hi) = p.bounds().expect("bounds");
    let bounds = (0..3)
        .map(|a| format!("{}-{}", lo[a], hi[a]))
        .collect::<Vec<_>>()
        .join(" / ");
    let start = p.start.map(|s| &p.pieces[s]).expect("start piece");
    let start_role = if start.has_role(Role::Multilap) {
        "multilap"
    } else {
        "start"
    };
    let raised = p.pieces.iter().filter(|x| x.raised).count();
    let pillared = p.pieces.iter().filter(|x| x.pillar_layers).count();
    let balloons = p
        .pieces
        .iter()
        .filter(|x| {
            x.raised && {
                let m = x.model.to_ascii_lowercase();
                m.contains("/balloon") || m.contains("/zeppelin")
            }
        })
        .count();
    let mut raised_col = raised.to_string();
    if pillared > 0 {
        raised_col.push_str(&format!(" ({pillared} pillared)"));
    }
    if balloons > 0 {
        raised_col.push_str(&format!(", {balloons} balloon/zeppelin"));
    }
    let mut notes = Vec::new();
    if !tab.has_lap_count_row {
        notes.push("no `LapCount` row".to_owned());
    }
    if tab.author_time.is_none() {
        notes.push("no `AuthorTime` row".to_owned());
    }
    if start.has_role(Role::Multilap) && tab.lap_count == 1 {
        notes.push("multilap start, 1 lap".to_owned());
    }
    let mut by_claims: BTreeMap<usize, usize> = BTreeMap::new();
    for o in &p.overlaps {
        *by_claims.entry(o.pieces.len()).or_default() += 1;
    }
    for (claims, cells) in by_claims {
        let times = match claims {
            2 => "twice",
            3 => "three times",
            _ => "many times",
        };
        notes.push(if cells == 1 {
            format!("1 cell claimed {times}")
        } else {
            format!("{cells} cells claimed {times}")
        });
    }
    if p.finish.len() > 1 {
        notes.push(format!("{} finish pieces", p.finish.len()));
    }
    let over57: usize = p.pieces.iter().map(|x| x.cells_over_57.len()).sum();
    if over57 > 0 {
        notes.push(format!("{over57} pillar cells over piece 57"));
    }
    vec![
        env_col(tab.environment).to_owned(),
        tab.time_of_day.name().to_owned(),
        laps,
        author,
        p.pieces.len().to_string(),
        bounds,
        start_role.to_owned(),
        p.checkpoints.len().to_string(),
        raised_col,
        p.max_dup_index().to_string(),
        notes.join("; "),
    ]
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn sine_table_matches_the_rom() {
    let rom = rom();
    let h = rom.header();
    // The ARM9 binary is stored uncompressed at ROM 0x4000 and loads at 0x02000000 (§7 item 8).
    assert_eq!(h.arm9.rom_offset, 0x4000);
    assert_eq!(h.arm9.ram_address, 0x0200_0000);
    let arm9 = rom.arm9().expect("ARM9");
    let at = (0x020D_438C - 0x0200_0000) as usize;
    let table = &arm9[at..at + 16384];
    assert_eq!(&rom_bytes()[0xD838C..0xD838C + 16384], table);
    let generated = fx::sin_cos_table_bytes();
    let differing = table.iter().zip(&generated).filter(|(a, b)| a != b).count();
    assert_eq!(differing, 0, "bytes differing from the generated table");
    assert_eq!(tmds_core::rom::sha1_hex(table), fx::SIN_COS_TABLE_SHA1_HEX);
    eprintln!("sine table: 4096 pairs equal to the generated table");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn sources_match_the_vfs() {
    let vfs = vfs();
    let mut scenes = BTreeSet::new();
    for node in vfs.files() {
        let path = vfs.file_info(node).expect("file").path.to_ascii_lowercase();
        if path.starts_with("scenes/") && path.ends_with(".dcsc") {
            scenes.insert(path);
        }
    }
    assert_eq!(scenes.len(), 135);
    let ours: BTreeSet<String> = TrackSource::all()
        .iter()
        .filter(|s| s.kind != TrackKind::Prebuild)
        .map(|s| format!("scenes/{}.dcsc", s.name().to_ascii_lowercase()))
        .collect();
    assert_eq!(scenes, ours);
    let mut resolved = 0;
    let mut row_slots = 0;
    for s in TrackSource::all() {
        let path = tracks::resolve_script(&vfs, &s.name()).expect("script");
        let ev =
            tracks::evaluate_chunk(&path, &vfs.read_path(&path).expect("read")).expect("evaluate");
        if let Some(lua::Value::Table(t)) = ev.global(b"Track") {
            for (_, v) in ev.entries(t) {
                if let lua::Value::Table(row) = v {
                    let row = ev.table(row).expect("row");
                    row_slots = row_slots.max(row.array_size() + row.node_count());
                }
            }
        }
        assert_eq!(
            ev.global(b"Track").is_some(),
            s.has_track_table(),
            "{}",
            s.name()
        );
        if s.kind == TrackKind::PuzzleLayout {
            // Layouts define TopFolder and TP_/TPV_ globals only (§1.4).
            for (name, _) in ev.globals() {
                let n = String::from_utf8_lossy(name);
                assert!(
                    n == "TopFolder" || n.starts_with("TP_") || n.starts_with("TPV_"),
                    "{n}"
                );
            }
        }
        resolved += 1;
    }
    assert_eq!(resolved, 138);
    assert!(row_slots <= 8, "largest row table: {row_slots} slots");
    eprintln!("sources: 135 scenes + 3 prebuilds resolved; 123 Track tables, 15 layouts");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn census_reproduces_tracks_md() {
    let all = tracks();
    assert_eq!(all.len(), 123);
    let text = census_text();
    assert_eq!(text.lines().count(), 123);
    assert_pinned("census", &text, CENSUS_SHA1);

    // §6.1.
    let pieces: usize = all.iter().map(|t| t.placement.pieces.len()).sum();
    assert_eq!(pieces, 6478);
    let range = |k: TrackKind| {
        let n: Vec<usize> = all
            .iter()
            .filter(|t| t.source.kind == k)
            .map(|t| t.placement.pieces.len())
            .collect();
        (*n.iter().min().unwrap(), *n.iter().max().unwrap(), n.len())
    };
    assert_eq!(range(TrackKind::Race), (17, 114, 90));
    assert_eq!(range(TrackKind::Platform), (52, 126, 15));
    assert_eq!(range(TrackKind::Puzzle), (2, 47, 15));
    assert_eq!(range(TrackKind::Prebuild), (11, 11, 3));
    let all_pieces = || {
        all.iter()
            .flat_map(|t| t.placement.pieces.iter().map(move |p| (t, p)))
    };
    assert_eq!(all_pieces().filter(|(_, p)| p.raised).count(), 4238);
    assert_eq!(all_pieces().filter(|(_, p)| p.pillar_layers).count(), 773);
    assert!(
        all_pieces()
            .filter(|(_, p)| p.pillar_layers)
            .all(|(t, _)| t.table.environment == Environment::Rally)
    );
    let tod = |k: TrackKind| -> [usize; 3] {
        TimeOfDay::ALL.map(|d| {
            all.iter()
                .filter(|t| t.source.kind == k && t.table.time_of_day == d)
                .count()
        })
    };
    assert_eq!(tod(TrackKind::Race), [20, 54, 16]);
    assert_eq!(tod(TrackKind::Platform), [3, 12, 0]);
    assert_eq!(tod(TrackKind::Puzzle), [2, 13, 0]);
    assert_eq!(tod(TrackKind::Prebuild), [0, 3, 0]);
    let laps = |n: u8| {
        all.iter()
            .filter(|t| t.source.kind == TrackKind::Race && t.table.lap_count == n)
            .count()
    };
    assert_eq!([laps(1), laps(2), laps(3)], [66, 3, 21]);
    assert!(
        all.iter()
            .filter(|t| t.source.kind != TrackKind::Race)
            .all(|t| t.table.lap_count == 1)
    );
    // Platform and puzzle track n is environment n.
    for t in all {
        if matches!(t.source.kind, TrackKind::Platform | TrackKind::Puzzle) {
            assert_eq!(t.table.environment.index(), usize::from(t.source.number));
        }
        if let Some(e) = t.source.folder_environment {
            assert_eq!(t.table.environment, e, "{}", t.source.name());
        }
        assert!(!t.table.has_piece_before_environment());
    }
    // Every race has an author time, between 10 s and 2.5 minutes.
    let mut races = 0;
    for t in all.iter().filter(|t| t.source.kind == TrackKind::Race) {
        let time = t.table.author_time.expect("race author time");
        assert!((10 << 12..150 << 12).contains(&time), "{}", t.source.name());
        races += 1;
    }
    assert_eq!(races, 90);
    // Grid extent union 0..19 on each axis, highest piece row 17.
    let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
    for t in all {
        let (l, h) = t.placement.bounds().unwrap();
        for a in 0..3 {
            lo[a] = lo[a].min(l[a]);
            hi[a] = hi[a].max(h[a]);
        }
    }
    assert_eq!((lo, hi), ([0; 3], [19; 3]));
    assert_eq!(all_pieces().map(|(_, p)| p.cell[1]).max(), Some(17));
    assert_eq!(
        all.iter().map(|t| t.placement.max_dup_index()).max(),
        Some(5)
    );
    // Balloon or zeppelin raised: 29.
    let balloons = all_pieces()
        .filter(|(_, p)| {
            let m = p.model.to_ascii_lowercase();
            p.raised && (m.contains("/balloon") || m.contains("/zeppelin"))
        })
        .count();
    assert_eq!(balloons, 29);
    // Overlaps in exactly three tables; piece 45 over 57 in three tables, five pieces, all without pillars.
    let names = |f: &dyn Fn(&Track) -> bool| -> Vec<String> {
        all.iter()
            .filter(|t| f(t))
            .map(|t| t.source.name())
            .collect()
    };
    assert_eq!(
        names(&|t| !t.placement.overlaps.is_empty()),
        ["des/medium/0", "sta/extreme/1", "pla/easy/2"]
    );
    let over: Vec<(String, usize, usize, usize)> = all
        .iter()
        .filter_map(|t| {
            let hit: Vec<_> = t
                .placement
                .pieces
                .iter()
                .filter(|p| !p.cells_over_57.is_empty())
                .collect();
            (!hit.is_empty()).then(|| {
                (
                    t.source.name(),
                    hit.iter().map(|p| p.cells_over_57.len()).sum(),
                    hit.len(),
                    hit.iter().filter(|p| p.pillars.is_empty()).count(),
                )
            })
        })
        .collect();
    assert_eq!(
        over,
        [
            ("ral/bonus/4".to_owned(), 3, 1, 1),
            ("pla/easy/2".to_owned(), 8, 2, 2),
            ("pla/medium/2".to_owned(), 8, 2, 2),
        ]
    );
    let b4 = all
        .iter()
        .find(|t| t.source.name() == "ral/bonus/4")
        .unwrap();
    let p45 = b4
        .placement
        .pieces
        .iter()
        .find(|p| !p.cells_over_57.is_empty())
        .unwrap();
    assert_eq!((p45.cell, p45.rotation), ([11, 3, 9], 3));
    // Index-0 quirk: in 7 tables the piece at index 0 has a same-id neighbour.
    assert_eq!(
        names(&|t| t.placement.index0_has_same_id_neighbour).len(),
        7
    );
    // Start and finish: exactly one start-or-multilap piece per table; two finish pieces in three tables.
    for t in all {
        let starts = t
            .placement
            .pieces
            .iter()
            .filter(|p| p.has_role(Role::Start) || p.has_role(Role::Multilap))
            .count();
        assert_eq!(starts, 1, "{}", t.source.name());
        assert!(t.placement.checkpoints.len() <= 11);
        if t.table.lap_count > 1 {
            assert!(t.placement.pieces[t.placement.start.unwrap()].has_role(Role::Multilap));
        }
    }
    assert_eq!(
        names(&|t| t.placement.finish.len() == 2),
        ["ral/hard/2", "ral/hard/4", "des/bonus/2"]
    );
    // The phantom pieces[255] word can never be a main-RAM address on the ROM's tables.
    assert!(all.iter().all(|t| !t.placement.phantom_could_alias()));
    let phantom: u64 = all_pieces()
        .map(|(_, p)| u64::from(p.dup.phantom.reads))
        .sum();
    eprintln!(
        "census: 123 tables, {pieces} pieces, text SHA-1 {CENSUS_SHA1}; phantom pieces[255] reads modelled: {phantom}"
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn medals_follow_the_ghosts() {
    let all = tracks();
    let mut races = 0;
    for t in all {
        match (t.source.kind, t.medals) {
            (
                TrackKind::Race,
                Medals::Race {
                    author,
                    gold,
                    silver,
                    bronze,
                },
            ) => {
                let (g, s, b) = (gold.unwrap(), silver.unwrap(), bronze.unwrap());
                let a = u32::try_from(author).unwrap();
                assert!(a < g && g < s && s < b, "{}", t.source.name());
                // Gold is 0.02 to 14.29 s above the author time.
                let d = g - a;
                assert!((82..=58532).contains(&d), "{}: {d}", t.source.name());
                races += 1;
            }
            (TrackKind::Platform, m) => assert!(matches!(m, Medals::Platform { .. })),
            (TrackKind::Puzzle, m) => assert!(matches!(m, Medals::Puzzle { .. })),
            (TrackKind::Prebuild, m) => assert_eq!(m, Medals::None),
            (k, m) => panic!("{k:?} {m:?}"),
        }
    }
    assert_eq!(races, 90);
    assert_pinned("medals", &medal_text(), MEDALS_SHA1);
    let platform_zero = all
        .iter()
        .filter(|t| t.source.kind == TrackKind::Platform && t.table.author_time == Some(0))
        .count();
    assert_eq!(platform_zero, 12);
    eprintln!(
        "medals: 90 races with author < gold < silver < bronze; 15 platform, 15 puzzle targets"
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_puzzles_are_as_the_document_says() {
    // The table of `docs/studio/more-tracks.md` 3.2, row by row, and what the text around it says of all 15: whoever builds on it has nothing else to go by.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/studio/more-tracks.md"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let (_, table) = text.split_once("### 3.2 ").expect("the section");
    let (table, _) = table.split_once("### 3.3 ").expect("its end");
    let rows: Vec<Vec<&str>> = table
        .lines()
        .filter(|l| l.starts_with("| **"))
        .map(|l| l.split('|').map(str::trim).collect())
        .collect();
    let puzzles: Vec<&Track> = tracks()
        .iter()
        .filter(|t| t.source.kind == TrackKind::Puzzle)
        .collect();
    assert_eq!((rows.len(), puzzles.len()), (15, 15));
    let vfs = vfs();
    let mut starts: Vec<[i32; 3]> = Vec::new();
    for (row, t) in rows.iter().zip(&puzzles) {
        let name = t.source.name();
        let stock = library().puzzle_stock(&vfs, &t.source).unwrap();
        let blocks: usize = stock.iter().map(|s| usize::from(s.count)).sum();
        let given = t.table.pieces.len();
        let is = [
            format!("**{}**", t.source.display_suffix().expect("a name")),
            t.table.environment.name().to_owned(),
            given.to_string(),
            t.placement.checkpoints.len().to_string(),
            format!("{}, {blocks}", stock.len()),
        ];
        assert_eq!(row[1..6], is, "{name}");
        // A start and a finish, no multilap block, and one lap.
        let of = |role| {
            let pieces = t.placement.pieces.iter();
            pieces.filter(|p| p.has_role(role)).count()
        };
        let ends = [Role::Start, Role::Finish, Role::Multilap].map(of);
        assert_eq!((ends, t.table.lap_count), ([1, 1, 0], 1), "{name}");
        assert!(blocks + given <= 114 && blocks <= 104, "{name}");
        // Each kind once, in the order of the bar and without a gap.
        let slots: Vec<usize> = stock.iter().map(|s| s.slot.into()).collect();
        assert_eq!(slots, (0..stock.len()).collect::<Vec<_>>(), "{name}");
        let kinds: BTreeSet<u8> = stock.iter().map(|s| s.id).collect();
        assert_eq!(kinds.len(), stock.len(), "{name}");
        // Neither a start nor a finish nor a checkpoint can be built, and there is no 57 on which the pillars of a 45 could end (custom-tracks.md 2.3).
        let roles = &library().catalog.env(t.table.environment).roles;
        for role in [Role::Start, Role::Finish, Role::Multilap, Role::Checkpoint] {
            let mut all = kinds.iter();
            assert!(all.all(|id| !roles.get(role).contains(id)), "{name}");
        }
        let given = t.table.pieces.iter().map(|p| p.id);
        assert!(kinds.into_iter().chain(given).all(|id| id != 57), "{name}");
        // By where the car stands one knows which puzzle it is.
        let at = t.start.as_ref().expect("a start").matrix.m[3];
        let is_far = |o: &[i32; 3]| o.iter().zip(at).any(|(a, b)| a.abs_diff(b) > 4096);
        assert!(starts.iter().all(is_far), "{name}");
        starts.push(at);
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_file_a_track_needs_exists() {
    let vfs = vfs();
    let lib = library();
    let mut models = BTreeSet::new();
    let mut hzc = BTreeSet::new();
    for t in tracks() {
        models.extend(t.models().into_iter().map(|m| m.to_ascii_lowercase()));
        hzc.extend(
            t.collision_files()
                .into_iter()
                .map(|m| m.to_ascii_lowercase()),
        );
        // Every balloon/zeppelin variant exists.
        for v in 1..=2u8 {
            let alt = lib
                .place_chunk(
                    &t.path,
                    &vfs.read_path(&t.path).unwrap(),
                    PlaceOptions { balloon_variant: v },
                    &|_| false,
                )
                .unwrap()
                .1;
            for p in &alt.pieces {
                models.insert(p.model.to_ascii_lowercase());
            }
        }
    }
    let mut scene_models = BTreeSet::new();
    for e in Environment::ALL {
        for d in TimeOfDay::ALL {
            let s = lib.scene(e, d).unwrap();
            assert!(s.preset.from_config, "{e:?} {d:?}");
            scene_models.extend(s.models().into_iter().map(|m| m.to_ascii_lowercase()));
        }
    }
    // 9 skies + 3 ground models + 6 surroundings + 3 texture batches.
    assert_eq!(scene_models.len(), 21);
    let missing: Vec<&String> = models
        .iter()
        .chain(&scene_models)
        .filter(|m| vfs.find(&model_file(m)).is_none())
        .chain(hzc.iter().filter(|h| vfs.find(h).is_none()))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    eprintln!(
        "files: {} piece models, {} collision files, {} scene models present",
        models.len(),
        hzc.len(),
        scene_models.len()
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn starts_presets_and_cameras() {
    let lib = library();
    let mut surfaces: BTreeMap<&str, usize> = BTreeMap::new();
    let mut distances = Vec::new();
    // The game holds the four quarter angles twice: overlay 2's table and setRespawnPoint's constants.
    assert_eq!(lib.code.rotation_angles, tracks::RESPAWN_ANGLES);
    for t in tracks() {
        let s = t
            .start
            .as_ref()
            .unwrap_or_else(|| panic!("{}: no start", t.source.name()));
        // Every start and multilap marker direction is (0, 0, −0xFFF) (§5.3); D is it turned.
        let dir_len = fx::mag(s.point.direction);
        assert!((4090..=4096).contains(&dir_len), "{}", t.source.name());
        assert_eq!(s.point.direction[1], 0);
        let hit = s
            .drop
            .hit
            .unwrap_or_else(|| panic!("{}: the drop hits nothing", t.source.name()));
        distances.push(hit.distance);
        *surfaces
            .entry(match hit.surface {
                DropSurface::Ground => "ground",
                DropSurface::Mesh { body: 0, .. } => "start piece",
                DropSurface::Mesh { .. } => "pillar",
            })
            .or_default() += 1;
        assert!(s.camera.is_some());
    }
    assert_eq!(surfaces, BTreeMap::from([("start piece", 123)]));
    // Signed: 41 starts lie a little below the surface they are put on (§5.3).
    distances.sort_unstable();
    assert_eq!((distances[0], distances[122]), (-821, 6145));
    assert_eq!(distances.iter().filter(|&&d| d < 0).count(), 41);
    // §4.2: nine entries; fog 5-bit 18..20, ground 21..31.
    for e in Environment::ALL {
        for d in TimeOfDay::ALL {
            let p = lib.preset(e, d);
            assert!(
                p.fog_color
                    .iter()
                    .all(|&c| (18..=20).contains(&tracks::color5(c)))
            );
            assert!(
                p.ground_color
                    .iter()
                    .all(|&c| (21..=31).contains(&tracks::color5(c)))
            );
            assert_eq!(p.sky_spin_raw != 0, d == TimeOfDay::Day, "{e:?} {d:?}");
        }
    }
    // §5.5: FOV 70 / 67.5 / 67.5, look-at offset 3.25.
    let fov: Vec<i32> = Environment::ALL
        .iter()
        .map(|&e| lib.chase1_params(e).fov)
        .collect();
    assert_eq!(fov, [70 << 12, 67 << 12 | 0x800, 67 << 12 | 0x800]);
    assert!(
        Environment::ALL
            .iter()
            .all(|&e| lib.chase1_params(e).look_at_offset == 13312)
    );
    eprintln!(
        "starts: 123 dropped ({surfaces:?}, distance -821..6145 raw); 9 presets; 3 camera entries"
    );
}
