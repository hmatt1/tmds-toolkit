//! The Cars view without a ROM: its real UI, loading, drawing and input code on made-up cars, painted through egui on the
//! shared test device (GPU tests are skipped loudly without an adapter; with `TMDS_REQUIRE_GPU=1` a missing adapter
//! fails). `rom_tests` runs it over the real cars.

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use eframe::egui;
use tmds_core::cars::{Look, SKINS, WheelId};
use tmds_core::pieces::Environment;
use tmds_render::RgbaImage;
use tmds_render::presets::RaceConfig;

use super::draw::{self, CarDraw};
use super::figures::tests::made_up_library;
use super::{CarsView, Data, DataState, GpuView, LOOKS, SHEET, SourceView, cell_of};
use crate::model_view::synth;
use crate::test_gpu::gpu;
use crate::test_ui::{Files, Window};

fn read(g: &GpuView) -> RgbaImage {
    let target = g.target.as_ref().expect("a target");
    pollster::block_on(g.shared.renderer.borrow().read_rgba(target)).expect("readback")
}

/// The picture the view itself drew last.
pub(super) fn picture(v: &CarsView) -> RgbaImage {
    read(v.gpu.as_ref().expect("a GPU"))
}

/// The list's small pictures as the view drew them, by skin.
pub(super) fn small_pictures(v: &CarsView) -> Vec<Vec<[u8; 4]>> {
    let sheet = read(v.sheet.as_ref().expect("a GPU"));
    let [w, h] = [
        sheet.width / SHEET[0] as u32,
        sheet.height / SHEET[1] as u32,
    ];
    (0..SKINS)
        .map(|s| {
            let [x, y] = cell_of(s).map(|v| v as u32);
            let pixels = (0..h).flat_map(|j| (0..w).map(move |i| (x * w + i, y * h + j)));
            pixels
                .map(|(i, j)| sheet.pixel(i, j).expect("inside"))
                .collect()
        })
        .collect()
}

/// No GPU error reached the view or the device's handler, and nothing is missing.
pub(super) fn assert_all_well(v: &CarsView) {
    assert_eq!((&v.render_error, &v.sheet_error), (&None, &None));
    for g in v.gpu.iter().chain(&v.sheet) {
        assert_eq!(g.errors(), Vec::<String>::new());
        assert_eq!(g.shared.health.take_errors(), (Vec::new(), 0));
    }
    for (k, m) in &v.models {
        assert_eq!(
            m.problems().collect::<Vec<_>>(),
            Vec::<&str>::new(),
            "{k:?}"
        );
    }
    for (k, p) in &v.paints {
        assert_eq!(p.error, None, "{k:?}");
    }
}

pub(super) fn frame(w: &mut Window, v: &mut CarsView, events: Vec<egui::Event>) -> Duration {
    w.frame(events, |ui| v.ui(ui))
}

/// Runs the whole UI until the list has all its pictures.
pub(super) fn settle(w: &mut Window, v: &mut CarsView) {
    for i in 0.. {
        frame(w, v, Vec::new());
        let done = v.sheet.is_none() || v.sheet_for.is_some_and(|s| s.1 == u16::MAX);
        if done && i > 2 {
            break;
        }
        assert!(i < 200, "never finishes loading");
    }
}

/// A square with the paint `skin`, and one with another texture.
fn body(skin: u8) -> Vec<u8> {
    model(skin, 2)
}

/// `materials`: 3 adds a brake lamp.
fn model(skin: u8, materials: usize) -> Vec<u8> {
    let mut s = synth::Spec::new(materials).with_tex0();
    s.mats[0].name = "matt".into();
    if let Some(m) = s.mats.get_mut(2) {
        m.name = "blight".into();
    }
    for m in &mut s.mats {
        // Both sides are drawn.
        m.poly_attr |= 0x40;
    }
    let tex0 = s.tex0.as_mut().expect("just made");
    for c in tex0.pal[..32].as_chunks_mut::<2>().0 {
        *c = (u16::from(skin) * 0x0842 + 0x1F).to_le_bytes();
    }
    s.build()
}

/// The view on made-up cars, all of whose files exist.
fn view(w: &Window) -> CarsView {
    let files = files(&Environment::ALL);
    let files = files.iter().map(|(p, b)| (p.as_str(), b.clone())).collect();
    let mut v = CarsView::with_source(None, Rc::new(Files::new(files)), w.render_state.as_ref());
    let data = Data::new(made_up_library(), Ok([RaceConfig::default(); 3]));
    v.state = DataState::Ready(Box::new(data));
    v
}

/// All files of made-up cars.
pub fn files(cars: &[Environment]) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    for car in cars {
        let dir = format!("vfs/graphics/cars/{}", car.name().to_lowercase());
        for skin in 0..SKINS {
            files.push((format!("{dir}/{skin}/lod1.nsbmd"), model(skin, 3)));
            files.push((format!("{dir}/{skin}/lod0.nsbmd"), body(skin)));
        }
        for name in ["0/lod0shop", "0/lod3", "lwheel", "rwheel", "shadow"] {
            files.push((format!("{dir}/{name}.nsbmd"), body(0)));
        }
        for w in WheelId::ALL {
            let name = w.short_name();
            files.push((format!("{dir}/0/{name}.nsbmd"), body(0)));
        }
    }
    files
}

#[test]
fn made_up_cars_draw_through_the_views_own_path() {
    let Some(shared) = gpu("made_up_cars_draw_through_the_views_own_path") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    assert_all_well(&v);
    for said in [
        "Stadium car, Skin 1",
        "You have this skin from the start.",
        "Skin 6\nfree\nSkin 7\n1234 coppers",
        "Top speed",
        "Your own car",
    ] {
        assert!(w.text.contains(said), "{said}: {}", w.text);
    }
    let small = small_pictures(&v);
    assert_eq!(small.iter().collect::<HashSet<_>>().len(), 16);
    // Transparent around the car.
    assert!(small.iter().all(|p| p[0] == [0; 4]));

    // It turns slowly, by itself.
    let before = picture(&v);
    let yaw = v.orbit.yaw;
    assert!(frame(&mut w, &mut v, Vec::new()) < Duration::from_millis(20));
    assert!(
        (v.orbit.yaw - yaw - 0.01).abs() < 1e-3,
        "{}",
        v.orbit.yaw - yaw
    );
    for _ in 0..30 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert_ne!(picture(&v).rgba, before.rgba);

    // Otherwise nothing is drawn again, and egui is not asked for another frame.
    v.turning = false;
    for _ in 0..30 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX, "idle");
    assert!(!v.render_needed);

    // Another skin is shown in the frame it is chosen in, on the same uploaded models.
    let still = picture(&v);
    let models = v.models.len();
    v.choose_skin(9);
    frame(&mut w, &mut v, Vec::new());
    assert_ne!(picture(&v).rgba, still.rgba);
    assert_eq!(v.models.len(), models);
    assert!(w.text.contains("Stadium car, Skin 10") && w.text.contains("Costs 1234 coppers"));

    // Every look, light and car.
    let mut seen = HashSet::new();
    for car in Environment::ALL {
        v.choose_car(car);
        for look in LOOKS {
            v.choose_look(look);
            frame(&mut w, &mut v, Vec::new());
            assert!(!picture(&v).is_uniform(), "{car:?} {look:?}");
            seen.insert(super::look_text(look, car, false));
            assert!(
                w.text.contains(&super::look_text(look, car, false)),
                "{}",
                w.text
            );
            settle(&mut w, &mut v);
            assert_all_well(&v);
        }
        assert!(v.models.iter().all(|(k, _)| k.car == car), "freed");
    }
    assert_eq!(seen.len(), 5, "the shop's text differs for Stadium");
    // The looks of a race have its light, the game's car screens their own; either can be changed.
    assert!(
        v.models
            .iter()
            .all(|(k, _)| k.race_light == super::is_race(k.look))
    );
    assert_eq!(v.look, Look::SkinSelect);
    let own = picture(&v);
    v.race_light[0] = true;
    v.changed();
    settle(&mut w, &mut v);
    assert_ne!(picture(&v).rgba, own.rgba);
    assert!(v.key().race_light && v.model(v.key()).is_some());
    assert!(!v.scene(1.0).fog.enabled, "no haze, however far out");

    // The shop never shows the free skins, and says so.
    v.choose_look(Look::Shop);
    let never = "The game never shows this skin in its shop";
    for (skin, free) in [(5, true), (6, false)] {
        v.choose_skin(skin);
        frame(&mut w, &mut v, Vec::new());
        assert_eq!(w.text.contains(never), free, "{skin}: {}", w.text);
    }
    assert_all_well(&v);

    // `--select`.
    v.select("desert/3").expect("selects");
    settle(&mut w, &mut v);
    assert_eq!(
        (v.car, v.skin, v.look),
        (Environment::Desert, 2, Look::RaceNear)
    );
    assert!(v.select("desert/17").is_err());
}

/// Turning costs drawing, but nothing is made or uploaded for it; nor for a skin that has been loaded, or a car's parts.
#[test]
fn turning_uploads_nothing() {
    let Some(shared) = gpu("turning_uploads_nothing") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    let made = || {
        let r = gpu.renderer.borrow();
        (r.uploads_made(), r.targets_made())
    };
    let before = made();
    v.play.rolling = true;
    let first = picture(&v);
    for i in 0..60 {
        v.play.steer = (i % 3 - 1) as f32;
        v.skin = i as u8 % SKINS;
        frame(&mut w, &mut v, Vec::new());
    }
    assert_ne!(picture(&v).rgba, first.rgba);
    assert_eq!(made(), before);
    // Another car: each of its files once and its 16 paints, however many looks and frames show them.
    v.choose_car(Environment::Rally);
    settle(&mut w, &mut v);
    let files = v.model(v.key()).expect("loaded").files();
    assert_eq!(made(), (before.0 + files + 16, before.1));
    assert_all_well(&v);
}

/// What cannot be allocated is left out and said, also when that is known only later, as on the web.
#[test]
fn late_errors_are_said_and_the_rest_stays() {
    let Some(shared) = gpu("cars: late_errors_are_said_and_the_rest_stays") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    v.turning = false;
    settle(&mut w, &mut v);
    let whole = picture(&v);
    let paint = v.paint(Look::RaceNear, 0).expect("loaded");
    paint
        .image
        .as_ref()
        .expect("uploaded")
        .work()
        .fail("no memory".into());
    frame(&mut w, &mut v, Vec::new());
    frame(&mut w, &mut v, Vec::new());
    let said = "This skin's picture could not be shown.";
    assert!(w.text.contains(said), "{}", w.text);
    let grey = picture(&v);
    assert!(grey.rgba != whole.rgba && !grey.is_uniform());
    assert!(v.paints[&(Look::RaceNear, 0)].image.is_none());
    // Another skin is not affected, and the first one is tried again after another car.
    v.choose_skin(1);
    frame(&mut w, &mut v, Vec::new());
    assert!(!w.text.contains(said));
    v.choose_car(Environment::Rally);
    v.choose_car(Environment::Stadium);
    v.choose_skin(0);
    settle(&mut w, &mut v);
    assert_all_well(&v);

    v.models[0].1.fail_first("no memory");
    for _ in 0..2 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert!(w.text.contains("Parts of this car could not be shown."));
    assert_ne!(picture(&v).rgba, whole.rgba);
}

/// The list's small pictures say it when they are missing, and come back.
#[test]
fn small_pictures_do_not_stay_blank_in_silence() {
    let Some(shared) = gpu("small_pictures_do_not_stay_blank_in_silence") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    v.turning = false;
    settle(&mut w, &mut v);
    let all = small_pictures(&v);
    let said = "Not all small pictures can be shown.";
    assert!(!w.text.contains(said));
    let fail_frame = |v: &CarsView| {
        let target = v.sheet.as_ref().and_then(|g| g.target.as_ref());
        target.expect("a target").frame().fail("late".into());
    };
    let calm = |w: &mut Window, v: &mut CarsView| {
        for _ in 0..40 {
            frame(w, v, Vec::new());
        }
        assert_eq!(frame(w, v, Vec::new()), Duration::MAX, "keeps trying");
    };

    // The frame failed late: it is drawn once more. If that fails, too, the list says so.
    fail_frame(&v);
    frame(&mut w, &mut v, Vec::new());
    assert!(!w.text.contains(said), "{}", w.text);
    assert_all_well(&v);
    fail_frame(&v);
    calm(&mut w, &mut v);
    assert!(w.text.contains(said), "{}", w.text);
    // Until something else is chosen.
    v.choose_skin(3);
    calm(&mut w, &mut v);
    assert!(!w.text.contains(said), "{}", w.text);

    // One paint failed late: the others stay.
    let paint = &v.paints[&(Look::RaceNear, 9)];
    paint
        .image
        .as_ref()
        .expect("uploaded")
        .work()
        .fail("no memory".into());
    calm(&mut w, &mut v);
    assert!(w.text.contains(said), "{}", w.text);
    let less = small_pictures(&v);
    let blank: Vec<usize> = (0..16)
        .filter(|&s| less[s].iter().all(|p| *p == [0; 4]))
        .collect();
    assert_eq!(blank, [9]);
    assert!((0..16).all(|s| s == 9 || less[s] == all[s]));

    // A model failed late: what is left is drawn again.
    v.models[0].1.fail_first("no memory");
    calm(&mut w, &mut v);
    assert!(w.text.contains(said));
    assert_ne!(small_pictures(&v), less);

    // There is no room for the parts of 16 cars, which is known late. A renderer that has never drawn so many stands for a
    // new one.
    v.choose_car(Environment::Desert);
    settle(&mut w, &mut v);
    calm(&mut w, &mut v);
    assert!(!w.text.contains(said), "{}", w.text);
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    let new = tmds_render::Renderer::new(&shared.device, &shared.queue);
    let _old = gpu.renderer.replace(new);
    // Targets belong to the renderer that made them.
    for g in v.gpu.iter_mut().chain(&mut v.sheet) {
        let t = g.target.as_ref().expect("a target");
        let size = [t.width(), t.height()];
        g.release();
        assert!(g.prepare(size, &w.ctx));
    }
    v.render_needed = true;
    gpu.renderer.borrow_mut().simulate(true, true);
    v.sheet_for = None;
    calm(&mut w, &mut v);
    assert!(w.text.contains(said), "{}", w.text);
    // The car itself has few enough parts.
    v.turning = true;
    for _ in 0..5 {
        frame(&mut w, &mut v, Vec::new());
    }
    v.turning = false;
    assert_eq!(v.render_error, None);
    assert_eq!(
        v.gpu.as_ref().expect("a GPU").errors(),
        Vec::<String>::new()
    );
    // With room again, and something else chosen, all is well.
    gpu.renderer.borrow_mut().simulate(false, false);
    v.choose_skin(5);
    calm(&mut w, &mut v);
    assert!(!w.text.contains(said), "{}", w.text);
    assert_eq!(small_pictures(&v).iter().collect::<HashSet<_>>().len(), 16);
    assert_all_well(&v);
}

/// Without the floor the car is still drawn, without a shadow, and the view says why.
#[test]
fn a_floor_that_does_not_fit_is_left_out() {
    let Some(shared) = gpu("a_floor_that_does_not_fit_is_left_out") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    v.turning = false;
    settle(&mut w, &mut v);
    let whole = picture(&v);
    v.floor
        .as_ref()
        .expect("a floor")
        .work()
        .fail("no memory".into());
    let said = "The ground cannot be shown: no memory";
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    let made = gpu.renderer.borrow().uploads_made();
    for _ in 0..3 {
        frame(&mut w, &mut v, Vec::new());
        assert!(w.text.contains(said), "{}", w.text);
    }
    assert_eq!(
        gpu.renderer.borrow().uploads_made(),
        made,
        "not again and again"
    );
    let bare = picture(&v);
    assert!(!bare.is_uniform() && bare.rgba != whole.rgba);
    v.ground = false;
    v.render_needed = true;
    frame(&mut w, &mut v, Vec::new());
    assert!(!w.text.contains(said) && picture(&v).rgba == bare.rgba);
    // Tried again with the next choice.
    v.ground = true;
    v.choose_skin(0);
    frame(&mut w, &mut v, Vec::new());
    assert!(!w.text.contains(said) && picture(&v).rgba == whole.rgba);
    assert_all_well(&v);
}

/// A view that is not shown keeps no pictures, and has the same ones again when it is.
#[test]
fn a_hidden_view_frees_its_pictures() {
    let Some(shared) = gpu("cars: a_hidden_view_frees_its_pictures") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    v.turning = false;
    settle(&mut w, &mut v);
    let before = (picture(&v).rgba, small_pictures(&v));
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    let uploads = gpu.renderer.borrow().uploads_made();
    for _ in 0..3 {
        v.hide();
        w.frame(Vec::new(), |_| {});
        let kept = v.gpu.iter().chain(&v.sheet);
        assert!(
            kept.into_iter()
                .all(|g| g.target.is_none() && g.texture.is_none())
        );
    }
    settle(&mut w, &mut v);
    assert!((picture(&v).rgba, small_pictures(&v)) == before);
    assert_eq!(
        gpu.renderer.borrow().uploads_made(),
        uploads,
        "the models stay"
    );
    assert_all_well(&v);
    // One that turns goes on turning.
    v.turning = true;
    v.hide();
    for _ in 0..3 {
        frame(&mut w, &mut v, Vec::new());
    }
    assert!(frame(&mut w, &mut v, Vec::new()) < Duration::from_millis(20));
}

/// A target that cannot be allocated, known only a frame later as on the web.
#[test]
fn a_picture_without_room_says_so_and_stays_calm() {
    let Some(shared) = gpu("cars: a_picture_without_room_says_so_and_stays_calm") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    // As it opens, turning: without a picture that must stop.
    settle(&mut w, &mut v);
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    w.check_late_target_failure(&gpu, |ui| v.ui(ui));
    let yaw = v.orbit.yaw;
    frame(&mut w, &mut v, Vec::new());
    assert_ne!(v.orbit.yaw, yaw, "it goes on with the picture");
}

#[test]
fn nothing_is_uploaded_to_a_lost_device() {
    let Some(shared) = gpu("cars: nothing_is_uploaded_to_a_lost_device") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    let health = &v.gpu.as_ref().expect("a GPU").shared.health;
    health.mark_lost("test");
    v.choose_car(Environment::Desert);
    let mut delay = Duration::ZERO;
    for _ in 0..60 {
        delay = frame(&mut w, &mut v, Vec::new());
    }
    assert!(v.models.is_empty() && v.paints.is_empty());
    assert_eq!(delay, Duration::MAX, "a picture nobody sees does not turn");
}

/// Several cars in one frame, in the game's order.
#[test]
fn several_cars_are_drawn_in_the_games_order() {
    let Some(shared) = gpu("several_cars_are_drawn_in_the_games_order") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    v.choose_look(Look::RaceFar);
    settle(&mut w, &mut v);
    let near = v.model(v.sheet_key()).expect("loaded");
    let far = v.model(v.key()).expect("loaded");
    let parts = v.parts();
    let car = |model, shadow| CarDraw {
        model,
        paint: None,
        parts: &parts,
        materials: None,
        shadow,
        tint: [0; 4],
        glass: None,
    };
    let order = |cars: &[CarDraw<'_, '_>]| -> Vec<(u8, bool)> {
        let draws = draw::draws(cars.iter().copied());
        draws.iter().map(|(o, i)| (*o, i.shadow)).collect()
    };
    // The driver's car: body, left wheels, shadow, right wheels, hubs. Then the bodies of the others, then their shadows.
    let all = order(&[car(far, true), car(near, true), car(far, true)]);
    let expected = [
        (14, false),
        (16, false),
        (16, false),
        (16, true),
        (18, false),
        (18, false),
        (19, false),
        (19, false),
        (20, false),
        (20, false),
        (21, false),
        (21, false),
        (24, true),
        (24, true),
    ];
    assert_eq!(all, expected);
    assert_eq!(order(&[car(far, false)]), [(21, false)]);

    // Two cars of one model, one with lamps of its own.
    let lamps = tmds_render::presets::Lamps {
        lamp0: 16,
        ..Default::default()
    };
    let own = near.materials_with(&lamps);
    let braking = CarDraw {
        materials: Some(&own),
        ..car(near, false)
    };
    let alphas = |c: CarDraw<'_, '_>| -> Vec<u8> {
        let draws = draw::draws([c]);
        let materials = draws
            .iter()
            .flat_map(|(_, i)| i.materials.unwrap_or_default());
        materials
            .filter(|m| m.name == "blight")
            .map(|m| m.alpha)
            .collect()
    };
    assert_eq!(alphas(braking), [16]);
    assert_eq!(alphas(car(near, false)), [0u8; 0], "the model's own");
    let rest = near.materials().find(|m| m.name == "blight");
    assert_eq!(rest.map(|m| m.alpha), Some(0));
    // Another model's materials are not used.
    let wrong = CarDraw {
        model: far,
        ..braking
    };
    assert_eq!(alphas(wrong), [0u8; 0]);
}

/// Without a GPU the view still says all it knows.
#[test]
fn it_works_without_a_graphics_device() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view(&w);
    for look in LOOKS {
        v.choose_look(look);
        frame(&mut w, &mut v, Vec::new());
        assert!(w.text.contains("No graphics device"), "{}", w.text);
        assert!(w.text.contains("Skin 16"));
    }
    // Every collapsed section runs, too.
    w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
    for look in LOOKS {
        v.choose_look(look);
        frame(&mut w, &mut v, Vec::new());
    }
    // A narrow window leaves the room to the picture.
    let mut w = Window::new(None, [400, 700]);
    let mut v = view(&w);
    frame(&mut w, &mut v, Vec::new());
    assert!(!w.text.contains("Skin 16"));
}

#[test]
fn a_drag_stops_the_turning() {
    let mut w = Window::new(None, [400, 700]);
    let mut v = view(&w);
    let at = |y| egui::pos2(200.0, y);
    let button = |y, pressed| egui::Event::PointerButton {
        pos: at(y),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut w, &mut v, vec![egui::Event::PointerMoved(at(400.0))]);
    frame(&mut w, &mut v, vec![egui::Event::Zoom(2.0)]);
    assert!(v.turning, "zooming does not");
    let pitch = v.orbit.pitch;
    frame(&mut w, &mut v, vec![button(400.0, true)]);
    frame(&mut w, &mut v, vec![egui::Event::PointerMoved(at(450.0))]);
    frame(&mut w, &mut v, vec![button(450.0, false)]);
    assert!(!v.turning);
    assert!(v.orbit.pitch > pitch);
    let yaw = v.orbit.yaw;
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(v.orbit.yaw, yaw);

    // The click gave it the keyboard. + does not stop the turning, an arrow key does.
    v.turning = true;
    let key = |key, pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    for (k, turning) in [
        (egui::Key::Plus, true),
        (egui::Key::Minus, true),
        (egui::Key::ArrowLeft, false),
    ] {
        let before = v.orbit;
        let delay = frame(&mut w, &mut v, vec![key(k, true)]);
        assert!(delay < Duration::from_millis(20), "{k:?} is held");
        frame(&mut w, &mut v, Vec::new());
        frame(&mut w, &mut v, vec![key(k, false)]);
        assert_ne!(v.orbit, before, "{k:?}");
        assert_eq!(v.turning, turning, "{k:?}");
    }
    let still = v.orbit;
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(v.orbit, still);
    // Without the keyboard they do nothing.
    w.ctx.memory_mut(|m| m.stop_text_input());
    if let Some(id) = w.ctx.memory(|m| m.focused()) {
        w.ctx.memory_mut(|m| m.surrender_focus(id));
    }
    frame(&mut w, &mut v, vec![key(egui::Key::Minus, true)]);
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(v.orbit, still);
}

/// Steering, springs and wheels move the parts they should.
#[test]
fn the_parts_move() {
    let w = Window::new(None, [400, 300]);
    let mut v = view(&w);
    let rest = v.parts();
    v.play.steer = 1.0;
    let left = v.parts();
    let forward = |p: &tmds_core::cars::CarParts, w: WheelId| p.wheels[w.index()].hub.m[2];
    // +x is the car's left.
    assert!(forward(&left, WheelId::FrontLeft)[0] > 1000);
    assert_eq!(
        forward(&left, WheelId::RearLeft),
        forward(&rest, WheelId::RearLeft)
    );
    v.play = super::Play {
        press: 1.0,
        ..Default::default()
    };
    let down = v.parts();
    assert!(down.body.m[3][1] < rest.body.m[3][1] - 100);
    for i in 0..4 {
        let (a, b) = (rest.wheels[i].centre[1], down.wheels[i].centre[1]);
        assert!((a - b).abs() <= 1, "the tyres stay on the ground: {a} {b}");
    }
    // Other looks have no moving parts.
    v.look = Look::RaceFar;
    assert_eq!(v.parts().body, rest.body);
}

/// On a phone the buttons of the panels stay within reach.
#[test]
fn side_panels_open_and_close_in_a_small_window() {
    let mut w = Window::new(None, [390, 700]);
    let mut v = view(&w);
    let texts = ["Skin 2", "is the one you drive on", "Show the car"];
    w.check_side_panels(&mut v, |v, p| v.panels = Some(p), texts);
    // Choosing a skin in the list that covers the picture shows it.
    w.size = [390, 700];
    v.panels = None;
    for _ in 0..2 {
        w.frame(Vec::new(), |ui| v.ui(ui));
    }
    // The second time it is the one that is shown already; the third time it is, on another car.
    for car in [None, None, Some("Desert")] {
        w.click("List", |ui| v.ui(ui));
        if let Some(car) = car {
            w.click(car, |ui| v.ui(ui));
            w.frame(Vec::new(), |ui| v.ui(ui));
            assert!(w.find("Show the car").is_none(), "still the list");
        }
        w.click("Skin 2", |ui| v.ui(ui));
        w.frame(Vec::new(), |ui| v.ui(ui));
        assert_eq!(v.skin, 1);
        assert!(w.find("Show the car").is_some(), "{car:?}: {}", w.text);
    }
    assert_eq!(v.car, Environment::Desert);
}
