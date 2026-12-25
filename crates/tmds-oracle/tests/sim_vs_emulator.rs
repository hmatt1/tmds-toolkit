//! The second witness for M10: `tmds-sim` against the real game in an emulator (`docs/oracle.md`, "M10", "Traces from an emulator").
//! It needs no decompilation, only `TMDS_ROM`.
//!
//! - `the_six_drives_end_as_in_the_real_game`: the button files of `tools/emulator-trace/cases`, with what the real game made of them
//!   as a few pinned numbers and a hash over the car after every step.
//! - `emulator_traces_agree`: every field of every step, for the traces in the folder `TMDS_EMULATOR_TRACES` (`*.jsonl`, format
//!   `tmds-emulator-trace`, version 1). Traces hold game data and stay out of the repository.
//!
//! - `own_blocks_agree_with_the_real_game`: the same for copies of the game with other shapes under some blocks (`docs/studio/real-ds.md` 2), in the folder
//!   `TMDS_OWN_BLOCK_TRACES`. Here it is the unchanged game, with these shapes as blocks of one's own.
//!
//! Ignored by default; fails (never passes) without its variables or with an empty folder.

mod common;
#[path = "common/sim.rs"]
mod sim;

use std::sync::Arc;

use sim::*;
use tmds_core::blocks::lift::forms;
use tmds_core::blocks::{Base, Change, Ground, OwnBlock, Part, Recipe, Shape, change_block};
use tmds_core::build::{Block, Layout, Puzzle, Rules};
use tmds_core::hzc::{Hzc, Parts, write};
use tmds_core::pieces::Environment;
use tmds_core::tracks::Track;
use tmds_sim::math::div;
use tmds_sim::trace::VelocityCause;
use tmds_sim::{
    Buttons, CarModel, CarState, Detail, Frame, Stage, State, Trace, step, step_frames,
};

// ---- as much JSON as a trace needs ----

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Number(i64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn read(text: &str) -> Result<Json, String> {
        let mut r = Reader {
            text: text.as_bytes(),
            at: 0,
        };
        let v = r.value()?;
        if r.peek().is_some() {
            return Err(format!("more than one value, at {}", r.at));
        }
        Ok(v)
    }
    fn peek(&mut self) -> Option<u8> {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.text.get(self.at).copied()
    }
    fn take(&mut self, c: u8) -> Result<(), String> {
        if self.peek() != Some(c) {
            return Err(format!("no {:?} at {}", c as char, self.at));
        }
        self.at += 1;
        Ok(())
    }
    fn text(&mut self) -> Result<String, String> {
        self.take(b'"')?;
        let from = self.at;
        while *self.text.get(self.at).ok_or("a text without an end")? != b'"' {
            // Traces are ASCII, and nothing in them needs an escape but a path.
            self.at += if self.text[self.at] == b'\\' { 2 } else { 1 };
        }
        self.at += 1;
        Ok(String::from_utf8_lossy(&self.text[from..self.at - 1]).into_owned())
    }
    /// The items up to `end`, separated by commas.
    fn items<T>(
        &mut self,
        end: u8,
        mut item: impl FnMut(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        self.at += 1;
        let mut out = Vec::new();
        while self.peek() != Some(end) {
            if !out.is_empty() {
                self.take(b',')?;
            }
            out.push(item(self)?);
        }
        self.at += 1;
        Ok(out)
    }
    fn value(&mut self) -> Result<Json, String> {
        match self.peek().ok_or("the line ends early")? {
            b'"' => self.text().map(Json::Text),
            b'[' => self.items(b']', Self::value).map(Json::List),
            b'{' => self
                .items(b'}', |r| {
                    let name = r.text()?;
                    r.take(b':')?;
                    Ok((name, r.value()?))
                })
                .map(Json::Object),
            _ => {
                let from = self.at;
                while self
                    .text
                    .get(self.at)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-')
                {
                    self.at += 1;
                }
                let word = std::str::from_utf8(&self.text[from..self.at]).unwrap_or("");
                match word {
                    "null" => Ok(Json::Null),
                    w => w
                        .parse()
                        .map(Json::Number)
                        .map_err(|_| format!("{w:?} at {from} is no whole number")),
                }
            }
        }
    }
}

impl Json {
    fn find(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Object(o) => o.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
    }
    fn get(&self, name: &str) -> &Json {
        self.find(name)
            .unwrap_or_else(|| panic!("the trace has no {name:?}"))
    }
    fn number(&self) -> i64 {
        match self {
            Json::Number(n) => *n,
            other => panic!("not a number: {other:?}"),
        }
    }
    fn text(&self) -> &str {
        match self {
            Json::Text(t) => t,
            other => panic!("not a text: {other:?}"),
        }
    }
    fn list(&self) -> &[Json] {
        match self {
            Json::List(l) => l,
            other => panic!("not a list: {other:?}"),
        }
    }
    fn bytes(&self) -> Vec<u8> {
        let t = self.text();
        (0..t.len() / 2)
            .map(|i| u8::from_str_radix(&t[2 * i..2 * i + 2], 16).expect("hex"))
            .collect()
    }
}

// ---- a car in the game's memory ----

/// Where a word of `car_names` lies: in the car's, the gearbox's or a wheel's bytes; 4 bytes, or 1.
#[derive(Clone, Copy)]
enum At {
    Car(usize),
    CarByte(usize),
    Gearbox(usize),
    Wheel(usize, usize),
    WheelByte(usize, usize),
}

const FRAME_COUNT: usize = 0x2FC;

/// The places in `car_names`' order (the DS's layout of the car).
fn places() -> Vec<At> {
    use At::*;
    let mut v = Vec::new();
    let words = |v: &mut Vec<At>, from: usize, n: usize| {
        v.extend((0..n).map(|i| Car(from + 4 * i)));
    };
    words(&mut v, 0xD4, 12); // body
    words(&mut v, 0x228, 3); // velocity
    words(&mut v, 0x264, 3); // spin
    words(&mut v, 0x10C, 3); // push
    v.extend([Car(0x234), Car(0x2E0), CarByte(0x104)]);
    for w in 0..4 {
        v.push(WheelByte(w, 0));
        v.extend([4, 8, 0xC, 0x28, 0x44].map(|o| Wheel(w, o)));
    }
    words(&mut v, 0x3A0, 3); // ground_direction
    v.extend([
        Car(0x330),
        Car(0x334),
        CarByte(0x3EC),
        Car(0x3F0),
        CarByte(0x3F9),
        Car(0x3F4),
        Car(0x2E8),
        Car(0x2EC),
        Car(0x2F0),
        Car(0x250),
        Car(0x3D4),
        Car(0x258),
        Car(0x31C),
        Car(0x2E4),
        Car(0x3D8),
        Car(0x328),
        CarByte(0x369),
        Car(0x320),
        Gearbox(0x34),
        Gearbox(0x54),
        Gearbox(0x50),
        CarByte(0x338),
        CarByte(0x339),
        CarByte(0x33A),
        Car(0x340),
    ]);
    words(&mut v, 0x350, 3); // the air turn's start velocity
    v.push(Car(0x3AC));
    v
}

struct Memory {
    car: Vec<u8>,
    gearbox: Vec<u8>,
    wheels: Vec<Vec<u8>>,
}

fn word(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

impl Memory {
    fn of(step: &Json) -> Self {
        Self {
            car: step.get("car").bytes(),
            gearbox: step.get("gearbox").bytes(),
            wheels: step.get("wheels").list().iter().map(Json::bytes).collect(),
        }
    }
    fn row(&self) -> Vec<i32> {
        places().into_iter().map(|p| self.at(p)).collect()
    }
    fn at(&self, p: At) -> i32 {
        match p {
            At::Car(o) => word(&self.car, o),
            At::CarByte(o) => self.car[o].into(),
            At::Gearbox(o) => word(&self.gearbox, o),
            At::Wheel(w, o) => word(&self.wheels[w], o),
            At::WheelByte(w, o) => self.wheels[w][o].into(),
        }
    }
    /// The bytes the game would have for these numbers, 0 where nothing is known.
    fn from(numbers: impl IntoIterator<Item = (At, i32)>) -> Self {
        let mut m = Self {
            car: vec![0; 0x3FC],
            gearbox: vec![0; 0x78],
            wheels: vec![vec![0; 0x48]; 4],
        };
        for (p, v) in numbers {
            let (b, o) = match p {
                At::CarByte(o) => {
                    m.car[o] = v as u8;
                    continue;
                }
                At::WheelByte(w, o) => {
                    m.wheels[w][o] = v as u8;
                    continue;
                }
                At::Car(o) => (&mut m.car, o),
                At::Gearbox(o) => (&mut m.gearbox, o),
                At::Wheel(w, o) => (&mut m.wheels[w], o),
            };
            b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        m
    }
}

// ---- what a step works out besides the state ----

/// The values of a step that nothing needs afterwards, but the game keeps too.
#[derive(Default)]
struct Watch {
    sums: Sums,
    gas: i32,
    at_edge: bool,
    was_on_ground: bool,
    put_back: Option<bool>,
}

impl Trace for Watch {
    const DETAILS: bool = true;
    fn car_stage(&mut self, stage: Stage, car: &CarState, _: &Frame) {
        if stage == Stage::UpdateSurface {
            self.was_on_ground = car.on_ground;
        }
    }
    fn detail(&mut self, d: &Detail<'_>) {
        match d {
            // A step of the car begins; only the last one of an update counts.
            Detail::Surface { .. } => {
                (self.sums, self.at_edge) = (Sums::default(), false);
            }
            Detail::Engine(e) => self.gas = e.gas,
            Detail::Velocity {
                cause: VelocityCause::WorldEdge,
                ..
            } => self.at_edge = true,
            Detail::PutBack { to_start } => self.put_back = Some(*to_start),
            _ => {}
        }
        self.sums.detail(d);
    }
}

type Expected = Vec<(&'static str, At, i32)>;

/// The car's numbers as they lie in its memory: they never change in a race.
fn constants(m: &CarModel) -> Expected {
    use At::*;
    let n = &m.numbers;
    let own = m.numbers_on(-1);
    let mut v = vec![
        ("own side friction", Car(0), own.side_friction),
        ("own steer when fast", Car(4), own.steer_when_fast),
        ("own steer when slow", Car(8), own.steer_when_slow),
        (
            "own turning friction",
            Car(0xC),
            own.angular_friction_y_ground,
        ),
        (
            "own driving friction",
            Car(0x10),
            own.normal_driving_friction,
        ),
        ("front radius", Car(0x30), n.front_radius),
        ("rear radius", Car(0x34), n.rear_radius),
        ("gravity", Car(0x38), m.gravity),
        (
            "steer fraction 1",
            Car(0x40),
            n.steer_effect_speed_fraction_1,
        ),
        (
            "steer fraction 2",
            Car(0x44),
            n.steer_effect_speed_fraction_2,
        ),
        ("steer when fast", Car(0x50), n.steer_when_fast),
        (
            "steer speed multiplier",
            Car(0x54),
            n.steer_speed_multiplier,
        ),
        ("spring y", Car(0x5C), n.suspension_force_linear_y),
        ("spring xz", Car(0x60), n.suspension_force_linear_xz),
        ("spring damping", Car(0x64), n.suspension_friction_linear),
        ("spring roll", Car(0x68), n.suspension_force_roll),
        ("spring pitch", Car(0x6C), n.suspension_force_pitch),
        (
            "turning friction in the air",
            Car(0x70),
            n.angular_friction_y_air,
        ),
        (
            "AngularFrictionYHandbrake",
            Car(0x74),
            n.angular_friction_y_handbrake,
        ),
        ("AngularFrictionXZAir", Car(0x7C), n.angular_friction_xz_air),
        ("tipping friction", Car(0x80), n.angular_friction_xz_ground),
        ("bounce", Car(0x88), m.bounce),
        ("SelfRightingTorque", Car(0x8C), n.self_righting_torque),
        ("HandbrakeFriction", Car(0x90), n.handbrake_friction),
        ("brake friction", Car(0x94), n.brake_friction),
        ("wheel travel", Car(0xC8), n.wheel_travel_phys),
        ("least drawn travel", Car(0xCC), n.wheel_travel_visual_min),
        ("most drawn travel", Car(0xD0), n.wheel_travel_visual_max),
        ("top speed", Car(0x238), m.top_speed),
        ("spring steering", CarByte(0x254), m.spring_steering.into()),
        ("steer spring", Car(0x25C), n.steer_spring),
        ("steer friction", Car(0x260), n.steer_friction),
        ("steer rate", Car(0x2C8), n.steer_rate),
        ("half first gear speed", Car(0x310), m.half_first_gear_speed),
        ("air turn decay", Car(0x33C), n.air_turn_decay),
        ("air turn factor", Car(0x344), n.air_turn_factor),
        ("air brake", Car(0x348), n.air_brake_factor),
        ("air drag", Car(0x34C), n.air_drag_factor),
        ("lean multiplier", Car(0x3B0), n.body_roll_multiplier),
        ("most lean", Car(0x3B4), n.body_roll_max),
        ("nose pull", Car(0x3B8), n.centre_of_gravity_in_z),
        ("boost", Car(0x3BC), n.speed_boost_torque),
        ("trap", Car(0x3C0), n.speed_trap_torque),
        ("steer brake friction", Car(0x3C4), n.steer_brake_friction),
        ("its low speed", Car(0x3C8), n.steer_brake_friction_low),
        ("its high speed", Car(0x3CC), n.steer_brake_friction_high),
        ("its ramp", Car(0x3D0), n.steer_brake_ramp),
        (
            "slide energy multiplier",
            Car(0x3DC),
            n.drift_forward_multiplier,
        ),
        ("slide energy decay", Car(0x3E0), n.drift_energy_decay),
        ("grip lost", Car(0x3E4), n.power_slide_increment),
        ("grip regained", Car(0x3E8), n.power_slide_decrement),
        (
            "is Desert",
            CarByte(0x3FA),
            (m.car == Environment::Desert).into(),
        ),
        (
            "is Rally",
            CarByte(0x3FB),
            (m.car == Environment::Rally).into(),
        ),
        (
            "engine braking torque",
            Gearbox(0),
            m.gearbox.torque_engine_braking,
        ),
        ("least rpm", Gearbox(4), n.rpm_min),
        ("most rpm", Gearbox(8), m.gearbox.rpm_max),
        (
            "rpm of full engine braking",
            Gearbox(0xC),
            m.gearbox.rpm_full_engine_braking,
        ),
        ("upshift rpm", Gearbox(0x14), m.gearbox.rpm_auto_upshift),
        ("reverse ratio", Gearbox(0x24), m.gearbox.reverse.ratio),
        ("reverse torque", Gearbox(0x28), m.gearbox.reverse.torque),
        (
            "reverse start rpm",
            Gearbox(0x2C),
            m.gearbox.reverse.start_rpm,
        ),
        (
            "falling rpm friction",
            Gearbox(0x70),
            n.falling_rpm_friction,
        ),
        ("shift delay", Gearbox(0x74), n.gear_up_shift_delay),
    ];
    let three = |v: &mut Expected, name, at: &dyn Fn(usize) -> At, w: [i32; 3]| {
        v.extend((0..3).map(|i| (name, at(4 * i), w[i])));
    };
    // The game's order: right front, left front, right rear, left rear.
    for (k, c) in [1, 0, 3, 2].into_iter().enumerate() {
        three(&mut v, "corner", &|o| Car(0x370 + 12 * k + o), m.corners[c]);
    }
    for (o, w) in [(0x98, 0), (0xA4, 2), (0xB0, 0), (0xBC, 2)] {
        three(&mut v, "wheel place", &|k| Car(o + k), m.wheels[w]);
    }
    for w in 0..4 {
        three(
            &mut v,
            "a wheel's place",
            &|k| Wheel(w, 0x10 + k),
            m.wheels[w],
        );
        three(
            &mut v,
            "a wheel's place",
            &|k| Wheel(w, 0x1C + k),
            m.wheels[w],
        );
        v.push(("a wheel's travel", Wheel(w, 0x30), n.wheel_travel_phys));
        v.push(("a wheel's radius", Wheel(w, 0x34), m.wheel_radius[w]));
        v.push((
            "a wheel's travel",
            Wheel(w, 0x3C),
            n.wheel_travel_visual_min,
        ));
        v.push((
            "a wheel's travel",
            Wheel(w, 0x40),
            n.wheel_travel_visual_max,
        ));
    }
    v
}

/// What the step worked out. `count`: the car's own counter of its steps.
fn witnesses(car: &CarState, w: &Watch, model: &CarModel, count: i32) -> Expected {
    use At::*;
    let [
        forward,
        side,
        rpm,
        pull,
        brake,
        coasting,
        boost,
        on_loop,
        half_loop,
        numbers @ ..,
    ] = w.sums.values;
    let touches = car.wheels.map(|w| i32::from(w.touches));
    let mut v = vec![
        ("steps since placed", Car(FRAME_COUNT), count),
        ("time since placed", Car(0x274), count * 0x44),
        ("forward speed", Car(0x220), forward),
        ("side speed", Car(0x224), side),
        (
            "part of the top speed",
            Car(0x300),
            div(forward, model.top_speed),
        ),
        ("on a boost", CarByte(0x368), boost),
        ("on a loop", CarByte(0x36A), on_loop),
        ("on a half loop", CarByte(0x36B), half_loop),
        ("at the world's edge", CarByte(0x36C), w.at_edge.into()),
        (
            "all wheels touch",
            CarByte(0x105),
            (touches == [1; 4]).into(),
        ),
        (
            "landed",
            CarByte(0x214),
            (car.on_ground && !w.was_on_ground).into(),
        ),
        ("corner hits", Car(0x138), w.sums.corners),
        ("crashed", CarByte(0x30C), (w.sums.corners > 0).into()),
        ("gearbox speed", Gearbox(0x38), forward),
        ("pull", Gearbox(0x40), pull),
        ("rpm", Gearbox(0x44), rpm),
        ("gas", Gearbox(0x48), w.gas),
        ("gearbox brake", Gearbox(0x4C), brake),
        ("slowing without gas", Gearbox(0x6C), coasting),
    ];
    let mut row = |name, at: usize, w: &[i32]| {
        v.extend(
            w.iter()
                .enumerate()
                .map(|(i, &w)| (name, Car(at + 4 * i), w)),
        );
    };
    row("numbers on this surface", 0x18, &numbers);
    row("sum of the bounces", 0x120, &w.sums.corner_bounce);
    row("sum of the corners' spins", 0x12C, &w.sums.corner_spin);
    let hits = w.sums.corners.max(1);
    row(
        "mean direction of the walls",
        0x13C,
        &w.sums.corner_normal.map(|c| c / hits),
    );
    let b = &car.body;
    row(
        "body before the next step",
        0x298,
        &[b.left, b.up, b.forward, b.position].concat(),
    );
    v.extend((0..4).map(|i| ("a wheel touches", CarByte(0x106 + i), touches[i])));
    v
}

// ---- the comparison ----

/// What an update's buttons are as the pad's values: gas, brake, steering.
fn pad(keys: Buttons) -> [i64; 3] {
    let full = |b| if keys.has(b) { 255 } else { 0 };
    let steering = if keys.has(Buttons::LEFT) {
        127
    } else if keys.has(Buttons::RIGHT) {
        -127
    } else {
        0
    };
    [full(Buttons::ACCELERATE), full(Buttons::BRAKE), steering]
}

/// What a drive comes to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Outcome {
    /// Up to the end of the race; the replay after it is not driven.
    steps: usize,
    respawns: usize,
    restarts: usize,
    checkpoints: usize,
    laps: usize,
    /// The step that finished, and the car's finish time.
    finish: Option<(usize, i32)>,
    /// SHA-1 of the 80 words of the car after every step.
    cars: String,
}

struct Agreed {
    track: String,
    /// A track that somebody has built, as a save has it.
    own: Option<Vec<u8>>,
    /// A puzzle, and the blocks on it.
    solved: Option<(Puzzle, Layout)>,
    outcome: Outcome,
    inputs: String,
    keys: Vec<Buttons>,
    /// The car's own counter in the first step.
    count: i32,
    /// Where the real game's car was after each step.
    positions: Vec<[i32; 3]>,
    /// Which of the compared numbers were not the same in every step.
    changing: std::collections::BTreeSet<usize>,
    /// Steps of the replay after the finish, in which the car's physics does not run.
    replay: usize,
    /// Numbers compared in each step.
    numbers: usize,
    counts: Counts,
}

/// Follows a trace. The error names the first difference.
fn compare(text: &str) -> Result<Agreed, String> {
    compare_wearing(text, &[], true, &|t| t)
}

/// The same of a game in which some blocks have other shapes: these. `with_replay`: also what the game shows after the race. `change`: what else is done to the track, to
/// see that it matters.
fn compare_wearing(
    text: &str,
    blocks: &[Arc<OwnBlock>],
    with_replay: bool,
    change: &dyn Fn(Track) -> Track,
) -> Result<Agreed, String> {
    let dressed = |course: Course| -> Result<Course, String> {
        if blocks.is_empty() {
            return Ok(course);
        }
        let track = course.track.wearing(tracks(), vfs(), blocks);
        let track = track.map_err(|e| e.to_string())?;
        if !track.placement.has_own_ground() {
            return Err("none of the blocks is on this track".into());
        }
        Ok(Course::of(
            change(track),
            format!("{} with other blocks", course.name),
        ))
    };
    let (header, steps) = whole_trace(text)?;
    // The track with these pieces. Newer traces say which balloon carried it; for the older ones both meshes are tried.
    let balloon = header.find("balloon_variant").map(|v| v.number() as u8);
    let pieces: Vec<[i64; 5]> = header
        .get("pieces")
        .list()
        .iter()
        .map(|p| {
            let c: Vec<i64> = p.get("cell").list().iter().map(Json::number).collect();
            [
                p.get("id").number(),
                c[0],
                c[1],
                c[2],
                p.get("rotation").number(),
            ]
        })
        .collect();
    // A track that is none of the game's is in the trace as a save has it.
    if let Some(own) = header.find("own") {
        let course = dressed(own_course(&own.bytes(), balloon.unwrap_or(0))?)?;
        let ours = course.track.placement.pieces.iter().map(|p| {
            let [x, y, z] = p.grid_pos.map(i64::from);
            [p.id.into(), x, y, z, p.rotation.into()]
        });
        if !ours.eq(pieces.iter().copied()) {
            return Err("the blocks of the own track are not those of the trace".into());
        }
        let mut a = compare_on(&course, &steps, with_replay)?;
        a.inputs = header.get("inputs").text().into();
        a.own = Some(own.bytes());
        return Ok(a);
    }
    // The solution of a puzzle has the puzzle's blocks first, and says nothing else of itself.
    if let Some((puzzle, layout)) = solved(&pieces) {
        let course = solved_course(&puzzle, &layout, balloon.unwrap_or(0))?;
        let mut a = compare_on(&course, &steps, with_replay)?;
        a.inputs = header.get("inputs").text().into();
        a.solved = Some((puzzle, layout));
        return Ok(a);
    }
    let mut best = Err("no track of the game has these pieces".to_string());
    // Loading them all takes a moment.
    static ALL: std::sync::OnceLock<Vec<Course>> = std::sync::OnceLock::new();
    for course in ALL.get_or_init(|| courses(|_| true)) {
        let own = course.track.placement.pieces.iter().map(|p| {
            let [x, y, z] = p.grid_pos.map(i64::from);
            [p.id.into(), x, y, z, p.rotation.into()]
        });
        if !own.eq(pieces.iter().copied()) {
            continue;
        }
        let known = match (balloon, blocks) {
            (None, []) => None,
            (b, _) => Some(dressed(Course::new(&course.track.source, b.unwrap_or(0)))?),
        };
        match compare_on(known.as_ref().unwrap_or(course), &steps, with_replay) {
            Ok(mut a) => {
                a.inputs = header.get("inputs").text().into();
                return Ok(a);
            }
            Err(e) => best = Err(format!("{}: {e}", course.name)),
        }
        if balloon.is_some() {
            break;
        }
    }
    best
}

/// The puzzle of which these blocks are a solution, with at least one block placed.
fn solved(pieces: &[[i64; 5]]) -> Option<(Puzzle, Layout)> {
    let blocks: Vec<Block> = pieces
        .iter()
        .map(|p| {
            let [id, x, y, z, turn] = p.map(|v| v as u8);
            let cell = [x, y, z];
            Block {
                id,
                cell,
                turn,
                own: None,
            }
        })
        .collect();
    let rules = Rules::new(&tracks().catalog);
    tracks().puzzles(vfs()).into_iter().find_map(|p| {
        let layout = Layout::from_blocks(p.environment, &blocks)?;
        let is_it = layout.len() > p.given.len() && p.left(&rules, &layout).is_ok();
        is_it.then_some((p, layout))
    })
}

fn solved_course(puzzle: &Puzzle, layout: &Layout, balloon: u8) -> Result<Course, String> {
    let options = tmds_core::tracks::PlaceOptions {
        balloon_variant: balloon,
    };
    let track = tracks().solution(vfs(), puzzle, layout, options);
    let name = format!("{} solved (balloon {balloon})", puzzle.source.name());
    Ok(Course::of(track.map_err(|e| e.to_string())?, name))
}

/// The header of a trace and all of its steps.
fn whole_trace(text: &str) -> Result<(Json, Vec<Json>), String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = Reader::read(lines.next().ok_or("an empty trace")?)?;
    if header.get("format").text() != "tmds-emulator-trace" || header.get("version").number() != 1 {
        return Err("not a trace of version 1".into());
    }
    let steps: Vec<Json> = lines.map(Reader::read).collect::<Result<_, _>>()?;
    let promised = header.get("steps").number();
    if promised != steps.len() as i64 {
        return Err(format!("cut short: {} of {promised} steps", steps.len()));
    }
    if let Some(i) = (0..steps.len()).find(|&i| steps[i].get("step").number() != i as i64) {
        return Err(format!("step {i} is missing or in another place"));
    }
    Ok((header, steps))
}

/// A trace of a game to which a block was **added** under this number, beside the one it stands for. The simulation has the unchanged game, and every piece of the new number is the old
/// block, wearing this one. The track goes through its layout, as a stored drive would.
fn compare_beside(
    text: &str,
    number: u8,
    block: &Arc<OwnBlock>,
    with_replay: bool,
) -> Result<Agreed, String> {
    let (header, steps) = whole_trace(text)?;
    let own = header.find("own").ok_or("not a track of its own")?.bytes();
    let track = track_beside(&own, number, block)?;
    let course = Course::of(track, "with an added block".into());
    compare_on(&course, &steps, with_replay)
}

/// A packed track with pieces of the new number, as a track of the unchanged game.
fn track_beside(packed: &[u8], number: u8, block: &Arc<OwnBlock>) -> Result<Track, String> {
    use tmds_core::custom::{CustomTrack, PackedTrack};
    use tmds_core::ghosts::TrackLayout;
    use tmds_core::tracks::{CustomSource, Medals, PlaceOptions, TrackSource, Wears};
    let mut packed = PackedTrack::decode(packed).map_err(|e| e.to_string())?;
    let mut of = Vec::new();
    for p in &mut packed.pieces {
        let is_new = p.id == number;
        of.push(is_new.then_some(0));
        if is_new {
            p.id = block.stands_for;
        }
    }
    let table = packed.table("added", None).map_err(|e| e.to_string())?;
    let (library, options) = (tracks(), PlaceOptions::default());
    let placement = tmds_core::tracks::place_wearing(
        "added",
        &table,
        &library.catalog,
        &library.code,
        options,
        &tmds_core::tracks::vfs_model_exists(vfs()),
        &Wears::new(vec![block.clone()], of),
    );
    let track = Track {
        source: TrackSource::custom(CustomSource::PackedFile, table.environment, false),
        path: "added".into(),
        table,
        placement: placement.map_err(|e| e.to_string())?,
        start: None,
        medals: Medals::None,
    };
    let layout = TrackLayout::of(&track);
    let blocks = [block.clone()];
    let again = CustomTrack::load_layout(library, vfs(), &layout, false, options, &blocks);
    Ok(again.map_err(|e| e.to_string())?.track)
}

/// Whether the same pieces and pillars share a collision mesh here and in the running game, whose memory was read (`meshes.json`). Their names are numbers there.
fn same_meshes(track: &Track, game: &Json) -> bool {
    let mut both = Vec::new();
    for (ours, theirs) in track.placement.pieces.iter().zip(game.list()) {
        let cell: Vec<i64> = theirs.get("cell").list().iter().map(Json::number).collect();
        assert_eq!(ours.grid_pos.map(i64::from)[..], cell[..], "another track");
        both.push((ours.collision_name.clone(), theirs.get("name").number()));
        let pillars = theirs.get("pillars").list();
        assert_eq!(ours.pillars.len(), pillars.len(), "pillars");
        for (a, b) in ours.pillars.iter().zip(pillars) {
            both.push((a.collision_name.clone(), b.get("name").number()));
        }
    }
    assert_eq!(track.placement.pieces.len(), game.list().len());
    let mut pairs = both.iter().enumerate();
    pairs.all(|(i, a)| both[..i].iter().all(|b| (a.0 == b.0) == (a.1 == b.1)))
}

/// A track out of a save, with these balloons.
fn own_course(packed: &[u8], balloon_variant: u8) -> Result<Course, String> {
    use tmds_core::custom::{CustomTrack, PackedTrack};
    use tmds_core::tracks::{CustomSource, PlaceOptions};
    let packed = PackedTrack::decode(packed).map_err(|e| e.to_string())?;
    let options = PlaceOptions { balloon_variant };
    let from = CustomSource::PackedFile;
    let own = CustomTrack::load(tracks(), vfs(), from, &packed, None, options);
    let own = own.map_err(|e| e.to_string())?;
    Ok(Course::of(
        own.track,
        format!("own (balloon {balloon_variant})"),
    ))
}

/// The updates before a trace, without buttons: the trace does not say what was held in them. `count`: the car's own counter in the
/// trace's first step, which begins with the 16 steps in which the car settles.
fn before_the_trace(course: &Course, count: i32) -> Result<State, String> {
    if !(17..190).contains(&count) {
        return Err("the trace does not begin in the countdown".into());
    }
    let mut s = course.world.start(Buttons::NONE);
    for _ in 17..count {
        step(&course.world, &mut s, Buttons::NONE, &mut ()).map_err(|e| e.to_string())?;
    }
    Ok(s)
}

/// One step of a drive, noted in its outcome.
fn drive_step(
    course: &Course,
    s: &mut State,
    keys: Buttons,
    frames: u8,
    outcome: &mut Outcome,
    cars: &mut sha1_smol::Sha1,
) -> Result<(AtStop, Watch), String> {
    let (mut stop, mut watch) = (AtStop::default(), Watch::default());
    let (mut quick, race) = (*s, s.race);
    step_frames(&course.world, s, keys, frames, &mut (&mut stop, &mut watch))
        .map_err(|e| e.to_string())?;
    step_frames(&course.world, &mut quick, keys, frames, &mut ()).map_err(|e| e.to_string())?;
    if quick != *s {
        return Err("not the same without a trace".into());
    }
    for w in same_in_every_game(car_row(&stop.car.ok_or("no step of the car")?)) {
        cars.update(&w.to_le_bytes());
    }
    match watch.put_back {
        Some(true) => outcome.restarts += 1,
        Some(false) => outcome.respawns += 1,
        None => {
            outcome.checkpoints +=
                s.race
                    .checkpoints_passed
                    .saturating_sub(race.checkpoints_passed) as usize;
            outcome.laps += (race.laps_left - s.race.laps_left).max(0) as usize;
        }
    }
    if s.race.finish_time != 0 && race.finish_time == 0 {
        outcome.finish = Some((outcome.steps, s.race.finish_time));
    }
    outcome.steps += 1;
    Ok((stop, watch))
}

fn compare_on(course: &Course, steps: &[Json], with_replay: bool) -> Result<Agreed, String> {
    let first = steps.first().ok_or("no step")?;
    let mut count = word(&first.get("car").bytes(), FRAME_COUNT);
    let mut s = before_the_trace(course, count)?;
    // Of the real game's cars, not of the simulation's.
    let (mut cars, mut real_cars) = (sha1_smol::Sha1::new(), sha1_smol::Sha1::new());
    let mut a = Agreed {
        track: course.name.clone(),
        own: None,
        solved: None,
        outcome: Outcome::default(),
        inputs: String::new(),
        keys: Vec::new(),
        count,
        positions: Vec::new(),
        changing: std::collections::BTreeSet::new(),
        replay: 0,
        numbers: 0,
        counts: Counts::default(),
    };
    let model = &course.world.car;
    let constants = constants(model);
    let mut before: Option<Vec<i32>> = None;
    // Where the car was put last: the game keeps that place also for the replay.
    let mut put_to = course.world.track.start;
    for (i, t) in steps.iter().enumerate() {
        let trouble = |what: String| Err(format!("step {i}: {what}"));
        let number = |name: &str| t.get(name).number();
        if s.race.over {
            // The game shows the replay: it puts the car back and lets only the clock run.
            if number("finish_time") != 0 {
                return trouble("the simulation's race is over, the game's is not".into());
            }
            if !with_replay {
                break;
            }
            // The game shows it again and again, each time from clock 0.
            let is_first = |k: usize| k == i || steps[k].get("clock").number() == 0;
            let mut begins: Vec<usize> = (i..steps.len()).filter(|k| is_first(*k)).collect();
            begins.push(steps.len());
            for part in begins.windows(2) {
                replay_agrees(course, put_to, &steps[part[0]..part[1]])
                    .map_err(|e| format!("replay, step {} + {e}", part[0]))?;
            }
            a.replay = steps.len() - i;
            break;
        }
        let keys = Buttons(number("keys") as u16);
        if i > 0 && number("keys_previous") != i64::from(s.buttons_before.0) {
            return trouble("the buttons of the update before".into());
        }
        let held: Vec<i64> = t.get("pad").list().iter().map(Json::number).collect();
        if held != pad(keys) {
            return trouble(format!("the pad: sim {:?} game {held:?}", pad(keys)));
        }
        let frames = u8::try_from(number("frames")).map_err(|e| e.to_string())?;
        let old = s.race;
        let (stop, watch) = drive_step(course, &mut s, keys, frames, &mut a.outcome, &mut cars)
            .map_err(|e| format!("step {i}: {e}"))?;
        // Newer traces have what counts. At the tool's stop X and Y have been read already, and what this update passes comes later. Before the first
        // step the game may have those of the race before.
        if let Some(retries) = t.find("retries").filter(|_| i > 0) {
            let game = [retries.number(), number("laps_left"), number("checkpoints")];
            let (laps, passed) = match watch.put_back {
                Some(true) => (course.world.laps(), 0),
                _ => (old.laps_left, old.checkpoints_passed),
            };
            let sim = [s.race.respawn_count.into(), laps.into(), i64::from(passed)];
            if sim != game {
                return trouble(format!(
                    "retries, laps left, checkpoints: sim {sim:?} game {game:?}"
                ));
            }
            a.counts.add("steps with retries, laps and checkpoints");
        }
        if watch.put_back.is_some() {
            put_to = s.race.respawn_piece;
        }
        a.keys.push(keys);
        count = if watch.put_back.is_some() || i == 0 && count == 17 {
            17
        } else {
            count + i32::from(i > 0)
        };
        let mut race = [
            number("started"),
            number("finish_time"),
            number("clock"),
            number("clock_running"),
            0,
            0,
            0,
            0,
            0,
            0,
        ]
        .map(|v| v as i32);
        let near = t.get("near_pieces").list().iter();
        for (o, p) in race[4..]
            .iter_mut()
            .zip(near.chain([t.get("current_piece")]))
        {
            *o = if *p == Json::Null {
                -1
            } else {
                p.number() as i32
            };
        }
        let m = Memory::of(t);
        let row = m.row();
        a.positions.push([row[9], row[10], row[11]]);
        for w in same_in_every_game(row.clone()) {
            real_cars.update(&w.to_le_bytes());
        }
        if let Err(e) = stop.same(&row, &race) {
            return trouble(e);
        }
        let car = stop.car.ok_or("no car")?;
        let more = witnesses(&car, &watch, model, count);
        for (name, at, sim) in more.iter().chain(&constants) {
            let game = m.at(*at);
            if game != *sim {
                return trouble(format!("{name}: sim {sim} game {game}"));
            }
        }
        let mut all: Vec<i32> = row.iter().chain(&race).copied().collect();
        all.extend(more.iter().chain(&constants).map(|c| c.2));
        if let Some(before) = &before {
            let changed = (0..all.len()).filter(|&k| all[k] != before[k]);
            a.changing.extend(changed);
        }
        before = Some(all);
        // The car's, the race's, the buttons now and before, the pad's three.
        a.numbers = row.len() + race.len() + 5 + more.len() + constants.len();
        let on = |surface: i32| {
            car.wheels
                .iter()
                .filter(|w| w.touches && w.surface == surface)
                .count()
        };
        for (on, what) in [
            (frames != 1, "steps for more than one picture"),
            (watch.put_back.is_some(), "steps that put the car back"),
            (car.air_turn.active, "steps with air control"),
            (!car.on_ground, "steps in the air"),
            (car.gear == -1, "steps in reverse"),
            (car.upside_down, "steps upside down"),
            (watch.at_edge, "steps at the world's edge"),
            (watch.sums.corners > 0, "steps with a crash"),
            (
                watch.sums.corners > 1,
                "steps with more than one corner in a crash",
            ),
            (watch.sums.values[6] != 0, "steps on a boost"),
            (watch.sums.values[7] != 0, "steps on a loop"),
            (car.on_trap, "steps under a speed trap"),
            (on(1) > 2, "steps with most wheels on grass"),
            (on(2) > 2, "steps with most wheels on gravel"),
            (on(3) > 2, "steps with most wheels on sand"),
            (car.lost_grip > 0, "steps with lost grip"),
            (race[1] != 0, "steps after the finish"),
        ] {
            if on {
                a.counts.add(what);
            }
        }
    }
    a.outcome.cars = real_cars.digest().to_string();
    Ok(a)
}

/// After the race the game shows its replay: the ghosts drive, and the player's own car stands still. The game puts it to the start, or to the
/// checkpoint where X has put it last (`raceTrackResetToStart` resets the cars before the start point is made anew), while the pieces' collision is off, with the buttons held at that moment, and then runs no physics for it: it lies on the ground plane, below
/// the start piece. So every step of the replay has the same car, number for number that of 16 settling steps on bare ground.
fn replay_agrees(course: &Course, put_to: u8, steps: &[Json]) -> Result<(), String> {
    let map = &course.world.track;
    let held = Buttons(steps[0].get("keys").number() as u16);
    let mut car = CarState::at_rest(&map.pieces[usize::from(put_to)].respawn.unwrap());
    for _ in 0..16 {
        let bare = tmds_sim::NearPieces::default();
        tmds_sim::step_car(&course.world.car, map, &bare, &mut car, held, &mut ());
    }
    let mut clock = 0;
    for (k, t) in steps.iter().enumerate() {
        let mut row = Memory::of(t).row();
        // The buttons are still handed over: accelerator, brake, wanted steering.
        row[57..60].fill(0);
        let mut expected = car;
        (
            expected.accelerator,
            expected.brake,
            expected.wanted_steering,
        ) = (0, 0, 0);
        same_car(&expected, &row).map_err(|e| format!("{k}: {e}"))?;
        let number = |name: &str| t.get(name).number();
        if (
            number("started"),
            number("finish_time"),
            number("frame_count"),
        ) != (1, 0, 16)
        {
            return Err(format!("{k}: started, finish time or the car's counter"));
        }
        if number("clock") != clock {
            return Err(format!("{k}: clock {} instead of {clock}", number("clock")));
        }
        clock += 0x44;
    }
    Ok(())
}

/// A button file of the trace tool: `# StadiumB3`, then `a+left:4` for 4 pictures.
fn button_file(name: &str) -> (String, String, Vec<Buttons>) {
    let path = format!(
        "{}/../../tools/emulator-trace/cases/{name}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let (first, rest) = text.split_once('\n').expect("a race's name, then buttons");
    let inputs: Vec<&str> = rest
        .lines()
        .filter(|l| !l.starts_with('#'))
        .flat_map(str::split_whitespace)
        .collect();
    let mut keys = Vec::new();
    for part in &inputs {
        let (names, n) = part.split_once(':').expect("buttons:pictures");
        let held = names.split('+').fold(Buttons::NONE, |held, name| {
            held | match name {
                "a" => Buttons::ACCELERATE,
                "b" => Buttons::BRAKE,
                "left" => Buttons::LEFT,
                "right" => Buttons::RIGHT,
                "x" => Buttons::RESPAWN,
                "y" => Buttons::RESTART,
                "-" => Buttons::NONE,
                other => panic!("{path}: button {other:?}"),
            }
        });
        keys.extend(std::iter::repeat_n(held, n.parse::<usize>().unwrap()));
    }
    let race = first.trim_start_matches(['#', ' ']).trim().to_string();
    (race, inputs.join(" "), keys)
}

/// StadiumB3 is `sta/easy/2`.
fn course_of(race: &str) -> Course {
    let (name, number) = race.split_at(race.len() - 2);
    let number = number.as_bytes();
    let environment = ["Stadium", "Desert", "Rally"]
        .iter()
        .position(|n| *n == name)
        .unwrap();
    let group =
        ["practice", "easy", "medium", "hard", "extreme", "bonus"][usize::from(number[0] - b'A')];
    let path = format!(
        "{}/{group}/{}",
        ["sta", "des", "ral"][environment],
        number[1] - b'1'
    );
    Course::new(&tmds_core::tracks::TrackSource::parse(&path).unwrap(), 0)
}

/// A drive of `tools/emulator-trace/cases` as it went in the real game.
struct Case {
    file: &'static str,
    /// The car's own counter in the first step.
    count: i32,
    /// After these steps the game took so long that this many pictures of the button file were never read.
    unread: &'static [(usize, usize)],
    respawns: usize,
    restarts: usize,
    checkpoints: usize,
    laps: usize,
    finish: Option<(usize, i32)>,
    steps: usize,
    /// Of the real game's car, see [`Outcome::cars`].
    cars: &'static str,
}

/// 117 952 is 28.797 s.
const CASES: [Case; 6] = [
    Case {
        file: "stadium-straight",
        count: 34,
        unread: &[],
        respawns: 0,
        restarts: 0,
        checkpoints: 0,
        laps: 0,
        finish: None,
        steps: 900,
        cars: "19f6696f7e1df247481cf05b97de59d18548c875",
    },
    Case {
        file: "stadium-steer-brake-restart",
        count: 34,
        unread: &[(632, 3), (782, 2)],
        respawns: 0,
        restarts: 2,
        checkpoints: 0,
        laps: 0,
        finish: None,
        steps: 983,
        cars: "a758015b74f49e77b75a5b71d3e4d8dd25d70c01",
    },
    Case {
        file: "stadium-loop",
        count: 34,
        unread: &[],
        respawns: 0,
        restarts: 0,
        checkpoints: 2,
        laps: 0,
        finish: None,
        steps: 2400,
        cars: "d73326366449e125f1baeadf94b9643c2571b398",
    },
    Case {
        file: "stadium-respawn",
        count: 34,
        unread: &[(1200, 1)],
        respawns: 1,
        restarts: 0,
        checkpoints: 1,
        laps: 0,
        finish: None,
        steps: 1602,
        cars: "70d90359fb83a22530b1aa3876b3b99ad7a9d94a",
    },
    Case {
        file: "desert-landing",
        count: 36,
        unread: &[],
        respawns: 0,
        restarts: 0,
        checkpoints: 1,
        laps: 0,
        finish: None,
        steps: 2600,
        cars: "0bc1e23a19bb407644ab5d7917fe243c119278df",
    },
    Case {
        file: "rally-finish",
        count: 36,
        unread: &[],
        respawns: 0,
        restarts: 0,
        checkpoints: 1,
        laps: 0,
        finish: Some((1897, 117952)),
        steps: 1997,
        cars: "b81443d0b6967a4536d01c32c3a4700d38426057",
    },
];

impl Case {
    fn outcome(&self) -> Outcome {
        Outcome {
            steps: self.steps,
            respawns: self.respawns,
            restarts: self.restarts,
            checkpoints: self.checkpoints,
            laps: self.laps,
            finish: self.finish,
            cars: self.cars.into(),
        }
    }
    /// The buttons of each step.
    fn keys(&self) -> Vec<Buttons> {
        let all = button_file(self.file).2;
        let mut at = 0;
        let mut out = Vec::new();
        for i in 0..self.steps {
            out.push(all[at]);
            at += 1 + self
                .unread
                .iter()
                .filter(|u| u.0 == i)
                .map(|u| u.1)
                .sum::<usize>();
        }
        out
    }
}

/// A ghost file of each drive (docs/formats/studio-ghost.md): written, read, driven again, and held against the pinned real car.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_six_drives_as_ghost_files() {
    use tmds_core::ghosts::Ghost;
    use tmds_sim::ghost::{self, About, Extra, Verdict};
    for case in &CASES {
        let course = course_of(&button_file(case.file).0);
        let mut d = tmds_sim::Drive::new(course.world.clone(), tmds_sim::RunStart::default());
        let mut all = vec![Buttons::NONE; case.count as usize - 17];
        all.extend(case.keys());
        d.extend(&all).unwrap();
        d.advance(usize::MAX);
        assert_eq!(d.progress().driven, all.len(), "{}", case.file);
        let file = ghost::write_ghost(&d, &About::default()).unwrap();
        let g = Ghost::decode(&file).unwrap();
        let Extra::Good(block) = ghost::read_extra(&file, &g) else {
            panic!("{}: no block", case.file);
        };
        let mut again = block.drive(course.world.clone()).unwrap();
        again.advance(usize::MAX);
        assert_eq!(
            block.compare(&again, &g, &file),
            Verdict::Same,
            "{}",
            case.file
        );
        assert_eq!(again.state(), d.state());
        assert_eq!(block.respawns as usize, case.respawns, "{}", case.file);
        assert_eq!(d.attempts().len(), 1 + case.restarts, "{}", case.file);
        // The file has the finish in full, the car has it without its low bits.
        let finish = case.finish.map_or(0, |f| f.1);
        assert_eq!(
            g.header().finish_time as i32 & !0x1F,
            finish,
            "{}",
            case.file
        );
        let passed = g.checkpoint_times().iter().filter(|t| **t != 0).count();
        assert_eq!(passed, case.checkpoints, "{}", case.file);
        eprintln!(
            "{}: {} bytes, {} of them ours; {} records, {} updates",
            case.file,
            file.len(),
            file.len() - g.stream_offset() - g.stream_len(),
            g.records().len(),
            block.buttons.len()
        );
    }
}

/// The game's cars with changed numbers: the same as if `config/vehicles` had them, surfaces and gears too.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_modified_car_is_changed_in_every_place() {
    use tmds_core::pieces::Environment;
    for e in Environment::ALL {
        let car = car_model(e);
        assert!(!car.is_modified());
        let change = |p: &mut tmds_core::cars::CarParams| {
            p.numbers.side_friction /= 2;
            p.numbers.normal_driving_friction *= 3;
            p.numbers.collision_elasticity += 100;
            p.numbers.rear_radius += 50;
            p.numbers.rpm_max += 0x10_0000;
        };
        let changed = car.modified(|c| change(&mut c.params)).unwrap();
        let mut vehicles = car_library().vehicles.clone();
        change(&mut vehicles.cars[e.index()]);
        let height = tmds_sim::model_height(vfs(), e).unwrap();
        let expected = CarModel::new(&vehicles, e, height).unwrap();
        assert_eq!(changed.fingerprint(), expected.fingerprint(), "{e:?}");
        // Grass has numbers of its own, as factors.
        let (grip, old) = (changed.numbers_on(1), car.numbers_on(1));
        assert!(
            (grip.side_friction * 2 - old.side_friction).abs() <= 2,
            "{e:?}"
        );
        assert!(changed.is_modified() && !expected.is_modified());
    }
}

/// None of the 270 medal ghosts has a block, whatever its leftover bytes are.
#[test]
#[ignore = "needs TMDS_ROM"]
fn medal_ghosts_have_no_block() {
    use tmds_core::ghosts::{Ghost, MedalGhost};
    use tmds_sim::ghost::{Extra, MARK, read_extra};
    let mut with_leftovers = 0;
    for id in MedalGhost::all() {
        let file = read(&id.path().unwrap());
        let g = Ghost::decode(&file).unwrap();
        assert_eq!(read_extra(&file, &g), Extra::None, "{}", id.name());
        assert!(
            !file.windows(MARK.len()).any(|w| w == MARK),
            "{}",
            id.name()
        );
        with_leftovers += usize::from(g.leftover_bytes() > 0);
    }
    eprintln!("270 medal ghosts, {with_leftovers} with leftover bytes: no block");
}

/// No trace is needed for this one: the hash is over all 80 words of the car after every step in the real game.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_six_drives_end_as_in_the_real_game() {
    for case in &CASES {
        let course = course_of(&button_file(case.file).0);
        let mut s = before_the_trace(&course, case.count).unwrap();
        let mut cars = sha1_smol::Sha1::new();
        let mut outcome = Outcome::default();
        for keys in case.keys() {
            drive_step(&course, &mut s, keys, 1, &mut outcome, &mut cars)
                .unwrap_or_else(|e| panic!("{}: {e}", case.file));
        }
        outcome.cars = cars.digest().to_string();
        eprintln!(
            "{}: {} steps, {:?}",
            case.file, outcome.steps, outcome.finish
        );
        assert_eq!(outcome, case.outcome(), "{}", case.file);
        assert_eq!(s.race.over, case.finish.is_some(), "{}", case.file);
    }
}

/// A ghost file made of a trace's buttons gives the real game's cars again, and its table and finish.
fn ghost_of(a: &Agreed) {
    use tmds_core::ghosts::Ghost;
    use tmds_sim::ghost::{self, About, Extra, Verdict};
    let name = a.track.split(' ').next().unwrap();
    let balloon = (0..3).find(|b| a.track.contains(&format!("(balloon {b})")));
    let course = match (&a.own, &a.solved) {
        (Some(packed), _) => own_course(packed, balloon.unwrap()).unwrap(),
        (_, Some((p, l))) => solved_course(p, l, balloon.unwrap()).unwrap(),
        _ => {
            let source = tmds_core::tracks::TrackSource::parse(name).unwrap();
            Course::new(&source, balloon.unwrap())
        }
    };
    let mut d = tmds_sim::Drive::new(course.world.clone(), tmds_sim::RunStart::default());
    let mut all = vec![Buttons::NONE; a.count as usize - 17];
    all.extend(&a.keys);
    d.extend(&all).unwrap();
    d.advance(usize::MAX);
    let file = ghost::write_ghost(&d, &About::default()).unwrap();
    let g = Ghost::decode(&file).unwrap();
    let Extra::Good(block) = ghost::read_extra(&file, &g) else {
        panic!("{name}: no block");
    };
    let mut again = block.drive(course.world.clone()).unwrap();
    again.advance(usize::MAX);
    assert_eq!(block.compare(&again, &g, &file), Verdict::Same, "{name}");
    // Each record holds the car the trace has after the update before, within what a record leaves out: 15 raw.
    let from = all.len() - d.run().len() + d.first_record_update().unwrap();
    let skip = a.count as usize - 17;
    let mut compared = 0;
    for (i, r) in g.records().iter().enumerate() {
        // The record of an update that puts the car back holds the place it is put to.
        if d.marks()
            .iter()
            .any(|m| m.update == from + i && m.events.put_back.is_some())
        {
            compared += 1;
            continue;
        }
        let Some(p) = (from + i)
            .checked_sub(1 + skip)
            .and_then(|s| a.positions.get(s))
        else {
            continue;
        };
        let off = tmds_sim::math::sub(r.position(), *p);
        assert!(
            off.iter().all(|c| c.abs() <= 15),
            "{name}, record {i}: {off:?}"
        );
        compared += 1;
    }
    assert!(
        compared + 1 >= g.records().len(),
        "{name}: {compared} of {}",
        g.records().len()
    );
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn emulator_traces_agree() {
    let folder = std::env::var("TMDS_EMULATOR_TRACES")
        .expect("TMDS_EMULATOR_TRACES must name a folder of traces");
    // Those of tracks that somebody has built are in a folder of their own.
    let mut files = Vec::new();
    for (within, sub) in [("", "."), ("own/", "own")] {
        let sub = std::path::Path::new(&folder).join(sub);
        for f in std::fs::read_dir(&sub).unwrap_or_else(|e| panic!("{}: {e}", sub.display())) {
            let path = f.unwrap().path();
            if path.extension().is_some_and(|e| e == "jsonl") {
                let name = path.file_name().unwrap().to_string_lossy();
                files.push((format!("{within}{name}"), path));
            }
        }
    }
    files.sort();
    // Every trace of the list has to be there, as it was.
    let mut listed = std::collections::BTreeSet::new();
    for line in include_str!("emulator_traces.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let [name, steps, sha1] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("emulator_traces.txt: {line:?}");
        };
        let bytes = std::fs::read(std::path::Path::new(&folder).join(name))
            .unwrap_or_else(|e| panic!("the trace {name} is missing: {e}"));
        assert_eq!(
            sha1_smol::Sha1::from(&bytes).digest().to_string(),
            sha1,
            "{name} was changed"
        );
        assert_eq!(
            bytes.iter().filter(|b| **b == b'\n').count(),
            1 + steps.parse::<usize>().unwrap(),
            "{name}"
        );
        listed.insert(name);
    }
    assert!(listed.len() >= 206, "the list is short: {}", listed.len());
    // A trace that somebody has just made is not compared before it is in the list.
    files.retain(|(name, _)| {
        let is_listed = listed.contains(name.as_str());
        if !is_listed {
            eprintln!("{name}: not in emulator_traces.txt, not compared");
        }
        is_listed
    });
    assert_eq!(files.len(), listed.len());
    let (mut wrong, mut steps, mut numbers, mut replay) = (0, 0, 0, 0);
    let mut counts = Counts::default();
    let mut changing = std::collections::BTreeSet::<usize>::new();
    for (name, f) in &files {
        let text = std::fs::read_to_string(f).unwrap();
        match compare(&text) {
            Ok(a) => {
                eprintln!("{name}: {}: {} steps agree", a.track, a.outcome.steps);
                steps += a.outcome.steps;
                numbers += a.outcome.steps * a.numbers;
                replay += a.replay;
                changing.extend(&a.changing);
                for (k, v) in &a.counts.0 {
                    *counts.0.entry(k.clone()).or_default() += v;
                }
                // The pinned results are those of the real game.
                ghost_of(&a);
                // The pinned results are those of the real game.
                for case in CASES.iter().filter(|c| button_file(c.file).1 == a.inputs) {
                    eprintln!("  {}: {:?}", case.file, a.outcome);
                    if a.outcome != case.outcome() || a.keys != case.keys() {
                        wrong += 1;
                        eprintln!("  not the pinned result, or not the file's buttons");
                    }
                    counts.add(format!("traces of {}", case.file));
                }
            }
            Err(e) => {
                wrong += 1;
                eprintln!("{name}: {e}");
            }
        }
    }
    counts.print(&format!(
        "{} traces: {steps} steps, {numbers} numbers, {} places of them change; {replay} steps of a replay",
        files.len(),
        changing.len()
    ));
    assert_eq!(wrong, 0, "traces that differ");
}

/// The blocks of a changed copy: its `.hzc` files, `<sta|des|ral>-<model>.hzc`, for the blocks that have these models. The crude writer of that experiment
/// named its material otherwise. That is all that is changed here: corners, triangles, surfaces and its odd grids stay.
fn blocks_of_a_copy(folder: &std::path::Path) -> Vec<Arc<OwnBlock>> {
    let files = std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
    let blocks = files.map(|f| {
        let path = f.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let (env, model) = name.split_once('-').unwrap();
        let env = Environment::parse(env).unwrap();
        let crude =
            Hzc::parse(&std::fs::read(&path).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let bytes = write(&Parts {
            vertices: &crude.vertices,
            triangles: &crude.triangles,
            grid: crude.grid.as_ref(),
            surfaces: &crude.surfaces,
            materials: &[(b"own", b"")],
        });
        let shape = Shape::read(&bytes.unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
        // Its name says at which height the block has this shape.
        let is_it =
            |n: &Option<String>| n.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(model));
        let pieces = tracks().catalog.env(env).pieces.values();
        let mut all = pieces.filter(|p| is_it(&p.name1) || is_it(&p.name2));
        let piece = all
            .next()
            .unwrap_or_else(|| panic!("{name}: no such block"));
        assert!(all.next().is_none(), "{name}: more than one block");
        let part = Part {
            shape: Some(shape),
            ..Part::default()
        };
        let (ground, raised) = if is_it(&piece.name1) {
            (part, Part::default())
        } else {
            (Part::default(), part)
        };
        Arc::new(OwnBlock {
            environment: env,
            stands_for: piece.id,
            ground,
            raised,
        })
    });
    blocks.collect()
}

/// Not as in the game: whoever wears an own block has pillars for himself, also where nothing is mixed.
fn with_pillars_of_its_own(mut track: Track) -> Track {
    for p in track.placement.pieces.iter_mut().filter(|p| p.kind != 0) {
        for l in &mut p.pillars {
            let name = l.collision_name.take().expect("a name");
            let (folder, name) = name.rsplit_once('/').expect("a folder");
            l.collision_name = Some(format!("{folder}/own-1-{name}"));
        }
    }
    track
}

/// The real game drove over these shapes in changed copies. The simulation does the same with the unchanged game and the shapes as blocks of one's own, laid over it by
/// [`tmds_core::tracks::Track::wearing`]: every number of every step. And with the game's own blocks each drive is another one.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_OWN_BLOCK_TRACES"]
fn own_blocks_agree_with_the_real_game() {
    let folder = std::env::var("TMDS_OWN_BLOCK_TRACES")
        .expect("TMDS_OWN_BLOCK_TRACES must name the folder with `traces` and `shapes`");
    let folder = std::path::Path::new(&folder);
    let list = include_str!("own_block_traces.txt").lines();
    let (mut drives, mut steps, mut numbers, mut otherwise) = (0, 0, 0, 0);
    let mut counts = Counts::default();
    let mut on_pillars = 0;
    let mut wrong = Vec::new();
    for line in list.filter(|l| !l.starts_with('#')) {
        let [copy, drive, promised, until, sha1] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("own_block_traces.txt: {line:?}");
        };
        let name = format!("{copy}-{drive}");
        let path = folder.join("traces").join(format!("{name}.jsonl"));
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            sha1_smol::Sha1::from(&text).digest().to_string(),
            sha1,
            "{name} was changed"
        );
        let blocks = blocks_of_a_copy(&folder.join("shapes").join(copy));
        // Rally's blocks with common pillars: the same drive is another one if the replaced block has pillars for itself.
        if copy.starts_with('p') {
            let r = compare_wearing(&text, &blocks, false, &with_pillars_of_its_own);
            assert!(
                r.is_err(),
                "{name}: whose pillars they are does not matter here"
            );
            on_pillars += 1;
        }
        match compare_wearing(&text, &blocks, until == "replay", &|t| t) {
            Ok(a) => {
                eprintln!("{name}: {} steps agree", a.outcome.steps);
                assert_eq!(
                    a.outcome.steps,
                    promised.parse::<usize>().unwrap(),
                    "{name}"
                );
                drives += 1;
                steps += a.outcome.steps;
                numbers += a.outcome.steps * a.numbers;
                for (k, v) in &a.counts.0 {
                    *counts.0.entry(k.clone()).or_default() += v;
                }
            }
            Err(e) => wrong.push(format!("{name}: {e}")),
        }
        // A test that cannot fail proves nothing.
        otherwise += usize::from(compare(&text).is_err());
    }
    counts.print(&format!("{drives} drives over other shapes: {steps} steps, {numbers} numbers; {otherwise} of them differ on the game's own blocks"));
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert_eq!((drives, otherwise, on_pillars), (43, 43, 6));
}

/// **A block that was added to the real game drives as one of its own kind does here** (`docs/studio/own-blocks.md` 3.1): beside the block that it was made after, touching it, and alone.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_OWN_BLOCK_TRACES"]
fn added_blocks_agree_with_the_real_game() {
    let folder = std::env::var("TMDS_OWN_BLOCK_TRACES")
        .expect("TMDS_OWN_BLOCK_TRACES must name the folder with `traces` and `shapes`");
    let folder = std::path::Path::new(&folder);
    let list = include_str!("added_block_traces.txt").lines();
    let (mut drives, mut steps, mut wrong) = (0, 0, Vec::new());
    for line in list.filter(|l| !l.starts_with('#')) {
        let [copy, drive, number, promised, until, sha1] = line.split(' ').collect::<Vec<_>>()[..]
        else {
            panic!("added_block_traces.txt: {line:?}");
        };
        let name = format!("{copy}-{drive}");
        let path = folder.join("traces").join(format!("{name}.jsonl"));
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let sum = sha1_smol::Sha1::from(&text).digest().to_string();
        assert_eq!(sum, sha1, "{name} was changed");
        let number = u8::from_str_radix(number.trim_start_matches("0x"), 16).unwrap();
        let blocks = blocks_of_a_copy(&folder.join("shapes").join(copy));
        assert_eq!(blocks.len(), 1);
        match compare_beside(&text, number, &blocks[0], until == "replay") {
            Ok(a) => {
                eprintln!("{name}: {} steps agree", a.outcome.steps);
                if a.outcome.steps.to_string() != promised {
                    wrong.push(format!("{name}: {} steps, not {promised}", a.outcome.steps));
                }
                drives += 1;
                steps += a.outcome.steps;
            }
            Err(e) => wrong.push(format!("{name}: {e}")),
        }
    }
    eprintln!("{drives} drives over an added block: {steps} steps");
    for tracks in ["b1-added-mixed", "b1-added-only"] {
        let read = |what: &str| {
            let path = folder.join("traces").join(format!("{tracks}-{what}"));
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{tracks}: {e}"))
        };
        let trace = read("full.jsonl");
        let (header, _) = whole_trace(&trace).unwrap();
        let own = header.get("own").bytes();
        let blocks = blocks_of_a_copy(&folder.join("shapes").join("b1-added"));
        let track = track_beside(&own, 0xc6, &blocks[0]).unwrap();
        let game = Reader::read(&read("meshes.json")).unwrap();
        assert!(same_meshes(&track, &game), "{tracks}");
    }
    // Rally's 0x4C added as 0x7F, raised: beside a 0x2D, which has the same pillars, beside its own old one, and beside itself. Nobody drives here; it is about whose mesh a pillar has.
    let turbo = blocks_of_a_copy(&folder.join("shapes").join("p2-turbo"));
    for tracks in ["r-alone", "r-mixed", "r-twice"] {
        let at = folder.join("beside");
        let own = std::fs::read(at.join(format!("{tracks}.bin"))).unwrap();
        let track = track_beside(&own, 0x7f, &turbo[0]).unwrap();
        let game = std::fs::read_to_string(at.join(format!("{tracks}-meshes.json"))).unwrap();
        let game = Reader::read(&game).unwrap();
        assert!(same_meshes(&track, &game), "{tracks}");
        let raised: Vec<_> = track.placement.pieces.iter().filter(|p| p.raised).collect();
        assert_eq!((raised.len(), raised[0].pillars.len()), (2, 2), "{tracks}");
        // One pillar for both, but for two of one kind: those have variants.
        let is_one = raised[0].pillars[0].collision_name == raised[1].pillars[0].collision_name;
        assert_eq!(is_one, tracks != "r-twice");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(drives > 0);
}

/// A copy of the game with a lifted straight: its name, whose straight, the heights for the lifting rule by x, then by z, in centimetres, and the ground of each field.
struct Lifted {
    copy: &'static str,
    environment: Environment,
    cm: [[i16; 9]; 9],
    fields: Option<[[Option<Ground>; 8]; 8]>,
}

fn lifted_straights() -> [Lifted; 11] {
    use Environment::{Desert, Rally, Stadium};
    const ROUND: [i32; 9] = [0, 146, 500, 854, 1000, 854, 500, 146, 0];
    const BANK: [i32; 9] = [0, 4, 12, 21, 25, 21, 12, 4, 0];
    let hill = |cm: i32| std::array::from_fn(|i| [(ROUND[i] * cm / 1000) as i16; 9]);
    // One side up, and a pulled point on the other: every field is folded.
    let both = |i: usize, j: usize| {
        let far = i.abs_diff(3).max(j.abs_diff(2));
        let pulled = [90, 45, 10].get(far).filter(|_| !i.is_multiple_of(8));
        (BANK[i] * j as i32 + pulled.unwrap_or(&0)) as i16
    };
    let both = std::array::from_fn(|i| std::array::from_fn(|j| both(i, j)));
    let of = |copy, environment, cm| Lifted {
        copy,
        environment,
        cm,
        fields: None,
    };
    // The engine off by one half of the road, then grass, gravel, sand, grass on every other field, and a boost, which lets it run again.
    let grounds = [
        [None; 8],
        std::array::from_fn(|j| (j < 4).then_some(Ground::EngineOff)),
        [Some(Ground::Grass); 8],
        [Some(Ground::Gravel); 8],
        [Some(Ground::Sand); 8],
        std::array::from_fn(|j| (j % 2 == 1).then_some(Ground::Grass)),
        [Some(Ground::Boost); 8],
        [None; 8],
    ];
    // Nothing but gravel and sand, and level: the car drives over it for long.
    let gravel = |copy, environment| Lifted {
        fields: Some(std::array::from_fn(|i| {
            [Some(if i < 5 { Ground::Gravel } else { Ground::Sand }); 8]
        })),
        ..of(copy, environment, hill(0))
    };
    let with_grounds = |copy, environment| Lifted {
        fields: Some(grounds),
        ..of(copy, environment, hill(100))
    };
    [
        of("l1-hill-1m", Stadium, hill(100)),
        of("l2-hill-3m", Stadium, hill(300)),
        of("l3-bank-and-bump", Stadium, both),
        of("l4-desert-2m", Desert, hill(200)),
        of("l5-rally-2m", Rally, hill(200)),
        with_grounds("l6-grounds-stadium", Stadium),
        with_grounds("l7-grounds-desert", Desert),
        with_grounds("l8-grounds-rally", Rally),
        gravel("m1-gravel-stadium", Stadium),
        gravel("m2-gravel-desert", Desert),
        gravel("m3-gravel-rally", Rally),
    ]
}

/// **The whole way of the block editor:** heights, the lifting rule on the game's own straight, [`Shape::build`], and the file in a copy of the game, byte for byte. The real
/// game has driven on it, and the simulation does the same on the block laid over the track.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_OWN_BLOCK_TRACES"]
fn lifted_blocks_agree_with_the_real_game() {
    let folder = std::env::var("TMDS_OWN_BLOCK_TRACES").expect("TMDS_OWN_BLOCK_TRACES");
    let folder = std::path::Path::new(&folder).join("lifted");
    let list = include_str!("lifted_block_traces.txt").lines();
    let list: Vec<&str> = list.filter(|l| !l.starts_with('#')).collect();
    let (mut drives, mut steps, mut numbers) = (0, 0, 0);
    let mut counts = Counts::default();
    let mut wrong = Vec::new();
    let mut dressed: Vec<(String, Vec<Arc<OwnBlock>>)> = Vec::new();
    for Lifted {
        copy,
        environment,
        cm,
        fields,
    } in lifted_straights()
    {
        // The whole way, as for heights that somebody has passed on.
        let read = |path: &str| match vfs().read_path(path) {
            Ok(b) => Ok(b.into_owned()),
            Err(e) => Err(e.to_string()),
        };
        let catalog = &tracks().catalog;
        let change = Change {
            lift_rule: 1,
            cm: cm.as_flattened(),
            grounds: fields.as_ref().map(|f| (1, f.as_flattened())),
            holes: None,
        };
        let made = change_block(&change, catalog, environment, 2, &read).unwrap();
        let shape = made.ground.unwrap();
        let straight = &catalog.env(environment).pieces[&2];
        let model = straight.ground_model(environment).unwrap();
        let env = environment.short_name().to_ascii_lowercase();
        let file = format!("{env}-{}.hzc", model.rsplit('/').next().unwrap());
        let driven_on = folder.join("shapes").join(copy).join(file);
        let driven_on = std::fs::read(driven_on).unwrap();
        assert!(
            shape.bytes() == driven_on,
            "{copy}: the rule makes another file now"
        );
        let block = Arc::new(OwnBlock {
            environment,
            stands_for: 2,
            ground: Part {
                shape: Some(shape),
                ..Part::default()
            },
            raised: Part::default(),
        });
        dressed.push((copy.to_owned(), vec![block]));
    }
    // Several blocks at once on a track made for them, out of nothing but their recipes: a dip one level up, two of them side by side, a block of two cells, a steep end that is
    // shut, an outer wall, and an end 8 m up with a road joined to it; and then holes in place of the dips.
    for copy in ["n1-six-cases", "n2-holes"] {
        let shapes = folder.join("shapes").join(copy);
        let read = |path: &str| match vfs().read_path(path) {
            Ok(b) => Ok(b.into_owned()),
            Err(e) => Err(e.to_string()),
        };
        let catalog = &tracks().catalog;
        let mut blocks = Vec::new();
        for id in [0x02, 0x06, 0x5b, 0x08, 0x1f] {
            let recipe = std::fs::read(shapes.join(format!("{id:02x}-recipe.json"))).unwrap();
            let recipe = Recipe::read(&recipe).unwrap();
            let Base::Game(name) = recipe.base else {
                panic!("a block of the game");
            };
            assert_eq!(name.id, id);
            // What is in the recipe is compared there, and here with what was put into the copy.
            let made = recipe.make(catalog, &read).unwrap();
            let piece = &catalog.env(name.environment).pieces[&id];
            let all = [&made.ground, &made.raised].into_iter();
            for (shape, form) in all.zip(forms(name.environment, piece)) {
                let (Some(shape), Some(form)) = (shape, form) else {
                    continue;
                };
                let file = format!("{}.hzc", form.model.rsplit('/').next().unwrap());
                assert!(shape.bytes() == std::fs::read(shapes.join(file)).unwrap());
            }
            let part = |shape| Part {
                shape,
                ..Part::default()
            };
            blocks.push(Arc::new(OwnBlock {
                environment: name.environment,
                stands_for: id,
                ground: part(made.ground),
                raised: part(made.raised),
            }));
        }
        dressed.push((copy.to_owned(), blocks));
    }
    for (copy, blocks) in dressed {
        for line in list.iter().filter(|l| l.starts_with(&copy)) {
            let [_, drive, promised, until, sha1] = line.split(' ').collect::<Vec<_>>()[..] else {
                panic!("lifted_block_traces.txt: {line:?}");
            };
            let name = format!("{copy}-{drive}");
            let path = folder.join("traces").join(format!("{name}.jsonl"));
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(sha1_smol::Sha1::from(&text).digest().to_string(), sha1);
            let a = match compare_wearing(&text, &blocks, until == "replay", &|t| t) {
                Ok(a) if a.outcome.steps.to_string() == promised => a,
                Ok(a) => {
                    wrong.push(format!("{name}: {} steps, not {promised}", a.outcome.steps));
                    continue;
                }
                Err(e) => {
                    wrong.push(format!("{name}: {e}"));
                    continue;
                }
            };
            // On the game's own straight it is another drive.
            assert!(compare(&text).is_err(), "{name}");
            drives += 1;
            steps += a.outcome.steps;
            numbers += a.outcome.steps * a.numbers;
            for (k, v) in &a.counts.0 {
                *counts.0.entry(k.clone()).or_default() += v;
            }
        }
    }
    counts.print(&format!(
        "{drives} drives over lifted straights: {steps} steps, {numbers} numbers"
    ));
    assert!(wrong.is_empty(), "{wrong:#?}");
    // They were on each ground.
    for what in [
        "steps on a boost",
        "steps under a speed trap",
        "steps with most wheels on grass",
        "steps with most wheels on gravel",
        "steps with most wheels on sand",
    ] {
        assert!(counts.0.get(what).is_some_and(|n| *n > 50), "{what}");
    }
    assert_eq!(drives, list.len());
}

/// A trace as the tool would write it, made from the simulation itself: it checks this reader, not the simulation. What the tool
/// sees at its stop is `AtStop`, which `sim_vs_game.rs` holds against the game's own code at that place.
/// `change`: one unit more in this number of this step, by its place in the list of all.
fn made_up_trace(
    course: &Course,
    count: i32,
    steps: usize,
    change: Option<(usize, usize)>,
) -> String {
    let pieces: Vec<String> = course
        .track
        .placement
        .pieces
        .iter()
        .map(|p| {
            let [x, y, z] = p.grid_pos;
            format!(
                "{{\"id\":{},\"cell\":[{x},{y},{z}],\"rotation\":{}}}",
                p.id, p.rotation
            )
        })
        .collect();
    let mut out = format!(
        "{{\"format\":\"tmds-emulator-trace\",\"version\":1,\"inputs\":\"\",\"pieces\":[{}],\"steps\":{steps}}}\n",
        pieces.join(",")
    );
    let hex = |b: &[u8]| -> String { b.iter().map(|b| format!("{b:02x}")).collect() };
    let mut driver = Driver::new(3, medal_line(course));
    let mut s = before_the_trace(course, count).unwrap();
    let (mut outcome, mut cars) = (Outcome::default(), sha1_smol::Sha1::new());
    for i in 0..steps {
        let previous = s.buttons_before;
        let keys = Buttons::from_pad(driver.next(&s), previous);
        let (stop, watch) = drive_step(course, &mut s, keys, 1, &mut outcome, &mut cars).unwrap();
        let mut numbers: Vec<(At, i32)> =
            numbers_of(course, &stop.car.unwrap(), &watch, count + i as i32)
                .into_iter()
                .map(|(_, at, v)| (at, v))
                .collect();
        if let Some((at, which)) = change
            && at == i
        {
            numbers[which].1 += 1;
        }
        let m = Memory::from(numbers);
        let r = stop
            .race
            .map(|v| if v < 0 { "null".into() } else { v.to_string() });
        let wheels: Vec<String> = m.wheels.iter().map(|w| format!("\"{}\"", hex(w))).collect();
        out.push_str(&format!(
            "{{\"step\":{i},\"frames\":1,\"keys\":{},\"keys_previous\":{},\"pad\":{:?},\"started\":{},\"finish_time\":{},\
             \"clock\":{},\"clock_running\":{},\"near_pieces\":[{}],\"current_piece\":{},\"car\":\"{}\",\"gearbox\":\"{}\",\
             \"wheels\":[{}]}}\n",
            keys.0,
            previous.0,
            pad(keys),
            r[0],
            r[1],
            r[2],
            r[3],
            r[4..9].join(","),
            r[9],
            hex(&m.car),
            hex(&m.gearbox),
            wheels.join(",")
        ));
    }
    out
}

/// Every number of the car's memory that is compared, with its name.
fn numbers_of(course: &Course, car: &CarState, w: &Watch, count: i32) -> Vec<(String, At, i32)> {
    let state = car_names().into_iter().zip(places()).zip(car_row(car));
    let model = &course.world.car;
    state
        .map(|((name, at), v)| (name, at, v))
        .chain(
            witnesses(car, w, model, count)
                .into_iter()
                .chain(constants(model))
                .map(|(name, at, v)| (name.to_string(), at, v)),
        )
        .collect()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_reader_of_traces_works() {
    let source = tmds_core::tracks::TrackSource::parse("sta/easy/0").unwrap();
    let course = Course::new(&source, 0);
    let good = compare(&made_up_trace(&course, 34, 700, None)).unwrap();
    assert_eq!((good.track, good.outcome.steps), (course.name.clone(), 700));
    // A trace that is cut short is not a trace.
    let whole = made_up_trace(&course, 34, 60, None);
    let cut: Vec<&str> = whole.lines().take(40).collect();
    let e = compare(&cut.join("\n")).err().unwrap();
    assert!(e.contains("cut short: 39 of 60"), "{e}");
    let gap: Vec<&str> = whole
        .lines()
        .enumerate()
        .filter(|(i, _)| *i != 30)
        .map(|l| l.1)
        .collect();
    let gap = gap.join("\n").replace("\"steps\":60", "\"steps\":59");
    let e = compare(&gap).err().unwrap();
    assert!(e.contains("step 29 is missing"), "{e}");
    // One unit in one number of one step is found, whichever it is.
    let s = before_the_trace(&course, 34).unwrap();
    let names: Vec<String> = numbers_of(&course, &s.car, &Watch::default(), 34)
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    for (which, name) in names.iter().enumerate() {
        // While the car does not turn in the air, these mean nothing.
        let of_the_air = ["air left", "air right", "air step", "air start"];
        if of_the_air.iter().any(|n| name.starts_with(n)) {
            continue;
        }
        let at = 5 + which % 40;
        let e = compare(&made_up_trace(&course, 34, 50, Some((at, which)))).err();
        let e = e.unwrap_or_else(|| panic!("{name}: not found"));
        assert!(e.contains(&format!("step {at}: ")), "{name}: {e}");
    }
    eprintln!("{} numbers of the car's memory in each step", names.len());
}
