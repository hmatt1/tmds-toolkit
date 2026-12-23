//! The cameras against the numbers of the real game's own, step by step (`docs/formats/cameras.md` 9). The emulator has written down where the
//! game's camera was in every step of four drives; here the same buttons are driven through a session, as the app does it, so that everything
//! around the cameras is compared, too: the speed they are given, when the car is in the air, on a loop or a boost pad, and the finish.
//!
//! Needs `TMDS_ROM`, and `TMDS_EMULATOR_TRACES`, the folder with the traces and in it `pictures`. Neither may be in the repository.

use std::path::{Path, PathBuf};

use serde_json::json;
use tmds_core::cars::CarLibrary;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_sim::{Buttons, World};

use super::*;
use crate::chase::{Chase, Watched};
use crate::heard::Motion;
use crate::race::{Driver, Ground, Race};
use crate::session::Session;
use crate::{Caller, Status, Wheel};

fn variable(name: &str) -> PathBuf {
    let v = std::env::var_os(name).filter(|v| !v.is_empty());
    v.unwrap_or_else(|| panic!("{name} is not set; see docs/development.md"))
        .into()
}

/// The game's camera after a step.
#[derive(Clone, Debug)]
struct Row {
    step: usize,
    /// The emulator's picture. It leaps where the race is over and the game loads.
    frame: usize,
    main: String,
    share: i32,
    /// Eye, look, up and right.
    matrix: [Vec3; 4],
    fov: i32,
    wider: i32,
}

fn rows(folder: &Path) -> Vec<Row> {
    let text = std::fs::read_to_string(folder.join("camera.csv")).expect("camera.csv");
    let mut lines = text.lines();
    let heads: Vec<&str> = lines.next().expect("a head").split(',').collect();
    let at = |name: &str| heads.iter().position(|h| *h == name).expect("a column");
    lines
        .map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            let n = |name: &str| f[at(name)].parse::<i32>().expect("a number");
            let v = |name: &str| ["x", "y", "z"].map(|k| n(&format!("{name}_{k}")));
            Row {
                step: n("step") as usize,
                frame: n("frame") as usize,
                main: f[at("camera_main")].to_owned(),
                share: n("on_board_share"),
                matrix: [v("eye"), v("look"), v("up"), v("right")],
                fov: n("fov"),
                wider: n("fov_kick"),
            }
        })
        .collect()
}

/// `right` is the game's first row, which points to the left.
fn matrix(s: &Shot) -> [Vec3; 4] {
    let m = &s.matrix;
    [m.position, m.forward, m.up, m.left]
}

struct Game {
    world: World,
    cameras: Cameras,
    source: TrackSource,
    /// From the reset on, and how many updates of them the log has not seen.
    keys: Vec<Buttons>,
    first: usize,
}

fn game(folder: &Path, log: &str, track: &str) -> Game {
    let data = std::fs::read(variable("TMDS_ROM")).expect("the ROM");
    let rom = Rom::open(&data).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("the tracks");
    let cars = CarLibrary::from_vfs(&vfs).expect("the cars");
    let source = TrackSource::parse(track).expect("a race");
    let text = std::fs::read_to_string(folder.join(format!("{log}.jsonl"))).expect("the log");
    let steps: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect();
    let options = PlaceOptions {
        balloon_variant: steps[0]["balloon_variant"].as_u64().unwrap_or(0) as u8,
    };
    let track = library.load(&vfs, &source, options).expect("the track");
    let world = World::load(&vfs, &library, &cars, &track).expect("a world");
    let env = world.car.car;
    let first = steps[1]["frame_count"].as_u64().expect("a number") as usize - 17;
    let mut keys = vec![Buttons::NONE; first];
    for t in &steps[1..] {
        let raw = Buttons(t["keys"].as_u64().expect("a number") as u16 & Buttons::ALL.0);
        let before = keys.last().copied().unwrap_or_default();
        keys.push(Buttons::from_pad(raw, before));
    }
    Game {
        cameras: Cameras::from_vfs(&vfs, *library.chase1_params(env), env).expect("the numbers"),
        world,
        source,
        keys,
        first,
    }
}

fn call(s: &mut Session, name: &str, params: serde_json::Value) {
    let done = s.call(Caller::Person, name, params);
    done.unwrap_or_else(|e| panic!("{name}: {e}"));
}

/// Somebody at the wheel, before the first update.
fn at_the_wheel(g: &Game, camera: CarCamera) -> Session {
    let mut s = Session::default();
    let env = g.world.car.car;
    let race = Race::new(g.source, env, g.cameras.near, None);
    let mut race = race.expect("a race");
    race.grounds[0] = Ground::Ready(g.world.clone());
    race.cameras = g.cameras;
    s.open_race(Some(race));
    let camera = serde_json::to_value(camera).expect("a name");
    call(&mut s, "camera.choose", json!({ "camera": camera }));
    call(&mut s, "drive.start", json!({}));
    while s.state().drive.wheel().is_none() {
        s.advance(0.0, crate::Report::default());
        s.start_jobs();
    }
    s
}

fn wheel(s: &Session) -> &Wheel {
    s.state().drive.wheel().expect("somebody drives")
}

const DRIVES: [(&str, &str, &str, CarCamera); 4] = [
    (
        "StadiumB3-camera-near",
        "StadiumB3-finish",
        "sta/easy/2",
        CarCamera::Near,
    ),
    (
        "StadiumB3-camera-bumper",
        "StadiumB3-finish",
        "sta/easy/2",
        CarCamera::Bumper,
    ),
    (
        "StadiumB3-camera-far",
        "StadiumB3-finish",
        "sta/easy/2",
        CarCamera::Far,
    ),
    (
        "DesertC3-camera-bumper",
        "DesertC3-finish",
        "des/medium/2",
        CarCamera::Bumper,
    ),
];

/// The camera that SELECT had chosen in this step: pressed in step 60 for the bumper, and in 90 once more for the far one.
fn chosen(camera: CarCamera, step: usize) -> CarCamera {
    match (camera, step) {
        (CarCamera::Near, _) | (_, ..60) => CarCamera::Near,
        (CarCamera::Far, 90..) => CarCamera::Far,
        _ => CarCamera::Bumper,
    }
}

/// Whether all that the log has of a step is ours, too.
fn is_same(row: &Row, rig: &Rig, ours: &Shot) -> bool {
    // In the step of the finish the camera there has the whole share already, and the picture is still the last one's.
    let share = rig.finished.is_some() || row.share == ours.share;
    let is_main = match rig.finished {
        Some(1..) => row.main == "finish",
        _ if ours.on_board => row.main == "bumper",
        _ => ["near", "far"].contains(&row.main.as_str()),
    };
    share && is_main && matrix(ours) == row.matrix && ours.fov == row.fov && rig.wider == row.wider
}

#[derive(Default)]
struct Count {
    same: usize,
    others: Vec<(Row, Shot)>,
}

impl Count {
    fn add(&mut self, row: &Row, rig: &Rig, cameras: &Cameras, camera: CarCamera) {
        let ours = rig.shot(cameras, camera);
        if is_same(row, rig, &ours) {
            self.same += 1;
        } else {
            self.others.push((row.clone(), ours));
        }
    }

    /// The largest difference of a place, in 4096ths of a u, and of a direction.
    fn apart(&self) -> [i32; 2] {
        let mut most = [0; 2];
        for (row, ours) in &self.others {
            for (i, (a, b)) in matrix(ours).iter().zip(&row.matrix).enumerate() {
                let far = (0..3).map(|k| (a[k] - b[k]).abs()).max().unwrap_or(0);
                most[i.min(1)] = most[i.min(1)].max(far);
            }
        }
        most
    }

    fn steps(&self) -> Vec<usize> {
        self.others.iter().map(|(r, _)| r.step).collect()
    }
}

/// Eye, directions, field of view, widening, share and active camera in every step of four drives, to the bit, by all ways that lead a camera
/// here: somebody at the wheel; the moments that the sounds go by; and the same drive as a ghost with buttons, with all that the camera does by
/// itself switched on.
///
/// One difference belongs to the game's past, which is not in these drives: at the start of the race only the chosen camera is set back
/// (`raceTrackResetToStart`). Here that was the near one, so the far one still looks where it did before, 2 of 4096 to the side, until the car turns.
/// Given the same leftover, ours is the same in those steps, too.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn every_step_is_the_real_games() {
    let folder = variable("TMDS_EMULATOR_TRACES");
    let mut sum = [0; 3];
    for (name, log, track, camera) in DRIVES {
        let g = game(&folder, log, track);
        let rows = rows(&folder.join("pictures").join(name));
        let env = g.world.car.car;
        let habits = Habits::DRIVING;

        let motion = Motion::from_buttons(&g.world, &tmds_sim::RunStart::default(), &g.keys);
        let mut by_moments = Rig::behind(&g.cameras, &habits, motion.start);
        // What was left over in the game's far camera, given to one of ours: then nothing differs any more.
        let is_far = camera == CarCamera::Far;
        if is_far {
            by_moments.far_forward[0] = -2;
        }

        let mut drive = tmds_sim::Drive::new(g.world.clone(), tmds_sim::RunStart::default());
        drive.extend(&g.keys).expect("room");
        while drive.advance(1000).left > 0 && drive.progress().stop.is_none() {}
        let ghost = drive.header().to_file(drive.records());
        let ghost = tmds_core::ghosts::Ghost::decode(&ghost).expect("a ghost");
        let watched = Watched {
            driver: std::sync::Arc::new(Driver::new(ghost, None)),
            motion: Some(std::sync::Arc::new(motion.clone())),
        };
        let mut chase = Chase::new(g.cameras);

        let mut s = at_the_wheel(&g, camera);
        let (mut wheels, mut moments, mut ghosts) =
            (Count::default(), Count::default(), Count::default());
        let (mut update, mut after_the_race, mut finish) = (0, 0, None);
        for row in &rows {
            let mut is_over = row.frame != row.step;
            while !is_over && update <= g.first + row.step {
                let b = g.keys[update];
                let hold = json!({
                    "left": b.has(Buttons::LEFT), "right": b.has(Buttons::RIGHT),
                    "accelerate": b.has(Buttons::ACCELERATE), "brake": b.has(Buttons::BRAKE),
                    "down": b.has(Buttons::DOWN),
                });
                call(&mut s, "drive.hold", hold);
                let before = wheel(&s).step_now();
                call(&mut s, "drive.step", json!({ "steps": 1 }));
                // In its last step the game shows the replay already.
                let w = wheel(&s);
                is_over = w.step_now() == before || w.status() == Status::Over;
                if let Some(m) = motion.moments.get(update).filter(|_| !is_over) {
                    by_moments = by_moments.after(&g.cameras, &habits, m);
                }
                update += 1;
            }
            if is_over {
                after_the_race += 1;
                continue;
            }
            let camera = chosen(camera, row.step);
            // The game takes no SELECT while two cameras are shown, nor on board of a loop, nor after the finish.
            let rig = wheel(&s).rig(false);
            let is_still = rig.finished.is_some();
            if camera != CarCamera::Bumper {
                assert_eq!(rig.can_change(), !is_still && row.share == 0, "{row:?}");
            }
            wheels.add(row, wheel(&s).rig(false), &g.cameras, camera);
            moments.add(row, &by_moments, &g.cameras, camera);
            let record = wheel(&s).step_now();
            if record >= 0 && (record as usize) < watched.driver.ghost.records().len() {
                let rig = chase.rig(&watched, habits, record).expect("a ghost");
                ghosts.add(row, &rig, &g.cameras, camera);
            }
            if finish.is_none() && wheel(&s).rig(false).finished.is_some() {
                finish = Some(row.step);
            }
        }
        let all = [
            ("wheel", &wheels),
            ("moments", &moments),
            ("ghost", &ghosts),
        ];
        println!(
            ">> {name} ({}): finish in step {finish:?}, {after_the_race} steps after the race",
            env.name()
        );
        for (i, (way, c)) in all.iter().enumerate() {
            let steps = c.steps();
            println!(
                ">>   {way}: {} the same, {} not: {:?} to {:?}, by up to {:?}",
                c.same,
                steps.len(),
                steps.first(),
                steps.last(),
                c.apart()
            );
            if let Some((row, ours)) = c.others.first() {
                println!(">>     {row:?}\n>>     {ours:?}");
            }
            sum[i] += c.same;
        }
        assert!(after_the_race <= 10 && finish.is_some());
        assert!(moments.others.is_empty());
        for c in [&wheels, &ghosts] {
            let steps = c.steps();
            assert!(is_far || steps.is_empty(), "{name}: {steps:?}");
            assert!(steps.iter().all(|s| (90..=220).contains(s)), "{steps:?}");
            assert!(c.apart()[0] <= 14 && c.apart()[1] <= 2, "{:?}", c.apart());
            assert!(c.same > 1900);
        }
    }
    println!(
        ">> the same: at the wheel {}, by moments {}, as a ghost {}",
        sum[0], sum[1], sum[2]
    );
}
