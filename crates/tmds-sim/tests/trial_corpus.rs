//! The trial car on the game's blocks, lifted and as they are (`docs/studio/block-editor.md` 2 and 4.1). Ignored by default: it needs the ROM, `TMDS_ROM=<rom> cargo test -p
//! tmds-sim --test trial_corpus -- --include-ignored --nocapture`.

use std::path::PathBuf;
use std::sync::Arc;

use tmds_core::blocks::lift::FIELDS;
use tmds_core::blocks::{Lift, OwnBlock, Part, lift_ground};
use tmds_core::cars::CarLibrary;
use tmds_core::hzc::Hzc;
use tmds_core::pieces::{Environment, Piece, PieceList, collision_file};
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
fn hill(place: &Place, high: i32) -> Lift {
    const ROUND: [i32; FIELDS + 1] = [0, 146, 500, 854, 1000, 854, 500, 146, 0];
    let points = (0..=FIELDS).flat_map(|i| (0..=FIELDS).map(move |j| (i, j)));
    let along = |(i, j)| if place.turn % 2 == 1 { i } else { j };
    let cm: Vec<i16> = points
        .map(|p| (ROUND[along(p)] * high / 1000) as i16)
        .collect();
    Lift::new([1, 1], &cm).expect("heights")
}

fn lifted(
    game: Game<'_>,
    p: &Piece,
    place: &Place,
    lift: &Lift,
) -> Result<(Arc<OwnBlock>, usize), String> {
    let env = place.environment;
    let shape = |m: String, stands: bool| -> Result<_, String> {
        let bytes = game
            .vfs
            .read_path(&collision_file(&m))
            .map_err(|e| e.to_string())?;
        let base = Hzc::parse(&bytes).map_err(|e| e.to_string())?;
        Ok(lift_ground(&base, lift, stands, None)
            .map_err(|e| e.to_string())?
            .0)
    };
    let ground = p.ground_model(env).map(|m| shape(m, true)).transpose()?;
    let raised = p
        .raised_models(env)
        .into_iter()
        .next()
        .filter(|_| !p.has_one_shape());
    let raised = raised.map(|m| shape(m, false)).transpose()?;
    let one = if place.is_raised {
        raised.as_ref().or(ground.as_ref())
    } else {
        ground.as_ref().or(raised.as_ref())
    };
    let triangles = one.map_or(0, |s| s.mesh().triangles.len());
    let part = |shape| Part {
        shape,
        ..Part::default()
    };
    let (ground, raised) = if p.has_one_shape() {
        (ground.or(raised), None)
    } else {
        (ground, raised)
    };
    Ok((
        Arc::new(OwnBlock {
            environment: env,
            stands_for: p.id,
            ground: part(ground),
            raised: part(raised),
        }),
        triangles,
    ))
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
                let p = &game.tracks.catalog.env(env).pieces[&2];
                for high in [0, 50, 100, 150, 200, 300, 400] {
                    let (own, _) = lifted(game, p, &place, &hill(&place, high)).unwrap();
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
                        assert_eq!(driver.state().car.speed, t.speed_before);
                    }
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
                    let (own, triangles) = lifted(game, p, &place, &hill(&place, 100)).unwrap();
                    let trials =
                        RUN_UPS.map(|r| Course::new(game, place, Some(&own), r).unwrap().drive());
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
                Environment::Stadium => [124, 80, 21, 20, 17],
                Environment::Desert => [104, 73, 42, 40, 35],
                Environment::Rally => [86, 59, 39, 36, 28],
            };
            assert_eq!(counts, expected);
            println!(
                "{env:?}: {} blocks, {} of one cell; forms with a road straight through: {}, on which a hill of 1 m drives well: {}, without a role: {}",
                counts[0], counts[1], counts[2], counts[3], counts[4]
            );
        }
    });
}
