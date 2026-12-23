//! Steps per second on one core, on the game's own tracks:
//! `cargo run --release -p tmds-sim --example speed -- <rom> [updates per track]`.

#![deny(clippy::float_arithmetic)]

use std::time::Instant;

use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_sim::{Buttons, Detail, State, Trace, World, step};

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

fn drive<T: Trace>(world: &World, updates: u64, trace: &mut T) -> (u64, u64) {
    let (mut done, mut stops) = (0, 0);
    let mut driver = Driver {
        seed: 1,
        held: Buttons::NONE,
        left: 0,
    };
    let mut state = world.start(Buttons::NONE);
    while done < updates {
        match step(world, &mut state, driver.next(), trace) {
            Ok(()) => done += 1,
            Err(_) => {
                stops += 1;
                state = world.start(Buttons::NONE);
            }
        }
    }
    std::hint::black_box(state.hash64());
    (done, stops)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let bytes = std::fs::read(args.next().ok_or("give the path of the ROM")?)?;
    let updates: u64 = args.next().map_or(Ok(50_000), |a| a.parse())?;
    let rom = Rom::open(&bytes)?;
    let vfs = Vfs::from_rom(&rom)?;
    let tracks = TrackLibrary::from_rom(&rom, &vfs)?;
    let cars = CarLibrary::from_vfs(&vfs)?;
    println!("state: {} bytes", size_of::<State>());
    for environment in Environment::ALL {
        let mut worlds = Vec::new();
        for source in TrackSource::with_track_table() {
            if source.kind == TrackKind::Race && source.folder_environment == Some(environment) {
                let track = tracks.load(&vfs, &source, PlaceOptions::default())?;
                worlds.push(World::load(&vfs, &tracks, &cars, &track)?);
            }
        }
        let run = |name: &str, f: &dyn Fn(&World) -> (u64, u64)| {
            let begin = Instant::now();
            let (done, stops) = worlds
                .iter()
                .map(f)
                .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            let per_second = u128::from(done) * 1_000_000 / begin.elapsed().as_micros().max(1);
            println!(
                "{environment:?}, {name}: {per_second} updates per second ({} tracks, {done} updates, {stops} stops)",
                worlds.len()
            );
        };
        run("no trace", &|w| drive(w, updates, &mut ()));
        run("every detail", &|w| drive(w, updates, &mut Everything(0)));
    }
    Ok(())
}
