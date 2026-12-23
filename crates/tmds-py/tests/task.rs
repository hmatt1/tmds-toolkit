//! The task (`docs/studio/training.md` 4) on the made-up track, and with `TMDS_ROM` on the 90 races. None of it needs Python.

use std::sync::Arc;

use tmds_core::ghosts::Ghost;
use tmds_py::cars::{ACTIONS, Car, Cars, End, Out, Task, Which};
use tmds_py::course::{Course, LineFrom, MADE_UP};
use tmds_py::line::Counts;
use tmds_py::observe::OBSERVATION;
use tmds_sim::ghost::{About, Extra, Verdict, read_extra};
use tmds_sim::{Buttons, State};

const GOLD: LineFrom = LineFrom::Medal(2);

fn task(course: &Course) -> Task {
    Task {
        actions: ACTIONS.to_vec(),
        updates: 4,
        time_limit_s: course.seconds * 2.5 + 10.0,
        stuck_s: 5.0,
        lost_m: 40.0,
        reward_per_m: 0.1,
        reward_finish: 10.0,
        random_start: 0,
    }
}

fn made_up() -> Arc<Course> {
    Arc::new(Course::load(MADE_UP, None, &GOLD).unwrap())
}

/// Cars with room for what comes out of a decision.
struct Batch {
    cars: Cars,
    observations: Vec<f32>,
    rewards: Vec<f32>,
    ends: Vec<u8>,
}

impl Batch {
    fn new(course: &Arc<Course>, n: usize, task: Task, threads: usize) -> Self {
        let cars = Cars::new(Arc::clone(course), n, task, threads).unwrap();
        let mut b = Self {
            cars,
            observations: vec![0.0; n * OBSERVATION],
            rewards: vec![0.0; n],
            ends: vec![0; n],
        };
        b.cars.reset(&vec![true; n], &mut b.observations);
        b
    }

    fn decide(&mut self, actions: &[i64], skip: &[bool]) {
        let out = Out {
            observations: &mut self.observations,
            rewards: &mut self.rewards,
            ends: &mut self.ends,
        };
        self.cars.decide(actions, skip, out);
    }

    /// For one car.
    fn act(&mut self, action: i64) -> &Car {
        self.decide(&[action], &[false]);
        &self.cars.list[0]
    }
}

/// Which way to go, from what an agent sees: towards the line 20 m ahead, `aside` m to its left, not faster than a turn allows.
fn follow(o: &[f32], aside: f32) -> i64 {
    let ahead = |k: usize| (o[26 + 3 * k], o[27 + 3 * k]);
    let (forward, left) = ahead(3);
    let left = left + aside / 20.0;
    let steer = if left > 0.08 * forward.abs() || forward < 0.0 {
        0
    } else if left < -0.08 * forward.abs() {
        2
    } else {
        1
    };
    let speed = o[0] * 50.0;
    // How much the way 40 m ahead bends.
    let bend = (ahead(5).1 + aside / 40.0).abs();
    let wanted = 38.0 - 45.0 * bend;
    steer
        + if speed > wanted + 4.0 {
            6
        } else if speed > wanted {
            3
        } else {
            0
        }
}

#[test]
fn the_line_of_the_made_up_track() {
    let c = made_up();
    let what: Vec<Counts> = c.line.gates.iter().map(|g| g.what).collect();
    assert_eq!(what, [Counts::Checkpoint(1), Counts::Finish]);
    let finish = c.line.finish_m();
    assert!((400.0..550.0).contains(&finish), "{finish}");
    // The points are a metre apart, and each is its own nearest place.
    for (i, p) in c.line.points().iter().enumerate() {
        let (at, far) = c.line.nearest(*p, i as f32 + 3.0);
        assert!(
            (at - i as f32).abs() < 0.01 && far < 0.01,
            "{i}: {at} {far}"
        );
    }
}

#[test]
fn a_driver_who_steers_by_the_observation_finishes_and_his_ghost_is_the_same_drive() {
    let course = made_up();
    let mut b = Batch::new(&course, 1, task(&course), 1);
    let begin = b.cars.list[0].progress_m;
    let mut sum = 0.0;
    let mut kmh = Vec::new();
    while b.ends[0] == 0 {
        let action = follow(&b.observations, 0.0);
        b.act(action);
        kmh.push(b.cars.list[0].kmh());
        sum += b.rewards[0];
        assert!(b.observations.iter().all(|o| o.abs() <= 5.0));
    }
    let car = &b.cars.list[0];
    assert_eq!(b.ends[0], End::Finished as u8);
    // The whole reward is the way made good, and 10.
    let whole = (course.line.finish_m() - begin) * 0.1 + 10.0;
    assert!((sum - whole).abs() < 0.01, "{sum} {whole}");
    assert!((car.episode_reward - sum).abs() < 1e-3);
    eprintln!(
        "finish time {:.2} s",
        car.finish_time.unwrap() as f32 / 4096.0
    );

    // As a file, and read again as any ghost.
    let file = b.cars.ghost(0, Which::Current, &About::default()).unwrap();
    assert_eq!(
        b.cars.ghost(0, Which::Fastest, &About::default()).unwrap(),
        file
    );
    let ghost = Ghost::decode(&file).unwrap();
    assert_eq!(ghost.header().finish_time as i32, car.finish_time.unwrap());
    // The speedometer shows what it shows when the game follows this ghost. The last decision was not driven to its end.
    kmh.pop();
    for (i, shown) in kmh.iter().enumerate() {
        assert_eq!(ghost.speed_kmh(4 * (i + 1)), Some(*shown));
    }
    let Extra::Good(block) = read_extra(&file, &ghost) else {
        panic!("no buttons in the ghost");
    };
    assert!(block.driven_by_program());
    let mut again = block.drive(course.world.clone()).unwrap();
    again.advance(usize::MAX);
    assert_eq!(block.compare(&again, &ghost, &file), Verdict::Same);
    // It is still there after the next episode has begun.
    let finish = car.finish_time;
    b.decide(&[0], &[true]);
    assert_eq!((b.rewards[0], b.ends[0]), (0.0, 0));
    assert_eq!(b.cars.list[0].ended().finish_time, finish);
    assert_eq!(
        b.cars.ghost(0, Which::Ended, &About::default()).unwrap(),
        file
    );
}

/// Also those that ended otherwise, or have not ended: each is driven again, and has to come to the same state.
#[test]
fn every_kind_of_episode_becomes_a_ghost() {
    let course = made_up();
    let own = Task {
        random_start: 10,
        ..task(&course)
    };
    let mut b = Batch::new(&course, 24, own, 0);
    let mut skip = vec![false; 24];
    let mut kinds = [0; 6];
    let mut best: Vec<Option<(i32, Vec<u8>)>> = vec![None; 24];
    for k in 0..700i64 {
        let actions: Vec<i64> = (0..24)
            .map(|i| match i % 3 {
                0 => follow(&b.observations[i * OBSERVATION..][..OBSERVATION], 0.0),
                1 => 4,
                _ => (k / 11 + i as i64) % 9,
            })
            .collect();
        b.decide(&actions, &skip);
        for i in (0..24).filter(|&i| b.ends[i] != 0 && !skip[i]) {
            kinds[b.ends[i] as usize] += 1;
            let file = b.cars.ghost(i, Which::Current, &About::default()).unwrap();
            if b.ends[i] == End::Finished as u8 {
                let time = b.cars.list[i].finish_time.unwrap();
                if best[i].as_ref().is_none_or(|(t, _)| time < *t) {
                    best[i] = Some((time, file));
                }
            }
        }
        skip = b.ends.iter().map(|&e| e != 0).collect();
    }
    assert!(
        kinds[End::Finished as usize] > 0
            && kinds[End::Lost as usize] > 0
            && kinds[End::Stuck as usize] > 0,
        "{kinds:?}"
    );
    let ghost = |b: &Batch, i, which| b.cars.ghost(i, which, &About::default());
    let before = ghost(&b, 0, Which::Ended).unwrap();
    for (i, best) in best.iter().enumerate() {
        ghost(&b, i, Which::Ended).unwrap();
        if b.cars.list[i].current().decisions > 0 {
            ghost(&b, i, Which::Current).unwrap();
        }
        // The fastest one is kept, however many came after it.
        assert_eq!(
            ghost(&b, i, Which::Fastest).ok().as_ref(),
            best.as_ref().map(|b| &b.1)
        );
    }
    // A state that these buttons do not lead to is noticed, though no finish time says so.
    let i = (0..24)
        .find(|&i| {
            b.cars.list[i].current().decisions > 0 && b.cars.list[i].current().end == End::None
        })
        .unwrap();
    b.cars.list[i].state.car.body.position[0] += 1;
    let e = ghost(&b, i, Which::Current).unwrap_err();
    assert!(e.contains("not the same"), "{e}");
    assert_eq!(ghost(&b, 0, Which::Ended).unwrap(), before);
}

/// What the cars do is what `tmds_sim` does with the same buttons.
#[test]
fn an_episode_is_single_steps() {
    let course = made_up();
    let mut b = Batch::new(&course, 64, task(&course), 0);
    for k in 0..200i64 {
        let actions: Vec<i64> = (0..64).map(|i| (i * 7 + k / 9 * (i + 1)) % 9).collect();
        b.decide(&actions, &[false; 64]);
    }
    let mut compared = 0;
    for (i, car) in b.cars.list.iter().enumerate() {
        let mut state = course.world.start(Buttons::NONE);
        let (told, buttons) = b.cars.episode(i, Which::Current).unwrap();
        for held in std::iter::repeat_n(Buttons::NONE, 181)
            .chain(buttons.iter().flat_map(|b| std::iter::repeat_n(*b, 4)))
        {
            tmds_sim::step(&course.world, &mut state, held, &mut ()).unwrap();
            compared += 1;
        }
        if told.end != End::Finished {
            assert_eq!(state, car.state);
        }
    }
    assert!(compared > 50_000, "{compared}");
}

#[test]
fn threads_and_the_number_of_cars_change_nothing() {
    let course = made_up();
    let random = Task {
        random_start: 20,
        ..task(&course)
    };
    let run = |n: usize, threads: usize| -> Vec<(State, Vec<u32>)> {
        let mut b = Batch::new(&course, n, random.clone(), threads);
        b.cars.seed(5);
        b.cars.reset(&vec![true; n], &mut b.observations);
        let mut skip = vec![false; n];
        for k in 0..400 {
            let actions: Vec<i64> = (0..n as i64).map(|i| (i + k / 7) % 9).collect();
            b.decide(&actions, &skip);
            skip = b.ends.iter().map(|&e| e != 0).collect();
        }
        let seen = b.observations.chunks(OBSERVATION);
        b.cars
            .list
            .iter()
            .zip(seen)
            .map(|(c, o)| (c.state, o.iter().map(|v| v.to_bits()).collect()))
            .collect()
    };
    let all = run(90, 1);
    assert_eq!(all, run(90, 16));
    assert_eq!(all[..10], run(10, 3));
    assert_ne!(all[0].0, all[9].0, "chance does nothing");
}

/// Past the checkpoint on the grass: nothing is earned behind it until the race has counted it.
#[test]
fn a_shortcut_past_a_checkpoint_earns_nothing() {
    let course = made_up();
    let gate = course.line.gates[0].at_m;
    let mut b = Batch::new(&course, 1, task(&course), 1);
    let mut furthest: f32 = 0.0;
    for _ in 0..600 {
        let at = b.cars.list[0].at_m;
        let aside = if (gate - 45.0..gate + 60.0).contains(&at) {
            22.0
        } else {
            0.0
        };
        let action = follow(&b.observations, aside);
        b.act(action);
        let car = &b.cars.list[0];
        furthest = furthest.max(car.at_m);
        assert!(car.progress_m <= gate);
        assert_eq!(car.state.race.checkpoints_passed, 0);
        if b.ends[0] != 0 {
            break;
        }
    }
    assert!(
        furthest > gate + 30.0,
        "it did not get past: {furthest} of {gate}"
    );
    assert_eq!(b.ends[0], End::Stuck as u8);
}

/// Back and forth, and put back to the checkpoint: the sum is always the way made good.
#[test]
fn going_back_costs_what_going_forward_gave() {
    let course = made_up();
    let gate = course.line.gates[0].at_m;
    let mut own = task(&course);
    own.actions.push(Buttons::RESPAWN);
    own.stuck_s = 1000.0;
    own.time_limit_s = 1000.0;
    let mut b = Batch::new(&course, 1, own, 1);
    let begin = b.cars.list[0].progress_m;
    let mut sum = 0.0;
    let mut most: f32 = 0.0;
    // Forward, then backwards for a while, then on.
    for k in 0..150 {
        let action = if (60..110).contains(&k) { 7 } else { 1 };
        b.act(action);
        sum += b.cars.list[0].gained_m;
        most = most.max(b.cars.list[0].progress_m);
    }
    let car = &b.cars.list[0];
    assert!((sum - (car.progress_m - begin)).abs() < 0.01);

    let mut b = Batch::new(&course, 1, b.cars.task.clone(), 1);
    while b.cars.list[0].progress_m < gate + 40.0 {
        let action = follow(&b.observations, 0.0);
        b.act(action);
        assert_eq!(b.ends[0], 0);
    }
    let before = b.cars.list[0].progress_m;
    let car = b.act(9);
    assert_eq!(car.state.race.respawn_count, 1);
    assert!(
        (car.progress_m - gate).abs() < 8.0,
        "{} {gate}",
        car.progress_m
    );
    assert!((car.gained_m - (car.progress_m - before)).abs() < 1e-3);
    assert!(b.rewards[0] < -3.0);
    // And it can go on from there.
    while b.ends[0] == 0 {
        let action = follow(&b.observations, 0.0);
        b.act(action);
    }
    assert_eq!(b.ends[0], End::Finished as u8);
    let ghost = b.cars.ghost(0, Which::Current, &About::default()).unwrap();
    assert!(Ghost::decode(&ghost).is_ok());
}

#[test]
fn the_other_ends() {
    let course = made_up();
    // Doing nothing.
    let mut b = Batch::new(&course, 1, task(&course), 1);
    let mut n = 0;
    while b.ends[0] == 0 {
        b.act(4);
        n += 1;
    }
    assert_eq!((b.ends[0], n), (End::Stuck as u8, 75));
    assert!(End::Stuck.is_terminated() && !End::Stuck.is_truncated());
    assert!(End::TimeLimit.is_truncated() && !End::TimeLimit.is_terminated());
    // Straight on, away from the road.
    let mut b = Batch::new(&course, 1, task(&course), 1);
    while b.ends[0] == 0 {
        b.act(1);
    }
    assert_eq!(b.ends[0], End::Lost as u8);
    assert!(b.cars.list[0].distance_m > 40.0);
    // Time.
    let short = Task {
        time_limit_s: 1.0,
        ..task(&course)
    };
    let mut b = Batch::new(&course, 1, short, 1);
    let mut n = 0;
    while b.ends[0] == 0 {
        b.act(1);
        n += 1;
    }
    assert_eq!((b.ends[0], n), (End::TimeLimit as u8, 15));
}

#[test]
fn what_cannot_be_a_task_is_refused() {
    let course = made_up();
    let refused = |change: fn(&mut Task)| {
        let mut t = task(&course);
        change(&mut t);
        Cars::new(Arc::clone(&course), 1, t, 1).err().unwrap()
    };
    assert!(refused(|t| t.actions.clear()).contains("an action"));
    assert!(refused(|t| t.actions[0] = Buttons::LEFT | Buttons::RIGHT).contains("together"));
    let load = |name: &str, line: &LineFrom| Course::load(name, None, line).err().unwrap();
    assert!(load("sta/easy/0", &GOLD).contains("your own ROM"));
    // A line that misses the checkpoint.
    let short = LineFrom::Points(vec![[160.0, 0.0, 96.0], [160.0, 0.0, 200.0]]);
    assert!(load(MADE_UP, &short).contains("does not reach the finish"));
}

/// The numbers behind `-v1` in the environments' names: when this fails, either a mistake has slipped in, or the version has to go up.
#[test]
fn version_1_gives_these_numbers() {
    let course = made_up();
    let random = Task {
        random_start: 10,
        ..task(&course)
    };
    let mut b = Batch::new(&course, 9, random, 0);
    let mut h = 0u64;
    let mut skip = vec![false; 9];
    for k in 0..300i64 {
        let actions: Vec<i64> = (0..9)
            .map(|i| {
                let own = &b.observations[i * OBSERVATION..][..OBSERVATION];
                if i < 3 {
                    follow(own, i as f32)
                } else {
                    (k / (i as i64 + 2) + i as i64) % 9
                }
            })
            .collect();
        b.decide(&actions, &skip);
        skip = b.ends.iter().map(|&e| e != 0).collect();
        let ends = b.ends.iter().map(|&e| u32::from(e));
        for bits in b
            .observations
            .iter()
            .chain(&b.rewards)
            .map(|v| v.to_bits())
            .chain(ends)
        {
            h = (h.rotate_left(5) ^ u64::from(bits)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
    assert_eq!(h, 0x2A0F_BE11_1FB8_3CD6, "{h:#x}");
}

// ---- with the game ----

fn rom() -> Vec<u8> {
    std::fs::read(std::env::var_os("TMDS_ROM").expect("TMDS_ROM is not set")).unwrap()
}

fn races() -> Vec<String> {
    use tmds_core::tracks::{TrackKind, TrackSource};
    let all = TrackSource::with_track_table().into_iter();
    all.filter(|s| s.kind == TrackKind::Race)
        .map(|s| s.name())
        .collect()
}

/// Every race has a line from each medal's ghost that passes all checkpoints of all laps, but for the one file that is damaged
/// (`docs/formats/ghosts.md` 3.4). Gold's, followed place by place up to the finish, makes progress all the way: through loops, jumps,
/// crossings and laps. The others also hit walls and back up, where the line lies on itself.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_lines_of_the_90_races() {
    let rom = rom();
    let races = races();
    assert_eq!(races.len(), 90);
    let (mut laps, mut longest) = (0, 0.0f32);
    for name in &races {
        for medal in 0..3 {
            let c = Course::load(name, Some(&rom), &LineFrom::Medal(medal));
            if (name.as_str(), medal) == ("ral/extreme/0", 1) {
                assert!(c.is_err());
                continue;
            }
            let c = c.unwrap();
            let track = &c.world.track;
            let checkpoints = track.triggers.iter().filter(|t| t.is_checkpoint()).count();
            let per_lap = checkpoints + usize::from(track.multilap);
            let wanted = if track.multilap {
                per_lap * c.world.laps() as usize
            } else {
                checkpoints + 1
            };
            assert_eq!(c.line.gates.len(), wanted, "{name}, medal {medal}");
            laps += usize::from(track.multilap && medal == 2);
            longest = longest.max(c.line.finish_m());
            if medal < 2 {
                continue;
            }
            // As a car would be found that drives there, a little beside the line.
            let mut at = 0.0;
            let finish = c.line.finish_m() as usize;
            for (i, p) in c.line.points()[..finish].iter().enumerate().step_by(4) {
                let beside = [p[0] + 1.5, p[1] + 0.5, p[2] - 1.5];
                (at, _) = c.line.nearest(beside, at);
                assert!((at - i as f32).abs() < 9.0, "{name}: {at} at {i}");
            }
        }
    }
    eprintln!("{laps} races with laps, the longest line {longest} m");
}
