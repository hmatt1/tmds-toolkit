//! Headless render of line overlays over a synthetic model (no ROM data): lines show where projected, are hidden
//! behind the model when depth-tested and drawn over it otherwise, and follow the per-draw matrix. Skipped with a loud
//! message when the machine has no GPU adapter (fails instead with `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

use tmds_render::math::{IDENTITY4, look_at, mul4, perspective, transform_point, translate4};
use tmds_render::overlay::limits;
use tmds_render::presets;
use tmds_render::wgpu;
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

fn device(test: &str) -> Option<(wgpu::Device, wgpu::Queue)> {
    match pollster::block_on(tmds_render::create_device()) {
        Ok((d, q, info)) => {
            eprintln!("{test}: rendering on {} ({:?})", info.name, info.backend);
            Some((d, q))
        }
        Err(RenderError::NoAdapter(e)) => {
            assert!(
                std::env::var("TMDS_REQUIRE_GPU").as_deref() != Ok("1"),
                "{test}: TMDS_REQUIRE_GPU=1 but there is no GPU adapter ({e})"
            );
            eprintln!("\n!!!!!!!!!! SKIPPED {test}: no GPU adapter ({e}) !!!!!!!!!!\n");
            None
        }
        Err(e) => panic!("{test}: device: {e}"),
    }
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
    let Some((device, queue)) = device("overlay_lines_draw_hide_and_move") else {
        return;
    };
    let mut r = Renderer::new(&device, &queue);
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

#[test]
fn overlay_errors_are_typed() {
    let Some((device, queue)) = device("overlay_errors_are_typed") else {
        return;
    };
    let mut r = Renderer::new(&device, &queue);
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
    let many = vec![OverlayDraw::new(&gpu); limits::MAX_OVERLAY_DRAWS + 1];
    assert!(matches!(
        r.render_with_overlays(&target, &empty, &presets::neutral(camera()), &many),
        Err(RenderError::TooLarge { .. })
    ));
}
