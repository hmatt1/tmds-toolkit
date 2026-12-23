//! How fast the simulation is, on the game's own tracks:
//! `cargo run --release -p tmds-sim --example speed -- <rom> [updates per track]`.
//!
//! Updates per second on one core and on all, with and without a trace; the time for a one-minute drive, for changing one in the middle, and
//! for a reset. For the same in WebAssembly see `made_up_speed.rs`.

#![deny(clippy::float_arithmetic)]

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_sim::{Buttons, Detail, Drive, RunStart, State, Trace, World, step};

/// Takes every value of a step, and does next to nothing with it.
struct Everything(u64);

impl Trace for Everything {
    const DETAILS: bool = true;
    fn detail(&mut self, detail: &Detail<'_>) {
        self.0 += u64::from(matches!(std::hint::black_box(detail), Detail::Hit { .. }));
    }
}

/// Held buttons that change at random, mostly driving forward.
struct Driver {
    seed: u64,
    held: Buttons,
    left: u32,
}

impl Driver {
    fn new(seed: u64) -> Self {
        Self {
            seed,
            held: Buttons::NONE,
            left: 0,
        }
    }
    fn next(&mut self) -> Buttons {
        if self.left == 0 {
            self.seed = self
                .seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let r = self.seed >> 33;
            self.left = 1 + (r % 60) as u32;
            self.held = Buttons::NONE;
            for (bit, of, button) in [(8, 10, Buttons::ACCELERATE), (1, 10, Buttons::BRAKE)] {
                if (r >> 6) % of < bit {
                    self.held = self.held | button;
                }
            }
            self.held = self.held
                | [Buttons::NONE, Buttons::LEFT, Buttons::RIGHT][((r >> 12) % 3) as usize];
        }
        self.left -= 1;
        self.held
    }
}

fn drive<T: Trace>(world: &World, updates: u64, trace: &mut T) -> u64 {
    let mut done = 0;
    let mut driver = Driver::new(1);
    let mut state = world.start(Buttons::NONE);
    while done < updates {
        match step(world, &mut state, driver.next(), trace) {
            Ok(_) => done += 1,
            Err(_) => state = world.start(Buttons::NONE),
        }
    }
    std::hint::black_box(&state);
    done
}

fn per_second(updates: u64, time: Duration) -> u128 {
    u128::from(updates) * 1_000_000 / time.as_micros().max(1)
}

/// The middle of several times.
fn typical(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let bytes = std::fs::read(args.next().ok_or("give the path of the ROM")?)?;
    let updates: u64 = args.next().map_or(Ok(100_000), |a| a.parse())?;
    let rom = Rom::open(&bytes)?;
    let vfs = Vfs::from_rom(&rom)?;
    let tracks = TrackLibrary::from_rom(&rom, &vfs)?;
    let cars = CarLibrary::from_vfs(&vfs)?;
    let cores = std::thread::available_parallelism()?.get();
    println!("state: {} bytes; {cores} threads", size_of::<State>());
    for environment in Environment::ALL {
        let mut worlds = Vec::new();
        for source in TrackSource::with_track_table() {
            if source.kind == TrackKind::Race && source.folder_environment == Some(environment) {
                let track = tracks.load(&vfs, &source, PlaceOptions::default())?;
                worlds.push(World::load(&vfs, &tracks, &cars, &track)?);
            }
        }
        let one = |f: &dyn Fn(&World) -> u64| {
            let begin = Instant::now();
            let done = worlds.iter().map(f).sum();
            per_second(done, begin.elapsed())
        };
        let plain = one(&|w| drive(w, updates, &mut ()));
        let traced = one(&|w| drive(w, updates / 4, &mut Everything(0)));
        // Every thread drives every track in turn.
        let done = AtomicU64::new(0);
        let next = AtomicUsize::new(0);
        let begin = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..cores {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= cores * worlds.len() {
                            return;
                        }
                        let n = drive(&worlds[i % worlds.len()], updates, &mut ());
                        done.fetch_add(n, Ordering::Relaxed);
                    }
                });
            }
        });
        let all = per_second(done.into_inner(), begin.elapsed());

        // A drive of one minute, with everything a ghost needs; then a change 1 second and 30 seconds before its end; a reset.
        const MINUTE: usize = 3590 + 181;
        let mut minute = Vec::new();
        let mut late = Vec::new();
        let mut middle = Vec::new();
        let mut reset = Vec::new();
        for w in &worlds {
            let mut driver = Driver::new(5);
            let list: Vec<Buttons> = (0..MINUTE).map(|_| driver.next()).collect();
            let mut d = Drive::new(w.clone(), RunStart::default());
            d.extend(&list)?;
            let begin = Instant::now();
            let p = d.advance(usize::MAX);
            if p.driven < MINUTE {
                continue;
            }
            minute.push(begin.elapsed());
            for (from, times) in [(MINUTE - 60, &mut late), (MINUTE - 1800, &mut middle)] {
                let mut tail = list[from..].to_vec();
                tail[0] = Buttons::BRAKE;
                let begin = Instant::now();
                d.change_from(from, &tail)?;
                d.advance(usize::MAX);
                times.push(begin.elapsed());
            }
            let begin = Instant::now();
            for _ in 0..100 {
                std::hint::black_box(w.start(Buttons::NONE));
            }
            reset.push(begin.elapsed() / 100);
        }
        println!(
            "{environment:?}: {plain} updates per second on one core, {traced} with every detail traced, {all} on all; \
             one minute {:?}, changed 1 s before its end {:?}, 30 s before it {:?}; a reset {:?}",
            typical(minute),
            typical(late),
            typical(middle),
            typical(reset)
        );
    }
    Ok(())
}
