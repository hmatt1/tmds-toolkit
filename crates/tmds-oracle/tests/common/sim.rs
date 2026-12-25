//! What the M10 tests share (`tests/sim_vs_game.rs`, `tests/sim_vs_emulator.rs`): both sides of a race on the ROM's tracks, a state of
//! `tmds-sim` as the rows of numbers the game's glue gives, and the comparison of the two.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use tmds_core::cars::{self, CarLibrary};
use tmds_core::ghosts::{CarSample, RecordWriter};
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, Track, TrackKind, TrackLibrary, TrackSource, TriggerKind};
use tmds_core::vfs::Vfs;
use tmds_oracle::cars::CarFiles;
use tmds_oracle::game_code_built;
use tmds_oracle::sim::{GameEnd, GamePiece, GameRaceTrack, GameRules, GameTrigger, SimGame};
use tmds_sim::trace::{Detail, Stage};
use tmds_sim::{
    AirTurn, Buttons, CarModel, CarState, Frame, NO_PIECE, NearPieces, Rules, Shape, State, Stop,
    Trace, TrackMap, Wheel, World, model_height, step_frames,
};

use crate::common::rom_bytes;

// ---- inputs ----

pub fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    ROM.get_or_init(|| {
        Rom::open(BYTES.get_or_init(rom_bytes)).unwrap_or_else(|e| panic!("ROM: {e}"))
    })
}

pub fn vfs() -> &'static Vfs<'static> {
    static V: OnceLock<Vfs<'static>> = OnceLock::new();
    V.get_or_init(|| Vfs::from_rom(rom()).unwrap_or_else(|e| panic!("VFS: {e}")))
}

pub fn read(path: &str) -> Vec<u8> {
    vfs()
        .read_path(path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .into_owned()
}

pub fn tracks() -> &'static TrackLibrary {
    static L: OnceLock<TrackLibrary> = OnceLock::new();
    L.get_or_init(|| TrackLibrary::from_rom(rom(), vfs()).unwrap_or_else(|e| panic!("{e}")))
}

pub fn car_library() -> &'static CarLibrary {
    static L: OnceLock<CarLibrary> = OnceLock::new();
    L.get_or_init(|| CarLibrary::from_vfs(vfs()).unwrap_or_else(|e| panic!("{e}")))
}

fn car_files() -> &'static CarFiles {
    static F: OnceLock<CarFiles> = OnceLock::new();
    F.get_or_init(|| {
        let arm9 = rom().arm9().expect("ARM9");
        let sine = &arm9[0xD_438C..0xD_438C + tmds_oracle::tracks::SIN_COS_TABLE_BYTES];
        CarFiles::new(
            &read(cars::VEHICLES_PATH),
            &read(cars::SKIN_SHOP_PATH),
            sine,
        )
        .unwrap_or_else(|e| panic!("the ROM's chunks: {e}"))
    })
}

pub fn car_model(e: Environment) -> Arc<CarModel> {
    static M: OnceLock<[Arc<CarModel>; 3]> = OnceLock::new();
    M.get_or_init(|| {
        Environment::ALL.map(|e| {
            Arc::new(CarModel::load(vfs(), car_library(), e).unwrap_or_else(|e| panic!("{e}")))
        })
    })[e.index()]
    .clone()
}

/// The game's side, with every collision file of the ROM.
pub fn open_game() -> SimGame<'static> {
    let meshes = vfs()
        .files()
        .map(|n| (vfs().index().path(n), n))
        .filter(|(p, _)| p.to_ascii_lowercase().ends_with(".hzc"))
        .map(|(p, n)| {
            let bytes = vfs().read(n).unwrap_or_else(|e| panic!("{p}: {e}"));
            (p, bytes.into_owned())
        })
        .collect();
    open_with(meshes)
}

/// The game's side with these collision files only, by their paths.
pub fn open_with(meshes: Vec<(String, Vec<u8>)>) -> SimGame<'static> {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
    SimGame::open(car_files(), meshes).unwrap_or_else(|e| panic!("session: {e}"))
}

/// The simulation's rules for one of the game's race states.
pub fn rules(r: GameRules) -> Rules {
    match r {
        GameRules::Race | GameRules::Quick | GameRules::Platform => Rules::Race,
        GameRules::Puzzle => Rules::Puzzle,
        GameRules::TestDrive => Rules::TestDrive,
    }
}

/// A track for both sides.
pub struct Course {
    pub name: String,
    pub track: Track,
    pub world: World,
    pub game: GameRaceTrack,
}

fn rows(m: tmds_core::tracks::Mtx43) -> [[i32; 3]; 4] {
    m.m
}

impl Course {
    pub fn new(source: &TrackSource, balloon_variant: u8) -> Self {
        let name = format!("{} (balloon {balloon_variant})", source.name());
        let track = tracks()
            .load(vfs(), source, PlaceOptions { balloon_variant })
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        Self::of(track, name)
    }

    /// Of a track that is placed already: a built-in one or your own.
    pub fn of(track: Track, name: String) -> Self {
        let map = TrackMap::load(vfs(), tracks(), &track).unwrap_or_else(|e| panic!("{name}: {e}"));
        Self::made(track, name, map)
    }

    /// Of a placed track and its map, wherever the shapes in that are from.
    pub fn made(track: Track, name: String, map: TrackMap) -> Self {
        let p = &track.placement;
        let environment = p.environment;
        let catalog = tracks().catalog.env(environment);
        let game = GameRaceTrack {
            rules: match track.source.kind {
                TrackKind::Platform => GameRules::Platform,
                TrackKind::Puzzle => GameRules::Puzzle,
                _ => GameRules::Race,
            },
            is_own: track.source.as_custom().is_some(),
            environment: environment.index(),
            laps: track.table.lap_count,
            checkpoint_count: p.checkpoint_count,
            model_height: model_height(vfs(), environment).unwrap(),
            pieces: p
                .pieces
                .iter()
                .map(|p| {
                    let info = &catalog.pieces[&p.id];
                    GamePiece {
                        id: p.id,
                        cell: p.grid_pos.map(i32::from),
                        position: p.position,
                        rotation: p.rotation,
                        raised: p.raised,
                        checkpoint_number: p.checkpoint_number,
                        matrix: rows(p.matrix),
                        collision_name: p.collision_name.clone().expect("a collision name"),
                        offsets_and_direction: [
                            info.ground_offset,
                            info.raised_offset,
                            info.direction,
                        ],
                        pillars: p
                            .pillars
                            .iter()
                            .map(|l| (l.id, rows(l.matrix), l.collision_name.clone().unwrap()))
                            .collect(),
                    }
                })
                .collect(),
            grid: p.grid.cells.clone(),
            triggers: p
                .triggers
                .iter()
                .map(|t| GameTrigger {
                    checkpoint: matches!(t.kind, TriggerKind::Checkpoint { .. }),
                    piece: t.piece,
                    matrix: rows(t.matrix),
                })
                .collect(),
            from: None,
        };
        Self {
            name,
            world: World::new(Arc::new(map), car_model(environment)).with_rules(rules(game.rules)),
            track,
            game,
        }
    }

    /// The same track with other rules, on both sides.
    pub fn with_rules(mut self, r: GameRules) -> Self {
        self.game.rules = r;
        self.world = self.world.with_rules(rules(r));
        self.name = format!("{}, {r:?}", self.name);
        self
    }

    /// A test drive that begins in the middle of the track, on both sides.
    pub fn beginning_at(mut self, cell: [u8; 3], turn: u8) -> Self {
        self = self.with_rules(GameRules::TestDrive);
        self.game.from = Some((cell, turn));
        self.world = self.world.from_here(tmds_sim::Place { cell, turn });
        self
    }

    pub fn environment(&self) -> Environment {
        self.track.placement.environment
    }
}

/// The 8 Rally tracks on which `balloonF` has another collision shape.
pub const BALLOON_TRACKS: [&str; 8] = [
    "ral/easy/3",
    "ral/medium/0",
    "ral/medium/2",
    "ral/medium/3",
    "ral/hard/2",
    "ral/hard/4",
    "ral/extreme/2",
    "ral/bonus/1",
];

/// The 90 races; of the 8 Rally tracks with another balloon mesh both variants.
pub fn races() -> Vec<Course> {
    courses(|s| s.kind == TrackKind::Race)
}

pub fn courses(wanted: impl Fn(&TrackSource) -> bool) -> Vec<Course> {
    let mut out = Vec::new();
    for s in TrackSource::with_track_table() {
        if !wanted(&s) {
            continue;
        }
        out.push(Course::new(&s, 0));
        if BALLOON_TRACKS.contains(&s.name().as_str()) {
            out.push(Course::new(&s, 1));
        }
    }
    out
}

// ---- random numbers ----

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        // xorshift64*.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 16) % n
    }
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        (i64::from(lo) + self.below((i64::from(hi) - i64::from(lo) + 1) as u64) as i64) as i32
    }
    pub fn chance(&mut self, one_in: u64) -> bool {
        self.below(one_in) == 0
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
    /// A vector with components up to `most`, often much smaller.
    pub fn vector(&mut self, most: i32) -> [i32; 3] {
        let most = most >> self.below(6);
        std::array::from_fn(|_| self.range(-most, most))
    }
}

// ---- a car as the game's row of numbers ----

/// The names of `carFields` in `cpp/sim_race.cpp`, in its order.
pub fn car_names() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let three = |v: &mut Vec<String>, n: &str| {
        for c in ["x", "y", "z"] {
            v.push(format!("{n}.{c}"));
        }
    };
    for n in [
        "left", "up", "forward", "position", "velocity", "spin", "push",
    ] {
        three(&mut v, n);
    }
    v.extend(["speed", "row_to_repair", "on_ground"].map(String::from));
    for w in 0..4 {
        v.push(format!("wheel {w} touches"));
        three(&mut v, &format!("wheel {w} ground"));
        v.push(format!("wheel {w} compression"));
        v.push(format!("wheel {w} surface"));
    }
    three(&mut v, "ground_direction");
    v.extend(
        [
            "steps_on_ground",
            "steps_in_air",
            "upside_down",
            "floor_under_roof",
            "resting_on_roof",
            "steps_on_half_loop",
            "accelerator",
            "brake",
            "wanted_steering",
            "steering",
            "slowed_steering",
            "steering_spring_speed",
            "drive",
            "lost_grip",
            "slide_energy",
            "pull_factor",
            "on_trap",
            "kept_drive",
            "gear",
            "shift_pause",
            "direction_hold_time",
            "air active",
            "air left",
            "air right",
            "air step",
        ]
        .map(String::from),
    );
    three(&mut v, "air start_velocity");
    v.push("lean".into());
    v
}

/// Places in the row that mean nothing while the car does not turn in the air: left, right and start velocity (physics.md 4.3).
const AIR_ACTIVE: usize = 72;
const ONLY_IN_AIR: [usize; 5] = [73, 74, 76, 77, 78];

pub fn car_row(c: &CarState) -> Vec<i32> {
    let mut v = Vec::with_capacity(80);
    let b = &c.body;
    for r in [
        b.left, b.up, b.forward, b.position, c.velocity, c.spin, c.push,
    ] {
        v.extend(r);
    }
    v.extend([c.speed, c.row_to_repair.into(), c.on_ground.into()]);
    for w in &c.wheels {
        v.push(w.touches.into());
        v.extend(w.ground);
        v.extend([w.compression, w.surface]);
    }
    v.extend(c.ground_direction);
    v.extend([
        c.steps_on_ground,
        c.steps_in_air,
        c.upside_down.into(),
        c.floor_under_roof,
        c.resting_on_roof.into(),
        c.steps_on_half_loop,
        c.accelerator,
        c.brake,
        c.wanted_steering,
        c.steering,
        c.slowed_steering,
        c.steering_spring_speed,
        c.drive,
        c.lost_grip,
        c.slide_energy,
        c.pull_factor,
        c.on_trap.into(),
        c.kept_drive,
        c.gear,
        c.shift_pause,
        c.direction_hold_time,
        c.air_turn.active.into(),
        c.air_turn.left.into(),
        c.air_turn.right.into(),
        c.air_turn.step,
    ]);
    v.extend(c.air_turn.start_velocity);
    v.push(c.lean);
    v
}

/// The first number that differs, with its name.
pub fn first_difference(names: &[String], sim: &[i32], game: &[i32]) -> Option<String> {
    assert_eq!((names.len(), sim.len()), (game.len(), game.len()), "sizes");
    (0..sim.len())
        .find(|&i| sim[i] != game[i])
        .map(|i| format!("{}: sim {} game {}", names[i], sim[i], game[i]))
}

/// A row without what means nothing, for a hash.
pub fn same_in_every_game(mut row: Vec<i32>) -> Vec<i32> {
    if row[AIR_ACTIVE] == 0 {
        for i in ONLY_IN_AIR {
            row[i] = 0;
        }
    }
    row
}

pub fn same_car(car: &CarState, game: &[i32]) -> Result<(), String> {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    let names = NAMES.get_or_init(car_names);
    assert_eq!(names[AIR_ACTIVE], "air active");
    let mut row = car_row(car);
    if row[AIR_ACTIVE] == 0 && game[AIR_ACTIVE] == 0 {
        for i in ONLY_IN_AIR {
            row[i] = game[i];
        }
    }
    first_difference(names, &row, game).map_or(Ok(()), Err)
}

// ---- the near pieces ----

fn piece_number(p: u8) -> i32 {
    if p == NO_PIECE { -1 } else { p.into() }
}

fn body_address(map: &TrackMap, body: u16) -> (i32, i32) {
    let b = &map.bodies[usize::from(body)];
    (b.piece.into(), b.pillar.map_or(-1, i32::from))
}

pub fn set_game_near(g: &mut SimGame<'_>, map: &TrackMap, near: &NearPieces) {
    let mut slots = [0; 6];
    for (o, p) in slots
        .iter_mut()
        .zip(near.slots.iter().chain([&near.current]))
    {
        *o = piece_number(*p);
    }
    let shapes: Vec<[i32; 4]> = near
        .shapes()
        .iter()
        .map(|s| {
            let ((a, b), (c, d)) = (body_address(map, s.body), body_address(map, s.placed_as));
            [a, b, c, d]
        })
        .collect();
    g.set_near(&slots, &shapes).unwrap();
}

pub fn same_near(map: &TrackMap, near: &NearPieces, g: &mut SimGame<'_>) -> Result<(), String> {
    let game = g.near().unwrap();
    let slots: Vec<i32> = near
        .slots
        .iter()
        .chain([&near.current])
        .map(|&p| piece_number(p))
        .collect();
    if slots != game.slots {
        return Err(format!("near slots: sim {slots:?} game {:?}", game.slots));
    }
    if near.shapes().len() != game.shapes.len() {
        return Err(format!(
            "shapes: sim {} game {}",
            near.shapes().len(),
            game.shapes.len()
        ));
    }
    for (i, (s, g)) in near.shapes().iter().zip(&game.shapes).enumerate() {
        if body_address(map, s.body) != (g.0, g.1) {
            return Err(format!("shape {i}: sim {s:?} game {:?}", (g.0, g.1)));
        }
        let undo = map.bodies[usize::from(s.placed_as)].place.undone();
        if [undo.left, undo.up, undo.forward, undo.position] != g.2 {
            return Err(format!("shape {i}: its mesh is at another place"));
        }
    }
    Ok(())
}

/// A state with these pieces near, enabled in this order.
pub fn near_of(map: &TrackMap, pieces: &[u8], current: u8) -> NearPieces {
    let mut slots = [NO_PIECE; 5];
    let mut shapes: Vec<Shape> = Vec::new();
    for (slot, &p) in slots.iter_mut().zip(pieces) {
        *slot = p;
        for body in map.pieces[usize::from(p)].bodies.clone() {
            let name = map.bodies[usize::from(body)].mesh_name;
            for s in &mut shapes {
                if map.bodies[usize::from(s.body)].mesh_name == name {
                    s.placed_as = body;
                }
            }
            shapes.push(Shape {
                body,
                placed_as: body,
            });
        }
    }
    NearPieces::from_parts(slots, current, &shapes).unwrap()
}

// ---- the race ----

const RACE_NAMES: [&str; 29] = [
    "shown left.x",
    "shown left.y",
    "shown left.z",
    "shown up.x",
    "shown up.y",
    "shown up.z",
    "shown forward.x",
    "shown forward.y",
    "shown forward.z",
    "shown position.x",
    "shown position.y",
    "shown position.z",
    "started",
    "finish_time",
    "clock",
    "counting_down",
    "clock_runs",
    "waiting_for_start",
    "checkpoints_passed",
    "laps_left",
    "skip_first_crossing",
    "finished",
    "finish_noted",
    "run_out",
    "restart_allowed",
    "respawn_piece",
    "last_checkpoint_piece",
    "respawn_count",
    "over",
];
const LAST_CHECKPOINT: usize = 26;

pub fn race_row(map: &TrackMap, s: &State) -> Vec<i32> {
    let r = &s.race;
    let f = &r.shown;
    let mut v: Vec<i32> = [f.left, f.up, f.forward, f.position].concat();
    v.extend([
        r.started.into(),
        r.finish_time,
        r.clock,
        r.counting_down.into(),
        r.clock_runs.into(),
        r.waiting_for_start.into(),
        r.checkpoints_passed as i32,
        r.laps_left,
        r.skip_first_crossing.into(),
        r.finished.into(),
        r.finish_noted.into(),
        r.run_out,
        r.restart_allowed.into(),
        r.respawn_piece.into(),
        r.last_checkpoint_piece.into(),
        r.respawn_count as i32,
        r.over.into(),
    ]);
    for t in r.triggers(map) {
        v.extend::<[i32; 3]>([t.side.into(), t.inside.into(), t.armed.into()]);
    }
    v
}

fn same_race(map: &TrackMap, s: &State, game: &[i32]) -> Result<(), String> {
    let mut row = race_row(map, s);
    if s.race.checkpoints_passed == 0 {
        // Not set before the first checkpoint, and not read.
        row[LAST_CHECKPOINT] = game[LAST_CHECKPOINT];
    }
    let mut names: Vec<String> = RACE_NAMES.map(String::from).to_vec();
    for i in 0..map.triggers.len() {
        names.extend(["side", "inside", "armed"].map(|n| format!("trigger {i} {n}")));
    }
    first_difference(&names, &row, game).map_or(Ok(()), Err)
}

/// Every number of the state against the game's.
pub fn same_state(world: &World, s: &State, g: &mut SimGame<'_>) -> Result<(), String> {
    same_car(&s.car, &g.car().unwrap().words)?;
    same_near(&world.track, &s.near, g)?;
    same_race(&world.track, s, &g.race().unwrap())?;
    let (shown, keys) = g.shown().unwrap();
    if keys[0] != s.buttons_before.0 {
        return Err(format!(
            "buttons: sim {:#x} game {:#x}",
            s.buttons_before.0, keys[0]
        ));
    }
    if (shown[0], shown[1]) != (s.car.steering, s.car.lean) {
        return Err("the steering or lean the recorder reads".into());
    }
    Ok(())
}

/// Puts the game's side into this state.
pub fn set_game(world: &World, s: &State, g: &mut SimGame<'_>) {
    let map = &world.track;
    set_game_near(g, map, &s.near);
    g.set_car(&car_row(&s.car)).unwrap();
    g.set_race(&race_row(map, s)).unwrap();
    let n = &world.car.numbers;
    let mut shown = [s.car.steering, s.car.lean, 0, 0, 0, 0];
    for (o, w) in shown[2..].iter_mut().zip(&s.car.wheels) {
        *o = w
            .compression
            .clamp(n.wheel_travel_visual_min, n.wheel_travel_visual_max);
    }
    g.set_shown(&shown, s.buttons_before.0).unwrap();
}

/// Records a ghost from the values a trace gets.
#[derive(Default)]
pub struct Recorder {
    writer: RecordWriter,
    pub bytes: Vec<u8>,
}

impl Trace for Recorder {
    fn record_begins(&mut self) {
        *self = Self::default();
    }
    fn record(&mut self, sample: &CarSample) {
        // The game stops 0x30 bytes before the end of its buffer.
        if self.bytes.len() + 0x30 < 0x1E000 {
            self.bytes
                .extend_from_slice(self.writer.write(sample, true).as_bytes());
        }
    }
}

/// The simulation at the place in an update where the emulator's trace tool stops the real game: at the beginning of
/// `LocalPlayer::update`, so after the car's step and **before** the buttons of this update are handed to the car. That car is the
/// one after [`Stage::UpdateWheels`], not the one after the whole update. Race and near pieces are those after [`Stage::StepRecording`],
/// because nothing between touches them.
#[derive(Default)]
pub struct AtStop {
    pub car: Option<CarState>,
    /// In the order of `SimGame::at_stop`, without the buttons.
    pub race: [i32; 10],
}

impl Trace for AtStop {
    fn car_stage(&mut self, stage: Stage, car: &CarState, _: &Frame) {
        // The steps in which a car settles come before; the last one stays.
        if stage == Stage::UpdateWheels {
            self.car = Some(*car);
        }
    }
    fn stage(&mut self, stage: Stage, s: &State) {
        if stage == Stage::StepRecording {
            let r = &s.race;
            self.race[..4].copy_from_slice(&[
                r.started.into(),
                r.finish_time,
                r.clock,
                r.clock_runs.into(),
            ]);
            for (o, p) in self.race[4..]
                .iter_mut()
                .zip(s.near.slots.iter().chain([&s.near.current]))
            {
                *o = piece_number(*p);
            }
        }
    }
}

impl AtStop {
    /// Against the real game's car words and race: of an emulator's trace, or of the host build at the same place.
    pub fn same(&self, car: &[i32], race: &[i32; 10]) -> Result<(), String> {
        same_car(&self.car.ok_or("no step of the car")?, car)?;
        let names = [
            "started",
            "finish_time",
            "clock",
            "clock_running",
            "near 0",
            "near 1",
            "near 2",
            "near 3",
            "near 4",
            "current",
        ]
        .map(String::from);
        first_difference(&names, &self.race, race).map_or(Ok(()), Err)
    }
}

/// One update on both sides, everything compared. `Ok(false)`: both stopped at a sixth near piece, or the race is over.
pub fn step_both(
    course: &Course,
    state: &mut State,
    raw: Buttons,
    g: &mut SimGame<'_>,
    trace: &mut impl Trace,
) -> Result<bool, String> {
    step_both_frames(course, state, raw, 1, g, trace)
}

pub fn step_both_frames(
    course: &Course,
    state: &mut State,
    raw: Buttons,
    frames: u8,
    g: &mut SimGame<'_>,
    trace: &mut impl Trace,
) -> Result<bool, String> {
    let before = state.buttons_before;
    let buttons = Buttons::from_pad(raw, before);
    let mut stop = AtStop::default();
    let sim = step_frames(
        &course.world,
        state,
        buttons,
        frames,
        &mut (&mut stop, trace),
    );
    let game = g.update(raw.0, frames.into()).map_err(|e| e.to_string())?;
    match (sim, game) {
        (Ok(events), GameEnd::Done) => {
            let horns = g.horns().unwrap();
            if horns != i32::from(events.horn) {
                return Err(format!("the horn: sim {} game {horns}", events.horn));
            }
        }
        (Err(Stop::SixthNearPiece { .. }), GameEnd::SixthPiece) => return Ok(false),
        other => return Err(format!("the ends differ: {other:?}")),
    }
    same_state(&course.world, state, g)?;
    let (car, [a, b, c, d, now, previous, near @ ..]) = g.at_stop().unwrap();
    let mut race = [a, b, c, d, 0, 0, 0, 0, 0, 0];
    race[4..].copy_from_slice(&near);
    stop.same(&car.words, &race)
        .map_err(|e| format!("where LocalPlayer::update begins: {e}"))?;
    if (now, previous) != (buttons.0.into(), before.0.into()) {
        return Err(format!("the buttons at the stop: {now:#x} {previous:#x}"));
    }
    Ok(!state.race.over)
}

// ---- drivers ----

/// Holds buttons for random times; with a line to follow, mostly along it.
pub struct Driver {
    pub rng: Rng,
    held: Buttons,
    left: u32,
    wild: bool,
    line: Vec<[i32; 3]>,
    at: usize,
    slow: u32,
    /// One in this many stretches is driven with random buttons.
    pub wild_one_in: u64,
    /// How often X and Y are pressed: one in this many updates, 0 never.
    pub respawn_one_in: u64,
    pub restart_one_in: u64,
}

impl Driver {
    pub fn new(seed: u64, line: Vec<[i32; 3]>) -> Self {
        Self {
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            held: Buttons::NONE,
            left: 0,
            wild: false,
            line,
            at: 0,
            slow: 0,
            wild_one_in: 5,
            respawn_one_in: 0,
            restart_one_in: 0,
        }
    }

    fn random_buttons(&mut self) -> Buttons {
        let mut b = Buttons::NONE;
        for (one_in, button) in [
            (4, Buttons::BRAKE),
            (3, Buttons::LEFT),
            (3, Buttons::RIGHT),
            (8, Buttons::UP),
            (5, Buttons::DOWN),
            (30, Buttons::HORN),
        ] {
            if self.rng.chance(one_in) {
                b = b | button;
            }
        }
        if !self.rng.chance(4) {
            b = b | Buttons::ACCELERATE;
        }
        b
    }

    /// Steers towards the line a little ahead.
    fn follow(&mut self, car: &CarState) -> Buttons {
        let p = car.body.position;
        let distance = |q: &[i32; 3]| -> i64 {
            (0..3)
                .map(|i| (i64::from(q[i]) - i64::from(p[i])).pow(2))
                .sum()
        };
        // The nearest point among the next ones; from anywhere now and then (after a respawn).
        let window = if self.rng.chance(50) {
            0..self.line.len()
        } else {
            self.at..(self.at + 60).min(self.line.len())
        };
        if let Some(i) = window.min_by_key(|&i| distance(&self.line[i])) {
            self.at = i;
        }
        let Some(q) = self.line.get((self.at + 25).min(self.line.len() - 1)) else {
            return Buttons::ACCELERATE;
        };
        let to = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
        let part = |axis: [i32; 3]| -> i64 {
            (0..3)
                .map(|i| i64::from(axis[i]) * i64::from(to[i]))
                .sum::<i64>()
                >> 12
        };
        let (side, ahead) = (part(car.body.left), part(car.body.forward));
        let mut b = Buttons::ACCELERATE;
        if side * 12 > ahead.abs() || (ahead < 0 && side >= 0) {
            b = b | Buttons::LEFT;
        } else if side * 12 < -ahead.abs() || ahead < 0 {
            b = b | Buttons::RIGHT;
        }
        // Too fast for the turn.
        if side.abs() * 3 > ahead.abs() && car.speed > 0x14000 {
            b = b.without(Buttons::ACCELERATE) | Buttons::BRAKE;
        }
        b
    }

    pub fn next(&mut self, state: &State) -> Buttons {
        if self.left == 0 {
            self.wild = self.line.is_empty() || self.rng.chance(self.wild_one_in);
            self.left = if self.wild {
                1 + self.rng.below(45) as u32
            } else {
                20 + self.rng.below(200) as u32
            };
            if self.wild {
                self.held = self.random_buttons();
            }
        }
        self.left -= 1;
        let mut b = if self.wild {
            self.held
        } else {
            self.follow(&state.car)
        };
        self.slow = if state.race.started && state.car.speed < 0x3000 {
            self.slow + 1
        } else {
            0
        };
        // Stuck: back to the last checkpoint.
        let stuck = !self.line.is_empty() && self.slow > 200;
        if stuck {
            self.slow = 0;
        }
        if stuck || (self.respawn_one_in > 0 && self.rng.chance(self.respawn_one_in)) {
            b = b | Buttons::RESPAWN;
        }
        if self.restart_one_in > 0 && self.rng.chance(self.restart_one_in) {
            b = b | Buttons::RESTART;
        }
        b
    }
}

/// The path of a race's gold medal ghost.
pub fn medal_line(course: &Course) -> Vec<[i32; 3]> {
    tmds_core::ghosts::load_medals(vfs(), &course.track.source)
        .ok()
        .and_then(|g| g.last().map(|g| g.positions().collect()))
        .unwrap_or_default()
}

// ---- made-up states ----

/// A random state of a car near one of the track's pieces: any attitude, any speed, any surface under each wheel.
pub fn random_car(course: &Course, piece: u8, rng: &mut Rng) -> CarState {
    let map = &course.world.track;
    let model = &course.world.car;
    let bodies = map.pieces[usize::from(piece)].bodies.clone();
    let body =
        &map.bodies[usize::from(rng.range(bodies.start.into(), i32::from(bodies.end) - 1) as u16)];
    // On, above, below or beside a triangle.
    let t = body.triangles[rng.below(body.triangles.len() as u64) as usize];
    let (u, v) = (rng.range(0, 0x1000), rng.range(0, 0x1000));
    let lift = rng.pick(&[
        0, 0x400, 0x800, 0xC00, 0x1000, 0x1800, 0x3000, 0x8000, -0x800, -0x3000,
    ]);
    let lift = lift + rng.range(-0x200, 0x200);
    let part = |a: i32, k: i32| ((i64::from(a) * i64::from(k)) >> 13) as i32;
    let mut position: [i32; 3] = std::array::from_fn(|i| {
        t.corner[i]
            + part(t.edges[0][i], u)
            + part(t.edges[1][i], v)
            + ((i64::from(t.normal[i]) * i64::from(lift)) >> 12) as i32
    });
    if rng.chance(12) {
        position[1] = rng.range(-0x2000, 0x1000);
    }
    if rng.chance(60) {
        position[0] = rng.pick(&[-0x2FFFF, 0x29_0000]) + rng.range(-0x100, 0x100);
    }
    if rng.chance(60) {
        position[2] = rng.pick(&[-0x2FFFF, 0x29_0000]) + rng.range(-0x100, 0x100);
    }
    // Upright on the triangle, or anyhow.
    let up = match rng.below(4) {
        0 => rng.vector(0x1000),
        1 => [0, 0x1000, 0],
        _ => t.normal,
    };
    let up = tmds_sim::math::unit(up);
    let up = if rng.chance(8) {
        up.map(|c: i32| -c)
    } else {
        up
    };
    let left = tmds_sim::math::unit(tmds_sim::math::cross(up, rng.vector(0x1000)));
    let mut frame = Frame {
        left,
        up,
        forward: tmds_sim::math::cross(left, up),
        position,
    };
    // Worn a little, as after many steps.
    for r in [&mut frame.left, &mut frame.up, &mut frame.forward] {
        for c in r {
            *c += rng.range(-2, 2);
        }
    }
    let mut c = CarState::at_rest(&frame);
    c.velocity = match rng.below(4) {
        0 => rng.vector(0x40000),
        1 => [0; 3],
        _ => tmds_sim::math::scale(frame.forward, rng.range(-0x8000, 0x3C000)),
    };
    let few = rng.vector(0x800);
    c.velocity = tmds_sim::math::add(c.velocity, few);
    c.spin = if rng.chance(3) {
        rng.vector(0x10000)
    } else {
        rng.vector(0x800)
    };
    if rng.chance(4) {
        c.push = rng.vector(0x8000);
    }
    c.speed = tmds_sim::math::length(c.velocity);
    if rng.chance(6) {
        // At the limits of the rules that ask for it.
        c.speed = rng.pick(&[0x2000, 0x1000, 0x6000, 0x16000, model.half_first_gear_speed])
            + rng.range(-1, 1);
    }
    c.row_to_repair = rng.below(4) as u8;
    c.on_ground = !rng.chance(3);
    let one_surface = rng.range(-1, 11);
    let mixed = rng.chance(2);
    for w in &mut c.wheels {
        *w = Wheel {
            touches: c.on_ground && !rng.chance(4),
            ground: if rng.chance(4) {
                tmds_sim::math::unit(rng.vector(0x1000))
            } else {
                t.normal
            },
            compression: rng.range(-0x800, 0x800),
            surface: if mixed {
                rng.range(-1, 11)
            } else {
                one_surface
            },
        };
    }
    c.ground_direction = if rng.chance(2) {
        t.normal
    } else {
        tmds_sim::math::unit(rng.vector(0x1000))
    };
    c.steps_on_ground = rng.pick(&[0, 1, 14, 15, 16, 17, 500]);
    c.steps_in_air = rng.pick(&[0, 0, 0, 3, 4, 5, 7, 8, 9, 60]);
    c.upside_down = frame.up[1] < 0 && !rng.chance(3);
    c.floor_under_roof = position[1] + rng.range(-0x1000, 0x1000);
    c.resting_on_roof = rng.chance(12);
    c.steps_on_half_loop = rng.pick(&[0, 0, 5, 6, 7]);
    c.accelerator = rng.pick(&[0, 0x1000, 0x1000]);
    c.brake = rng.pick(&[0, 0, 0x1000]);
    c.wanted_steering = rng.pick(&[0, 0x1000, -0x1000]);
    c.steering = rng.range(-0xFFF, 0x1000);
    c.slowed_steering = rng.range(-0xFFF, 0x1000);
    c.drive = rng.pick(&[0, 0x1000, -0x1000]);
    c.lost_grip = rng.pick(&[0, 0, 0x10, 0xF90, 0xF9A]);
    c.slide_energy = rng.pick(&[0, 0, 0x100, 0x2000]);
    c.pull_factor = rng.pick(&[0x1000, 0x1000, 0, 31, 40, 0x800]);
    c.on_trap = rng.chance(6);
    c.kept_drive = rng.pick(&[0, 0x200, 0x1000, -0x1000]);
    let gears = model.gearbox.gears.len() as i32;
    c.gear = if rng.chance(5) {
        -1
    } else {
        rng.range(1, gears)
    };
    c.shift_pause = rng.pick(&[0, 0, 0x20, 0x44, 0x200]);
    c.direction_hold_time = rng.pick(&[0, 0, 0x44, 0x88, 0xCC, 0xCD]);
    let active = c.steps_in_air > 8 && rng.chance(2);
    c.air_turn = AirTurn {
        active,
        left: active && rng.chance(2),
        right: false,
        step: if active {
            rng.range(0, model.numbers.air_turn_factor)
        } else {
            0
        },
        start_velocity: if active { rng.vector(0x20000) } else { [0; 3] },
    };
    c.lean = rng.range(-0x800, 0x800);
    c
}

pub fn random_buttons(rng: &mut Rng) -> Buttons {
    let mut b = Buttons((rng.next() as u16) & 0x0C3);
    b = b | rng.pick(&[Buttons::NONE, Buttons::LEFT, Buttons::RIGHT]);
    b
}

/// Adds up what a trace says changed the velocity and the spin, and keeps the values the game has too.
#[derive(Default)]
pub struct Sums {
    pub velocity: [i32; 3],
    pub spin: [i32; 3],
    /// In the order of the first words of `carExtras` in `cpp/sim_race.cpp`, without the speed fraction.
    pub values: [i32; 14],
    pub corners: i32,
    pub corner_spin: [i32; 3],
    pub corner_bounce: [i32; 3],
    pub corner_normal: [i32; 3],
}

impl Trace for Sums {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        use tmds_sim::math::add;
        match d {
            Detail::Velocity { change, .. } => self.velocity = add(self.velocity, *change),
            Detail::Spin { change, .. } => self.spin = add(self.spin, *change),
            Detail::CarSpeeds { forward, side } => {
                self.values[..2].copy_from_slice(&[*forward, *side]);
            }
            Detail::Engine(e) => {
                self.values[2..6].copy_from_slice(&[e.rpm, e.pull, e.brake, e.coasting]);
            }
            Detail::Surface {
                numbers: n,
                on_boost,
                on_loop,
                on_half_loop,
                ..
            } => {
                self.values[6..].copy_from_slice(&[
                    i32::from(*on_boost),
                    i32::from(*on_loop),
                    i32::from(*on_half_loop),
                    n.side_friction,
                    n.steer_when_fast,
                    n.steer_when_slow,
                    n.angular_friction_y_ground,
                    n.normal_driving_friction,
                ]);
            }
            Detail::Corner(c) => {
                self.corners += 1;
                self.corner_spin = add(self.corner_spin, c.spin);
                self.corner_bounce = add(self.corner_bounce, c.bounce);
                self.corner_normal = add(self.corner_normal, c.hit.normal);
            }
            _ => {}
        }
    }
}

impl Sums {
    /// Against the game's `carExtras`.
    pub fn same(&self, before: &CarState, after: &CarState, extras: &[i32]) -> Result<(), String> {
        let changed = |a: [i32; 3], b: [i32; 3]| tmds_sim::math::sub(b, a);
        if self.velocity != changed(before.velocity, after.velocity) {
            return Err("the changes of the velocity do not add up".into());
        }
        if self.spin != changed(before.spin, after.spin) {
            return Err("the changes of the spin do not add up".into());
        }
        let mut game = extras.to_vec();
        game.remove(2);
        if game[..14] != self.values {
            return Err(format!("sim {:?} game {:?}", self.values, &game[..14]));
        }
        if game[14] != self.corners || (self.corners > 0 && game[18..21] != self.corner_spin) {
            return Err(format!(
                "corners: sim {} {:?} game {:?}",
                self.corners,
                self.corner_spin,
                &game[14..]
            ));
        }
        Ok(())
    }
}

/// Counts, for the report.
#[derive(Default)]
pub struct Counts(pub BTreeMap<String, u64>);

impl Counts {
    pub fn add(&mut self, what: impl Into<String>) {
        *self.0.entry(what.into()).or_default() += 1;
    }
    /// Fails when something happened less often than this: a test that reaches nothing proves nothing.
    pub fn at_least(&self, wanted: &[(&str, u64)]) {
        for (what, least) in wanted {
            let n = self.0.get(*what).copied().unwrap_or(0);
            assert!(n >= *least, "only {n} {what}, not {least}");
        }
    }
    /// Fails when one of these has happened at all.
    pub fn none_of(&self, never: &[&str]) {
        for what in never {
            assert_eq!(self.0.get(*what), None, "{what}");
        }
    }
    pub fn print(&self, title: &str) {
        eprintln!("{title}");
        for (k, v) in &self.0 {
            eprintln!("  {k}: {v}");
        }
    }
}
