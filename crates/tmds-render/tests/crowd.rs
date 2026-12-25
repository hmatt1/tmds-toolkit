//! Crowds: one model at many places looks as it does when each is drawn by itself, in a few draws. No ROM data. Skipped with a loud message when
//! the machine has no GPU adapter (fails instead with `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::gpu;
use tmds_render::math::{IDENTITY4, Mat3, mul3, rot_y3};
use tmds_render::presets;
use tmds_render::{
    Camera, Crowd, CrowdPlace, DrawInstance, GpuModel, Many, Material, MaterialTexture, Mesh,
    ModelTransform, OffscreenTarget, Primitive, PrimitiveKind, RenderError, RenderModel, Renderer,
    Rgb5, RgbaImage, RgbaTexture, Scene, TexGen, Vertex, Wireframe, limits,
};

const SIZE: [u32; 2] = [320, 240];

/// A roof of two sloping sides, lit and textured, that mirrors its surroundings on one of them, with a pane over it that can be seen through.
fn model() -> RenderModel {
    let v = |p: [f32; 3], normal: [f32; 3], st: [f32; 2]| Vertex {
        position: p,
        normal: Some(normal),
        lit: true,
        texcoord: Some(st),
        ..Vertex::default()
    };
    let side = |s: f32, material: usize| {
        let n = [0.6 * s, 0.8, 0.0];
        let mut corners = vec![
            v([0.0, 0.8, -1.0], n, [0.0, 0.0]),
            v([0.0, 0.8, 1.0], n, [8.0, 0.0]),
            v([1.0 * s, 0.0, 1.0], n, [8.0, 8.0]),
            v([1.0 * s, 0.0, -1.0], n, [0.0, 8.0]),
        ];
        if s < 0.0 {
            corners.reverse();
        }
        Mesh {
            material,
            // Its own matrices have to be used in a crowd as well.
            matrix: {
                let mut m = IDENTITY4;
                m[3][1] = 0.25;
                m
            },
            normal_matrix: rot_y3(0.2),
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices: corners,
            }],
            ..Mesh::default()
        }
    };
    let texture = |envmap| {
        Some(MaterialTexture {
            texture: 0,
            repeat_s: true,
            repeat_t: true,
            flip_s: false,
            flip_t: false,
            texgen: TexGen::None,
            matrix: IDENTITY4,
            envmap,
            orig_size: [8, 8],
        })
    };
    let paint = |name: &str, envmap| Material {
        name: name.into(),
        diffuse: Rgb5::new(28, 26, 20),
        texture: texture(envmap),
        ..Material::default()
    };
    let mut pane = side(1.0, 2);
    pane.matrix[3][1] = 0.6;
    let texel = |i: usize| [(i % 8 * 36) as u8, (i / 8 * 36) as u8, 160, 255];
    RenderModel {
        meshes: vec![side(1.0, 0), side(-1.0, 1), pane],
        materials: vec![
            paint("plain", false),
            paint("mirror", true),
            Material {
                alpha: 12,
                polygon_id: 9,
                ..paint("pane", false)
            },
        ],
        textures: vec![RgbaTexture {
            name: "t".into(),
            width: 8,
            height: 8,
            rgba: (0..64).flat_map(texel).collect(),
        }],
    }
}

fn scene() -> Scene {
    presets::neutral(Camera {
        eye: [3.0, 9.0, 16.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        fov_y: 45f32.to_radians(),
        near: 0.1,
        far: 100.0,
    })
}

/// In rows, no two over each other in the picture's middle, each turned another way.
fn places(n: usize) -> Vec<(Mat3, [f32; 3])> {
    let tilt: Mat3 = [[1.0, 0.0, 0.0], [0.0, 0.96, 0.28], [0.0, -0.28, 0.96]];
    let place = |i: usize| {
        let turn = mul3(&tilt, &rot_y3(i as f32 * 0.7));
        let (x, z) = ((i % 5) as f32 * 3.0 - 6.0, (i / 5) as f32 * 3.0 - 6.0);
        (turn, [x, (i % 3) as f32 * 0.3, z])
    };
    (0..n).map(place).collect()
}

fn read(r: &mut Renderer, target: &OffscreenTarget) -> RgbaImage {
    let img = pollster::block_on(r.read_rgba(target)).expect("readback");
    assert_eq!(r.take_error(), None, "GPU error during the frame");
    img
}

fn one_by_one<'a>(m: &'a GpuModel, all: &[(Mat3, [f32; 3])]) -> Vec<DrawInstance<'a>> {
    let one = |(rotation, translation): &(Mat3, [f32; 3])| {
        let at = ModelTransform {
            rotation: *rotation,
            translation: *translation,
            ..ModelTransform::default()
        };
        DrawInstance::new(m, at)
    };
    all.iter().map(one).collect()
}

fn crowd_of(all: &[(Mat3, [f32; 3])]) -> Vec<CrowdPlace> {
    all.iter().map(|(r, t)| CrowdPlace::new(r, *t)).collect()
}

/// The share of pixels that differ by more than one step of the console's colours: the card and the processor round differently now and then.
fn differ(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let pairs = a
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.rgba.as_chunks::<4>().0);
    let far = pairs.filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 9));
    far.count() as f64 / f64::from(a.width * a.height)
}

#[test]
fn a_crowd_looks_like_its_models_one_by_one() {
    let Some(shared) = gpu("a_crowd_looks_like_its_models_one_by_one") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let target = r.create_target(SIZE[0], SIZE[1]).expect("a target");
    let m = r.upload(&model()).expect("uploads");
    let all = places(25);
    let many = crowd_of(&all);
    for (what, wireframe) in [("shaded", Wireframe::Off), ("wires", Wireframe::Overlay)] {
        let mut s = scene();
        s.wireframe = wireframe;
        r.render_scene(&target, &[], &s, &[]).expect("draws");
        let empty = read(&mut r, &target);
        r.render_scene(&target, &one_by_one(&m, &all), &s, &[])
            .expect("draws");
        let want = read(&mut r, &target);
        // Some by themselves, two crowds beside each other with another one in between that has nobody.
        let crowd = |places| Crowd {
            model: &m,
            places,
            materials: None,
            texture: None,
            before: 0,
        };
        let crowds = [crowd(&many[5..12]), crowd(&[]), crowd(&many[12..])];
        let crowds = Many {
            crowds: &crowds,
            ..Many::default()
        };
        r.render_crowd(&target, &one_by_one(&m, &all[..5]), &crowds, &s, &[])
            .expect("draws");
        let got = read(&mut r, &target);
        assert!(differ(&want, &empty) > 0.1, "{what}: there is something");
        let far = differ(&want, &got);
        assert!(far < 0.004, "{what}: {far} of the pixels differ");
    }
}

/// The colour of a rank is seen, and the shape under it, too.
#[test]
fn a_tint_colours_only_its_own() {
    let Some(shared) = gpu("a_tint_colours_only_its_own") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let target = r.create_target(SIZE[0], SIZE[1]).expect("a target");
    let mut model = model();
    // Without the pane, whose colour is mixed with what is behind it.
    model.meshes.truncate(2);
    let m = r.upload(&model).expect("uploads");
    let mut many = crowd_of(&places(25));
    let mut draw = |many: &[CrowdPlace]| {
        let crowd = Crowd {
            model: &m,
            places: many,
            materials: None,
            texture: None,
            before: usize::MAX,
        };
        let crowd = Many {
            crowds: &[crowd],
            ..Many::default()
        };
        r.render_crowd(&target, &[], &crowd, &scene(), &[])
            .expect("draws");
        read(&mut r, &target)
    };
    let plain = draw(&many);
    many[12] = many[12].tinted([255, 0, 0], 255);
    let one = draw(&many);
    let changed: Vec<[u8; 4]> = plain
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(one.rgba.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .map(|(_, b)| *b)
        .collect();
    let share = changed.len() as f64 / f64::from(SIZE[0] * SIZE[1]);
    assert!((0.002..0.05).contains(&share), "only one of them: {share}");
    assert!(
        changed.iter().all(|p| p[0] > 80 && p[1] < 5 && p[2] < 5),
        "red"
    );
    let shades: std::collections::BTreeSet<u8> = changed.iter().map(|p| p[0]).collect();
    assert!(shades.len() > 1, "its two sides are not the same");
}

#[test]
fn what_cannot_be_drawn_is_refused_first() {
    let Some(shared) = gpu("what_cannot_be_drawn_is_refused_first") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let target = r.create_target(16, 16).expect("a target");
    let m = r.upload(&model()).expect("uploads");
    let mut turned = model();
    turned.meshes[0].billboard = true;
    let turned = r.upload(&turned).expect("uploads");
    let one = crowd_of(&places(1));
    let good = Crowd {
        model: &m,
        places: &one,
        materials: None,
        texture: None,
        before: 0,
    };
    let mut draw = |c: Crowd<'_>| {
        let crowds = Many {
            crowds: &[c],
            ..Many::default()
        };
        r.render_crowd(&target, &[], &crowds, &scene(), &[])
    };
    let most = vec![one[0]; limits::MAX_CROWD_PLACES];
    assert!(
        draw(Crowd {
            places: &most,
            ..good
        })
        .is_ok()
    );
    let over = vec![one[0]; limits::MAX_CROWD_PLACES + 1];
    assert!(matches!(
        draw(Crowd {
            places: &over,
            ..good
        }),
        Err(RenderError::TooLarge { .. })
    ));
    let nowhere = [CrowdPlace::new(&rot_y3(0.0), [f32::NAN, 0.0, 0.0])];
    let few = [Material::default()];
    for bad in [
        Crowd {
            places: &nowhere,
            ..good
        },
        Crowd {
            materials: Some(&few),
            ..good
        },
        Crowd {
            model: &turned,
            ..good
        },
    ] {
        assert!(matches!(draw(bad), Err(RenderError::BadInstance { .. })));
    }
}
