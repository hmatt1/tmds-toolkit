//! Changing the game's own blocks, by commands alone. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test --release -p tmds-session --test own_blocks_with_the_game -- --include-ignored`. Without `TMDS_ROM` it fails.

use std::sync::{Arc, OnceLock};

use serde_json::{Value as Json, json};
use tmds_core::blocks::BlockName;
use tmds_core::build::Fits;
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::rom::Rom;
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;
use tmds_session::build::BlockKit;
use tmds_session::own_blocks::try_out;
use tmds_session::{Caller, Session};
use tmds_sim::trial::{Course, Game, Verdict};

struct Files {
    vfs: Vfs<'static>,
    library: Arc<TrackLibrary>,
    cars: CarLibrary,
}

fn files() -> &'static Files {
    static G: OnceLock<Files> = OnceLock::new();
    G.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM").filter(|p| !p.is_empty());
        let path = path.expect("TMDS_ROM is not set: see docs/development.md");
        let bytes = std::fs::read(path).expect("the ROM can be read");
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let rom = Rom::open(bytes).expect("the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let library = Arc::new(TrackLibrary::from_rom(&rom, &vfs).expect("library"));
        let cars = CarLibrary::from_vfs(&vfs).expect("cars");
        Files { vfs, library, cars }
    })
}

fn game() -> Game<'static> {
    let f = files();
    Game {
        vfs: &f.vfs,
        tracks: &f.library,
        cars: &f.cars,
    }
}

fn session() -> Session {
    let f = files();
    let work_out = |env| {
        let f = files();
        Some(Fits::from_game(&f.library, &f.vfs, env).expect("the game's blocks"))
    };
    let kit = BlockKit::with_game(Arc::clone(&f.library), Box::new(work_out));
    let kit = kit.with_trials(Box::new(|b, is_raised, way| {
        let BlockName { environment, id } = b.base;
        let place = Course::find_along(game(), environment, id, is_raised, way);
        try_out(game(), b, place)
    }));
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(kit)));
    s
}

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(Caller::Person, name, params);
    r.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A hill, driven by the three cars, by commands alone.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_hill_and_what_the_cars_make_of_it() {
    for (of, raised) in [("sta/0x02", false), ("des/0x02", true), ("ral/0x02", false)] {
        let mut s = session();
        call(&mut s, "own.new", json!({ "of": of, "open": true }));
        let verdicts = |s: &mut Session| {
            let is = call(s, "own.try", json!({ "raised": raised }));
            let cars = is["cars"].as_array().unwrap().clone();
            assert_eq!(cars.len(), 3, "{of}: {is}");
            println!("{of}: {is}");
            let word = |c: &Json| c["verdict"].as_str().unwrap().to_owned();
            cars.iter().map(word).collect::<Vec<_>>()
        };
        assert_eq!(verdicts(&mut s), ["rolls"; 3], "the game's own");
        call(&mut s, "own.shape", json!({ "kind": "hill" }));
        let small = verdicts(&mut s);
        assert!(small.iter().all(|v| v == "rolls" || v == "lands_well"));
        let steep = json!({ "kind": "hill", "height_m": 4 });
        call(&mut s, "own.shape", steep);
        assert_eq!(verdicts(&mut s)[2], "hits_hard");
    }
}

/// For every block of one cell without a role that the trial car gets through: its ends are known, the road's own way is the one the car takes, and a first click on *Hill*
/// has the ends where they were and is known again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_road_that_goes_straight_through() {
    let mut s = session();
    for env in Environment::ALL {
        let cat = files().library.catalog.env(env);
        let all = cat.pieces_in_walk_order().into_iter();
        let (mut roads, mut good) = (0, 0);
        let mut slowest = std::time::Duration::ZERO;
        for p in all.filter(|p| p.list == PieceList::TopFolder) {
            let shape = files().library.catalog.shape(p).expect("a footprint");
            if [shape.sx(), shape.sz()] != [1, 1] || !cat.roles_of(p.id).is_empty() {
                continue;
            }
            let of = BlockName {
                environment: env,
                id: p.id,
            };
            let kit = s.state().building.kit().unwrap().clone();
            let block = kit.to_change(of, "x".into()).expect("a block");
            let way = kit.ends_of(&block).expect("worked out").way;
            let find = |raised| Course::find_along(game(), env, p.id, raised, way);
            let Some(place) = [false, true].into_iter().find_map(find) else {
                continue;
            };
            roads += 1;
            call(
                &mut s,
                "own.new",
                json!({ "of": of.to_string(), "open": true }),
            );
            let is = call(&mut s, "own.get", json!({}));
            assert_eq!(is["way"], json!(place.turn), "{of}: {place:?}");
            let shut = is["shut"].as_array().unwrap().len();
            assert!(shut >= 18, "{of}: {shut} points");
            call(&mut s, "own.shape", json!({ "kind": "hill" }));
            let is = call(&mut s, "own.get", json!({}));
            assert_eq!(is["shape"]["kind"], "hill", "{of}");
            for point in is["shut"].as_array().unwrap() {
                let [x, z] = [0, 1].map(|i| point[i].as_u64().unwrap() as usize);
                assert_eq!(is["heights_cm"][x][z], 0, "{of}");
            }
            let number = s.state().building.blocks.open().unwrap();
            let block = s.state().doc.own_block(number).unwrap().clone();
            let began = std::time::Instant::now();
            let out = try_out(game(), &block, Some(place)).expect("it can be made");
            slowest = slowest.max(began.elapsed());
            let worst = out.cars.iter().map(|(_, t)| t.verdict()).max().unwrap();
            good += usize::from(worst <= Verdict::LandsWell);
            if shut > 18 {
                println!("{of}: {shut} points stay, {worst:?}");
            }
        }
        println!(
            "{env:?}: {roads} roads, a first hill drives well on {good}; the shape and three drives took {slowest:?} at most"
        );
        assert!(good >= [8, 20, 22][env.index()]);
    }
}
