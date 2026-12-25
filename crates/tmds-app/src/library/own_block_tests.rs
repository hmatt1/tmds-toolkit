//! Blocks of one's own in the whole app (`docs/studio/own-blocks.md` 8): a `.tmdsblock` is dropped, used, driven on and stored, and the next time its drives find it again.

use std::sync::Arc;

use tmds_core::blocks::lift::Kind;
use tmds_core::blocks::{BlockFile, BlockId, BlockName, Look, OwnBlock, Part, Recipe};
use tmds_core::pieces::{Catalog, Environment};

use super::*;
use crate::library::index::{BLOCK, Index, MAX_BLOCK, MAX_BLOCKS, OTHER};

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
    fn add(&mut self, name: &str, bytes: &[u8]) {
        let folder = Folder::new("own-blocks");
        let path = folder.0.join(name);
        std::fs::write(&path, bytes).expect("a temporary file");
        self.open(&path);
        self.rest();
    }

    fn use_it(&mut self, file: &BlockFile) {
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
        "It was driven on Stadium A1 with a block in place of sta/0x02 that is in the recycle bin.",
    );
    assert!(a.sees("Open the recycle bin"));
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
    let meant = a.blocks()[0].meant();
    a.app.keep_block(&second, Some(&meant)).expect("room");
    a.rest();
    let all = a.blocks();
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

/// An older version has made the list anew and calls it a file; the list says too little of it; and with all blocks together it is too much.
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

    let mut index = Index::default();
    for n in 0..9 {
        let new = crate::library::index::NewItem {
            kind: BLOCK,
            name: format!("{n}"),
            file: format!("{n}").repeat(40),
            len: MAX_BLOCK,
            source: None,
            ghost: None,
            block: None,
            on: None,
            look: None,
            from: None,
            by_itself: false,
        };
        index
            .make(&Edit::Keep(new), 1)
            .unwrap_or_else(|e| panic!("{e:?}"));
    }
    assert!(index.blocks_len() > MAX_BLOCKS);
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
