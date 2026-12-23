//! The Tracks view without a ROM: its real loading, drawing and input code on a made-up scene, painted through egui on
//! the shared test device (skipped loudly without a GPU adapter; with `TMDS_REQUIRE_GPU=1` a missing adapter fails).
//! `rom_tests` runs the whole UI over real tracks.

use std::rc::Rc;
use std::time::Duration;

use eframe::egui;
use tmds_core::tracks::TimeOfDay;
use tmds_render::{ModelTransform, Rgb5, RgbaImage};

use super::camera::{Fly, Mode};
use super::order::Order;
use super::scene::{Draw, Motion, Plan, Spec, Use};
use super::{GpuView, Orbit, Stage, TracksView};
use crate::model_view::{NO_ROOM, synth};
use crate::test_gpu::gpu;
use crate::test_ui::{Files, Window};
use crate::viewers::SourceView;

/// Reads back the picture the view itself drew last.
pub fn picture(v: &TracksView) -> RgbaImage {
    let g = v.screen.gpu.as_ref().expect("a GPU");
    let target = g.target.as_ref().expect("a target");
    pollster::block_on(g.shared.renderer.borrow().read_rgba(target)).expect("readback")
}

/// No GPU error reached the view or the device's handler.
pub fn assert_no_gpu_errors(v: &TracksView) {
    assert_eq!(
        (
            &v.screen.picture.errors.overlay,
            &v.screen.picture.errors.render
        ),
        (&None, &None)
    );
    let g = v.screen.gpu.as_ref().expect("a GPU");
    assert_eq!(g.errors(), Vec::<String>::new());
    assert_eq!(g.shared.health.take_errors(), (Vec::new(), 0));
}

fn model(path: &str) -> Spec {
    Spec {
        path: path.into(),
        usage: Use::Model,
    }
}

/// A square of 40 units for each spec, side by side.
pub fn stage(specs: &[&str], fog: u8, tod: TimeOfDay) -> Stage {
    Stage::new(
        Plan {
            specs: specs.iter().map(|p| model(p)).collect(),
            draws: (0..specs.len())
                .map(|spec| Draw {
                    spec,
                    motion: Motion::Fixed(ModelTransform {
                        translation: [50.0 * spec as f32, 0.0, 0.0],
                        scale: [40.0; 3],
                        ..ModelTransform::default()
                    }),
                    order: Order::Backdrop(21),
                })
                .collect(),
            pieces: Vec::new(),
            config: tmds_render::presets::RaceConfig {
                fog_color: Rgb5::gray(fog),
                ..Default::default()
            },
            ground_color: Rgb5::WHITE,
            sky_angle: 0,
            sky_spin: 0,
        },
        tod,
    )
}

/// The view on a source with the models `a` and `b`, and `broken`, which is no model.
fn view(w: &Window) -> TracksView {
    view_with(w, Vec::new())
}

/// The same with more files.
pub fn view_with(w: &Window, more: Vec<(String, Vec<u8>)>) -> TracksView {
    let square = |materials| {
        let mut s = synth::Spec::new(materials).with_tex0();
        for m in &mut s.mats {
            // Both sides are drawn.
            m.poly_attr |= 0x40;
        }
        s.build()
    };
    let mut files = vec![
        ("vfs/graphics/test/a.nsbmd", square(1)),
        ("vfs/graphics/test/b.nsbmd", square(2)),
        ("vfs/graphics/test/broken.nsbmd", b"BMD0".to_vec()),
    ];
    files.extend(more.iter().map(|(p, b)| (p.as_str(), b.clone())));
    let files = Files::new(files);
    let mut v = TracksView::with_source(
        None,
        Rc::new(files),
        w.render_state.as_ref().map(GpuView::new),
        w.host.studio(),
    );
    v.orbit = Orbit::fitted(Some(([0.0; 3], [90.0, 40.0, 10.0])));
    v
}

pub const A: &str = "graphics/test/a.nsbmd";
const B: &str = "graphics/test/b.nsbmd";
const BROKEN: &str = "graphics/test/broken.nsbmd";

/// One frame of the view's 3D part, as `ui` runs it.
fn frame(w: &mut Window, v: &mut TracksView, events: Vec<egui::Event>) -> Duration {
    w.frame(events, |ui| {
        v.screen.load(super::LOAD_BUDGET);
        v.viewport(ui);
    })
}

fn settle(w: &mut Window, v: &mut TracksView) {
    let mut frames = 0;
    while v.screen.picture.loading.is_some() || frames < 3 {
        frame(w, v, Vec::new());
        frames += 1;
        assert!(frames < 100, "never finishes loading");
    }
}

#[test]
fn a_made_up_scene_draws_through_the_views_own_path() {
    let Some(shared) = gpu("a_made_up_scene_draws_through_the_views_own_path") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400, 300]);
    let mut v = view(&w);
    v.screen.picture.loading = Some(stage(&[A, BROKEN], 10, TimeOfDay::Day));
    settle(&mut w, &mut v);
    let s = v.screen.picture.shown.as_ref().expect("complete");
    assert_eq!(s.failed(), 1, "the broken model, and only it");
    assert!(s.models[0].as_ref().is_some_and(|m| m.gpu.is_some()));
    let day = picture(&v);
    assert!(!day.is_uniform(), "the square is in the picture");
    assert_no_gpu_errors(&v);

    // Nothing more to do: nothing is drawn again, and egui is not asked for another frame.
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX, "idle");
    assert!(!v.screen.render_needed);

    // Another scene loads beside the shown one, which stays until the new one is complete.
    v.screen.picture.loading = Some(stage(&[B, A], 25, TimeOfDay::Set));
    frame(&mut w, &mut v, Vec::new());
    settle(&mut w, &mut v);
    assert_eq!(
        v.screen
            .picture
            .shown
            .as_ref()
            .map(|s| (s.time_of_day, s.failed())),
        Some((TimeOfDay::Set, 0))
    );
    let set = picture(&v);
    assert_ne!(day.rgba, set.rgba);
    assert_no_gpu_errors(&v);

    // Another size: a new target, still painted by egui.
    let before = (set.width, set.height);
    w.size = [700, 260];
    settle(&mut w, &mut v);
    let wide = picture(&v);
    assert!(wide.width > before.0 && wide.height < before.1);
    assert!(!wide.is_uniform());
    assert_no_gpu_errors(&v);

    // The start camera's picture has the DS screen's shape, and the game's clear colour.
    v.set_mode(Mode::Start);
    settle(&mut w, &mut v);
    let start = picture(&v);
    let shape = f64::from(start.width) / f64::from(start.height);
    assert!((shape - 4.0 / 3.0).abs() < 0.02, "{shape}");
    assert_eq!(start.pixel(0, 0), Some([0; 4]), "transparent black");
    assert_ne!(wide.pixel(0, 0), Some([0; 4]), "haze");
    assert_no_gpu_errors(&v);
}

#[test]
fn nothing_is_uploaded_to_a_lost_device() {
    let Some(shared) = gpu("nothing_is_uploaded_to_a_lost_device") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400, 300]);
    let mut v = view(&w);
    v.screen.picture.loading = Some(stage(&[A], 10, TimeOfDay::Day));
    settle(&mut w, &mut v);
    v.screen
        .gpu
        .as_ref()
        .expect("a GPU")
        .shared
        .health
        .mark_lost("test");
    v.screen.picture.loading = Some(stage(&[B], 25, TimeOfDay::Set));
    for _ in 0..3 {
        frame(&mut w, &mut v, Vec::new());
    }
    let l = v.screen.picture.loading.as_ref().expect("still waiting");
    assert_eq!(l.next, 0);
    assert!(l.models[0].is_none());
    assert_eq!(
        frame(&mut w, &mut v, Vec::new()),
        Duration::MAX,
        "a lost device is not polled in a loop"
    );
}

/// As when the GPU's memory is full: known at once, as natively.
#[test]
fn a_target_that_cannot_be_made_is_never_given_to_egui() {
    let Some(shared) = gpu("a_target_that_cannot_be_made_is_never_given_to_egui") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400, 300]);
    let mut v = view(&w);
    let gpu = Rc::clone(&v.screen.gpu.as_ref().expect("a GPU").shared);
    let gone = |v: &TracksView| {
        let g = v.screen.gpu.as_ref().expect("a GPU");
        g.target.is_none() && g.texture.is_none()
    };
    gpu.renderer.borrow_mut().simulate(false, true);
    v.screen.start(stage(&[A], 10, TimeOfDay::Day), false);
    settle(&mut w, &mut v);
    assert!(gone(&v) && w.text.contains(NO_ROOM), "{}", w.text);
    assert_eq!(gpu.health.take_errors(), (Vec::new(), 0), "egui's pass");

    // Memory is back, but the same size is not tried again in every frame, only for another track.
    gpu.renderer.borrow_mut().simulate(false, false);
    settle(&mut w, &mut v);
    assert!(gone(&v) && w.text.contains(NO_ROOM));
    v.screen.start(stage(&[B], 25, TimeOfDay::Set), false);
    settle(&mut w, &mut v);
    assert!(!gone(&v) && !w.text.contains(NO_ROOM));
    assert!(!picture(&v).is_uniform());
    assert_no_gpu_errors(&v);
}

/// What an old target's frame ran into is no message over a new one, and a failed target hides no failed model.
#[test]
fn errors_stay_with_what_they_belong_to() {
    let Some(shared) = gpu("errors_stay_with_what_they_belong_to") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400, 300]);
    let mut v = view(&w);
    v.screen.start(stage(&[A, B], 10, TimeOfDay::Day), false);
    settle(&mut w, &mut v);
    let g = v.screen.gpu.as_ref().expect("a GPU");
    let gpu = Rc::clone(&g.shared);
    let target = g.target.as_ref().expect("a target");
    target.frame().fail("in the old frame".into());
    // It is drawn once more, which helps here. If that fails, too, it says so and is left alone.
    frame(&mut w, &mut v, Vec::new());
    assert!(!w.text.contains("in the old frame"), "{}", w.text);
    let g = v.screen.gpu.as_ref().expect("a GPU");
    g.target
        .as_ref()
        .expect("a target")
        .frame()
        .fail("in the old frame".into());
    for _ in 0..3 {
        frame(&mut w, &mut v, Vec::new());
        assert!(w.text.contains("in the old frame"), "{}", w.text);
    }
    w.size = [420, 300];
    frame(&mut w, &mut v, Vec::new());
    assert!(!w.text.contains("in the old frame"), "{}", w.text);
    assert_no_gpu_errors(&v);

    // The target and a model fail in the same frame.
    let model = |v: &TracksView, k: usize| {
        let s = v.screen.picture.shown.as_ref().expect("complete");
        Rc::clone(s.models[k].as_ref().expect("loaded"))
    };
    let m = model(&v, 0);
    m.gpu
        .as_ref()
        .expect("uploaded")
        .work()
        .fail("no memory".into());
    drop(m);
    gpu.renderer.borrow_mut().simulate(false, true);
    w.size = [440, 300];
    frame(&mut w, &mut v, Vec::new());
    gpu.renderer.borrow_mut().simulate(false, false);
    assert!(w.text.contains(NO_ROOM), "{}", w.text);
    let m = model(&v, 0);
    assert!(m.failed && m.gpu.is_none() && !model(&v, 1).failed);
    assert!(m.problems.iter().any(|p| p.contains("no memory")));
}

/// On the web a model's error may arrive when the next track already uses it.
#[test]
fn a_late_error_follows_the_model() {
    let Some(shared) = gpu("a_late_error_follows_the_model") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400, 300]);
    let mut v = view(&w);
    v.screen.start(stage(&[A, B], 10, TimeOfDay::Day), false);
    settle(&mut w, &mut v);
    let old: Vec<_> = {
        let models = &v.screen.picture.shown.as_ref().expect("complete").models;
        models.iter().flatten().map(Rc::downgrade).collect()
    };
    // The next track, in the same colours, takes over both models.
    v.screen.start(stage(&[B, A], 10, TimeOfDay::Day), false);
    settle(&mut w, &mut v);
    let both = picture(&v);
    let first = old[0].upgrade().expect("taken over");
    first
        .gpu
        .as_ref()
        .expect("uploaded")
        .work()
        .fail("no memory".into());
    drop(first);
    settle(&mut w, &mut v);
    let s = v.screen.picture.shown.as_ref().expect("complete");
    let failed: Vec<bool> = s.models.iter().flatten().map(|m| m.failed).collect();
    assert_eq!(failed, [false, true], "it is left out, the other one stays");
    assert_ne!(picture(&v).rgba, both.rgba);
    assert_no_gpu_errors(&v);

    // Nor is it handed on.
    v.screen.start(stage(&[A, B], 10, TimeOfDay::Day), false);
    let have = &v.screen.picture.loading.as_ref().expect("loading").models;
    assert_eq!([have[0].is_some(), have[1].is_some()], [false, true]);
    settle(&mut w, &mut v);
    let failed = v.screen.picture.shown.as_ref().map(Stage::failed);
    assert_eq!(failed, Some(0), "tried again");
}

/// Lines whose upload failed late are switched off, not drawn with a broken buffer in every frame.
#[test]
fn late_line_errors_switch_the_lines_off() {
    let Some(shared) = gpu("late_line_errors_switch_the_lines_off") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400, 300]);
    let mut v = view(&w);
    v.screen.start(stage(&[A], 10, TimeOfDay::Day), false);
    settle(&mut w, &mut v);
    let slot = super::GRID;
    let g = v.screen.gpu.as_ref().expect("a GPU");
    let mut r = g.shared.renderer.borrow_mut();
    let lines = r
        .upload_overlay(&tmds_render::LineOverlay::new())
        .expect("uploads");
    drop(r);
    lines.work().fail("late".into());
    v.screen.picture.overlays[slot] = Some(lines);
    v.show[slot] = true;
    frame(&mut w, &mut v, Vec::new());
    assert!(!v.show[slot] && v.screen.picture.overlays[slot].is_none());
    assert!(
        w.text.contains("These lines cannot be shown: late"),
        "{}",
        w.text
    );
}

/// A view that is not shown keeps no picture, and has the same one again when it is.
#[test]
fn a_hidden_view_frees_its_picture() {
    let Some(shared) = gpu("tracks: a_hidden_view_frees_its_picture") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [400, 300]);
    let mut v = view(&w);
    v.screen.start(stage(&[A, B], 10, TimeOfDay::Day), false);
    settle(&mut w, &mut v);
    let before = picture(&v);
    for _ in 0..3 {
        v.hide();
        w.frame(Vec::new(), |_| {});
        let g = v.screen.gpu.as_ref().expect("a GPU");
        assert!(g.target.is_none() && g.texture.is_none());
    }
    settle(&mut w, &mut v);
    assert!(picture(&v).rgba == before.rgba);
    assert_no_gpu_errors(&v);
}

fn key(key: egui::Key, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn wheel(delta: egui::Vec2, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers,
    }
}

/// Keyboard, wheel and pinch, without a GPU.
#[test]
fn input_moves_the_cameras() {
    let mut w = Window::new(None, [400, 300]);
    let mut v = view(&w);
    let over = || egui::Event::PointerMoved(egui::pos2(200.0, 150.0));
    frame(&mut w, &mut v, vec![over()]);
    frame(&mut w, &mut v, Vec::new());

    // A pinch by two halves the distance.
    let before = v.orbit.distance;
    frame(&mut w, &mut v, vec![egui::Event::Zoom(2.0)]);
    let ratio = before / v.orbit.distance;
    assert!((ratio - 2.0).abs() < 0.01, "{ratio}");

    // After a click the arrow keys turn the overview, and + brings it closer.
    let button = |pressed| egui::Event::PointerButton {
        pos: egui::pos2(200.0, 150.0),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut w, &mut v, vec![button(true)]);
    frame(&mut w, &mut v, vec![button(false)]);
    let before = v.orbit;
    for k in [egui::Key::ArrowRight, egui::Key::ArrowUp, egui::Key::Plus] {
        frame(&mut w, &mut v, vec![key(k, true)]);
        frame(&mut w, &mut v, vec![key(k, false)]);
    }
    let o = v.orbit;
    assert!(o.yaw < before.yaw && o.pitch > before.pitch && o.distance < before.distance);
    assert!(!v.orbit_untouched);

    // The arrow keys fly as soon as flying begins, and don't move egui's focus away.
    v.fly = Fly::from_camera(&v.orbit.camera(), 60.0);
    v.set_mode(Mode::Fly);
    frame(&mut w, &mut v, Vec::new());
    for k in [
        egui::Key::ArrowUp,
        egui::Key::ArrowLeft,
        egui::Key::ArrowDown,
        egui::Key::W,
    ] {
        frame(&mut w, &mut v, Vec::new());
        let before = v.fly.pos;
        for _ in 0..2 {
            frame(&mut w, &mut v, vec![key(k, true)]);
        }
        frame(&mut w, &mut v, vec![key(k, false)]);
        assert_ne!(v.fly.pos, before, "{k:?}");
    }

    // With Shift held egui turns the wheel sideways; it still sets the speed.
    let before = v.fly.speed;
    let shift = egui::Modifiers::SHIFT;
    let turn = wheel(egui::vec2(0.0, 60.0), shift);
    frame(
        &mut w,
        &mut v,
        vec![egui::Event::ModifiersChanged(shift), turn],
    );
    for _ in 0..10 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert!(v.fly.speed > before * 1.1, "{before} {}", v.fly.speed);
}
