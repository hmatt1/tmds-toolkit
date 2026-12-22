//! Car corpus tests against the user's own ROM: the census of `docs/formats/cars.md` §7. Ignored by default; run
//! with `TMDS_ROM=<rom> cargo test -p tmds-core --test cars_corpus -- --include-ignored`. When included and
//! `TMDS_ROM` is missing they fail, never pass. No value read from the ROM is written into this file except the
//! counts and rules the spec states; the values themselves are covered by the SHA-1 of a text generated from the ROM.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use tmds_core::cars::{
    CarLibrary, CarPose, FREE_SKINS, FieldValue, Gearbox, Look, PHYSICS_STEP, PoseSource,
    RECORDED_COMPRESSION_CAP, SKINS, STAND_MATERIALS, SurfaceKind, all_models, kmh, load_order,
    look_parts, missing_files, never_loaded, skin_model, vehicle_fields,
};
use tmds_core::nsbmd::Nsbmd;
use tmds_core::nsbmd::bind::{LoadedModel, resolve_textures, unresolved_names};
use tmds_core::pieces::{Environment, model_file};
use tmds_core::rom::Rom;
use tmds_core::strings::{self, Language, Part as TextPart, TextTable, Tokens};
use tmds_core::tracks::{Mtx43, PlaceOptions, TrackLibrary, TrackSource, fx};
use tmds_core::vfs::Vfs;

/// SHA-1 of [`vehicles_text`]. When it was pinned the text was byte for byte what a separate Python script made of
/// the chunk's plain evaluation.
const VEHICLES_SHA1: &str = "144d602890dbace0d8bbadaeb5a254ad97ea7dda";
/// SHA-1 of [`skins_text`], checked the same way.
const SKINS_SHA1: &str = "67b2a5a0bc19676cf8714a730de531fd2d9c0956";
/// SHA-1 of [`derived_text`]: gearboxes, figures, rest poses and part matrices.
const DERIVED_SHA1: &str = "cf2c6d98328780d442f63014f2a3036305430c37";

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    let bytes = BYTES.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md");
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading TMDS_ROM {path:?}: {e}"))
    });
    ROM.get_or_init(|| Rom::open(bytes).expect("TMDS_ROM is the supported ROM"))
}

fn vfs() -> Vfs<'static> {
    Vfs::from_rom(rom()).expect("VFS")
}

fn library() -> &'static CarLibrary {
    static L: OnceLock<CarLibrary> = OnceLock::new();
    L.get_or_init(|| CarLibrary::from_vfs(&vfs()).unwrap_or_else(|e| panic!("library: {e}")))
}

/// Every car model, by its game name.
fn models() -> &'static BTreeMap<String, Nsbmd> {
    static M: OnceLock<BTreeMap<String, Nsbmd>> = OnceLock::new();
    M.get_or_init(|| {
        let vfs = vfs();
        all_models()
            .into_iter()
            .map(|m| {
                let bytes = vfs.read_path(&model_file(&m)).expect("model");
                let f = Nsbmd::parse(&bytes).unwrap_or_else(|e| panic!("{m}: {e}"));
                (m, f)
            })
            .collect()
    })
}

/// Fails with the generated text when its SHA-1 is not the pinned one.
fn assert_pinned(what: &str, text: &str, want: &str) {
    let got = tmds_core::rom::sha1_hex(text.as_bytes());
    assert!(
        got == want,
        "{what}: SHA-1 {got}, pinned {want}. To find the changed line, diff the text below against what this test \
         prints on the last passing commit (change the pinned hash there to make it print).\n{text}"
    );
}

fn list(v: &[i32]) -> String {
    let v: Vec<String> = v.iter().map(i32::to_string).collect();
    v.join(",")
}

/// `Car.Key=raw` per car, keys sorted by bytes; gears as `mph,seconds;...` with reverse first; then the surfaces.
fn vehicles_text() -> String {
    let v = &library().vehicles;
    let mut keys: Vec<&str> = vehicle_fields().map(|f| f.key).collect();
    keys.sort_unstable();
    let mut o = String::new();
    for car in Environment::ALL {
        for k in &keys {
            let value = match v.car(car).value(k).expect("key") {
                FieldValue::Number(x) => x.to_string(),
                FieldValue::Vector(x) => list(&x),
                FieldValue::Bool(b) => b.to_string(),
                FieldValue::Gears(g) => {
                    let g: Vec<String> = g.iter().map(|g| list(&[g.mph, g.seconds])).collect();
                    g.join(";")
                }
            };
            o.push_str(&format!("{}.{k}={value}\n", car.name()));
        }
    }
    for s in SurfaceKind::ALL {
        if let Some(n) = v.surfaces[s as usize] {
            o.push_str(&format!(
                "{}={}\n",
                s.name(),
                list(&[
                    n.side_friction,
                    n.steer_when_fast,
                    n.steer_when_slow,
                    n.angular_friction_y_ground,
                    n.normal_driving_friction
                ])
            ));
        }
    }
    o
}

/// `bit car skin price free key` per skin.
fn skins_text() -> String {
    library()
        .skins
        .skins
        .iter()
        .map(|s| {
            format!(
                "{} {} {} {} {} {}\n",
                s.lock_bit,
                s.car.index(),
                s.skin,
                s.price,
                u8::from(s.free),
                strings::latin1(&s.name_key)
            )
        })
        .collect()
}

fn derived_text() -> String {
    let lib = library();
    let mut o = String::new();
    let mtx = |m: &Mtx43| list(&m.m.concat());
    for car in Environment::ALL {
        let name = car.name();
        o.push_str(&format!(
            "{name} gearbox {:?}\n",
            Gearbox::new(lib.params(car)).unwrap()
        ));
        let f = lib.figures(car).unwrap();
        let gears: Vec<String> = f
            .gears
            .iter()
            .map(|g| format!("{:.1}/{:.2}", kmh(g.gear.speed), g.acceleration))
            .collect();
        o.push_str(&format!(
            "{name} figures {} braking {} coasting {} grip {:?} 0-100 {:.2}\n",
            gears.join(" "),
            f.braking,
            f.coasting,
            f.grip_by_surface,
            f.time_to(100.0 / 3.6).unwrap()
        ));
        let r = lib.rest_pose(car).unwrap();
        o.push_str(&format!(
            "{name} rest {} {} {} {}\n",
            r.front, r.rear, r.origin_height, r.pitch
        ));
        let rest = r.pose(r.level_matrix([0; 3]));
        // A turned car that leans and steers, for the parts the resting one leaves out.
        let (s, c) = fx::sin_cos(0x900).unwrap();
        let mut turned = Mtx43::rot_y(s, c);
        turned.m[3] = [0x12345, 0x2345, 0x34567];
        for (what, pose, source) in [
            ("rest", rest, PoseSource::Physics),
            (
                "driven",
                CarPose {
                    matrix: turned,
                    body_roll: 0x180,
                    steering: -0x900,
                    spin: [0x100, 0x1100, 0x2100, 0x3100],
                    compression: [0, 0x180, 0x400, 0x1000],
                },
                PoseSource::Physics,
            ),
            (
                "replayed",
                CarPose::recorded(turned, -0x180, 0x900, 0x5000, [10, 90, 200, 255]),
                PoseSource::Recording,
            ),
        ] {
            let parts = lib.rig(car).assemble(&pose, source).unwrap();
            for p in look_parts(car, 0, Look::RaceNear).unwrap() {
                o.push_str(&format!(
                    "{name} {what} {}: {}\n",
                    p.part.name(),
                    mtx(parts.matrix(p.part))
                ));
            }
        }
    }
    o
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn vehicle_parameters() {
    let v = &library().vehicles;
    // §5.1: exactly the 60 keys the code reads; reading fails when one is missing and lists what is left over.
    assert_eq!(v.ignored, Vec::<String>::new());
    let text = vehicles_text();
    assert_eq!(text.lines().count(), 3 * 60 + 3);
    assert_pinned("vehicles", &text, VEHICLES_SHA1);
    let listed: Vec<&str> = SurfaceKind::ALL
        .iter()
        .filter(|&&s| v.surfaces[s as usize].is_some())
        .map(|s| s.name())
        .collect();
    assert_eq!(listed, ["Grass", "Gravel", "Sand"]);
    let gears = Environment::ALL.map(|c| v.car(c).gears.len());
    assert_eq!(gears, [5, 3, 2]);
    for p in &v.cars {
        assert_eq!(p.numbers.normal_driving_friction, 0);
        assert!(!p.use_spring_steering);
        // §2.4's height formula has one wheel height and radius per car.
        assert_eq!(p.front_wheel[1], p.rear_wheel[1]);
        assert_eq!(p.numbers.front_radius, p.numbers.rear_radius);
        // §6: a recorded compression (at most 510 raw) stays below the live car's limit.
        assert!(p.numbers.wheel_travel_visual_max > 510);
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn skins_prices_and_names() {
    let vfs = vfs();
    let shop = &library().skins;
    let text = skins_text();
    assert_eq!(text.lines().count(), 48);
    assert_pinned("skins", &text, SKINS_SHA1);
    let prices =
        |c: Environment| -> Vec<i16> { shop.of(c).filter(|s| !s.free).map(|s| s.price).collect() };
    for car in Environment::ALL {
        assert_eq!(shop.of(car).filter(|s| s.free).count(), 6);
        let p = prices(car);
        assert_eq!(p, prices(Environment::Stadium));
        assert_eq!(p.len(), 10);
        assert!(p.iter().all(|&x| x > 0) && p.is_sorted());
        assert!(shop.of(car).all(|s| !s.free || s.price == 0));
    }
    for (i, s) in shop.skins.iter().enumerate() {
        assert_eq!(usize::from(s.unknown_1), i + 1);
        assert!(s.placeholder_name);
    }
    // §4.3: every key has a text in all six languages, and each text is a placeholder with the skin's number.
    let path = strings::tokens_path();
    let tokens = Tokens::parse(&vfs.read_path(&path).unwrap()).unwrap();
    let mut texts = 0;
    for lang in Language::ALL {
        let mut t = TextTable::new(tokens.clone());
        for p in TextPart::ALL {
            t.load_part(p, &vfs.read_path(&strings::str_path(p, lang)).unwrap())
                .unwrap();
        }
        for s in &shop.skins {
            let text = strings::latin1(t.get(&s.name_key));
            let digits: String = text.chars().filter(char::is_ascii_digit).collect();
            assert_eq!(digits, s.number().to_string(), "{lang:?} {text}");
            if lang == Language::Us {
                assert_eq!(text.as_bytes(), s.name_key);
            }
            texts += 1;
        }
    }
    assert_eq!(texts, 288);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn figures_and_matrices() {
    let lib = library();
    assert_pinned("derived", &derived_text(), DERIVED_SHA1);
    let figures = Environment::ALL.map(|c| lib.figures(c).unwrap());
    // §5.6 (the speeds themselves are in the pinned text): grip and top speed rank Rally, Desert, Stadium; Rally pulls
    // hardest in first; Stadium's last gear pulls harder than its others.
    let top = figures.each_ref().map(|f| kmh(f.top_speed));
    assert!(top[2] < top[1] && top[1] < top[0]);
    assert!(figures[2].grip < figures[1].grip && figures[1].grip < figures[0].grip);
    let first = figures.each_ref().map(|f| f.gears[0].acceleration);
    assert!(first[2] > first[0] && first[2] > first[1]);
    let sta: Vec<f64> = figures[0].gears.iter().map(|g| g.acceleration).collect();
    assert!(sta[..4].iter().all(|a| *a < sta[4]), "{sta:?}");

    // The closed-form times against the gearbox's own steps (`Gearbox::update` at full throttle).
    let mut compared = 0;
    for f in &figures {
        let p = lib.params(f.car);
        let g = Gearbox::new(p).unwrap();
        let n = &p.numbers;
        // Goal and tolerance in seconds, as §5.6 states them; the last goal is the highest speed `time_to` answers.
        let top = fx::to_f64(f.top_speed);
        let limit = f.time_limit();
        assert!(limit > top * 0.999 && limit < top);
        let goals = [(100.0 / 3.6, 0.03), (top * 0.95, 0.25), (limit, 0.25)];
        let (mut v, mut gear, mut delay, mut t) = (0, 1usize, 0, 0);
        for (goal, tolerance) in goals {
            while fx::to_f64(v) < goal {
                let mut throttle = fx::ONE;
                if delay > 0 {
                    throttle = 0;
                    delay = (delay - PHYSICS_STEP).max(0);
                }
                let ratio = g.gears[gear - 1].ratio;
                let rpm = (fx::div(v, ratio).unwrap() << 10).max(n.rpm_min);
                let torque = g.torque(gear as i32, rpm).unwrap();
                let force = fx::div(fx::mul(torque, throttle), ratio).unwrap();
                v += fx::mul(force, PHYSICS_STEP);
                if throttle == 0 && delay == 0 {
                    v -= fx::mul(n.falling_rpm_friction, PHYSICS_STEP);
                }
                if rpm > n.rpm_auto_upshift && gear < g.gears.len() {
                    gear += 1;
                    delay = n.gear_up_shift_delay;
                }
                t += PHYSICS_STEP;
                assert!(t < 200 << 12, "{:?} never reaches {goal}", f.car);
            }
            let (want, got) = (fx::to_f64(t), f.time_to(goal).unwrap());
            assert!(
                (want - got).abs() < tolerance,
                "{:?} to {goal}: steps {want}, closed form {got}",
                f.car
            );
            compared += 1;
        }
        // The game's steps then stop gaining between the limit and the top speed.
        let last = g.gears.len();
        let ratio = g.gears[last - 1].ratio;
        loop {
            let rpm = fx::div(v, ratio).unwrap() << 10;
            let force = fx::div(g.torque(last as i32, rpm).unwrap(), ratio).unwrap();
            let gain = fx::mul(force, PHYSICS_STEP);
            if gain <= 0 {
                break;
            }
            v += gain;
        }
        assert!(fx::to_f64(v) > limit && v < f.top_speed, "{:?}", f.car);
        assert!(
            f.top_speed - v < 41,
            "{:?}: more than 0.01 u/s short",
            f.car
        );
    }
    assert_eq!(compared, 9);
}

/// The position (raw) and the four compression bytes of a recording's first frame (inventory.md §5): the position
/// starts from 0. `None` when the frame does not have both.
fn first_frame(b: &[u8]) -> Option<([i32; 3], [u8; 4])> {
    let word = |b: &[u8], at: usize| Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let half = |b: &[u8], at: usize| Some(i16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?));
    let splits = usize::try_from(word(b, 12)?.checked_mul(word(b, 16)?)?).ok()?;
    let data = b.get(20 + 4 * splits..)?;
    let f = *data.first()?;
    if f & 0x80 == 0 {
        return None;
    }
    let bit = |b: u8| usize::from(f & b != 0);
    let at = 1 + 6 * bit(1) + 6 * bit(2);
    let short = |k: usize| half(data, at + 2 * k).map(i32::from);
    let (position, len) = if f & 8 != 0 {
        ([short(0)?, 0, short(1)?], 4)
    } else if f & 0x10 != 0 {
        ([short(0)?, short(1)?, short(2)?], 6)
    } else if f & 0x20 != 0 {
        let long = |k: usize| word(data, at + 4 * k);
        ([long(0)?, long(1)?, long(2)?], 12)
    } else {
        return None;
    };
    let at = at + len + bit(0x40) + bit(4);
    Some((position, data.get(at..at + 4)?.try_into().ok()?))
}

/// The medal ghosts begin with a car that has settled on the start: its compressions and its height.
#[test]
#[ignore = "needs TMDS_ROM"]
fn rest_pose_agrees_with_the_medal_ghosts() {
    let vfs = vfs();
    let rom = rom();
    let tracks = TrackLibrary::from_rom(rom, &vfs).unwrap();
    let mut ghosts = [0; 3];
    let mut compression = [0; 3];
    let mut height = [0; 3];
    for s in TrackSource::all() {
        let Some(paths) = s.ghost_paths() else {
            continue;
        };
        let car = s.folder_environment.expect("environment");
        let i = car.index();
        let rest = library().rest_pose(car).unwrap();
        let track = tracks.load(&vfs, &s, PlaceOptions::default()).unwrap();
        let start = track.start.expect("start");
        let at = rest.start_matrix(&start).expect("a surface");
        assert_eq!(at.m[..3], start.matrix.m[..3]);
        for path in paths {
            let (position, bytes) = first_frame(&vfs.read_path(&path).unwrap())
                .unwrap_or_else(|| panic!("{path}: the first frame is incomplete"));
            for (b, want) in bytes.iter().zip(rest.compression()) {
                // The cap would only say "at least".
                assert_ne!(*b, RECORDED_COMPRESSION_CAP);
                compression[i] = compression[i].max((i32::from(*b) * 2 - want).abs());
            }
            height[i] = height[i].max((position[1] - at.m[3][1]).abs());
            ghosts[i] += 1;
        }
    }
    assert_eq!(ghosts, [90; 3]);
    // §2.4's tolerances. The origin is as high as the mean compression says, so the same ones hold for it.
    for i in 0..3 {
        let max = [24, 42, 10][i];
        assert!(
            compression[i] <= max && height[i] <= max,
            "{compression:?} {height:?}"
        );
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn files_match_the_vfs() {
    let vfs = vfs();
    assert_eq!(missing_files(&vfs), Vec::<String>::new());
    let ours: BTreeSet<String> = all_models()
        .iter()
        .map(|m| model_file(m).to_ascii_lowercase())
        .collect();
    let mut found = BTreeSet::new();
    let mut contents = BTreeSet::new();
    for node in vfs.files() {
        let path = vfs.file_info(node).unwrap().path.to_ascii_lowercase();
        if path.starts_with("graphics/cars/") {
            contents.insert(vfs.read(node).unwrap().into_owned());
            found.insert(path);
        }
    }
    assert_eq!(found, ours);
    assert_eq!(
        (found.len(), contents.len()),
        (265, 265),
        "no two files are the same"
    );
    let of = |c: &str| found.iter().filter(|p| p.contains(c)).count();
    assert_eq!(
        [of("/stadium/"), of("/desert/"), of("/rally/")],
        [131, 67, 67]
    );
    // Everything every look loads is there.
    let mut loads = 0;
    for car in Environment::ALL {
        for skin in 0..SKINS {
            for look in Look::ALL {
                for m in load_order(car, skin, look).unwrap() {
                    assert!(vfs.find(&model_file(&m)).is_some(), "{m}");
                    loads += 1;
                }
            }
        }
    }
    // Per skin: 1 + 3 + twice 5 (Desert, Rally) or 9 (Stadium).
    assert_eq!(loads, 16 * (22 + 14 + 14));
    assert_eq!(never_loaded().len(), 18);
}

fn triangles(f: &Nsbmd) -> usize {
    let m = f.model().unwrap();
    (0..m.shapes.shapes.len())
        .flat_map(|s| m.shape_primitives(f, s as u8).unwrap().primitives)
        .map(|p| p.triangles().len())
        .sum()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn geometry_census() {
    let all = models();
    let count = |name: String| triangles(&all[&name]);
    let mut counted = 0;
    for (look, want) in [
        (Look::SkinSelect, [4760, 3026, 3070]),
        (Look::Shop, [2147, 1328, 1353]),
        (Look::RaceNear, [917, 532, 523]),
        (Look::RaceFar, [446, 112, 98]),
    ] {
        for car in Environment::ALL {
            for skin in 0..SKINS {
                let name = skin_model(car, skin, look).unwrap();
                assert_eq!(count(name.clone()), want[car.index()], "{name}");
                // §1.1: which files have textures of their own.
                assert_eq!(
                    all[&name].tex0.is_some(),
                    matches!(look, Look::SkinSelect | Look::RaceNear),
                    "{name}"
                );
                counted += 1;
            }
        }
    }
    assert_eq!(counted, 192);
    // §3.2: the display stand's materials are in every lod0 and in no other look.
    let mut stands = 0;
    for car in Environment::ALL {
        for skin in 0..SKINS {
            for look in Look::ALL {
                let name = skin_model(car, skin, look).unwrap();
                let materials = &all[&name].model().unwrap().materials.materials;
                for stand in STAND_MATERIALS {
                    assert_eq!(
                        materials.iter().any(|m| m.name.to_text() == stand),
                        look == Look::SkinSelect,
                        "{name} {stand}"
                    );
                    stands += 1;
                }
            }
        }
    }
    assert_eq!(stands, 384);
    for (car, shadow, race) in [
        (Environment::Stadium, 116, 1107),
        (Environment::Desert, 100, 676),
        (Environment::Rally, 108, 667),
    ] {
        let mut sum = 0;
        for p in look_parts(car, 0, Look::RaceNear).unwrap() {
            let n = count(p.model);
            match p.part {
                tmds_core::cars::Part::Shadow => assert_eq!(n, shadow),
                tmds_core::cars::Part::Wheel(_) => {
                    assert_eq!(n, 36);
                    sum += n;
                }
                _ => sum += n,
            }
        }
        assert_eq!(sum, race, "{car:?}");
    }
}

/// §7: for each car and model kind the 16 skins have the same geometry, materials and structure code, and differ
/// only in the texture of the material `matt`.
#[test]
#[ignore = "needs TMDS_ROM"]
fn skins_differ_only_in_the_body_texture() {
    let all = models();
    let mut kinds: Vec<(Environment, String)> = Vec::new();
    for car in Environment::ALL {
        kinds.extend(Look::ALL.map(|l| (car, l.body_file().to_owned())));
    }
    kinds.extend(["fl", "fr", "rl", "rr"].map(|h| (Environment::Stadium, h.to_owned())));
    let (mut compared, mut body_images) = (0, BTreeMap::<&str, BTreeSet<Vec<u8>>>::new());
    for (car, kind) in &kinds {
        let file = |s: u8| &all[&format!("Cars/{}/{s}/{kind}", car.name())];
        let first = file(0);
        let a = first.model().unwrap();
        for skin in 0..SKINS {
            let f = file(skin);
            let m = f.model().unwrap();
            let what = format!("{car:?} {skin} {kind}");
            assert_eq!(m.info, a.info, "{what}");
            assert_eq!(m.nodes, a.nodes, "{what}");
            assert_eq!(m.sbc, a.sbc, "{what}");
            assert_eq!(m.materials.materials, a.materials.materials, "{what}");
            assert_eq!(m.shapes.shapes.len(), a.shapes.shapes.len());
            for s in 0..m.shapes.shapes.len() as u8 {
                let dl = |f: &Nsbmd, m: &tmds_core::nsbmd::Model| {
                    m.shape_commands(f, s).unwrap().commands
                };
                assert_eq!(dl(f, m), dl(first, a), "{what} shape {s}");
            }
            // Texture names: only the one bound to `matt` differs.
            let matt = m
                .materials
                .materials
                .iter()
                .position(|x| x.name.to_text() == "matt")
                .unwrap_or_else(|| panic!("{what}: no matt"));
            for (i, (x, y)) in m
                .materials
                .tex_to_mat
                .iter()
                .zip(&a.materials.tex_to_mat)
                .enumerate()
            {
                assert_eq!(x.materials, y.materials, "{what}");
                let is_body = x.materials.contains(&(matt as u8));
                assert!(is_body || x.name == y.name, "{what} {i}");
                let (Some(t), Some(u)) = (&f.tex0, &first.tex0) else {
                    continue;
                };
                let image = |t: &tmds_core::nsbmd::tex::Tex0| {
                    let e = &t.textures[i];
                    assert_eq!(t.textures.len(), m.materials.tex_to_mat.len());
                    let p = t.find_palette(&e.name.game_palette_name()).unwrap();
                    (
                        (e.width(), e.height()),
                        t.image_bytes(e).unwrap().0.to_vec(),
                        t.palette_colors(p, e.format()).unwrap(),
                    )
                };
                let (mine, theirs) = (image(t), image(u));
                if is_body {
                    let size = if kind == "lod0" { 512 } else { 256 };
                    assert_eq!(mine.0, (size, size), "{what}");
                    let key = if kind == "lod0" { "lod0" } else { "lod1" };
                    let mut bytes = mine.1;
                    bytes.extend(mine.2.iter().flat_map(|c| c.to_le_bytes()));
                    body_images.entry(key).or_default().insert(bytes);
                } else {
                    assert!(mine == theirs, "{what} {}", x.name.to_text());
                }
            }
            compared += 1;
        }
    }
    assert_eq!(compared, 16 * 16);
    assert_eq!(
        body_images.values().map(BTreeSet::len).collect::<Vec<_>>(),
        [48, 48],
        "all body images differ, in both sizes"
    );
}

/// Every race and skin-select model finds all its textures; the shop misses exactly the ones of §3.3.
#[test]
#[ignore = "needs TMDS_ROM"]
fn textures_resolve_in_the_games_load_order() {
    let all = models();
    let by_lower: BTreeMap<String, &Nsbmd> = all
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v))
        .collect();
    let mut resolved = 0;
    let mut shop: BTreeMap<Environment, BTreeSet<String>> = BTreeMap::new();
    for car in Environment::ALL {
        for skin in 0..SKINS {
            for look in Look::ALL {
                for p in look_parts(car, skin, look).unwrap() {
                    let loaded: Vec<LoadedModel<'_>> = p
                        .texture_context
                        .iter()
                        .map(|name| LoadedModel {
                            name,
                            file: by_lower[name],
                        })
                        .collect();
                    let file = &all[&p.model];
                    let model = LoadedModel {
                        name: &p.model,
                        file,
                    };
                    let r = resolve_textures(model, &loaded).unwrap();
                    let missing = unresolved_names(file.model().unwrap(), &r.binding.unwrap());
                    if look == Look::Shop {
                        shop.entry(car)
                            .or_default()
                            .extend(missing.iter().map(|n| n.to_text()));
                        assert!(!missing.is_empty());
                    } else {
                        assert!(missing.is_empty(), "{}: {missing:?}", p.model);
                    }
                    resolved += 1;
                }
            }
        }
    }
    assert_eq!(resolved, 16 * (3 * 4 + 3 * 6 + 4));
    let of = |c| shop[&c].iter().map(String::as_str).collect::<Vec<_>>();
    assert_eq!(of(Environment::Stadium), ["CarDetails_s"]);
    assert_eq!(of(Environment::Desert), ["envmap", "glass"]);
    assert_eq!(of(Environment::Rally), ["envmap", "glass"]);
    assert_eq!(usize::from(FREE_SKINS) * 3, never_loaded().len());
}
