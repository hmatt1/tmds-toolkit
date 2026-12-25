//! The record of a step (`tmds_sim::record`) in the drives of the real game: with the buttons of all recorded traces, each equation gives the
//! simulation's number again from its inputs alone, and so does the formula that people read, worked out from its text. That the simulation's numbers are the game's is `sim_vs_emulator.rs` of tmds-oracle.
//!
//! Needs `TMDS_ROM`, and `TMDS_EMULATOR_TRACES`, the folder with the traces. Neither may be in the repository.
//! `cargo test --release -p tmds-session --test record_vs_game -- --ignored --nocapture`. Every step in a release build; else every 11th.

#[path = "../../tmds-sim/tests/shown/mod.rs"]
mod shown;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value as Json;
use shown::{NOTHING, Proof};
use tmds_core::build::Block;
use tmds_core::cars::CarLibrary;
use tmds_core::custom::{CustomTrack, PackedTrack};
use tmds_core::rom::Rom;
use tmds_core::tracks::{CustomSource, PlaceOptions, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_sim::record::{Phase, Rule, Source, StepRecord};
use tmds_sim::{Buttons, State, World, step};

fn variable(name: &str) -> PathBuf {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| panic!("{name} is not set"))
        .into()
}

/// Of the state that a trace begins with. StadiumC2 is `sta/medium/1`, `pla-practice-0` is a platform track's name in the files.
fn source_of(state: &str) -> TrackSource {
    if let Some(t) = TrackSource::parse(&state.replace('-', "/")) {
        return t;
    }
    let race = state.split('-').next().expect("a name");
    let (name, number) = race.split_at(race.len() - 2);
    let folder = match name {
        "Stadium" => "sta",
        "Desert" => "des",
        _ => "ral",
    };
    let n = number.as_bytes();
    let groups = ["practice", "easy", "medium", "hard", "extreme", "bonus"];
    let group = groups[usize::from(n[0] - b'A')];
    TrackSource::parse(&format!("{folder}/{group}/{}", n[1] - b'1')).expect("a race")
}

struct Game<'a> {
    vfs: Vfs<'a>,
    tracks: TrackLibrary,
    cars: CarLibrary,
}

impl Game<'_> {
    /// The track of a trace, and the buttons the real game read, from the reset on.
    fn drive(&self, path: &Path) -> (World, Vec<Buttons>) {
        let text = std::fs::read_to_string(path).expect("a trace");
        let mut lines = text
            .lines()
            .map(|l| serde_json::from_str::<Json>(l).expect("JSON"));
        let head = lines.next().expect("a first line");
        let state = head["state"].as_str().unwrap();
        let options = PlaceOptions {
            balloon_variant: head["balloon_variant"].as_u64().unwrap_or(0) as u8,
        };
        let track = if let Some(puzzle) = state.strip_prefix("built-") {
            // A puzzle with blocks placed, which come after its own.
            let puzzle = self.tracks.puzzle(&self.vfs, &source_of(puzzle)).unwrap();
            let mut layout = puzzle.begin();
            let all = head["pieces"].as_array().expect("its blocks");
            for p in &all[puzzle.given.len()..] {
                let n = |v: &Json| v.as_u64().expect("a number") as u8;
                let block = Block {
                    id: n(&p["id"]),
                    cell: [0, 1, 2].map(|i| n(&p["cell"][i])),
                    turn: n(&p["rotation"]),
                    own: None,
                };
                layout.put(block).expect("few enough");
            }
            let solved = self.tracks.solution(&self.vfs, &puzzle, &layout, options);
            solved.expect("a solution")
        } else if head["own"].is_null() {
            let source = source_of(state);
            self.tracks.load(&self.vfs, &source, options).unwrap()
        } else {
            // One that somebody has built, as a save has it.
            let hex = head["own"].as_str().expect("hex").as_bytes();
            let byte = |b: &[u8; 2]| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16);
            let packed: Vec<u8> = hex
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| byte(b).unwrap())
                .collect();
            let packed = PackedTrack::decode(&packed).expect("a track");
            let from = CustomSource::PackedFile;
            let own = CustomTrack::load(&self.tracks, &self.vfs, from, &packed, None, options);
            own.expect("placed").track
        };
        let world = World::load(&self.vfs, &self.tracks, &self.cars, &track).unwrap();
        let mut keys = Vec::new();
        for t in lines {
            if keys.is_empty() {
                let first = t["frame_count"].as_i64().unwrap() - 17;
                keys = vec![Buttons::NONE; usize::try_from(first).unwrap()];
            }
            let raw = Buttons(t["keys"].as_u64().unwrap() as u16 & Buttons::ALL.0);
            keys.push(Buttons::from_pad(
                raw,
                keys.last().copied().unwrap_or_default(),
            ));
        }
        (world, keys)
    }
}

/// How many equations of each rule, or what is wrong.
fn check(
    world: &World,
    before: &State,
    buttons: Buttons,
    proof: &mut Proof,
) -> Result<Vec<Rule>, String> {
    let mut after = *before;
    let Ok(events) = step(world, &mut after, buttons, &mut ()) else {
        return Ok(Vec::new());
    };
    let r = StepRecord::of(world, before, buttons).map_err(|e| e.to_string())?;
    if (r.after, r.events) != (after, events) || *r.car_after(Phase::Result) != after.car {
        return Err("the record ends elsewhere".into());
    }
    let all = r.equations(world);
    for (i, e) in all.iter().enumerate() {
        let again = e.recompute();
        if again != e.result {
            return Err(format!("{again:?} from {e:?}"));
        }
        proof.check(e);
        proof.change_inputs(e);
        for input in &e.inputs {
            if let Source::Equation(from) = input.from
                && (from >= i || all[from].result != input.value)
            {
                return Err(format!("{} is not equation {from}: {e:?}", input.name));
            }
        }
    }
    match &*r.unexplained(world) {
        [] => Ok(all.iter().map(|e| e.rule).collect()),
        left => Err(format!("{left:?} without an equation")),
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn every_equation_gives_the_games_number_again() {
    let every = if cfg!(debug_assertions) { 11 } else { 1 };
    let data = std::fs::read(variable("TMDS_ROM")).expect("the ROM");
    let rom = Rom::open(&data).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).unwrap();
    let game = Game {
        tracks: TrackLibrary::from_rom(&rom, &vfs).unwrap(),
        cars: CarLibrary::from_vfs(&vfs).unwrap(),
        vfs,
    };
    // Those of the list, which `sim_vs_emulator.rs` compares with the simulation. What somebody has just added is not in it yet.
    let folder = variable("TMDS_EMULATOR_TRACES");
    let list = include_str!("../../tmds-oracle/tests/emulator_traces.txt").lines();
    let names = list.filter_map(|l| l.split(' ').next().filter(|n| n.ends_with(".jsonl")));
    let files: Vec<PathBuf> = names.map(|n| folder.join(n)).collect();
    assert!(files.len() >= 206, "only {} traces", files.len());

    let next = AtomicUsize::new(0);
    let total = Mutex::new((0usize, 0usize, BTreeMap::<Rule, usize>::new(), Vec::new()));
    let proof = Mutex::new(Proof::default());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism()
            .map_or(4, |n| n.get() / 2)
            .max(1)
        {
            s.spawn(|| {
                let mut shown = Proof::default();
                while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (world, keys) = game.drive(path);
                    let mut state = world.start(Buttons::NONE);
                    let (mut steps, mut equations) = (0, 0);
                    let mut rules = BTreeMap::new();
                    let mut wrong = Vec::new();
                    for (i, &b) in keys.iter().enumerate() {
                        if i % every == 0 {
                            match check(&world, &state, b, &mut shown) {
                                Ok(seen) => {
                                    steps += 1;
                                    equations += seen.len();
                                    for r in seen {
                                        *rules.entry(r).or_insert(0) += 1;
                                    }
                                }
                                Err(why) => {
                                    wrong.push(format!("{}, step {i}: {why}", path.display()));
                                    break;
                                }
                            }
                        }
                        if step(&world, &mut state, b, &mut ()).is_err() {
                            break;
                        }
                    }
                    let mut t = total.lock().unwrap();
                    t.0 += steps;
                    t.1 += equations;
                    for (r, n) in rules {
                        *t.2.entry(r).or_insert(0) += n;
                    }
                    t.3.extend(wrong);
                }
                proof.lock().unwrap().join(shown);
            });
        }
    });
    let (steps, equations, rules, wrong) = total.into_inner().unwrap();
    println!(
        "{} traces, {steps} steps, {equations} equations of {} rules",
        files.len(),
        rules.len()
    );
    let never: Vec<_> = Rule::ALL
        .iter()
        .filter(|r| !rules.contains_key(r))
        .collect();
    println!("never at work here: {never:?}");
    let proof = proof.into_inner().unwrap();
    proof.print();
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(proof.wrong.is_empty(), "{}", proof.wrong.join("\n"));
    if every == 1 {
        let idle = proof.idle();
        let no_car = |r: Rule| matches!(r, Rule::SteeringSpringSpeed | Rule::SpringSteering);
        let idle: Vec<_> = idle.into_iter().filter(|at| !no_car(at.0)).collect();
        // A wheel in the air hangs down as far as its spring goes, whatever its radius. Braking and crashing on a speed trap are in the platform drives.
        assert_eq!(idle, [(Rule::SpringPressed, "radius")]);
        assert_eq!(proof.always_zero(), NOTHING);
        assert!(proof.blunt(0.03).iter().all(|at| at.0 == Rule::Drag));
    }
    assert!(steps * every > 675_000);
}
