//! What belongs to a changed block beside what undo knows: its whole file, and how much of it the host has stored. **A file is never made anew:** what a newer version, or
//! somebody else, has written into it stays in there.

use std::collections::BTreeMap;
use std::sync::Arc;

use tmds_core::blocks::lift::{fields, points};
use tmds_core::blocks::{
    Base, BlockFile, BlockId, BlockName, Day, Ground, OwnBlock, Recipe, Thing,
};
use tmds_core::pieces::Catalog;
use tmds_core::vfs::Vfs;

use super::{MAX_BLOCKS, Made, MadeBlock};
use crate::document::{Part, Value};
use crate::error::{Error, Kind as Why};
use crate::history::Caller;
use crate::session::{Session, State};

/// A thing in the host's storage: its id, and the checksum of its bytes.
pub type Item = (String, String);

/// What has become of a block's thing in the host's storage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Place {
    #[default]
    Here,
    /// Somebody has deleted it, or it is in the recycle bin.
    Gone,
    /// Another window has stored a version of its own there.
    Changed,
}

/// A block that is not stored as it is now, for a host that is about to go: what it takes to have it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftBlock {
    /// Its thing in the host's storage, as this one knew it.
    pub item: Option<Item>,
    /// Its file, as it was stored last.
    pub file: Option<Vec<u8>>,
    /// What has been done to it since, and what it is called. `None`: the file is all of it.
    pub now: Option<(String, Vec<u8>)>,
}

/// What belongs to a changed block and is not undone.
#[derive(Clone)]
pub struct BlockRecord {
    /// Who has made it in this project.
    pub(crate) made_by: Caller,
    /// Its file, as it was opened or stored last.
    file: Option<Arc<BlockFile>>,
    /// Where the host has that.
    item: Option<Item>,
    place: Place,
    /// The block as it is in there.
    filed: Option<Arc<MadeBlock>>,
    /// What the host calls the thing, where that is another name than the one in the file, and that one.
    called: Option<(Arc<str>, Arc<str>)>,
    /// Which state of it could not be stored, and why.
    trouble: Option<(Arc<MadeBlock>, Arc<str>)>,
    /// What a copy of the real game shows of that state.
    on_the_ds: Option<(Arc<MadeBlock>, OnTheDs)>,
}

/// What a copy of the real game shows of a block that is stored: only what is in its file. The host tells it, which has the game's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnTheDs {
    /// The block as it is here. Polygons and corners, near and in the distance: the most of its heights.
    Seen([[usize; 2]; 2]),
    /// The game's own. Why, in a whole sentence.
    NotSeen(Arc<str>),
}

impl BlockRecord {
    pub(crate) fn new(made_by: Caller) -> Self {
        Self {
            made_by,
            file: None,
            item: None,
            place: Place::Here,
            filed: None,
            called: None,
            trouble: None,
            on_the_ds: None,
        }
    }

    /// Whether somebody may change it: the person always, a program its own.
    pub(crate) fn may_change(&self, who: Caller) -> bool {
        matches!(who, Caller::Person | Caller::Start) || self.made_by == who
    }

    /// The thing in the host's storage of which the next one is a new version.
    pub fn item(&self) -> Option<&Item> {
        self.item.as_ref().filter(|_| self.place == Place::Here)
    }

    /// Its file, as it was opened or stored last.
    pub fn file(&self) -> Option<&Arc<BlockFile>> {
        self.file.as_ref()
    }

    /// Another window has stored something else in its place: the next version of this one is a block of its own.
    pub fn is_changed_elsewhere(&self) -> bool {
        self.item.is_some() && self.place == Place::Changed
    }
}

/// A block in the host's storage, as its list has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Its id there, and the checksum of its file.
    pub item: Item,
    pub name: String,
    /// The block of the game that it was made of.
    pub of: BlockName,
}

/// Where a changed block is besides this window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKept<'a> {
    /// It is as the game has it, or as it was in the file that somebody has opened: there is nothing to store.
    Nothing,
    Kept,
    /// Somebody has deleted it in the storage, and has not changed it since.
    Deleted,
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
            return Some(match (&record.item, record.place) {
                (None, _) => BlockKept::Nothing,
                (_, Place::Gone) => BlockKept::Deleted,
                _ => BlockKept::Kept,
            });
        }
        // Whoever makes a stored hill flat again wants to find it flat.
        if block.is_level() && record.item().is_none() {
            return Some(BlockKept::Nothing);
        }
        let trouble = record.trouble.as_ref().filter(|(of, _)| of == block);
        Some(match trouble {
            Some((_, why)) => BlockKept::Open(Some(why)),
            None if self.building.are_stored() => BlockKept::Waits,
            None => BlockKept::Open(None),
        })
    }

    /// `None`: the host has not told it for the block as it is now.
    pub fn on_the_ds(&self, number: u32) -> Option<&OnTheDs> {
        let block = self.doc.own_block(number)?;
        let told = self.building.blocks.record(number)?.on_the_ds.as_ref();
        told.filter(|(of, _)| of == block).map(|(_, on)| on)
    }

    /// What a block is called for the person. In the host's storage somebody may have given it another name, and that one counts until it gets a new one here.
    pub fn block_name(&self, number: u32) -> Option<&Arc<str>> {
        let name = &self.doc.own_block(number)?.name;
        let record = self.building.blocks.record(number)?;
        let called = record.called.as_ref().filter(|(was, _)| was == name);
        Some(called.map_or(name, |(_, now)| now))
    }

    /// The blocks in the storage that were made of the same one as this, the newest first: as long as nothing was done to this one, somebody may rather want to go on with one of those.
    pub fn made_before(&self, number: u32) -> &[Stored] {
        let is_new = self
            .building
            .blocks
            .record(number)
            .is_some_and(|r| r.filed.is_none());
        let block = self
            .doc
            .own_block(number)
            .filter(|b| is_new && b.is_level());
        // Whoever has another one of it here has asked for a second.
        let is_alone = |b: &&Arc<MadeBlock>| {
            let mut all = self.doc.own_blocks();
            all.all(|(n, other)| n == number || other.base != b.base)
        };
        let block = block.filter(is_alone);
        let of = block.and_then(|b| self.building.blocks.stored.get(&b.base));
        of.map_or(&[], Vec::as_slice)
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

    /// The next version of a block's file, and the thing in the host's storage whose place it takes. `made`: what [`MadeBlock::made_for_a_file`] has given for it, and `size`
    /// its footprint in the game. `id`: for a block that is a new one. `last`: a version that is on its way there already; this one comes behind it.
    pub fn next_file(
        &self,
        number: u32,
        made: &Made,
        size: [u8; 3],
        (id, today): (BlockId, Option<Day>),
        last: Option<&BlockFile>,
    ) -> Option<(BlockFile, Option<Item>)> {
        let block = self.doc.own_block(number)?;
        let record = self.building.blocks.record(number)?;
        let last = last.or(record.file.as_deref());
        let (file, is_next) = block.next_file(last, made, size, (id, today));
        let before = record.item().filter(|_| is_next).cloned();
        Some((file, before))
    }
}

fn grounds_of(recipe: &Recipe) -> Arc<[Option<Ground>]> {
    match &recipe.grounds {
        Some((_, all)) => all.clone().into(),
        None => vec![None; fields(recipe.cells)].into(),
    }
}

impl LeftBlock {
    /// The block as it was, and the file that was stored of it last.
    ///
    /// # Errors
    /// Why it can't be read, in words.
    pub fn read(&self) -> Result<(MadeBlock, Option<BlockFile>), String> {
        let read = |bytes: &Vec<u8>| BlockFile::read(bytes).map_err(|e| e.to_string());
        let file = self.file.as_ref().map(read).transpose()?;
        let filed = file.as_ref().map(MadeBlock::of_file).transpose()?;
        let block = match (&self.now, &filed) {
            (None, Some(filed)) => filed.clone(),
            (None, None) => return Err("there is nothing in it".into()),
            (Some((name, recipe)), _) => {
                let recipe = Recipe::read(recipe).map_err(|e| e.to_string())?;
                let Base::Game(base) = recipe.base else {
                    return Err("it is not made of a block of the game".into());
                };
                let has_more = recipe.holes.is_some();
                let opened = filed.as_ref().and_then(|f| f.opened.clone());
                MadeBlock {
                    name: name.as_str().into(),
                    base,
                    cells: recipe.cells,
                    heights: recipe.heights.clone().into(),
                    grounds: grounds_of(&recipe),
                    opened: opened.or_else(|| has_more.then(|| Arc::new(recipe))),
                }
            }
        };
        Ok((block, file))
    }
}

impl MadeBlock {
    /// The version of its file that comes after `last`, and whether it is one: it does not take the place of somebody else's. For the rest see [`State::next_file`].
    pub fn next_file(
        &self,
        last: Option<&BlockFile>,
        made: &Made,
        size: [u8; 3],
        (id, today): (BlockId, Option<Day>),
    ) -> (BlockFile, bool) {
        let mut is_next = true;
        let mut file = match last {
            None => BlockFile::new(OwnBlock::clone(&made.own), id, &self.name, size),
            // Somebody has said that it is theirs, and this window never does: a change of it is another block, which says where it came from.
            Some(f) if f.author.is_some() || f.licence.is_some() => {
                is_next = false;
                f.as_ones_own(id)
            }
            Some(f) => {
                let mut next = BlockFile::clone(f);
                next.revision = f.revision.saturating_add(1);
                next
            }
        };
        self.put_into(&mut file, made);
        file.name = self.name.to_string();
        file.changed = today.or(file.changed);
        (file, is_next)
    }

    /// What was made of it, in place of what is in this file.
    pub fn put_into(&self, file: &mut BlockFile, made: &Made) {
        file.block = Arc::clone(&made.own);
        file.remove_old_ready_looks();
        let has_look = file.looks().next().is_some();
        file.made_from.add(Thing::Block(self.base), true, has_look);
        file.set_recipe(&made.recipe);
    }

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
        // One that came out of the recipe is made anew with each change.
        if file.looks_from_elsewhere().next().is_some() {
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
            grounds: grounds_of(&recipe),
            opened: Some(Arc::new(recipe)),
        })
    }

    /// Whether what is driven on in its file is what comes out of the recipe in there. Else whoever changed one point would change all of it.
    ///
    /// # Errors
    /// In words: it is not, or it can't be made here.
    pub fn check(&self, file: &BlockFile, catalog: &Catalog, vfs: &Vfs<'_>) -> Result<(), String> {
        // Its looks were held against their checksums: a later version may make others out of the same recipe.
        let mut driven = OwnBlock::clone(&file.block);
        for part in [&mut driven.ground, &mut driven.raised] {
            (part.look, part.far) = (None, None);
        }
        match *self.made_for_a_file(catalog, vfs)?.own == driven {
            true => Ok(()),
            false => Err("its shape was changed outside the block editor".into()),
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

    /// A block is not in the project any more, and no step is about it any longer.
    pub fn drop_block(&mut self, number: u32) {
        self.forget_block(number);
        let blocks = &mut self.state_mut().building.blocks;
        blocks.records.remove(&number);
        blocks.open = blocks.open.filter(|n| *n != number);
        self.turned();
    }

    /// Somebody has changed it for a place on a track, and has gone back there. **From then on it is one step together with its place:** undo goes on with the track, and does not stop at each
    /// point that was pulled.
    pub fn settle_block(&mut self, number: u32) {
        self.settle_steps_of(number);
        self.turned();
    }

    /// The host's storage has changed. `all`: what blocks it has, the newest first. What is deleted or newer there goes out of the project, unless it is in the
    /// editor or somebody has changed it here since.
    pub fn compare_blocks(&mut self, all: Vec<Stored>) {
        let there: BTreeMap<&str, &Stored> = all.iter().map(|s| (&*s.item.0, s)).collect();
        for r in self.state_mut().building.blocks.records.values_mut() {
            let Some((id, sum)) = &r.item else { continue };
            let place = match there.get(&**id) {
                None => Place::Gone,
                Some(now) if now.item.1 == *sum => {
                    let was = r.filed.as_ref().map(|b| Arc::clone(&b.name));
                    r.called = was.map(|was| (was, now.name.as_str().into()));
                    Place::Here
                }
                Some(_) => Place::Changed,
            };
            if std::mem::replace(&mut r.place, place) != place {
                // It could not take the place of that one, but it can have one of its own.
                r.trouble = None;
            }
        }
        let s = self.state();
        let blocks = &s.building.blocks;
        let is_old = |n: &u32| {
            let record = blocks.records.get(n);
            let filed = record.filter(|r| r.place != Place::Here);
            filed.is_some_and(|r| r.filed.as_ref() == s.doc.own_block(*n))
        };
        let here = s.doc.own_blocks().map(|(n, _)| n);
        let here = here.filter(|n| blocks.open != Some(*n) && is_old(n));
        let old: Vec<u32> = here.collect();
        old.into_iter().for_each(|n| self.drop_block(n));
        let mut stored: BTreeMap<BlockName, Vec<Stored>> = BTreeMap::new();
        for one in all {
            stored.entry(one.of).or_default().push(one);
        }
        self.state_mut().building.blocks.stored = stored;
        self.turned();
    }

    /// What could not be stored is to be tried again: this one, or all of them.
    pub fn try_blocks_again(&mut self, only: Option<u32>) {
        let all = self.state_mut().building.blocks.records.iter_mut();
        let all = all.filter(|(n, _)| only.is_none_or(|o| o == **n));
        all.for_each(|(_, r)| r.trouble = None);
        self.turned();
    }

    /// A state of a block is on its way into the storage, where it will be called so.
    pub fn block_is_called(&mut self, number: u32, of: &MadeBlock, name: &str) {
        let records = &mut self.state_mut().building.blocks.records;
        if let Some(r) = records.get_mut(&number) {
            r.called = Some((Arc::clone(&of.name), name.into()));
            self.turned();
        }
    }

    /// The blocks that are not stored as they are now. For that no file of the game is needed. Without looks: a browser has little room there, and the next visit makes them again.
    pub fn blocks_to_put_aside(&self) -> Vec<LeftBlock> {
        let s = self.state();
        let one = |(n, b): (u32, &Arc<MadeBlock>)| {
            let record = s.building.blocks.record(n)?;
            Some(LeftBlock {
                item: record.item.clone(),
                file: record.file.as_ref().and_then(|f| {
                    let bare = f.without_made_looks();
                    bare.as_ref().unwrap_or(f).write().ok()
                }),
                now: Some((b.name.to_string(), b.recipe().write())),
            })
        };
        s.blocks_only_here().filter_map(one).collect()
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
            r.place = Place::Here;
            (r.filed, r.trouble) = (Some(of), None);
            r.on_the_ds = None;
            self.turned();
        }
    }

    /// What a copy of the real game shows of this state of it.
    pub fn block_is_on_the_ds(&mut self, number: u32, of: Arc<MadeBlock>, on: OnTheDs) {
        let records = &mut self.state_mut().building.blocks.records;
        if let Some(r) = records.get_mut(&number) {
            r.on_the_ds = Some((of, on));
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
