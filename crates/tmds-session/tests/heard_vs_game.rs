//! `heard.rs` against logs of the real game's own sound calls (`docs/studio/emulator-trace.md`, "Sound"): the same sounds in the same steps,
//! with the same volume, pitch and pan, for the player's car and for the medal ghosts beside it.
//!
//! Needs `TMDS_ROM`, and `TMDS_EMULATOR_TRACES`, the folder with the traces and in it `sounds`. Neither may be in the repository.
//! `cargo test -p tmds-session --test heard_vs_game -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde_json::Value as Json;
use tmds_core::cars::CarLibrary;
use tmds_core::ghosts::{Ghost, load_medals};
use tmds_core::rom::Rom;
use tmds_core::sound::{EngineSounds, SOUND_DATA_PATH, SideTables, SoundLibrary};
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_session::Looks;
use tmds_session::heard::{CarNow, Ears, Heard, Moment, Motion, Rules, Scene, Sound, Wanted};
use tmds_session::{Cameras, CarCamera, Habits, Rig};
use tmds_sim::{Buttons, Drive, RunStart, World};

fn variable(name: &str) -> PathBuf {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| panic!("{name} is not set"))
        .into()
}

fn lines(path: &std::path::Path) -> Vec<Json> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect()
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
    let path = format!(
        "{folder}/{}/{}",
        groups[usize::from(n[0] - b'A')],
        n[1] - b'1'
    );
    TrackSource::parse(&path).expect("a race")
}

/// A sound of the log as it is after a step.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Logged {
    volume: i64,
    pan: i64,
    pitch: i64,
}

/// What the log says: when each play began and was stopped, and how it was after each step with a call.
struct Log {
    sounds: BTreeMap<u64, (String, i64)>,
    stops: HashMap<u64, i64>,
    after: BTreeMap<u64, BTreeMap<i64, Logged>>,
}

impl Log {
    fn read(all: &[Json]) -> Self {
        let mut log = Log {
            sounds: BTreeMap::new(),
            stops: HashMap::new(),
            after: BTreeMap::new(),
        };
        let mut now: HashMap<u64, Logged> = HashMap::new();
        for l in &all[1..] {
            let (step, play) = (l["step"].as_i64().unwrap(), l["play"].as_u64().unwrap());
            if let Some(sound) = l["sound"].as_str() {
                log.sounds.insert(play, (sound.to_ascii_lowercase(), step));
                now.insert(
                    play,
                    Logged {
                        volume: 126,
                        pan: 0,
                        pitch: 0,
                    },
                );
            }
            if l["call"] == "stop" {
                log.stops.insert(play, step);
                continue;
            }
            let s = now.get_mut(&play).expect("known");
            for (name, field) in [
                ("volume", &mut s.volume),
                ("pan", &mut s.pan),
                ("pitch", &mut s.pitch),
            ] {
                if let Some(v) = l[name].as_i64() {
                    *field = v;
                }
            }
            log.after.entry(play).or_default().insert(step, *s);
        }
        log
    }

    fn at(&self, play: u64, step: i64) -> Option<Logged> {
        self.after[&play].range(..=step).next_back().map(|e| *e.1)
    }
}

/// The game's files, read once.
struct Game<'a> {
    rom: &'a Rom<'a>,
    vfs: Vfs<'a>,
    tracks: TrackLibrary,
    cars: CarLibrary,
}

impl<'a> Game<'a> {
    fn new(rom: &'a Rom<'a>) -> Self {
        let vfs = Vfs::from_rom(rom).unwrap();
        Self {
            tracks: TrackLibrary::from_rom(rom, &vfs).unwrap(),
            cars: CarLibrary::from_vfs(&vfs).unwrap(),
            rom,
            vfs,
        }
    }

    /// The track of a trace, and the buttons the real game read, from the reset on. Of these the log has not seen the first so many.
    fn drive(&self, trace: &[Json]) -> (World, TrackSource, Vec<Buttons>, usize) {
        let state = trace[0]["state"].as_str().unwrap();
        let source = source_of(state);
        let options = PlaceOptions {
            balloon_variant: trace[0]["balloon_variant"].as_u64().unwrap_or(0) as u8,
        };
        let track = self.tracks.load(&self.vfs, &source, options).unwrap();
        let world = World::load(&self.vfs, &self.tracks, &self.cars, &track).unwrap();
        let first = usize::try_from(trace[1]["frame_count"].as_i64().unwrap() - 17).unwrap();
        let mut keys = vec![Buttons::NONE; first];
        for t in &trace[1..] {
            let raw = Buttons(t["keys"].as_u64().unwrap() as u16 & Buttons::ALL.0);
            let before = keys.last().copied().unwrap_or_default();
            keys.push(Buttons::from_pad(raw, before));
        }
        (world, source, keys, first)
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_real_games_sounds() {
    let data = std::fs::read(variable("TMDS_ROM")).expect("the ROM");
    let rom = Rom::open(&data).expect("the ROM");
    let game = Game::new(&rom);
    let archive = game.rom.file(SOUND_DATA_PATH).unwrap();
    let library = SoundLibrary::parse(archive).unwrap();
    let folder = variable("TMDS_EMULATOR_TRACES");
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder.join("sounds"))
        .expect("the folder sounds")
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    assert!(files.len() >= 5, "only {} logs", files.len());
    let mut bad = 0;
    for path in &files {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let all = lines(path);
        let trace = lines(&folder.join(format!("{name}.jsonl")));
        assert_eq!(
            all[0]["inputs"], trace[0]["inputs"],
            "{name}: another drive"
        );
        let (world, source, keys, first) = game.drive(&trace);
        let env = world.car.car;
        let own = Motion::from_buttons(&world, &RunStart::default(), &keys);
        let ghosts: Vec<Motion> = load_medals(&game.vfs, &source)
            .unwrap()
            .iter()
            .map(|g| Motion::from_recording(g, env, Some(&world)))
            .collect();
        let waiting = Moment::standing(own.start);

        let engine = EngineSounds::from_vfs(&game.vfs, env).unwrap();
        let side = SideTables::from_rom(&rom).unwrap();
        let mut rules = Rules::new(engine, side, game.cars.params(env));
        for s in Sound::of_a_race(env, 0) {
            let effect = library
                .effect(&s.id())
                .unwrap_or_else(|| panic!("{}", s.id()));
            rules = rules.with_length(s, effect.wave.duration_s());
        }
        let mut ears = Ears::new(rules, env);
        let chase = *game.tracks.chase1_params(env);
        let cameras = Cameras::from_vfs(&game.vfs, chase, env).unwrap();
        let habits = Habits::DRIVING;
        let mut rig = Rig::behind(&cameras, &habits, own.start);
        let log = Log::read(&all);
        // Which of the four crash sounds it was: the game's die.
        let dice: HashMap<i64, u8> = log
            .sounds
            .values()
            .filter_map(|(s, step)| {
                let n = (0..4).find(|n| Sound::Crash(*n).id() == *s)?;
                Some((*step, n))
            })
            .collect();

        let mut ours: Vec<Vec<Heard>> = Vec::new();
        for (i, m) in own.moments.iter().enumerate() {
            let step = i as i64 - first as i64;
            rig = rig.after(&cameras, &habits, m);
            let camera = rig.shot(&cameras, CarCamera::Near).matrix;
            // A ghost shows record 0 in the update after the "go".
            let record = i as i64 - 181;
            let shown: Vec<Moment> = ghosts
                .iter()
                .map(|g| {
                    let last = g.moments.len() as i64 - 1;
                    match g.at(record) {
                        Some(m) => *m,
                        None if record < 0 => waiting,
                        None => Moment::standing(g.at(last).unwrap().frame),
                    }
                })
                .collect();
            let mut scene = vec![CarNow {
                id: 0,
                moment: m,
                horn: 0,
                wanted: Wanted::ALL,
                rpm_from_speed: false,
            }];
            scene.extend(shown.iter().enumerate().map(|(i, moment)| CarNow {
                id: i as u32 + 1,
                moment,
                horn: 0,
                wanted: Wanted {
                    near_engine: true,
                    ..Wanted::default()
                },
                rpm_from_speed: true,
            }));
            // A fifth car: the ghost of the race before. There was none, so it stands at the start, and is heard there.
            scene.push(CarNow {
                id: 9,
                moment: &waiting,
                horn: 0,
                wanted: Wanted {
                    near_engine: true,
                    ..Wanted::default()
                },
                rpm_from_speed: true,
            });
            let countdown = match (m.beep, m.go) {
                (_, true) => Some(Sound::Go),
                (true, _) => Some(Sound::Beep),
                _ => None,
            };
            ours.push(ears.step(&Scene {
                camera: &camera,
                camera_speed: m.speed,
                cars: &scene,
                countdown,
                die: dice.get(&step).copied().unwrap_or(0),
                fades: None,
            }));
        }

        // Plays by their sound, in the order they began.
        // In the last step the race is left, and everything stops.
        let end = own.moments.len() as i64 - first as i64 - 1;
        ours.truncate(first + end as usize);
        let mut starts: HashMap<u32, (Sound, i64, i64)> = HashMap::new();
        for (i, step) in ours.iter().enumerate() {
            for h in step {
                let at = i as i64 - first as i64;
                starts.entry(h.play).or_insert((h.sound, at, at)).2 = at;
            }
        }
        let mut waiting: Vec<(u32, (Sound, i64, i64))> = starts.into_iter().collect();
        waiting.sort_unstable();
        let mut pairs: HashMap<u32, u64> = HashMap::new();
        let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
        let mut note = |what: String, example: String| {
            wrong.entry(what).or_insert((0, example)).0 += 1;
        };
        for (play, (sound, step)) in &log.sounds {
            if *step >= end {
                continue;
            }
            // The boost begins in the physics, before the log's step counts on.
            let step = step + i64::from(sound.ends_with("speedboost"));
            let was_there = all
                .iter()
                .any(|l| l["play"] == *play && l["call"] == "was playing");
            let same = |(_, (s, at, last)): &(u32, (Sound, i64, i64))| {
                s.id() == *sound
                    && if was_there {
                        *at <= 0 && *last >= 0
                    } else {
                        *at == step
                    }
            };
            match waiting.iter().position(same) {
                Some(i) => drop(pairs.insert(waiting.remove(i).0, *play)),
                None => note(format!("missing {sound}"), format!("step {step}")),
            }
        }
        for (_, (sound, at, last)) in waiting.iter().filter(|w| {
            // The log learns of a sound that has begun before it only when it changes, which a beep never does.
            let is_beep = matches!(w.1.0, Sound::Beep | Sound::Go);
            w.1.2 >= 0 && !(is_beep && w.1.1 < 0)
        }) {
            note(
                format!("too many {}", sound.id()),
                format!("step {at} to {last}"),
            );
        }
        // Nothing of ours ends before the game's does: one that repeats goes on until it is stopped, and to any other nothing more happens.
        let mut lasts: HashMap<u32, i64> = HashMap::new();
        for (i, step) in ours.iter().enumerate() {
            let at = i as i64 - first as i64;
            lasts.extend(step.iter().map(|h| (h.play, at)));
        }
        for (play, theirs) in &pairs {
            let last = lasts[play];
            let sound = &log.sounds[theirs].0;
            let until = match log.stops.get(theirs) {
                Some(stop) => *stop - 1,
                None if sound.contains("car_") || sound.contains("skid") => end - 1,
                None => log
                    .after
                    .get(theirs)
                    .map_or(last, |a| *a.keys().next_back().unwrap()),
            };
            if last < until.min(end - 1) {
                note(
                    format!("ends too early: {sound}"),
                    format!("step {last}, not {until}"),
                );
            }
        }
        let (mut compared, mut same) = (0u64, 0u64);
        for (i, step) in ours.iter().enumerate().skip(first) {
            let at = i as i64 - first as i64;
            for h in step {
                let Some(play) = pairs.get(&h.play) else {
                    continue;
                };
                let stopped = log.stops.get(play).copied();
                if stopped.is_some_and(|s| s <= at) {
                    note(
                        format!("goes on: {}", h.sound.id()),
                        format!("step {at}, stopped at {stopped:?}"),
                    );
                    continue;
                }
                let Some(l) = log.at(*play, at) else { continue };
                for (what, a, b) in [
                    ("volume", i64::from(h.volume), l.volume),
                    ("pan", i64::from(h.pan), l.pan),
                    ("pitch", i64::from(h.pitch), l.pitch),
                ] {
                    compared += 1;
                    if a == b {
                        same += 1;
                    } else {
                        let other = if h.sound.is_loop() && *play < 1 {
                            " of the other car"
                        } else {
                            ""
                        };
                        note(
                            format!("{what} of {}{other}", h.sound.id()),
                            format!("step {at}: ours {a}, the game {b}"),
                        );
                    }
                }
            }
        }
        println!(
            "{name}: {} steps, {} sounds, {same} of {compared} numbers the same",
            end,
            pairs.len()
        );
        for (what, (n, example)) in &wrong {
            println!("    {n} x {what} ({example})");
            bad += n;
        }
    }
    assert_eq!(bad, 0, "differences from the real game");
}

/// What a recording without buttons lets us work out, against what the same drive really did. Drives of all 90 races by buttons, recorded
/// in the game's format.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn guesses_against_the_truth() {
    let data = std::fs::read(variable("TMDS_ROM")).expect("the ROM");
    let rom = Rom::open(&data).expect("the ROM");
    let game = Game::new(&rom);
    let folder = variable("TMDS_EMULATOR_TRACES");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .expect("the traces")
        .map(|f| f.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with("-finish.jsonl"))
        .collect();
    files.sort();
    assert!(files.len() >= 90, "only {} drives", files.len());
    // Per environment and kind: right, too many, missed.
    let mut found: BTreeMap<(&str, &str), [usize; 3]> = BTreeMap::new();
    let mut loudness: Vec<i32> = Vec::new();
    for path in &files {
        let trace = lines(path);
        let (world, _, keys, _) = game.drive(&trace);
        let env = world.car.car;
        let exact = Motion::from_buttons(&world, &RunStart::default(), &keys);
        let mut drive = Drive::new(world.clone(), RunStart::default());
        drive.extend(&keys).unwrap();
        while drive.advance(1000).left > 0 && drive.progress().stop.is_none() {}
        let from = drive.first_record_update().unwrap();
        let ghost = Ghost::decode(&drive.header().to_file(drive.records())).unwrap();
        let guessed = Motion::from_recording(&ghost, env, Some(&world));
        // A record is written before the car moves on, so record 0 is the car after the update before that.
        let truth = &exact.moments[from - 1..from - 1 + drive.record_count()];
        for (r, m) in truth.iter().enumerate().step_by(97) {
            assert_eq!(
                Moment::of_record(&ghost, r as i64, None).frame.position,
                m.frame.position
            );
            assert_eq!(exact.at(r as i64), Some(m));
        }
        let guess = &guessed.moments[..truth.len()];
        let mut count = |kind, right: usize, more: usize, missed: usize| {
            let f = found.entry((env.name(), kind)).or_default();
            f[0] += right;
            f[1] += more;
            f[2] += missed;
        };
        let is = |b: bool| usize::from(b);
        for (t, g) in truth.iter().zip(guess) {
            count(
                "steps of sliding",
                is(t.slides && g.slides),
                is(!t.slides && g.slides),
                is(t.slides && !g.slides),
            );
        }
        // What is seen: pedals, lamps by their brightness, and how many puffs there are.
        for (r, (t, g)) in truth.iter().zip(guess).enumerate() {
            for (kind, t, g) in [
                ("steps of braking", t.brakes, g.brakes),
                ("steps of reversing", t.reverses, g.reverses),
            ] {
                count(kind, is(t && g), is(!t && g), is(t && !g));
            }
            let (a, b) = (r as i64 - exact.first, r as i64);
            let (t, g) = (exact.looks.lamps(a), guessed.looks.lamps(b));
            let (t, g) = (usize::from(t.brake), usize::from(g.brake));
            count(
                "brake lamps",
                t.min(g),
                g.saturating_sub(t),
                t.saturating_sub(g),
            );
            let puffs = |l: &Looks, i: i64, rear: bool| {
                let all = l.puffs(i);
                all.iter().filter(|p| (p.wheel > 1) == rear).count()
            };
            for (kind, rear) in [("puffs in front", false), ("puffs behind", true)] {
                let t = puffs(&exact.looks, a, rear);
                let g = puffs(&guessed.looks, b, rear);
                count(kind, t.min(g), g.saturating_sub(t), t.saturating_sub(g));
            }
        }
        // How loud the squealing is, which rises and falls by 18 of 127 a step: what is heard of all that.
        let squeal = |all: &[Moment]| -> Vec<usize> {
            let mut v = 0i32;
            let next = |m: &Moment| {
                v = (v + if m.slides { 18 } else { -18 }).clamp(0, 127);
                v as usize
            };
            all.iter().map(next).collect()
        };
        for (t, g) in squeal(truth).into_iter().zip(squeal(guess)) {
            count(
                "squealing",
                t.min(g),
                g.saturating_sub(t),
                t.saturating_sub(g),
            );
        }
        // An event is found if there is one within a tenth of a second.
        let mut events = |kind, there: &dyn Fn(&Moment) -> bool| {
            let steps = |all: &[Moment]| -> Vec<usize> {
                (0..all.len()).filter(|i| there(&all[*i])).collect()
            };
            let (t, g) = (steps(truth), steps(guess));
            let near = |a: usize, all: &[usize]| all.iter().any(|b| a.abs_diff(*b) <= 6);
            let right = t.iter().filter(|a| near(**a, &g)).count();
            let more = g.iter().filter(|a| !near(**a, &t)).count();
            count(kind, right, more, t.len() - right);
        };
        events("crashes", &|m| m.crash.is_some());
        events("boosts", &|m| m.boost);
        events("hits of the edge", &|m| m.crash.is_some_and(|c| c.at_edge));
        for (i, t) in truth.iter().enumerate() {
            let near = &guess[i.saturating_sub(6)..(i + 7).min(guess.len())];
            if let (Some(t), Some(g)) = (t.crash, near.iter().find_map(|g| g.crash)) {
                loudness.push((i32::from(t.volume) - i32::from(g.volume)).abs());
            }
        }
    }
    loudness.sort_unstable();
    for ((env, kind), [right, more, missed]) in &found {
        println!("{env} {kind}: {right} right, {more} too many, {missed} missed");
    }
    let at = |share: usize| loudness[loudness.len() * share / 100];
    println!(
        "volume of a crash: off by {} in the middle, {} in 9 of 10",
        at(50),
        at(90)
    );
    // In parts of a hundred of what is really there, a little below what it was on 2026-12-23.
    for ((env, kind), [right, more, missed]) in &found {
        if right + missed == 0 {
            assert!(*more == 0 || *kind == "steps of reversing", "{env} {kind}");
            continue;
        }
        let share = |part: usize| part as f64 * 100.0 / (right + missed) as f64;
        let (least, most) = match *kind {
            "boosts" => (100.0, 0.0),
            "crashes" => (99.0, 15.0),
            "hits of the edge" => (100.0, 13.0),
            "puffs behind" => (79.0, 9.0),
            // Only guessed, and nobody sees them unless they ask for it. Reversing hardly ever happens in these drives.
            "steps of braking" | "brake lamps" | "puffs in front" | "steps of reversing" => {
                continue;
            }
            _ => (86.0, 10.5),
        };
        assert!(
            share(*right) >= least && share(*more) <= most,
            "{env} {kind}"
        );
    }
    assert!(at(50) == 0 && at(90) <= 6);
}
