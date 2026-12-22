//! Headless render of a synthetic model (no ROM data), checking pixels against values worked out
//! from `docs/formats/nds-3d.md`. Skipped with a loud message when the machine has no GPU adapter.
//! Native only (blocks on the GPU with `pollster`).
#![cfg(not(target_arch = "wasm32"))]

use tmds_render::math::{look_at, mul4, perspective, transform_point};
use tmds_render::presets;
use tmds_render::wgpu;
use tmds_render::{
    Camera, Light, Material, MaterialTexture, Mesh, PolygonMode, Primitive, PrimitiveKind,
    RenderError, RenderModel, Renderer, Rgb5, RgbaImage, RgbaTexture, Scene, TexGen, Vertex,
    ViewMode, Wireframe,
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

/// Pixel of a world point.
fn project(p: [f32; 3]) -> (u32, u32) {
    let c = camera();
    let vp = mul4(
        &look_at(c.eye, c.target, c.up),
        &perspective(c.fov_y, 1.0, c.near, c.far),
    );
    let q = transform_point(p, &vp);
    let (x, y) = (q[0] / q[3], q[1] / q[3]);
    let px = ((x + 1.0) * 0.5 * SIZE as f32) as u32;
    let py = ((1.0 - y) * 0.5 * SIZE as f32) as u32;
    (px, py)
}

fn v(x: f32, y: f32, z: f32) -> Vertex {
    Vertex {
        position: [x, y, z],
        ..Vertex::default()
    }
}

/// Counter-clockwise (front-facing) quad in a z plane.
fn quad(x0: f32, x1: f32, y0: f32, y1: f32, z: f32, f: impl Fn(Vertex) -> Vertex) -> Primitive {
    Primitive {
        kind: PrimitiveKind::Quads,
        vertices: [v(x0, y0, z), v(x1, y0, z), v(x1, y1, z), v(x0, y1, z)]
            .into_iter()
            .map(f)
            .collect(),
    }
}

fn mesh(material: usize, primitives: Vec<Primitive>) -> Mesh {
    Mesh {
        material,
        primitives,
        ..Mesh::default()
    }
}

fn unlit(name: &str) -> Material {
    Material {
        name: name.into(),
        diffuse: Rgb5::WHITE,
        light_mask: 0,
        ..Material::default()
    }
}

fn model() -> RenderModel {
    // 8×8 texture: columns 0-3 blue, 4-7 green.
    let mut rgba = Vec::new();
    for _y in 0..8 {
        for x in 0..8 {
            rgba.extend_from_slice(if x < 4 {
                &[0, 0, 255, 255]
            } else {
                &[0, 255, 0, 255]
            });
        }
    }
    let texture = RgbaTexture {
        name: "halves".into(),
        width: 8,
        height: 8,
        rgba,
    };
    let red = |vx: Vertex| Vertex {
        color: Some(Rgb5::new(31, 0, 0)),
        ..vx
    };
    let lit = |vx: Vertex| Vertex {
        normal: Some([0.0, 0.0, 1.0]),
        lit: true,
        ..vx
    };
    let yellow = |vx: Vertex| Vertex {
        color: Some(Rgb5::new(31, 31, 0)),
        ..vx
    };
    // Texcoords: S 0..8 across x 0.5..1.5, T 0..8 from top (y 1.2) to bottom (y 0.2).
    let st = |vx: Vertex| Vertex {
        texcoord: Some([(vx.position[0] - 0.5) * 8.0, (1.2 - vx.position[1]) * 8.0]),
        ..vx
    };
    let mut back = quad(0.5, 1.5, -1.2, -0.2, 0.0, |x| x);
    back.vertices.reverse();

    let materials = vec![
        // 0: unlit, vertex colours.
        unlit("plain"),
        // 1: textured, modulate, white vertex colour from the diffuse.
        Material {
            texture: Some(MaterialTexture {
                texture: 0,
                repeat_s: true,
                repeat_t: true,
                flip_s: false,
                flip_t: false,
                texgen: TexGen::None,
                matrix: tmds_render::math::IDENTITY4,
                envmap: false,
                orig_size: [8, 8],
            }),
            ..unlit("textured")
        },
        // 2: lit by light 0: Lc 10, D 16, A 2, S 31 → 15 (formula::tests).
        Material {
            name: "lit".into(),
            diffuse: Rgb5::gray(16),
            ambient: Rgb5::gray(2),
            specular: Rgb5::gray(31),
            emission: Rgb5::BLACK,
            shininess_table: false,
            light_mask: 1,
            ..Material::default()
        },
        // 3: translucent white, alpha 15.
        Material {
            alpha: 15,
            ..unlit("translucent")
        },
        // 4: depth equal.
        Material {
            depth_equal: true,
            polygon_mode: PolygonMode::Modulate,
            ..unlit("decal")
        },
        // 5: ENVMAP on the halves texture; no lights, emission white → vertex colour 31.
        Material {
            emission: Rgb5::WHITE,
            texture: Some(MaterialTexture {
                texture: 0,
                repeat_s: true,
                repeat_t: true,
                flip_s: false,
                flip_t: false,
                texgen: TexGen::None,
                matrix: tmds_render::math::IDENTITY4,
                envmap: true,
                orig_size: [8, 8],
            }),
            ..unlit("envmap")
        },
        // 6: toon/highlight mode, untextured.
        Material {
            polygon_mode: PolygonMode::Toon,
            ..unlit("toon")
        },
    ];
    // ENVMAP: s = w/2 + w/2·Nx. Facing the viewer → s = 4 (green); Nx = −0.9 → s = 0.4 (blue).
    let facing = |vx: Vertex| Vertex {
        normal: Some([0.0, 0.0, 1.0]),
        lit: true,
        ..vx
    };
    let left = |vx: Vertex| Vertex {
        normal: Some([-0.9, 0.0, 0.436]),
        lit: true,
        ..vx
    };
    // B11: COLOR after NORMAL: not lit, but texgen 2 still uses the normal (→ blue).
    let left_coloured = |vx: Vertex| Vertex {
        normal: Some([-0.9, 0.0, 0.436]),
        lit: false,
        color: Some(Rgb5::WHITE),
        ..vx
    };
    // B10: highlight shading, vertex colour (20, 3, 9).
    let toon_colour = |vx: Vertex| Vertex {
        color: Some(Rgb5::new(20, 3, 9)),
        ..vx
    };
    RenderModel {
        meshes: vec![
            mesh(0, vec![quad(-1.5, -0.5, 0.2, 1.2, 0.0, red)]),
            mesh(1, vec![quad(0.5, 1.5, 0.2, 1.2, 0.0, st)]),
            mesh(2, vec![quad(-1.5, -0.5, -1.2, -0.2, 0.0, lit)]),
            // Back-facing (clockwise) quad, back faces culled: not drawn.
            mesh(0, vec![back]),
            mesh(3, vec![quad(-1.2, -0.6, 0.3, 1.1, 0.5, |x| x)]),
            // On the textured quad's plane (different vertices): passes the equal test.
            mesh(4, vec![quad(1.0, 1.4, 0.3, 0.6, 0.0, yellow)]),
            // Floating in front of the red quad: fails the equal test.
            mesh(4, vec![quad(-1.45, -1.2, 0.9, 1.15, 0.3, yellow)]),
            mesh(5, vec![quad(-0.3, 0.3, 0.2, 0.6, 0.0, facing)]),
            mesh(5, vec![quad(-0.3, 0.3, -0.6, -0.2, 0.0, left)]),
            mesh(5, vec![quad(-0.3, 0.3, 0.75, 1.1, 0.0, left_coloured)]),
            mesh(6, vec![quad(-0.3, 0.3, -1.1, -0.8, 0.0, toon_colour)]),
        ],
        materials,
        textures: vec![texture],
    }
}

fn scene() -> Scene {
    let mut s = presets::neutral(camera());
    s.lights = [
        Light {
            direction: [0.0, 0.0, -1.0],
            color: Rgb5::gray(10),
        },
        Light::default(),
        Light::default(),
        Light::default(),
    ];
    s
}

fn close(px: [u8; 4], want: [u8; 3], tol: u8, what: &str) {
    for i in 0..3 {
        assert!(
            px[i].abs_diff(want[i]) <= tol,
            "{what}: got {px:?}, want {want:?} (±{tol})"
        );
    }
}

fn at(img: &RgbaImage, p: [f32; 3]) -> [u8; 4] {
    let (x, y) = project(p);
    img.pixel(x, y).expect("pixel inside the image")
}

/// A device, or `None` after a loud skip message. With `TMDS_REQUIRE_GPU=1` a missing adapter
/// fails the test instead (B14).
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

fn draw(
    renderer: &mut Renderer,
    target: &tmds_render::OffscreenTarget,
    gpu: &tmds_render::GpuModel,
    s: &Scene,
) -> RgbaImage {
    renderer.render(target, gpu, s).expect("render");
    let img = pollster::block_on(renderer.read_rgba(target)).expect("readback");
    assert_eq!(renderer.take_error(), None, "GPU error during the frame");
    img
}

#[test]
fn headless_render_matches_hand_worked_pixels() {
    let Some((device, queue)) = device("headless_render_matches_hand_worked_pixels") else {
        return;
    };
    let mut renderer = Renderer::new(&device, &queue);
    let gpu = renderer.upload(&model()).expect("upload");
    let target = renderer.create_target(SIZE, SIZE).expect("target");

    let s = scene();
    let img = draw(&mut renderer, &target, &gpu, &s);
    assert_eq!(img.rgba.len(), (SIZE * SIZE * 4) as usize);

    // Clear colour: grey 4 → 6-bit 9 → 9/63 → 36.
    let clear = [36, 36, 36];
    close(img.pixel(0, 0).unwrap_or_default(), clear, 1, "clear");
    // Red unlit quad, outside the translucent one: 63/63 → 255.
    close(
        at(&img, [-1.4, 0.3, 0.0]),
        [255, 0, 0],
        1,
        "red vertex colour",
    );
    // Texture halves, modulated with white.
    close(at(&img, [0.7, 0.9, 0.0]), [0, 0, 255], 1, "blue texels");
    close(at(&img, [1.3, 0.9, 0.0]), [0, 255, 0], 1, "green texels");
    // Lit: 5-bit 15 → 6-bit 31 → 31/63·255 = 125.5.
    close(at(&img, [-1.0, -0.7, 0.0]), [125, 125, 125], 1, "lit grey");
    // Back face culled.
    close(at(&img, [1.0, -0.7, 0.0]), clear, 1, "culled back face");
    // Translucent white (alpha 15/31) over red: g = 15/31 · 255 = 123.4.
    close(
        at(&img, [-0.9, 0.7, 0.5]),
        [255, 123, 123],
        2,
        "translucent over red",
    );
    // Depth-equal decal on the textured plane.
    close(
        at(&img, [1.2, 0.45, 0.0]),
        [255, 255, 0],
        1,
        "depth-equal decal",
    );
    // Depth-equal quad in mid-air: not drawn, the red quad shows.
    close(
        at(&img, [-1.32, 1.02, 0.3]),
        [255, 0, 0],
        1,
        "depth-equal fails in the air",
    );
    // ENVMAP sphere map.
    close(at(&img, [0.0, 0.4, 0.0]), [0, 255, 0], 1, "envmap facing");
    close(
        at(&img, [0.0, -0.4, 0.0]),
        [0, 0, 255],
        1,
        "envmap turned left",
    );
    // B11: COLOR after NORMAL keeps the normal for texgen 2.
    close(
        at(&img, [0.0, 0.9, 0.0]),
        [0, 0, 255],
        1,
        "envmap with COLOR after NORMAL",
    );

    // Fog on the red quad: W = 4, depth = 4 · 32767/100 = 1310.7; shift 1 (step 512), offset 0:
    // x = 2.56 → density 8 + 4·0.56 = 10.24 (game table 4·i). Fog blue: r = 63·(128 − 10.24)/128
    // = 57.96 → 234.6; b = 63·10.24/128 = 5.04 → 20.4.
    let mut fogged_model = model();
    fogged_model.materials[0].fog = true;
    let fog_gpu = renderer.upload(&fogged_model).expect("upload");
    let mut fog = s.clone();
    fog.fog.enabled = true;
    fog.fog.color = Rgb5::new(0, 0, 31);
    fog.fog.shift = 1;
    fog.fog.offset = 0;
    let img = draw(&mut renderer, &target, &fog_gpu, &fog);
    close(at(&img, [-1.4, 0.3, 0.0]), [235, 0, 20], 2, "fogged red");
    // Materials without the fog bit are untouched.
    close(at(&img, [1.3, 0.9, 0.0]), [0, 255, 0], 1, "unfogged green");

    // Debug view: normals of the lit quad → (0.5, 0.5, 1).
    let mut dbg = s.clone();
    dbg.view = ViewMode::Normals;
    let img = draw(&mut renderer, &target, &gpu, &dbg);
    close(
        at(&img, [-1.0, -0.7, 0.0]),
        [128, 128, 255],
        1,
        "normals view",
    );

    // Wireframe only: an edge pixel is drawn, the quad interiors are not.
    let mut wire = s.clone();
    wire.wireframe = Wireframe::Only;
    wire.wire_color = [255, 0, 255, 255];
    let img = draw(&mut renderer, &target, &gpu, &wire);
    close(at(&img, [-1.4, 0.3, 0.0]), clear, 1, "wireframe interior");
    let magenta = img
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] == 255 && p[1] == 0 && p[2] == 255)
        .count();
    assert!(magenta > 100, "wireframe drew {magenta} edge pixels");

    // B10: highlight: vertex (20, 3, 9) modulates as grey 20 (6-bit 41), then toon[20] = (0, 0, 10)
    // (6-bit 21) is added: (41, 41, 62) → (166, 166, 251).
    let mut hl = s.clone();
    hl.toon_shading = tmds_render::ToonShading::Highlight;
    hl.toon_table[20] = Rgb5::new(0, 0, 10);
    let img = draw(&mut renderer, &target, &gpu, &hl);
    close(at(&img, [0.0, -0.95, 0.0]), [166, 166, 251], 1, "highlight");
}

#[test]
fn gpu_errors_are_recorded_not_panicking() {
    // B5: an error outside the renderer's scopes reaches the installed handler instead of wgpu's
    // default (which panics on native); the renderer's own scopes stay clean.
    let Some((device, queue)) = device("gpu_errors_are_recorded_not_panicking") else {
        return;
    };
    let health = tmds_render::GpuHealth::install(&device);
    let too_big = device.limits().max_buffer_size.saturating_add(4);
    let _buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("deliberately too large"),
        size: too_big,
        usage: wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });
    let (errors, _) = health.take_errors();
    assert!(!errors.is_empty(), "the validation error was recorded");
    assert_eq!(health.device_lost(), None);
    let mut renderer = Renderer::new(&device, &queue);
    let gpu = renderer.upload(&model()).expect("upload");
    let target = renderer.create_target(16, 16).expect("target");
    let _ = draw(&mut renderer, &target, &gpu, &scene());
    let (errors, suppressed) = health.take_errors();
    assert!(errors.is_empty() && suppressed == 0, "{errors:?}");
}

#[test]
fn upload_rejects_bad_models_without_panicking() {
    let Some((device, queue)) = device("upload_rejects_bad_models_without_panicking") else {
        return;
    };
    let mut renderer = Renderer::new(&device, &queue);
    let mut m = model();
    m.meshes[0].material = 99;
    assert!(matches!(
        renderer.upload(&m),
        Err(RenderError::BadMaterial { .. })
    ));
    let mut m = model();
    m.textures[0].rgba.pop();
    assert!(matches!(
        renderer.upload(&m),
        Err(RenderError::TextureData { .. })
    ));
    let mut m = model();
    if let Some(t) = m.materials[1].texture.as_mut() {
        t.texture = 5;
    }
    assert!(matches!(
        renderer.upload(&m),
        Err(RenderError::BadTexture { .. })
    ));
    assert!(matches!(
        renderer.create_target(0, 10),
        Err(RenderError::TargetSize { .. })
    ));
}
