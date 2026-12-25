//! Pictures of lifted blocks (`docs/studio/block-editor.md` 2), as they stand on a track of the game: `TMDS_RENDER_DIR` gets them, never the repository.

use std::rc::Rc;

use tmds_core::blocks::lift::{self, Corner, FIELDS, LookPiece, look_pieces};
use tmds_core::blocks::lift::{GroundPicture, Kind};
use tmds_core::blocks::{Ground, Grounds, Lift, change_look, lift_look};
use tmds_core::hzc::Hzc;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{collision_file, low_model, model_file};
use tmds_core::tracks::TimeOfDay;
use tmds_render::{
    MaterialTexture, Mesh, Primitive, PrimitiveKind, RenderModel, Renderer, Rgb5, RgbaTexture,
    Vertex,
};

use super::camera::Mode;
use super::rom_tests::{load_all, render_dir, view};
use super::scene::{self, Motion, Spec, Use};
use super::stage::Loaded;
use crate::viewers::SourceView;

/// The model anew, of such pieces. `paint`: for a ground its picture, cut out.
fn model(
    from: &RenderModel,
    all: &[LookPiece],
    paint: &dyn Fn(Ground) -> (GroundPicture, RgbaTexture),
) -> RenderModel {
    let (mut materials, mut textures) = (from.materials.clone(), from.textures.clone());
    let mut painted: Vec<(Ground, usize, GroundPicture)> = Vec::new();
    let mut meshes: Vec<Mesh> = from
        .meshes
        .iter()
        .map(|m| Mesh {
            material: m.material,
            billboard: m.billboard,
            ..Mesh::default()
        })
        .collect();
    for p in all {
        let has = |what: usize| p.of & what != 0;
        let vertex = |c: &Corner<{ lift::NUMBERS }>| {
            let w = |k: usize| c.with[k] as f32;
            Vertex {
                position: c.at.map(|v| v as f32 / 4096.0),
                normal: has(lift::HAS_DIRECTION)
                    .then(|| std::array::from_fn(|k| w(lift::DIRECTION + k) / 512.0)),
                lit: has(lift::IS_LIT),
                color: has(lift::HAS_COLOUR).then(|| {
                    let c = |k: usize| ((c.with[lift::COLOUR + k] + 8) / 16) as u8;
                    Rgb5::new(c(0), c(1), c(2))
                }),
                texcoord: has(lift::IS_ON_THE_PICTURE)
                    .then(|| [w(lift::ON) / 16.0, w(lift::ON + 1) / 16.0]),
            }
        };
        let mut v: Vec<Vertex> = p.corners.iter().map(vertex).collect();
        let mut mesh = p.of / 16;
        if let Some(ground) = p.ground {
            if !painted.iter().any(|q| q.0 == ground) {
                let (picture, texture) = paint(ground);
                let mut material = materials[meshes[mesh].material].clone();
                material.texture = Some(MaterialTexture {
                    texture: textures.len(),
                    repeat_s: true,
                    repeat_t: true,
                    flip_s: false,
                    flip_t: picture.is_mirrored,
                    texgen: tmds_render::TexGen::TexCoord,
                    matrix: tmds_render::math::IDENTITY4,
                    envmap: false,
                    orig_size: [texture.width, texture.height],
                });
                textures.push(texture);
                materials.push(material);
                meshes.push(Mesh {
                    material: materials.len() - 1,
                    ..Mesh::default()
                });
                painted.push((ground, meshes.len() - 1, picture));
            }
            let (_, own, picture) = painted.iter().find(|q| q.0 == ground).expect("there");
            mesh = *own;
            for (v, c) in v.iter_mut().zip(&p.corners) {
                v.texcoord = Some(picture.place(c.at, 1).map(|t| t as f32 / 16.0));
            }
        }
        let (kind, vertices) = match v.len() {
            4 => (PrimitiveKind::Quads, v),
            n => (
                PrimitiveKind::Triangles,
                (1..n - 1).flat_map(|k| [v[0], v[k], v[k + 1]]).collect(),
            ),
        };
        meshes[mesh].primitives.push(Primitive { kind, vertices });
    }
    RenderModel {
        meshes,
        materials,
        textures,
    }
}

/// The part of a picture that is repeated.
fn cut_out(model: &RenderModel, picture: &GroundPicture) -> RgbaTexture {
    let all = &model.textures;
    let whole = all
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(picture.picture));
    let names = || all.iter().map(|t| &t.name[..]).collect::<Vec<_>>();
    let whole = whole.unwrap_or_else(|| panic!("{picture:?}: {:?}", names()));
    let [x, y, w, h] = picture.part.map(usize::from);
    let row = |y: usize| {
        let from = (y * whole.width as usize + x) * 4;
        &whole.rgba[from..from + w * 4]
    };
    RgbaTexture {
        name: whole.name.clone(),
        width: w as u32,
        height: h as u32,
        rgba: (y..y + h).flat_map(row).copied().collect(),
    }
}

type Fields = fn(usize, usize) -> Option<Ground>;
/// Each ground across the road, one after the other.
const STRIPES: Fields = |i, _| {
    use Ground::{Boost, EngineOff, Grass, Gravel, Sand};
    [
        None,
        Some(Grass),
        Some(Gravel),
        Some(Sand),
        Some(Boost),
        Some(EngineOff),
        None,
        None,
    ][i]
};
/// A boost in the middle, grass and gravel in pieces beside it.
const MIXED: Fields = |i, j| match (i, j) {
    (2..=5, 3 | 4) => Some(Ground::Boost),
    (1..=3, 1 | 2) => Some(Ground::Grass),
    (4..=6, 5 | 6) => Some(Ground::Gravel),
    (6, 2) => Some(Ground::EngineOff),
    _ => None,
};
const HALF: Fields = |_, j| (j >= 4).then_some(Ground::Grass);

fn along(cm: [i16; FIELDS + 1]) -> Lift {
    of(&|i, _| cm[i])
}

fn of(cm: &dyn Fn(usize, usize) -> i16) -> Lift {
    let points = (0..=FIELDS).flat_map(|i| (0..=FIELDS).map(move |j| cm(i, j)));
    Lift::new([1, 1], &points.collect::<Vec<_>>()).expect("heights")
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_lifted_blocks() {
    let dir = render_dir();
    let Some(shared) = crate::test_gpu::gpu("write_lifted_blocks") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut v = view();
    v.aspect = 1.6;
    for env in ["sta", "des", "ral"] {
        // A plain straight with one on both sides; Rally has none like that, so any is good there.
        let names = ["easy", "medium", "hard", "extreme"].into_iter();
        let names = names.flat_map(|d| (0..5).map(move |n| format!("{env}/{d}/{n}")));
        let found = names.into_iter().find_map(|name| {
            v.select(&name).expect("the track");
            let track = v.opened.as_ref().expect("opened").track.clone();
            let all = &track.placement.pieces;
            let is_straight =
                |c: [i32; 3]| all.iter().any(|p| p.id == 2 && p.cell.map(i32::from) == c);
            let n = all.iter().position(|p| {
                let d = p.matrix.to_f64()[0].map(|v| v.round() as i32);
                let c = p.cell.map(i32::from);
                let beside = |s: i32| is_straight(std::array::from_fn(|k| c[k] + s * d[k]));
                p.id == 2 && c[1] == 0 && (env == "ral" || beside(-1) && beside(1))
            })?;
            eprintln!("piece {n} of {name}");
            Some((track, n))
        });
        let (track, n) = found.expect("a straight between straights");
        let p = &track.placement.pieces[n];
        v.time_of_day = TimeOfDay::Day;
        v.load_stage(false);
        load_all(&mut v);
        v.set_mode(Mode::Fly);
        let m = p.matrix.to_f64().map(|r| r.map(|v| v as f32));
        let at = |x: f32, y: f32, z: f32| -> [f32; 3] {
            std::array::from_fn(|k| m[3][k] + x * m[0][k] + y * m[1][k] + z * m[2][k])
        };
        let shots = [
            ("side", at(-34.0, 15.0, 36.0), at(1.0, 0.0, 0.0)),
            ("road", at(-34.0, 3.2, 0.0), at(10.0, 1.0, 0.0)),
            ("kerb", at(-2.0, 2.5, 30.0), at(0.0, 1.0, 0.0)),
            ("end", at(-24.0, 2.2, 9.0), at(-13.0, 0.0, 0.0)),
            ("far", at(-80.0, 12.0, -100.0), at(0.0, 0.0, 0.0)),
        ];
        let near = p.model.clone();
        // A pulled point takes its neighbours along; a bank has one side up.
        let pulled = |i: usize, j: usize| match (i.abs_diff(4), j.abs_diff(4)) {
            (0, 0) => 200,
            (a, b) if a.max(b) == 1 => 140 - 30 * a.min(b) as i16,
            (a, b) if a.max(b) == 2 => 50 - 20 * a.min(b) as i16,
            _ => 0,
        };
        let bank = |i: usize, j: usize| [0, 4, 12, 21, 25, 21, 12, 4, 0][i] * j as i16;
        let ready =
            |kind: Kind| Lift::new([1, 1], &kind.usual(1).heights([1, 1])).expect("heights");
        let hills = [
            ("0_flat", along([0; 9]), None),
            (
                "1_hill_1m",
                along([0, 15, 50, 85, 100, 85, 50, 15, 0]),
                None,
            ),
            (
                "2_hill_3m",
                along([0, 44, 150, 256, 300, 256, 150, 44, 0]),
                None,
            ),
            ("3_pulled_2m", of(&pulled), None),
            ("4_bank_2m", of(&bank), None),
            ("5_ramp", ready(Kind::Ramp), None),
            ("6_jump", ready(Kind::Jump), None),
            ("7_waves", ready(Kind::Waves), None),
            ("8_table", ready(Kind::Table), None),
            ("9_grounds", along([0; 9]), Some(STRIPES as Fields)),
            ("a_grounds_hill", ready(Kind::Hill), Some(MIXED as Fields)),
            ("b_grass_half", ready(Kind::Hill), Some(HALF as Fields)),
        ];
        let read = |p: &str| v.library.read(p);
        let mut converter = scene::Converter::default();
        let mut stage = v.screen.picture.shown.take().expect("complete");
        for (spec, slot) in stage.plan.specs.iter().zip(&mut stage.models) {
            let c = converter
                .convert(stage.plan.colours(), spec, &read)
                .expect("converts");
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
        let place = scene::transform(&p.matrix);
        let draw = stage
            .plan
            .draws
            .iter()
            .position(|d| {
                d.motion == Motion::Fixed(place) && d.order == super::order::Order::Piece(n)
            })
            .expect("its draw");
        let environment = track.placement.environment;
        for (name, full, fields) in hills {
            for (kind, model_name) in [("near", near.clone()), ("low", low_model(&near))] {
                let spec = Spec {
                    path: tmds_core::pieces::model_file(&model_name).to_ascii_lowercase(),
                    usage: Use::Model,
                };
                let game = converter
                    .convert(stage.plan.colours(), &spec, &read)
                    .expect("converts")
                    .model;
                let lift = full.clone();
                let lift = if kind == "low" {
                    lift.for_the_distance()
                } else {
                    lift
                };
                let bytes = read(&spec.path).expect("its file");
                let before =
                    look_pieces(&Nsbmd::parse(&bytes).expect("parses")).expect("its pieces");
                let lifted = match fields {
                    None => lift_look(&before, &lift, true),
                    Some(of) => {
                        let all: Vec<_> = (0..64).map(|n| of(n / 8, n % 8)).collect();
                        let grounds = Grounds::new([1, 1], &all).expect("fields");
                        let driven = read(&collision_file(&near)).expect("its shape");
                        let driven = Hzc::parse(&driven).expect("parses");
                        change_look(&before, &driven, &lift, (&grounds).into(), true)
                    }
                }
                .expect("few enough");
                eprintln!(
                    "{name} {kind}: {} polygons, {} before, {} of them sides",
                    lifted.len(),
                    before.len(),
                    lifted.iter().filter(|p| p.is_side).count()
                );
                let others = std::cell::RefCell::new(&mut converter);
                let paint = |ground| {
                    let picture = GroundPicture::of(environment, ground);
                    let spec = Spec {
                        path: model_file(picture.model).to_ascii_lowercase(),
                        usage: Use::Model,
                    };
                    let all = others
                        .borrow_mut()
                        .convert(stage.plan.colours(), &spec, &read);
                    (picture, cut_out(&all.expect("converts").model, &picture))
                };
                let gpu = r.upload(&model(&game, &lifted, &paint)).expect("upload");
                let old = stage.models[stage.plan.draws[draw].spec]
                    .clone()
                    .expect("loaded");
                stage.plan.specs.push(spec);
                stage.models.push(Some(Rc::new(Loaded {
                    failed: false,
                    gpu: Some(gpu),
                    lit: None,
                    bounds: old.bounds,
                    problems: Vec::new(),
                    stats: old.stats,
                })));
                stage.plan.draws[draw].spec = stage.models.len() - 1;
                for (shot, eye, target) in shots {
                    if (kind == "low") != (shot == "far") && shot != "far" {
                        continue;
                    }
                    let camera = tmds_render::Camera {
                        eye,
                        target,
                        fov_y: if shot == "far" { 0.25 } else { 0.9 },
                        ..Default::default()
                    };
                    let fit = super::fit::fit(eye, stage.world, stage.sky_radius, false);
                    let mut s = super::picture::frame_scene(
                        &stage,
                        camera,
                        fit,
                        false,
                        v.haze[Mode::Fly as usize],
                        false,
                    );
                    s.clear_alpha = 31;
                    let target = r.create_target(1280, 800).expect("target");
                    stage.set_order(eye, false);
                    let instances = stage.instances(&s.camera, None, fit.sky, Vec::new(), None);
                    r.render_scene(&target, &instances, &s, &[])
                        .expect("renders");
                    let img = pollster::block_on(r.read_rgba(&target)).expect("readback");
                    std::fs::write(
                        dir.join(format!("{env}_{shot}_{kind}_{name}.png")),
                        img.to_png().expect("png"),
                    )
                    .expect("writes");
                }
            }
        }
    }
}
