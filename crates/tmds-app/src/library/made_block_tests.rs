//! Blocks out of the block editor in the whole app: stored by themselves, opened again out of their file, and nobody's work lost.

use std::rc::Rc;

use tmds_core::blocks::{BlockFile, BlockId, BlockName};
use tmds_session::own_blocks::{BlockKept, LeftBlock, MadeBlock};

use super::own_block_tests::hill;
use super::*;
use crate::library::index::{BLOCK, Meant};
use crate::library::left_tracks::Left as _;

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
        std::thread::sleep(REST);
        a.turns(2);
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
    std::thread::sleep(REST);
    a.turns(2);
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
    assert_eq!((a.made().len(), a.block_count()), (1, 1));
    assert_eq!(file_in(&memory, &a.made()[0]).revision, 1);
    // One that was stored before, with another name.
    a.call("own.open", json!({ "block": "last" }));
    a.turns(3);
    a.shape("waves");
    a.call("own.set", json!({ "name": "Anna's waves" }));
    a.turns(1);
    let changed = left(&a);
    drop(a);
    let a = next(&changed);
    let all = a.made();
    assert_eq!((all.len(), all[0].name.as_str()), (1, "Anna's waves"));
    assert_eq!(file_in(&memory, &all[0]).revision, 2);
    drop(a);
    let a = next(&changed);
    assert_eq!((a.made().len(), a.block_count()), (1, 0), "it was there");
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
