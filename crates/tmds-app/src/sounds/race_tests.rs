//! The sound of whole races, from the session to the samples, against the user's own ROM (ignored by default; it fails, never passes,
//! without `TMDS_ROM`). Nobody hears anything: the device only takes notes, and the mixes go into files.
//!
//! `cargo test --release -p tmds-app sounds::race_tests -- --include-ignored --nocapture` with `TMDS_ROM` and `TMDS_EMULATOR_TRACES`. With
//! `TMDS_LISTEN`, a folder, the mixes are written there as WAV files. They contain the game's recordings: not for the repository.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tmds_core::cars::CarLibrary;
use tmds_core::ghosts::{Ghost, Medal, SplitPoint};
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
use tmds_session::heard::{Heard, Sound, Worth};
use tmds_session::made_up::SEEN;
use tmds_session::{
    Buttons, Caller, Command, DriveStart, EffectsSet, GhostFile, GhostKey, GhostsFollow, GhostsSet,
    Moment, PlaybackPlay, PlaybackSeek, Preset, Race, Shell, SoundSet, World,
};
use tmds_sim::ghost::{About, write_ghost};
use tmds_sim::{Drive, RunStart};

use super::mixer::Mixer;
use super::output::tests::{Fake, Told};
use super::race::{Kit, RaceSound};
use crate::data_source::LoadedFile;
use crate::rom_source::RomSource;

const STEP: f64 = 512.0 / 30_631.0;

fn variable(name: &str) -> PathBuf {
    let v = std::env::var_os(name).filter(|v| !v.is_empty());
    let v = v.unwrap_or_else(|| panic!("{name} is not set; see docs/development.md"));
    PathBuf::from(v)
}

struct Game {
    rom: Rc<RomSource>,
    tracks: TrackLibrary,
    cars: CarLibrary,
}

fn game() -> Game {
    let bytes = std::fs::read(variable("TMDS_ROM")).expect("the ROM");
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    let rom = RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1))
        .map_err(|(_, r)| r)
        .expect("the supported ROM opens");
    let libraries = rom.with_views(|rom, vfs| {
        let tracks = TrackLibrary::from_rom(rom, vfs).unwrap();
        (tracks, CarLibrary::from_vfs(vfs).unwrap())
    });
    let (tracks, cars) = libraries.unwrap();
    Game {
        rom: Rc::new(rom),
        tracks,
        cars,
    }
}

/// An open race, with whoever watches or drives it.
struct Hall<'a> {
    game: &'a Game,
    shell: Shell,
    world: World,
    source: TrackSource,
    sound: RaceSound,
    told: Rc<RefCell<Told>>,
    /// What the longest turn took, and all of them.
    longest: Duration,
    all: (u32, Duration),
}

impl<'a> Hall<'a> {
    /// Silver is shown beside gold, and the sound is on.
    fn new(game: &'a Game, path: &str) -> Self {
        let source = TrackSource::parse(path).expect("a race");
        let made = game.rom.with_views(|_, vfs| {
            let options = PlaceOptions::default();
            let track = game.tracks.load(vfs, &source, options).unwrap();
            let world = World::load(vfs, &game.tracks, &game.cars, &track).unwrap();
            (Arc::new(track), world)
        });
        let (track, world) = made.unwrap();
        let env = track.placement.environment;
        let chase = *game.tracks.chase1_params(env);
        let shell = Shell::default();
        let race = Race::new(source, env, chase, Some(track));
        shell.session().open_race(race);
        let told = Rc::new(RefCell::new(Told::default()));
        let sound = RaceSound::on(Box::new(Fake(Rc::clone(&told))));
        let mut h = Self {
            game,
            shell,
            world,
            source,
            sound,
            told,
            longest: Duration::ZERO,
            all: (0, Duration::ZERO),
        };
        h.work();
        h.run(GhostsSet {
            shown: true.into(),
            ..GhostsSet::of(Medal::Silver)
        });
        h.run(SoundSet {
            on: true.into(),
            volume: 1.0.into(),
        });
        h
    }

    fn run(&self, c: impl Into<Command>) {
        let r = self.shell.session().run(Caller::Person, c.into());
        r.expect("the command works");
    }

    /// The host's part: files, grounds and jobs.
    fn work(&mut self) {
        let mut s = self.shell.session();
        s.start_jobs();
        while let Some(ask) = s.next_ask() {
            let path = ask.ghost.path().expect("a medal of a race");
            let rom = &self.game.rom;
            let read = rom.with_views(|_, vfs| vfs.read_path(&path).unwrap().to_vec());
            s.answer(ask, read);
        }
        while let Some(balloon) = s.next_ground() {
            s.answer_ground(balloon, Ok(self.world.clone()));
        }
        while let Some(mut slice) = s.next_slice() {
            slice.go(|| true);
            s.give_back(slice);
        }
    }

    fn turn(&mut self) {
        let start = Instant::now();
        let studio = self.shell.studio();
        self.sound.turn(&studio, Some(&self.game.rom), None);
        let took = start.elapsed();
        self.longest = self.longest.max(took);
        self.all = (self.all.0 + 1, self.all.1 + took);
        assert_eq!(self.sound.trouble(), None);
    }

    /// Plays the race from its start to its end. What the device was told.
    fn play(&mut self) -> Vec<Vec<Heard>> {
        let studio = self.shell.studio();
        self.run(PlaybackSeek::of(Moment::Step(0.0)));
        // What can be heard of the ghosts is asked for with the first steps, and worked out by jobs.
        for _ in 0..3 {
            self.run(PlaybackPlay::of());
            for _ in 0..20 {
                self.shell.session().advance(STEP, SEEN);
                self.turn();
                self.work();
            }
            self.run(PlaybackSeek::of(Moment::Step(0.0)));
        }
        self.run(tmds_session::PlaybackPause {});
        self.turn();
        (self.longest, self.all) = (Duration::ZERO, (0, Duration::ZERO));
        self.told.borrow_mut().steps.clear();
        self.run(PlaybackPlay::of());
        while studio.read().stage.transport.playing {
            self.shell.session().advance(STEP, SEEN);
            self.turn();
        }
        self.turn();
        println!(
            "a turn takes {:?}, the longest {:?}",
            self.all.1 / self.all.0,
            self.longest
        );
        std::mem::take(&mut self.told.borrow_mut().steps)
    }

    /// The buttons of a drive of the emulator traces, from the reset on.
    fn buttons(trace: &str) -> Vec<Buttons> {
        let path = variable("TMDS_EMULATOR_TRACES").join(trace);
        let text = std::fs::read_to_string(&path).expect("the trace");
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("JSON"))
            .collect();
        let count = lines[1]["frame_count"].as_i64().expect("a number");
        let mut keys = vec![Buttons::NONE; usize::try_from(count - 17).expect("the reset")];
        for l in &lines[1..] {
            let raw = Buttons(l["keys"].as_u64().expect("keys") as u16 & Buttons::ALL.0);
            keys.push(Buttons::from_pad(raw, keys[keys.len() - 1]));
        }
        keys
    }

    /// Puts such a drive into the project, as a ghost with its buttons, and follows it.
    fn put_drive(&mut self, trace: &str) {
        let mut drive = Drive::new(self.world.clone(), RunStart::default());
        drive.extend(&Self::buttons(trace)).unwrap();
        while drive.advance(1000).left > 0 && drive.progress().stop.is_none() {}
        let file = write_ghost(&drive, &About::default()).expect("a ghost file");
        let ghost = Ghost::decode(&file).expect("a ghost");
        let ghost = GhostFile::new(self.source, &file, &ghost);
        self.shell.session().put_ghosts(vec![ghost]);
        self.run(GhostsFollow::of(GhostKey::Number(1)));
        // Read, then its buttons are tried.
        for _ in 0..3 {
            self.work();
        }
    }
}

/// 16 bits, two channels.
fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = b"RIFF".to_vec();
    out.extend((data + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    for word in [16, 1 | 2 << 16, rate, rate * 4, 4 | 16 << 16] {
        out.extend(u32::to_le_bytes(word));
    }
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    let whole = samples.iter().map(|s| (s * 32767.0).round() as i16);
    out.extend(whole.flat_map(i16::to_le_bytes));
    out
}

const RATE: u32 = 48_000;

/// How often and how much the mixer's limit acts on the sum of the sounds, at a volume.
fn limited(kit: &Kit, steps: &[Vec<Heard>], name: &str, volume: f32) {
    // So quiet that it never acts, and then as loud as it was.
    const QUIET: f32 = 1.0 / 256.0;
    let mut m = Mixer::new(Arc::clone(&kit.bank), f64::from(RATE), QUIET);
    let mut sum = Vec::new();
    for s in steps {
        m.step(s, &mut sum);
    }
    let all = sum.len() as f64;
    let sum: Vec<f32> = sum.iter().map(|s| s.abs() * volume / QUIET).collect();
    let share = |least: f32| sum.iter().filter(|s| **s > least).count() as f64 / all * 100.0;
    let peak = sum.iter().copied().fold(0.0, f32::max);
    // What a tenth of a second loses, at most: that is how long an ear needs to hear it.
    let tenth = RATE as usize / 5;
    let lost = sum.chunks(tenth).map(|c| {
        let power = |f: &dyn Fn(f32) -> f32| c.iter().map(|s| f(*s).powi(2)).sum::<f32>();
        let before = power(&|s| s);
        if before == 0.0 {
            return 0.0;
        }
        10.0 * (before / power(&super::mixer::bend)).log10()
    });
    let lost: Vec<f32> = lost.collect();
    let most = lost.iter().copied().fold(0.0, f32::max);
    let heard = lost.iter().filter(|l| **l > 1.0).count() as f64 / lost.len() as f64 * 100.0;
    println!(
        "{name} at {volume:.2}: the sum is up to {peak:.2}; above 0.7 in {:.2} %, above 1 in {:.2} % of the samples; a tenth of a second loses up \
         to {most:.1} dB, and more than 1 dB in {heard:.1} % of them",
        share(0.7),
        share(1.0)
    );
}

/// What the game's files give for the open race.
fn kit(h: &Hall<'_>) -> Kit {
    let env = {
        let studio = h.shell.studio();
        let s = studio.read();
        let race = s.race.as_ref().expect("a race");
        race.env
    };
    Kit::read(&h.game.rom, env, false).expect("the recordings")
}

/// Mixes it, tells how loud it is, and writes it to `TMDS_LISTEN`.
fn mix(h: &Hall<'_>, steps: &[Vec<Heard>], name: &str) {
    let start = Instant::now();
    let kit = kit(h);
    let read = start.elapsed();
    let make = || {
        let mut m = Mixer::new(Arc::clone(&kit.bank), f64::from(RATE), 1.0);
        let mut out = Vec::new();
        for s in steps {
            m.step(s, &mut out);
        }
        out
    };
    let start = Instant::now();
    let out = make();
    let took = start.elapsed().as_secs_f64();
    assert_eq!(out, make(), "the same every time");
    let seconds = steps.len() as f64 * STEP;
    assert!((out.len() as f64 / 2.0 / f64::from(RATE) - seconds).abs() < 0.001);
    let peak = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    let square: f64 = out.iter().map(|s| f64::from(*s).powi(2)).sum();
    let loudness = 10.0 * (square / out.len() as f64).log10();
    limited(&kit, steps, name, 1.0);
    limited(&kit, steps, name, 0.49);
    let most = steps.iter().map(Vec::len).max().unwrap_or(0);
    println!(
        "{name}: {seconds:.1} s, peak {peak:.2}, {loudness:.1} dB, up to {most} sounds at once; mixed {:.0} times as fast, recordings read in \
         {read:?}",
        seconds / took
    );
    assert!(peak > 0.1 && peak <= 1.0, "{peak}");
    if let Some(folder) = std::env::var_os("TMDS_LISTEN").filter(|v| !v.is_empty()) {
        let path = Path::new(&folder).join(format!("{name}-3.wav"));
        // The engine is cut off where the race ends. The devices fade as well.
        let mut out = out;
        let fade = RATE as usize / 100 * 2;
        for (left, s) in out.iter_mut().rev().take(fade).enumerate() {
            *s *= left as f32 / fade as f32;
        }
        std::fs::write(&path, wav(&out, RATE)).expect("written");
        println!("    {}", path.display());
    }
}

/// The builder's sounds are there in every environment. The background goes round after 12 seconds, from its first sample.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_builders_sounds() {
    let game = game();
    for env in tmds_core::pieces::Environment::ALL {
        let start = Instant::now();
        let kit = Kit::read(&game.rom, env, true).expect("the recordings");
        println!("{env:?}: read in {:?}", start.elapsed());
        let seconds: std::collections::HashMap<Sound, f64> = kit.bank.seconds().collect();
        for s in Sound::of_building(env) {
            assert_eq!(s.is_loop(), s == Sound::Background(env));
            let all = seconds[&s];
            assert!(
                if s.is_loop() {
                    all > 11.9 && all < 12.1
                } else {
                    all < 0.6
                },
                "{s:?} {all}"
            );
        }
        let hears = Heard {
            play: 0,
            sound: Sound::Background(env),
            volume: 126,
            pan: 0,
            pitch: 0,
        };
        let mut m = Mixer::new(Arc::clone(&kit.bank), 48_000.0, 1.0);
        let mut out = Vec::new();
        (0..60 * 26).for_each(|_| m.step(&[hears], &mut out));
        // The second round is the first one again.
        let left = |s: f64| out[2 * (s * 48_000.0) as usize];
        let round = seconds[&Sound::Background(env)];
        let differ = |i: u32| {
            (left(1.0 + f64::from(i) / 997.0) - left(1.0 + round + f64::from(i) / 997.0)).abs()
        };
        let top = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
        let off = (0..9000).map(differ).fold(0.0, f32::max);
        println!("{env:?}: loudest {top:.3}, the rounds differ by {off:.4}");
        assert!(top > 0.01 && off < 0.2 * top);
        let plain = Kit::read(&game.rom, env, false).expect("the recordings");
        assert!(
            !plain.bank.has(Sound::Background(env)),
            "a race does not need it"
        );
    }
}

/// Many cars close to each other, each with all its sounds: louder than the game can ever be.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn a_crowd_with_everything() {
    let game = game();
    for (track, trace, name) in [
        ("sta/medium/1", "StadiumC2-finish.jsonl", "StadiumC2-crowd"),
        ("ral/easy/4", "RallyB5-finish.jsonl", "RallyB5-crowd"),
    ] {
        let mut h = Hall::new(&game, track);
        for _ in 0..13 {
            h.put_drive(trace);
        }
        for n in 1..=13 {
            h.run(GhostsSet {
                offset_steps: (n as i32 * 4 - 28).into(),
                ..GhostsSet::of(GhostKey::Number(n))
            });
        }
        h.run(EffectsSet {
            preset: Some(Preset::Everything),
            ..EffectsSet::of()
        });
        for _ in 0..3 {
            h.work();
        }
        let steps = h.play();
        let most = steps.iter().map(Vec::len).max();
        assert!(most > Some(30), "{most:?}");
        limited(&kit(&h), &steps, name, 1.0);
        limited(&kit(&h), &steps, name, 0.49);
    }
}

fn started(steps: &[Vec<Heard>], is: impl Fn(Sound) -> bool) -> usize {
    let plays = steps.iter().flatten().filter(|h| is(h.sound));
    let plays: std::collections::HashSet<u32> = plays.map(|h| h.play).collect();
    plays.len()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_medal_ghost_from_start_to_finish() {
    let game = game();
    let mut h = Hall::new(&game, "sta/easy/0");
    let steps = h.play();
    let passed = {
        let studio = h.shell.studio();
        let s = studio.read();
        let race = s.race.as_ref().expect("a race");
        let gold = race.driver(Medal::Gold.into()).expect("gold");
        let splits = gold.splits.iter();
        splits.filter(|s| s.point != SplitPoint::Finish).count()
    };
    let is_checkpoint = |s| matches!(s, Sound::Checkpoint(_));
    assert_eq!(started(&steps, is_checkpoint), passed);
    assert_eq!(started(&steps, |s| s == Sound::Go), 1);
    mix(&h, &steps, "StadiumB1-gold");

    h.run(EffectsSet {
        preset: Some(Preset::Everything),
        ..EffectsSet::of()
    });
    let steps = h.play();
    assert!(started(&steps, is_checkpoint) > passed);
    mix(&h, &steps, "StadiumB1-everything");
}

/// Drives whose buttons are in their files: with drifts, with crashes, with boosts. And the same driven live: what whoever drives hears is
/// what is heard of the kept drive.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn drives_with_their_buttons() {
    let game = game();
    for (track, trace, name) in [
        ("ral/easy/4", "RallyB5-finish.jsonl", "RallyB5-drifts"),
        (
            "sta/medium/1",
            "StadiumC2-finish.jsonl",
            "StadiumC2-crashes",
        ),
        ("des/hard/3", "DesertD4-finish.jsonl", "DesertD4-drive"),
    ] {
        let mut h = Hall::new(&game, track);
        h.put_drive(trace);
        let steps = h.play();
        let worth = h.shell.studio().read().worth_of(GhostKey::Number(1));
        assert_eq!(worth, Worth::Exact, "{name}");
        let skids = started(&steps, |s| {
            matches!(s, Sound::SkidTarmac | Sound::SkidOther)
        });
        let crashes = started(&steps, |s| matches!(s, Sound::Crash(_)));
        println!("{name}: {skids} skids, {crashes} crashes");
        assert!(skids > 0 && crashes > 0);
        mix(&h, &steps, name);

        // Live.
        let live = drive(&game, track, trace);
        let own = |all: &[Vec<Heard>]| {
            [
                started(all, |s| matches!(s, Sound::SkidTarmac | Sound::SkidOther)),
                started(all, |s| matches!(s, Sound::Crash(_))),
                started(all, |s| matches!(s, Sound::Boost(_))),
                started(all, |s| matches!(s, Sound::Checkpoint(_))),
            ]
        };
        assert_eq!(
            own(&live),
            own(&steps),
            "{name}: skids, crashes, boosts, checkpoints"
        );
        assert_eq!(started(&live, |s| s == Sound::Beep), 3);
    }
}

/// Somebody drives with these buttons, update by update. What the device was told.
fn drive(game: &Game, track: &str, trace: &str) -> Vec<Vec<Heard>> {
    let mut h = Hall::new(game, track);
    h.run(DriveStart::of());
    let studio = h.shell.studio();
    let is_there = || {
        let s = studio.read();
        s.drive.wheel().is_some_and(|w| w.has_begun())
    };
    while !is_there() {
        h.shell.session().advance(STEP / 2.0, SEEN);
        h.work();
    }
    for b in Hall::buttons(trace) {
        let held = {
            let s = studio.read();
            s.drive.wheel().expect("somebody drives").held()
        };
        {
            let mut s = h.shell.session();
            s.release(held.without(b));
            s.press(b.without(held));
        }
        let before = studio.read().drive.wheel().map(|w| w.step_now());
        while studio.read().drive.wheel().map(|w| w.step_now()) == before {
            h.shell.session().advance(STEP / 2.0, SEEN);
            h.turn();
            if !studio.read().drive.wheel().is_some_and(|w| w.is_running()) {
                break;
            }
        }
    }
    println!(
        "driven live: a turn takes {:?}, the longest {:?}",
        h.all.1 / h.all.0,
        h.longest
    );
    h.told.take().steps
}
