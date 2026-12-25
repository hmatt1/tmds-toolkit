//! Blocks of one's own in the whole app (`docs/studio/own-blocks.md` 8): a `.tmdsblock` is dropped, used, driven on and stored, and the next time its drives find it again.

use std::sync::Arc;

use tmds_core::blocks::lift::Kind;
use tmds_core::blocks::{BlockFile, BlockId, BlockName, Look, OwnBlock, Part, Recipe};
use tmds_core::pieces::{Catalog, Environment};

use super::*;
use crate::library::block_facts::BlockFacts;
use crate::library::bundle::{self, Bundle};
use crate::library::index::{BLOCK, Index, MAX_BLOCK, OTHER};
use crate::library::rules;

/// The plain straight, lifted to a hill so high, as the block editor hands it over: shapes and recipe, and no look.
pub fn hill(name: &str, id: u8, centimetres: i16) -> BlockFile {
    lifted(name, id, 0x02, centimetres)
}

fn lifted(name: &str, id: u8, block: u8, centimetres: i16) -> BlockFile {
    let made = rom().with_views(|rom, vfs| {
        let catalog = Catalog::from_rom(rom, vfs).expect("the catalog");
        let environment = Environment::Stadium;
        let base = BlockName {
            environment,
            id: block,
        };
        let piece = &catalog.env(environment).pieces[&block];
        let size = catalog.shape(piece).expect("its size").size;
        let cells = [size[0], size[2]];
        let mut ready = Kind::Hill.usual(1);
        ready.height = centimetres;
        let mut recipe = Recipe::new(base, cells, ready.heights(cells));
        let read = |p: &str| {
            vfs.read_path(p)
                .map(|b| b.into_owned())
                .map_err(|e| e.to_string())
        };
        let lifted = recipe.make(&catalog, &read).expect("a hill");
        recipe.note(&lifted);
        let part = |shape| Part {
            shape,
            ..Part::default()
        };
        let own = OwnBlock {
            environment,
            stands_for: block,
            ground: part(lifted.ground),
            raised: part(lifted.raised),
        };
        let mut file = BlockFile::new(own, BlockId([id; 8]), name, size);
        let from = tmds_core::blocks::Thing::Block(base);
        file.made_from.add(from, true, false);
        file.set_recipe(&recipe);
        file
    });
    made.expect("the game")
}

/// A red square of 32 x 32 m, 1 m above the ground, seen from above, as a stranger's `.glb`.
fn red_square() -> Vec<u8> {
    let corners: [[f32; 3]; 4] = [
        [-16.0, 1.0, -16.0],
        [-16.0, 1.0, 16.0],
        [16.0, 1.0, 16.0],
        [16.0, 1.0, -16.0],
    ];
    let bin = corners.iter().flatten().flat_map(|v| v.to_le_bytes());
    let list = [0u16, 1, 2, 0, 2, 3];
    let bin: Vec<u8> = bin
        .chain(list.iter().flat_map(|v| v.to_le_bytes()))
        .collect();
    let d = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "Square", "mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
        "materials": [{"name": "red", "pbrMetallicRoughness": {"baseColorFactor": [1, 0, 0, 1]}}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-16, 1, -16], "max": [16, 1, 16]},
            {"bufferView": 1, "componentType": 5123, "count": 6, "type": "SCALAR"},
        ],
        "bufferViews": [{"buffer": 0, "byteLength": 48}, {"buffer": 0, "byteOffset": 48, "byteLength": 12}],
        "buffers": [{"byteLength": bin.len()}],
    });
    let mut text = d.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
    for (kind, part) in [(b"JSON", &text), (b"BIN\0", &bin)] {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(kind);
        out.extend(part);
    }
    out
}

impl App {
    /// As somebody drops it.
    pub(super) fn add(&mut self, name: &str, bytes: &[u8]) {
        let folder = Folder::new("own-blocks");
        let path = folder.0.join(name);
        std::fs::write(&path, bytes).expect("a temporary file");
        self.open(&path);
        self.rest();
    }

    fn keep_block(&mut self, file: &BlockFile) {
        self.app.keep_block(file, None).expect("room");
        self.rest();
        self.app.desk.notices.clear();
    }

    /// Drives on it, and leaves the game's track open.
    pub(super) fn drive_on(&mut self, file: &BlockFile, steps: usize) -> Item {
        let before = self.items().len();
        self.use_it(file);
        self.drive(steps);
        self.press("Take it away");
        self.rest();
        assert_eq!(self.items().len(), before + 1);
        self.app.desk.notices.clear();
        self.items().pop().expect("a drive")
    }

    fn old_blocks(&self) -> Vec<Item> {
        self.blocks().into_iter().filter(Item::is_in_bin).collect()
    }

    fn move_away(&mut self, id: &str) {
        let thing = pages::Thing::Stored(id.to_owned());
        self.app
            .act(&pages::Act::Remove(thing), &self.w.ctx.clone());
        self.rest();
        self.app.desk.notices.clear();
    }

    /// The question before these go for good. It is not answered.
    fn asked(&mut self, items: &[&Item]) -> String {
        let all = items.iter().map(|i| i.meant()).collect();
        self.app
            .act(&pages::Act::AskDelete(all), &self.w.ctx.clone());
        self.turns(2);
        let text = self
            .app
            .desk
            .notices
            .last()
            .expect("a question")
            .text
            .clone();
        self.app.desk.notices.clear();
        text
    }

    pub(super) fn use_it(&mut self, file: &BlockFile) {
        self.add("a.tmdsblock", &file.write().expect("a file"));
        self.press("Use it on a track");
        self.rest();
    }

    fn blocks(&self) -> Vec<Item> {
        let index = self.app.desk.library.index();
        let all = index.into_iter().flat_map(|i| &i.items);
        all.filter(|i| i.own_kind() == BLOCK).cloned().collect()
    }

    /// Keeps the block that is open as a single file.
    fn keep_it(&mut self) {
        self.press("Keep it");
        self.rest();
    }
}

/// The whole way: dropped, seen, driven on, stored; and the next time the drive finds its block.
#[test]
#[ignore = "needs TMDS_ROM"]
fn somebody_drives_on_a_shape_of_their_own() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let games = a.open_race();
    assert_eq!(games, "sta/practice/0");
    let file = hill("Small hill", 1, 100);
    a.add("small.tmdsblock", &file.write().expect("a file"));
    for says in [
        "Small hill",
        "you see it and drive on it",
        "the game's block, lifted",
        "for your own computer, not for giving away",
    ] {
        a.says(says);
    }
    a.keep_it();
    a.says("stored");
    assert_eq!(a.blocks()[0].name, "Small hill");
    a.press("Use it on a track");
    a.rest();
    assert_eq!(a.view(), "Tracks");
    a.says("\"Small hill\" is here ");
    a.says("You drive on it.");
    a.says("With \"Small hill\" in place of sta/0x02");

    // It is another track, by the same rule as everywhere: no medals of the game, and a name by its layout.
    let own = a.open_race();
    assert!(own.starts_with("own/race/stadium/"), "{own}");
    let medals = |a: &App| {
        let studio = a.app.host.studio();
        let s = studio.read();
        let ghosts = s.race.iter().flat_map(|r| &r.ghosts);
        ghosts
            .filter(|g| matches!(g.key, GhostKey::Medal(_)))
            .count()
    };
    assert_eq!(medals(&a), 0);
    a.drive(420);
    let on_the_hill = a.items();
    assert_eq!(on_the_hill.len(), 1);
    assert_eq!(on_the_hill[0].on.as_deref(), Some(own.as_str()));
    let facts = on_the_hill[0].ghost.as_ref().expect("facts");
    let on = facts.own.as_ref().expect("its blocks");
    assert_eq!(on.blocks.len(), 1);
    assert!(
        a.blocks()[0]
            .block
            .as_ref()
            .expect("facts")
            .is_of(&on.blocks[0])
    );

    // Away with it: the game's track, with its medals, and without this drive.
    a.press("Take it away");
    a.rest();
    assert_eq!((a.open_race(), medals(&a)), (games.clone(), 3));
    assert!(a.names_there().is_empty(), "never on the game's track");
    a.drive(420);
    let both = a.items();
    assert_eq!(both[1].on.as_deref(), Some(games.as_str()));
    assert!(both[1].ghost.as_ref().expect("facts").own.is_none());
    a.go_to_library();
    a.says("Stadium A1 with your block \"Small hill\"");
    drop(a);

    // The next visit. The game's track is open; the drive is one click away, with its block.
    let mut a = with_game(&memory);
    assert_eq!(a.open_race(), games);
    a.app.watch(&on_the_hill[0].file);
    a.rest();
    assert_eq!(a.open_race(), own);
    assert_eq!(a.watched().as_deref(), Some("Drive 1"));
    assert_eq!(a.names_there(), ["Drive 1"]);

    drop(a);

    // Its block is in the bin: that is said, and leads there.
    let mut a = with_game(&memory);
    let block = a.blocks()[0].clone();
    a.app.act(
        &pages::Act::Remove(pages::Thing::Stored(block.id.clone())),
        &a.w.ctx.clone(),
    );
    a.rest();
    a.app.desk.notices.clear();
    a.app.watch(&on_the_hill[0].file);
    a.turns(3);
    a.says(
        "It was driven on Stadium A1 with your block \"Small hill\", which is in the recycle bin.",
    );
    assert!(a.sees("Put it back and watch"));
    // For good: the drives on it are named.
    let block = a.blocks()[0].clone();
    a.app.act(
        &pages::Act::AskDelete(vec![block.meant()]),
        &a.w.ctx.clone(),
    );
    a.turns(2);
    a.says("1 drive was made on it. It stays in your library, but can't be watched without that block.");
    a.press("Delete it for good");
    a.rest();
    a.app.desk.notices.clear();
    a.app.watch(&on_the_hill[0].file);
    a.turns(3);
    a.says("with a block in place of sta/0x02 that isn't in your library.");
}

/// What a car meets is what the file says, and nothing else: the same steps bring it elsewhere than on the game's straight, and the drive's fingerprint is the track's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_hill_is_felt_and_named() {
    let mut a = with_game(&Memory::default());
    // It begins with a plain straight.
    a.track("sta/hard/2");
    let highest = |a: &mut App| {
        a.call("drive.start", json!({}));
        a.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        a.call("drive.hold", json!({ "accelerate": true }));
        let mut all = Vec::new();
        for _ in 0..70 {
            a.call("drive.step", json!({ "steps": 9 }));
            let studio = a.app.host.studio();
            let s = studio.read();
            all.push(s.drive.wheel().expect("the wheel").position());
        }
        let print = {
            let studio = a.app.host.studio();
            let s = studio.read();
            let world = s.drive.wheel().expect("the wheel").world().clone();
            world.track.id.as_ref().expect("an id").layout.fingerprint()
        };
        a.call("drive.stop", json!({ "keep": false }));
        a.rest();
        (all, print)
    };
    let (flat, games) = highest(&mut a);
    a.use_it(&hill("Hill", 2, 150));
    let (hilly, own) = highest(&mut a);
    // At the same step: until the first of these blocks both are at the same place.
    let mut both = hilly.iter().zip(&flat);
    let same = both.clone().take_while(|(a, b)| a == b).count();
    let up = both.by_ref().skip(same).map(|(a, b)| a[1] - b[1]);
    let up = up.take(12).fold(f32::MIN, f32::max);
    println!("SAY the same for {same} of 70 places, then up to {up:.2} m higher");
    assert!(same > 20 && up > 1.0, "{same} {up}");
    assert_ne!(games, own);
    // The name of the race is the ground that was driven on.
    let name = a.open_race();
    let digits: String = own.iter().map(|b| format!("{b:02x}")).collect();
    assert!(name.ends_with(&digits), "{name} {digits}");
}

/// Only one block at a time, and the last one counts; a puzzle keeps the game's; a look alone changes no track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_a_track_wears() {
    let mut a = with_game(&Memory::default());
    a.use_it(&hill("One", 1, 100));
    let one = a.open_race();
    a.use_it(&hill("Two", 2, 200));
    let two = a.open_race();
    assert!(one != two && two.starts_with("own/race/"), "{one} {two}");
    // The same shapes are the same track, whatever they are called.
    a.use_it(&hill("Another name", 3, 100));
    assert_eq!(a.open_race(), one);

    // Without a shape it is the game's track, with all that it has.
    let bare = hill("Bare", 4, 100);
    let mut looks = bare.clone();
    let look = || Part {
        look: Some(Look::new(&red_square())),
        ..Part::default()
    };
    looks.block = Arc::new(OwnBlock {
        ground: look(),
        raised: look(),
        ..OwnBlock::clone(&bare.block)
    });
    a.use_it(&looks);
    assert_eq!(a.open_race(), "sta/practice/0");
    a.says("Only its look is new.");

    // On the next track it is there as well, and on a puzzle nobody can drive on it yet.
    a.use_it(&hill("One", 1, 100));
    a.track("sta/practice/2");
    assert!(a.open_race().starts_with("own/race/"), "{}", a.open_race());
    let puzzle = (0..15).find_map(|n| {
        let name = format!(
            "puz/{}/{}",
            ["practice", "easy", "medium", "hard", "extreme"][n / 3],
            n % 3
        );
        a.track(&name);
        assert_eq!(a.open_race(), name, "never another track");
        a.w.text
            .contains("On a puzzle nobody can drive on a block of their own yet")
            .then_some(name)
    });
    println!("SAY puzzle: {puzzle:?}");
    assert!(puzzle.is_some());
    a.press("Take it away");
    a.rest();
}

/// Its name, the bin, the next version, and what is too large. What a drive needs does not go.
#[test]
#[ignore = "needs TMDS_ROM"]
fn blocks_are_stored_like_everything_else() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let first = hill("Hill", 1, 100);
    a.add("x.tmdsblock", &first.write().expect("a file"));
    a.keep_it();
    // Another one with the same name.
    a.add(
        "y.tmdsblock",
        &hill("Hill", 2, 120).write().expect("a file"),
    );
    a.keep_it();
    let names = |a: &App| -> Vec<String> { a.blocks().into_iter().map(|i| i.name).collect() };
    assert_eq!(names(&a), ["Hill", "Hill 2"]);
    a.go_to_library();
    a.says("Block · ");

    // Its next version takes its place, and nothing is left of the last one: no drive needs it.
    let next = |of: &BlockFile, by: i16| {
        let mut new = hill("Hill", 1, by);
        new.revision = of.revision + 1;
        new
    };
    let second = next(&first, 130);
    let (id, file) = a.blocks()[0].meant();
    let name = "Mine".to_owned();
    a.app
        .desk
        .library
        .change(Edit::Rename { id, file, name }, None);
    a.rest();
    let meant = a.blocks()[0].meant();
    let called = a.app.keep_block(&second, Some(&meant)).expect("room");
    a.rest();
    let all = a.blocks();
    assert_eq!((called.as_str(), all[0].name.as_str()), ("Mine", "Mine"));
    assert_eq!(all.len(), 2);
    assert_eq!(
        (
            all[0].id.as_str(),
            all[0].block.as_ref().map(|b| b.revision)
        ),
        (meant.0.as_str(), Some(2))
    );
    // With a drive on it the last one goes into the bin.
    a.use_it(&second);
    a.drive(200);
    let meant = a.blocks()[0].meant();
    a.app
        .keep_block(&next(&second, 140), Some(&meant))
        .expect("room");
    a.rest();
    let all = a.blocks();
    let binned: Vec<&Item> = all.iter().filter(|i| i.is_in_bin()).collect();
    assert_eq!((all.len(), binned.len()), (3, 1));
    assert_eq!(binned[0].block.as_ref().map(|b| b.revision), Some(2));
    // And out of there the drive can be watched again.
    let drive = a.items()[0].file.clone();
    let back = binned[0].meant();
    a.app
        .act(&pages::Act::PutBack(vec![back]), &a.w.ctx.clone());
    a.rest();
    a.app.desk.notices.clear();
    a.press("Take it away");
    a.rest();
    a.app.watch(&drive);
    a.rest();
    assert_eq!(a.watched().as_deref(), Some("Drive 1"));

    // A large one is opened and used, and is not stored.
    let mut large = hill("Large", 9, 100);
    let mut glb = b"glTF\x02\0\0\0".to_vec();
    glb.resize(MAX_BLOCK as usize, 0);
    let len = (glb.len() as u32).to_le_bytes();
    glb[8..12].copy_from_slice(&len);
    Arc::make_mut(&mut large.block).ground.look = Look::read(&glb);
    let why = a.app.keep_block(&large, None).expect_err("too large");
    assert!(why.contains("up to 8 MB can be stored"), "{why}");
}

/// An older version has made the list anew and calls it a file, or the list says too little of it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_known_by_its_contents() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.add(
        "x.tmdsblock",
        &hill("Hill", 1, 100).write().expect("a file"),
    );
    a.keep_it();
    drop(a);
    let change = |f: &dyn Fn(&mut Json)| {
        let mut m = memory.0.lock().expect("the memory");
        let index = m.index.as_mut().expect("a list");
        let mut v: Json = serde_json::from_slice(&index.to_json()).expect("JSON");
        let items = v["items"].as_array_mut().expect("things");
        let block = items.iter_mut().find(|i| i["kind"] == BLOCK).expect("it");
        f(block);
        *index = Index::parse(&serde_json::to_vec(&v).expect("JSON"))
            .unwrap_or_else(|e| panic!("{e:?}"));
    };
    change(&|i| {
        i["kind"] = OTHER.into();
        i["name"] = "A file".into();
        i.as_object_mut().expect("a thing").remove("block");
    });
    let mut a = with_game(&memory);
    a.rest();
    let all = a.blocks();
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].name.as_str(), all[0].block.is_some()),
        ("Hill", true)
    );
    // What a newer version has written there does not cost the list.
    drop(a);
    change(&|i| i["block"] = json!([7]));
    let a = with_game(&memory);
    assert_eq!(a.blocks().len(), 1);
}

/// The fingerprint in a drive's file is the one that the track has by its layout.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_friends_drive_finds_the_block_too() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let file = hill("Hill", 1, 100);
    a.use_it(&file);
    a.drive(250);
    let own = a.open_race();
    let kept = a.items()[0].clone();
    let bytes = {
        let m = memory.0.lock().expect("the memory");
        m.files.get(&kept.file).expect("its file").clone()
    };
    drop(a);
    // Somebody else has the block, and gets the drive as a file.
    let elsewhere = Memory::default();
    let mut b = with_game(&elsewhere);
    b.add("theirs.bin", &bytes);
    b.says(
        "It was driven on Stadium A1 with a block in place of sta/0x02 that isn't in your library.",
    );
    b.app.desk.notices.clear();
    b.add("x.tmdsblock", &file.write().expect("a file"));
    b.keep_it();
    b.app.watch(&kept.file);
    b.rest();
    assert_eq!(b.open_race(), own);
    assert_eq!(b.names_there().len(), 1);
}

/// A flat square with a hole, made up: nothing of the game is in it.
pub fn made_up(name: &str, id: u8) -> BlockFile {
    let corners: Vec<[i32; 3]> = (0..9)
        .map(|n| [n / 3 * 40_000 - 40_000, 100 * n, n % 3 * 40_000 - 40_000])
        .collect();
    let quads = [0u32, 1, 3, 4].into_iter();
    let triangles: Vec<([u32; 3], i16)> = quads
        .flat_map(|a| [([a, a + 1, a + 4], 0), ([a, a + 4, a + 3], 0)])
        .collect();
    let (shape, _) = tmds_core::blocks::Shape::build(&corners, &triangles, None).expect("a shape");
    let own = OwnBlock {
        environment: Environment::Stadium,
        stands_for: 0x02,
        ground: Part {
            shape: Some(shape),
            ..Part::default()
        },
        raised: Part::default(),
    };
    BlockFile::new(own, BlockId([id; 8]), name, [1; 3])
}

/// The first published version of the library renames this drive, and writes the whole list for that.
fn by_an_old_tab(memory: &Memory, drive: &Item) {
    use crate::library::live::index as old;
    let mut m = memory.0.lock().expect("the memory");
    let index = m.index.as_mut().expect("a list");
    let list = old::Index::parse(&index.to_json());
    let mut list = list.unwrap_or_else(|e| panic!("{e:?}"));
    let (id, file) = drive.meant();
    let name = "Mine".into();
    list.apply(&old::Edit::Rename { id, file, name }, 3)
        .unwrap_or_else(|e| panic!("{e:?}"));
    *index = Index::parse(&list.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
    let facts = index.items.iter().find_map(|i| i.ghost.as_ref());
    let facts = facts.expect("facts");
    assert!(facts.own.is_none() && facts.kind.is_none() && facts.track.is_some());
}

/// The version that is live, as an old tab, writes the list anew: it knows neither blocks nor rules of a drive. The next visit reads that out of the drives' files again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_old_tab_costs_no_drive_its_block() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let file = hill("Hill", 1, 100);
    a.keep_block(&file);
    let drive = a.drive_on(&file, 250);
    let own = drive.on.clone().expect("its track");
    drop(a);
    by_an_old_tab(&memory, &drive);
    let mut a = with_game(&memory);
    a.rest();
    let now = a.items()[0].clone();
    assert_eq!((now.name.as_str(), &now.ghost), ("Mine", &drive.ghost));
    let block = a.blocks()[0].clone();
    let asked = a.asked(&[&block]);
    assert!(asked.contains("1 drive was made on it."), "{asked}");
    a.app.watch(&drive.file);
    a.rest();
    assert_eq!((a.open_race(), a.watched().as_deref()), (own, Some("Mine")));
}

/// What of the game is in a block does not leave by itself in a file for others, and what nobody can say is named. The names inside of a look are on the block's page.
#[test]
#[ignore = "needs TMDS_ROM"]
fn blocks_made_from_the_games_are_not_exported() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.keep_block(&hill("Theirs", 1, 100));
    a.keep_block(&made_up("Mine", 2));
    let mut looks = made_up("Unsure", 3);
    Arc::make_mut(&mut looks.block).ground.look = Some(Look::new(&red_square()));
    a.add("x.tmdsblock", &looks.write().expect("a file"));
    a.says("Names inside of its look, which everybody can read who gets the file: Square, red.");
    a.says("a photo often says where and when it was taken");
    // And before anybody drives: what is seen is a metre above the road.
    a.says("On the ground: the car sinks up to 1.0 m into what is seen");
    a.says("Nobody can say here whether something of the game is in it.");
    a.keep_it();
    let said: Vec<_> = a
        .blocks()
        .into_iter()
        .map(|i| i.block.and_then(|b| b.of_the_game))
        .collect();
    assert_eq!(
        said.iter().flatten().collect::<Vec<_>>(),
        ["yes", "nothing_found", "nobody_can_say"]
    );
    let export = |a: &mut App, game, blocks| {
        a.app.desk.notices.clear();
        let what = pages::Export {
            saves: true,
            game,
            blocks,
        };
        a.app.act(&pages::Act::Export(what), &a.w.ctx.clone());
        a.turn_until("the file", |a| !a.app.desk.saver.saved.is_empty());
        let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
        let back = Bundle::read(zip).unwrap_or_else(|e| panic!("{e:?}"));
        let things = back.things.iter().filter(|t| t.new.kind == BLOCK);
        things.map(|t| t.new.name.clone()).collect::<Vec<_>>()
    };
    a.go_to_library();
    a.press("Export my library…");
    a.turns(3);
    for says in [
        "1 block is left out: something of the game is in it, and that must not be passed on.",
        "Nobody can say whether something of the game is in \"Unsure\".",
        "names that somebody has given to objects",
    ] {
        a.says(says);
    }
    a.press("Blocks with something of the game in them");
    a.turns(3);
    a.says("For yourself only: they must not be passed on.");
    a.press("Not now");
    assert_eq!(export(&mut a, false, false), ["Mine", "Unsure"]);
    a.turns(3);
    a.says("1 block is left out");
    assert_eq!(export(&mut a, false, true), ["Theirs", "Mine", "Unsure"]);
    assert_eq!(export(&mut a, true, false).len(), 3);

    // A list that does not say it: that is found out as soon as the game is there.
    drop(a);
    {
        let mut m = memory.0.lock().expect("the memory");
        let index = m.index.as_mut().expect("a list");
        for i in &mut index.items {
            if let Some(b) = &mut i.block {
                b.of_the_game = None;
            }
        }
    }
    let mut a = with_game(&memory);
    a.rest();
    assert_eq!(export(&mut a, false, false), ["Mine", "Unsure"]);
}

/// A library that comes as a file keeps to the same room as everything else, and says what it has left out. A large one that is there already is known for what it is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn large_blocks_do_not_come_in_by_a_library() {
    let mut large = hill("Large", 9, 100);
    let mut glb = b"glTF\x02\0\0\0".to_vec();
    glb.resize(MAX_BLOCK as usize, 0);
    let len = (glb.len() as u32).to_le_bytes();
    glb[8..12].copy_from_slice(&len);
    Arc::make_mut(&mut large.block).ground.look = Look::read(&glb);
    let (large, small) = (
        large.write().expect("a file"),
        hill("Small", 1, 100).write().expect("a file"),
    );
    let mut index = Index::default();
    let mut files = Vec::new();
    for bytes in [&large, &small] {
        let file = sha1_smol::Sha1::from(bytes).digest().to_string();
        let mut new = rules::recognise(&file, bytes);
        // The list is a stranger's: nobody has asked for the room there.
        let len = std::mem::replace(&mut new.len, 5);
        index
            .make(&Edit::Keep(new), 1)
            .unwrap_or_else(|e| panic!("{e:?}"));
        index.items.last_mut().expect("it").len = len;
        files.push((file, bytes.clone()));
    }
    let zip = bundle::write(&index, &files).expect("it fits");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.add("library.zip", &zip);
    a.says("1 block was left out: a block can have 8 MB, and all together 64 MB, those in the recycle bin included.");
    assert_eq!(a.blocks().len(), 1);
    drop(a);

    // An older version has made the list anew, with the large one in it.
    {
        let mut m = memory.0.lock().expect("the memory");
        let list = m.index.as_mut().expect("a list");
        let mut item = index.items[0].clone();
        (item.id, item.kind, item.name, item.block) =
            ("f99".into(), OTHER.into(), "A file".into(), None);
        list.items.push(item);
        m.files.insert(files[0].0.clone(), large);
    }
    let mut a = with_game(&memory);
    a.rest();
    assert_eq!(a.blocks().len(), 2);
}

/// Before blocks go for good it is said which drives lose them: also for several at once, also for drives in the bin, and not if another block has the same shapes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn whoever_deletes_blocks_hears_of_their_drives() {
    let mut a = with_game(&Memory::default());
    let (one, two) = (hill("One", 1, 100), hill("Two", 2, 200));
    a.keep_block(&one);
    a.keep_block(&two);
    a.keep_block(&hill("Three", 3, 300));
    a.drive_on(&one, 200);
    a.drive_on(&one, 230);
    let third = a.drive_on(&two, 200);
    a.move_away(&third.id);
    let b = a.blocks();
    let binned = a
        .app
        .desk
        .library
        .index()
        .expect("a list")
        .entry(&third.id)
        .expect("it")
        .clone();
    for (items, says) in [
        (
            vec![&b[0]],
            " 2 drives were made on it. They stay in your library, but can't be watched without that block.",
        ),
        (
            vec![&b[1]],
            " 1 drive in the recycle bin was made on it. It stays there, but can't be watched without that block.",
        ),
        (
            vec![&b[0], &b[1]],
            " 3 drives were made on the blocks among them, 1 of them in the recycle bin. They stay, but can't be watched without those blocks.",
        ),
        // It goes with it.
        (vec![&b[1], &binned], ""),
        (vec![&b[2]], ""),
    ] {
        let asked = a.asked(&items);
        assert_eq!(asked.contains("made on"), !says.is_empty(), "{asked}");
        assert!(asked.contains(says), "{asked}");
    }
    // The same shapes under another name.
    a.keep_block(&hill("One again", 4, 100));
    let asked = a.asked(&[&b[0]]);
    assert!(!asked.contains("made on"), "{asked}");
}

/// A drive that names no raised shape was not made on any block with this ground: with a raised one it is another track where raised ones stand.
#[test]
#[ignore = "needs TMDS_ROM"]
fn only_the_layout_tells_which_block_it_was() {
    let mut a = with_game(&Memory::default());
    let both = hill("Both", 1, 100);
    let mut ground = both.clone();
    (ground.id, ground.name) = (BlockId([2; 8]), "Ground only".into());
    Arc::make_mut(&mut ground.block).raised = Part::default();
    // Here it stands on the ground and raised.
    a.track("sta/practice/2");
    let drive = a.drive_on(&ground, 250);
    let own = drive.on.clone().expect("its track");
    a.keep_block(&both);
    a.app.watch(&drive.file);
    a.rest();
    assert_eq!(a.open_race(), "sta/practice/2", "never on another ground");
    a.says(
        "It was driven on Stadium A3 with a block in place of sta/0x02 that isn't in your library.",
    );
    a.app.desk.notices.clear();
    a.keep_block(&ground);
    a.app.watch(&drive.file);
    a.rest();
    assert_eq!(a.open_race(), own);
    a.says("With \"Ground only\" in place of sta/0x02");
}

/// The next version of a block, while drives on the last one are in the bin, or only open. And what "Put all back" calls the last one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_last_version_stays_as_long_as_a_drive_needs_it() {
    let next = |n: u32, by: i16| {
        let mut new = hill("Hill", 1, by);
        new.revision = n;
        new
    };
    for is_open in [false, true] {
        let memory = Memory::default();
        let mut a = match is_open {
            // Drives are only open there.
            true => without_the_box(&memory),
            false => with_game(&memory),
        };
        let first = next(1, 100);
        a.keep_block(&first);
        if is_open {
            a.use_it(&first);
            a.drive(200);
            a.press("Take it away");
            a.rest();
            assert!(a.items().is_empty(), "on no list");
        } else {
            let drive = a.drive_on(&first, 200);
            a.move_away(&drive.id);
        }
        let meant = a.blocks()[0].meant();
        a.app.keep_block(&next(2, 120), Some(&meant)).expect("room");
        a.rest();
        assert_eq!(a.old_blocks().len(), 1, "open: {is_open}");
        if is_open {
            continue;
        }
        a.app.act(&pages::Act::OpenBin, &a.w.ctx.clone());
        a.turns(2);
        a.press("Put all back");
        a.rest();
        a.says("1 older version of a block stays in the recycle bin.");
        assert!(!a.w.text.contains("version of a save"));
    }
}

/// Two clicks, one right after the other: the second counts, and its drive is on its own block.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_last_click_counts() {
    let mut a = with_game(&Memory::default());
    let (one, two) = (hill("One", 1, 100), hill("Two", 2, 200));
    a.keep_block(&one);
    a.keep_block(&two);
    let drives = [a.drive_on(&one, 200), a.drive_on(&two, 200)];
    for [first, second] in [[0, 1], [1, 0]] {
        a.app.watch(&drives[first].file);
        a.app.watch(&drives[second].file);
        a.rest();
        assert_eq!(Some(a.open_race()), drives[second].on);
        a.says(&format!(
            "With \"{}\" in place of sta/0x02",
            ["One", "Two"][second]
        ));
        a.press("Take it away");
        a.rest();
        a.app.desk.notices.clear();
    }
}

/// What an old tab has dropped cannot be stored again: that is tried once for each list, and not without end. It comes as soon as anything can be stored.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_cannot_be_learnt_is_left_until_there_is_room() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let first = hill("Hill", 1, 100);
    a.keep_block(&first);
    let drive = a.drive_on(&first, 250);
    drop(a);
    by_an_old_tab(&memory, &drive);
    for why in [
        Trouble::Full,
        Trouble::TooMany,
        Trouble::Busy,
        Trouble::Refused,
    ] {
        memory.0.lock().expect("the memory").on_forget = Some(why);
        let mut a = with_game(&memory);
        a.rest();
        let own = |a: &App| a.items()[0].ghost.as_ref().expect("facts").own.clone();
        assert!(own(&a).is_none(), "it cannot be stored");
        let lists = a.app.desk.library.lists;
        for _ in 0..20 {
            a.turns(10);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let more = a.app.desk.library.lists - lists;
        println!("SAY {why:?}: {lists} lists until it rested, then {more} more");
        assert!(lists < 12 && more == 0, "{why:?}: {lists}, then {more}");
        // This window knows it all the same: the block is not taken away from under the drive.
        let mut next = hill("Hill", 1, 140);
        next.revision = 2;
        let meant = a.blocks()[0].meant();
        let block = a.blocks()[0].clone();
        assert!(
            a.app
                .is_needed_here(&block, Some(&BlockFacts::of(&next, None)))
        );
        // There is room again: anything that is stored brings it along.
        memory.0.lock().expect("the memory").on_forget = None;
        let (id, file) = meant;
        let name = "Again".to_owned();
        a.app
            .desk
            .library
            .change(Edit::Rename { id, file, name }, None);
        a.rest();
        let is_there = own(&a);
        // A storage that has refused once is not asked again before the next visit.
        assert!(is_there.is_some() || why == Trouble::Refused, "{why:?}");
        drop(a);
        by_an_old_tab_again(&memory, &drive);
    }
}

/// As [`by_an_old_tab`], whatever it is called by now.
fn by_an_old_tab_again(memory: &Memory, drive: &Item) {
    let there = {
        let m = memory.0.lock().expect("the memory");
        let index = m.index.as_ref().expect("a list");
        index.item(&drive.id).expect("the drive").clone()
    };
    by_an_old_tab(memory, &there);
}

/// A drive that was added by the version before blocks: its list says by which rules it was driven, and nothing of its block. It is read once in a visit, and one that has no block either.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_added_by_the_version_before_finds_its_block() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let file = hill("Hill", 1, 100);
    a.keep_block(&file);
    let drive = a.drive_on(&file, 250);
    a.drive(250);
    drop(a);
    let strip = || {
        let mut m = memory.0.lock().expect("the memory");
        let items = &mut m.index.as_mut().expect("a list").items;
        let facts: Vec<_> = items.iter_mut().filter_map(|i| i.ghost.as_mut()).collect();
        for (n, f) in facts.into_iter().enumerate() {
            f.own = None;
            assert!(f.kind.is_some());
            if n == 1 {
                // On a track that nobody has any more. Its file knows of no block.
                f.track = Some(crate::library::ghost::Print([9; 20]));
            }
        }
    };
    strip();
    let mut a = with_game(&memory);
    a.rest();
    assert_eq!(a.items()[0].ghost, drive.ghost);
    assert!(
        a.app.desk.links.known.contains_key(&a.items()[1].file),
        "read"
    );
    let before = a.app.desk.library.lists;
    a.turns(50);
    assert!(
        a.is_idle() && a.app.desk.library.lists == before,
        "and not again"
    );
    a.app.watch(&drive.file);
    a.rest();
    assert_eq!(Some(a.open_race()), drive.on);
}

/// An older version has made the list anew and calls a block a file. Without the game nobody has looked at it: it is named, and its own bytes decide whether it goes out.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_that_is_called_a_file_is_not_given_away() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.keep_block(&hill("Theirs", 1, 100));
    drop(a);
    {
        let mut m = memory.0.lock().expect("the memory");
        let index = m.index.as_mut().expect("a list");
        index.items.retain(|i| i.kind == BLOCK);
        let i = &mut index.items[0];
        (i.kind, i.name, i.block) = (OTHER.into(), "A file".into(), None);
    }
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.load();
    assert!(a.app.desk.game.is_none());
    a.app.desk.page = Page::Library;
    a.turns(3);
    a.press("Export my library\u{2026}");
    a.turns(3);
    a.says("Nobody can say whether something of the game is in \"A file\".");
    a.press("Not now");
    for is_for_oneself in [false, true] {
        a.app.desk.notices.clear();
        let what = pages::Export {
            saves: true,
            game: false,
            blocks: is_for_oneself,
        };
        a.app.act(&pages::Act::Export(what), &a.w.ctx.clone());
        a.turn_until("the file", |a| !a.app.desk.saver.saved.is_empty());
        let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
        let back = Bundle::read(zip).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(back.things.len(), usize::from(is_for_oneself));
        a.turns(3);
        assert_eq!(
            a.w.text
                .contains("1 block is left out: something of the game is in it"),
            !is_for_oneself
        );
        assert!(!a.w.text.contains("could not be read"), "{}", a.w.text);
    }
}
