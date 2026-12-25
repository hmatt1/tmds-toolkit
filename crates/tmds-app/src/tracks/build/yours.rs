//! Blocks of one's own in the builder (`docs/studio/track-builder.md` 9): which there are, the way from the track into the block editor and back, and whether there is a newer one than the one on
//! the track.
//!
//! What is in the library the app tells ([`Yours::take`]). What has just come out of the editor is here as well, until the library has it: where nothing is stored it never does.

#![forbid(clippy::disallowed_methods)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::build::{Block, Carried, Layout, NotCarried, OwnKey};
use tmds_core::pieces::Environment;
use tmds_core::strings::Language;
use tmds_core::tracks::TimeOfDay;
use tmds_render::presets::Preset;
use tmds_render::{Camera, ModelTransform, Rgb5};
use tmds_session::build::{BlockAt, BlockKit, OwnRef};
use tmds_session::own_blocks::{BlockKept, BlockRef};
use tmds_session::{BuildWear, OwnNew, OwnOpen};

use super::super::in_place::InPlace as _;
use super::super::scene::race_config;
use super::super::shape::cannot_change;
use super::super::{DataState, TracksView};
use super::hand::{Hand, What, place_of};
use super::heard::Cue;
use super::names::{Group, Named};
use super::{Work, words};
use crate::model_view::GpuView;
use crate::viewers::YourBlock;

/// So many pixels a picture for the list has on each side: two for each point, on a screen with twice as many as well.
const PIXELS: u32 = 128;
/// So many pictures stay. More than are ever seen at once.
const PICTURES: usize = 60;

/// Somebody is in the block editor, and has come from here.
pub struct Changing {
    /// The track, and the block on it in whose place the changed one goes. `None`: it goes into the hand.
    track: u32,
    block: Option<Block>,
    /// Which one the editor has, once it has any.
    number: Option<u32>,
}

/// One that is on the track, and has been changed in the library since.
pub struct Newer {
    pub old: OwnKey,
    pub new: Arc<Carried>,
    pub name: String,
    /// So often the old one stands there.
    pub count: usize,
}

/// The same blocks before and after some of them got another look: a newer one of one's own, that of another block, or the game's.
pub struct Swap {
    before: Layout,
    after: Layout,
}

/// So many of them stay. Nobody goes back further with something in the hand.
const SWAPS: usize = 64;

/// What was `from` is `to` now, place by place: the same of what is in the hand, or was.
fn swap(from: &Layout, to: &Layout, put: Option<&mut Block>, hand: &mut Hand) {
    let pairs = || from.blocks().filter_map(|(p, a)| Some((a, to.get(p)?)));
    let now = |b: Block| pairs().find(|(a, _)| *a == b).map(|(_, b)| b);
    let mut moved = [put, hand.from.as_mut()];
    for b in moved.iter_mut().flatten() {
        **b = now(**b).unwrap_or(**b);
    }
    if let Some(b) = hand.from {
        hand.own = b.own;
        return;
    }
    let others = pairs().filter(|(a, b)| What::of(*a) == hand.what() && a.own != b.own);
    let others: Vec<Option<OwnKey>> = others.map(|(_, b)| b.own).collect();
    if hand.was.is_some() && others.contains(&hand.was) {
        hand.own = hand.was.take();
    } else if let (Some(own), Some(new)) = (hand.own, others.first())
        && to.carried(own).is_none()
    {
        // As long as it stands somewhere it stays in the hand as well.
        (hand.own, hand.was) = (*new, Some(own));
    }
}

impl Work {
    /// These blocks are about to get another look.
    fn will_swap(&mut self, blocks: &[Block], own: Option<&OwnRef>) {
        let before = self.track.layout.clone();
        let mut after = before.clone();
        let own = own.map(|own| match own {
            OwnRef::Key(key) => *key,
            OwnRef::This(own) => after.carry(Arc::clone(own)),
        });
        for place in blocks.iter().filter_map(|b| place_of(&before, *b)) {
            after.wear(place, own);
        }
        after.tidy();
        self.swaps
            .retain(|s| s.before != before || s.after != after);
        if self.swaps.len() >= SWAPS {
            self.swaps.remove(0);
        }
        self.swaps.push(Swap { before, after });
    }

    /// The track is about to be `new`. What is in the hand goes along with its blocks, and nothing that was there is forgotten: the hand can still hold it.
    pub(super) fn swap_in_the_hand(&mut self, new: &Layout) {
        let old = &self.track.layout;
        for (own, _) in old.own() {
            let is_known = self.known.iter().any(|o| o.key() == own.key());
            if !is_known && new.carried(own.key()).is_none() {
                self.known.push(Arc::clone(own));
            }
        }
        let is_it =
            |s: &&Swap| (&s.before, &s.after) == (old, new) || (&s.after, &s.before) == (old, new);
        if self.swaps.iter().any(|s| is_it(&s)) {
            for (block, hand) in &mut self.hands {
                swap(old, new, Some(block), hand);
            }
            if let Some(hand) = &mut self.hand {
                swap(old, new, None, hand);
            }
        }
    }
}

/// For what the lists were made.
type MadeFor = (
    u64,
    Layout,
    Option<(Environment, Language)>,
    /* what fits is known */ bool,
);

#[derive(Default)]
pub struct Yours {
    /// Those in the library, the one that was changed last first.
    stored: Rc<[YourBlock]>,
    /// Those that have come out of the editor since, with their numbers there.
    here: Vec<(Option<u32>, Arc<Carried>)>,
    /// The one that is in the editor, or was there last.
    in_editor: Option<u32>,
    pub changing: Option<Changing>,
    /// Another number whenever any of that changes.
    changes: u64,
    made_for: Option<MadeFor>,
    /// All of them for the track's environment, and those that are on the track.
    pub all: Vec<Named>,
    pub on_track: Vec<Named>,
    /// The same as in `all`, among the blocks that they were made from, as far as they can be put there.
    beside: Vec<Named>,
    /// What stands behind the names in these lists.
    carried: Vec<Arc<Carried>>,
    pub newer: Vec<Newer>,
    /// Nobody wants to hear of these any more: the old one, and the new one.
    left: Vec<(OwnKey, OwnKey)>,
    pictures: Vec<(OwnKey, GpuView)>,
    /// What the list would have shown a picture of.
    wanted: RefCell<Vec<OwnKey>>,
    /// Those of which there can't be any.
    without: Vec<OwnKey>,
    /// Somebody wants to begin one.
    pub begins: Cell<bool>,
    /// The library has told what it has.
    knows: bool,
    /// One of the track that somebody wants to have in their library.
    pub keeps: RefCell<Option<Rc<BlockFile>>>,
    /// The block that was in the editor in the last frame.
    is_open: Option<u32>,
}

impl Yours {
    /// What the library has now.
    pub fn take(&mut self, stored: &Rc<[YourBlock]>) {
        self.stored = Rc::clone(stored);
        self.knows = true;
        // From now on the library knows more of these: also that somebody has deleted them.
        let has = |own: &Carried| {
            let mut all = stored.iter().filter_map(|b| b.block.as_ref().ok());
            all.any(|b| {
                b.about().id == own.about().id && b.about().revision >= own.about().revision
            })
        };
        self.here.retain(|(_, own)| !has(own));
        self.changes += 1;
    }

    /// One has come out of the editor, in its place if it was here before.
    fn add(&mut self, own: &Arc<Carried>) {
        let number = self.in_editor;
        let is_it = |(n, old): &(Option<u32>, Arc<Carried>)| {
            number.is_some() && *n == number || old.about().id == own.about().id
        };
        self.here.retain(|old| !is_it(old));
        self.here.insert(0, (number, Arc::clone(own)));
        self.changes += 1;
    }

    /// Those of a track that are not in the library, as they come with a friend's.
    pub fn not_kept(&self, layout: &Layout) -> Vec<Arc<Carried>> {
        let has = |own: &Carried| {
            let here = self.here.iter().map(|(_, o)| &**o);
            let stored = self.stored.iter().filter_map(|b| b.block.as_ref().ok());
            let mut all = here.chain(stored.map(|o| &**o));
            all.any(|o| o.sums() == own.sums() && o.stands_for() == own.stands_for())
        };
        let own = layout.own().into_iter().filter(|_| self.knows);
        let own = own.filter(|(o, _)| !has(o));
        own.map(|(o, _)| Arc::clone(o)).collect()
    }

    pub fn carried(&self, key: OwnKey) -> Option<&Arc<Carried>> {
        self.carried.iter().find(|o| o.key() == key)
    }

    /// The game's block, and behind it those that were made from it and fit where it does.
    pub fn made_from(&self, id: u8) -> impl Iterator<Item = &Named> {
        self.beside.iter().filter(move |n| n.id == id)
    }

    /// The latest one of each, with the name that it has in the library.
    fn latest(
        &self,
    ) -> impl Iterator<Item = (&str, BlockName, Result<&Arc<Carried>, &NotCarried>)> {
        let here = self.here.iter().map(|(_, own)| {
            let name = own.about().name.as_str();
            (name, own.stands_for(), Ok(own))
        });
        let is_old = |b: &YourBlock| {
            let id = b.block.as_ref().ok().map(|o| o.about().id);
            self.here.iter().any(|(_, own)| Some(own.about().id) == id)
        };
        let stored = self.stored.iter().filter(move |b| !is_old(b));
        here.chain(stored.map(|b| (b.name.as_str(), b.of, b.block.as_ref())))
    }

    /// Works the lists out anew if anything has changed.
    fn follow(&mut self, w: &Work, names: &[Named], names_for: Option<(Environment, Language)>) {
        let env = w.env();
        let layout = &w.track.layout;
        let knows = w.kit.fits(env).is_some();
        let is_same =
            |m: &MadeFor| (m.0, &m.1, &m.2, m.3) == (self.changes, layout, &names_for, knows);
        if self.made_for.as_ref().is_some_and(is_same) {
            return;
        }
        let base = |id: u8| names.iter().find(|n| n.id == id);
        let (mut all, mut on_track, mut beside) = (Vec::new(), Vec::new(), Vec::new());
        let mut carried: Vec<Arc<Carried>> = Vec::new();
        for (name, of, block) in self.latest().filter(|(_, of, _)| of.environment == env) {
            let why_not = why_not(&w.kit, of, block.map(|b| &**b));
            let own = block.ok();
            let one = Named::yours(base(of.id), of.id, own.map(|o| o.key()), name, why_not);
            if let (None, Some(base)) = (why_not, base(of.id)) {
                let mut one = one.clone();
                one.group = base.group;
                beside.push(one);
            }
            carried.extend(own.cloned());
            all.push(one);
        }
        let mut newer = Vec::new();
        for (own, count) in layout.own() {
            let id = own.about().id;
            let now = self
                .latest()
                .filter_map(|(name, _, b)| Some((name, b.ok()?)));
            let now = now.filter(|(_, b)| b.about().id == id).last();
            // Another name counts at once, and makes no other block.
            let name = now.map_or(own.about().name.as_str(), |(name, _)| name);
            let of = own.stands_for();
            on_track.push(Named::yours(
                base(of.id),
                of.id,
                Some(own.key()),
                name,
                None,
            ));
            carried.push(Arc::clone(own));
            let is_new = |b: &Carried| {
                b.about().revision > own.about().revision
                    && b.sums() != own.sums()
                    && b.stands_for() == of
                    && !self.left.contains(&(own.key(), b.key()))
                    && why_not(&w.kit, of, Ok(b)).is_none()
            };
            if let Some((name, new)) = now.filter(|(_, b)| is_new(b)) {
                newer.push(Newer {
                    old: own.key(),
                    new: Arc::clone(new),
                    name: name.to_owned(),
                    count,
                });
            }
        }
        (self.all, self.on_track, self.beside) = (all, on_track, beside);
        (self.carried, self.newer) = (carried, newer);
        self.made_for = Some((self.changes, layout.clone(), names_for, knows));
    }

    /// The one that is on the track stays.
    pub fn leave(&mut self, old: OwnKey, new: OwnKey) {
        self.left.push((old, new));
        self.changes += 1;
    }

    /// Its picture for the list. If there is none yet, it is made after this frame.
    pub fn picture(&self, key: OwnKey) -> Option<egui::TextureId> {
        let found = self.pictures.iter().find(|p| p.0 == key);
        if found.is_none() && !self.without.contains(&key) {
            self.wanted.borrow_mut().push(key);
        }
        found.and_then(|p| p.1.picture())
    }

    /// Nobody builds any more: what is on the graphics card goes.
    pub fn close(&mut self) {
        self.pictures.clear();
        self.without.clear();
        self.wanted.borrow_mut().clear();
        self.changing = None;
    }
}

/// Why a block can't be put on a track that is built here, for the person. `None`: it can.
fn why_not(
    kit: &BlockKit,
    of: BlockName,
    block: Result<&Carried, &NotCarried>,
) -> Option<&'static str> {
    let own = match block {
        Ok(own) => own,
        Err(NotCarried::Recipe(e)) if e.is_newer() => return Some(words::MADE_BY_NEWER),
        Err(_) => return Some(words::FROM_ELSEWHERE),
    };
    if cannot_change(&kit.library().catalog, of).is_some() {
        return Some(words::NOT_THIS_KIND);
    }
    match kit.has_open_end(own) {
        Some(false) => None,
        Some(true) => Some(words::OPEN_END),
        None => Some(words::NOBODY_KNOWS),
    }
}

/// Whether nothing was done to the game's block, or it was all taken back.
fn is_level(own: &Carried) -> bool {
    let r = own.recipe();
    let has_holes = r.holes.iter().any(|(_, all)| all.contains(&true));
    let is_painted = r
        .grounds
        .iter()
        .any(|(_, all)| all.iter().any(Option::is_some));
    !has_holes && !is_painted && r.heights.iter().all(|h| *h == 0)
}

impl TracksView {
    /// In every frame: which block is in the editor.
    pub(in crate::tracks) fn follow_the_editor(&mut self) {
        let open = self.playback.state().building.blocks.open();
        let yours = &mut self.builder.yours;
        // Whoever has changed a block, from wherever they have come, is back at their track now: undo is about that again. One that was removed there undo can still bring back.
        let left = std::mem::replace(&mut yours.is_open, open);
        if let Some(number) = left.filter(|n| open != Some(*n) && self.builder.work.is_some()) {
            let is_there = self.playback.state().doc.own_block(number).is_some();
            if is_there {
                self.playback.studio.settle_block(number);
            }
        }
        let yours = &mut self.builder.yours;
        if open.is_some() {
            yours.in_editor = open;
            if let Some(c) = &mut yours.changing {
                c.number = open;
            }
        }
    }

    /// The blocks in the library are others now.
    pub(in crate::tracks) fn take_your_blocks(&mut self, all: &Rc<[YourBlock]>) {
        self.builder.yours.take(all);
    }

    pub(super) fn follow_yours(&mut self) {
        let b = &mut self.builder;
        let Some(w) = b.work.as_ref().filter(|w| w.solves.is_none()) else {
            return;
        };
        b.yours.follow(w, &b.names, b.names_for);
        // Whoever has changed nothing brings nothing back.
        let number = b.yours.changing.as_ref().and_then(|c| c.number);
        let is_over = number.is_some_and(|n| {
            let s = self.playback.studio.read();
            let kept = s.block_kept(n);
            s.building.blocks.open().is_none()
                && matches!(kept, None | Some(BlockKept::Nothing | BlockKept::Deleted))
        });
        if !is_over {
            return;
        }
        // Or they have made it flat again, and there is nothing to be stored.
        let is_flat = number.is_some_and(|n| {
            let s = self.playback.studio.read();
            s.doc.own_block(n).is_some_and(|b| b.is_level())
        });
        if let Some(number) = number {
            self.playback.studio.settle_block(number);
        }
        let changing = self.builder.yours.changing.take();
        if let Some(block) = changing.filter(|_| is_flat).and_then(|c| c.block) {
            self.wear_there(block, None);
        }
    }

    /// One of one's own in the place of this block, or the game's again.
    pub(super) fn wear_there(&mut self, block: Block, own: Option<Arc<Carried>>) {
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let is_so = block.own == own.as_ref().map(|o| o.key());
        if is_so || place_of(&w.track.layout, block).is_none() {
            return;
        }
        w.chosen = Some(block);
        w.does = Some(Cue::Place);
        let own = own.map(OwnRef::This);
        w.will_swap(&[block], own.as_ref());
        let at = BlockAt::of(w.env(), block);
        self.playback.studio.send(BuildWear {
            own,
            ..BuildWear::of(vec![at])
        });
    }

    /// *Change this block*: the one that stands there, be it the game's or one of somebody's own.
    pub(super) fn change_chosen(&mut self) {
        let Some(w) = &self.builder.work else { return };
        let Some(block) = w.chosen else { return };
        let of = BlockName {
            environment: w.env(),
            id: block.id,
        };
        let own = block.own.and_then(|key| w.track.layout.carried(key));
        let (kit, own) = (Arc::clone(&w.kit), own.cloned());
        self.builder.yours.changing = Some(Changing {
            track: w.number,
            block: Some(block),
            number: None,
        });
        let Some(own) = own else {
            return self.begin_one(of);
        };
        // The same one, whatever it is called.
        let is_it = |b: &Carried| {
            b.about().id == own.about().id
                && b.about().revision == own.about().revision
                && b.sums() == own.sums()
                && b.recipe() == own.recipe()
        };
        let yours = &self.builder.yours;
        let here = yours.here.iter().find(|(n, b)| n.is_some() && is_it(b));
        if let Some(number) = here.and_then(|h| h.0) {
            // It may have become another one since.
            let is_so = {
                let s = self.playback.state();
                let now = s.doc.own_block(number).map(|b| b.recipe());
                let was = own.recipe();
                now.is_some_and(|r| {
                    r.base == was.base && (&r.heights, &r.grounds) == (&was.heights, &was.grounds)
                })
            };
            if is_so {
                return self
                    .playback
                    .studio
                    .send(OwnOpen::of(BlockRef::Number(number)));
            }
        }
        let mut stored = yours.stored.iter();
        if let Some(b) = stored.find(|b| b.block.as_ref().is_ok_and(|b| is_it(b))) {
            // The library brings it, and has its next version then.
            self.shaper.goes_on = Some(b.item.0.clone());
            return;
        }
        // Only the track has it: an older version, or somebody has deleted it.
        let known = {
            let s = self.playback.state();
            let mut all = s.doc.own_blocks().map(|(n, _)| n);
            all.find(|n| {
                let record = s.building.blocks.record(*n);
                let file = record.filter(|r| r.item().is_none()).and_then(|r| r.file());
                let kept = s.block_kept(*n);
                kept == Some(BlockKept::Nothing)
                    && file.is_some_and(|f| Carried::of(f).is_ok_and(|c| is_it(&c)))
            })
        };
        if let Some(number) = known {
            return self
                .playback
                .studio
                .send(OwnOpen::of(BlockRef::Number(number)));
        }
        let opened = kit.file_of(&own).map_err(|e| e.message);
        let opened = opened.and_then(|file| self.edit_own_block(&file, None));
        if let Err(why) = opened {
            self.builder.yours.changing = None;
            if let Some(w) = &mut self.builder.work {
                w.said = Some(format!("This block can't be changed: {why}."));
            }
        }
    }

    /// Whoever has none yet begins with what is in the hand, or with a piece of plain road.
    pub(super) fn begin_yours(&mut self) {
        let Some(w) = &self.builder.work else { return };
        let environment = w.env();
        let catalog = &w.kit.library().catalog;
        let can = |id: &u8| {
            let of = BlockName {
                environment,
                id: *id,
            };
            cannot_change(catalog, of).is_none()
        };
        let hand = w.hand.map(|h| h.id).filter(can);
        let names = &self.builder.names;
        let plain = names.iter().filter(|n| n.group == Group::Straight);
        let Some(id) = hand.or_else(|| plain.map(|n| n.id).find(can)) else {
            return;
        };
        self.builder.yours.changing = Some(Changing {
            track: w.number,
            block: None,
            number: None,
        });
        self.begin_one(BlockName { environment, id });
    }

    /// One to which nothing was done is as good as another one.
    fn begin_one(&self, of: BlockName) {
        let untouched = {
            let s = self.playback.state();
            let mut all = s.doc.own_blocks();
            let is_it = |(n, b): &(u32, &Arc<tmds_session::own_blocks::MadeBlock>)| {
                let record = s.building.blocks.record(*n);
                b.base == of && b.is_level() && record.is_some_and(|r| r.file().is_none())
            };
            all.find(is_it).map(|(n, _)| n)
        };
        let studio = &self.playback.studio;
        match untouched {
            Some(n) => studio.send(OwnOpen::of(BlockRef::Number(n))),
            None => studio.send(OwnNew {
                open: true,
                ..OwnNew::of(of.to_string())
            }),
        }
    }

    /// Somebody has left the editor, and this is the block as it is now. If they have come from the track it goes where they have come from, and nowhere else.
    pub(in crate::tracks) fn take_from_the_editor(&mut self, file: &BlockFile) {
        let changing = self.builder.yours.changing.take();
        if let Some(number) = changing.as_ref().and_then(|c| c.number) {
            self.playback.studio.settle_block(number);
        }
        let Ok(own) = Carried::of(file).map(Arc::new) else {
            return;
        };
        let level = is_level(&own);
        if !level {
            self.builder.yours.add(&own);
        }
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let Some(c) = changing.filter(|c| c.track == w.number) else {
            return;
        };
        if let Some(why) = why_not(&w.kit, own.stands_for(), Ok(&own)) {
            w.said = Some(why.to_owned());
            return;
        }
        let Some(block) = c.block else {
            if !level {
                w.known.push(Arc::clone(&own));
                w.hand = None;
                w.pick(What {
                    id: own.stands_for().id,
                    own: Some(own.key()),
                });
                self.screen.render_needed = true;
            }
            return;
        };
        self.wear_there(block, (!level).then_some(own));
    }

    /// The other blocks of the chosen one's kind that are not the same as that.
    pub(super) fn others_of_its_kind(w: &Work) -> Vec<Block> {
        let Some(chosen) = w.chosen.filter(|b| b.own.is_some()) else {
            return Vec::new();
        };
        let all = w.track.layout.blocks().map(|(_, b)| b);
        all.filter(|b| b.id == chosen.id && b.own != chosen.own)
            .collect()
    }

    /// *Everywhere on this track*: one step, as every other.
    pub(super) fn wear_everywhere(&mut self) {
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let others = Self::others_of_its_kind(w);
        let own = w.chosen.and_then(|b| b.own);
        if others.is_empty() {
            return;
        }
        w.does = Some(Cue::Place);
        let own = own.map(OwnRef::Key);
        w.will_swap(&others, own.as_ref());
        let all = others.into_iter().map(|b| BlockAt::of(w.env(), b));
        let all: Vec<BlockAt> = all.collect();
        self.playback.studio.send(BuildWear {
            own,
            ..BuildWear::of(all)
        });
    }

    /// The first of those that have changed since, wherever it stands; or it stays as it is.
    pub(super) fn answer_newer(&mut self, takes: bool) {
        let yours = &mut self.builder.yours;
        let (Some(n), Some(w)) = (yours.newer.first(), &mut self.builder.work) else {
            return;
        };
        let (old, new) = (n.old, Arc::clone(&n.new));
        if !takes {
            return yours.leave(old, new.key());
        }
        let all = w.track.layout.blocks().map(|(_, b)| b);
        let all: Vec<Block> = all.filter(|b| b.own == Some(old)).collect();
        let own = Some(OwnRef::This(new));
        w.will_swap(&all, own.as_ref());
        let all: Vec<BlockAt> = all.iter().map(|b| BlockAt::of(w.env(), *b)).collect();
        w.does = Some(Cue::Place);
        self.playback.studio.send(BuildWear {
            own,
            ..BuildWear::of(all)
        });
    }

    /// Makes one of the pictures that the list has just asked for: more of them at once would be felt.
    pub(super) fn picture_yours(&mut self, ctx: &egui::Context) {
        let wanted = std::mem::take(&mut *self.builder.yours.wanted.borrow_mut());
        let Some(key) = wanted.first().copied() else {
            return;
        };
        let Some(own) = self.builder.yours.carried(key).cloned() else {
            return;
        };
        match self.picture_of(&own, ctx) {
            Some(view) => {
                let all = &mut self.builder.yours.pictures;
                if all.len() >= PICTURES {
                    all.remove(0);
                }
                all.push((key, view));
            }
            None => self.builder.yours.without.push(key),
        }
        ctx.request_repaint();
    }

    /// It alone, by day and from above a corner, as the game's own pictures show a block.
    fn picture_of(&mut self, own: &Carried, ctx: &egui::Context) -> Option<GpuView> {
        let of = own.stands_for();
        let turn = match own.recipe().grounds {
            Some(_) => self.way_of(of),
            None => 1,
        };
        let DataState::Ready(data) = &self.state else {
            return None;
        };
        let shared = Rc::clone(&self.screen.gpu.as_ref()?.shared);
        let scene = data.library.scene(of.environment, TimeOfDay::Day).ok()?;
        let [r, g, b] = scene.ground.color5;
        let light = (race_config(&scene.preset), Rgb5::new(r, g, b));
        let picture = &self.screen.picture;
        let read = |p: &str| picture.read(p);
        let catalog = &data.library.catalog;
        // What is below the road can only be seen where it stands raised.
        let has_dip = own.recipe().heights.iter().any(|h| *h < 0);
        let model = [has_dip, !has_dip].into_iter().find_map(|is_raised| {
            let mut renderer = shared.renderer.borrow_mut();
            let what = (own, is_raised, turn);
            let made = self.looks.model(what, light, catalog, &read, &mut renderer);
            made.ok()
        })?;
        let mut view = GpuView::of(shared);
        view.prepare([PIXELS, PIXELS], ctx);
        // Lower than the game's own pictures look, and twice as high as it is: or nobody could tell a small hill from the road.
        let camera = Camera {
            eye: [104.0, 74.0, 104.0],
            target: [0.0, 2.0, 0.0],
            up: [0.0, 1.0, 0.0],
            fov_y: 0.27,
            near: 10.0,
            far: 400.0,
        };
        let preset = Preset::Race(light.0);
        let mut s = preset.scene(camera);
        preset.update(&mut s);
        (s.fog.enabled, s.clear_alpha) = (false, 0);
        let high = ModelTransform {
            scale: [1.0, 2.0, 1.0],
            ..ModelTransform::default()
        };
        let all = model.instances(high, None);
        let target = view.target.as_ref()?;
        let mut renderer = view.shared.renderer.borrow_mut();
        let drawn = renderer.render_scene(target, &all, &s, &[]);
        drop(renderer);
        drawn.is_ok().then_some(view)
    }
}
