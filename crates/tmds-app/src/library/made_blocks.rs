//! Blocks that are changed in the block editor, and the library: a part of `app.rs` (`docs/studio/block-editor.md` 7.2). A second after its last change a block is stored
//! as a whole file (`own_blocks.rs`), at once when somebody leaves the editor, and before the game or the window is closed. What is stored of it the session knows
//! (`tmds-session`, `own_blocks/keeping.rs`).
//!
//! With what is driven on goes the block's look ([`made_looks`]), one height for each picture. Where there is no room for that the block is stored without: nobody loses their work for a look.
//!
//! **One version of a block at a time is on its way.** The next one takes the place of the last, and the library only lets it if that is the one it has. If the game is closed in
//! between, the last version waits here for its turn ([`Aside`]): for that no game is needed.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use eframe::egui;
use tmds_core::blocks::{BlockFile, BlockId, BlockName, Day};
use tmds_core::build::Fits;
use tmds_core::pieces::Catalog;
use tmds_core::tracks::TrackLibrary;
use tmds_session::build::BlockKit;
use tmds_session::own_blocks::{BlockKept, LeftBlock, Made, MadeBlock, OnTheDs, Stored};
use web_time::{Duration, Instant};

use super::flow::{FIRST_VIEW, Packed, Page};
use super::{TmdsApp, say, view_named};
use crate::library::Library;
use crate::library::block_facts::BlockFacts;
use crate::library::index::{BLOCK, Index, Item, Meant};
use crate::library::made_looks::{self, Count, MadeLooks};
use crate::rom_source::RomSource;

/// So long after the last change a block is stored.
const REST: Duration = Duration::from_secs(1);
/// So long a window that is closed stays for what is still being stored.
#[cfg(not(target_arch = "wasm32"))]
const LAST: Duration = Duration::from_secs(5);

const NO_GAME: &str = "no game is open";
const NOT_NOW: &str = "This block could not be stored just now. It is tried again when there is room, when you leave, and with your next change.";
const BESIDE: &str = "This block was changed in another window, too. Nothing is lost: what you have changed here is a block of its own from now on.";

/// A state of a block that is on its way into the library.
struct Writing {
    number: u32,
    of: Arc<MadeBlock>,
    file: BlockFile,
    before: Option<Meant>,
    /// The hash of its bytes, by which it is found there.
    sum: String,
    /// The library has answered, and it is not there. It may still come, if that was only slow.
    has_failed: bool,
}

/// A block of a game that is closed, until it is stored.
struct Aside {
    file: BlockFile,
    before: Option<Meant>,
    /// The version whose place it takes is on its way itself, by the hash of its bytes.
    after: Option<String>,
    /// It is on its way itself.
    sum: Option<String>,
    has_failed: bool,
}

/// When what could not be stored is tried again: once for each list that comes, but not for those that come because of the failure itself.
#[derive(Default)]
struct Again {
    /// The list that was seen last.
    list: u64,
    /// Something has failed, and the library has not come to rest since.
    is_settling: bool,
}

impl Again {
    /// Whether it is time.
    fn is_due(&mut self, library: &Library) -> bool {
        if library.is_busy() {
            return false;
        }
        if library.lists == self.list {
            // The failure has brought none.
            self.is_settling = false;
            return false;
        }
        self.list = library.lists;
        !std::mem::take(&mut self.is_settling)
    }
}

#[derive(Default)]
pub struct MadeBlocks {
    /// The blocks of the game for which all of this is: with another one the numbers begin anew.
    kit: Weak<BlockKit>,
    /// Each block as it was looked at last, and since when it has been so.
    seen: BTreeMap<u32, (Arc<MadeBlock>, Instant)>,
    writing: Vec<Writing>,
    aside: Vec<Aside>,
    /// The block that is made ready to be stored, or was last.
    pub looks: Option<MadeLooks>,
    /// What a DS has to draw of the block in the editor, as long as that is being counted.
    count: Option<Count>,
    /// States for whose look there was no room: they are stored without.
    bare: Vec<Arc<MadeBlock>>,
    /// The list of the library with which the blocks were compared last.
    compared: Option<u64>,
    again: Again,
    /// The block that was in the editor in the last turn.
    open: Option<u32>,
    /// The block that somebody has just left in the editor, as long as the tracks do not have it as it is now.
    puts_on: Option<u32>,
    /// The editor is left because the tracks have got a block that somebody has asked for: an old one for a drive. That stays there.
    is_chosen: bool,
    /// What another tab, or an earlier visit, has left unstored.
    pub left: Vec<LeftBlock>,
    /// Of those the ones that this version or this game cannot read. They stay where they are.
    unopened: usize,
    /// The window is being closed since then, as soon as everything is stored.
    #[cfg(not(target_arch = "wasm32"))]
    pub closing: Option<Instant>,
    /// What has been tried once more because the window was to be closed: not again for that.
    #[cfg(not(target_arch = "wasm32"))]
    tried_at_closing: Vec<Arc<MadeBlock>>,
}

impl MadeBlocks {
    fn is_writing(&self, number: u32) -> bool {
        let mut all = self.writing.iter();
        all.any(|w| w.number == number && !w.has_failed)
    }

    /// Whether anything is still on its way, and can get there.
    #[cfg(not(target_arch = "wasm32"))]
    fn waits(&self) -> bool {
        self.writing.iter().any(|w| !w.has_failed) || self.aside.iter().any(|a| !a.has_failed)
    }
}

impl TmdsApp {
    /// Takes a block out of its file into the block editor, and shows that. `item`: its thing in the library, if it is out of there; what is stored then takes its place. Whether
    /// it can be changed; if not, it is said why.
    pub(super) fn edit_block(&mut self, file: &Rc<BlockFile>, item: Option<&Meant>) -> bool {
        let mut done = Ok(());
        for v in &mut self.source_views {
            done = done.and(v.edit_block(file, item.cloned()));
        }
        if let Err(why) = done {
            self.notice(format!("This block can't be changed: {why}."), true, None);
            return false;
        }
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, FIRST_VIEW);
        self.desk.page = Page::Views;
        true
    }

    /// Somebody rather goes on with a block that they have changed before: it is out of the library now. The new one, to which nothing was done, goes.
    pub(super) fn go_on_with(&mut self, item: &Item, bytes: &[u8]) {
        let new = {
            let session = self.host.shell().session();
            let s = session.state();
            let open = s.building.blocks.open();
            open.filter(|n| !s.made_before(*n).is_empty())
        };
        let Ok(file) = BlockFile::read(bytes) else {
            return self.notice("This block is damaged.".into(), true, None);
        };
        if self.edit_block(&Rc::new(file), Some(&item.meant()))
            && let Some(new) = new
        {
            self.host.shell().session().drop_block(new);
        }
    }

    /// Somebody wants to see this very block on the tracks, and not what has become of it since.
    pub(super) fn a_block_is_chosen(&mut self) {
        self.made_blocks.puts_on = None;
        self.made_blocks.is_chosen = self.made_blocks.open.is_some();
    }

    /// Whether these bytes are a block that this window is storing by itself.
    pub(super) fn is_made_here(&self, sum: &str) -> bool {
        let made = &self.made_blocks;
        let mut aside = made.aside.iter().filter_map(|a| a.sum.as_deref());
        made.writing.iter().any(|w| w.sum == sum) || aside.any(|s| s == sum)
    }

    /// In every turn: what has come of the last ones, and what is to be stored now.
    pub(super) fn follow_made_blocks(&mut self, ctx: &egui::Context) {
        self.see_blocks();
        self.bring_left_blocks();
        let mut next: Option<Duration> = None;
        if self.desk.library.keeps_new() {
            for (number, block) in self.blocks_that_wait() {
                let since = self.made_blocks.seen.get(&number).map(|s| s.1.elapsed());
                let left = REST.saturating_sub(since.unwrap_or_default());
                if self.made_blocks.open != Some(number) || left.is_zero() {
                    if !self.make_ready(&block, false) {
                        // The next height with the next picture, and nothing else before that.
                        next = Some(Duration::ZERO);
                        break;
                    }
                    self.store_block(number);
                } else {
                    next = Some(next.map_or(left, |n| n.min(left)));
                }
            }
        }
        if self.look_at_the_ds() {
            next = Some(Duration::ZERO);
        }
        self.put_on_the_tracks();
        self.tell_blocks();
        // Nobody has to move the mouse for it.
        if let Some(left) = next {
            ctx.request_repaint_after(left);
        }
    }

    /// Makes a block and its look for its file: one piece, or `at_once` all that is left of it. Whether it can be stored now, in a turn in which nothing else was done. If it can't be made at
    /// all, that is said there.
    fn make_ready(&mut self, block: &Arc<MadeBlock>, at_once: bool) -> bool {
        if self.made_blocks.bare.contains(block) {
            return true;
        }
        let Some(rom) = self.desk.game.clone() else {
            return true;
        };
        let kit = self.host.shell().session().state().building.kit().cloned();
        let Some(kit) = kit else { return true };
        let catalog = &kit.library().catalog;
        let known = self.made_blocks.looks.take().filter(|l| l.is_for(block));
        let is_new = known.is_none();
        if is_new && !at_once && !self.knows_the_games_shapes(catalog) {
            return false;
        }
        let looks = match known {
            Some(looks) => Ok(Ok(looks)),
            None => {
                let turn = way_of(&kit, &rom, block);
                rom.with_views(|_, vfs| MadeLooks::begin(block, turn, catalog, vfs))
            }
        };
        let Ok(Ok(mut looks)) = looks else {
            return true;
        };
        let was_ready = looks.is_ready();
        while !looks.is_ready() && (at_once || !is_new) {
            if rom
                .with_views(|_, vfs| looks.next_piece(catalog, vfs))
                .is_err()
            {
                // The game can't be read any more. That is said when it is stored, and nothing waits for a look.
                return true;
            }
            if !at_once {
                break;
            }
        }
        self.made_blocks.looks = Some(looks);
        was_ready || at_once
    }

    /// Whether a version of a block is on its way into the library.
    #[cfg(test)]
    pub fn is_storing_a_block(&self) -> bool {
        !self.made_blocks.writing.is_empty()
    }

    /// Whether a block is made ready or counted: each turn does one piece of it.
    #[cfg(test)]
    pub fn is_making_a_block(&self) -> bool {
        let made = &self.made_blocks;
        let is_half_made = made.looks.as_ref().is_some_and(|l| !l.is_ready());
        is_half_made || made.count.is_some() || self.reads_the_games_shapes()
    }

    /// The block as it goes into its file, with its look if that was made.
    fn made_of(&self, block: &MadeBlock, catalog: &Catalog) -> Result<Made, String> {
        let made = &self.made_blocks;
        let looks = made.looks.as_ref().filter(|l| l.is_for(block));
        match looks {
            Some(looks) if looks.is_ready() && !made.bare.iter().any(|b| **b == *block) => {
                Ok(looks.finished())
            }
            Some(looks) => Ok(looks.bare()),
            None => {
                let rom = self.desk.game.as_ref().ok_or(NO_GAME)?;
                rom.with_views(|_, vfs| block.made_for_a_file(catalog, vfs))?
            }
        }
    }

    /// There is no room for this file. If it has a look, it is tried without: whether it is.
    pub(super) fn goes_on_without_its_look(&mut self, sum: &str) -> bool {
        let made = &mut self.made_blocks;
        let mut writing = made.writing.iter();
        let one = writing.find(|w| w.sum == sum && w.file.without_made_looks().is_some());
        if let Some(w) = one {
            let (number, of) = (w.number, Arc::clone(&w.of));
            made.bare.push(of);
            self.host.shell().session().try_blocks_again(Some(number));
            return true;
        }
        let mut aside = made.aside.iter_mut();
        if let Some(a) = aside.find(|a| a.sum.as_deref() == Some(sum))
            && let Some(bare) = a.file.without_made_looks()
        {
            (a.file, a.sum, a.has_failed) = (bare, None, false);
            return true;
        }
        false
    }

    /// What a copy of the real game shows of the block in the editor, as soon as that is stored: by its file, which is what a copy is made of. Whether there is more to be counted.
    fn look_at_the_ds(&mut self) -> bool {
        let Some(number) = self.made_blocks.open else {
            return false;
        };
        let found = {
            let session = self.host.shell().session();
            let s = session.state();
            let is_stored = matches!(
                s.block_kept(number),
                Some(BlockKept::Kept | BlockKept::Nothing)
            );
            let block = s.doc.own_block(number).filter(|b| !b.is_level());
            let file = s.building.blocks.record(number).and_then(|r| r.file());
            let is_new = is_stored && s.on_the_ds(number).is_none();
            let all = block.zip(file).zip(s.building.kit());
            all.filter(|_| is_new)
                .map(|((b, f), k)| (Arc::clone(b), Arc::clone(f), Arc::clone(k)))
        };
        let (Some((block, file, kit)), Some(rom)) = (found, &self.desk.game) else {
            self.made_blocks.count = None;
            return false;
        };
        let catalog = &kit.library().catalog;
        let known = self.made_blocks.count.take();
        let on = if self.made_blocks.bare.contains(&block) {
            OnTheDs::NotSeen(made_looks::NO_ROOM.into())
        } else if let Some(mut count) = known.filter(|c| c.is_for(&file)) {
            let on = rom.with_views(|_, vfs| count.next_piece(catalog, vfs));
            match on {
                Ok(Some(on)) => on,
                Ok(None) => {
                    self.made_blocks.count = Some(count);
                    return true;
                }
                Err(_) => OnTheDs::NotSeen(NOT_NOW.into()),
            }
        } else {
            // With the next picture: this one has the news from the library.
            self.made_blocks.count = Some(Count::begin(file));
            return true;
        };
        let mut session = self.host.shell().session();
        session.block_is_on_the_ds(number, block, on);
        false
    }

    /// Those that are to be stored, and are not on their way.
    fn blocks_that_wait(&self) -> Vec<(u32, Arc<MadeBlock>)> {
        let session = self.host.shell().session();
        let s = session.state();
        let all = s.blocks_only_here();
        let waits = all.filter(|(n, _)| {
            s.block_kept(*n) == Some(BlockKept::Waits) && !self.made_blocks.is_writing(*n)
        });
        waits.map(|(n, b)| (n, Arc::clone(b))).collect()
    }

    /// Notices what was changed since, and what the library has by now.
    fn see_blocks(&mut self) {
        let mut session = self.host.shell().session();
        let kit = session.state().building.kit();
        let kit = kit.map_or_else(Weak::new, Arc::downgrade);
        let made = &mut self.made_blocks;
        if !Weak::ptr_eq(&kit, &made.kit) {
            // What was on its way is aside by now.
            (made.kit, made.seen, made.writing) = (kit, BTreeMap::new(), Vec::new());
            (made.compared, made.open, made.puts_on) = (None, None, None);
            (made.looks, made.bare) = (None, Vec::new());
        }
        for (n, block) in session.state().doc.own_blocks() {
            let is_same = made.seen.get(&n).is_some_and(|(b, _)| b == block);
            if !is_same {
                made.seen.insert(n, (Arc::clone(block), Instant::now()));
            }
        }
        let library = &self.desk.library;
        for mut w in std::mem::take(&mut made.writing) {
            if let Some(item) = library.with_file(&w.sum) {
                session.block_is_stored(w.number, w.of, w.file, item.meant());
                continue;
            }
            if !w.has_failed && !library.is_changing() {
                (w.has_failed, made.again.is_settling) = (true, true);
                // Else it is tried without its look in a moment.
                if !(made.bare.contains(&w.of) && w.file.looks().next().is_some()) {
                    session.block_is_not_stored(w.number, Arc::clone(&w.of), NOT_NOW);
                }
            }
            made.writing.push(w);
        }
        // Another list: something in there may be gone, or another window's.
        if let Some(index) = library.index()
            && made.compared != Some(library.lists)
            && !library.is_changing()
        {
            made.compared = Some(library.lists);
            let mut all: Vec<&Item> = index.kept().filter(|i| i.kind == BLOCK).collect();
            all.sort_by_key(|i| std::cmp::Reverse(i.updated.unwrap_or(i.added)));
            let one = |i: &&Item| {
                let of = BlockName::parse(&i.block.as_ref()?.stands_for)?;
                let (item, name) = (i.meant(), i.name.clone());
                Some(Stored { item, name, of })
            };
            session.compare_blocks(all.iter().filter_map(one).collect());
        }
        // Whoever leaves the editor may have made room before, or somebody else has.
        let open = session.state().building.blocks.open();
        if let Some(left) = made.open.filter(|n| open != Some(*n)) {
            session.try_blocks_again(Some(left));
            made.puts_on = (!std::mem::take(&mut made.is_chosen)).then_some(left);
        }
        made.open = open;
        // They are at it again.
        made.puts_on = made.puts_on.filter(|n| open != Some(*n));
        if made.again.is_due(library) {
            session.try_blocks_again(None);
            made.aside.iter_mut().for_each(|a| a.has_failed = false);
            // Perhaps there is room for looks now.
            made.bare.clear();
        }
        drop(session);
        self.follow_asides();
    }

    /// The next step of each block whose game is closed.
    fn follow_asides(&mut self) {
        if self.made_blocks.aside.is_empty() || !self.desk.library.keeps_new() {
            return;
        }
        let mut stay = Vec::new();
        for mut a in std::mem::take(&mut self.made_blocks.aside) {
            let library = &self.desk.library;
            let is_changing = library.is_changing();
            if let Some(sum) = &a.sum {
                if library.with_file(sum).is_some() {
                    say("stored a block of a game that was closed");
                    continue;
                }
                if !is_changing {
                    (a.sum, a.has_failed) = (None, true);
                    self.made_blocks.again.is_settling = true;
                }
            }
            if let Some(after) = &a.after {
                if let Some(item) = library.with_file(after) {
                    (a.before, a.after) = (Some(item.meant()), None);
                } else if !is_changing {
                    // That one was not stored. This one has all that was in it.
                    a.after = None;
                }
            }
            if a.after.is_none() && a.sum.is_none() && !a.has_failed {
                let packed = Packed::of(&a.file);
                let kept = packed.and_then(|p| {
                    self.keep_packed(&a.file, &p, a.before.as_ref())?;
                    Ok(p.sum)
                });
                match kept {
                    Ok(sum) => a.sum = Some(sum),
                    Err(why) => match a.file.without_made_looks() {
                        // With the next turn.
                        Some(bare) => a.file = bare,
                        None => {
                            say(&format!("a block cannot be stored: {why}"));
                            a.has_failed = true;
                        }
                    },
                }
            }
            stay.push(a);
        }
        self.made_blocks.aside = stay;
    }

    /// What is only here, for whoever closes the window.
    fn tell_blocks(&mut self) {
        let aside = self.made_blocks.aside.iter();
        self.host.open_blocks = aside
            .map(|a| format!("the block \"{}\"", a.file.name))
            .collect();
        #[cfg(target_arch = "wasm32")]
        {
            let one = |a: &Aside| {
                Some(LeftBlock {
                    item: a.before.clone(),
                    file: Some({
                        // The next visit makes the look again: there is little room in that place.
                        let bare = a.file.without_made_looks();
                        bare.as_ref().unwrap_or(&a.file).write().ok()?
                    }),
                    now: None,
                })
            };
            let aside: Vec<LeftBlock> = self.made_blocks.aside.iter().filter_map(one).collect();
            let is_all_stored = aside.is_empty()
                && self.made_blocks.left.is_empty()
                && self.made_blocks.unopened == 0
                && {
                    let session = self.host.shell().session();
                    session.state().blocks_only_here().next().is_none()
                };
            self.host.tell_blocks_aside(aside);
            if is_all_stored {
                self.host.no_block_is_left();
            }
        }
    }

    fn store_block(&mut self, number: u32) {
        let (block, file, is_beside) = {
            let session = self.host.shell().session();
            let s = session.state();
            let block = s.doc.own_block(number).cloned();
            let Some(block) = block else { return };
            let record = s.building.blocks.record(number);
            let is_beside = record.is_some_and(|r| r.is_changed_elsewhere());
            (
                Arc::clone(&block),
                self.next_file_of(s, number, &block, None),
                is_beside,
            )
        };
        let kept = file.and_then(|(mut file, before)| {
            let mut packed = Packed::of(&file)?;
            let called = match self.keep_packed(&file, &packed, before.as_ref()) {
                Ok(called) => called,
                Err(why) => {
                    file = file.without_made_looks().ok_or(why)?;
                    packed = Packed::of(&file)?;
                    let called = self.keep_packed(&file, &packed, before.as_ref())?;
                    self.made_blocks.bare.push(Arc::clone(&block));
                    called
                }
            };
            Ok((file, before, packed.sum, called))
        });
        match kept {
            Ok((file, before, sum, called)) => {
                let mut session = self.host.shell().session();
                session.block_is_called(number, &block, &called);
                drop(session);
                let writing = &mut self.made_blocks.writing;
                writing.retain(|w| w.number != number);
                writing.push(Writing {
                    number,
                    of: block,
                    file,
                    before,
                    sum,
                    has_failed: false,
                });
                if is_beside {
                    self.notice(BESIDE.into(), true, None);
                }
            }
            Err(why) => {
                let why = match why.ends_with('.') {
                    true => why,
                    false => format!("This block can't be stored: {why}."),
                };
                let mut session = self.host.shell().session();
                session.block_is_not_stored(number, block, &why);
            }
        }
    }

    /// The file to store, and the thing in the library whose next version it is. `last`: a version that is on its way there.
    fn next_file_of(
        &self,
        s: &tmds_session::State,
        number: u32,
        block: &MadeBlock,
        last: Option<&BlockFile>,
    ) -> Result<(BlockFile, Option<Meant>), String> {
        let catalog = &s.building.kit().ok_or(NO_GAME)?.library().catalog;
        let made = self.made_of(block, catalog)?;
        let size = size_of(catalog, block.base)?;
        let next = s.next_file(number, &made, size, (new_id(), day()), last);
        let (mut file, before) = next.ok_or("it is not there any more")?;
        if last.is_none() {
            self.settle_id(&mut file, before.as_ref());
        }
        Ok((file, before))
    }

    /// Whatever is not stored yet is stored now, without waiting for the answer. What has changed since the state that is on its way has to wait for that.
    pub(super) fn store_blocks_now(&mut self) {
        self.see_blocks();
        if !self.desk.library.keeps_new() {
            return;
        }
        for (number, block) in self.blocks_that_wait() {
            self.make_ready(&block, true);
            self.store_block(number);
        }
    }

    /// The window goes this very moment. What has changed since the state that is on its way comes behind it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn store_the_last_blocks(&mut self) {
        self.store_blocks_now();
        let since = Instant::now();
        let ctx = egui::Context::default();
        while self.has_more_behind() && since.elapsed() < LAST {
            std::thread::sleep(Duration::from_millis(5));
            self.poll_library(&ctx);
            self.store_blocks_now();
        }
    }

    /// Whether something is to be stored that still waits for what is on its way.
    #[cfg(not(target_arch = "wasm32"))]
    fn has_more_behind(&self) -> bool {
        let session = self.host.shell().session();
        let s = session.state();
        let mut writing = self.made_blocks.writing.iter().filter(|w| !w.has_failed);
        let is_older = |w: &Writing| s.doc.own_block(w.number).is_some_and(|b| *b != w.of);
        let mut aside = self.made_blocks.aside.iter();
        writing.any(is_older) || aside.any(|a| a.after.is_some())
    }

    /// The game is about to be closed: what is on its way, and what comes behind it, goes on without it.
    pub(super) fn put_blocks_aside(&mut self) {
        self.store_blocks_now();
        for w in std::mem::take(&mut self.made_blocks.writing) {
            if w.has_failed {
                // Whoever has closed the game was asked.
                continue;
            }
            let now = {
                let session = self.host.shell().session();
                let now = session.state().doc.own_block(w.number).cloned();
                now.filter(|b| *b != w.of)
            };
            let newer = now.map(|b| {
                self.make_ready(&b, true);
                let session = self.host.shell().session();
                self.next_file_of(session.state(), w.number, &b, Some(&w.file))
            });
            let one = match newer {
                Some(Ok((file, _))) => Aside {
                    file,
                    before: w.before,
                    after: Some(w.sum),
                    sum: None,
                    has_failed: false,
                },
                _ => Aside {
                    file: w.file,
                    before: w.before,
                    after: None,
                    sum: Some(w.sum),
                    has_failed: false,
                },
            };
            self.made_blocks.aside.push(one);
        }
        self.tell_blocks();
    }

    /// Everything is to be forgotten.
    pub(super) fn forget_blocks(&mut self) {
        let mut session = self.host.shell().session();
        let all = session.state().doc.own_blocks().map(|(n, _)| n);
        let all: Vec<u32> = all.collect();
        all.into_iter().for_each(|n| session.drop_block(n));
        drop(session);
        self.made_blocks = MadeBlocks::default();
        self.host.open_blocks.clear();
    }

    /// What another tab or an earlier visit has not stored, once the game and the library are there, whatever page is shown. It goes on into the library as if its game had been closed.
    fn bring_left_blocks(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            let left = self.host.blocks_left_by_others();
            self.made_blocks.left.extend(left);
        }
        let library = &self.desk.library;
        let is_ready = !library.is_busy() && library.index().is_some() && self.desk.game.is_some();
        if self.made_blocks.left.is_empty() || !is_ready {
            return;
        }
        for one in std::mem::take(&mut self.made_blocks.left) {
            match self.left_file(&one) {
                Ok(None) => {}
                Ok(Some((file, before))) => self.made_blocks.aside.push(Aside {
                    file,
                    before,
                    after: None,
                    sum: None,
                    has_failed: false,
                }),
                Err(why) => {
                    say("a block that was not stored cannot be opened");
                    self.made_blocks.unopened += 1;
                    let text = format!("A block that was not stored can't be opened: {why}.");
                    self.notice(text, true, None);
                }
            }
        }
        self.follow_asides();
    }

    /// Its file, and the thing in the library whose next version it is. `None`: the tab has stored it after all, before it went.
    fn left_file(&self, one: &LeftBlock) -> Result<Option<(BlockFile, Option<Meant>)>, String> {
        let index = self.desk.library.index().ok_or("there is no library")?;
        // As it is there now, and not as it was when that tab went.
        let before = one.item.clone().filter(|(id, file)| {
            let there = index.item(id).filter(|i| !i.is_in_bin());
            there.is_some_and(|i| i.file == *file)
        });
        let (block, last) = one.read()?;
        let rom = self.desk.game.as_ref().ok_or(NO_GAME)?;
        // They are left without their look.
        let (made, size) = rom.with_views(|rom, vfs| {
            let library = TrackLibrary::from_rom(rom, vfs).map_err(|e| e.to_string())?;
            let kit = BlockKit::new(Arc::new(library));
            let catalog = &kit.library().catalog;
            let mut looks =
                MadeLooks::begin(&block, way_of(&kit, rom_of(self)?, &block), catalog, vfs)?;
            while !looks.is_ready() {
                looks.next_piece(catalog, vfs);
            }
            Ok::<_, String>((looks.finished(), size_of(catalog, block.base)?))
        })??;
        if let (None, Some(mut file)) = (&one.now, last.clone()) {
            // This very version, or a later one.
            let id = file.id.to_string();
            let is_it = |b: &BlockFacts| b.id == id && b.revision >= file.revision;
            let mut all = index.kept().filter_map(|i| i.block.as_ref());
            if all.any(is_it) {
                return Ok(None);
            }
            block.put_into(&mut file, &made);
            return Ok(Some((file, before)));
        }
        let (mut file, is_next) = block.next_file(last.as_ref(), &made, size, (new_id(), day()));
        let before = before.filter(|_| is_next);
        let facts = self.facts_of_block(&file);
        let is_it = |b: &BlockFacts| b.has_same_shapes(&facts) && b.name == facts.name;
        let mut all = index.kept().filter_map(|i| i.block.as_ref());
        if all.any(is_it) {
            return Ok(None);
        }
        self.settle_id(&mut file, before.as_ref());
        Ok(Some((file, before)))
    }

    /// By its id two files are versions of one block. So no second thing gets the id of one that is there, be it in the recycle bin; and an older version that somebody has put back beside the
    /// newer one becomes a block of its own when they change it.
    pub(super) fn settle_id(&self, file: &mut BlockFile, before: Option<&Meant>) {
        let index = self.desk.library.index();
        let mut all = index.into_iter().flat_map(|i: &Index| &i.items);
        let is = file.id.to_string();
        let is_other = |i: &Item| {
            let block = i.block.as_ref().filter(|b| b.id == is);
            block.is_some_and(|b| match before {
                None => true,
                Some((id, _)) => i.id != *id && !i.is_in_bin() && b.revision >= file.revision,
            })
        };
        if all.any(is_other) {
            (file.id, file.revision) = (new_id(), 1);
        }
    }

    /// Whoever leaves the editor finds their track with the block as it is now, if that has it: as soon as that is stored, and nobody drives there.
    fn put_on_the_tracks(&mut self) {
        let Some(number) = self.made_blocks.puts_on else {
            return;
        };
        let file = {
            let session = self.host.shell().session();
            let s = session.state();
            let block = s.doc.own_block(number);
            let mut writing = self.made_blocks.writing.iter();
            let on_its_way = |w: &&Writing| w.number == number && block == Some(&w.of);
            if let Some(w) = writing.find(on_its_way) {
                Some(w.file.clone())
            } else {
                match (block, s.block_kept(number)) {
                    (Some(_), Some(BlockKept::Kept)) => {
                        let record = s.building.blocks.record(number);
                        let file = record.and_then(|r| r.file());
                        file.map(|f| BlockFile::clone(f))
                    }
                    // It is not stored: then nothing is waited for either.
                    (Some(b), Some(BlockKept::Open(_))) => {
                        let next = self.next_file_of(s, number, b, None);
                        next.ok().map(|(file, _)| file)
                    }
                    (Some(_), Some(BlockKept::Waits)) => return,
                    _ => None,
                }
            }
        };
        let mut is_done = true;
        if let Some(file) = file.map(Rc::new) {
            for v in &mut self.source_views {
                is_done &= v.wear_next(&file);
            }
        }
        if is_done {
            self.made_blocks.puts_on = None;
        }
    }

    /// The blocks that go with the game for good: neither stored nor on their way. One of which a version is on its way comes behind that.
    pub(super) fn blocks_that_go(&self) -> Vec<String> {
        self.host
            .changed_blocks(&|n, _| self.made_blocks.is_writing(n))
    }

    /// The window is to be closed. Whether it has to stay for a moment, until everything is stored.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn blocks_before_closing(&mut self, ctx: &egui::Context) -> bool {
        // Its answers come here: a window that nobody sees has no frames.
        self.poll_library(ctx);
        if self.made_blocks.closing.is_none() {
            self.try_blocks_before_closing();
        }
        let since = *self.made_blocks.closing.get_or_insert_with(Instant::now);
        self.store_blocks_now();
        if self.desk.library.keeps_new() && since.elapsed() < LAST && self.made_blocks.waits() {
            ctx.request_repaint_after(Duration::from_millis(30));
            return true;
        }
        self.tell_blocks();
        self.made_blocks.closing = None;
        false
    }

    /// Once more, whatever was in the way, before anybody is asked. But only once for each state of a block, or the window would never close.
    #[cfg(not(target_arch = "wasm32"))]
    fn try_blocks_before_closing(&mut self) {
        let mut session = self.host.shell().session();
        let all = session.state().blocks_only_here();
        let all: Vec<(u32, Arc<MadeBlock>)> = all.map(|(n, b)| (n, Arc::clone(b))).collect();
        let tried = &mut self.made_blocks.tried_at_closing;
        for (n, block) in all {
            if !tried.contains(&block) {
                session.try_blocks_again(Some(n));
                tried.push(block);
            }
        }
    }
}

fn rom_of(app: &TmdsApp) -> Result<&RomSource, String> {
    app.desk.game.as_deref().ok_or_else(|| NO_GAME.into())
}

/// The way the road of a block goes: only the arrows of a boost need it. Where nobody has worked that out yet, it takes some hundredths of a second, once for each environment.
fn way_of(kit: &BlockKit, rom: &RomSource, block: &MadeBlock) -> u8 {
    match block.is_painted() {
        true => way_through(kit, rom, block.base),
        false => 1,
    }
}

/// The same of a block of the game.
pub fn way_through(kit: &BlockKit, rom: &RomSource, of: BlockName) -> u8 {
    let env = of.environment;
    if kit.fits(env).is_none() {
        let fits = rom.with_views(|_, vfs| Fits::from_game(kit.library(), vfs, env));
        if let Ok(Ok(fits)) = fits {
            kit.set_fits(fits);
        }
    }
    let level = kit.to_change(of, "".into());
    level.and_then(|b| kit.ends_of(&b)).map_or(1, |e| e.turn())
}

fn new_id() -> BlockId {
    BlockId(crate::host::chance().to_be_bytes())
}

/// The footprint of a block of the game.
fn size_of(catalog: &Catalog, of: BlockName) -> Result<[u8; 3], String> {
    let piece = catalog.env(of.environment).pieces.get(&of.id);
    let shape = piece.and_then(|p| catalog.shape(p));
    Ok(shape.ok_or("the game has no such block")?.size)
}

/// Today, as a block's file has it.
fn day() -> Option<Day> {
    Day::parse(&crate::tracks::drive::date(crate::host::today()?))
}
