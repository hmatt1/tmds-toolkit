//! Blocks out of the block editor in the whole app: stored by themselves, opened again out of their file, and nobody's work lost.

use std::rc::Rc;

use tmds_core::blocks::{BlockFile, BlockId, BlockName};
use tmds_session::own_blocks::{BlockKept, LeftBlock, MadeBlock, OnTheDs};

use super::own_block_tests::hill;
use super::*;
use crate::library::index::{BLOCK, Meant};
use crate::library::left_tracks::Left as _;
use crate::library::made_looks::MadeLooks;

/// One second, and a little more: the rest after which a block is stored.
const REST: std::time::Duration = std::time::Duration::from_millis(1100);

impl App {
    fn wait_a_second(&mut self) {
        std::thread::sleep(REST);
        self.rest();
    }

    fn made(&self) -> Vec<Item> {
        let index = self.app.desk.library.index();
        let kept = index.into_iter().flat_map(|i| i.kept());
        kept.filter(|i| i.kind == BLOCK).cloned().collect()
    }

    fn blocks_in_bin(&self) -> Vec<Meant> {
        let index = self.app.desk.library.index();
        let all = index.into_iter().flat_map(|i| i.binned());
        all.filter(|i| i.own_kind() == BLOCK)
            .map(Item::meant)
            .collect()
    }

    /// Blocks in the project.
    fn block_count(&self) -> usize {
        let session = self.app.host.shell().session();
        session.state().doc.own_blocks().count()
    }

    /// How the block in the editor is stored.
    fn block_kept(&self) -> String {
        let session = self.app.host.shell().session();
        let s = session.state();
        let open = s.building.blocks.open().expect("a block in the editor");
        format!("{:?}", s.block_kept(open).expect("a block"))
    }

    /// The plain straight in the editor, once it is known where its road ends.
    fn begin(&mut self) {
        self.call("own.new", json!({ "of": "sta/0x02", "open": true }));
        self.turns(3);
    }

    fn shape(&mut self, kind: &str) {
        self.call("own.shape", json!({ "kind": kind }));
        self.turns(2);
    }

    fn change(&mut self, file: BlockFile, item: Option<&Meant>) -> bool {
        let done = self.app.edit_block(&Rc::new(file), item);
        self.turns(4);
        done
    }
}

fn file_in(memory: &Memory, item: &Item) -> BlockFile {
    let kept = memory.0.lock().expect("the memory");
    BlockFile::read(&kept.files[&item.file]).expect("a block")
}

/// The look that a copy of the game shows of a file, as that is made.
fn in_a_copy(file: &BlockFile) -> Vec<tmds_models::open::BlockLook> {
    let done = rom().with_views(|rom, vfs| {
        let read = |p: &str| vfs.read_path(p).ok().map(|b| b.into_owned());
        let game = tmds_models::open::Game {
            catalog: &tmds_core::pieces::Catalog::from_rom(rom, vfs).expect("the catalog"),
            cars: &tmds_core::cars::CarLibrary::from_vfs(vfs).expect("the cars"),
            colours: &tmds_models::race_colours(&read).expect("the colours"),
            read: &read,
        };
        // It is what comes out of the heights in this very file, and of no others.
        let recipe = file.recipe().expect("a recipe").expect("a recipe");
        let mut bare = recipe.clone();
        bare.made.clear();
        for (is_raised, part) in [(false, &file.block.ground), (true, &file.block.raised)] {
            let look = part.look.as_ref().expect("a look");
            assert!(recipe.has_made_look(is_raised, look));
            let of = file.stands_for();
            let again = tmds_models::lifted::look_file(of, is_raised, &bare, 1, &game);
            assert!(again.expect("a look") == look.bytes());
        }
        tmds_models::open::block_looks(file, &game).expect("they can be put into a copy")
    });
    done.expect("the game")
}

/// A block is stored with its look, one height for each picture, and always with that of its own heights. The line for the DS counts what a copy would have.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_stored_with_its_look() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    let stored = |a: &App| file_in(&memory, &a.made()[0]);
    a.shape("hill");
    a.call(
        "own.ground",
        json!({ "ground": "grass", "fields": [[3, 3], [4, 3]] }),
    );
    a.turns(1);
    std::thread::sleep(REST);
    a.turns(1);
    assert_eq!(a.block_kept(), "Waits");
    let is_ready = |a: &App| a.app.made_blocks.looks.as_ref().map(MadeLooks::is_ready);
    a.turn_until("its shape is made", |a| is_ready(a).is_some());
    assert_ne!(is_ready(&a), Some(true), "a piece with each picture");
    // Somebody goes on in between: what was begun is of no use any more.
    a.shape("waves");
    a.wait_a_second();
    assert_eq!(a.block_kept(), "Kept");
    let file = stored(&a);
    assert_eq!(
        file.revision, 1,
        "one version, and not one more for its look"
    );
    let looks = in_a_copy(&file);
    assert_eq!(looks.len(), 4);
    let most = |far: bool| {
        let all = || looks.iter().filter(move |l| l.far == far);
        let polygons = all().map(|l| l.polygons).max().unwrap_or_default();
        [polygons, all().map(|l| l.corners).max().unwrap_or_default()]
    };
    let seen = |a: &App| {
        let session = a.app.host.shell().session();
        let s = session.state();
        s.on_the_ds(s.building.blocks.open()?).cloned()
    };
    assert_eq!(seen(&a), Some(OnTheDs::Seen([most(false), most(true)])));
    assert!(!a.w.text.contains("Real DS: not yet"));
    // It is somebody's own computer that it is for.
    assert_eq!(
        file.origin(None).answer(),
        tmds_core::blocks::FromTheGame::Yes
    );

    // Another name, and undo: each version has what belongs to it.
    a.call("own.set", json!({ "name": "Anna's waves" }));
    a.turns(1);
    a.wait_a_second();
    let named = stored(&a);
    assert_eq!((named.revision, &named.name[..]), (2, "Anna's waves"));
    assert_eq!(named.block, file.block);
    a.call("edit.undo", json!({}));
    a.call("edit.undo", json!({}));
    a.turns(1);
    a.wait_a_second();
    let back = stored(&a);
    assert_ne!(back.block.ground.look, file.block.ground.look);
    in_a_copy(&back);
    // Whoever leaves at once has it, too, and so has a window that is closed.
    a.shape("table");
    a.press("< Back");
    a.rest();
    in_a_copy(&stored(&a));
    a.call("own.open", json!({ "block": "last" }));
    a.turns(3);
    a.shape("ramp");
    a.app.store_the_last();
    drop(a);
    let a = with_game(&memory);
    let last = stored(&a);
    assert_eq!(last.revision, back.revision + 2);
    in_a_copy(&last);
}

/// A block from before there were looks says that a copy would not show it, and gets its look with the next change. One with a look from elsewhere stays what it is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_old_block_gets_its_look() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let old = hill("Old hill", 7, 100);
    assert_eq!(old.looks().count(), 0);
    a.app.keep_block(&old, None).expect("there is room");
    a.rest();
    let item = a.made()[0].clone();
    assert!(
        a.change(file_in(&memory, &item), Some(&item.meant())),
        "{}",
        a.w.text
    );
    a.says("Real DS: not yet");
    let before = memory.0.lock().expect("the memory").changes;
    a.wait_a_second();
    let now = memory.0.lock().expect("the memory").changes;
    assert_eq!(now, before, "only opened");
    a.shape("waves");
    a.wait_a_second();
    assert_eq!(a.made().len(), 1);
    let file = file_in(&memory, &a.made()[0]);
    assert_eq!((file.id, file.revision), (old.id, old.revision + 1));
    in_a_copy(&file);
    assert!(!a.w.text.contains("Real DS: not yet"), "{}", a.w.text);

    let mut theirs = file.clone();
    let mut own = tmds_core::blocks::OwnBlock::clone(&theirs.block);
    own.ground.look = own.raised.look.clone();
    theirs.block = std::sync::Arc::new(own);
    a.app.desk.notices.clear();
    assert!(!a.change(theirs, None));
    a.says("it has a look of its own");
}

/// No room for the look: then the block is stored without, nobody is frightened, and the line for the DS says it. As soon as there is room the next version has one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_look_without_room() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    memory.0.lock().expect("the memory").most = Some(20_000);
    a.shape("hill");
    a.wait_a_second();
    a.rest();
    assert_eq!(a.block_kept(), "Kept", "{}", a.w.text);
    let file = file_in(&memory, &a.made()[0]);
    assert_eq!((file.looks().count(), file.revision), (0, 1));
    assert!(a.app.desk.notices.is_empty(), "{}", a.w.text);
    a.says("Real DS: not yet");
    a.says("Stored on this device");
    memory.0.lock().expect("the memory").most = None;
    a.shape("waves");
    a.wait_a_second();
    let file = file_in(&memory, &a.made()[0]);
    assert_eq!((a.made().len(), file.revision), (1, 2));
    in_a_copy(&file);
    // A game that is closed meanwhile: the same.
    memory.0.lock().expect("the memory").most = Some(20_000);
    a.shape("table");
    let ctx = a.w.ctx.clone();
    a.app.act(&pages::Act::Close(pages::Thing::Game), &ctx);
    a.rest();
    a.rest();
    let file = file_in(&memory, &a.made()[0]);
    assert_eq!((file.looks().count(), file.revision), (0, 3));
    assert_eq!(a.app.host.unsaved(), [""; 0]);
}

/// The first hill, a second later in the library; the next one takes its place; and the next day it goes on out of its file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_changed_block_is_there_the_next_time() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    // As the game has it: nobody's work.
    a.wait_a_second();
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Nothing", 0));
    a.shape("hill");
    assert_eq!(a.block_kept(), "Waits");
    assert_eq!(a.app.host.unsaved(), ["the block \"My block\""]);
    a.wait_a_second();
    assert_eq!(a.block_kept(), "Kept");
    a.says("Stored on this device");
    assert_eq!(a.app.host.unsaved(), [""; 0]);
    assert!(!a.app.host.is_at_ease(), "somebody is at it");
    let first = a.made();
    assert_eq!((first.len(), first[0].name.as_str()), (1, "My block"));
    let file = file_in(&memory, &first[0]);
    assert_eq!((file.revision, file.unknown_entries().count()), (1, 0));
    assert!(file.changed.is_some() && file.block.ground.shape.is_some());

    // Three changes, one write, and the same thing.
    let changes = || memory.0.lock().expect("the memory").changes;
    let before = changes();
    for kind in ["waves", "table", "ramp"] {
        a.shape(kind);
    }
    a.call("own.set", json!({ "name": "Anna's ramp" }));
    a.turns(1);
    a.wait_a_second();
    assert_eq!(changes(), before + 1);
    let next = a.made();
    assert_eq!((next.len(), &next[0].id), (1, &first[0].id));
    let file = file_in(&memory, &next[0]);
    assert_eq!((file.revision, file.name.as_str()), (2, "Anna's ramp"));
    a.wait_a_second();
    assert_eq!(changes(), before + 1, "nothing new, nothing written");
    // Whoever leaves the editor does not wait for the second.
    a.shape("jump");
    a.press("< Back");
    a.rest();
    assert_eq!(file_in(&memory, &a.made()[0]).revision, 3);
    // Nor does whoever closes the window at once.
    a.call("own.open", json!({ "block": "last" }));
    a.turns(3);
    a.shape("bank");
    a.app.store_the_last();
    drop(a);

    let mut a = with_game(&memory);
    let item = a.made()[0].clone();
    let file = file_in(&memory, &item);
    assert_eq!(file.revision, 4);
    assert!(a.change(file.clone(), Some(&item.meant())), "{}", a.w.text);
    a.says("Anna's ramp");
    a.says("Three trial cars");
    assert_eq!(a.block_kept(), "Kept");
    let before = changes();
    a.wait_a_second();
    assert_eq!(changes(), before, "only opened");
    // The same thing once more is the same block.
    a.press("< Back");
    a.rest();
    assert!(a.change(file, Some(&item.meant())));
    assert_eq!(a.block_count(), 1);
    a.shape("hill");
    a.wait_a_second();
    let now = a.made();
    assert_eq!((now.len(), &now[0].id), (1, &item.id));
    assert_eq!(file_in(&memory, &now[0]).revision, 5);
    // It is used like any other.
    let file = Rc::new(file_in(&memory, &now[0]));
    assert!(a.app.use_block(&file));
    a.rest();
    a.says("You drive on it.");
}

/// Paint is stored like a shape, is there the next day, goes again with undo, and comes onto a track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn paint_is_there_the_next_day() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.call(
        "own.ground",
        json!({ "ground": "grass", "fields": [[3, 3], [4, 3]] }),
    );
    a.turns(2);
    a.wait_a_second();
    assert_eq!(a.block_kept(), "Kept");
    a.call("own.ground", json!({ "ground": "boost" }));
    a.turns(2);
    a.wait_a_second();
    let item = a.made()[0].clone();
    drop(a);

    let mut a = with_game(&memory);
    let file = file_in(&memory, &item);
    assert_eq!(file.revision, 2);
    assert!(a.change(file, Some(&item.meant())), "{}", a.w.text);
    a.says("Real DS: fine");
    let block = |a: &App| {
        let session = a.app.host.shell().session();
        let s = session.state();
        let open = s.building.blocks.open().expect("a block in the editor");
        s.doc.own_block(open).expect("the block").clone()
    };
    let boost = Some(tmds_core::blocks::Ground::Boost);
    assert!(block(&a).grounds.iter().all(|g| *g == boost));
    // Without its paint it is as it was, and that is stored too.
    a.call("own.ground", json!({ "ground": "as_it_was" }));
    a.turns(2);
    assert!(block(&a).is_level());
    a.call("edit.undo", json!({}));
    a.turns(2);
    a.wait_a_second();
    assert_eq!(a.made().len(), 1);
    let file = Rc::new(file_in(&memory, &a.made()[0]));
    assert!(a.app.use_block(&file));
    a.rest();
    a.says("You drive on it.");
}

/// What can't be stored is said, and named before anything closes. Whoever stores nothing on this device is told so as well.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_that_is_not_stored() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.shape("hill");
    a.wait_a_second();
    assert!(
        a.block_kept().starts_with("Open(Some("),
        "{}",
        a.block_kept()
    );
    a.says("Not stored");
    a.says("This block could not be stored just now.");
    let changes = || memory.0.lock().expect("the memory").changes;
    let before = changes();
    a.wait_a_second();
    assert_eq!(changes(), before, "not again and again");
    a.app
        .act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx.clone());
    a.turns(2);
    a.says("The block \"My block\" is not stored on this device. It goes for good.");
    a.app.desk.notices.clear();
    memory.0.lock().expect("the memory").on_keep = None;
    a.shape("waves");
    a.wait_a_second();
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Kept", 1));
    // On its way is as good as stored: nothing is asked.
    a.shape("table");
    a.app
        .act(&pages::Act::Close(pages::Thing::Game), &a.w.ctx.clone());
    a.rest();
    assert!(!a.w.text.contains("is not stored"), "{}", a.w.text);
    assert_eq!(a.block_count(), 0, "it has gone with the game");
    drop(a);

    let mut a = with_game(&memory);
    assert_eq!(file_in(&memory, &a.made()[0]).revision, 2);
    a.app.desk.library.choose(false);
    a.rest();
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Open(None)", 1));
    a.says("Nothing is being stored on this device");
    assert_eq!(a.app.host.unsaved().len(), 1);
}

/// The window stays until the last change is stored.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_window_waits_for_the_last_block() {
    use eframe::egui::ViewportCommand::{CancelClose, Close};
    let pass = |a: &mut App, closes: bool| {
        a.w.closes = closes;
        let app = &mut a.app;
        a.w.frame(Vec::new(), |ui| {
            let ctx = ui.ctx().clone();
            app.asks_before_closing(&ctx);
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        a.w.asked.clone()
    };
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    assert!(pass(&mut a, true).contains(&CancelClose));
    let patience = Patience::new();
    while !pass(&mut a, false).contains(&Close) {
        patience.check("the window goes by itself");
    }
    assert!(!pass(&mut a, true).contains(&CancelClose), "and now it may");
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Kept", 1));

    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.shape("waves");
    assert!(pass(&mut a, true).contains(&CancelClose));
    let patience = Patience::new();
    while !a.w.text.contains("Close anyway") {
        assert!(!pass(&mut a, false).contains(&Close));
        patience.check("the question");
    }
    a.says("The block \"My block\" is not stored on this device.");
    a.press("Close anyway");
    assert!(!pass(&mut a, true).contains(&CancelClose));
}

/// Files from elsewhere: only a change makes something of one's own out of them, and what this version can't change is refused in words.
#[test]
#[ignore = "needs TMDS_ROM"]
fn blocks_of_others_in_the_editor() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let mut theirs = hill("Jo's hill", 7, 100);
    theirs.author = Some("Jo".into());
    assert!(a.change(theirs.clone(), None), "{}", a.w.text);
    a.wait_a_second();
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Nothing", 0));
    a.shape("table");
    a.wait_a_second();
    let mine = file_in(&memory, &a.made()[0]);
    assert_ne!(mine.id, theirs.id);
    assert_eq!((mine.author, mine.based_on.len()), (None, 1));

    let mut other = hill("Other", 8, 100);
    other.block = hill("Higher", 9, 200).block;
    let mut bare = hill("Bare", 10, 100);
    let own = tmds_core::blocks::OwnBlock::clone(&bare.block);
    bare = BlockFile::new(own, BlockId([10; 8]), "Bare", bare.size);
    for (file, why) in [
        (other, "its shape was changed outside the block editor"),
        (bare, "it was not made in the block editor"),
    ] {
        a.app.desk.notices.clear();
        assert!(!a.change(file, None));
        a.says("This block can't be changed: ");
        a.says(why);
    }
    let of = BlockName::parse("sta/0x02").expect("a name");
    assert_eq!(theirs.stands_for(), of);
    let kept = |a: &App| {
        let session = a.app.host.shell().session();
        let s = session.state();
        s.blocks_only_here().count() + usize::from(s.block_kept(1) == Some(BlockKept::Kept))
    };
    assert_eq!(kept(&a), 1);
}

/// The game is closed while a version is on its way, and something was changed since: that comes behind it, and nobody is asked. Also if it makes the block flat again, and also if
/// the first one is not stored after all.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_closed_game_takes_no_change_with_it() {
    let close = |a: &mut App| {
        let ctx = a.w.ctx.clone();
        a.app.act(&pages::Act::Close(pages::Thing::Game), &ctx);
        a.turns(1);
        assert!(!a.w.text.contains("is not stored"), "{}", a.w.text);
    };
    for last in ["waves", "flat"] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        a.begin();
        let shut = memory.shut();
        a.shape("hill");
        a.turn_until("it is on its way", |a| a.app.is_storing_a_block());
        a.shape(last);
        close(&mut a);
        assert_eq!(a.app.host.unsaved(), ["the block \"My block\""]);
        drop(shut);
        a.rest();
        assert_eq!(a.app.host.unsaved(), [""; 0]);
        let all = a.made();
        assert_eq!((all.len(), all[0].name.as_str()), (1, "My block"), "{last}");
        let file = file_in(&memory, &all[0]);
        assert_eq!(file.revision, 2);
        let block = MadeBlock::of_file(&file).expect("a block");
        assert_eq!(block.is_level(), last == "flat");
    }

    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    let shut = memory.shut();
    a.shape("hill");
    a.turn_until("it is on its way", |a| a.app.is_storing_a_block());
    a.shape("waves");
    close(&mut a);
    drop(shut);
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.rest();
    // However much of it was quicker than the trouble: the last version is not lost, and is named as long as it is only here.
    let is_there = |a: &App| {
        let all = a.made();
        let files = all.iter().map(|i| file_in(&memory, i).revision);
        files.max() == Some(2)
    };
    assert_ne!(is_there(&a), !a.app.host.unsaved().is_empty());
    memory.0.lock().expect("the memory").on_keep = None;
    a.comes_back();
    a.rest();
    assert_eq!((a.app.host.unsaved().len(), a.made().len()), (0, 1));
    assert!(is_there(&a));
}

/// What was in the way may be gone: it is tried again when the library was read again, when somebody leaves the editor, and before the window closes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_tried_again() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let full = |yes: bool| {
        memory.0.lock().expect("the memory").on_keep = yes.then_some(Trouble::Full);
    };
    a.begin();
    for (n, shape) in ["hill", "waves", "table"].into_iter().enumerate() {
        full(true);
        a.shape(shape);
        a.wait_a_second();
        assert!(a.block_kept().starts_with("Open(Some("), "{shape}");
        full(false);
        a.rest();
        assert!(
            a.block_kept().starts_with("Open(Some("),
            "{shape}: not by itself"
        );
        match n {
            0 => a.comes_back(),
            1 => {
                a.press("< Back");
                a.rest();
                a.call("own.open", json!({ "block": "last" }));
            }
            _ => {
                let patience = Patience::new();
                let ctx = a.w.ctx.clone();
                while a.app.blocks_before_closing(&ctx) {
                    patience.check("the last block");
                }
            }
        }
        a.rest();
        assert_eq!(a.block_kept(), "Kept", "{shape}");
        assert_eq!(file_in(&memory, &a.made()[0]).revision, n as u32 + 1);
    }
}

/// A phone's browser throws the tab away before the second is over: the next visit has what was changed, once, whether that was stored after all or not.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_tab_that_goes_leaves_its_blocks() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let left = |a: &App| LeftBlock::to_text(&a.app.host.studio().blocks_to_put_aside());
    let next = |text: &str| {
        let mut a = with_game(&memory);
        a.app.made_blocks.left = LeftBlock::from_text(text).expect("ours");
        a.rest();
        a
    };
    a.begin();
    a.shape("hill");
    let new = left(&a);
    drop(a);
    assert_eq!(with_game(&memory).made().len(), 0, "nothing was stored");
    let mut a = next(&new);
    assert_eq!((a.made().len(), a.block_count()), (1, 0));
    assert_eq!(file_in(&memory, &a.made()[0]).revision, 1);
    // One that was stored before, with another name.
    let item = a.made()[0].clone();
    assert!(a.change(file_in(&memory, &item), Some(&item.meant())));
    a.shape("waves");
    a.call("own.set", json!({ "name": "Anna's waves" }));
    a.turns(1);
    let changed = left(&a);
    // A browser has little room there: looks are not among it, and are made again.
    assert!(changed.len() < 30_000, "{}", changed.len());
    assert!(file_in(&memory, &item).looks().count() == 2);
    drop(a);
    let a = next(&changed);
    in_a_copy(&file_in(&memory, &a.made()[0]));
    let all = a.made();
    assert_eq!((all.len(), all[0].name.as_str()), (1, "Anna's waves"));
    assert_eq!(file_in(&memory, &all[0]).revision, 2);
    drop(a);
    let a = next(&changed);
    assert_eq!((a.made().len(), a.block_count()), (1, 0), "it was there");
    // One whose game was closed is left as a whole file, and that without its look, too.
    let mut file = file_in(&memory, &a.made()[0]);
    let of = |file: &BlockFile| {
        let bare = file.without_made_looks().expect("it has one");
        LeftBlock::to_text(&[LeftBlock {
            item: None,
            file: Some(bare.write().expect("a file")),
            now: None,
        }])
    };
    drop(a);
    let a = next(&of(&file));
    assert_eq!(a.made().len(), 1, "it was there");
    (file.id, file.name) = (BlockId([5; 8]), "Another".into());
    drop(a);
    let a = next(&of(&file));
    let all = a.made();
    let another = all.iter().find(|i| i.name == "Another").expect("stored");
    in_a_copy(&file_in(&memory, another));
}

/// Whoever deletes a block in the library sees that it is gone, and has it again with the next change. If it is not in the editor it goes out of the project at once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_deleted_block_is_not_called_stored() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    a.says("Stored on this device");
    let delete = |a: &mut App| {
        let all = a.made().iter().map(Item::meant).collect();
        a.app.desk.library.change(Edit::Delete(all), None);
        a.rest();
    };
    delete(&mut a);
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Deleted", 0));
    a.says("You have deleted this block in your library.");
    assert!(!a.w.text.contains("Stored on this device"));
    a.shape("waves");
    a.wait_a_second();
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Kept", 1));
    // Into the bin and back: it is the same one.
    let item = a.made()[0].clone();
    let ctx = a.w.ctx.clone();
    a.app.act(
        &pages::Act::Remove(pages::Thing::Stored(item.id.clone())),
        &ctx,
    );
    a.rest();
    assert_eq!(a.block_kept(), "Deleted");
    let binned = a.blocks_in_bin();
    a.app.act(&pages::Act::PutBack(binned), &ctx);
    a.rest();
    assert_eq!(a.block_kept(), "Kept");
    a.call("own.close", json!({}));
    a.rest();
    assert_eq!(a.block_count(), 1);
    delete(&mut a);
    assert_eq!(a.block_count(), 0);
}

/// Two windows change the same block: the second becomes a block of its own, with an id of its own, and that is said.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_windows_make_two_blocks() {
    for has_seen in [false, true] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        a.begin();
        a.shape("hill");
        a.wait_a_second();
        let item = a.made()[0].clone();
        let mut b = with_game(&memory);
        assert!(b.change(file_in(&memory, &item), Some(&item.meant())));
        a.shape("waves");
        a.wait_a_second();
        if has_seen {
            b.comes_back();
            b.rest();
        }
        b.app.desk.notices.clear();
        b.shape("table");
        b.wait_a_second();
        b.rest();
        assert_eq!(b.block_kept(), "Kept");
        b.says("This block was changed in another window, too. Nothing is lost");
        let files: Vec<BlockFile> = b.made().iter().map(|i| file_in(&memory, i)).collect();
        assert_eq!(files.len(), 2, "{has_seen}");
        assert_ne!(files[0].id, files[1].id);
    }
}

/// A stored hill that is made flat again is flat the next day, and so is a new name of it. The next new block takes no name that is there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn flat_again_stays_flat() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    a.shape("flat");
    a.wait_a_second();
    assert_eq!(a.block_kept(), "Kept");
    a.call("own.set", json!({ "name": "Plain" }));
    a.turns(1);
    a.wait_a_second();
    drop(a);

    let mut a = with_game(&memory);
    let item = a.made()[0].clone();
    assert_eq!((a.made().len(), item.name.as_str()), (1, "Plain"));
    let file = file_in(&memory, &item);
    assert_eq!(file.revision, 3);
    assert!(a.change(file, Some(&item.meant())), "{}", a.w.text);
    a.says("Still as the game has it.");
    a.call("own.set", json!({ "name": "My block" }));
    a.turns(1);
    a.wait_a_second();
    drop(a);

    let mut a = with_game(&memory);
    a.begin();
    a.says("My block 2");
}

/// Out of the project, and back with undo. What is stored stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_removed() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    // With the arrow of a menu behind it.
    let more =
        a.w.places
            .iter()
            .find(|(t, _)| t.trim_end().trim_end_matches('\u{23f7}').trim_end() == "More");
    let more = more.map(|(t, _)| t.clone()).expect("a menu");
    a.press(&more);
    a.turns(2);
    a.press("Remove this block");
    a.turns(4);
    assert_eq!((a.block_count(), a.made().len()), (0, 1));
    assert!(!a.w.text.contains("Three trial cars"), "{}", a.w.text);
    let undo = crate::keys::undo(&a.app.host.studio());
    a.app.host.studio().send(undo);
    a.turns(3);
    assert_eq!(a.block_count(), 1);
    a.wait_a_second();
    assert_eq!(a.made().len(), 1, "the same thing");
}

/// A name that somebody has given it in the library is seen in the editor, and stays until it gets another one there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_librarys_name_counts() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    assert!(
        !a.w.text.contains("This file is stored"),
        "nobody has asked: {}",
        a.w.text
    );
    let (id, file) = a.made()[0].meant();
    let name = "Mine".to_owned();
    let edit = Edit::Rename { id, file, name };
    a.app.desk.library.change(edit, None);
    a.rest();
    a.says("Mine");
    assert!(!a.w.text.contains("My block"), "{}", a.w.text);
    a.shape("waves");
    assert_eq!(a.app.host.unsaved(), ["the block \"Mine\""]);
    a.wait_a_second();
    assert_eq!(a.made()[0].name, "Mine");
    // Undo is about the shape, and not about what the library calls it.
    a.call("edit.undo", json!({}));
    a.turns(1);
    a.wait_a_second();
    a.says("Mine");
    assert_eq!(a.made()[0].name, "Mine");
    a.call("own.set", json!({ "name": "Small hill" }));
    a.turns(1);
    a.wait_a_second();
    a.says("Small hill");
    assert_eq!(a.made()[0].name, "Small hill");
}

/// From the library to its page, from there into the editor, and back to the library. What can't be changed says why.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_stored_block_is_changed_from_its_page() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    drop(a);
    let mut a = with_game(&memory);
    let item = a.made()[0].clone();
    let ctx = a.w.ctx.clone();
    a.go_to_library();
    let show = pages::Act::Show(pages::Thing::Stored(item.id.clone()));
    a.app.act(&show, &ctx);
    a.rest();
    assert!(
        !a.w.text.contains("a wheel can find the gap"),
        "{}",
        a.w.text
    );
    a.press("Change this block");
    a.turns(4);
    a.says("Three trial cars");
    assert_eq!((a.block_kept().as_str(), a.block_count()), ("Kept", 1));
    a.shape("waves");
    a.press("< Back");
    a.rest();
    assert_eq!(a.app.desk.page, Page::Library);
    let now = a.made();
    assert_eq!((now.len(), &now[0].id), (1, &item.id));
    assert_eq!(file_in(&memory, &now[0]).revision, 2);
    assert!(
        a.app.desk.single.is_none(),
        "the old version is nowhere open"
    );
    assert_eq!(a.app.host.unsaved(), [""; 0]);

    // One that somebody has brought, and that has no recipe.
    let made = hill("Bare", 10, 100);
    let own = tmds_core::blocks::OwnBlock::clone(&made.block);
    let bare = BlockFile::new(own, BlockId([10; 8]), "Bare", made.size);
    a.add("bare.tmdsblock", &bare.write().expect("a file"));
    a.says("This block can't be changed: it was not made in the block editor");
    a.press("Change this block");
    a.turns(3);
    assert_eq!(a.app.desk.page, Page::Single, "the button is grey");
    // And one that has: only opening it stores nothing, and Back leads to its page.
    a.add("theirs.tmdsblock", &made.write().expect("a file"));
    a.press("Change this block");
    a.turns(4);
    a.says("Three trial cars");
    a.press("< Back");
    a.rest();
    assert_eq!((a.app.desk.page, a.made().len()), (Page::Single, 1));
}

/// The storage was busy: the button on the message tries this block again, and no other file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_button_tries_this_block_again() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Busy);
    a.shape("hill");
    a.wait_a_second();
    a.says("Your changed block could not be stored just now. It is still open.");
    memory.0.lock().expect("the memory").on_keep = None;
    a.press("Try again");
    a.rest();
    assert_eq!((a.block_kept().as_str(), a.made().len()), ("Kept", 1));
}

/// Another day, the same block of the game: one goes on with what was made of it, or begins a new one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn go_on_with_my_block() {
    const BEFORE: &str = "You have changed this block before.";
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    assert!(!a.w.text.contains(BEFORE));
    a.shape("hill");
    a.wait_a_second();
    // A second one of the same visit: whoever asks for it knows of the first.
    a.begin();
    assert!(!a.w.text.contains(BEFORE), "{}", a.w.text);
    drop(a);

    let from_the_page = |a: &mut App| {
        let all = a.app.source_views.iter();
        let page = all.map(|v| v.title()).position(|t| t == "Blocks");
        a.app.mode = page;
        a.turns(3);
        let blocks = &mut a.app.source_views[page.expect("the page")];
        blocks.select("sta/0x02").expect("a block");
        a.turns(3);
        a.press("Change this block");
        a.turns(4);
        a.says(BEFORE);
    };
    let mut a = with_game(&memory);
    from_the_page(&mut a);
    a.press("Go on with \"My block\"");
    a.rest();
    a.turns(3);
    assert_eq!((a.block_kept().as_str(), a.block_count()), ("Kept", 1));
    assert!(!a.w.text.contains(BEFORE));
    a.shape("waves");
    a.wait_a_second();
    let all = a.made();
    assert_eq!(all.len(), 1);
    assert_eq!(file_in(&memory, &all[0]).revision, 2);
    drop(a);

    let mut a = with_game(&memory);
    from_the_page(&mut a);
    a.press("Begin a new one");
    a.turns(2);
    assert!(!a.w.text.contains(BEFORE), "{}", a.w.text);
    a.shape("table");
    a.wait_a_second();
    let names: Vec<String> = a.made().into_iter().map(|i| i.name).collect();
    assert_eq!(names, ["My block", "My block 2"]);
}

/// Somebody drives on their hill and changes it afterwards. The drive needs the old shape: that is in the recycle bin, and out of there it can be watched on it as it was driven. After an
/// undo the block itself has that shape again. And a drive that is in the bin itself is not forgotten.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_old_drive_keeps_its_old_shape() {
    for drive_is_binned in [false, true] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        let ctx = a.w.ctx.clone();
        a.begin();
        a.shape("hill");
        a.wait_a_second();
        let drive = a.drive_on(&file_in(&memory, &a.made()[0]), 250);
        let own = drive.on.clone().expect("its track");
        assert!(own.starts_with("own/race/"), "{own}");
        if drive_is_binned {
            let thing = pages::Thing::Stored(drive.id.clone());
            a.app.act(&pages::Act::Remove(thing), &ctx);
            a.rest();
            assert!(a.items().is_empty());
        }

        // Twice another shape: only the one that was driven on stays.
        a.call("own.open", json!({ "block": "last" }));
        a.turns(3);
        for kind in ["waves", "table"] {
            a.shape(kind);
            a.wait_a_second();
        }
        assert_eq!((a.made().len(), a.blocks_in_bin().len()), (1, 1));
        if drive_is_binned {
            let index = a.app.desk.library.index().expect("a list");
            let binned = index.binned().find(|i| i.own_kind() == GHOST);
            let binned = binned.expect("the drive").meant();
            a.app.act(&pages::Act::PutBack(vec![binned]), &ctx);
            a.rest();
        }
        a.app.desk.notices.clear();
        a.app.watch(&drive.file);
        a.rest();
        a.says("with your block \"My block\", which is in the recycle bin.");
        a.press("Put it back and watch");
        a.rest();
        a.rest();
        assert_eq!(a.open_race(), own, "{drive_is_binned}");
        assert_eq!(a.watched().as_deref(), Some("Drive 1"));
    }

    // With undo nobody has to fetch anything.
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    let drive = a.drive_on(&file_in(&memory, &a.made()[0]), 250);
    let own = drive.on.clone().expect("its track");
    a.call("own.open", json!({ "block": "last" }));
    a.turns(3);
    a.shape("waves");
    a.wait_a_second();
    a.call("edit.undo", json!({}));
    a.turns(1);
    a.wait_a_second();
    assert_eq!(a.block_kept(), "Kept");
    a.app.watch(&drive.file);
    a.rest();
    assert_eq!(a.open_race(), own);
    assert_eq!(a.watched().as_deref(), Some("Drive 1"));
}

/// The track has the hill all the time, and nobody takes it away. Whoever changes the block finds the track with the new shape when they leave the editor, and a drive on either of the two runs again
/// another day.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_goes_on_with_the_changed_block() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    a.wait_a_second();
    let hill = file_in(&memory, &a.made()[0]);
    a.use_it(&hill);
    let on_the_hill = a.open_race();
    assert!(on_the_hill.starts_with("own/race/"), "{on_the_hill}");

    // Changed while somebody drives on it: the drive stays on its hill, and its file is not gone.
    a.call("drive.start", json!({}));
    a.turn_until("the wheel", |a| {
        a.app.host.studio().read().drive.wheel().is_some()
    });
    a.call("own.shape", json!({ "kind": "waves", "block": "last" }));
    a.turns(2);
    a.rest();
    assert_eq!((a.made().len(), a.blocks_in_bin().len()), (1, 1));
    let waves = Rc::new(file_in(&memory, &a.made()[0]));
    for v in &mut a.app.source_views {
        let is_tracks = v.title() == "Tracks";
        assert_eq!(v.wear_next(&waves), !is_tracks, "{}", v.title());
    }
    a.call("drive.hold", json!({ "accelerate": true }));
    a.call("drive.step", json!({ "steps": 400 }));
    a.call("drive.stop", json!({ "keep": true }));
    a.rest();
    assert_eq!(a.open_race(), on_the_hill);
    let first = a.items()[0].clone();
    assert_eq!(first.on.as_deref(), Some(on_the_hill.as_str()));

    // In the editor, and out of it: the track has the last one.
    a.call("own.open", json!({ "block": "last" }));
    a.turns(3);
    a.shape("table");
    a.wait_a_second();
    a.says("Stored on this device");
    a.press("< Back");
    a.rest();
    let on_the_table = a.open_race();
    assert!(on_the_table.starts_with("own/race/") && on_the_table != on_the_hill);
    a.says("With \"My block\" in place of sta/0x02");
    a.drive(250);
    let second = a.items()[1].clone();
    assert_eq!(second.on.as_deref(), Some(on_the_table.as_str()));
    drop(a);

    let mut a = with_game(&memory);
    a.app.watch(&second.file);
    a.rest();
    assert_eq!(
        (a.open_race(), a.watched()),
        (on_the_table, Some("Drive 2".into()))
    );
    // The first one is one click away.
    a.app.watch(&first.file);
    a.rest();
    a.says("with your block \"My block\", which is in the recycle bin.");
    a.press("Put it back and watch");
    a.rest();
    a.rest();
    assert_eq!(
        (a.open_race(), a.watched()),
        (on_the_hill, Some("Drive 1".into()))
    );
    let names: Vec<String> = a.made().into_iter().map(|i| i.name).collect();
    assert_eq!(names, ["My block", "My block (older)"]);

    // Whoever goes on with the older one makes a block of its own out of it: two versions of one never have the same number.
    let old = a.made()[1].clone();
    assert!(a.change(file_in(&memory, &old), Some(&old.meant())));
    a.shape("bank");
    a.wait_a_second();
    let ids: Vec<_> = a.made().iter().map(|i| file_in(&memory, i).id).collect();
    assert_ne!(ids[0], ids[1]);
}

/// A tab has left a block, and the next visit begins on another page than the tracks.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_left_block_waits_for_no_page() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.begin();
    a.shape("hill");
    let left = a.app.host.studio().blocks_to_put_aside();
    drop(a);
    let mut a = App::with([1280, 1000], Box::new(memory.clone()));
    a.app.made_blocks.left = left;
    let patience = Patience::new();
    while a.app.desk.game.is_none() {
        a.frames(1);
        patience.check("the game");
    }
    a.app.desk.page = Page::Library;
    a.rest();
    {
        let session = a.app.host.shell().session();
        assert!(
            session.state().building.kit().is_none(),
            "no track was read"
        );
    }
    assert_eq!(a.made().len(), 1);
    a.says("My block");
}

/// With a finger nobody can point at a grey button: the reason stands below it, with a block that can be changed.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_grey_button_says_why() {
    let mut a = with_game(&Memory::default());
    let all = a.app.source_views.iter();
    let page = all.map(|v| v.title()).position(|t| t == "Blocks");
    a.app.mode = page;
    a.turns(3);
    let blocks = &mut a.app.source_views[page.expect("the page")];
    blocks.select("sta/0x04").expect("a start");
    a.turns(3);
    let why = "Later. So far no start, checkpoint or finish can be changed.";
    assert!(!a.w.text.contains(why), "a mouse can point at it");
    crate::phone::has_no_mouse(&a.w.ctx);
    crate::touch::set_used(&a.w.ctx, true);
    a.turns(3);
    a.says(why);
    let other = a.w.places.iter().find(|(t, _)| t.starts_with("Take \""));
    let other = other.map(|(t, _)| t.clone()).expect("another block");
    a.press(&other);
    a.turns(3);
    assert!(!a.w.text.contains(why), "{}", a.w.text);
    a.press("Change this block");
    a.turns(4);
    a.says("My block");
}
