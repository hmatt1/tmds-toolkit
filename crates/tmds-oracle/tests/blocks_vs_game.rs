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
use tmds_sim::{Buttons, Detail, Hit, NO_PIECE, RayKind, State, Target, Trace, TrackMap};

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

/// The hits that count for the car, by the piece whose own shape was hit, not its pillars: wheels, and corners of the body.
struct Touched<'a> {
    map: &'a TrackMap,
    piece: u8,
    wheels: usize,
    corners: usize,
}

impl Trace for Touched<'_> {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        let own = self.map.pieces[usize::from(self.piece)].bodies.start;
        let is_own = |hit: &Hit| matches!(hit.target, Target::Mesh { body, .. } if body == own);
        match d {
            Detail::Corner(c) if is_own(&c.hit) => self.corners += 1,
            Detail::Hit {
                ray,
                hit,
                used: true,
            } if is_own(hit) && matches!(ray.kind, RayKind::Wheel(_)) => self.wheels += 1,
            _ => {}
        }
    }
}

/// The race is over, or the car is near a sixth piece, for which the game has no room.
fn how_it_ended(s: &State) -> &'static str {
    if s.race.over {
        "races over"
    } else {
        "sixth pieces"
    }
}

/// Short drives beside one piece, from made-up moments, compared in every update. How often the car has touched it.
fn beside(
    course: &Course,
    piece: u8,
    count: usize,
    g: &mut SimGame<'_>,
    rng: &mut Rng,
    n: &mut Counts,
) -> [usize; 2] {
    let map = &course.world.track;
    let mut touched = Touched {
        map,
        piece,
        wheels: 0,
        corners: 0,
    };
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
            match step_both(course, &mut s, raw, g, &mut touched) {
                Ok(true) => seen(n, &before, &s),
                Ok(false) => {
                    n.add(how_it_ended(&s));
                    g.track(&course.game, 0).unwrap();
                    break;
                }
                Err(e) => panic!("{}, piece {piece}, update {u}: {e}", course.name),
            }
        }
        n.add("moments");
    }
    [touched.wheels, touched.corners]
}

/// Each of these, turned each way, on the grass with others beside it, with a car thrown at it from everywhere, `moments` times. Both sides are the same in
/// every update, and each has been touched each way by a wheel and by a corner of the body: what nobody touches proves nothing.
fn all_touched(all: &[(Form, u8)], moments: usize) -> Counts {
    let mut g = open_game();
    let mut rng = Rng(0x0B10_C5AB);
    let mut n = Counts::default();
    let mut touched: BTreeMap<(Form, u8), [usize; 2]> = BTreeMap::new();
    let wanted: BTreeSet<&Form> = all.iter().map(|a| &a.0).collect();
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
                let is_ours = p.grid_pos[0] > 3;
                if is_ours && wanted.contains(&f) {
                    let hits = touched.entry((f, p.rotation)).or_default();
                    // Some are hard to hit: until it has happened.
                    for round in 0..40 {
                        if round > 0 && !hits.contains(&0) {
                            break;
                        }
                        let [wheels, corners] =
                            beside(&course, i as u8, moments, &mut g, &mut rng, &mut n);
                        *hits = [hits[0] + wheels, hits[1] + corners];
                    }
                }
            }
            n.add("tracks");
        }
    }
    let mut untouched = Vec::new();
    for (f, _) in all {
        for turn in 0..4 {
            let hits = touched.get(&(f.clone(), turn)).copied();
            if hits.is_none_or(|h| h.contains(&0)) {
                untouched.push(format!("{f:?} turned {turn}: {hits:?}"));
            }
        }
    }
    let least = |k: usize| touched.values().map(|t| t[k]).min();
    eprintln!(
        "{} shapes, {} with their turns; each touched by wheels at least {:?} times, by corners {:?}",
        all.len(),
        touched.len(),
        least(0),
        least(1)
    );
    assert!(untouched.is_empty(), "{untouched:#?}");
    n
}

/// Those that no track of the game has, thoroughly.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn blocks_that_no_track_has_agree() {
    let n = all_touched(&unmet(), 60);
    n.print("blocks that no track has:");
    n.at_least(&[
        ("moments", 10_000),
        ("updates", 1_000_000),
        ("respawns", 50),
    ]);
}

/// Every block that can be built with, on the ground and raised.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn every_block_agrees() {
    let all: Vec<(Form, u8)> = all_forms();
    assert_eq!(all.len(), 469);
    let n = all_touched(&all, 12);
    n.print("every block:");
    n.at_least(&[("moments", 22_000), ("updates", 2_000_000)]);
}

/// Tracks as nobody would build them: any blocks anywhere, in each other, without a finish or a checkpoint, with several starts.
/// `with_laps`: the first block is a multilap start, where the rules have most to decide: a finish of its own beside it, a second such start, no checkpoint, 0 laps;
/// and the car is thrown through the lines.
fn odd_tracks(seed: u64, count: usize, with_laps: bool) -> Counts {
    let mut g = open_game();
    let mut rng = Rng(seed);
    let mut n = Counts::default();
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut made = 0;
    while made < count {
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
        let multilap = with_role(env, Role::Multilap);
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
        let mut pieces = Vec::new();
        let mut has_checkpoints = true;
        if with_laps {
            pieces.push(cell(rng.pick(&multilap), &mut rng));
            has_checkpoints = !rng.chance(3);
            if rng.chance(2) {
                pieces.push(cell(rng.pick(&finishes), &mut rng));
            }
            if rng.chance(3) {
                pieces.push(cell(rng.pick(&multilap), &mut rng));
            }
        } else {
            pieces.push(cell(rng.pick(&starts), &mut rng));
        }
        for _ in 0..count {
            let id = match rng.below(12) {
                0 => rng.pick(&finishes),
                1 => rng.pick(&checkpoints),
                2 if rng.chance(4) => rng.pick(&starts),
                _ => rng.pick(&ids),
            };
            if has_checkpoints || !checkpoints.contains(&id) {
                pieces.push(cell(id, &mut rng));
            }
        }
        let laps = rng.pick(if with_laps {
            &[0, 1, 2, 3, 9]
        } else {
            &[1, 1, 2, 3, 9]
        });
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
            ("without a checkpoint", p.checkpoints.is_empty()),
            ("with blocks in each other", !p.overlaps.is_empty()),
            ("with laps", track.table.lap_count > 1),
            ("with 0 laps", track.table.lap_count == 0),
            ("with a finish beside the multilap start", {
                let is_multilap = |i: &usize| p.pieces[*i].has_role(Role::Multilap);
                p.start.as_ref().is_some_and(is_multilap) && !p.finish.iter().all(is_multilap)
            }),
        ] {
            if is {
                n.add(format!("tracks {what}"));
            }
        }
        let course = Course::of(track, format!("odd track {made}"));
        g.track(&course.game, 0).unwrap();
        let mut s = course.world.start(Buttons::NONE);
        // Whatever lies beside it, in it or over it.
        same_state(&course.world, &s, &mut g)
            .unwrap_or_else(|e| panic!("{}: the start: {e}", course.name));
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
                    n.add(how_it_ended(&s));
                    break;
                }
                Err(e) => panic!("{}, update {u}: {e}", course.name),
            }
        }
        g.track(&course.game, 0).unwrap();
        if with_laps {
            through_the_lines(&course, 40, &mut g, &mut rng, &mut n);
        }
        for _ in 0..12 {
            let piece = rng.below(course.world.track.pieces.len() as u64) as u8;
            beside(&course, piece, 2, &mut g, &mut rng, &mut n);
        }
    }
    eprintln!("refused: {refused:#?}");
    n.print("odd tracks:");
    assert!(refused.is_empty());
    n
}

/// With all checkpoints passed or none, just before a checkpoint, a start or a finish and through it, forwards or backwards.
fn through_the_lines(
    course: &Course,
    count: usize,
    g: &mut SimGame<'_>,
    rng: &mut Rng,
    n: &mut Counts,
) {
    use tmds_sim::math::{add, cross, scale, unit};
    let map = &course.world.track;
    let start = course.world.start(Buttons::NONE);
    for _ in 0..count {
        let line = rng.pick(&map.triggers);
        let mut s = start;
        let way = scale(line.normal, rng.pick(&[0x1000, -0x1000]));
        s.car.body = tmds_sim::Frame {
            left: unit(cross([0, 0x1000, 0], way)),
            up: [0, 0x1000, 0],
            forward: way,
            position: add(line.centre, scale(way, rng.range(-0x8000, -0x800))),
        };
        s.car.velocity = scale(way, rng.range(0x4000, 0x30000));
        s.near = near_of(map, &[line.piece], NO_PIECE);
        s.race.shown = s.car.body;
        (
            s.race.waiting_for_start,
            s.race.counting_down,
            s.race.started,
        ) = (false, false, true);
        s.race.clock = rng.range(0, 0x40000);
        s.race.skip_first_crossing = rng.chance(5);
        let all = !rng.chance(4);
        let at = s.race.shown.position;
        for (line, is) in map.triggers.iter().zip(s.race.triggers_mut(map)) {
            is.side = line.side(at);
            is.armed &= !all;
        }
        set_game(&course.world, &s, g);
        same_state(&course.world, &s, g)
            .unwrap_or_else(|e| panic!("{}: the state: {e}", course.name));
        for u in 0..60 {
            let before = s;
            match step_both(course, &mut s, Buttons::ACCELERATE, g, &mut ()) {
                Ok(true) => {
                    seen(n, &before, &s);
                    let ended = before.race.laps_left != s.race.laps_left;
                    if ended && !map.pieces[usize::from(line.piece)].bodies.is_empty() {
                        let id = map.pieces[usize::from(line.piece)].id;
                        let roles = tracks().catalog.env(map.environment).roles_of(id);
                        let which = if roles.contains(&Role::Multilap) {
                            "laps ended at a start"
                        } else {
                            "laps ended at a finish"
                        };
                        n.add(which);
                    }
                }
                Ok(false) => {
                    n.add(how_it_ended(&s));
                    g.track(&course.game, 0).unwrap();
                    break;
                }
                Err(e) => panic!("{}, a line, update {u}: {e}", course.name),
            }
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn odd_tracks_with_laps_agree() {
    let n = odd_tracks(0x1AB5, 150, true);
    n.at_least(&[
        ("tracks with 0 laps", 15),
        ("tracks without a checkpoint", 30),
        ("tracks with a finish beside the multilap start", 60),
        ("laps ended at a start", 300),
        ("laps ended at a finish", 100),
        ("updates", 500_000),
    ]);
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn odd_tracks_agree() {
    let n = odd_tracks(0x0DD_7AC5, 240, false);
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
    // Every one of them went on to its end.
    n.none_of(&["sixth pieces"]);
}

/// The 24 blocks that no track of the game has in any form, on three tracks of ours, one for each environment: from a start high up onto one of them after the
/// other, with Y in between. `drives/own-*.txt` have the blocks and the buttons. The two sides are the same all the way, and the car touches every one of them.
/// The same tracks lie in a made-up save for the emulator (`docs/studio/more-tracks.md` 4).
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn blocks_in_no_track_are_driven_over_in_one_go() {
    let mut g = open_game();
    let met = met();
    let mut updates = 0;
    let mut touched_ids = 0;
    for env in Environment::ALL {
        let name = env.name().to_ascii_lowercase();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/drives");
        let text = std::fs::read_to_string(folder.join(format!("own-{name}.txt"))).unwrap();
        let (head, buttons) = text.split_once("# begins at update 0\n").unwrap();
        let number = |w: &str| match w.strip_prefix("0x") {
            Some(hex) => u8::from_str_radix(hex, 16).unwrap(),
            None => w.parse().unwrap(),
        };
        let blocks = head.lines().skip(1).map(|l| {
            let all: Vec<u8> = l.split(' ').skip(1).map(number).collect();
            <[u8; 5]>::try_from(all).unwrap()
        });
        let course = Course::of(own(env, blocks.collect(), 1, false).unwrap(), name);
        let map = &course.world.track;
        // Each block of which no form at all is in the game stands here in every form it has.
        let mut wanted: BTreeSet<Form> = all_forms().into_iter().map(|f| f.0).collect();
        let is_met = |id: u8| met.keys().any(|f| (f.0, f.1) == (env, id));
        wanted.retain(|f| f.0 == env && !is_met(f.1));
        let pieces = &course.track.placement.pieces;
        let here: BTreeSet<Form> = pieces.iter().map(|p| form(env, p)).collect();
        assert!(wanted.is_subset(&here), "{}", course.name);

        let mut all: Vec<Touched<'_>> = (0..map.pieces.len() as u8)
            .map(|piece| Touched {
                map,
                piece,
                wheels: 0,
                corners: 0,
            })
            .collect();
        g.track(&course.game, 0).unwrap();
        let mut s = course.world.start(Buttons::NONE);
        same_state(&course.world, &s, &mut g).unwrap();
        for part in buttons.split_whitespace() {
            let (names, count) = part.split_once(':').unwrap();
            let held = names.split('+').map(|n| match n {
                "a" => Buttons::ACCELERATE,
                "b" => Buttons::BRAKE,
                "left" => Buttons::LEFT,
                "right" => Buttons::RIGHT,
                "y" => Buttons::RESTART,
                "-" => Buttons::NONE,
                _ => panic!("{part}"),
            });
            let held = held.fold(Buttons::NONE, |a, b| a | b);
            for _ in 0..count.parse().unwrap() {
                let mut seen = All(&mut all);
                let went_on = step_both(&course, &mut s, held, &mut g, &mut seen);
                assert_eq!(went_on, Ok(true), "{}, update {updates}", course.name);
                updates += 1;
                // Through a ring one drives without touching it.
                let mut now = s;
                for (line, is) in map.triggers.iter().zip(now.race.triggers_mut(map)) {
                    let piece = usize::from(line.piece);
                    all[piece].corners += usize::from(map.pieces[piece].is_ring && !is.armed);
                }
            }
        }
        for (t, p) in all.iter().zip(pieces) {
            let is_wanted = wanted.contains(&form(env, p));
            assert!(
                !is_wanted || t.wheels + t.corners > 0,
                "{}: {:#04x} is not touched",
                course.name,
                p.id
            );
        }
        touched_ids += wanted.iter().map(|f| f.1).collect::<BTreeSet<u8>>().len();
    }
    eprintln!("{touched_ids} blocks, {updates} updates");
    assert_eq!(touched_ids, 24);
}

/// Several pieces at once.
struct All<'a, 'b>(&'b mut Vec<Touched<'a>>);

impl Trace for All<'_, '_> {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        self.0.iter_mut().for_each(|t| t.detail(d));
    }
}
