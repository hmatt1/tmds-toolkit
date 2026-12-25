//! L2 for M10: `tmds-sim` against the game's own race update host-built from the decompilation (`tmds_oracle::sim`): rays, near
//! pieces, the car's step stage by stage from made-up states, and whole races. Every number is compared as it is, without a
//! tolerance. What is compared, and what is not, is listed in `docs/oracle.md`, "M10".
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;
#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;
#[path = "common/sim.rs"]
mod sim;

use sim::*;
use tmds_sim::trace::{Detail, Stage};
use tmds_sim::{
    Buttons, CarState, Drive, Frame, Hit, NO_PIECE, NearPieces, Ray, RayKind, RunStart, State,
    Trace, cast_rays, step_car,
};

/// Pieces that can be near at the same time: one, and up to four from its surroundings.
fn neighbours(course: &Course, rng: &mut Rng) -> Vec<u8> {
    let map = &course.world.track;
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

/// The operations everything is made of, on numbers of every size.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn arithmetic_agrees() {
    use tmds_sim::math;
    let mut g = open_game();
    let mut rng = Rng(8);
    let mut zero_divisors = 0;
    for i in 0..400_000 {
        let bits = 1 + rng.below(32) as u32;
        let mut number = |bits: u32| ((rng.next() >> 32) as i32) >> (32 - bits);
        let mut a: [i32; 3] = std::array::from_fn(|_| number(bits));
        let mut b: [i32; 3] = std::array::from_fn(|_| number(1 + (bits * 7 + 5) % 32));
        let (k, angle) = (number(bits), number(1 + bits / 2).max(-i32::MAX));
        let mut m = Frame {
            left: std::array::from_fn(|_| number(14)),
            up: std::array::from_fn(|_| number(14)),
            forward: std::array::from_fn(|_| number(14)),
            position: std::array::from_fn(|_| number(22)),
        };
        match i % 16 {
            0 => b[0] = 0,
            1 => a = [0; 3],
            2 => m.up = m.left,
            _ => {}
        }
        zero_divisors += u32::from(b[0] == 0);
        let rows = [m.left, m.up, m.forward, m.position];
        let game = g.arithmetic(&a, &b, k, angle, &rows).unwrap();
        let mut sim = vec![math::mul(a[0], b[0]), math::div(a[0], b[0])];
        sim.push(math::mul_wide(k, math::inverse_wide(b[0])));
        sim.push(math::dot(a, b));
        sim.extend(math::cross(a, b));
        sim.push(math::length(a));
        sim.extend(math::unit(a));
        sim.extend(m.place(a));
        for f in [Frame::turn_about(math::unit(a), angle), m.undone()] {
            sim.extend([f.left, f.up, f.forward, f.position].concat());
        }
        assert_eq!(sim, game, "a {a:?} b {b:?} k {k} angle {angle} {m:?}");
    }
    eprintln!("arithmetic: 400000 sets, {zero_divisors} divisions by zero");
}

/// Collects every hit, by ray.
#[derive(Default)]
struct AllHits(Vec<(Ray, Hit, bool)>);

impl Trace for AllHits {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        if let Detail::Hit { ray, hit, used } = d {
            self.0.push((*ray, *hit, *used));
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn rays_agree() {
    let mut g = open_game();
    let mut rng = Rng(1);
    let mut n = Counts::default();
    let mut there = std::collections::BTreeSet::new();
    for course in courses(|_| true) {
        g.track(&course.game, 0).unwrap();
        let map = &course.world.track;
        there.extend(
            map.bodies
                .iter()
                .flat_map(|b| b.triangles.iter().map(|t| t.surface)),
        );
        // Bodies whose mesh has no height: the game divides by zero when it looks for their triangles.
        let flat: Vec<u16> = course
            .track
            .placement
            .pieces
            .iter()
            .flat_map(|p| {
                p.collision_name
                    .iter()
                    .chain(p.pillars.iter().flat_map(|l| &l.collision_name))
            })
            .zip(0u16..)
            .filter(|(name, _)| {
                let file =
                    tmds_core::hzc::Hzc::parse(&read(&tmds_core::pieces::collision_file(name)))
                        .unwrap();
                file.grid.is_some_and(|g| g.size.contains(&0))
            })
            .map(|(_, body)| body)
            .collect();
        for round in 0..150 {
            let mut pieces = neighbours(&course, &mut rng);
            if round < 20 && !flat.is_empty() {
                pieces = vec![map.bodies[usize::from(rng.pick(&flat))].piece];
            }
            let near = near_of(map, &pieces, NO_PIECE);
            set_game_near(&mut g, map, &near);
            same_near(map, &near, &mut g).unwrap_or_else(|e| panic!("{}: {e}", course.name));
            for _ in 0..6 {
                let car = random_car(&course, rng.pick(&pieces), &mut rng);
                let count = 1 + rng.below(10) as usize;
                let rays: Vec<Ray> = (0..count)
                    .map(|i| {
                        let away = rng.vector(0x4000);
                        let down = rng.chance(2);
                        Ray {
                            // Only a name here; the number tells the rays apart.
                            kind: RayKind::Wheel(i as u8),
                            start: tmds_sim::math::add(car.body.position, away),
                            direction: if down {
                                car.body.up.map(|c| -c)
                            } else {
                                tmds_sim::math::unit(rng.vector(0x1000))
                            },
                            length: rng.pick(&[0x1000, 0x2000, 0x2B32, 0x800, 0x8000]),
                        }
                    })
                    .collect();
                let raw: Vec<[i32; 7]> = rays
                    .iter()
                    .map(|r| {
                        let ([a, b, c], [d, e, f]) = (r.start, r.direction);
                        [a, b, c, d, e, f, r.length]
                    })
                    .collect();
                let game = g.cast(&raw).unwrap();
                let mut all = AllHits::default();
                let first = cast_rays(map, &near, &rays, &mut all).unwrap();
                let quick = cast_rays(map, &near, &rays, &mut ()).unwrap();
                assert_eq!(first, quick, "{}: with and without a trace", course.name);
                let mut sim = Vec::new();
                for (i, ray) in rays.iter().enumerate() {
                    for (_, h, _) in all.0.iter().filter(|(r, _, _)| r.kind == ray.kind) {
                        let ([a, b, c], [d, e, f]) = (h.normal, h.point);
                        sim.push([i as i32, h.distance, a, b, c, d, e, f, h.surface]);
                        n.add(match h.target {
                            tmds_sim::Target::Ground => "hits on the ground",
                            tmds_sim::Target::Mesh {
                                body, placed_as, ..
                            } if body != placed_as => "hits on a mesh another piece holds",
                            tmds_sim::Target::Mesh { .. } => "hits on a mesh",
                        });
                        if let tmds_sim::Target::Mesh { body, .. } = h.target
                            && flat.contains(&body)
                        {
                            n.add("hits on a mesh with a flat grid");
                        }
                        if h.distance < 0 {
                            n.add("hits behind the start");
                        }
                        n.add(format!("surface {:>2}", h.surface));
                    }
                }
                assert_eq!(sim, game, "{}: {pieces:?}, {rays:?}", course.name);
                n.add("bundles of rays");
            }
        }
    }
    grazing_rays_agree(&mut g, &mut rng, &mut n);
    n.print("rays:");
    for facing in [15, 16, 17] {
        assert!(n.0.contains_key(&format!("rays that face a triangle by {facing}")));
    }
    for s in there {
        assert!(
            n.0.contains_key(&format!("surface {s:>2}")),
            "no hit on surface {s}"
        );
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn near_pieces_agree() {
    let mut g = open_game();
    let mut rng = Rng(2);
    let mut n = Counts::default();
    for course in courses(|_| true) {
        g.track(&course.game, 0).unwrap();
        let map = &course.world.track;
        for _ in 0..40 {
            let first = rng.below(map.pieces.len() as u64) as u8;
            let mut near = near_of(map, &[first], NO_PIECE);
            set_game_near(&mut g, map, &near);
            let mut p = random_car(&course, first, &mut rng).body.position;
            let mut v = rng.vector(0x40000);
            for _ in 0..60 {
                if rng.chance(6) {
                    v = rng.vector(0x40000);
                }
                if rng.chance(20) {
                    v = [0; 3];
                }
                let far = tmds_sim::math::scale(v, 0x800);
                p = tmds_sim::math::add(p, far);
                p[1] = p[1].clamp(-0x1000, 0x9_0000);
                let sim = near.update(map, p, v);
                let game = g.near_update(&p, &v).unwrap();
                n.add("updates");
                if sim.is_err() || game != tmds_oracle::sim::GameEnd::Done {
                    assert!(
                        sim.is_err() && game == tmds_oracle::sim::GameEnd::SixthPiece,
                        "{}: only one side found a sixth piece",
                        course.name
                    );
                    n.add("sixth pieces");
                    break;
                }
                same_near(map, &near, &mut g).unwrap_or_else(|e| panic!("{}: {e}", course.name));
                n.add(format!(
                    "{} slots in use",
                    near.slots.iter().filter(|&&p| p != NO_PIECE).count()
                ));
                if near.shapes().iter().any(|s| s.body != s.placed_as) {
                    n.add("with a mesh another piece holds");
                }
            }
        }
    }
    n.print("near pieces:");
    assert!(n.0.contains_key("5 slots in use"));
}

/// Wherever more than five pieces are close together: five of them near, and the car looking at a sixth. Both sides have to stop.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn sixth_near_pieces_agree() {
    let mut g = open_game();
    let mut rng = Rng(4);
    let (mut stops, mut tables, mut all) = (0, 0, 0);
    for course in courses(|_| true)
        .iter()
        .filter(|c| c.name.ends_with("(balloon 0)"))
    {
        g.track(&course.game, 0).unwrap();
        let map = &course.world.track;
        let mut possible = false;
        for i in 0..8400 {
            let (y, x, z) = (i / 400, i / 20 % 20, i % 20);
            // Straight ahead, else one row above, else one below.
            let Some(ahead) = [y, y + 1, y - 1]
                .into_iter()
                .find_map(|y| map.piece_at(x, y, z))
            else {
                continue;
            };
            // The game's window (collision.md 3.3).
            let span = |c: i32| {
                let low = (c - 1).max(0);
                low..=(low + 2).min(19)
            };
            let mut close: Vec<u8> = span(y)
                .flat_map(|y| span(x).map(move |x| (x, y)))
                .flat_map(|(x, y)| span(z).filter_map(move |z| map.piece_at(x, y, z)))
                .filter(|&p| p != ahead)
                .collect();
            close.sort_unstable();
            close.dedup();
            if close.len() < 5 {
                continue;
            }
            possible = true;
            while close.len() > 5 {
                close.swap_remove(rng.below(close.len() as u64) as usize);
            }
            let mut near = near_of(map, &close, NO_PIECE);
            set_game_near(&mut g, map, &near);
            // A car that stands still looks 6 u towards +z.
            let position = [x << 17, y << 15, (z << 17) - 0x6000];
            assert_eq!(tmds_sim::cell_ahead(position, [0; 3]), [x, y, z]);
            assert_eq!(
                (
                    near.update(map, position, [0; 3]),
                    g.near_update(&position, &[0; 3])
                ),
                (
                    Err(tmds_sim::Stop::SixthNearPiece { piece: ahead }),
                    Ok(tmds_oracle::sim::GameEnd::SixthPiece)
                ),
                "{}",
                course.name
            );
            stops += 1;
        }
        all += 1;
        tables += usize::from(possible);
    }
    eprintln!("sixth near pieces: {stops} places on {tables} of {all} tables");
    assert_eq!((tables, all), (97, 123), "collision.md 3.4");
}

/// The car after each stage.
#[derive(Default)]
struct Stages(Vec<(Stage, CarState)>);

impl Trace for Stages {
    fn car_stage(&mut self, stage: Stage, car: &CarState, _: &Frame) {
        self.0.push((stage, *car));
    }
}

/// Rays from a corner of a triangle, nearly along it: how much a triangle has to face a ray to be hit.
fn grazing_rays_agree(g: &mut tmds_oracle::sim::SimGame<'_>, rng: &mut Rng, n: &mut Counts) {
    use tmds_sim::math::{cross, dot_wide, unit};
    let source = tmds_core::tracks::TrackSource::with_track_table().remove(0);
    let course = Course::new(&source, 0);
    g.track(&course.game, 0).unwrap();
    let map = &course.world.track;
    let mut found = [0; 3];
    // Often a neighbour in the same plane is hit at the same distance, so it takes some.
    while found.iter().any(|&f| f < 60) {
        let body = &map.bodies[rng.below(map.bodies.len() as u64) as usize];
        let t = body.triangles[rng.below(body.triangles.len() as u64) as usize];
        // Along the triangle, then turned towards it by single raw units.
        let along = unit(cross(t.normal, rng.vector(0x1000)));
        let few: [i32; 3] = std::array::from_fn(|_| rng.range(-12, 12));
        let direction = tmds_sim::math::add(along, few);
        let facing = -dot_wide(direction, t.cross);
        if !(15..=17).contains(&facing) {
            continue;
        }
        found[facing as usize - 15] += 1;
        n.add(format!("rays that face a triangle by {facing}"));
        let near = near_of(map, &[body.piece], NO_PIECE);
        set_game_near(g, map, &near);
        let ray = Ray {
            kind: RayKind::Wheel(0),
            start: t.corner,
            direction,
            length: 0x1000,
        };
        let ([a, b, c], [d, e, f]) = (ray.start, ray.direction);
        let game = g.cast(&[[a, b, c, d, e, f, ray.length]]).unwrap();
        let sim = cast_rays(map, &near, &[ray], &mut ()).unwrap()[0];
        assert_eq!(
            sim.map(|h| (h.distance, h.normal, h.surface)),
            game.first().map(|h| (h[1], [h[2], h[3], h[4]], h[8])),
            "facing {facing}"
        );
    }
}

/// Which branches of the step were taken, by name.
struct Branches<'a>(&'a mut Counts);

impl Trace for Branches<'_> {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        let n = &mut self.0;
        match d {
            Detail::Surface {
                counted,
                on_boost,
                on_trap,
                on_loop,
                on_half_loop,
                ..
            } => {
                n.add(format!("counted surface {counted:>2}"));
                for (on, name) in [
                    (on_boost, "boost"),
                    (on_trap, "speed trap"),
                    (on_loop, "loop"),
                    (on_half_loop, "half loop"),
                ] {
                    if *on {
                        n.add(name);
                    }
                }
            }
            Detail::Engine(e) => {
                n.add(format!("gear {}", e.gear));
                if e.gear_before != e.gear {
                    n.add("changed direction");
                }
                if e.gear_after > e.gear {
                    n.add("changed up");
                }
                if e.gear_after < e.gear {
                    n.add("changed down");
                }
                if e.torque < 0 {
                    n.add("engine braking");
                }
            }
            Detail::Velocity { cause, change } if *change != [0; 3] => {
                n.add(format!("velocity by {cause:?}"));
            }
            Detail::Spin { cause, change } if *change != [0; 3] => {
                n.add(format!("spin by {cause:?}"));
            }
            Detail::Move { still: true, .. } => n.add("stood still"),
            Detail::Corner(c) => {
                n.add("corner hits");
                if c.spin != [0; 3] {
                    n.add("corner hits with a spin");
                }
            }
            Detail::Suspension(s) => {
                let touching = s.spring_force.iter().filter(|f| **f != [0; 3]).count();
                n.add(format!("{touching} springs"));
                if s.nose_torque != [0; 3] {
                    n.add("the nose dropped");
                }
            }
            _ => {}
        }
    }
}

/// How many corners hit something in a step.
struct CornersOfStep(u32);

impl Trace for CornersOfStep {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        self.0 += u32::from(matches!(d, Detail::Corner(_)));
    }
}

/// The game runs the stages one after the other, and `CarPhysics::update` from the same state: the glue's order is the game's.
/// `tmds-sim` has to agree after each stage.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn single_steps_agree_stage_by_stage() {
    let mut g = open_game();
    let mut rng = Rng(3);
    let mut n = Counts::default();
    for course in courses(|_| true) {
        g.track(&course.game, 0).unwrap();
        let map = &course.world.track;
        for _ in 0..60 {
            let pieces = neighbours(&course, &mut rng);
            let near = near_of(map, &pieces, NO_PIECE);
            set_game_near(&mut g, map, &near);
            for _ in 0..40 {
                let before = random_car(&course, rng.pick(&pieces), &mut rng);
                let buttons = random_buttons(&mut rng);
                compare_step(&course, &near, &before, buttons, &mut g, &mut n);
            }
        }
    }
    n.print("single steps:");
    for must in [
        "speed trap",
        "boost",
        "loop",
        "half loop",
        "changed direction",
        "velocity by RoofFloor",
        "velocity by LiftedOut",
        "velocity by DesertHop",
        "velocity by LoopLimit",
        "velocity by LoopHold",
        "velocity by WorldEdge",
        "spin by Limit",
        "corner hits with a spin",
        "steps with 4 corner hits",
        "the nose dropped",
        "stood still",
        "gear -1",
    ] {
        assert!(n.0.contains_key(must), "never reached: {must}");
    }
}

fn compare_step(
    course: &Course,
    near: &NearPieces,
    before: &CarState,
    buttons: Buttons,
    g: &mut tmds_oracle::sim::SimGame<'_>,
    n: &mut Counts,
) {
    let (map, model) = (&course.world.track, &course.world.car);
    let row = car_row(before);
    let mut car = *before;
    let mut stages = Stages::default();
    let mut corners = CornersOfStep(0);
    let mut sums = Sums::default();
    step_car(
        model,
        map,
        near,
        &mut car,
        buttons,
        &mut (&mut stages, (&mut corners, (&mut sums, Branches(n)))),
    );
    n.add("steps");
    n.add(format!("steps with {} corner hits", corners.0));
    // Without a trace the rays take a shorter way.
    let mut quick = *before;
    step_car(model, map, near, &mut quick, buttons, &mut ());
    assert_eq!(quick, car, "{}: with and without a trace", course.name);

    g.set_car(&row).unwrap();
    // The game clamps the compressions twice; the second time changes nothing.
    let game_stages = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11];
    assert_eq!(stages.0.len(), game_stages.len());
    for (&k, (stage, car)) in game_stages.iter().zip(&stages.0) {
        g.car_stage(k, buttons.0).unwrap();
        if k == 8 {
            g.car_stage(9, buttons.0).unwrap();
        }
        if let Err(e) = same_car(car, &g.car().unwrap().words) {
            panic!("{}: after {stage:?}: {e}\nbefore: {before:?}", course.name);
        }
    }
    let by_stages = g.car().unwrap();
    g.set_car(&row).unwrap();
    g.car_step(buttons.0).unwrap();
    assert_eq!(
        g.car().unwrap(),
        by_stages,
        "{}: the glue's order",
        course.name
    );
    sums.same(before, &car, &by_stages.extras)
        .unwrap_or_else(|e| panic!("{}: the trace: {e}\nbefore: {before:?}", course.name));
}

/// X and Start in a car whose last piece ahead is just the one it sees after being put back: the game then leaves that piece out
/// (collision.md 7). For every checkpoint and start of the 131 courses.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn an_old_piece_ahead_after_a_restart_agrees() {
    let mut g = open_game();
    let mut n = Counts::default();
    for course in courses(|_| true) {
        g.track(&course.game, 0).unwrap();
        let map = &course.world.track;
        let start = course.world.start(Buttons::NONE);
        for p in 0..map.pieces.len() as u8 {
            if map.pieces[usize::from(p)].respawn.is_none() {
                continue;
            }
            // What it sees first, after a drive that saw nothing; then the drive before that saw this very piece.
            let mut old = NO_PIECE;
            for round in 0..2 {
                let current = old;
                let mut s = start;
                s.race.waiting_for_start = false;
                s.race.counting_down = false;
                s.race.started = true;
                if p != map.start {
                    s.race.respawn_piece = p;
                    s.race.last_checkpoint_piece = p;
                    s.race.checkpoints_passed = 1;
                }
                s.near = near_of(map, &[p], current);
                set_game(&course.world, &s, &mut g);
                let mut left_out = false;
                for u in 0..120 {
                    let raw = if u == 0 {
                        Buttons::RESPAWN
                    } else {
                        Buttons::ACCELERATE
                    };
                    let r = step_both(&course, &mut s, raw, &mut g, &mut ());
                    assert_eq!(r, Ok(true), "{}: piece {p}, update {u}", course.name);
                    if u == 0 && round == 0 {
                        old = s.near.current;
                        n.add(match old {
                            NO_PIECE => "sees nothing at first",
                            o if o == p => "sees its own piece at first",
                            _ => "sees another piece at first",
                        });
                    }
                    left_out |= current != NO_PIECE
                        && s.near.current == current
                        && !s.near.slots.contains(&current);
                }
                n.add("times put back");
                if left_out {
                    eprintln!(
                        "  left out: {}, put back to piece {p} (the start is {})",
                        course.name, map.start
                    );
                    n.add(if p == map.start {
                        "a piece left out after a restart"
                    } else {
                        "a piece left out after a respawn"
                    });
                }
            }
        }
    }
    n.print("old pieces ahead:");
}

/// The game's own way from the loading state to the race, with some updates behind the ghost menu, gives the defined start of
/// `tmds-sim`. On one track the game has enabled a second piece by then; the first update of the race does that anyway.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn starts_agree() {
    let mut g = open_game();
    let all = courses(|_| true);
    for menu_updates in [0, 1, 200] {
        // What differs at the start, and the last update after which something still did.
        let mut other = Counts::default();
        let mut lasting = Vec::new();
        for course in &all {
            g.track(&course.game, menu_updates).unwrap();
            let mut state = course.world.start(Buttons::NONE);
            same_car(&state.car, &g.car().unwrap().words).unwrap();
            if let Err(e) = same_state(&course.world, &state, &mut g) {
                other.add(e);
            }
            let mut last = None;
            for update in 1..=200 {
                tmds_sim::step(&course.world, &mut state, Buttons::NONE, &mut ()).unwrap();
                g.update(0, 1).unwrap();
                same_car(&state.car, &g.car().unwrap().words).unwrap();
                if let Err(e) = same_state(&course.world, &state, &mut g) {
                    last = Some((update, e));
                }
            }
            if let Some(l) = last {
                lasting.push((course.name.clone(), l));
            }
        }
        other.print(&format!(
            "starts after {menu_updates} updates in the menu, different:"
        ));
        eprintln!("  after the first updates: {lasting:?}");
        // The second update looks towards +z from a car that stands still, which uses up the first crossing of a line that ends
        // laps; from there on nothing is left of the menu.
        assert!(lasting.iter().all(|(_, (update, _))| *update == 1));
    }
}

/// X or Y in the very first update after the ghost menu, on every table. It is the one moment in which a second piece from the menu can stay
/// on without a slot (collision.md 7). On one built-in track it does, for some seconds. The car never notices.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_reset_in_the_first_update_after_the_menu() {
    let mut g = open_game();
    let mut n = Counts::default();
    let mut other_shapes = std::collections::BTreeSet::new();
    for (i, course) in courses(|_| true).iter().enumerate() {
        for button in [Buttons::RESPAWN, Buttons::RESTART] {
            for seed in 0..6 {
                g.track(&course.game, 1).unwrap();
                let mut state = course.world.start(Buttons::NONE);
                let mut driver = Driver::new(seed + 10 * i as u64, medal_line(course));
                driver.wild_one_in = 4;
                for u in 0..3000 {
                    let raw = if u == 0 { button } else { driver.next(&state) };
                    let b = Buttons::from_pad(raw, state.buttons_before);
                    if tmds_sim::step(&course.world, &mut state, b, &mut ()).is_err() {
                        break;
                    }
                    g.update(raw.0, 1).unwrap();
                    same_car(&state.car, &g.car().unwrap().words)
                        .unwrap_or_else(|e| panic!("{}: update {u}: {e}", course.name));
                    if same_near(&course.world.track, &state.near, &mut g).is_err() {
                        assert!(u < 400, "{}: update {u}", course.name);
                        other_shapes.insert(course.name.clone());
                    }
                    n.add("updates");
                }
            }
        }
    }
    n.print("resets in the first update:");
    n.at_least(&[("updates", 3_000_000)]);
    assert_eq!(
        other_shapes.into_iter().collect::<Vec<_>>(),
        ["des/hard/0 (balloon 0)"]
    );
}

/// Whole updates from the start on every race, with a driver who follows a medal ghost's line badly, respawns and restarts.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn whole_races_agree() {
    let mut g = open_game();
    let mut n = Counts::default();
    for (i, course) in races().iter().enumerate() {
        let before = [count_of(&n, "updates"), count_of(&n, "race starts")];
        for (seed, updates) in [(1, 5000), (2, 2500)] {
            let mut driver = Driver::new(seed + 1000 * i as u64, medal_line(course));
            if seed == 1 {
                driver.wild_one_in = 40;
            } else {
                driver.respawn_one_in = 700;
                driver.restart_one_in = 900;
            }
            race(course, &mut driver, updates, &mut g, &mut n);
        }
        let now = [count_of(&n, "updates"), count_of(&n, "race starts")];
        assert!(
            now[0] - before[0] >= 3000 && now[1] - before[1] >= 2,
            "{}: {before:?} {now:?}",
            course.name
        );
    }
    n.print("whole races:");
    n.at_least(&[
        ("updates", 500_000),
        ("checkpoints", 400),
        ("laps", 20),
        ("finishes", 40),
        ("respawns", 40),
        ("restarts", 200),
        ("races over", 40),
    ]);
}

/// Drives of 20 000 updates with drivers of every kind, on races chosen at random, for as long as wanted: 20 seconds, or
/// `TMDS_SIM_SECONDS`; on a busy computer longer, until enough has been compared. `TMDS_SIM_SEED` begins elsewhere.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn long_random_runs_agree() {
    let number = |name: &str, usual: u64| {
        std::env::var(name).map_or(usual, |v| {
            v.parse().unwrap_or_else(|_| panic!("{name}: {v}"))
        })
    };
    let time = std::time::Duration::from_secs(number("TMDS_SIM_SECONDS", 20));
    // The runs print the seed of each drive: TMDS_SIM_DRIVE begins with just that one.
    let mut seed = match number("TMDS_SIM_DRIVE", 0) {
        0 => number("TMDS_SIM_SEED", 1) * 1_000_000,
        drive => drive - 1,
    };
    // Other tests may use the game first: the time counts from when it is ours.
    let mut g = open_game();
    let begin = std::time::Instant::now();
    let mut n = Counts::default();
    let all = races();
    let lines: Vec<_> = all.iter().map(medal_line).collect();
    let least = 40_000 * time.as_secs().min(20);
    while begin.elapsed() < time || n.0.get("updates").is_none_or(|&u| u < least) {
        seed += 1;
        let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
        let i = rng.below(all.len() as u64) as usize;
        let line = if rng.chance(4) {
            Vec::new()
        } else {
            lines[i].clone()
        };
        let mut driver = Driver::new(seed, line);
        driver.wild_one_in = rng.pick(&[2, 5, 15, 60]);
        driver.respawn_one_in = rng.pick(&[0, 300, 3000]);
        driver.restart_one_in = rng.pick(&[0, 0, 4000]);
        eprintln!("seed {seed}: {}", all[i].name);
        race(&all[i], &mut driver, 20_000, &mut g, &mut n);
        n.add("drives");
    }
    n.print("long random runs:");
    n.at_least(&[("updates", least), ("finishes", 5), ("respawns", 20)]);
}

/// The same on the platform, puzzle and prebuilt tables, with random buttons.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_other_tables_agree() {
    let mut g = open_game();
    let mut n = Counts::default();
    let others = courses(|s| s.kind != tmds_core::tracks::TrackKind::Race);
    for (i, course) in others.iter().enumerate() {
        let mut driver = Driver::new(77 + i as u64, Vec::new());
        driver.respawn_one_in = 500;
        driver.restart_one_in = 1500;
        let before = count_of(&n, "updates");
        race(course, &mut driver, 3000, &mut g, &mut n);
        assert_eq!(count_of(&n, "updates") - before, 3000, "{}", course.name);
    }
    eprintln!("{} tables", others.len());
    assert_eq!(others.len(), 33);
    n.print("platform, puzzle and prebuilt tables:");
}

/// Short drives from made-up moments of a race: the car anywhere, some checkpoints passed, a used-up `current`, laps left. The
/// game's side is put into the state too, so this also shows that nothing is missing from it.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn made_up_moments_agree() {
    let mut g = open_game();
    let mut n = Counts::default();
    moments(races(), 40, 5, &mut g, &mut n);
    n.print("made-up moments:");
    for must in [
        "respawns",
        "restarts",
        "checkpoints",
        "finishes",
        "laps",
        "speed trap",
        "half loop",
        "slow pictures in the run-out",
        "races over",
    ] {
        assert!(n.0.contains_key(must), "never reached: {must}");
    }
}

/// `count` made-up moments on each course.
fn moments(
    courses: Vec<Course>,
    count: u32,
    seed: u64,
    g: &mut tmds_oracle::sim::SimGame<'_>,
    n: &mut Counts,
) {
    let mut rng = Rng(seed);
    for course in courses {
        g.track(&course.game, 0).unwrap();
        let map = &course.world.track;
        let start = course.world.start(Buttons::NONE);
        for _ in 0..count {
            let mut s = start;
            let pieces = neighbours(&course, &mut rng);
            let current = if rng.chance(2) {
                rng.pick(&pieces)
            } else {
                NO_PIECE
            };
            s.near = near_of(map, &pieces, current);
            s.car = random_car(&course, rng.pick(&pieces), &mut rng);
            if !map.triggers.is_empty() && rng.chance(3) {
                // Just before or behind a checkpoint or finish line, driving through it.
                let t = rng.pick(&map.triggers);
                let way = tmds_sim::math::scale(t.normal, rng.pick(&[0x1000, -0x1000]));
                let place = tmds_sim::math::add(
                    t.centre,
                    tmds_sim::math::scale(way, rng.range(-0x8000, -0x800)),
                );
                s.car.body = Frame {
                    left: tmds_sim::math::unit(tmds_sim::math::cross([0, 0x1000, 0], way)),
                    up: [0, 0x1000, 0],
                    forward: way,
                    position: place,
                };
                s.car.velocity = tmds_sim::math::scale(way, rng.range(0x4000, 0x30000));
                s.near = near_of(map, &[t.piece], NO_PIECE);
            }
            s.race.shown = s.car.body;
            if rng.chance(2) {
                // As after a step: not where the car is now.
                s.race.shown.position =
                    tmds_sim::math::add(s.car.body.position, rng.vector(0x1000));
            }
            s.race.waiting_for_start = rng.chance(10);
            s.race.counting_down = s.race.waiting_for_start;
            s.race.started = !s.race.waiting_for_start;
            s.race.clock = if s.race.waiting_for_start {
                rng.range(1, 0x200)
            } else {
                rng.range(0, 0x40000)
            };
            s.race.skip_first_crossing = rng.chance(3);
            s.race.laps_left = match start.race.laps_left {
                // They only ever count down from there.
                0 => rng.range(-9, 0),
                laps => rng.range(1, laps),
            };
            let checkpoints: Vec<u8> = (0..map.pieces.len() as u8)
                .filter(|&p| p != map.start && map.pieces[usize::from(p)].respawn.is_some())
                .collect();
            let all = rng.chance(3);
            for t in s.race.triggers_mut(map) {
                t.side = rng.pick(&[-1, 1]);
                t.inside = rng.chance(8);
                t.armed = t.armed && !all && rng.chance(2);
            }
            if !checkpoints.is_empty() && !rng.chance(4) {
                let last = rng.pick(&checkpoints);
                s.race.last_checkpoint_piece = last;
                // Stadium's rings do not move the respawn point.
                s.race.respawn_piece = if map.pieces[usize::from(last)].is_ring {
                    map.start
                } else {
                    last
                };
                s.race.checkpoints_passed = if all {
                    map.checkpoint_count
                } else {
                    rng.range(1, map.checkpoint_count.max(1) as i32) as u32
                };
            }
            s.buttons_before = Buttons::from_pad(random_buttons(&mut rng), Buttons::NONE);
            set_game(&course.world, &s, g);
            same_state(&course.world, &s, g)
                .unwrap_or_else(|e| panic!("{}: setting the state: {e}", course.name));
            let mut driver = Driver::new(rng.next(), Vec::new());
            driver.respawn_one_in = 60;
            driver.restart_one_in = 400;
            for u in 0..130 {
                let raw = driver.next(&s);
                let before = s;
                // Slow pictures count in the run-out.
                let frames = if rng.chance(8) {
                    rng.range(2, 4) as u8
                } else {
                    1
                };
                if frames > 1 && s.race.finished {
                    n.add("slow pictures in the run-out");
                }
                let r = step_both_frames(&course, &mut s, raw, frames, g, &mut Events(n));
                match r {
                    Ok(true) => n.add("updates"),
                    Ok(false) => {
                        n.add(if s.race.over {
                            "races over"
                        } else {
                            "sixth pieces"
                        });
                        // The game's side is in the middle of an update, or its race is over.
                        g.track(&course.game, 0).unwrap();
                        break;
                    }
                    Err(e) => panic!(
                        "{}: update {u}, {raw:?}: {e}\nbefore: {before:?}",
                        course.name
                    ),
                }
            }
            n.add("moments");
        }
    }
}

fn count_of(n: &Counts, what: &str) -> u64 {
    n.0.get(what).copied().unwrap_or(0)
}

/// The start on an own track: the defined one, whatever lies beside it. The game leads such a race past its ghost menu, whose updates could switch on a
/// second piece (`RaceModeRace::enter`; physics.md 9.4).
fn begin_own(course: &Course, g: &mut tmds_oracle::sim::SimGame<'_>) {
    assert!(course.game.is_own, "{}", course.name);
    let start = course.world.start(Buttons::NONE);
    g.track(&course.game, 0).unwrap();
    same_state(&course.world, &start, g)
        .unwrap_or_else(|e| panic!("{}: the start: {e}", course.name));
}

/// Your own tracks: layouts that are not in the game, as a save holds them. They are made of the game's tables: moved to another place of
/// the grid, with pieces taken out (holes to jump or fall into) and pieces of other tracks put in, with other numbers of laps, as a race or
/// a platform track. tmds-core unpacks and places them (compared with the game in M8); then both sides drive.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn own_tracks_agree() {
    use tmds_core::custom::{CustomTrack, PackedTrack};
    use tmds_core::ghosts::{Ghost, TrackLayout, track_layout};
    use tmds_core::tracks::{CustomSource, PlaceOptions, TrackKind};
    use tmds_sim::ghost::{self, About, Extra, Verdict};
    let mut g = open_game();
    let mut rng = Rng(14);
    let mut n = Counts::default();
    let mut layouts = std::collections::BTreeSet::new();
    let all = courses(|_| true);
    let load = |packed: &custom::Packed, balloon_variant| {
        let packed = PackedTrack::decode(&packed.pack()).ok()?;
        let options = PlaceOptions { balloon_variant };
        CustomTrack::load(
            tracks(),
            vfs(),
            CustomSource::PackedFile,
            &packed,
            None,
            options,
        )
        .ok()
    };
    let packed_of = |c: &Course| {
        let table = &c.track.table;
        custom::Packed {
            laps: table.lap_count,
            environment: table.environment.index() as u8,
            pieces: table
                .pieces
                .iter()
                .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
                .collect(),
            ..custom::Packed::race()
        }
    };
    for c in &all {
        // The same layout as your own track is the same track to a ghost.
        layouts.insert(track_layout(&c.track));
        if let Some(own) = load(&packed_of(c), 0) {
            assert_eq!(
                track_layout(&own.track),
                track_layout(&c.track),
                "{}",
                c.name
            );
            n.add("built-in layouts as own tracks");
            // As the game's editor saves it: in the order of the race (`custom_core_vs_game.rs`, "the editor's order").
            let mut saved = packed_of(c);
            let race = &c.track.placement.pieces;
            let in_file = std::mem::take(&mut saved.pieces);
            saved.pieces = race.iter().map(|p| in_file[p.file_index]).collect();
            if saved.pieces != in_file {
                n.add("in another order after opening and saving");
            }
            let again = load(&saved, 0).unwrap();
            assert_eq!(
                track_layout(&again.track),
                track_layout(&c.track),
                "{}",
                c.name
            );
        }
    }
    assert_eq!(
        layouts.len(),
        123,
        "two built-in tracks have the same layout"
    );
    let mut made = 0;
    while made < 160 {
        let from = &all[rng.below(all.len() as u64) as usize];
        let other = &all[rng.below(all.len() as u64) as usize];
        let mut p = packed_of(from);
        let shift: [i32; 3] = [rng.range(-4, 4), rng.range(0, 2), rng.range(-4, 4)];
        // Holes, but not where the race begins and ends.
        let special = |i: usize| {
            let pl = &from.track.placement;
            let own = |k: &usize| pl.pieces[*k].file_index == i;
            pl.start
                .iter()
                .chain(&pl.finish)
                .chain(&pl.checkpoints)
                .any(own)
        };
        let holes = rng.range(0, 3);
        let mut index = 0;
        p.pieces.retain(|_| {
            index += 1;
            special(index - 1) || rng.range(0, 40) >= holes
        });
        for cell in &mut p.pieces {
            for (k, s) in shift.iter().enumerate() {
                cell[2 + k] = (i32::from(cell[2 + k]) + s).clamp(-1, 60) as u8;
            }
        }
        if other.environment() == from.environment() {
            for q in packed_of(other).pieces {
                // Only plain pieces: another start or checkpoint would make another race.
                let pl = &other.track.placement;
                let special = pl.start.iter().chain(&pl.finish).chain(&pl.checkpoints);
                let is_special = special.into_iter().any(|&k| pl.pieces[k].id == q[0]);
                if rng.chance(12) && !is_special && p.pieces.len() < 120 {
                    p.pieces.push(q);
                }
            }
        }
        p.laps = if rng.chance(3) {
            rng.range(1, 5) as u8
        } else {
            p.laps
        };
        p.platform = rng.chance(3);
        let balloon = u8::from(rng.chance(3));
        let Some(own) = load(&p, balloon) else {
            n.add("layouts that do not fit the grid");
            continue;
        };
        if own.track.start.is_none() || !layouts.insert(track_layout(&own.track)) {
            continue;
        }
        let name = format!("own track {made}, from {} moved by {shift:?}", from.name);
        if tmds_sim::TrackMap::load(vfs(), tracks(), &own.track).is_err() {
            n.add("layouts the simulation refuses");
            continue;
        }
        made += 1;
        let kind = own.track.source.kind;
        let course = Course::of(own.track, name);
        // A ghost that brings its track: driven again on what the file holds, without the save.
        {
            let mut d = Drive::new(course.world.clone(), RunStart::default());
            d.extend(&[Buttons::ACCELERATE; 700]).unwrap();
            d.advance(usize::MAX);
            let about = About {
                with_track: true,
                ..About::default()
            };
            let file = ghost::write_ghost(&d, &about).unwrap();
            let g = Ghost::decode(&file).unwrap();
            let Extra::Good(block) = ghost::read_extra(&file, &g) else {
                panic!("{}: no block", course.name);
            };
            let layout: &TrackLayout = block.track.layout.as_ref().unwrap();
            let packed = layout.to_track(kind == TrackKind::Platform).unwrap();
            let options = PlaceOptions {
                balloon_variant: block.balloon,
            };
            let from_file = CustomTrack::load(
                tracks(),
                vfs(),
                CustomSource::PackedFile,
                &packed,
                None,
                options,
            )
            .unwrap();
            let world =
                tmds_sim::World::load(vfs(), tracks(), car_library(), &from_file.track).unwrap();
            assert_eq!(block.fits(&world), Ok(()), "{}", course.name);
            let mut again = block.drive(world).unwrap();
            again.advance(usize::MAX);
            assert_eq!(
                block.compare(&again, &g, &file),
                Verdict::Same,
                "{}",
                course.name
            );
            n.add("ghosts with their track");
        }
        n.add(if kind == TrackKind::Platform {
            "platform tracks"
        } else {
            "races"
        });
        // Along the medal's line, moved with the track, and wildly.
        let line: Vec<[i32; 3]> = medal_line(from)
            .iter()
            .map(|q| {
                [
                    q[0] + shift[0] * 0x2_0000,
                    q[1] + shift[1] * 0x8000,
                    q[2] + shift[2] * 0x2_0000,
                ]
            })
            .collect();
        for (seed, line) in [(1, line), (2, Vec::new())] {
            let mut driver = Driver::new(1000 * made + seed, line);
            driver.wild_one_in = 30;
            driver.respawn_one_in = 900;
            driver.restart_one_in = 2500;
            begin_own(&course, &mut g);
            race_begun(&course, &mut driver, 3000, &mut g, &mut n);
        }
        moments(vec![course], 12, made, &mut g, &mut n);
    }
    n.print("own tracks:");
    n.at_least(&[
        ("built-in layouts as own tracks", 100),
        ("races", 60),
        ("platform tracks", 30),
        ("updates", 700_000),
        ("checkpoints", 200),
        ("finishes", 40),
        ("laps", 5),
        ("respawns", 100),
    ]);
}

/// 0 laps on a track with laps, as only a file can have them: the editor sets 2 at least. The game drives it, counts its laps, and never lets it end.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_track_with_0_laps_never_ends() {
    use tmds_core::custom::{CustomTrack, PackedTrack};
    use tmds_core::tracks::{CustomSource, PlaceOptions};
    let mut g = open_game();
    let mut n = Counts::default();
    for from in courses(|_| true) {
        let table = &from.track.table;
        if table.lap_count < 2 {
            continue;
        }
        let pieces = table.pieces.iter();
        let packed = custom::Packed {
            laps: 0,
            environment: table.environment.index() as u8,
            pieces: pieces
                .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
                .collect(),
            ..custom::Packed::race()
        };
        let packed = PackedTrack::decode(&packed.pack()).unwrap();
        let (source, options) = (CustomSource::PackedFile, PlaceOptions::default());
        let own = CustomTrack::load(tracks(), vfs(), source, &packed, None, options).unwrap();
        let course = Course::of(own.track, format!("{} with 0 laps", from.name));
        begin_own(&course, &mut g);
        let mut driver = Driver::new(5, medal_line(&from));
        race_begun(&course, &mut driver, 12_000, &mut g, &mut n);
        moments(vec![course], 150, 5, &mut g, &mut n);
        n.add("tracks");
    }
    n.print("0 laps:");
    n.at_least(&[("tracks", 10), ("updates", 200_000), ("laps", 20)]);
    assert_eq!(
        (count_of(&n, "finishes"), count_of(&n, "races over")),
        (0, 0)
    );
}

/// The game's other race states, each on the tracks it is made for and on races: quick races, platform tracks, a puzzle's drive and
/// the track editor's.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_other_rules_agree() {
    use tmds_core::tracks::TrackKind;
    use tmds_oracle::sim::GameRules;
    let mut g = open_game();
    for (k, (rules, own)) in [
        (GameRules::Quick, TrackKind::Race),
        (GameRules::Platform, TrackKind::Platform),
        (GameRules::Puzzle, TrackKind::Puzzle),
        (GameRules::TestDrive, TrackKind::Puzzle),
    ]
    .into_iter()
    .enumerate()
    {
        let all = || -> Vec<Course> {
            courses(|s| s.kind == own || s.kind == TrackKind::Race)
                .into_iter()
                .map(|c| c.with_rules(rules))
                .collect()
        };
        let mut n = Counts::default();
        for (i, course) in all().iter().enumerate() {
            g.track(&course.game, 3).unwrap();
            let start = course.world.start(Buttons::NONE);
            same_car(&start.car, &g.car().unwrap().words)
                .unwrap_or_else(|e| panic!("{}: the start: {e}", course.name));
            let mut driver = Driver::new((i + 1000 * k) as u64, medal_line(course));
            driver.wild_one_in = 30;
            driver.respawn_one_in = 2000;
            driver.restart_one_in = 6000;
            race(course, &mut driver, 2500, &mut g, &mut n);
        }
        moments(all(), 25, 50 + k as u64, &mut g, &mut n);
        n.print(&format!("{rules:?}:"));
        for must in [
            "respawns",
            "restarts",
            "checkpoints",
            "finishes",
            "races over",
        ] {
            assert!(n.0.contains_key(must), "{rules:?}: never reached: {must}");
        }
        assert_eq!(
            n.0.contains_key("laps"),
            rules != GameRules::Puzzle,
            "a puzzle has one lap"
        );
    }
}

/// At random moments of a race, and then after every single update, the state is put into a race the game has just begun, and both
/// drive on: whatever is missing from the state shows.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn saved_states_go_on_exactly() {
    let mut g = open_game();
    let mut n = Counts::default();
    for (i, course) in races().iter().enumerate() {
        let before = [count_of(&n, "updates"), count_of(&n, "restored")];
        let mut driver = Driver::new(5000 + i as u64, medal_line(course));
        driver.respawn_one_in = 400;
        let mut s = course.world.start(Buttons::NONE);
        g.track(&course.game, 0).unwrap();
        for u in 0..3000 {
            if driver.rng.chance(150) {
                let saved = s;
                // Through the numbers a file would hold.
                s = course
                    .world
                    .from_words(&course.world.to_words(&saved))
                    .unwrap_or_else(|e| panic!("{}: {e}", course.name));
                // The game gets them too: what they leave out, it does not read.
                g.track(&course.game, 0).unwrap();
                set_game(&course.world, &s, &mut g);
                n.add("restored");
            }
            let raw = driver.next(&s);
            match step_both(course, &mut s, raw, &mut g, &mut ()) {
                Ok(true) => n.add("updates"),
                Ok(false) => break,
                Err(e) => panic!("{}: update {u}: {e}", course.name),
            }
        }
        let now = [count_of(&n, "updates"), count_of(&n, "restored")];
        assert!(
            now[0] - before[0] >= 1000 && now[1] - before[1] >= 5,
            "{}: {before:?} {now:?}",
            course.name
        );
    }
    for (i, course) in races().iter().enumerate() {
        let mut driver = Driver::new(9000 + i as u64, medal_line(course));
        driver.respawn_one_in = 100;
        driver.restart_one_in = 2000;
        let mut s = course.world.start(Buttons::NONE);
        for _ in 0..driver.rng.below(2500) {
            let held = Buttons::from_pad(driver.next(&s), s.buttons_before);
            if tmds_sim::step(&course.world, &mut s, held, &mut ()).is_err() {
                s = course.world.start(Buttons::NONE);
            }
        }
        for u in 0..250 {
            g.track(&course.game, 0).unwrap();
            set_game(&course.world, &s, &mut g);
            let raw = driver.next(&s);
            match step_both(course, &mut s, raw, &mut g, &mut ()) {
                Ok(true) => n.add("updates, each from a restored state"),
                Ok(false) => break,
                Err(e) => panic!("{}: restored update {u}: {e}", course.name),
            }
        }
    }
    n.print("saved states:");
    n.at_least(&[("updates, each from a restored state", 98 * 250 - 500)]);
}

/// Counts what a race goes through.
struct Events<'a>(&'a mut Counts);

impl Trace for Events<'_> {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        match d {
            Detail::PutBack { to_start: true } => self.0.add("restarts"),
            Detail::PutBack { to_start: false } => self.0.add("respawns"),
            Detail::Checkpoint { .. } => self.0.add("checkpoints"),
            Detail::Lap { .. } => self.0.add("laps"),
            Detail::Finished { .. } => self.0.add("finishes"),
            Detail::Started => self.0.add("race starts"),
            d => Branches(self.0).detail(d),
        }
    }
}

fn race(
    course: &Course,
    driver: &mut Driver,
    updates: u32,
    g: &mut tmds_oracle::sim::SimGame<'_>,
    n: &mut Counts,
) {
    g.track(&course.game, 0).unwrap();
    race_begun(course, driver, updates, g, n);
}

/// [`race`], when the game's side stands at the start already.
fn race_begun(
    course: &Course,
    driver: &mut Driver,
    updates: u32,
    g: &mut tmds_oracle::sim::SimGame<'_>,
    n: &mut Counts,
) {
    let mut state: State = course.world.start(Buttons::NONE);
    let mut recorder = Recorder::default();
    for u in 0..updates {
        let raw = driver.next(&state);
        let before = state;
        let resets = raw.has(Buttons::RESPAWN) || raw.has(Buttons::RESTART);
        if u == 0 && resets && same_state(&course.world, &state, g).is_err() {
            // `a_reset_in_the_first_update_after_the_menu`.
            set_game(&course.world, &state, g);
            n.add("starts without the menu's second piece");
        }
        match step_both(course, &mut state, raw, g, &mut (&mut recorder, Events(n))) {
            Ok(true) => n.add("updates"),
            Ok(false) => {
                n.add(if state.race.over {
                    "races over"
                } else {
                    "sixth pieces"
                });
                break;
            }
            Err(e) => panic!(
                "{}: update {u}, buttons {raw:?}: {e}\nbefore: {:?}",
                course.name, before.car
            ),
        }
        n.add(format!(
            "{} slots in use",
            state.near.slots.iter().filter(|&&p| p != NO_PIECE).count()
        ));
    }
    if course.game.rules == tmds_oracle::sim::GameRules::TestDrive {
        // The editor records nothing.
        assert!(g.recording().is_err());
        return;
    }
    let recording = g.recording().unwrap();
    assert!(
        recording.bytes == recorder.bytes,
        "{}: the ghost's bytes",
        course.name
    );
    n.0.entry("ghost bytes".into())
        .and_modify(|b| *b += recording.bytes.len() as u64)
        .or_insert(recording.bytes.len() as u64);
}

// ---- M15: ghost files (docs/formats/studio-ghost.md) ----

/// Drives on both sides, live, with this driver; then the game's recording against our file: every byte of the records, the finish time and
/// the table. The game keeps the times of earlier attempts in the table, so a drive that is given up after a restart is compared
/// without the entries this attempt did not reach.
fn same_ghost(
    course: &Course,
    driver: &mut Driver,
    updates: u32,
    g: &mut tmds_oracle::sim::SimGame<'_>,
    n: &mut Counts,
) -> Vec<u8> {
    use tmds_core::ghosts::{GAME_BUFFER, GAME_BUFFER_REST, Ghost, RawRecord, StreamEnd};
    use tmds_sim::ghost::{self, About, Extra, Verdict};
    let name = &course.name;
    g.track(&course.game, 0).unwrap();
    let mut d = Drive::new(course.world.clone(), RunStart::default());
    for u in 0..updates {
        let raw = driver.next(d.state());
        let clean = Buttons::from_pad(raw, d.state().buttons_before);
        if d.live(clean, &mut ()).is_err() {
            break;
        }
        assert_eq!(
            g.update(raw.0, 1).unwrap(),
            tmds_oracle::sim::GameEnd::Done,
            "{name}: {u}"
        );
    }
    if d.record_count() == 0 {
        // Given up before the "go".
        n.add("drives without a record");
        return Vec::new();
    }
    let balloon = u8::from(name.contains("(balloon 1)"));
    let file = ghost::write_ghost(&d, &About::default()).unwrap();
    let ours = Ghost::decode(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(ours.end(), &StreamEnd::Declared, "{name}");
    let game = g.recording().unwrap();
    // The records, as far as the game's buffer goes.
    let stream = &file[ours.stream_offset()..ours.stream_offset() + ours.stream_len()];
    let mut end = 0;
    while end < stream.len() && end + GAME_BUFFER_REST < GAME_BUFFER {
        end += RawRecord::parse(&stream[end..]).unwrap().len;
    }
    assert!(game.bytes == stream[..end], "{name}: the records");
    if end < stream.len() {
        n.add("drives longer than the game's buffer");
    }
    assert_eq!(game.finish_time as u32, ours.header().finish_time, "{name}");
    assert_eq!(
        game.checkpoint_times.len(),
        ours.checkpoint_times().len(),
        "{name}"
    );
    let mut stale = 0;
    for (i, (a, b)) in game
        .checkpoint_times
        .iter()
        .zip(ours.checkpoint_times())
        .enumerate()
    {
        if a != b {
            assert!(
                *b == 0 && d.attempts().len() > 1 && ours.header().finish_time == 0,
                "{name}: time {i}: game {a} ours {b}"
            );
            stale += 1;
        }
    }
    if stale > 0 {
        n.add("drives with times of an earlier attempt in the game's table");
    }
    // Driven again from the file alone.
    let Extra::Good(block) = ghost::read_extra(&file, &ours) else {
        panic!("{name}: no block");
    };
    let mut again = block.drive(course.world.clone()).unwrap();
    again.advance(usize::MAX);
    assert_eq!(block.compare(&again, &ours, &file), Verdict::Same, "{name}");
    assert_eq!(
        (block.fits(&course.world), block.balloon),
        (Ok(()), balloon),
        "{name}"
    );
    assert_eq!(again.state(), d.state(), "{name}");
    n.add("ghosts");
    if ours.header().finish_time != 0 {
        n.add("with a finish");
    }
    if block.respawns > 0 {
        n.add("with respawns");
    }
    if d.attempts().len() > 1 {
        n.add("after a restart");
    }
    if ours.checkpoint_times().iter().filter(|t| **t != 0).count()
        > usize::from(course.game.checkpoint_count)
    {
        n.add("with times of several laps");
    }
    *n.0.entry("bytes of records".into()).or_default() += stream.len() as u64;
    file
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn ghost_files_are_the_games_own() {
    // One lock around game code: the race's side ends before the reader's begins.
    let files = ghost_files();
    read_by_the_game(&files);
}

/// The files of many drives, each compared with what the game's own recorder makes of it.
fn ghost_files() -> Vec<(String, Vec<u8>)> {
    let mut g = open_game();
    let mut n = Counts::default();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, course) in courses(|_| true).iter().enumerate() {
        for (seed, updates) in [(1, 9000), (2, 2600)] {
            let mut driver = Driver::new(300 + 7 * i as u64 + seed, medal_line(course));
            driver.wild_one_in = 25;
            if seed == 2 {
                driver.respawn_one_in = 500;
                driver.restart_one_in = 900;
            }
            let file = same_ghost(course, &mut driver, updates, &mut g, &mut n);
            if !file.is_empty() {
                files.push((course.name.clone(), file));
            }
        }
    }
    n.print("ghost files:");
    for must in [
        "with a finish",
        "with respawns",
        "after a restart",
        "with times of several laps",
        "drives longer than the game's buffer",
    ] {
        assert!(n.0.contains_key(must), "never: {must}");
    }
    files
}

/// The game's own `loadFile` and `readFrame` on our files: header, table, every record's state, and that it stops before our block.
fn read_by_the_game(files: &[(String, Vec<u8>)]) {
    use tmds_core::ghosts::Ghost;
    use tmds_oracle::ghosts::{GameTrack, GhostGame};
    let mut game = GhostGame::open().unwrap();
    let mut records = 0;
    for (name, file) in files {
        let ours = Ghost::decode(file).unwrap();
        let f = game
            .load(file)
            .unwrap()
            .unwrap_or_else(|| panic!("{name}: not loaded"));
        let h = ours.header();
        assert_eq!(
            (f.finish_time, f.data_size, f.lap_count, f.checkpoint_count),
            (
                h.finish_time,
                h.declared_size,
                h.lap_count,
                h.checkpoint_count
            ),
            "{name}"
        );
        assert_eq!(f.checkpoint_times, ours.checkpoint_times(), "{name}");
        let at = ours.stream_offset();
        assert!(
            f.data == file[at..at + ours.stream_len()],
            "{name}: the game has our block"
        );
        let track = GameTrack {
            environment: 0,
            laps: 1,
            checkpoints: 0,
            pieces: vec![[1, 0]],
            start_piece: 0,
            triggers: Vec::new(),
        };
        game.track(&track).unwrap();
        game.restart(tmds_core::tracks::Mtx43::IDENTITY.m).unwrap();
        for (i, r) in ours.records().iter().enumerate() {
            let s = game
                .step()
                .unwrap_or_else(|e| panic!("{name}, record {i}: {e}"));
            assert_eq!(r.matrix().m, s.pose.matrix, "{name}, record {i}");
            assert_eq!(r.state().packed.m, s.packed, "{name}, record {i}");
            records += 1;
        }
        assert!(game.step().is_err(), "{name}: one record more");
    }
    eprintln!("read by the game: {} files, {records} records", files.len());
}

/// A test drive from any place, as the track editor has it: on every track from cells with a block, above and beside it, in all four directions, driven with random buttons
/// and put back again and again. Every number of the car, the near pieces and the race after every update.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn from_any_place_agrees() {
    use tmds_oracle::sim::GameEnd;
    let mut g = open_game();
    let mut n = Counts::default();
    let mut rng = Rng(0x5EED_F00D);
    let names: Vec<_> = tmds_core::tracks::TrackSource::with_track_table();
    for (k, source) in names.iter().enumerate() {
        for i in 0..8u64 {
            let course = Course::new(source, 0);
            let pieces = &course.track.placement.pieces;
            let p = &pieces[rng.below(pieces.len() as u64) as usize];
            let near = |v: u8, by: i32| (i32::from(v) + by).clamp(0, 19) as u8;
            let [x, y, z] = p.grid_pos;
            let cell = match i {
                // Where somebody would point.
                0..=3 => [x, y, z],
                // Above it, and beside it, where perhaps nothing is.
                4 | 5 => [x, near(y, rng.range(1, 6)), z],
                6 => [near(x, rng.range(-2, 2)), y, near(z, rng.range(-2, 2))],
                _ => std::array::from_fn(|_| rng.below(20) as u8),
            };
            let turn = rng.below(4) as u8;
            let course = course.beginning_at(cell, turn);
            let name = format!("{} from {cell:?}, {turn}", course.name);
            let game = g.track(&course.game, 0).unwrap();
            let mut s = course.world.start(Buttons::NONE);
            if game == GameEnd::SixthPiece {
                n.add("sixth pieces at the start");
                continue;
            }
            same_test_state(&course, &s, &mut g)
                .unwrap_or_else(|e| panic!("{name}: the start: {e}"));
            n.add("starts");
            assert!(s.race.started && !s.race.waiting_for_start);
            if s.car.body.position[1] > 0x4000 {
                n.add("starts above the ground");
            }
            let mut driver = Driver::new((k * 8) as u64 + i, Vec::new());
            (driver.respawn_one_in, driver.restart_one_in) = (250, 400);
            for u in 0..700 {
                let raw = driver.next(&s);
                let clean = Buttons::from_pad(raw, s.buttons_before);
                let ours = tmds_sim::step(&course.world, &mut s, clean, &mut ());
                let theirs = g.update(raw.0, 1).unwrap();
                let events = match (ours, theirs) {
                    (Ok(e), GameEnd::Done) => e,
                    (Err(tmds_sim::Stop::SixthNearPiece { .. }), GameEnd::SixthPiece) => {
                        n.add("sixth pieces");
                        break;
                    }
                    other => panic!("{name}: update {u}: the ends differ: {other:?}"),
                };
                same_test_state(&course, &s, &mut g)
                    .unwrap_or_else(|e| panic!("{name}: update {u}, buttons {raw:?}: {e}"));
                n.add("updates");
                if events.put_back.is_some() {
                    n.add("put back");
                }
                let through = s.race.triggers(&course.world.track);
                if events.put_back.is_none() && through.iter().any(|t| t.inside) {
                    n.add("through a checkpoint or finish");
                }
                assert!(
                    (
                        events.checkpoints,
                        events.laps_ended,
                        events.finish,
                        events.started
                    ) == (0, 0, None, false),
                    "{name}: nothing counts"
                );
            }
        }
    }
    n.print("from any place:");
    n.at_least(&[
        ("starts", 900),
        ("starts above the ground", 200),
        ("updates", 500_000),
        ("put back", 2_000),
        ("through a checkpoint or finish", 100),
    ]);
}

/// [`same_state`] without the respawn piece: there is none, and nobody reads it.
fn same_test_state(
    course: &Course,
    s: &State,
    g: &mut tmds_oracle::sim::SimGame<'_>,
) -> Result<(), String> {
    // `raceTrackIndexOf` says 0 for no piece.
    let mut s = *s;
    s.race.respawn_piece = 0;
    same_state(&course.world, &s, g)
}
