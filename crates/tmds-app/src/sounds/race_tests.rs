//! The sound of a race: its switches in the real UI, and, against the user's own ROM (ignored by default), whole races from the session to
//! the samples. Nobody hears anything: the device only takes notes, and the mixes go into files.
//!
//! `cargo test --release -p tmds-app sounds::race_tests -- --include-ignored --nocapture` with `TMDS_ROM` and `TMDS_EMULATOR_TRACES`. With
//! `TMDS_LISTEN`, a folder, the mixes are written there as WAV files. They contain the game's recordings: not for the repository.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use tmds_core::cars::CarLibrary;
use tmds_core::ghosts::{Ghost, Medal};
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
use tmds_session::heard::{Heard, Sound};
use tmds_session::made_up::{SEEN, finish_jobs, race};
use tmds_session::{
    Caller, Effect, EffectsSet, ForWhom, GhostFile, GhostKey, GhostsFollow, GhostsSet, Picture,
    PlaybackPlay, Preset, Race, Session, SoundSet, Studio,
};
use tmds_sim::ghost::{About, write_ghost};
use tmds_sim::{Buttons, Drive, RunStart, World};

use super::mixer::Mixer;
use super::output::tests::{Fake, Told};
use super::panel::panel;
use super::race::{Kit, RaceSound};
use crate::data_source::LoadedFile;
use crate::rom_source::RomSource;
use crate::test_ui::Window;

// ---- the switches ----

/// A window with the panel over the made-up race.
fn window() -> (Window, Studio) {
    let w = Window::new(None, [700, 600]);
    let studio = w.host.studio();
    w.host.shell().session().open_race(Some(race()));
    (w, studio)
}

fn ui(studio: &Studio, error: Option<&'static str>) -> impl FnMut(&mut eframe::egui::Ui) {
    let studio = studio.clone();
    move |ui| {
        studio.tell_picture(Picture::Shown);
        panel(ui, &studio, error);
    }
}

#[test]
fn sound_is_off_at_first_and_one_click_away() {
    let (mut w, studio) = window();
    w.frame(vec![], ui(&studio, None));
    assert!(w.text.contains("Sound off"), "{}", w.text);
    assert!(!w.text.contains("There is sound"), "nobody has asked");
    w.click("Sound off", ui(&studio, None));
    w.frame(vec![], ui(&studio, None));
    assert!(studio.read().stage.sound.on);
    assert!(w.text.contains("Sound on") && w.text.contains("while the race plays"));
    studio.send(PlaybackPlay::of());
    w.frame(vec![], ui(&studio, None));
    w.frame(vec![], ui(&studio, None));
    assert!(!w.text.contains("There is sound"), "{}", w.text);
    // What is wrong with the device takes the place of every other reason.
    w.frame(vec![], ui(&studio, Some("No sound device was found.")));
    assert!(w.text.contains("No sound device was found."));
    w.click("Sound on", ui(&studio, None));
    w.frame(vec![], ui(&studio, None));
    assert!(!studio.read().stage.sound.on);
    assert!(w.problems.is_empty(), "{:?}", w.problems);
}

#[test]
fn every_effect_has_its_switch() {
    let (mut w, studio) = window();
    w.frame(vec![], ui(&studio, None));
    for e in Effect::ALL {
        let before = studio.read().doc.effect(e);
        w.click(e.title(), ui(&studio, None));
        w.frame(vec![], ui(&studio, None));
        assert_eq!(studio.read().doc.effect(e).on, !before.on, "{e:?}");
    }
    for p in Preset::ALL {
        w.click(p.title(), ui(&studio, None));
        w.frame(vec![], ui(&studio, None));
        assert_eq!(studio.read().doc.preset(), Some(p));
    }
    w.click("Everything", ui(&studio, None));
    // The first of these belongs to the first effect that has them.
    w.click("Followed ghost", ui(&studio, None));
    w.frame(vec![], ui(&studio, None));
    assert_eq!(
        studio.read().doc.effect(Effect::Engine).whose,
        ForWhom::Followed
    );
    assert_eq!(studio.read().doc.preset(), None);
    assert!(w.problems.is_empty(), "{:?}", w.problems);
}

// ---- with the game ----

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

impl Game {
    /// A session with this race, its medals read and all shown, and what it is driven on.
    fn open(&self, source: TrackSource) -> (Session, World) {
        let made = self.rom.with_views(|_, vfs| {
            let options = PlaceOptions::default();
            let track = self.tracks.load(vfs, &source, options).unwrap();
            let world = World::load(vfs, &self.tracks, &self.cars, &track).unwrap();
            (Arc::new(track), world)
        });
        let (track, world) = made.unwrap();
        let env = track.placement.environment;
        let chase = *self.tracks.chase1_params(env);
        let mut s = Session::default();
        s.open_race(Race::new(source, env, chase, Some(track)));
        self.read(&mut s);
        s.run(
            Caller::Person,
            GhostsSet {
                shown: true.into(),
                ..GhostsSet::of(Medal::Silver)
            }
            .into(),
        )
        .unwrap();
        s.run(
            Caller::Person,
            SoundSet {
                on: true.into(),
                volume: 1.0.into(),
            }
            .into(),
        )
        .unwrap();
        (s, world)
    }

    fn read(&self, s: &mut Session) {
        s.start_jobs();
        while let Some(ask) = s.next_ask() {
            let path = ask.ghost.path().expect("a medal of a race");
            let read = self
                .rom
                .with_views(|_, vfs| vfs.read_path(&path).unwrap().to_vec());
            s.answer(ask, read);
        }
        finish_jobs(s);
    }

    /// Puts a drive of the emulator traces into the project, as a ghost with its buttons, and follows it.
    fn put_drive(&self, s: &mut Session, world: &World, source: TrackSource, trace: &str) {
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
        let mut drive = Drive::new(world.clone(), RunStart::default());
        drive.extend(&keys).unwrap();
        while drive.advance(1000).left > 0 && drive.progress().stop.is_none() {}
        let about = About {
            skin: None,
            driver: None,
            date_utc: None,
            with_track: false,
        };
        let file = write_ghost(&drive, &about).expect("a ghost file");
        let ghost = Ghost::decode(&file).expect("a ghost");
        // With what is behind the records, whether the project keeps that of a file by itself or not.
        let whole = GhostFile {
            bytes: file.as_slice().into(),
            ..GhostFile::new(source, &file, &ghost)
        };
        s.put_ghosts(vec![whole]);
        self.read(s);
        s.run(Caller::Person, GhostsFollow::of(GhostKey::Number(1)).into())
            .expect("it is there");
    }
}

/// Plays the race from its start to its end through [`RaceSound`]. What the device was told.
fn play(game: &Game, s: &mut Session, world: &World) -> Vec<Vec<Heard>> {
    let told = Rc::new(RefCell::new(Told::default()));
    let mut sound = RaceSound::on(Box::new(Fake(Rc::clone(&told))));
    s.run(Caller::Person, PlaybackPlay::of().into())
        .expect("it plays");
    while s.state().stage.transport.playing {
        let world = |_: &Race| Some(world.clone());
        sound.turn(s.state(), Some(&game.rom), world, None);
        assert_eq!(sound.error(), None);
        s.advance(512.0 / 30_631.0, SEEN);
    }
    sound.turn(s.state(), Some(&game.rom), |_| None, None);
    let mut told = told.borrow_mut();
    assert_eq!(told.opened, 1);
    assert_eq!(told.silences, 1, "at the end");
    std::mem::take(&mut told.steps)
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

/// Mixes it, tells how loud it is, and writes it to `TMDS_LISTEN`.
fn mix(game: &Game, race: &Race, steps: &[Vec<Heard>], name: &str) {
    let kit = Kit::read(&game.rom, race).expect("the recordings");
    let make = || {
        let mut m = Mixer::new(Arc::clone(&kit.bank), f64::from(RATE), 1.0);
        let mut out = Vec::new();
        for s in steps {
            m.step(s, &mut out);
        }
        out
    };
    let out = make();
    assert_eq!(out, make(), "the same every time");
    let seconds = steps.len() as f64 * 512.0 / 30_631.0;
    assert!((out.len() as f64 / 2.0 / f64::from(RATE) - seconds).abs() < 0.001);
    let peak = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    let square: f64 = out.iter().map(|s| f64::from(*s).powi(2)).sum();
    let loudness = 10.0 * (square / out.len() as f64).log10();
    let bent = out.iter().filter(|s| s.abs() > 0.7).count() as f64 / out.len() as f64;
    let most = steps.iter().map(Vec::len).max().unwrap_or(0);
    println!(
        "{name}: {seconds:.1} s, peak {peak:.2}, {loudness:.1} dB, {:.3} % bent, up to {most} sounds at once",
        bent * 100.0
    );
    assert!(peak > 0.1 && peak <= 1.0, "{peak}");
    if let Some(folder) = std::env::var_os("TMDS_LISTEN").filter(|v| !v.is_empty()) {
        let path = Path::new(&folder).join(format!("{name}.wav"));
        std::fs::write(&path, wav(&out, RATE)).expect("written");
        println!("    {}", path.display());
    }
}

fn started(steps: &[Vec<Heard>], is: impl Fn(Sound) -> bool) -> usize {
    let plays = steps.iter().flatten().filter(|h| is(h.sound));
    let plays: std::collections::HashSet<u32> = plays.map(|h| h.play).collect();
    plays.len()
}

/// StadiumC2 is `sta/medium/1`.
fn source(path: &str) -> TrackSource {
    TrackSource::parse(path).expect("a race")
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_medal_ghost_from_start_to_finish() {
    let game = game();
    let (mut s, world) = game.open(source("sta/easy/0"));
    let steps = play(&game, &mut s, &world);
    let race = s.state().race.as_ref().expect("a race");
    let passed = race.driver(Medal::Gold.into()).expect("gold").splits.len();
    let is_checkpoint = |s| matches!(s, Sound::Checkpoint(_));
    assert_eq!(started(&steps, is_checkpoint), passed);
    assert_eq!(started(&steps, |s| s == Sound::Go), 1);
    mix(&game, race, &steps, "StadiumB1-gold");

    s.run(
        Caller::Person,
        EffectsSet {
            preset: Some(Preset::Everything),
            ..EffectsSet::of()
        }
        .into(),
    )
    .unwrap();
    let steps = play(&game, &mut s, &world);
    let race = s.state().race.as_ref().expect("a race");
    assert!(started(&steps, is_checkpoint) > passed);
    mix(&game, race, &steps, "StadiumB1-everything");
}

/// Drives whose buttons are in their files: with drifts, with crashes, with boosts.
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
        let source = source(track);
        let (mut s, world) = game.open(source);
        game.put_drive(&mut s, &world, source, trace);
        let how = s.call(Caller::Person, "effects.get", serde_json::json!({}));
        assert_eq!(how.expect("an answer")["skid"]["how"], "exact");
        let steps = play(&game, &mut s, &world);
        let skids = started(&steps, |s| {
            matches!(s, Sound::SkidTarmac | Sound::SkidOther)
        });
        let crashes = started(&steps, |s| matches!(s, Sound::Crash(_)));
        println!("{name}: {skids} skids, {crashes} crashes");
        assert!(skids > 0 && crashes > 0);
        let race = s.state().race.as_ref().expect("a race");
        mix(&game, race, &steps, name);
    }
}
