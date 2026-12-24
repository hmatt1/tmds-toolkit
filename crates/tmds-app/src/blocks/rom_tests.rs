//! Block viewer corpus tests against the user's own ROM (ignored by default; they fail, never pass, without
//! `TMDS_ROM`):
//! - every piece of the three environments, every model variant, `_low` and the four rotations, built into the
//!   viewer's view model and run through the renderer's CPU-side checks (model and the three overlays), with the
//!   overlays checked to line up (the model transform maps the rotation-0 footprint onto the rotated one);
//! - a headless GPU render of a few pieces with their overlays (skipped loudly without a GPU adapter; with
//!   `TMDS_REQUIRE_GPU=1` a missing adapter fails);
//! - review renders as PNG files into `TMDS_RENDER_DIR` (outside the repository; `review-renders` feature only).
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app blocks::rom_tests -- --include-ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
#[cfg(feature = "review-renders")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::pieces::{Catalog, Environment, Piece};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{OverlayDraw, Renderer, RgbaImage, ViewMode, Wireframe};

use super::scene::{self, PieceView, Placement, Texts, Variant};
use crate::model_view::adapter::AdaptCache;
use crate::model_view::camera::Orbit;
use crate::model_view::scene_for;
use crate::test_gpu::gpu;

struct Corpus {
    catalog: Catalog,
    /// Every VFS file: lower-case game path → bytes.
    files: HashMap<String, Vec<u8>>,
}

fn corpus() -> &'static Corpus {
    static C: OnceLock<Corpus> = OnceLock::new();
    C.get_or_init(|| {
        let path = match std::env::var_os("TMDS_ROM") {
            Some(v) if !v.is_empty() => PathBuf::from(v),
            _ => panic!("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md"),
        };
        let bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let rom = Rom::open(&bytes).expect("TMDS_ROM is the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let catalog = Catalog::from_rom(&rom, &vfs).expect("catalog");
        let files = vfs
            .files()
            .filter_map(|node| {
                let p = vfs.index().path(node);
                let keep =
                    p.ends_with(".nsbmd") || p.ends_with(".hzc") || p.starts_with("strings/");
                keep.then(|| (p, vfs.read(node).expect("read").into_owned()))
            })
            .collect();
        Corpus { catalog, files }
    })
}

fn read(p: &str) -> Option<Vec<u8>> {
    corpus().files.get(&p.to_ascii_lowercase()).cloned()
}

fn race() -> Preset {
    Preset::Race(RaceConfig::default())
}

fn build(p: Placement, cache: &mut AdaptCache) -> PieceView {
    scene::build_piece_view(&corpus().catalog, p, &race(), cache, &read)
        .unwrap_or_else(|e| panic!("{p:?}: {e}"))
}

/// Axis-aligned bounds of an overlay's points after `f`.
fn aabb(points: impl Iterator<Item = [f32; 3]>) -> Option<([f32; 3], [f32; 3])> {
    let mut b: Option<([f32; 3], [f32; 3])> = None;
    for p in points {
        let (lo, hi) = b.get_or_insert((p, p));
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    b
}

fn footprint_points(v: &PieceView) -> impl Iterator<Item = [f32; 3]> + '_ {
    v.footprint
        .lines
        .iter()
        .filter(|l| l.color != scene::HOLE_COLOR)
        .flat_map(|l| [l.a, l.b])
}

#[derive(Default, Debug)]
struct Max {
    triangles: (usize, String),
    footprint_lines: (usize, String),
    collision_lines: (usize, String),
    trigger_lines: (usize, String),
}

fn bump(slot: &mut (usize, String), v: usize, what: &str) {
    if v > slot.0 {
        *slot = (v, what.to_owned());
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_piece_view_builds_and_validates() {
    let c = corpus();
    let mut texts = Texts::load(&read).expect("tokens.dat");
    let mut views = 0usize;
    let mut pieces = 0usize;
    let mut lows = 0usize;
    let mut variants_total = 0usize;
    let mut max = Max::default();
    let mut lines = [0usize; 3];
    let mut overhang: Vec<String> = Vec::new();
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    let mut with_triggers = 0usize;
    let mut holes = 0usize;
    let mut without_origin = 0usize;
    for env in Environment::ALL {
        let cat = c.catalog.env(env);
        let table = texts
            .table(scene::default_language(), &read)
            .expect("us texts");
        for r in scene::piece_rows(cat, Some(table)) {
            *names
                .entry(match r.source {
                    scene::NameSource::ShopText => "shop text",
                    scene::NameSource::ChunkName => "chunk name",
                    scene::NameSource::ModelName => "model name",
                })
                .or_default() += 1;
            assert!(!r.title.is_empty(), "{env:?} 0x{:02x}: empty name", r.id);
        }
        let batch = env.texture_batch_model().to_ascii_lowercase();
        for piece in cat.pieces.values() {
            pieces += 1;
            let vs = scene::variants(env, piece);
            assert!(!vs.is_empty());
            variants_total += vs.len();
            for (variant, _, _) in &vs {
                let mut cache = AdaptCache::default();
                let mut fp0 = None;
                for rotation in 0..4u8 {
                    for low in [false, true] {
                        let p = Placement {
                            env,
                            id: piece.id,
                            variant: *variant,
                            low,
                            rotation,
                        };
                        // `_low` only when it exists and at rotation 0 (rotation does not touch the model).
                        if low && rotation != 0 {
                            continue;
                        }
                        let v = build(p, &mut cache);
                        if low && !v.has_low {
                            continue;
                        }
                        lows += usize::from(low);
                        let what = format!(
                            "{env:?} 0x{:02x} {variant:?} low {low} rot {rotation}",
                            piece.id
                        );
                        let set = v.set.as_ref().unwrap_or_else(|e| panic!("{what}: {e}"));
                        assert!(
                            set.context.iter().any(|(n, _)| *n == batch),
                            "{what}: {batch} not in the load context {:?}",
                            set.context.iter().map(|(n, _)| n).collect::<Vec<_>>()
                        );
                        assert!(set.missing.is_empty(), "{what}: {:?}", set.missing);
                        let a = v.adapted.as_ref().unwrap_or_else(|e| panic!("{what}: {e}"));
                        assert!(a.errors.is_empty(), "{what}: {:?}", a.errors);
                        let (stats, n) =
                            scene::validate(&v).unwrap_or_else(|e| panic!("{what}: {e}"));
                        assert!(stats.triangles > 0, "{what}: empty model");
                        assert!(n[0] > 0, "{what}: empty footprint");
                        assert!(n[1] > 0, "{what}: empty collision");
                        assert!(v.bounds.is_some(), "{what}: no bounds");
                        for k in 0..3 {
                            lines[k] += n[k];
                        }
                        bump(&mut max.triangles, stats.triangles, &what);
                        bump(&mut max.footprint_lines, n[0], &what);
                        bump(&mut max.collision_lines, n[1], &what);
                        bump(&mut max.trigger_lines, n[2], &what);
                        if n[2] > 0 && rotation == 0 && !low {
                            with_triggers += 1;
                        }
                        views += 1;
                        if low {
                            continue;
                        }
                        // Overlays line up: rotation 0 has no model offset (§2.3), and the model transform of
                        // rotation r maps the rotation-0 footprint box onto the rotated footprint's box.
                        let fp = aabb(footprint_points(&v)).expect("footprint");
                        if rotation == 0 {
                            assert_eq!(v.transform.translation, [0.0; 3], "{what}");
                            fp0 = Some(fp);
                            holes += usize::from(v.footprint_info.holes > 0);
                            // The legend names exactly the colours of the lines.
                            let colours = |drawn| -> HashSet<[u8; 4]> {
                                super::legend(&v, drawn)
                                    .into_iter()
                                    .map(|(c, _)| c)
                                    .collect()
                            };
                            let lines = |o: &tmds_render::LineOverlay| -> HashSet<[u8; 4]> {
                                o.lines.iter().map(|l| l.color).collect()
                            };
                            assert_eq!(
                                colours([true, false, false]),
                                lines(&v.footprint),
                                "{what}"
                            );
                            assert_eq!(colours([false, false, true]), lines(&v.triggers), "{what}");
                            if let Ok(c) = &v.collision {
                                assert_eq!(colours([false, true, false]), lines(c), "{what}");
                            }
                            assert!(super::legend(&v, [false; 3]).is_empty());
                            without_origin += usize::from(!v.footprint_info.origin);
                            // Report collision meshes reaching past their footprint by more than 2 units in x/z.
                            if let Ok(col) = &v.collision {
                                let cb = aabb(col.lines.iter().flat_map(|l| [l.a, l.b]))
                                    .expect("collision");
                                let out = [
                                    cb.0[0] < fp.0[0] - 2.0,
                                    cb.1[0] > fp.1[0] + 2.0,
                                    cb.0[2] < fp.0[2] - 2.0,
                                    cb.1[2] > fp.1[2] + 2.0,
                                ];
                                if out.iter().any(|&o| o) && *variant == Variant::Ground {
                                    overhang
                                        .push(format!("{what}: collision {cb:?} footprint {fp:?}"));
                                }
                            }
                        } else if let Some((lo, hi)) = fp0 {
                            let moved = aabb((0..8).map(|k| {
                                scene::apply(
                                    &v.transform,
                                    [
                                        if k & 1 != 0 { hi[0] } else { lo[0] },
                                        if k & 2 != 0 { hi[1] } else { lo[1] },
                                        if k & 4 != 0 { hi[2] } else { lo[2] },
                                    ],
                                )
                            }))
                            .expect("moved");
                            for k in 0..3 {
                                assert!(
                                    (moved.0[k] - fp.0[k]).abs() < 0.01
                                        && (moved.1[k] - fp.1[k]).abs() < 0.01,
                                    "{what}: model transform moves the rotation-0 footprint to {moved:?}, the rotated footprint is {fp:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "pieces {pieces}, variants {variants_total}, views built {views} (of which _low {lows})"
    );
    println!(
        "overlay lines over all views: footprint {}, collision {}, triggers {}",
        lines[0], lines[1], lines[2]
    );
    println!("pieces with triggers {with_triggers}, shapes with holes in use {holes}");
    println!("display names: {names:?}");
    println!("maxima: {max:#?}");
    println!(
        "ground pieces whose collision reaches > 2 units past the footprint (x/z): {}",
        overhang.len()
    );
    for o in overhang.iter().take(8) {
        println!("  {o}");
    }
    assert_eq!(pieces, 124 + 104 + 174);
    println!("shapes whose own cell is empty: {without_origin}");
    assert!(with_triggers > 0 && holes > 0);
    // The renderer's overlay limit sits far above the largest overlay.
    let largest = max
        .footprint_lines
        .0
        .max(max.collision_lines.0)
        .max(max.trigger_lines.0);
    assert!(
        largest * 8 <= tmds_render::overlay::limits::MAX_OVERLAY_LINES,
        "{max:?}"
    );
}

/// The view on the user's ROM, as the app opens it.
fn open_view(render_state: Option<eframe::egui_wgpu::RenderState>) -> super::BlocksView {
    use crate::data_source::{DataSource, LoadedFile};
    use crate::rom_source::RomSource;
    use std::rc::Rc;

    let path = std::env::var("TMDS_ROM").expect("TMDS_ROM is not set");
    let bytes = std::fs::read(&path).expect("reading TMDS_ROM");
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    let rom = Rc::new(
        RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1))
            .map_err(|(_, r)| r)
            .expect("the supported ROM opens"),
    );
    let source: Rc<dyn DataSource> = rom.clone();
    super::BlocksView::new(&crate::viewers::SourceContext {
        rom,
        source,
        render_state,
        studio: tmds_session::Shell::default().studio(),
        films: Default::default(),
    })
}

/// The view's UI code over every piece, without a GPU: the catalog is read once on the second frame, every piece of
/// every environment is selected (and turned) and drawn a frame each, in both browse modes and another language;
/// nothing panics and every selection builds.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ui_runs_over_every_piece_without_gpu() {
    let mut view = open_view(None);
    let mut w = crate::test_ui::Window::new(None, [1280, 2400]);
    let mut frame = |view: &mut super::BlocksView| {
        w.frame(Vec::new(), |ui| crate::viewers::SourceView::ui(view, ui));
        // Nothing meant for people who know the files is in front.
        for word in [
            "0x",
            "_low",
            "TopFolder",
            "TP_",
            "TPV_",
            "unk_",
            "ShopLocks",
            "hunk",
            ".nsbmd",
            ".hzc",
            "rigger",
        ] {
            assert!(!w.text.contains(word), "{word} in:\n{}", w.text);
        }
        // The collapsed sections run their code too.
        w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
        w.frame(Vec::new(), |ui| crate::viewers::SourceView::ui(view, ui));
        w.ctx.memory_mut(|m| m.set_everything_is_visible(false));
        w.text.clone()
    };
    assert!(matches!(view.state, super::DataState::NotRead));
    let start = std::time::Instant::now();
    frame(&mut view);
    eprintln!("catalog and texts read in {:?}", start.elapsed());
    assert!(matches!(view.state, super::DataState::Ready(_)));
    let mut selected = 0;
    // Where a shop block's internal names went.
    view.select(0xaa);
    let text = frame(&mut view);
    for word in [
        "ShopLocks.blockLocks[0]",
        "TP_SpecialMetalSculpture1",
        "0xaa",
    ] {
        assert!(text.contains(word), "{word} not in:\n{text}");
    }
    // A model that cannot be converted: said in plain words, and why in the technical details.
    if let Some(v) = &mut view.view {
        v.adapted = Err("made up".into());
    }
    let text = frame(&mut view);
    assert!(
        text.contains("Parts of this block could not be shown"),
        "{text}"
    );
    assert!(
        text.contains("The model cannot be converted: made up"),
        "{text}"
    );
    view.placement = None;
    assert!(view.browse == super::Browse::All, "opens on all blocks");
    let mut pictures = 0;
    for (k, env) in Environment::ALL.into_iter().enumerate() {
        view.env = env;
        view.browse = if k == 1 {
            super::Browse::All
        } else {
            super::Browse::Folders
        };
        if k == 2 {
            view.language = tmds_core::strings::Language::Fr;
        }
        frame(&mut view);
        assert_eq!(view.rows_for, Some((env, view.language)));
        // The editor's small pictures: every block but Rally's pillar parts has one.
        let icons = view.icons.as_ref().expect("read with the list");
        assert_eq!((icons.env, &icons.error), (env, &None));
        let with = view.rows.iter().filter(|r| icons.get(r.id).is_some());
        pictures += with.count();
        for r in view.rows.iter().filter(|r| icons.get(r.id).is_none()) {
            assert!(r.secondary.contains("part of a pillar"), "{r:?}");
        }
        // Exactly those say so in the details.
        if let super::DataState::Ready(data) = &view.state {
            for (id, piece) in &data.catalog.env(env).pieces {
                let said = super::picture_note(piece).is_some();
                assert_eq!(said, icons.get(*id).is_none(), "{env:?} {id}");
            }
        }
        // D3: after switching the list to another environment, the heading still names the selected piece of
        // its own environment.
        if let (Some(p), super::DataState::Ready(data)) = (view.placement, &view.state) {
            assert_ne!(p.env, env);
            let want =
                scene::heading_row(&data.catalog.envs, &p, None).map(|r| (r.id, r.secondary));
            assert_eq!(
                view.heading.as_ref().map(|r| (r.id, r.secondary.clone())),
                want
            );
        }
        let ids: Vec<u8> = view.rows.iter().map(|r| r.id).collect();
        for id in ids {
            view.select(id);
            assert!(
                view.view.is_some(),
                "{env:?} 0x{id:02x}: {:?}",
                view.view_error
            );
            frame(&mut view);
            if let Some(mut p) = view.placement {
                p.rotation = (p.rotation + 1) % 4;
                view.place(p, false);
                frame(&mut view);
            }
            selected += 1;
        }
    }
    assert_eq!((selected, pictures), (402, 314));
    // They are made once, and freed with the view.
    let id = |v: &super::BlocksView| Some(v.icons.as_ref()?.get(1)?.0);
    let before = id(&view);
    frame(&mut view);
    assert!(before.is_some() && id(&view) == before);
    crate::viewers::SourceView::hide(&mut view);
    assert!(view.icons.is_none());
    let start = std::time::Instant::now();
    view.refresh_icons(&eframe::egui::Context::default());
    eprintln!("small pictures of one environment: {:?}", start.elapsed());
}

/// The view as the app runs it, on the GPU: a target, a model and lines that cannot be allocated.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_view_leaves_out_what_does_not_fit() {
    use std::rc::Rc;
    let Some(shared) = gpu("the_view_leaves_out_what_does_not_fit") else {
        return;
    };
    let mut w = crate::test_ui::Window::new(Some(&shared), [1280, 800]);
    let mut v = open_view(w.render_state.clone());
    let ui = |v: &mut super::BlocksView, ui: &mut eframe::egui::Ui| {
        crate::viewers::SourceView::ui(v, ui);
    };
    crate::viewers::SourceView::select(&mut v, "sta/0x07").expect("selects");
    let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
    w.check_late_target_failure(&gpu, |u| ui(&mut v, u));

    // The model and one kind of lines fail; the others stay, and so do the messages.
    let model = v
        .gpu
        .as_ref()
        .and_then(|g| g.model.as_ref())
        .expect("a model");
    assert!(model.triangle_count() > 0);
    model.work().fail("no memory".into());
    let grid = v.overlays[super::FOOTPRINT].as_ref().expect("lines");
    grid.work().fail("no memory".into());
    for _ in 0..4 {
        w.frame(Vec::new(), |u| ui(&mut v, u));
        assert!(
            w.text
                .contains("The block's model cannot be shown: no memory")
        );
        assert!(w.text.contains("Some lines cannot be shown: no memory"));
    }
    let model = v
        .gpu
        .as_ref()
        .and_then(|g| g.model.as_ref())
        .expect("the empty one");
    assert_eq!(model.triangle_count(), 0);
    let there = v.overlays.each_ref().map(Option::is_some);
    assert_eq!(there, [false, true, true]);
    assert!(!w.text.contains("the box you place it by"), "{}", w.text);
    assert!(w.text.contains("finish line"));
    assert!(v.gpu.as_ref().is_some_and(|g| g.errors().is_empty()));

    // Another block starts afresh.
    crate::viewers::SourceView::select(&mut v, "sta/0xaa").expect("selects");
    for _ in 0..2 {
        w.frame(Vec::new(), |u| ui(&mut v, u));
    }
    assert!(!w.text.contains("cannot be shown"), "{}", w.text);
    assert!(v.overlays.iter().all(Option::is_some));
    assert_eq!(gpu.health.take_errors(), (Vec::new(), 0));
}

/// On a phone the buttons of the panels stay within reach.
#[test]
#[ignore = "needs TMDS_ROM"]
fn side_panels_open_and_close_in_a_small_window() {
    use crate::viewers::SourceView;
    let mut w = crate::test_ui::Window::new(None, [390, 700]);
    let mut v = open_view(None);
    SourceView::select(&mut v, "sta/0x07").expect("selects");
    let texts = ["Names in", "More options", "Space it takes"];
    w.check_side_panels(&mut v, |v, p| v.panels = Some(p), texts);
    // Choosing a block in the list that covers the picture shows it, also the one that is open already.
    w.size = [390, 700];
    v.panels = None;
    for _ in 0..2 {
        w.frame(Vec::new(), |ui| v.ui(ui));
    }
    let title = v.heading.as_ref().expect("a block").title.clone();
    v.placement = None;
    for what in ["another", "the open one"] {
        w.click("List", |ui| v.ui(ui));
        assert!(w.find("Space it takes").is_none(), "{what}: the list");
        w.click(&title, |ui| v.ui(ui));
        w.frame(Vec::new(), |ui| v.ui(ui));
        assert_eq!(v.placement.map(|p| p.id), Some(7), "{what}");
        assert!(w.find("Space it takes").is_some(), "{what}: {}", w.text);
    }
    // With nothing chosen there are buttons, too.
    v.placement = None;
    w.size = [390, 700];
    for _ in 0..2 {
        w.frame(Vec::new(), |ui| v.ui(ui));
    }
    w.click("List", |ui| v.ui(ui));
    assert!(w.find("Names in").is_some(), "{}", w.text);
}

/// Pieces for the GPU test and the review renders: (environment, id) picked by what they show.
fn showcase() -> Vec<(Environment, u8, &'static str)> {
    let c = corpus();
    let mut out: Vec<(Environment, u8, &'static str)> = Vec::new();
    // The Stadium finish (1 × 2 × 1, grid byte 3, finish trigger).
    out.push((Environment::Stadium, 7, "sta_finish"));
    // A Stadium checkpoint (trigger), a multi-cell curve, a shape with holes, a raised Rally piece.
    let sta = c.catalog.env(Environment::Stadium);
    if let Some(&id) = sta
        .roles
        .checkpoint
        .iter()
        .find(|id| sta.pieces.contains_key(id))
    {
        out.push((Environment::Stadium, id, "sta_checkpoint"));
    }
    let pick = |env: Environment, f: &dyn Fn(&Piece) -> bool| {
        c.catalog
            .env(env)
            .pieces_in_walk_order()
            .into_iter()
            .find(|p| f(p))
            .map(|p| p.id)
    };
    if let Some(id) = pick(Environment::Stadium, &|p| {
        c.catalog
            .shape(p)
            .is_some_and(|s| s.sx() == 2 && s.sz() == 2)
    }) {
        out.push((Environment::Stadium, id, "sta_2x2"));
    }
    for env in Environment::ALL {
        if let Some(id) = pick(env, &|p| c.catalog.shape(p).is_some_and(|s| s.has_holes())) {
            out.push((env, id, "holes"));
            break;
        }
    }
    out
}

/// Renders a view as the viewer does: model with its transform, the three overlays on top.
fn render(renderer: &mut Renderer, v: &PieceView, w: u32, h: u32, overlays: bool) -> RgbaImage {
    let a = v.adapted.as_ref().expect("adapted");
    let model = renderer.upload(&a.model).expect("upload");
    let gpu_overlays: Vec<_> = [
        Some(&v.footprint),
        v.collision.as_ref().ok(),
        Some(&v.triggers),
    ]
    .into_iter()
    .flatten()
    .map(|o| renderer.upload_overlay(o).expect("overlay"))
    .collect();
    let target = renderer.create_target(w, h).expect("target");
    let orbit = Orbit::fitted(v.bounds);
    let mut s = scene_for(&race(), orbit.camera(), ViewMode::Shaded, Wireframe::Off);
    s.model = v.transform;
    let inv = scene::inverse_matrix(&v.transform);
    let draws: Vec<OverlayDraw<'_>> = if overlays {
        gpu_overlays
            .iter()
            .enumerate()
            .map(|(i, g)| OverlayDraw {
                overlay: g,
                // Footprint and triggers are in piece space; the collision mesh is in model space.
                matrix: if i == 1 && v.collision.is_ok() {
                    tmds_render::math::IDENTITY4
                } else {
                    inv
                },
                depth_test: false,
            })
            .collect()
    } else {
        Vec::new()
    };
    renderer
        .render_with_overlays(&target, &model, &s, &draws)
        .expect("render");
    let img = pollster::block_on(renderer.read_rgba(&target)).expect("readback");
    assert_eq!(renderer.take_error(), None, "GPU error");
    img
}

fn count_colour(img: &RgbaImage, c: [u8; 4]) -> usize {
    img.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[..3] == c[..3])
        .count()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn piece_views_render_headless() {
    corpus();
    let Some(shared) = gpu("piece_views_render_headless") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    for (env, id, label) in showcase() {
        let v = build(
            Placement {
                env,
                id,
                variant: Variant::Ground,
                low: false,
                rotation: 1,
            },
            &mut AdaptCache::default(),
        );
        let plain = render(&mut renderer, &v, 160, 120, false);
        let img = render(&mut renderer, &v, 160, 120, true);
        assert!(!img.is_uniform(), "{label}: one colour");
        let distinct: HashSet<&[u8; 4]> = img.rgba.as_chunks::<4>().0.iter().collect();
        let cells =
            count_colour(&img, scene::OCCUPIED_COLOR) + count_colour(&img, scene::ORIGIN_COLOR);
        eprintln!(
            "{label} ({env:?} 0x{id:02x}): {} colours, {cells} footprint pixels, {} pixels differ from the model alone",
            distinct.len(),
            img.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(plain.rgba.as_chunks::<4>().0)
                .filter(|(a, b)| a != b)
                .count()
        );
        assert!(
            distinct.len() > 8,
            "{label}: only {} colours",
            distinct.len()
        );
        assert!(cells > 20, "{label}: footprint not drawn ({cells} pixels)");
        assert_ne!(img.rgba, plain.rgba, "{label}: overlays changed nothing");
    }
}

/// Writes review renders (640×480, rotation 1, overlays on top) to `TMDS_RENDER_DIR`, which must be outside the
/// repository: `cargo test -p tmds-app --features review-renders -- --ignored write_block_review_renders`.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_block_review_renders() {
    corpus();
    let dir = match std::env::var_os("TMDS_RENDER_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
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
    let Some(shared) = gpu("write_block_review_renders") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    for (env, id, label) in showcase() {
        let v = build(
            Placement {
                env,
                id,
                variant: Variant::Ground,
                low: false,
                rotation: 1,
            },
            &mut AdaptCache::default(),
        );
        let img = render(&mut renderer, &v, 640, 480, true);
        let file = dir.join(format!(
            "block_{}_{id:02x}_{label}_rot1.png",
            env.short_name().to_ascii_lowercase()
        ));
        std::fs::write(&file, img.to_png().expect("png")).expect("write");
        println!("{}", file.display());
    }
}
