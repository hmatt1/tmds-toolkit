//! Headless renders of whole scenes (no ROM data): many instances of uploaded models in one frame with one depth
//! buffer, per-instance materials, translucency in submission order, the limits, determinism, and what a track
//! adds (`docs/formats/tracks.md` §4: the sky centred under the camera and unfogged, the code-drawn ground plane,
//! the race lights following the camera). Skipped with a loud message when the machine has no GPU adapter (fails
//! instead with `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::gpu;
use tmds_render::math::{IDENTITY3, look_at, mul4, perspective, transform_point, translate4};
use tmds_render::presets::{self, Preset, RaceConfig};
use tmds_render::track;
use tmds_render::{
    Camera, DrawInstance, GpuModel, LineOverlay, Material, Mesh, ModelTransform, OffscreenTarget,
    OverlayDraw, Primitive, PrimitiveKind, RenderError, RenderModel, Renderer, Rgb5, RgbaImage,
    RgbaTexture, Scene, Vertex, limits,
};

const SIZE: u32 = 128;

fn camera(eye: [f32; 3], target: [f32; 3]) -> Camera {
    Camera {
        eye,
        target,
        up: [0.0, 1.0, 0.0],
        fov_y: 45f32.to_radians(),
        near: 0.1,
        far: 100.0,
    }
}

/// Pixel of a world point (square target).
fn project(c: &Camera, p: [f32; 3]) -> (u32, u32) {
    let vp = mul4(
        &look_at(c.eye, c.target, c.up),
        &perspective(c.fov_y, 1.0, c.near, c.far),
    );
    let q = transform_point(p, &vp);
    let (x, y) = (q[0] / q[3], q[1] / q[3]);
    (
        ((x + 1.0) * 0.5 * SIZE as f32) as u32,
        ((1.0 - y) * 0.5 * SIZE as f32) as u32,
    )
}

/// A 5-bit channel as the target stores it: 6-bit expansion, then /63 to 8 bits.
fn px8(c: u8) -> u8 {
    let c6: f32 = if c > 0 { 2.0 * f32::from(c) + 1.0 } else { 0.0 };
    (c6 / 63.0 * 255.0).round() as u8
}

fn rgb8(c: Rgb5) -> [u8; 3] {
    [px8(c.r), px8(c.g), px8(c.b)]
}

fn close(px: [u8; 4], want: [u8; 3], tol: u8, what: &str) {
    for i in 0..3 {
        assert!(
            px[i].abs_diff(want[i]) <= tol,
            "{what}: got {px:?}, want {want:?} (±{tol})"
        );
    }
}

fn pixel(img: &RgbaImage, c: &Camera, p: [f32; 3]) -> [u8; 4] {
    let (x, y) = project(c, p);
    img.pixel(x, y).expect("pixel inside the image")
}

/// An unlit material whose diffuse is the vertex colour (vertices send no colour).
fn flat(name: &str, color: Rgb5) -> Material {
    Material {
        name: name.into(),
        diffuse: color,
        vertex_color: true,
        light_mask: 0,
        ..Material::default()
    }
}

/// A counter-clockwise quad facing +z, x and y in −0.5..0.5, at z = 0.
fn unit_quad(material: Material) -> RenderModel {
    let v = |x: f32, y: f32| Vertex {
        position: [x, y, 0.0],
        ..Vertex::default()
    };
    RenderModel {
        meshes: vec![Mesh {
            material: 0,
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices: vec![v(-0.5, -0.5), v(0.5, -0.5), v(0.5, 0.5), v(-0.5, 0.5)],
            }],
            ..Mesh::default()
        }],
        materials: vec![material],
        textures: Vec::new(),
    }
}

fn place(translation: [f32; 3], scale: f32) -> ModelTransform {
    ModelTransform {
        rotation: IDENTITY3,
        translation,
        scale: [scale; 3],
        swap_culling: false,
    }
}

fn draw(
    renderer: &mut Renderer,
    target: &OffscreenTarget,
    instances: &[DrawInstance<'_>],
    scene: &Scene,
) -> RgbaImage {
    renderer
        .render_scene(target, instances, scene, &[])
        .expect("render");
    let img = pollster::block_on(renderer.read_rgba(target)).expect("readback");
    assert_eq!(renderer.take_error(), None, "GPU error during the frame");
    img
}

const GRID: usize = 16;

fn grid_color(i: usize, j: usize) -> Rgb5 {
    Rgb5::new(
        (2 * i + 1) as u8,
        (2 * j + 1) as u8,
        ((i * 7 + j * 3) % 32) as u8,
    )
}

fn grid_centre(i: usize, j: usize) -> [f32; 3] {
    [-1.5 + 0.2 * i as f32, -1.5 + 0.2 * j as f32, 0.0]
}

#[test]
fn many_instances_share_one_depth_buffer() {
    let test = "many_instances_share_one_depth_buffer";
    let Some(shared) = gpu(test) else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    let target = renderer.create_target(SIZE, SIZE).expect("target");
    // One upload, drawn 256 times with per-instance colours, plus a large blue quad behind the grid.
    let quad = renderer
        .upload(&unit_quad(flat("tile", Rgb5::WHITE)))
        .expect("upload");
    let back = renderer
        .upload(&unit_quad(flat("back", Rgb5::new(0, 0, 31))))
        .expect("upload");
    let materials: Vec<Vec<Material>> = (0..GRID * GRID)
        .map(|k| vec![flat("tile", grid_color(k / GRID, k % GRID))])
        .collect();
    let tiles: Vec<DrawInstance<'_>> = (0..GRID * GRID)
        .map(|k| DrawInstance {
            model: &quad,
            transform: place(grid_centre(k / GRID, k % GRID), 0.15),
            materials: Some(&materials[k]),
            texture: None,
            shadow: false,
            hides_ribbons: false,
            tint: [0; 4],
        })
        .collect();
    // ±1.75 at 6 units: behind the whole grid, the image corners still clear.
    let wall = DrawInstance::new(&back, place([0.0, 0.0, -1.0], 3.5));
    let cam = camera([0.0, 0.0, 5.0], [0.0; 3]);
    let scene = presets::neutral(cam);

    // The far quad drawn last, then first: the depth buffer decides, not the order.
    let mut last = tiles.clone();
    last.push(wall);
    let mut first = vec![wall];
    first.extend(tiles.iter().copied());
    let stats = tmds_render::validate_instances(&last).expect("valid");
    assert_eq!(stats.instances, GRID * GRID + 1);
    assert_eq!(stats.meshes, GRID * GRID + 1);
    let a = draw(&mut renderer, &target, &last, &scene);
    let b = draw(&mut renderer, &target, &first, &scene);
    assert!(a.rgba == b.rgba, "instance order changed opaque pixels");

    let mut checked = 0;
    for i in 0..GRID {
        for j in 0..GRID {
            close(
                pixel(&a, &cam, grid_centre(i, j)),
                rgb8(grid_color(i, j)),
                1,
                &format!("tile ({i}, {j})"),
            );
            checked += 1;
        }
    }
    assert_eq!(checked, GRID * GRID);
    // Between tiles the far quad shows.
    close(
        pixel(&a, &cam, [-1.4, -1.4, 0.0]),
        [0, 0, 255],
        1,
        "gap shows the far quad",
    );
    // Outside both: the clear colour (grey 4).
    close(a.pixel(0, 0).unwrap_or_default(), [36, 36, 36], 1, "clear");
}

/// Two overlapping translucent quads (alpha 16) from different instances: far green at z = 0, near red at
/// z = 0.5, each the same upload with its own material.
fn translucent_pair<'a>(
    quad: &'a GpuModel,
    green: &'a [Material],
    red: &'a [Material],
) -> [DrawInstance<'a>; 2] {
    [
        DrawInstance {
            model: quad,
            transform: place([0.0, 0.0, 0.0], 1.0),
            materials: Some(green),
            texture: None,
            shadow: false,
            hides_ribbons: false,
            tint: [0; 4],
        },
        DrawInstance {
            model: quad,
            transform: place([0.3, 0.3, 0.5], 1.0),
            materials: Some(red),
            texture: None,
            shadow: false,
            hides_ribbons: false,
            tint: [0; 4],
        },
    ]
}

fn translucent(color: Rgb5, id: u8) -> Vec<Material> {
    vec![Material {
        alpha: 16,
        polygon_id: id,
        ..flat("glass", color)
    }]
}

#[test]
fn translucency_keeps_the_submission_order() {
    let Some(shared) = gpu("translucency_keeps_the_submission_order") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    let target = renderer.create_target(SIZE, SIZE).expect("target");
    let quad = renderer
        .upload(&unit_quad(flat("glass", Rgb5::WHITE)))
        .expect("upload");
    let cam = camera([0.0, 0.0, 5.0], [0.0; 3]);
    let mut scene = presets::neutral(cam);
    scene.clear_color = Rgb5::BLACK;
    let green = translucent(Rgb5::new(0, 31, 0), 1);
    let red = translucent(Rgb5::new(31, 0, 0), 2);
    let pair = translucent_pair(&quad, &green, &red);
    let overlap = [0.25, 0.25, 0.5];

    // Different polygon IDs: the later one is blended over the earlier one, whichever is nearer. Its colour is
    // 255·16/31 = 131.6, the other's 255·16/31 · 15/31 = 63.7.
    let a = draw(&mut renderer, &target, &pair, &scene);
    close(pixel(&a, &cam, overlap), [132, 64, 0], 2, "far, then near");
    let reversed = [pair[1], pair[0]];
    let b = draw(&mut renderer, &target, &reversed, &scene);
    close(pixel(&b, &cam, overlap), [64, 132, 0], 2, "near, then far");
    // Only green, only red.
    close(
        pixel(&a, &cam, [-0.4, -0.4, 0.0]),
        [0, 132, 0],
        2,
        "green alone",
    );
    close(
        pixel(&a, &cam, [0.7, 0.7, 0.5]),
        [132, 0, 0],
        2,
        "red alone",
    );

    // The same polygon ID, as all of the ROM's: the second is not drawn over the first (one stencil for the frame,
    // shared by all instances), so the first submitted shows, near or far.
    let same = translucent(Rgb5::new(31, 0, 0), 1);
    let [far, near] = translucent_pair(&quad, &green, &same);
    let c = draw(&mut renderer, &target, &[near, far], &scene);
    close(pixel(&c, &cam, overlap), [132, 0, 0], 2, "near first");
    let c = draw(&mut renderer, &target, &[far, near], &scene);
    close(pixel(&c, &cam, overlap), [0, 132, 0], 2, "far first");

    // Within one model: its meshes' order.
    for near_first in [true, false] {
        let mut model = unit_quad(green[0].clone());
        model.materials.push(same[0].clone());
        let mut near = model.meshes[0].clone();
        near.material = 1;
        near.matrix = translate4([0.3, 0.3, 0.5]);
        model.meshes.insert(usize::from(!near_first), near);
        let gpu = renderer.upload(&model).expect("upload");
        renderer.render(&target, &gpu, &scene).expect("render");
        let img = pollster::block_on(renderer.read_rgba(&target)).expect("readback");
        let want = if near_first { [132, 0, 0] } else { [0, 132, 0] };
        close(pixel(&img, &cam, overlap), want, 2, "within a model");
    }
}

#[test]
fn scene_render_is_deterministic() {
    let Some(shared) = gpu("scene_render_is_deterministic") else {
        return;
    };
    let cam = camera([0.3, 0.4, 5.0], [0.0; 3]);
    let scene = presets::neutral(cam);
    let mut images = Vec::new();
    // Two frames on one renderer, one on a fresh renderer with fresh uploads.
    for fresh in [false, true] {
        let mut renderer = Renderer::new(&shared.device, &shared.queue);
        let target = renderer.create_target(SIZE, SIZE).expect("target");
        let quad = renderer
            .upload(&unit_quad(flat("tile", Rgb5::WHITE)))
            .expect("upload");
        let materials: Vec<Vec<Material>> = (0..GRID * GRID)
            .map(|k| vec![flat("tile", grid_color(k / GRID, k % GRID))])
            .collect();
        let green = translucent(Rgb5::new(0, 31, 0), 1);
        let red = translucent(Rgb5::new(31, 0, 0), 2);
        let mut list: Vec<DrawInstance<'_>> = (0..GRID * GRID)
            .map(|k| DrawInstance {
                model: &quad,
                transform: place(grid_centre(k / GRID, k % GRID), 0.15),
                materials: Some(&materials[k]),
                texture: None,
                shadow: false,
                hides_ribbons: false,
                tint: [0; 4],
            })
            .collect();
        list.extend(translucent_pair(&quad, &green, &red));
        let frames = if fresh { 1 } else { 2 };
        for _ in 0..frames {
            images.push(draw(&mut renderer, &target, &list, &scene));
        }
    }
    assert_eq!(images.len(), 3);
    assert!(!images[0].is_uniform(), "the scene drew something");
    for (k, img) in images.iter().enumerate().skip(1) {
        assert!(img.rgba == images[0].rgba, "frame {k} differs from frame 0");
    }
}

#[test]
fn scene_limits_are_checked_before_drawing() {
    let Some(shared) = gpu("scene_limits_are_checked_before_drawing") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    let target = renderer.create_target(16, 16).expect("target");
    let quad = renderer
        .upload(&unit_quad(flat("tile", Rgb5::WHITE)))
        .expect("upload");
    let scene = presets::neutral(camera([0.0, 0.0, 5.0], [0.0; 3]));
    let one = DrawInstance::new(&quad, ModelTransform::default());

    // Instance count, before anything else.
    let many = vec![one; limits::MAX_INSTANCES + 1];
    assert!(matches!(
        renderer.render_scene(&target, &many, &scene, &[]),
        Err(RenderError::TooLarge {
            what: "instances",
            ..
        })
    ));
    // At the limit it draws.
    let at_limit = vec![one; limits::MAX_INSTANCES];
    renderer
        .render_scene(&target, &at_limit, &scene, &[])
        .expect("at the instance limit");

    // Meshes over all instances: 9 × 4096 empty meshes > 2^15.
    let wide = renderer
        .upload(&RenderModel {
            meshes: vec![Mesh::default(); limits::MAX_MESHES],
            materials: vec![Material::default()],
            textures: Vec::new(),
        })
        .expect("upload");
    let n = limits::MAX_SCENE_MESHES / limits::MAX_MESHES;
    let fits = vec![DrawInstance::new(&wide, ModelTransform::default()); n];
    assert_eq!(
        tmds_render::validate_instances(&fits)
            .expect("at the mesh limit")
            .meshes,
        limits::MAX_SCENE_MESHES
    );
    renderer
        .render_scene(&target, &fits, &scene, &[])
        .expect("at the mesh limit");
    let over = vec![DrawInstance::new(&wide, ModelTransform::default()); n + 1];
    assert!(matches!(
        renderer.render_scene(&target, &over, &scene, &[]),
        Err(RenderError::TooLarge {
            what: "scene meshes",
            ..
        })
    ));

    // A material override of the wrong length; a transform that is not finite.
    let two = vec![Material::default(); 2];
    let bad = [
        one,
        DrawInstance {
            materials: Some(&two),
            texture: None,
            shadow: false,
            hides_ribbons: false,
            tint: [0; 4],
            ..one
        },
    ];
    assert!(matches!(
        renderer.render_scene(&target, &bad, &scene, &[]),
        Err(RenderError::BadInstance { instance: 1, .. })
    ));
    let nan = DrawInstance {
        transform: place([f32::NAN, 0.0, 0.0], 1.0),
        ..one
    };
    assert!(matches!(
        renderer.render_scene(&target, &[one, one, nan], &scene, &[]),
        Err(RenderError::BadInstance { instance: 2, .. })
    ));
    let inf = DrawInstance {
        transform: place([0.0; 3], f32::INFINITY),
        ..one
    };
    assert!(matches!(
        tmds_render::validate_instances(&[inf]),
        Err(RenderError::BadInstance { instance: 0, .. })
    ));

    // Overlay draws.
    let lines = renderer
        .upload_overlay(&LineOverlay::new())
        .expect("empty overlay");
    let place = |i: usize| OverlayDraw {
        matrix: tmds_render::math::translate4([i as f32, 0.0, 0.0]),
        ..OverlayDraw::new(&lines)
    };
    let most = tmds_render::overlay::limits::MAX_OVERLAY_MATRICES;
    let draws: Vec<_> = (0..=most).map(place).collect();
    assert!(matches!(
        renderer.render_scene(&target, &[one], &scene, &draws),
        Err(RenderError::TooLarge {
            what: "overlay matrices",
            ..
        })
    ));
    // An empty scene draws the clear colour.
    renderer
        .render_scene(&target, &[], &scene, &[])
        .expect("empty scene");
    let img = pollster::block_on(renderer.read_rgba(&target)).expect("readback");
    assert!(img.is_uniform());
    assert_eq!(renderer.take_error(), None);
}

/// A sky stand-in: an unlit blue box around the origin, ±600 (≈ ±1030 horizontally after the sky scale), both
/// faces drawn, no fog bit (sky materials keep none, `nds-3d.md` §10.2).
fn sky_box() -> RenderModel {
    let h = 600.0;
    let v = |x: f32, y: f32, z: f32| Vertex {
        position: [x * h, y * h, z * h],
        ..Vertex::default()
    };
    let faces = [
        [
            v(-1., -1., -1.),
            v(1., -1., -1.),
            v(1., 1., -1.),
            v(-1., 1., -1.),
        ],
        [
            v(-1., -1., 1.),
            v(1., -1., 1.),
            v(1., 1., 1.),
            v(-1., 1., 1.),
        ],
        [
            v(-1., -1., -1.),
            v(-1., 1., -1.),
            v(-1., 1., 1.),
            v(-1., -1., 1.),
        ],
        [
            v(1., -1., -1.),
            v(1., 1., -1.),
            v(1., 1., 1.),
            v(1., -1., 1.),
        ],
        [
            v(-1., 1., -1.),
            v(1., 1., -1.),
            v(1., 1., 1.),
            v(-1., 1., 1.),
        ],
    ];
    RenderModel {
        meshes: vec![Mesh {
            material: 0,
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices: faces.concat(),
            }],
            ..Mesh::default()
        }],
        materials: vec![Material {
            render_back: true,
            render_front: true,
            ..flat("sky01", Rgb5::new(0, 0, 31))
        }],
        textures: Vec::new(),
    }
}

fn race_camera(eye: [f32; 3], target: [f32; 3]) -> Camera {
    Camera {
        near: track::RACE_NEAR_CLIP,
        far: track::RACE_FAR_CLIP,
        ..camera(eye, target)
    }
}

#[test]
fn track_scene_draws_sky_and_ground() {
    let Some(shared) = gpu("track_scene_draws_sky_and_ground") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    let target = renderer.create_target(SIZE, SIZE).expect("target");
    let ground_color = Rgb5::new(10, 20, 30);
    let white = RgbaTexture {
        name: "grass".into(),
        width: 8,
        height: 8,
        rgba: vec![255; 8 * 8 * 4],
    };
    let ground = renderer
        .upload(&track::ground_model(Some(white), ground_color))
        .expect("ground");
    let sky = renderer.upload(&sky_box()).expect("sky");
    let config = RaceConfig::default();
    let preset = Preset::Race(config);

    let mut checked = 0;
    // The camera anywhere over the track, and far outside it: the sky follows it.
    for eye in [[320.0, 2.0, 400.0], [-200.0, 2.0, 900.0]] {
        // Pitched 14° down: the top of the image (8.5° up) is sky, the ground 4 units ahead is in view.
        let look = [eye[0], 1.0, eye[2] - 4.0];
        let cam = race_camera(eye, look);
        let mut scene = preset.scene(cam);
        preset.update(&mut scene);
        // Draw order: ground (4), sky (11).
        let list = [
            DrawInstance::new(&ground, track::ground_transform(eye[1])),
            DrawInstance::new(&sky, track::sky_transform(eye, 0, 4096)),
        ];
        let img = draw(&mut renderer, &target, &list, &scene);
        // Near ground: the ground colour (white texels modulate to it), fog negligible at ~4.5 units.
        close(
            pixel(&img, &cam, [eye[0], 0.025, eye[2] - 4.0]),
            rgb8(ground_color),
            3,
            "near ground",
        );
        // Top of the image: the sky, unfogged although ~1000 units away.
        close(
            img.pixel(SIZE / 2, 2).unwrap_or_default(),
            [0, 0, 255],
            1,
            "sky",
        );
        checked += 1;

        // Looking level: just below the horizon the far ground is fogged towards grey 16 (6-bit 33), its blue
        // pulled down from 61; just above it the sky (behind the ground, not hiding it).
        let level = race_camera(eye, [eye[0], eye[1], eye[2] - 100.0]);
        let mut scene = preset.scene(level);
        preset.update(&mut scene);
        let img = draw(&mut renderer, &target, &list, &scene);
        let far = img.pixel(SIZE / 2, SIZE / 2 + 2).unwrap_or_default();
        let near = img.pixel(SIZE / 2, SIZE - 1).unwrap_or_default();
        assert!(
            far[2] + 10 < near[2] && far[0] > near[0],
            "far ground fogged: far {far:?}, near {near:?}"
        );
        close(
            img.pixel(SIZE / 2, SIZE / 2 - 3).unwrap_or_default(),
            [0, 0, 255],
            1,
            "sky above the horizon",
        );
    }
    assert_eq!(checked, 2);

    // A high camera sinks the plane by 2 units (ground_transform), still drawn below the camera.
    let eye = [320.0, 50.0, 400.0];
    let cam = race_camera(eye, [320.0, 0.0, 390.0]);
    let mut scene = preset.scene(cam);
    preset.update(&mut scene);
    let list = [
        DrawInstance::new(&ground, track::ground_transform(eye[1])),
        DrawInstance::new(&sky, track::sky_transform(eye, 0, 4096)),
    ];
    let img = draw(&mut renderer, &target, &list, &scene);
    let centre = img.pixel(SIZE / 2, SIZE / 2).unwrap_or_default();
    assert!(
        centre[2] > centre[0] && centre[1] > centre[0],
        "ground under a high camera: {centre:?}"
    );
}

#[test]
fn ground_sinks_under_a_high_camera() {
    // tracks.md §4.4: the plane's top is at y ≈ 0.025 for a camera up to ≈ 2.4 and at ≈ −1.975 from ≈ 10.4 up. A
    // red tile lying at y = −1 is therefore hidden by the plane at its low-camera height and shows above the sunk
    // plane; one at y = −3 is hidden either way. Same high camera for all: only the ground's transform differs.
    let Some(shared) = gpu("ground_sinks_under_a_high_camera") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    let target = renderer.create_target(SIZE, SIZE).expect("target");
    let ground_color = Rgb5::new(0, 31, 0);
    let ground = renderer
        .upload(&track::ground_model(None, ground_color))
        .expect("ground");
    let red = Rgb5::new(31, 0, 0);
    let tile = renderer
        .upload(&unit_quad(flat("tile", red)))
        .expect("tile");
    // Lying flat, facing up: +z (the quad's normal) goes to +y.
    let lying = |y: f32| ModelTransform {
        rotation: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
        translation: [320.0, y, 320.0],
        scale: [8.0; 3],
        swap_culling: false,
    };
    let eye = [320.0, 50.0, 330.0];
    let cam = race_camera(eye, [320.0, 0.0, 320.0]);
    let mut scene = Preset::Race(RaceConfig::default()).scene(cam);
    scene.fog.enabled = false;
    let mut centre = |ground_eye_y: f32, tile_y: f32| {
        let list = [
            DrawInstance::new(&ground, track::ground_transform(ground_eye_y)),
            DrawInstance::new(&tile, lying(tile_y)),
        ];
        let img = draw(&mut renderer, &target, &list, &scene);
        img.pixel(SIZE / 2, SIZE / 2).unwrap_or_default()
    };
    close(centre(eye[1], -1.0), rgb8(red), 1, "sunk plane");
    close(centre(2.0, -1.0), rgb8(ground_color), 1, "plane not sunk");
    close(centre(eye[1], -3.0), rgb8(ground_color), 1, "below both");
}

#[test]
fn scene_overlays_are_in_world_space() {
    // `render_scene` ignores `Scene::model`, for the instances and for the overlays: a line at a world point is
    // drawn there whatever `scene.model` holds, and `OverlayDraw::matrix` moves it in world space.
    let Some(shared) = gpu("scene_overlays_are_in_world_space") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    let target = renderer.create_target(SIZE, SIZE).expect("target");
    let quad = renderer
        .upload(&unit_quad(flat("tile", Rgb5::new(0, 0, 31))))
        .expect("upload");
    let mut lines = LineOverlay::new();
    let yellow = [255, 255, 0, 255];
    lines.push([-1.0, 1.0, 0.0], [1.0, 1.0, 0.0], yellow);
    let lines = renderer.upload_overlay(&lines).expect("overlay");
    let list = [DrawInstance::new(&quad, place([0.0, 0.0, 0.0], 1.0))];
    let cam = camera([0.0, 0.0, 5.0], [0.0; 3]);
    let plain = presets::neutral(cam);
    let mut moved = plain.clone();
    moved.model = place([0.7, -0.6, 0.3], 1.8);

    let mut frame = |scene: &Scene, overlay: OverlayDraw<'_>| {
        renderer
            .render_scene(&target, &list, scene, &[overlay])
            .expect("render");
        let img = pollster::block_on(renderer.read_rgba(&target)).expect("readback");
        assert_eq!(renderer.take_error(), None, "GPU error during the frame");
        img
    };
    // The rows of the yellow pixels.
    let rows = |img: &RgbaImage| -> Vec<u32> {
        (0..SIZE)
            .filter(|&y| (0..SIZE).any(|x| img.pixel(x, y).unwrap_or_default()[..3] == yellow[..3]))
            .collect()
    };
    let a = frame(&plain, OverlayDraw::new(&lines));
    let b = frame(&moved, OverlayDraw::new(&lines));
    assert!(a.rgba == b.rgba, "scene.model changed the frame");
    let near = |rows: &[u32], y: f32| {
        let want = project(&cam, [0.0, y, 0.0]).1;
        !rows.is_empty() && rows.iter().all(|r| r.abs_diff(want) <= 1)
    };
    assert!(near(&rows(&a), 1.0), "line at y = 1: rows {:?}", rows(&a));
    let c = frame(
        &moved,
        OverlayDraw {
            matrix: translate4([0.0, -2.0, 0.0]),
            ..OverlayDraw::new(&lines)
        },
    );
    assert!(
        near(&rows(&c), -1.0),
        "moved to y = -1: rows {:?}",
        rows(&c)
    );
}

/// A wall facing +z (normal (0, 0, 1) sent with every vertex), both faces drawn, a track material: lit by lights 2
/// and 3 (mask 0xC), diffuse 31 only.
fn wall() -> RenderModel {
    let v = |x: f32, y: f32| Vertex {
        position: [x, y, 0.0],
        normal: Some([0.0, 0.0, 1.0]),
        lit: true,
        ..Vertex::default()
    };
    RenderModel {
        meshes: vec![Mesh {
            material: 0,
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices: vec![v(-1.0, -1.0), v(1.0, -1.0), v(1.0, 1.0), v(-1.0, 1.0)],
            }],
            ..Mesh::default()
        }],
        materials: vec![Material {
            name: "wall".into(),
            diffuse: Rgb5::WHITE,
            ambient: Rgb5::BLACK,
            specular: Rgb5::BLACK,
            emission: Rgb5::BLACK,
            vertex_color: false,
            shininess_table: false,
            light_mask: 0xC,
            render_back: true,
            render_front: true,
            ..Material::default()
        }],
        textures: Vec::new(),
    }
}

#[test]
fn race_lights_follow_the_camera() {
    // tracks.md §4.6: light 2 (colour 12) is re-aimed every frame from the camera's horizontal forward f:
    // normalize(f.x, −0x665, f.z); light 3 stays normalize(0x800, −0x1A65, 0x800). Facing the wall's front
    // (f = (0, 0, −1)): −L2·N = 0.9286, 12 · 31 · 0.9286 / 32 = 10.8 → 10 → 6-bit 21 → 85; light 3 is behind
    // the wall (−L3·N < 0). From behind (f = (0, 0, 1)) light 2 is behind it too: black.
    let Some(shared) = gpu("race_lights_follow_the_camera") else {
        return;
    };
    let mut renderer = Renderer::new(&shared.device, &shared.queue);
    let target = renderer.create_target(SIZE, SIZE).expect("target");
    let model = renderer.upload(&wall()).expect("upload");
    let preset = Preset::Race(RaceConfig::default());
    let front = race_camera([0.0, 0.0, 5.0], [0.0; 3]);
    let back = race_camera([0.0, 0.0, -5.0], [0.0; 3]);
    let list = [DrawInstance::new(&model, ModelTransform::default())];

    let mut scene = preset.scene(front);
    preset.update(&mut scene);
    let img = draw(&mut renderer, &target, &list, &scene);
    close(pixel(&img, &front, [0.0; 3]), [85, 85, 85], 1, "front, lit");

    // Move the camera behind without the per-frame update: the light still points the old way.
    scene.camera = back;
    let stale = draw(&mut renderer, &target, &list, &scene);
    close(
        pixel(&stale, &back, [0.0; 3]),
        [85, 85, 85],
        1,
        "behind, stale lights",
    );
    // With the update, light 2 follows the camera.
    preset.update(&mut scene);
    let img = draw(&mut renderer, &target, &list, &scene);
    close(
        pixel(&img, &back, [0.0; 3]),
        [0, 0, 0],
        0,
        "behind, lights follow",
    );
}
