//! Ghost playback in the Tracks view: with made-up ghosts, cars and a made-up scene, without a ROM; and against the user's own
//! ROM (ignored by default; those fail, never pass, without `TMDS_ROM`). The rules alone are tested in `tmds-session`.

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use eframe::egui;
use tmds_core::ghosts::{Medal, SplitPoint, TICK};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{TimeOfDay, TrackSource, fx};
use tmds_render::RgbaImage;
use tmds_session::{Driver, GhostKey, PlaybackSet, Race, Recording, SPEEDS, made_up};

use super::camera::{self, Mode};
use super::garage::Car;
use super::ghost_lines::line_id;
use super::ghost_ui::car_problem;
use super::rom_tests::rom_source;
use super::view_tests::{A, assert_no_gpu_errors, picture, stage, view_with};
use super::{DataState, TracksView};
use crate::data_source::DataSource;
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::{SourceContext, SourceView};

// --- made up ------------------------------------------------------------------------------------------------

/// The part of the view's UI that has to do with ghosts, around the picture.
pub fn frame(w: &mut Window, v: &mut TracksView, events: Vec<egui::Event>) -> Duration {
    w.frame(events, |ui| {
        v.screen.load(super::LOAD_BUDGET);
        v.ghost_frame(ui);
        v.viewport(ui);
    })
}

/// The cars of the next frame, as the picture gets them.
fn drawn_cars(v: &TracksView) -> Vec<Car> {
    v.ghost_cars().iter().rev().map(Car::from).collect()
}

/// Whether a medal's car is drawn.
fn is_drawn(v: &TracksView, m: Medal) -> bool {
    v.ghost_cars().iter().any(|c| c.key == m.into())
}

/// What the view says about the cars, over the picture.
fn problem(v: &TracksView) -> Option<String> {
    car_problem(&v.screen.picture, &v.rigs, v.playback.focus().is_some())
}

/// Runs until nothing is loading any more.
pub fn settle(w: &mut Window, v: &mut TracksView) {
    let mut calm = 0;
    let patience = Patience::new();
    loop {
        let delay = frame(w, v, Vec::new());
        calm = if delay == Duration::MAX && v.screen.picture.loading.is_none() {
            calm + 1
        } else {
            0
        };
        if calm > 2 {
            break;
        }
        patience.check("rest");
    }
}

/// A view with one square and three made-up ghosts circling it.
pub fn view(w: &Window) -> TracksView {
    let mut v = view_with(w, crate::cars::view_tests::files(&[Environment::Stadium]));
    v.screen.start(stage(&[A], 10, TimeOfDay::Day), false);
    v.playback.open(Some(made_up::race()));
    v.rigs = Some(Ok([made_up::rig(); 3]));
    let around = ([240.0, 0.0, 240.0], [400.0, 10.0, 400.0]);
    v.orbit = super::Orbit::fitted(Some(around));
    v
}

/// Puts something else in the place of a ghost, as if its file had held that.
fn put(w: &Window, m: Medal, what: Result<Driver, String>) {
    let shell = w.host.shell();
    let mut s = shell.session();
    let race: Option<&mut Race> = s.race_mut();
    let mut entries = race.into_iter().flat_map(|r| &mut r.ghosts);
    let entry = entries.find(|e| e.key == GhostKey::Medal(m));
    entry.expect("a race").recording = match what {
        Ok(d) => Recording::Ready(d.into()),
        Err(why) => Recording::Failed(why),
    };
}

/// Lets the session read the ghosts of the track that has just been opened, without drawing anything.
fn read_ghosts(w: &mut Window, v: &TracksView) {
    let patience = Patience::new();
    while v.playback.unread() != 0 {
        w.host.turn_by(&w.ctx, 0.0);
        patience.check("the ghosts");
    }
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false]
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .to_vec()
}

fn press(at: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn a_made_up_ghost_drives_through_the_views_own_path() {
    let Some(shared) = gpu("a_made_up_ghost_drives_through_the_views_own_path") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    assert_no_gpu_errors(&v);
    for said in [
        "Play",
        "0:00.00",
        "  0 km/h",
        "Lap 1 of 2",
        "Gold",
        "Restart",
    ] {
        assert!(w.text.contains(said), "{said}: {}", w.text);
    }
    v.set_mode(Mode::Follow);
    settle(&mut w, &mut v);
    let start = picture(&v);

    // Paused and nothing moves: no frame is asked for, nothing is drawn.
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX);
    assert!(!v.screen.render_needed);

    // Playing: a frame per frame, nothing is uploaded, and 60 frames are a second.
    let gpu = Rc::clone(&v.screen.gpu.as_ref().expect("a GPU").shared);
    let uploads = gpu.renderer.borrow().uploads_made();
    v.playback.toggle();
    for _ in 0..60 {
        assert!(frame(&mut w, &mut v, Vec::new()) < Duration::from_millis(20));
    }
    assert!(
        (v.playback.ticks() - 59.83).abs() < 1.1,
        "{}",
        v.playback.ticks()
    );
    assert_eq!(gpu.renderer.borrow().uploads_made(), uploads);
    assert!(
        w.text.contains("Pause") && w.text.contains("107 km/h"),
        "{}",
        w.text
    );
    let later = picture(&v);
    assert_ne!(later.rgba, start.rgba);
    // Whatever the bar says, the picture keeps its size.
    let made = gpu.renderer.borrow().targets_made();
    for (speed, _) in SPEEDS {
        v.playback.set_speed(speed);
        let before = v.playback.ticks();
        for _ in 0..30 {
            frame(&mut w, &mut v, Vec::new());
        }
        let moved = v.playback.ticks() - before;
        assert!((moved - 29.9 * speed).abs() < 0.2, "{speed}: {moved}");
    }

    // It comes to rest at the end, and says that it has finished.
    v.playback.set_speed(4.0);
    for _ in 0..200 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert!(
        !v.playback.playing() && w.text.contains("Finished"),
        "{}",
        w.text
    );
    assert_eq!(gpu.renderer.borrow().targets_made(), made);
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX);

    // A moment looks the same however it is reached: played to, or scrubbed back to.
    v.playback.set_speed(1.0);
    v.playback.restart();
    v.playback.toggle();
    while v.playback.ticks() < 150.0 {
        frame(&mut w, &mut v, Vec::new());
    }
    v.playback.step(0);
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    let (at, played) = (v.playback.ticks(), picture(&v));
    v.playback.seek(340.0);
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    assert_ne!(picture(&v).rgba, played.rgba);
    v.playback.seek(at);
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    let back = picture(&v);
    let apart = back
        .rgba
        .iter()
        .zip(&played.rgba)
        .filter(|(a, b)| a.abs_diff(**b) > 8);
    assert!(apart.count() < back.rgba.len() / 1000, "another picture");

    // Every ghost, line and detail; the shared cars stay few.
    v.playback.show([true; 3]);
    v.lines.on = true;
    v.set_mode(Mode::Overview);
    settle(&mut w, &mut v);
    assert!(v.screen.picture.lines.len() == 3);
    let detailed = picture(&v);
    assert!(v.playback.detailed, "the default");
    v.playback.detailed = false;
    settle(&mut w, &mut v);
    assert_ne!(picture(&v).rgba, detailed.rgba);
    assert_eq!(v.screen.picture.garage.held(), (2, 3));
    // Playing uploads nothing with all of it either.
    let uploads = gpu.renderer.borrow().uploads_made();
    v.playback.seek(20.0);
    v.playback.toggle();
    for _ in 0..60 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert!(v.playback.playing() && v.playback.ticks() > 50.0);
    assert_eq!(gpu.renderer.borrow().uploads_made(), uploads);
    assert_no_gpu_errors(&v);
    assert_eq!((problem(&v), &v.screen.picture.lines.error), (None, &None));
}

/// With more cars than are drawn one by one the simple model is there as well, and none of them is missing.
#[test]
fn a_crowd_has_the_simple_model_as_well() {
    use super::draw_log;
    use super::garage::NEAREST;
    let Some(shared) = gpu("a_crowd_has_the_simple_model_as_well") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    v.playback.show([true; 3]);
    v.playback.hide_overlaps = false;
    settle(&mut w, &mut v);
    assert_eq!(v.screen.picture.garage.held().0, 1, "three need no other");
    let bytes = made_up::file(made_up::Drive::Circle, 300);
    let ghost = tmds_core::ghosts::Ghost::decode(&bytes).expect("a ghost");
    let track = TrackSource::parse("sta/practice/0").expect("a race");
    let file = tmds_session::GhostFile::new(track, &bytes, &ghost);
    let own = NEAREST + 20;
    w.host.shell().session().put_ghosts(vec![file; own]);
    read_ghosts(&mut w, &v);
    settle(&mut w, &mut v);
    assert_eq!(v.screen.picture.garage.held().0, 2);
    draw_log::start();
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    let log = draw_log::take();
    let want = format!(" {} in crowds", own + 3 - NEAREST);
    assert!(log.last().is_some_and(|l| l.contains(&want)), "{log:?}");
    assert_no_gpu_errors(&v);
    assert_eq!(problem(&v), None);
}

/// The tries of a training are in the picture, each of them, also without any ghost. Whoever drives sees none.
#[test]
fn a_training_is_seen() {
    use super::draw_log;
    use super::garage::NEAREST;
    let Some(shared) = gpu("a_training_is_seen") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    v.playback.show([false; 3]);
    settle(&mut w, &mut v);
    let tries = 250;
    let pack = made_up::pack(&made_up::ground(), tries);
    let number = w.host.shell().session().open_crowd("Mine", pack.into());
    let number = number.expect("opens");
    settle(&mut w, &mut v);
    let count = v.playback.state().crowds()[0].count();
    // One in ten is not what the pack says of it.
    assert_eq!((count.shown, count.coming, count.other), (225, 0, 25));
    let drawn = |w: &mut Window, v: &mut TracksView| {
        draw_log::start();
        v.screen.render_needed = true;
        frame(w, v, Vec::new());
        draw_log::take().pop().expect("a frame")
    };
    let log = drawn(&mut w, &mut v);
    let far = count.shown - NEAREST;
    let want = format!(" {NEAREST} shadows {far} in crowds");
    assert!(log.contains(&want), "{log}");
    v.playback.show([true; 3]);
    v.playback.hide_overlaps = false;
    settle(&mut w, &mut v);
    let log = drawn(&mut w, &mut v);
    let want = format!(" {NEAREST} shadows {} in crowds", far + 3);
    assert!(log.contains(&want), "with three ghosts: {log}");
    // It plays, and they move.
    v.playback.seek(60.0);
    let eye = v.camera().eye;
    let (near, _) = v.tries_in_view(eye, 0);
    v.playback.seek(120.0);
    let (later, _) = v.tries_in_view(eye, 0);
    let at = |c: &Car| c.parts.body.m[3];
    assert!(near.iter().zip(&later).any(|(a, b)| at(a) != at(b)));
    // The ways they drive, each of them once on the graphics card, whatever is chosen or coloured.
    let look = tmds_session::CrowdLook {
        lines: true,
        ..Default::default()
    };
    w.host.shell().session().dress_crowd(number, look);
    settle(&mut w, &mut v);
    let (lines, points) = v.screen.picture.strands.count();
    assert_eq!(lines, count.shown);
    let has_lines = |log: &str| log.contains(&format!(", {points} points of strands"));
    assert!(has_lines(&drawn(&mut w, &mut v)));
    let red = |v: &TracksView| picture(v).rgba;
    let before = red(&v);
    w.host.shell().session().want_part_of(number, [0.0, 0.1]);
    let log = drawn(&mut w, &mut v);
    assert!(has_lines(&log), "{log}");
    assert_ne!(before, red(&v), "only a few are seen");
    assert_eq!(v.screen.picture.strands.count(), (lines, points));
    // They have no more room on the graphics card: that is said, and the picture comes to rest. Fewer of them are tried again.
    v.screen.picture.strands.fail("no room");
    w.host.shell().session().want_part_of(number, [0.0, 1.0]);
    v.screen.picture.strands.fail("no room");
    settle(&mut w, &mut v);
    let uploads = |v: &TracksView| {
        let gpu = v.screen.gpu.as_ref().expect("a device");
        gpu.shared.renderer.borrow().uploads_made()
    };
    let before = uploads(&v);
    for _ in 0..5 {
        assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX);
    }
    assert_eq!(uploads(&v), before);
    assert!(
        w.text
            .contains("The lines of the tries cannot be shown: no room."),
        "{}",
        w.text
    );
    w.host.shell().session().want_part_of(number, [0.0, 0.5]);
    settle(&mut w, &mut v);
    assert!(v.screen.picture.strands.count().0 > 0);
    assert!(!w.text.contains("cannot be shown"));
    w.host.shell().session().show_crowd(number, false);
    let log = drawn(&mut w, &mut v);
    assert!(
        !log.contains("in crowds") && !log.contains("strands"),
        "{log}"
    );
    w.host.shell().session().close_crowd(number);
    drawn(&mut w, &mut v);
    assert_eq!(v.screen.picture.strands.count(), (0, 0));
    assert_no_gpu_errors(&v);
}

/// The cars of a frame in the scene's list: after the backdrop, before the pieces, and gone when they are switched off.
#[test]
fn cars_come_after_the_backdrop() {
    let Some(shared) = gpu("cars_come_after_the_backdrop") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    // The one that is a single body: its order is easy to read.
    v.playback.detailed = false;
    settle(&mut w, &mut v);
    let count = |v: &TracksView| {
        let s = v.screen.picture.shown.as_ref().expect("complete");
        let cars = drawn_cars(v);
        let draws = v.screen.picture.garage.draws(
            Some(Environment::Stadium),
            s.plan.config,
            false,
            (&cars, [0.0; 3]),
        );
        let orders: Vec<u8> = draws.iter().map(|d| d.0).collect();
        let c = v.orbit.camera();
        let all = s.instances(&c, None, 1.0, draws, &[]);
        (
            orders,
            all.len(),
            all.iter().map(|i| i.shadow).collect::<Vec<_>>(),
        )
    };
    // A piece of the track comes after all cars, near as it may be.
    if let Some(s) = &mut v.screen.picture.shown {
        let piece = super::scene::Draw {
            order: super::order::Order::Piece(0),
            ..s.plan.draws[0]
        };
        s.plan.draws.push(piece);
    }
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(count(&v).2, [false, false, true, false]);
    if let Some(s) = &mut v.screen.picture.shown {
        s.plan.draws.pop();
    }
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    // The square's order value is 21, as the car's, so it comes first; then the car, then its shadow.
    assert_eq!(count(&v), (vec![21, 24], 3, vec![false, false, true]));
    v.playback.show([false; 3]);
    assert_eq!(count(&v), (vec![], 1, vec![false]));
    // Another light: the car stays as it is until the one for this light is there.
    v.playback.show([false, false, true]);
    if let Some(s) = &mut v.screen.picture.shown {
        s.plan.config.fog_color = tmds_render::Rgb5::WHITE;
    }
    assert_eq!(count(&v).1, 3);
    settle(&mut w, &mut v);
    v.screen.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(count(&v).1, 3, "loaded for the new light");
    assert_eq!(
        v.screen.picture.garage.held(),
        (1, 1),
        "the old one is gone"
    );
    // Not another environment's car, though.
    if let Some(r) = w.host.shell().session().race_mut() {
        r.env = Environment::Rally;
    }
    let env = v.playback.env();
    let cars = drawn_cars(&v);
    let config = v
        .screen
        .picture
        .shown
        .as_ref()
        .expect("complete")
        .plan
        .config;
    let draws = v
        .screen
        .picture
        .garage
        .draws(env, config, false, (&cars, [0.0; 3]));
    assert!(draws.is_empty());
}

/// The track comes first: while another time of day loads beside the shown one, nothing is loaded for the ghosts.
#[test]
fn ghosts_wait_for_the_track() {
    let Some(shared) = gpu("ghosts_wait_for_the_track") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    while v.screen.picture.loading.is_some() {
        v.screen.load(super::LOAD_BUDGET);
    }
    v.screen.start(stage(&[A], 10, TimeOfDay::Day), true);
    assert!(v.screen.picture.shown.is_some() && v.screen.picture.loading.is_some());
    w.frame(Vec::new(), |ui| v.ghost_frame(ui));
    assert_eq!(v.screen.picture.garage.held(), (0, 0));
    settle(&mut w, &mut v);
    assert_eq!(v.screen.picture.garage.held(), (1, 1));
}

#[test]
fn what_does_not_fit_is_left_out_and_said() {
    let Some(shared) = gpu("ghosts: what_does_not_fit_is_left_out_and_said") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    // The one that is a single body, so that what fails is seen from everywhere.
    v.playback.detailed = false;
    v.lines.on = true;
    settle(&mut w, &mut v);
    let lines = v
        .screen
        .picture
        .lines
        .get(line_id(Medal::Gold.into()))
        .expect("gold's line");
    lines.work().fail("no memory".into());
    settle(&mut w, &mut v);
    assert!(!v.lines.on);
    let said = "The driven lines cannot be shown: no memory";
    assert!(w.text.contains(said), "{}", w.text);

    let whole = picture(&v);
    v.screen
        .picture
        .garage
        .model(false)
        .expect("loaded")
        .fail_first("no memory");
    settle(&mut w, &mut v);
    let said = "The ghosts' cars could not be shown completely.";
    assert!(w.text.contains(said), "{}", w.text);
    assert_ne!(picture(&v).rgba, whole.rgba);
    // Tried again with the next track.
    v.screen.picture.garage.retry();
    settle(&mut w, &mut v);
    assert!(!w.text.contains(said));
    assert_eq!(picture(&v).rgba, whole.rgba);

    // Without a picture the race does not run on in secret, nor ask for frames.
    v.playback.toggle();
    let gpu = Rc::clone(&v.screen.gpu.as_ref().expect("a GPU").shared);
    v.playback.set_speed(0.25);
    w.check_late_target_failure(&gpu, |ui| {
        v.ghost_frame(ui);
        v.viewport(ui);
    });
    assert!(v.playback.playing());
    let before = v.playback.ticks();
    frame(&mut w, &mut v, Vec::new());
    assert!(v.playback.ticks() > before, "it goes on with the picture");

    // Nor on a lost device.
    gpu.health.mark_lost("test");
    for _ in 0..30 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX);
}

/// Space and the keys for single moments, beside the camera's own keys. Without a GPU.
#[test]
fn keys_play_and_step_without_moving_the_camera() {
    use egui::{Key, Modifiers};
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    let tap = |w: &mut Window, v: &mut TracksView, k, m| {
        frame(w, v, key(k, m));
        frame(w, v, Vec::new());
    };
    let none = Modifiers::NONE;
    v.orbit_untouched = false;
    tap(&mut w, &mut v, Key::Space, none);
    assert!(v.playback.playing());
    tap(&mut w, &mut v, Key::Space, none);
    assert!(!v.playback.playing());
    v.playback.seek(100.0);
    let camera = v.orbit;
    for (k, m, to) in [
        (Key::Period, none, 101.0),
        (Key::Comma, none, 100.0),
        (Key::ArrowRight, none, 101.0),
        (Key::ArrowLeft, none, 100.0),
        (Key::ArrowRight, Modifiers::SHIFT, 160.0),
        (Key::ArrowLeft, Modifiers::SHIFT, 100.0),
    ] {
        tap(&mut w, &mut v, k, m);
        assert_eq!(v.playback.ticks(), to, "{k:?}");
    }
    assert_eq!(v.orbit, camera, "the camera stays");

    // The picture has the keyboard: arrows turn it, the rest stays.
    let middle = egui::pos2(450.0, 150.0);
    frame(&mut w, &mut v, vec![egui::Event::PointerMoved(middle)]);
    frame(&mut w, &mut v, vec![press(middle, true)]);
    frame(&mut w, &mut v, vec![press(middle, false)]);
    assert_eq!(w.ctx.memory(|m| m.focused()), v.view_id);
    let camera = v.orbit;
    tap(&mut w, &mut v, Key::ArrowRight, none);
    assert_eq!(v.playback.ticks(), 100.0);
    assert_ne!(v.orbit, camera);
    tap(&mut w, &mut v, Key::Period, none);
    assert_eq!(v.playback.ticks(), 101.0);
    tap(&mut w, &mut v, Key::Space, none);
    assert!(v.playback.playing(), "once, not twice");
    tap(&mut w, &mut v, Key::Space, none);

    // The timeline is just above the row of medals: pressing it goes there, dragging back goes back, and then it has the
    // arrow keys.
    let rail = w
        .ctx
        .read_response(egui::Id::unique("tracks_timeline"))
        .expect("shown")
        .rect;
    let at = |share: f32| {
        egui::pos2(
            rail.left() + 9.0 + (rail.width() - 18.0) * share,
            rail.center().y,
        )
    };
    v.playback.toggle();
    frame(&mut w, &mut v, vec![egui::Event::PointerMoved(at(0.75))]);
    frame(&mut w, &mut v, vec![press(at(0.75), true)]);
    let end = v.playback.end();
    assert!(
        (v.playback.ticks() - end * 0.75).abs() < 2.0,
        "{}",
        v.playback.ticks()
    );
    frame(&mut w, &mut v, vec![egui::Event::PointerMoved(at(0.25))]);
    for _ in 0..5 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert!(
        (v.playback.ticks() - end * 0.25).abs() < 2.0,
        "held while it is dragged"
    );
    frame(&mut w, &mut v, vec![press(at(0.25), false)]);
    frame(&mut w, &mut v, Vec::new());
    assert!(v.playback.playing() && v.playback.ticks() > end * 0.25);
    v.playback.step(0);
    let before = (v.playback.ticks(), v.orbit);
    tap(&mut w, &mut v, Key::ArrowRight, none);
    assert_eq!((v.playback.ticks(), v.orbit), (before.0 + 1.0, before.1));
}

/// The cameras that go with a ghost: turned by hand they stay with it.
#[test]
fn ghost_cameras_follow_and_turn() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    let from_car = |v: &mut TracksView| {
        let car = v.playback.focus_position().expect("gold");
        tmds_render::math::sub(v.camera().eye, car)
    };
    v.set_mode(Mode::Follow);
    v.playback.seek(100.0);
    let behind = from_car(&mut v);
    v.playback.turn_behind(|o| o.rotate(120.0, 40.0));
    let turned = from_car(&mut v);
    assert_ne!(turned, behind);
    // It goes along, seen from the same side of a car that goes round.
    v.playback.seek(130.0);
    let l = tmds_render::math::length;
    assert!((l(from_car(&mut v)) - l(turned)).abs() < 0.3);
    v.reset_view();
    w.host.after_ui(&w.ctx);
    v.playback.seek(100.0);
    assert_eq!(from_car(&mut v), behind);
    // From above the car is in the middle.
    v.set_mode(Mode::Above);
    let c = v.camera();
    assert_eq!(Some(c.target), v.playback.focus_position());
    assert!(c.eye[1] > 100.0);
    // Without a ghost there is still a camera.
    v.playback.show([false; 3]);
    assert!(v.camera().eye.iter().all(|x| x.is_finite()));
    assert_eq!(camera::behind().distance, 1.0);
}

/// The first Play, from the view of the whole track, goes behind the car, whatever else was done before; a camera that was
/// chosen, or turned, stays.
#[test]
fn the_first_play_goes_behind_the_car() {
    type Before = fn(&mut Window, &mut TracksView);
    let cases: [(&str, Before, Mode); 7] = [
        ("nothing", |_, _| {}, Mode::Follow),
        (
            "a ghost switched on",
            |w, v| w.click_at(w.box_of(Medal::Silver), |ui| step(v, ui)),
            Mode::Follow,
        ),
        (
            "a click on the timeline",
            |w, v| {
                let id = egui::Id::unique("tracks_timeline");
                let rail = w.ctx.read_response(id).expect("shown").rect;
                w.click_at(rail.center(), |ui| step(v, ui));
                assert!(v.playback.ticks() > 100.0);
            },
            Mode::Follow,
        ),
        (
            "the picture turned",
            |w, v| {
                let at = |x| egui::pos2(x, 150.0);
                frame(w, v, vec![egui::Event::PointerMoved(at(300.0))]);
                frame(w, v, vec![press(at(300.0), true)]);
                frame(w, v, vec![egui::Event::PointerMoved(at(400.0))]);
                frame(w, v, vec![press(at(400.0), false)]);
                assert!(!v.orbit_untouched);
            },
            Mode::Overview,
        ),
        (
            "Overview pressed",
            |w, v| w.click("Overview", |ui| step(v, ui)),
            Mode::Overview,
        ),
        (
            "Fly around and back",
            |w, v| {
                w.click("Fly around", |ui| step(v, ui));
                w.click("Overview", |ui| step(v, ui));
            },
            Mode::Overview,
        ),
        (
            "Reset view",
            |w, v| {
                let at = |x| egui::pos2(x, 150.0);
                assert!(w.find("Reset view").is_none(), "nothing to go back to");
                w.frame(vec![egui::Event::PointerMoved(at(300.0))], |ui| step(v, ui));
                w.frame(vec![press(at(300.0), true)], |ui| step(v, ui));
                w.frame(vec![egui::Event::PointerMoved(at(400.0))], |ui| step(v, ui));
                w.frame(vec![press(at(400.0), false)], |ui| step(v, ui));
                w.frame(Vec::new(), |ui| step(v, ui));
                w.click("Reset view", |ui| step(v, ui));
            },
            Mode::Overview,
        ),
    ];
    fn step(v: &mut TracksView, ui: &mut egui::Ui) {
        v.screen.load(super::LOAD_BUDGET);
        egui::Panel::top("controls").show(ui, |ui| v.controls(ui));
        v.ghost_frame(ui);
        v.viewport(ui);
    }
    for (what, before, mode) in cases {
        let mut w = Window::new(None, [900, 600]);
        let mut v = view(&w);
        for _ in 0..10 {
            w.frame(Vec::new(), |ui| step(&mut v, ui));
        }
        before(&mut w, &mut v);
        assert!(!v.playback.playing(), "{what}");
        w.click("Play", |ui| step(&mut v, ui));
        assert!(v.playback.playing(), "{what}");
        assert_eq!(v.mode, mode, "{what}");
    }
}

/// The camera that somebody has picked is not lost on a track that cannot have it, nor by opening another one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_picked_camera_outlasts_the_tracks() {
    let mut w = Window::new(None, [1500, 1000]);
    let mut v = rom_view(&w);
    let told = |v: &mut TracksView| {
        let mut s = crate::stays::Stays::default();
        v.choices(&mut s);
        s.told.get("tracks.camera").cloned()
    };
    let go = |w: &mut Window, v: &mut TracksView| {
        for _ in 0..3 {
            w.frame(Vec::new(), |ui| v.ui(ui));
        }
    };
    let new = [("tracks.camera".to_owned(), Some("above".into()))].into();
    v.choices(&mut crate::stays::Stays::take(&new));
    // One of the editor's starter tracks has no car to look down on.
    let all = TrackSource::with_track_table();
    let starter = all
        .into_iter()
        .find(|t| t.kind == tmds_core::tracks::TrackKind::Prebuild);
    v.open(starter.expect("a starter track"));
    go(&mut w, &mut v);
    assert_eq!(
        (v.mode, told(&mut v)),
        (Mode::Overview, Some("above".into()))
    );
    v.choices(&mut crate::stays::Stays::take(&new));
    v.open(TrackSource::parse("sta/easy/1").expect("a race"));
    go(&mut w, &mut v);
    assert_eq!((v.mode, told(&mut v)), (Mode::Above, Some("above".into())));
    // As usual again: from above the whole track, and Play goes behind the car.
    v.choices(&mut crate::stays::Stays::take(
        &[("tracks.camera".to_owned(), None)].into(),
    ));
    go(&mut w, &mut v);
    assert_eq!((v.mode, v.camera_chosen), (Mode::Overview, false));
    // A time of day is for every track, until every track is to have its own again.
    let time = |v: &mut TracksView, to: Option<&str>| {
        let new = [("tracks.time_of_day".to_owned(), to.map(Into::into))].into();
        v.choices(&mut crate::stays::Stays::take(&new));
    };
    let own = v.time_of_day;
    assert_ne!(own, TimeOfDay::Rise);
    time(&mut v, Some("sunrise"));
    assert_eq!(v.time_of_day, TimeOfDay::Rise);
    v.open(TrackSource::parse("sta/easy/3").expect("a race"));
    assert_eq!(v.time_of_day, TimeOfDay::Rise);
    time(&mut v, None);
    v.open(TrackSource::parse("sta/easy/1").expect("a race"));
    assert_eq!(v.time_of_day, own);
    // Picked by hand.
    w.click("Fly around", |ui| v.ui(ui));
    assert_eq!(told(&mut v), Some("fly".into()));
    v.open(TrackSource::parse("sta/easy/2").expect("a race"));
    go(&mut w, &mut v);
    assert_eq!((v.mode, told(&mut v)), (Mode::Overview, Some("fly".into())));
}

/// The game is opened a second time: the new view begins like the first one, but for what somebody has chosen for themselves.
#[test]
fn a_game_that_is_opened_again_starts_afresh() {
    let mut w = Window::new(None, [900, 600]);
    let ui = |v: &mut TracksView, ui: &mut egui::Ui| {
        v.ghost_frame(ui);
        v.viewport(ui);
    };
    for (time, speed_then, shown) in [
        ("first", 1.0, [false, false, true]),
        ("second", 0.5, [true, false, true]),
    ] {
        let mut v = view(&w);
        for _ in 0..10 {
            frame(&mut w, &mut v, Vec::new());
        }
        assert_eq!(v.mode, Mode::Overview, "{time}");
        let speed = v.playback.state().stage.transport.speed;
        assert_eq!((v.playback.ticks(), speed), (0.0, speed_then), "{time}");
        assert_eq!(v.playback.on(), shown, "{time}");
        let followed = v.playback.focus().map(|f| f.0);
        assert_eq!(followed, Some(Medal::Gold.into()), "{time}");
        w.click("Play", |u| ui(&mut v, u));
        assert_eq!(v.mode, Mode::Follow, "{time}");
        v.playback.set_speed(0.5);
        v.playback.set_focus(Medal::Bronze);
        drop(v);
        w.host.close_game();
        assert!(w.host.studio().read().race.is_none());
    }
    // A view that comes later without that does not take an old wish for its own either.
    let v = view(&w);
    v.playback.run(crate::keys::play());
    drop(v);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert_eq!(v.mode, Mode::Overview);
}

/// A held Space is one press.
#[test]
fn a_held_space_plays_once() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    let [down, up] = key(egui::Key::Space, egui::Modifiers::NONE)
        .try_into()
        .expect("two events");
    for _ in 0..15 {
        frame(&mut w, &mut v, vec![down.clone()]);
        assert!(v.playback.playing());
    }
    frame(&mut w, &mut v, vec![up.clone()]);
    frame(&mut w, &mut v, vec![down, up]);
    assert!(!v.playback.playing(), "pressed again");
    // The keys for single moments do repeat.
    v.playback.seek(50.0);
    let next = key(egui::Key::Period, egui::Modifiers::NONE);
    for _ in 0..5 {
        frame(&mut w, &mut v, vec![next[0].clone()]);
    }
    assert_eq!(v.playback.ticks(), 55.0);
}

/// Switching the last ghost off and on again goes on where it was.
#[test]
fn the_race_waits_while_no_ghost_is_on() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    v.playback.seek(120.0);
    v.playback.toggle();
    let ui = |v: &mut TracksView, ui: &mut egui::Ui| {
        v.ghost_frame(ui);
        v.viewport(ui);
    };
    w.click_at(w.box_of(Medal::Gold), |u| ui(&mut v, u));
    assert_eq!((v.playback.on(), v.playback.playing()), ([false; 3], false));
    let at = v.playback.ticks();
    assert!(at >= 120.0 && w.text.contains("No ghost is shown."));
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX);
    w.click_at(w.box_of(Medal::Bronze), |u| ui(&mut v, u));
    assert_eq!(v.playback.ticks(), at);
}

/// A click on a name follows that ghost, and shows it if it was hidden. The box only shows and hides.
#[test]
fn a_click_on_a_name_follows() {
    let mut w = Window::new(None, [900, 600]);
    let mut v = view(&w);
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    let ui = |v: &mut TracksView, ui: &mut egui::Ui| {
        v.ghost_frame(ui);
        v.viewport(ui);
    };
    v.playback.names = false;
    let is = |v: &TracksView| (v.playback.on(), v.playback.focus().map(|(k, _)| k));
    let (gold, silver) = (Medal::Gold.into(), Medal::Silver.into());
    assert_eq!(is(&v), ([false, false, true], Some(gold)));
    w.click_at(w.box_of(Medal::Bronze), |u| ui(&mut v, u));
    assert_eq!(is(&v), ([true, false, true], Some(gold)));
    w.click("Silver", |u| ui(&mut v, u));
    assert_eq!(is(&v), ([true, true, true], Some(silver)));
    w.click("Gold", |u| ui(&mut v, u));
    assert_eq!(is(&v), ([true; 3], Some(gold)));
    w.click("Gold", |u| ui(&mut v, u));
    assert_eq!(is(&v), ([true; 3], Some(gold)), "it stays");
}

/// Whatever is ticked, playing or broken: the bar has one height, and its buttons stay where they are.
#[test]
fn the_bar_never_moves() {
    for width in [340, 390, 560, 788, 1000, 1400] {
        let mut w = Window::new(None, [width, 800]);
        let mut v = view(&w);
        for _ in 0..10 {
            frame(&mut w, &mut v, Vec::new());
        }
        let (mut first, mut steps) = (None, [None; 2]);
        for i in 0..32 {
            v.playback.show([0, 1, 2].map(|k| i >> k & 1 != 0));
            if i & 8 != 0 && v.playback.focus().is_some() {
                v.playback.play();
            }
            v.playback.seek(if i & 1 != 0 { 349.0 } else { 160.0 });
            if i & 16 != 0 {
                put(&w, Medal::Bronze, Err("broken".into()));
            }
            v.playback.names = false;
            frame(&mut w, &mut v, Vec::new());
            frame(&mut w, &mut v, Vec::new());
            let id = egui::Id::unique("tracks_timeline");
            let timeline = w.ctx.read_response(id).expect("shown").rect;
            let picture = v.view_id.and_then(|id| w.ctx.read_response(id));
            let picture = picture.expect("shown").rect;
            let mut buttons: Vec<egui::Rect> = Vec::new();
            for text in ["Drive", "Sound", "Restart", "1x"] {
                let at = w.find(text);
                buttons.push(at.unwrap_or_else(|| panic!("{width}: no {text}:\n{}", w.text)));
            }
            for name in ["Gold", "Silver", "Bronze"] {
                let all = w.places.iter().filter(|(t, _)| t.trim() == name);
                buttons.extend(all.map(|(_, r)| *r));
            }
            for medal in Medal::ALL {
                buttons.push(egui::Rect::from_pos(w.box_of(medal)));
            }
            assert_eq!(buttons.len(), 10, "{width}: all of it is in the window");
            // Single moments only while it stands, always in one place.
            let playing = v.playback.playing();
            for (text, at) in ["\u{2039}", "\u{203a}"].iter().zip(&mut steps) {
                let is = w.find(text);
                assert_eq!(is.is_none(), playing, "{width}, {i}: {text}");
                if let Some(is) = is {
                    assert_eq!(*at.get_or_insert(is), is, "{width}, {i}: {text}");
                }
            }
            let now = (timeline, picture, buttons);
            let first = first.get_or_insert_with(|| now.clone());
            assert_eq!(*first, now, "{width}, {i}");
        }
    }
}

/// Whichever speed there is, the single moments beside it stay where they are.
#[test]
fn a_speed_moves_nothing() {
    for width in [390, 788, 1400] {
        let mut w = Window::new(None, [width, 800]);
        let mut v = view(&w);
        settle(&mut w, &mut v);
        let mut first = None;
        for (speed, text) in tmds_session::SPEEDS {
            let set = serde_json::json!({ "speed": speed });
            let mut session = w.host.shell().session();
            let done = session.call(tmds_session::Caller::Person, "playback.set", set);
            done.expect("a speed");
            drop(session);
            for _ in 0..3 {
                frame(&mut w, &mut v, Vec::new());
            }
            assert!(w.find(text).is_some(), "{width}: {text}");
            let at = ["\u{2039}", "\u{203a}"].map(|t| w.find(t).expect("shown"));
            assert_eq!(*first.get_or_insert(at), at, "{width}: {text}");
        }
    }
}

/// However wide the window is, and whoever is on the track: all of the bar can be seen whole, and there is a picture left.
#[test]
fn nothing_of_the_bar_is_out_of_reach() {
    let names = [
        "Mine",
        "Drive 2",
        "Drive 3 with a later brake",
        "A name of just about forty letters, really",
        "Drive 5",
    ];
    // Below that is `on_phone.rs`.
    for width in [560, 640, 788, 1000, 1280, 1579, 1600, 1920] {
        for own in [0, 1, 5] {
            let mut w = Window::new(None, [width, 800]);
            let mut v = view(&w);
            if own > 0 {
                made_up::open_crowd(&mut w.host.shell().session(), own);
            }
            for (i, name) in names.iter().take(own as usize).enumerate() {
                let set = serde_json::json!({ "ghosts": [format!("g{}", i + 1)], "name": name });
                let mut session = w.host.shell().session();
                let done = session.call(tmds_session::Caller::Person, "ghosts.set", set);
                done.expect("a name");
            }
            settle(&mut w, &mut v);
            let what = format!("{width}, {own} of one's own");
            let count = |w: &Window, text: &str| {
                let all = w.places.iter().filter(|(t, _)| t.trim() == text);
                all.count()
            };
            for text in [
                "Play", "Drive", "Sound", "Restart", "\u{2039}", "\u{203a}", "1x",
            ] {
                assert_eq!(count(&w, text), 1, "{what}: {text} in\n{}", w.text);
            }
            // In one row, from a phone on.
            let y = |text: &str| w.places.iter().find(|(t, _)| t.trim() == text);
            let y = |text: &str| y(text).expect("there").1.center().y;
            let apart = (y("Play") - y("\u{203a}")).abs();
            assert!(width < 390 || apart < 4.0, "{what}: {apart}");
            for gone in ["Volume", "Horn", "Follow", "1/4x", "Edit"] {
                assert_eq!(count(&w, gone), 0, "{what}: {gone}");
            }
            if own == 0 {
                for name in ["Gold", "Silver", "Bronze"] {
                    let said = w.places.iter().filter(|(t, _)| t.trim().starts_with(name));
                    assert!(said.count() >= 1, "{what}: {name} in\n{}", w.text);
                }
            } else {
                // One row, however many there are, and the way to all of them.
                let text = format!("Ghosts: {} of {} shown", own + 1, own + 3);
                assert_eq!(count(&w, &text), 1, "{what}: {text} in\n{}", w.text);
                assert_eq!((count(&w, "Following"), count(&w, "Silver")), (1, 0));
            }
            let id = v.view_id.expect("shown");
            let picture = w.ctx.read_response(id).expect("shown").rect;
            assert!(picture.height() > 480.0, "{what}: {picture:?}");
        }
    }
}

/// The view is not made for three: whoever is in the session's list is in the list, the details, the names, the cars and the lines, each
/// under its own name.
#[test]
fn every_ghost_of_the_list_is_there() {
    let shared = gpu("every_ghost_of_the_list_is_there");
    let mut w = Window::new(shared.as_ref(), [1900, 1300]);
    let mut v = view(&w);
    made_up::open_crowd(&mut w.host.shell().session(), 3);
    v.playback.show([true; 3]);
    v.lines.on = true;
    settle(&mut w, &mut v);
    let ui = |v: &mut TracksView, ui: &mut egui::Ui| {
        egui::Panel::right("details").show(ui, |ui| v.ghosts_page(ui));
        v.ghost_frame(ui);
        v.viewport(ui);
    };
    v.playback.seek(120.0);
    for _ in 0..12 {
        w.frame(Vec::new(), |u| ui(&mut v, u));
    }
    for n in ["g1", "g2", "g3"] {
        // In the list, the choice to compare with it, and its name in the picture.
        let found = w.places.iter().filter(|(t, _)| t.trim().starts_with(n));
        assert!(found.count() >= 3, "{n}:\n{}", w.text);
    }
    if shared.is_some() {
        assert_eq!(v.screen.picture.lines.len(), 6);
        assert_eq!(v.ghost_lines().len(), 6);
        // In one place here, and not hidden.
        let own = v.ghost_cars();
        let own = own.iter().filter(|c| c.key.medal().is_none());
        assert_eq!(own.count(), 3);
    }
    // Followed by a click, and compared with a medal.
    let place = |w: &Window, what: &str, n: u32| {
        let id = super::ghost_list::id(what, GhostKey::Number(n));
        w.ctx.read_response(id).expect("in the list").rect.center()
    };
    let at = place(&w, "followed", 2);
    w.click_at(at, |u| ui(&mut v, u));
    assert_eq!(v.playback.focus().map(|f| f.0), Some(GhostKey::Number(2)));
    assert!(w.text.contains("g2 against"), "{}", w.text);
    // Switched off by its box.
    let time = place(&w, "shown", 3);
    w.click_at(time, |u| ui(&mut v, u));
    assert!(!v.playback.is_on(GhostKey::Number(3)));
    assert_eq!(v.playback.on(), [true; 3]);
    assert_eq!(w.problems, Vec::<String>::new());
}

/// The line of a ghost that has been removed is let go, also while no lines are shown.
#[test]
fn lines_of_removed_ghosts_are_let_go() {
    let Some(shared) = gpu("lines_of_removed_ghosts_are_let_go") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    made_up::open_crowd(&mut w.host.shell().session(), 2);
    v.lines.on = true;
    settle(&mut w, &mut v);
    let held = |v: &TracksView| v.screen.picture.lines.len();
    assert_eq!(held(&v), 3, "gold and the two");
    v.lines.on = false;
    settle(&mut w, &mut v);
    assert_eq!(held(&v), 3, "they can come back at once");
    let own = serde_json::json!({ "ghosts": "own" });
    let who = tmds_session::Caller::Person;
    let removed = w.host.shell().session().call(who, "ghosts.remove", own);
    removed.expect("removes");
    settle(&mut w, &mut v);
    assert_eq!(held(&v), 1);
}

/// Until something new is loaded, the cars stay as they were: none disappears, and none is without its paint.
#[test]
fn nothing_flashes_while_it_loads() {
    let Some(shared) = gpu("nothing_flashes_while_it_loads") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    v.set_mode(Mode::Overview);
    v.playback.seek(100.0);
    // How many cars there are, and how many of them wear a paint; in every frame until all is there.
    let watch = |w: &mut Window, v: &mut TracksView, cars: usize, held: (usize, usize)| {
        for i in 0..20 {
            let s = v.screen.picture.shown.as_ref().expect("complete");
            let placed = drawn_cars(v);
            let env = Some(Environment::Stadium);
            let detailed = v.playback.detailed;
            let draws =
                v.screen
                    .picture
                    .garage
                    .draws(env, s.plan.config, detailed, (&placed, [0.0; 3]));
            let shadows = draws.iter().filter(|d| d.1.shadow).count();
            let painted = draws.iter().filter(|d| d.1.texture.is_some()).count();
            assert_eq!(shadows, cars, "frame {i}: cars");
            assert!(painted >= cars, "frame {i}: {painted} painted");
            frame(w, v, Vec::new());
        }
        assert_eq!(v.screen.picture.garage.held(), held);
    };
    watch(&mut w, &mut v, 1, (1, 1));
    v.playback.detailed = false;
    watch(&mut w, &mut v, 1, (2, 1));
    if let Some(s) = &mut v.screen.picture.shown {
        s.plan.config.fog_color = tmds_render::Rgb5::WHITE;
    }
    watch(&mut w, &mut v, 1, (1, 1));
    v.playback.detailed = true;
    watch(&mut w, &mut v, 1, (2, 1));
    // The others are in the same place: bronze hides gold, once it can be seen itself.
    v.playback.show([true, false, true]);
    watch(&mut w, &mut v, 1, (2, 2));
    assert!(is_drawn(&v, Medal::Bronze));
    // From above, as from behind, the followed ghost is the one that is seen.
    for mode in Mode::GHOST {
        v.set_mode(mode);
        assert!(is_drawn(&v, Medal::Gold), "{mode:?}");
    }
    assert_no_gpu_errors(&v);
}

/// The start's lamp is red while the race waits and green once it runs, without another upload.
#[test]
fn the_start_light_turns_green() {
    use crate::model_view::synth;
    let Some(shared) = gpu("the_start_light_turns_green") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [600, 400]);
    let mut gate = synth::Spec::new(3).with_tex0();
    for (m, name) in gate
        .mats
        .iter_mut()
        .zip(["StartRed", "StartAmber", "StartGreen"])
    {
        m.name = name.into();
        m.poly_attr |= 0x40;
    }
    let path = "graphics/misc/gate.nsbmd";
    let mut files = crate::cars::view_tests::files(&[Environment::Stadium]);
    files.push((format!("vfs/{path}"), gate.build()));
    let mut v = view_with(&w, files);
    let mut s = stage(&[path], 10, TimeOfDay::Day);
    s.plan.specs[0].usage = super::scene::Use::StartGate;
    v.screen.start(s, false);
    v.playback.open(Some(made_up::race()));
    v.rigs = Some(Ok([made_up::rig(); 3]));
    settle(&mut w, &mut v);
    let gpu = Rc::clone(&v.screen.gpu.as_ref().expect("a GPU").shared);
    let uploads = gpu.renderer.borrow().uploads_made();
    // Which lamps are lit, and how much more red than green there is in the picture.
    let look = |w: &mut Window, v: &mut TracksView, at: f64| {
        v.playback.show([false, false, true]);
        v.playback.seek(at);
        // Only the gate.
        v.playback.show([false; 3]);
        v.screen.render_needed = true;
        frame(w, v, Vec::new());
        let s = v.screen.picture.shown.as_ref().expect("complete");
        let all = s.instances(&v.orbit.camera(), None, 1.0, Vec::new(), &[]);
        let model = s.models[0].as_ref().and_then(|m| m.gpu.as_ref());
        let own = model.expect("uploaded").materials();
        let materials = all[0].materials.unwrap_or(own);
        let lit = |name: &str| {
            let m = materials.iter().find(|m| m.name == name);
            m.expect("in the model").alpha
        };
        let lit = ["StartRed", "StartAmber", "StartGreen"].map(lit);
        let red = |p: &[u8; 4]| i64::from(p[0]) - i64::from(p[1]);
        let sum: i64 = picture(v).rgba.as_chunks().0.iter().map(red).sum();
        (lit, sum)
    };
    let (lit, red) = look(&mut w, &mut v, 0.0);
    assert_eq!(lit, [13, 0, 0]);
    let (lit, green) = look(&mut w, &mut v, 1.0);
    assert_eq!(lit, [0, 0, 13]);
    assert!(red > 20_000 && green < -20_000, "{red} {green}");
    assert_eq!(look(&mut w, &mut v, 0.0), ([13, 0, 0], red), "red again");
    // With the countdown the amber one is lit in its last second, and the green one at the start itself.
    v.playback.run(PlaybackSet {
        countdown: Some(true),
        ..PlaybackSet::of()
    });
    assert_eq!(look(&mut w, &mut v, -61.0).0, [13, 0, 0]);
    let (lit, between) = look(&mut w, &mut v, -60.0);
    assert_eq!(lit, [0, 13, 0]);
    assert!(green < between && between < red, "{green} {between} {red}");
    assert_eq!(look(&mut w, &mut v, -1.0).0, [0, 13, 0]);
    assert_eq!(look(&mut w, &mut v, 0.0).0, [0, 0, 13]);
    assert_eq!(gpu.renderer.borrow().uploads_made(), uploads);
    assert_no_gpu_errors(&v);
}

// --- against the ROM ----------------------------------------------------------------------------------------

pub fn rom_view(w: &Window) -> TracksView {
    let rom = rom_source();
    let source: Rc<dyn DataSource> = rom.clone();
    let mut v = TracksView::new(&SourceContext {
        rom,
        source,
        render_state: w.render_state.clone(),
        studio: w.host.studio(),
        films: Default::default(),
    });
    v.read_data();
    if let DataState::Failed(e) = &v.state {
        panic!("{e}");
    }
    v
}

fn races() -> Vec<TrackSource> {
    let mut all: Vec<TrackSource> = tmds_core::ghosts::MedalGhost::all()
        .into_iter()
        .map(|g| g.source)
        .collect();
    all.dedup();
    all
}

/// Every ghost of every race through the view's own decoding: the notes, the times and the way the cars face.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_ghost_is_ready_to_drive() {
    let mut w = Window::new(None, [400, 300]);
    let mut v = rom_view(&w);
    let sources = races();
    assert_eq!(sources.len(), 90);
    let (mut ghosts, mut damaged, mut ahead, mut moved) = (0, 0, Vec::new(), 0);
    let (mut slowest, mut total) = (Duration::ZERO, Duration::ZERO);
    let (mut forwards, mut moving) = (0usize, 0usize);
    let (mut odd, mut most_lines) = (HashSet::new(), 0);
    for s in &sources {
        v.open(*s);
        assert_eq!(v.playback.unread(), 3, "opening decodes nothing");
        assert_eq!(v.playback.next_to_decode(), Some(Medal::Gold));
        let start = std::time::Instant::now();
        read_ghosts(&mut w, &v);
        slowest = slowest.max(start.elapsed() / 3);
        total += start.elapsed();
        for m in Medal::ALL {
            let what = format!("{} {}", s.name(), m.name());
            let d = v.playback.driver(m);
            let d = d.unwrap_or_else(|| panic!("{what}: not there"));
            ghosts += 1;
            let g = &d.ghost;
            // The clock stops at the medal's time, when the car has finished.
            let raw = g.race_time_raw(f64::MAX);
            if g.reaches_finish_time() {
                assert_eq!(
                    u32::try_from(raw).ok(),
                    Some(g.header().finish_time),
                    "{what}"
                );
            }
            assert_eq!(
                d.splits.last().map(|s| s.point),
                Some(SplitPoint::Finish),
                "{what}"
            );
            for n in &d.notes {
                odd.insert(what.clone());
                if n.contains("damaged") {
                    damaged += 1;
                    assert!(n.contains("after 28.8 seconds"), "{what}: {n}");
                } else if n.contains("runs ahead") {
                    ahead.push(what.clone());
                } else {
                    assert!(
                        n.contains("checkpoint 3 is 0.4 seconds later"),
                        "{what}: {n}"
                    );
                    moved += 1;
                }
            }
            most_lines = most_lines.max(super::ghost_lines::line(&d, [0; 3]).lines.len());
            // The car faces where it goes.
            for i in (1..g.records().len()).step_by(7) {
                let (a, b) = (g.records()[i - 1].position(), g.records()[i].matrix().m);
                let v = fx::sub3(b[3], a).map(fx::to_f64);
                let f = b[2].map(fx::to_f64);
                let speed = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                if speed > 0.1 {
                    moving += 1;
                    let along: f64 = (0..3).map(|k| v[k] * f[k]).sum();
                    forwards += usize::from(along > 0.7 * speed);
                }
            }
        }
    }
    println!(
        "{ghosts} ghosts; decoding: slowest {slowest:?}, mean {:?}",
        total / 270
    );
    println!(
        "notes: {damaged} damaged, {} with a clock ahead, {moved} with a moved checkpoint",
        ahead.len()
    );
    println!("longest line: {most_lines}; facing where they go: {forwards} of {moving}");
    assert_eq!(
        (ghosts, damaged, ahead.len(), moved),
        (270, 1, 9, 3),
        "{ahead:?}"
    );
    assert_eq!(odd.len(), 12);
    assert!(forwards * 100 > moving * 97, "{forwards} of {moving}");
    assert!(most_lines * 3 * 4 <= tmds_render::overlay::limits::MAX_OVERLAY_LINES);
    // At the end every car has finished in its medal's time, but for the damaged one, whether or not the recording lasts so
    // long.
    let mut short = Vec::new();
    for s in &sources {
        v.open(*s);
        read_ghosts(&mut w, &v);
        for m in Medal::ALL {
            let what = format!("{} {}", s.name(), m.name());
            v.playback.show([false; 3]);
            v.playback.set_focus(m);
            v.playback.seek(1e9);
            let d = v.playback.focus().expect("there").1;
            let live = d.live(v.playback.ticks());
            let whole = !d.ghost.end().is_damaged();
            assert_eq!((live.ended, live.finished), (true, whole), "{what}");
            let official = i32::try_from(d.ghost.header().finish_time).expect("a time");
            let official = tmds_core::tracks::HudTime::from_raw(official);
            assert_eq!(live.clock == official, whole, "{what}");
            if whole && !d.ghost.reaches_finish_time() {
                short.push(what);
            }
        }
    }
    assert_eq!(short, ["ral/medium/2 bronze", "des/extreme/4 bronze"]);
    // Other tracks have no ghosts, and say so; a platform track and a puzzle can be driven all the same.
    for (track, can_drive) in [
        ("pla/easy/0", true),
        ("puz/easy/0", true),
        ("tracks/prebuild0", false),
    ] {
        v.open(TrackSource::parse(track).expect("a track"));
        assert_eq!(v.playback.has_race(), can_drive, "{track}");
        assert!(v.playback.list().is_empty(), "{track}");
        assert!(v.ghosts(Some("gold"), None).is_err(), "{track}");
    }
}

/// A real file, brought in beside the medal it is: it drives in the same place, also with an offset, and only on its own track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_file_of_the_game_can_be_imported() {
    use serde_json::json;
    let mut w = Window::new(None, [1500, 1200]);
    let mut v = rom_view(&w);
    v.turn_to_ghosts();
    let who = tmds_session::Caller::Connection(1);
    let rom = rom_source();
    let bytes = |name: &str, m| {
        let source = TrackSource::parse(name).expect("a race");
        let medal = tmds_core::ghosts::MedalGhost { source, medal: m };
        let path = medal.path().expect("a file");
        let read = rom.with_views(|_, vfs| vfs.read_path(&path).expect("reads").to_vec());
        read.expect("the ROM")
    };
    let call = |w: &Window, name: &str, params| w.host.shell().session().call(who, name, params);
    let (mut same, mut leftover) = (0, 0);
    for name in [
        "sta/easy/0",
        "des/practice/1",
        "ral/extreme/0",
        "sta/practice/0",
    ] {
        v.select(name).expect("selects");
        full_settle_without_gpu(&mut w, &mut v);
        for m in Medal::ALL {
            let file = bytes(name, m);
            let sent = json!({ "from": { "bytes": made_up::to_base64(&file) }, "name": "Mine" });
            let is = call(&w, "ghosts.import", sent).expect("begins");
            full_settle_without_gpu(&mut w, &mut v);
            let own = v.playback.list().pop().expect("the new one");
            assert_eq!(is["ghost"], own.to_string());
            let (a, b) = (v.playback.driver(m), v.playback.driver(own));
            let (a, b) = (a.expect("a medal"), b.expect("its copy"));
            assert_eq!(a.ghost.records(), b.ghost.records(), "{name}");
            // The same oddities, but what is said about them is not about the game's own files.
            let as_brought = |n: &String| {
                n.replace(" in the game's own files", "")
                    .replace(" The same happens in the game.", "")
            };
            let notes: Vec<String> = a.notes.iter().map(as_brought).collect();
            assert_eq!((&a.splits, &notes), (&b.splits, &b.notes), "{name}");
            leftover += a.ghost.leftover_bytes();
            assert_eq!(b.ghost.leftover_bytes(), 0);
            // Followed 100 steps later it is where the medal was.
            v.playback.set_focus(m);
            v.playback.seek(400.0);
            let at = v.playback.focus_position();
            let set = json!({ "ghosts": own.to_string(), "offset_steps": 100, "skin": 14 });
            call(&w, "ghosts.set", set).expect("sets");
            call(&w, "ghosts.follow", json!({ "ghost": own.to_string() })).expect("follows");
            v.playback.seek(500.0);
            assert_eq!(v.playback.focus_position(), at, "{name}");
            full_frame(&mut w, &mut v);
            full_frame(&mut w, &mut v);
            assert!(w.text.contains("Mine against"), "{}", w.text);
            call(&w, "ghosts.remove", json!({ "ghosts": own.to_string() })).expect("removes");
            full_frame(&mut w, &mut v);
            assert!(!w.text.contains("Mine"), "{}", w.text);
            same += 1;
        }
    }
    assert!(
        same == 12 && leftover > 0,
        "some of these files have leftovers"
    );
    assert_eq!(w.problems, Vec::<String>::new());
}

/// A ghost on every race it does not belong to: refused where laps or checkpoints differ, and else there is a note. Never in silence.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ghost_of_another_track_is_noticed() {
    use serde_json::json;
    let mut w = Window::new(None, [400, 300]);
    let mut v = rom_view(&w);
    let who = tmds_session::Caller::Connection(1);
    let rom = rom_source();
    let call = |w: &Window, name: &str, params| w.host.shell().session().call(who, name, params);
    let (mut refused, mut noted) = (0, 0);
    for from in ["sta/easy/0", "des/practice/1", "ral/medium/0"] {
        let source = TrackSource::parse(from).expect("a race");
        let medal = Medal::Gold;
        let path = tmds_core::ghosts::MedalGhost { source, medal }.path();
        let path = path.expect("a file");
        let bytes = rom.with_views(|_, vfs| vfs.read_path(&path).expect("reads").to_vec());
        let bytes = made_up::to_base64(&bytes.expect("the ROM"));
        for s in races().into_iter().filter(|s| *s != source) {
            v.open(s);
            read_ghosts(&mut w, &v);
            let sent = json!({ "from": { "bytes": bytes } });
            let is = call(&w, "ghosts.import", sent).expect("begins");
            while w.host.shell().session().is_busy() {
                w.host.turn_by(&w.ctx, 0.0);
            }
            let job = call(&w, "jobs.get", json!({ "job": is["job"] })).expect("known");
            if job["state"] == "failed" {
                assert_eq!(job["error"]["data"]["why"], "another_track", "{job}");
                refused += 1;
                continue;
            }
            let own = call(&w, "ghosts.get", json!({ "ghost": is["ghost"] })).expect("there");
            let notes = own["notes"].to_string();
            let said = "never crosses this track's finish";
            assert!(notes.contains(said), "{from} on {}: {notes}", s.name());
            call(&w, "ghosts.remove", json!({ "ghosts": "own" })).expect("removes");
            noted += 1;
        }
    }
    println!("{refused} refused, {noted} taken with a note");
    assert!(refused + noted == 3 * 89 && noted > 0);
}

fn full_frame(w: &mut Window, v: &mut TracksView) -> Duration {
    w.frame(Vec::new(), |ui| v.ui(ui))
}

/// The whole UI until everything, the ghosts included, is there.
fn full_settle(w: &mut Window, v: &mut TracksView) {
    let mut calm = 0;
    let patience = Patience::new();
    loop {
        let delay = full_frame(w, v);
        let there = v.screen.picture.shown.is_some() && v.screen.picture.loading.is_none();
        let there = there && v.playback.unread() == 0;
        calm = if there && delay == Duration::MAX {
            calm + 1
        } else {
            0
        };
        if calm > 3 {
            break;
        }
        patience.check("rest");
    }
    assert_no_gpu_errors(v);
    assert_eq!((problem(v), &v.screen.picture.lines.error), (None, &None));
}

/// Pixels that differ clearly.
fn differ(a: &RgbaImage, b: &RgbaImage) -> usize {
    let px = |i: &RgbaImage| i.rgba.as_chunks::<4>().0.to_vec();
    px(a)
        .iter()
        .zip(px(b))
        .filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 24))
        .count()
}

/// The whole view on the GPU over races of every kind: each medal at several moments, seen from behind, and the odd files.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ghosts_drive_in_the_whole_view() {
    let Some(shared) = gpu("ghosts_drive_in_the_whole_view") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = rom_view(&w);
    v.turn_to_ghosts();
    let mut pictures = 0;
    for name in [
        "sta/easy/0",
        "des/practice/1",
        "ral/medium/0",
        // Damaged silver; a clock that runs ahead; a moved checkpoint; two files with a wrong size.
        "ral/extreme/0",
        "des/bonus/0",
        "sta/extreme/0",
        "sta/practice/0",
        "sta/practice/4",
        // Bronze stops just before its own time, across the line.
        "des/extreme/4",
        "ral/medium/2",
    ] {
        v.select(name).expect("selects");
        v.playback.show([true; 3]);
        // The track comes first.
        while v.screen.picture.loading.is_some() {
            full_frame(&mut w, &mut v);
            let decoded = 3 - v.playback.unread();
            assert!(decoded == 0 || v.screen.picture.loading.is_none(), "{name}");
        }
        full_settle(&mut w, &mut v);
        assert_eq!(v.screen.picture.garage.env(), Some(v.env), "{name}");
        v.set_mode(Mode::Follow);
        for m in Medal::ALL {
            v.playback.set_focus(m);
            let end = v.playback.focus().expect("shown").1.ghost.last_tick();
            for share in [0.0, 0.3, 0.7, 1.0] {
                let what = format!("{name} {} at {share}", m.name());
                v.playback.seek((end * share).round());
                v.screen.render_needed = true;
                full_frame(&mut w, &mut v);
                let with = picture(&v);
                assert!(is_drawn(&v, m), "{what}: hidden");
                // The followed car is in the middle of the lower half: without it that is another picture.
                let cars = v.playback.on();
                let camera = v.camera();
                v.playback.show([false; 3]);
                v.mode = Mode::Fly;
                v.fly = super::Fly::from_camera(&camera, 60.0);
                v.fly.fov_y = camera.fov_y;
                v.screen.render_needed = true;
                full_frame(&mut w, &mut v);
                let without = picture(&v);
                v.playback.show(cars);
                v.mode = Mode::Follow;
                let n = differ(&with, &without);
                assert!(n > 2000, "{what}: only {n} pixels of a car");
                pictures += 1;
            }
        }
        full_frame(&mut w, &mut v);
        let text = |w: &mut Window, v: &mut TracksView, m| {
            v.playback.show([false; 3]);
            v.playback.set_focus(m);
            full_frame(w, v);
            full_frame(w, v);
            w.text.clone()
        };
        let silver = text(&mut w, &mut v, Medal::Silver);
        assert_eq!(
            silver.contains("damaged in the game's own files"),
            name == "ral/extreme/0"
        );
        assert_eq!(
            silver.contains("runs ahead of its car"),
            ["des/bonus/0", "ral/extreme/0"].contains(&name)
        );
        assert_eq!(
            silver.contains("The time of checkpoint 3"),
            name == "sta/extreme/0"
        );
        if name == "ral/extreme/0" {
            v.playback.seek(v.playback.end());
            full_frame(&mut w, &mut v);
            full_frame(&mut w, &mut v);
            assert!(w.text.contains("The recording ends here."), "{}", w.text);
            assert!(!w.text.contains("Finished"));
        } else {
            v.playback.seek(v.playback.end());
            full_frame(&mut w, &mut v);
            full_frame(&mut w, &mut v);
            assert!(w.text.contains("Finished"), "{}", w.text);
        }
        // The official time, even where the recording stops before it.
        text(&mut w, &mut v, Medal::Bronze);
        v.playback.seek(v.playback.end());
        full_frame(&mut w, &mut v);
        full_frame(&mut w, &mut v);
        let track = &v.opened.as_ref().expect("opened").track;
        let time = super::ghost_ui::goal(track, Medal::Bronze).expect("a time");
        assert!(w.places.iter().any(|(t, _)| *t == time), "{name}: {time}");
        assert!(w.text.contains("Finished"), "{name}: {}", w.text);
        assert_no_gpu_errors(&v);
        // At most two looks of one car, and a paint per ghost of each track of this environment.
        let (models, paints) = v.screen.picture.garage.held();
        assert!(models <= 2 && paints <= 13, "{models} {paints}");
    }
    assert_eq!(pictures, 10 * 3 * 4);

    // Everything on, playing at every speed with the whole UI; then the command line's request, twice the same picture.
    v.select("des/practice/1").expect("selects");
    v.playback.show([true; 3]);
    v.lines.on = true;
    v.playback.detailed = true;
    full_settle(&mut w, &mut v);
    for mode in Mode::FREE.into_iter().chain(Mode::GHOST) {
        v.set_mode(mode);
        for (speed, _) in SPEEDS {
            v.playback.set_speed(speed);
            v.playback.play();
            let before = v.playback.ticks();
            for _ in 0..10 {
                full_frame(&mut w, &mut v);
            }
            let moved = v.playback.ticks() - before;
            assert!(
                (moved - 9.97 * speed).abs() < 0.5,
                "{mode:?} {speed}: {moved}"
            );
        }
        assert_no_gpu_errors(&v);
    }
    // A ghost that cannot be read is said in the bar, and why in the details.
    v.select("sta/easy/0").expect("selects");
    v.playback.show([false, false, true]);
    full_settle(&mut w, &mut v);
    put(&w, Medal::Gold, Err("gold.bin: made up".into()));
    full_frame(&mut w, &mut v);
    full_frame(&mut w, &mut v);
    assert!(w.text.contains("medal \u{b7} cannot be read"), "{}", w.text);
    // High enough for all of the details.
    v.turn_to_track();
    w.size[1] = 3000;
    w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
    full_frame(&mut w, &mut v);
    full_frame(&mut w, &mut v);
    w.size[1] = 800;
    w.ctx.memory_mut(|m| m.set_everything_is_visible(false));
    for said in ["This ghost cannot be read.", "gold.bin: made up"] {
        assert!(w.text.contains(said), "{said}: {}", w.text);
    }
    v.playback.toggle();
    assert!(!v.playback.playing());

    let mut asked = Vec::new();
    for _ in 0..2 {
        v.select("sta/easy/0").expect("selects");
        v.ghosts(Some("gold,silver"), Some(12.5)).expect("ghosts");
        full_settle(&mut w, &mut v);
        assert!(
            w.text.contains("0:12.50") || w.text.contains("0:12.49"),
            "{}",
            w.text
        );
        assert_eq!(
            (v.mode, v.playback.on()),
            (Mode::Follow, [false, true, true])
        );
        asked.push(picture(&v).rgba);
        v.playback.seek(5000.0);
        full_frame(&mut w, &mut v);
    }
    assert!(asked[0] == asked[1], "not repeatable");
    assert!(v.ghosts(Some("author"), None).is_err());
}

/// The start pieces with lamps: red at the start line, green once the race runs. The others have none in their models.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_start_with_lamps_turns_green() {
    let Some(shared) = gpu("every_start_with_lamps_turns_green") else {
        return;
    };
    let mut w = Window::new(None, [400, 300]);
    let mut v = rom_view(&w);
    let sources: Vec<TrackSource> = match &v.state {
        DataState::Ready(d) => d.entries.iter().map(|e| e.source).collect(),
        _ => panic!("the data is not read"),
    };
    // Each start model once, with a track that has it.
    let mut starts = std::collections::BTreeMap::new();
    for s in sources {
        v.open(s);
        let plan = &v.screen.picture.loading.as_ref().expect("opened").plan;
        let is_start = |s: &&super::scene::Spec| s.usage == super::scene::Use::StartGate;
        for spec in plan.specs.iter().filter(is_start) {
            starts.entry(spec.path.clone()).or_insert_with(|| s.name());
        }
    }
    drop(v);
    w = Window::new(Some(&shared), [1280, 800]);
    let mut v = rom_view(&w);
    let (mut with, mut without) = (0, 0);
    for (path, name) in &starts {
        v.select(name).expect("selects");
        full_settle(&mut w, &mut v);
        let s = v.screen.picture.shown.as_ref().expect("complete");
        let gate = s.plan.specs.iter().position(|s| s.path == *path);
        let m = s.models[gate.expect("a start")].as_ref().expect("loaded");
        let waiting = m.gpu.as_ref().expect("uploaded").materials();
        let lit = |all: &[tmds_render::Material]| {
            ["StartRed", "StartAmber", "StartGreen"]
                .map(|n| Some(all.iter().find(|m| m.name.eq_ignore_ascii_case(n))?.alpha))
        };
        let before = lit(waiting);
        if before[0].is_none() {
            // Most have none at all, one only an amber lamp.
            assert_eq!(before[2], None, "{path}");
            without += 1;
            continue;
        }
        with += 1;
        let [amber, green] = m.lit.as_ref().expect("lamps");
        let on = |k| [0, 1, 2].map(|i| Some(if i == k { 13 } else { 0 }));
        let all = [before, lit(amber), lit(green)];
        assert_eq!(all, [on(0), on(1), on(2)], "{path}");
        v.set_mode(Mode::Start);
        let look = |w: &mut Window, v: &mut TracksView, started: bool| {
            v.playback.open(started.then(made_up::race));
            v.playback.show([false, false, true]);
            v.playback.seek(if started { 100.0 } else { 0.0 });
            v.playback.show([false; 3]);
            v.screen.render_needed = true;
            full_frame(w, v);
            full_frame(w, v);
            picture(v)
        };
        // What has changed has turned from red to green.
        let (red, green) = (look(&mut w, &mut v, false), look(&mut w, &mut v, true));
        let sum = |i: &RgbaImage| -> i64 {
            let px = i.rgba.as_chunks::<4>().0;
            px.iter().map(|p| i64::from(p[0]) - i64::from(p[1])).sum()
        };
        let n = differ(&red, &green);
        println!("{path} ({name}): {n} pixels change");
        assert!(n > 20 && sum(&red) > sum(&green), "{path}: {n}");
    }
    println!("{with} start models with lamps, {without} without");
    assert_eq!((with, without), (4, 11));
}

/// In the overview the ghosts' names cover neither each other nor the track's labels.
#[test]
#[ignore = "needs TMDS_ROM"]
fn names_make_room_for_each_other() {
    let w = &mut Window::new(None, [788, 851]);
    let mut v = rom_view(w);
    let (mut names, mut nudged) = (0, 0);
    for name in ["sta/easy/0", "des/easy/0", "ral/easy/1"] {
        v.select(name).expect("selects");
        v.playback.show([true; 3]);
        full_settle_without_gpu(w, &mut v);
        v.playback.hide_overlaps = false;
        for t in (0..1500).step_by(50) {
            v.playback.seek(f64::from(t));
            full_frame(w, &mut v);
            let view = v.view_id.and_then(|id| w.ctx.read_response(id));
            let view = view.expect("shown").rect;
            let shown: Vec<_> = w
                .places
                .iter()
                .filter(|(t, r)| view.contains_rect(*r) && !t.starts_with("No graphics"))
                .collect();
            let is_name = |t: &str| ["Gold", "Silver", "Bronze"].contains(&t);
            for (i, (a, at)) in shown.iter().enumerate() {
                names += usize::from(is_name(a));
                for (b, other) in &shown[..i] {
                    if is_name(a) || is_name(b) {
                        assert!(!at.intersects(*other), "{name} at {t}: {a} on {b}");
                        // One right above the other: moved.
                        nudged += usize::from((at.center().x - other.center().x).abs() < 1.0);
                    }
                }
            }
        }
    }
    println!("{names} names, {nudged} beside another label");
    assert!(names > 200 && nudged > 10);
}

fn full_settle_without_gpu(w: &mut Window, v: &mut TracksView) {
    let patience = Patience::new();
    loop {
        let delay = full_frame(w, v);
        if v.screen.picture.shown.is_some() && v.playback.unread() == 0 && delay == Duration::MAX {
            break;
        }
        patience.check("rest");
    }
}

/// What is seldom needed is under **More options**. The view can be reset once it is turned, and what the mouse does is said until then; neither moves
/// anything.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_comes_and_goes_moves_nothing() {
    for size in [[1280, 800], [1000, 700]] {
        let mut w = Window::new(None, size);
        let mut v = rom_view(&w);
        v.select("sta/easy/0").expect("selects");
        full_settle_without_gpu(&mut w, &mut v);
        let picture = |w: &Window, v: &TracksView| {
            let r = w.ctx.read_response(v.view_id.expect("shown"));
            r.expect("shown").rect
        };
        let help = "Drag to turn, right-drag to move";
        assert!(w.find(help).is_some() && w.find("Reset view").is_none());
        let is_there =
            |w: &Window| ["Physics", "Start, checkpoints, finish"].map(|t| w.find(t).is_some());
        assert_eq!(is_there(&w), [false; 2]);
        let before = picture(&w, &v);
        let at = before.center();
        let events = [
            egui::Event::PointerMoved(at),
            press(at, true),
            egui::Event::PointerMoved(at + egui::vec2(80.0, 10.0)),
            press(at + egui::vec2(80.0, 10.0), false),
        ];
        for e in events {
            w.frame(vec![e], |ui| v.ui(ui));
        }
        full_settle_without_gpu(&mut w, &mut v);
        assert!(w.find(help).is_none() && picture(&w, &v) == before);
        w.click("Reset view", |ui| v.ui(ui));
        full_settle_without_gpu(&mut w, &mut v);
        assert!(v.orbit_untouched && w.find("Reset view").is_none());
        assert_eq!(picture(&w, &v), before);
        w.click("More options", |ui| v.ui(ui));
        for _ in 0..30 {
            full_frame(&mut w, &mut v);
        }
        assert_eq!(is_there(&w), [true; 2], "{}", w.text);
        w.click("Physics", |ui| v.ui(ui));
        full_frame(&mut w, &mut v);
        assert!(w.find("This step").is_some(), "{}", w.text);
    }
}

/// The cameras take one row, also in a small window with both panels: there they are one list. Without the panels, or with more room, each has its button.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_cameras_have_one_row() {
    let mut w = Window::new(None, [1000, 700]);
    let mut v = rom_view(&w);
    v.select("sta/easy/0").expect("selects");
    full_settle_without_gpu(&mut w, &mut v);
    let turn = |v: &mut TracksView| {
        v.playback.turn_behind(|o| o.rotate(120.0, 40.0));
        v.above.rotate(120.0, 40.0);
        v.orbit_untouched = false;
    };
    let free = [Mode::Overview, Mode::Fly, Mode::Start];
    let names = ["Overview", "Fly around", "Start line", "Above the car"];
    // The first text, which is the button: a list lies over the rest.
    let row = |w: &Window, text: &str| w.middle_of(text).map(|p| p.y);
    for mode in free.into_iter().chain([Mode::Follow, Mode::Above]) {
        v.set_mode(mode);
        turn(&mut v);
        for _ in 0..4 {
            full_frame(&mut w, &mut v);
        }
        let first = row(&w, "List").expect("the panels");
        let there = w.places.iter().filter(|(t, _)| names.contains(&t.trim()));
        let others = usize::from(mode != Mode::Follow);
        assert_eq!(there.count(), others, "{mode:?}: {}", w.text);
        if mode != Mode::Start {
            // That one has the shape of the DS screen, in the middle.
            let picture = w.ctx.read_response(v.view_id.expect("shown"));
            let below = picture.expect("shown").rect.top() - first;
            assert!(below < 20.0, "{mode:?}: {below}");
        }
        if free[1..].contains(&mode) {
            continue;
        }
        let end = row(&w, "Reset view").expect("it is turned");
        assert!((end - first).abs() < 4.0, "{mode:?}");
    }
    // By a click on what is chosen now, and one in the list.
    v.set_mode(Mode::Overview);
    full_frame(&mut w, &mut v);
    let click = |w: &mut Window, v: &mut TracksView, text: &str| {
        let all = w.places.iter().rev();
        let at = { all }.find(|(t, _)| t.trim() == text);
        let at = at
            .unwrap_or_else(|| panic!("no {text}:\n{}", w.text))
            .1
            .center();
        w.click_at(at, |ui| v.ui(ui));
        full_frame(w, v);
    };
    click(&mut w, &mut v, "Overview");
    click(&mut w, &mut v, "Behind the car");
    assert_eq!((v.mode, v.picked), (Mode::Follow, Some(Mode::Follow)));
    // Now the game's own are there, too.
    click(&mut w, &mut v, "Far behind");
    let chosen = v.playback.state().stage.cameras.camera;
    assert_eq!(chosen, tmds_session::CarCamera::Far);
    click(&mut w, &mut v, "Above the car");
    assert_eq!(v.mode, Mode::Above);
    // More room.
    for (size, panel) in [([1280, 800], true), ([1000, 700], false)] {
        w.size = size;
        if let Some(p) = &mut v.panels {
            p.info = panel;
        }
        full_settle_without_gpu(&mut w, &mut v);
        let first = row(&w, "List").expect("the panels");
        for name in names {
            let at = row(&w, name).unwrap_or_else(|| panic!("{size:?}: {name}"));
            assert!((at - first).abs() < 4.0, "{size:?}: {name}");
        }
    }
}

/// On a phone the buttons of the panels stay within reach, and the race waits behind an open one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn side_panels_open_and_close_in_a_small_window() {
    let mut w = Window::new(None, [390, 700]);
    let mut v = rom_view(&w);
    v.select("sta/easy/0").expect("selects");
    let texts = ["Names in", "Set in the file", "Overview"];
    let sizes = [([788, 851], false)];
    w.check_side_panels_in(&sizes, &mut v, |v, p| v.panels = Some(p), texts);
    w.size = [390, 700];
    v.panels = None;
    full_settle_without_gpu(&mut w, &mut v);
    w.frame(Vec::new(), |ui| crate::test_ui::with_its_ways(&mut v, ui));
    w.frame(Vec::new(), |ui| crate::test_ui::with_its_ways(&mut v, ui));
    // On a phone the race goes on beside the details: some of the picture is still there.
    v.playback.toggle();
    w.click("Details", |ui| crate::test_ui::with_its_ways(&mut v, ui));
    let at = v.playback.ticks();
    for _ in 0..30 {
        full_frame(&mut w, &mut v);
    }
    assert!(v.playback.ticks() > at);
    v.playback.toggle();
    w.frame(Vec::new(), |ui| crate::test_ui::with_its_ways(&mut v, ui));
    w.frame(Vec::new(), |ui| crate::test_ui::with_its_ways(&mut v, ui));
    // A track that is chosen from the list is shown.
    w.click("Stadium B1", |ui| crate::test_ui::with_its_ways(&mut v, ui));
    w.click("Stadium A1", |ui| crate::test_ui::with_its_ways(&mut v, ui));
    w.click("Stadium A1", |ui| crate::test_ui::with_its_ways(&mut v, ui));
    w.click("Stadium A2", |ui| crate::test_ui::with_its_ways(&mut v, ui));
    full_settle_without_gpu(&mut w, &mut v);
    w.frame(Vec::new(), |ui| crate::test_ui::with_its_ways(&mut v, ui));
    w.frame(Vec::new(), |ui| crate::test_ui::with_its_ways(&mut v, ui));
    assert_eq!(v.selected, TrackSource::parse("sta/practice/1"));
    assert!(w.find("Overview").is_some(), "{}", w.text);
}

/// Writes review renders to `TMDS_RENDER_DIR`, which must be outside the repository:
/// `cargo test -p tmds-app --features review-renders -- --ignored write_ghost_review_renders`.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_ghost_review_renders() {
    use std::path::{Path, PathBuf};
    let dir = match std::env::var_os("TMDS_RENDER_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => panic!("TMDS_RENDER_DIR is not set (a directory outside the repository)"),
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    let repo = repo
        .expect("the repository")
        .canonicalize()
        .expect("the repository");
    std::fs::create_dir_all(&dir).expect("creating TMDS_RENDER_DIR");
    let dir = dir.canonicalize().expect("TMDS_RENDER_DIR");
    assert!(
        !dir.starts_with(&repo),
        "refusing to write into the repository"
    );
    let Some(shared) = gpu("write_ghost_review_renders") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [960, 760]);
    let mut v = rom_view(&w);
    v.panels = Some(super::Panels {
        list: false,
        info: false,
    });
    let save = |v: &TracksView, name: &str| {
        let file = dir.join(format!("ghost_{name}.png"));
        std::fs::write(&file, picture(v).to_png().expect("png")).expect("write");
        println!("{}", file.display());
    };
    for (track, seconds) in [
        ("sta/practice/1", [3.0, 8.0, 13.0]),
        ("sta/easy/0", [6.0, 12.5, 30.0]),
        ("des/easy/0", [4.0, 10.0, 18.0]),
        ("des/practice/0", [4.0, 8.0, 12.0]),
        ("ral/easy/1", [5.0, 12.0, 20.0]),
        ("ral/extreme/4", [6.0, 25.0, 40.0]),
    ] {
        for (i, t) in seconds.into_iter().enumerate() {
            v.select(track).expect("selects");
            v.ghosts(Some("gold"), Some(t)).expect("ghosts");
            v.playback.detailed = i == 2;
            // The second from the side.
            v.playback.reset_behind();
            if i == 1 {
                v.playback.turn_behind(|o| (o.yaw, o.distance) = (1.4, 0.9));
            }
            full_settle(&mut w, &mut v);
            save(&v, &format!("{}_{t}", track.replace('/', "-")));
        }
    }
    // Three medals together, shortly after the start, with their lines; and the whole track with them.
    v.playback.detailed = false;
    for track in ["sta/easy/0", "des/easy/0", "ral/easy/1"] {
        v.select(track).expect("selects");
        v.lines.on = true;
        v.ghosts(Some("bronze,silver,gold"), Some(3.0))
            .expect("ghosts");
        v.playback.reset_behind();
        v.playback
            .turn_behind(|o| (o.pitch, o.distance) = (0.35, 2.0));
        full_settle(&mut w, &mut v);
        let name = track.replace('/', "-");
        save(&v, &format!("{name}_three"));
        v.set_mode(Mode::Overview);
        v.reset_view();
        full_settle(&mut w, &mut v);
        save(&v, &format!("{name}_lines"));
        v.set_mode(Mode::Above);
        full_settle(&mut w, &mut v);
        save(&v, &format!("{name}_above"));
    }
}

/// The medal times of the list are the ghosts' own.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ghost_takes_its_medals_time() {
    let mut w = Window::new(None, [400, 300]);
    let mut v = rom_view(&w);
    let mut checked = 0;
    for s in races() {
        v.open(s);
        let track = &v.opened.as_ref().expect("opened").track;
        let tmds_core::tracks::Medals::Race {
            gold,
            silver,
            bronze,
            ..
        } = track.medals
        else {
            panic!("{}: not a race", s.name());
        };
        read_ghosts(&mut w, &v);
        for (m, time) in Medal::ALL.into_iter().zip([bronze, silver, gold]) {
            let d = v.playback.driver(m).expect("a ghost");
            assert_eq!(Some(d.ghost.header().finish_time), time);
            assert_eq!(d.splits.last().map(|s| s.time_raw), time);
            assert_eq!(d.ghost.header().finish_time % TICK as u32, 0);
            checked += 1;
        }
    }
    assert_eq!(checked, 270);
}
