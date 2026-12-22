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
use crate::model_view::synth;
use crate::test_gpu::gpu;
use crate::test_ui::{Files, Window};

/// Reads back the picture the view itself drew last.
pub fn picture(v: &TracksView) -> RgbaImage {
    let g = v.gpu.as_ref().expect("a GPU");
    let target = g.target.as_ref().expect("a target");
    pollster::block_on(g.shared.renderer.borrow().read_rgba(target)).expect("readback")
}

/// No GPU error reached the view or the device's handler.
pub fn assert_no_gpu_errors(v: &TracksView) {
    let shown: Vec<&String> = v.errors.messages().collect();
    assert!(shown.is_empty(), "{shown:?}");
    let g = v.gpu.as_ref().expect("a GPU");
    assert_eq!(g.shared.health.take_errors(), (Vec::new(), 0));
}

fn model(path: &str) -> Spec {
    Spec {
        path: path.into(),
        usage: Use::Model,
    }
}

/// A square of 40 units for each spec, side by side.
fn stage(specs: &[&str], fog: u8, tod: TimeOfDay) -> Stage {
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
    let square = |materials| {
        let mut s = synth::Spec::new(materials).with_tex0();
        for m in &mut s.mats {
            // Both sides are drawn.
            m.poly_attr |= 0x40;
        }
        s.build()
    };
    let files = Files::new(vec![
        ("vfs/graphics/test/a.nsbmd", square(1)),
        ("vfs/graphics/test/b.nsbmd", square(2)),
        ("vfs/graphics/test/broken.nsbmd", b"BMD0".to_vec()),
    ]);
    let mut v = TracksView::with_source(
        None,
        Rc::new(files),
        w.render_state.as_ref().map(GpuView::new),
    );
    v.orbit = Orbit::fitted(Some(([0.0; 3], [90.0, 40.0, 10.0])));
    v
}

const A: &str = "graphics/test/a.nsbmd";
const B: &str = "graphics/test/b.nsbmd";
const BROKEN: &str = "graphics/test/broken.nsbmd";

/// One frame of the view's 3D part, as `ui` runs it.
fn frame(w: &mut Window, v: &mut TracksView, events: Vec<egui::Event>) -> Duration {
    w.frame(events, |ui| {
        v.step_loading(super::LOAD_BUDGET);
        v.viewport(ui);
    })
}

fn settle(w: &mut Window, v: &mut TracksView) {
    let mut frames = 0;
    while v.loading.is_some() || frames < 3 {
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
    v.loading = Some(stage(&[A, BROKEN], 10, TimeOfDay::Day));
    settle(&mut w, &mut v);
    let s = v.shown.as_ref().expect("complete");
    assert_eq!(s.failed(), 1, "the broken model, and only it");
    assert!(s.models[0].as_ref().is_some_and(|m| m.gpu.is_some()));
    let day = picture(&v);
    assert!(!day.is_uniform(), "the square is in the picture");
    assert_no_gpu_errors(&v);

    // Nothing more to do: nothing is drawn again, and egui is not asked for another frame.
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX, "idle");
    assert!(!v.render_needed);

    // Another scene loads beside the shown one, which stays until the new one is complete.
    v.loading = Some(stage(&[B, A], 25, TimeOfDay::Set));
    frame(&mut w, &mut v, Vec::new());
    settle(&mut w, &mut v);
    assert_eq!(
        v.shown.as_ref().map(|s| (s.time_of_day, s.failed())),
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
    v.loading = Some(stage(&[A], 10, TimeOfDay::Day));
    settle(&mut w, &mut v);
    v.gpu
        .as_ref()
        .expect("a GPU")
        .shared
        .health
        .mark_lost("test");
    v.loading = Some(stage(&[B], 25, TimeOfDay::Set));
    for _ in 0..3 {
        frame(&mut w, &mut v, Vec::new());
    }
    let l = v.loading.as_ref().expect("still waiting");
    assert_eq!(l.next, 0);
    assert!(l.models[0].is_none());
    assert_eq!(
        frame(&mut w, &mut v, Vec::new()),
        Duration::MAX,
        "a lost device is not polled in a loop"
    );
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
