//! Headless render of line overlays over a synthetic model (no ROM data): lines show where projected, are hidden
//! behind the model when depth-tested and drawn over it otherwise, and follow the per-draw matrix. Skipped with a loud
//! message when the machine has no GPU adapter (fails instead with `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::gpu;
use tmds_render::math::{IDENTITY4, look_at, mul4, perspective, transform_point, translate4};
use tmds_render::overlay::limits;
use tmds_render::presets;
use tmds_render::{
    Camera, LineOverlay, Material, Mesh, OverlayDraw, Primitive, PrimitiveKind, RenderError,
    RenderModel, Renderer, Rgb5, RgbaImage, Vertex,
};

const SIZE: u32 = 128;

fn camera() -> Camera {
    Camera {
        eye: [0.0, 0.0, 4.0],
        target: [0.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        fov_y: 45f32.to_radians(),
        near: 0.1,
        far: 100.0,
    }
}

fn project(p: [f32; 3]) -> (u32, u32) {
    let c = camera();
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

/// An unlit white quad at z = 0.5 covering x, y ∈ [−0.5, 0.5].
fn occluder() -> RenderModel {
    let v = |x: f32, y: f32| Vertex {
        position: [x, y, 0.5],
        color: Some(Rgb5::WHITE),
        ..Vertex::default()
    };
    RenderModel {
        meshes: vec![Mesh {
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices: vec![v(-0.5, -0.5), v(0.5, -0.5), v(0.5, 0.5), v(-0.5, 0.5)],
            }],
            ..Mesh::default()
        }],
        materials: vec![Material {
            diffuse: Rgb5::WHITE,
            light_mask: 0,
            ..Material::default()
        }],
        textures: Vec::new(),
    }
}

/// Count of pixels of exactly this colour in a small window around a projected point.
fn near(img: &RgbaImage, p: [f32; 3], rgb: [u8; 3]) -> usize {
    let (cx, cy) = project(p);
    let mut n = 0;
    for y in cy.saturating_sub(2)..=cy + 2 {
        for x in cx.saturating_sub(2)..=cx + 2 {
            if img.pixel(x, y).is_some_and(|px| px[..3] == rgb) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn overlay_lines_draw_hide_and_move() {
    let Some(shared) = gpu("overlay_lines_draw_hide_and_move") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let target = r.create_target(SIZE, SIZE).expect("target");
    let scene = presets::neutral(camera());
    let empty = r.upload(&RenderModel::default()).expect("empty model");
    let quad = r.upload(&occluder()).expect("quad");

    // A vertical red line through the quad's centre (behind it, z = 0) and a horizontal green one at y = 1.0
    // (outside the quad).
    let mut lines = LineOverlay::new();
    lines.push([0.0, -0.4, 0.0], [0.0, 0.4, 0.0], [255, 0, 0, 255]);
    lines.push([-1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [0, 255, 0, 255]);
    let gpu = r.upload_overlay(&lines).expect("upload");
    assert_eq!(gpu.line_count(), 2);

    let draw = |r: &mut Renderer, model, overlays: &[OverlayDraw<'_>]| {
        r.render_with_overlays(&target, model, &scene, overlays)
            .expect("render");
        let img = pollster::block_on(r.read_rgba(&target)).expect("readback");
        assert_eq!(r.take_error(), None, "GPU error during the frame");
        img
    };
    let red = [255, 0, 0];
    let green = [0, 255, 0];

    // Without a model: both lines show.
    let img = draw(&mut r, &empty, &[OverlayDraw::new(&gpu)]);
    assert!(near(&img, [0.0, 0.0, 0.0], red) > 0, "red line drawn");
    assert!(near(&img, [0.5, 1.0, 0.0], green) > 0, "green line drawn");

    // Depth-tested behind the quad: the red line is hidden, the green one (outside the quad) shows.
    let img = draw(&mut r, &quad, &[OverlayDraw::new(&gpu)]);
    assert_eq!(near(&img, [0.0, 0.0, 0.0], red), 0, "red line hidden");
    assert!(
        near(&img, [0.5, 1.0, 0.0], green) > 0,
        "green line still drawn"
    );

    // On top: the red line shows over the quad.
    let on_top = OverlayDraw {
        depth_test: false,
        ..OverlayDraw::new(&gpu)
    };
    let img = draw(&mut r, &quad, &[on_top]);
    assert!(near(&img, [0.0, 0.0, 0.0], red) > 0, "red line on top");

    // The per-draw matrix moves the lines: shifted down by 2, the green line is at y = −1.
    let moved = OverlayDraw {
        matrix: translate4([0.0, -2.0, 0.0]),
        ..OverlayDraw::new(&gpu)
    };
    let img = draw(&mut r, &empty, &[moved]);
    assert_eq!(near(&img, [0.5, 1.0, 0.0], green), 0);
    assert!(near(&img, [0.5, -1.0, 0.0], green) > 0, "moved line drawn");

    // Several overlays in one frame, an empty one among them.
    let nothing = r
        .upload_overlay(&LineOverlay::new())
        .expect("empty overlay");
    let img = draw(
        &mut r,
        &empty,
        &[
            OverlayDraw::new(&nothing),
            OverlayDraw::new(&gpu),
            OverlayDraw {
                matrix: IDENTITY4,
                ..moved
            },
        ],
    );
    assert!(near(&img, [0.5, 1.0, 0.0], green) > 0);
}

/// Filled triangles are seen from both sides, hide behind the model or lie over it as lines do, blend, and are drawn in their order below the lines.
#[test]
fn overlay_triangles_are_filled() {
    let Some(shared) = gpu("overlay_triangles_are_filled") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let target = r.create_target(SIZE, SIZE).expect("target");
    let mut scene = presets::neutral(camera());
    scene.clear_color = Rgb5::BLACK;
    let empty = r.upload(&RenderModel::default()).expect("empty model");
    let quad = r.upload(&occluder()).expect("quad");
    let corners = |z: f32| [[-0.4, -0.4, z], [0.4, -0.4, z], [0.0, 0.4, z]];
    let mut draw = |o: &LineOverlay, hides: bool, depth_test: bool| {
        let gpu = r.upload_overlay(o).expect("upload");
        let one = OverlayDraw {
            depth_test,
            ..OverlayDraw::new(&gpu)
        };
        let model = if hides { &quad } else { &empty };
        r.render_with_overlays(&target, model, &scene, &[one])
            .expect("render");
        let img = pollster::block_on(r.read_rgba(&target)).expect("readback");
        assert_eq!(r.take_error(), None, "GPU error during the frame");
        let (x, y) = project([0.0; 3]);
        let [r, g, b, _] = img.pixel(x, y).expect("in the picture");
        [r, g, b]
    };
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    let of = |all: &[([[f32; 3]; 3], [u8; 4])]| {
        let mut o = LineOverlay::new();
        for (corners, color) in all {
            o.fill(*corners, *color);
        }
        o
    };
    let one = of(&[(corners(0.0), [255, 0, 0, 255])]);
    assert_eq!(draw(&one, false, true), red);
    let [a, b, c] = corners(0.0);
    let turned = of(&[([a, c, b], [255, 0, 0, 255])]);
    assert_eq!(draw(&turned, false, true), red, "from behind");
    assert_eq!(draw(&one, true, true), [255; 3], "behind the model");
    assert_eq!(draw(&one, true, false), red, "over the model");
    // The later one is on top, wherever it is.
    let two = of(&[
        (corners(0.2), [255, 0, 0, 255]),
        (corners(0.0), [0, 0, 255, 255]),
    ]);
    assert_eq!(draw(&two, false, true), blue);
    let half = of(&[
        (corners(0.2), [255, 0, 0, 255]),
        (corners(0.0), [0, 0, 255, 128]),
    ]);
    let [r1, _, b1] = draw(&half, false, true);
    assert!(r1.abs_diff(127) < 3 && b1.abs_diff(128) < 3, "{r1} {b1}");
    // Lines are over them.
    let mut lined = one.clone();
    for i in -4..=4 {
        let y = i as f32 * 0.005;
        lined.push([-0.3, y, 0.0], [0.3, y, 0.0], [0, 0, 255, 255]);
    }
    assert_eq!(draw(&lined, false, true), blue);
}

#[test]
fn overlay_errors_are_typed() {
    let Some(shared) = gpu("overlay_errors_are_typed") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut bad = LineOverlay::new();
    bad.push([0.0; 3], [f32::INFINITY, 0.0, 0.0], [255; 4]);
    assert!(matches!(
        r.upload_overlay(&bad),
        Err(RenderError::BadOverlay { line: 0, .. })
    ));
    let target = r.create_target(8, 8).expect("target");
    let empty = r.upload(&RenderModel::default()).expect("empty");
    let gpu = r
        .upload_overlay(&LineOverlay::new())
        .expect("empty overlay");
    // Each in a place of its own; as many as one likes in the same place are no problem.
    let places = |n: usize| -> Vec<OverlayDraw<'_>> {
        let place = |i| OverlayDraw {
            matrix: translate4([i as f32, 0.0, 0.0]),
            ..OverlayDraw::new(&gpu)
        };
        (0..n).chain(0..n).map(place).collect()
    };
    let scene = presets::neutral(camera());
    let most = limits::MAX_OVERLAY_MATRICES;
    r.render_with_overlays(&target, &empty, &scene, &places(most))
        .expect("at the limit");
    assert!(matches!(
        r.render_with_overlays(&target, &empty, &scene, &places(most + 1)),
        Err(RenderError::TooLarge {
            what: "overlay matrices",
            ..
        })
    ));
}

/// The driven lines of hundreds of ghosts: more overlays than there are matrices, all of them seen, in and out of the model.
#[test]
fn many_overlays_in_one_space_are_all_drawn() {
    let Some(shared) = gpu("many_overlays_in_one_space_are_all_drawn") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let target = r.create_target(SIZE, SIZE).expect("target");
    let scene = presets::neutral(camera());
    let empty = r.upload(&RenderModel::default()).expect("empty model");
    const N: usize = 2 * limits::MAX_OVERLAY_MATRICES + 1;
    // Points on a grid, each in a colour of its own: only the first and the last would be seen if they shared more than the matrix.
    let at = |i: usize| {
        let (x, y) = (i % 27, i / 27);
        [x as f32 * 0.1 - 1.3, y as f32 * 0.1 - 0.95, 0.0]
    };
    let color = |i: usize| [255, (i % 256) as u8, (i / 256 * 100) as u8, 255];
    let lines: Vec<_> = (0..N)
        .map(|i| {
            let mut l = LineOverlay::new();
            let [x, y, z] = at(i);
            l.push([x - 0.03, y, z], [x + 0.03, y, z], color(i));
            r.upload_overlay(&l).expect("upload")
        })
        .collect();
    let draws: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| OverlayDraw {
            depth_test: i % 2 == 0,
            ..OverlayDraw::new(l)
        })
        .collect();
    r.render_with_overlays(&target, &empty, &scene, &draws)
        .expect("render");
    let img = pollster::block_on(r.read_rgba(&target)).expect("readback");
    assert_eq!(r.take_error(), None);
    let seen = |i: &usize| near(&img, at(*i), color(*i)[..3].try_into().expect("three")) > 0;
    assert_eq!((0..N).filter(seen).count(), N);
}
