//! `step_batch` gives what `step` gives, for every car, whatever the number of threads: on the made-up course, and with `TMDS_ROM` on the
//! 90 races and in the six drives recorded from the real game.

mod made_up;

use made_up::Rng;
use tmds_core::pieces::Environment;
use tmds_sim::{Buttons, Events, State, Stop, World, Worlds, step, step_batch};

/// Buttons that change now and then, mostly with gas, sometimes X or Y. `straight`: hardly anything but gas, to get to a checkpoint.
fn buttons(rng: &mut Rng, before: Buttons, straight: bool) -> Buttons {
    if rng.below(12) != 0 {
        return before.without(Buttons::RESPAWN | Buttons::RESTART);
    }
    if straight && rng.below(40) != 0 {
        return Buttons::ACCELERATE;
    }
    let mut b = Buttons(rng.next() as u16 & 0x0F2);
    if rng.below(4) != 0 {
        b = b | Buttons::ACCELERATE;
    }
    match rng.below(150) {
        0 => b = b | Buttons::RESPAWN,
        1 => b = b | Buttons::RESTART,
        _ => {}
    }
    Buttons::from_pad(b, before)
}

/// Runs `f` in a pool with this many threads, where there are pools.
fn with_threads<T: Send>(threads: usize, f: impl FnOnce() -> T + Send) -> T {
    #[cfg(feature = "parallel")]
    return rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
        .install(f);
    #[cfg(not(feature = "parallel"))]
    {
        let _ = threads;
        f()
    }
}

/// Drives `cars` cars, car `i` in world `i % worlds.len()`, once alone and once in a batch, and compares state and result after every
/// update. Gives the number of updates compared, and how many of them put a car back, passed a checkpoint, finished, stopped.
fn compare(worlds: &[World], cars: usize, updates: usize, threads: usize) -> [usize; 5] {
    let of: Vec<u32> = (0..cars).map(|i| (i % worlds.len()) as u32).collect();
    let mut alone: Vec<State> = of
        .iter()
        .map(|&w| worlds[w as usize].start(Buttons::NONE))
        .collect();
    let mut batch = alone.clone();
    let mut results: Vec<Result<Events, Stop>> = vec![Ok(Events::default()); cars];
    let mut rngs: Vec<Rng> = (0..cars).map(|i| Rng(i as u64 * 7919 + 1)).collect();
    let mut held = vec![Buttons::NONE; cars];
    let mut seen = [0; 5];
    for update in 0..updates {
        for (i, h) in held.iter_mut().enumerate() {
            *h = buttons(&mut rngs[i], alone[i].buttons_before, i % 4 == 0);
        }
        with_threads(threads, || {
            step_batch(Worlds::each(worlds, &of), &mut batch, &held, &mut results);
        });
        for i in 0..cars {
            let world = &worlds[of[i] as usize];
            let one = step(world, &mut alone[i], held[i], &mut ());
            assert_eq!(one, results[i], "car {i}, update {update}");
            assert_eq!(alone[i], batch[i], "car {i}, update {update}");
            seen[0] += 1;
            match one {
                Ok(e) => {
                    seen[1] += usize::from(e.put_back.is_some());
                    seen[2] += usize::from(e.checkpoints != 0);
                    seen[3] += usize::from(e.finish.is_some());
                }
                Err(_) => {
                    seen[4] += 1;
                    alone[i] = world.start(Buttons::NONE);
                    batch[i] = alone[i];
                }
            }
        }
    }
    seen
}

#[test]
fn a_batch_is_single_steps_on_any_number_of_threads() {
    let worlds = Environment::ALL.map(made_up::course);
    for threads in [1, 3, 16] {
        let seen = compare(&worlds, 100, 1500, threads);
        assert_eq!(seen[0], 150_000);
        assert!(seen[1] > 0 && seen[2] > 0, "{seen:?}");
    }
}

#[test]
fn small_and_empty_batches() {
    let world = made_up::course(Environment::Stadium);
    step_batch(Worlds::one(&world), &mut [], &[], &mut []);
    compare(std::slice::from_ref(&world), 1, 300, 4);
}

#[test]
#[should_panic(expected = "one of everything for each car")]
fn lists_of_different_lengths_are_refused() {
    let world = made_up::course(Environment::Stadium);
    let mut states = [world.start(Buttons::NONE); 2];
    let mut results = [Ok(Events::default()); 2];
    step_batch(
        Worlds::one(&world),
        &mut states,
        &[Buttons::NONE],
        &mut results,
    );
}

// ---- with the game ----

/// The races of the game, by name.
fn races() -> Vec<(String, World)> {
    use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
    use tmds_core::{cars::CarLibrary, rom::Rom, vfs::Vfs};
    let path = std::env::var_os("TMDS_ROM").expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).unwrap();
    let rom = Rom::open(&bytes).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let tracks = TrackLibrary::from_rom(&rom, &vfs).unwrap();
    let cars = CarLibrary::from_vfs(&vfs).unwrap();
    TrackSource::with_track_table()
        .into_iter()
        .filter(|s| s.kind == TrackKind::Race)
        .map(|s| {
            let track = tracks.load(&vfs, &s, PlaceOptions::default()).unwrap();
            (s.name(), World::load(&vfs, &tracks, &cars, &track).unwrap())
        })
        .collect()
}

/// For a browser's workers: `to_bytes` gives nothing where what is read back is not equal in every field.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_race_can_be_carried_as_bytes() {
    let mut most = 0;
    for (name, world) in races() {
        let bytes = world.to_bytes().unwrap_or_else(|| panic!("{name}"));
        most = most.max(bytes.len());
    }
    eprintln!("at most {most} bytes");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_batch_is_single_steps_on_the_races() {
    let worlds: Vec<World> = races().into_iter().map(|r| r.1).collect();
    assert_eq!(worlds.len(), 90);
    let seen = compare(&worlds, 720, 4000, 16);
    eprintln!("updates, put back, checkpoints, finishes, stops: {seen:?}");
    assert!(seen[1] > 1000 && seen[2] > 50, "{seen:?}");
}

/// The button files of `tools/emulator-trace/cases`, whose drives `tmds-oracle` compares with the real game: each driven by many cars
/// in one batch, every one a little later than the one before, against single steps.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_recorded_drives_in_one_batch() {
    const CARS_EACH: usize = 20;
    let cases = [
        ("stadium-straight", "sta/practice/0"),
        ("stadium-steer-brake-restart", "sta/practice/0"),
        ("stadium-loop", "sta/easy/2"),
        ("stadium-respawn", "sta/easy/2"),
        ("desert-landing", "des/easy/0"),
        ("rally-finish", "ral/easy/1"),
    ];
    let races = races();
    let (mut list, mut files) = (Vec::new(), Vec::new());
    for (file, race) in cases {
        list.push(races.iter().find(|r| r.0 == race).unwrap().1.clone());
        let path = format!(
            "{}/../../tools/emulator-trace/cases/{file}.txt",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap();
        let (head, rest): (Vec<&str>, Vec<&str>) = text.lines().partition(|l| l.starts_with('#'));
        let before = head
            .iter()
            .find_map(|l| l.strip_prefix("# begins at update "))
            .expect("where the file begins");
        let mut keys = vec![Buttons::NONE; before.trim().parse().unwrap()];
        for part in rest.iter().flat_map(|l| l.split_whitespace()) {
            let (names, n) = part.split_once(':').unwrap();
            let held = names.split('+').fold(Buttons::NONE, |held, name| {
                held | match name {
                    "a" => Buttons::ACCELERATE,
                    "b" => Buttons::BRAKE,
                    "left" => Buttons::LEFT,
                    "right" => Buttons::RIGHT,
                    "x" => Buttons::RESPAWN,
                    "y" => Buttons::RESTART,
                    "-" => Buttons::NONE,
                    other => panic!("{path}: button {other:?}"),
                }
            });
            keys.extend(std::iter::repeat_n(held, n.parse().unwrap()));
        }
        files.push(keys);
    }
    let cars = cases.len() * CARS_EACH;
    let of: Vec<u32> = (0..cars).map(|i| (i % cases.len()) as u32).collect();
    let mut states: Vec<State> = of
        .iter()
        .map(|&w| list[w as usize].start(Buttons::NONE))
        .collect();
    let mut alone = states.clone();
    let mut results = vec![Ok(Events::default()); cars];
    let mut finishes = Vec::new();
    let mut compared = 0;
    for update in 0..files.iter().map(Vec::len).max().unwrap() + CARS_EACH {
        let held: Vec<Buttons> = (0..cars)
            .map(|i| {
                let late = i / cases.len();
                let file = &files[i % cases.len()];
                update
                    .checked_sub(late)
                    .and_then(|u| file.get(u).copied())
                    .unwrap_or(Buttons::NONE)
            })
            .collect();
        with_threads(16, || {
            step_batch(Worlds::each(&list, &of), &mut states, &held, &mut results);
        });
        for i in 0..cars {
            let one = step(&list[of[i] as usize], &mut alone[i], held[i], &mut ());
            assert_eq!((one, alone[i]), (results[i], states[i]), "car {i}");
            compared += 1;
            if i < cases.len()
                && let Ok(Events {
                    finish: Some(t), ..
                }) = one
            {
                finishes.push((cases[i].0, t));
            }
        }
    }
    eprintln!("{compared} updates, {finishes:?}");
    // The time of the real game, 28.797 s, as its car gets it: without the lowest five bits.
    assert_eq!(finishes.len(), 1);
    assert_eq!(
        (finishes[0].0, finishes[0].1 & !0x1F),
        ("rally-finish", 117_952)
    );
}
