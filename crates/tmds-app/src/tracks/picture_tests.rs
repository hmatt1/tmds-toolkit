//! The picture by itself: without a view, a window or a race. Skipped loudly without a GPU adapter. On wgpu's backend that draws nothing
//! only what is handed to the renderer is checked.

use std::rc::Rc;

use tmds_core::pieces::Environment;
use tmds_core::tracks::TimeOfDay;
use tmds_render::{Camera, LineOverlay, Renderer};
use tmds_session::made_up;
use web_time::Duration;

use super::draw_log;
use super::garage::Car;
use super::held_lines::{LineDraw, LineId};
use super::picture::{Cars, Frame, TrackPicture};
use super::scene::Lamp;
use super::view_tests::{A, stage};
use crate::model_view::camera::Orbit;
use crate::model_view::{Library, synth};
use crate::test_gpu::gpu;
use crate::test_ui::Files;

/// The game's files, made up: a square and the cars.
fn library() -> Library {
    let mut square = synth::Spec::new(1).with_tex0();
    for m in &mut square.mats {
        // Both sides are drawn.
        m.poly_attr |= 0x40;
    }
    let cars = crate::cars::view_tests::files(&[Environment::Stadium]);
    let mut files = vec![(format!("vfs/{A}"), square.build())];
    files.extend(cars);
    let files = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    Library::new(Some(Rc::new(Files::new(files))))
}

/// `n` cars in rows, in a few paints.
fn cars(n: usize) -> Vec<Car> {
    let p = made_up::playback();
    let options = tmds_session::CarOptions {
        following: false,
        hide_overlaps: false,
        detailed: true,
    };
    let one = tmds_session::cars(p.state(), &made_up::rig(), options, |_| true);
    let one = Car::from(&one[0]);
    let place = |i: usize| {
        let mut c = one;
        c.skin = (i % 5) as u8;
        let parts = &mut c.parts;
        parts.body.m[3][0] += (i % 10) as i32 * 4 * 4096;
        parts.body.m[3][2] += (i / 10) as i32 * 6 * 4096;
        c
    };
    (0..n).map(place).collect()
}

/// A picture for a file, a video or a hundred ghosts: any size, one after another, from the same description.
#[test]
fn a_hundred_cars_are_drawn_into_any_target_without_a_window() {
    let Some(shared) = gpu("a_hundred_cars_are_drawn_into_any_target_without_a_window") else {
        return;
    };
    let draws_nothing = shared.adapter.get_info().backend == wgpu::Backend::Noop;
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut p = TrackPicture::new(library());
    p.start(stage(&[A], 10, TimeOfDay::Day), false);
    while p.loading.is_some() {
        assert!(p.load(Some(&mut r), Duration::ZERO));
    }
    let env = Environment::Stadium;
    while p.load_car(Some(&mut r), env, true, 0..5) {}
    assert_eq!(p.garage.held(), (1, 5));
    let mut line = LineOverlay::new();
    line.push([260.0, 6.0, 300.0], [380.0, 6.0, 300.0], [255, 0, 0, 255]);
    // A name is only a name.
    let id = LineId(7_000_000_000);
    p.lines.put(&mut r, id, &line);
    let uploads = r.uploads_made();

    let around = ([250.0, 0.0, 250.0], [450.0, 10.0, 450.0]);
    let cars = cars(100);
    let frame = Frame {
        camera: Orbit::fitted(Some(around)).camera(),
        origin: [320.0, 5.0, 320.0],
        lamp: Lamp::Green,
        lines: &[LineDraw { id, through: true }],
        cars: Cars {
            env: Some(env),
            detailed: true,
            cars: &cars,
            many: &[],
        },
        ..Frame::default()
    };
    draw_log::start();
    // As on a phone, for a video, and larger than any window here.
    for size in [[120, 200], [1920, 1080], [2048, 2048]] {
        let target = r.create_target(size[0], size[1]).expect("a target");
        p.render(&mut r, &target, &frame);
        assert_eq!(p.errors.render, None);
        assert_eq!(r.take_error(), None);
        let log = draw_log::take();
        assert_eq!(log.len(), 1);
        let start = format!("{}x{} ", size[0], size[1]);
        assert!(log[0].starts_with(&start), "{log:?}");
        assert!(log[0].contains(" 100 shadows, lines 1t"), "{log:?}");
        if !draws_nothing {
            let img = pollster::block_on(r.read_rgba(&target)).expect("readback");
            assert!(!img.is_uniform());
        }
    }
    assert_eq!(r.uploads_made(), uploads, "all of it was there");
    assert_eq!(p.take_failed(), super::picture::Failed::default());

    // Another camera and nobody there: the same picture without them.
    let target = r.create_target(320, 200).expect("a target");
    let empty = Frame {
        camera: Camera::default(),
        lines: &[],
        cars: Cars {
            cars: &[],
            ..frame.cars
        },
        ..frame
    };
    p.render(&mut r, &target, &empty);
    let log = draw_log::take();
    assert!(
        log[0].contains("320x200 1 models 0 shadows, lines,"),
        "{log:?}"
    );
    // And no track is no frame at all.
    p.close();
    p.render(&mut r, &target, &empty);
    assert_eq!(draw_log::take(), Vec::<String>::new());
}

/// As many cars and lines as there can be at once: nothing of the picture is missing, and nothing has failed.
#[test]
fn all_ghosts_that_can_be_shown_are_drawn_with_their_lines() {
    let Some(shared) = gpu("all_ghosts_that_can_be_shown_are_drawn_with_their_lines") else {
        return;
    };
    const MOST: usize = tmds_session::MAX_SHOWN + 3;
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut p = TrackPicture::new(library());
    p.start(stage(&[A], 10, TimeOfDay::Day), false);
    while p.load(Some(&mut r), Duration::ZERO) {}
    let env = Environment::Stadium;
    for detailed in [true, false] {
        while p.load_car(Some(&mut r), env, detailed, 0..5) {}
    }
    let lines: Vec<LineDraw> = (0..MOST)
        .map(|i| {
            let mut l = LineOverlay::new();
            let z = 250.0 + i as f32 * 0.4;
            l.push([260.0, 6.0, z], [380.0, 6.0, z], [255, 0, 0, 255]);
            let id = LineId(i as u64);
            p.lines.put(&mut r, id, &l);
            LineDraw { id, through: true }
        })
        .collect();
    let cars = cars(MOST);
    let around = ([250.0, 0.0, 250.0], [450.0, 10.0, 450.0]);
    let frame = Frame {
        camera: Orbit::fitted(Some(around)).camera(),
        lines: &lines,
        cars: Cars {
            env: Some(env),
            detailed: true,
            cars: &cars,
            many: &[],
        },
        ..Frame::default()
    };
    let target = r.create_target(640, 400).expect("a target");
    draw_log::start();
    p.drop_failed();
    p.render(&mut r, &target, &frame);
    assert_eq!((&p.errors.render, &p.lines.error), (&None, &None));
    assert_eq!((r.take_error(), p.drop_failed()), (None, false));
    let log = draw_log::take();
    // The nearest one by one, and the others together: nobody is missing.
    let far = MOST - super::garage::NEAREST;
    let want = format!(" {} shadows {far} in crowds", super::garage::NEAREST);
    assert!(log[0].contains(&want), "{log:?}");
    assert_eq!(log[0].matches(" 1t").count(), MOST);
}

/// Which cars are drawn one by one. A few are drawn as ever, in their order.
#[test]
fn the_nearest_cars_are_drawn_one_by_one() {
    use super::garage::{NEAREST, alike, near_and_many};
    let eye = [320.0, 5.0, 320.0];
    let at = |c: &Car| c.parts.body.m[3];
    let far = |c: &Car| -> f64 {
        let d = |k: usize| f64::from(at(c)[k]) / 4096.0 - f64::from(eye[k]);
        (0..3).map(|k| d(k).powi(2)).sum()
    };
    let few = cars(NEAREST);
    let (near, many) = near_and_many(&few, eye);
    assert!(many.is_empty() && near.iter().map(at).eq(few.iter().map(at)));

    let mut all = cars(NEAREST + 300);
    // The last one is the farthest, and has its lamps lit.
    let lit = all.len() - 1;
    all[lit].lamps = Some([31, 0]);
    all[lit].parts.body.m[3][0] += 4096 * 5000;
    all[7].solid = 50;
    let (near, many) = near_and_many(&all, eye);
    assert_eq!((near.len(), many.len()), (NEAREST, 300));
    assert_eq!(near.iter().filter(|c| c.lamps.is_some()).count(), 1);
    let farthest = near.iter().filter(|c| c.lamps.is_none()).map(far);
    let farthest = farthest.fold(0.0, f64::max);
    assert!(many.iter().all(|c| far(c) >= farthest));
    assert!(many.is_sorted_by(|a, b| far(a) <= far(b) + 1e-3));

    // Five paints, and the one that can be seen through by itself.
    assert_eq!(alike(&all).len(), 6);
}

/// The code of a file, without its comments and its tests.
fn code(file: &std::path::Path) -> String {
    let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let text = text.split("mod tests {").next().unwrap_or_default();
    let lines = text.lines().filter_map(|l| l.split("//").next());
    lines.collect::<Vec<_>>().join("\n")
}

/// The files of this crate that a file names, by `crate::` or `super::`.
fn named_in(file: &std::path::Path, src: &std::path::Path) -> Vec<std::path::PathBuf> {
    let text = code(file);
    let mut found = Vec::new();
    for (root, start) in [
        ("crate::", src),
        ("super::", file.parent().expect("a folder")),
    ] {
        for after in text.split(root).skip(1) {
            let mut dir = start.to_owned();
            let mut last = None;
            for name in after.split("::") {
                let name: String = name
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let (file, folder) = (dir.join(format!("{name}.rs")), dir.join(&name));
                if file.is_file() {
                    last = Some(file);
                } else if !name.is_empty() && folder.join("mod.rs").is_file() {
                    last = Some(folder.join("mod.rs"));
                } else {
                    break;
                }
                dir = folder;
            }
            found.extend(last);
        }
    }
    found
}

/// What the picture must not learn, or it can only draw what the Tracks view shows. None of all the files that it needs, and that those
/// need, knows egui.
#[test]
fn the_picture_knows_no_ghosts_and_no_window() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src.join("tracks/picture.rs")];
    let mut i = 0;
    while let Some(file) = files.get(i).cloned() {
        for f in named_in(&file, &src) {
            let is_log = f.ends_with("draw_log.rs");
            if !files.contains(&f) && !is_log {
                files.push(f);
            }
        }
        i += 1;
    }
    let is_there = |name: &str| files.iter().any(|f| f.ends_with(name));
    for name in [
        "tracks/fit.rs",
        "tracks/scene.rs",
        "cars/draw.rs",
        "model_view/library.rs",
    ] {
        assert!(is_there(name), "{name} is not found any more: {files:?}");
    }
    for file in &files {
        assert!(
            !code(file).contains("egui"),
            "{} knows egui",
            file.display()
        );
    }
    for name in [
        "picture.rs",
        "held_lines.rs",
        "held_over.rs",
        "fit.rs",
        "stage.rs",
        "garage.rs",
    ] {
        let code = code(&src.join("tracks").join(name)).to_ascii_lowercase();
        for word in ["tmds_session", "medal", "ghost", "playback", "panel"] {
            assert!(!code.contains(word), "{name} knows {word}");
        }
    }
}
