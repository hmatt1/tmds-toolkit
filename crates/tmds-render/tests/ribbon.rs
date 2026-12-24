//! Headless render of ribbons over a synthetic model (no ROM data): their thickness, joins, ends, colours, opacity, what hides them, and what
//! is written to the GPU for a change. Skipped with a loud message when the machine has no GPU adapter (fails instead with
//! `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::gpu;
use tmds_render::math::{look_at, mul4, perspective, transform_point, translate4};
use tmds_render::ribbon::RAMP;
use tmds_render::{
    Along, Camera, DrawInstance, GpuOverlay, LineOverlay, Material, Mesh, ModelTransform,
    OverlayDraw, Primitive, PrimitiveKind, RenderModel, Renderer, Rgb5, RgbaImage, RibbonLook,
    RibbonPoint, RibbonWidth, Vertex, presets,
};

const SIZE: u32 = 256;
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLACK: [u8; 3] = [0; 3];
type P = [f32; 3];

/// Looks along -z from 4 u away: at z = 0 the picture is about 3.3 u wide.
fn front() -> Camera {
    Camera {
        eye: [0.0, 0.0, 4.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        fov_y: 45f32.to_radians(),
        near: 0.1,
        far: 100.0,
    }
}

/// Straight down from 4 u above; +x is right, -z is up in the picture.
fn above() -> Camera {
    Camera {
        eye: [0.0, 4.0, 0.0],
        up: [0.0, 0.0, -1.0],
        ..front()
    }
}

fn project(c: &Camera, p: P) -> (f32, f32) {
    let view = look_at(c.eye, c.target, c.up);
    let q = transform_point(p, &mul4(&view, &perspective(c.fov_y, 1.0, c.near, c.far)));
    let at = |v: f32| (v / q[3] + 1.0) * 0.5 * SIZE as f32;
    (at(q[0]), SIZE as f32 - at(q[1]))
}

/// Pixels per u at a distance from the camera.
fn pixels_per_u(distance: f32) -> f32 {
    SIZE as f32 / 2.0 / (45f32.to_radians() / 2.0).tan() / distance
}

/// A ribbon through these points, one step from each to the next, whose value is the step.
fn path(points: &[P], up: P) -> LineOverlay {
    let mut o = LineOverlay::new();
    for (i, w) in points.windows(2).enumerate() {
        let step = [i as f32, i as f32 + 1.0];
        let along = Along {
            up: [up; 2],
            step,
            value: step,
        };
        o.push_along(w[0], w[1], [9, 90, 200, 255], along);
    }
    o
}

const UP: P = [0.0, 1.0, 0.0];

fn colored([r, g, b]: [u8; 3], width: RibbonWidth) -> RibbonLook {
    RibbonLook {
        width,
        colors: [[r, g, b]; RAMP],
        ..RibbonLook::default()
    }
}

fn draw<'a>(overlay: &'a GpuOverlay, look: RibbonLook) -> OverlayDraw<'a> {
    draw_at(overlay, look, 0.0)
}

fn draw_at(overlay: &GpuOverlay, look: RibbonLook, clock: f32) -> OverlayDraw<'_> {
    overlay.set_look(look);
    overlay.set_clock(clock);
    OverlayDraw::new(overlay)
}

/// An unlit white quad at `z` covering x, y in [-0.5, 0.5].
fn wall(z: f32) -> RenderModel {
    let v = |x: f32, y: f32| Vertex {
        position: [x, y, z],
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

struct Studio<'g> {
    r: Renderer,
    target: tmds_render::OffscreenTarget,
    model: tmds_render::GpuModel,
    _gpu: &'g common::Gpu,
}

impl<'g> Studio<'g> {
    fn new(gpu: &'g common::Gpu, model: &RenderModel) -> Self {
        let mut r = Renderer::new(&gpu.device, &gpu.queue);
        Self {
            target: r.create_target(SIZE, SIZE).expect("target"),
            model: r.upload(model).expect("model"),
            r,
            _gpu: gpu,
        }
    }

    fn picture(&mut self, camera: Camera, draws: &[OverlayDraw<'_>]) -> RgbaImage {
        let mut scene = presets::neutral(camera);
        scene.clear_color = Rgb5::BLACK;
        self.r
            .render_with_overlays(&self.target, &self.model, &scene, draws)
            .expect("render");
        let img = pollster::block_on(self.r.read_rgba(&self.target)).expect("readback");
        assert_eq!(self.r.take_error(), None, "GPU error during the frame");
        img
    }
}

fn rgb(img: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = img.pixel(x, y).expect("inside");
    [p[0], p[1], p[2]]
}

fn at(img: &RgbaImage, c: &Camera, p: P) -> [u8; 3] {
    let (x, y) = project(c, p);
    rgb(img, x as u32, y as u32)
}

fn count(img: &RgbaImage, is: impl Fn([u8; 3]) -> bool) -> usize {
    let all = (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y)));
    all.filter(|(x, y)| is(rgb(img, *x, *y))).count()
}

/// The pixels of a column that are not the ground's.
fn thickness(img: &RgbaImage, x: u32) -> u32 {
    (0..SIZE).filter(|y| rgb(img, x, *y) != BLACK).count() as u32
}

/// Checks each pixel of the picture against its distance to the path on the screen: inside of half the width it is painted, outside it
/// is not, but for a pixel's breadth at the edge. No gap, no spike.
fn assert_covers(img: &RgbaImage, c: &Camera, points: &[P], half: f32, what: &str) {
    let on_screen: Vec<_> = points.iter().map(|p| project(c, *p)).collect();
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let far = on_screen.windows(2).map(|w| {
                let ((ax, ay), (bx, by)) = (w[0], w[1]);
                let (dx, dy) = (bx - ax, by - ay);
                let t = ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy).max(1e-9);
                let t = t.clamp(0.0, 1.0);
                (px - ax - dx * t).hypot(py - ay - dy * t)
            });
            let far = far.fold(f32::MAX, f32::min);
            let painted = rgb(img, x, y) != BLACK;
            assert!(painted || far > half - 1.0, "{what}: a gap at {x}, {y}");
            assert!(!painted || far < half + 1.0, "{what}: a spike at {x}, {y}");
        }
    }
}

#[test]
fn a_ribbon_is_as_thick_as_it_should_be() {
    let Some(gpu) = gpu("a_ribbon_is_as_thick_as_it_should_be") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    // The one half of it near, the other three times as far away.
    let straight = |z: f32| path(&[[-9.0, 0.0, z], [0.0, 0.0, z], [9.0, 0.0, z]], UP);
    let near = s.r.upload_overlay(&straight(0.0)).expect("upload");
    let far = s.r.upload_overlay(&straight(-8.0)).expect("upload");
    let mut thick = |line: &GpuOverlay, c: Camera, width| {
        let img = s.picture(c, &[draw(line, colored(RED, width))]);
        let all = (4..SIZE - 4).step_by(9).map(|x| thickness(&img, x));
        let all: Vec<u32> = all.collect();
        assert!(all.iter().all(|t| t.abs_diff(all[0]) <= 1), "{all:?}");
        all[0]
    };
    // On the screen the same at any distance; a hair line is a pixel, whatever is asked.
    for (px, want) in [(0.0, 1), (0.3, 1), (1.0, 1), (6.0, 6), (40.0, 40)] {
        for line in [&near, &far] {
            let got = thick(line, front(), RibbonWidth::Screen(px));
            assert!(got.abs_diff(want) <= 1, "{px}: {got}");
        }
    }
    // In the world it lies flat: seen from above by its width, thinner farther away, and never gone.
    let world = |width| RibbonWidth::World { width, lift: 0.0 };
    for width in [0.2, 1.0] {
        let got = thick(&near, above(), world(width)) as f32;
        let want = width * pixels_per_u(4.0);
        assert!((got - want).abs() <= 1.5, "{width}: {got} for {want}");
    }
    let high = Camera {
        eye: [0.0, 12.0, 0.0],
        ..above()
    };
    let got = thick(&near, high, world(1.0)) as f32;
    assert!((got - pixels_per_u(12.0)).abs() <= 1.5, "{got}");
    assert_eq!(thick(&near, high, world(0.001)), 1, "a hair line");
    // From its edge a flat ribbon would be nothing.
    assert_eq!(thick(&near, front(), world(1.0)), 1);
    // One that turns over on the way, so that its other face is seen at the end: as a hair line it is whole, too.
    let mut turning = path(&[[-9.0, 0.0, 0.0], [9.0, 0.0, 0.0]], UP);
    turning.along[0].up = [[0.0, 0.9, 0.4], [0.0, 0.9, -0.4]];
    let turning = s.r.upload_overlay(&turning).expect("upload");
    let img = s.picture(front(), &[draw(&turning, colored(RED, world(0.001)))]);
    let gaps = (0..SIZE).filter(|x| thickness(&img, *x) == 0);
    assert_eq!(gaps.count(), 0);
    // Lifted off the road.
    let lifted = RibbonWidth::World {
        width: 0.001,
        lift: 0.5,
    };
    let img = s.picture(front(), &[draw(&near, colored(RED, lifted))]);
    assert_eq!(at(&img, &front(), [0.3, 0.5, 0.0]), RED);
    assert_eq!(at(&img, &front(), [0.3, 0.0, 0.0]), BLACK);
}

/// Bends of every kind, thin and broad, opaque and not: painted is exactly what is near the path.
#[test]
fn joins_and_ends_have_no_gaps_and_no_spikes() {
    let Some(gpu) = gpu("joins_and_ends_have_no_gaps_and_no_spikes") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let ring = |n: usize, r: f32| -> Vec<[f32; 2]> {
        let at = |i: usize| (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
        (0..=n)
            .map(|i| [at(i).1 * r, at(i).0 * r])
            .collect::<Vec<_>>()
    };
    let paths: [(&str, Vec<[f32; 2]>); 6] = [
        ("straight", vec![[-0.8, 0.1], [0.8, 0.1]]),
        ("a right angle", vec![[-0.8, -0.6], [0.5, -0.6], [0.5, 0.7]]),
        // Nearly back where it came from: a mitre would be endless.
        (
            "a hairpin",
            vec![[-0.8, 0.0], [0.7, 0.05], [-0.8, 0.1], [0.7, 0.4]],
        ),
        ("there and back", vec![[-0.5, 0.0], [0.5, 0.0], [-0.7, 0.0]]),
        ("round", ring(48, 0.8)),
        // Tighter than the ribbon is broad, in steps shorter than that.
        ("tight", ring(20, 0.09)),
    ];
    for (name, flat) in &paths {
        let upright: Vec<P> = flat.iter().map(|[x, y]| [*x, *y, 0.0]).collect();
        let lying: Vec<P> = flat.iter().map(|[x, y]| [*x, 0.0, *y]).collect();
        let screen = s.r.upload_overlay(&path(&upright, UP)).expect("upload");
        let world = s.r.upload_overlay(&path(&lying, UP)).expect("upload");
        for opacity in [1.0, 0.5] {
            for px in [2.0, 9.0, 30.0] {
                let what = format!("{name}, {px} pixels, {opacity}");
                let look = RibbonLook {
                    opacity,
                    ..colored(RED, RibbonWidth::Screen(px))
                };
                let img = s.picture(front(), &[draw(&screen, look)]);
                assert_covers(&img, &front(), &upright, px / 2.0, &what);
                // Nothing is painted twice.
                let expected = [(255.0 * opacity) as u8, 0, 0];
                let odd = count(&img, |c| c != BLACK && c[0].abs_diff(expected[0]) > 1);
                assert_eq!(odd, 0, "{what}: darker where stretches meet");

                let width = px / pixels_per_u(4.0);
                let look = RibbonLook {
                    width: RibbonWidth::World { width, lift: 0.0 },
                    ..look
                };
                let img = s.picture(above(), &[draw(&world, look)]);
                assert_covers(&img, &above(), &lying, px / 2.0, &format!("{what}, flat"));
                let odd = count(&img, |c| c != BLACK && c[0].abs_diff(expected[0]) > 1);
                assert_eq!(odd, 0, "{what}, flat: darker where stretches meet");
            }
        }
    }
    // A jump of the recording is a gap, with an end on each side of it.
    let mut broken = path(&[[-0.8, 0.0, 0.0], [-0.3, 0.0, 0.0]], UP);
    let rest = path(&[[0.3, 0.0, 0.0], [0.8, 0.0, 0.0]], UP);
    broken.lines.extend(rest.lines);
    broken.along.extend(rest.along);
    let line = s.r.upload_overlay(&broken).expect("upload");
    let img = s.picture(
        front(),
        &[draw(&line, colored(RED, RibbonWidth::Screen(12.0)))],
    );
    assert_eq!(at(&img, &front(), [0.0; 3]), BLACK);
    for x in [-0.55, 0.55] {
        assert_eq!(at(&img, &front(), [x, 0.0, 0.0]), RED);
    }
}

/// A loop as a car drives it: the way up turns with it. From every side it is one piece, and the near strand covers the far one.
#[test]
fn a_loop_is_one_piece_from_every_side() {
    let Some(gpu) = gpu("a_loop_is_one_piece_from_every_side") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let mut o = LineOverlay::new();
    let n = 60;
    let point = |i: usize| -> (P, P) {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        // Upright in the x-y plane, moving a little to the side, as a loop does.
        let p = [a.sin() * 0.8, -a.cos() * 0.8, i as f32 / n as f32 * 0.6];
        (p, [-a.sin(), a.cos(), 0.0])
    };
    for i in 0..n {
        let ((a, up_a), (b, up_b)) = (point(i), point(i + 1));
        let step = [i as f32, i as f32 + 1.0];
        let up = [up_a, up_b];
        o.push_along(
            a,
            b,
            [255; 4],
            Along {
                up,
                step,
                value: step,
            },
        );
    }
    let line = s.r.upload_overlay(&o).expect("upload");
    let mut colors = [GREEN; RAMP];
    colors[..RAMP / 2].fill(RED);
    for width in [
        RibbonWidth::World {
            width: 0.3,
            lift: 0.0,
        },
        RibbonWidth::World {
            width: 0.001,
            lift: 0.0,
        },
        RibbonWidth::Screen(5.0),
    ] {
        for k in 0..16 {
            let (sin, cos) = (k as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
            let camera = Camera {
                eye: [sin * 4.0, 0.7, cos * 4.0],
                ..front()
            };
            let look = RibbonLook {
                width,
                colors,
                range: [0.0, n as f32],
                ..RibbonLook::default()
            };
            let img = s.picture(camera, &[draw(&line, look)]);
            for i in 0..=n * 4 {
                // On every stretch, at four places.
                let (j, t) = (i / 4, (i % 4) as f32 / 4.0);
                let ((a, _), (b, _)) = (point(j), point((j + 1).min(n)));
                let p: P = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
                let (x, y) = project(&camera, p);
                let close = |dx: i32, dy: i32| {
                    let (x, y) = ((x as i32 + dx) as u32, (y as i32 + dy) as u32);
                    rgb(&img, x, y) != BLACK
                };
                let seen = (-1..=1).any(|dx| (-1..=1).any(|dy| close(dx, dy)));
                assert!(seen, "{width:?} from side {k}: a gap at step {i}");
            }
        }
    }
    // Two strands that cross on the screen: the nearer one is seen, whichever was driven first, also through a translucent ribbon.
    for z in [0.5, -0.5] {
        let cross = path(
            &[
                [-0.8, 0.0, 0.0],
                [0.8, 0.0, 0.0],
                [0.8, 0.9, z],
                [0.0, 0.9, z],
                [0.0, -0.9, z],
            ],
            UP,
        );
        let line = s.r.upload_overlay(&cross).expect("upload");
        for opacity in [1.0, 0.5] {
            let look = RibbonLook {
                colors,
                range: [0.0, 4.0],
                opacity,
                width: RibbonWidth::Screen(8.0),
                ..RibbonLook::default()
            };
            let img = s.picture(front(), &[draw(&line, look)]);
            let got = at(&img, &front(), [0.0; 3]);
            let nearer = if z > 0.0 { 1 } else { 0 };
            assert!(
                got[nearer] > 100 && got[1 - nearer] == 0,
                "{z} {opacity}: {got:?}"
            );
        }
    }
}

/// Behind the model, through it, and over it; and several ribbons, more than the stencil has numbers.
#[test]
fn what_is_behind_something_is_hidden_faint_or_shown() {
    let Some(gpu) = gpu("what_is_behind_something_is_hidden_faint_or_shown") else {
        return;
    };
    let mut s = Studio::new(&gpu, &wall(0.5));
    let line = path(&[[-1.2, 0.0, 0.0], [0.0, 0.0, 0.0], [1.2, 0.0, 0.0]], UP);
    let line = s.r.upload_overlay(&line).expect("upload");
    let white = s.picture(front(), &[]);
    let white = at(&white, &front(), [0.0, 0.0, 0.5]);
    let (behind, beside) = ([0.1, 0.0, 0.0], [1.0, 0.0, 0.0]);
    for (hidden, opacity) in [
        (0.0, 1.0),
        (0.25, 1.0),
        (1.0, 1.0),
        (0.25, 0.6),
        (1.0, 0.6),
        (0.5, 0.0),
    ] {
        let look = RibbonLook {
            hidden,
            opacity,
            ..colored(RED, RibbonWidth::Screen(9.0))
        };
        let img = s.picture(front(), &[draw(&line, look)]);
        let mix = |over: [u8; 3], a: f32| -> [f32; 3] {
            std::array::from_fn(|k| f32::from(RED[k]) * a + f32::from(over[k]) * (1.0 - a))
        };
        let close = |got: [u8; 3], want: [f32; 3], what: &str| {
            let off = (0..3).any(|k| (f32::from(got[k]) - want[k]).abs() > 2.0);
            assert!(!off, "{what} {hidden} {opacity}: {got:?} for {want:?}");
        };
        close(
            at(&img, &front(), behind),
            mix(white, hidden * opacity),
            "behind",
        );
        close(at(&img, &front(), beside), mix(BLACK, opacity), "beside");
        // Nor is it darker where two stretches meet, behind the wall either.
        let faint = at(&img, &front(), behind);
        assert_eq!(at(&img, &front(), [0.0; 3]), faint);
    }
    // In front of everything, as other overlays without a test.
    let look = colored(RED, RibbonWidth::Screen(9.0));
    let in_front = OverlayDraw {
        depth_test: false,
        ..draw(&line, look)
    };
    let img = s.picture(front(), &[in_front]);
    assert_eq!(at(&img, &front(), behind), RED);

    // Two translucent ones over each other: the nearer one lets the other shine through, beside the wall and behind it.
    let across = |x: f32| path(&[[x, -1.0, 0.2], [x, 1.0, 0.2]], UP);
    for (x, hidden) in [(1.0, 0.0), (0.2, 1.0)] {
        let other = s.r.upload_overlay(&across(x)).expect("upload");
        let half = |c| RibbonLook {
            opacity: 0.5,
            hidden,
            ..colored(c, RibbonWidth::Screen(9.0))
        };
        let img = s.picture(
            front(),
            &[draw(&line, half(RED)), draw(&other, half(GREEN))],
        );
        let got = at(&img, &front(), [x, 0.0, 0.0]);
        let ground = if hidden > 0.0 { white } else { BLACK };
        let want = [
            64.0 + f32::from(ground[0]) / 4.0,
            127.5 + f32::from(ground[1]) / 4.0,
        ];
        let off = |k: usize| (f32::from(got[k]) - want[k]).abs();
        assert!(off(0) < 3.0 && off(1) < 3.0, "{got:?} for {want:?}");
    }
    // A car hides it: nothing shines through what has its polygon ID, unless the ribbon is in front of everything.
    let mut car = wall(0.5);
    car.materials[0].polygon_id = 2;
    let car = std::mem::replace(&mut s.model, s.r.upload(&car).expect("model"));
    for (hidden, is_seen) in [(0.0, false), (0.5, false), (1.0, true)] {
        let look = RibbonLook { hidden, ..look };
        let img = s.picture(front(), &[draw(&line, look)]);
        let got = at(&img, &front(), behind);
        assert_eq!(got, if is_seen { RED } else { white }, "{hidden}");
        assert_eq!(at(&img, &front(), beside), RED);
    }
    // Neither does it through a translucent thing in front of the car, like smoke.
    let mut both = wall(0.5);
    both.materials[0].polygon_id = 2;
    let mut smoke = wall(0.6);
    (smoke.materials[0].polygon_id, smoke.materials[0].alpha) = (10, 15);
    smoke.meshes[0].material = 1;
    both.meshes.append(&mut smoke.meshes);
    both.materials.append(&mut smoke.materials);
    s.model = s.r.upload(&both).expect("model");
    let img = s.picture(
        front(),
        &[draw(
            &line,
            RibbonLook {
                hidden: 0.5,
                ..look
            },
        )],
    );
    let got = at(&img, &front(), behind);
    assert_eq!(got[0], got[1], "{got:?}");
    // Nor through a car's lamp, which has an ID of its own: neither where the car's shadow falls on it nor where it does not, as with a car that has
    // none while another one's is drawn later.
    let mut lit = wall(0.5);
    lit.materials[0].polygon_id = 2;
    let mut lamp = wall(0.6);
    (lamp.materials[0].polygon_id, lamp.materials[0].alpha) = (49, 23);
    lamp.meshes[0].material = 1;
    lit.meshes.append(&mut lamp.meshes);
    lit.materials.append(&mut lamp.materials);
    let lit = s.r.upload(&lit).expect("model");
    // Somewhere else.
    let volume = s.r.upload(&wall(-3.0)).expect("model");
    let own = |m, shadow| DrawInstance {
        shadow,
        ..DrawInstance::new(m, ModelTransform::default())
    };
    let look = RibbonLook {
        hidden: 0.5,
        ..look
    };
    let mut scene = presets::neutral(front());
    scene.clear_color = Rgb5::BLACK;
    for list in [
        vec![own(&lit, false)],
        vec![own(&lit, false), own(&volume, true)],
    ] {
        let drawn =
            s.r.render_scene(&s.target, &list, &scene, &[draw(&line, look)]);
        drawn.expect("render");
        let img = pollster::block_on(s.r.read_rgba(&s.target)).expect("readback");
        let got = at(&img, &front(), behind);
        assert_eq!(got[0], got[1], "{} drawn: {got:?}", list.len());
        assert_eq!(at(&img, &front(), beside), RED);
    }
    s.model = car;

    // A translucent thing hides none, unless it is meant to: then none that is behind it, all that are before it, and nothing else.
    let mut glass = wall(0.5);
    (glass.materials[0].polygon_id, glass.materials[0].alpha) = (14, 15);
    let glass = s.r.upload(&glass).expect("model");
    let before = path(&[[-1.0, 0.6, 0.8], [1.0, 0.6, 0.8]], UP);
    let before = s.r.upload_overlay(&before).expect("upload");
    let mut last = None;
    for (hides_ribbons, hidden) in [(false, 0.0), (true, 0.0), (true, 0.5)] {
        let one = DrawInstance {
            hides_ribbons,
            ..own(&glass, false)
        };
        let look = RibbonLook { hidden, ..look };
        let ribbons = [draw(&line, look), draw(&before, look)];
        let drawn = s.r.render_scene(&s.target, &[one], &scene, &ribbons);
        drawn.expect("render");
        let img = pollster::block_on(s.r.read_rgba(&s.target)).expect("readback");
        let got = at(&img, &front(), behind);
        assert_eq!(got == RED, !hides_ribbons, "{got:?}");
        assert_eq!(got[0] == got[1], hides_ribbons && hidden == 0.0, "{got:?}");
        assert_eq!(at(&img, &front(), beside), RED);
        assert_eq!(at(&img, &front(), [0.1, 0.6, 0.8]), RED, "before it");
        // The thing itself is as it was.
        let own = at(&img, &front(), [0.1, -0.3, 0.5]);
        assert_eq!(*last.get_or_insert(own), own);
    }

    // Lying on something that is a little uneven it is not hidden, but well behind it it is.
    for (z, is_seen) in [(0.4, true), (0.1, false)] {
        // Seen from the front, a ribbon whose way up is towards the camera lies on the wall.
        let flat = path(&[[-0.4, 0.0, z], [0.4, 0.0, z]], [0.0, 0.0, 1.0]);
        let flat = s.r.upload_overlay(&flat).expect("upload");
        let look = colored(
            RED,
            RibbonWidth::World {
                width: 0.3,
                lift: 0.0,
            },
        );
        let img = s.picture(front(), &[draw(&flat, look)]);
        let got = at(&img, &front(), [0.1, 0.1, z]);
        assert_eq!(got == RED, is_seen, "{z}: {got:?}");
    }

    // 300 of them, each in a place of its own, half of them behind the wall.
    let lines: Vec<_> = (0..300)
        .map(|i| {
            let (x, y) = ((i % 20) as f32 * 0.12 - 1.14, (i / 20) as f32 * 0.12 - 0.84);
            let l = path(&[[x, y, 0.0], [x + 0.06, y, 0.0]], UP);
            (s.r.upload_overlay(&l).expect("upload"), [x + 0.03, y, 0.0])
        })
        .collect();
    let look = RibbonLook {
        hidden: 0.5,
        opacity: 0.8,
        ..colored(RED, RibbonWidth::Screen(4.0))
    };
    let draws: Vec<_> = lines.iter().map(|(l, _)| draw(l, look)).collect();
    let img = s.picture(front(), &draws);
    let missing = lines.iter().filter(|(_, p)| {
        let c = at(&img, &front(), *p);
        c == BLACK || c == white
    });
    assert_eq!(missing.count(), 0);
}

/// Colours by the values, other colours without other points, and the part up to a moment.
#[test]
fn colours_and_the_part_that_is_shown_change_without_uploads() {
    let Some(gpu) = gpu("colours_and_the_part_that_is_shown_change_without_uploads") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let points: Vec<P> = (0..=10).map(|i| [i as f32 * 0.2 - 1.0, 0.0, 0.0]).collect();
    let o = path(&points, UP);
    let line = s.r.upload_overlay(&o).expect("upload");
    assert_eq!(line.line_count(), 10);
    let uploads = s.r.uploads_made();
    let scale: [[u8; 3]; RAMP] = std::array::from_fn(|i| [(i * 4) as u8, 255 - (i * 4) as u8, 7]);
    let look = RibbonLook {
        width: RibbonWidth::Screen(7.0),
        colors: scale,
        range: [2.0, 8.0],
        ..RibbonLook::default()
    };
    let is = |img: &RgbaImage, step: f32, share: f32| {
        let got = at(img, &front(), [step * 0.2 - 1.0, 0.0, 0.0]);
        let want = (share * 252.0) as u8;
        assert!(got[2] == 7 && got[0].abs_diff(want) <= 4, "{step}: {got:?}");
    };
    let img = s.picture(front(), &[draw(&line, look)]);
    // Outside of the range is its first or last colour; in between it is even.
    for (step, share) in [(0.5, 0.0), (2.0, 0.0), (3.5, 0.25), (5.0, 0.5), (9.0, 1.0)] {
        is(&img, step, share);
    }
    // Other values in the same places, and none for a wrong number of them.
    s.r.set_values(&line, o.along.iter().map(|a| a.value.map(|v| 10.0 - v)));
    let img = s.picture(front(), &[draw(&line, look)]);
    is(&img, 6.5, 0.25);
    s.r.set_values(&line, [[5.0; 2]; 3].into_iter());
    let img = s.picture(front(), &[draw(&line, look)]);
    is(&img, 6.5, 0.25);

    // Up to the moment, and from it on, of a ribbon that began 100 steps after the clock.
    let mut part = |part, clock| {
        let look = RibbonLook {
            part: Some(part),
            start: 100.0,
            ..colored(RED, RibbonWidth::Screen(7.0))
        };
        let img = s.picture(front(), &[draw_at(&line, look, clock)]);
        let y = project(&front(), [0.0; 3]).1 as u32;
        let seen: Vec<u32> = (0..SIZE).filter(|x| rgb(&img, *x, y) != BLACK).collect();
        let step = |x: u32| {
            let (first, last) = (
                project(&front(), points[0]).0,
                project(&front(), points[10]).0,
            );
            (x as f32 + 0.5 - first) / (last - first) * 10.0
        };
        let ends = seen.first().zip(seen.last());
        ends.map(|(a, b)| (step(*a), step(*b)))
    };
    let near = |got: Option<(f32, f32)>, want: (f32, f32)| {
        let (a, b) = got.expect("something is shown");
        assert!(
            (a - want.0).abs() < 0.3 && (b - want.1).abs() < 0.3,
            "{a} to {b} for {want:?}"
        );
    };
    let driven = [-1.0e6, 0.0];
    assert_eq!(part(driven, 50.0), None, "not started yet");
    near(part(driven, 104.5), (0.0, 4.5));
    near(part(driven, 200.0), (0.0, 10.0));
    near(part([0.0, 3.0], 104.5), (4.5, 7.5));
    // Only the first of these wrote a look: the clock is not in it.
    let written = s.r.look_bytes_written();
    let look = RibbonLook {
        part: Some([0.0, 3.0]),
        start: 100.0,
        ..look
    };
    for clock in 0..50 {
        let clock = 100.0 + clock as f32 * 0.37;
        s.picture(front(), &[draw_at(&line, look, clock)]);
    }
    let once = s.r.look_bytes_written() - written;
    assert!(once > 0 && once <= 1024, "{once} bytes for 50 frames");
    assert_eq!(s.r.uploads_made(), uploads);
}

/// Beside hair lines, moved by its matrix, and with a camera that the ribbon goes past.
#[test]
fn ribbons_go_where_other_overlays_go() {
    let Some(gpu) = gpu("ribbons_go_where_other_overlays_go") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let points = path(&[[-1.0, 0.6, 0.0], [1.0, 0.6, 0.0]], UP);
    let line = s.r.upload_overlay(&points).expect("upload");
    let nobodys = s.r.upload_overlay(&points).expect("upload");
    let mut hair = LineOverlay::new();
    hair.push([-1.0, -0.3, 0.0], [1.0, -0.3, 0.0], [0, 255, 0, 255]);
    let hair = s.r.upload_overlay(&hair).expect("upload");
    let moved = OverlayDraw {
        matrix: translate4([0.0, -1.2, 0.0]),
        ..draw(&line, colored(RED, RibbonWidth::Screen(5.0)))
    };
    let plain = OverlayDraw::new(&nobodys);
    let img = s.picture(front(), &[moved, OverlayDraw::new(&hair), plain]);
    assert_eq!(at(&img, &front(), [0.2, -0.6, 0.0]), RED);
    assert_eq!(at(&img, &front(), [0.2, 0.6, 0.0]), [9, 90, 200], "no look");
    let greens = count(&img, |c| c == GREEN);
    assert!((100..400).contains(&greens), "{greens}");
    // From far in front of the camera to far behind it, through the picture's lower half.
    let past = path(
        &[[0.0, -0.3, -20.0], [0.0, -0.3, 0.0], [0.0, -0.3, 30.0]],
        UP,
    );
    let past = s.r.upload_overlay(&past).expect("upload");
    for width in [
        RibbonWidth::Screen(6.0),
        RibbonWidth::World {
            width: 0.1,
            lift: 0.0,
        },
    ] {
        let img = s.picture(front(), &[draw(&past, colored(RED, width))]);
        let from = project(&front(), [0.0, -0.3, -10.0]).1 as u32;
        for y in from..SIZE {
            assert_eq!(rgb(&img, SIZE / 2, y), RED, "{width:?} at {y}");
        }
        let above = (0..SIZE / 2 - 4).any(|y| thickness_of_row(&img, y) > 0);
        assert!(!above, "nothing comes back over the top");
    }
}

/// Lines that go past the camera, on every side of it, in one stretch from far in front to far behind or in several: as thick beside the
/// camera as far away, in every row of the picture, or in every column for one that lies more across.
#[test]
fn a_line_past_the_camera_is_as_thick_everywhere() {
    let Some(gpu) = gpu("a_line_past_the_camera_is_as_thick_everywhere") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let mut wrong = Vec::new();
    for (x, y) in [
        (0.0, -0.3),
        (0.5, -0.3),
        (-1.2, -0.7),
        (0.3, 2.0),
        (2.0, 0.5),
    ] {
        // The camera is at z = 4 and sees from z = 3.9 on. All of these go through the middle of the picture, where they vanish.
        let ends: [&[f32]; 4] = [
            &[-60.0, 30.0],
            &[30.0, -60.0],
            &[-60.0, 3.0, 5.0, 30.0],
            &[-60.0, 0.0, 3.89, 3.91, 30.0],
        ];
        for z in ends {
            let points: Vec<P> = z.iter().map(|z| [x, y, *z]).collect();
            let line = s.r.upload_overlay(&path(&points, UP)).expect("upload");
            for px in [6.0, 20.0] {
                let look = colored(RED, RibbonWidth::Screen(px));
                let img = s.picture(front(), &[draw(&line, look)]);
                let steep = y.abs() > x.abs();
                let share = if steep { y } else { x }.abs() / x.hypot(y);
                let middle = SIZE as f32 / 2.0;
                let mut measured = 0;
                for i in 0..SIZE {
                    let painted = |j: u32| {
                        let (px, py) = if steep { (j, i) } else { (i, j) };
                        rgb(&img, px, py) != BLACK
                    };
                    let all: Vec<u32> = (0..SIZE).filter(|j| painted(*j)).collect();
                    let cut = painted(0) || painted(SIZE - 1);
                    // On the side to which it goes, and not at its round end in the middle.
                    let way = if steep { -y } else { x }.signum();
                    if cut || (i as f32 + 0.5 - middle) * way < px + 8.0 {
                        continue;
                    }
                    measured += 1;
                    let got = all.len() as f32 * share;
                    if (got - px).abs() > 1.3 {
                        wrong.push(format!("{x} {y}, {z:?}, {px} pixels: {got:.1} at {i}"));
                    }
                }
                if measured < 40 {
                    wrong.push(format!("{x} {y}, {z:?}, {px} pixels: only {measured} rows"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} places:\n{}",
        wrong.len(),
        wrong
            .iter()
            .step_by(1 + wrong.len() / 12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// What is cut off beside the camera takes its colour and its step along.
#[test]
fn a_line_that_is_cut_beside_the_camera_keeps_its_colours() {
    let Some(gpu) = gpu("a_line_that_is_cut_beside_the_camera_keeps_its_colours") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let colors = std::array::from_fn(|i| [(i * 4) as u8, 0, 255]);
    // Past the camera and towards it: one long stretch, and the same in short ones.
    for ends in [[-6.0_f32, 14.0], [14.0, -6.0]] {
        let place = |t: f32| [0.0, -0.3, ends[0] + (ends[1] - ends[0]) * t];
        let short: Vec<P> = (0..=200).map(|i| place(i as f32 / 200.0)).collect();
        let mut o = path(&short, UP);
        for a in &mut o.along {
            a.step = a.step.map(|v| v / 200.0);
            a.value = a.step;
        }
        let long = path(&[place(0.0), place(1.0)], UP);
        let long = s.r.upload_overlay(&long).expect("upload");
        let short = s.r.upload_overlay(&o).expect("upload");
        for part in [None, Some([0.0, 0.47]), Some([0.53, 1.0])] {
            let look = RibbonLook {
                width: RibbonWidth::Screen(8.0),
                colors,
                part,
                ..RibbonLook::default()
            };
            let [a, b] = [&long, &short].map(|l| s.picture(front(), &[draw(l, look)]));
            let (mut seen, x) = (0, SIZE / 2);
            for y in SIZE / 2 + 10..SIZE {
                let (a, b) = (rgb(&a, x, y), rgb(&b, x, y));
                seen += usize::from(a != BLACK);
                let near = (0..3).all(|k| a[k].abs_diff(b[k]) <= 5);
                assert!(near, "{ends:?} {part:?} at {y}: {a:?} for {b:?}");
            }
            // The camera is halfway: a part is seen in one of the two directions, or not at all.
            let behind = part.is_some_and(|p| (p[0] == 0.0) != (ends[0] < 0.0));
            assert_eq!(seen > 40, !behind, "{ends:?} {part:?}: {seen}");
        }
    }
}

fn thickness_of_row(img: &RgbaImage, y: u32) -> usize {
    (0..SIZE).filter(|x| rgb(img, *x, y) != BLACK).count()
}

/// Ten steps to the right through the middle of the picture, 0.3 u each.
fn across() -> Vec<P> {
    (0..=10)
        .map(|i| [-1.5 + 0.3 * i as f32, 0.0, 0.0])
        .collect()
}

fn trail(px: f32, steps: f32) -> RibbonLook {
    RibbonLook {
        part: Some([-steps, 0.0]),
        fades: true,
        ..colored([255; 3], RibbonWidth::Screen(px))
    }
}

/// A trail ends where the clock is, also between two steps, gets thinner and fainter evenly towards its other end, and is the same whether it
/// has many points or few.
#[test]
fn a_trail_thins_and_fades_towards_its_end() {
    let Some(gpu) = gpu("a_trail_thins_and_fades_towards_its_end") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let points = across();
    let fine = s.r.upload_overlay(&path(&points, UP)).expect("upload");
    // The same in one stretch.
    let mut one = path(&[points[0], points[10]], UP);
    one.along[0].step = [0.0, 10.0];
    let one = s.r.upload_overlay(&one).expect("upload");
    let column = |step: f32| project(&front(), [-1.5 + 0.3 * step, 0.0, 0.0]).0;
    let (px, steps) = (24.0, 6.0);
    // The middle is between two rows, and its end is a row thick.
    let light_at = |img: &RgbaImage, x| {
        let [a, b] = [SIZE / 2 - 1, SIZE / 2].map(|y| rgb(img, x, y)[0]);
        a.max(b)
    };
    let mut heads = Vec::new();
    for clock in [6.0, 7.0, 7.25, 7.5, 7.75, 8.0, 10.0] {
        let [a, b] =
            [&fine, &one].map(|l| s.picture(front(), &[draw_at(l, trail(px, steps), clock)]));
        for x in 0..SIZE {
            let step = (x as f32 + 0.5 - column(0.0)) / (column(10.0) - column(0.0)) * 10.0;
            let left = 1.0 - (clock - step) / steps;
            let light = light_at(&a, x);
            let what = format!("clock {clock}, step {step}");
            if step > clock + 0.05 || left < -0.01 {
                assert_eq!(thickness(&a, x), 0, "{what}: nothing beyond its ends");
                continue;
            }
            if step > clock - 0.05 || left < 0.02 {
                continue;
            }
            assert!(light.abs_diff(light_at(&b, x)) <= 2, "{what}: few points");
            let expected = (1.0 - (1.0 - left).powi(2)) * 255.0;
            assert!(
                (f32::from(light) - expected).abs() < 5.0,
                "{what}: {light} for {expected}"
            );
            let thick = thickness(&a, x) as f32;
            // What is as dark as the ground cannot be counted.
            if light > 8 {
                assert!(
                    (thick - (px * left).max(1.0)).abs() <= 1.5,
                    "{what}: {thick}"
                );
                // Its middle is between two rows, so that it grows by two at a time.
                assert!(
                    (thick - thickness(&b, x) as f32).abs() <= 2.0,
                    "{what}: {thick} with few points {}",
                    thickness(&b, x)
                );
            }
        }
        let head = (0..SIZE).rev().find(|x| light_at(&a, *x) > 0);
        heads.push(head.expect("shown") as f32 + 1.0);
        assert!(
            (heads[heads.len() - 1] - column(clock)).abs() <= 1.0,
            "at the car: clock {clock}, {heads:?} for {}",
            column(clock)
        );
    }
    assert!(
        heads.is_sorted() && heads[1] < heads[2] && heads[2] < heads[3],
        "{heads:?}"
    );
    // One that lies in the world, seen from far above: as thick as asked, but for its end, and not less than was asked for on the screen.
    let high = Camera {
        eye: [0.0, 40.0, 0.0],
        ..above()
    };
    let look = RibbonLook {
        least: 6.0,
        width: RibbonWidth::World {
            width: 0.1,
            lift: 0.0,
        },
        ..trail(0.0, steps)
    };
    let img = s.picture(high, &[draw_at(&fine, look, 10.0)]);
    let most = (0..SIZE).map(|x| thickness(&img, x)).max();
    assert!(most.is_some_and(|t| (5..=7).contains(&t)), "{most:?}");
    let x = |step: f32| project(&high, [-1.5 + 0.3 * step, 0.0, 0.0]).0 as u32;
    let near_its_end = thickness(&img, x(5.2));
    assert!((1..=2).contains(&near_its_end), "{near_its_end}");
}

/// The end of a trail that is nearly gone hides nothing behind it; and where a trail crosses itself, its newer part is seen.
#[test]
fn a_faint_end_hides_nothing() {
    let Some(gpu) = gpu("a_faint_end_hides_nothing") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    // The first one is nearer and is drawn first; the other one crosses its end behind it.
    let near = s.r.upload_overlay(&path(&across(), UP)).expect("upload");
    let x = -1.35;
    let behind: Vec<P> = (0..=10)
        .map(|i| [x * 1.25, -1.5 + 0.3 * i as f32, -1.0])
        .collect();
    let behind = s.r.upload_overlay(&path(&behind, UP)).expect("upload");
    let green = RibbonLook {
        colors: [GREEN; RAMP],
        ..trail(20.0, 200.0)
    };
    let red = RibbonLook {
        colors: [RED; RAMP],
        ..trail(20.0, 10.0)
    };
    let img = s.picture(
        front(),
        &[draw_at(&near, red, 10.0), draw_at(&behind, green, 10.0)],
    );
    let [r, g, _] = at(&img, &front(), [x, 0.0, 0.0]);
    assert!(g > 200 && r < 40, "{r} {g}");
    // Along, up, back and down through its own beginning: the crossing is as strong as the newer part. Drawn in several pieces.
    let mut crossing: Vec<P> = Vec::new();
    let corners = [
        [-1.2, -0.3],
        [0.9, -0.3],
        [0.9, 0.9],
        [-0.6, 0.9],
        [-0.6, -1.2],
    ];
    for w in corners.windows(2) {
        crossing.extend((0..40).map(|i| {
            let t = i as f32 / 40.0;
            let k = |k: usize| w[0][k] + (w[1][k] - w[0][k]) * t;
            [k(0), k(1), 0.0]
        }));
    }
    let n = crossing.len() as f32 - 1.0;
    let line = s.r.upload_overlay(&path(&crossing, UP)).expect("upload");
    let mut light = |clock: f32| {
        let img = s.picture(front(), &[draw_at(&line, trail(12.0, n), clock)]);
        [[-0.6, -0.3], [-0.6, 0.0], [-0.9, -0.3]].map(|[x, y]| at(&img, &front(), [x, y, 0.0])[0])
    };
    let [here, before, old] = light(n);
    assert!(
        here >= before && before > 200 && old < 80,
        "{here} {before} {old}"
    );
    // And at every other moment while it goes on: it never flickers there.
    for i in 0..60 {
        let [here, before, _] = light(n + i as f32 * 0.7);
        assert!(here >= before && before > 100, "{i}: {here} {before}");
    }
}

/// One that grows is, at every length, the picture of one that is uploaded whole; and growing uploads no overlay and writes no look.
#[test]
fn a_growing_ribbon_is_as_one_uploaded_whole() {
    let Some(gpu) = gpu("a_growing_ribbon_is_as_one_uploaded_whole") else {
        return;
    };
    let mut s = Studio::new(&gpu, &RenderModel::default());
    let mut grown = s.r.growing_ribbon(12).expect("room");
    let img = s.picture(front(), &[draw_at(&grown, trail(9.0, 8.0), 0.0)]);
    assert_eq!(count(&img, |c| c != BLACK), 0, "nothing yet");
    let place = |i: usize| -> P {
        let a = i as f32 * 0.25;
        // After a return to a checkpoint it goes on elsewhere.
        let r = if i < 30 { 1.1 } else { 0.85 };
        [a.sin() * r, a.cos() * r, 0.0]
    };
    let is_put = |i: usize| i == 30;
    let mut uploads = s.r.uploads_made();
    for i in 0..60 {
        let point = RibbonPoint {
            at: place(i),
            up: UP,
            step: i as f32,
            value: i as f32,
            joined: !is_put(i),
        };
        s.r.grow(&mut grown, false, [point].into_iter());
        assert_eq!(s.r.uploads_made(), uploads);
        if i < 9 || i % 3 > 0 {
            continue;
        }
        let points: Vec<P> = (0..=i).map(place).collect();
        let mut whole = path(&points, UP);
        let gone: Vec<usize> = (0..i).filter(|k| is_put(k + 1)).collect();
        for k in gone {
            whole.lines.remove(k);
            whole.along.remove(k);
        }
        let whole = s.r.upload_overlay(&whole).expect("upload");
        uploads += 1;
        for clock in [i as f32, i as f32 - 0.4] {
            let look = RibbonLook {
                range: [0.0, 60.0],
                ..trail(9.0, 8.0)
            };
            let [a, b] = [&grown, &whole].map(|l| s.picture(front(), &[draw_at(l, look, clock)]));
            assert!(count(&a, |c| c != BLACK) > 100, "{i}");
            let other = (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y)));
            let other = other.filter(|(x, y)| {
                let (a, b) = (rgb(&a, *x, *y), rgb(&b, *x, *y));
                a[0].abs_diff(b[0]) > 2
            });
            assert_eq!(other.count(), 0, "{i} at {clock}");
        }
    }
    // Begun anew it has nothing of before.
    let again = (0..2).map(|i| RibbonPoint {
        at: [i as f32 * 0.5, 0.0, 0.0],
        up: UP,
        step: i as f32,
        value: 0.0,
        joined: true,
    });
    s.r.grow(&mut grown, true, again);
    let img = s.picture(front(), &[draw_at(&grown, trail(9.0, 8.0), 1.0)]);
    assert!(at(&img, &front(), [0.25, 0.0, 0.0]) != BLACK);
    let elsewhere = count(&img, |c| c != BLACK);
    assert!(
        elsewhere as f32 <= 11.0 * 0.55 * pixels_per_u(4.0),
        "{elsewhere}"
    );
}
