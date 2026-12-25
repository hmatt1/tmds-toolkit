//! Cars that can be seen through, beside others, with shadows and lamps: drawn by the garage as a frame does it. Ignored by default; they fail, never
//! pass, without `TMDS_ROM`.

use tmds_core::cars::{CarLibrary, CarPose, PoseSource};
use tmds_core::pieces::Environment;
use tmds_core::tracks::Mtx43;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{Camera, DrawInstance, GpuModel, ModelTransform, Renderer, Rgb5, math};

use super::garage::{Car, Garage, far_first};
use super::ghost_tests::rom_view;
use super::rom_tests::rom_source;
use crate::cars::draw::ground;
use crate::test_gpu::gpu;
use crate::test_ui::Window;

const SIZE: [u32; 2] = [640, 480];

struct Show {
    r: Renderer,
    garage: Garage,
    env: Environment,
    floor: GpuModel,
    rig: tmds_core::cars::CarRig,
    /// How high a car's origin is when its tyres stand on the floor.
    up: f32,
}

type Pixels = Vec<[u8; 4]>;

impl Show {
    fn car(&self, [x, z]: [f32; 2], solid: u8, lamps: Option<[u8; 2]>) -> Car {
        let mut matrix = Mtx43::IDENTITY;
        matrix.m[3] = [x, self.up, z].map(|v| (v * 4096.0).round() as i32);
        let pose = CarPose {
            matrix,
            ..CarPose::default()
        };
        Car {
            skin: 3,
            parts: self
                .rig
                .assemble(&pose, PoseSource::Physics)
                .expect("a car"),
            shadow: solid == 100,
            lamps,
            solid,
            tint: [0; 4],
        }
    }

    fn picture(&mut self, eye: [f32; 3], cars: &[Car]) -> Pixels {
        let light = RaceConfig::default();
        let camera = Camera {
            eye,
            target: [0.0, 0.5, 0.0],
            up: [0.0, 1.0, 0.0],
            ..Camera::default()
        };
        let cars = far_first(cars, eye);
        self.garage.prepare(light, true, &cars, &[]);
        let draws = self.garage.draws(Some(self.env), light, true, (&cars, eye));
        let floor = ModelTransform {
            rotation: math::IDENTITY3,
            translation: [0.0; 3],
            scale: [1.0; 3],
            swap_culling: false,
        };
        let mut all = vec![DrawInstance::new(&self.floor, floor)];
        all.extend(draws.into_iter().map(|(_, d)| d));
        let scene = Preset::Race(light).scene(camera);
        let target = self.r.create_target(SIZE[0], SIZE[1]).expect("a target");
        self.r
            .render_scene(&target, &all, &scene, &[])
            .expect("draws");
        let img = pollster::block_on(self.r.read_rgba(&target)).expect("readback");
        img.rgba.as_chunks::<4>().0.to_vec()
    }
}

fn show(shared: &crate::test_gpu::Gpu, env: Environment) -> Show {
    let v = rom_view(&Window::new(None, [64, 64]));
    let read = |p: &str| v.library.read(p);
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut garage = Garage::default();
    let light = RaceConfig::default();
    while garage.step(env, light, true, [3], &read, Some(&mut r)) {}
    let library = rom_source().with_views(|_, vfs| CarLibrary::from_vfs(vfs));
    let library = library.expect("the game's files").expect("the cars");
    let floor = r.upload(&ground(40.0, Rgb5::gray(24))).expect("a floor");
    let mut s = Show {
        r,
        garage,
        env,
        floor,
        rig: library.rig(env),
        up: 0.0,
    };
    let at_zero = s.car([0.0; 2], 100, None);
    let model = s.garage.model(true).expect("loaded");
    s.up = 0.01 - model.bounds(&at_zero.parts).expect("a car").0[1];
    s
}

fn bright(p: &[u8; 4]) -> i32 {
    p[..3].iter().map(|v| i32::from(*v)).sum()
}

fn differ(a: &[u8; 4], b: &[u8; 4]) -> bool {
    (0..3).any(|k| a[k].abs_diff(b[k]) > 6)
}

/// A shadow that is drawn after a see-through car would leave out what is behind it: a bright hole in the shadow, in the shape of the ghost.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_see_through_car_leaves_no_hole_in_a_shadow() {
    let Some(shared) = gpu("a_see_through_car_leaves_no_hole_in_a_shadow") else {
        return;
    };
    for env in Environment::ALL {
        let mut s = show(&shared, env);
        let eye = [1.5, 1.6, -6.5];
        let solid = s.car([0.0, 0.0], 100, None);
        let without = Car {
            shadow: false,
            ..solid
        };
        // In front of the other's shadow.
        for (thin, lamps) in [(50, None), (30, Some([31, 24]))] {
            let ghost = s.car([-0.3, -1.6], thin, lamps);
            let alone = s.picture(eye, &[solid]);
            let no_shadow = s.picture(eye, &[without]);
            // Whoever comes first in the list.
            for list in [[solid, ghost], [ghost, solid]] {
                let both = s.picture(eye, &list);
                let lit = s.picture(eye, &list.map(|c| Car { shadow: false, ..c }));
                let (mut seen, mut holes) = (0, 0);
                let (mut wanted, mut off) = (0, 0);
                for i in 0..alone.len() {
                    let less = bright(&no_shadow[i]) - bright(&alone[i]);
                    if less > 60 && differ(&both[i], &alone[i]) {
                        seen += 1;
                        // Behind the ghost it is as much darker as the ghost lets through, and the ghost itself is not.
                        let should = less * (100 - i32::from(thin)) / 100;
                        let is = bright(&lit[i]) - bright(&both[i]);
                        holes += usize::from(is * 10 < should * 7);
                        wanted += should;
                        off += (is - should).abs();
                    }
                }
                println!(
                    "{env:?}, {thin} %: {seen} pixels of shadow behind it, {holes} too bright, off by {} %",
                    off * 100 / wanted
                );
                assert!(seen > 150, "{env:?}: the shadow is not behind it");
                assert!(holes * 50 < seen, "{env:?}, {thin} %: {holes} of {seen}");
                assert!(off * 10 < wanted, "{env:?}, {thin} %: {off} of {wanted}");
            }
        }
    }
}

/// A driven line behind such a car is not painted over it, and one behind its shadow or its lamps is not hidden: those are no more than light.
#[test]
#[ignore = "needs TMDS_ROM"]
fn only_the_car_itself_hides_the_lines() {
    let Some(shared) = gpu("only_the_car_itself_hides_the_lines") else {
        return;
    };
    let mut s = show(&shared, Environment::Stadium);
    let light = RaceConfig::default();
    let eye = [0.0, 2.0, -7.0];
    let hiding = |s: &mut Show, car: Car| {
        s.garage.prepare(light, true, &[car], &[]);
        let all = s
            .garage
            .draws(Some(Environment::Stadium), light, true, (&[car], eye));
        let hide = all.iter().filter(|(_, d)| d.hides_ribbons).count();
        (hide, all.len())
    };
    let whole = s.car([0.0; 2], 100, None);
    assert_eq!(hiding(&mut s, whole).0, 0, "it has a depth of its own");
    let thin = s.car([0.0; 2], 50, None);
    let (hide, all) = hiding(&mut s, thin);
    assert!(hide > 0 && hide == all, "{hide} of {all}");
    // With a shadow and lit lamps there is more to draw, but no more that hides.
    let lit = Car {
        shadow: true,
        ..s.car([0.0; 2], 50, Some([31, 31]))
    };
    let (still, more) = hiding(&mut s, lit);
    assert!(still == hide && more > all + 1, "{still} of {more}");
}

/// Two with the same polygon ID would hide each other, and a body its own lamps.
#[test]
#[ignore = "needs TMDS_ROM"]
fn see_through_cars_shine_through_each_other_and_have_lamps() {
    let Some(shared) = gpu("see_through_cars_shine_through_each_other_and_have_lamps") else {
        return;
    };
    for env in Environment::ALL {
        let mut s = show(&shared, env);
        let eye = [0.0, 2.0, -7.0];
        let near = s.car([0.2, -1.5], 50, None);
        let far = s.car([-0.2, 1.2], 50, None);
        let nobody = s.picture(eye, &[]);
        let [one, other, both] =
            [vec![near], vec![far], vec![near, far]].map(|c| s.picture(eye, &c));
        let (mut shared_by_two, mut hidden) = (0, 0);
        for i in 0..nobody.len() {
            if differ(&one[i], &nobody[i]) && differ(&other[i], &nobody[i]) {
                shared_by_two += 1;
                let is_one_alone = !differ(&both[i], &one[i]) || !differ(&both[i], &other[i]);
                hidden += usize::from(is_one_alone);
            }
        }
        println!("{env:?}: {shared_by_two} pixels of both, in {hidden} only one of them");
        assert!(shared_by_two > 2000, "{env:?}");
        // Where the farther one has the floor's colour nobody can tell.
        assert!(hidden * 4 < shared_by_two, "{env:?}: {hidden}");

        // Braking, seen from behind: red, and as strong as so much of a car has it.
        let red = |a: &Pixels, b: &Pixels| -> (usize, i32) {
            let more = a.iter().zip(b).filter(|(a, b)| differ(a, b));
            // Over a bright floor red does not grow, but all else gets less.
            let redness = |p: &[u8; 4]| i32::from(p[0]) - i32::from(p[1].max(p[2]));
            let more = more.map(|(a, b)| redness(a) - redness(b));
            let all: Vec<i32> = more.collect();
            (all.len(), all.iter().sum())
        };
        let lamps = |s: &mut Show, solid: u8| {
            let [on, off] = [[31, 0], [0, 0]].map(|l| s.car([0.0; 2], solid, Some(l)));
            let [on, off] = [on, off].map(|c| s.picture(eye, &[c]));
            red(&on, &off)
        };
        let (whole, half) = (lamps(&mut s, 100), lamps(&mut s, 50));
        println!("{env:?}: lamps of a car {whole:?}, of half a car {half:?}");
        assert!(half.0 * 10 > whole.0 * 6, "{env:?}: {half:?} of {whole:?}");
        assert!(half.1 * 10 > whole.1 * 3, "{env:?}: {half:?} of {whole:?}");
        // From before nobody sees them, no more than on a whole car.
        let front = |s: &mut Show, solid: u8| {
            let eye = [0.0, 2.0, 7.0];
            let [on, off] = [[31, 0], [0, 0]].map(|l| s.car([0.0; 2], solid, Some(l)));
            let [on, off] = [on, off].map(|c| s.picture(eye, &[c]));
            on.iter().zip(&off).filter(|(a, b)| differ(a, b)).count()
        };
        let (whole, half) = (front(&mut s, 100), front(&mut s, 50));
        println!("{env:?}: from before {whole} and {half} pixels");
        assert!(half <= whole + 20, "{env:?}: {half} of {whole}");
        // Off is off, however thin the car is, and is not drawn at all.
        let mut draws = |lamps: [u8; 2]| {
            let car = [s.car([0.0; 2], 50, Some(lamps))];
            let light = RaceConfig::default();
            s.garage.prepare(light, true, &car, &[]);
            let all = s.garage.draws(Some(env), light, true, (&car, eye));
            all.len()
        };
        assert!(draws([0, 0]) < draws([31, 0]) || env == Environment::Desert);
        let rest = s.car([0.0; 2], 50, None);
        let off = s.car([0.0; 2], 50, Some([0, 0]));
        if env != Environment::Desert {
            let [rest, off] = [rest, off].map(|c| s.picture(eye, &[c]));
            assert!(rest == off, "{env:?}");
        }
    }
}
