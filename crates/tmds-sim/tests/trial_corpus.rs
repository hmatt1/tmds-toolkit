//! The trial car on the game's blocks, lifted and as they are (`docs/studio/block-editor.md` 2 and 4.1). Ignored by default: it needs the ROM, `TMDS_ROM=<rom> cargo test -p
//! tmds-sim --test trial_corpus -- --include-ignored --nocapture`.

use std::path::PathBuf;
use std::sync::Arc;

use tmds_core::blocks::lift::{FIELDS, Kind, SMALL_STEP};
use tmds_core::blocks::{Change, OwnBlock, Part, change_block, lift_block};
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::rom::Rom;
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;
use tmds_sim::Buttons;
use tmds_sim::trial::{Course, End, Game, Place, RUN_UPS, Trial, Verdict, kmh};

fn with_game(f: impl FnOnce(Game<'_>)) {
    let path = std::env::var_os("TMDS_ROM")
        .map(PathBuf::from)
        .expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let tracks = TrackLibrary::from_rom(&rom, &vfs).expect("library");
    let cars = CarLibrary::from_vfs(&vfs).expect("cars");
    f(Game {
        vfs: &vfs,
        tracks: &tracks,
        cars: &cars,
    });
}

/// A round hill along the road, in centimetres.
fn hill(place: &Place, high: i32) -> Vec<i16> {
    const ROUND: [i32; FIELDS + 1] = [0, 146, 500, 854, 1000, 854, 500, 146, 0];
    let points = (0..=FIELDS).flat_map(|i| (0..=FIELDS).map(move |j| (i, j)));
    let along = |(i, j)| if place.turn % 2 == 1 { i } else { j };
    points
        .map(|p| (ROUND[along(p)] * high / 1000) as i16)
        .collect()
}

fn lifted(game: Game<'_>, place: &Place, cm: &[i16]) -> (Arc<OwnBlock>, usize) {
    let read = |path: &str| match game.vfs.read_path(path) {
        Ok(b) => Ok(b.into_owned()),
        Err(e) => Err(e.to_string()),
    };
    let (env, block) = (place.environment, place.block);
    let made = lift_block(1, &game.tracks.catalog, env, block, cm, &read).expect("a shape");
    let shape = if place.is_raised {
        made.raised.as_ref()
    } else {
        None
    };
    let shape = shape.or(made.ground.as_ref()).expect("a form");
    let triangles = shape.mesh().triangles.len();
    let part = |shape| Part {
        shape,
        ..Part::default()
    };
    let own = OwnBlock {
        environment: env,
        stands_for: block,
        ground: part(made.ground),
        raised: part(made.raised),
    };
    (Arc::new(own), triangles)
}

fn say(t: &Trial) -> String {
    let hits: Vec<String> = t
        .hits
        .iter()
        .map(|h| format!("{}.{}", h.speed / 4096, h.speed % 4096 * 10 / 4096))
        .collect();
    format!(
        "{} km/h: {} (air {}, hits {} m/s, then {} km/h)",
        kmh(t.speed_before),
        t.verdict().words(),
        t.in_the_air,
        hits.join(" "),
        kmh(t.speed_behind)
    )
}

/// A hill of 1 m on the plain straight drives well with each car, at each speed and height; one of 4 m throws the fast ones about.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_plain_straights() {
    with_game(|game| {
        for env in Environment::ALL {
            for is_raised in [false, true] {
                let place = Course::find(game, env, 2, is_raised).expect("a road straight through");
                for high in [0, 50, 100, 150, 200, 300, 400] {
                    let (own, _) = lifted(game, &place, &hill(&place, high));
                    for run_up in RUN_UPS {
                        let course = Course::new(game, place, Some(&own), run_up).unwrap();
                        let t = course.drive();
                        println!("{env:?} raised {is_raised}, hill {high} cm, {}", say(&t));
                        assert_eq!((t.end, t.on_soft_ground), (End::Through, 0));
                        match (high, run_up) {
                            (0, _) => assert_eq!(t.verdict(), Verdict::Rolls),
                            (50 | 100, _) => assert!(t.verdict() <= Verdict::LandsWell),
                            (400, 9) => assert_eq!(t.verdict(), Verdict::HitsHard),
                            _ => {}
                        }
                        // The person takes the wheel from the same drive: whoever holds the accelerator goes the same way.
                        let mut driver = course.take_the_wheel().unwrap();
                        let speed = driver.state().car.speed;
                        assert!(speed > 0 && speed <= t.speed_before);
                        driver.press(Buttons::ACCELERATE);
                        driver.resume();
                        for _ in 0..60 {
                            driver.update().unwrap();
                        }
                        // A second later its middle is at the block, a moment after its nose.
                        let there = driver.state().car.speed;
                        assert!((there - t.speed_before).abs() < t.speed_before / 5);
                    }
                }
            }
        }
    });
}

/// What a first click on a ready shape makes drives well on the plain straight, with each car, at each speed and height. A dip is there one level up only, and in Rally on the road
/// of the castle: the plain one lies on its pillar.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_ready_shapes() {
    with_game(|game| {
        for env in Environment::ALL {
            for kind in Kind::ALL {
                for is_raised in [false, true] {
                    let is_dip = kind == Kind::Dip;
                    if is_dip && !is_raised {
                        continue;
                    }
                    let block = if is_dip && env == Environment::Rally {
                        0x2d
                    } else {
                        2
                    };
                    let place = Course::find(game, env, block, is_raised).expect("a road");
                    let (own, _) = lifted(game, &place, &kind.usual(place.turn).heights([1, 1]));
                    for run_up in RUN_UPS {
                        let t = Course::new(game, place, Some(&own), run_up)
                            .unwrap()
                            .drive();
                        println!("{env:?} raised {is_raised}, {}, {}", kind.name(), say(&t));
                        assert!(t.verdict() <= Verdict::LandsWell);
                    }
                }
            }
        }
    });
}

/// `turn` is the way the car goes, in all four: a ramp that begins where the car comes from is no obstacle, one that begins at the other end is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ramp_goes_up_ahead() {
    with_game(|game| {
        let mut ways = 0;
        // The first with roads in all four directions.
        let env = Environment::Stadium;
        let straight = Course::find(game, env, 2, false).unwrap();
        for block in [3, 6, 7] {
            for turn in 0..4 {
                let place = Place {
                    block,
                    turn,
                    ..straight
                };
                let is_road = |p: Place| {
                    let course = Course::new(game, p, None, 3);
                    course.is_ok_and(|c| c.drive().verdict() == Verdict::Rolls)
                };
                if !is_road(place) {
                    continue;
                }
                ways |= 1 << turn;
                let flight = |ramp: u8| {
                    let (own, _) = lifted(game, &place, &Kind::Ramp.usual(ramp).heights([1, 1]));
                    let t = Course::new(game, place, Some(&own), 1).unwrap().drive();
                    (t.verdict(), t.longest_flight)
                };
                let (ahead, against) = (flight(turn), flight(turn + 2));
                assert_eq!(ahead.0, Verdict::LandsWell);
                assert!(
                    against > ahead,
                    "{block:#04x} {turn}: {ahead:?} {against:?}"
                );
            }
        }
        assert_eq!(ways, 0b1111);
    });
}

/// A hole across the whole road, one level up: the table in `block-editor.md` 2.5.
#[test]
#[ignore = "needs TMDS_ROM"]
fn over_a_hole() {
    use Verdict::{Bumps, HitsHard as Hard, LandsWell as Flies, OffTheRoad as Falls, Rolls};
    with_game(|game| {
        for (env, block, expected) in [
            (
                Environment::Stadium,
                2,
                [
                    [Rolls; 3],
                    [Bumps, Hard, Flies],
                    [Hard, Bumps, Hard],
                    [Bumps, Bumps, Hard],
                ],
            ),
            (
                Environment::Desert,
                2,
                [
                    [Rolls; 3],
                    [Hard, Hard, Rolls],
                    [Falls, Hard, Hard],
                    [Falls, Falls, Hard],
                ],
            ),
            (
                Environment::Rally,
                0x2d,
                [
                    [Rolls; 3],
                    [Hard, Flies, Flies],
                    [Hard, Bumps, Hard],
                    [Falls, Bumps, Bumps],
                ],
            ),
        ] {
            let place = Course::find(game, env, block, true).expect("a road");
            for (long, expected) in (1..).zip(expected) {
                let from = (FIELDS - long) / 2;
                let along = |n: usize| {
                    if place.turn % 2 == 1 {
                        n / FIELDS
                    } else {
                        n % FIELDS
                    }
                };
                let holes = (0..FIELDS * FIELDS).map(|n| (from..from + long).contains(&along(n)));
                let holes: Vec<bool> = holes.collect();
                let change = Change {
                    lift_rule: 1,
                    cm: &[0; (FIELDS + 1) * (FIELDS + 1)],
                    grounds: None,
                    holes: Some((1, &holes)),
                };
                let read = |path: &str| match game.vfs.read_path(path) {
                    Ok(b) => Ok(b.into_owned()),
                    Err(e) => Err(e.to_string()),
                };
                let made = change_block(&change, &game.tracks.catalog, env, block, &read).unwrap();
                let own = Arc::new(OwnBlock {
                    environment: env,
                    stands_for: block,
                    ground: Part::default(),
                    raised: Part {
                        shape: made.raised,
                        ..Part::default()
                    },
                });
                let all = RUN_UPS.map(|run_up| {
                    let course = Course::new(game, place, Some(&own), run_up);
                    course.unwrap().drive().verdict()
                });
                assert_eq!(all, expected, "{env:?}, {} m", 4 * long);
            }
        }
    });
}

/// A block that is higher than the road on both sides, by one step up and one down: up to 30 cm each car gets over it at each speed. At 50 Stadium's stops dead, and at 1 m
/// none gets over it well.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_step_between_two_blocks() {
    with_game(|game| {
        for env in Environment::ALL {
            let place = Course::find(game, env, 2, false).expect("a road");
            for step in [10, 20, SMALL_STEP, 50, 100] {
                let (own, _) = lifted(game, &place, &[step as i16; (FIELDS + 1) * (FIELDS + 1)]);
                let all = RUN_UPS.map(|run_up| {
                    let course = Course::new(game, place, Some(&own), run_up);
                    course.unwrap().drive().verdict()
                });
                println!("{env:?}, a step of {step} cm: {all:?}");
                if step <= SMALL_STEP {
                    assert!(all.iter().all(|v| *v <= Verdict::LandsWell));
                }
                if step == 100 || step == 50 && env == Environment::Stadium {
                    assert!(all.iter().any(|v| *v >= Verdict::HitsHard));
                }
            }
        }
    });
}

/// Which blocks are there for the first step: one cell, no role, a road straight through, and a hill of 1 m on it that drives well.
#[test]
#[ignore = "needs TMDS_ROM"]
fn which_blocks_are_good_to_begin_with() {
    with_game(|game| {
        for env in Environment::ALL {
            let cat = game.tracks.catalog.env(env);
            let all = cat.pieces_in_walk_order().into_iter();
            let mut counts = [0; 5];
            // Of each ready shape: how many forms without a role it drives well on, and how many not.
            let mut ready = [[0; 2]; Kind::ALL.len()];
            for p in all.filter(|p| p.list == PieceList::TopFolder) {
                counts[0] += 1;
                let shape = game.tracks.catalog.shape(p).expect("a footprint");
                if [shape.sx(), shape.sz()] != [1, 1] {
                    continue;
                }
                counts[1] += 1;
                let forms = [
                    (p.ground_model(env).is_some(), false),
                    (!p.raised_models(env).is_empty(), true),
                ];
                for is_raised in forms.into_iter().filter(|f| f.0).map(|f| f.1) {
                    let Some(place) = Course::find(game, env, p.id, is_raised) else {
                        continue;
                    };
                    let (own, triangles) = lifted(game, &place, &hill(&place, 100));
                    let trials =
                        RUN_UPS.map(|r| Course::new(game, place, Some(&own), r).unwrap().drive());
                    if cat.roles_of(p.id).is_empty() {
                        for (kind, well) in Kind::ALL.into_iter().zip(&mut ready) {
                            if kind == Kind::Dip && !is_raised {
                                continue;
                            }
                            let (own, _) =
                                lifted(game, &place, &kind.usual(place.turn).heights([1, 1]));
                            let all = RUN_UPS.map(|r| {
                                Course::new(game, place, Some(&own), r)
                                    .unwrap()
                                    .drive()
                                    .verdict()
                            });
                            let is_good = all.iter().all(|v| *v <= Verdict::LandsWell);
                            well[usize::from(!is_good)] += 1;
                            if !is_good {
                                println!(
                                    "  {env:?} {:#04x} raised {is_raised}, {}: {all:?}",
                                    p.id,
                                    kind.name()
                                );
                            }
                        }
                    }
                    let worst = trials.iter().map(Trial::verdict).max().unwrap();
                    counts[2] += 1;
                    counts[3] += usize::from(worst <= Verdict::LandsWell);
                    counts[4] += usize::from(cat.roles_of(p.id).is_empty());
                    println!(
                        "{env:?} {:#04x} {} {}, layers {}, {:?}, turn {}, {triangles} triangles: {:?}",
                        p.id,
                        p.name1.as_deref().or(p.name2.as_deref()).unwrap_or(""),
                        if is_raised { "up" } else { "ground" },
                        shape.sy(),
                        cat.roles_of(p.id),
                        place.turn,
                        trials.each_ref().map(Trial::verdict)
                    );
                }
            }
            // Forms with a road straight through, those on which the hill drives well, and those without a role.
            let expected = match env {
                Environment::Stadium => [124, 80, 20, 20, 16],
                Environment::Desert => [104, 73, 40, 40, 35],
                Environment::Rally => [86, 59, 43, 40, 33],
            };
            // On nearly all of them a first click makes something that drives well.
            let well = match env {
                Environment::Stadium => [16, 16, 14, 16, 16, 16, 8, 16],
                Environment::Desert => [35, 35, 33, 35, 35, 35, 13, 35],
                Environment::Rally => [31, 32, 32, 32, 31, 31, 11, 33],
            };
            assert_eq!(ready.map(|r| r[0]), well);
            assert_eq!(counts, expected);
            println!(
                "{env:?}: {} blocks, {} of one cell; forms with a road straight through: {}, on which a hill of 1 m drives well: {}, without a role: {}",
                counts[0], counts[1], counts[2], counts[3], counts[4]
            );
        }
    });
}
