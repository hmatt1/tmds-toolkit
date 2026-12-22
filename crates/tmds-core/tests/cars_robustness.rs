//! Cars on chunks and parameters made up in the test (no ROM values): every key lands in its own field, every
//! fail-closed rule of the readers is a typed error, the figures refuse what they cannot compute, the part matrices
//! agree with a floating-point reference and point the documented way, and hostile chunks, parameters and poses
//! never panic (debug build: overflow would).

mod common;

use common::Rng;
use tmds_core::cars::{
    CarError, CarLibrary, CarParams, CarPose, CarRig, FieldValue, Figures, Gearbox, Look,
    NotComputable, Part, PoseSource, RECORDED_COMPRESSION_CAP, RestPose, SKIN_LOCK_BITS, SkinLocks,
    SkinState, SurfaceKind, Vehicles, WheelId, gravity, look_parts, vehicle_fields,
};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Drop, DropHit, DropSurface, Mtx43, Start, StartPoint, fx};

// ---- A tiny Lua 5.0 chunk writer (as in tracks_robustness.rs). ----

#[derive(Clone, Debug, PartialEq)]
enum L {
    N(i32),
    S(String),
    B(bool),
    T(Vec<(L, L)>),
}

fn n(v: i32) -> L {
    L::N(v << 12)
}
fn s(v: &str) -> L {
    L::S(v.to_owned())
}
fn arr(items: Vec<L>) -> L {
    L::T((1..).map(n).zip(items).collect())
}

#[derive(PartialEq)]
enum K {
    Num(i32),
    Str(String),
}

#[derive(Default)]
struct Writer {
    consts: Vec<K>,
    code: Vec<u32>,
}

impl Writer {
    fn k(&mut self, k: K) -> u32 {
        let at = self.consts.iter().position(|c| *c == k);
        at.unwrap_or_else(|| {
            self.consts.push(k);
            self.consts.len() - 1
        }) as u32
    }
    fn abc(&mut self, op: u32, a: u32, b: u32, c: u32) {
        self.code.push(op | (c << 6) | (b << 15) | (a << 24));
    }
    fn abx(&mut self, op: u32, a: u32, bx: u32) {
        self.code.push(op | (bx << 6) | (a << 24));
    }
    fn emit(&mut self, v: &L, reg: u32) {
        match v {
            L::N(x) => {
                let k = self.k(K::Num(*x));
                self.abx(1, reg, k); // LOADK
            }
            L::S(x) => {
                let k = self.k(K::Str(x.clone()));
                self.abx(1, reg, k);
            }
            L::B(b) => self.abc(2, reg, u32::from(*b), 0), // LOADBOOL
            L::T(entries) => {
                self.abc(10, reg, 0, 0); // NEWTABLE
                for (key, val) in entries {
                    self.emit(key, reg + 1);
                    self.emit(val, reg + 2);
                    self.abc(9, reg, reg + 1, reg + 2); // SETTABLE
                }
            }
        }
    }
}

fn chunk(globals: &[(&str, L)]) -> Vec<u8> {
    let mut w = Writer::default();
    for (name, v) in globals {
        w.emit(v, 0);
        let k = w.k(K::Str((*name).to_owned()));
        w.abx(7, 0, k); // SETGLOBAL
    }
    w.abc(27, 0, 1, 0); // RETURN
    let mut out = vec![
        0x1B, 0x4C, 0x75, 0x61, 0x50, 0x01, 4, 4, 4, 6, 8, 9, 9, 4, 0x76, 0x5E, 0xDF, 0x01,
    ];
    let put = |out: &mut Vec<u8>, v: usize| out.extend_from_slice(&(v as u32).to_le_bytes());
    let put_str = |out: &mut Vec<u8>, s: &str| {
        out.extend_from_slice(&(s.len() as u32 + 1).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    };
    put_str(&mut out, "=(none)");
    put(&mut out, 0);
    out.extend_from_slice(&[0, 0, 0, 64]);
    for v in [0, 0, 0, w.consts.len()] {
        put(&mut out, v);
    }
    for k in &w.consts {
        match k {
            K::Num(x) => {
                out.push(3);
                out.extend_from_slice(&x.to_le_bytes());
            }
            K::Str(x) => {
                out.push(4);
                put_str(&mut out, x);
            }
        }
    }
    put(&mut out, 0);
    put(&mut out, w.code.len());
    for i in &w.code {
        out.extend_from_slice(&i.to_le_bytes());
    }
    out
}

// ---- A made-up vehicle table: field number i (1..) of `vehicle_fields` holds a value made from i. ----

fn vec3(v: [i32; 3]) -> L {
    arr(v.map(L::N).to_vec())
}

fn gear(mph: i32, seconds: i32) -> L {
    arr(vec![n(mph), n(seconds)])
}

/// A plausible car: every figure can be computed.
fn car_entries() -> Vec<(String, L)> {
    vehicle_fields()
        .enumerate()
        .map(|(i, f)| {
            let v = match f.key {
                "FrontWheel" => vec3([0x800, 0x500, 0x1800]),
                "RearWheel" => vec3([0x900, 0x500, -0x1000]),
                "ChassisExtentRightFront" => vec3([1, 2, 3]),
                "ChassisExtentRightRear" => vec3([4, 5, 6]),
                "Gears" => arr(vec![gear(-20, 2), gear(40, 2), gear(80, 4), gear(160, 10)]),
                "UseSpringSteering" => L::B(false),
                "FrontRadius" | "RearRadius" => L::N(0x600),
                "WheelTravelPhys" => n(1),
                "WheelTravelVisualMin" => L::N(0x40),
                "WheelTravelVisualMax" => L::N(0x700),
                "SuspensionForceLinearY" => n(200),
                "RpmMin" => n(500),
                "RpmAutoUpshift" => n(6000),
                "RpmMax" => n(8000),
                "RpmFullEngineBraking" => n(8200),
                "NormalDrivingFriction" => n(0),
                _ => n(100 + i as i32),
            };
            (f.key.to_owned(), v)
        })
        .collect()
}

fn table(entries: &[(String, L)]) -> L {
    L::T(
        entries
            .iter()
            .map(|(k, v)| (L::S(k.clone()), v.clone()))
            .collect(),
    )
}

fn surface(factor: i32) -> L {
    L::T(
        [
            "SideFriction",
            "SteerWhenFast",
            "SteerWhenSlow",
            "AngularFrictionYGround",
            "NormalDrivingFriction",
        ]
        .iter()
        .enumerate()
        .map(|(i, k)| (s(k), L::N(factor + i as i32)))
        .collect(),
    )
}

fn vehicles_of(cars: Vec<(&str, L)>, surfaces: Vec<(&str, L)>) -> Vec<u8> {
    let t = |v: Vec<(&str, L)>| L::T(v.into_iter().map(|(k, v)| (s(k), v)).collect());
    chunk(&[("carParams", t(cars)), ("surfaceParams", t(surfaces))])
}

/// All three cars with these entries (car names in odd case, as the game accepts them).
fn vehicles_chunk(entries: &[(String, L)]) -> Vec<u8> {
    vehicles_of(
        ["RALLY", "desert", "Stadium"]
            .map(|c| (c, table(entries)))
            .to_vec(),
        vec![("Grass", surface(0x800))],
    )
}

fn skin_rows() -> Vec<Vec<L>> {
    (0..48)
        .map(|i| {
            let (car, skin) = (i / 16, i % 16);
            vec![
                n(i + 1),
                n(if skin < 6 { 0 } else { 10 * i }),
                n(car),
                n(i32::from(skin < 6)),
                s(&format!(
                    "{}Skin{}",
                    Environment::ALL[car as usize].name(),
                    skin + 1
                )),
            ]
        })
        .collect()
}

fn shop_chunk(rows: Vec<Vec<L>>) -> Vec<u8> {
    chunk(&[("SkinShop", arr(rows.into_iter().map(arr).collect()))])
}

fn load(vehicles: &[u8]) -> Result<CarLibrary, CarError> {
    CarLibrary::from_parts(vehicles, &shop_chunk(skin_rows()))
}

fn library() -> CarLibrary {
    load(&vehicles_chunk(&car_entries())).unwrap()
}

fn params() -> CarParams {
    library().params(Environment::Stadium).clone()
}

/// The error text of a vehicle table changed by `f`.
fn vehicle_error(f: impl FnOnce(&mut Vec<(String, L)>)) -> String {
    let mut e = car_entries();
    f(&mut e);
    load(&vehicles_chunk(&e)).unwrap_err().to_string()
}

fn set(e: &mut [(String, L)], key: &str, v: L) {
    e.iter_mut().find(|(k, _)| k == key).unwrap().1 = v;
}

#[test]
fn every_key_lands_in_its_own_field() {
    // Every plain number gets a value of its own.
    let mut e = car_entries();
    for (i, (_, v)) in e.iter_mut().enumerate() {
        if let L::N(x) = v {
            *x = 0x10_0000 + i as i32;
        }
    }
    let lib = load(&vehicles_chunk(&e)).unwrap();
    let mut checked = 0;
    for car in Environment::ALL {
        let p = lib.params(car);
        assert_eq!(p.car, car);
        for (k, v) in &e {
            match (p.value(k).unwrap(), v) {
                (FieldValue::Number(got), L::N(want)) => assert_eq!(got, *want, "{k}"),
                (FieldValue::Bool(got), L::B(want)) => assert_eq!(got, *want),
                (FieldValue::Vector(got), want) => assert_eq!(vec3(got), *want, "{k}"),
                (FieldValue::Gears(g), _) => {
                    assert_eq!(g.len(), 4);
                    assert_eq!((g[0].mph, g[3].seconds), (-20 << 12, 10 << 12));
                    // 80 mph at 2.237 mph per u/s.
                    assert_eq!(g[2].speed, fx::div(80 << 12, 0x23CB).unwrap());
                }
                (got, want) => panic!("{k}: {got:?} for {want:?}"),
            }
            checked += 1;
        }
        assert_eq!(p.value("Nope"), None);
    }
    assert_eq!(checked, 180);
    // A named field, so that the names are not only right relative to each other.
    let i = e.iter().position(|(k, _)| k == "BrakeFriction").unwrap();
    assert_eq!(
        lib.params(Environment::Rally).numbers.brake_friction,
        0x10_0000 + i as i32
    );
    assert!(lib.vehicles.ignored.is_empty());
}

#[test]
fn missing_and_mistyped_keys_are_named() {
    let mut tried = 0;
    for f in vehicle_fields() {
        let gone = vehicle_error(|e| e.retain(|(k, _)| k != f.key));
        assert!(
            gone.ends_with(&format!(".{}: is missing", f.key)),
            "{}: {gone}",
            f.key
        );
        let wrong = vehicle_error(|e| set(e, f.key, s("5")));
        assert!(
            wrong.contains(f.key) && wrong.contains("is a string"),
            "{}: {wrong}",
            f.key
        );
        tried += 1;
    }
    assert_eq!(tried, 60);
    for bad in [arr(vec![]), arr(vec![n(1); 2]), arr(vec![n(1); 4])] {
        let e = vehicle_error(|e| set(e, "FrontWheel", bad));
        assert!(e.contains("exactly 3"), "{e}");
    }
    let e = vehicle_error(|e| set(e, "RearWheel", arr(vec![n(1), s("x"), n(2)])));
    assert!(e.contains("RearWheel") && e.contains("a string"), "{e}");
}

#[test]
fn gears_are_bounded() {
    for count in [0, 1, 8, 200] {
        let e = vehicle_error(|e| set(e, "Gears", arr(vec![gear(10, 1); count])));
        assert!(e.contains("1 to 6 forward gears"), "{count}: {e}");
    }
    let e = vehicle_error(|e| {
        set(
            e,
            "Gears",
            L::T(vec![(n(1), gear(1, 1)), (n(3), gear(1, 1))]),
        );
    });
    assert!(e.contains("exactly 2"), "{e}");
    let e = vehicle_error(|e| set(e, "Gears", arr(vec![gear(1, 1), arr(vec![n(1)])])));
    assert!(e.contains("Gears[2]"), "{e}");
    let mut entries = car_entries();
    set(&mut entries, "Gears", arr(vec![gear(10, 1); 7]));
    assert_eq!(
        load(&vehicles_chunk(&entries))
            .unwrap()
            .params(Environment::Desert)
            .gears
            .len(),
        6
    );
}

#[test]
fn cars_and_surfaces() {
    let good = table(&car_entries());
    let err = |cars, surfaces| load(&vehicles_of(cars, surfaces)).unwrap_err().to_string();
    let e = err(
        vec![("Stadium", good.clone()), ("Rally", good.clone())],
        vec![],
    );
    assert!(e.contains("carParams.Desert: is missing"), "{e}");
    let three = ["Stadium", "Desert", "Rally"].map(|c| (c, good.clone()));
    let mut four = three.to_vec();
    four.push(("rally", good.clone()));
    let e = err(four.clone(), vec![]);
    assert!(e.contains("two entries"), "{e}");
    let e = err(three.to_vec(), vec![("Sand", L::T(vec![]))]);
    assert!(e.contains("0 of its 5"), "{e}");
    // What the game does not read is listed, not fatal. Surface names are case-sensitive.
    four[3].0 = "Island";
    let lib = load(&vehicles_of(
        four,
        vec![("grass", surface(1)), ("Dirt", surface(0x800))],
    ))
    .unwrap();
    let mut ignored = lib.vehicles.ignored.clone();
    ignored.sort();
    assert_eq!(ignored, ["carParams.Island", "surfaceParams.grass"]);
    // Four factors multiply, the drag replaces.
    let own = lib.params(Environment::Rally).numbers;
    let dirt = lib
        .vehicles
        .on_surface(Environment::Rally, SurfaceKind::Dirt);
    assert_eq!(dirt.side_friction, own.side_friction / 2);
    assert_eq!(dirt.steer_when_fast, fx::mul(own.steer_when_fast, 0x801));
    assert_eq!(dirt.normal_driving_friction, 0x804);
    let tarmac = lib
        .vehicles
        .on_surface(Environment::Rally, SurfaceKind::Tarmac);
    assert_eq!(tarmac.side_friction, own.side_friction);
    assert_eq!(tarmac.normal_driving_friction, 0);

    let e = vehicle_error(|e| e.extend((0..200).map(|i| (format!("Extra{i}"), n(1)))));
    assert!(e.contains("more than 128 keys"), "{e}");
    let long = "x".repeat(5000);
    let mut entries = car_entries();
    entries.push((long, n(1)));
    let lib = load(&vehicles_chunk(&entries)).unwrap();
    assert_eq!(lib.vehicles.ignored.len(), 3);
    assert!(
        lib.vehicles
            .ignored
            .iter()
            .all(|s| s.chars().count() <= 120)
    );
    for g in ["carParams", "surfaceParams"] {
        let e = load(&chunk(&[(g, L::T(vec![]))])).unwrap_err();
        assert!(matches!(e, CarError::Schema { .. }), "{e}");
    }
}

#[test]
fn figures_by_hand() {
    let f = library().figures(Environment::Stadium).unwrap();
    // 40, 80, 160 mph in 2, 4 and 10 s.
    let u = |mph: f64| mph / (f64::from(0x23CB) / 4096.0);
    let near = |a: f64, b: f64| assert!((a - b).abs() < 2e-3, "{a} {b}");
    assert_eq!(f.gears.len(), 3);
    near(f.gears[0].acceleration, u(40.0) / 2.0);
    near(f.gears[1].acceleration, u(40.0) / 4.0);
    near(f.gears[2].acceleration, u(80.0) / 10.0);
    near(fx::to_f64(f.top_speed), u(160.0));
    near(f.fade_speed, u(160.0) * 6000.0 / 8000.0);
    assert_eq!(f.braking, f.brake_friction + f.coasting);
    assert_eq!(f.grip_by_surface[SurfaceKind::Grass as usize], f.grip / 2);
    assert_eq!(f.grip_by_surface[SurfaceKind::Dirt as usize], f.grip);
    let delay = fx::to_f64(f.shift_delay);
    near(f.time_to(0.0).unwrap(), 0.0);
    near(f.time_to(u(20.0)).unwrap(), 1.0);
    near(f.time_to(u(60.0)).unwrap(), 4.0 + delay);
    // 100 mph: a quarter through the last gear.
    near(f.time_to(u(100.0)).unwrap(), 6.0 + 2.0 * delay + 2.5);
    // The fade starts at 120 mph (5 s into the gear); half of what is left then takes ln 2 · 40 mph / a.
    near(
        f.time_to(u(140.0)).unwrap(),
        6.0 + 2.0 * delay + 5.0 + 5.0 * 2f64.ln(),
    );
    let top = fx::to_f64(f.top_speed);
    // The last gear gains a · (top − v) / (top − fade) per second; 4 raw per step of 0x44 is 4/68 u/s².
    let limit = f.time_limit();
    near(
        f.gears[2].acceleration * (top - limit) / (top - f.fade_speed),
        4.0 / 68.0,
    );
    assert!(f.time_to(limit).is_ok());
    for bad in [-1.0, limit + 1e-6, top, top + 1.0, f64::NAN, f64::INFINITY] {
        assert!(
            matches!(f.time_to(bad), Err(NotComputable::Speed(_))),
            "{bad}"
        );
    }
    let mut last = -1.0;
    for i in 0..=1000 {
        let t = f.time_to(f64::from(i) * limit / 1000.0).unwrap();
        assert!(t > last, "{i}");
        last = t;
    }
}

/// The library's vehicles with one car changed by hand.
fn hand_made(f: impl FnOnce(&mut Vehicles)) -> Vehicles {
    let mut v = library().vehicles;
    f(&mut v);
    v
}

#[test]
fn figures_refuse_what_they_cannot_compute() {
    let car = Environment::Stadium;
    let fail = |f: &dyn Fn(&mut Vehicles)| Figures::new(&hand_made(f), car).unwrap_err();
    assert_eq!(
        fail(&|v| v.cars[0].numbers.normal_driving_friction = 1),
        NotComputable::Drag { raw: 1 }
    );
    assert_eq!(
        fail(&|v| v.surfaces[0] = v.surfaces[1]),
        NotComputable::TarmacEntry
    );
    assert_eq!(
        fail(&|v| v.cars[0].gears.clear()),
        NotComputable::GearCount(0)
    );
    assert_eq!(
        fail(&|v| {
            let g = v.cars[0].gears[0];
            v.cars[0].gears = vec![g; 7];
        }),
        NotComputable::GearCount(7)
    );
    for f in [
        (|v| v.cars[0].gears[1].speed = v.cars[0].gears[0].speed) as fn(&mut Vehicles),
        |v| v.cars[0].gears[0].speed = 0,
        |v| v.cars[0].gears[2].seconds = 0,
        |v| v.cars[0].gears[0].speed = 1,
    ] {
        let e = fail(&f);
        assert!(matches!(e, NotComputable::Gear { .. }), "{e}");
    }
    for f in [
        (|n| n.rpm_min = 0) as fn(&mut tmds_core::cars::CarNumbers),
        |n| n.rpm_min = n.rpm_auto_upshift,
        |n| n.rpm_max = n.rpm_auto_upshift - 1,
    ] {
        assert_eq!(fail(&|v| f(&mut v.cars[0].numbers)), NotComputable::Rpm);
    }
    for f in [
        (|n| n.brake_friction = -1) as fn(&mut tmds_core::cars::CarNumbers),
        |n| n.brake_friction = i32::MAX,
        |n| n.falling_rpm_friction = -1,
        |n| n.side_friction = i32::MIN,
        |n| n.gear_up_shift_delay = -1,
    ] {
        let e = fail(&|v| f(&mut v.cars[0].numbers));
        assert!(matches!(e, NotComputable::Value { .. }), "{e}");
    }
    // The other cars are not affected.
    let v = hand_made(|v| v.cars[0].gears.clear());
    assert!(Figures::new(&v, Environment::Rally).is_ok());
}

#[test]
fn a_gear_too_weak_for_the_games_rounding_ends_the_times() {
    // 80 to 160 mph in 1000 s: 0.036 u/s², under 3 raw per step.
    let v = hand_made(|v| v.cars[0].gears[2].seconds = 1000 << 12);
    let f = Figures::new(&v, Environment::Stadium).unwrap();
    assert_eq!(f.time_limit(), fx::to_f64(f.gears[2].from_speed));
    assert!(f.time_to(f.time_limit()).is_ok());
    assert!(f.time_to(f.time_limit() + 0.1).is_err());
    let v = hand_made(|v| v.cars[0].gears[0].seconds = 5000 << 12);
    let f = Figures::new(&v, Environment::Stadium).unwrap();
    assert_eq!(f.time_to(0.0), Ok(0.0));
    assert!(f.time_to(0.1).is_err());
}

#[test]
fn gearbox_torque_follows_its_ranges() {
    let g = Gearbox::new(&params()).unwrap();
    let t = g.gears[1].torque;
    assert!(t > 0 && g.gears[1].start_rpm > 0);
    assert_eq!(g.gears[0].start_rpm, 0);
    assert_eq!(g.gears[0].downshift_rpm, None);
    assert_eq!(
        g.gears[1].downshift_rpm,
        Some(g.gears[1].start_rpm - (500 << 12))
    );
    assert_eq!(g.torque(2, g.gears[1].start_rpm), Some(t));
    assert!((g.torque(2, g.gears[1].start_rpm / 2).unwrap() - t / 2).abs() <= 1);
    assert_eq!(g.torque(2, g.rpm_auto_upshift), Some(t));
    assert!((g.torque(2, 7000 << 12).unwrap() - t / 2).abs() <= 1);
    assert_eq!(g.torque(2, g.rpm_max), Some(0));
    assert_eq!(g.torque(2, i32::MAX), Some(g.torque_engine_braking));
    assert_eq!(g.torque(0, 0), Some(0));
    assert!(g.torque(-1, 1 << 12).is_some());
    for gone in [i32::MIN, -2, 4, i32::MAX] {
        assert_eq!(g.torque(gone, 0), None);
    }
    // Within the rounding of the ratio, the last gear's speed.
    assert!((g.top_speed() - params().gears[2].speed).abs() < 0x100);
}

// ---- Assembly. ----

type F = [[f64; 3]; 4];

/// `a · b` for row vectors.
fn fmul(a: &F, b: &F) -> F {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            (0..3).map(|k| a[r][k] * b[k][c]).sum::<f64>() + if r == 3 { b[3][c] } else { 0.0 }
        })
    })
}

/// Rodrigues' rotation about a unit axis, row-vector form, turning x towards y about +z.
fn frot(axis: [f64; 3], a: f64) -> F {
    let (s, c) = a.sin_cos();
    let [x, y, z] = axis;
    let cross = [[0.0, z, -y], [-z, 0.0, x], [y, -x, 0.0]];
    let mut m = [[0.0; 3]; 4];
    for r in 0..3 {
        for k in 0..3 {
            m[r][k] =
                axis[r] * axis[k] * (1.0 - c) + s * cross[r][k] + if r == k { c } else { 0.0 };
        }
    }
    m
}

/// A turned and tilted car somewhere on a track.
fn car_matrix(rng: &mut Rng) -> Mtx43 {
    let mut angle = || fx::sin_cos(rng.below(0x6488) as i32).unwrap();
    let (a, b) = (angle(), angle());
    let mut m = Mtx43::rot_x(a.0, a.1).concat43(&Mtx43::rot_y(b.0, b.1));
    m.m[3] = std::array::from_fn(|_| rng.below(0x20_0000) as i32);
    m
}

#[test]
fn part_matrices_agree_with_a_float_reference() {
    let lib = library();
    let mut rng = Rng::new(5);
    let mut compared = 0;
    for round in 0..600 {
        let car = Environment::ALL[round % 3];
        let source = [PoseSource::Physics, PoseSource::Recording][round / 3 % 2];
        let mut signed = |max: usize| rng.below(2 * max) as i32 - max as i32;
        let (roll, steering) = (signed(0x800), signed(0xFFF));
        let compression = std::array::from_fn(|_| signed(0x900));
        let spin = std::array::from_fn(|_| rng.below(0x6488) as i32);
        let pose = CarPose {
            matrix: car_matrix(&mut rng),
            body_roll: roll,
            steering,
            spin,
            compression,
        };
        let rig = lib.rig(car);
        let parts = rig.assemble(&pose, source).unwrap();
        let m = pose.matrix.to_f64();
        let f = fx::to_f64;
        let tilt = frot(m[2], f(roll));
        let mut body = fmul(&m, &tilt);
        body[3] = m[3];
        let mut check = |what: &str, got: &Mtx43, want: &F| {
            let got = got.to_f64();
            for r in 0..4 {
                for c in 0..3 {
                    // The sine table has 4096 steps (0.0015 rad); a wheel matrix multiplies several.
                    assert!(
                        (got[r][c] - want[r][c]).abs() < 0.009,
                        "{round} {what} [{r}][{c}]: {got:?} {want:?}"
                    );
                }
            }
            compared += 1;
        };
        check("body", &parts.body, &body);
        for w in WheelId::ALL {
            let i = w.index();
            let physics = source == PoseSource::Physics;
            let vc = if physics {
                compression[i].clamp(rig.visual_min, rig.visual_max)
            } else {
                compression[i]
            };
            assert_eq!(parts.wheels[i].visual_compression, vc);
            let p = rig.wheels[i];
            let mut local = [[0.0; 3]; 4];
            local[3] = [f(p[0]), f(p[1]) + f(vc), f(p[2])];
            let mut frame = m;
            frame[3] = fmul(&local, &m)[3];
            if physics && car == Environment::Desert && (roll > 0) == w.is_left() && roll != 0 {
                for c in 0..3 {
                    frame[3][c] += m[1][c] * 1.2 * f(roll).abs();
                }
                let at = frame[3];
                frame = fmul(&frame, &tilt);
                frame[3] = at;
            }
            let steer = if w.is_front() {
                frot([0.0, 1.0, 0.0], f(steering) / 2.0)
            } else {
                frot([0.0, 1.0, 0.0], 0.0)
            };
            let hub = fmul(&steer, &frame);
            check("hub", &parts.wheels[i].hub, &hub);
            check(
                "wheel",
                &parts.wheels[i].wheel,
                &fmul(&frot([1.0, 0.0, 0.0], f(spin[i])), &hub),
            );
        }
        // The shadow ignores the lean and moves in world axes.
        assert_eq!(parts.shadow.m[..3], pose.matrix.m[..3]);
        assert_eq!(
            fx::sub3(parts.shadow.m[3], pose.matrix.m[3]),
            tmds_core::cars::SHADOW_OFFSET
        );
    }
    assert_eq!(compared, 600 * 9);
}

#[test]
fn directions_are_the_documented_ones() {
    let lib = library();
    let still = CarPose {
        matrix: Mtx43::IDENTITY,
        compression: [0x100; 4],
        ..CarPose::default()
    };
    let at =
        |car: Environment, pose: &CarPose, source| lib.rig(car).assemble(pose, source).unwrap();
    let parts = at(Environment::Rally, &still, PoseSource::Physics);
    // Left is +X; compression lifts the wheel.
    let pos = |w: WheelId| parts.matrix(Part::Wheel(w)).m[3];
    assert_eq!(pos(WheelId::FrontLeft), [0x800, 0x600, 0x1800]);
    assert_eq!(pos(WheelId::FrontRight), [-0x800, 0x600, 0x1800]);
    assert_eq!(pos(WheelId::RearLeft), [0x900, 0x600, -0x1000]);
    assert_eq!(pos(WheelId::RearRight), [-0x900, 0x600, -0x1000]);
    assert_eq!(parts.body, Mtx43::IDENTITY);

    // Steering left turns the front wheels' and hubs' forward row to +X, by half the value; the rear stays.
    let left = CarPose {
        steering: 0x1000,
        spin: [0x400; 4],
        ..still
    };
    let parts = at(Environment::Rally, &left, PoseSource::Physics);
    let hub = parts.matrix(Part::Hub(WheelId::FrontRight)).to_f64();
    assert!((hub[2][0] - 0.5f64.sin()).abs() < 2e-3, "{hub:?}");
    assert_eq!(
        parts.matrix(Part::Hub(WheelId::RearLeft)).m[2],
        [0, 0, fx::ONE]
    );
    // A forward spin takes the top of the tyre forward; hubs do not spin.
    let rear = parts.matrix(Part::Wheel(WheelId::RearLeft));
    assert!(rear.m[1][2] > 0, "{rear:?}");

    // A positive lean raises the left side; the origin stays. On the Desert car the left wheels go with it when
    // the car is driven, not when it is replayed.
    let lean = CarPose {
        body_roll: 0x200,
        ..still
    };
    let up = |car, source, w: WheelId| {
        let p = at(car, &lean, source);
        assert!(p.body.m[0][1] > 0);
        assert_eq!(p.body.m[3], [0; 3]);
        p.wheels[w.index()].wheel.m[3][1] - 0x600
    };
    let lift = fx::mul(0x200, 0x1333);
    use Environment::{Desert, Stadium};
    use PoseSource::{Physics, Recording};
    assert_eq!(up(Desert, Physics, WheelId::FrontLeft), lift);
    assert_eq!(up(Desert, Physics, WheelId::RearLeft), lift);
    assert_eq!(up(Desert, Physics, WheelId::FrontRight), 0);
    assert_eq!(up(Desert, Recording, WheelId::FrontLeft), 0);
    assert_eq!(up(Stadium, Physics, WheelId::FrontLeft), 0);
}

#[test]
fn recorded_compression_is_doubled_and_not_clamped() {
    let lib = library();
    let rig = lib.rig(Environment::Stadium);
    let pose = CarPose::recorded(Mtx43::IDENTITY, 0, 0, 7, [0, 1, 128, 255]);
    assert_eq!(pose.spin, [7; 4]);
    let drawn = |source| {
        rig.assemble(&pose, source)
            .unwrap()
            .wheels
            .map(|w| w.visual_compression)
    };
    assert_eq!(drawn(PoseSource::Recording), [0, 2, 256, 510]);
    assert_eq!(drawn(PoseSource::Physics), [0x40, 0x40, 256, 510]);
    // What `CarRecording::writeFrame` makes of 510 and of anything more is the same byte.
    let written = |c: i32| (c >> 1).min(0xFF) as u8;
    assert_eq!(written(510), RECORDED_COMPRESSION_CAP);
    assert_eq!(written(0x700), RECORDED_COMPRESSION_CAP);
    assert_eq!(written(509), RECORDED_COMPRESSION_CAP - 1);
}

#[test]
fn extreme_poses_do_not_panic() {
    let extremes = [i32::MIN, i32::MIN + 1, -1, 0, 1, 0x6488, i32::MAX];
    let mut rng = Rng::new(11);
    let (mut ok, mut angles) = (0, 0);
    for round in 0..20_000 {
        let mut v = || extremes[rng.below(extremes.len())];
        let mut pose = CarPose {
            matrix: Mtx43::default(),
            body_roll: v(),
            steering: v(),
            spin: std::array::from_fn(|_| v()),
            compression: std::array::from_fn(|_| v()),
        };
        for x in pose.matrix.m.iter_mut().flatten() {
            *x = v();
        }
        let rig = CarRig {
            car: Environment::ALL[round % 3],
            wheels: std::array::from_fn(|_| std::array::from_fn(|_| v())),
            radius: [v(); 4],
            visual_min: v(),
            visual_max: v(),
        };
        let source = [PoseSource::Physics, PoseSource::Recording][round % 2];
        let bad = pose.body_roll == i32::MIN || pose.spin.contains(&i32::MIN);
        match rig.assemble(&pose, source) {
            Ok(_) => {
                assert!(!bad);
                ok += 1;
            }
            Err(CarError::Angle { raw, .. }) => {
                assert!(bad && raw == i32::MIN);
                angles += 1;
            }
            Err(e) => panic!("{e}"),
        }
    }
    assert!(ok > 5000 && angles > 5000, "{ok} {angles}");
}

// ---- Rest pose. ----

#[test]
fn the_resting_car_is_in_balance_with_its_tyres_on_the_ground() {
    let p = params();
    for car in Environment::ALL {
        let r = RestPose::closed_form(car, &p).unwrap();
        // Four springs carry gravity; their pull about the origin cancels front to back.
        let k = fx::to_f64(p.numbers.suspension_force_linear_y);
        let (cf, cr) = (f64::from(r.front), f64::from(r.rear));
        let g = -f64::from(gravity(car));
        assert!((2.0 * k * (cf + cr) - g).abs() <= 2.0 * k, "{car:?}");
        let (zf, zr) = (f64::from(p.front_wheel[2]), -f64::from(p.rear_wheel[2]));
        assert!((cf * zf - cr * zr).abs() <= zf + zr);
        // On the pitched car each tyre's bottom is its compression below the ground.
        let pitch = fx::to_f64(r.pitch);
        for (c, w, radius) in [
            (cf, p.front_wheel, p.numbers.front_radius),
            (cr, p.rear_wheel, p.numbers.rear_radius),
        ] {
            let bottom =
                f64::from(r.origin_height) + f64::from(w[1] - radius) + pitch * f64::from(w[2]);
            assert!((bottom + c).abs() < 3.0, "{car:?} {bottom} {c}");
        }
        // Level, on a ground at y = 5: wheels within the ignored pitch of the ground.
        let pose = r.pose(r.level_matrix([7, 5 << 12, 9]));
        let parts = CarRig::new(car, &p)
            .assemble(&pose, PoseSource::Physics)
            .unwrap();
        for w in parts.wheels {
            let bottom = w.wheel.m[3][1] - p.numbers.front_radius - (5 << 12);
            assert!(bottom.abs() < 0x40, "{car:?} {bottom}");
        }
    }
}

#[test]
fn a_car_at_rest_on_a_start_stands_on_its_surface() {
    let p = params();
    // A start turned a quarter, dropped on a surface at y = 3.
    let surface = [0x54321, 3 << 12, 0x12345];
    let dropped = [surface[0], surface[1] - 0xB8, surface[2]];
    let direction = [fx::ONE, 0, 0];
    let mut start = Start {
        point: StartPoint {
            piece: 0,
            piece_position: [0; 3],
            offset: [0; 3],
            rotated_offset: [0; 3],
            point: dropped,
            direction,
        },
        bodies: Vec::new(),
        drop: Drop {
            point: dropped,
            hit: Some(DropHit {
                surface: DropSurface::Ground,
                point: surface,
                distance: 0,
            }),
        },
        matrix: tmds_core::tracks::start_matrix(dropped, direction).unwrap(),
        camera: None,
    };
    for car in Environment::ALL {
        let r = RestPose::closed_form(car, &p).unwrap();
        let m = r.start_matrix(&start).unwrap();
        assert_eq!(m.m[..3], start.matrix.m[..3]);
        assert_eq!(
            m.m[3],
            [surface[0], surface[1] + r.origin_height, surface[2]]
        );
        let bottoms = |m: Mtx43| {
            CarRig::new(car, &p)
                .assemble(&r.pose(m), PoseSource::Physics)
                .unwrap()
                .wheels
                .map(|w| w.centre[1] - p.numbers.front_radius - surface[1])
        };
        assert!(
            bottoms(m).iter().all(|b| b.abs() < 0x40),
            "{:?}",
            bottoms(m)
        );
        // The start matrix itself is off by the difference of the two heights.
        let off = -0xB8 - r.origin_height;
        assert!(off.abs() > 0x40);
        assert!(bottoms(start.matrix).iter().all(|b| (b - off).abs() < 0x40));
    }
    start.drop.hit = None;
    let r = RestPose::closed_form(Environment::Rally, &p).unwrap();
    assert_eq!(r.start_matrix(&start), None);
}

#[test]
fn axles_of_different_height_are_solved_separately() {
    let mut p = params();
    p.front_wheel[1] += 0x100;
    let r = RestPose::closed_form(Environment::Stadium, &p).unwrap();
    let pitch = fx::to_f64(r.pitch);
    for (c, w, radius) in [
        (r.front, p.front_wheel, p.numbers.front_radius),
        (r.rear, p.rear_wheel, p.numbers.rear_radius),
    ] {
        let bottom =
            f64::from(r.origin_height) + f64::from(w[1] - radius) + pitch * f64::from(w[2]);
        assert!((bottom + f64::from(c)).abs() < 3.0, "{r:?} {bottom}");
    }
}

#[test]
fn rest_pose_refuses_impossible_cars() {
    for f in [
        (|p| p.front_wheel[2] = 0) as fn(&mut CarParams),
        |p| p.rear_wheel[2] = 0,
        |p| p.rear_wheel[2] = i32::MAX,
        |p| p.numbers.suspension_force_linear_y = 0,
        |p| p.numbers.suspension_force_linear_y = i32::MIN,
        // Soft springs or short travel: the car would sit on its stops.
        |p| p.numbers.suspension_force_linear_y = 1,
        |p| p.numbers.wheel_travel_phys = 4,
        |p| p.numbers.wheel_travel_phys = i32::MIN,
    ] {
        let mut p = params();
        f(&mut p);
        let e = RestPose::closed_form(Environment::Rally, &p).unwrap_err();
        assert!(matches!(e, NotComputable::Value { .. }), "{e}");
    }
}

#[test]
fn hand_made_parameters_do_not_panic() {
    let extremes = [i32::MIN, -1, 0, 1, 0x1000, 0x100_0000, i32::MAX];
    let mut rng = Rng::new(23);
    let base = library().vehicles;
    let (mut figures, mut rests) = (0, 0);
    for _ in 0..20_000 {
        let mut v = base.clone();
        let p = &mut v.cars[0];
        for _ in 0..rng.below(4) {
            let mut x = || extremes[rng.below(extremes.len())];
            let values: [i32; 4] = std::array::from_fn(|_| x());
            let g = rng.below(p.gears.len());
            match rng.below(9) {
                0 => p.numbers.rpm_max = values[0],
                1 => p.numbers.rpm_auto_upshift = values[0],
                2 => p.numbers.suspension_force_linear_y = values[0],
                3 => p.front_wheel = [values[0], values[1], values[2]],
                4 => p.rear_wheel = [values[0], values[1], values[2]],
                5 => p.gears[g].speed = values[0],
                6 => p.gears[g].seconds = values[0],
                7 => p.numbers.wheel_travel_phys = values[0],
                _ => p.numbers.front_radius = values[0],
            }
        }
        let car = Environment::Stadium;
        if let Ok(f) = Figures::new(&v, car) {
            figures += 1;
            for t in [0.0, 1.0, 50.0, 1e6] {
                if let Ok(s) = f.time_to(t) {
                    assert!(s.is_finite() && s >= 0.0);
                }
            }
        }
        if let Ok(g) = Gearbox::new(v.car(car)) {
            g.top_speed();
            for rpm in extremes {
                for gear in -2..6 {
                    g.torque(gear, rpm);
                }
            }
        }
        if let Ok(r) = RestPose::closed_form(car, v.car(car)) {
            rests += 1;
            let pose = r.pose(r.level_matrix([i32::MAX, i32::MIN, 0]));
            CarRig::new(car, v.car(car))
                .assemble(&pose, PoseSource::Physics)
                .unwrap();
        }
    }
    assert!(figures > 1000 && rests > 1000, "{figures} {rests}");
}

// ---- Skins. ----

#[test]
fn skins_and_locks() {
    let shop = library().skins;
    assert_eq!(shop.skins.len(), 48);
    let s = shop.get(Environment::Desert, 7).unwrap();
    assert_eq!((s.lock_bit, s.price, s.free), (23, 230, false));
    assert_eq!((s.number(), s.plain_name().as_str()), (8, "Skin 8"));
    assert!(shop.skins.iter().all(|s| s.placeholder_name));
    assert_eq!(shop.of(Environment::Rally).count(), 16);
    assert!(shop.get(Environment::Rally, 16).is_none());

    let new = SkinLocks::default();
    let car = Environment::Desert;
    assert_eq!(shop.is_locked(car, 7, &new, false), Some(true));
    assert_eq!(shop.is_locked(car, 7, &new, true), Some(false));
    // A free skin is never locked, whatever its bit says.
    assert_eq!(shop.is_locked(car, 5, &new, false), Some(false));
    assert_eq!(shop.is_locked(car, 16, &new, false), None);
    let mut bits = [true; SKIN_LOCK_BITS];
    bits[23] = false;
    let bought = SkinLocks { bits };
    assert_eq!(shop.state(car, 7, &bought), Some(SkinState::Bought));
    assert_eq!(shop.state(car, 8, &bought), Some(SkinState::Locked));
    assert_eq!(shop.state(car, 0, &bought), Some(SkinState::Free));
}

#[test]
fn shop_tables_that_break_the_games_rules_are_rejected() {
    let shop = |f: &dyn Fn(&mut Vec<Vec<L>>)| {
        let mut rows = skin_rows();
        f(&mut rows);
        CarLibrary::from_parts(&vehicles_chunk(&car_entries()), &shop_chunk(rows)).map(|l| l.skins)
    };
    let err = |f: &dyn Fn(&mut Vec<Vec<L>>)| shop(f).unwrap_err().to_string();
    assert!(err(&|r| r.truncate(47)).contains("47 rows"));
    assert!(err(&|r| r.push(r[0].clone())).contains("more than 48 rows"));
    assert!(err(&|r| r.swap(15, 16)).contains("car 1"));
    assert!(err(&|r| r.swap(5, 6)).contains("first 6"));
    assert!(err(&|r| r[20][3] = n(0)).contains("for sale"));
    assert!(err(&|r| r[2][1] = s("9")).contains("[2] is a string"));
    assert!(err(&|r| r[2][4] = n(9)).contains("[5]"));
    assert!(err(&|r| r[2].truncate(4)).contains("[5]"));
    let e = CarLibrary::from_parts(&vehicles_chunk(&car_entries()), &chunk(&[])).unwrap_err();
    assert!(matches!(e, CarError::Schema { .. }));
    // A real name is recognised.
    let named = shop(&|r| r[7][4] = s("Blue Lightning")).unwrap();
    assert!(!named.skins[7].placeholder_name && named.skins[8].placeholder_name);
    // The right words with another skin's number are not this skin's plain name.
    assert!(!shop(&|r| r[7][4] = s("StadiumSkin7")).unwrap().skins[7].placeholder_name);
}

// ---- Hostile chunks. ----

#[test]
fn damaged_chunks_never_panic() {
    let vehicles = vehicles_chunk(&car_entries());
    let shop = shop_chunk(skin_rows());
    for (which, good) in [(0, &vehicles), (1, &shop)] {
        let read = |bytes: &[u8]| {
            if which == 0 {
                CarLibrary::from_parts(bytes, &shop)
            } else {
                CarLibrary::from_parts(&vehicles, bytes)
            }
        };
        for len in 0..good.len() {
            assert!(read(&good[..len]).is_err(), "{which} {len}");
        }
        let mut rng = Rng::new(77 + which);
        let (mut ok, mut failed) = (0, 0);
        for _ in 0..6000 {
            let mut b = good.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(b.len());
                b[at] = rng.next_u64() as u8;
            }
            let Ok(lib) = read(&b) else {
                failed += 1;
                continue;
            };
            ok += 1;
            for car in Environment::ALL {
                let _ = lib.figures(car);
                if let Ok(r) = lib.rest_pose(car) {
                    let pose = r.pose(r.level_matrix([0; 3]));
                    lib.rig(car).assemble(&pose, PoseSource::Physics).unwrap();
                }
                assert_eq!(lib.skins.of(car).count(), 16);
                assert!(look_parts(car, 0, Look::RaceNear).is_ok());
            }
        }
        assert!(
            ok > 100 && failed > 100,
            "{which}: {ok} read, {failed} refused"
        );
    }
}
