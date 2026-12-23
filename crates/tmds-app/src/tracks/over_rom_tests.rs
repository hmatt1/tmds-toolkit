//! The game's signs of the start against pictures of the running game (`docs/formats/race-display.md`). Ignored by default; they fail, never pass,
//! without `TMDS_ROM` and `TMDS_EMULATOR_TRACES`.

use std::path::{Path, PathBuf};

use tmds_core::ghosts::Medal;
use tmds_core::tracks::TimeOfDay;
use tmds_render::RgbaTexture;
use tmds_session::{GhostsSet, PlaybackSet, StartLamp, StartSign};

use super::camera::Mode;
use super::ghost_tests::rom_view;
use super::over::read_signs;
use super::rom_tests::rom_source;
use super::view_tests::picture;
use crate::model_view::Library;
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

const DRIVES: [&str; 5] = [
    "StadiumA1-finish",
    "StadiumC2-finish",
    "DesertC3-finish",
    "DesertD4-finish",
    "RallyB5-finish",
];

fn pictures() -> PathBuf {
    let v = std::env::var_os("TMDS_EMULATOR_TRACES").filter(|v| !v.is_empty());
    let v = v.expect("TMDS_EMULATOR_TRACES is not set; see docs/development.md");
    Path::new(&v).join("pictures")
}

/// A picture of the game's upper screen.
struct Shot {
    rgb: Vec<[u8; 3]>,
}

fn shot(drive: &str, step: i64) -> Shot {
    let path = pictures().join(format!("{drive}/step{step:05}_top.png"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let image = eframe::icon_data::from_png_bytes(&bytes).expect("a picture");
    assert_eq!((image.width, image.height), (256, 192));
    let rgb = image.rgba.as_chunks::<4>().0.iter();
    Shot {
        rgb: rgb.map(|p| [p[0], p[1], p[2]]).collect(),
    }
}

/// How many of a sign's pixels are not there, of how many, and by how much the others are off.
fn missing(shot: &Shot, (image, at): &(RgbaTexture, [i32; 2])) -> (usize, usize, u8) {
    let (mut missing, mut all, mut off) = (0, 0, 0);
    for (i, p) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
        if p[3] == 0 {
            continue;
        }
        let x = at[0] + (i as u32 % image.width) as i32;
        let y = at[1] + (i as u32 / image.width) as i32;
        let is = shot.rgb[y as usize * 256 + x as usize];
        let d = (0..3).map(|k| is[k].abs_diff(p[k])).max().unwrap_or(0);
        all += 1;
        if d > 8 {
            missing += 1;
        } else {
            off = off.max(d);
        }
    }
    (missing, all, off)
}

/// The pictures around the start of a drive: the number in the file's name, and the step of the race that this update made. The race begins with
/// the update in which the clock stands at 0.
fn moments(drive: &str) -> Vec<(i64, i64)> {
    let csv = std::fs::read_to_string(pictures().join(drive).join("moments.csv"));
    let csv = csv.expect("the list of pictures");
    let rows = csv
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>());
    let near: Vec<_> = rows
        .filter(|c| c[1].starts_with("countdown") || c[1] == "go")
        .map(|c| (c[0].parse::<i64>().expect("a number"), c[2] == "0.000"))
        .collect();
    let go = near.iter().find(|n| n.1).expect("the start").0;
    near.iter().map(|n| (n.0, n.0 - go)).collect()
}

/// Every pixel of every sign is where the game has it, and it changes when the game's does: the picture after an update shows its sign.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_signs_are_the_games() {
    let library = Library::new(Some(rom_source()));
    let signs = read_signs(&|p| library.read(p)).expect("the signs");
    let mut seen = [0; 5];
    for drive in DRIVES {
        for (number, step) in moments(drive) {
            let shot = shot(drive, number);
            let want = StartSign::at(step - 1);
            for (s, sign) in StartSign::ALL.iter().zip(&signs) {
                let (missing, all, off) = missing(&shot, sign);
                let is_there = missing == 0;
                assert_eq!(is_there, want == Some(*s), "{drive} {number}: {s:?}");
                if is_there {
                    assert!(off <= 5 && all > 100, "{drive} {number}: {off}");
                }
            }
            seen[want.map_or(4, |s| s as usize)] += 1;
        }
    }
    println!(">> three, two, one, go, none: {seen:?}");
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

/// Which lamps are lit, by a pixel in each: the red one, the amber one and the green one, which is not as blue as the grass.
fn lit(shot: &Shot, places: [(usize, usize); 3]) -> Vec<StartLamp> {
    let [red, amber, green] = places.map(|(x, y)| shot.rgb[y * 256 + x]);
    let all = [
        (StartLamp::Red, red[0] > 130 && red[1] < 60),
        (StartLamp::Amber, amber[0] > 130 && amber[1] > 110),
        (
            StartLamp::Green,
            green[1] > 120 && green[0] < 60 && green[2] < 40,
        ),
    ];
    all.into_iter().filter(|l| l.1).map(|l| l.0).collect()
}

/// Ours beside the game's: the whole view at the start, in the DS's size and in a larger one. The signs are the same to the pixel, and the same
/// lamp is lit. With `TMDS_PICTURES_OUT`, a folder, ours are written there. They show the game: not for the repository.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_start_looks_like_the_games() {
    let Some(shared) = gpu("the_start_looks_like_the_games") else {
        return;
    };
    let library = Library::new(Some(rom_source()));
    let signs = read_signs(&|p| library.read(p)).expect("the signs");
    let out = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty());
    // The game's drives had these times of day and paints, and their lamps are there.
    let stadium = Some([(41, 119), (47, 125), (49, 133)]);
    let desert = Some([(84, 57), (83, 60), (84, 66)]);
    for (drive, track, time, skin, lamps) in [
        (
            "StadiumA1-finish",
            "sta/practice/0",
            TimeOfDay::Rise,
            None,
            stadium,
        ),
        (
            "StadiumC2-finish",
            "sta/medium/1",
            TimeOfDay::Rise,
            None,
            stadium,
        ),
        (
            "DesertC3-finish",
            "des/medium/2",
            TimeOfDay::Rise,
            Some(0),
            desert,
        ),
        (
            "RallyB5-finish",
            "ral/easy/4",
            TimeOfDay::Rise,
            Some(0),
            None,
        ),
    ] {
        for size in [[256, 192], [1160, 620]] {
            // The panel around the picture has a margin of 8.
            let mut w = Window::new(Some(&shared), size.map(|v| v + 16));
            let mut v = rom_view(&w);
            v.select(track).expect("selects");
            v.set_time_of_day(time);
            v.show[super::picture::MARKERS] = false;
            v.playback.run(PlaybackSet {
                countdown: Some(true),
                ..PlaybackSet::of()
            });
            if let Some(skin) = skin {
                v.playback.run(GhostsSet {
                    skin: skin.into(),
                    ..GhostsSet::of(Medal::Gold)
                });
            }
            v.set_mode(Mode::Follow);
            let mut others = Vec::new();
            let mut look = |step: i64| {
                let patience = Patience::new();
                loop {
                    let mut loads = false;
                    w.frame(Vec::new(), |ui| {
                        v.screen.load(super::LOAD_BUDGET);
                        loads = v.step_ghosts(ui.ctx());
                        v.viewport(ui);
                    });
                    if !loads && v.screen.picture.loading.is_none() && v.playback.state().is_ready()
                    {
                        break;
                    }
                    patience.check("the track");
                }
                v.playback.seek(step as f64);
                w.frame(Vec::new(), |ui| v.viewport(ui));
                assert_eq!(v.playback.ticks(), step as f64);
                picture(&v)
            };
            for (number, step) in moments(drive).into_iter().filter(|m| m.1 <= 12) {
                let ours = look(step - 1);
                if let Some(folder) = &out {
                    let name = format!("{drive}-{number}-{}.png", size[0]);
                    let png = ours.to_png().expect("a picture");
                    std::fs::write(Path::new(folder).join(name), png).expect("written");
                }
                if size[0] != 256 {
                    continue;
                }
                let theirs = shot(drive, number);
                let px = ours.rgba.as_chunks::<4>().0.iter();
                let ours = Shot {
                    rgb: px.map(|p| [p[0], p[1], p[2]]).collect(),
                };
                let far = |(a, b): (&[u8; 3], &[u8; 3])| (0..3).any(|k| a[k].abs_diff(b[k]) > 32);
                let other = theirs.rgb.iter().zip(&ours.rgb).filter(|p| far(*p)).count();
                others.push(other as f64 / f64::from(256 * 192));
                if let Some(sign) = StartSign::at(step - 1) {
                    let (missing, _, off) = missing(&ours, &signs[sign as usize]);
                    assert_eq!((missing, off), (0, 0), "{drive} {number}: {sign:?}");
                }
                // Later the car has moved, and the lamps with it.
                if let Some(places) = lamps.filter(|_| step < 4) {
                    let want = vec![StartLamp::at(step - 1)];
                    assert_eq!(lit(&theirs, places), want, "{drive} {number}: the game");
                    assert_eq!(lit(&ours, places), want, "{drive} {number}: ours");
                }
            }
            if let Some(most) = others.iter().copied().reduce(f64::max) {
                println!(
                    ">> {drive}: {} pictures, up to {most:.3} of the pixels are others",
                    others.len()
                );
                assert!(most < 0.25);
            }
        }
    }
}
