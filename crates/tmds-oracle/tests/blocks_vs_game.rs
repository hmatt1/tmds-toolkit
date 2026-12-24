//! The blocks that no track of the game has. Whoever builds a track can use them, so they are driven here on made-up tracks, on both sides, as
//! `sim_vs_game.rs` drives the game's own: `docs/studio/more-tracks.md` 3.
//!
//! Ignored by default; fails (never passes) without `TMDS_ROM`, and the comparison without a build with `TMDS_DECOMP_DIR`.

mod common;
#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;
#[path = "common/sim.rs"]
mod sim;

use std::collections::{BTreeMap, BTreeSet};

use sim::*;
use tmds_core::custom::{CustomTrack, PackedTrack};
use tmds_core::pieces::{Environment, PieceList, Role};
use tmds_core::tracks::{CustomSource, PlaceOptions, PlacedPiece, Track, TrackSource};
use tmds_oracle::sim::SimGame;
use tmds_sim::{Buttons, NO_PIECE, State};

/// A block as a car meets it: its model on the ground or the raised one. Each has a collision shape of its own.
type Form = (Environment, u8, String);

fn form(env: Environment, p: &PlacedPiece) -> Form {
    (env, p.id, p.model.to_ascii_lowercase())
}

/// All forms of blocks in the game's 123 tracks, with how many tracks have each.
fn met() -> BTreeMap<Form, usize> {
    let mut out = BTreeMap::new();
    for s in TrackSource::with_track_table() {
        let t = tracks().load(vfs(), &s, PlaceOptions::default()).unwrap();
        let env = t.placement.environment;
        let here: BTreeSet<Form> = t.placement.pieces.iter().map(|p| form(env, p)).collect();
        for f in here {
            *out.entry(f).or_insert(0) += 1;
        }
    }
    out
}

/// Every form of every block that can be built with, each with a height at which it is that.
fn all_forms() -> Vec<(Form, u8)> {
    let mut out: Vec<(Form, u8)> = Vec::new();
    for env in Environment::ALL {
        for p in tracks().catalog.env(env).pieces.values() {
            if p.list != PieceList::TopFolder {
                continue;
            }
            for y in [0, 4] {
                let t = own(env, vec![[p.id, 0, 8, y, 8]], 1, false).unwrap();
                let f = form(env, &t.placement.pieces[0]);
                if !out.iter().any(|(o, _)| *o == f) {
                    out.push((f, y));
                }
            }
        }
    }
    out
}

/// Those that no track of the game has.
fn unmet() -> Vec<(Form, u8)> {
    let met = met();
    let mut all = all_forms();
    all.retain(|(f, _)| !met.contains_key(f));
    all
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn which_blocks_no_track_has() {
    let (all, unmet) = (all_forms(), unmet());
    let mut counts = Vec::new();
    for env in Environment::ALL {
        let of = |v: &[(Form, u8)]| -> Vec<Form> {
            v.iter()
                .map(|f| f.0.clone())
                .filter(|f| f.0 == env)
                .collect()
        };
        let ids = |v: &[Form]| v.iter().map(|f| f.1).collect::<BTreeSet<u8>>();
        let (all, never) = (of(&all), of(&unmet));
        // Blocks of which no form at all is anywhere.
        let whole = ids(&all).into_iter().filter(|id| {
            let forms = |v: &[Form]| v.iter().filter(|f| f.1 == *id).count();
            forms(&all) == forms(&never)
        });
        let whole: Vec<u8> = whole.collect();
        eprintln!(
            "{}: {} blocks, {} forms; in no track: {} forms, {} whole blocks",
            env.name(),
            ids(&all).len(),
            all.len(),
            never.len(),
            whole.len()
        );
        for f in &never {
            let mark = if whole.contains(&f.1) { "*" } else { " " };
            eprintln!(
                "  {mark} {:#04x} {} {:?}",
                f.1,
                f.2,
                tracks().catalog.env(env).roles_of(f.1)
            );
        }
        counts.push([ids(&all).len(), all.len(), never.len(), whole.len()]);
    }
    // `docs/studio/more-tracks.md` 4 has these numbers.
    assert_eq!(
        counts,
        [[124, 186, 25, 7], [104, 173, 39, 13], [86, 110, 7, 4]]
    );
}

/// A made-up track, as a save holds it.
fn own(env: Environment, pieces: Vec<[u8; 5]>, laps: u8, platform: bool) -> Result<Track, String> {
    let packed = custom::Packed {
        laps,
        environment: env.index() as u8,
        pieces,
        platform,
        ..custom::Packed::race()
    };
    let packed = PackedTrack::decode(&packed.pack()).map_err(|e| e.to_string())?;
    let options = PlaceOptions::default();
    let own = CustomTrack::load(
        tracks(),
        vfs(),
        CustomSource::PackedFile,
        &packed,
        None,
        options,
    );
    own.map(|t| t.track).map_err(|e| e.to_string())
}

fn with_role(env: Environment, role: Role) -> Vec<u8> {
    let catalog = tracks().catalog.env(env);
    let ids = catalog
        .pieces
        .values()
        .filter(|p| p.list == PieceList::TopFolder);
    ids.map(|p| p.id)
        .filter(|id| catalog.roles_of(*id).contains(&role))
        .collect()
}

/// What an update came to, for the counts.
fn seen(n: &mut Counts, before: &State, s: &State) {
    n.add("updates");
    for w in s.car.wheels.iter().filter(|w| w.touches) {
        n.add(format!("wheels on surface {}", w.surface));
    }
    let (was, is) = (&before.race, &s.race);
    if is.respawn_count > was.respawn_count {
        n.add("respawns");
    }
    if is.checkpoints_passed > was.checkpoints_passed {
        n.add("checkpoints");
    }
    if is.finish_noted && !was.finish_noted {
        n.add("finishes");
    }
}

/// Short drives beside one piece, from made-up moments, compared in every update.
fn beside(
    course: &Course,
    piece: u8,
    count: usize,
    g: &mut SimGame<'_>,
    rng: &mut Rng,
    n: &mut Counts,
) {
    let map = &course.world.track;
    let start = course.world.start(Buttons::NONE);
    for _ in 0..count {
        let mut s = start;
        s.near = near_of(map, &[piece], if rng.chance(2) { piece } else { NO_PIECE });
        s.car = random_car(course, piece, rng);
        s.race.shown = s.car.body;
        (
            s.race.waiting_for_start,
            s.race.counting_down,
            s.race.started,
        ) = (false, false, true);
        s.race.clock = rng.range(0, 0x40000);
        let p = &map.pieces[usize::from(piece)];
        if p.respawn.is_some() && piece != map.start && rng.chance(2) {
            // X puts the car back to it.
            s.race.last_checkpoint_piece = piece;
            s.race.respawn_piece = if p.is_ring { map.start } else { piece };
            s.race.checkpoints_passed = 1;
        }
        s.buttons_before = Buttons::from_pad(random_buttons(rng), Buttons::NONE);
        set_game(&course.world, &s, g);
        same_state(&course.world, &s, g)
            .unwrap_or_else(|e| panic!("{}: the state: {e}", course.name));
        let mut driver = Driver::new(rng.next(), Vec::new());
        driver.respawn_one_in = 60;
        for u in 0..130 {
            let raw = driver.next(&s);
            let before = s;
            match step_both(course, &mut s, raw, g, &mut ()) {
                Ok(true) => seen(n, &before, &s),
                Ok(false) => {
                    n.add("ends");
                    g.track(&course.game, 0).unwrap();
                    break;
                }
                Err(e) => panic!("{}, piece {piece}, update {u}: {e}", course.name),
            }
        }
        n.add("moments");
    }
}

/// Each of them, turned each way, alone on the grass and on a grid with others, with a car thrown at it from everywhere.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn blocks_that_no_track_has_agree() {
    let mut g = open_game();
    let mut rng = Rng(0x0B10_C5AB);
    let mut n = Counts::default();
    let mut driven: BTreeMap<Form, usize> = BTreeMap::new();
    let all = unmet();
    for env in Environment::ALL {
        let start = with_role(env, Role::Start)[0];
        let finish = with_role(env, Role::Finish)[0];
        let of_env = all.iter().filter(|(f, _)| f.0 == env);
        let mut left: Vec<[u8; 3]> = of_env
            .flat_map(|(f, y)| (0..4).map(|turn| [f.1, turn, *y]))
            .collect();
        while !left.is_empty() {
            // Far enough from each other for the largest footprint.
            let mut pieces = vec![[start, 0, 1, 0, 1], [finish, 0, 1, 0, 17]];
            let places = (0..9).map(|k| [6 + 5 * (k % 3), 3 + 5 * (k / 3)]);
            let next: Vec<[u8; 3]> = left.split_off(left.len().saturating_sub(9));
            for ([x, z], [id, turn, y]) in places.zip(&next) {
                pieces.push([*id, *turn, x, *y, z]);
            }
            let name = format!("{} with {next:x?}", env.name());
            let track = own(env, pieces, 1, false).unwrap_or_else(|e| panic!("{name}: {e}"));
            let course = Course::of(track, name);
            g.track(&course.game, 0).unwrap();
            for (i, p) in course.track.placement.pieces.iter().enumerate() {
                let f = form(env, p);
                if all.iter().any(|a| a.0 == f) {
                    beside(&course, i as u8, 60, &mut g, &mut rng, &mut n);
                    *driven.entry(f).or_insert(0) += 1;
                }
            }
            n.add("tracks");
        }
    }
    for (f, _) in &all {
        assert_eq!(driven.get(f), Some(&4), "{f:?}: turned each way");
    }
    eprintln!("{} forms of blocks", all.len());
    n.print("blocks that no track has:");
    n.at_least(&[
        ("moments", 10_000),
        ("updates", 1_000_000),
        ("respawns", 50),
    ]);
}

/// Tracks as nobody would build them: any blocks anywhere, in each other, without a finish or a checkpoint, with several starts.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn odd_tracks_agree() {
    let mut g = open_game();
    let mut rng = Rng(0x0DD_7AC5);
    let mut n = Counts::default();
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut made = 0;
    while made < 240 {
        let env = Environment::ALL[made % 3];
        let ids: Vec<u8> = tracks()
            .catalog
            .env(env)
            .pieces
            .values()
            .filter(|p| p.list == PieceList::TopFolder)
            .map(|p| p.id)
            .collect();
        let [starts, finishes, checkpoints] =
            [Role::Start, Role::Finish, Role::Checkpoint].map(|r| with_role(env, r));
        let count = rng.pick(&[1, 3, 10, 40, 80, 110]);
        let cell = |id: u8, rng: &mut Rng| {
            [
                id,
                rng.range(0, 3) as u8,
                rng.range(0, 17) as u8,
                rng.pick(&[0, 0, 0, 1, 2, 3, 6, 12]),
                rng.range(0, 17) as u8,
            ]
        };
        let mut pieces = vec![cell(rng.pick(&starts), &mut rng)];
        for _ in 0..count {
            let id = match rng.below(12) {
                0 => rng.pick(&finishes),
                1 => rng.pick(&checkpoints),
                2 if rng.chance(4) => rng.pick(&starts),
                _ => rng.pick(&ids),
            };
            pieces.push(cell(id, &mut rng));
        }
        let laps = rng.pick(&[1, 1, 2, 3, 9]);
        // Whatever sticks out of the grid is taken out again, as the editor would not have allowed it.
        let track = loop {
            match own(env, pieces.clone(), laps, rng.chance(3)) {
                Ok(t) => break Some(t),
                Err(_) if pieces.len() > 2 => {
                    let single = |p: &[u8; 5]| own(env, vec![*p], 1, false).is_ok();
                    let before = pieces.len();
                    pieces.retain(single);
                    if pieces.len() == before {
                        pieces.pop();
                    }
                }
                Err(_) => break None,
            }
        };
        let Some(track) = track else { continue };
        if let Err(e) = tmds_sim::TrackMap::load(vfs(), tracks(), &track) {
            let why: String = e
                .to_string()
                .chars()
                .map(|c| if c.is_ascii_digit() { '#' } else { c })
                .collect();
            *refused.entry(why).or_insert(0) += 1;
            continue;
        }
        made += 1;
        let p = &track.placement;
        for (what, is) in [
            ("without a finish", p.finish.is_empty()),
            ("without a checkpoint", p.checkpoint_count == 0),
            ("with blocks in each other", !p.overlaps.is_empty()),
            ("with laps", track.table.lap_count > 1),
        ] {
            if is {
                n.add(format!("tracks {what}"));
            }
        }
        let course = Course::of(track, format!("odd track {made}"));
        g.track(&course.game, 0).unwrap();
        let mut s = course.world.start(Buttons::NONE);
        // What was switched on beside the start while the race was loaded can stay on, and then the car stands a little differently
        // (physics.md 9.4). Ours is the start without that, which the game has after Y where a slot still holds the block.
        if let Err(e) = same_state(&course.world, &s, &mut g) {
            n.add("starts with a block left on");
            if same_car(&s.car, &g.car().unwrap().words).is_err() {
                n.add("starts where the car stands differently");
            }
            let p = &course.track.placement;
            let start = p.start.unwrap();
            if p.overlaps.is_empty() {
                n.add("starts with a block left on, no block in another");
            }
            let is_near = |q: &PlacedPiece| {
                let d = |k: usize| {
                    (i32::from(q.grid_pos[k]) - i32::from(p.pieces[start].grid_pos[k])).abs()
                };
                d(0) <= 2 && d(1) <= 2 && d(2) <= 2
            };
            let near = p.pieces.iter().filter(|q| is_near(q)).count() - 1;
            let mut again = s;
            let raw = Buttons::RESTART;
            tmds_sim::step(&course.world, &mut again, raw, &mut ()).unwrap();
            g.update(raw.0, 1).unwrap();
            let is_same = same_car(&again.car, &g.car().unwrap().words).is_ok();
            n.add(format!("the same after Y: {is_same}"));
            eprintln!(
                "{} ({:?}): {e}; {near} blocks near the start; the same after Y: {is_same}",
                course.name, course.game.rules
            );
            g.track(&course.game, 0).unwrap();
            set_game(&course.world, &s, &mut g);
        }
        let mut driver = Driver::new(made as u64, Vec::new());
        driver.wild_one_in = 20;
        driver.respawn_one_in = 400;
        driver.restart_one_in = 1500;
        for u in 0..2500 {
            let raw = driver.next(&s);
            let before = s;
            match step_both(&course, &mut s, raw, &mut g, &mut ()) {
                Ok(true) => seen(&mut n, &before, &s),
                Ok(false) => {
                    n.add(if s.race.over {
                        "races over"
                    } else {
                        "sixth pieces"
                    });
                    break;
                }
                Err(e) => panic!("{}, update {u}: {e}", course.name),
            }
        }
        g.track(&course.game, 0).unwrap();
        for _ in 0..12 {
            let piece = rng.below(course.world.track.pieces.len() as u64) as u8;
            beside(&course, piece, 2, &mut g, &mut rng, &mut n);
        }
    }
    eprintln!("refused: {refused:#?}");
    n.print("odd tracks:");
    n.at_least(&[
        ("updates", 1_200_000),
        ("checkpoints", 400),
        ("finishes", 25),
        ("respawns", 900),
        ("tracks without a finish", 60),
        ("tracks without a checkpoint", 50),
        ("tracks with blocks in each other", 100),
        ("tracks with laps", 120),
    ]);
    // Rare, and only where blocks are in each other: a race behind the ghost menu, never a platform track.
    let of = |what: &str| n.0.get(what).copied().unwrap_or(0);
    assert!(of("starts with a block left on") <= 20);
    assert_eq!(of("starts with a block left on, no block in another"), 0);
    assert!(of("the same after Y: false") <= 2);
    assert!(refused.is_empty());
}
