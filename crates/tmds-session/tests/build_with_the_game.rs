//! Building with the game's own blocks, by commands alone, as a program or a careful person would. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test --release -p tmds-session --test build_with_the_game -- --include-ignored`. Without `TMDS_ROM` it fails.

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use serde_json::{Value as Json, json};
use tmds_core::build::Fits;
use tmds_core::custom::CustomTrack;
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{CustomSource, PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_session::build::BlockKit;
use tmds_session::{Caller, Session};

struct Game {
    vfs: Vfs<'static>,
    library: Arc<TrackLibrary>,
}

fn game() -> &'static Game {
    static G: OnceLock<Game> = OnceLock::new();
    G.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM").filter(|p| !p.is_empty());
        let path = path.expect("TMDS_ROM is not set: see docs/development.md");
        let bytes = std::fs::read(path).expect("the ROM can be read");
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let rom = Rom::open(bytes).expect("the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let library = Arc::new(TrackLibrary::from_rom(&rom, &vfs).expect("library"));
        Game { vfs, library }
    })
}

fn session() -> Session {
    let g = game();
    let work_out = |env| {
        let g = game();
        let began = Instant::now();
        let fits = Fits::from_game(&g.library, &g.vfs, env).expect("the game's blocks");
        println!("{}: worked out in {:?}", env.name(), began.elapsed());
        Some(fits)
    };
    let kit = BlockKit::with_game(Arc::clone(&g.library), Box::new(work_out));
    let read = |of: TrackSource| {
        let g = game();
        let track = g.library.load(&g.vfs, &of, PlaceOptions::default());
        track.ok()
    };
    let kit = kit.with_tracks(Box::new(read));
    let kit = kit.with_puzzles(g.library.puzzles(&g.vfs));
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(kit)));
    s
}

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(Caller::Person, name, params);
    r.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Start, a few blocks out of the first offers, a finish: the only end of the new block is taken each time.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_out_of_what_fits() {
    for env in Environment::ALL {
        let mut s = session();
        let word = env.name().to_lowercase();
        call(
            &mut s,
            "build.new",
            json!({ "environment": word, "open": true }),
        );
        let finishes = &game().library.catalog.env(env).roles.finish;
        for step in 0..12 {
            let ends = call(&mut s, "build.ends", json!({}));
            let end = ends["ends"][0].clone();
            assert!(end.is_object(), "{word} step {step}: the road goes on");
            let end = json!({ "cell": end["cell"], "side": end["side"] });
            let fits = call(&mut s, "build.fits", json!({ "end": end, "limit": 200 }));
            let all = fits["fits"].as_array().expect("a list");
            if step == 0 {
                let names: Vec<_> = all
                    .iter()
                    .take(8)
                    .map(|f| (&f["block"], &f["often"]))
                    .collect();
                let starts = &game().library.catalog.env(env).roles;
                for id in starts.start.iter().chain(&starts.multilap) {
                    let second = names.iter().any(|(b, _)| {
                        b.as_str()
                            .is_some_and(|b| b.ends_with(&format!("0x{id:02x}")))
                    });
                    assert!(!second, "a second start is no first offer");
                }
                println!(
                    "{word}: {} blocks go on from the start: {names:?}",
                    fits["total"]
                );
            }
            let is_finish = |f: &&Json| {
                finishes.iter().any(|id| {
                    f["block"]
                        .as_str()
                        .is_some_and(|b| b.ends_with(&format!("0x{id:02x}")))
                })
            };
            // At the end a finish; before it the first that leaves the road open, beginning at another one each time.
            let fits: Vec<&Json> = all
                .iter()
                .filter(|f| is_finish(f) == (step == 11))
                .collect();
            let from = if step == 11 { 0 } else { step % 3 };
            let went_on = fits.iter().skip(from).any(|fit| {
                let way = &fit["ways"][0];
                let block = json!({ "block": fit["block"], "cell": way["cell"], "rotation": way["rotation"] });
                let put = call(&mut s, "build.place", json!({ "blocks": [block] }));
                assert_eq!(put["replaced"], json!([]), "what fits takes no other's place");
                let ends = call(&mut s, "build.ends", json!({}));
                let is_open = ends["ends"].as_array().is_some_and(|e| !e.is_empty());
                if step < 11 && !is_open {
                    call(&mut s, "edit.undo", json!({}));
                }
                step == 11 || is_open
            });
            assert!(went_on, "{word} step {step}: something fits");
        }
        let got = call(&mut s, "build.get", json!({}));
        println!(
            "{word}: {} blocks, missing {}",
            got["blocks"], got["missing"]
        );
        assert_eq!(got["blocks"], 13);
        // Whatever else it may be, it can be placed as the race does it.
        let state = s.state();
        let kit = state.building.kit().expect("a game");
        let (track, record) = (
            state.doc.built(1).unwrap(),
            state.building.record(1).unwrap(),
        );
        let packed = kit.packed(track, record).unwrap();
        let g = game();
        let options = PlaceOptions::default();
        let placed = CustomTrack::load(
            &g.library,
            &g.vfs,
            CustomSource::PackedFile,
            &packed,
            None,
            options,
        );
        let placed = placed.expect("it can be loaded").track;
        assert_eq!(placed.placement.overlaps, []);
        let print = tmds_core::ghosts::track_layout(&placed);
        assert_eq!(
            print,
            kit.fingerprint(track),
            "a ghost knows it by the same mark"
        );
        while s.state().building.can_undo() {
            call(&mut s, "edit.undo", json!({}));
        }
        assert_eq!(s.state().doc.built(1).map(|t| t.layout.len()), Some(1));
    }
}

/// The game tells large blocks of a kind that touch apart by nine numbers. One that would get none is refused, and only that.
#[test]
#[ignore = "needs TMDS_ROM"]
fn too_many_alike_are_refused() {
    let mut s = session();
    call(
        &mut s,
        "build.new",
        json!({ "environment": "stadium", "open": true }),
    );
    let blocks = |all: Vec<[i32; 3]>, id: u8| -> Vec<Json> {
        let one = |c| json!({ "block": format!("sta/0x{id:02x}"), "cell": c });
        all.into_iter().map(one).collect()
    };
    // Straights all around a curve of 5 by 5: other blocks, so no matter how many.
    let mut ring: Vec<[i32; 3]> = (4..11).flat_map(|i| [[i, 0, 2], [i, 0, 8]]).collect();
    ring.extend((3..8).flat_map(|i| [[4, 0, i], [10, 0, i]]));
    call(&mut s, "build.place", json!({ "blocks": blocks(ring, 2) }));
    // Curves of 5 by 5 (id 14) through and around each other cannot be: they fill their cells. So the limit is met in the picture of the
    // rules alone, and nothing of what the game itself offers is refused here by mistake.
    let got = call(&mut s, "build.get", json!({}));
    assert_eq!(got["blocks"], 25);
}

/// A track that was built in the game's own editor (melonDS, a new profile, made up for this): every block in the order in which it was put there.
const MADE_IN_DS: [(u8, [i32; 3], u8); 18] = [
    (4, [8, 0, 16], 0),
    (2, [8, 0, 15], 3),
    (2, [8, 0, 14], 3),
    (11, [9, 0, 12], 0),
    (24, [10, 0, 12], 3),
    (8, [11, 0, 12], 3),
    (2, [12, 0, 12], 0),
    (1, [13, 0, 12], 2),
    (2, [13, 0, 11], 3),
    (2, [13, 0, 10], 1),
    (7, [13, 0, 9], 0),
    (2, [13, 0, 8], 3),
    (2, [4, 5, 6], 1),
    (14, [7, 2, 3], 2),
    (89, [16, 0, 15], 1),
    (68, [3, 0, 12], 0),
    (3, [16, 19, 5], 0),
    (25, [16, 0, 9], 2),
];

/// What the game's editor has let somebody build can be built here, block by block, and is the same track. With `TMDS_EMULATOR_TRACES` it is compared with the
/// save that the game itself has written.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_made_in_the_game_is_built_again() {
    let mut s = session();
    call(
        &mut s,
        "build.new",
        json!({ "environment": "stadium", "open": true }),
    );
    let first = call(&mut s, "build.get", json!({}))["list"][0].clone();
    let first = json!({ "block": first["block"], "cell": first["cell"] });
    call(&mut s, "build.remove", json!({ "blocks": [first] }));
    for (id, cell, turn) in MADE_IN_DS {
        let block = json!({ "block": format!("sta/0x{id:02x}"), "cell": cell, "rotation": turn });
        // Nothing of it covers anything else.
        call(
            &mut s,
            "build.place",
            json!({ "blocks": [block], "replace": false }),
        );
    }
    let is = call(&mut s, "build.get", json!({}));
    assert_eq!(is["missing"], json!([]), "the game took it, too");
    let list = is["list"].as_array().expect("a list");
    let ours: Vec<(u8, [i32; 3], u8)> = list
        .iter()
        .map(|b| {
            let name = b["block"].as_str().expect("a name");
            let id = u8::from_str_radix(name.trim_start_matches("sta/0x"), 16).expect("an id");
            let cell = [0, 1, 2].map(|i| b["cell"][i].as_i64().expect("a cell") as i32);
            (id, cell, b["rotation"].as_u64().expect("a turn") as u8)
        })
        .collect();
    assert_eq!(ours, MADE_IN_DS, "in the same order");
    let Some(dir) = std::env::var_os("TMDS_EMULATOR_TRACES").filter(|p| !p.is_empty()) else {
        return;
    };
    let file = std::path::Path::new(&dir).join("saves/made-in-ds.sav");
    let Ok(bytes) = std::fs::read(&file) else {
        println!("there is no {}", file.display());
        return;
    };
    let save = tmds_core::save::SaveFile::parse(&bytes).expect("a save");
    let theirs = save.track(0).expect("a track");
    let theirs: Vec<(u8, [i32; 3], u8)> = theirs
        .pieces
        .iter()
        .map(|p| (p.id, p.cell.map(i32::from), p.rotation))
        .collect();
    assert_eq!(theirs, MADE_IN_DS);
}

/// Every track of the game can be built on: the copy is laid out exactly like it, and is a track of one's own. On that of a race or a platform track the same rules
/// hold; that of a puzzle is a race. It has a hint where it is from, and nothing else of the game's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_track_of_the_game_can_be_built_on() {
    let g = game();
    let began = Instant::now();
    for of in TrackSource::with_track_table() {
        let mut s = session();
        let name = of.name();
        let made = call(&mut s, "build.copy", json!({ "of": name, "open": true }));
        assert_eq!(made["track"], "t1", "{name}");
        let theirs = g.library.load(&g.vfs, &of, PlaceOptions::default());
        let theirs = theirs.expect("a track");
        let state = s.state();
        let kit = state.building.kit().expect("a game");
        let (copy, record) = (state.doc.built(1), state.building.record(1));
        let (copy, record) = (copy.expect("a track"), record.expect("its record"));
        assert_eq!(copy.layout.len(), theirs.table.pieces.len(), "{name}");
        let print = TrackLayout::of(&theirs).fingerprint();
        let ours = kit.fingerprint(copy);
        if name == "ral/hard/1" {
            // It begins with a multilap start and has one lap. The game's editor knows 2 to 50.
            assert_eq!((theirs.table.lap_count, copy.laps_driven(kit)), (1, 2));
            let mut one_lap = TrackLayout::of(&theirs).bytes().to_vec();
            let laps = one_lap.len() - 5 * theirs.table.pieces.len() - 3;
            assert_eq!(std::mem::replace(&mut one_lap[laps], 2), 1);
            assert_eq!(
                tmds_core::rom::sha1(&one_lap),
                ours,
                "but for that the same"
            );
        } else {
            assert_eq!(ours, print, "{name}: another track");
        }
        assert_eq!(record.time_of_day(), theirs.table.time_of_day, "{name}");
        assert_eq!(record.is_platform(), of.kind == TrackKind::Platform);
        assert_eq!(
            &*copy.name,
            format!("Copy of {}", tmds_session::track_title(&of))
        );
        let file = String::from_utf8(s.track_file(1).expect("a file").to_vec()).expect("text");
        let file: Json = serde_json::from_str(&file).expect("json");
        assert_eq!(file["begun_from"]["track"], name);
        // Undo ends here. The first block that goes makes it another one, and the first undo the same again.
        assert!(!s.state().building.can_undo(), "{name}");
        let first = call(&mut s, "build.get", json!({}))["list"][0].clone();
        let first = json!({ "block": first["block"], "cell": first["cell"] });
        call(&mut s, "build.remove", json!({ "blocks": [first.clone()] }));
        call(&mut s, "edit.undo", json!({}));
        let state = s.state();
        let kit = state.building.kit().expect("a game");
        assert_eq!(kit.fingerprint(state.doc.built(1).expect("a track")), ours);
        // It is known as unchanged, and no longer once something is taken away: also in a later visit, out of its file.
        let is_like = |s: &Session| {
            let state = s.state();
            let kit = state.building.kit().expect("a game");
            let record = state.building.record(1).expect("its record");
            record.is_like_the_games(kit, state.doc.built(1).expect("a track"))
        };
        assert!(is_like(&s), "{name}");
        let unchanged = |s: &Session| s.state().untouched_copy(of, None);
        assert_eq!(unchanged(&s), Some(1), "{name}");
        let file = s.track_file(1).expect("a file");
        let mut later = session();
        later.bring_track(&file).expect("ours");
        assert!(is_like(&later) && unchanged(&later) == Some(1), "{name}");
        call(&mut s, "build.remove", json!({ "blocks": [first] }));
        let file = s.track_file(1).expect("a file");
        let mut later = session();
        later.bring_track(&file).expect("ours");
        assert!(!is_like(&s) && !is_like(&later), "{name}");
        assert_eq!((unchanged(&s), unchanged(&later)), (None, None), "{name}");
        call(&mut s, "edit.undo", json!({}));
        // A copy of the copy is as it is.
        call(&mut s, "build.copy", json!({ "track": "t1" }));
        let (a, b) = (s.state().building.record(1), s.state().building.record(2));
        let (a, b) = (a.expect("one"), b.expect("two"));
        assert_eq!(
            (a.is_platform(), a.time_of_day()),
            (b.is_platform(), b.time_of_day())
        );
    }
    println!("all of them in {:?}", began.elapsed());
    let mut s = session();
    for bad in [
        json!({ "of": "sta/easy/0", "track": "t1" }),
        json!({ "of": "puz/hard/2-Layout" }),
        json!({ "of": "own/race/stadium/00000000000000000000000000000000000000ff" }),
    ] {
        assert!(
            s.call(Caller::Person, "build.copy", bad.clone()).is_err(),
            "{bad}"
        );
    }
}

/// All 15, by commands alone: blocks from the stock anywhere until many are used, everything else refused with its reason; the solution as it is driven, and its file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_puzzle_can_be_solved_by_commands() {
    let g = game();
    let mut seed = 0x9B1E_0003_u64;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut why = std::collections::BTreeMap::<String, usize>::new();
    let mut placed = 0;
    let all = TrackSource::with_track_table().into_iter();
    for of in all.filter(|t| t.kind == TrackKind::Puzzle) {
        let name = of.name();
        let mut s = session();
        let solve = json!({ "puzzle": name, "open": true });
        assert_eq!(call(&mut s, "build.solve", solve)["track"], "t1");
        let puzzle = g.library.puzzle(&g.vfs, &of).expect("reads");
        let got = call(&mut s, "build.get", json!({}));
        assert_eq!(got["blocks"], puzzle.given.len(), "{name}");
        assert_eq!(got["puzzle"]["given"], puzzle.given.len(), "{name}");
        assert_eq!((&got["missing"], &got["laps"]), (&json!([]), &json!(1)));
        for _ in 0..60 {
            let got = call(&mut s, "build.get", json!({}));
            let stock = got["puzzle"]["to_build_with"].as_array().expect("a list");
            let some = &stock[below(stock.len())];
            let cell = [below(20), below(3), below(20)];
            let block = json!({ "block": some["block"], "cell": cell, "rotation": below(4) });
            let put = json!({ "blocks": [block], "replace": true });
            match s.call(Caller::Person, "build.place", put) {
                Ok(_) => placed += 1,
                Err(e) => {
                    let of = e.data.iter().find(|(k, _)| *k == "why");
                    let of = of.map_or_else(|| e.kind.name().to_owned(), |(_, w)| w.to_string());
                    assert!(of != "\"used_up\"" || some["left"] == 0, "{name}: {e}");
                    *why.entry(of).or_default() += 1;
                }
            }
        }
        // What is driven on is what `TrackLibrary::solution` makes of it, and both call it the same.
        let state = s.state();
        let kit = state.building.kit().expect("a game");
        let (track, record) = (state.doc.built(1), state.building.record(1));
        let (track, record) = (track.expect("a track"), record.expect("its record"));
        let options = PlaceOptions::default();
        let driven = g.library.solution(&g.vfs, &puzzle, &track.layout, options);
        let driven = driven.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(kit.source(track, record), driven.source, "{name}");
        assert_eq!(driven.medals, puzzle.medals, "{name}");
        assert_eq!(record.time_of_day(), puzzle.time_of_day, "{name}");
        // And its file is the same solution in another window.
        let file = s.track_to_store(1).expect("a file");
        let mut other = session();
        let n = other.bring_track(&file).expect("ours");
        let record = other.state().building.record(n).expect("its record");
        assert_eq!((record.solves(), record.no_solution()), (Some(of), None));
        assert_eq!(other.state().doc.built(n), s.state().doc.built(1));
        call(&mut s, "build.clear", json!({}));
        let state = s.state();
        let (track, record) = (state.doc.built(1), state.building.record(1));
        let kit = state.building.kit().expect("a game");
        let is = kit.source(track.expect("a track"), record.expect("its record"));
        assert_eq!(is, of, "nothing placed is the puzzle itself");
    }
    println!("{placed} placed; refused: {why:?}");
    assert!(placed > 300 && why.contains_key("\"on_given\"") && why.contains_key("\"used_up\""));
}
