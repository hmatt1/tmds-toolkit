//! The ROM's tracks for both sides, drivers, and cars in made-up states. `Rng`, `Driver`, `random_car`, `near_of` and `neighbours` are
//! those of the comparison with the game (`crates/tmds-oracle/tests/common/sim.rs`, `sim_vs_game.rs`), so the GPU meets the same
//! kinds of drives and moments.

use std::sync::Arc;

use cpu_sim::math::{add, cross, length, scale, unit};
use cpu_sim::{
    AirTurn, Buttons, CarState, Frame, NO_PIECE, NearPieces, Rules, Shape, State, TrackMap, Wheel,
    World,
};
use tmds_core::cars::CarLibrary;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;

use crate::kernels::Track;
use crate::shared;

pub struct Course {
    pub name: String,
    pub world: World,
    /// The paths of the bronze, silver and gold ghost, for races.
    pub lines: Vec<Vec<[i32; 3]>>,
}

/// The tracks, and at the same index where the GPU finds each.
pub struct Courses {
    pub list: Vec<Course>,
    pub gpu: Vec<Track>,
}

/// Which tracks: the 90 races, the platform and puzzle tables with their own rules, or the races under the rules of the editor's test
/// drive.
#[derive(Clone, Copy, PartialEq)]
pub enum Tables {
    Races,
    Others,
    TestDrives,
}

/// The 8 Rally tracks on which `balloonF` has another collision shape: both variants.
const BALLOON_TRACKS: [&str; 8] = [
    "ral/easy/3",
    "ral/medium/0",
    "ral/medium/2",
    "ral/medium/3",
    "ral/hard/2",
    "ral/hard/4",
    "ral/extreme/2",
    "ral/bonus/1",
];

impl Courses {
    pub fn load(rom: &str, tables: Tables, wanted: impl Fn(&str) -> bool) -> Self {
        let bytes = std::fs::read(rom).unwrap_or_else(|e| panic!("{rom}: {e}"));
        let rom = Rom::open(&bytes).unwrap();
        let vfs = Vfs::from_rom(&rom).unwrap();
        let tracks = TrackLibrary::from_rom(&rom, &vfs).unwrap();
        let cars = CarLibrary::from_vfs(&vfs).unwrap();
        let (mut list, mut gpu) = (Vec::new(), Vec::new());
        for source in TrackSource::with_track_table() {
            let name = source.name();
            if (source.kind == TrackKind::Race) == (tables == Tables::Others) || !wanted(&name) {
                continue;
            }
            let variants = 1 + u8::from(BALLOON_TRACKS.contains(&name.as_str()));
            for balloon_variant in 0..variants {
                let track = tracks
                    .load(&vfs, &source, PlaceOptions { balloon_variant })
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                let mut world = World::load(&vfs, &tracks, &cars, &track).unwrap();
                let mut twin = tmds_sim_gpu::World::load(&vfs, &tracks, &cars, &track).unwrap();
                if tables == Tables::TestDrives {
                    world = world.with_rules(Rules::TestDrive);
                    twin = twin.with_rules(tmds_sim_gpu::Rules::TestDrive);
                }
                // The whole track once more, every part of it in memory both sides can reach.
                let placed = shared::place(|| {
                    Box::new(tmds_sim_gpu::World {
                        track: Arc::new((*twin.track).clone()),
                        car: Arc::new((*twin.car).clone()),
                        rules: twin.rules,
                    })
                });
                gpu.push(Track(Box::into_raw(placed)));
                list.push(Course {
                    name: if balloon_variant == 0 {
                        name.clone()
                    } else {
                        format!("{name} (other balloon)")
                    },
                    world,
                    lines: tmds_core::ghosts::load_medals(&vfs, &source).map_or(Vec::new(), |g| {
                        g.iter().map(|g| g.positions().collect()).collect()
                    }),
                });
            }
        }
        assert!(!list.is_empty(), "no such track");
        Self { list, gpu }
    }
}

// ---- random numbers ----

pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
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
    /// Any number: of every size, and often one at an edge.
    pub fn any(&mut self) -> i32 {
        const EDGES: [i32; 14] = [
            0,
            1,
            -1,
            2,
            0x7FF,
            0x800,
            -0x800,
            0xFFF,
            0x1000,
            -0x1000,
            i32::MAX,
            i32::MIN,
            i32::MIN + 1,
            0x4000_0000,
        ];
        if self.chance(5) {
            self.pick(&EDGES)
        } else {
            (self.next() as i32) >> self.below(32)
        }
    }
}

// ---- drivers ----

/// Holds buttons for random times; with a line to follow, mostly along it.
pub struct Driver {
    rng: Rng,
    held: Buttons,
    left: u32,
    wild: bool,
    line: Vec<[i32; 3]>,
    at: usize,
    slow: u32,
    wild_one_in: u64,
    respawn_one_in: u64,
    restart_one_in: u64,
    /// The buttons of a file instead, one for each update.
    file: Vec<Buttons>,
}

impl Driver {
    /// The `n`th driver of a track: sensible ones on the medals' lines, wild ones, and both kinds with X and Y.
    pub fn new(course: &Course, n: usize, seed: u64) -> Self {
        let line = |medal: usize| course.lines.get(medal).cloned().unwrap_or_default();
        let (line, wild_one_in, respawn_one_in, restart_one_in) = match n % 8 {
            0 => (line(2), u64::MAX, 0, 0),
            1 => (line(1), 40, 0, 0),
            2 => (line(2), 5, 0, 0),
            3 => (line(0), 8, 600, 3000),
            4 => (Vec::new(), 1, 0, 0),
            5 => (Vec::new(), 1, 400, 0),
            6 => (Vec::new(), 1, 0, 900),
            _ => (line(0), 3, 1500, 0),
        };
        Self {
            rng: Rng::new(seed),
            held: Buttons::NONE,
            left: 0,
            wild: false,
            line,
            at: 0,
            slow: 0,
            wild_one_in,
            respawn_one_in,
            restart_one_in,
            file: Vec::new(),
        }
    }

    pub fn from_file(course: &Course, mut buttons: Vec<Buttons>) -> Self {
        buttons.reverse();
        Self {
            file: buttons,
            ..Self::new(course, 0, 0)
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
        if let Some(b) = self.file.pop() {
            return b;
        }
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
        // The wild ones may hold opposite directions, which the real pad never gives.
        if self.wild {
            b
        } else {
            Buttons::from_pad(b, state.buttons_before)
        }
    }

    /// For the next drive after one that ended.
    pub fn begin_anew(&mut self) {
        (self.at, self.slow, self.left) = (0, 0, 0);
    }
}

// ---- made-up states ----

pub fn neighbours(map: &TrackMap, rng: &mut Rng) -> Vec<u8> {
    let first = rng.below(map.pieces.len() as u64) as u8;
    let mut out = vec![first];
    let c = map.pieces[usize::from(first)].cell;
    for _ in 0..rng.below(12) {
        let cell: [i32; 3] = std::array::from_fn(|i| c[i] + rng.range(-2, 2));
        if let Some(p) = map.piece_at(cell[0], cell[1], cell[2])
            && !out.contains(&p)
            && out.len() < 5
        {
            out.push(p);
        }
    }
    // A piece of the same kind, which shares a mesh.
    if out.len() < 5 && rng.chance(2) {
        let name = |p: u8| {
            let b = &map.bodies[usize::from(map.pieces[usize::from(p)].bodies.start)];
            b.mesh_name
        };
        let same: Vec<u8> = (0..map.pieces.len() as u8)
            .filter(|&p| name(p) == name(first) && !out.contains(&p))
            .collect();
        if !same.is_empty() {
            out.push(rng.pick(&same));
        }
    }
    out
}

/// A state with these pieces near, enabled in this order.
pub fn near_of(map: &TrackMap, pieces: &[u8]) -> NearPieces {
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
    NearPieces::from_parts(slots, NO_PIECE, &shapes).unwrap()
}

/// A random state of a car near one of the track's pieces: any attitude, any speed, any surface under each wheel.
pub fn random_car(world: &World, piece: u8, rng: &mut Rng) -> CarState {
    let (map, model) = (&world.track, &world.car);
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
    for axis in [0, 2] {
        if rng.chance(60) {
            position[axis] = rng.pick(&[-0x2FFFF, 0x29_0000]) + rng.range(-0x100, 0x100);
        }
    }
    // Upright on the triangle, or anyhow.
    let up = match rng.below(4) {
        0 => rng.vector(0x1000),
        1 => [0, 0x1000, 0],
        _ => t.normal,
    };
    let up = unit(up);
    let up = if rng.chance(8) { up.map(|c| -c) } else { up };
    let left = unit(cross(up, rng.vector(0x1000)));
    let mut frame = Frame {
        left,
        up,
        forward: cross(left, up),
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
        _ => scale(frame.forward, rng.range(-0x8000, 0x3C000)),
    };
    let few = rng.vector(0x800);
    c.velocity = add(c.velocity, few);
    c.spin = if rng.chance(3) {
        rng.vector(0x10000)
    } else {
        rng.vector(0x800)
    };
    if rng.chance(4) {
        c.push = rng.vector(0x8000);
    }
    c.speed = length(c.velocity);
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
                unit(rng.vector(0x1000))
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
        unit(rng.vector(0x1000))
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
    c.gear = if rng.chance(5) {
        -1
    } else {
        rng.range(1, model.gearbox.gears.len() as i32)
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

/// Puts any numbers at all, the largest included, into a few places of a car: what no drive makes, but the arithmetic must still wrap
/// alike.
pub fn make_absurd(c: &mut CarState, rng: &mut Rng) {
    for _ in 0..rng.range(1, 5) {
        let (v, i) = (rng.any(), rng.below(3) as usize);
        let place = match rng.below(26) {
            0 => &mut c.body.left[i],
            1 => &mut c.body.up[i],
            2 => &mut c.body.forward[i],
            3 => &mut c.body.position[i],
            4 | 5 => &mut c.velocity[i],
            6 | 7 => &mut c.spin[i],
            8 => &mut c.push[i],
            9 => &mut c.speed,
            10 => &mut c.wheels[i].ground[i],
            11 => &mut c.wheels[i].compression,
            12 => &mut c.wheels[i].surface,
            13 => &mut c.ground_direction[i],
            14 => &mut c.steps_on_half_loop,
            15 => &mut c.accelerator,
            16 => &mut c.brake,
            17 => &mut c.steering,
            18 => &mut c.slowed_steering,
            19 => &mut c.lost_grip,
            20 => &mut c.slide_energy,
            21 => &mut c.pull_factor,
            22 => &mut c.kept_drive,
            23 => &mut c.gear,
            24 => &mut c.air_turn.step,
            _ => &mut c.lean,
        };
        *place = v;
    }
}
