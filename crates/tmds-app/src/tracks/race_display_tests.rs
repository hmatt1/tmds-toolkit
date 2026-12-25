//! The game's race display against pictures of the running game (`docs/formats/race-display.md` 5): the same buttons are driven here, and every
//! number has to be the same in the same update. Ignored by default; they fail, never pass, without `TMDS_ROM` and `TMDS_EMULATOR_TRACES`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value as Json, json};
use tmds_core::ghosts::{Ghost, Medal, MedalGhost, Split, SplitPoint};
use tmds_core::graphics2d::{CellBank, CellImage, Characters, Palette, compose_cell};
use tmds_core::hud::LapDigits;
use tmds_core::tracks::{TimeOfDay, TrackSource};
use tmds_render::RgbaTexture;
use tmds_session::{Caller, GhostFile, RaceDisplay};

use super::camera::Mode;
use super::ghost_tests::rom_view;
use super::held_over::PictureDraw;
use super::race_display::{Sheet, digits};
use super::rom_tests::rom_source;
use super::view_tests::picture;
use crate::model_view::Library;
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

/// The folder with the pictures, the drive, and the track.
pub(super) const DRIVES: [(&str, &str, &str); 15] = [
    ("StadiumA1-finish", "StadiumA1-finish", "sta/practice/0"),
    ("StadiumC2-finish", "StadiumC2-finish", "sta/medium/1"),
    ("DesertC3-finish", "DesertC3-finish", "des/medium/2"),
    ("DesertD4-finish", "DesertD4-finish", "des/hard/3"),
    ("RallyB5-finish", "RallyB5-finish", "ral/easy/4"),
    // In the first lap of three.
    (
        "RallyC4-long-drift",
        "RallyC4-finish-balloon-0",
        "ral/medium/3",
    ),
    // All three laps. These and the others have their buttons beside the pictures.
    ("StadiumB1-laps", "", "sta/easy/0"),
    ("DesertB5-laps", "", "des/easy/4"),
    // Slower than bronze.
    ("StadiumA1-split-behind", "", "sta/practice/0"),
    ("StadiumA1-brake-and-reverse", "", "sta/practice/0"),
    ("DesertC3-brake-and-reverse", "", "des/medium/2"),
    ("RallyB2-brake-and-reverse", "", "ral/easy/1"),
    ("StadiumA3-daytime", "", "sta/practice/2"),
    ("DesertB5-daytime", "", "des/easy/4"),
    ("RallyB2-daytime", "", "ral/easy/1"),
];

/// The game goes round sunrise, day and sunset with every race that a profile starts, whatever is in the track's file. All of these were a profile's
/// first race, but for those that were set to the day.
pub(super) fn time_of(drive: &str) -> TimeOfDay {
    if drive.ends_with("-daytime") {
        TimeOfDay::Day
    } else {
        TimeOfDay::Rise
    }
}

fn traces() -> PathBuf {
    let v = std::env::var_os("TMDS_EMULATOR_TRACES").filter(|v| !v.is_empty());
    v.expect("TMDS_EMULATOR_TRACES is not set; see docs/development.md")
        .into()
}

/// Pictures in which what is behind a panel is the same as ours, so that the panel itself can be compared: left, top, right, bottom.
const PANELS: [(&str, i64, [usize; 4]); 2] = [
    ("DesertC3-finish", 1744, [70, 0, 190, 62]),
    ("DesertC3-finish", 836, [200, 154, 256, 188]),
];

/// A track with laps.
const LAPS: &str = "sta/medium/0";

pub(super) type Rgb = Vec<[u8; 3]>;

pub(super) fn shot(drive: &str, number: i64, screen: &str) -> Rgb {
    let path = traces().join(format!("pictures/{drive}/step{number:05}_{screen}.png"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let image = eframe::icon_data::from_png_bytes(&bytes).expect("a picture");
    assert_eq!((image.width, image.height), (256, 192));
    let rgb = image.rgba.as_chunks::<4>().0.iter();
    rgb.map(|p| [p[0], p[1], p[2]]).collect()
}

/// The numbers of the pictures of a drive.
pub(super) fn numbers(drive: &str) -> Vec<i64> {
    let csv = std::fs::read_to_string(traces().join(format!("pictures/{drive}/moments.csv")));
    let csv = csv.expect("the list of pictures");
    let rows = csv.lines().skip(1);
    rows.map(|l| {
        let number = l.split(',').next().and_then(|n| n.parse().ok());
        number.expect("a number")
    })
    .collect()
}

/// The race's steps beside the pictures of a drive: step, frame, clock, laps left, checkpoints passed, the sky's angle and by how much it turns. Up to
/// the results: behind them the clock begins anew, for the replay.
fn steps_beside(drive: &str) -> Vec<Vec<i64>> {
    let csv = std::fs::read_to_string(traces().join(format!("pictures/{drive}/steps.csv")));
    let csv = csv.expect("the steps");
    let mut rows: Vec<Vec<i64>> = (csv.lines().skip(1))
        .map(|l| l.split(',').map(|c| c.parse().expect("a number")).collect())
        .collect();
    let is_new = |w: &[Vec<i64>]| w[1][2] == 0 && w[0][2] > 0x44;
    if let Some(i) = rows.windows(2).position(is_new) {
        rows.truncate(i + 1);
    }
    rows
}

/// The buttons beside the pictures of a drive: `a+right:10` for ten of the console's frames, `-:2` for two without any. Now and then an update of the
/// game takes two frames, and has the buttons of the last one. The race's clock after its first update tells how many there were before, in which
/// nothing is held.
fn buttons_beside(drive: &str) -> (i64, Vec<Json>) {
    let rows = steps_beside(drive);
    let first = (0x3000 - rows[0][2]) / 0x44;
    let inputs = traces().join(format!("pictures/{drive}/inputs.txt"));
    let inputs = std::fs::read_to_string(inputs).expect("the buttons");
    let mut all = Vec::new();
    for part in inputs.split_whitespace() {
        let (keys, times) = part.split_once(':').expect("keys and updates");
        let mut held = serde_json::Map::new();
        for key in keys.split('+').filter(|k| *k != "-") {
            let name = match key {
                "a" => "accelerate",
                "b" => "brake",
                "left" | "right" => key,
                "x" => "respawn",
                _ => panic!("the button {key}"),
            };
            held.insert(name.into(), true.into());
        }
        for name in ["accelerate", "brake", "left", "right", "respawn"] {
            held.entry(name).or_insert(false.into());
        }
        let times = times.parse().expect("a number");
        all.extend(std::iter::repeat_n(Json::from(held), times));
    }
    // The pictures after the last two of them are white, and then the results'.
    let rows = &rows[..rows.len() - 2];
    let frames = rows.iter().map(|r| usize::try_from(r[1]).expect("a frame"));
    let by_step = frames.map_while(|f| all.get(f).cloned()).collect();
    (first, by_step)
}

/// The paint of the car that was driven: in Stadium the one that gold has on its first track.
pub(super) fn paint(drive: &str) -> u8 {
    let first = TrackSource::parse("sta/practice/0").expect("a race");
    let skins = tmds_core::ghosts::ghost_skins(&first, None).expect("skins");
    if drive.starts_with("Stadium") {
        skins[Medal::Gold.index()]
    } else {
        0
    }
}

/// The updates before a drive, in which nothing is held, and the buttons of each update of it. `trace`: empty if they are beside its pictures.
pub(super) fn buttons_of(drive: &str, trace: &str) -> (i64, Vec<Json>) {
    if trace.is_empty() {
        buttons_beside(drive)
    } else {
        buttons(trace)
    }
}

fn buttons(drive: &str) -> (i64, Vec<Json>) {
    let text = std::fs::read_to_string(traces().join(format!("{drive}.jsonl")));
    let text = text.expect("the drive");
    let rows = text.lines().skip(1);
    let rows: Vec<Json> = rows
        .map(|l| serde_json::from_str(l).expect("a step"))
        .collect();
    let first = rows[0]["frame_count"].as_i64().expect("a number") - 17;
    let held = |row: &Json| {
        let keys = row["keys"].as_u64().expect("keys");
        let on = |bit: u32| keys & (1 << bit) != 0;
        json!({
            "accelerate": on(0), "brake": on(1), "right": on(4), "left": on(5),
            "respawn": on(10), "restart": on(11),
        })
    };
    (first, rows.iter().map(held).collect())
}

/// The part of the sheet that is drawn, and its width.
fn cut(sheet: &RgbaTexture, d: &PictureDraw) -> (Vec<u8>, u32) {
    let [left, up, width, height] = d.part.expect("a part");
    let rows = (up..up + height).flat_map(|y| {
        let from = ((y * sheet.width + left) * 4) as usize;
        &sheet.rgba[from..from + (width * 4) as usize]
    });
    (rows.copied().collect(), width)
}

/// Opaque pixels of a part that are not there.
fn missing(shot: &Rgb, rgba: &[u8], width: u32, at: [i32; 2]) -> usize {
    let mut missing = 0;
    for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let x = at[0] + (i as u32 % width) as i32;
        let y = at[1] + (i as u32 / width) as i32;
        if p[3] != 255 || !(0..256).contains(&x) || !(0..192).contains(&y) {
            continue;
        }
        let is = shot[y as usize * 256 + x as usize];
        missing += usize::from((0..3).any(|k| is[k].abs_diff(p[k]) > 8));
    }
    missing
}

/// The game's own clock on its lower screen: black digits, or dashes.
struct LowerClock(Vec<CellImage>);

impl LowerClock {
    fn read(library: &Library) -> Self {
        let file = |p: &str| library.read(p).unwrap_or_else(|| panic!("no {p}"));
        let font = "graphics/2dsprites/common/fonts/cell/font40";
        let chars = Characters::parse(&file(&format!("{font}.ncgr"))).expect("characters");
        let bank = CellBank::parse(&file(&format!("{font}.ncer"))).expect("cells");
        let palette = "graphics/2dsprites/common/hud/cell/hud_ui_palette.nclr";
        let palette = Palette::parse(&file(palette)).expect("colours");
        let one = |c| compose_cell(&bank, c, &chars, &palette, 0).expect("a cell");
        Self((0..26).map(one).collect())
    }

    /// Whether all of it is there.
    fn is_there(&self, shot: &Rgb, clock: Option<i32>) -> bool {
        let digits = clock.map(digits);
        let mut x = 75;
        let mut lost = 0;
        for i in 0..6 {
            let mut put = |cell: usize, wide: i32| {
                let c = &self.0[cell];
                let at = [x + c.left, 95 + c.top];
                lost += missing(shot, c.image.rgba(), c.image.width(), at);
                x += wide;
            };
            if i == 2 || i == 4 {
                put(25, 8);
            }
            put(digits.map_or(12, |d| 15 + d[i]), 15);
        }
        lost == 0
    }
}

/// The display of one update against the game's two screens. What is wrong, if anything is.
fn check(
    sheet: &Sheet,
    image: &RgbaTexture,
    lower: &LowerClock,
    now: &RaceDisplay,
    [top, bottom]: [&Rgb; 2],
) -> Result<(), String> {
    // Our own clock is not on the game's upper screen.
    let theirs = RaceDisplay {
        is_clock_seen: false,
        ..*now
    };
    for d in sheet.draws(&theirs) {
        let (rgba, width) = cut(image, &d);
        let missing = missing(top, &rgba, width, d.at);
        if missing > 0 {
            return Err(format!("{missing} pixels at {:?}", d.at));
        }
    }
    if now.split.is_none() {
        // The white colon of a split time is where none is.
        let any = RaceDisplay {
            split: Some(tmds_session::ShownSplit {
                time_raw: 0,
                gap_raw: None,
            }),
            ..theirs
        };
        let last = sheet.draws(&any);
        let colon = last[last.len() - 3];
        let (rgba, width) = cut(image, &colon);
        if missing(top, &rgba, width, colon.at) == 0 {
            return Err("the game has a split".into());
        }
    }
    let is_there = lower.is_there(bottom, now.clock);
    if is_there != now.is_clock_seen {
        return Err(format!("the clock is there: {is_there}"));
    }
    Ok(())
}

/// Every number of every picture: speed, split, difference and clock, when they come and go, and the blinking. With `TMDS_PICTURES_OUT`, a folder,
/// ours are written there. They show the game: not for the repository.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_numbers_are_the_games() {
    let Some(shared) = gpu("the_numbers_are_the_games") else {
        return;
    };
    let library = Library::new(Some(rom_source()));
    let (sheet, image) = sheet(&library);
    let lower = LowerClock::read(&library);
    let out = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty());
    let mut wrong = Vec::new();
    let mut seen = [0; 4];
    for (drive, trace, track) in DRIVES {
        // The panel around the picture has a margin of 8.
        let mut w = Window::new(Some(&shared), [256 + 16, 192 + 16]);
        let mut v = rom_view(&w);
        v.select(track).expect("selects");
        v.set_time_of_day(time_of(drive));
        v.show[super::picture::MARKERS] = false;
        let patience = Patience::new();
        let load = |w: &mut Window, v: &mut super::TracksView| {
            loop {
                let mut loads = false;
                w.frame(Vec::new(), |ui| {
                    v.screen.load(super::LOAD_BUDGET);
                    loads = v.step_ghosts(ui.ctx());
                    v.viewport(ui);
                });
                if !loads && v.screen.picture.loading.is_none() && v.playback.state().is_ready() {
                    return;
                }
                patience.check("the track");
            }
        };
        load(&mut w, &mut v);
        let call = |w: &mut Window, name: &str, params: Json| {
            let r = w
                .host
                .shell()
                .session()
                .call(Caller::Connection(1), name, params);
            r.unwrap_or_else(|e| panic!("{name}: {e}"));
        };
        // Nobody had a best time in these races, so the game's target was bronze.
        let start = json!({ "skin": paint(drive), "against": "bronze" });
        call(&mut w, "drive.start", start);
        load(&mut w, &mut v);
        v.set_mode(Mode::Follow);
        let numbers = numbers(drive);
        // The drive begins within the countdown.
        let (first, buttons) = buttons_of(drive, trace);
        call(&mut w, "drive.step", json!({ "steps": first }));
        let mut held = Json::Null;
        // A picture shows the step of two updates before it.
        for (n, b) in (2i64..).zip(buttons) {
            if b != held {
                call(&mut w, "drive.hold", b.clone());
                held = b;
            }
            call(&mut w, "drive.step", json!({ "steps": 1 }));
            if !numbers.contains(&n) {
                continue;
            }
            let (step, now) = {
                let s = v.playback.state();
                let step = s.drive.wheel().expect("somebody drives").step_now();
                (step, s.race_display(None).expect("it is on"))
            };
            let (top, bottom) = (shot(drive, n, "top"), shot(drive, n, "bottom"));
            if let Err(e) = check(&sheet, &image, &lower, &now, [&top, &bottom]) {
                wrong.push(format!("{drive} {n}, step {step}: {e}; {now:?}"));
            }
            seen[0] += 1;
            seen[1] += usize::from(now.split.is_some());
            seen[2] += usize::from(!now.is_clock_seen);
            seen[3] += usize::from(now.clock.is_none());
            let compared = PANELS.iter().find(|p| (p.0, p.1) == (drive, n));
            if out.is_none() && compared.is_none() {
                continue;
            }
            w.frame(Vec::new(), |ui| {
                v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
            let ours = picture(&v);
            if let Some((_, _, [left, up, right, down])) = compared {
                let at = |x: usize, y: usize| {
                    (top[y * 256 + x], ours.rgba.as_chunks::<4>().0[y * 256 + x])
                };
                let all = (*up..*down).flat_map(|y| (*left..*right).map(move |x| at(x, y)));
                let far = all
                    .filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 12))
                    .count();
                let share = far as f64 / ((right - left) * (down - up)) as f64;
                println!(">> {drive} {n}: {share:.3} of the panel's pixels are others");
                assert!(share < 0.08);
            }
            if let Some(folder) = &out {
                let png = ours.to_png().expect("a picture");
                let name = format!("{drive}-{n}.png");
                std::fs::write(Path::new(folder).join(name), png).expect("written");
            }
        }
    }
    println!(">> pictures, with a split, with the clock away, before the start: {seen:?}");
    println!(">> wrong: {}", wrong.len());
    for w in wrong.iter().take(40) {
        println!(">> {w}");
    }
    assert!(wrong.is_empty(), "{} pictures are others", wrong.len());
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

/// The game has no race with ten laps, but its editor allows twelve: the lap counter of a race that was told to have eleven. Only that is compared.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn laps_from_ten_on_are_the_games() {
    const DRIVE: &str = "DesertB5-eleven-laps";
    let library = Library::new(Some(rom_source()));
    let (sheet, image) = sheet(&library);
    const LAPS: i32 = 11;
    let steps = steps_beside(DRIVE);
    let mut seen = std::collections::BTreeSet::new();
    for n in numbers(DRIVE) {
        // It shows the step of two updates before it. How many laps are left was noted before each step.
        let Some(after) = steps.get(usize::try_from(n - 1).expect("a step")) else {
            continue;
        };
        let lap = (LAPS - i32::try_from(after[3]).expect("laps") + 1).min(LAPS);
        let top = shot(DRIVE, n, "top");
        let is_there = |lap: i32| {
            let display = RaceDisplay {
                clock: None,
                is_clock_seen: false,
                retries: None,
                kmh: 0,
                lap: (lap, LAPS),
                split: None,
            };
            let draws = sheet.draws(&display);
            let left = draws.iter().filter(|d| d.at[0] < 100);
            left.map(|d| {
                let (rgba, width) = cut(&image, d);
                missing(&top, &rgba, width, d.at)
            })
            .sum::<usize>()
                == 0
        };
        let all: Vec<i32> = (8..=11).filter(|l| is_there(*l)).collect();
        assert_eq!(all, [lap], "{n}");
        seen.insert(lap);
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), [9, 10, 11]);
}

/// The display's pictures, with the digits' widths out of the ROM.
fn sheet(library: &Library) -> (Sheet, RgbaTexture) {
    let laps = rom_source().with_views(|rom, _| LapDigits::from_rom(rom));
    let laps = laps.expect("the ROM").expect("the digits of the laps");
    Sheet::read(&|p| library.read(p), &laps).expect("the display")
}

/// On a platform track the number has its word in front of it: the two of the speed, then the panel, the word, and the digits.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_retries_have_their_word() {
    let (sheet, _) = sheet(&Library::new(Some(rom_source())));
    let draws = sheet.draws(&RaceDisplay {
        clock: None,
        is_clock_seen: true,
        retries: Some(12),
        kmh: 0,
        lap: (1, 1),
        split: None,
    });
    let [_, _, _, word, one, two] = &draws[..] else {
        panic!("{draws:?}");
    };
    let end = |d: &PictureDraw| d.at[0] + d.part.expect("a part")[2] as i32;
    assert!(word.at[0] >= 0 && end(word) <= one.at[0], "{draws:?}");
    assert!(end(one) <= two.at[0] + 1 && end(two) < 100, "{draws:?}");
    println!("{draws:?}");
}

/// The display over a watched ghost, in windows of other shapes: written to `TMDS_PICTURES_OUT` to be looked at. The part of the game's screen next
/// to an edge is the same there, only larger.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_display_goes_to_the_edges() {
    let Some(shared) = gpu("the_display_goes_to_the_edges") else {
        return;
    };
    let out = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty());
    let mut corners: Vec<Vec<[u8; 4]>> = Vec::new();
    for (name, size) in [
        ("ds", [256, 192]),
        ("wide", [1024, 384]),
        ("high", [512, 900]),
        ("window", [1180, 640]),
    ] {
        let mut w = Window::new(Some(&shared), size.map(|v| v + 16));
        let mut v = rom_view(&w);
        v.select(LAPS).expect("selects");
        v.show[super::picture::MARKERS] = false;
        v.set_mode(Mode::Follow);
        let patience = Patience::new();
        loop {
            let mut loads = false;
            w.frame(Vec::new(), |ui| {
                v.screen.load(super::LOAD_BUDGET);
                loads = v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
            if !loads && v.screen.picture.loading.is_none() && v.playback.state().is_ready() {
                break;
            }
            patience.check("the track");
        }
        // Half a second after the end of the first lap.
        let (_, d) = v.playback.focus().expect("gold");
        let end = |s: &&Split| matches!(s.point, SplitPoint::LapEnd { lap: 0 });
        let lap = d.splits.iter().find(end).expect("a track with laps");
        v.playback.seek(d.tick_of(lap) + 30.0);
        w.frame(Vec::new(), |ui| v.viewport(ui));
        let silver = Some(Medal::Silver.into());
        let now = v.playback.state().race_display(silver).expect("it is on");
        assert!(now.lap.0 == 2 && now.split.is_some_and(|s| s.gap_raw.is_some()));
        println!(">> {name}: {now:?}");
        let ours = picture(&v);
        if let Some(folder) = &out {
            let png = ours.to_png().expect("a picture");
            std::fs::write(Path::new(folder).join(format!("edges-{name}.png")), png)
                .expect("written");
        }
        // The last digit of the speed, one pixel for each of the DS's.
        let k = (size[0] / 256).min(size[1] / 192) as usize;
        if size[0].is_multiple_of(256) && size[1] as usize >= 192 * k {
            let [width, height] = size.map(|v| v as usize);
            let px = ours.rgba.as_chunks::<4>().0;
            let digit = (163..177).flat_map(|y| (241..252).map(move |x| (x, y)));
            let digit = digit.map(|(x, y): (usize, usize)| {
                let x = width - (256 - x) * k + k / 2;
                let y = height - (192 - y) * k + k / 2;
                px[y * width + x]
            });
            corners.push(digit.collect());
        }
    }
    assert_eq!(corners.len(), 3);
    let white = |c: &[[u8; 4]]| {
        c.iter()
            .map(|p| p[..3].iter().all(|v| *v > 240))
            .collect::<Vec<_>>()
    };
    assert!(white(&corners[0]).iter().filter(|w| **w).count() > 20);
    assert_eq!(white(&corners[0]), white(&corners[1]));
    assert_eq!(white(&corners[0]), white(&corners[2]));
}

/// Whoever drives has the game's display or the app's own, never both and never none.
#[test]
#[ignore = "needs TMDS_ROM"]
fn there_is_one_display_at_the_wheel() {
    let Some(shared) = gpu("there_is_one_display_at_the_wheel") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = rom_view(&w);
    v.select("sta/practice/0").expect("selects");
    let patience = Patience::new();
    let frame = |w: &mut Window, v: &mut super::TracksView| {
        w.frame(Vec::new(), |ui| v.ui(ui));
        patience.check("the track");
        v.screen.picture.loading.is_some() || !v.playback.state().is_ready()
    };
    while frame(&mut w, &mut v) {}
    let call = |w: &mut Window, name: &str, params: Json| {
        let done = w.host.shell().session().call(Caller::Start, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    call(&mut w, "drive.start", json!({ "skin": 0 }));
    while frame(&mut w, &mut v) || v.playback.state().drive.wheel().is_none() {}
    call(&mut w, "drive.step", json!({ "steps": 400 }));
    for on in [true, false, true] {
        call(
            &mut w,
            "effects.set",
            json!({ "race_display": { "on": on } }),
        );
        frame(&mut w, &mut v);
        frame(&mut w, &mut v);
        assert_eq!(v.has_games_display(), on);
        assert_eq!(v.over().is_empty(), !on);
        assert_eq!(w.text.contains("km/h"), !on, "{}", w.text);
    }
}

/// By day the sky turns with the race: the same step has the same sky, another one another, and nothing is drawn while the race stands.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_sky_turns_with_the_race() {
    let Some(shared) = gpu("the_sky_turns_with_the_race") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400 + 16, 300 + 16]);
    let mut v = rom_view(&w);
    v.select("sta/practice/2").expect("selects");
    v.set_time_of_day(TimeOfDay::Day);
    v.set_mode(Mode::Start);
    let patience = Patience::new();
    let look = |w: &mut Window, v: &mut super::TracksView, step: f64| {
        loop {
            let mut loads = false;
            w.frame(Vec::new(), |ui| {
                v.screen.load(super::LOAD_BUDGET);
                loads = v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
            if !loads && v.screen.picture.loading.is_none() && v.playback.state().is_ready() {
                break;
            }
            patience.check("the track");
        }
        v.playback.seek(step);
        w.frame(Vec::new(), |ui| v.viewport(ui));
        // The ghosts are not in it.
        let p = picture(v);
        let sky = p.rgba[..p.rgba.len() / 4].to_vec();
        (v.sky_angle().expect("it turns"), sky)
    };
    let first = look(&mut w, &mut v, 0.0);
    let later = look(&mut w, &mut v, 1000.0);
    let (_, spin) = v.screen.picture.sky().expect("a sky that turns");
    assert_eq!(later.0 - first.0, 1000 * spin);
    assert_ne!(first.1, later.1);
    assert_eq!(look(&mut w, &mut v, 0.0), first);
    w.frame(Vec::new(), |ui| v.viewport(ui));
    assert!(!v.screen.render_needed);
    let off = json!({ "turning_sky": { "on": false } });
    let r = w
        .host
        .shell()
        .session()
        .call(Caller::Start, "effects.set", off);
    r.expect("switches it off");
    assert_eq!(v.sky_angle(), None);
}

/// By day the sky turns by as much as here in every single step of the game, with all three cars. Where it begins depends on how long somebody was in
/// the menu.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_sky_turns_as_fast_as_the_games() {
    let library = rom_source();
    let library = library.with_views(tmds_core::tracks::TrackLibrary::from_rom);
    let library = library.expect("the ROM").expect("the tracks");
    for (drive, _, track) in DRIVES {
        let env = TrackSource::parse(track)
            .expect("a race")
            .folder_environment;
        let spin = library
            .preset(env.expect("a race's"), time_of(drive))
            .sky_spin_speed;
        if spin == 0 {
            continue;
        }
        let steps = steps_beside(drive);
        let first = i32::try_from(steps[0][5]).expect("an angle");
        for row in &steps {
            let updates = u32::try_from(row[0]).expect("a step");
            let ours = tmds_render::track::sky_angle_after(first, spin, updates);
            assert_eq!(i64::from(ours), row[5], "{drive} {updates}");
        }
        println!(">> {drive}: {} steps, by {spin} each", steps.len());
    }
    let by_day = DRIVES.iter().filter(|d| time_of(d.0) == TimeOfDay::Day);
    assert_eq!(by_day.count(), 3);
}

/// After the end of a drive the picture goes to white and comes back, all of it and in any shape, each colour as the DS has it.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn a_drive_fades_as_the_game_does() {
    let Some(shared) = gpu("a_drive_fades_as_the_game_does") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [700 + 16, 300 + 16]);
    let mut v = rom_view(&w);
    v.select("sta/practice/0").expect("selects");
    let patience = Patience::new();
    let frame = |w: &mut Window, v: &mut super::TracksView| {
        let mut loads = false;
        w.frame(Vec::new(), |ui| {
            v.screen.load(super::LOAD_BUDGET);
            loads = v.step_ghosts(ui.ctx());
            v.viewport(ui);
        });
        patience.check("the track");
        loads || v.screen.picture.loading.is_some() || !v.playback.state().is_ready()
    };
    while frame(&mut w, &mut v) {}
    let call = |w: &mut Window, name: &str, params: Json| {
        let done = w.host.shell().session().call(Caller::Start, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    call(&mut w, "drive.start", json!({ "skin": 0 }));
    while frame(&mut w, &mut v) || v.playback.state().drive.wheel().is_none() {}
    v.set_mode(Mode::Follow);
    let (first, buttons) = buttons("StadiumA1-finish");
    call(&mut w, "playback.pause", json!({}));
    frame(&mut w, &mut v);
    let mean = |v: &super::TracksView| {
        let p = picture(v);
        let all = p.rgba.as_chunks::<4>().0;
        let sum: u64 = all
            .iter()
            .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
            .sum();
        let is_white = all.iter().all(|p| p[..3] == [255; 3]);
        (sum as f64 / (all.len() * 3) as f64, is_white)
    };
    for b in std::iter::repeat_n(json!({}), first as usize).chain(buttons) {
        if b != json!({}) {
            call(&mut w, "drive.hold", b);
        }
        call(&mut w, "drive.step", json!({ "steps": 1 }));
        let is_over = {
            let s = v.playback.state();
            s.drive.wheel().expect("drives").status() == tmds_session::Status::Over
        };
        if is_over {
            break;
        }
    }
    let mut seen = Vec::new();
    for _ in 0..50 {
        frame(&mut w, &mut v);
        let white = v.playback.state().white();
        seen.push((white, mean(&v)));
    }
    println!(">> {seen:?}");
    let last = seen.last().expect("a picture").1.0;
    assert!(seen.iter().any(|s| s.0 == 16), "it gets to white");
    for (white, (mean, is_white)) in &seen {
        assert_eq!(*is_white, *white == 16);
        // So many sixteenths of the way.
        let want = last + (255.0 - last) * f64::from(*white) / 16.0;
        assert!((mean - want).abs() < 1.5, "{white}: {mean}, not {want}");
    }
    assert_eq!(seen.last().expect("a picture").0, 0, "and back");
}

/// Prints how long a frame of 1920 x 1080 takes with and without all that is seen of the game's effects, those of all cars, with 100 ghosts beside
/// the medals and for whoever drives. In a quiet
/// moment, with `--release -- --ignored --nocapture the_display_takes`.
#[test]
#[ignore = "needs TMDS_ROM, prints times, checks nothing"]
fn the_display_takes() {
    let Some(shared) = gpu("the_display_takes") else {
        return;
    };
    let source = TrackSource::parse(LAPS).expect("a race");
    let gold = MedalGhost {
        source,
        medal: Medal::Gold,
    };
    let path = gold.path().expect("a file");
    let bytes = rom_source().with_views(|_, vfs| vfs.read_path(&path).expect("reads").to_vec());
    let bytes = bytes.expect("the ROM");
    let ghost = Ghost::decode(&bytes).expect("a ghost");
    for (own, drives) in [(0, false), (100, false), (0, true)] {
        let mut w = Window::new(Some(&shared), [1920, 1080]);
        let mut v = rom_view(&w);
        v.select(LAPS).expect("selects");
        let file = GhostFile::new(source, &bytes, &ghost);
        w.host.shell().session().put_ghosts(vec![file; own]);
        let call = |w: &mut Window, name: &str, params: Json| {
            let done = w.host.shell().session().call(Caller::Start, name, params);
            done.unwrap_or_else(|e| panic!("{name}: {e}"));
        };
        for i in 1..=own {
            let set = json!({ "ghosts": format!("g{i}"), "offset_steps": i * 8, "skin": i % 13 });
            call(&mut w, "ghosts.set", set);
        }
        let frame = |w: &mut Window, v: &mut super::TracksView| {
            let mut loads = false;
            w.frame(Vec::new(), |ui| {
                v.screen.load(super::LOAD_BUDGET);
                loads = v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
            loads || v.screen.picture.loading.is_some() || !v.playback.state().is_ready()
        };
        let patience = Patience::new();
        while frame(&mut w, &mut v) {
            patience.check("the track");
        }
        if drives {
            call(&mut w, "drive.start", json!({ "skin": 0 }));
            while frame(&mut w, &mut v) || v.playback.state().drive.wheel().is_none() {
                patience.check("the car");
            }
            call(&mut w, "drive.step", json!({ "steps": 1000 }));
        }
        v.set_mode(Mode::Follow);
        // By turns, so that both have the same quiet or noise.
        let mut all = [Vec::new(), Vec::new()];
        for i in 0..1200u32 {
            let on = i % 2 == 0;
            let whose = json!({ "on": on, "whose": "all" });
            let effects = json!({
                "race_display": { "on": on }, "turning_sky": { "on": on },
                "tyre_smoke": whose, "car_lights": whose, "guessed_braking": { "on": true },
            });
            call(&mut w, "effects.set", effects);
            if !drives {
                v.playback.seek(2100.0 + f64::from(i) / 4.0);
            }
            v.screen.render_needed = true;
            let start = std::time::Instant::now();
            frame(&mut w, &mut v);
            let handed = start.elapsed();
            let wait = wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            };
            shared.device.poll(wait).expect("the device");
            all[usize::from(on)].push((handed, start.elapsed()));
        }
        for (name, times) in ["without", "with"].iter().zip(all) {
            let middle = |f: fn(&(Duration, Duration)) -> Duration| {
                let mut all: Vec<_> = times.iter().map(f).collect();
                all.sort();
                all[all.len() / 2]
            };
            let (handed, drawn) = (middle(|t| t.0), middle(|t| t.1));
            println!(
                ">> {own} ghosts, drives {drives}, {name}: handed over {handed:?}, drawn {drawn:?}"
            );
        }
        assert_eq!(v.screen.picture.errors.render, None);
    }
}
