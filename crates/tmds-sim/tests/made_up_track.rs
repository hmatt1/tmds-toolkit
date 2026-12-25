//! Drives on a track and in a car made up here, so these tests need nothing of the game. They check what must hold whatever the
//! numbers are; that the numbers are the game's is checked in `tmds-oracle`, `tests/sim_vs_game.rs`.

mod made_up;

use std::sync::Arc;

use made_up::{CELL, ROAD, Rng, SCENES, Scene, U, at, plate, wall};
use tmds_core::ghosts::{CarSample, Ghost, StreamEnd, TrackLayout};
use tmds_core::pieces::Environment;
use tmds_core::tracks::TriggerKind;
use tmds_sim::ghost::{self, About, Block, Extra, Kind, Verdict, What};
use tmds_sim::math::{add, sub};
use tmds_sim::trace::{SpinCause, VelocityCause};
use tmds_sim::{
    Buttons, CarModel, Detail, Drive, DriveError, Events, Frame, Mesh, NearPieces, PieceParts,
    PutBack, Ray, RayKind, Rules, RunStart, SAVE_EVERY, SetupError, Stage, State, Stop, Trace,
    TrackId, TrackMap, TrackParts, Trigger, World, cast_rays, step,
};

fn car() -> CarModel {
    made_up::car(Environment::Stadium)
}

fn road(cell: [i32; 3]) -> PieceParts {
    PieceParts {
        id: 1,
        cell,
        cells: vec![cell],
        bodies: vec![("plate".into(), 0, at(cell, ROAD))],
        ..PieceParts::default()
    }
}

/// Along +z from cell 2: start, road, checkpoint, road, finish, two of road, and a wall behind them.
fn parts() -> TrackParts {
    let mut pieces: Vec<PieceParts> = (2..=9).map(|z| road([5, 0, z])).collect();
    for i in [0, 2] {
        pieces[i].respawn = Some(at(pieces[i].cell, ROAD + U));
    }
    pieces[2].checkpoint_number = Some(0);
    pieces[7]
        .bodies
        .push(("wall".into(), 1, at([5, 0, 9], ROAD)));
    let gate = |piece: usize| Frame {
        left: [CELL, 0, 0],
        up: [0, 16 * U, 0],
        ..at(pieces[piece].cell, ROAD)
    };
    let triggers = vec![
        Trigger::new(TriggerKind::Finish, 4, &gate(4)),
        Trigger::new(TriggerKind::Checkpoint { number: 0 }, 2, &gate(2)),
    ];
    TrackParts {
        id: Some(made_up::track_id(Environment::Stadium, 1, &pieces)),
        environment: Environment::Stadium,
        laps: 1,
        multilap: false,
        checkpoint_count: 1,
        pieces,
        meshes: vec![plate(0, 0), wall()],
        triggers,
        start: 0,
    }
}

fn world() -> World {
    World::new(
        Arc::new(TrackMap::from_parts(parts()).unwrap()),
        Arc::new(car()),
    )
}

/// Some buttons for each update, the same every time.
fn buttons(i: u32) -> Buttons {
    let way = [Buttons::NONE, Buttons::LEFT, Buttons::NONE, Buttons::RIGHT][(i / 9 % 4) as usize];
    if i % 70 < 60 {
        Buttons::ACCELERATE | way
    } else {
        Buttons::BRAKE | way
    }
}

fn drive(world: &World, state: &mut State, updates: std::ops::Range<u32>, trace: &mut impl Trace) {
    for i in updates {
        step(world, state, buttons(i), trace).unwrap();
    }
}

/// The events of a race, by update.
#[derive(Default)]
struct Watch {
    update: u32,
    list: Vec<(u32, String)>,
    records: u32,
    stages: Vec<Stage>,
    wall: bool,
}

impl Trace for Watch {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        let what = match d {
            Detail::Started => "start".into(),
            Detail::Checkpoint { piece, .. } => format!("checkpoint {piece}"),
            Detail::Finished { .. } => "finish".into(),
            Detail::PutBack { to_start } => format!("put back, to the start: {to_start}"),
            Detail::Velocity {
                cause: VelocityCause::WallStop,
                ..
            } => {
                self.wall = true;
                return;
            }
            _ => return,
        };
        self.list.push((self.update, what));
    }
    fn stage(&mut self, stage: Stage, _: &State) {
        self.stages.push(stage);
    }
    fn record(&mut self, _: &CarSample) {
        self.records += 1;
    }
}

#[test]
fn a_car_waits_on_its_wheels_until_the_countdown_ends() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    assert!(s.car.wheels.iter().all(|w| w.touches && w.surface == 0));
    let place = s.car.body.position;
    let mut e = Watch::default();
    while !s.race.started {
        assert!(e.update < 500);
        step(&w, &mut s, Buttons::ACCELERATE, &mut e).unwrap();
        e.update += 1;
        let moved = sub(s.car.body.position, place);
        assert!(moved[0] == 0 && moved[2].abs() < 16, "{moved:?}");
    }
    // 3.0 s in steps of 0x44.
    assert_eq!(e.list, [(3 * U as u32 / 0x44, "start".to_string())]);
    assert_eq!(e.records, 0);
    assert_eq!(s.race.clock, 0);
}

#[test]
fn a_race_from_start_to_finish_and_the_run_out() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    let mut e = Watch::default();
    let stop = loop {
        match step(&w, &mut s, Buttons::ACCELERATE, &mut e) {
            Ok(_) => e.update += 1,
            Err(stop) => break stop,
        }
        assert!(e.update < 2000, "never finished: {:?}", e.list);
    };
    let what: Vec<&str> = e.list.iter().map(|(_, w)| &w[..]).collect();
    assert_eq!(what, ["start", "checkpoint 2", "finish"]);
    // The update that finishes, and 99 more.
    assert_eq!(e.update, e.list[2].0 + 100);
    assert_eq!((stop, s.race.over), (Stop::RaceOver, true));
    let before = s;
    assert_eq!(
        step(&w, &mut s, Buttons::NONE, &mut ()),
        Err(Stop::RaceOver)
    );
    assert_eq!(s.race, before.race);
    assert!(s.race.finish_time > 0 && s.race.finish_time & 0x1F == 0);
    assert_eq!(e.records, e.update - e.list[0].0 - 1);
}

#[test]
fn a_wall_stops_the_car() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    let mut e = Watch::default();
    // Without its checkpoint the race does not end at the finish.
    for t in s.race.triggers_mut(&w.track) {
        t.armed = false;
    }
    for _ in 0..1500 {
        step(&w, &mut s, Buttons::ACCELERATE, &mut e).unwrap();
        assert!(s.car.body.position[2] < 9 * CELL, "through the wall");
    }
    assert!(e.wall, "never reached the wall");
}

#[test]
fn a_copy_goes_on_like_the_original() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    drive(&w, &mut s, 0..400, &mut ());
    let saved = s;
    drive(&w, &mut s, 400..700, &mut ());
    let mut again = saved;
    drive(&w, &mut again, 400..700, &mut ());
    assert_eq!((again, w.check_v1(&again)), (s, w.check_v1(&s)));
    assert_ne!(w.check_v1(&saved), w.check_v1(&s));
    let mut other = s;
    other.car.lean += 1;
    assert_ne!(w.check_v1(&other), w.check_v1(&s));
    // From the start on another thread.
    let whole = std::thread::spawn({
        let w = w.clone();
        move || {
            let mut s = w.start(Buttons::NONE);
            drive(&w, &mut s, 0..700, &mut ());
            s
        }
    });
    assert_eq!(whole.join().unwrap(), s);
}

/// Adds up the changes a trace reports.
#[derive(Default)]
struct Sums {
    velocity: [i32; 3],
    spin: [i32; 3],
}

impl Trace for Sums {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        match d {
            Detail::Velocity { change, .. } => self.velocity = add(self.velocity, *change),
            Detail::Spin { change, .. } => self.spin = add(self.spin, *change),
            _ => {}
        }
    }
}

#[test]
fn a_trace_explains_every_change_and_changes_nothing() {
    let w = world();
    let (mut watched, mut s) = (w.start(Buttons::NONE), w.start(Buttons::NONE));
    for i in 0..700 {
        let before = watched.car;
        let mut t = (Sums::default(), Watch::default());
        step(&w, &mut watched, buttons(i), &mut t).unwrap();
        step(&w, &mut s, buttons(i), &mut ()).unwrap();
        assert_eq!(watched, s, "update {i}");
        assert_eq!(t.0.velocity, sub(s.car.velocity, before.velocity));
        assert_eq!(t.0.spin, sub(s.car.spin, before.spin));
        // The race's own stages; the car's come through `car_stage`.
        let race = Stage::ALL
            .iter()
            .filter(|s| **s <= Stage::StepRecording || **s >= Stage::PlayerUpdate);
        assert!(t.1.stages.iter().eq(race), "{:?}", t.1.stages);
    }
}

#[test]
fn y_goes_back_to_the_start_and_x_to_the_last_checkpoint() {
    let w = world();
    let start = w.start(Buttons::NONE);
    let mut s = start;
    for _ in 0..2000 {
        if s.race.checkpoints_passed == 0 {
            step(&w, &mut s, Buttons::ACCELERATE, &mut ()).unwrap();
        }
    }
    assert_eq!(s.race.checkpoints_passed, 1);
    let clock = s.race.clock;
    let far = s;
    step(&w, &mut s, Buttons::RESPAWN, &mut ()).unwrap();
    let place = w.track.pieces[2].respawn.unwrap().position;
    let off = sub(s.car.body.position, place);
    assert!(
        off[0] == 0 && off[2].abs() < U && s.car.speed < 4 * U,
        "{off:?}"
    );
    assert_eq!(s.race.clock, clock + 0x44);
    assert_eq!((s.race.checkpoints_passed, s.race.respawn_count), (1, 1));
    // Holding the button does not do it again.
    let count = s.race.respawn_count;
    step(&w, &mut s, Buttons::RESPAWN, &mut ()).unwrap();
    assert_eq!(s.race.respawn_count, count);

    let mut s = far;
    let mut fresh = start;
    step(&w, &mut s, Buttons::RESTART, &mut ()).unwrap();
    step(&w, &mut fresh, Buttons::RESTART, &mut ()).unwrap();
    assert_eq!((s.car, s.race.clock), (fresh.car, fresh.race.clock));
    assert_eq!(s.race.checkpoints_passed, 0);
}

#[test]
fn a_sixth_near_piece_stops_the_drive_for_good() {
    let mut p = parts();
    // Two floors of two by two, all in one another's surroundings.
    p.pieces
        .extend((0..8).map(|i| road([10 + (i & 1), i >> 2, 10 + (i >> 1 & 1)])));
    let w = World::new(Arc::new(TrackMap::from_parts(p).unwrap()), Arc::new(car()));
    // A car that stands still looks 6 u towards +z.
    let look = |i: i32| {
        let [x, y, z] = [10 + (i & 1), i >> 2, 10 + (i >> 1 & 1)];
        [x * CELL, y * 8 * U, z * CELL - 6 * U]
    };
    let mut near = NearPieces::default();
    for i in 0..5 {
        near.update(&w.track, look(i), [0; 3]).unwrap();
    }
    assert_eq!((near.slots, near.shapes().len()), ([8, 9, 10, 11, 12], 5));
    let stop = Stop::SixthNearPiece { piece: 13 };
    let mut s = w.start(Buttons::NONE);
    s.near = near;
    s.car.body.position = add(look(5), [0, 2 * U, 0]);
    s.race.shown = s.car.body;
    s.car.velocity = [0, 0, 20 * U];
    assert_eq!(step(&w, &mut s, Buttons::NONE, &mut ()), Err(stop));
    let stopped = s;
    assert_eq!(step(&w, &mut s, Buttons::RESTART, &mut ()), Err(stop));
    assert_eq!(s, stopped);
}

#[test]
fn what_cannot_be_driven_is_refused() {
    let refused = |change: &dyn Fn(&mut TrackParts)| {
        let mut p = parts();
        change(&mut p);
        TrackMap::from_parts(p).unwrap_err()
    };
    assert_eq!(refused(&|p| p.start = 99), SetupError::NoStart);
    assert_eq!(refused(&|p| p.start = 1), SetupError::NoStart);
    for change in [
        &(|p: &mut TrackParts| p.pieces[1].cells.push([20, 0, 0])) as &dyn Fn(&mut TrackParts),
        &|p| p.pieces[1].cells.push([0, -1, 0]),
        &|p| p.pieces[1].bodies.clear(),
        &|p| p.pieces[1].bodies[0].1 = 7,
        &|p| p.pieces[2].respawn = None,
        &|p| p.triggers[0].piece = 77,
        &|p| p.triggers = vec![p.triggers[0]; 65],
        &|p| p.pieces = vec![road([0, 0, 0]); 255],
    ] {
        let e = refused(change);
        assert!(matches!(e, SetupError::Track(_)), "{e:?}");
    }
    // 0 laps are none of these: such a race only never ends, as in the game.
    let mut endless = parts();
    (endless.multilap, endless.laps) = (true, 0);
    assert_eq!(TrackMap::from_parts(endless).map(|m| m.laps), Ok(0));
    let corners = vec![[0; 3]; 3];
    for (triangles, surfaces) in [
        (vec![[0, 1, 3]], vec![0]),
        (vec![[0, 1, 2]], vec![]),
        (vec![[0, 1, 2]; 2049], vec![0; 2049]),
    ] {
        let e = Mesh::new(corners.clone(), triangles, surfaces).unwrap_err();
        assert!(matches!(e, SetupError::Mesh(_)), "{e:?}");
    }
}

// ---- pinned numbers: a change of the physics shows without the game ----

#[test]
fn the_made_up_drives_are_pinned() {
    assert_eq!(
        made_up::sine_table(),
        tmds_core::tracks::fx::SIN_COS_TABLE_SHA1_HEX,
        "the sine table made by this computer"
    );
    let now = made_up::results();
    assert_eq!(
        now,
        made_up::PINNED,
        "{now:#x?}\nSIM_VERSION {}",
        tmds_sim::SIM_VERSION
    );
}

#[test]
fn the_made_up_single_steps_are_pinned() {
    let now = made_up::step_results();
    assert_eq!(now, made_up::PINNED_STEPS, "{now:#x?}");
}

/// What the pinned drives go through.
#[derive(Default)]
struct Causes(std::collections::BTreeSet<String>);

impl Trace for Causes {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        let what = match d {
            Detail::Velocity { cause, change } if *change != [0; 3] => format!("{cause:?}"),
            Detail::Spin { cause, change } if *change != [0; 3] => format!("spin {cause:?}"),
            Detail::Surface {
                counted, on_trap, ..
            } => format!("surface {counted}{}", if *on_trap { " trap" } else { "" }),
            Detail::Engine(e) if e.gear != e.gear_before => "gear reversed".into(),
            Detail::Engine(e) if e.gear_after != e.gear => format!("gear {}", e.gear_after),
            Detail::Corner(c) if c.spin != [0; 3] => "corner spin".into(),
            Detail::Finished { .. } => "finish".into(),
            _ => return,
        };
        self.0.insert(what);
    }
}

#[test]
fn the_pinned_drives_reach_everything() {
    let mut all = Causes::default();
    for e in Environment::ALL {
        let w = made_up::course(e);
        for scene in SCENES {
            let mut c = Causes::default();
            made_up::drive(&w, scene, &mut c);
            if scene == Scene::Course {
                assert!(c.0.contains("finish"), "{e:?}: {:?}", c.0);
            }
            all.0.extend(c.0);
        }
    }
    use VelocityCause as V;
    for cause in [
        V::Engine,
        V::SideGrip,
        V::Braking,
        V::Drag,
        V::Gravity,
        V::SlideEnergy,
        V::RoofFloor,
        V::LiftedOut,
        V::WorldEdge,
        V::AirBrake,
        V::AirDrag,
        V::LoopHold,
        V::WallStop,
        V::WallBounce,
        V::DesertHop,
        V::WallDamping,
        V::Suspension,
        V::LoopLimit,
    ] {
        assert!(
            all.0.contains(&format!("{cause:?}")),
            "never: {cause:?} in {:?}",
            all.0
        );
    }
    use SpinCause as S;
    for cause in [
        S::Steering,
        S::RoofFloor,
        S::AirTurn,
        S::WallBounce,
        S::Suspension,
        S::Limit,
    ] {
        assert!(
            all.0.contains(&format!("spin {cause:?}")),
            "never: spin {cause:?}"
        );
    }
    for what in [
        "surface 7",
        "surface 8 trap",
        "surface 9",
        "surface 10",
        "gear reversed",
        "gear 3",
        "corner spin",
    ] {
        assert!(all.0.contains(what), "never: {what} in {:?}", all.0);
    }
}

fn any_buttons(rng: &mut Rng) -> Buttons {
    Buttons::from_pad(Buttons(rng.next() as u16 & Buttons::ALL.0), Buttons::NONE)
}

/// In a debug build every sum that does not wrap on purpose panics. Numbers of any size, in every place that may hold any.
#[test]
fn random_states_do_not_panic() {
    let mut rng = Rng(7);
    let (mut driven, mut refused) = (0, 0);
    for e in Environment::ALL {
        let w = made_up::course(e);
        let good = w.to_words(&w.start(Buttons::NONE));
        for round in 0..4000 {
            let mut words = good.clone();
            // A few words, or many, of any size.
            let changes = 1 + rng.below(if round % 2 == 0 { 4 } else { 60 });
            for _ in 0..changes {
                let i = rng.below(words.len());
                let bits = rng.below(32);
                words[i] = ((rng.next() >> 32) as i32) >> bits;
                if rng.below(3) == 0 {
                    words[i] = [i32::MIN, i32::MAX, 0, 1, -1][rng.below(5)];
                }
            }
            let Ok(mut s) = w.from_words(&words) else {
                refused += 1;
                continue;
            };
            driven += 1;
            for _ in 0..12 {
                let b = any_buttons(&mut rng);
                let mut watched = s;
                let r = step(&w, &mut s, b, &mut ());
                assert_eq!(step(&w, &mut watched, b, &mut Causes::default()), r);
                assert_eq!(watched, s, "with and without a trace");
                assert_eq!(w.check(&s), Ok(()), "a step leaves this world");
            }
        }
    }
    assert!(
        driven > 1500 && refused > 1500,
        "{driven} driven, {refused} refused"
    );
}

#[test]
fn a_state_goes_through_its_words() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    for i in 0..700 {
        let words = w.to_words(&s);
        let mut again = w.from_words(&words).unwrap();
        assert_eq!(w.to_words(&again), words);
        assert_eq!(w.check_v1(&again), w.check_v1(&s));
        step(&w, &mut s, buttons(i), &mut ()).unwrap();
        step(&w, &mut again, buttons(i), &mut ()).unwrap();
        assert_eq!(w.to_words(&again), w.to_words(&s), "update {i}");
    }
    // Too short, too long, not a truth value, a piece or shape that is not there.
    let words = w.to_words(&s);
    assert!(w.from_words(&words[1..]).is_err() && w.from_words(&[]).is_err());
    let mut long = words.clone();
    long.push(0);
    assert!(w.from_words(&long).is_err());
    let near = tmds_sim::CAR_WORDS + tmds_sim::RACE_WORDS + 3 * w.track.triggers.len();
    for (at, v) in [
        (22, 4),
        (23, 2),
        (near, 99),
        (near + 5, 200),
        (near + 7, 77),
        (80 + 25, 1),
        (69, 9),
    ] {
        let mut bad = words.clone();
        bad[at] = v;
        assert!(w.from_words(&bad).is_err(), "word {at} = {v}");
    }
    // A state of another world is refused.
    let mut p = parts();
    p.pieces.truncate(5);
    let small = World::new(Arc::new(TrackMap::from_parts(p).unwrap()), Arc::new(car()));
    s.near = NearPieces::default();
    let mut far = s;
    far.race.respawn_piece = 7;
    assert!(small.check(&far).is_err());
}

#[test]
fn rays_are_counted() {
    let w = world();
    let s = w.start(Buttons::NONE);
    let ray = Ray {
        kind: RayKind::Roof,
        start: s.car.body.position,
        direction: [0, -U, 0],
        length: 4 * U,
    };
    let hits = cast_rays(&w.track, &s.near, &[ray; 10], &mut ()).unwrap();
    assert!(hits.iter().all(|h| h.is_some()));
    assert_eq!(cast_rays(&w.track, &s.near, &[ray; 11], &mut ()), None);
}

/// Every step of the car, with whether it is one of the 16 in which it settles.
#[derive(Default)]
struct Settling(Option<u8>, Vec<Option<u8>>);

impl Trace for Settling {
    fn settling(&mut self, step: Option<u8>) {
        self.0 = step;
    }
    fn car_stage(&mut self, stage: Stage, _: &tmds_sim::CarState, _: &Frame) {
        if stage == Stage::UpdateSurface {
            self.1.push(self.0);
        }
    }
}

#[test]
fn settling_steps_can_be_told_apart() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    let mut t = Settling::default();
    step(&w, &mut s, Buttons::RESTART, &mut t).unwrap();
    step(&w, &mut s, Buttons::NONE, &mut t).unwrap();
    let want: Vec<Option<u8>> = (0..16).map(Some).chain([None, None]).collect();
    assert_eq!(t.1, want);
}

// ---- events and drives ----

#[test]
fn events_say_what_a_trace_says() {
    let w = world();
    let mut s = w.start(Buttons::NONE);
    let mut e = Watch::default();
    let mut events: Vec<(u32, Events)> = Vec::new();
    while let Ok(now) = step(&w, &mut s, Buttons::ACCELERATE, &mut e) {
        events.push((e.update, now));
        e.update += 1;
    }
    let of = |f: &dyn Fn(&Events) -> bool| -> Vec<u32> {
        events
            .iter()
            .filter(|(_, e)| f(e))
            .map(|(u, _)| *u)
            .collect()
    };
    let traced: Vec<u32> = e.list.iter().map(|(u, _)| *u).collect();
    // The checkpoint is trigger 1 of this track.
    assert_eq!(
        [
            of(&|e| e.started),
            of(&|e| e.checkpoints == 0b10),
            of(&|e| e.finish.is_some())
        ]
        .concat(),
        traced
    );
    let finish = events.iter().find_map(|(_, e)| e.finish).unwrap();
    assert_eq!(finish & !0x1F, s.race.finish_time);
    assert!(
        events
            .iter()
            .any(|(_, e)| e.step.corner_hits > 0 && e.step.hardest_hit > U)
    );
    assert!(events.iter().all(|(_, e)| e.step.rpm >= 1000 * U));
    assert_eq!(tmds_sim::math::kmh(100 * U), 360);
}

/// A drive of these buttons at once.
fn driven(w: &World, buttons: &[Buttons]) -> Drive {
    let mut d = Drive::new(w.clone(), RunStart::default());
    d.extend(buttons).unwrap();
    d.advance(usize::MAX);
    d
}

fn list(updates: u32) -> Vec<Buttons> {
    (0..updates).map(buttons).collect()
}

fn same_drive(a: &Drive, b: &Drive) {
    assert_eq!(a.state(), b.state());
    assert_eq!((a.marks(), a.progress()), (b.marks(), b.progress()));
    assert_eq!((a.records(), a.header()), (b.records(), b.header()));
    assert_eq!((a.buttons(), a.attempts()), (b.buttons(), b.attempts()));
}

#[test]
fn a_drive_in_portions_live_or_changed_is_the_same() {
    let w = world();
    let all = list(900);
    let whole = driven(&w, &all);
    assert_eq!(whole.progress().driven, 900);
    // In portions.
    let mut d = Drive::new(w.clone(), RunStart::default());
    d.extend(&all).unwrap();
    while d.advance(7).left > 0 {}
    same_drive(&d, &whole);
    // Live.
    let mut d = Drive::new(w.clone(), RunStart::default());
    for &b in &all {
        d.live(b, &mut ()).unwrap();
    }
    same_drive(&d, &whole);
    // The states along the way.
    let mut s = w.start(Buttons::NONE);
    for (i, &b) in all.iter().enumerate() {
        assert_eq!(whole.state_at(i), Some(s), "before update {i}");
        step(&w, &mut s, b, &mut ()).unwrap();
    }
    assert_eq!((whole.state_at(900), whole.state_at(901)), (Some(s), None));
    // Changed at many places, back and forth, with restarts and respawns in it.
    let mut rng = Rng(3);
    let mut now = all.clone();
    for _ in 0..150 {
        let at = rng.below(now.len() + 1);
        let mut tail: Vec<Buttons> = now[at..].to_vec();
        for _ in 0..rng.below(6) {
            if tail.is_empty() {
                break;
            }
            let i = rng.below(tail.len());
            tail[i] = match rng.below(9) {
                0 => Buttons::RESTART,
                1 | 2 => Buttons::RESPAWN,
                _ => any_buttons(&mut rng).without(Buttons::RESTART),
            };
        }
        if rng.below(12) == 0 {
            tail.truncate(rng.below(tail.len() + 1));
        }
        now.truncate(at);
        now.extend(&tail);
        d.change_from(at, &tail).unwrap();
        d.advance(rng.below(400));
        if rng.below(2) == 0 {
            d.advance(usize::MAX);
            same_drive(&d, &driven(&w, &now));
        }
        if now.len() < 400 {
            now = all.clone();
            d.change_from(0, &now).unwrap();
        }
    }
}

#[test]
fn a_drive_takes_only_what_can_be_held() {
    let w = world();
    let mut d = driven(&w, &list(100));
    let both = Buttons::LEFT | Buttons::RIGHT;
    assert_eq!(
        d.extend(&[Buttons::NONE, both]),
        Err(DriveError::Impossible { update: 101 })
    );
    assert_eq!(d.change_from(101, &[]), Err(DriveError::NoSuchUpdate));
    assert_eq!(
        d.extend(&vec![Buttons::NONE; tmds_sim::MAX_UPDATES]),
        Err(DriveError::TooLong)
    );
    same_drive(&d, &driven(&w, &list(100)));
}

/// The start of a new attempt is all it takes to drive it alone.
#[test]
fn an_attempt_after_a_restart_stands_alone() {
    let w = world();
    for button in [Buttons::RESTART, Buttons::RESPAWN] {
        let mut all = list(1000);
        all[300] = button | Buttons::ACCELERATE;
        let d = driven(&w, &all);
        assert_eq!(d.attempts().len(), 2);
        let a = d.attempt();
        assert_eq!((a.first, a.start.before), (300, all[299]));
        assert_ne!(a.start.piece_ahead, tmds_sim::NO_PIECE);
        let mut alone = Drive::new(w.clone(), a.start);
        alone.extend(d.run()).unwrap();
        alone.advance(usize::MAX);
        assert_eq!(alone.state(), d.state());
        assert_eq!((alone.records(), alone.header()), (d.records(), d.header()));
        assert_eq!(alone.first_record_update(), d.first_record_update());
        assert!(
            d.marks()
                .iter()
                .any(|m| m.events.put_back == Some(PutBack::Start))
        );
    }
}

/// In a race the first record is written one update after the "go", in a puzzle in the same one.
#[test]
fn a_puzzles_record_begins_with_the_go() {
    for (rules, later) in [(Rules::Race, 1), (Rules::Puzzle, 0)] {
        let d = driven(&world().with_rules(rules), &list(1000));
        let go = d.marks().iter().find(|m| m.events.started);
        let go = go.expect("it starts").update;
        assert_eq!(d.first_record_update(), Some(go + later), "{rules:?}");
        assert_eq!(d.record_count(), 1000 - go - later, "{rules:?}");
    }
}

// ---- ghost files ----

fn about() -> About {
    About {
        skin: Some(3),
        driver: Some("Jos\u{e9} \u{1F697}".into()),
        date_utc: Some(20_810),
        with_track: false,
    }
}

/// The block of a file that has a good one.
fn block_of(file: &[u8]) -> Box<Block> {
    match ghost::read_extra(file, &Ghost::decode(file).unwrap()) {
        Extra::Good(b) => b,
        other => panic!("no block: {other:?}"),
    }
}

/// Drives a file's buttons and compares.
fn verdict(b: &Block, w: &World, file: &[u8]) -> Verdict {
    let mut again = b.drive(w.clone()).unwrap();
    again.advance(usize::MAX);
    b.compare(&again, &Ghost::decode(file).unwrap(), file)
}

/// Gas until the race is over, with X pressed once after the checkpoint.
fn finished(w: &World) -> Drive {
    let mut d = Drive::new(w.clone(), RunStart::default());
    let mut pressed = false;
    for _ in 0..3000 {
        let mut b = Buttons::ACCELERATE;
        if d.state().race.checkpoints_passed == 1 && !pressed {
            b = Buttons::RESPAWN;
            pressed = true;
        }
        if d.live(b, &mut ()).is_err() {
            break;
        }
    }
    assert_eq!(d.progress().stop, Some(Stop::RaceOver));
    d
}

#[test]
fn a_ghost_file_is_two_things() {
    let w = world();
    let d = finished(&w);
    let file = ghost::write_ghost(&d, &about()).unwrap();
    let plain = ghost::write_plain(&d).unwrap();
    assert!(file.starts_with(&plain));
    // The game's part.
    let g = Ghost::decode(&file).unwrap();
    assert_eq!(
        (g.end(), g.leftover_bytes()),
        (&StreamEnd::Declared, file.len() - plain.len())
    );
    assert_eq!(g.records().len(), d.record_count());
    assert_eq!(g.header().finish_time as i32, d.finish_time().unwrap());
    // It crosses the line in the record after the finish time, and rolls out for 99 more updates.
    assert_eq!(g.records().len(), g.finish_record().unwrap() + 100);
    assert_eq!(g.checkpoint_times().len(), 1);
    assert_ne!(g.checkpoint_times()[0], 0);
    assert_eq!(
        ghost::read_extra(&plain, &Ghost::decode(&plain).unwrap()),
        Extra::None
    );
    // Our part.
    let Extra::Good(b) = ghost::read_extra(&file, &g) else {
        panic!("no block");
    };
    assert_eq!(
        (b.about.clone(), b.respawns, b.car),
        (about(), 1, Environment::Stadium)
    );
    assert_eq!((b.kind, b.balloon, &b.track.name), (Kind::Race, 0, &None));
    assert_eq!((b.track.layout.is_none(), b.other_parts.len()), (true, 0));
    assert_eq!((b.start, &b.buttons[..]), (RunStart::default(), d.run()));
    assert_eq!(b.fits(&w), Ok(()));
    // Driven again.
    let mut again = b.drive(w.clone()).unwrap();
    while again.advance(500).left > 0 {}
    assert_eq!(b.compare(&again, &g, &file), Verdict::Same);
    assert_eq!(again.state(), d.state());
}

#[test]
fn a_run_that_was_given_up_has_no_finish_time() {
    let w = world();
    let mut all = list(700);
    assert_eq!(
        ghost::write_ghost(&driven(&w, &all[..181]), &about()),
        Err(ghost::WriteError::NotStarted)
    );
    // The checkpoint of the first attempt is not in the second one's table.
    all[181..].fill(Buttons::ACCELERATE);
    all[450] = Buttons::RESTART;
    let d = driven(&w, &all);
    assert!(
        d.marks()
            .iter()
            .any(|m| m.update < 450 && m.events.checkpoints != 0),
        "{:?}",
        d.marks()
    );
    let file = ghost::write_ghost(&d, &about()).unwrap();
    let g = Ghost::decode(&file).unwrap();
    assert_eq!(
        (g.header().finish_time, g.checkpoint_times()),
        (0, &[0][..])
    );
    let Extra::Good(b) = ghost::read_extra(&file, &g) else {
        panic!("no block");
    };
    assert_eq!(b.start.before, all[449]);
    let mut again = b.drive(w).unwrap();
    again.advance(usize::MAX);
    assert_eq!(b.compare(&again, &g, &file), Verdict::Same);
}

#[test]
fn a_difference_is_found_where_it_is() {
    let w = world();
    let d = finished(&w);
    let file = ghost::write_ghost(&d, &about()).unwrap();
    let g = Ghost::decode(&file).unwrap();
    let b = block_of(&file);
    // Other physics: a car with a little less grip.
    let mut other = car();
    for s in &mut other.on_surface {
        s.normal_driving_friction += 40;
    }
    let mut again = b
        .drive(World::new(w.track.clone(), Arc::new(other)))
        .unwrap();
    again.advance(usize::MAX);
    let Verdict::Differs(x) = b.compare(&again, &g, &file) else {
        panic!("the same");
    };
    // Drag needs speed, so it begins with the "go".
    assert!(x.from <= 200 && x.to >= 180 && x.to < 240, "{x:?}");
    // One other button, and the place it is found.
    for (at, expected) in [(250usize, 250..=262), (20, 0..=239)] {
        let mut c = (*b).clone();
        c.buttons[at] = Buttons::LEFT;
        let mut again = c.drive(w.clone()).unwrap();
        again.advance(usize::MAX);
        let Verdict::Differs(x) = c.compare(&again, &g, &file) else {
            panic!("the same");
        };
        assert!(
            expected.contains(&x.from) && expected.contains(&x.to),
            "{at}: {x:?}"
        );
    }
    let mut c = (*b).clone();
    c.respawns = 9;
    let mut again = c.drive(w.clone()).unwrap();
    again.advance(usize::MAX);
    let Verdict::Differs(x) = c.compare(&again, &g, &file) else {
        panic!("the same");
    };
    assert_eq!(x.what, What::Respawns);
}

/// The place of the block's SHA-1 made right again, so that what is behind it is tested.
fn signed(mut file: Vec<u8>) -> Vec<u8> {
    let n = file.len() - 20;
    let sum = tmds_core::rom::sha1(&file[..n]);
    file[n..].copy_from_slice(&sum);
    file
}

#[test]
fn damaged_and_hostile_files() {
    let w = world();
    let d = finished(&w);
    let file = ghost::write_ghost(&d, &about()).unwrap();
    let begin = ghost::write_plain(&d).unwrap().len();
    let read = |f: &[u8]| Ghost::decode(f).ok().map(|g| ghost::read_extra(f, &g));
    // Every bit of the block, and many of the game's part.
    for i in (begin..file.len()).chain((0..begin).step_by(37)) {
        for bit in [1, 0x80] {
            let mut f = file.clone();
            f[i] ^= bit;
            assert!(!matches!(read(&f), Some(Extra::Good(_))), "byte {i}");
        }
    }
    // Cut anywhere.
    for n in begin..file.len() {
        assert!(!matches!(
            read(&file[..n]),
            Some(Extra::Good(_) | Extra::Newer { .. })
        ));
    }
    // Behind another recording.
    let mut other = d.clone();
    other.change_from(500, &list(300)).unwrap();
    other.advance(usize::MAX);
    let mut f = ghost::write_plain(&other).unwrap();
    f.extend_from_slice(&file[begin..]);
    assert!(matches!(read(&f), Some(Extra::Damaged(_))));
    // A newer version keeps mark, length and check value.
    let mut f = file.clone();
    f[begin + 8] = 9;
    assert_eq!(
        read(&signed(f)),
        Some(Extra::Newer {
            version: 9,
            part: None
        })
    );
    // Right check values, wrong contents: every byte, and numbers of any size. It never panics and never takes much memory.
    let mut rng = Rng(11);
    let mut good = 0;
    for round in 0..6000 {
        let mut f = file.clone();
        for _ in 0..=rng.below(3) {
            let at = begin
                + 8
                + rng.below(if round % 3 == 0 {
                    f.len() - begin - 28
                } else {
                    110
                });
            f[at] = if rng.below(2) == 0 {
                rng.next() as u8
            } else {
                0xFF
            };
        }
        f[begin + 12..begin + 16].copy_from_slice(&((file.len() - begin) as u32).to_le_bytes());
        if let Some(Extra::Good(b)) = read(&signed(f.clone())) {
            good += 1;
            assert!(b.buttons.iter().all(|b| b.is_possible()));
            if round % 20 == 0 {
                let Ok(mut again) = b.drive(w.clone()) else {
                    // A piece ahead that the track does not have.
                    assert!(b.start.piece_ahead < 127);
                    continue;
                };
                again.advance(usize::MAX);
                let g = Ghost::decode(&f).unwrap();
                let _ = b.compare(&again, &g, &f);
            }
        }
    }
    assert!(good > 100, "{good} files were still right");
    // Two ways to write the same buttons: only one is right.
    let at = begin + 88 + about().driver.unwrap().len();
    let mut f = file.clone();
    let n = u16::from_le_bytes([f[at + 2], f[at + 3]]);
    f[at + 2..at + 4].copy_from_slice(&(n - 1).to_le_bytes());
    f.splice(at + 4..at + 4, [f[at], f[at + 1], 1, 0]);
    f[begin + 56] += 1;
    let length = (f.len() - begin) as u32;
    f[begin + 12..begin + 16].copy_from_slice(&length.to_le_bytes());
    assert_eq!(
        read(&signed(f)),
        Some(Extra::Damaged("it is not written as it should be"))
    );
}

#[test]
fn names_and_choices_are_checked() {
    let w = world();
    let d = finished(&w);
    let with = |change: &dyn Fn(&mut About)| {
        let mut a = about();
        change(&mut a);
        ghost::write_ghost(&d, &a).is_ok()
    };
    assert!(with(&|_| ()) && with(&|a| *a = About::default()));
    assert!(!with(&|a| a.skin = Some(16)) && !with(&|a| a.date_utc = Some(0)));
    let name = |s: &str| {
        let ok = with(&|a| a.driver = Some(s.into()));
        assert_eq!(ok, ghost::is_name(s));
        ok
    };
    // Both limits, and each kind of character that is not allowed; the last one before and the first one behind each range is.
    assert!(name(&"x".repeat(64)) && !name(&"x".repeat(65)) && !name(""));
    let wide = "\u{1F697}";
    assert!(name(&wide.repeat(63)) && !name(&wide.repeat(64)));
    assert!(
        name(&format!("{}abc", wide.repeat(61))) && name("a b") && name("\u{645}\u{200C}\u{627}")
    );
    for range in [
        0..=0x1Fu32,
        0x7F..=0x9F,
        0x61C..=0x61C,
        0x200B..=0x200B,
        0x200E..=0x200F,
        0x2028..=0x202E,
        0x2060..=0x206F,
        0xFEFF..=0xFEFF,
        0xFFF9..=0xFFFB,
        0xE0000..=0xE007F,
    ] {
        let inside = |c: u32| ghost::is_name(&format!("a{}b", char::from_u32(c).unwrap()));
        assert!(range.clone().all(|c| !inside(c)), "{range:x?}");
        for beside in [range.start().wrapping_sub(1), range.end() + 1] {
            assert!(
                char::from_u32(beside).is_none() || inside(beside),
                "{beside:x}"
            );
        }
    }
    for c in [
        ' ', '\u{A0}', '\u{1680}', '\u{2000}', '\u{200D}', '\u{202F}', '\u{205F}', '\u{3000}',
    ] {
        assert!(name(&format!("a{c}b")) && !name(&format!("{c}b")) && !name(&format!("b{c}")));
    }
    assert_eq!(SAVE_EVERY, 60);
}

/// Something of the block changed, with length and check value made right.
fn changed(file: &[u8], change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let g = Ghost::decode(file).unwrap();
    let begin = g.stream_offset() + g.stream_len();
    let mut block = file[begin..file.len() - 20].to_vec();
    change(&mut block);
    let length = (block.len() + 20) as u32;
    block[12..16].copy_from_slice(&length.to_le_bytes());
    let mut f = file[..begin].to_vec();
    f.extend(block);
    f.extend([0; 20]);
    signed(f)
}

/// Adds a part at the end of the block.
fn add_part(block: &mut Vec<u8>, tag: u16, data: &[u8]) {
    let parts = u32::from_le_bytes(block[84..88].try_into().unwrap()) + 6 + data.len() as u32;
    block[84..88].copy_from_slice(&parts.to_le_bytes());
    block.extend(tag.to_le_bytes());
    block.extend((data.len() as u32).to_le_bytes());
    block.extend(data);
}

#[test]
fn a_bad_name_costs_only_the_name() {
    let w = world();
    let file = ghost::write_ghost(&finished(&w), &about()).unwrap();
    let good = block_of(&file);
    // "é" is two bytes at 91: one of them alone is no text, and a line end is no name.
    for (at, byte) in [(91, b'\n'), (91, 0xFF)] {
        let f = changed(&file, |b| b[at] = byte);
        let b = block_of(&f);
        assert_eq!((b.about.driver.as_deref(), b.name_refused), (None, true));
        assert_eq!((&b.buttons, b.about.skin), (&good.buttons, Some(3)));
        assert_eq!(verdict(&b, &w, &f), Verdict::Same);
        // Written again, the name is gone for good.
        let again = ghost::write_again(&f, &b.about).unwrap().unwrap();
        assert!(!block_of(&again).name_refused && again.len() < f.len());
    }
    // The same for the hint of the track's name.
    let f = changed(&file, |b| {
        b[66] = 5;
        b.splice(88..88, *b"../..");
    });
    assert_eq!(block_of(&f).track.name, None);
}

/// Whoever reads the file can tell an agent's drive from a person's, and a new name does not change that.
#[test]
fn a_program_says_that_it_drove() {
    let w = world();
    let drive = finished(&w);
    let person = ghost::write_ghost(&drive, &about()).unwrap();
    let program = ghost::write_ghost_of_program(&drive, &about()).unwrap();
    assert!(!block_of(&person).driven_by_program());
    let b = block_of(&program);
    assert!(b.driven_by_program());
    assert_eq!(b.buttons, block_of(&person).buttons);
    assert_eq!(verdict(&b, &w, &program), Verdict::Same);
    let other = About {
        driver: Some("Kim".into()),
        ..About::default()
    };
    let again = ghost::write_again(&program, &other).unwrap().unwrap();
    assert!(block_of(&again).driven_by_program());
    // Also when it is given away.
    let shared = ghost::write_to_share(&program).unwrap();
    assert!(block_of(&shared).driven_by_program());
    // Another word in the part is one from later.
    let later = changed(&person, |b| add_part(b, 2, &[2]));
    assert!(!block_of(&later).driven_by_program());
    assert_eq!(block_of(&later).other_parts.len(), 1);
    // Nobody can say what that means, so it is not given away.
    let shared = ghost::write_to_share(&later).unwrap();
    assert!(block_of(&shared).other_parts.is_empty());
}

#[test]
fn unknown_parts_are_skipped_and_kept() {
    let w = world();
    let file = ghost::write_ghost(&finished(&w), &about()).unwrap();
    let f = changed(&file, |b| {
        add_part(b, 7, b"a later idea");
        add_part(b, 0x7FFF, b"");
    });
    let b = block_of(&f);
    assert_eq!(b.buttons, block_of(&file).buttons);
    assert_eq!(
        (b.other_parts.len(), &b.other_parts[0].data[..]),
        (2, &b"a later idea"[..])
    );
    assert_eq!(verdict(&b, &w, &f), Verdict::Same);
    // Another name and no skin: the parts are still there, and the drive is the same.
    let other = About {
        driver: Some("Kim".into()),
        ..About::default()
    };
    let again = ghost::write_again(&f, &other).unwrap().unwrap();
    let c = block_of(&again);
    assert_eq!((&c.other_parts, &c.about), (&b.other_parts, &other));
    assert_eq!(verdict(&c, &w, &again), Verdict::Same);
    // One that has to be understood.
    let read = |f: &[u8]| ghost::read_extra(f, &Ghost::decode(f).unwrap());
    let f = changed(&file, |b| {
        add_part(b, 7, b"x");
        add_part(b, 0x8009, b"y");
        // Whatever it does to the rest: nothing else is looked at.
        b[36] = 99;
    });
    let newer = Extra::Newer {
        version: 1,
        part: Some(9),
    };
    assert_eq!(read(&f), newer);
    assert_eq!(ghost::write_again(&f, &other), None);
    // Out of order, twice, number 0, too long, cut off.
    for parts in [
        &[(8, 0), (7, 0)][..],
        &[(7, 0), (7, 0)],
        &[(0, 0)],
        &[(7, 1)],
        &[(7, u32::MAX)],
    ] {
        let f = changed(&file, |b| {
            for &(tag, more) in parts {
                add_part(b, tag, b"x");
                let n = b.len();
                b[n - 5..n - 1].copy_from_slice(&1u32.wrapping_add(more).to_le_bytes());
            }
        });
        assert!(matches!(read(&f), Extra::Damaged(_)), "{parts:?}");
    }
    for length in [3u32, 7, 1 << 20, u32::MAX] {
        let f = changed(&file, |b| b[84..88].copy_from_slice(&length.to_le_bytes()));
        assert!(matches!(read(&f), Extra::Damaged(_)), "{length}");
    }
}

#[test]
fn a_track_goes_with_its_ghost_only_when_asked() {
    let w = world();
    let d = finished(&w);
    let layout = &w.track.id.as_ref().unwrap().layout;
    let without = ghost::write_ghost(&d, &about()).unwrap();
    assert!(!without.windows(13).any(|b| b == b"tmds-layout-1"));
    let asked = About {
        with_track: true,
        ..about()
    };
    let file = ghost::write_ghost(&d, &asked).unwrap();
    assert_eq!(file.len(), without.len() + 6 + layout.bytes().len());
    let b = block_of(&file);
    assert_eq!((&b.about, b.track.layout.as_ref()), (&asked, Some(layout)));
    assert_eq!(verdict(&b, &w, &file), Verdict::Same);
    // It can be taken out, but not made up.
    let out = ghost::write_again(&file, &about()).unwrap().unwrap();
    assert_eq!(out, without);
    assert!(ghost::write_again(&out, &asked).unwrap().is_err());
    // Another track's layout is of no use, and costs nothing else.
    let n = file.len() - 20 - layout.bytes().len();
    let g = Ghost::decode(&file).unwrap();
    let begin = g.stream_offset() + g.stream_len();
    let f = changed(&file, |b| b[n - begin + 19] ^= 1);
    let b = block_of(&f);
    assert_eq!((b.track.layout.is_none(), b.other_parts.len()), (true, 1));
    assert_eq!(verdict(&b, &w, &f), Verdict::Same);
    // The game's own tracks stay where they are.
    let mut p = parts();
    p.id.as_mut().unwrap().name = Some("sta/easy/0".into());
    let own = World::new(Arc::new(TrackMap::from_parts(p).unwrap()), w.car.clone());
    let d = finished(&own);
    assert!(matches!(
        ghost::write_ghost(&d, &asked),
        Err(ghost::WriteError::About(_))
    ));
    let name = block_of(&ghost::write_ghost(&d, &about()).unwrap())
        .track
        .name;
    assert_eq!(name.as_deref(), Some("sta/easy/0"));
}

/// The world of the other tests, as if pieces 1 and 5 were a hill of somebody's own. (That the shapes are others does not matter here.)
fn world_with_a_hill() -> World {
    let mut p = parts();
    let id = p.id.as_mut().unwrap();
    let mut bytes = id.layout.bytes().to_vec();
    let pieces = id.layout.piece_count();
    bytes[12] = b'2';
    bytes.push(1);
    // Its number, a shape for the ground, none that is driven on for the raised one.
    let number = bytes[18 + 5];
    bytes.extend([&[number][..], &[0x5A; 20], &[0; 20]].concat());
    bytes.extend((0..pieces).map(|i| u8::from(i == 1 || i == 5)));
    id.layout = TrackLayout::parse(&bytes).expect("a layout of the second form");
    World::new(Arc::new(TrackMap::from_parts(p).unwrap()), world().car)
}

#[test]
fn a_ghost_says_on_which_own_blocks_it_was_driven() {
    let (w, plain_world) = (world_with_a_hill(), world());
    let layout = &w.track.id.as_ref().unwrap().layout;
    let plain = &plain_world.track.id.as_ref().unwrap().layout;
    assert_eq!(&layout.plain(), plain);
    let d = finished(&w);
    // The game's part alone would look like a drive on the plain track.
    assert_eq!(ghost::write_plain(&d), Err(ghost::WriteError::OwnGround));
    assert!(ghost::games_part(&d).is_ok());
    let file = ghost::write_ghost(&d, &about()).unwrap();
    let b = block_of(&file);
    assert_eq!(b.track.fingerprint, layout.fingerprint());
    let own = b.own_ground.clone().expect("part 4");
    assert_eq!(
        (own.plain, &own.kinds),
        (plain.fingerprint(), &layout.own_kinds())
    );
    assert_eq!(
        (&b.other_parts[..], b.track.layout.is_none()),
        (&[][..], true)
    );
    assert_eq!(verdict(&b, &w, &file), Verdict::Same);
    // Not on the plain track, and not on another version of the hill.
    assert_eq!(b.fits(&w), Ok(()));
    assert_eq!(b.fits(&plain_world), Err(ghost::Misfit::Track));
    // A drive without own blocks has no such part, and is as it always was.
    let without = ghost::write_ghost(&finished(&plain_world), &about()).unwrap();
    assert_eq!(block_of(&without).own_ground, None);
    assert_eq!(file.len(), without.len() + 6 + 20 + 1 + 41);
    // It stays when the file gets another name, and goes along with the layout.
    let asked = About {
        with_track: true,
        ..about()
    };
    let with_track = ghost::write_ghost(&d, &asked).unwrap();
    let c = block_of(&with_track);
    assert_eq!(
        (c.track.layout.as_ref(), &c.own_ground),
        (Some(layout), &b.own_ground)
    );
    let again = ghost::write_again(&with_track, &about()).unwrap().unwrap();
    assert_eq!(again, file);

    // Together with how it was driven, also after another name.
    let bits = ghost::WENT_BACK | ghost::STEPPED;
    let both = ghost::write_ghost_driven(&d, &about(), Some(bits)).unwrap();
    for f in [
        &both,
        &ghost::write_again(&both, &about()).unwrap().unwrap(),
    ] {
        let c = block_of(f);
        assert_eq!(
            (c.not_in_one_go(), &c.own_ground),
            (Some(bits), &b.own_ground)
        );
        assert_eq!(verdict(&c, &w, f), Verdict::Same);
    }
    assert_eq!(both.len(), file.len() + 6 + 4);

    // One that is not written as it should be, or says something else than the layout, is ignored and kept.
    let part = file.len() - 20 - 62;
    let g = Ghost::decode(&file).unwrap();
    let begin = g.stream_offset() + g.stream_len();
    // The number of kinds; both checksums 0.
    for (at, bytes) in [(20, &[2u8][..]), (20, &[0]), (22, &[0; 20])] {
        let f = changed(&file, |b| {
            b[part - begin + at..][..bytes.len()].copy_from_slice(bytes)
        });
        let b = block_of(&f);
        assert_eq!(
            (b.own_ground.is_none(), b.other_parts.len()),
            (true, 1),
            "{at}"
        );
        assert_eq!(b.other_parts[0].number, 4);
        assert_eq!(verdict(&b, &w, &f), Verdict::Same);
        let again = ghost::write_again(&f, &about()).unwrap().unwrap();
        assert_eq!(again, f);
    }
    let part = with_track.len() - 20 - 62;
    let f = changed(&with_track, |b| b[part - begin] ^= 1);
    let b = block_of(&f);
    assert_eq!(
        (b.own_ground.is_none(), b.track.layout.is_some()),
        (true, true)
    );
}

#[test]
fn a_ghost_knows_the_world_it_was_driven_in() {
    use ghost::Misfit;
    let w = world();
    let b = block_of(&ghost::write_ghost(&finished(&w), &about()).unwrap());
    let with = |change: &dyn Fn(&mut TrackParts)| {
        let mut p = parts();
        change(&mut p);
        World::new(Arc::new(TrackMap::from_parts(p).unwrap()), w.car.clone())
    };
    assert_eq!(b.fits(&with(&|_| ())), Ok(()));
    let id = |p: &mut TrackParts| p.id.clone().unwrap();
    let other =
        |p: &mut TrackParts| p.id = Some(made_up::track_id(Environment::Stadium, 2, &p.pieces));
    assert_eq!(b.fits(&with(&other)), Err(Misfit::Track));
    assert_eq!(b.fits(&with(&|p| p.id = None)), Err(Misfit::Track));
    let platform = |p: &mut TrackParts| {
        p.id = Some(TrackId {
            is_platform: true,
            ..id(p)
        })
    };
    assert_eq!(b.fits(&with(&platform)), Err(Misfit::Kind));
    assert_eq!(
        b.fits(&w.clone().with_rules(Rules::TestDrive)),
        Err(Misfit::Kind)
    );
    let balloon = |p: &mut TrackParts| {
        p.id = Some(TrackId {
            balloon: 1,
            ..id(p)
        })
    };
    assert_eq!(b.fits(&with(&balloon)), Err(Misfit::Balloon));
    assert_eq!(
        b.fits(&with(&|p| p.meshes[1] = plate(3, 0))),
        Err(Misfit::Meshes)
    );
    let car = |c: CarModel| World::new(w.track.clone(), Arc::new(c));
    assert_eq!(
        b.fits(&car(made_up::car(Environment::Rally))),
        Err(Misfit::Car)
    );
    // Every field of the car a step can read.
    let changes: [&dyn Fn(&mut CarModel); 8] = [
        &|c| c.numbers.brake_friction += 1,
        &|c| c.wheels[2][1] += 1,
        &|c| c.corners[3][2] += 1,
        &|c| c.gravity -= 1,
        &|c| c.bounce += 1,
        &|c| c.on_surface[12].normal_driving_friction += 1,
        &|c| c.gearbox.gears[1].torque += 1,
        &|c| c.spring_steering = true,
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut c = (*w.car).clone();
        change(&mut c);
        assert!(c.is_modified(), "{i}");
        let other = car(c);
        assert_eq!(b.fits(&other), Err(Misfit::CarNumbers), "{i}");
        // Such a drive is never written, not even without our block.
        let d = finished_or_not(&other);
        assert_eq!(
            ghost::write_ghost(&d, &about()),
            Err(ghost::WriteError::ModifiedCar)
        );
        assert_eq!(ghost::write_plain(&d), Err(ghost::WriteError::ModifiedCar));
    }
    let d = finished(&with(&|p| p.id = None));
    assert_eq!(
        ghost::write_ghost(&d, &about()),
        Err(ghost::WriteError::NoTrack)
    );
    // Pinned: other programs write the same numbers (studio-ghost.md 2.6).
    assert_eq!(
        (b.car_numbers, b.meshes),
        (0x6F5F_1C0B_7309_CA4E, 0x34C7_85F1_02D5_845D)
    );
}

fn finished_or_not(w: &World) -> Drive {
    driven(w, &list(400))
}

/// A changed number is changed in every place it goes to.
#[test]
fn a_modified_car() {
    let c = car();
    let same = c.modified(|_| ()).unwrap();
    assert!(!same.is_modified() && same == c);
    let grip = c.modified(|m| m.params.numbers.side_friction /= 2).unwrap();
    assert_eq!(grip.numbers.side_friction * 2, c.numbers.side_friction);
    // The car's own, on no surface; the others are given by hand in this car.
    assert_eq!(grip.on_surface[0].side_friction, grip.numbers.side_friction);
    assert_eq!(grip.on_surface[1], c.on_surface[1]);
    let all = c
        .modified(|m| {
            m.gravity /= 2;
            m.params.numbers.collision_elasticity = 7;
            m.params.numbers.front_radius += 5;
            m.params.front_wheel[0] += 9;
            m.params.chassis_right_rear[2] -= 9;
            m.engine_power = 2 * U;
        })
        .unwrap();
    assert_eq!((all.gravity, all.bounce), (c.gravity / 2, 7));
    assert_eq!(
        all.wheel_radius,
        [
            c.wheel_radius[0] + 5,
            c.wheel_radius[1] + 5,
            c.wheel_radius[2],
            c.wheel_radius[3]
        ]
    );
    assert_eq!(
        (all.wheels[0][0], all.wheels[1][0]),
        (c.wheels[0][0] + 9, c.wheels[1][0] - 9)
    );
    assert_eq!(all.corners[2][2], c.corners[2][2] - 9);
    for (a, b) in all.gearbox.gears.iter().zip(&c.gearbox.gears) {
        assert!((a.torque - 2 * b.torque).abs() <= 8, "{a:?} {b:?}");
    }
    assert!(grip.is_modified() && all.is_modified());
    // Back again it is the game's car.
    let back = grip
        .modified(|m| m.params.numbers.side_friction *= 2)
        .unwrap();
    assert!(!back.is_modified() && back == c);
    // It drives in another way, and half the gravity falls more slowly.
    let w = world();
    let light = World::new(
        w.track.clone(),
        Arc::new(c.modified(|m| m.gravity /= 2).unwrap()),
    );
    assert_ne!(finished_or_not(&light).state(), finished_or_not(&w).state());
    // Numbers of any size do not panic.
    let mut rng = Rng(77);
    for _ in 0..300 {
        let mut any = || match rng.below(4) {
            0 => 0,
            1 => i32::MIN,
            2 => i32::MAX,
            _ => rng.next() as i32,
        };
        let Ok(wild) = c.modified(|m| {
            let n = &mut m.params.numbers;
            for v in [
                &mut n.front_radius,
                &mut n.wheel_travel_phys,
                &mut n.suspension_force_linear_y,
                &mut n.rpm_max,
                &mut n.steer_rate,
                &mut n.steer_effect_speed_fraction_1,
                &mut n.body_roll_max,
                &mut n.angular_friction_y_air,
                &mut n.rpm_auto_upshift,
            ] {
                *v = any();
            }
            (m.gravity, m.engine_power) = (any(), any());
        }) else {
            continue;
        };
        let _ = finished_or_not(&World::new(w.track.clone(), Arc::new(wild)));
    }
}

/// The whole of the game's part is compared: 2 laps of 3 checkpoints have as many times as 3 laps of 2.
#[test]
fn every_byte_of_the_games_part_counts() {
    let mut p = parts();
    (p.laps, p.checkpoint_count) = (3, 2);
    p.id = Some(made_up::track_id(Environment::Stadium, 3, &p.pieces));
    let w = World::new(Arc::new(TrackMap::from_parts(p).unwrap()), Arc::new(car()));
    let file = ghost::write_ghost(&finished_or_not(&w), &about()).unwrap();
    let b = block_of(&file);
    assert_eq!(verdict(&b, &w, &file), Verdict::Same);
    let mut f = file.clone();
    assert_eq!((f[12], f[16]), (3, 2));
    (f[12], f[16]) = (2, 3);
    let f = signed(f);
    let Verdict::Differs(x) = verdict(&block_of(&f), &w, &f) else {
        panic!("2 x 3 passes for 3 x 2");
    };
    assert_eq!(x.what, ghost::What::Header);
}

#[test]
fn a_text_transfer_is_called_by_its_name() {
    let w = world();
    let file = ghost::write_ghost(&finished(&w), &about()).unwrap();
    let begin = ghost::write_plain(&finished(&w)).unwrap().len();
    let unix = |f: &[u8]| -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        for &b in f {
            if b == b'\n' && out.last() == Some(&b'\r') {
                out.pop();
            }
            out.push(b);
        }
        out
    };
    let dos = |f: &[u8]| {
        f.iter()
            .flat_map(|&b| {
                if b == b'\n' {
                    vec![b'\r', b'\n']
                } else {
                    vec![b]
                }
            })
            .collect::<Vec<u8>>()
    };
    let latin = |f: &[u8]| {
        f.iter()
            .map(|&b| char::from(b))
            .collect::<String>()
            .into_bytes()
    };
    let lossy = |f: &[u8]| String::from_utf8_lossy(f).into_owned().into_bytes();
    let seven = |f: &[u8]| f.iter().map(|b| b & 0x7F).collect::<Vec<u8>>();
    for (name, f) in [
        ("unix", unix(&file)),
        ("dos", dos(&file)),
        ("latin", latin(&file)),
        ("lossy", lossy(&file)),
        ("seven", seven(&file)),
    ] {
        assert!(ghost::is_text_transfer(&f), "{name}");
        if let Ok(g) = Ghost::decode(&f) {
            assert_eq!(
                ghost::read_extra(&f, &g),
                Extra::Damaged(ghost::TEXT_TRANSFER),
                "{name}"
            );
        }
    }
    let read = |f: &[u8]| ghost::read_extra(f, &Ghost::decode(f).unwrap());
    assert!(!ghost::is_text_transfer(&file) && !ghost::is_text_transfer(&file[..begin]));
    // Other damage to the mark has other names.
    let mut f = file.clone();
    f[begin + 3] ^= 4;
    assert_eq!(read(&f), Extra::Damaged("its mark"));
    let mut f = file.clone();
    f.insert(begin, 0);
    assert_eq!(
        read(&f),
        Extra::Damaged("bytes are missing or too many in front of it")
    );
}

#[test]
fn a_piece_ahead_has_to_exist() {
    let w = world();
    let file = ghost::write_ghost(&finished(&w), &about()).unwrap();
    let read = |f: &[u8]| ghost::read_extra(f, &Ghost::decode(f).unwrap());
    let with = |piece: u8| changed(&file, |b| b[40] = piece);
    assert!(
        matches!(read(&with(7)), Extra::Good(_)) && matches!(read(&with(127)), Extra::Damaged(_))
    );
    // The track has 8 pieces, which only the track can tell.
    let b = block_of(&with(8));
    assert_eq!(
        b.drive(w.clone()).err(),
        Some(tmds_sim::DriveError::NoSuchPiece)
    );
    let asked = About {
        with_track: true,
        ..about()
    };
    let file = ghost::write_ghost(&finished(&w), &asked).unwrap();
    assert!(matches!(
        read(&changed(&file, |b| b[40] = 8)),
        Extra::Damaged(_)
    ));
}

#[test]
fn the_horn_sounds_when_pressed() {
    let w = world();
    let mut d = Drive::new(w.clone(), RunStart::default());
    let mut horns = Vec::new();
    for i in 0..3000 {
        let mut b = Buttons::ACCELERATE;
        if (10..15).contains(&i) || i % 200 == 0 || d.state().race.finish_noted && i % 2 == 0 {
            b = b | Buttons::HORN;
        }
        let allowed = d.state().race.restart_allowed;
        let Ok(e) = d.live(b, &mut ()) else {
            break;
        };
        if e.horn {
            assert!(allowed);
            horns.push(i);
        }
    }
    assert!(horns.starts_with(&[0, 10, 200, 400]), "{horns:?}");
    assert_eq!(d.progress().stop, Some(Stop::RaceOver));
    // In the run-out it is silent.
    let finish = d
        .marks()
        .iter()
        .find(|m| m.events.finish.is_some())
        .unwrap();
    assert!(horns.iter().all(|&h| h <= finish.update + 1), "{horns:?}");
}

#[test]
fn attempts_can_be_taken_apart() {
    let w = world();
    let mut all = list(900);
    all[300] = Buttons::RESTART;
    all[620] = Buttons::RESTART | Buttons::LEFT;
    let d = driven(&w, &all);
    assert_eq!(
        d.attempts().iter().map(|a| a.first).collect::<Vec<_>>(),
        [0, 300, 620]
    );
    let mut last = d.clone();
    last.forget_earlier_attempts();
    let mut alone = d.only(2).unwrap();
    alone.advance(usize::MAX);
    same_drive(&last, &alone);
    assert_eq!((last.records(), last.state()), (d.records(), d.state()));
    assert_eq!(
        ghost::write_ghost(&last, &about()),
        ghost::write_ghost(&d, &about())
    );
    // It goes on, and back, as any other.
    for to in [0, 1, 59, 60, 61, 130, 279] {
        let (mut a, mut b) = (last.clone(), alone.clone());
        for d in [&mut a, &mut b] {
            d.change_from(to, &list(100)).unwrap();
            d.advance(usize::MAX);
        }
        same_drive(&a, &b);
        assert_eq!(last.state_at(to), alone.state_at(to), "{to}");
    }
    let mut middle = d.only(1).unwrap();
    middle.advance(usize::MAX);
    assert_eq!(
        (middle.buttons(), middle.attempts().len()),
        (&all[300..620], 1)
    );
    assert!(d.only(3).is_none());
}

/// Six pieces of road that all reach over the whole road, so none is ever far.
fn crowded() -> World {
    let mut p = parts();
    for (i, piece) in p.pieces.iter_mut().take(6).enumerate() {
        let (x, y) = (4 + i as i32 % 3, 1 + i as i32 / 3);
        piece.cells.extend((2..=9).map(|z| [x, y, z]));
    }
    // The checkpoint is behind the car by then. No finish: in the run-out the game takes neither X nor Y.
    p.triggers.remove(0);
    World::new(Arc::new(TrackMap::from_parts(p).unwrap()), Arc::new(car()))
}

/// What a view does with a refused update: it stands still until somebody answers.
#[test]
fn a_driver_can_answer_a_sixth_piece() {
    use std::time::Duration;
    use tmds_sim::{Driver, Status};
    let ms = Duration::from_millis(17);
    let mut d = Driver::new(crowded());
    d.resume();
    d.press(Buttons::ACCELERATE);
    while d.status() == Status::Driving {
        d.turn(ms);
    }
    assert_eq!(d.status(), Status::Refused { piece: 5 });
    let (at, state) = (d.drive().progress().driven, *d.state());
    for _ in 0..50 {
        assert!(d.turn(ms).events().is_empty());
    }
    // Trying again changes nothing, and is refused again.
    d.resume();
    assert_eq!(d.status(), Status::Driving);
    d.turn(ms * 2);
    assert_eq!(d.status(), Status::Refused { piece: 5 });
    assert!(d.drive().progress().driven == at && *d.state() == state);
    // "Go back two seconds": it goes on at once.
    let mut back = d.clone();
    back.back(Driver::updates_in(Duration::from_secs(2)));
    assert_eq!(
        (back.status(), back.drive().progress().driven),
        (Status::Driving, at - 120)
    );
    back.release_all();
    back.press(Buttons::BRAKE);
    for _ in 0..60 {
        assert_eq!(back.turn(ms * 2).late, 0);
    }
    assert_eq!(back.status(), Status::Driving);
    // X and Y, as in the game.
    for (button, to) in [
        (Buttons::RESPAWN, PutBack::Checkpoint),
        (Buttons::RESTART, PutBack::Start),
    ] {
        let mut d = d.clone();
        d.press(button);
        d.release(button);
        let turn = d.turn(ms);
        assert_eq!(turn.events()[0].put_back, Some(to));
        assert_eq!(d.status(), Status::Driving);
    }
}

/// The sixth is refused, and X and Y still help.
#[test]
fn a_sixth_piece_does_not_end_a_live_drive() {
    let w = crowded();
    let mut d = Drive::new(w.clone(), RunStart::default());
    let mut refused = None;
    for _ in 0..1500 {
        if let Err(stop) = d.live(Buttons::ACCELERATE, &mut ()) {
            refused = Some(stop);
            break;
        }
    }
    assert_eq!(refused, Some(Stop::SixthNearPiece { piece: 5 }));
    let (state, n) = (*d.state(), d.progress().driven);
    assert_eq!((state.stopped, d.buttons().len()), (None, n));
    for _ in 0..3 {
        assert!(d.live(Buttons::ACCELERATE, &mut ()).is_err());
        assert_eq!((d.state(), d.progress().driven), (&state, n));
    }
    for (button, back) in [
        (Buttons::RESPAWN, PutBack::Checkpoint),
        (Buttons::RESTART, PutBack::Start),
    ] {
        let mut d = d.clone();
        let e = d.live(button, &mut ()).unwrap();
        assert_eq!(e.put_back, Some(back));
        d.live(Buttons::NONE, &mut ()).unwrap();
        assert_eq!(d.progress().driven, n + 2);
        same_drive(&d, &driven(&w, d.buttons()));
    }
    // Up to there it is a ghost like any other.
    let file = ghost::write_ghost(&d, &about()).unwrap();
    let g = Ghost::decode(&file).unwrap();
    let Extra::Good(b) = ghost::read_extra(&file, &g) else {
        panic!("no block");
    };
    let mut again = b.drive(w).unwrap();
    again.advance(usize::MAX);
    assert_eq!(b.compare(&again, &g, &file), Verdict::Same);
}

/// The Desert car hops when it hits ground of a certain steepness (physics.md 7.8): on slopes made just so, exactly at both limits.
#[test]
fn the_desert_car_hops_between_two_limits() {
    use tmds_sim::math::{add, unit};
    use tmds_sim::{CarState, Detail, NearPieces, Shape, Trace, step_car};
    #[derive(Default)]
    struct Hop {
        bounce: [i32; 3],
        corners: u32,
        hopped: bool,
    }
    impl Trace for Hop {
        const DETAILS: bool = true;
        fn detail(&mut self, d: &Detail<'_>) {
            match d {
                Detail::Corner(c) => {
                    self.bounce = add(self.bounce, c.bounce);
                    self.corners += 1;
                }
                Detail::Velocity {
                    cause: VelocityCause::DesertHop,
                    ..
                } => self.hopped = true,
                _ => {}
            }
        }
    }
    let desert = made_up::car(Environment::Desert);
    let near = NearPieces::from_parts(
        [0, 255, 255, 255, 255],
        0,
        &[Shape {
            body: 0,
            placed_as: 0,
        }],
    )
    .unwrap();
    let mut seen = std::collections::BTreeMap::new();
    for rise in (12 * U..14 * U).chain(27 * U..30 * U).step_by(24) {
        let mut p = parts();
        p.meshes[0] = plate(0, rise);
        let map = TrackMap::from_parts(p).unwrap();
        let middle = map.bodies[0].place.position;
        for down in [4 * U, 7 * U, 11 * U] {
            for lift in [0, U / 4, U / 2] {
                let mut body = Frame::LEVEL;
                body.position = add(middle, [0, rise / 2 + lift, 0]);
                let mut c = CarState::at_rest(&body);
                c.velocity = [0, -down, 0];
                c.steps_on_ground = 3;
                let mut hop = Hop::default();
                step_car(&desert, &map, &near, &mut c, Buttons::NONE, &mut hop);
                if hop.corners > 0 {
                    let up = unit(hop.bounce)[1];
                    assert_eq!(hop.hopped, (0xE3E..=0xFAD).contains(&up), "{up:#x}");
                    *seen.entry(up).or_insert(0) += 1;
                }
            }
        }
    }
    for limit in [0xE3D, 0xE3E, 0xFAD, 0xFAE] {
        assert!(seen.contains_key(&limit), "never {limit:#x}: {seen:x?}");
    }
}

/// A test drive from the middle of the track: it drives at once and is put back there, no crossing counts, and there is nothing to make a ghost of.
#[test]
fn from_the_middle_nothing_is_left() {
    let place = tmds_sim::Place {
        cell: [8, 0, 8],
        turn: 0,
    };
    let w = world().from_here(place);
    assert_eq!((w.countdown(), w.laps()), (0, 1));
    let mut d = Drive::new(w.clone(), RunStart::default());
    let first = d.state().race.shown.position;
    assert!(d.state().race.started, "without a countdown");
    d.extend(&[Buttons::ACCELERATE; 900]).unwrap();
    d.extend(&[Buttons::RESPAWN]).unwrap();
    assert_eq!(d.advance(usize::MAX).driven, 901, "nothing ends it");
    let near = d.state().race.shown.position;
    assert!(
        (0..3).all(|i| (near[i] - first[i]).abs() < 0x1000),
        "{near:?}"
    );
    assert!(d.marks().iter().all(|m| {
        let e = &m.events;
        !e.started && (e.checkpoints, e.laps_ended, e.finish) == (0, 0, None)
    }));
    assert_eq!((d.finish_time(), d.record_count()), (None, 0));
    let refused = tmds_sim::ghost::write_ghost(&d, &tmds_sim::ghost::About::default());
    assert_eq!(refused, Err(tmds_sim::ghost::WriteError::NotStarted));
}
