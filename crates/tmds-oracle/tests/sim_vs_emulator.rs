//! The second witness for M10: `tmds-sim` against traces of the real game in an emulator (`docs/oracle.md`, "M10", "Traces from an
//! emulator"). It needs no decompilation, only `TMDS_ROM` and, for the traces, `TMDS_EMULATOR_TRACES`: a folder of `*.jsonl` files
//! in the format `tmds-emulator-trace`, version 1. Traces hold game data and stay out of the repository.
//!
//! Ignored by default; fails (never passes) without its variables or with an empty folder.

mod common;
#[path = "common/sim.rs"]
mod sim;

use sim::*;
use tmds_sim::{Buttons, NO_PIECE, State, step};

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
    fn get(&self, name: &str) -> &Json {
        match self {
            Json::Object(o) => o.iter().find(|(n, _)| n == name).map(|(_, v)| v),
            _ => None,
        }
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
        places()
            .into_iter()
            .map(|p| match p {
                At::Car(o) => word(&self.car, o),
                At::CarByte(o) => self.car[o].into(),
                At::Gearbox(o) => word(&self.gearbox, o),
                At::Wheel(w, o) => word(&self.wheels[w], o),
                At::WheelByte(w, o) => self.wheels[w][o].into(),
            })
            .collect()
    }
    /// The bytes the game would have for this row, 0 where the simulation has nothing.
    fn from_row(row: &[i32], frame_count: i32) -> Self {
        let mut m = Self {
            car: vec![0; 0x3FC],
            gearbox: vec![0; 0x78],
            wheels: vec![vec![0; 0x48]; 4],
        };
        let mut put = |p: At, v: i32| {
            let (b, o) = match p {
                At::CarByte(o) => return m.car[o] = v as u8,
                At::WheelByte(w, o) => return m.wheels[w][o] = v as u8,
                At::Car(o) => (&mut m.car, o),
                At::Gearbox(o) => (&mut m.gearbox, o),
                At::Wheel(w, o) => (&mut m.wheels[w], o),
            };
            b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        };
        for (p, &v) in places().into_iter().zip(row) {
            put(p, v);
        }
        put(At::Car(FRAME_COUNT), frame_count);
        m
    }
}

// ---- the comparison ----

/// How many steps agree, and what happened in them.
fn compare(text: &str) -> Result<(String, usize, Counts), String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = Reader::read(lines.next().ok_or("an empty trace")?)?;
    if header.get("format").text() != "tmds-emulator-trace" || header.get("version").number() != 1 {
        return Err("not a trace of version 1".into());
    }
    let steps: Vec<Json> = lines.map(Reader::read).collect::<Result<_, _>>()?;
    // The track with these pieces, with one balloon mesh or the other: the trace does not say which.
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
        let mut counts = Counts::default();
        match compare_on(course, &steps, &mut counts) {
            Ok(n) => return Ok((course.name.clone(), n, counts)),
            Err(e) => best = Err(format!("{}: {e}", course.name)),
        }
    }
    best
}

fn compare_on(course: &Course, steps: &[Json], counts: &mut Counts) -> Result<usize, String> {
    let first = steps.first().ok_or("no step")?;
    let count = |s: &Json| word(&s.get("car").bytes(), FRAME_COUNT);
    // The trace begins somewhere in the countdown. The car counts its 16 settling steps and one for each update.
    let before = count(first) - 17;
    if first.get("started").number() != 0 || !(0..200).contains(&before) {
        return Err("the trace does not begin in the countdown".into());
    }
    let earlier = Buttons(first.get("keys_previous").number() as u16);
    let mut s = course.world.start(earlier);
    for i in 0..before {
        let held = if i + 1 == before {
            earlier
        } else {
            Buttons::NONE
        };
        step(&course.world, &mut s, held, &mut ()).map_err(|e| e.to_string())?;
    }
    for (i, t) in steps.iter().enumerate() {
        let trouble = |what: String| Err(format!("step {i}: {what}"));
        if s.race.finish_time != 0 && t.get("finish_time").number() == 0 {
            // The replay after the finish.
            return Ok(i);
        }
        if t.get("clock").number() != i64::from(s.race.clock) {
            return trouble(format!(
                "clock: sim {} game {:?}",
                s.race.clock,
                t.get("clock")
            ));
        }
        let keys = Buttons(t.get("keys").number() as u16);
        let near = s.near;
        let put_back = {
            let mut watch = PutBack(false);
            step(&course.world, &mut s, keys, &mut watch).map_err(|e| format!("step {i}: {e}"))?;
            watch.0
        };
        let m = Memory::of(t);
        if let Err(e) = same_car(&s.car, &m.row()) {
            return trouble(e);
        }
        // What this step could hit. A step that puts the car back has other pieces than the update began with.
        let slots = near
            .slots
            .map(|p| if p == NO_PIECE { -1 } else { i64::from(p) });
        let game: Vec<i64> = t
            .get("near_pieces")
            .list()
            .iter()
            .map(|p| if *p == Json::Null { -1 } else { p.number() })
            .collect();
        if !put_back && slots[..] != game[..] {
            return trouble(format!("near pieces: sim {slots:?} game {game:?}"));
        }
        if put_back {
            counts.add("put back");
        }
        if t.get("frames").number() != 1 {
            counts.add("steps for more than one picture");
        }
        if s.car.air_turn.active {
            counts.add("steps with air control");
        }
        if s.race.finish_time != 0 {
            counts.add("steps after the finish");
        }
        if s.race.over {
            return Ok(i + 1);
        }
    }
    Ok(steps.len())
}

struct PutBack(bool);

impl tmds_sim::Trace for PutBack {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &tmds_sim::Detail<'_>) {
        self.0 |= matches!(d, tmds_sim::Detail::PutBack { .. });
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn emulator_traces_agree() {
    let folder = std::env::var("TMDS_EMULATOR_TRACES")
        .expect("TMDS_EMULATOR_TRACES must name a folder of traces");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap_or_else(|e| panic!("{folder}: {e}"))
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no *.jsonl in {folder}");
    let mut wrong = 0;
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        match compare(&text) {
            Ok((track, steps, counts)) => {
                counts.print(&format!("{}: {track}: {steps} steps the same", f.display()));
            }
            Err(e) => {
                wrong += 1;
                eprintln!("{}: {e}", f.display());
            }
        }
    }
    assert_eq!(wrong, 0, "traces that differ");
}

/// A trace as the tool would write it, made from the simulation itself: it checks this reader, not the simulation.
fn made_up_trace(
    course: &Course,
    skip: i32,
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
        "{{\"format\":\"tmds-emulator-trace\",\"version\":1,\"found\":{{}},\"pieces\":[{}],\"steps\":{steps}}}\n",
        pieces.join(",")
    );
    let hex = |b: &[u8]| -> String { b.iter().map(|b| format!("{b:02x}")).collect() };
    let mut driver = Driver::new(3, medal_line(course));
    let mut s: State = course.world.start(Buttons::NONE);
    let mut frame_count = 16;
    for _ in 0..skip {
        step(&course.world, &mut s, Buttons::NONE, &mut ()).unwrap();
        frame_count += 1;
    }
    for i in 0..steps {
        let previous = s.buttons_before;
        let keys = Buttons::from_pad(driver.next(&s), previous);
        let (clock, near) = (s.race.clock, s.near.slots);
        step(&course.world, &mut s, keys, &mut ()).unwrap();
        frame_count += 1;
        let mut row = car_row(&s.car);
        if let Some((at, field)) = change
            && at == i
        {
            row[field] += 1;
        }
        let m = Memory::from_row(&row, frame_count);
        let near: Vec<String> = near
            .iter()
            .map(|&p| {
                if p == NO_PIECE {
                    "null".into()
                } else {
                    p.to_string()
                }
            })
            .collect();
        let wheels: Vec<String> = m.wheels.iter().map(|w| format!("\"{}\"", hex(w))).collect();
        out.push_str(&format!(
            "{{\"step\":{i},\"frames\":1,\"keys\":{},\"keys_previous\":{},\"started\":{},\"finish_time\":{},\"clock\":{clock},\
             \"near_pieces\":[{}],\"car\":\"{}\",\"gearbox\":\"{}\",\"wheels\":[{}]}}\n",
            keys.0,
            previous.0,
            i32::from(s.race.started),
            s.race.finish_time,
            near.join(","),
            hex(&m.car),
            hex(&m.gearbox),
            wheels.join(",")
        ));
    }
    out
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_reader_of_traces_works() {
    let source = tmds_core::tracks::TrackSource::parse("sta/easy/0").unwrap();
    let course = Course::new(&source, 0);
    let good = made_up_trace(&course, 18, 700, None);
    let (name, steps, _) = compare(&good).unwrap();
    assert_eq!((name, steps), (course.name.clone(), 700));
    // One unit in one number of one step is found, whichever it is.
    let names = car_names();
    for (field, name) in names.iter().enumerate() {
        let at = 300 + field;
        let e = compare(&made_up_trace(&course, 20, 420, Some((at, field)))).err();
        // While the car does not turn in the air, these mean nothing.
        if [
            "air left",
            "air right",
            "air start_velocity.x",
            "air start_velocity.y",
            "air start_velocity.z",
        ]
        .contains(&name.as_str())
        {
            continue;
        }
        let e = e.unwrap_or_else(|| panic!("{}: not found", name));
        assert!(e.contains(&format!("step {at}: {}", name)), "{}: {e}", name);
    }
}
