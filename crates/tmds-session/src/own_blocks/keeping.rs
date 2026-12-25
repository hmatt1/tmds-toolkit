//! What belongs to a changed block beside what undo knows: its whole file, and how much of it the host has stored. **A file is never made anew:** what a newer version, or
//! somebody else, has written into it stays in there.

use std::sync::Arc;

use tmds_core::blocks::lift::points;
use tmds_core::blocks::{Base, BlockFile, BlockId, Day, OwnBlock, Thing};
use tmds_core::pieces::Catalog;
use tmds_core::vfs::Vfs;

use super::{MAX_BLOCKS, Made, MadeBlock};
use crate::document::{Part, Value};
use crate::error::{Error, Kind as Why};
use crate::history::Caller;
use crate::session::{Session, State};

/// A thing in the host's storage: its id, and the checksum of its bytes.
pub type Item = (String, String);

/// What belongs to a changed block and is not undone.
#[derive(Clone)]
pub struct BlockRecord {
    /// Who has made it in this project.
    pub(crate) made_by: Caller,
    /// Its file, as it was opened or stored last.
    file: Option<Arc<BlockFile>>,
    /// Where the host has that.
    item: Option<Item>,
    /// The block as it is in there.
    filed: Option<Arc<MadeBlock>>,
    /// Which state of it could not be stored, and why.
    trouble: Option<(Arc<MadeBlock>, Arc<str>)>,
}

impl BlockRecord {
    pub(crate) fn new(made_by: Caller) -> Self {
        Self {
            made_by,
            file: None,
            item: None,
            filed: None,
            trouble: None,
        }
    }

    /// Whether somebody may change it: the person always, a program its own.
    pub(crate) fn may_change(&self, who: Caller) -> bool {
        matches!(who, Caller::Person | Caller::Start) || self.made_by == who
    }

    /// The thing in the host's storage of which the next one is a new version.
    pub fn item(&self) -> Option<&Item> {
        self.item.as_ref()
    }
}

/// Where a changed block is besides this window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKept<'a> {
    /// It is as the game has it, or as it was in the file that somebody has opened: there is nothing to store.
    Nothing,
    Kept,
    /// It will be stored in a moment.
    Waits,
    /// Only here, and gone with the window. Why, if it is not that nothing is stored here at all.
    Open(Option<&'a str>),
}

impl State {
    /// `None`: there is no such block.
    pub fn block_kept(&self, number: u32) -> Option<BlockKept<'_>> {
        let block = self.doc.own_block(number)?;
        let record = self.building.blocks.record(number)?;
        if record.filed.as_ref() == Some(block) {
            let is_there = record.item.is_some();
            return Some(if is_there {
                BlockKept::Kept
            } else {
                BlockKept::Nothing
            });
        }
        if block.is_level() {
            return Some(BlockKept::Nothing);
        }
        let trouble = record.trouble.as_ref().filter(|(of, _)| of == block);
        Some(match trouble {
            Some((_, why)) => BlockKept::Open(Some(why)),
            None if self.building.are_stored() => BlockKept::Waits,
            None => BlockKept::Open(None),
        })
    }

    /// The blocks of which something is nowhere else, be it only for a moment.
    pub fn blocks_only_here(&self) -> impl Iterator<Item = (u32, &Arc<MadeBlock>)> {
        self.doc.own_blocks().filter(|(n, _)| {
            let kept = self.block_kept(*n);
            matches!(kept, Some(BlockKept::Waits | BlockKept::Open(_)))
        })
    }

    /// The block that came out of this thing of the host's storage.
    pub fn block_of_item(&self, item: &Item) -> Option<u32> {
        let mut all = self.doc.own_blocks();
        let is_it = |n| {
            let record = self.building.blocks.record(n);
            record.and_then(BlockRecord::item) == Some(item)
        };
        all.find(|(n, _)| is_it(*n)).map(|(n, _)| n)
    }

    /// The next version of a block's file, and the thing in the host's storage whose place it takes. `made`: what [`MadeBlock::made`] has given for it, and `size` its
    /// footprint in the game. `id`: for a block that is a new one.
    pub fn next_file(
        &self,
        number: u32,
        made: &Made,
        size: [u8; 3],
        (id, today): (BlockId, Option<Day>),
    ) -> Option<(BlockFile, Option<Item>)> {
        let block = self.doc.own_block(number)?;
        let record = self.building.blocks.record(number)?;
        let mut before = record.item.clone();
        let mut file = match &record.file {
            None => BlockFile::new(OwnBlock::clone(&made.own), id, &block.name, size),
            // Somebody has said that it is theirs, and this window never does: a change of it is another block, which says where it came from.
            Some(f) if f.author.is_some() || f.licence.is_some() => {
                before = None;
                f.as_ones_own(id)
            }
            Some(f) => {
                let mut next = BlockFile::clone(f);
                next.revision = f.revision.saturating_add(1);
                next
            }
        };
        file.block = Arc::clone(&made.own);
        file.name = block.name.to_string();
        file.changed = today.or(file.changed);
        file.made_from.add(Thing::Block(block.base), true, false);
        file.set_recipe(&made.recipe);
        Some((file, before))
    }
}

impl MadeBlock {
    /// Out of its file, as it can be changed here.
    ///
    /// # Errors
    /// In words, what it is that this version can't change.
    pub fn of_file(file: &BlockFile) -> Result<Self, String> {
        let recipe = file.recipe().ok_or(
            "it was not made in the block editor, so nobody knows how it came out of a block of the game",
        )?;
        let recipe = recipe.map_err(|e| e.to_string())?;
        if !recipe.is_understood() {
            return Err("a newer version of the toolkit has made it".into());
        }
        if recipe.base != Base::Game(file.stands_for()) {
            return Err("it was not made of the game's block for which it stands".into());
        }
        if file.looks().next().is_some() {
            return Err(
                "it has a look of its own, and the block editor can't change that along yet".into(),
            );
        }
        debug_assert_eq!(recipe.heights.len(), points(recipe.cells));
        Ok(Self {
            name: file.name.as_str().into(),
            base: file.stands_for(),
            cells: recipe.cells,
            heights: recipe.heights.clone().into(),
            opened: Some(Arc::new(recipe)),
        })
    }

    /// Whether what is driven on in its file is what comes out of the recipe in there. Else whoever changed one point would change all of it.
    ///
    /// # Errors
    /// In words: it is not, or it can't be made here.
    pub fn check(&self, file: &BlockFile, catalog: &Catalog, vfs: &Vfs<'_>) -> Result<(), String> {
        match self.made(catalog, vfs)? {
            Some(made) if made.own == file.block => Ok(()),
            _ => Err("its shape was changed outside the block editor".into()),
        }
    }
}

impl Session {
    /// Puts a block into the project, which is no step: undo never makes one vanish. Its number.
    pub(super) fn add_block(
        &mut self,
        block: Arc<MadeBlock>,
        record: BlockRecord,
        open: bool,
    ) -> Result<u32, Error> {
        if self.state().doc.own_blocks().count() >= MAX_BLOCKS {
            return Err(Error::too_large("changed blocks in a project", MAX_BLOCKS));
        }
        let number = self.next_ghost();
        self.edit_at_start("A block", |cx| {
            cx.set(Part::Block(number), Some(Value::Block(block)));
            Ok(())
        })?;
        self.took_number(number);
        let blocks = &mut self.state_mut().building.blocks;
        blocks.records.insert(number, record);
        if open {
            blocks.open = Some(number);
        }
        self.turned();
        Ok(number)
    }

    /// Takes a block out of its file into the editor. `item`: where the host has that file, if it has. Its number.
    ///
    /// # Errors
    /// `refused_file` with what this version can't change of it; `too_large` if there are too many.
    pub fn bring_block(&mut self, file: BlockFile, item: Option<Item>) -> Result<u32, Error> {
        let known = item.as_ref().and_then(|i| self.state().block_of_item(i));
        if let Some(number) = known {
            // It is here, with what was done since.
            self.state_mut().building.blocks.open = Some(number);
            self.turned();
            return Ok(number);
        }
        let block = MadeBlock::of_file(&file).map_err(|e| Error::new(Why::RefusedFile, e))?;
        let block = Arc::new(block);
        let record = BlockRecord {
            file: Some(Arc::new(file)),
            item,
            filed: Some(Arc::clone(&block)),
            ..BlockRecord::new(Caller::Person)
        };
        self.add_block(block, record, true)
    }

    /// The host has stored this state of a block, in this file.
    pub fn block_is_stored(
        &mut self,
        number: u32,
        of: Arc<MadeBlock>,
        file: BlockFile,
        item: Item,
    ) {
        let records = &mut self.state_mut().building.blocks.records;
        if let Some(r) = records.get_mut(&number) {
            (r.file, r.item) = (Some(Arc::new(file)), Some(item));
            (r.filed, r.trouble) = (Some(of), None);
            self.turned();
        }
    }

    /// It could not store this state of it. `why`: a whole sentence, for the person.
    pub fn block_is_not_stored(&mut self, number: u32, of: Arc<MadeBlock>, why: &str) {
        let records = &mut self.state_mut().building.blocks.records;
        if let Some(r) = records.get_mut(&number) {
            r.trouble = Some((of, why.into()));
            self.turned();
        }
    }
}
