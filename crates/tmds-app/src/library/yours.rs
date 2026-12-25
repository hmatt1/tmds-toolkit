//! The blocks of the library for the builder (`docs/studio/track-builder.md` 9.1): each as a track would carry it. The list of the library has only checksums, so each file is read once, one after
//! the other, and only while somebody builds.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::build::{Carried, NotCarried};

use super::TmdsApp;
use crate::library::index::{BLOCK, Item};
use crate::library::store::{Answer, Trouble};
use crate::viewers::YourBlock;

type Read = Result<Arc<Carried>, NotCarried>;

/// What is known of the files.
#[derive(Default)]
pub struct KnownBlocks {
    /// By the hash of the file. `None`: it could not be read, and is not tried again.
    known: HashMap<String, Option<Read>>,
    /// The file that is being read for this.
    reads: Option<String>,
    /// The list of the library that the views have.
    told: Option<u64>,
}

impl TmdsApp {
    /// In every turn: reads the next one, or tells the views once all are known.
    pub(super) fn know_your_blocks(&mut self) {
        let is_building = {
            let studio = self.host.studio();
            let s = studio.read();
            s.building.open().is_some()
        };
        let desk = &mut self.desk;
        let (library, blocks) = (&mut desk.library, &mut desk.your_blocks);
        let lists = library.lists;
        if !is_building || blocks.told == Some(lists) || library.is_changing() {
            return;
        }
        if blocks.reads.is_some() {
            return;
        }
        let all = library.index().into_iter().flat_map(|i| i.kept());
        let mut all: Vec<Item> = all.filter(|i| i.kind == BLOCK).cloned().collect();
        // As the block editor offers them.
        all.sort_by_key(|i| std::cmp::Reverse(i.updated.unwrap_or(i.added)));
        if let Some(next) = all.iter().find(|i| !blocks.known.contains_key(&i.file)) {
            blocks.reads = Some(next.file.clone());
            library.read(next);
            return;
        }
        blocks.told = Some(lists);
        blocks
            .known
            .retain(|file, _| all.iter().any(|i| i.file == *file));
        let one = |i: &Item| {
            Some(YourBlock {
                item: i.meant(),
                name: i.name.clone(),
                of: BlockName::parse(&i.block.as_ref()?.stands_for)?,
                block: blocks.known.get(&i.file)?.clone()?,
            })
        };
        let all: Rc<[YourBlock]> = all.iter().filter_map(one).collect();
        for v in &mut self.source_views {
            v.your_blocks(&all);
        }
    }

    /// A file out of the library is there. Whether it was read for this alone.
    pub(super) fn learns_of_a_block(&mut self, item: &Item, bytes: &Answer<Vec<u8>>) -> bool {
        let desk = &mut self.desk;
        let blocks = &mut desk.your_blocks;
        if blocks.reads.take_if(|file| *file == item.file).is_none() {
            return false;
        }
        let read = match bytes {
            Ok(bytes) => {
                let file = BlockFile::read(bytes).ok();
                file.map(|f| Carried::of(&f).map(Arc::new))
            }
            Err(why) => {
                if *why != Trouble::Damaged {
                    desk.unread.insert(item.id.clone(), *why);
                }
                None
            }
        };
        blocks.known.insert(item.file.clone(), read);
        !desk.wanted.iter().any(|(id, _)| *id == item.id)
    }

    /// Another game is open: its views know nothing yet.
    pub(super) fn tell_your_blocks_again(&mut self) {
        self.desk.your_blocks.told = None;
    }
}
