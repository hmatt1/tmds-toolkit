//! Headless renders of shadow volumes and replaced textures (no ROM data): what a volume darkens and by how much
//! (`docs/formats/nds-3d.md` §11, `docs/formats/cars.md` §2.5), and one model drawn with several images. Skipped with a
//! loud message when the machine has no GPU adapter (fails instead with `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::gpu;
use tmds_render::math::{look_at, mul4, perspective, transform_point};
use tmds_render::presets;
use tmds_render::{
    Camera, DrawInstance, Fog, Material, MaterialTexture, Mesh, ModelTransform, Primitive,
    PrimitiveKind, RenderError, RenderModel, Renderer, Rgb5, RgbaImage, RgbaTexture, Scene, TexGen,
    Vertex,
};

const SIZE: u32 = 128;

fn camera() -> Camera {
    Camera {
        eye: [0.0, 8.0, 6.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        fov_y: 45f32.to_radians(),
        near: 0.1,
        far: 100.0,
    }
}

fn scene() -> Scene {
    let mut s = presets::neutral(camera());
    s.clear_color = Rgb5::BLACK;
    s
}

fn pixel(img: &RgbaImage, p: [f32; 3]) -> [u8; 3] {
    let c = camera();
    let m = mul4(
        &look_at(c.eye, c.target, c.up),
        &perspective(c.fov_y, 1.0, c.near, c.far),
    );
    let q = transform_point(p, &m);
    let at = |v: f32| ((v + 1.0) * 0.5 * SIZE as f32) as u32;
    let [r, g, b, _] = img
        .pixel(at(q[0] / q[3]), at(-q[1] / q[3]))
        .expect("inside");
    [r, g, b]
}

fn flat(id: u8) -> Material {
    Material {
        diffuse: Rgb5::WHITE,
        light_mask: 0,
        polygon_id: id,
        ..Material::default()
    }
}

fn quads(material: Material, corners: &[[[f32; 3]; 4]]) -> RenderModel {
    let v = |position| Vertex {
        position,
        ..Vertex::default()
    };
    RenderModel {
        meshes: vec![Mesh {
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices: corners.iter().flatten().map(|p| v(*p)).collect(),
            }],
            ..Mesh::default()
        }],
        materials: vec![material],
        textures: Vec::new(),
    }
}

/// A square facing up, `half` to each side.
fn floor(half: f32, y: f32, id: u8) -> RenderModel {
    let h = half;
    quads(
        flat(id),
        &[[[-h, y, h], [h, y, h], [h, y, -h], [-h, y, -h]]],
    )
}

/// A closed box with outward faces.
fn volume(lo: [f32; 3], hi: [f32; 3]) -> RenderModel {
    let p = |x: usize, y: usize, z: usize| [[lo, hi][x][0], [lo, hi][y][1], [lo, hi][z][2]];
    quads(
        flat(0),
        &[
            [p(0, 1, 1), p(1, 1, 1), p(1, 1, 0), p(0, 1, 0)],
            [p(0, 0, 0), p(1, 0, 0), p(1, 0, 1), p(0, 0, 1)],
            [p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)],
            [p(1, 0, 0), p(0, 0, 0), p(0, 1, 0), p(1, 1, 0)],
            [p(1, 0, 1), p(1, 0, 0), p(1, 1, 0), p(1, 1, 1)],
            [p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)],
        ],
    )
}

fn draw(r: &mut Renderer, list: &[DrawInstance<'_>], scene: &Scene) -> RgbaImage {
    let target = r.create_target(SIZE, SIZE).expect("target");
    r.render_scene(&target, list, scene, &[]).expect("render");
    let img = pollster::block_on(r.read_rgba(&target)).expect("readback");
    assert_eq!(r.take_error(), None, "GPU error during the frame");
    img
}

fn near(got: [u8; 3], want: u8, what: &str) {
    for c in got {
        assert!(c.abs_diff(want) <= 1, "{what}: {got:?}, want {want}");
    }
}

/// 255 · 17/32.
const DARK: u8 = 135;

#[test]
fn a_volume_darkens_what_is_inside_it_once() {
    let Some(shared) = gpu("a_volume_darkens_what_is_inside_it_once") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut up = |m: &RenderModel| r.upload(m).expect("upload");
    let ground = up(&floor(3.0, 0.0, 0));
    let low = up(&volume([-1.0, -0.5, -1.0], [1.0, 0.5, 1.0]));
    let above = up(&volume([-1.0, 0.2, -1.0], [1.0, 0.6, 1.0]));
    let below = up(&volume([-1.0, -0.6, -1.0], [1.0, -0.2, 1.0]));
    let car = up(&floor(0.4, 0.3, 2));
    let block = up(&floor(0.4, 0.3, 0));
    let cover = up(&floor(0.4, 0.4, 0));
    let place = |x: f32| ModelTransform {
        translation: [x, 0.0, 0.0],
        ..ModelTransform::default()
    };
    let at = |m, x| DrawInstance::new(m, place(x));
    let shadow = |m, x| DrawInstance {
        shadow: true,
        ..DrawInstance::new(m, place(x))
    };
    let s = scene();

    // The ground inside the volume keeps 17/32, the rest stays.
    let img = draw(&mut r, &[at(&ground, 0.0), shadow(&low, 0.0)], &s);
    near(pixel(&img, [0.5, 0.0, 0.5]), DARK, "inside");
    near(pixel(&img, [-0.9, 0.0, 0.9]), DARK, "near its edge");
    near(pixel(&img, [1.6, 0.0, 0.5]), 255, "outside");
    near(pixel(&img, [0.5, 0.0, 1.6]), 255, "in front of it");
    // A volume wholly above or below the ground darkens nothing.
    for (m, what) in [(&above, "above"), (&below, "below")] {
        let img = draw(&mut r, &[at(&ground, 0.0), shadow(m, 0.0)], &s);
        for p in [[0.0; 3], [0.5, 0.0, 0.5], [0.0, 0.0, -1.2]] {
            near(pixel(&img, p), 255, what);
        }
    }
    // What a volume below the ground has marked is not darkened by the next one, above it.
    let list = [at(&ground, 0.0), shadow(&below, 0.0), shadow(&above, 0.0)];
    let img = draw(&mut r, &list, &s);
    near(pixel(&img, [0.5, 0.0, 0.5]), 255, "below, then above");
    // Two overlapping volumes: once, as one polygon ID.
    let list = [at(&ground, 0.0), shadow(&low, 0.0), shadow(&low, 0.8)];
    let img = draw(&mut r, &list, &s);
    for x in [-0.5, 0.3, 1.5] {
        near(pixel(&img, [x, 0.0, 0.5]), DARK, "two shadows");
    }
    // Inside the volume: a car (polygon ID 2) is not darkened, another thing is, whatever the list's order.
    let img = draw(
        &mut r,
        &[shadow(&low, 0.0), at(&car, 0.0), at(&ground, 0.0)],
        &s,
    );
    near(pixel(&img, [0.0, 0.3, 0.0]), 255, "the car");
    near(pixel(&img, [0.0, 0.0, 0.8]), DARK, "the ground by it");
    let img = draw(
        &mut r,
        &[at(&ground, 0.0), at(&block, 0.0), shadow(&low, 0.0)],
        &s,
    );
    near(pixel(&img, [0.0, 0.3, 0.0]), DARK, "a block");
    // A car hidden behind something else does not protect that.
    let list = [
        at(&car, 0.0),
        at(&cover, 0.0),
        at(&ground, 0.0),
        shadow(&low, 0.0),
    ];
    let img = draw(&mut r, &list, &s);
    near(pixel(&img, [0.0, 0.4, 0.0]), DARK, "a block over the car");
    // Without anything behind it there is nothing to darken.
    let img = draw(&mut r, &[shadow(&low, 0.0)], &s);
    assert!(img.is_uniform());
}

/// A shadow and see-through surfaces over the same ground, in both orders.
#[test]
fn shadows_and_translucent_surfaces_keep_to_their_order() {
    let Some(shared) = gpu("shadows_and_translucent_surfaces_keep_to_their_order") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut up = |m: &RenderModel| r.upload(m).expect("upload");
    // Black at alpha 15: 16/31 of what is behind stays.
    let glass = |y, id| {
        let mut m = floor(0.8, y, id);
        m.materials[0].alpha = 15;
        m.materials[0].diffuse = Rgb5::BLACK;
        m
    };
    let ground = up(&floor(3.0, 0.0, 0));
    let car = up(&floor(0.4, 0.3, 2));
    let low = up(&volume([-1.0, -0.5, -1.0], [1.0, 0.5, 1.0]));
    let [pane, same, other] = [(0.8, 5), (0.9, 5), (0.9, 6)].map(|(y, id)| up(&glass(y, id)));
    let [sheen, lamp] = [2, 49].map(|id| up(&glass(0.35, id)));
    let at = |m| DrawInstance::new(m, ModelTransform::default());
    let shadow = DrawInstance {
        shadow: true,
        ..at(&low)
    };
    let s = scene();
    let through = |n: i32, dark: bool| {
        let v = 255.0 * (16.0f64 / 31.0).powi(n) * if dark { 17.0 / 32.0 } else { 1.0 };
        v.round() as u8
    };
    let p = [0.0, 0.3, 0.0];
    for (list, want, what) in [
        (
            vec![at(&ground), at(&pane), shadow],
            through(1, true),
            "pane, shadow",
        ),
        (
            vec![at(&ground), shadow, at(&pane)],
            through(1, true),
            "shadow, pane",
        ),
        // The shadow in between does not forget the pane's polygon ID, nor take it for another's.
        (
            vec![at(&ground), at(&pane), shadow, at(&same)],
            through(1, true),
            "one ID",
        ),
        (
            vec![at(&ground), at(&pane), shadow, at(&other)],
            through(2, true),
            "two IDs",
        ),
        // A see-through part of a car over its opaque body.
        (
            vec![at(&ground), at(&car), at(&sheen), shadow],
            through(1, false),
            "a car's sheen",
        ),
        (
            vec![at(&ground), at(&car), shadow, at(&sheen)],
            through(1, false),
            "sheen last",
        ),
        // A lamp has an ID of its own, so what counts is that and not the body behind it.
        (
            vec![at(&ground), at(&car), at(&lamp), shadow],
            through(1, true),
            "a car's lamp",
        ),
        (
            vec![at(&ground), at(&car), shadow, at(&lamp)],
            through(1, false),
            "lamp last",
        ),
    ] {
        let img = draw(&mut r, &list, &s);
        let [got, ..] = pixel(&img, p);
        assert!(got.abs_diff(want) <= 2, "{what}: {got}, want {want}");
    }
}

#[test]
fn fogged_ground_is_darkened_as_the_ds_does() {
    let Some(shared) = gpu("fogged_ground_is_darkened_as_the_ds_does") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut model = floor(3.0, 0.0, 0);
    model.materials[0].fog = true;
    let ground = r.upload(&model).expect("upload");
    let mut model = volume([-1.0, -0.5, -1.0], [1.0, 0.5, 1.0]);
    model.materials[0].fog = true;
    let v = r.upload(&model).expect("upload");
    let list = [
        DrawInstance::new(&ground, ModelTransform::default()),
        DrawInstance {
            shadow: true,
            ..DrawInstance::new(&v, ModelTransform::default())
        },
    ];
    // The same density everywhere: d/128 of black fog over white, then over the darkened white.
    for density in [0u8, 64, 127] {
        let mut s = scene();
        s.fog = Fog {
            enabled: true,
            color: Rgb5::WHITE,
            table: [density; 32],
            ..Fog::default()
        };
        // White fog over the darkened ground: the DS fogs the darkened pixel.
        let d = if density == 127 {
            1.0
        } else {
            f32::from(density) / 128.0
        };
        let want = 255.0 * (d + (1.0 - d) * 17.0 / 32.0);
        let img = draw(&mut r, &list, &s);
        near(
            pixel(&img, [0.5, 0.0, 0.5]),
            want.round() as u8,
            &format!("density {density}"),
        );
    }
}

#[test]
fn one_model_is_drawn_with_several_images() {
    let Some(shared) = gpu("one_model_is_drawn_with_several_images") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let image = |side: u32, rgb: [u8; 3]| RgbaTexture {
        name: "paint".into(),
        width: side,
        height: side,
        rgba: [rgb[0], rgb[1], rgb[2], 255].repeat((side * side) as usize),
    };
    let mut model = floor(0.5, 0.0, 0);
    model.textures = vec![image(8, [255, 0, 0])];
    model.materials[0].texture = Some(MaterialTexture {
        texture: 0,
        repeat_s: true,
        repeat_t: true,
        flip_s: false,
        flip_t: false,
        texgen: TexGen::None,
        matrix: tmds_render::math::IDENTITY4,
        envmap: false,
        orig_size: [8, 8],
    });
    let m = r.upload(&model).expect("upload");
    let green = r.upload_texture(&image(8, [0, 255, 0])).expect("upload");
    // Another size: coordinates are in texels.
    let blue = r.upload_texture(&image(16, [0, 0, 255])).expect("upload");
    assert_eq!(green.work().error(), None);
    let at = |x: f32, texture| DrawInstance {
        texture,
        ..DrawInstance::new(
            &m,
            ModelTransform {
                translation: [x, 0.0, 0.0],
                ..ModelTransform::default()
            },
        )
    };
    let list = [
        at(-1.2, None),
        at(0.0, Some((0, &green))),
        at(1.2, Some((0, &blue))),
    ];
    let img = draw(&mut r, &list, &scene());
    assert_eq!(pixel(&img, [-1.2, 0.0, 0.0]), [255, 0, 0]);
    assert_eq!(pixel(&img, [0.0; 3]), [0, 255, 0]);
    assert_eq!(pixel(&img, [1.2, 0.0, 0.0]), [0, 0, 255]);

    let target = r.create_target(8, 8).expect("target");
    let bad = [at(0.0, Some((1, &green)))];
    assert!(matches!(
        r.render_scene(&target, &bad, &scene(), &[]),
        Err(RenderError::BadInstance { instance: 0, .. })
    ));
    let mut short = image(8, [0; 3]);
    short.rgba.pop();
    assert!(r.upload_texture(&short).is_err());
}

/// The buffer for the per-draw uniforms is shared by every view: if a large scene cannot have a larger one, smaller
/// scenes can still be drawn.
#[test]
fn a_scene_too_large_for_the_gpu_does_not_spoil_the_next() {
    let Some(shared) = gpu("a_scene_too_large_for_the_gpu_does_not_spoil_the_next") else {
        return;
    };
    for late in [false, true] {
        let mut r = Renderer::new(&shared.device, &shared.queue);
        let m = r.upload(&floor(1.0, 0.0, 0)).expect("upload");
        let target = r.create_target(SIZE, SIZE).expect("target");
        let one = DrawInstance::new(&m, ModelTransform::default());
        let many = vec![one; 1000];
        let s = scene();
        r.render_scene(&target, &[one], &s, &[]).expect("small");
        r.simulate(late, true);
        let big = r.render_scene(&target, &many, &s, &[]);
        assert_eq!(big.is_err(), !late, "natively it is known at once");
        r.simulate(false, false);
        r.poll_errors(std::task::Waker::noop());
        let _ = r.take_error();
        // Smaller scenes are drawn. The large one is not tried again, though there is room now, until that is asked for.
        near(pixel(&draw(&mut r, &many[..1], &s), [0.0; 3]), 255, "small");
        for _ in 0..3 {
            let again = r.render_scene(&target, &many, &s, &[]);
            assert!(matches!(again, Err(RenderError::DrawBuffer(_))));
        }
        near(
            pixel(&draw(&mut r, &many[..100], &s), [0.0; 3]),
            255,
            "middling",
        );
        r.retry();
        for list in [&many[..1], &many[..]] {
            let img = draw(&mut r, list, &s);
            near(pixel(&img, [0.0; 3]), 255, "drawn again");
        }
    }
}
