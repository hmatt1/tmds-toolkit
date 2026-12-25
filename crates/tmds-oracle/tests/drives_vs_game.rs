//! Whole drives to the finish on tracks that have no ghost to follow, on both sides: `docs/studio/more-tracks.md` 4. The drives are button files that
//! `tmds-sim/examples/find_drive.rs` has found, in the form of `tools/emulator-trace/cases`, so that a recording of the real game can be made of them.
//!
//! Ignored by default; fails (never passes) without `TMDS_ROM` and a build with `TMDS_DECOMP_DIR`.

mod common;
#[path = "common/sim.rs"]
mod sim;

use std::path::Path;

use sim::*;
use tmds_core::build::Block;
use tmds_core::tracks::{Medals, PlaceOptions, TrackKind, TrackSource};
use tmds_oracle::sim::GameRules;
use tmds_sim::Buttons;

fn button(name: &str) -> Buttons {
    match name {
        "-" => Buttons::NONE,
        "a" => Buttons::ACCELERATE,
        "b" => Buttons::BRAKE,
        "left" => Buttons::LEFT,
        "right" => Buttons::RIGHT,
        "x" => Buttons::RESPAWN,
        "y" => Buttons::RESTART,
        _ => panic!("no button {name}"),
    }
}

/// A block placed in a puzzle, `2:8,0,14:1`: its number, its cell and how often it is turned.
fn block(text: &str) -> Block {
    let n: Vec<u8> = text.split([':', ',']).map(|n| n.parse().unwrap()).collect();
    let [id, x, y, z, turn] = n[..] else {
        panic!("no block {text}");
    };
    let cell = [x, y, z];
    Block {
        id,
        cell,
        turn,
        own: None,
    }
}

/// The track in the first line, the blocks that are placed there, and what is held in each update from the first of the countdown on.
fn read(path: &Path) -> (TrackSource, Vec<Block>, Vec<Buttons>) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines();
    let track = lines.next().and_then(|l| l.strip_prefix("# ")).unwrap();
    assert_eq!(lines.next(), Some("# begins at update 0"), "{track}");
    let (mut out, mut blocks) = (Vec::new(), Vec::new());
    let lines = lines.filter(|l| match l.strip_prefix("# blocks ") {
        Some(all) => {
            blocks = all.split_whitespace().map(block).collect();
            false
        }
        None => true,
    });
    for part in lines.flat_map(str::split_whitespace) {
        let (names, n) = part.split_once(':').unwrap();
        let held = names.split('+').map(button);
        let held = held.fold(Buttons::NONE, |a, b| a | b);
        out.extend(std::iter::repeat_n(held, n.parse().unwrap()));
    }
    (TrackSource::parse(track).unwrap(), blocks, out)
}

/// The track with these blocks placed on it, if there are any.
fn course(source: &TrackSource, blocks: &[Block]) -> Course {
    if blocks.is_empty() {
        return Course::new(source, 0);
    }
    let puzzle = tracks().puzzle(vfs(), source).expect("a puzzle");
    let mut layout = puzzle.begin();
    for b in blocks {
        layout.put(*b).expect("few enough");
    }
    let options = PlaceOptions::default();
    let track = tracks().solution(vfs(), &puzzle, &layout, options);
    let track = track.unwrap_or_else(|e| panic!("{}: {e}", source.name()));
    let name = track.source.name();
    Course::of(track, name)
}

/// What came of a drive.
struct Driven {
    source: TrackSource,
    retries: u32,
    /// How often it began again from the start.
    restarts: usize,
}

/// Everything that is in `drives` of this kind, on both sides up to the end of the run-out: every number of every update is the same. What each came to.
fn all_agree(prefix: &str, kind: TrackKind, rules: GameRules) -> Vec<Driven> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/drives");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))
        .collect();
    files.sort();
    let mut g = open_game();
    let mut out = Vec::new();
    let mut updates = 0;
    for path in &files {
        let (source, blocks, buttons) = read(path);
        assert_eq!(source.kind, kind);
        let course = course(&source, &blocks);
        assert_eq!(course.game.rules, rules);
        let mut s = course.world.start(Buttons::NONE);
        g.track(&course.game, 0).unwrap();
        same_car(&s.car, &g.car().unwrap().words).unwrap();
        let (mut finish, mut restarts) = (None, 0);
        let mut waited = true;
        // Behind the finish the car rolls on by itself.
        let all = buttons.iter().copied();
        for (u, raw) in all
            .chain(std::iter::repeat_n(Buttons::NONE, 200))
            .enumerate()
        {
            let goes_on = step_both(&course, &mut s, raw, &mut g, &mut ())
                .unwrap_or_else(|e| panic!("{}: update {u}: {e}", source.name()));
            updates += 1;
            restarts += usize::from(s.race.waiting_for_start && !waited);
            waited = s.race.waiting_for_start;
            if s.race.finished && finish.is_none() {
                finish = Some(u);
            }
            if !goes_on {
                break;
            }
        }
        let finish = finish.unwrap_or_else(|| panic!("{}: no finish", source.name()));
        assert!(s.race.over, "{}: it goes on", source.name());
        let retries = s.race.respawn_count;
        let seconds = f64::from(s.race.finish_time) / 4096.0;
        println!(
            "{}: finish in update {finish} after {seconds:.2} s, {retries} retries, {:?}",
            source.name(),
            course.track.medals
        );
        out.push(Driven {
            source,
            retries,
            restarts,
        });
    }
    println!("{updates} updates");
    out
}

/// Each platform track of the game, driven to the finish by the game's own state for them, and with it the retries, which are the result.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn platform_tracks_agree_to_the_finish() {
    let driven = all_agree("pla-", TrackKind::Platform, GameRules::Platform);
    let mut wanted = TrackSource::with_track_table();
    wanted.retain(|t| t.kind == TrackKind::Platform);
    assert_eq!(wanted.len(), 15);
    for t in &wanted {
        let retries = driven
            .iter()
            .find(|d| d.source == *t)
            .unwrap_or_else(|| panic!("nobody has driven {}", t.name()));
        let track = Course::new(t, 0).track;
        let Medals::Platform { bronze_retries, .. } = track.medals else {
            panic!("{}: other medals", t.name());
        };
        assert!(
            retries.retries as i32 <= bronze_retries.unwrap(),
            "{}: not even bronze",
            t.name()
        );
    }
    assert!(
        driven.iter().filter(|d| d.retries > 0).count() >= 10,
        "with retries"
    );
    // One of them has Y after two retries, and then two more: only those count.
    let again: Vec<_> = driven
        .iter()
        .filter(|d| d.restarts > 0)
        .map(|d| d.retries)
        .collect();
    assert_eq!(again, [2]);
}

/// Puzzles as they are given, without a block of one's own: some can be finished over the grass, in the game's own test drive.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn puzzles_as_given_agree_to_the_finish() {
    let driven = all_agree("puz-", TrackKind::Puzzle, GameRules::Puzzle);
    assert_eq!(driven.len(), 7);
}

/// A puzzle with its missing blocks: a road from the start to the finish, ten blocks of the sixteen.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_solved_puzzle_agrees_to_the_finish() {
    let driven = all_agree("built-", TrackKind::Puzzle, GameRules::Puzzle);
    assert_eq!(driven.len(), 1);
}

/// X at a ring that is the only checkpoint so far, in the Stadium: the race begins again, and nothing counts (`updateRace`). No platform track has its ring
/// first, so it is a race. Then it goes on to the finish.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn x_at_the_first_ring_begins_again() {
    let driven = all_agree("sta-", TrackKind::Race, GameRules::Race);
    let restarts: Vec<_> = driven.iter().map(|d| (d.retries, d.restarts)).collect();
    assert_eq!(restarts, [(0, 1)]);
}
