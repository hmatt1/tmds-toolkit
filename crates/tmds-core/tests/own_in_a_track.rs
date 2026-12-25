//! Blocks of one's own that a track carries, with the game's own blocks (`docs/studio/track-builder.md` 9.3). Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test --release -p tmds-core --test own_in_a_track -- --include-ignored`. Without `TMDS_ROM` it fails.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use tmds_core::blocks::lift::{FIELDS, can_dip, fields, points};
use tmds_core::blocks::{BlockFile, BlockId, BlockName, Ground, OwnBlock, Recipe, RecipeError};
use tmds_core::build::shared::{GameTrack, Row, find, pack, unpack};
use tmds_core::build::{Block, Carried, NAMELESS, Rules};
use tmds_core::custom::{CustomTrack, WornTrack};
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{CustomSource, KindSums, PlaceOptions, TrackKind, TrackLibrary};
use tmds_core::vfs::Vfs;

/// The same numbers each time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }
}

/// Something done to a block, inside of its borders: lifted, painted, with a hole or a dip. `None`: nothing that can be driven on comes out.
fn changed(
    library: &TrackLibrary,
    read: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    base: BlockName,
    r: &mut Chance,
) -> Option<Arc<Carried>> {
    let env = library.catalog.env(base.environment);
    let piece = env.pieces.get(&base.id)?;
    let size = library.catalog.shape(piece)?.size;
    let cells = [size[0], size[2]];
    let wide = usize::from(cells[1]) * FIELDS + 1;
    let mut heights = vec![0i16; points(cells)];
    let lowest = if can_dip(base.environment, piece) && r.below(3) == 0 {
        -200
    } else {
        100
    };
    let inside = |n: usize| {
        let (i, j) = (n / wide, n % wide);
        i > 0 && j > 0 && i < usize::from(cells[0]) * FIELDS && j < wide - 1
    };
    for _ in 0..3 {
        let n = r.below(heights.len());
        if inside(n) {
            heights[n] = lowest + r.below(100) as i16;
        }
    }
    let mut recipe = Recipe::new(base, cells, heights);
    if r.below(3) == 0 {
        let mut all = vec![None; fields(cells)];
        let n = r.below(all.len());
        all[n] = Some(Ground::Boost);
        recipe.grounds = Some((1, all));
    }
    let lifted = recipe.make(&library.catalog, read).ok()?;
    recipe.note(&lifted);
    let mut own = OwnBlock {
        environment: base.environment,
        stands_for: base.id,
        ground: Default::default(),
        raised: Default::default(),
    };
    (own.ground.shape, own.raised.shape) = (lifted.ground, lifted.raised);
    let mut file = BlockFile::new(own, BlockId([r.below(200) as u8; 8]), "Mine", size);
    file.set_recipe(&recipe);
    file.fits(&library.catalog).expect("it stands for its base");
    Some(Arc::new(
        Carried::of(&file).expect("its recipe says it all"),
    ))
}

/// All that is told of a block: which one of the game's it is made from, what was done to its points and fields, two checksums, and nothing else, whatever that may be.
fn holds_nothing_of_the_game(json: &Value) {
    let keys = |v: &Value| -> Vec<String> {
        let mut all: Vec<String> = v.as_object().expect("fields").keys().cloned().collect();
        all.sort_unstable();
        all
    };
    let fields = [
        "author",
        "based_on",
        "ground",
        "id",
        "licence",
        "name",
        "raised",
        "recipe",
        "revision",
        "stands_for",
    ];
    assert_eq!(keys(json), fields);
    for none in ["author", "based_on", "licence"] {
        assert!(json[none].is_null());
    }
    for sum in ["ground", "raised"] {
        let is_sum = |s: &str| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit());
        assert!(json[sum].is_null() || json[sum].as_str().is_some_and(is_sum));
    }
    assert_eq!(json["name"], NAMELESS);
    let recipe = &json["recipe"];
    let known = [
        "base", "cells", "ground", "heights", "holes", "rule", "version",
    ];
    assert!(keys(recipe).iter().all(|k| known.contains(&k.as_str())));
    let leaves = |v: &Value| -> Vec<Value> {
        let rows = v.as_array().expect("rows").iter();
        rows.flat_map(|r| r.as_array().expect("a row").clone())
            .collect()
    };
    // Centimetres that somebody has pulled it, and 0 wherever they have not.
    let heights = leaves(&recipe["heights"]);
    let touched = heights.iter().filter(|h| h.as_i64() != Some(0)).count();
    assert!(heights.iter().all(Value::is_i64) && touched <= 3);
    if let Some(ground) = recipe.get("ground") {
        assert_eq!(keys(ground), ["fields", "rule"]);
        let painted = leaves(&ground["fields"]);
        assert!(painted.iter().all(|f| f.is_null() || f == "boost"));
    }
}

/// Every race of the game with blocks of one's own here and there: known without being placed by the mark that it has once it is, and made again out of its recipes to the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_with_its_own_blocks_is_known_by_their_checksums() {
    let path = std::env::var("TMDS_ROM").expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its blocks");
    let rules = Rules::new(&library.catalog);
    let read = |p: &str| vfs.read_path(p).map(Vec::from).map_err(|e| e.to_string());
    let games = GameTrack::all(&vfs).expect("its tracks");
    let mut r = Chance(0x0511);
    let times = RefCell::new(Vec::new());
    let (mut worn, mut kinds, mut longest, mut most_told) = (0, 0, 0, 0);
    let is_race = |g: &&GameTrack| matches!(g.source.kind, TrackKind::Race | TrackKind::Platform);
    for g in games.iter().filter(is_race) {
        let name = g.source.name();
        let environment = g.layout.environment();
        let mut layout = g.layout.clone();
        let places: Vec<(usize, Block)> = layout.blocks().collect();
        for _ in 0..12 {
            let (_, b) = places[r.below(places.len())];
            let id = b.id;
            let Some(own) = changed(&library, &read, BlockName { environment, id }, &mut r) else {
                continue;
            };
            longest = longest.max(own.json().to_string().len());
            let key = layout.carry(own);
            for (place, _) in places.iter().filter(|(_, p)| p.id == id) {
                if r.below(2) == 0 {
                    assert!(layout.wear(*place, Some(key)));
                }
            }
        }
        layout.tidy();
        worn += layout.own().len();
        let make = |own: &Arc<Carried>| {
            let began = Instant::now();
            let made = own.make(&library.catalog, &read);
            times.borrow_mut().push(began.elapsed());
            made.map(Arc::new)
        };
        let wears = layout.wears(&make);
        let wears = wears.unwrap_or_else(|e| panic!("{name}: {e}"));
        let is_platform = g.source.kind == TrackKind::Platform;
        let packed = layout.to_track(3, is_platform).expect("a track");
        let (from, options) = (CustomSource::PackedFile, PlaceOptions::default());
        let track = WornTrack { packed, wears };
        let placed = track.load(&library, &vfs, from, None, options);
        let placed = placed.unwrap_or_else(|e| panic!("{name}: {e}")).track;
        let laid_out = TrackLayout::of(&placed);
        assert_eq!(
            TrackLayout::of_layout(&layout, 3, &library.catalog),
            laid_out,
            "{name}"
        );
        kinds += laid_out.own_kinds().len();
        // A drive's file names them, and what the track carries is just that.
        let blocks = placed.placement.own.blocks().to_vec();
        let again =
            CustomTrack::load_layout(&library, &vfs, &laid_out, is_platform, options, &blocks);
        let again = again.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(TrackLayout::of(&again.track), laid_out, "{name}");
        // With the game's blocks in their place it is still the game's.
        let found = find(&rules, &layout, &games, None, None);
        let plain = find(&rules, &g.layout, &games, None, None);
        assert_eq!(found.parts, plain.parts, "{name}");
        let hills = layout.blocks().filter(|(_, b)| b.own.is_some()).count();
        assert_eq!(found.changed, Some(hills), "{name}: each is a change");
        // So nothing of its layout goes out: runs of the game's track, and beside them only what was done to its blocks.
        let given = layout.to_give(false).expect("nobody minds");
        let packed = pack(&given, &found);
        assert!(
            packed.rows.iter().all(|r| matches!(r, Row::Run { .. })),
            "{name}"
        );
        let told = packed.own.iter().map(|o| o.json().to_string().len());
        most_told = most_told.max(told.sum::<usize>());
        for own in &packed.own {
            holds_nothing_of_the_game(own.json());
        }
        // And a friend's game puts the very same track together.
        let theirs = unpack(&rules, &packed, &games).expect("whole");
        let print = |l| TrackLayout::of_layout(l, 3, &library.catalog).fingerprint();
        assert_eq!(print(&theirs), print(&layout), "{name}");
        for (own, _) in theirs.own() {
            own.make(&library.catalog, &read).expect("the same shape");
        }

        // One of them everywhere is what *Use it on a track* makes.
        let Some((own, _)) = layout.own().into_iter().next() else {
            continue;
        };
        let own = Arc::clone(own);
        let mut everywhere = g.layout.clone();
        let key = everywhere.carry(Arc::clone(&own));
        for (place, _) in places.iter().filter(|(_, p)| p.id == own.stands_for().id) {
            everywhere.wear(*place, Some(key));
        }
        let shape = Arc::new(own.make(&library.catalog, &read).expect("again"));
        let packed = g.layout.to_track(3, is_platform).expect("a track");
        let plain = CustomTrack::load(&library, &vfs, from, &packed, None, options);
        let dressed = plain.expect("the game's").track;
        let dressed = dressed.wearing(&library, &vfs, &[shape]).expect("worn");
        assert_eq!(
            TrackLayout::of_layout(&everywhere, 3, &library.catalog),
            TrackLayout::of(&dressed),
            "{name}"
        );
    }
    let mut times = times.into_inner();
    times.sort_unstable();
    let all: Duration = times.iter().sum();
    println!(
        "{worn} blocks worn, {kinds} kinds, the longest {longest} bytes, {most_told} at most for all of a track; making one: half below {:?}, at most {:?}, {} in {all:?}",
        times[times.len() / 2],
        times[times.len() - 1],
        times.len()
    );
    assert!(worn > 300 && kinds > 300);

    // With another checksum than what comes out it is refused, and not driven on.
    let base = BlockName::parse("sta/0x02").expect("a name");
    let own = (0..20).find_map(|_| changed(&library, &read, base, &mut r));
    let mut json = own.expect("a hill").json().clone();
    json["ground"] = "12".repeat(20).into();
    let other = Carried::read(&json).expect("nobody sees it there");
    assert_ne!(other.sums().ground, KindSums::NONE);
    let e = other.make(&library.catalog, &read).unwrap_err();
    assert!(matches!(e, RecipeError::OtherShape(_)), "{e}");
}

/// Whoever wants to keep somebody busy: every field of every block another ground, and every point another height. Each is made or refused, and none takes long.
#[test]
#[ignore = "needs TMDS_ROM"]
fn no_recipe_takes_long() {
    let path = std::env::var("TMDS_ROM").expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its blocks");
    let read = |p: &str| vfs.read_path(p).map(Vec::from).map_err(|e| e.to_string());
    let mut r = Chance(0x0512);
    let (mut all, mut made, mut sums) = (Vec::new(), 0, 0u64);
    for environment in Environment::ALL {
        for (id, piece) in &library.catalog.env(environment).pieces {
            let Some(size) = library.catalog.shape(piece).map(|s| s.size) else {
                continue;
            };
            let name = BlockName {
                environment,
                id: *id,
            };
            let cells = [size[0], size[2]];
            for jagged in [false, true] {
                let height = |_| {
                    if jagged {
                        100 + r.below(900) as i16
                    } else {
                        300
                    }
                };
                let heights = (0..points(cells)).map(height).collect();
                let mut recipe = Recipe::new(name, cells, heights);
                let ground = |n| (n % 2 == 0).then_some(Ground::Boost);
                recipe.grounds = Some((1, (0..fields(cells)).map(ground).collect()));
                let began = Instant::now();
                let lifted = recipe.make(&library.catalog, &read);
                all.push((began.elapsed(), name, jagged));
                if let Ok(l) = lifted {
                    made += 1;
                    for s in l.ground.iter().chain(&l.raised) {
                        sums = sums.wrapping_mul(31).wrapping_add(u64::from(s.sum()[0]));
                    }
                }
            }
        }
    }
    all.sort_unstable();
    let whole: Duration = all.iter().map(|a| a.0).sum();
    println!(
        "{} recipes, {made} made ({sums:x}), in {whole:?}; the longest: {:?}",
        all.len(),
        &all[all.len() - 3..]
    );
    assert!(made > 100);
}
