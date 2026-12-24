//! Cars view tests against the user's own ROM (ignored by default; they fail, never pass, without `TMDS_ROM`):
//! - every skin's own files are the same car as skin 0's but for the paint, which is what the view relies on;
//! - the real UI on the GPU over all 48 skins in every look: every picture differs, nothing is missing, the only
//!   textures not found are the shop's; an idle view asks for no frames;
//! - the shadow darkens the ground as the DS does and never the car, and the tyres stand on the ground;
//! - the figures, pinned by the hash of their texts;
//! - review renders as PNG files into `TMDS_RENDER_DIR` (outside the repository; `review-renders` feature only).
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app cars::rom_tests -- --include-ignored --nocapture`

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use tmds_core::cars::{self as core, Look, SKINS, WheelId};
use tmds_core::pieces::{Environment, model_file};
use tmds_render::{Preset, RenderModel, RgbaImage};

use super::draw;
use super::view_tests::{assert_all_well, frame, picture, settle, small_pictures};
use super::{CarsView, DataState, LOOKS, figures};
use crate::data_source::{DataSource, LoadedFile};
use crate::model_view::adapter::{AdaptCache, LampRule, adapt_with};
use crate::model_view::load_set;
use crate::rom_source::RomSource;
use crate::test_gpu::gpu;
use crate::test_ui::Window;
use crate::viewers::{SourceContext, SourceView};

fn rom_source() -> Rc<RomSource> {
    let path = match std::env::var_os("TMDS_ROM") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => panic!("TMDS_ROM is not set: this test needs the ROM; see docs/development.md"),
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    Rc::new(
        RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1))
            .map_err(|(_, r)| r)
            .expect("the supported ROM opens"),
    )
}

/// The view with its data read.
fn view(w: &Window) -> CarsView {
    let rom = rom_source();
    let source: Rc<dyn DataSource> = rom.clone();
    let mut v = CarsView::new(&SourceContext {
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
    let data = v.data().expect("read");
    assert!(data.race.is_ok() && data.setups.iter().all(|s| s.rest_error.is_none()));
    v
}

/// A model as the game loads it, from its own files.
fn convert(v: &CarsView, model: &str) -> RenderModel {
    let path = model_file(model).to_ascii_lowercase();
    let read = |p: &str| v.library.read(p);
    let bytes = read(&path).unwrap_or_else(|| panic!("{path}: missing"));
    let set = load_set(&path, &bytes, read).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(set.missing, Vec::<String>::new(), "{path}");
    let a = adapt_with(
        &set.files(),
        &Preset::CarViewer,
        LampRule::None,
        &HashMap::new(),
        &mut AdaptCache::default(),
    )
    .unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(a.errors, Vec::<String>::new(), "{path}");
    a.model
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn skins_differ_only_in_the_paint() {
    let v = view(&Window::new(None, [400, 300]));
    let read = |p: &str| v.library.read(p);
    let mut compared = 0;
    let mut paints = HashSet::new();
    for car in Environment::ALL {
        // The files a skin has, each with the look whose paint it wears.
        let files = |skin| {
            let mut out: Vec<(String, Look)> = Look::ALL
                .iter()
                .map(|&l| (core::skin_model(car, skin, l).expect("a skin"), l))
                .collect();
            for w in WheelId::ALL {
                let hub = core::hub_model(car, skin, w).expect("a skin");
                out.extend(hub.map(|h| (h, Look::RaceNear)));
            }
            out
        };
        let base: Vec<RenderModel> = files(0).iter().map(|(f, _)| convert(&v, f)).collect();
        for skin in 0..SKINS {
            for ((file, look), base) in files(skin).iter().zip(&base) {
                let mut own = convert(&v, file);
                let paint = draw::read_paint(car, skin, *look, &read).expect("a paint");
                let k = base
                    .materials
                    .iter()
                    .find(|m| m.name == "matt")
                    .and_then(|m| Some(m.texture.as_ref()?.texture))
                    .unwrap_or_else(|| panic!("{file}: no paint"));
                let mut painted = base.clone();
                painted.textures[k].rgba.clone_from(&paint.rgba);
                painted.textures[k].name.clone_from(&own.textures[k].name);
                assert_eq!(
                    (paint.width, paint.height),
                    (own.textures[k].width, own.textures[k].height),
                    "{file}"
                );
                // Not by `assert_eq`: that would print megabytes.
                assert!(painted == own, "{file}: more than the paint differs");
                own.textures.clear();
                compared += 1;
                if matches!(look, Look::SkinSelect | Look::RaceNear) {
                    paints.insert((paint.width, paint.rgba));
                }
            }
        }
    }
    println!(
        "{compared} files of 48 skins compared, {} different paints",
        paints.len()
    );
    assert_eq!((compared, paints.len()), (48 * 4 + 64, 96));
}

fn colours(img: &RgbaImage) -> usize {
    let px = img.rgba.as_chunks::<4>().0;
    px.iter().collect::<HashSet<_>>().len()
}

/// The view as the app runs it: its whole UI, loading, uploads and drawing, painted by egui on the test device.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_skin_in_every_look_on_the_gpu() {
    let Some(shared) = gpu("every_skin_in_every_look_on_the_gpu") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    v.turning = false;
    let mut pictures = 0;
    let mut missing: Vec<(String, Vec<String>)> = Vec::new();
    let mut small = HashSet::new();
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    let uploads = || gpu.renderer.borrow().uploads_made();
    let mut most = 0;
    for car in Environment::ALL {
        for look in LOOKS {
            let mut seen = HashSet::new();
            for skin in 0..SKINS {
                let what = format!("{} {} {look:?}", car.name(), skin + 1);
                v.choose_car(car);
                v.choose_skin(skin);
                v.choose_look(look);
                let before = uploads();
                frame(&mut w, &mut v, Vec::new());
                if skin > 0 {
                    // What a skin costs, apart from the small pictures that are still being loaded.
                    let small = usize::from(look == LOOKS[0]) * 16;
                    let cost = uploads() - before;
                    assert!(cost <= 1 + small, "{what}: {cost} uploads");
                    most = most.max(cost);
                }
                // Shown in the frame it was chosen in.
                assert!(
                    w.text
                        .contains(&format!("{} car, Skin {}", car.name(), skin + 1))
                );
                assert!(!w.text.contains("could not be shown"), "{what}: {}", w.text);
                let img = picture(&v);
                assert!(colours(&img) > 100, "{what}: {} colours", colours(&img));
                assert!(seen.insert(img.rgba), "{what}: looks like another skin");
                pictures += 1;
            }
            settle(&mut w, &mut v);
            assert_all_well(&v);
            let m = v.model(v.key()).expect("loaded");
            let mut names: Vec<String> = m.missing_textures().map(str::to_owned).collect();
            names.sort();
            names.dedup();
            assert_eq!(
                look == Look::Shop,
                !names.is_empty(),
                "{car:?} {look:?}: {names:?}"
            );
            if !names.is_empty() {
                missing.push((car.name().to_owned(), names));
            }
        }
        small.extend(small_pictures(&v));
        let priced = w.text.matches(" coppers\n").count();
        assert_eq!(priced, 10, "{}", w.text);
    }
    println!("{pictures} pictures; at most {most} uploads for another skin");
    println!("not found in the shop: {missing:?}");
    assert_eq!((pictures, small.len()), (192, 48));
    let of = |k: usize| missing[k].1.join(" ").to_lowercase();
    assert!(of(0).contains("cardetails"), "{missing:?}");
    assert!(
        of(1).contains("glass") && of(2).contains("glass"),
        "{missing:?}"
    );

    // Everything has been shown: once egui's own animations have ended, no frame is asked for.
    let mut idle = 0;
    for _ in 0..90 {
        let calm = frame(&mut w, &mut v, Vec::new()) == Duration::MAX;
        idle = if calm { idle + 1 } else { 0 };
    }
    assert!(
        idle >= 30 && !v.render_needed,
        "an idle view asks for frames"
    );

    // The stand can be taken away, the other options change the picture, and a narrow window shows the whole car.
    v.select("rally/5/choose").expect("selects");
    settle(&mut w, &mut v);
    let stand = picture(&v);
    v.stand = false;
    v.refit = true;
    v.changed();
    settle(&mut w, &mut v);
    let alone = picture(&v);
    assert_eq!(
        alone.pixel(2, 2),
        alone.pixel(alone.width - 3, 2),
        "nothing around it"
    );
    assert_ne!(alone.pixel(2, 2), stand.pixel(2, 2), "the room");
    v.wireframe = true;
    v.changed();
    settle(&mut w, &mut v);
    assert_ne!(picture(&v).rgba, alone.rgba);
    v.wireframe = false;
    v.race_light = [true; 2];
    v.changed();
    settle(&mut w, &mut v);
    assert_ne!(picture(&v).rgba, alone.rgba);
    v.stand = true;
    v.race_light = [false, true];
    v.ground = false;
    v.select("desert/3").expect("selects");
    for size in [[1280, 800], [788, 851], [420, 900]] {
        w.size = size;
        v.panels = None;
        settle(&mut w, &mut v);
        let img = picture(&v);
        let edge = img.pixel(0, 0);
        for (x, y) in (0..img.height)
            .flat_map(|y| [(0, y), (img.width - 1, y)])
            .chain((0..img.width).flat_map(|x| [(x, 0), (x, img.height - 1)]))
        {
            assert_eq!(img.pixel(x, y), edge, "{size:?}: the car touches the edge");
        }
        assert!(colours(&img) > 100, "{size:?}");
    }
    assert_all_well(&v);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_picture_without_room_says_so_and_stays_calm() {
    let Some(shared) = gpu("cars (ROM): a_picture_without_room_says_so_and_stays_calm") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view(&w);
    settle(&mut w, &mut v);
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    w.check_late_target_failure(&gpu, |ui| v.ui(ui));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn cars_stand_on_the_ground_and_their_shadow_falls_on_it() {
    let Some(shared) = gpu("cars_stand_on_the_ground_and_their_shadow_falls_on_it") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 700]);
    let mut v = view(&w);
    v.turning = false;
    for car in Environment::ALL {
        for look in [Look::RaceNear, Look::RaceFar] {
            let what = format!("{car:?} {look:?}");
            // The last picture was without a shadow.
            v.models.clear();
            v.choose_car(car);
            v.choose_look(look);
            v.ground = true;
            v.render_needed = true;
            settle(&mut w, &mut v);
            // The lamps at rest (cars.md §2.6): only Desert's are lit, and only the detailed car has any.
            let model = v.model(v.key()).expect("loaded");
            let mut lamps: Vec<(&str, u8)> = model
                .materials()
                .filter(|m| tmds_render::presets::is_lamp_material(&m.name))
                .map(|m| (m.name.as_str(), m.alpha))
                .collect();
            lamps.sort_unstable();
            lamps.dedup();
            let expected: &[(&str, u8)] = match (look, car) {
                (Look::RaceFar, _) => &[],
                (_, Environment::Stadium) => &[("blight", 0)],
                (_, Environment::Desert) => &[("blight", 10), ("hlight", 19), ("rlight", 0)],
                (_, Environment::Rally) => &[("blight", 0), ("rlight", 0)],
            };
            assert_eq!(lamps, expected, "{what}");
            let (lo, hi) = v.bounds().expect("a car");
            println!("{what}: from {lo:?} to {hi:?}");
            // The simple Desert model has its wheels 0.09 lower than the detailed one.
            let least = if look == Look::RaceFar { -0.1 } else { -0.03 };
            assert!(
                (least..0.03).contains(&lo[1]),
                "{what}: the tyres are at {}",
                lo[1]
            );
            assert!(hi[1] > 0.5 && hi[2] - lo[2] > 1.5, "{what}: {lo:?} {hi:?}");
            let with = picture(&v);
            assert_all_well(&v);
            // Pressed down it sinks, but neither the body nor the tyres go into the ground.
            v.play.press = 1.0;
            let pressed = v.bounds().expect("a car");
            v.play.press = 0.0;
            if look == Look::RaceNear {
                assert!(pressed.1[1] < hi[1] - 0.02, "{what}: {pressed:?}");
            }
            assert!(pressed.0[1] > lo[1] - 0.03, "{what}: {pressed:?}");

            // The same picture without the shadow's part.
            let key = v.key();
            let i = v
                .models
                .iter()
                .position(|(k, _)| *k == key)
                .expect("loaded");
            v.models[i].1.take_shadow();
            v.render_needed = true;
            frame(&mut w, &mut v, Vec::new());
            let without = picture(&v);
            v.ground = false;
            v.render_needed = true;
            frame(&mut w, &mut v, Vec::new());
            let no_floor = picture(&v);
            v.models[i].1.take_lamps();
            v.render_needed = true;
            frame(&mut w, &mut v, Vec::new());
            let no_lamps = picture(&v);
            let px = |i: &RgbaImage| i.rgba.as_chunks::<4>().0.to_vec();
            let (mut dark, mut car_pixels, mut dark_lamps) = (0, 0, 0);
            let no_floor = px(&no_floor);
            let lamps = px(&no_lamps);
            let lamps = lamps.iter().zip(&no_floor).map(|(l, n)| l != n);
            let (with, without) = (px(&with), px(&without));
            let all = with.iter().zip(&without).zip(&no_floor).zip(lamps);
            for (((a, b), n), is_lamp) in all {
                // The car's own pixels are the ones the floor does not change.
                let is_car = b == n && *n != no_floor[0];
                car_pixels += usize::from(is_car);
                // Its shadow spares the car's body, but not its lamps, which have other polygon IDs.
                assert!(a == b || !is_car || is_lamp, "{what}: a shadow on the car");
                if a != b {
                    dark += 1;
                    dark_lamps += usize::from(is_car);
                    for k in 0..3 {
                        let want = f32::from(b[k]) * 17.0 / 32.0;
                        assert!(
                            (f32::from(a[k]) - want).abs() <= 1.5,
                            "{what}: {b:?} -> {a:?}"
                        );
                    }
                }
            }
            println!(
                "{what}: {dark} pixels in shadow, {car_pixels} of the car, {dark_lamps} of lamps in shadow"
            );
            // At rest only Desert's are lit, and those of the detailed car.
            let is_lit = (look, car) == (Look::RaceNear, Environment::Desert);
            assert_eq!(dark_lamps > 0, is_lit, "{what}: {dark_lamps}");
            assert!(
                dark > 1500 && car_pixels > 10_000,
                "{what}: {dark} {car_pixels}"
            );
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_figures_are_the_games() {
    let v = view(&Window::new(None, [400, 300]));
    let all = figures::figures(&v.data().expect("read").library);
    let mut text = String::new();
    for f in &all {
        let values: Vec<&str> = f
            .values
            .iter()
            .map(|v| v.as_ref().expect("known for every car").text.as_str())
            .collect();
        println!("{}: {}", f.name, values.join(", "));
        text += &format!("{}: {}\n", f.name, values.join(", "));
    }
    assert_eq!(all.len(), 5);
    // cars.md §5.6: grip and top speed rank the cars alike, Rally, Desert, Stadium.
    for k in [0, 4] {
        let [s, d, r] = [0, 1, 2].map(|c| all[k].values[c].as_ref().map_or(0.0, |v| v.amount));
        assert!(r < d && d < s, "{}", all[k].name);
    }
    assert_eq!(
        tmds_core::rom::sha1_hex(text.as_bytes()),
        "135fea2b83b0a704b5daf3714edcc74d624438da"
    );
}

/// Writes review renders to `TMDS_RENDER_DIR`, which must be outside the repository:
/// `cargo test -p tmds-app --features review-renders -- --ignored write_car_review_renders`.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_car_review_renders() {
    use std::path::{Path, PathBuf};
    let dir = match std::env::var_os("TMDS_RENDER_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => panic!("TMDS_RENDER_DIR is not set (a directory outside the repository)"),
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("repository root")
        .canonicalize()
        .expect("repository root");
    std::fs::create_dir_all(&dir).expect("creating TMDS_RENDER_DIR");
    let dir = dir.canonicalize().expect("TMDS_RENDER_DIR");
    assert!(
        !dir.starts_with(&repo),
        "refusing to write renders inside the repository ({})",
        dir.display()
    );
    let Some(shared) = gpu("write_car_review_renders") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [960, 700]);
    let mut v = view(&w);
    v.turning = false;
    let save = |name: String, img: &RgbaImage| {
        let file = dir.join(format!("car_{name}.png"));
        std::fs::write(&file, img.to_png().expect("png")).expect("write");
        println!("{}", file.display());
    };
    v.panels = Some(super::Panels {
        list: true,
        info: false,
    });
    for car in Environment::ALL {
        let name = car.name().to_lowercase();
        for (look, skin) in LOOKS.into_iter().zip([0, 7, 9, 3]) {
            v.choose_car(car);
            v.choose_skin(skin);
            v.choose_look(look);
            settle(&mut w, &mut v);
            save(format!("{name}_{look:?}").to_lowercase(), &picture(&v));
        }
        let sheet = v.sheet.as_ref().expect("a GPU");
        let target = sheet.target.as_ref().expect("a target");
        let img = pollster::block_on(sheet.shared.renderer.borrow().read_rgba(target));
        save(format!("{name}_small"), &img.expect("readback"));
        v.stand = false;
        v.refit = true;
        v.changed();
        settle(&mut w, &mut v);
        save(format!("{name}_no_stand"), &picture(&v));
        v.stand = true;
        v.choose_look(Look::RaceNear);
        v.play.steer = 1.0;
        v.play.press = 1.0;
        settle(&mut w, &mut v);
        // From behind.
        v.orbit.yaw += 2.4;
        v.render_needed = true;
        settle(&mut w, &mut v);
        save(format!("{name}_steered_pressed"), &picture(&v));
        v.play = super::Play::default();
        v.refit = true;
    }
}
