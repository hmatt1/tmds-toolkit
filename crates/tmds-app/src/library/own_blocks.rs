//! Blocks of one's own in the library, and the drives on them: a part of `flow.rs` (`docs/studio/own-blocks.md` 8). A block is a single file like a model, with a page of its own; what it has
//! besides is the way onto a track, and that a drive finds the one it was made on.

use std::rc::Rc;

use tmds_core::blocks::{BlockFile, BlockName, GamesShapes, MAX_FILE};
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::{Catalog, Environment};
use tmds_core::tracks::{CustomSource, PlaceOptions, TrackLibrary, TrackSource};

use super::on_track::Fits;
use super::{Do, TmdsApp, Want, view_named};
use crate::library::block_facts::{BlockFacts, OnBlocks};
use crate::library::bytes_to_keep;
use crate::library::ghost::{Facts, RaceKind, race_name};
use crate::library::index::{
    BLOCK, Edit, GHOST, Index, Item, MAX_BLOCK, MAX_BLOCKS, Meant, NewItem, OTHER, how,
};
use crate::library::pages::BlocksToExport;
use crate::library::rules;

/// A drive that is to be watched as soon as its block has come out of the library.
pub struct Awaited {
    /// The block, by its id: another one that comes meanwhile is for a drive that nobody wants to see any more.
    pub block: String,
    file: String,
    /// The track as it was driven on, and the same one with the game's blocks.
    on: TrackSource,
    plain: TrackSource,
}

/// What the drives in this window have shown of the blocks in the library, and what of the game that takes.
#[derive(Default)]
pub struct Known {
    /// The shapes of the open game, once somebody has asked.
    shapes: std::cell::OnceCell<Option<GamesShapes>>,
    /// Those that are read so far, one environment for each picture, and how many that are.
    read: Option<(GamesShapes, usize)>,
    /// Blocks that have the shapes that a drive names, and do not give its track: by the track's fingerprint and the block's file.
    not_on: std::collections::HashSet<([u8; 20], String)>,
}

/// A block's file as it is stored. Packing it takes some milliseconds with its look in it: once is enough.
pub struct Packed {
    pub bytes: Vec<u8>,
    /// By which it is found in the library.
    pub sum: String,
}

impl Packed {
    /// # Errors
    /// In words: it can't be written.
    pub fn of(file: &BlockFile) -> Result<Self, String> {
        let bytes = file.write().map_err(|e| e.to_string())?;
        let sum = sha1_smol::Sha1::from(&bytes).digest().to_string();
        Ok(Self { bytes, sum })
    }
}

/// Why a block is not stored.
pub fn no_room() -> String {
    format!(
        "There is no room for this block: one can have {}, and all together {}, those in the recycle bin included. Delete one there for good.",
        rules::size(MAX_BLOCK),
        rules::size(MAX_BLOCKS)
    )
}

const SEVERAL: &str = "with several blocks of somebody's own. This version of the toolkit can only put one at a time on a track";

impl TmdsApp {
    /// Puts it in place of the game's on the tracks of the window, and shows them.
    pub(in crate::app) fn use_block(&mut self, file: &Rc<BlockFile>) -> bool {
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, super::FIRST_VIEW);
        self.desk.page = super::Page::Views;
        self.a_block_is_chosen();
        let mut used = Ok(());
        for v in &mut self.source_views {
            used = used.and(v.use_block(file));
        }
        if let Err(why) = &used {
            self.warn(format!("This block can't be used: {why}."), None);
        }
        used.is_ok()
    }

    /// Stores it, and says what the library calls it then: a name that somebody has given it there stays, unless the block itself is called otherwise since. `before`: the thing in the
    /// library of which this is the next version. What came of it is said when it has come, as with every single file.
    ///
    /// # Errors
    /// Why it can't be stored, for the person.
    pub(in crate::app) fn keep_block(
        &mut self,
        file: &BlockFile,
        before: Option<&Meant>,
    ) -> Result<String, String> {
        self.keep_packed(file, &Packed::of(file)?, before)
    }

    /// The same for whoever has packed it already.
    ///
    /// # Errors
    /// As [`TmdsApp::keep_block`].
    pub(in crate::app) fn keep_packed(
        &mut self,
        file: &BlockFile,
        Packed { bytes, sum }: &Packed,
        before: Option<&Meant>,
    ) -> Result<String, String> {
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
            return Err(no_room());
        }
        let items = index.into_iter().flat_map(Index::kept);
        let others = items.filter(|i| old.is_none_or(|o| o.id != i.id));
        let taken: Vec<&str> = others.map(|i| i.name.as_str()).collect();
        let new = NewItem {
            kind: BLOCK,
            name: rules::accepted(&file.name, &taken).unwrap_or_else(|| "A block".into()),
            file: sum.clone(),
            len,
            source: None,
            ghost: None,
            block: Some(self.facts_of_block(file)),
            pack: None,
            on: None,
            look: None,
            from: None,
            by_itself: false,
        };
        let edit = match old {
            None => Edit::Keep(new),
            Some(old) => {
                let (id, file) = old.meant();
                // A drive on a shape that only the old one has still needs it (own-blocks.md 4.4). For those that are stored the list sees to it, when it is written.
                match self.is_needed_here(old, new.block.as_ref()) {
                    false => Edit::Rewrite { id, file, new },
                    true => Edit::Replace {
                        id,
                        file,
                        new,
                        how: how::UPDATED,
                    },
                }
            }
        };
        let name = index.and_then(|i| i.name_after(&edit));
        let name = name.unwrap_or_else(|| file.name.clone());
        self.desk.library.change(edit, Some(bytes_to_keep(bytes)));
        Ok(name)
    }

    /// The first block of a visit is compared with all shapes of the game, which have to be read for that: one environment with each call. Whether all of them had been read already.
    pub(in crate::app) fn knows_the_games_shapes(&mut self, catalog: &Catalog) -> bool {
        let known = &mut self.desk.links.blocks;
        let Some(rom) = self
            .desk
            .game
            .as_ref()
            .filter(|_| known.shapes.get().is_none())
        else {
            return true;
        };
        let (mut shapes, count) = (known.read.take()).unwrap_or((GamesShapes::none(), 0));
        let Some(environment) = Environment::ALL.get(count) else {
            let _ = known.shapes.set(Some(shapes));
            return true;
        };
        let read = rom.with_views(|_, vfs| shapes.add(vfs, catalog, *environment));
        if read.is_err() {
            // Whoever needs them says so.
            return true;
        }
        known.read = Some((shapes, count + 1));
        false
    }

    #[cfg(test)]
    pub(in crate::app) fn reads_the_games_shapes(&self) -> bool {
        self.desk.links.blocks.read.is_some()
    }

    fn games_shapes(&self) -> Option<&GamesShapes> {
        let shapes = || {
            let rom = self.desk.game.as_ref()?;
            let read = rom.with_views(|rom, vfs| {
                let catalog = Catalog::from_rom(rom, vfs).ok()?;
                Some(GamesShapes::read(vfs, &catalog))
            });
            read.ok()?
        };
        let known = &self.desk.links.blocks.shapes;
        known.get_or_init(shapes).as_ref()
    }

    /// What the list says of a block, compared with the open game.
    pub(in crate::app) fn facts_of_block(&self, file: &BlockFile) -> BlockFacts {
        BlockFacts::of(file, self.games_shapes())
    }

    /// Whether a drive that is only in this window, and on no list, can need this version of a block: open, undone, going on just now, or still to be made on a track that has it.
    pub(in crate::app) fn is_needed_here(&self, old: &Item, new: Option<&BlockFacts>) -> bool {
        let Some(block) = &old.block else { return true };
        if !block.has_shape() || new.is_some_and(|n| n.has_same_shapes(block)) {
            return false;
        }
        // Of these the list says nothing, and they have not been read yet.
        let index = self.desk.library.index();
        let mut drives = index.into_iter().flat_map(|i| &i.items);
        let is_unread = |i: &Item, g: &Facts| self.may_lack_its_blocks(i, g);
        if drives.any(|i| i.ghost.as_ref().is_some_and(|g| is_unread(i, g))) {
            return true;
        }
        // And these have been read, but perhaps the list could not take it.
        let mut read = self
            .desk
            .links
            .known
            .values()
            .filter_map(|k| k.own.as_ref());
        if read.any(|on| on.blocks.iter().any(|k| block.is_of(k))) {
            return true;
        }
        let mut open = self.desk.ghosts.iter();
        if open.any(|g| g.held.file.facts.may_need(block)) {
            return true;
        }
        // A track has it: whoever finishes a drive there in a moment needs it then.
        let mut worn = self.source_views.iter().filter_map(|v| v.worn_block());
        if worn.any(|w| BlockFacts::of(&w, None).has_same_shapes(block)) {
            return true;
        }
        let session = self.host.shell().session();
        let s = session.state();
        let on_it = |b: &tmds_sim::ghost::Block| {
            let on = OnBlocks::of(b);
            on.is_some_and(|on| on.blocks.iter().any(|k| block.is_of(k)))
        };
        let mut own = s.doc.own_ghosts().filter_map(|(_, f)| f.block());
        // Of these two the kinds are not at hand: any track that is not the game's could be on it.
        s.drive.is_on() && s.race.as_ref().is_some_and(|r| r.source.layout.is_some())
            || s.undone.iter().any(|u| u.track.layout.is_some())
            || own.any(on_it)
    }

    /// What becomes of the drives on these blocks when they go for good. Nothing, if there is another block with the same shapes that stays, or a track that is built here carries what
    /// they were made on.
    pub(super) fn driven_on_these(&self, items: &[Item]) -> String {
        let index = self.desk.library.index();
        let stays = |i: &&Item| !items.iter().any(|gone| gone.id == i.id);
        let others = || index.into_iter().flat_map(|i| &i.items).filter(stays);
        let same = |b: &BlockFacts| {
            let mut blocks = others().filter_map(|i| i.block.as_ref());
            blocks.any(|o| o.has_same_shapes(b))
        };
        let blocks = items.iter().filter(|i| i.own_kind() == BLOCK);
        let lost: Vec<&BlockFacts> = blocks
            .filter_map(|i| i.block.as_ref())
            .filter(|b| !same(b))
            .collect();
        if lost.is_empty() {
            return String::new();
        }
        let is_on = |i: &&Item| {
            let own = i.ghost.as_ref().and_then(|g| g.own.as_ref());
            own.is_some_and(|own| own.blocks.iter().any(|k| lost.iter().any(|b| b.is_of(k))))
        };
        let drives: Vec<&Item> = others()
            .filter(|i| i.own_kind() == GHOST)
            .filter(is_on)
            .filter(|i| !i.ghost.as_ref().is_some_and(|g| self.is_carried(g)))
            .collect();
        let binned = drives.iter().filter(|i| i.is_in_bin()).count();
        let (it, that) = match items.len() {
            1 => ("it", "that block"),
            _ => ("the blocks among them", "those blocks"),
        };
        let but = format!("but can't be watched without {that}.");
        match (drives.len(), binned) {
            (0, _) => String::new(),
            (1, 0) => format!(" 1 drive was made on {it}. It stays in your library, {but}"),
            (n, 0) => format!(" {n} drives were made on {it}. They stay in your library, {but}"),
            (1, _) => {
                format!(" 1 drive in the recycle bin was made on {it}. It stays there, {but}")
            }
            (n, b) if n == b => {
                format!(" {n} drives in the recycle bin were made on {it}. They stay there, {but}")
            }
            (n, b) => format!(
                " {n} drives were made on {it}, {b} of them in the recycle bin. They stay, {but}"
            ),
        }
    }

    /// Something of the kind *other* is a block after all: an older version has made the list anew.
    pub(super) fn is_a_block(&mut self, item: &Item, bytes: &[u8]) -> bool {
        let Ok(file) = BlockFile::read(bytes) else {
            return false;
        };
        let index = self.desk.library.index();
        let others = index.into_iter().flat_map(Index::kept);
        let others = others.filter(|i| i.id != item.id);
        let taken: Vec<&str> = others.map(|i| i.name.as_str()).collect();
        let name = rules::accepted(&file.name, &taken).unwrap_or_else(|| "A block".into());
        let block = self.facts_of_block(&file);
        let (id, file) = item.meant();
        let kind = BLOCK;
        let edit = Edit::Recognise {
            id,
            file,
            kind,
            name,
            block,
        };
        self.desk.library.change(edit, None);
        true
    }

    // --- a drive, and the block it was made on -------------------------------------------------------------

    /// The track of the game that this was, but for the blocks.
    pub(super) fn plain_track(&self, facts: &Facts) -> Option<TrackSource> {
        let own = facts.own.as_ref()?;
        let races = self.desk.races.as_ref()?;
        races.with_print(own.plain, facts)
    }

    /// The block in the library that such a drive was made on, and the track of the game that it stands on. Of several that can be it the first that is not known to be another one, and before
    /// all others those that leave no doubt ([`BlockFacts::is_exactly`]).
    fn block_of(&self, fits: &Fits) -> Option<(&Item, TrackSource)> {
        let own = fits.own.as_ref()?;
        let [kind] = &own.blocks[..] else { return None };
        let (plain, print) = (fits.plain?, fits.print?);
        let not_on = &self.desk.links.blocks.not_on;
        let can_be = |i: &&Item| {
            i.block.as_ref().is_some_and(|b| b.is_of(kind))
                && !not_on.contains(&(print.0, i.file.clone()))
        };
        let is_sure = |i: &&Item| i.block.as_ref().is_some_and(|b| b.is_exactly(kind));
        let all = self.desk.library.index()?.kept().filter(can_be);
        // The first of the best ones.
        all.min_by_key(|i| !is_sure(i)).map(|i| (i, plain))
    }

    /// The fingerprint of a track of the game with this block on it.
    fn layout_with(&self, plain: TrackSource, file: &BlockFile) -> Option<[u8; 20]> {
        let rom = self.desk.game.as_ref()?;
        let print = rom.with_views(|rom, vfs| {
            let library = TrackLibrary::from_rom(rom, vfs).ok()?;
            let track = library.load(vfs, &plain, PlaceOptions::default()).ok()?;
            let own = [std::sync::Arc::clone(&file.block)];
            let track = track.wearing(&library, vfs, &own).ok()?;
            Some(TrackLayout::of(&track).fingerprint())
        });
        print.ok()?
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

    /// The block of a drive, if it is in the recycle bin. Of several the one that leaves no doubt, and none that is known to be another one.
    pub(super) fn binned_block_of(&self, facts: &Facts) -> Option<&Item> {
        let [kind] = &facts.own.as_ref()?.blocks[..] else {
            return None;
        };
        let not_on = &self.desk.links.blocks.not_on;
        let is_known = |i: &Item| {
            let print = facts.track.as_ref();
            print.is_some_and(|p| not_on.contains(&(p.0, i.own_file().to_owned())))
        };
        let can_be = |i: &&Item| i.block.as_ref().is_some_and(|b| b.is_of(kind)) && !is_known(i);
        let is_sure = |i: &&Item| i.block.as_ref().is_some_and(|b| b.is_exactly(kind));
        let binned = self.desk.library.index()?.binned().filter(can_be);
        binned.min_by_key(|i| !is_sure(i))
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
        Some(match self.binned_block_of(facts) {
            Some(i) => {
                format!(
                    "on {track} with your block \"{}\", which is in the recycle bin",
                    i.name
                )
            }
            None => {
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
        let block = id.clone();
        self.desk.links.awaited = Some(Awaited {
            block,
            file,
            on,
            plain,
        });
        self.want(id, Want::Use);
        true
    }

    /// That block is there.
    pub(super) fn block_out_of_library(&mut self, item: &Item, bytes: &[u8]) {
        let awaited = &mut self.desk.links.awaited;
        let Some(w) = awaited.take_if(|w| w.block == item.id) else {
            return;
        };
        let Ok(file) = BlockFile::read(bytes) else {
            return self.warn("This block is damaged.".into(), Some(Do::OpenLibrary));
        };
        if self.layout_with(w.plain, &file) != w.on.layout {
            // It has the shapes that the drive names, and more that would be driven on here. Perhaps there is another one.
            let known = &mut self.desk.links.blocks.not_on;
            known.extend(w.on.layout.map(|l| (l, item.file.clone())));
            if !self.watch_with_block(&w.file, w.on) {
                self.watch(&w.file);
            }
            return;
        }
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
    /// Or one that nobody has compared with the game yet. What is larger than a block that is stored today can still be one: from before there was a limit, or from a newer version.
    pub(super) fn may_be_a_block(i: &Item) -> bool {
        let is_compared = |b: &BlockFacts| b.of_the_game.is_some();
        i.kind == OTHER && i.len <= MAX_FILE as u64
            || i.kind == BLOCK && !i.block.as_ref().is_some_and(is_compared)
    }

    // --- giving away ----------------------------------------------------------------------------------------

    /// What there is to say of the blocks before a library becomes a file, and after. `left_out`: files that turned out to be blocks with something of the game in them. **What is only called a file
    /// and nobody has looked at yet is named, too:** without the game that waits, and it can be a block.
    pub(super) fn blocks_to_export(&self, left_out: &[String]) -> BlocksToExport<'_> {
        let index = self.desk.library.index();
        let mut out = BlocksToExport::default();
        for i in index.into_iter().flat_map(Index::kept) {
            if left_out.contains(&i.file) {
                (out.count, out.of_the_game) = (out.count + 1, out.of_the_game + 1);
                continue;
            }
            if i.kind == OTHER && !self.desk.built.has_looked_at(i) {
                out.unsure.push(&i.name);
            }
            if i.kind != BLOCK {
                continue;
            }
            out.count += 1;
            out.have_looks |= i.block.as_ref().is_some_and(|b| b.has_look);
            match &i.block {
                Some(b) if b.is_the_games() => out.of_the_game += 1,
                Some(b) if b.is_nothing_of_the_game() => {}
                _ => out.unsure.push(&i.name),
            }
        }
        out
    }
}
