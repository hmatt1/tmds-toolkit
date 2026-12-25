//! Blocks that are changed in the block editor, and the library: a part of `app.rs` (`docs/studio/block-editor.md` 7.2). A second after its last change a block is stored
//! as a whole file (`own_blocks.rs`), at once when somebody leaves the editor, and before the game or the window is closed. What is stored of it the session knows
//! (`tmds-session`, `own_blocks/keeping.rs`).

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use eframe::egui;
use tmds_core::blocks::{BlockFile, BlockId, Day};
use tmds_session::build::BlockKit;
use tmds_session::own_blocks::{BlockKept, MadeBlock};
use web_time::{Duration, Instant};

use super::flow::{FIRST_VIEW, Page};
use super::{TmdsApp, view_named};
use crate::library::index::Meant;

/// So long after the last change a block is stored.
const REST: Duration = Duration::from_secs(1);
/// So long a window that is closed stays for what is still being stored.
#[cfg(not(target_arch = "wasm32"))]
const LAST: Duration = Duration::from_secs(5);

const NOT_NOW: &str =
    "This block could not be stored just now. It is tried again with your next change.";

/// A state of a block that is on its way into the library.
struct Writing {
    number: u32,
    of: Arc<MadeBlock>,
    file: BlockFile,
    /// The hash of its bytes, by which it is found there.
    sum: String,
    /// The library has answered, and it is not there. It may still come, if that was only slow.
    has_failed: bool,
}

#[derive(Default)]
pub struct MadeBlocks {
    /// The blocks of the game for which all of this is: with another one the numbers begin anew.
    kit: Weak<BlockKit>,
    /// Each block as it was looked at last, and since when it has been so.
    seen: BTreeMap<u32, (Arc<MadeBlock>, Instant)>,
    writing: Vec<Writing>,
    /// The window is being closed since then, as soon as everything is stored.
    #[cfg(not(target_arch = "wasm32"))]
    pub closing: Option<Instant>,
}

impl MadeBlocks {
    fn is_writing(&self, number: u32) -> bool {
        let mut all = self.writing.iter();
        all.any(|w| w.number == number && !w.has_failed)
    }
}

impl TmdsApp {
    /// Takes a block out of its file into the block editor, and shows that. `item`: its thing in the library, if it is out of there; what is stored then takes its place. Whether
    /// it can be changed; if not, it is said why.
    // The button is on the page of a block (own-blocks.md 8), and comes with `IS_OFFERED`.
    #[cfg_attr(not(test), allow(dead_code))]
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

    /// In every turn: what has come of the last ones, and what is to be stored now.
    pub(super) fn follow_made_blocks(&mut self, ctx: &egui::Context) {
        self.see_blocks();
        if !self.desk.library.keeps_new() {
            return;
        }
        let open = self.open_block();
        let mut next: Option<Duration> = None;
        for (number, _) in self.blocks_that_wait() {
            let since = self.made_blocks.seen.get(&number).map(|s| s.1.elapsed());
            let left = REST.saturating_sub(since.unwrap_or_default());
            if open != Some(number) || left.is_zero() {
                self.store_block(number);
            } else {
                next = Some(next.map_or(left, |n| n.min(left)));
            }
        }
        // Nobody has to move the mouse for it.
        if let Some(left) = next {
            ctx.request_repaint_after(left);
        }
    }

    fn open_block(&self) -> Option<u32> {
        let session = self.host.shell().session();
        session.state().building.blocks.open()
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
            // What is on its way gets there all the same.
            (made.kit, made.seen, made.writing) = (kit, BTreeMap::new(), Vec::new());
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
                w.has_failed = true;
                session.block_is_not_stored(w.number, Arc::clone(&w.of), NOT_NOW);
            }
            made.writing.push(w);
        }
    }

    fn store_block(&mut self, number: u32) {
        let (block, file) = {
            let session = self.host.shell().session();
            let block = session.state().doc.own_block(number).cloned();
            let Some(block) = block else { return };
            let file = self.next_file_of(session.state(), number, &block);
            (block, file)
        };
        let kept = file.and_then(|(file, before)| {
            let bytes = file.write().map_err(|e| format!("{e}"))?;
            self.keep_block(&file, before.as_ref())?;
            Ok((file, sha1_smol::Sha1::from(&bytes).digest().to_string()))
        });
        match kept {
            Ok((file, sum)) => {
                let writing = &mut self.made_blocks.writing;
                writing.retain(|w| w.number != number);
                writing.push(Writing {
                    number,
                    of: block,
                    file,
                    sum,
                    has_failed: false,
                });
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

    /// The file to store, and the thing in the library whose next version it is.
    fn next_file_of(
        &self,
        s: &tmds_session::State,
        number: u32,
        block: &MadeBlock,
    ) -> Result<(BlockFile, Option<Meant>), String> {
        const NO_GAME: &str = "no game is open";
        let rom = self.desk.game.as_ref().ok_or(NO_GAME)?;
        let catalog = &s.building.kit().ok_or(NO_GAME)?.library().catalog;
        let made = rom.with_views(|_, vfs| block.made(catalog, vfs))??;
        let made = made.ok_or("it is as the game has it")?;
        let pieces = &catalog.env(block.base.environment).pieces;
        let shape = pieces.get(&block.base.id).and_then(|p| catalog.shape(p));
        let size = shape.ok_or("the game has no such block")?.size;
        let id = BlockId(crate::host::chance().to_be_bytes());
        let next = s.next_file(number, &made, size, (id, day()));
        next.ok_or_else(|| "it is not there any more".into())
    }

    /// Whatever is not stored yet is stored now, without waiting for the answer.
    pub(super) fn store_blocks_now(&mut self) {
        self.see_blocks();
        if !self.desk.library.keeps_new() {
            return;
        }
        let session = self.host.shell().session();
        let s = session.state();
        // Also what has changed since the state that is on its way, once it is known which thing that becomes.
        let all = s.blocks_only_here();
        let all = all.filter(|(n, _)| s.block_kept(*n) == Some(BlockKept::Waits));
        let has_a_thing = |n: u32| {
            let record = s.building.blocks.record(n);
            record.is_some_and(|r| r.item().is_some())
        };
        let writing = &self.made_blocks.writing;
        let all = all.filter(|(n, b)| {
            let mut on_its_way = writing.iter().filter(|w| w.number == *n && !w.has_failed);
            on_its_way.all(|w| w.of != **b && has_a_thing(*n))
        });
        let all: Vec<u32> = all.map(|(n, _)| n).collect();
        drop(session);
        for number in all {
            self.store_block(number);
        }
    }

    /// The blocks that go with the game: neither stored nor on their way.
    pub(super) fn blocks_that_go(&self) -> Vec<String> {
        let writing = &self.made_blocks.writing;
        self.host.changed_blocks(&|n, b| {
            let mut all = writing.iter();
            all.any(|w| w.number == n && !w.has_failed && *w.of == *b)
        })
    }

    /// The window is to be closed. Whether it has to stay for a moment, until everything is stored.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn blocks_before_closing(&mut self, ctx: &egui::Context) -> bool {
        // Its answers come here: a window that nobody sees has no frames.
        self.poll_library(ctx);
        self.see_blocks();
        let since = *self.made_blocks.closing.get_or_insert_with(Instant::now);
        if self.desk.library.keeps_new() && since.elapsed() < LAST {
            for (number, _) in self.blocks_that_wait() {
                self.store_block(number);
            }
            if self.made_blocks.writing.iter().any(|w| !w.has_failed) {
                ctx.request_repaint_after(Duration::from_millis(30));
                return true;
            }
        }
        self.made_blocks.closing = None;
        false
    }
}

/// Today, as a block's file has it.
fn day() -> Option<Day> {
    Day::parse(&crate::tracks::drive::date(crate::host::today()?))
}
