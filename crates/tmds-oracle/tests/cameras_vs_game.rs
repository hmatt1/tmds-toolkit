//! The cameras of a race (`tmds_session::Rig`) against the game's own, host-built from the decompilation (`tmds_oracle::cameras`,
//! `docs/formats/cameras.md` 9): the scene camera's matrix, its field of view, and which camera counts most, after every step, to the bit.
//!
//! The cars are those of the medal ghosts, with jumps, boost pads and loops at made-up times, and made-up ones that spin about every axis. Only
//! when the loop camera begins and ends is written here a second time (`LocalPlayer::update`), and what the game does at a restart.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;

use common::rom_bytes;
use tmds_core::ghosts::{TICK, load_medals};
use tmds_core::lua::{self, Value};
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{CAMERAS_PATH, TrackKind, TrackLibrary, TrackSource, env_short};
use tmds_core::vfs::Vfs;
use tmds_oracle::cameras::{CameraGame, GameShot};
use tmds_session::{Cameras, CarCamera, Habits, Met, Rig};
use tmds_sim::Frame;
use tmds_sim::math::{ONE, Vec3, scale, sub, unit};

/// The game's numbers for the cameras, in the order of its enumeration.
fn kind(c: CarCamera) -> i32 {
    match c {
        CarCamera::Near => 1,
        CarCamera::Far => 2,
        CarCamera::Bumper => 3,
    }
}

const FINISH: i32 = 4;

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32
    }

    /// Once in so many times.
    fn once_in(&mut self, n: u64) -> bool {
        self.roll().is_multiple_of(n)
    }

    fn up_to(&mut self, most: i32) -> i32 {
        (self.roll() % (2 * most as u64 + 1)) as i32 - most
    }
}

/// The ROM's sine table, and the entry of an environment in `config/cameras` with all its numbers.
struct Files {
    sine: Box<[i16; 8192]>,
    entries: Vec<Vec<(String, [i32; 3])>>,
}

impl Files {
    fn read(rom: &Rom<'_>, vfs: &Vfs<'_>) -> Self {
        let arm9 = rom.arm9().expect("ARM9");
        let table = &arm9[0xD_438C..0xD_438C + 16384];
        let sine: Vec<i16> = table
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        let bytes = vfs.read_path(CAMERAS_PATH).expect("config/cameras");
        let chunk = lua::Chunk::parse(&bytes).expect("a chunk");
        let ev = lua::evaluate(&chunk).expect("runs");
        let Some(Value::Table(all)) = ev.global(b"cameras") else {
            panic!("no table cameras");
        };
        let text = |v: Value| match v {
            Value::String(s) => String::from_utf8_lossy(ev.str(s)).into_owned(),
            v => panic!("{v:?} is no name"),
        };
        let entry = |env: Environment| {
            let own = ev.entries(all).find(|(k, _)| text(*k) == env_short(env));
            let Some((_, Value::Table(own))) = own else {
                panic!("nothing for {env:?}");
            };
            ev.entries(own)
                .map(|(k, v)| {
                    let v = match v {
                        Value::Number(n) => [n, 0, 0],
                        Value::Table(t) => {
                            let mut three = [0; 3];
                            for (k, v) in ev.entries(t) {
                                if let (Value::Number(k), Value::Number(v)) = (k, v) {
                                    three[(k >> 12) as usize - 1] = v;
                                }
                            }
                            three
                        }
                        v => panic!("{v:?}"),
                    };
                    (text(k), v)
                })
                .collect()
        };
        Self {
            sine: sine.into_boxed_slice().try_into().expect("8192 numbers"),
            entries: Environment::ALL.into_iter().map(entry).collect(),
        }
    }

    fn game(&self, env: Environment) -> CameraGame {
        let entry = &self.entries[env.index()];
        let values: Vec<(&str, [i32; 3])> = entry.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        CameraGame::open(&self.sine, &values, TICK).expect("the game's code")
    }
}

/// What the player's car does to the loop camera (`LocalPlayer::update`).
#[derive(Default)]
struct LoopCamera {
    on: bool,
    time: i32,
    saved: i32,
}

/// How a drive goes besides where the car is.
struct Plan {
    /// The camera it begins with.
    camera: CarCamera,
    /// Another camera is chosen now and then. The game's near camera only rises while it is shown, so there are no long jumps then.
    switches: bool,
}

#[derive(Default, Debug)]
struct Seen {
    steps: usize,
    in_air: usize,
    in_loops: usize,
    wider: usize,
    reversing: usize,
    upside_down: usize,
    after_finish: usize,
    restarts: usize,
}

/// One drive through both. Panics where they differ.
fn compare(
    game: &mut CameraGame,
    p: &Cameras,
    cars: &[Frame],
    plan: &Plan,
    dice: &mut Dice,
    seen: &mut Seen,
    what: &str,
) {
    let h = Habits::DRIVING;
    let mut camera = plan.camera;
    game.restart();
    game.switch(kind(camera), true);
    // The drive before may have ended in a loop.
    game.loop_mode(false);
    let mut rig = Rig::new(p);
    let mut looped = LoopCamera::default();
    // How many steps each thing still lasts, and how long no loop may begin: before a fade is over the game takes the bumper for the choice.
    let (mut air, mut on_loop, mut no_loop) = (0, 0, 100);
    let finish = cars.len() - 130;
    let mut last = GameShot {
        matrix: [[0; 3]; 4],
        fov: 0,
        main: kind(camera),
    };
    let mut before = cars[0].position;
    for (i, car) in cars.iter().enumerate() {
        let is_racing = i <= finish;
        no_loop -= 1;
        if is_racing && dice.once_in(900) && i > 0 {
            // X.
            game.restart();
            game.switch(kind(camera), true);
            looped = LoopCamera::default();
            game.loop_mode(false);
            rig = Rig::new(p);
            (air, on_loop, no_loop) = (0, 0, 100);
            seen.restarts += 1;
        } else if is_racing && plan.switches && looped.time == 0 && no_loop < 0 && dice.once_in(90)
        {
            camera = camera.next();
            game.switch(kind(camera), false);
            last.main = kind(camera);
        }
        if air == 0 && on_loop == 0 && dice.once_in(60) {
            air = if plan.switches {
                1 + dice.roll() % 12
            } else {
                1 + dice.roll() % 160
            };
        }
        if air == 0 && on_loop == 0 && no_loop < 0 && dice.once_in(300) {
            on_loop = 1 + dice.roll() % 150;
            no_loop = on_loop as i32 + 90;
        }
        let met = Met {
            car: *car,
            velocity: scale(sub(car.position, before), tmds_core::ghosts::REFRESH_RATE),
            in_air: air > 0,
            on_loop: on_loop > 0,
            boost: dice.once_in(200),
        };
        before = car.position;
        (air, on_loop) = (u64::saturating_sub(air, 1), u64::saturating_sub(on_loop, 1));
        // CarPhysics::updateSurface, then LocalPlayer::update.
        if met.boost {
            game.kick();
        }
        if is_racing {
            if met.on_loop && !looped.on {
                looped = LoopCamera {
                    on: true,
                    time: 0x333,
                    saved: last.main,
                };
                game.loop_mode(true);
                game.fade(3, 0x1800);
            } else if looped.on && !met.on_loop {
                looped.time -= TICK;
                if looped.time < 0 {
                    looped = LoopCamera {
                        saved: looped.saved,
                        ..LoopCamera::default()
                    };
                    game.fade(looped.saved, 0x20CD);
                    game.loop_mode(false);
                }
            }
        }
        let theirs = game.update(
            &[car.left, car.up, car.forward, car.position],
            met.velocity,
            met.in_air,
        );
        rig = rig.led(p, &h, &met);
        let ours = rig.shot(p, camera);
        let m = &ours.matrix;
        let matrix = [m.left, m.up, m.forward, m.position];
        assert_eq!(
            matrix, theirs.matrix,
            "{what}, step {i}: {camera:?} {met:?} {ours:?} {rig:?}"
        );
        assert_eq!(
            ours.fov, theirs.fov,
            "{what}, step {i}: {camera:?}, the field of view"
        );
        assert_eq!(
            ours.on_board,
            theirs.main == 3,
            "{what}, step {i}: {camera:?} {}",
            theirs.main
        );
        last = theirs;
        if i == finish {
            game.switch(FINISH, false);
            rig.finish();
        }
        seen.steps += 1;
        seen.in_air += usize::from(met.in_air);
        seen.in_loops += usize::from(met.on_loop);
        seen.upside_down += usize::from(car.up[1] < -0x132 && met.in_air);
        seen.after_finish += usize::from(!is_racing);
        let usual = [p.near.fov, p.far.fov, p.bumper_fov];
        seen.wider += usize::from(ours.fov > usual.into_iter().max().unwrap());
        let back = tmds_sim::math::dot(met.velocity, car.forward) < -0x28CC;
        seen.reversing += usize::from(back);
    }
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR at build time and TMDS_ROM"]
fn the_cameras_are_the_games() {
    let data = rom_bytes();
    let rom = Rom::open(&data).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("the tracks");
    let files = Files::read(&rom, &vfs);
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut seen = Seen::default();
    for env in Environment::ALL {
        let p = Cameras::from_vfs(&vfs, *library.chase1_params(env), env).expect("the numbers");
        let mut game = files.game(env);
        let order: Vec<i32> = CarCamera::ALL.into_iter().map(kind).collect();
        assert_eq!(order, game.cycle(), "SELECT");
        assert_eq!(CarCamera::ALL.map(CarCamera::next).map(kind), [3, 2, 1]);
        let tracks = TrackSource::with_track_table().into_iter();
        let tracks =
            tracks.filter(|s| s.kind == TrackKind::Race && s.folder_environment == Some(env));
        for source in tracks {
            for (g, ghost) in load_medals(&vfs, &source)
                .expect("the medals")
                .iter()
                .enumerate()
            {
                let mut cars: Vec<Frame> =
                    ghost.records().iter().map(|r| r.matrix().into()).collect();
                if g == 2 {
                    // The same way backwards.
                    cars.reverse();
                }
                let what = format!("{} ghost {g}", source.name());
                let camera = CarCamera::ALL[g % 3];
                let plan = Plan {
                    camera,
                    switches: g == 1,
                };
                compare(&mut game, &p, &cars, &plan, &mut dice, &mut seen, &what);
            }
        }
        // Cars that tumble about every axis, near the ground and below it.
        for n in 0..60 {
            let mut car = Frame {
                position: [ONE * 300, ONE * 2, ONE * 300],
                ..Frame::LEVEL
            };
            let mut turn: Vec3 = [0; 3];
            let mut speed: Vec3 = [0; 3];
            let cars: Vec<Frame> = (0..1500)
                .map(|_| {
                    if dice.once_in(20) {
                        turn = [dice.up_to(500), dice.up_to(500), dice.up_to(500)];
                        speed = [dice.up_to(6000), dice.up_to(500), dice.up_to(6000)];
                    }
                    for (axis, angle) in [car.left, car.up, car.forward].into_iter().zip(turn) {
                        car = car.turned_by(&Frame::turn_about(axis, angle.rem_euclid(0x6488)));
                    }
                    car.forward = unit(car.forward);
                    car.left = unit(tmds_sim::math::cross(car.up, car.forward));
                    car.up = tmds_sim::math::cross(car.forward, car.left);
                    car.position = tmds_sim::math::add(car.position, speed);
                    car.position[1] = car.position[1].clamp(0, ONE * 60);
                    car
                })
                .collect();
            let plan = Plan {
                camera: CarCamera::ALL[n % 3],
                switches: n % 4 == 3,
            };
            let what = format!("{env:?}, tumbling {n}");
            compare(&mut game, &p, &cars, &plan, &mut dice, &mut seen, &what);
        }
    }
    println!(">> the same in every step: {seen:?}");
    let all = [
        seen.in_air,
        seen.in_loops,
        seen.wider,
        seen.reversing,
        seen.upside_down,
    ];
    assert!(
        all.iter().all(|n| *n > 5000) && seen.after_finish > 5000 && seen.restarts > 100,
        "{seen:?}"
    );
}
