//! `tmds cars list|show`: cars and skins (`docs/formats/cars.md`).

use std::fmt::Write as _;

use tmds_core::cars::{
    CarLibrary, CarParts, CarScreen, FieldValue, Figures, Gear, Gearbox, HUD_SPEED_FACTOR, Look,
    PoseSource, RestPose, SHADOW_OFFSET, Skin, SurfaceKind, Turntable, kmh, load_order, look_parts,
    never_loaded, screen_lights, screen_setup, vehicle_fields,
};
use tmds_core::lua::fx32_decimal;
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Mtx43, fx};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
/// The game's text for a key.
type Texts<'a> = &'a dyn Fn(&[u8]) -> String;

/// Speeds a player knows, for the acceleration times (km/h).
const TIMED_SPEEDS: [f64; 3] = [100.0, 200.0, 300.0];

// ---- JSON pieces: each returns a complete value. ----

fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn array(items: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = items.into_iter().collect();
    format!("[{}]", v.join(", "))
}

fn object(fields: &[(&str, String)]) -> String {
    let v: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    format!("{{{}}}", v.join(", "))
}

fn ints(v: &[i32]) -> String {
    array(v.iter().map(i32::to_string))
}

fn matrix(m: &Mtx43) -> String {
    array(m.m.iter().map(|r| ints(r)))
}

fn strings(v: &[String]) -> String {
    array(v.iter().map(|s| quoted(s)))
}

// ---- Shared. ----

fn v3(v: [i32; 3]) -> String {
    let [x, y, z] = v.map(|c| format!("{:.4}", fx::to_f64(c)));
    format!("({x}, {y}, {z})")
}

fn rest_parts(lib: &CarLibrary, rest: &RestPose) -> Result<CarParts> {
    let pose = rest.pose(rest.level_matrix([0; 3]));
    Ok(lib.rig(rest.car).assemble(&pose, PoseSource::Physics)?)
}

fn skins(lib: &CarLibrary, car: Environment, only: Option<u8>) -> Vec<&Skin> {
    lib.skins
        .of(car)
        .filter(|s| only.is_none_or(|n| n == s.skin))
        .collect()
}

fn skin_lines(o: &mut String, skins: &[&Skin], text: Texts<'_>) {
    let _ = writeln!(
        o,
        "  {:>6}  {:<8} {:>7}  {:>8}  game's text",
        "folder", "name", "price", "lock bit"
    );
    for s in skins {
        let _ = writeln!(
            o,
            "  {:>6}  {:<8} {:>7}  {:>8}  {}{}",
            s.skin,
            s.plain_name(),
            if s.free {
                "free".to_owned()
            } else {
                s.price.to_string()
            },
            s.lock_bit,
            text(&s.name_key),
            if s.placeholder_name {
                " (placeholder)"
            } else {
                ""
            }
        );
    }
}

fn skin_json(s: &Skin, text: Texts<'_>) -> String {
    object(&[
        ("skin", s.skin.to_string()),
        ("number", s.number().to_string()),
        ("name", quoted(&s.plain_name())),
        ("price", s.price.to_string()),
        ("free", s.free.to_string()),
        ("lock_bit", s.lock_bit.to_string()),
        ("name_key", quoted(&tmds_core::strings::latin1(&s.name_key))),
        ("game_text", quoted(&text(&s.name_key))),
        ("placeholder_name", s.placeholder_name.to_string()),
        ("unknown_1", s.unknown_1.to_string()),
    ])
}

/// How much less the HUD shows, in percent.
fn hud_percent() -> String {
    format!("{:.1}", (1.0 - HUD_SPEED_FACTOR) * 100.0)
}

/// The top speed's two JSON fields, `null` when it cannot be computed.
fn top_speed_json(f: Option<&Figures>) -> [(&'static str, String); 2] {
    let or_null = |v: Option<String>| v.unwrap_or_else(|| "null".to_owned());
    [
        ("top_speed_raw", or_null(f.map(|f| f.top_speed.to_string()))),
        (
            "top_speed_kmh",
            or_null(f.map(|f| format!("{:.4}", kmh(f.top_speed)))),
        ),
    ]
}

// ---- list ----

pub fn list_text(lib: &CarLibrary, text: Texts<'_>) -> String {
    let mut o = String::new();
    for car in Environment::ALL {
        let all = skins(lib, car, None);
        let sold: Vec<i32> = all
            .iter()
            .filter(|s| !s.free)
            .map(|s| i32::from(s.price))
            .collect();
        let top = match lib.figures(car) {
            Ok(f) => format!("top speed {:.0} km/h", kmh(f.top_speed)),
            Err(e) => format!("top speed {e}"),
        };
        let _ = writeln!(
            o,
            "{}: {} skins, {} free, {} for {} coppers; {} forward gears, {top}",
            car.name(),
            all.len(),
            all.len() - sold.len(),
            sold.len(),
            sold.iter().sum::<i32>(),
            lib.params(car).gears.len(),
        );
        skin_lines(&mut o, &all, text);
    }
    let _ = writeln!(
        o,
        "Top speeds as the game computes them; the HUD shows {} % less.",
        hud_percent()
    );
    o
}

pub fn list_json(lib: &CarLibrary, text: Texts<'_>) -> String {
    let cars = Environment::ALL.map(|car| {
        let [raw, in_kmh] = top_speed_json(lib.figures(car).ok().as_ref());
        object(&[
            ("car", quoted(car.name())),
            ("index", car.index().to_string()),
            ("forward_gears", lib.params(car).gears.len().to_string()),
            raw,
            in_kmh,
            (
                "skins",
                array(skins(lib, car, None).iter().map(|s| skin_json(s, text))),
            ),
        ])
    });
    format!("[{}]\n", cars.join(",\n "))
}

// ---- show ----

fn gear_text(g: &Gear) -> String {
    format!(
        "{} mph in {} s",
        fx32_decimal(g.mph),
        fx32_decimal(g.seconds)
    )
}

fn value_text(v: &FieldValue) -> String {
    match v {
        FieldValue::Number(n) => format!("{:.4} ({n})", fx::to_f64(*n)),
        FieldValue::Vector(v) => v3(*v),
        FieldValue::Bool(b) => b.to_string(),
        FieldValue::Gears(g) => g.iter().map(gear_text).collect::<Vec<_>>().join("; "),
    }
}

fn figures_text(o: &mut String, f: &Figures) -> std::fmt::Result {
    let per_s2 = |raw: i32| format!("{:.2} m/s²", fx::to_f64(raw));
    writeln!(
        o,
        "Figures (flat tarmac, no boost, no steering, no drag; 1 u = 1 m; the HUD shows {} % less):",
        hud_percent()
    )?;
    writeln!(
        o,
        "  top speed     {:.1} km/h (approached, never quite reached; the pull fades from {:.1} km/h)",
        kmh(f.top_speed),
        f.fade_speed * 3.6
    )?;
    for g in &f.gears {
        writeln!(
            o,
            "  gear {}        to {:.1} km/h, {:.2} m/s²",
            g.number,
            kmh(g.gear.speed),
            g.acceleration
        )?;
    }
    for v in TIMED_SPEEDS {
        let time = match f.time_to(v / 3.6) {
            Ok(t) => format!("{t:.2} s"),
            Err(_) if v < kmh(f.top_speed) => "not given (too close to the top speed)".to_owned(),
            Err(_) => "not reached".to_owned(),
        };
        writeln!(o, "  0-{v:.0} km/h    {time}")?;
    }
    writeln!(
        o,
        "  braking       {} (brake {} + engine {})",
        per_s2(f.braking),
        per_s2(f.brake_friction),
        per_s2(f.coasting)
    )?;
    writeln!(o, "  coasting      {}", per_s2(f.coasting))?;
    writeln!(o, "  grip          {} sideways, from 2 m/s", per_s2(f.grip))?;
    for (s, g) in SurfaceKind::ALL.iter().zip(f.grip_by_surface) {
        if g != f.grip {
            writeln!(o, "    on {:<8} {}", s.name(), per_s2(g))?;
        }
    }
    Ok(())
}

pub fn show_text(
    lib: &CarLibrary,
    car: Environment,
    skin: Option<u8>,
    text: Texts<'_>,
) -> Result<String> {
    let mut o = String::new();
    let shown = skin.unwrap_or(0);
    writeln!(o, "{} car", car.name())?;
    writeln!(o, "Skins:")?;
    skin_lines(&mut o, &skins(lib, car, skin), text);

    match lib.figures(car) {
        Ok(f) => figures_text(&mut o, &f)?,
        Err(e) => writeln!(o, "Figures: {e}")?,
    }

    match lib.rest_pose(car) {
        Ok(r) => {
            writeln!(
                o,
                "At rest on ground at y = 0 (closed form, level; the ignored pitch is {:.2}°):",
                fx::to_f64(r.pitch).asin().to_degrees()
            )?;
            writeln!(
                o,
                "  compression front {} rear {}, origin at y {} (fx32 raw)",
                r.front, r.rear, r.origin_height
            )?;
            let parts = rest_parts(lib, &r)?;
            writeln!(o, "  world positions (+x is the car's left, +z forward):")?;
            for p in look_parts(car, shown, Look::RaceNear)? {
                writeln!(
                    o,
                    "    {:<18} {}",
                    p.part.name(),
                    v3(parts.matrix(p.part).translation())
                )?;
            }
        }
        Err(e) => writeln!(o, "At rest: {e}")?,
    }

    writeln!(o, "Models of skin folder {shown}, in draw order:")?;
    let never = never_loaded();
    for look in Look::ALL {
        writeln!(o, "  {}:", look.label())?;
        for p in look_parts(car, shown, look)? {
            writeln!(
                o,
                "    {:>3}  {:<18} {}{}",
                p.draw_order,
                p.part.name(),
                p.model,
                if never.contains(&p.model) {
                    " (never loaded by the game)"
                } else {
                    ""
                }
            )?;
        }
    }

    writeln!(o, "Screens (the camera circles the car):")?;
    for (name, screen) in [
        ("skin select", CarScreen::SkinSelect),
        ("shop", CarScreen::Shop),
    ] {
        let s = screen_setup(screen, car);
        writeln!(
            o,
            "  {name:<12} distance {:.2}, looks at height {:.2}, field of view {}°",
            fx::to_f64(s.distance),
            fx::to_f64(s.look_at_y),
            fx32_decimal(s.fov)
        )?;
    }

    writeln!(o, "Parameters (config/vehicles; fx32 raw in brackets):")?;
    let p = lib.params(car);
    for f in vehicle_fields() {
        let value = p.value(f.key).ok_or("a listed key has no value")?;
        writeln!(
            o,
            "  {:<26} {:<28} {:<12} {} [{}; {}]",
            f.key,
            value_text(&value),
            f.unit,
            f.meaning,
            f.status.label(),
            f.functions
        )?;
    }
    Ok(o)
}

fn value_json(v: &FieldValue) -> String {
    match v {
        FieldValue::Number(n) => n.to_string(),
        FieldValue::Vector(v) => ints(v),
        FieldValue::Bool(b) => b.to_string(),
        FieldValue::Gears(g) => array(g.iter().map(|g| {
            object(&[
                ("mph_raw", g.mph.to_string()),
                ("speed_raw", g.speed.to_string()),
                ("seconds_raw", g.seconds.to_string()),
            ])
        })),
    }
}

fn figures_json(f: &Figures) -> String {
    let grip: Vec<(&str, String)> = SurfaceKind::ALL
        .iter()
        .zip(f.grip_by_surface)
        .map(|(s, g)| (s.name(), g.to_string()))
        .collect();
    let [raw, in_kmh] = top_speed_json(Some(f));
    object(&[
        raw,
        in_kmh,
        ("fade_speed_kmh", format!("{:.4}", f.fade_speed * 3.6)),
        (
            "gears",
            array(f.gears.iter().map(|g| {
                object(&[
                    ("number", g.number.to_string()),
                    ("from_speed_raw", g.from_speed.to_string()),
                    ("speed_raw", g.gear.speed.to_string()),
                    ("seconds_raw", g.gear.seconds.to_string()),
                    ("acceleration_u_per_s2", format!("{:.4}", g.acceleration)),
                ])
            })),
        ),
        ("shift_delay_raw", f.shift_delay.to_string()),
        (
            "times",
            array(TIMED_SPEEDS.iter().map(|v| {
                let time = f.time_to(v / 3.6);
                object(&[
                    ("to_kmh", format!("{v:.0}")),
                    (
                        "time_s",
                        time.map_or_else(|_| "null".to_owned(), |t| format!("{t:.4}")),
                    ),
                ])
            })),
        ),
        ("braking_raw", f.braking.to_string()),
        ("brake_friction_raw", f.brake_friction.to_string()),
        ("coasting_raw", f.coasting.to_string()),
        ("grip_raw", f.grip.to_string()),
        ("grip_by_surface_raw", object(&grip)),
    ])
}

fn gearbox_json(g: &Gearbox) -> String {
    let gear = |g: &tmds_core::cars::GearboxGear| {
        object(&[
            ("ratio", g.ratio.to_string()),
            ("start_rpm", g.start_rpm.to_string()),
            ("torque", g.torque.to_string()),
            (
                "downshift_rpm",
                g.downshift_rpm
                    .map_or_else(|| "null".to_owned(), |v| v.to_string()),
            ),
        ])
    };
    object(&[
        ("gears", array(g.gears.iter().map(gear))),
        ("reverse", gear(&g.reverse)),
        ("top_speed", g.top_speed().to_string()),
    ])
}

fn rest_json(lib: &CarLibrary, r: &RestPose, shown: u8) -> Result<String> {
    let parts = rest_parts(lib, r)?;
    let list = look_parts(r.car, shown, Look::RaceNear)?;
    Ok(object(&[
        ("front", r.front.to_string()),
        ("rear", r.rear.to_string()),
        ("origin_height", r.origin_height.to_string()),
        ("pitch", r.pitch.to_string()),
        (
            "visual_compression",
            ints(&parts.wheels.map(|w| w.visual_compression)),
        ),
        ("shadow_offset", ints(&SHADOW_OFFSET)),
        (
            "parts",
            array(list.iter().map(|p| {
                object(&[
                    ("part", quoted(&p.part.name())),
                    ("matrix", matrix(parts.matrix(p.part))),
                ])
            })),
        ),
    ]))
}

fn screen_json(name: &str, screen: CarScreen, car: Environment) -> Result<String> {
    let s = screen_setup(screen, car);
    // The camera once its height has settled, a tenth of a turn in.
    let frame = 60;
    let camera = Turntable::at_frame(frame)
        .camera(&s)
        .ok_or("the camera's arithmetic failed")?;
    let lights = screen_lights(&camera.matrix).ok_or("the lights' arithmetic failed")?;
    Ok(object(&[
        ("screen", quoted(name)),
        ("distance", s.distance.to_string()),
        ("look_at_y", s.look_at_y.to_string()),
        ("fov", s.fov.to_string()),
        ("near_clip", s.near_clip.to_string()),
        ("far_clip", s.far_clip.to_string()),
        ("aspect", s.aspect.to_string()),
        ("clear_color", ints(&s.clear_color)),
        (
            "background",
            s.background.map_or_else(|| "null".to_owned(), quoted),
        ),
        ("on_lower_screen", s.on_lower_screen.to_string()),
        ("ambient", ints(&s.ambient)),
        ("diffuse", ints(&s.diffuse)),
        ("specular", ints(&s.specular)),
        ("light_mask", s.light_mask.to_string()),
        (
            "example",
            object(&[
                ("frame", frame.to_string()),
                ("eye", ints(&camera.eye)),
                ("target", ints(&camera.target)),
                ("world_matrix", matrix(&camera.matrix)),
                (
                    "lights",
                    array(lights.iter().map(|l| {
                        object(&[("direction", ints(&l.direction)), ("color", ints(&l.color))])
                    })),
                ),
            ]),
        ),
    ]))
}

/// `tmds cars show --json`. Keys ending in `_kmh`, `_s` and `_u_per_s2` are decimals; every other physical number is
/// fx32 raw (an integer, value × 4096), which `figures` and gears also say in the key (`_raw`). A figure or rest pose
/// that cannot be computed is `{"error": ...}`, a speed that is not reached has the time `null`.
pub fn show_json(
    lib: &CarLibrary,
    car: Environment,
    skin: Option<u8>,
    text: Texts<'_>,
) -> Result<String> {
    let shown = skin.unwrap_or(0);
    let p = lib.params(car);
    let failed = |e: String| object(&[("error", quoted(&e))]);
    let parameters = vehicle_fields()
        .map(|f| {
            let v = p.value(f.key).ok_or("a listed key has no value")?;
            Ok(object(&[
                ("key", quoted(f.key)),
                ("value", value_json(&v)),
                ("unit", quoted(f.unit)),
                ("status", quoted(f.status.label())),
                ("functions", quoted(f.functions)),
                ("meaning", quoted(f.meaning)),
            ]))
        })
        .collect::<Result<Vec<_>>>()?;
    let surfaces = SurfaceKind::ALL.map(|s| {
        let n = lib.vehicles.on_surface(car, s);
        object(&[
            ("surface", quoted(s.name())),
            (
                "own_entry",
                lib.vehicles.surfaces[s as usize].is_some().to_string(),
            ),
            ("side_friction", n.side_friction.to_string()),
            ("steer_when_fast", n.steer_when_fast.to_string()),
            ("steer_when_slow", n.steer_when_slow.to_string()),
            (
                "angular_friction_y_ground",
                n.angular_friction_y_ground.to_string(),
            ),
            (
                "normal_driving_friction",
                n.normal_driving_friction.to_string(),
            ),
        ])
    });
    let looks = Look::ALL
        .iter()
        .map(|&look| {
            let parts = look_parts(car, shown, look)?;
            Ok(object(&[
                ("look", quoted(look.label())),
                ("load_order", strings(&load_order(car, shown, look)?)),
                (
                    "parts",
                    array(parts.iter().map(|p| {
                        object(&[
                            ("part", quoted(&p.part.name())),
                            ("model", quoted(&p.model)),
                            ("draw_order", p.draw_order.to_string()),
                            ("texture_context", strings(&p.texture_context)),
                        ])
                    })),
                ),
            ]))
        })
        .collect::<Result<Vec<_>>>()?;
    let rest = match lib.rest_pose(car) {
        Ok(r) => rest_json(lib, &r, shown)?,
        Err(e) => failed(e.to_string()),
    };
    let fields = [
        ("car", quoted(car.name())),
        (
            "skins",
            array(skins(lib, car, skin).iter().map(|s| skin_json(s, text))),
        ),
        (
            "figures",
            lib.figures(car)
                .map_or_else(|e| failed(e.to_string()), |f| figures_json(&f)),
        ),
        (
            "gearbox",
            Gearbox::new(p).map_or_else(|e| failed(e.to_string()), |g| gearbox_json(&g)),
        ),
        ("rest_pose", rest),
        ("models_of_skin", shown.to_string()),
        ("looks", array(looks)),
        (
            "screens",
            array([
                screen_json("skin select", CarScreen::SkinSelect, car)?,
                screen_json("shop", CarScreen::Shop, car)?,
            ]),
        ),
        ("parameters", array(parameters)),
        ("surfaces", array(surfaces)),
    ];
    let lines: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    Ok(format!("{{{}}}\n", lines.join(",\n ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmds_core::cars::{CarNumbers, CarParams, SkinShop, Vehicles};

    // ---- A strict JSON reader, so that the hand-written output is checked by parsing it. ----

    #[derive(Debug, Clone, PartialEq)]
    enum J {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<J>),
        Obj(Vec<(String, J)>),
    }

    impl J {
        fn get(&self, key: &str) -> &J {
            let J::Obj(o) = self else {
                panic!("{key}: not an object")
            };
            let found = o.iter().find(|(k, _)| k == key);
            &found.unwrap_or_else(|| panic!("no key {key}")).1
        }
        fn arr(&self) -> &[J] {
            let J::Arr(a) = self else {
                panic!("not an array")
            };
            a
        }
        fn num(&self) -> f64 {
            let J::Num(n) = self else {
                panic!("{self:?} is not a number")
            };
            *n
        }
    }

    struct Reader<'a>(&'a str);

    impl Reader<'_> {
        fn ws(&mut self) {
            self.0 = self.0.trim_start_matches([' ', '\n', '\r', '\t']);
        }
        fn eat(&mut self, lit: &str) -> bool {
            let rest = self.0.strip_prefix(lit);
            self.0 = rest.unwrap_or(self.0);
            rest.is_some()
        }
        fn need(&mut self, lit: &str) {
            let near: String = self.0.chars().take(40).collect();
            assert!(self.eat(lit), "expected {lit:?} before {near:?}");
        }
        fn list<T>(&mut self, close: &str, mut item: impl FnMut(&mut Self) -> T) -> Vec<T> {
            let mut out = Vec::new();
            self.ws();
            if self.eat(close) {
                return out;
            }
            loop {
                self.ws();
                out.push(item(self));
                self.ws();
                if self.eat(close) {
                    return out;
                }
                self.need(",");
            }
        }
        fn string(&mut self) -> String {
            self.need("\"");
            let mut out = String::new();
            loop {
                let c = self.0.chars().next().expect("end inside a string");
                self.0 = &self.0[c.len_utf8()..];
                match c {
                    '"' => return out,
                    '\\' if self.eat("u") => {
                        let code = u32::from_str_radix(&self.0[..4], 16).expect("hex");
                        out.push(char::from_u32(code).expect("a character"));
                        self.0 = &self.0[4..];
                    }
                    '\\' => {
                        let e = self.0.chars().next().expect("end after a backslash");
                        assert!(matches!(e, '"' | '\\' | '/'), "escape {e:?}");
                        out.push(e);
                        self.0 = &self.0[1..];
                    }
                    c => {
                        assert!(c >= ' ', "raw control character");
                        out.push(c);
                    }
                }
            }
        }
        fn value(&mut self) -> J {
            self.ws();
            if self.0.starts_with('"') {
                return J::Str(self.string());
            }
            for (lit, v) in [
                ("null", J::Null),
                ("true", J::Bool(true)),
                ("false", J::Bool(false)),
            ] {
                if self.eat(lit) {
                    return v;
                }
            }
            if self.eat("[") {
                return J::Arr(self.list("]", Self::value));
            }
            if self.eat("{") {
                let o = self.list("}", |r| {
                    let k = r.string();
                    r.ws();
                    r.need(":");
                    (k, r.value())
                });
                let keys: std::collections::BTreeSet<_> = o.iter().map(|(k, _)| k).collect();
                assert_eq!(keys.len(), o.len(), "duplicate key");
                return J::Obj(o);
            }
            let end = self
                .0
                .find(|c: char| !c.is_ascii_digit() && !"-.".contains(c))
                .unwrap_or(self.0.len());
            let (n, rest) = self.0.split_at(end);
            self.0 = rest;
            let digits = n.trim_start_matches('-').split('.').next().unwrap();
            assert!(
                !digits.is_empty()
                    && (digits == "0" || !digits.starts_with('0'))
                    && !n.ends_with('.'),
                "bad number {n:?}"
            );
            J::Num(n.parse().unwrap_or_else(|_| panic!("bad number {n:?}")))
        }
    }

    fn parse(text: &str) -> J {
        let mut r = Reader(text);
        let v = r.value();
        r.ws();
        assert_eq!(r.0, "", "trailing text");
        v
    }

    // ---- A library made up here (no ROM values). ----

    fn library() -> CarLibrary {
        let gear = |mph: i32, seconds: i32| Gear {
            mph: mph << 12,
            speed: mph << 11,
            seconds: seconds << 12,
        };
        let cars = Environment::ALL.map(|car| CarParams {
            car,
            numbers: CarNumbers {
                front_radius: 0x600,
                rear_radius: 0x600,
                wheel_travel_phys: 0x1000,
                wheel_travel_visual_max: 0x700,
                suspension_force_linear_y: 200 << 12,
                rpm_min: 500 << 12,
                rpm_auto_upshift: 6000 << 12,
                rpm_max: 8000 << 12,
                brake_friction: 30 << 12,
                falling_rpm_friction: 2 << 12,
                side_friction: 100 << 12,
                ..CarNumbers::default()
            },
            front_wheel: [0x800, 0x500, 0x1800],
            rear_wheel: [0x900, 0x500, -0x1000],
            chassis_right_front: [1, 2, 3],
            chassis_right_rear: [4, 5, 6],
            use_spring_steering: false,
            reverse: gear(-10, 2),
            gears: vec![gear(60, 3), gear(200, 10)],
        });
        let skins = (0..48u8)
            .map(|i| Skin {
                car: Environment::ALL[usize::from(i / 16)],
                skin: i % 16,
                lock_bit: usize::from(i),
                price: if i % 16 < 6 { 0 } else { 100 },
                free: i % 16 < 6,
                name_key: vec![b'k', b'"', b'\\', 0xE9, i],
                placeholder_name: i != 7,
                unknown_1: i,
            })
            .collect();
        CarLibrary {
            vehicles: Vehicles {
                cars,
                surfaces: [None; 7],
                ignored: Vec::new(),
            },
            skins: SkinShop { skins },
        }
    }

    fn text(key: &[u8]) -> String {
        format!("text {}", key.last().unwrap())
    }

    #[test]
    fn list_json_parses() {
        let j = parse(&list_json(&library(), &text));
        assert_eq!(j.arr().len(), 3);
        for (car, e) in Environment::ALL.iter().zip(j.arr()) {
            assert_eq!(e.get("car"), &J::Str(car.name().into()));
            assert_eq!(e.get("skins").arr().len(), 16);
        }
        let s = &j.arr()[0].get("skins").arr()[7];
        assert_eq!(s.get("name"), &J::Str("Skin 8".into()));
        assert_eq!(s.get("name_key"), &J::Str("k\"\\\u{e9}\u{7}".into()));
        assert_eq!(s.get("game_text"), &J::Str("text 7".into()));
        assert_eq!(s.get("placeholder_name"), &J::Bool(false));
        assert_eq!(s.get("price").num(), 100.0);
    }

    #[test]
    fn show_json_parses() {
        let lib = library();
        for car in Environment::ALL {
            for skin in [None, Some(0), Some(15)] {
                let j = parse(&show_json(&lib, car, skin, &text).unwrap());
                let count = if skin.is_some() { 1 } else { 16 };
                assert_eq!(j.get("skins").arr().len(), count);
                assert_eq!(j.get("parameters").arr().len(), 60);
                assert_eq!(j.get("surfaces").arr().len(), 7);
                assert_eq!(j.get("screens").arr().len(), 2);
                let f = j.get("figures");
                assert_eq!(f.get("braking_raw").num(), f64::from(32 << 12));
                // 100 u/s = 360 km/h.
                assert_eq!(f.get("top_speed_kmh").num(), 360.0);
                assert_eq!(
                    f.get("gears").arr()[0].get("acceleration_u_per_s2").num(),
                    10.0
                );
                // 30 u/s in 3 s: raw in one place, decimal in the other.
                assert_eq!(
                    f.get("gears").arr()[0].get("seconds_raw").num(),
                    f64::from(3 << 12)
                );
                let times = f.get("times").arr();
                assert_eq!(times.len(), 3);
                assert_eq!(times[0].get("to_kmh").num(), 100.0);
                assert!((times[0].get("time_s").num() - 100.0 / 36.0).abs() < 1e-3);
                let near = &j.get("looks").arr()[2];
                let parts = near.get("parts").arr();
                let hubs = if car == Environment::Stadium { 4 } else { 0 };
                assert_eq!(parts.len(), 6 + hubs);
                let rest = j.get("rest_pose").get("parts").arr();
                assert_eq!(rest.len(), parts.len());
                assert_eq!(rest[0].get("matrix").arr()[3].arr().len(), 3);
                let model = format!("Cars/{}/{}/lod1", car.name(), skin.unwrap_or(0));
                assert_eq!(parts[0].get("model"), &J::Str(model));
            }
        }
        assert!(show_json(&lib, Environment::Rally, Some(16), &text).is_err());
    }

    #[test]
    fn what_cannot_be_computed_is_said() {
        let mut lib = library();
        lib.vehicles.cars[1].numbers.normal_driving_friction = 5;
        lib.vehicles.cars[1].numbers.suspension_force_linear_y = 0;
        let car = Environment::Desert;
        let j = parse(&show_json(&lib, car, None, &text).unwrap());
        for key in ["figures", "rest_pose"] {
            let J::Str(e) = j.get(key).get("error") else {
                panic!("{key}")
            };
            assert!(e.contains("not computable"), "{e}");
        }
        let t = show_text(&lib, car, None, &text).unwrap();
        assert!(
            t.contains("Figures: not computable: NormalDrivingFriction is 5 raw"),
            "{t}"
        );
        assert!(
            t.contains("At rest: not computable: SuspensionForceLinearY"),
            "{t}"
        );
        assert_eq!(
            parse(&list_json(&lib, &text)).arr()[1].get("top_speed_raw"),
            &J::Null
        );
    }

    #[test]
    fn speeds_out_of_reach_are_said() {
        let mut lib = library();
        // The top speed of 360 km/h down to 72 u/s = 259.2 km/h.
        lib.vehicles.cars[2].gears[1].speed = 72 << 12;
        let car = Environment::Rally;
        let t = show_text(&lib, car, None, &text).unwrap();
        assert!(
            t.contains("0-200 km/h    ") && !t.contains("0-200 km/h    not"),
            "{t}"
        );
        assert!(t.contains("0-300 km/h    not reached"), "{t}");
        let j = parse(&show_json(&lib, car, None, &text).unwrap());
        let times = j.get("figures").get("times").arr();
        assert!(times[1].get("time_s").num() > 0.0);
        assert_eq!(times[2].get("time_s"), &J::Null);
        // Just above 300 km/h: reached in theory only.
        lib.vehicles.cars[2].gears[1].speed = (300.01 / 3.6 * 4096.0) as i32;
        let t = show_text(&lib, car, None, &text).unwrap();
        assert!(t.contains("0-300 km/h    not given"), "{t}");
    }

    #[test]
    fn text_names_skins_and_marks_placeholders() {
        let lib = library();
        let t = list_text(&lib, &text);
        assert_eq!(t.lines().count(), 3 * 18 + 1);
        assert!(t.ends_with("the HUD shows 0.7 % less.\n"), "{t}");
        assert!(t.contains("Skin 7       100"), "{t}");
        assert!(t.contains("text 6 (placeholder)"));
        assert!(!t.contains("text 7 (placeholder)"));
        let t = show_text(&lib, Environment::Rally, Some(3), &text).unwrap();
        assert!(
            t.contains("Cars/Rally/3/lod0shop (never loaded by the game)"),
            "{t}"
        );
        assert!(t.contains("SlipstreamBoost") && t.contains("not used by the game"));
    }

    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn json_of_every_rom_car_parses() {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md");
        let data = std::fs::read(path).expect("reading TMDS_ROM");
        let rom = tmds_core::rom::Rom::open(&data).expect("the supported ROM");
        let vfs = tmds_core::vfs::Vfs::from_rom(&rom).expect("VFS");
        let lib = CarLibrary::from_vfs(&vfs).expect("library");
        assert_eq!(parse(&list_json(&lib, &text)).arr().len(), 3);
        let mut shown = 0;
        for car in Environment::ALL {
            for skin in 0..16 {
                let j = parse(&show_json(&lib, car, Some(skin), &text).expect("json"));
                assert!(j.get("figures").get("top_speed_raw").num() > 0.0);
                assert!(j.get("rest_pose").get("front").num() > 0.0);
                assert_eq!(j.get("skins").arr()[0].get("skin").num(), f64::from(skin));
                shown += 1;
            }
        }
        assert_eq!(shown, 48);
    }
}
