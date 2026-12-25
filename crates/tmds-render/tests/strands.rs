//! Strands: many driven lines in a few draws, looked at pixel by pixel. No ROM data. Skipped with a loud message when the machine has no GPU adapter (fails
//! instead with `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::gpu;
use tmds_render::presets;
use tmds_render::{
    Camera, DrawInstance, GpuStrands, Many, Material, Mesh, ModelTransform, OffscreenTarget,
    Primitive, PrimitiveKind, RenderModel, Renderer, Rgb5, RgbaImage, STRAND_POINTS, Scene,
    StrandLook, StrandPoint, StrandsDraw, Vertex,
};

const SIZE: u32 = 200;
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

/// Looks down at 20 x 20 u, so that 1 u is 10 pixels.
fn scene() -> Scene {
    presets::neutral(Camera {
        eye: [0.0, 100.0, 0.0],
        target: [0.0; 3],
        up: [0.0, 0.0, -1.0],
        fov_y: 2.0 * 0.1f32.atan(),
        near: 1.0,
        far: 200.0,
    })
}

fn at(x: f32, z: f32, step: f32) -> StrandPoint {
    StrandPoint {
        at: [x, 0.0, z],
        step,
    }
}

struct Stage {
    r: Renderer,
    target: OffscreenTarget,
}

impl Stage {
    fn hold(&mut self, points: &[StrandPoint], colors: &[[u8; 4]]) -> GpuStrands {
        let s = self.r.new_strands();
        assert_eq!(self.r.push_strands(&s, points, colors), points.len());
        s
    }

    fn draw(&mut self, over: &[DrawInstance<'_>], s: &[GpuStrands], look: StrandLook) -> RgbaImage {
        let strands = [StrandsDraw { strands: s, look }];
        let many = Many {
            strands: &strands,
            ..Many::default()
        };
        let drawn = self
            .r
            .render_crowd(&self.target, over, &many, &scene(), &[]);
        drawn.expect("draws");
        let img = pollster::block_on(self.r.read_rgba(&self.target)).expect("reads");
        assert_eq!(self.r.take_error(), None);
        img
    }
}

/// The pixel of a place on the ground.
fn seen(img: &RgbaImage, x: f32, z: f32) -> [u8; 3] {
    let [r, g, b, _] = img
        .pixel((100.0 + x * 10.0) as u32, (100.0 + z * 10.0) as u32)
        .expect("inside");
    [r, g, b]
}

fn stage(name: &str) -> Option<(Stage, common::Gpu)> {
    let shared = gpu(name)?;
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let target = r.create_target(SIZE, SIZE).expect("a target");
    Some((Stage { r, target }, shared))
}

#[test]
fn strands_are_drawn_where_a_car_has_driven() {
    let Some((mut s, _gpu)) = stage("strands_are_drawn_where_a_car_has_driven") else {
        return;
    };
    // One along x, which is put back from 0 to 5 at step 10, and another one below it.
    let points = [
        at(-8.0, -5.0, 0.0),
        at(0.0, -5.0, 10.0),
        at(5.0, -5.0, 10.0),
        at(8.0, -5.0, 20.0),
        at(-8.0, 5.0, 0.0),
        at(8.0, 5.0, 20.0),
    ];
    let colors = [RED, RED, RED, RED, GREEN, GREEN];
    let own = [s.hold(&points, &colors)];
    let look = StrandLook {
        width: 4.0,
        ..StrandLook::default()
    };
    let img = s.draw(&[], &own, look);
    let bare = seen(&img, 0.0, 0.0);
    assert_eq!(seen(&img, -4.0, -5.0), [255, 0, 0]);
    assert_eq!(seen(&img, 6.5, -5.0), [255, 0, 0]);
    assert_eq!(seen(&img, 4.0, 5.0), [0, 255, 0]);
    // Neither where it was put back nor from one strand to the next one.
    assert_eq!(seen(&img, 2.5, -5.0), bare);
    // It is as wide as it should be.
    let wide = (0..SIZE).filter(|y| img.pixel(60, *y).is_some_and(|p| p[0] == 255 && p[1] == 0));
    assert_eq!(wide.count(), 4);

    // Only a part of it, and then a trail that fades.
    let part = StrandLook {
        part: Some([5.0, 15.0]),
        ..look
    };
    let img = s.draw(&[], &own, part);
    assert_eq!(seen(&img, -6.0, -5.0), bare);
    assert_eq!(seen(&img, -2.0, -5.0), [255, 0, 0]);
    assert_eq!(seen(&img, 7.8, -5.0), bare);
    let trail = StrandLook {
        fades: true,
        ..part
    };
    let img = s.draw(&[], &own, trail);
    let (old, new) = (seen(&img, -3.0, 5.0), seen(&img, 3.0, 5.0));
    assert!(old[1] < new[1], "{old:?} {new:?}");

    // Other colours without the points once more.
    s.r.paint_strands(&own[0], &[GREEN; 6]);
    let img = s.draw(&[], &own, look);
    assert_eq!(seen(&img, -4.0, -5.0), [0, 255, 0]);
}

/// Where many are over each other they are denser, and what is in front of them hides them, or lets through what somebody wants.
#[test]
fn strands_get_denser_and_are_hidden() {
    let Some((mut s, _gpu)) = stage("strands_get_denser_and_are_hidden") else {
        return;
    };
    let one = [at(-8.0, 0.0, 0.0), at(8.0, 0.0, 10.0)];
    let few: Vec<StrandPoint> = one
        .into_iter()
        .chain([at(-8.0, 5.0, 0.0), at(8.0, 5.0, 9.0)])
        .collect();
    let many: Vec<StrandPoint> = few
        .iter()
        .copied()
        .chain((0..9).flat_map(|_| one))
        .collect();
    let own = [s.hold(&many, &vec![RED; many.len()])];
    let look = StrandLook {
        width: 4.0,
        opacity: 0.2,
        ..StrandLook::default()
    };
    let img = s.draw(&[], &own, look);
    assert!(seen(&img, 0.0, 0.0)[0] > seen(&img, 0.0, 5.0)[0] + 60);

    // A roof over the right half.
    let corner = |x: f32, z: f32| Vertex {
        position: [x, 1.0, z],
        ..Vertex::default()
    };
    let roof = RenderModel {
        meshes: vec![Mesh {
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices: vec![
                    corner(0.5, -9.0),
                    corner(0.5, 9.0),
                    corner(9.0, 9.0),
                    corner(9.0, -9.0),
                ],
            }],
            ..Mesh::default()
        }],
        materials: vec![Material {
            diffuse: Rgb5::new(0, 0, 20),
            light_mask: 0,
            render_back: true,
            ..Material::default()
        }],
        textures: Vec::new(),
    };
    let roof = s.r.upload(&roof).expect("uploads");
    let roof = [DrawInstance::new(&roof, ModelTransform::default())];
    let mut red = |hidden: f32| {
        let look = StrandLook {
            opacity: 1.0,
            hidden,
            ..look
        };
        let img = s.draw(&roof, &own, look);
        assert_eq!(seen(&img, -4.0, 0.0), [255, 0, 0], "beside it");
        seen(&img, 4.0, 0.0)[0]
    };
    assert_eq!(red(0.0), 0);
    assert_eq!(red(1.0), 255);
    assert!((1..255).contains(&red(0.05)));
}

/// Beside and behind the camera nothing goes wild.
#[test]
fn a_strand_past_the_camera_is_cut_off() {
    let Some((mut s, _gpu)) = stage("a_strand_past_the_camera_is_cut_off") else {
        return;
    };
    let up = |y: f32, step| StrandPoint {
        at: [3.0, y, 0.0],
        step,
    };
    let own = [s.hold(&[up(0.0, 0.0), up(150.0, 9.0), up(151.0, 10.0)], &[RED; 3])];
    let look = StrandLook {
        width: 4.0,
        ..StrandLook::default()
    };
    let img = s.draw(&[], &own, look);
    // From where it stands on the ground it goes straight outwards.
    let red = |x: u32, y: u32| img.pixel(x, y).is_some_and(|p| p[0] == 255 && p[1] == 0);
    assert!(red(190, 100));
    for y in 0..SIZE {
        for x in 0..SIZE {
            assert!(!red(x, y) || (y.abs_diff(100) <= 2 && x >= 128), "{x} {y}");
        }
    }
}

#[test]
fn a_buffer_takes_what_it_has_room_for() {
    let Some((mut s, _gpu)) = stage("a_buffer_takes_what_it_has_room_for") else {
        return;
    };
    let own = s.r.new_strands();
    let points = vec![at(0.0, 0.0, 0.0); STRAND_POINTS - 1];
    let colors = vec![RED; points.len()];
    assert_eq!(s.r.push_strands(&own, &points, &colors), points.len());
    assert_eq!(s.r.push_strands(&own, &points[..5], &colors[..5]), 1);
    assert_eq!(s.r.push_strands(&own, &points[..5], &colors[..5]), 0);
    assert_eq!(own.len(), STRAND_POINTS);
    s.draw(&[], &[own], StrandLook::default());
}
