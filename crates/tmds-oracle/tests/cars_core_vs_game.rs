//! L2 for M5: tmds-core's `cars` against the game's own car code host-built from the decompilation (`tmds_oracle::cars`), over
//! the ROM's three cars and all their skins, generated numbers and poses, and every record of the 270 medal ghosts.
//!
//! The game's side reads `config/vehicles` and `config/SkinShop` through its own Lua, the ghosts through `CarRecording`, and the
//! ROM's sine table; tmds-core parses the same chunks on its own (both get their bytes through tmds-core's `Rom` and `Vfs`).
//! Where a pose is compared, both sides get the same numbers: made up here, or read back from the game's own physics or
//! recording. What is compared, and what is not run, is listed in `docs/oracle.md`, "M5".
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use common::rom_bytes;
use tmds_core::cars::{
    self, CarError, CarLibrary, CarParams, CarPose, CarRig, FieldValue, Gear, Gearbox, Look,
    PoseSource, SKIN_LOCK_BITS, SkinLocks, SurfaceKind, WheelId,
};
use tmds_core::pieces::{Environment, model_file};
use tmds_core::rom::Rom;
use tmds_core::tracks::{Mtx43, TrackSource, fx};
use tmds_core::vfs::Vfs;
use tmds_oracle::cars::{
    CarFiles, CarGame, GameGears, GameParts, GameState, LOCK_BITS, LivePose, RecordedPose, Rows,
};
use tmds_oracle::g3d::G3dFile;
use tmds_oracle::{OracleError, game_code_built};

const ALL_CARS: [bool; 3] = [true; 3];

// ---- inputs ----

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    ROM.get_or_init(|| {
        Rom::open(BYTES.get_or_init(rom_bytes)).unwrap_or_else(|e| panic!("ROM: {e}"))
    })
}

fn vfs() -> Vfs<'static> {
    Vfs::from_rom(rom()).unwrap_or_else(|e| panic!("VFS: {e}"))
}

fn read(path: &str) -> Vec<u8> {
    vfs()
        .read_path(path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .into_owned()
}

/// The ROM's `FX_SinCosTable_` (ARM9 0x020D438C), as stored.
fn sine_table() -> &'static [u8] {
    let arm9 = rom().arm9().expect("ARM9");
    &arm9[0xD_438C..0xD_438C + tmds_oracle::tracks::SIN_COS_TABLE_BYTES]
}

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

/// The game's side of the ROM's chunks.
fn rom_files() -> &'static CarFiles {
    static F: OnceLock<CarFiles> = OnceLock::new();
    F.get_or_init(|| {
        CarFiles::new(
            &read(cars::VEHICLES_PATH),
            &read(cars::SKIN_SHOP_PATH),
            sine_table(),
        )
        .unwrap_or_else(|e| panic!("the ROM's chunks: {e}"))
    })
}

/// tmds-core's side.
fn library() -> &'static CarLibrary {
    static L: OnceLock<CarLibrary> = OnceLock::new();
    L.get_or_init(|| CarLibrary::from_vfs(&vfs()).unwrap_or_else(|e| panic!("CarLibrary: {e}")))
}

/// What `GraphicsManager::getModelSize` gives for a car's `lod1` (`graphics_manager.cpp`: the box's width, height and depth times
/// the position scale), read with NitroSystem's own accessors. Only the game's physics takes it.
fn model_size(car: Environment) -> [i32; 3] {
    static S: OnceLock<[[i32; 3]; 3]> = OnceLock::new();
    S.get_or_init(|| {
        Environment::ALL.map(|e| {
            let name = cars::skin_model(e, 0, Look::RaceNear).unwrap();
            let file = G3dFile::new(&read(&model_file(&name))).unwrap_or_else(|x| panic!("{x}"));
            let info = file.model_info(0).unwrap_or_else(|x| panic!("{name}: {x}"));
            let [w, h, d] = [3, 4, 5].map(|i| i64::from(info.box_[i]));
            [w, h, d].map(|v| ((v * i64::from(info.pos_scale) + 0x800) >> 12) as i32)
        })
    })[car.index()]
}

/// A session with all three cars loaded. The model sizes are read first: their reader takes the same lock.
fn open(files: &CarFiles) -> CarGame<'_> {
    let _ = Environment::ALL.map(model_size);
    let mut g = CarGame::open(files).unwrap_or_else(|e| panic!("session: {e}"));
    assert_eq!(g.load(ALL_CARS, 0), Ok(3));
    g
}

/// The followed player's car, at level 0.
fn near(g: &mut CarGame<'_>, car: Environment) {
    g.car(car.index(), 0, false, model_size(car))
        .unwrap_or_else(|e| panic!("{car:?}: {e}"));
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 16) % n
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        (i64::from(lo) + self.below((i64::from(hi) - i64::from(lo) + 1) as u64) as i64) as i32
    }
    fn any(&mut self) -> i32 {
        (self.next() >> 24) as i32
    }
    fn unit(&mut self) -> f64 {
        self.below(1 << 40) as f64 / (1u64 << 40) as f64
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
    /// Mostly from the range, sometimes an edge value or anything at all.
    fn value(&mut self, lo: i32, hi: i32, edges: &[i32]) -> i32 {
        match self.below(8) {
            0 => self.pick(edges),
            1 => self.any(),
            _ => self.range(lo, hi),
        }
    }
}

const EXTREMES: [i32; 9] = [
    i32::MIN,
    i32::MIN + 1,
    -0x1000,
    -1,
    0,
    1,
    0x1000,
    i32::MAX - 1,
    i32::MAX,
];

// ---- 1. the vehicle reader ----

/// The game's field of a key: the same name with a small first letter (`src/car/car_params.h` names its fields after the keys).
fn field_name(key: &str) -> String {
    let mut c = key.chars();
    c.next().map_or(String::new(), |f| {
        f.to_ascii_lowercase().to_string() + c.as_str()
    })
}

fn core_gears(p: &CarParams) -> GameGears {
    let pair = |g: &Gear| (g.speed, g.seconds);
    GameGears {
        forward: p.gears.iter().map(pair).collect(),
        reverse: pair(&p.reverse),
        rpm_max: p.numbers.rpm_max,
        rpm_full_engine_braking: p.numbers.rpm_full_engine_braking,
        rpm_auto_upshift: p.numbers.rpm_auto_upshift,
        torque_engine_braking: p.numbers.torque_engine_braking,
    }
}

/// Every key of a car; returns how many were compared.
fn same_params(g: &mut CarGame<'_>, p: &CarParams) -> usize {
    let car = p.car.index();
    let numbers = g.numbers(car).unwrap_or_else(|e| panic!("{e}"));
    let rest = g.rest(car).unwrap_or_else(|e| panic!("{e}"));
    let mut seen = BTreeSet::new();
    let mut keys = 0;
    for f in cars::vehicle_fields() {
        let at = format!("{:?}.{}", p.car, f.key);
        match (f.key, p.value(f.key).expect("a key of the list")) {
            (_, FieldValue::Number(v)) => {
                let name = field_name(f.key);
                let (_, game) = numbers
                    .iter()
                    .find(|(n, _)| *n == name)
                    .unwrap_or_else(|| panic!("{at}: the game has no {name}"));
                assert_eq!(*game, v, "{at}");
                assert!(seen.insert(name), "{at}: twice");
            }
            ("FrontWheel", FieldValue::Vector(v)) => {
                assert_eq!((rest.front_wheel, rest.wheels.0), (v, v), "{at}");
            }
            ("RearWheel", FieldValue::Vector(v)) => {
                assert_eq!((rest.rear_wheel, rest.wheels.1), (v, v), "{at}");
            }
            ("ChassisExtentRightFront", FieldValue::Vector(v)) => {
                assert_eq!(rest.chassis_right_front, v, "{at}");
            }
            ("ChassisExtentRightRear", FieldValue::Vector(v)) => {
                assert_eq!(rest.chassis_right_rear, v, "{at}");
            }
            (_, FieldValue::Bool(v)) => assert_eq!(rest.use_spring_steering, v, "{at}"),
            (_, FieldValue::Gears(_)) => assert_eq!(rest.gears, core_gears(p), "{at}"),
            (_, other) => panic!("{at}: {other:?}"),
        }
        keys += 1;
    }
    assert_eq!(seen.len(), numbers.len(), "numbers only the game has");
    assert_eq!(
        (rest.wheels.2, rest.wheels.3),
        (p.numbers.front_radius, p.numbers.rear_radius),
        "getWheels' radii"
    );
    keys
}

/// `surfaceParams`, and the numbers in force on each surface; returns how many surfaces have an entry.
fn same_surfaces(g: &mut CarGame<'_>, lib: &CarLibrary) -> usize {
    let five = |s: cars::SurfaceNumbers| {
        [
            s.side_friction,
            s.steer_when_fast,
            s.steer_when_slow,
            s.angular_friction_y_ground,
            s.normal_driving_friction,
        ]
    };
    let mut entries = 0;
    for i in 0..12 {
        let core = lib.vehicles.surfaces.get(i).copied().flatten().map(five);
        assert_eq!(g.surface(i as i32), Ok(core), "surface {i}");
        entries += usize::from(core.is_some());
    }
    for car in Environment::ALL {
        near(g, car);
        for kind in SurfaceKind::ALL {
            assert_eq!(
                g.on_surface(kind as i32),
                Ok(five(lib.vehicles.on_surface(car, kind))),
                "{car:?} on {kind:?}"
            );
        }
    }
    entries
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn vehicle_parameters_agree() {
    built();
    let lib = library();
    let mut g = open(rom_files());
    let keys: usize = Environment::ALL
        .iter()
        .map(|&e| same_params(&mut g, lib.params(e)))
        .sum();
    assert_eq!(keys, 180);
    assert_eq!(same_surfaces(&mut g, lib), 3);
    // As a race loads them: only the cars it needs.
    for e in Environment::ALL {
        let mut only = [false; 3];
        only[e.index()] = true;
        assert_eq!(g.load(only, 0), Ok(1));
        assert_eq!(same_params(&mut g, lib.params(e)), 60);
        let other = (e.index() + 1) % 3;
        assert!(matches!(
            g.numbers(other),
            Err(OracleError::CarsRejected(_))
        ));
    }
    eprintln!("vehicles: 3 x 60 keys, together and one car at a time; 7 surfaces on 3 cars");
}

// A tiny Lua 5.0 chunk writer (our own bytes), as in tmds-core's tests.

#[derive(Clone, Debug, PartialEq)]
enum L {
    N(i32),
    S(String),
    B(bool),
    T(Vec<(L, L)>),
}

fn arr(items: Vec<L>) -> L {
    L::T((1..).map(|i: i32| L::N(i << 12)).zip(items).collect())
}

fn named(items: Vec<(String, L)>) -> L {
    L::T(items.into_iter().map(|(k, v)| (L::S(k), v)).collect())
}

#[derive(Default)]
struct Writer {
    constants: Vec<L>,
    code: Vec<u32>,
}

impl Writer {
    fn k(&mut self, k: &L) -> u32 {
        let at = self.constants.iter().position(|c| c == k);
        at.unwrap_or_else(|| {
            self.constants.push(k.clone());
            self.constants.len() - 1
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
            L::N(_) | L::S(_) => {
                let k = self.k(v);
                self.abx(1, reg, k); // LOADK
            }
            L::B(b) => self.abc(2, reg, u32::from(*b), 0), // LOADBOOL
            L::T(entries) => {
                self.abc(10, reg, 0, 0); // NEWTABLE
                for (key, value) in entries {
                    self.emit(key, reg + 1);
                    self.emit(value, reg + 2);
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
        let k = w.k(&L::S((*name).to_owned()));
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
    for v in [0, 0, 0, w.constants.len()] {
        put(&mut out, v);
    }
    for k in &w.constants {
        match k {
            L::N(x) => {
                out.push(3);
                out.extend_from_slice(&x.to_le_bytes());
            }
            L::S(x) => {
                out.push(4);
                put_str(&mut out, x);
            }
            other => panic!("{other:?} is no constant"),
        }
    }
    put(&mut out, 0);
    put(&mut out, w.code.len());
    for i in &w.code {
        out.extend_from_slice(&i.to_le_bytes());
    }
    out
}

/// A car with a value of its own in every key, `n` forward gears, the keys in a random order.
fn made_up_car(rng: &mut Rng, n: usize) -> Vec<(String, L)> {
    let mut used = BTreeSet::new();
    let mut number = |rng: &mut Rng| loop {
        let v = if rng.below(6) == 0 {
            rng.pick(&EXTREMES)
        } else {
            rng.any()
        };
        if used.insert(v) {
            return L::N(v);
        }
    };
    let mut out: Vec<(String, L)> = cars::vehicle_fields()
        .map(|f| {
            let v = match f.key {
                "UseSpringSteering" => L::B(rng.below(2) == 0),
                "Gears" => arr((0..=n)
                    .map(|_| arr(vec![number(rng), number(rng)]))
                    .collect()),
                k if k.starts_with("ChassisExtent") || k.ends_with("Wheel") => {
                    arr((0..3).map(|_| number(rng)).collect())
                }
                _ => number(rng),
            };
            (f.key.to_owned(), v)
        })
        .collect();
    for i in (1..out.len()).rev() {
        out.swap(i, rng.below(i as u64 + 1) as usize);
    }
    out
}

const SURFACE_KEYS: [&str; 5] = [
    "NormalDrivingFriction",
    "SideFriction",
    "SteerWhenFast",
    "SteerWhenSlow",
    "AngularFrictionYGround",
];

fn vehicles_chunk(cars: Vec<(String, L)>, surfaces: Vec<(String, L)>) -> Vec<u8> {
    chunk(&[
        ("carParams", named(cars)),
        ("surfaceParams", named(surfaces)),
    ])
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn vehicle_parameters_agree_on_generated_chunks() {
    built();
    let shop = read(cars::SKIN_SHOP_PATH);
    let mut rng = Rng(0x5EED_CA25);
    let (mut keys, mut entries, mut gears) = (0, 0, BTreeSet::new());
    for round in 0..60 {
        let made: Vec<(String, L)> = [
            ["Stadium", "STADIUM"],
            ["Desert", "deSert"],
            ["Rally", "rally"],
        ]
        .map(|n| {
            let count = 1 + rng.below(6) as usize;
            gears.insert(count);
            (rng.pick(&n).to_owned(), named(made_up_car(&mut rng, count)))
        })
        .to_vec();
        let mut surfaces: Vec<(String, L)> = SurfaceKind::ALL
            .iter()
            .filter_map(|s| {
                if rng.below(3) == 0 {
                    return None;
                }
                let v = SURFACE_KEYS.map(|k| (k.to_owned(), L::N(rng.any())));
                Some((s.name().to_owned(), named(v.to_vec())))
            })
            .collect();
        // A surface the game does not know, so that the table is never empty.
        surfaces.push(("Mud".into(), named(vec![("SideFriction".into(), L::N(1))])));
        let bytes = vehicles_chunk(made, surfaces);
        let lib =
            CarLibrary::from_parts(&bytes, &shop).unwrap_or_else(|e| panic!("round {round}: {e}"));
        let files = CarFiles::new(&bytes, &shop, sine_table())
            .unwrap_or_else(|e| panic!("round {round}: {e}"));
        let mut g = open(&files);
        for e in Environment::ALL {
            keys += same_params(&mut g, lib.params(e));
        }
        entries += same_surfaces(&mut g, &lib);
    }
    assert_eq!(keys, 60 * 180);
    assert_eq!(gears, (1..=6).collect());
    assert_eq!(entries, 274);
    eprintln!("generated vehicles: {keys} keys, {entries} surface entries, 1 to 6 gears");
}

/// Where tmds-core is stricter on purpose: a missing number is 0 to the game, an error to tmds-core.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_missing_number_is_zero_to_the_game_and_an_error_to_core() {
    built();
    let shop = read(cars::SKIN_SHOP_PATH);
    let mut rng = Rng(7);
    let mut car = made_up_car(&mut rng, 2);
    car.retain(|(k, _)| k != "SteerRate");
    let cars = ["Stadium", "Desert", "Rally"].map(|n| (n.to_owned(), named(car.clone())));
    let surface = vec![(
        "Grass".to_owned(),
        named(vec![("SideFriction".into(), L::N(5))]),
    )];
    let bytes = vehicles_chunk(cars.to_vec(), surface);
    let error = CarLibrary::from_parts(&bytes, &shop).unwrap_err();
    assert!(
        matches!(&error, CarError::Schema { at, .. } if at.contains("SteerRate")),
        "{error}"
    );
    let files = CarFiles::new(&bytes, &shop, sine_table()).unwrap();
    let mut g = open(&files);
    let numbers = g.numbers(0).unwrap();
    let steer = numbers.iter().find(|(n, _)| n == "steerRate").unwrap();
    assert_eq!(steer.1, 0);
    assert_eq!(
        numbers.iter().filter(|(_, v)| *v == 0).count(),
        1 + zeros(&car)
    );
    assert_eq!(g.surface(1), Ok(Some([5, 0, 0, 0, 0])));
}

fn zeros(car: &[(String, L)]) -> usize {
    car.iter().filter(|(_, v)| *v == L::N(0)).count()
}

// ---- 2. gearbox and wheel spin ----

/// `Gearbox::new`, `torque`, `top_speed` of these parameters; returns how many torques were compared.
fn same_gearbox(what: &str, g: &mut CarGame<'_>, p: &CarParams, rpms: &[i32]) -> usize {
    let game = g
        .gearbox(&core_gears(p))
        .unwrap_or_else(|e| panic!("{what}: {e}"));
    let core = Gearbox::new(p).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(game.gears.len(), core.gears.len(), "{what}");
    let all = game
        .gears
        .iter()
        .zip(&core.gears)
        .enumerate()
        .chain([(0, (&game.reverse, &core.reverse))]);
    for (i, (a, b)) in all {
        assert_eq!(
            (a.ratio, a.torque, a.start_rpm),
            (b.ratio, b.torque, b.start_rpm),
            "{what}: gear index {i}"
        );
        // Not set by gearboxSetGears in first gear and reverse; 0 there from GearboxGear's constructor.
        assert_eq!(b.downshift_rpm.is_none(), i == 0, "{what}: gear index {i}");
        assert_eq!(
            a.downshift_rpm,
            b.downshift_rpm.unwrap_or(0),
            "{what}: gear index {i}"
        );
    }
    assert_eq!(game.top_speed, core.top_speed(), "{what}: getTopSpeed");
    let mut n = 0;
    for gear in -1..=core.gears.len() as i32 {
        let mut at = rpms.to_vec();
        // Around every limit the function compares with.
        let start = match gear {
            0 => 0,
            -1 => core.reverse.start_rpm,
            i => core.gears[i as usize - 1].start_rpm,
        };
        for limit in [
            start,
            core.rpm_auto_upshift,
            core.rpm_max,
            core.rpm_full_engine_braking,
        ] {
            at.extend([-1, 0, 1].map(|d| limit.wrapping_add(d)));
        }
        let got = g
            .torque(gear, &at)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        for (rpm, t) in at.iter().zip(got) {
            assert_eq!(
                core.torque(gear, *rpm),
                Some(t),
                "{what}: gear {gear}, {rpm}"
            );
            n += 1;
        }
    }
    let past = core.gears.len() as i32 + 1;
    assert_eq!(core.torque(past, 0), None);
    assert!(matches!(
        g.torque(past, &[0]),
        Err(OracleError::CarsRejected(_))
    ));
    n
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn gearbox_agrees() {
    built();
    let lib = library();
    let mut g = open(rom_files());
    let mut torques = 0;
    let sweep: Vec<i32> = (-200..10_200).map(|r| r << 12).chain(EXTREMES).collect();
    for e in Environment::ALL {
        torques += same_gearbox(&format!("{e:?}"), &mut g, lib.params(e), &sweep);
    }
    assert_eq!(torques, 166_736);
    let mut rng = Rng(0x6EA2);
    let (mut boxes, mut generated) = (0, 0);
    for i in 0..4000 {
        let mut p = lib.params(Environment::Stadium).clone();
        let wild = i % 2 == 0;
        let mut pick = |lo, hi| {
            if wild {
                rng.value(lo, hi, &EXTREMES)
            } else {
                rng.range(lo, hi)
            }
        };
        let mut gear = |sign: i32| Gear {
            mph: 0,
            speed: pick(0x1000, 0xA_0000).wrapping_mul(sign),
            seconds: pick(0x200, 0x2_0000),
        };
        p.reverse = gear(-1);
        p.gears = (0..1 + i % 6).map(|_| gear(1)).collect();
        if !wild {
            p.gears.sort_by_key(|x| x.speed);
        }
        let n = &mut p.numbers;
        n.rpm_max = pick(0x80_0000, 0x280_0000);
        n.rpm_auto_upshift = pick(0x40_0000, 0x200_0000);
        n.rpm_full_engine_braking = pick(0x80_0000, 0x300_0000);
        n.torque_engine_braking = pick(-0x10_0000, 0);
        let rpms: Vec<i32> = (0..24)
            .map(|_| rng.value(0, 0x300_0000, &EXTREMES))
            .collect();
        generated += same_gearbox(&format!("made-up gearbox {i}"), &mut g, &p, &rpms);
        boxes += 1;
    }
    assert_eq!((boxes, generated), (4000, 791_856));
    let mut none = lib.params(Environment::Rally).clone();
    for count in [0, 7] {
        none.gears = vec![none.reverse; count];
        assert!(Gearbox::new(&none).is_err());
        assert!(matches!(
            g.gearbox(&core_gears(&none)),
            Err(OracleError::CarsRejected(_))
        ));
    }
    eprintln!("gearbox: 3 cars with {torques} torques, {boxes} made-up with {generated}");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn wheel_spin_agrees() {
    built();
    let lib = library();
    let radii = Environment::ALL.map(|e| lib.rig(e).radius);
    let mut cases: Vec<[i32; 3]> = Vec::new();
    for angle in EXTREMES.into_iter().chain([
        fx::TWO_PI - 1,
        fx::TWO_PI,
        fx::TWO_PI + 1,
        -fx::TWO_PI,
        0x333,
        -0x333,
    ]) {
        for speed in EXTREMES.into_iter().chain([0x4000, -0x4000, 100 << 12]) {
            for radius in EXTREMES.into_iter().chain(radii.into_iter().flatten()) {
                cases.push([angle, speed, radius]);
            }
        }
    }
    let mut rng = Rng(0x5915);
    for _ in 0..200_000 {
        let radius = rng.pick(&radii.concat());
        cases.push([
            rng.value(0, fx::TWO_PI, &EXTREMES),
            rng.value(-0x8000, 0x8000, &EXTREMES),
            rng.value(radius, radius, &EXTREMES),
        ]);
    }
    let mut g = open(rom_files());
    let got = g.spin(&cases).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(got.len(), cases.len());
    let mut capped = 0;
    for ([angle, speed, radius], game) in cases.iter().zip(got) {
        assert_eq!(
            cars::spin_step(*angle, *speed, *radius),
            game,
            "angle {angle}, speed {speed}, radius {radius}"
        );
        capped += usize::from(game == cars::spin_step(*angle, speed.signum() << 20, 0x1000));
    }
    // Both kinds: turns at the cap, and slower ones.
    assert_eq!((cases.len(), capped), (203_780, 90_210));
    eprintln!("spin: {} cases, {capped} at the cap", cases.len());
}

// ---- 3. part matrices ----

fn rows(m: &Mtx43) -> Rows {
    m.m
}

/// Where tmds-core's parts differ from the game's, by name; empty when all agree. `pose` holds the numbers the game had.
fn differences(rig: &CarRig, pose: &CarPose, source: PoseSource, game: &GameParts) -> Vec<String> {
    let core = rig
        .assemble(pose, source)
        .unwrap_or_else(|e| panic!("{pose:?}: {e}"));
    let mut out = Vec::new();
    let mut check = |what: String, same: bool| {
        if !same {
            out.push(what);
        }
    };
    check("body".into(), rows(&core.body) == game.body);
    check("shadow".into(), rows(&core.shadow) == game.shadow);
    let given = game.given.as_ref().expect("a car at level 0");
    let drawn = game.wheels.as_ref().expect("wheels at level 0");
    assert_eq!(*drawn, given.wheels, "playerCarUpdate copies setWheel's");
    let hubs = rig.car == Environment::Stadium;
    assert_eq!(game.hubs.is_some(), hubs, "only the Stadium car has hubs");
    if let Some(h) = &game.hubs {
        assert_eq!(*h, given.hubs, "playerCarUpdate copies setHubMatrix's");
    }
    for w in WheelId::ALL {
        let (i, p) = (w.index(), &core.wheels[w.index()]);
        check(format!("wheel {i}"), rows(&p.wheel) == given.wheels[i]);
        check(format!("hub {i}"), rows(&p.hub) == given.hubs[i]);
        if source == PoseSource::Physics {
            check(
                format!("compression {i}"),
                p.visual_compression == given.compression[i],
            );
        }
        // The hub stands at H's place, which is the centre wherever the Desert's lift is not added.
        if rig.car != Environment::Desert || source == PoseSource::Recording || pose.body_roll == 0
        {
            check(format!("centre {i}"), p.centre == given.hubs[i][3]);
        }
    }
    out
}

/// A car matrix as in a race: any heading, pitch and bank, inside the track's bounds.
fn turned(rng: &mut Rng) -> Rows {
    let [a, b, c] = [0; 3].map(|_| (rng.unit() - 0.5) * std::f64::consts::TAU);
    let ((sa, ca), (sb, cb), (sc, cc)) = (a.sin_cos(), b.sin_cos(), c.sin_cos());
    let r = [
        [cc * ca + sc * sb * sa, sc * cb, -cc * sa + sc * sb * ca],
        [-sc * ca + cc * sb * sa, cc * cb, sc * sa + cc * sb * ca],
        [cb * sa, -sb, cb * ca],
    ]
    .map(|row| row.map(|v| (v * 4096.0).round() as i32));
    let t = [
        rng.range(-0x3_0000, 0x29_0000),
        rng.range(-0x1000, 0x10_0000),
        rng.range(-0x3_0000, 0x29_0000),
    ];
    [r[0], r[1], r[2], t]
}

fn any_matrix(rng: &mut Rng) -> Rows {
    match rng.below(8) {
        0 => std::array::from_fn(|_| std::array::from_fn(|_| rng.range(-0x1000, 0x1000))),
        1 => {
            std::array::from_fn(|_| std::array::from_fn(|_| rng.value(-0x1000, 0x1000, &EXTREMES)))
        }
        2 => std::array::from_fn(|_| std::array::from_fn(|_| rng.any())),
        _ => turned(rng),
    }
}

/// Not `i32::MIN`, which both sides refuse (`refusals_agree`).
fn any_angle(rng: &mut Rng, lo: i32, hi: i32, edges: &[i32]) -> i32 {
    rng.value(lo, hi, edges).max(i32::MIN + 1)
}

fn any_roll(rng: &mut Rng, max: i32) -> i32 {
    if rng.below(6) == 0 {
        return 0;
    }
    let mut edges = vec![
        max,
        -max,
        0x333,
        0x334,
        -0x333,
        -0x334,
        fx::TWO_PI,
        -fx::TWO_PI,
    ];
    edges.extend(EXTREMES);
    any_angle(rng, -max, max, &edges)
}

/// The game's live car in this pose against tmds-core; the spin tmds-core draws is the angle the game's wheels then had.
fn live_differences(g: &mut CarGame<'_>, rig: &CarRig, p: &LivePose) -> Vec<String> {
    let (state, game) = g.live(p).unwrap_or_else(|e| panic!("{p:?}: {e}"));
    assert_eq!(state.matrix, p.matrix);
    for w in 0..4 {
        // updateWheels turns a rear wheel by the gearbox's spin (always 0) when that is faster than the car, and i32::MIN
        // stays below 0 when negated. No car is that fast.
        let speed = if w >= 2 && p.speed == i32::MIN {
            0
        } else {
            p.speed
        };
        assert_eq!(
            state.rotation[w],
            cars::spin_step(p.rotation[w], speed, rig.radius[w]),
            "wheel {w}'s rotation: {p:?}"
        );
    }
    differences(rig, &pose_of(&state), PoseSource::Physics, &game)
}

fn pose_of(s: &GameState) -> CarPose {
    CarPose {
        matrix: Mtx43 { m: s.matrix },
        body_roll: s.body_roll,
        steering: s.steering,
        spin: s.rotation,
        compression: s.compression,
    }
}

fn recorded_differences(rig: &CarRig, p: &RecordedPose, game: &GameParts) -> Vec<String> {
    let pose = CarPose::recorded(
        Mtx43 { m: p.matrix },
        p.body_roll,
        p.steering,
        p.wheel_angle,
        p.compressions,
    );
    differences(rig, &pose, PoseSource::Recording, game)
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn physics_takes_the_same_car() {
    built();
    let lib = library();
    let mut g = open(rom_files());
    for e in Environment::ALL {
        let p = g.car(e.index(), 0, false, model_size(e)).unwrap();
        let rig = lib.rig(e);
        assert_eq!(p.gravity, cars::gravity(e), "{e:?}");
        assert_eq!(
            p.top_speed,
            Gearbox::new(lib.params(e)).unwrap().top_speed(),
            "{e:?}"
        );
        assert_eq!((p.wheel_pos, p.radius), (rig.wheels, rig.radius), "{e:?}");
        assert_eq!(p.visual_min, [rig.visual_min; 4], "{e:?}");
        assert_eq!(p.visual_max, [rig.visual_max; 4], "{e:?}");
        assert_eq!(
            p.travel,
            [lib.params(e).numbers.wheel_travel_phys; 4],
            "{e:?}"
        );
        let (holders, direction) = g.material().unwrap();
        // The body's counted pointer and one per hub: the game's cast from Visual to VisualShader holds on this host.
        assert_eq!(holders, if e == Environment::Stadium { 5 } else { 1 });
        assert_eq!(
            Some(direction),
            fx::normalize(cars::SHADOW_DIRECTION),
            "the shadow's direction"
        );
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn parts_agree_on_generated_poses() {
    built();
    const POSES: usize = 40_000;
    let lib = library();
    let mut g = open(rom_files());
    let mut rng = Rng(0xCA2_9053);
    let (mut live, mut recorded, mut leaned, mut far) = (0, 0, 0, 0);
    for e in Environment::ALL {
        let rig = lib.rig(e);
        let max = lib.params(e).numbers.body_roll_max;
        let mut limits = vec![rig.visual_min, rig.visual_max];
        limits.extend(limits.clone().iter().flat_map(|v| [v - 1, v + 1]));
        limits.extend(EXTREMES);
        near(&mut g, e);
        for i in 0..POSES {
            let p = LivePose {
                matrix: any_matrix(&mut rng),
                body_roll: any_roll(&mut rng, max),
                steering: rng.value(-0xFFF, 0x1000, &EXTREMES),
                rotation: [0; 4].map(|_| rng.value(0, fx::TWO_PI, &EXTREMES)),
                compression: [0; 4]
                    .map(|_| rng.value(rig.visual_min - 0x100, rig.visual_max + 0x100, &limits)),
                speed: if i % 4 == 0 {
                    0
                } else {
                    rng.value(-0x8000, 0x8000, &EXTREMES)
                },
            };
            let d = live_differences(&mut g, &rig, &p);
            assert_eq!(d, Vec::<String>::new(), "{e:?}, live: {p:?}");
            live += 1;
            leaned += usize::from(e == Environment::Desert && p.body_roll != 0);
        }
        let recording = |rng: &mut Rng| RecordedPose {
            matrix: any_matrix(rng),
            body_roll: any_roll(rng, 0x3F8),
            steering: rng.value(-0x2000, 0x1FC0, &EXTREMES),
            wheel_angle: any_angle(rng, 0, fx::TWO_PI, &EXTREMES),
            compressions: (rng.next() >> 20).to_le_bytes()[..4].try_into().unwrap(),
        };
        for _ in 0..POSES {
            let p = recording(&mut rng);
            let game = g.recorded(&p).unwrap_or_else(|x| panic!("{p:?}: {x}"));
            let d = recorded_differences(&rig, &p, &game);
            assert_eq!(d, Vec::<String>::new(), "{e:?}, recorded: {p:?}");
            recorded += 1;
        }
        // Another player's car: the body (lod3) and the shadow only, placed the same way.
        g.car(e.index(), 5, true, model_size(e)).unwrap();
        for _ in 0..2000 {
            let p = recording(&mut rng);
            let game = g.recorded(&p).unwrap_or_else(|x| panic!("{p:?}: {x}"));
            assert_eq!((game.given, game.wheels, game.hubs), (None, None, None));
            let m = Mtx43 { m: p.matrix };
            assert_eq!(
                rows(&cars::body_matrix(&m, p.body_roll).unwrap()),
                game.body
            );
            assert_eq!(rows(&cars::shadow_matrix(&m)), game.shadow);
            far += 1;
        }
    }
    assert_eq!((live, recorded, far), (3 * POSES, 3 * POSES, 6000));
    assert_eq!(leaned, 33_118);
    eprintln!(
        "poses: {live} live ({leaned} of a leaning Desert car), {recorded} recorded, {far} at level 2"
    );
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn parts_agree_on_every_medal_ghost_record() {
    built();
    let vfs = vfs();
    let mut g = open(rom_files());
    let (mut ghosts, mut records, mut capped) = ([0; 3], 0usize, 0);
    let mut loaded = None;
    for s in TrackSource::all() {
        let Some(paths) = s.ghost_paths() else {
            continue;
        };
        let car = s.folder_environment.expect("a race's environment");
        let rig = library().rig(car);
        if loaded != Some(car) {
            near(&mut g, car);
            loaded = Some(car);
        }
        for path in paths {
            let bytes = vfs
                .read_path(&path)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            let ends = g.ghost(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
            let mut cap = false;
            for (i, end) in ends.iter().enumerate() {
                let r = g
                    .ghost_step()
                    .unwrap_or_else(|e| panic!("{path}, record {i}: {e}"));
                assert_eq!(r.position, *end, "{path}: the end of record {i}");
                let d = recorded_differences(&rig, &r.pose, &r.parts);
                assert_eq!(d, Vec::<String>::new(), "{path}, record {i}: {:?}", r.pose);
                cap |= r.pose.compressions.contains(&0xFF);
            }
            assert!(matches!(g.ghost_step(), Err(OracleError::CarsRejected(_))));
            ghosts[car.index()] += 1;
            records += ends.len();
            capped += usize::from(cap);
        }
    }
    assert_eq!(ghosts, [90; 3]);
    eprintln!("ghosts: 270 files, {records} records; {capped} files reach the compression cap");
    // More than the drives hold: the game reads two files into the leftovers behind them, and one past its damage.
    assert_eq!((records, capped), (817_934, 268));
}

// ---- 4. the rest pose ----

/// The car at the closed form's height and pitch, unturned.
fn resting(rest: &cars::RestPose) -> Rows {
    let s = f64::from(rest.pitch) / 4096.0;
    let c = (1.0 - s * s).sqrt();
    let f = |v: f64| (v * 4096.0).round() as i32;
    [
        [0x1000, 0, 0],
        [0, f(c), f(-s)],
        [0, f(s), f(c)],
        [0x10_0000, rest.origin_height, 0x10_0000],
    ]
}

/// What the physics settles to: the last state, and the step after which nothing moved any more.
fn settle(g: &mut CarGame<'_>, rig: &CarRig, start: Rows, steps: usize) -> (GameState, usize) {
    let mut last = g.put_down(start).unwrap_or_else(|e| panic!("{e}"));
    let mut frozen = 0;
    for i in 1..=steps {
        let (s, game) = g.step().unwrap_or_else(|e| panic!("step {i}: {e}"));
        // Every step's pose, from the physics itself, goes through tmds-core too.
        let d = differences(rig, &pose_of(&s), PoseSource::Physics, &game);
        assert_eq!(d, Vec::<String>::new(), "step {i}: {s:?}");
        assert_eq!(s.collisions, 0, "the chassis hit the ground");
        if s.matrix[3] != last.matrix[3] || s.compression != last.compression {
            frozen = i;
        }
        last = s;
    }
    (last, frozen)
}

/// Which damping terms [`balance`] takes out; both, except in the negative controls.
#[derive(Clone, Copy)]
struct Damping {
    vertical: bool,
    pitch: bool,
}
const DAMPING: Damping = Damping {
    vertical: true,
    pitch: true,
};

/// The balance of the game's springs, in raw units: what `RestPose` states.
#[derive(Debug, Clone, Copy)]
struct Balance {
    front: f64,
    rear: f64,
    height: f64,
    /// The y of the forward row: the sine of the pitch.
    pitch: f64,
}

/// The vertical speed the dead zone's test and the damping see (raw): after gravity, before the springs.
fn sinking(car: Environment, s: &GameState) -> f64 {
    f64::from(s.velocity[1])
        + f64::from(cars::gravity(car)) * f64::from(cars::PHYSICS_STEP) / 4096.0
}

/// In the frozen state each step's gravity, springs and damping cancel, so the game's state solves for the balance without the
/// dead zone's error (`CarPhysics::applySuspension`; u: [`sinking`]; w: the pitch rate):
///   2 k (cf + cr) = g + 4 d u        and        2 P (cf zf - cr zr) = a w.
/// Front and rear compression with u = w = 0. Height and pitch are the **game's matrix**, moved by what the axles still have to
/// move: c is how far an axle's tyre is below its free place, so the origin sinks by the change of c between the axles.
fn balance(p: &CarParams, car: Environment, s: &GameState, damping: Damping) -> Balance {
    let n = &p.numbers;
    let f = |v: i32| f64::from(v);
    let one = 4096.0;
    let (k, d) = (
        f(n.suspension_force_linear_y) / one,
        f(n.suspension_friction_linear) / one,
    );
    let (pitch, a) = (
        f(n.suspension_force_pitch) / one,
        f(n.angular_friction_xz_ground) / one,
    );
    let (zf, zr) = (f(p.front_wheel[2]) / one, -f(p.rear_wheel[2]) / one);
    let (cf, cr) = (f(s.compression[0]), f(s.compression[2]));
    let u = if damping.vertical {
        sinking(car, s)
    } else {
        0.0
    };
    let w = if damping.pitch {
        f(s.angular_velocity[0])
    } else {
        0.0
    };
    let sum = cf + cr - 2.0 * d * u / k;
    let moment = cf * zf - cr * zr - a * w / (2.0 * pitch);
    let front = (sum * zr + moment) / (zf + zr);
    let rear = sum - front;
    let (df, dr) = (front - cf, rear - cr);
    Balance {
        front,
        rear,
        height: f(s.matrix[3][1]) - (df * zr + dr * zf) / (zf + zr),
        pitch: f(s.matrix[2][1]) + (dr - df) / (zf + zr),
    }
}

/// How far the closed form is from the solved balance: front, rear, height, pitch.
fn rest_errors(rest: &cars::RestPose, b: &Balance) -> [f64; 4] {
    [
        b.front - f64::from(rest.front),
        b.rear - f64::from(rest.rear),
        b.height - f64::from(rest.origin_height),
        b.pitch - f64::from(rest.pitch),
    ]
}

/// The bounds of [`rest_errors`], raw. Compressions: the closed form is rounded to a whole unit, so half of one. Height and pitch: that,
/// and what the game's matrix is off by itself, because every step truncates the products it is made of and rounds the rays'
/// lengths (up to 1.8 seen).
const REST_BOUNDS: [f64; 4] = [0.5, 0.5, 2.0, 2.0];

/// The fields of the closed form that some drop's balance contradicts.
fn rest_differences(rest: &cars::RestPose, solved: &[Balance]) -> Vec<&'static str> {
    let names = ["front", "rear", "origin_height", "pitch"];
    (0..4)
        .filter(|&i| {
            solved
                .iter()
                .any(|b| rest_errors(rest, b)[i].abs() > REST_BOUNDS[i])
        })
        .map(|i| names[i])
        .collect()
}

/// The largest |[`sinking`]| (raw) at which `steerAndMove` leaves a car without throttle where it is: its square, rounded to
/// fx32, is below 0x19A.
const DEAD_ZONE: i32 = 1295;

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn rest_pose_is_the_balance_of_the_games_physics() {
    built();
    assert!(
        fx::mul(DEAD_ZONE, DEAD_ZONE) < 0x19A && fx::mul(DEAD_ZONE + 1, DEAD_ZONE + 1) >= 0x19A
    );
    // By car: the compressions after the race's 16 steps, and twice the worst mean compression of all drops.
    let pinned = [([99, 178], 36), ([372, 464], 103), ([345, 359], 70)];
    let lib = library();
    let mut g = open(rom_files());
    for e in Environment::ALL {
        let (p, rig) = (lib.params(e), lib.rig(e));
        let rest = lib.rest_pose(e).unwrap();
        let (want_steps, want_worst) = pinned[e.index()];
        near(&mut g, e);
        let level = |y: i32| {
            [
                [0x1000, 0, 0],
                [0, 0x1000, 0],
                [0, 0, 0x1000],
                [0x10_0000, y, 0x10_0000],
            ]
        };
        // As a race does it: 0xB8 below the surface, 16 steps.
        let (race, frozen) = settle(&mut g, &rig, level(-0xB8), 16);
        let [f, r] = want_steps;
        assert_eq!((race.compression, frozen), ([f, f, r, r], 13), "{e:?}");

        let mut drops = Vec::new();
        for start in (-0x400..=0x600)
            .step_by(0x20)
            .map(level)
            .chain([resting(&rest)])
        {
            let (s, frozen) = settle(&mut g, &rig, start, 240);
            assert!(frozen < 200, "{e:?} from {start:?}: still moving");
            assert_eq!((s.touching, s.steering, s.body_roll), (4, 0, 0));
            assert_eq!(s.compression[0], s.compression[1]);
            assert_eq!(s.compression[2], s.compression[3]);
            // Half a unit: the game rounds gravity's part, `sinking` does not.
            let u = sinking(e, &s).abs();
            assert!(u <= f64::from(DEAD_ZONE) + 0.5, "{e:?}: {u}");
            drops.push(s);
        }
        assert_eq!(drops.len(), 82);
        // The mean compression is off by the damping of that speed against the springs, and by no more.
        let worst = drops
            .iter()
            .map(|s| (s.compression[0] + s.compression[2] - rest.front - rest.rear).abs())
            .max();
        let hidden = f64::from(DEAD_ZONE) * f64::from(p.numbers.suspension_friction_linear)
            / f64::from(p.numbers.suspension_force_linear_y);
        assert_eq!(worst, Some(want_worst), "{e:?}");
        assert!(f64::from(want_worst) / 2.0 <= hidden, "{e:?}: {hidden}");

        let solve =
            |damping| -> Vec<Balance> { drops.iter().map(|s| balance(p, e, s, damping)).collect() };
        let solved = solve(DAMPING);
        assert_eq!(
            rest_differences(&rest, &solved),
            Vec::<&str>::new(),
            "{e:?}"
        );

        // Deliberate errors: one unit in a compression, two in the height or the pitch, either way.
        for d in [-1, 1] {
            let with = |change: &dyn Fn(&mut cars::RestPose)| {
                let mut wrong = rest;
                change(&mut wrong);
                rest_differences(&wrong, &solved)
            };
            assert_eq!(with(&|r| r.front += d), ["front"], "{e:?} {d}");
            assert_eq!(with(&|r| r.rear += d), ["rear"], "{e:?} {d}");
            assert_eq!(
                with(&|r| r.origin_height += 2 * d),
                ["origin_height"],
                "{e:?} {d}"
            );
            assert_eq!(with(&|r| r.pitch += 2 * d), ["pitch"], "{e:?} {d}");
        }
        // And the balance is not true by itself: without either damping term it misses the closed form by 10 raw and more.
        for damping in [
            Damping {
                vertical: false,
                ..DAMPING
            },
            Damping {
                pitch: false,
                ..DAMPING
            },
        ] {
            let without = solve(damping);
            for i in [0, 1] {
                let miss = without.iter().map(|b| rest_errors(&rest, b)[i].abs());
                assert!(miss.fold(0.0, f64::max) > 10.0, "{e:?}");
            }
        }
        let range = |i: usize| {
            let v = solved.iter().map(|b| rest_errors(&rest, b)[i].abs());
            v.fold(0.0, f64::max)
        };
        eprintln!(
            "{e:?}: closed form {}/{}, height {}, pitch {}; 82 drops solve to it within {:.1}/{:.1}, {:.1}, {:.1}; \
             the dead zone hides {:.1} of {hidden:.1}",
            rest.front,
            rest.rear,
            rest.origin_height,
            rest.pitch,
            range(0),
            range(1),
            range(2),
            range(3),
            f64::from(want_worst) / 2.0
        );
    }
}

// ---- 5. models, draw order, skins ----

/// A `NameId`'s text: lower case, `\`.
fn name_id(s: &str) -> String {
    s.to_ascii_lowercase().replace('/', "\\")
}

/// The car's visible models by draw order (ties in creation order, as the layer's sort keeps them) against `look_parts`.
fn same_look(g: &mut CarGame<'_>, car: Environment, skin: u8, look: Look) {
    let mut game: Vec<_> = g
        .visuals()
        .unwrap()
        .into_iter()
        .filter(|v| v.visible)
        .collect();
    game.sort_by_key(|v| v.draw_order);
    let core = cars::look_parts(car, skin, look).unwrap();
    let at = format!("{car:?}, skin {skin}, {look:?}");
    assert_eq!(game.len(), core.len(), "{at}: {game:?}");
    for (a, b) in game.iter().zip(&core) {
        assert_eq!(
            (a.model.as_str(), a.draw_order),
            (name_id(&b.model).as_str(), i32::from(b.draw_order)),
            "{at}"
        );
        assert_eq!(a.body, b.part == cars::Part::Body, "{at}: {}", b.model);
        assert_eq!(
            a.shadow_volume,
            b.part == cars::Part::Shadow,
            "{at}: {}",
            b.model
        );
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn race_models_and_draw_order_agree_for_every_skin() {
    built();
    let mut g = open(rom_files());
    let mut looks = 0;
    for car in Environment::ALL {
        for skin in 0..cars::SKINS {
            for (far, look) in [(false, Look::RaceNear), (true, Look::RaceFar)] {
                g.car(car.index(), skin, far, model_size(car)).unwrap();
                same_look(&mut g, car, skin, look);
                // Every model once, in the order it is first asked for.
                let (loaded, _) = g.loaded().unwrap();
                let mut seen = BTreeSet::new();
                let first: Vec<String> = loaded
                    .into_iter()
                    .filter(|m| seen.insert(m.clone()))
                    .collect();
                let core = cars::load_order(car, skin, look).unwrap();
                assert_eq!(
                    first,
                    core.iter().map(|m| name_id(m)).collect::<Vec<_>>(),
                    "{car:?}, skin {skin}: load order"
                );
                // Another skin put on the same car (the hot seat).
                let other = (skin + 5) % cars::SKINS;
                g.set_skin(other).unwrap();
                same_look(&mut g, car, other, look);
                looks += 2;
            }
        }
    }
    assert_eq!(looks, 3 * 16 * 2 * 2);
    eprintln!("models: {looks} looks of 48 skins, near and far");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn skins_and_locks_agree() {
    built();
    let shop = &library().skins;
    let mut g = open(rom_files());
    let game = g.shop().unwrap();
    assert_eq!((game.len(), shop.skins.len()), (48, 48));
    for (i, (a, b)) in game.iter().zip(&shop.skins).enumerate() {
        assert_eq!(b.lock_bit, i);
        assert_eq!(
            (a.unk_00, a.price, a.car, a.not_in_shop),
            (
                i32::from(b.unknown_1),
                i32::from(b.price),
                b.car.index() as i32,
                i32::from(b.free)
            ),
            "row {i}"
        );
        assert_eq!(a.name, b.name_key, "row {i}");
        assert!(!a.owned, "row {i}: a new save owns nothing");
    }
    // A new save, then saves with random bits, each without a cheat and with each of the four.
    let mut rng = Rng(0x10C5);
    let (mut asked, mut locked) = (0, 0);
    for round in 0..200 {
        let mut locks = SkinLocks::default();
        if round == 0 {
            g.set_locks(None).unwrap();
        } else {
            let bits: [bool; LOCK_BITS] = std::array::from_fn(|_| rng.below(2) == 0);
            g.set_locks(Some(&bits)).unwrap();
            // The table's last 49 bits.
            locks
                .bits
                .copy_from_slice(&bits[LOCK_BITS - SKIN_LOCK_BITS..]);
        }
        for car in Environment::ALL {
            for skin in 0..cars::SKINS {
                for cheats in [0, 1 << 1, 1 << 2, 1 << 3, 1 << 4, 0x1E] {
                    let a = g.skin_locked(car.index(), skin, cheats).unwrap();
                    let b = shop.is_locked(car, skin, &locks, cheats & 8 != 0);
                    assert_eq!(b, Some(a), "{car:?} {skin}, cheats {cheats}, round {round}");
                    asked += 1;
                    locked += usize::from(a);
                }
            }
        }
    }
    assert_eq!(asked, 200 * 48 * 6);
    assert_eq!(locked, 12_472);
    assert_eq!(
        shop.is_locked(Environment::Rally, 16, &SkinLocks::default(), false),
        None
    );
    assert!(g.skin_locked(2, 16, 0).is_err());
    eprintln!("skins: 48 rows, {asked} lock questions, {locked} locked");
}

// ---- 6. the comparison notices, the gates refuse ----

fn labels(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// A car leaning to one side, steering, with its wheels compressed past the visual limit.
fn leaning_pose(rig: &CarRig) -> LivePose {
    LivePose {
        matrix: [
            [0x1000, 0, 0],
            [0, 0x1000, 0],
            [0, 0, 0x1000],
            [0x5000, 0x100, 0x7000],
        ],
        body_roll: 0x200,
        steering: 0x800,
        rotation: [0x700, 0x900, 0xB00, 0xD00],
        compression: [rig.visual_max + 1; 4],
        speed: 0,
    }
}

/// One wrong unit on tmds-core's side shows up, and only where it should.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_wrong_value_is_noticed() {
    built();
    let lib = library();
    let car = Environment::Desert;
    let rig = lib.rig(car);
    let mut g = open(rom_files());
    near(&mut g, car);
    let p = leaning_pose(&rig);
    let (state, game) = g.live(&p).unwrap();
    let pose = pose_of(&state);
    let with = |rig: &CarRig, pose: &CarPose, source| differences(rig, pose, source, &game);
    let physics = PoseSource::Physics;
    assert_eq!(with(&rig, &pose, physics), Vec::<String>::new());

    let mut wrong = rig;
    wrong.wheels[2][0] += 1;
    assert_eq!(with(&wrong, &pose, physics), labels(&["wheel 2", "hub 2"]));
    let mut wrong = rig;
    wrong.visual_max += 1;
    assert_eq!(
        with(&wrong, &pose, physics).len(),
        12,
        "all wheels, hubs, compressions"
    );
    let mut wrong = pose;
    wrong.matrix.m[3][1] += 1;
    let d = with(&rig, &wrong, physics);
    assert!(
        d.contains(&"body".into()) && d.contains(&"shadow".into()) && d.len() == 10,
        "{d:?}"
    );
    let mut wrong = pose;
    wrong.steering += 0x10;
    assert_eq!(
        with(&rig, &wrong, physics),
        labels(&["wheel 0", "hub 0", "wheel 1", "hub 1"])
    );
    let mut wrong = pose;
    wrong.spin[3] += 0x10;
    assert_eq!(with(&rig, &wrong, physics), labels(&["wheel 3"]));
    // The Desert's lean of the wheels left out, as for a recording: the left ones.
    let mut wrong = pose;
    wrong.compression = [rig.visual_max; 4];
    assert_eq!(
        with(&rig, &wrong, PoseSource::Recording),
        labels(&["wheel 0", "hub 0", "wheel 2", "hub 2",])
            .into_iter()
            .flat_map(|l| {
                // `centre` is compared for a recording, and the game's hub is lifted.
                let centre = l.replace("hub", "centre");
                if l.starts_with("hub") {
                    vec![l, centre]
                } else {
                    vec![l]
                }
            })
            .collect::<Vec<_>>()
    );
}

/// On the game's side: one entry of the sine table one unit off changes exactly the wheel that uses it.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_wrong_sine_entry_is_noticed() {
    built();
    let car = Environment::Desert;
    let rig = library().rig(car);
    let p = leaning_pose(&rig);
    let entry = fx::angle_index_folded(p.rotation[1]).unwrap() as usize >> 4;
    let mut sine = sine_table().to_vec();
    sine[entry * 4] ^= 1;
    let files = CarFiles::new(
        &read(cars::VEHICLES_PATH),
        &read(cars::SKIN_SHOP_PATH),
        &sine,
    )
    .unwrap();
    let mut g = open(&files);
    near(&mut g, car);
    assert_eq!(live_differences(&mut g, &rig, &p), labels(&["wheel 1"]));
}

fn is_rejected<T>(r: Result<T, OracleError>) -> bool {
    matches!(r, Err(OracleError::CarsRejected(_)))
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn refusals_agree() {
    built();
    let lib = library();
    let mut g = open(rom_files());
    let identity = rows(&Mtx43::IDENTITY);
    let mut refused = 0;
    for e in Environment::ALL {
        near(&mut g, e);
        let live = LivePose {
            matrix: identity,
            body_roll: i32::MIN,
            steering: 0,
            rotation: [0; 4],
            compression: [0; 4],
            speed: 0,
        };
        assert!(is_rejected(g.live(&live)));
        let pose = CarPose {
            body_roll: i32::MIN,
            ..CarPose::default()
        };
        for source in [PoseSource::Physics, PoseSource::Recording] {
            let r = lib.rig(e).assemble(&pose, source);
            assert!(matches!(r, Err(CarError::Angle { raw: i32::MIN, .. })));
        }
        for (body_roll, wheel_angle) in [(i32::MIN, 0), (0, i32::MIN)] {
            let p = RecordedPose {
                matrix: identity,
                body_roll,
                steering: 0,
                wheel_angle,
                compressions: [0; 4],
            };
            assert!(is_rejected(g.recorded(&p)));
            let core = CarPose::recorded(Mtx43::IDENTITY, body_roll, 0, wheel_angle, [0; 4]);
            assert!(lib.rig(e).assemble(&core, PoseSource::Recording).is_err());
            refused += 1;
        }
        refused += 1;
    }
    assert_eq!(refused, 9);
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn gates_refuse_what_the_game_cannot_take() {
    built();
    let (vehicles, shop) = (read(cars::VEHICLES_PATH), read(cars::SKIN_SHOP_PATH));
    let sine = sine_table();
    let mut rng = Rng(3);
    let car = made_up_car(&mut rng, 3);
    type Keys = Vec<(String, L)>;
    let one = |f: &dyn Fn(&mut Keys)| {
        let mut c = car.clone();
        f(&mut c);
        let surface = named(vec![("SideFriction".into(), L::N(1))]);
        let bytes = vehicles_chunk(
            vec![("Rally".into(), named(c))],
            vec![("Grass".into(), surface)],
        );
        CarFiles::new(&bytes, &shop, sine)
    };
    let set = |c: &mut Vec<(String, L)>, key: &str, v: L| {
        c.iter_mut().find(|(k, _)| k == key).unwrap().1 = v;
    };
    let pair = || arr(vec![L::N(1), L::N(1)]);
    type Change<'a> = (&'a str, Box<dyn Fn(&mut Keys) + 'a>);
    let bad: Vec<Change<'_>> = vec![
        (
            "no wheel",
            Box::new(|c| c.retain(|(k, _)| k != "FrontWheel")),
        ),
        ("two coordinates", Box::new(|c| set(c, "RearWheel", pair()))),
        ("no gears", Box::new(|c| c.retain(|(k, _)| k != "Gears"))),
        (
            "only reverse",
            Box::new(|c| set(c, "Gears", arr(vec![pair()]))),
        ),
        (
            "seven forward",
            Box::new(|c| set(c, "Gears", arr(vec![pair(); 8]))),
        ),
        (
            "a gear without a time",
            Box::new(|c| set(c, "Gears", arr(vec![pair(), arr(vec![L::N(1)])]))),
        ),
        (
            "a text",
            Box::new(|c| set(c, "SteerRate", L::S("1".into()))),
        ),
        (
            "a number",
            Box::new(|c| set(c, "UseSpringSteering", L::N(1))),
        ),
    ];
    let mut refused = 0;
    for (what, change) in &bad {
        assert!(is_rejected(one(change.as_ref())), "{what}");
        refused += 1;
    }
    // One car alone is fine, but the others cannot be asked for.
    let files = one(&|_| {}).unwrap();
    {
        let mut g = CarGame::open(&files).unwrap();
        assert!(is_rejected(g.numbers(2)), "before load");
        assert!(is_rejected(g.load(ALL_CARS, 0)));
        assert!(is_rejected(g.load([false; 3], 0)));
        assert!(is_rejected(g.load([false, false, true], 12)));
        assert_eq!(g.load([false, false, true], 0), Ok(1));
        assert!(is_rejected(g.numbers(1)));
        assert!(is_rejected(g.surface(12)));
        assert!(is_rejected(g.torque(1, &[0])), "no gearbox");
        assert!(is_rejected(g.step()), "no car");
        assert!(is_rejected(g.ghost(&[])), "no car");
        assert!(is_rejected(g.set_locks(None)), "no shop");
        assert!(is_rejected(g.skin_locked(0, 0, 0)), "no shop");
        assert!(is_rejected(g.car(2, 16, false, [0; 3])));
        assert!(is_rejected(g.car(2, 0, false, [0, -1, 0])));
        refused += 13;
        g.car(2, 0, false, [0x1000; 3]).unwrap();
        assert!(is_rejected(g.set_skin(16)));
        assert!(is_rejected(g.on_surface(-2)));
        assert!(is_rejected(g.put_down([[0x1001, 0, 0]; 4])));
        assert!(is_rejected(g.ghost_step()), "no ghost");
        assert!(is_rejected(g.ghost(&[4, 0, 0, 0])));
        refused += 5;
    }
    let empty = chunk(&[
        ("carParams", L::T(Vec::new())),
        ("surfaceParams", L::T(Vec::new())),
    ]);
    let row = || arr(vec![L::N(1), L::N(1), L::N(1), L::N(1), L::S("x".into())]);
    let rows = |n: usize| chunk(&[("SkinShop", arr(vec![row(); n]))]);
    assert!(CarFiles::new(&vehicles, &rows(49), sine).is_ok());
    for (what, v, s, t) in [
        ("empty tables", &empty, &shop, sine),
        ("another script", &shop, &shop, sine),
        ("no chunk", &Vec::new(), &shop, sine),
        (
            "an empty shop",
            &vehicles,
            &chunk(&[("SkinShop", L::T(Vec::new()))]),
            sine,
        ),
        ("50 rows", &vehicles, &rows(50), sine),
        (
            "a short row",
            &vehicles,
            &chunk(&[("SkinShop", arr(vec![pair()]))]),
            sine,
        ),
        ("a short sine table", &vehicles, &shop, &sine[1..]),
    ] {
        assert!(is_rejected(CarFiles::new(v, s, t)), "{what}");
        refused += 1;
    }
    assert_eq!(refused, 8 + 13 + 5 + 7);
}
