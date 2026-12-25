//! Changing the game's own blocks, by commands alone. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test --release -p tmds-session --test own_blocks_with_the_game -- --include-ignored`. Without `TMDS_ROM` it fails.

use std::sync::{Arc, OnceLock};

use serde_json::{Value as Json, json};
use tmds_core::blocks::{BlockFile, BlockId, BlockName, Day, Ground, Look, OwnBlock, Thing};
use tmds_core::build::Fits;
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::rom::Rom;
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;
use tmds_session::build::BlockKit;
use tmds_session::own_blocks::{BlockKept, MadeBlock, try_out};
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

/// Grass and a boost with the game's own blocks: every one that the editor offers takes them, the cars say nothing of the grass, and a boost is seen in their speeds.
#[test]
#[ignore = "needs TMDS_ROM"]
fn paint_on_every_block() {
    let f = files();
    let mut ways = std::collections::BTreeMap::new();
    for env in Environment::ALL {
        let mut s = session();
        let cat = f.library.catalog.env(env);
        let mut speeds = Vec::new();
        for p in cat.pieces_in_walk_order() {
            let shape = f.library.catalog.shape(p).expect("a footprint");
            let is_one = p.list == PieceList::TopFolder && [shape.sx(), shape.sz()] == [1, 1];
            if !is_one || !cat.roles_of(p.id).is_empty() {
                continue;
            }
            let of = BlockName {
                environment: env,
                id: p.id,
            };
            let new = json!({ "of": of.to_string(), "open": true });
            call(&mut s, "own.new", new);
            let is = call(&mut s, "own.get", json!({}));
            *ways.entry(is["way"].to_string()).or_insert(0) += 1;
            let number = s.state().building.blocks.open().unwrap();
            for ground in ["grass", "boost"] {
                call(&mut s, "own.ground", json!({ "ground": ground }));
                let block = s.state().doc.own_block(number).unwrap();
                let made = block.made(&f.library.catalog, &f.vfs);
                made.unwrap_or_else(|e| panic!("{of} {ground}: {e}"));
            }
            call(&mut s, "own.delete", json!({}));
            speeds.push(of);
        }
        println!("{env:?}: {} blocks", speeds.len());
    }
    println!("ways: {ways:?}");
    for of in ["sta/0x02", "des/0x02", "ral/0x02"] {
        let mut s = session();
        call(&mut s, "own.new", json!({ "of": of, "open": true }));
        let behind = |s: &mut Session| -> Vec<i64> {
            let is = call(s, "own.try", json!({}));
            let cars = is["cars"].as_array().unwrap().iter();
            cars.map(|c| {
                assert_eq!(c["verdict"], "rolls", "{of}: {is}");
                c["speed_behind_km_h"].as_i64().unwrap()
            })
            .collect()
        };
        let plain = behind(&mut s);
        call(&mut s, "own.ground", json!({ "ground": "grass" }));
        let grass = behind(&mut s);
        call(&mut s, "own.ground", json!({ "ground": "boost" }));
        let boost = behind(&mut s);
        println!("{of}: {plain:?}, grass {grass:?}, boost {boost:?}");
        // The fastest car can be as fast as a car gets already.
        assert!(boost.iter().zip(&plain).all(|(b, p)| b >= p));
        assert!(boost[0] >= plain[0] + 10);
        assert!(grass.iter().zip(&plain).all(|(g, p)| g <= p));
    }
}

/// A look that came out of the recipe, as a later version writes it, is no reason to refuse a block. It is left out when the block is stored again. One from elsewhere is refused.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_look_out_of_the_recipe() {
    let f = files();
    let (catalog, vfs) = (&f.library.catalog, &f.vfs);
    let mut s = session();
    call(&mut s, "own.new", json!({ "of": "sta/0x02", "open": true }));
    call(&mut s, "own.shape", json!({ "kind": "hill" }));
    let next = |s: &Session, n: u32| {
        let block = s.state().doc.own_block(n).unwrap();
        let made = block.made(catalog, vfs).expect("it can be made").unwrap();
        let next = s
            .state()
            .next_file(n, &made, [1, 1, 1], (BlockId([3; 8]), None), None);
        next.expect("a file").0
    };
    let bare = next(&s, 1);
    // The least that counts as a model.
    let glb = |n: u8| {
        let mut b = b"glTF".to_vec();
        b.extend(2u32.to_le_bytes());
        b.extend(16u32.to_le_bytes());
        b.extend([n; 4]);
        b
    };
    let with_looks = |is_noted: bool| {
        let mut file = bare.clone();
        let mut own = OwnBlock::clone(&file.block);
        own.ground.look = Some(Look::new(&glb(1)));
        own.raised.look = Some(Look::new(&glb(2)));
        own.raised.far = Some(Look::new(&glb(3)));
        file.block = Arc::new(own);
        let mut recipe = file.recipe().unwrap().unwrap();
        for (name, look) in file.looks() {
            let sum: String = look.sum().iter().map(|b| format!("{b:02x}")).collect();
            if is_noted || name != "raised-far.glb" {
                recipe.made.insert(name.into(), sum);
            }
        }
        file.set_recipe(&recipe);
        BlockFile::read(&file.write().unwrap()).unwrap()
    };
    let file = with_looks(true);
    assert_eq!(file.looks().count(), 3);
    let block = MadeBlock::of_file(&file).expect("it can be changed");
    block.check(&file, catalog, vfs).expect("as it is");
    let n = s.bring_block(file.clone(), None).expect("a block");
    call(&mut s, "own.lift", json!({ "points": [[4, 4]], "by_m": 1 }));
    let changed = next(&s, n);
    assert_eq!(changed.looks().count(), 0);
    let made = changed.recipe().unwrap().unwrap().made;
    let names: Vec<&str> = made.keys().map(String::as_str).collect();
    assert_eq!(names, ["ground.hzc", "raised.hzc"]);
    MadeBlock::of_file(&changed)
        .unwrap()
        .check(&changed, catalog, vfs)
        .expect("and goes on");

    let no = MadeBlock::of_file(&with_looks(false)).unwrap_err();
    assert!(no.contains("a look of its own"), "{no}");
}

/// A block out of a file: what this version doesn't show of it stays in there, whoever has made it stays named, and what can't be changed here is refused in words.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_file_goes_through_the_editor_whole() {
    let f = files();
    let (catalog, vfs) = (&f.library.catalog, &f.vfs);
    let base = BlockName::parse("sta/0x02").unwrap();
    let id = |n: u8| BlockId([n; 8]);
    let day = Day::parse("2026-12-25");
    let next = |s: &Session, n: u32| {
        let block = s.state().doc.own_block(n).unwrap();
        let made = block.made(catalog, vfs).expect("it can be made").unwrap();
        let next = s.state().next_file(n, &made, [1, 1, 1], (id(9), day), None);
        next.expect("a file")
    };
    let of = |s: &Session, n: u32| Arc::clone(s.state().doc.own_block(n).unwrap());
    let item = |n: u8| (format!("tf{n}"), format!("{n:040}"));

    // A new one.
    let mut s = session();
    s.set_tracks_are_stored(true);
    call(&mut s, "own.new", json!({ "of": "sta/0x02", "open": true }));
    assert_eq!(s.state().block_kept(1), Some(BlockKept::Nothing));
    call(&mut s, "own.shape", json!({ "kind": "hill" }));
    assert_eq!(s.state().block_kept(1), Some(BlockKept::Waits));
    let (file, before) = next(&s, 1);
    assert_eq!((file.revision, file.id, before), (1, id(9), None));
    let origin: Vec<_> = file.made_from.things().collect();
    assert_eq!(origin, [Some(Thing::Block(base))]);
    let state = of(&s, 1);
    s.block_is_stored(1, Arc::clone(&state), file.clone(), item(1));
    assert_eq!(s.state().block_kept(1), Some(BlockKept::Kept));
    assert_eq!(s.state().blocks_only_here().count(), 0);
    call(&mut s, "own.shape", json!({ "kind": "waves" }));
    s.block_is_not_stored(1, of(&s, 1), "No room.");
    let kept = |s: &Session| format!("{:?}", s.state().block_kept(1).unwrap());
    assert_eq!(kept(&s), "Open(Some(\"No room.\"))");
    call(&mut s, "edit.undo", json!({}));
    assert_eq!(kept(&s), "Kept", "what is stored counts, not the last word");
    call(&mut s, "edit.redo", json!({}));
    let (second, before) = next(&s, 1);
    assert_eq!((second.revision, second.id), (2, id(9)));
    assert_eq!(before, Some(item(1)));

    // Grounds, a hole, and something that nobody knows here, beside the heights.
    let mut rich = file.clone();
    let mut recipe = rich.recipe().unwrap().unwrap();
    let mut fields = vec![None; 64];
    fields[20] = Some(Ground::Grass);
    recipe.grounds = Some((1, fields));
    let mut holes = vec![false; 64];
    holes[36] = true;
    recipe.holes = Some((1, holes));
    recipe.made.clear();
    let read = |p: &str| {
        let bytes = vfs.read_path(p).map_err(|e| e.to_string())?;
        Ok(bytes.into_owned())
    };
    let lifted = recipe.make(catalog, &read).expect("it can be made");
    recipe.note(&lifted);
    let mut own = OwnBlock::clone(&rich.block);
    (own.ground.shape, own.raised.shape) = (lifted.ground, lifted.raised);
    rich.block = Arc::new(own);
    rich.set_recipe(&recipe);
    let bytes = rich.write().unwrap();
    let rich = BlockFile::read(&bytes).unwrap();
    MadeBlock::of_file(&rich)
        .unwrap()
        .check(&rich, catalog, vfs)
        .expect("as it is");
    let n = s.bring_block(rich.clone(), Some(item(2))).expect("a block");
    assert_eq!(s.state().building.blocks.open(), Some(n));
    assert_eq!(s.state().block_kept(n), Some(BlockKept::Kept));
    assert_eq!(s.bring_block(rich.clone(), Some(item(2))).unwrap(), n);
    call(&mut s, "own.lift", json!({ "points": [[4, 4]], "by_m": 1 }));
    let (changed, before) = next(&s, n);
    assert_eq!(before, Some(item(2)));
    let new = changed.recipe().unwrap().unwrap();
    assert_eq!((&new.grounds, &new.holes), (&recipe.grounds, &recipe.holes));
    assert_ne!((&new.heights, &new.made), (&recipe.heights, &recipe.made));
    assert_ne!(changed.block, rich.block);
    call(&mut s, "own.shape", json!({ "kind": "flat" }));
    assert_eq!(s.state().block_kept(n), Some(BlockKept::Waits), "its grass");

    // Somebody else's: the change is another block, which names them, and theirs stays where it is.
    let mut theirs = file.clone();
    (theirs.author, theirs.id) = (Some("Jo".into()), id(3));
    let n = s.bring_block(theirs, Some(item(3))).expect("a block");
    call(&mut s, "own.shape", json!({ "kind": "table" }));
    let (mine, before) = next(&s, n);
    assert_eq!((mine.id, mine.revision, before), (id(9), 1, None));
    assert_eq!((mine.author, mine.based_on.len()), (None, 1));
    assert_eq!(mine.based_on[0].author.as_deref(), Some("Jo"));

    // Only a file: nothing is stored before somebody changes it.
    let n = s.bring_block(file.clone(), None).expect("a block");
    assert_eq!(s.state().block_kept(n), Some(BlockKept::Nothing));

    let mut elsewhere = file.clone();
    elsewhere.block = Arc::clone(&rich.block);
    let made = MadeBlock::of_file(&elsewhere).unwrap();
    let no = made.check(&elsewhere, catalog, vfs).unwrap_err();
    assert_eq!(no, "its shape was changed outside the block editor");
    let bare = BlockFile::new(OwnBlock::clone(&file.block), id(4), "Bare", [1, 1, 1]);
    let no = s.bring_block(bare, None).unwrap_err();
    assert!(no.message.contains("not made in the block editor"), "{no}");
}
