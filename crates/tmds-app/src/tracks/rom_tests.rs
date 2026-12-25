//! Track viewer tests against the user's own ROM (ignored by default; they fail, never pass, without `TMDS_ROM`):
//! - all 123 tracks through the view model: every model converted and checked as the renderer would, every overlay
//!   validated, the scene limits measured against the ROM's real maxima;
//! - the real UI code over every track, without a GPU, in two languages;
//! - the real UI on the GPU: loading, switching track, time of day and environment, resizing, egui painting it, and
//!   the picture in the view's own target (GPU tests are skipped loudly without an adapter; with
//!   `TMDS_REQUIRE_GPU=1` a missing adapter fails);
//! - headless renders of a handful of tracks with the view's stages, cameras and scene, but uploaded and drawn by the
//!   test ([`shoot`]), to look at chosen places;
//! - review renders as PNG files into `TMDS_RENDER_DIR` (outside the repository; `review-renders` feature only).
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app tracks::rom_tests -- --include-ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use eframe::egui;
use tmds_core::pieces::Environment;
use tmds_core::strings::Language;
use tmds_core::tracks::{Medals, TimeOfDay, TrackKind, TrackSource};
use tmds_render::{Renderer, RgbaImage, limits, validate_model, validate_overlay};

use super::camera::Mode;
use super::scene::{self, Use};
use super::stage::Loaded;
use super::view_tests::{assert_no_gpu_errors, picture};
use super::{COLLISION, DataState, GRID, MARKERS, TracksView};
use crate::data_source::{DataSource, LoadedFile};
use crate::rom_source::RomSource;
use crate::test_gpu::gpu;
use crate::test_ui::Window;
use crate::viewers::{SourceContext, SourceView};

/// Every source with a track (tracks.md §6.1).
const TRACKS: usize = 123;

pub fn rom_source() -> Rc<RomSource> {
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

/// The view with its data read, without a GPU.
pub fn view() -> TracksView {
    let rom = rom_source();
    let source: Rc<dyn DataSource> = rom.clone();
    let mut v = TracksView::new(&SourceContext {
        rom,
        source,
        render_state: None,
        studio: tmds_session::Shell::default().studio(),
        films: Default::default(),
    });
    let start = std::time::Instant::now();
    v.read_data();
    eprintln!(
        "library, texts and {TRACKS} headers read in {:?}",
        start.elapsed()
    );
    if let DataState::Failed(e) = &v.state {
        panic!("{e}");
    }
    v
}

fn entries(v: &TracksView) -> Vec<TrackSource> {
    match &v.state {
        DataState::Ready(d) => d.entries.iter().map(|e| e.source).collect(),
        _ => panic!("the data is not read"),
    }
}

pub fn load_all(v: &mut TracksView) {
    while v.screen.picture.loading.is_some() {
        v.screen.load(std::time::Duration::from_secs(60));
    }
}

#[derive(Default, Debug)]
struct Max {
    instances: (usize, String),
    meshes: (usize, String),
    specs: (usize, String),
    triangles: (usize, String),
    marker_lines: (usize, String),
    grid_lines: (usize, String),
    collision_lines: (usize, String),
}

fn bump(slot: &mut (usize, String), v: usize, what: &str) {
    if v > slot.0 {
        *slot = (v, what.to_owned());
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_track_builds_and_validates() {
    let mut v = view();
    let sources = entries(&v);
    assert_eq!(sources.len(), TRACKS);
    let mut max = Max::default();
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let mut medals: BTreeMap<&str, usize> = BTreeMap::new();
    let mut environments = [0usize; 3];
    let mut curious = 0;
    let (mut slowest, mut total) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    let mut stock_blocks = 0;
    let mut reordered = 0;
    for s in &sources {
        let what = s.name();
        let start = std::time::Instant::now();
        v.open(*s);
        assert_eq!(v.open_error, None, "{what}");
        load_all(&mut v);
        let took = start.elapsed();
        total += took;
        slowest = slowest.max(took);
        let o = v.opened.as_ref().expect("opened");
        let stage = v.screen.picture.shown.as_ref().expect("complete");
        let t = &o.track;
        *kinds.entry(scene::kind_label(s.kind)).or_default() += 1;
        environments[t.table.environment.index()] += 1;
        assert_eq!(v.env, t.table.environment, "{what}: the list follows");
        assert_eq!(
            stage.time_of_day, t.table.time_of_day,
            "{what}: opens at the file's time of day"
        );

        // Every model converted, without a problem, and within the renderer's limits.
        let mut meshes = 0;
        let mut triangles = 0;
        let mut starts = 0;
        for d in &stage.plan.draws {
            let m = stage.models[d.spec].as_ref().expect("loaded");
            assert!(m.problems.is_empty(), "{what}: {:?}", m.problems);
            assert!(m.stats.triangles > 0, "{what}: an empty model");
            meshes += m.stats.meshes;
            triangles += m.stats.triangles;
            starts += usize::from(stage.plan.specs[d.spec].usage == Use::StartGate);
        }
        assert_eq!(starts, 1, "{what}: one start gate");
        let pillars: usize = t.placement.pieces.iter().map(|p| p.pillars.len()).sum();
        check_draw_order(&what, t, &stage.plan, &mut reordered);
        assert_eq!(
            stage.plan.draws.len(),
            6 + t.table.pieces.len() + pillars,
            "{what}: ground, sky, four surroundings, pieces, pillars"
        );
        bump(&mut max.instances, stage.plan.draws.len(), &what);
        bump(&mut max.meshes, meshes, &what);
        bump(&mut max.specs, stage.plan.specs.len(), &what);
        bump(&mut max.triangles, triangles, &what);
        assert!(
            stage.sky_radius > 900.0 && stage.sky_radius < 1400.0,
            "{what}"
        );
        assert!(stage.world.is_some(), "{what}");

        // Overlays and labels: the start, every checkpoint, every finish.
        bump(
            &mut max.marker_lines,
            validate_overlay(v.screen.picture.markers()).expect("markers"),
            &what,
        );
        let grid = scene::grid_overlay(t);
        let n = validate_overlay(&grid).expect("grid");
        assert!(n >= 12, "{what}: no grid cells");
        bump(&mut max.grid_lines, n, &what);
        let red = grid
            .lines
            .iter()
            .filter(|l| l.color == scene::OVERLAP_COLOR)
            .count();
        assert_eq!(red, 12 * t.placement.overlaps.len(), "{what}: overlaps");
        let col = scene::collision_overlay(t, &|p| v.library.read(p))
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        bump(
            &mut max.collision_lines,
            validate_overlay(&col).expect("collision"),
            &what,
        );
        let numbers: HashSet<&str> = o
            .labels
            .iter()
            .map(|l| l.text.as_str())
            .filter(|t| t.parse::<u32>().is_ok())
            .collect();
        assert_eq!(numbers.len(), t.placement.checkpoints.len(), "{what}");
        let has = |w: &str| o.labels.iter().filter(|l| l.text.contains(w)).count();
        assert_eq!(has("Start"), 1, "{what}: {:?}", o.labels);
        // The starter loops and puzzles included, every track ends somewhere.
        assert_eq!(has("Finish"), t.placement.finish.len(), "{what}");
        // The start camera stands behind the start point, above the ground.
        let cam = t
            .start
            .as_ref()
            .and_then(|s| s.camera.as_ref())
            .unwrap_or_else(|| panic!("{what}: no start camera"));
        assert!(cam.eye[1] > 0, "{what}");

        // The info panel's words.
        *medals
            .entry(match &t.medals {
                Medals::Race {
                    gold: Some(_),
                    silver: Some(_),
                    bronze: Some(_),
                    ..
                } => "race",
                Medals::Race { .. } => "race without ghosts",
                Medals::Platform { .. } => "platform",
                Medals::Puzzle { .. } => "puzzle",
                Medals::None => "none",
            })
            .or_default() += 1;
        // Better medals need better results, and the panel lists them from the best down.
        let ordered = match t.medals {
            Medals::Race {
                author,
                gold: Some(g),
                silver: Some(s),
                bronze: Some(b),
            } => u32::try_from(author).is_ok_and(|a| a < g && g < s && s < b),
            Medals::Platform {
                gold_retries: g,
                silver_retries: s,
                bronze_retries: b,
            } => g < s && s < b,
            Medals::Puzzle {
                gold: g,
                silver: s,
                bronze: b,
            } => g < s && s < b,
            Medals::Race { .. } => false,
            Medals::None => true,
        };
        assert!(ordered, "{what}: {:?}", t.medals);
        curious += usize::from(!scene::curiosities(t).is_empty());
        match (&o.stock, s.kind) {
            (Some(Ok(list)), TrackKind::Puzzle) => {
                assert!(!list.is_empty(), "{what}: a puzzle without blocks");
                let cat = match &v.state {
                    DataState::Ready(d) => d.library.catalog.env(t.table.environment),
                    _ => unreachable!("read above"),
                };
                for b in list {
                    assert!(cat.pieces.contains_key(&b.id), "{what}: 0x{:02x}", b.id);
                }
                // So the panel never lists a block twice.
                let ids: HashSet<u8> = list.iter().map(|b| b.id).collect();
                assert_eq!(ids.len(), list.len(), "{what}: a block in two slots");
                stock_blocks += list.len();
            }
            (Some(Err(e)), _) => panic!("{what}: {e}"),
            (None, k) => assert_ne!(k, TrackKind::Puzzle, "{what}"),
            (Some(Ok(_)), k) => panic!("{what}: stock for {k:?}"),
        }
    }
    println!("tracks by type: {kinds:?}; by environment {environments:?}; medals {medals:?}");
    println!("puzzle stock entries {stock_blocks}; tracks with something to point out {curious}");
    println!("maxima: {max:#?}");
    println!(
        "tracks whose pieces are created in another order than the game numbers them: {reordered}"
    );
    assert!(reordered > 0, "no Rally track puts a piece 57 first");
    println!(
        "opening: slowest {slowest:?}, mean {:?}",
        total / TRACKS as u32
    );
    assert_eq!(
        kinds,
        BTreeMap::from([
            ("Race", 90),
            ("Platform", 15),
            ("Puzzle", 15),
            ("Editor starter track", 3)
        ])
    );
    assert_eq!(environments, [41; 3]);
    assert_eq!(
        medals,
        BTreeMap::from([("race", 90), ("platform", 15), ("puzzle", 15), ("none", 3)])
    );
    // §6.1: three tables with overlaps, three with two finishes, one one-lap circuit.
    assert_eq!(curious, 7);
    // The maxima docs/app.md quotes.
    let quoted = |m: &(usize, String), v: usize, what: &str| {
        assert_eq!((m.0, m.1.as_str()), (v, what), "docs/app.md says otherwise");
    };
    quoted(&max.instances, 200, "pla/medium/2");
    quoted(&max.meshes, 599, "pla/easy/0");
    quoted(&max.triangles, 27_166, "sta/medium/4");
    // The renderer's limits, with room.
    assert!(max.instances.0 * 4 <= limits::MAX_INSTANCES, "{max:?}");
    assert!(max.meshes.0 * 4 <= limits::MAX_SCENE_MESHES, "{max:?}");
    let lines = max.collision_lines.0.max(max.grid_lines.0);
    assert!(
        lines * 4 <= tmds_render::overlay::limits::MAX_OVERLAY_LINES,
        "{max:?}"
    );
}

/// The draw order from the start: a permutation of the draws, the backdrop first, then the pieces nearest first by
/// their values, equal ones in file order.
fn check_draw_order(
    what: &str,
    t: &tmds_core::tracks::Track,
    plan: &scene::Plan,
    reordered: &mut usize,
) {
    use super::order::{DrawOrder, Order};
    let mut order = DrawOrder::default();
    let from = |p: [i32; 3]| p.map(|v| v as f32 / 4096.0);
    let start = from(t.start.as_ref().expect("a start").drop.point);
    order.update(
        plan.draws.len(),
        |i| plan.draws[i].order,
        &plan.pieces,
        start,
        true,
    );
    let mut seen = order.draws().to_vec();
    assert_eq!(seen[..6], [0, 1, 2, 3, 4, 5], "{what}: the backdrop");
    let first = plan.draws[seen[6]].order;
    let Order::Piece(i) = first else {
        panic!("{what}: {first:?} first");
    };
    let c = plan.pieces[i];
    let (dx, dz) = (c.centre[0] - start[0] / 32.0, c.centre[2] - start[2] / 32.0);
    let away = dx * dx + dz * dz - c.size;
    assert!(away <= 2.0, "{what}: the first piece is far away: {away}");
    seen.sort_unstable();
    assert!(seen.into_iter().eq(0..plan.draws.len()), "{what}");
    // The plan lists the pieces as the game creates them: in file order, each followed by its pillar parts.
    let mut created: Vec<usize> = plan
        .draws
        .iter()
        .filter_map(|d| match d.order {
            Order::Piece(i) => Some(i),
            Order::Backdrop(_) => None,
        })
        .collect();
    created.dedup();
    assert_eq!(created.len(), t.placement.pieces.len(), "{what}");
    let file = |i: &usize| t.placement.pieces[*i].file_index;
    assert!(created.is_sorted_by_key(file), "{what}");
    *reordered += usize::from(!created.is_sorted());
}

/// The "no cull" ids read from the ROM are pieces of their environment (0 pads the shorter lists).
#[test]
#[ignore = "needs TMDS_ROM"]
fn no_cull_ids_are_pieces() {
    let v = view();
    let DataState::Ready(data) = &v.state else {
        panic!("the data is not read")
    };
    let mut ids = 0;
    for env in Environment::ALL {
        let pieces = &data.library.catalog.env(env).pieces;
        for id in data.no_cull.0[env.index()] {
            assert!(id == 0 || pieces.contains_key(&id), "{env:?} 0x{id:02x}");
            ids += usize::from(id != 0);
        }
    }
    assert_eq!(ids, 16);
}

/// The most a valid track could draw with the ROM's catalog (127 of the environment's heaviest piece, with every
/// pillar part) fits the renderer's scene limits, and no model has more meshes than the derivation in tmds-render
/// (`scene_limits_cover_the_largest_valid_track`) assumes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn track_limits_cover_the_rom() {
    use tmds_core::pieces::model_file;
    let v = view();
    let DataState::Ready(data) = &v.state else {
        panic!("the data is not read")
    };
    let read = |p: &str| v.library.read(p);
    let race = scene::race_colours(&read).expect("the race's colours");
    assert!(race[0] != race[1] && race[1] != race[2]);
    let mut converter = scene::Converter::default();
    let mut worst = (0usize, 0usize);
    let mut largest = 0;
    let mut models = 0;
    for env in Environment::ALL {
        let core_scene = data
            .library
            .scene(env, TimeOfDay::Day)
            .expect("the environment's scene");
        // What the model viewer and the Blocks view show models with.
        assert_eq!(race[env.index()], scene::race_config(&core_scene.preset));
        let plan = scene::Plan {
            specs: Vec::new(),
            draws: Vec::new(),
            pieces: Vec::new(),
            config: scene::race_config(&core_scene.preset),
            ground_color: tmds_render::Rgb5::WHITE,
            sky_angle: 0,
            sky_spin: 0,
        };
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut meshes = |name: &str, usage: Use| -> usize {
            *counts.entry(name.to_ascii_lowercase()).or_insert_with(|| {
                let spec = scene::Spec {
                    path: model_file(name).to_ascii_lowercase(),
                    usage,
                };
                let c = converter
                    .convert(plan.colours(), &spec, &read)
                    .unwrap_or_else(|e| panic!("{e}"));
                models += 1;
                validate_model(&c.model).expect("valid").meshes
            })
        };
        let cat = data.library.catalog.env(env);
        // The heaviest piece: its own heaviest model, and one of each pillar part's (at most four, one per bit of
        // the grid row, §3.2).
        let (mut heaviest, mut most_draws) = (0, 0);
        for p in cat.pieces.values() {
            let mut own = |p: &tmds_core::pieces::Piece| {
                p.models(env)
                    .iter()
                    .map(|m| meshes(m, Use::Model))
                    .max()
                    .unwrap_or(0)
            };
            let mut n = own(p);
            let mut draws = 1;
            for part in p.combo_parts.iter().flatten() {
                let part = &cat.pieces[part];
                assert!(part.combo_parts.is_none(), "a pillar part has pillars");
                n += own(part);
                draws += 1;
            }
            heaviest = heaviest.max(n);
            most_draws = most_draws.max(draws);
        }
        let backdrop = meshes(&core_scene.sky.model, Use::Sky)
            + meshes(&core_scene.ground.texture_model, Use::Ground)
            + core_scene
                .surroundings
                .iter()
                .map(|s| meshes(&s.model, Use::Model))
                .sum::<usize>();
        let pieces = tmds_core::tracks::MAX_PIECES;
        let (instances, total) = (pieces * most_draws + 6, pieces * heaviest + backdrop);
        println!(
            "{}: heaviest piece {heaviest} meshes in up to {most_draws} draws; at most {instances} instances, \
             {total} meshes",
            env.name()
        );
        worst = (worst.0.max(instances), worst.1.max(total));
        largest = largest.max(counts.values().copied().max().unwrap_or(0));
    }
    println!("{models} models, the largest has {largest} meshes; worst {worst:?}");
    assert!(models > 400, "only {models} models");
    assert_eq!(largest, limits::ROM_MAX_MESHES);
    assert_eq!(worst.0, 641, "127 pieces with four pillar parts, and 6");
    assert!(worst.0 <= limits::MAX_INSTANCES && worst.1 <= limits::MAX_SCENE_MESHES);
}

/// The ghosts that can be shown at once, all in detail, fit into a picture beside the largest valid track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_picture_holds_all_ghosts_that_can_be_shown() {
    use super::garage::{Car, Garage};
    use tmds_core::cars::CarParts;
    let Some(shared) = gpu("a_picture_holds_all_ghosts_that_can_be_shown") else {
        return;
    };
    let mut r = tmds_render::Renderer::new(&shared.device, &shared.queue);
    let v = view();
    let read = |p: &str| v.library.read(p);
    let race = scene::race_colours(&read).expect("the race's colours");
    let (mut instances, mut meshes) = (0, 0);
    for env in Environment::ALL {
        for detailed in [false, true] {
            let mut g = Garage::default();
            let light = race[env.index()];
            while g.step(env, light, detailed, [0], &read, Some(&mut r)) {}
            let car = Car {
                lamps: None,
                skin: 0,
                parts: CarParts::default(),
                shadow: true,
                solid: 100,
                tint: [0; 4],
            };
            let draws = g.draws(Some(env), light, detailed, ([&car], [0.0; 3]));
            let draws: Vec<_> = draws.into_iter().map(|(_, d)| d).collect();
            let one = tmds_render::validate_instances(&draws).expect("valid");
            println!("{}, detailed {detailed}: {one:?}", env.name());
            instances = instances.max(one.instances);
            meshes = meshes.max(one.meshes);
        }
    }
    // The track's part: `scene_limits_cover_the_largest_valid_track` in tmds-render.
    const TRACK: usize = 641;
    let cars = tmds_session::MAX_SHOWN + 3;
    let (all, all_meshes) = (
        TRACK + cars * instances,
        TRACK * limits::ROM_MAX_MESHES + cars * meshes,
    );
    println!("{cars} cars and the track: at most {all} instances, {all_meshes} meshes");
    assert!(all <= limits::MAX_INSTANCES && all_meshes <= limits::MAX_SCENE_MESHES);
}

fn frame(ctx: &egui::Context, v: &mut TracksView, input: egui::RawInput) {
    let mut out = ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| v.ui(ui));
    });
    // No painter here: the font atlas upload is discarded on purpose.
    out.textures_delta.clear();
}

fn input() -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        ..Default::default()
    }
}

/// The view's UI code over every track in two languages, without a GPU, with every section open.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ui_runs_over_every_track_in_two_languages() {
    let rom = rom_source();
    let source: Rc<dyn DataSource> = rom.clone();
    let mut v = TracksView::new(&SourceContext {
        rom,
        source,
        render_state: None,
        studio: tmds_session::Shell::default().studio(),
        films: Default::default(),
    });
    let ctx = egui::Context::default();
    // Collapsed sections run their code too.
    ctx.memory_mut(|m| m.set_everything_is_visible(true));
    frame(&ctx, &mut v, input());
    assert!(matches!(v.state, DataState::Reading));
    frame(&ctx, &mut v, input());
    assert_eq!(
        v.selected.map(|s| s.name()).as_deref(),
        Some(super::FIRST_TRACK),
        "a first look without choosing anything"
    );
    let sources = entries(&v);
    let mut drawn = 0;
    let mut names: Vec<Vec<String>> = Vec::new();
    for language in [Language::Us, Language::Fr] {
        v.language = language;
        for s in &sources {
            v.open(*s);
            let mut frames = 0;
            while v.screen.picture.loading.is_some() || frames < 1 {
                frame(&ctx, &mut v, input());
                frames += 1;
                assert!(frames < 1000, "{}: never finishes loading", s.name());
            }
            assert_eq!(v.open_error, None, "{}", s.name());
            assert_eq!(v.texts_error, None);
            assert_eq!(v.names_for, Some(language));
            if s.kind == TrackKind::Puzzle {
                assert!(!v.stock_names.is_empty(), "{}", s.name());
                assert!(v.stock_names.iter().all(|n| !n.is_empty()));
            }
            drawn += 1;
        }
        names.push(v.names.clone());
    }
    assert_eq!(drawn, 2 * TRACKS);
    // The game's own words, as tmds-core builds the names (they have no space before the letter): 123 different names
    // in each language, and not the English fallback.
    for n in &names {
        assert_eq!(n.iter().collect::<HashSet<_>>().len(), TRACKS);
    }
    let at = |n: &str| sources.iter().position(|s| s.name() == n).expect("listed");
    for (language, names) in [Language::Us, Language::Fr].into_iter().zip(&names) {
        let DataState::Ready(data) = &mut v.state else {
            panic!("the data is not read")
        };
        let library = &v.library;
        let table = data
            .texts
            .as_mut()
            .expect("texts")
            .table(language, &|p: &str| library.read(p))
            .expect("the language");
        for (s, name) in sources.iter().zip(names) {
            let Some(key) = s.display_key() else { continue };
            let text = table.get(key.as_bytes());
            assert!(!text.is_empty(), "{}: no text for {key}", s.name());
            assert_eq!(name.replace(' ', ""), s.display_name(text).replace(' ', ""));
        }
    }
    for s in ["des/easy/2", "pla/practice/0"] {
        assert_ne!(names[0][at(s)], names[1][at(s)], "{s}: translated");
    }

    // Every camera and time of day; the other colours load beside the shown picture.
    v.select("sta/easy/0").expect("selects");
    load_all(&mut v);
    for mode in Mode::FREE {
        v.set_mode(mode);
        frame(&ctx, &mut v, input());
    }
    for tod in TimeOfDay::ALL {
        v.set_time_of_day(tod);
        assert!(
            v.screen.picture.shown.is_some(),
            "the old picture stays while loading"
        );
        load_all(&mut v);
        assert_eq!(
            v.screen.picture.shown.as_ref().map(|s| s.time_of_day),
            Some(tod)
        );
        frame(&ctx, &mut v, input());
    }

    // Flying with the keyboard moves the camera; without keys it stays, and nothing asks for more frames.
    v.set_mode(Mode::Fly);
    frame(&ctx, &mut v, input());
    let before = v.fly.pos;
    frame(&ctx, &mut v, input());
    assert_eq!(v.fly.pos, before);
    let mut press = input();
    press.events.push(egui::Event::Key {
        key: egui::Key::W,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    frame(&ctx, &mut v, press);
    frame(&ctx, &mut v, input());
    assert_ne!(v.fly.pos, before, "W moves");

    // `--select`: a puzzle's layout shows its puzzle; unknown names say so.
    v.select("puz/easy/1-Layout").expect("selects");
    assert_eq!(v.selected.map(|s| s.name()).as_deref(), Some("puz/easy/1"));
    assert!(v.select("sta/easy/9").is_err());
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn models_are_shared_between_tracks_with_the_same_colours() {
    let mut v = view();
    v.select("sta/practice/2").expect("selects");
    load_all(&mut v);
    let old: HashMap<scene::Spec, Rc<Loaded>> = {
        let s = v.screen.picture.shown.as_ref().expect("complete");
        s.plan
            .specs
            .iter()
            .cloned()
            .zip(s.models.iter().flatten().cloned())
            .collect()
    };
    let weak: Vec<_> = old.values().map(Rc::downgrade).collect();
    // The same environment and time of day: the sky, ground, surroundings and common blocks are kept...
    v.select("sta/practice/3").expect("selects");
    let kept = {
        let s = v.screen.picture.loading.as_ref().expect("loading");
        assert!(
            v.screen.picture.shown.is_none(),
            "the old track is dropped at once"
        );
        let kept = s.models.iter().flatten().count();
        for (spec, m) in s.plan.specs.iter().zip(&s.models) {
            if let Some(m) = m {
                assert!(Rc::ptr_eq(m, &old[spec]));
            }
        }
        kept
    };
    assert!(kept > 4, "only {kept} models stored");
    // ... and the rest is freed.
    drop(old);
    let alive = weak.iter().filter(|w| w.strong_count() > 0).count();
    assert_eq!(alive, kept, "models of the old track still alive");
    // Another environment keeps nothing.
    load_all(&mut v);
    v.select("ral/easy/1").expect("selects");
    assert_eq!(weak.iter().filter(|w| w.strong_count() > 0).count(), 0);
}

/// Runs the view's UI until the track is loaded and settled.
fn settle(w: &mut Window, v: &mut TracksView) {
    let mut frames = 0;
    while v.screen.picture.loading.is_some() || v.screen.picture.shown.is_none() || frames < 4 {
        w.frame(Vec::new(), |ui| v.ui(ui));
        frames += 1;
        assert!(frames < 1000, "never finishes loading");
    }
    assert_eq!((&v.open_error, &v.texts_error), (&None, &None));
    assert_no_gpu_errors(v);
    let s = v.screen.picture.shown.as_ref().expect("complete");
    assert!(s.models.iter().flatten().all(|m| m.gpu.is_some()));
}

/// The view as the app runs it: its whole UI, loading, uploads and drawing, painted by egui on the test device; what
/// is checked is the picture in the view's own target.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_whole_view_works_on_the_gpu() {
    let Some(shared) = gpu("the_whole_view_works_on_the_gpu") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let rom = rom_source();
    let source: Rc<dyn DataSource> = rom.clone();
    let mut v = TracksView::new(&SourceContext {
        rom,
        source,
        render_state: w.render_state.clone(),
        studio: w.host.studio(),
        films: Default::default(),
    });
    let colours = |img: &RgbaImage| {
        let px = img.rgba.as_chunks::<4>().0;
        px.iter().collect::<HashSet<_>>().len()
    };
    settle(&mut w, &mut v);
    assert_eq!(
        v.selected.map(|s| s.name()).as_deref(),
        Some(super::FIRST_TRACK)
    );
    let first = picture(&v);
    assert!(colours(&first) > 200, "{} colours", colours(&first));

    // The panels say what the file's time of day is, in the game's words.
    assert!(w.text.contains("Set in the file"), "{}", w.text);
    assert!(w.text.contains("Checkpoints"));
    assert!(!w.text.contains("could not be shown"));

    // Nothing to do: once egui's own animations (the list's scrolling) have ended, no frame is asked for.
    let mut idle = 0;
    for _ in 0..90 {
        assert!(!v.screen.render_needed);
        let delay = w.frame(Vec::new(), |ui| v.ui(ui));
        idle = if delay == std::time::Duration::MAX {
            idle + 1
        } else {
            0
        };
    }
    assert!(idle >= 30, "an idle view asks for frames");

    // Another track.
    v.select("sta/practice/3").expect("selects");
    settle(&mut w, &mut v);
    let second = picture(&v);
    assert_eq!((second.width, second.height), (first.width, first.height));
    assert_ne!(first.rgba, second.rgba);

    // Another time of day: the old picture stays until the new one is complete.
    let other = TimeOfDay::ALL
        .into_iter()
        .find(|t| *t != v.time_of_day)
        .expect("three times");
    v.set_time_of_day(other);
    v.screen.render_needed = false;
    assert!(
        v.screen
            .picture
            .shown
            .as_ref()
            .is_some_and(|s| s.time_of_day != other)
    );
    settle(&mut w, &mut v);
    assert!(
        v.screen
            .picture
            .shown
            .as_ref()
            .is_some_and(|s| s.time_of_day == other)
    );
    let later = picture(&v);
    assert_ne!(second.rgba, later.rgba);

    // Another environment.
    v.select("des/easy/1").expect("selects");
    settle(&mut w, &mut v);
    assert_eq!(v.env, Environment::Desert);
    let desert = picture(&v);
    assert!(colours(&desert) > 200 && desert.rgba != later.rgba);

    // Other sizes, by the window and by a panel.
    w.size = [1000, 500];
    settle(&mut w, &mut v);
    let small = picture(&v);
    assert!(small.width < desert.width && small.height < desert.height);
    assert!(colours(&small) > 200);
    v.panels = Some(super::Panels {
        list: false,
        info: false,
    });
    settle(&mut w, &mut v);
    let wide = picture(&v);
    assert!(wide.width > small.width + 400, "{}", wide.width);

    // The start camera, in the DS screen's shape; nothing of the game's black clear colour shows.
    v.set_mode(Mode::Start);
    settle(&mut w, &mut v);
    let start = picture(&v);
    let shape = f64::from(start.width) / f64::from(start.height);
    assert!((shape - 4.0 / 3.0).abs() < 0.02, "{shape}");
    assert_eq!(uncovered(&start), 0.0);
    for slot in [GRID, COLLISION] {
        v.show[slot] = true;
    }
    v.screen.render_needed = true;
    settle(&mut w, &mut v);
    assert_ne!(picture(&v).rgba, start.rgba, "lines");

    // A model that is missing is said by the picture, not only in the technical details.
    if let Some(s) = &mut v.screen.picture.shown {
        s.models[0] = Some(Rc::new(Loaded {
            failed: true,
            gpu: None,
            lit: None,
            bounds: None,
            problems: vec!["made up".into()],
            stats: Default::default(),
        }));
    }
    w.frame(Vec::new(), |ui| v.ui(ui));
    assert!(
        w.text
            .contains("1 model of this track could not be shown and is missing"),
        "{}",
        w.text
    );

    // A lost device: another track opens, but nothing is uploaded and no frame is asked for.
    let health = &v.screen.gpu.as_ref().expect("a GPU").shared.health;
    health.mark_lost("test");
    v.select("ral/easy/1").expect("selects");
    let mut delay = std::time::Duration::ZERO;
    for _ in 0..90 {
        delay = w.frame(Vec::new(), |ui| v.ui(ui));
    }
    let l = v.screen.picture.loading.as_ref().expect("waiting");
    assert_eq!((l.next, l.models.iter().flatten().count()), (0, 0));
    assert!(v.screen.picture.overlays.iter().all(Option::is_none));
    assert_eq!(delay, std::time::Duration::MAX);
}

/// A target that cannot be allocated, known only a frame later as on the web, through the whole UI.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_picture_without_room_says_so_and_stays_calm() {
    let Some(shared) = gpu("tracks: a_picture_without_room_says_so_and_stays_calm") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let rom = rom_source();
    let source: Rc<dyn DataSource> = rom.clone();
    let mut v = TracksView::new(&SourceContext {
        rom,
        source,
        render_state: w.render_state.clone(),
        studio: w.host.studio(),
        films: Default::default(),
    });
    // With clouds that move, which must not keep an empty view busy.
    v.select("sta/easy/0").expect("selects");
    v.set_time_of_day(TimeOfDay::Day);
    v.moving_sky = true;
    settle(&mut w, &mut v);
    assert!(
        v.screen
            .picture
            .shown
            .as_ref()
            .is_some_and(|s| s.plan.sky_spin != 0)
    );
    let gpu = Rc::clone(&v.screen.gpu.as_ref().expect("a GPU").shared);
    w.check_late_target_failure(&gpu, |ui| v.ui(ui));
}

/// Difficulties and times of day come from the game's texts, in every language.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_games_words_are_found_in_every_language() {
    use tmds_core::tracks::Difficulty;
    let mut v = view();
    let library = v.library.clone();
    let DataState::Ready(data) = &mut v.state else {
        panic!("the data is not read")
    };
    let texts = data.texts.as_mut().expect("texts");
    let mut languages = 0;
    let mut all = HashSet::new();
    for l in Language::ALL {
        let table = texts
            .table(l, &|p: &str| library.read(p))
            .expect("the language");
        let keys = Difficulty::ALL
            .map(scene::difficulty_key)
            .into_iter()
            .chain(TimeOfDay::ALL.map(scene::time_of_day_key));
        for k in keys {
            assert!(!table.get(k.as_bytes()).is_empty(), "{l:?}: {k}");
        }
        let words =
            scene::Words::new(&|k: &str| Some(tmds_core::strings::latin1(table.get(k.as_bytes()))));
        all.insert(Difficulty::ALL.map(|d| words.difficulty(d).to_owned()));
        languages += 1;
    }
    assert!(languages >= 5, "only {languages} languages");
    assert!(all.len() > 3, "translated");
}

/// Where the free camera is put, from the track's own geometry.
#[derive(Clone, Copy)]
enum Look {
    /// Where the overview camera is.
    Overview,
    /// Facing the checkpoint that stands on the first block with this model.
    Checkpoint(&'static str),
    /// Behind and above the start, looking along the track.
    AboveStart,
}

impl Look {
    fn eye_and_target(self, t: &tmds_core::tracks::Track) -> Option<([f32; 3], [f32; 3])> {
        // `back` along the matrix's row 2 and `up` from its origin.
        let from = |m: &tmds_core::tracks::Mtx43, back: f32, up: f32| -> [f32; 3] {
            let m = m.to_f64().map(|r| r.map(|v| v as f32));
            std::array::from_fn(|k| m[3][k] + back * m[2][k] + if k == 1 { up } else { 0.0 })
        };
        match self {
            Look::Overview => None,
            Look::Checkpoint(model) => {
                let p = &t.placement;
                let trigger = p
                    .triggers
                    .iter()
                    .find(|c| p.pieces[c.piece].model.ends_with(model))
                    .unwrap_or_else(|| panic!("no checkpoint on {model}"));
                Some((
                    from(&trigger.matrix, 46.0, 8.0),
                    from(&trigger.matrix, 0.0, 5.0),
                ))
            }
            Look::AboveStart => {
                let m = &t.start.as_ref().expect("a start").matrix;
                Some((from(m, -32.0, 38.0), from(m, 190.0, -12.0)))
            }
        }
    }
}

/// What to render of an opened track.
#[derive(Clone, Copy)]
struct Shot {
    mode: Mode,
    /// Another time of day than the file's.
    tod: Option<TimeOfDay>,
    show: [bool; 3],
    /// For [`Mode::Fly`]: what to look at (else from where the overview is).
    look: Look,
    clear_alpha: u8,
}

const PLAIN: Shot = Shot {
    mode: Mode::Overview,
    tod: None,
    look: Look::Overview,
    clear_alpha: 31,
    show: [false; 3],
};

/// Renders a track with the view's stage, cameras, sky fit, haze and overlays. The view here has no GPU: the models are
/// uploaded and drawn by the test, which may then choose the size and the clear alpha. The view's own drawing is tested
/// in [`the_whole_view_works_on_the_gpu`].
fn shoot(
    r: &mut Renderer,
    v: &mut TracksView,
    name: &str,
    shot: Shot,
    size: [u32; 2],
) -> RgbaImage {
    v.aspect = size[0] as f32 / size[1] as f32;
    v.select(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    if let Some(t) = shot.tod {
        v.time_of_day = t;
        v.load_stage(false);
    }
    load_all(v);
    v.set_mode(shot.mode);
    let look = v
        .opened
        .as_ref()
        .and_then(|o| shot.look.eye_and_target(&o.track));
    if let Some((eye, target)) = look {
        let c = tmds_render::Camera {
            eye,
            target,
            fov_y: 1.1,
            ..Default::default()
        };
        v.fly = super::Fly::from_camera(&c, 60.0);
    }
    let mut stage = v.screen.picture.shown.take().expect("complete");
    let read = |p: &str| v.library.read(p);
    let mut converter = scene::Converter::default();
    for (spec, slot) in stage.plan.specs.iter().zip(&mut stage.models) {
        let c = converter
            .convert(stage.plan.colours(), spec, &read)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let old = slot.as_ref().expect("loaded");
        *slot = Some(Rc::new(Loaded {
            failed: false,
            gpu: Some(r.upload(&c.model).expect("upload")),
            lit: None,
            bounds: old.bounds,
            problems: Vec::new(),
            stats: old.stats,
        }));
    }
    let o = v.opened.as_ref().expect("opened");
    let mut overlays = Vec::new();
    for slot in [MARKERS, GRID, COLLISION] {
        if shot.show[slot] {
            let lines = match slot {
                MARKERS => v.screen.picture.markers().clone(),
                GRID => scene::grid_overlay(&o.track),
                _ => scene::collision_overlay(&o.track, &read).expect("collision"),
            };
            overlays.push(r.upload_overlay(&lines).expect("overlay"));
        }
    }
    let draws: Vec<_> = overlays
        .iter()
        .map(|g| tmds_render::OverlayDraw {
            depth_test: false,
            ..tmds_render::OverlayDraw::new(g)
        })
        .collect();
    let camera = v.camera();
    let fit = super::fit::fit(
        camera.eye,
        stage.world,
        stage.sky_radius,
        shot.mode == Mode::Start,
    );
    let game = shot.mode == Mode::Start;
    let haze = v.haze[shot.mode as usize];
    let mut s = super::picture::frame_scene(&stage, camera, fit, game, haze, false);
    // Transparent where nothing is drawn, so `uncovered` can count it.
    s.clear_alpha = shot.clear_alpha;
    let target = r.create_target(size[0], size[1]).expect("target");
    stage.set_order(v.order_origin(&camera), shot.mode == Mode::Start);
    let instances = stage.instances(&camera, None, fit.sky, Vec::new(), &[]);
    assert_eq!(instances.len(), stage.plan.draws.len(), "{name}");
    r.render_scene(&target, &instances, &s, &draws)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let img = pollster::block_on(r.read_rgba(&target)).expect("readback");
    assert_eq!(r.take_error(), None, "{name}: GPU error");
    img
}

/// Share of the pixels no polygon covers (the clear colour has alpha 0, everything drawn is opaque).
fn uncovered(img: &RgbaImage) -> f64 {
    let px = img.rgba.as_chunks::<4>().0;
    px.iter().filter(|p| p[3] == 0).count() as f64 / px.len() as f64
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn tracks_render_headless() {
    let mut v = view();
    let Some(shared) = gpu("tracks_render_headless") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let size = [320, 200];
    let mut rendered = 0;
    for name in [
        "sta/practice/0",
        "des/medium/0",
        "ral/bonus/4",
        "pla/hard/1",
        "puz/easy/2",
        "tracks/prebuild2",
    ] {
        let mut images = Vec::new();
        for mode in Mode::FREE {
            let img = shoot(
                &mut r,
                &mut v,
                name,
                Shot {
                    mode,
                    clear_alpha: 0,
                    ..PLAIN
                },
                size,
            );
            let colours: HashSet<&[u8; 4]> = img.rgba.as_chunks::<4>().0.iter().collect();
            let empty = uncovered(&img);
            eprintln!(
                "{name} {mode:?}: {} colours, {:.2} % uncovered",
                colours.len(),
                empty * 100.0
            );
            assert!(colours.len() > 50, "{name} {mode:?}: {}", colours.len());
            // The sky and the ground fill the picture behind the track; at the start line without a gap, from high
            // up but for a sliver past the ground's edge.
            let most = if mode == Mode::Start { 0.0 } else { 0.01 };
            assert!(empty <= most, "{name} {mode:?}: {empty} uncovered");
            images.push(img);
            rendered += 1;
        }
        assert_ne!(images[0].rgba, images[2].rgba, "{name}: two cameras");
        // The markers and another time of day change the picture.
        let marked = Shot {
            show: [true, false, false],
            ..PLAIN
        };
        let img = shoot(&mut r, &mut v, name, marked, size);
        assert_ne!(img.rgba, images[0].rgba, "{name}: markers");
        let set = Shot {
            tod: Some(TimeOfDay::Set),
            ..PLAIN
        };
        let rise = Shot {
            tod: Some(TimeOfDay::Rise),
            ..PLAIN
        };
        let a = shoot(&mut r, &mut v, name, set, size);
        let b = shoot(&mut r, &mut v, name, rise, size);
        assert_ne!(a.rgba, b.rgba, "{name}: sunset and sunrise");
    }
    assert_eq!(rendered, 18);

    // Free cameras close to the track: facing a checkpoint on open grass, whose frame is where the block's arch is,
    // and above the start.
    for (name, look) in [
        ("ral/extreme/4", Look::Checkpoint("RallyGrassCheckpoint")),
        ("sta/practice/0", Look::AboveStart),
    ] {
        let near = Shot {
            mode: Mode::Fly,
            look,
            ..PLAIN
        };
        let plain = shoot(&mut r, &mut v, name, near, size);
        let marked = Shot {
            show: [true, false, false],
            ..near
        };
        let img = shoot(&mut r, &mut v, name, marked, size);
        let lines = img
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(plain.rgba.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        assert!(lines > 100, "{name}: {lines} pixels of lines");
    }
}

/// Where pictures of the game may be written: never into the repository.
#[cfg(feature = "review-renders")]
pub fn render_dir() -> std::path::PathBuf {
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
    dir
}

/// Writes review renders (960×600) to `TMDS_RENDER_DIR`, which must be outside the repository:
/// `cargo test -p tmds-app --features review-renders -- --ignored write_track_review_renders`.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_track_review_renders() {
    let mut v = view();
    let dir = render_dir();
    let Some(shared) = gpu("write_track_review_renders") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let marked = Shot {
        show: [true, false, false],
        ..PLAIN
    };
    let start = Shot {
        mode: Mode::Start,
        ..PLAIN
    };
    let at = |tod| Shot {
        tod: Some(tod),
        ..PLAIN
    };
    let shots = [
        // Each environment and time of day.
        ("sta/practice/0", "overview_set", marked),
        ("sta/practice/0", "start_set", start),
        ("sta/practice/1", "overview_rise", marked),
        ("sta/easy/0", "overview_day", at(TimeOfDay::Day)),
        (
            "sta/easy/0",
            "start_day",
            Shot {
                mode: Mode::Start,
                ..at(TimeOfDay::Day)
            },
        ),
        ("des/practice/0", "overview_set", marked),
        ("des/practice/1", "overview_rise", marked),
        ("des/practice/2", "start_day", start),
        // Three copies of one piece in one place.
        ("des/medium/0", "overview_day", marked),
        ("ral/practice/1", "overview_set", marked),
        ("ral/practice/0", "start_rise", start),
        // Far hills and trees with see-through edges, one behind the other: the draw order shows.
        ("ral/practice/1", "start_set", start),
        ("ral/extreme/4", "start_rise", start),
        ("ral/extreme/4", "overview_rise", marked),
        // The pillar rule.
        ("ral/bonus/4", "overview_day", marked),
        ("pla/hard/1", "overview_day", marked),
        ("puz/easy/0", "overview_day", marked),
        ("tracks/prebuild0", "overview_day", marked),
        (
            "ral/bonus/4",
            "grid",
            Shot {
                show: [false, true, false],
                ..PLAIN
            },
        ),
        // A checkpoint on open grass, and a view along the track from above the start.
        (
            "ral/extreme/4",
            "fly_grass_checkpoint",
            Shot {
                mode: Mode::Fly,
                look: Look::Checkpoint("RallyGrassCheckpoint"),
                ..marked
            },
        ),
        (
            "sta/practice/0",
            "fly_above",
            Shot {
                mode: Mode::Fly,
                look: Look::AboveStart,
                ..PLAIN
            },
        ),
        (
            "sta/easy/3",
            "collision",
            Shot {
                show: [false, false, true],
                ..PLAIN
            },
        ),
    ];
    for (name, label, shot) in shots {
        let img = shoot(&mut r, &mut v, name, shot, [960, 600]);
        let file = dir.join(format!("track_{}_{label}.png", name.replace('/', "-")));
        std::fs::write(&file, img.to_png().expect("png")).expect("write");
        println!("{}", file.display());
    }
}
