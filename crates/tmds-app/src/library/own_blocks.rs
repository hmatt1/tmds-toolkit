//! Blocks of one's own in the library, and the drives on them: a part of `flow.rs` (`docs/studio/own-blocks.md` 8). A block is a single file like a model, with a page of its own; what it has
//! besides is the way onto a track, and that a drive finds the one it was made on.

use std::rc::Rc;

use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::tracks::{CustomSource, TrackSource};

use super::on_track::Fits;
use super::{Do, TmdsApp, Want, view_named};
use crate::library::block_facts::{BlockFacts, DrivenOn, OnBlocks};
use crate::library::bytes_to_keep;
use crate::library::ghost::{Facts, RaceKind, race_name};
use crate::library::index::{
    BLOCK, Edit, GHOST, Index, Item, MAX_BLOCK, MAX_BLOCKS, Meant, NewItem, OTHER, how,
};
use crate::library::rules;

/// A drive that is to be watched as soon as its block has come out of the library.
pub struct Awaited {
    file: String,
    /// The track as it was driven on, and the same one with the game's blocks.
    on: TrackSource,
    plain: TrackSource,
}

const SEVERAL: &str = "with several blocks of somebody's own. This version of the toolkit can only put one at a time on a track";

impl TmdsApp {
    /// Puts it in place of the game's on the tracks of the window, and shows them.
    pub(in crate::app) fn use_block(&mut self, file: &Rc<BlockFile>) -> bool {
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, super::FIRST_VIEW);
        self.desk.page = super::Page::Views;
        let mut used = Ok(());
        for v in &mut self.source_views {
            used = used.and(v.use_block(file));
        }
        if let Err(why) = &used {
            self.warn(format!("This block can't be used: {why}."), None);
        }
        used.is_ok()
    }

    /// Stores it. `before`: the thing in the library of which this is the next version. What came of it is said when it has come, as with every single file.
    ///
    /// # Errors
    /// Why it can't be stored, for the person.
    pub(in crate::app) fn keep_block(
        &mut self,
        file: &BlockFile,
        before: Option<&Meant>,
    ) -> Result<(), String> {
        let bytes = file.write().map_err(|e| e.to_string())?;
        let len = bytes.len() as u64;
        if len > MAX_BLOCK {
            return Err(format!(
                "This block has {}, and up to {} can be stored. It stays open until you close it. Smaller pictures in its look help.",
                rules::size(len),
                rules::size(MAX_BLOCK)
            ));
        }
        let index = self.desk.library.index();
        let old = before.and_then(|(id, file)| index?.item(id).filter(|i| i.file == *file));
        let there = index.map_or(0, Index::blocks_len);
        if there + len > MAX_BLOCKS + old.map_or(0, |i| i.len) {
            return Err(format!(
                "There is no room for this block: all blocks together can have {}, those in the recycle bin included. Delete one there for good.",
                rules::size(MAX_BLOCKS)
            ));
        }
        let items = index.into_iter().flat_map(Index::kept);
        let others = items.filter(|i| old.is_none_or(|o| o.id != i.id));
        let taken: Vec<&str> = others.map(|i| i.name.as_str()).collect();
        let new = NewItem {
            kind: BLOCK,
            name: rules::accepted(&file.name, &taken).unwrap_or_else(|| "A block".into()),
            file: sha1_smol::Sha1::from(&bytes).digest().to_string(),
            len,
            source: None,
            ghost: None,
            block: Some(BlockFacts::of(file)),
            on: None,
            look: None,
            from: None,
            by_itself: false,
        };
        let edit = match old {
            None => Edit::Keep(new),
            Some(old) => {
                let (id, file) = old.meant();
                // A stored drive on a shape that only the old one has still needs it (own-blocks.md 4.4).
                match self.drives_on_block(old, new.block.as_ref()) {
                    0 => Edit::Rewrite { id, file, new },
                    _ => Edit::Replace {
                        id,
                        file,
                        new,
                        how: how::UPDATED,
                    },
                }
            }
        };
        self.desk.library.change(edit, Some(bytes_to_keep(&bytes)));
        Ok(())
    }

    /// How many of the stored drives were made on a shape of this block. `but`: a block that has the shapes of these drives as well, so that they don't count.
    pub(super) fn drives_on_block(&self, item: &Item, but: Option<&BlockFacts>) -> usize {
        let Some(block) = &item.block else { return 0 };
        let index = self.desk.library.index();
        let drives = index.into_iter().flat_map(Index::kept);
        let drives = drives.filter(|i| i.kind == GHOST);
        let on = drives.filter_map(|i| i.ghost.as_ref()?.own.as_ref());
        let needs = |on: &&OnBlocks| {
            let is_it = |k: &DrivenOn| block.is_of(k) && !but.is_some_and(|b| b.is_of(k));
            on.blocks.iter().any(is_it)
        };
        on.filter(needs).count()
    }

    /// What becomes of the drives on these blocks when they go for good.
    pub(super) fn driven_on_these(&self, items: &[Item]) -> String {
        let blocks = items.iter().filter(|i| i.own_kind() == BLOCK);
        match blocks.map(|i| self.drives_on_block(i, None)).sum::<usize>() {
            0 => String::new(),
            1 => " 1 drive was made on it. It stays in your library, but can't be watched without that block.".into(),
            n => format!(" {n} drives were made on it. They stay in your library, but can't be watched without that block."),
        }
    }

    /// Something of the kind *other* is a block after all: an older version has made the list anew.
    pub(super) fn is_a_block(&mut self, item: &Item, bytes: &[u8]) -> bool {
        let Ok(file) = BlockFile::read(bytes) else {
            return false;
        };
        let (id, bytes) = item.meant();
        self.desk.library.change(
            Edit::Recognise {
                id,
                file: bytes,
                kind: BLOCK,
                name: file.name.clone(),
                block: BlockFacts::of(&file),
            },
            None,
        );
        true
    }

    // --- a drive, and the block it was made on -------------------------------------------------------------

    /// The track of the game that this was, but for the blocks.
    pub(super) fn plain_track(&self, facts: &Facts) -> Option<TrackSource> {
        let own = facts.own.as_ref()?;
        let races = self.desk.races.as_ref()?;
        races.with_print(own.plain, facts)
    }

    /// The block in the library that such a drive was made on, and the track of the game that it stands on.
    fn block_of(&self, fits: &Fits) -> Option<(&Item, TrackSource)> {
        let own = fits.own.as_ref()?;
        let [kind] = &own.blocks[..] else { return None };
        let plain = fits.plain?;
        let mut all = self.desk.library.index()?.kept();
        let is_it = |i: &&Item| i.block.as_ref().is_some_and(|b| b.is_of(kind));
        all.find(is_it).map(|i| (i, plain))
    }

    /// The track that such a drive was made on, if its block is in the library.
    pub(super) fn with_its_block(&self, fits: &Fits) -> Option<TrackSource> {
        let print = fits.print?;
        self.block_of(fits)?;
        let is_platform = fits.kind == Some(RaceKind::Platform);
        let kind = fits.own.as_ref()?.blocks.first()?;
        let environment = BlockName::parse(&kind.stands_for)?.environment;
        let on = CustomSource::Layout(print.0);
        Some(TrackSource::custom(on, environment, is_platform))
    }

    /// `Stadium A2 with a block of your own`, for a drive on one.
    pub(super) fn on_which_block(&self, fits: &Fits) -> Option<String> {
        fits.own.as_ref()?;
        let track = fits.plain.map_or("A track".into(), |t| race_name(&t));
        Some(match self.block_of(fits) {
            Some((item, _)) => format!("{track} with your block \"{}\"", item.name),
            None => format!("{track} with a block of somebody's own"),
        })
    }

    /// Whether the block of a drive is in the recycle bin.
    pub(super) fn is_its_block_binned(&self, facts: &Facts) -> bool {
        let Some(own) = &facts.own else { return false };
        let index = self.desk.library.index();
        let binned = index.into_iter().flat_map(Index::binned);
        let mut blocks = binned.filter_map(|i| i.block.as_ref());
        blocks.any(|b| own.blocks.iter().any(|k| b.is_of(k)))
    }

    /// Why a drive on a block of one's own can't be watched now: `on ...`, for a line, and as a whole sentence.
    pub(super) fn why_no_block(&self, facts: &Facts) -> Option<String> {
        let own = facts.own.as_ref()?;
        let track = self.plain_track(facts);
        let track = track.map_or("a track".into(), |t| race_name(&t));
        let [kind] = &own.blocks[..] else {
            return Some(format!("on {track} {SEVERAL}"));
        };
        let what = &kind.stands_for;
        Some(match self.is_its_block_binned(facts) {
            true => {
                format!("on {track} with a block in place of {what} that is in the recycle bin")
            }
            false => {
                format!("on {track} with a block in place of {what} that isn't in your library")
            }
        })
    }

    /// Shows a drive on its track with the block out of the library, if it was made on one that is there. Whether it was.
    pub(super) fn watch_with_block(&mut self, file: &str, on: TrackSource) -> bool {
        let fits = self.desk.links.places.get(file);
        let found = fits.and_then(|f| self.block_of(f));
        let Some((id, plain)) = found.map(|(i, plain)| (i.id.clone(), plain)) else {
            return false;
        };
        let file = file.to_owned();
        self.desk.links.awaited = Some(Awaited { file, on, plain });
        self.want(id, Want::Use);
        true
    }

    /// That block is there.
    pub(super) fn block_out_of_library(&mut self, bytes: &[u8]) {
        let Some(w) = self.desk.links.awaited.take() else {
            return;
        };
        let Ok(file) = BlockFile::read(bytes) else {
            return self.warn("This block is damaged.".into(), Some(Do::OpenLibrary));
        };
        // First the track: a block goes to one that has it, if the open one has none.
        for v in &mut self.source_views {
            v.open_track(w.plain);
        }
        if !self.use_block(&Rc::new(file)) {
            return;
        }
        if self.open_race() == Some(w.on) {
            self.watch_here(&w.file, w.on);
        } else {
            let text = "This drive was made on another state of its track, so it can't be shown on this one.";
            self.warn(text.into(), None);
        }
    }

    /// Whether something in the library may be a block that is on the list as something else.
    pub(super) fn may_be_a_block(i: &Item) -> bool {
        i.kind == OTHER && i.len <= MAX_BLOCK
    }
}
