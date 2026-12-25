//! The kit (`docs/studio/training-environment.md`) on the made-up track. None of it needs Python or the game.

use tmds_core::ghosts::Ghost;
use tmds_py::cars::{ACTIONS, Asked, Began, Cars, End, Ended, Out, Picked, Which, fingerprint};
use tmds_py::course::MADE_UP;
use tmds_py::episode::Given;
use tmds_py::keep::Keeper;
use tmds_py::kit::{CATALOGUE, Group, KIT_VERSION, Kit, LIMIT, UPDATES_PER_S};
use tmds_py::setup::{Setup, Start};
use tmds_py::tree::{add, dot, plain, times};
use tmds_sim::ghost::{About, Extra, Verdict, read_extra};
use tmds_sim::pack::{MAX_FILE, Pack, Training};
use tmds_sim::{Buttons, State};

const CLOSER: usize = 0;

/// A part with its usual settings, but for these.
fn part(group: Group, name: &str, other: &[(&str, f64)]) -> Picked {
    let entry = CATALOGUE
        .iter()
        .find(|e| e.group == group && e.name == name)
        .unwrap();
    let value = |s: &(&str, f64, &str)| other.iter().find(|o| o.0 == s.0).map_or(s.1, |o| o.1);
    for o in other {
        assert!(
            entry.settings.iter().any(|s| s.0 == o.0),
            "{name} has no {}",
            o.0
        );
    }
    Picked {
        name: name.into(),
        settings: entry.settings.iter().map(value).collect(),
    }
}
fn sees(name: &str) -> Picked {
    part(Group::Sees, name, &[])
}
fn pays(name: &str) -> Picked {
    part(Group::Pays, name, &[])
}
fn ends(name: &str, seconds: f64) -> Picked {
    part(Group::Ends, name, &[("seconds", seconds)])
}

fn asked() -> Asked {
    Asked {
        actions: ACTIONS.to_vec(),
        steps: 4,
        vary_s: 0.0,
        look_ahead_s: 7.0,
        distances: 1,
        keep_s: 0.0,
        sees: vec![sees("car"), sees("compass"), sees("lidar")],
        critic: vec![],
        pays: vec![pays("closer"), pays("finish")],
        ends: vec![ends("stuck", 5.0), ends("time_limit", 60.0)],
    }
}

/// Cars with room for what comes out of a decision.
struct Batch {
    cars: Cars,
    seen: Vec<f32>,
    critic: Vec<f32>,
    paid: Vec<f32>,
    ends: Vec<u8>,
}

impl Batch {
    fn start(n: usize, asked: &Asked, threads: usize, start: &Start) -> Self {
        Self::on(MADE_UP, n, asked, threads, start)
    }
    /// On a race of the game, which `TMDS_ROM` names.
    fn on(track: &str, n: usize, asked: &Asked, threads: usize, start: &Start) -> Self {
        let rom = std::env::var_os("TMDS_ROM").map(Into::into);
        let setup = Setup::new(track, rom, asked, start).unwrap();
        let kit = &setup.kit;
        let (a, b, c) = (
            Kit::width(&kit.sees),
            Kit::width(&kit.critic),
            kit.pays.len(),
        );
        let mut batch = Self {
            cars: Cars::new(setup, n, threads).unwrap(),
            seen: vec![0.0; n * a],
            critic: vec![0.0; n * b],
            paid: vec![0.0; n * c],
            ends: vec![0; n],
        };
        batch.reset(&vec![true; n]);
        batch
    }
    fn new(n: usize, asked: &Asked, threads: usize) -> Self {
        Self::start(n, asked, threads, &Start::Countdown)
    }
    fn reset(&mut self, which: &[bool]) {
        self.cars
            .reset(which, &mut self.seen, &mut self.critic)
            .unwrap();
    }
    fn decide(&mut self, actions: &[i64], begin: &[bool]) {
        let out = Out {
            seen: &mut self.seen,
            critic: &mut self.critic,
            paid: &mut self.paid,
            ends: &mut self.ends,
        };
        self.cars.decide(actions, begin, out).unwrap();
    }
    /// All cars, none begins anew.
    fn act(&mut self, action: impl Fn(&Self, usize) -> i64) {
        let n = self.ends.len();
        let actions: Vec<i64> = (0..n).map(|i| action(self, i)).collect();
        self.decide(&actions, &vec![false; n]);
    }
    fn given(&self) -> Given<'_> {
        self.cars.setup.given().unwrap()
    }
    fn end(&self, i: usize) -> u8 {
        self.ends[i]
    }
}

/// A driver who knows only the distance: towards the place ahead with the least left, not faster than this.
fn follow(b: &Batch, i: usize, most: f32) -> i64 {
    let (g, car) = (b.given(), &b.cars.list[i]);
    let body = &car.state.car.body;
    let (f, l) = (plain(body.forward), plain(body.left));
    let goal = tmds_py::episode::next(g.world, g.way, &car.state).0;
    let far = |side: f32| {
        let place = add(car.place(), add(times(f, 14.0), times(l, side)));
        let on = [place[0], place[1].max(0.2), place[2]];
        g.way.to(goal, on).unwrap_or(1e6)
    };
    let sides = [-14.0, -9.0, -5.0, -2.0, 0.0, 2.0, 5.0, 9.0, 14.0];
    let best = sides
        .into_iter()
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
        .unwrap();
    let steer = if best > 1.0 {
        0
    } else if best < -1.0 {
        2
    } else {
        1
    };
    let speed = dot(plain(car.state.car.velocity), f);
    let most = if steer == 1 { most } else { most * 0.6 };
    steer
        + if speed > most + 3.0 {
            6
        } else if speed > most {
            3
        } else {
            0
        }
}

fn finished() -> Batch {
    let mut b = Batch::new(1, &asked(), 1);
    while b.end(0) == 0 {
        b.act(|b, i| follow(b, i, 18.0));
    }
    assert_eq!(
        b.end(0),
        End::Finished as u8,
        "{:?}",
        b.cars.list[0].to_finish_m
    );
    b
}

#[test]
fn whoever_goes_by_the_distance_finishes_and_is_paid_for_the_way() {
    let mut b = Batch::new(1, &asked(), 1);
    let begin = b.cars.list[0].to_finish_m;
    let (mut closer, mut finish) = (0.0, 0.0);
    while b.end(0) == 0 {
        b.act(|b, i| follow(b, i, 18.0));
        (closer, finish) = (closer + b.paid[0], finish + b.paid[1]);
        assert!(b.seen.iter().all(|o| o.abs() <= LIMIT));
    }
    let car = b.cars.list[0];
    assert_eq!(b.end(0), End::Finished as u8);
    // The terms are apart; together the whole way made good, and 10.
    assert!((closer - begin * 0.1).abs() < 0.6, "{closer} of {begin} m");
    assert_eq!(finish, 10.0);
    assert!(car.took > 0 && car.took <= 4);
    // Going on with it pays nothing more.
    b.act(|_, _| 1);
    assert_eq!(
        (b.paid[0], b.paid[1], b.end(0)),
        (0.0, 0.0, End::Finished as u8)
    );

    // As a file, and read again as any ghost.
    let file = b.cars.ghost(0, Which::Current, &About::default()).unwrap();
    assert_eq!(
        b.cars.ghost(0, Which::Fastest, &About::default()).unwrap(),
        file
    );
    let ghost = Ghost::decode(&file).unwrap();
    assert_eq!(ghost.header().finish_time as i32, car.finish_time.unwrap());
    let Extra::Good(block) = read_extra(&file, &ghost) else {
        panic!("no buttons in the ghost");
    };
    assert!(block.driven_by_program());
    let mut again = block.drive(b.given().world.clone()).unwrap();
    again.advance(usize::MAX);
    assert_eq!(block.compare(&again, &ghost, &file), Verdict::Same);
    // It is still there after the next try has begun.
    b.decide(&[0], &[true]);
    assert_eq!((b.paid[0], b.end(0)), (0.0, 0));
    assert_eq!(
        b.cars.ghost(0, Which::Ended, &About::default()).unwrap(),
        file
    );
}

/// A training's tries in one file, handed over while they are still current and after the next one has begun. Every one drives the same again.
#[test]
fn tries_go_into_a_pack_and_come_back() {
    let mut a = asked();
    a.vary_s = 0.7;
    a.ends = vec![ends("stuck", 2.0), ends("time_limit", 40.0)];
    let n = 24;
    let mut b = Batch::new(n, &a, 0);
    let training = Training {
        number: 9,
        name: None,
    };
    let common = b.cars.common(About::default(), training).unwrap();
    let mut keeper = Keeper::new(common, 1000, MAX_FILE).unwrap();
    let mut begin = vec![false; n];
    let mut ended = 0;
    for k in 0..900i64 {
        let actions: Vec<i64> = (0..n)
            .map(|i| match i % 3 {
                0 => follow(&b, i, 15.0 + i as f32 * 0.2),
                _ => (k / 7 + i as i64) % 9,
            })
            .collect();
        b.decide(&actions, &begin);
        let mut told: Vec<Ended> = (0..n)
            .filter(|&i| b.ends[i] != 0 && !begin[i])
            .map(|i| Ended {
                car: i,
                which: Which::Current,
                decisions: k as u64 * n as u64,
                points: b.paid[i],
                to_finish_m: b.cars.list[i].to_finish_m,
                end: b.ends[i],
            })
            .collect();
        ended += told.len();
        if k % 2 == 0 {
            b.cars.keep(&mut keeper, &told).unwrap();
            begin = b.ends.iter().map(|&e| e != 0).collect();
        } else {
            let mask: Vec<bool> = b.ends.iter().map(|&e| e != 0).collect();
            b.reset(&mask);
            told.iter_mut().for_each(|t| t.which = Which::Ended);
            b.cars.keep(&mut keeper, &told).unwrap();
            begin = vec![false; n];
        }
    }
    assert_eq!(keeper.count(), (ended, ended as u32));
    let file = keeper.file().unwrap();
    let pack = Pack::read(&file).unwrap();
    let world = b.given().world;
    assert_eq!(pack.common().fits(world), Ok(()));
    let mut finished = 0;
    for (i, row) in pack.rows().iter().enumerate() {
        let mut drive = pack.drive(i, world.clone()).unwrap();
        drive.advance(usize::MAX);
        assert!(pack.is_same(i, &drive), "{row:?}");
        finished += usize::from(row.finish_time.is_some());
    }
    assert!(
        finished > 5 && ended > finished + 20,
        "{finished} of {ended}"
    );
    // A second's worth of buttons is a few bytes.
    let seconds: u32 = pack.rows().iter().map(|r| r.updates / 60).sum();
    let bytes = file.len() - 44 * ended;
    assert!(bytes < 16 * seconds as usize, "{bytes} for {seconds} s");
}

/// Each try is driven again and has to come to the same state, however it ended; and the fastest is kept.
#[test]
fn every_kind_of_try_becomes_a_ghost() {
    let mut a = asked();
    a.vary_s = 0.7;
    a.ends = vec![
        ends("stuck", 5.0),
        ends("time_limit", 40.0),
        ends("off_track", 8.0),
    ];
    let n = 24;
    let mut b = Batch::new(n, &a, 0);
    let mut begin = vec![false; n];
    let mut kinds = [0; 8];
    let mut best: Vec<Option<(i32, Vec<u8>)>> = vec![None; n];
    let ghost = |b: &Batch, i, which| b.cars.ghost(i, which, &About::default());
    for k in 0..1100i64 {
        let actions: Vec<i64> = (0..n)
            .map(|i| match i % 4 {
                0 => follow(&b, i, 15.0 + i as f32 * 0.2),
                1 => 4,
                2 => 1,
                _ if i < 8 => follow(&b, i, 5.0),
                _ => (k / 11 + i as i64) % 9,
            })
            .collect();
        b.decide(&actions, &begin);
        for i in (0..n).filter(|&i| b.ends[i] != 0 && !begin[i]) {
            kinds[usize::from(b.ends[i])] += 1;
            let file = ghost(&b, i, Which::Current).unwrap();
            if b.ends[i] == End::Finished as u8 {
                let time = b.cars.list[i].finish_time.unwrap();
                if best[i].as_ref().is_none_or(|(t, _)| time < *t) {
                    best[i] = Some((time, file));
                }
            }
        }
        begin = b.ends.iter().map(|&e| e != 0).collect();
    }
    for end in [End::Finished, End::Stuck, End::TimeLimit, End::OffTrack] {
        assert!(kinds[end as usize] > 0, "{kinds:?}");
    }
    for (i, best) in best.iter().enumerate() {
        ghost(&b, i, Which::Ended).unwrap();
        assert_eq!(
            ghost(&b, i, Which::Fastest).ok().as_ref(),
            best.as_ref().map(|b| &b.1)
        );
    }
    // A state that these buttons do not lead to is noticed, though no finish time says so.
    let i = (0..n)
        .find(|&i| b.cars.list[i].current().entries > 0 && b.ends[i] == 0)
        .unwrap();
    b.cars.list[i].state.car.body.position[0] += 1;
    let e = ghost(&b, i, Which::Current).unwrap_err();
    assert!(e.contains("not the same"), "{e}");
    // Nor can one that was only put there.
    b.cars.list[i].began = Began::Placed;
    assert!(
        ghost(&b, i, Which::Current)
            .unwrap_err()
            .contains("put on the road")
    );
}

#[test]
fn what_each_end_is() {
    let one = |ends: Vec<Picked>, action: i64| {
        let mut a = asked();
        a.ends = ends;
        let mut b = Batch::new(1, &a, 1);
        let mut n = 0;
        while b.end(0) == 0 {
            b.act(|_, _| action);
            n += 1;
            assert!(n < 2000);
        }
        (b.end(0), n)
    };
    // Standing for five seconds, 299 updates; a decision has 4.
    assert_eq!(one(vec![ends("stuck", 5.0)], 4), (End::Stuck as u8, 75));
    assert_eq!(
        one(vec![ends("time_limit", 1.0)], 1),
        (End::TimeLimit as u8, 15)
    );
    // Straight on, over the grass. The first of the list that is true counts.
    let (end, _) = one(vec![ends("off_track", 1.0), ends("stuck", 30.0)], 1);
    assert_eq!(end, End::OffTrack as u8);
    assert_eq!(
        one(vec![ends("stuck", 1.0), ends("time_limit", 1.0)], 4).0,
        End::Stuck as u8
    );
    for (end, ended, cut) in [
        (End::None, false, false),
        (End::Finished, true, false),
        (End::Stuck, true, false),
        (End::OffTrack, true, false),
        (End::UpsideDown, true, false),
        (End::TimeLimit, false, true),
        (End::Refused, false, true),
    ] {
        assert_eq!((end.is_ended(), end.is_cut()), (ended, cut), "{end:?}");
    }
}

/// The names in the catalogue, the shapes and the ranges, for all senses at once, whatever the order they were picked in.
#[test]
fn every_sense_is_what_the_catalogue_says() {
    let mut a = asked();
    a.sees = CATALOGUE
        .iter()
        .filter(|e| e.group == Group::Sees)
        .rev()
        .map(|e| sees(e.name))
        .collect();
    a.critic = vec![sees("to_finish"), sees("car")];
    let mut b = Batch::new(6, &a, 0);
    let kit = b.cars.setup.kit.clone();
    let names: Vec<String> = kit.sees.iter().map(|s| s.what.name().to_owned()).collect();
    let order: Vec<&str> = CATALOGUE
        .iter()
        .filter(|e| e.group == Group::Sees)
        .map(|e| e.name)
        .collect();
    assert_eq!(names, order);
    let width = Kit::width(&kit.sees);
    let mut moved = vec![false; width];
    let first = b.seen[..width].to_vec();
    for k in 0..400i64 {
        b.act(|b, i| {
            if i < 3 {
                follow(b, i, 20.0)
            } else {
                (k / 7 + i as i64) % 9
            }
        });
        assert!(b.seen.iter().all(|v| v.abs() <= LIMIT));
        for (m, (a, b)) in moved.iter_mut().zip(first.iter().zip(&b.seen[..width])) {
            *m |= a != b;
        }
    }
    // Every sense changes when one drives.
    for s in &kit.sees {
        let part = &moved[s.at as usize..(s.at + s.width) as usize];
        assert!(part.iter().any(|m| *m), "{:?} never changes", s.what);
        assert_eq!(s.shape.iter().filter(|n| **n > 0).product::<u32>(), s.width);
    }
    // The critic's own row holds the same numbers as the same senses do in the other one.
    let of = |name: &str| kit.sees.iter().find(|s| s.what.name() == name).unwrap();
    let (car, left) = (of("car"), of("to_finish"));
    let row = 2;
    let seen = &b.seen[row * width..][..width];
    let critic = &b.critic[row * 21..][..21];
    assert_eq!(&critic[..20], &seen[car.at as usize..][..20]);
    assert_eq!(critic[20], seen[left.at as usize]);
}

/// The five places of `road` lie on the way to the finish, each as far on as it says: also beyond the checkpoint, where nobody turns round.
#[test]
fn the_road_ahead_leads_to_the_finish() {
    let mut a = asked();
    a.distances = 2;
    a.sees = vec![sees("road")];
    let mut b = Batch::new(1, &a, 1);
    let (mut looked, mut beyond) = (0, 0);
    while b.end(0) == 0 {
        b.act(|b, i| follow(b, i, 18.0));
        let (g, car) = (b.given(), &b.cars.list[0]);
        let body = &car.state.car.body;
        let axes = [plain(body.forward), plain(body.left), plain(body.up)];
        let (goal, rest) = tmds_py::episode::next(g.world, g.way, &car.state);
        let finish = *g.way.order.last().unwrap();
        for (k, metres) in tmds_py::kit::ROAD_M.into_iter().enumerate() {
            let there = &b.seen[3 * k..3 * k + 3];
            let mut place = car.place();
            for (axis, along) in axes.iter().zip(there) {
                place = add(place, times(*axis, along * metres));
            }
            let far = |trigger| g.way.to(trigger, place).unwrap_or(f32::INFINITY);
            let left = (far(goal) + rest).min(far(finish));
            // On grass a metre counts one and a half; and what is left behind a gate counts from its nearest edge, not from where the car drives through.
            let closer = car.to_finish_m - left;
            let least = metres.min(car.to_finish_m) * 0.9 - 17.0;
            assert!(
                closer > least && closer < metres * 1.5 + 17.0,
                "{metres} m on: {closer} m closer"
            );
            looked += 1;
            // Farther on than the checkpoint that is next.
            beyond += usize::from(goal != finish && left < rest - 5.0);
        }
    }
    assert_eq!(b.end(0), End::Finished as u8);
    assert!(looked > 500 && beyond > 10, "{looked} {beyond}");
}

#[test]
fn threads_and_the_number_of_cars_change_nothing() {
    let mut a = asked();
    a.vary_s = 1.4;
    let run = |n: usize, threads: usize| -> Vec<(u64, Vec<u32>)> {
        let mut b = Batch::new(n, &a, threads);
        b.cars.seed(5);
        b.reset(&vec![true; n]);
        let mut begin = vec![false; n];
        for k in 0..400 {
            let actions: Vec<i64> = (0..n as i64).map(|i| (i + k / 7) % 9).collect();
            b.decide(&actions, &begin);
            begin = b.ends.iter().map(|&e| e != 0).collect();
        }
        let width = b.seen.len() / n;
        let seen = b.seen.chunks(width);
        let bits = |o: &[f32]| o.iter().map(|v| v.to_bits()).collect();
        b.cars
            .list
            .iter()
            .zip(seen)
            .map(|(c, o)| (fingerprint(c), bits(o)))
            .collect()
    };
    let all = run(90, 1);
    assert_eq!(all, run(90, 16));
    assert_eq!(all[..10], run(10, 3));
    assert_ne!(all[0].0, all[9].0, "chance does nothing");
}

/// One step at a time, or four: the same buttons give the same drive, the same file, and nearly the same pay.
#[test]
fn a_decision_can_last_a_single_step() {
    let four = finished();
    let (told, buttons) = four.cars.told(0, Which::Current).unwrap();
    let mut a = asked();
    a.steps = 1;
    let mut b = Batch::new(1, &a, 1);
    let mut closer = 0.0;
    for held in &buttons {
        assert_eq!(b.end(0), 0);
        let action = ACTIONS.iter().position(|x| x == held).unwrap() as i64;
        b.act(|_, _| action);
        closer += b.paid[0];
    }
    assert_eq!(b.end(0), End::Finished as u8);
    let car = &b.cars.list[0];
    assert_eq!((car.state, car.finish_time), (told.last, told.finish_time));
    assert_eq!(
        b.cars.ghost(0, Which::Current, &About::default()).unwrap(),
        four.cars
            .ghost(0, Which::Current, &About::default())
            .unwrap()
    );
    assert!((closer - four.cars.setup.first.to_finish_m * 0.1).abs() < 1.0);
}

/// To and fro, and put back to the checkpoint: the sum is always the way made good.
#[test]
fn going_back_costs_what_going_forward_gave() {
    let mut a = asked();
    a.actions.push(Buttons::RESPAWN);
    a.ends = vec![ends("time_limit", 300.0)];
    a.pays.push(pays("checkpoint"));
    let mut b = Batch::new(1, &a, 1);
    let begin = b.cars.list[0].to_finish_m;
    let mut sum = 0.0;
    let mut checkpoints = 0.0;
    for k in 0..150 {
        b.act(|_, _| if (60..120).contains(&k) { 7 } else { 1 });
        sum += b.paid[0];
    }
    assert!((sum - (begin - b.cars.list[0].to_finish_m) * 0.1).abs() < 1e-2);
    let mut b = Batch::new(1, &a, 1);
    let mut sum = 0.0;
    let checkpoint = b.given().way.rest[0];
    while b.cars.list[0].to_finish_m > checkpoint - 40.0 {
        b.act(|b, i| follow(b, i, 18.0));
        (sum, checkpoints) = (sum + b.paid[0], checkpoints + b.paid[2]);
        assert_eq!(b.end(0), 0);
    }
    assert_eq!(checkpoints, 1.0);
    // Put back again and again: what is lost at once is more than a car could drive in that time, so it is taken bit by bit, but all of it.
    for _ in 0..4 {
        let before = b.cars.list[0].to_finish_m;
        b.act(|_, _| 9);
        sum += b.paid[0];
        assert!(b.cars.list[0].to_finish_m > before + 25.0 && (-1.1..-0.9).contains(&b.paid[0]));
        while b.cars.list[0].to_finish_m > checkpoint - 40.0 {
            b.act(|b, i| follow(b, i, 18.0));
            (sum, checkpoints) = (sum + b.paid[0], checkpoints + b.paid[2]);
        }
        let made_good = (begin - b.cars.list[0].to_finish_m) * 0.1;
        assert!((sum - made_good).abs() < 0.1, "{sum} for {made_good}");
    }
    while b.end(0) == 0 {
        b.act(|b, i| follow(b, i, 18.0));
        (sum, checkpoints) = (sum + b.paid[0], checkpoints + b.paid[2]);
    }
    assert_eq!((b.end(0), checkpoints), (End::Finished as u8, 1.0));
    assert!((sum - begin * 0.1).abs() < 0.6, "{sum}");
    assert!(b.cars.ghost(0, Which::Current, &About::default()).is_ok());
}

/// The try ends in the very decision in which much is lost: then all of it is settled at once.
#[test]
fn the_last_decision_settles_what_is_open() {
    let mut a = asked();
    a.actions.push(Buttons::RESPAWN);
    a.ends = vec![ends("time_limit", 300.0)];
    let past = |a: &Asked| {
        let mut b = Batch::new(1, a, 1);
        let checkpoint = b.given().way.rest[0];
        let (mut sum, mut n) = (0.0, 0);
        while b.cars.list[0].to_finish_m > checkpoint - 40.0 {
            b.act(|b, i| follow(b, i, 18.0));
            (sum, n) = (sum + b.paid[CLOSER], n + 1);
        }
        (b, sum, n)
    };
    let (_, _, n) = past(&a);
    a.ends = vec![ends(
        "time_limit",
        f64::from((n + 1) * 4) / f64::from(UPDATES_PER_S),
    )];
    let (mut b, sum, _) = past(&a);
    let begin = b.cars.setup.first.to_finish_m;
    b.act(|_, _| 9);
    assert_eq!(b.end(0), End::TimeLimit as u8);
    let car = &b.cars.list[0];
    let made_good = (begin - car.to_finish_m) * 0.1;
    assert!(b.paid[CLOSER] < -2.5, "{}", b.paid[CLOSER]);
    assert!((sum + b.paid[CLOSER] - made_good).abs() < 0.02);
    assert_eq!(car.unsettled_m(), 0.0);
}

/// What was won too fast is only paid in full at the finish: else a jump in the distances would pay whoever is stuck behind it.
#[test]
fn the_last_decision_does_not_pay_what_was_won_too_fast() {
    let mut a = asked();
    a.ends = vec![ends(
        "time_limit",
        f64::from(41 * 4) / f64::from(UPDATES_PER_S),
    )];
    let mut b = Batch::new(1, &a, 1);
    for _ in 0..40 {
        b.act(|_, _| 1);
    }
    let before = b.cars.list[0].to_finish_m;
    // 60 m ahead on the road, as no car gets there in a decision.
    b.cars.list[0].state.car.body.position[2] += 60 << 12;
    b.act(|_, _| 1);
    let car = &b.cars.list[0];
    assert_eq!(b.end(0), End::TimeLimit as u8);
    assert!(
        before - car.to_finish_m > 40.0,
        "{} {}",
        before,
        car.to_finish_m
    );
    assert!((0.99..1.01).contains(&b.paid[CLOSER]), "{}", b.paid[CLOSER]);
}

/// The number that tells stale kernels fits into torch's signed 64 bits, whatever the source: half of all sums would not.
#[test]
fn the_number_of_the_source_has_63_bits() {
    let mut known = std::collections::HashSet::new();
    for k in 0..200 {
        let n = tmds_py::number_of(&["a source", &format!("of {k}")]);
        assert!(i64::try_from(n).is_ok() && known.insert(n));
    }
    assert!(i64::try_from(tmds_py::SOURCE).is_ok());
}

/// Back where all begin: with a restart, or a respawn before the first checkpoint. Not with a respawn behind it.
#[test]
fn it_is_known_who_goes_back_to_the_start() {
    let mut a = asked();
    a.actions.extend([Buttons::RESPAWN, Buttons::RESTART]);
    let checkpoint = Batch::new(1, &a, 1).given().way.rest[0];
    for (button, behind, wanted) in [
        (9, false, true),
        (10, false, true),
        (9, true, false),
        (10, true, true),
    ] {
        let mut b = Batch::new(1, &a, 1);
        let far = if behind {
            checkpoint - 40.0
        } else {
            checkpoint + 60.0
        };
        while b.cars.list[0].to_finish_m > far {
            b.act(|b, i| follow(b, i, 18.0));
        }
        assert!(!b.cars.list[0].back_at_start);
        b.act(|_, _| button);
        b.act(|_, _| 1);
        assert_eq!(b.cars.list[0].back_at_start, wanted, "{button} {behind}");
        b.reset(&[true]);
        assert!(!b.cars.list[0].back_at_start);
    }
}

/// Neither a restart nor a respawn makes a checkpoint new, and being put back is no driving.
#[test]
fn a_checkpoint_pays_once_and_being_put_back_is_no_driving() {
    let mut a = asked();
    a.actions.extend([Buttons::RESPAWN, Buttons::RESTART]);
    a.ends = vec![ends("time_limit", 300.0)];
    a.pays = vec![pays("checkpoint"), pays("speed")];
    let mut b = Batch::new(1, &a, 1);
    let checkpoint = b.given().way.rest[0];
    let mut points = 0.0;
    for back in [9, 10, 10, 9] {
        while b.cars.list[0].to_finish_m > checkpoint - 40.0 {
            b.act(|b, i| follow(b, i, 18.0));
            points += b.paid[0];
            // 0.01 for each metre: at most 45 m/s here.
            assert!(b.paid[1] < 0.031, "{}", b.paid[1]);
        }
        b.act(|_, _| back);
        assert!(b.paid[1] < 0.031 && b.cars.list[0].to_finish_m > checkpoint - 15.0);
        points += b.paid[0];
    }
    assert_eq!(points, 1.0);
}

/// The same with laps, on a race: the first lap driven twice pays once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_lap_pays_once() {
    let mut a = asked();
    a.actions.push(Buttons::RESTART);
    a.ends = vec![ends("time_limit", 900.0)];
    a.pays = vec![pays("checkpoint")];
    let mut b = Batch::on("sta/easy/0", 1, &a, 1, &Start::Countdown);
    let track = &b.given().world.track;
    let each = track.triggers.len() as f32;
    let mut points = 0.0;
    for (laps, wanted) in [(1, each), (1, each), (2, 2.0 * each)] {
        while b.given().world.laps() - b.cars.list[0].state.race.laps_left < laps {
            b.act(|b, i| follow(b, i, 24.0));
            points += b.paid[0];
            assert_eq!(b.end(0), 0);
        }
        // Every checkpoint of a lap, and its end.
        assert_eq!(points, wanted);
        b.act(|_, _| 9);
        points += b.paid[0];
    }
}

/// How a test begins is the same for every agent, whatever it can do and however often it decides, and each time different.
#[test]
fn beginnings_are_all_different_and_the_same_for_everybody() {
    let mut a = asked();
    a.vary_s = 0.7;
    let setup = |a: &Asked| Setup::new(MADE_UP, None, a, &Start::Countdown).unwrap();
    let (chances, different) = setup(&a).openings(1 << 40, 256).unwrap();
    assert_eq!((chances.len(), different), (256, 256));
    let states = |a: &Asked| -> Vec<State> {
        let mut b = Batch::new(256, a, 0);
        for (car, &chance) in b.cars.list.iter_mut().zip(&chances) {
            car.random = chance;
        }
        b.reset(&[true; 256]);
        b.cars.list.iter().map(|c| c.state).collect()
    };
    let first = states(&a);
    let start = setup(&a).first.state;
    let mut known = std::collections::HashSet::new();
    assert!(
        first
            .iter()
            .all(|s| known.insert(fingerprint(s)) && *s != start)
    );
    // Another agent: two actions, one step for each decision.
    a.actions = vec![Buttons::ACCELERATE, Buttons::RESPAWN];
    a.steps = 1;
    assert!(states(&a) == first);
    assert_eq!(setup(&a).openings(1 << 40, 256).unwrap().0, chances);
    // There are no more than nine ways to begin with a single stretch, and that is said.
    a.vary_s = 0.01;
    let (chances, different) = setup(&a).openings(5, 64).unwrap();
    assert!(
        chances.len() == 64 && (5..=9).contains(&different),
        "{different}"
    );
}

/// A start in the middle of a jump: how far it is, is then the last that was known, never 0.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_try_can_begin_in_mid_air() {
    let mut a = asked();
    a.ends = vec![ends("time_limit", 60.0)];
    let mut b = Batch::on("des/easy/0", 1, &a, 1, &Start::Countdown);
    for _ in 0..330 {
        b.act(|b, i| follow(b, i, 60.0));
    }
    let file = b.cars.ghost(0, Which::Current, &About::default()).unwrap();
    let (mut flying, mut unknown, mut compared) = (0, 0, 0);
    for k in 1..200 {
        let start = Start::Run {
            file: file.clone(),
            at_s: f64::from(k) * 0.1,
            vary_s: 0.0,
        };
        let rom = std::env::var_os("TMDS_ROM").map(Into::into);
        let setup = Setup::new("des/easy/0", rom, &a, &start).unwrap();
        let (car, given) = (&setup.first, setup.given().unwrap());
        flying += i32::from(car.state.car.steps_in_air > 8);
        assert!(car.to_finish_m > 100.0, "{k}");
        // Whether the distances know this place, or the one below it.
        let (goal, place) = (
            tmds_py::episode::next(given.world, given.way, &car.state).0,
            car.place(),
        );
        let below = given.tree.hit(place, [0.0, -1.0, 0.0], 100.0);
        let below = below.and_then(|h| given.way.to(goal, add(place, [0.0, -h.far_m, 0.0])));
        if given.way.to(goal, place).or(below).is_some() || k < 25 {
            continue;
        }
        unknown += 1;
        // Varied from two seconds before on: how far it is then has to be that of where the car is, not of where its beginning was.
        let start = Start::Run {
            file: file.clone(),
            at_s: f64::from(k) * 0.1,
            vary_s: 2.0,
        };
        let earlier = Start::Run {
            file: file.clone(),
            at_s: f64::from(k) * 0.1 - 2.0,
            vary_s: 0.0,
        };
        let varied = Batch::on("des/easy/0", 16, &a, 0, &start);
        let earlier = Batch::on("des/easy/0", 1, &a, 1, &earlier).cars.list[0].to_finish_m;
        if earlier < car.to_finish_m + 30.0 {
            continue;
        }
        compared += 1;
        let near = |c: &&tmds_py::cars::Car| {
            (c.to_finish_m - car.to_finish_m).abs() < (c.to_finish_m - earlier).abs()
        };
        let fits = varied.cars.list.iter().filter(near).count();
        assert!(fits >= 12, "{k}: {fits}");
    }
    println!(
        "{flying} in the air, {unknown} where nobody knows how far it is, {compared} compared"
    );
    assert!(flying > 3 && unknown > 0 && compared > 0);
}

/// From a moment of a run: exactly that state, or varied by other buttons before it; and a ghost has the run's buttons in it.
#[test]
fn a_try_can_begin_within_a_run() {
    let whole = finished();
    let file = whole
        .cars
        .ghost(0, Which::Current, &About::default())
        .unwrap();
    let (_, buttons) = whole.cars.told(0, Which::Current).unwrap();
    let run = |vary_s: f64, at_s: f64| Start::Run {
        file: file.clone(),
        at_s,
        vary_s,
    };
    // Where the run is after eight seconds.
    let at = (8.0 * f64::from(UPDATES_PER_S)).round() as usize;
    let mut state = whole.cars.setup.first.state;
    for &b in &buttons[..at] {
        tmds_sim::step(whole.given().world, &mut state, b, &mut ()).unwrap();
    }
    let mut b = Batch::start(1, &asked(), 1, &run(0.0, 8.0));
    let car = b.cars.list[0];
    assert_eq!(
        (car.state, car.began, car.step),
        (state, Began::Run, at as i32)
    );
    // The rest of the buttons bring it to the same finish: at 8 s a decision begins there, too.
    for held in buttons[at..].chunks(4) {
        let action = ACTIONS.iter().position(|x| *x == held[0]).unwrap() as i64;
        if held.iter().all(|h| h == &held[0]) {
            b.act(|_, _| action);
        }
    }
    let varied = Batch::start(16, &asked(), 0, &run(2.0, 8.0));
    let states: Vec<State> = varied.cars.list.iter().map(|c| c.state).collect();
    assert!(states.iter().all(|s| s.race.clock == state.race.clock));
    let other = states.iter().filter(|s| **s != state).count();
    assert!((8..=16).contains(&other), "{other}");
    let mut b = varied;
    for _ in 0..40 {
        b.act(|b, i| follow(b, i, 18.0));
    }
    for i in 0..16 {
        let ghost = b.cars.ghost(i, Which::Current, &About::default()).unwrap();
        let ghost = (Ghost::decode(&ghost).unwrap(), ghost);
        let Extra::Good(block) = read_extra(&ghost.1, &ghost.0) else {
            panic!("no buttons");
        };
        // What was before the varied part is the run's own.
        let same = 181 + at - (2.0 * UPDATES_PER_S).round() as usize;
        assert_eq!(block.buttons[181..same], buttons[..same - 181]);
    }
    // What cannot be.
    let refused = |start: Start| Setup::new(MADE_UP, None, &asked(), &start).err().unwrap();
    assert!(refused(run(1.0, 500.0)).contains("s long"));
    // Behind the finish there is no try any more, also when the varied part begins before it.
    let long = whole.cars.list[0].finish_time.unwrap() as f64 / 4096.0;
    assert!(refused(run(3.0, long + 0.5)).contains("finished already"));
    assert!(Setup::new(MADE_UP, None, &asked(), &run(3.0, long - 0.5)).is_ok());
    let none = Start::Run {
        file: b"nothing".to_vec(),
        at_s: 1.0,
        vary_s: 0.0,
    };
    assert!(refused(none).contains("no ghost"));
}

/// Back to a moment, in another car, as often as one likes, with its buttons.
#[test]
fn moments() {
    let mut b = Batch::new(8, &asked(), 0);
    for _ in 0..120 {
        b.act(|b, i| follow(b, i, 12.0 + i as f32));
    }
    let kept = b.cars.moment(3).unwrap();
    for _ in 0..50 {
        b.act(|_, i| i as i64);
    }
    b.cars.put(3, &kept).unwrap();
    b.cars.put(5, &kept).unwrap();
    assert_eq!(b.cars.list[3], b.cars.list[5]);
    for k in 0..60 {
        b.act(|_, _| k / 9 % 9);
    }
    assert_eq!(fingerprint(&b.cars.list[3]), fingerprint(&b.cars.list[5]));
    let ghost = |i| b.cars.ghost(i, Which::Current, &About::default()).unwrap();
    assert_eq!(ghost(3), ghost(5));
    assert!(b.cars.moment(8).is_err());
}

#[test]
fn what_cannot_be_is_refused() {
    let refused = |change: &dyn Fn(&mut Asked)| {
        let mut a = asked();
        change(&mut a);
        Setup::new(MADE_UP, None, &a, &Start::Countdown)
            .err()
            .unwrap()
    };
    assert!(refused(&|a| a.actions.clear()).contains("actions"));
    assert!(refused(&|a| a.actions[0] = Buttons::LEFT | Buttons::RIGHT).contains("together"));
    assert!(refused(&|a| a.steps = 0).contains("1 to 600"));
    assert!(refused(&|a| a.look_ahead_s = 0.01).contains("longer than a decision"));
    assert!(refused(&|a| a.distances = 7).contains("no version 7 of the distances"));
    assert!(refused(&|a| a.sees.push(sees("car"))).contains("twice"));
    assert!(
        refused(&|a| a.sees[2] = part(Group::Sees, "lidar", &[("rays", 2.5)]))
            .contains("whole number")
    );
    assert!(refused(&|a| a.ends.push(ends("off_track", -1.0))).contains("above 0"));
    assert!(refused(&|a| a.pays[0].name = "closest".into()).contains("no part"));
    let unknown = Setup::new("sta/easy/0", None, &asked(), &Start::Countdown)
        .err()
        .unwrap();
    assert!(unknown.contains("your own ROM"), "{unknown}");
}

/// The numbers behind `-v1` in the presets' names: when this fails, either a mistake has slipped in, or [`KIT_VERSION`] has to go up.
#[test]
fn version_1_gives_these_numbers() {
    assert_eq!(KIT_VERSION, 1);
    let mut a = asked();
    a.vary_s = 0.7;
    // The parts there were when version 1 came out. A new one is none of its business, and is not added here.
    a.sees = [
        "car",
        "pressed",
        "compass",
        "lidar",
        "to_finish",
        "everything",
    ]
    .map(sees)
    .into();
    a.pays = ["closer", "finish", "checkpoint", "time", "speed", "crash"]
        .map(pays)
        .into();
    a.ends = ["stuck", "time_limit", "off_track", "upside_down"]
        .map(|name| ends(name, 9.0))
        .into();
    let mut b = Batch::new(9, &a, 0);
    let mut h = 0u64;
    let mut begin = vec![false; 9];
    for k in 0..400i64 {
        let actions: Vec<i64> = (0..9)
            .map(|i| {
                if i < 4 {
                    follow(&b, i, 12.0 + 3.0 * i as f32)
                } else {
                    (k / (i as i64 + 2) + i as i64) % 9
                }
            })
            .collect();
        b.decide(&actions, &begin);
        begin = b.ends.iter().map(|&e| e != 0).collect();
        let ends = b.ends.iter().map(|&e| u32::from(e));
        for bits in b
            .seen
            .iter()
            .chain(&b.paid)
            .map(|v| v.to_bits())
            .chain(ends)
        {
            h = (h.rotate_left(5) ^ u64::from(bits)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
    assert_eq!(h, 0x86BA_5F2F_47DE_B207, "{h:#x}");
}
