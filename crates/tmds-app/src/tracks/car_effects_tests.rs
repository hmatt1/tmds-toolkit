//! Lamps, tyre smoke and the widening view against pictures of the running game (`docs/formats/car-effects.md` 5): the same buttons are driven here,
//! and our picture has to be nearer to the game's with the effect than without it. Ignored by default; they fail, never pass, without `TMDS_ROM`
//! and `TMDS_EMULATOR_TRACES`.

use serde_json::{Value as Json, json};
use tmds_session::Caller;

use super::camera::Mode;
use super::ghost_tests::rom_view;
use super::race_display_tests::{DRIVES, buttons_of, numbers, paint, shot, time_of};
use super::view_tests::picture;
use crate::test_gpu::{Gpu, gpu};
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

/// Our pictures of a moment, by effect: with and without it.
struct Found {
    /// Pictures in which the effect changes something.
    pictures: usize,
    /// Of these, how many are nearer to the game's with it.
    nearer: usize,
    /// How far the pixels that it changes are from the game's, on average: with it and without.
    apart: [f64; 2],
    /// The others.
    not: Vec<String>,
}

/// Everything that is known of a moment in which an effect may be seen.
fn compare(found: &mut Found, what: &str, theirs: &[[u8; 3]], with: &[u8], without: &[u8]) {
    let (with, without) = (with.as_chunks::<4>().0, without.as_chunks::<4>().0);
    let far =
        |a: &[u8; 3], b: &[u8; 4]| -> u32 { (0..3).map(|k| u32::from(a[k].abs_diff(b[k]))).sum() };
    let changed = |a: &[u8; 4], b: &[u8; 4]| (0..3).any(|k| a[k].abs_diff(b[k]) > 8);
    let (mut n, mut sums) = (0u32, [0u32; 2]);
    for ((t, a), b) in theirs.iter().zip(with).zip(without) {
        if changed(a, b) {
            n += 1;
            sums[0] += far(t, a);
            sums[1] += far(t, b);
        }
    }
    if n < 12 {
        return;
    }
    found.pictures += 1;
    found.nearer += usize::from(sums[0] < sums[1]);
    if sums[0] >= sums[1] {
        found.not.push(format!("{what} ({n} pixels)"));
    }
    for (all, sum) in found.apart.iter_mut().zip(sums) {
        *all += f64::from(sum) / f64::from(n) / 3.0;
    }
}

/// Drives a drive of the game again and stops at each of its pictures before the finish: after that the game's camera stays behind, which ours does
/// not. `look`: is given the number of the picture.
fn at_each_picture(
    shared: &Gpu,
    (drive, trace, track): (&str, &str, &str),
    mut look: impl FnMut(&mut Window, &mut super::TracksView, i64),
) {
    let mut w = Window::new(Some(shared), [256 + 16, 192 + 16]);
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
    call(&w, "drive.start", json!({ "skin": paint(drive) }));
    load(&mut w, &mut v);
    v.set_mode(Mode::Follow);
    let numbers = numbers(drive);
    let (first, buttons) = buttons_of(drive, trace);
    call(&w, "playback.step", json!({ "steps": first }));
    let mut held = Json::Null;
    // A picture shows the step of two updates before it.
    for (n, b) in (2i64..).zip(buttons) {
        if b != held {
            call(&w, "drive.hold", b.clone());
            held = b;
        }
        call(&w, "playback.step", json!({ "steps": 1 }));
        let is_over = {
            let s = v.playback.state();
            s.drive.wheel().expect("drives").finish_raw().is_some()
        };
        if numbers.contains(&n) && !is_over {
            look(&mut w, &mut v, n);
        }
    }
    assert_eq!(v.screen.picture.errors.render, None);
}

fn call(w: &Window, name: &str, params: Json) {
    let mut session = w.host.shell().session();
    let done = session.call(Caller::Connection(1), name, params);
    done.unwrap_or_else(|e| panic!("{name}: {e}"));
}

fn draw(w: &mut Window, v: &mut super::TracksView) -> Vec<u8> {
    w.frame(Vec::new(), |ui| {
        v.step_ghosts(ui.ctx());
        v.viewport(ui);
    });
    picture(v).rgba
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn smoke_and_view_are_the_games() {
    let Some(shared) = gpu("smoke_and_view_are_the_games") else {
        return;
    };
    let effects = ["tyre_smoke", "boost_view"];
    let mut found = effects.map(|_| Found {
        pictures: 0,
        nearer: 0,
        apart: [0.0; 2],
        not: Vec::new(),
    });
    for drive in DRIVES {
        at_each_picture(&shared, drive, |w, v, n| {
            let theirs = shot(drive.0, n, "top");
            let whole = draw(w, v);
            for (effect, found) in effects.iter().zip(&mut found) {
                call(w, "effects.set", json!({ *effect: { "on": false } }));
                let without = draw(w, v);
                call(w, "effects.set", json!({ *effect: { "on": true } }));
                let what = format!("{} {n}", drive.0);
                compare(found, &what, &theirs, &whole, &without);
            }
        });
    }
    for (effect, f) in effects.iter().zip(&found) {
        let [with, without] = f.apart.map(|a| a / f.pictures as f64);
        println!(
            "\n>> {effect}: {} pictures, {} nearer with it; off by {with:.1} of 255 with it, {without:.1} without",
            f.pictures, f.nearer
        );
        println!(">> not: {}", f.not.join(", "));
        assert!(f.pictures > 10, "{effect} is hardly to be seen");
        // Where a puff begins is random in the game.
        let least = if *effect == "tyre_smoke" { 75 } else { 90 };
        assert!(f.nearer * 100 >= f.pictures * least, "{effect}");
        assert!(f.apart[0] < f.apart[1] * 0.8, "{effect}");
    }
}

/// Brake and reverse lamps of all three cars, step by step. The game was driven twice with these buttons, once with its lamps taken out: the pixels
/// that differ are the lamps'. There ours has to be as red or white as the game's, darkened by the car's own shadow. Our camera may stand a few
/// pixels off.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_lamps_are_the_games() {
    let Some(shared) = gpu("the_lamps_are_the_games") else {
        return;
    };
    let mut kinds = Vec::new();
    for drive in DRIVES {
        let name = drive.0;
        if !name.ends_with("-brake-and-reverse") {
            continue;
        }
        // The first of the changed pixels, by brake and reverse: pictures, nearer, off with lamps, off without.
        let mut found = [(0u32, 0u32, 0.0, 0.0); 2];
        at_each_picture(&shared, drive, |w, v, n| {
            let theirs = shot(name, n, "top");
            let dark = shot(&format!("{name}-without-lamps"), n, "top");
            let lamps = {
                let s = v.playback.state();
                s.looks_of_the_driver().lamps.expect("shown")
            };
            // The start's lamps were taken out as well. They are not on the car.
            let is_lamp = |i: &usize| {
                let (x, y) = (i % 256, i / 256);
                let near = (60..196).contains(&x) && y > 96;
                near && (0..3).any(|k| theirs[*i][k].abs_diff(dark[*i][k]) > 8)
            };
            let all: Vec<usize> = (0..theirs.len()).filter(is_lamp).collect();
            if all.len() < 12 {
                return;
            }
            let ours = draw(w, v);
            let ours = ours.as_chunks::<4>().0;
            let far = |a: [u8; 3], b: &[u8]| -> u32 {
                a.iter()
                    .zip(b)
                    .map(|(a, b)| u32::from(a.abs_diff(*b)))
                    .sum()
            };
            let shifted = |dx: i32, dy: i32| -> u32 {
                let at = |i: usize| {
                    let x = (i % 256) as i32 + dx;
                    let y = ((i / 256) as i32 + dy).clamp(0, 191);
                    &ours[(y * 256 + x) as usize]
                };
                all.iter().map(|i| far(theirs[*i], &at(*i)[..3])).sum()
            };
            let shifts = (-12..=12).flat_map(|dy| (-3..=3).map(move |dx| (dx, dy)));
            let with = shifts.map(|(dx, dy)| shifted(dx, dy)).min().expect("some");
            let without: u32 = all.iter().map(|i| far(theirs[*i], &dark[*i])).sum();
            let share = |sum: u32| f64::from(sum) / (all.len() * 3) as f64;
            let f = &mut found[usize::from(lamps.reverse > 0)];
            f.0 += 1;
            f.1 += u32::from(with < without);
            f.2 += share(with);
            f.3 += share(without);
        });
        for (kind, (pictures, nearer, with, without)) in ["brake", "reverse"].iter().zip(found) {
            let mean = |sum: f64| sum / f64::from(pictures.max(1));
            println!(
                ">> {name}, {kind}: {pictures} pictures, {nearer} nearer than without lamps; off by {:.1} of 255, without them {:.1}",
                mean(with),
                mean(without)
            );
            kinds.push((name, *kind, pictures, nearer, mean(with), mean(without)));
        }
    }
    assert_eq!(kinds.len(), 6);
    for (name, kind, pictures, nearer, with, without) in kinds {
        // Red on red paint is not much of a difference, and that car has no reverse lamp.
        if name.starts_with("Stadium") {
            continue;
        }
        assert!(pictures > 30, "{name}, {kind}");
        assert!(nearer * 10 >= pictures * 9, "{name}, {kind}: {nearer}");
        assert!(with < without * 0.6, "{name}, {kind}: {with} {without}");
    }
}
