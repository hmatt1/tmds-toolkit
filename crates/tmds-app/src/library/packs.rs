//! Ghost packs, the tries of trainings (`docs/studio/crowds.md` 2.1): each that is open is put onto its track whenever that is, until it is taken off there. They
//! are stored in the library as ghosts are, by the same box.

use std::collections::VecDeque;
use std::sync::Arc;

use tmds_core::ghosts::TrackLayout;
use tmds_core::tracks::TrackSource;
use tmds_sim::ghost::Kind;

use super::super::{TmdsApp, say, view_named};
use super::{Do, FIRST_VIEW, Page, Thing};
use crate::intake::OpenPack;
use crate::library::ghost::{self, RaceKind, race_name};
use crate::library::index::{
    Edit, Index, Item, MAX_PACK, MAX_PACKS, NewItem, OTHER, PACK, PackFacts, SAVE,
};
use crate::library::pages::{self, HERE};
use crate::library::store::Trouble;
use crate::library::{bytes_to_keep, pack_facts, rules};
use crate::tracks::grouped;

/// Where one of them is.
struct Held {
    of: OpenPack,
    /// The race that it was put onto last, and its number there.
    there: Option<(u64, u32)>,
    /// Somebody has asked to see it on this track, which is not open yet.
    wanted: Option<TrackSource>,
    /// It has gone into the recycle bin: it comes back with what is in there.
    is_away: bool,
}

#[derive(Default)]
pub struct Packs {
    held: Vec<Held>,
    /// What has come while nobody knew yet what is stored, with its number.
    waiting: VecDeque<(OpenPack, u64)>,
}

impl Packs {
    pub fn push(&mut self, new: OpenPack, number: u64) {
        self.waiting.push_back((new, number));
    }

    pub fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Whether anything is open, or will be.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty() && self.open().next().is_none()
    }

    pub fn has(&self, file: &str) -> bool {
        self.open().any(|h| h.of.sha1 == file)
    }

    fn open(&self) -> impl Iterator<Item = &Held> {
        self.held.iter().filter(|h| !h.is_away)
    }

    fn get(&self, file: &str) -> Option<&Held> {
        self.open().find(|h| h.of.sha1 == file)
    }

    /// Opens it. The same file again is the same training, and stays as it is.
    fn hold(&mut self, new: OpenPack) {
        match self.held.iter_mut().find(|h| h.of.sha1 == new.sha1) {
            Some(h) => h.is_away = false,
            None => self.held.push(Held {
                of: new,
                there: None,
                wanted: None,
                is_away: false,
            }),
        }
    }
}

impl Held {
    /// What the person has called the training, or the file without its ending.
    fn title(&self) -> String {
        let training = self.of.pack.common().training.name.as_deref();
        let training = training.map(tmds_session::clean_text);
        let file = || {
            let name = &self.of.name;
            tmds_session::clean_text(name.rsplit_once('.').map_or(&**name, |(n, _)| n))
        };
        let name = training.filter(|n| !n.is_empty()).unwrap_or_else(file);
        match name.is_empty() {
            true => "Training".to_owned(),
            false => name.chars().take(rules::MAX_NAME).collect(),
        }
    }

    fn print(&self) -> [u8; 20] {
        self.of.pack.common().track.fingerprint
    }

    /// By which rules it was driven.
    fn kind(&self) -> RaceKind {
        match self.of.pack.common().kind {
            Kind::Race | Kind::TestDrive => RaceKind::Race,
            Kind::Platform => RaceKind::Platform,
            Kind::Puzzle => RaceKind::Puzzle,
        }
    }

    /// Its track, if it is one of the game's.
    fn on(&self) -> Option<TrackSource> {
        let name = self.of.pack.common().track.name.as_deref()?;
        ghost::race(name)
    }
}

fn tries(n: usize) -> String {
    match n {
        1 => "1 try".to_owned(),
        n => format!("{} tries", grouped(n)),
    }
}

/// For its row: how many tries, on which track, how large.
fn row_text(facts: Option<&PackFacts>, on: Option<&str>, len: u64) -> String {
    let n = facts.map(|f| format!(", {}", tries(f.tries as usize)));
    let on = on.and_then(ghost::race);
    let on = on.map(|t| format!(" on {}", race_name(&t)));
    let (n, on) = (n.unwrap_or_default(), on.unwrap_or_default());
    format!("Training{n}{on} · {}", rules::size(len))
}

/// There is not enough room for one more.
pub(super) fn no_room() -> String {
    format!(
        "There is no room to store this training: one can have {}, and all together {}, those in the recycle bin included. Delete one there for good. It is open {}.",
        rules::size(MAX_PACK),
        rules::size(MAX_PACKS),
        HERE.closing()
    )
}

/// As something new for the library.
fn new_item(of: &OpenPack, name: String) -> NewItem {
    NewItem {
        kind: PACK,
        name,
        file: of.sha1.clone(),
        len: of.bytes.len() as u64,
        source: None,
        ghost: None,
        block: None,
        pack: Some(PackFacts::of(&of.pack)),
        on: pack_facts::track_of(&of.pack),
        look: None,
        from: None,
        by_itself: false,
    }
}

impl TmdsApp {
    /// Takes those that have come. They are stored like ghosts, by the same box.
    pub(super) fn take_packs(&mut self) {
        while self.can_add()
            && let Some((new, number)) = self.desk.packs.waiting.pop_front()
        {
            say("opened a ghost pack");
            let by_hand = number >= self.desk.by_hand_from;
            let file = new.sha1.clone();
            self.desk.packs.hold(new);
            let is_stored = self.desk.library.with_file(&file).is_some();
            if !is_stored && by_hand && self.keeps_ghosts() && !self.desk.refused.contains(&file) {
                // What there is to say is said when that is done.
                self.keep(&Thing::Pack(file));
                continue;
            }
            self.tell_of_pack(&file);
        }
    }

    /// One out of a library that is not to be stored here.
    pub(super) fn only_open_pack(&mut self, new: &NewItem, bytes: Vec<u8>) -> bool {
        let Ok(pack) = tmds_session::read_pack(&bytes) else {
            return false;
        };
        self.desk.packs.hold(OpenPack {
            name: new.name.clone(),
            sha1: new.file.clone(),
            pack: Arc::new(pack),
            bytes,
        });
        true
    }

    /// One that is open, as a file: its name and its bytes.
    pub(in crate::app) fn pack_as_file(&self, file: &str) -> Option<(String, Vec<u8>)> {
        let held = self.desk.packs.get(file)?;
        Some((held.title(), held.of.bytes.clone()))
    }

    /// What is to be stored of it.
    pub(super) fn pack_to_keep(&self, file: &str) -> Option<(NewItem, crate::library::Bytes)> {
        let held = self.desk.packs.get(file)?;
        let items = self.desk.library.index().into_iter().flat_map(Index::kept);
        let taken: Vec<&str> = items
            .filter(|i| i.kind != SAVE)
            .map(|i| i.name.as_str())
            .collect();
        let name = rules::accepted(&held.title(), &taken).unwrap_or_else(|| "A training".into());
        Some((new_item(&held.of, name), bytes_to_keep(&held.of.bytes)))
    }

    /// How many tries it has, where they can be seen, and whether it is stored.
    pub(super) fn tell_of_pack(&mut self, file: &str) {
        let Some(held) = self.desk.packs.get(file) else {
            return;
        };
        let n = tries(held.of.pack.rows().len());
        let (on, print) = (self.track_of_pack(held), held.print());
        let mut what = Vec::new();
        let mut text = if self.desk.game.is_none() {
            format!("This training has {n}. Add your game to watch them.")
        } else if self.open_print() == Some(print) {
            format!(
                "This training has {n} on the open track. You find it above the ghosts, under Ghosts and lines."
            )
        } else if let Some(on) = on {
            what.push(Do::WatchTries(on));
            format!("This training has {n} on {}.", self.place_name(&on))
        } else {
            format!(
                "This training has {n} on a track that is not in your game. If you have that track, open it: then the tries drive there."
            )
        };
        if self.desk.library.with_file(file).is_some() {
            text += " It is stored on this device.";
            what.push(Do::OpenLibrary);
        } else {
            text += &format!(" It is open {}.", HERE.closing());
            if self.desk.can_keep() && self.full_text().is_none() {
                what.insert(0, Do::Keep(vec![Thing::Pack(file.to_owned())]));
            }
        }
        // That it was only open is not true any more.
        let is_of_it =
            |d: &Do| matches!(d, Do::Keep(all) if all.contains(&Thing::Pack(file.to_owned())));
        self.desk.notices.retain(|n| !n.what.iter().any(is_of_it));
        self.tell(text, None);
        if let Some(n) = self.desk.notices.last_mut() {
            n.what = what;
        }
        if self.desk.library.with_file(file).is_some() {
            self.only_confirms();
        }
    }

    // --- the library ----------------------------------------------------------------------------------------

    /// The rows of the Library page: what is only open, then what is stored, the newest first.
    pub(in crate::app) fn pack_rows(&self) -> Vec<pages::Row<'_>> {
        let desk = &self.desk;
        let index = desk.library.index();
        let row = |thing, name, what, state| pages::Row {
            thing,
            name,
            what,
            state,
            can_show: desk.game.is_some(),
            can_rename: matches!(state, pages::State::Kept),
            is_ghost: true,
        };
        let is_open = |h: &&Held| desk.library.with_file(&h.of.sha1).is_none();
        let open = desk.packs.open().filter(is_open).map(|h| {
            let facts = PackFacts::of(&h.of.pack);
            let on = pack_facts::track_of(&h.of.pack);
            let what = row_text(Some(&facts), on.as_deref(), h.of.bytes.len() as u64);
            let state = match desk.library.binned_with(&h.of.sha1) {
                Some(_) => pages::State::Binned,
                None => pages::State::Open,
            };
            let thing = Thing::Pack(h.of.sha1.clone());
            row(thing, h.of.name.as_str(), what, state)
        });
        let kept = index.into_iter().flat_map(Index::kept);
        let kept = kept.filter(|i| i.kind == PACK).map(|i| {
            let what = row_text(i.pack.as_ref(), i.on.as_deref(), i.len);
            let state = match desk.unread.get(&i.id) {
                None => pages::State::Kept,
                Some(Trouble::Damaged) => pages::State::Damaged,
                Some(_) => pages::State::Unread,
            };
            row(Thing::Stored(i.id.clone()), i.name.as_str(), what, state)
        });
        let mut all: Vec<_> = kept.chain(open).collect();
        all.reverse();
        all
    }

    /// The track of the game that such a row is about.
    pub(in crate::app) fn track_of_row(&self, thing: &Thing) -> Option<TrackSource> {
        match thing {
            Thing::Pack(file) => self.track_of_pack(self.desk.packs.get(file)?),
            Thing::Stored(id) => {
                let item = self.desk.library.index()?.item(id)?;
                ghost::race(item.on.as_deref()?)
            }
            _ => None,
        }
    }

    /// What the bin says of one.
    pub(super) fn binned_pack_text(i: &Item) -> String {
        row_text(i.pack.as_ref(), i.on.as_deref(), i.len)
    }

    /// Somebody wants to see one that is in the library.
    pub(super) fn show_stored_pack(&mut self, id: &str, file: &str) {
        match self.desk.packs.has(file) {
            true => self.watch_pack(file),
            false => self.want(id.to_owned(), super::Want::Show),
        }
    }

    /// It has come out of the library.
    pub(super) fn pack_out_of_library(&mut self, item: &Item, bytes: Vec<u8>) {
        match tmds_session::read_pack(&bytes) {
            Ok(pack) => {
                self.desk.packs.hold(OpenPack {
                    name: item.name.clone(),
                    sha1: item.file.clone(),
                    pack: Arc::new(pack),
                    bytes,
                });
                self.watch_pack(&item.file);
            }
            // Of a newer version, say: the bytes are what they were.
            Err(why) => self.warn(why.message, None),
        }
    }

    /// Opens its track, if that is known.
    pub(super) fn watch_pack(&mut self, file: &str) {
        let Some(held) = self.desk.packs.get(file) else {
            return;
        };
        match self.track_of_pack(held) {
            _ if self.open_print() == Some(held.print()) => self.show_first_view(),
            Some(on) => self.watch_tries(on),
            None => self.tell_of_pack(file),
        }
    }

    /// Something of the kind *other* is a pack after all: an older version has made the list anew. Whether it is one.
    pub(super) fn is_a_pack(&mut self, item: &Item, bytes: &[u8]) -> bool {
        if item.kind != OTHER || !tmds_sim::pack::is_pack(bytes) {
            return false;
        }
        let Ok(pack) = tmds_session::read_pack(bytes) else {
            return false;
        };
        let (id, file) = item.meant();
        let edit = Edit::RecognisePack {
            id,
            file,
            name: "A training".into(),
            pack: PackFacts::of(&pack),
            on: pack_facts::track_of(&pack),
        };
        self.desk.library.change(edit, None);
        true
    }

    /// It is in the recycle bin, or gone for good: then it is not on its track either. If it comes back, it is there again.
    pub(super) fn put_pack_away(&mut self, file: &str) {
        let serial = self.open_serial();
        let all = &mut self.desk.packs.held;
        let Some(h) = all.iter_mut().find(|h| h.of.sha1 == file && !h.is_away) else {
            return;
        };
        (h.is_away, h.wanted) = (true, None);
        if let Some((race, number)) = h.there.take()
            && serial == Some(race)
        {
            self.host.shell().session().close_crowd(number);
        }
    }

    /// One that is only open is closed.
    pub(super) fn close_pack(&mut self, file: &str) {
        self.put_pack_away(file);
        self.desk.packs.held.retain(|h| h.of.sha1 != file);
    }

    // --- its track ------------------------------------------------------------------------------------------

    /// One of the game's, or one that somebody has built, if it is here: that is known by its layout.
    fn track_of_pack(&self, h: &Held) -> Option<TrackSource> {
        h.on().or_else(|| self.built_with(h.print(), h.kind()))
    }

    /// Shows this track, and the tries on it.
    pub(super) fn watch_tries(&mut self, on: TrackSource) {
        let of: Vec<bool> = {
            let all = self.desk.packs.held.iter();
            all.map(|h| self.track_of_pack(h) == Some(on)).collect()
        };
        for (h, _) in self
            .desk
            .packs
            .held
            .iter_mut()
            .zip(of)
            .filter(|(_, is)| *is)
        {
            h.wanted = Some(on);
        }
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, FIRST_VIEW);
        self.desk.page = Page::Views;
        if self.open_race() != Some(on) {
            for v in &mut self.source_views {
                v.open_track(on);
            }
        }
    }

    fn open_serial(&self) -> Option<u64> {
        let session = self.host.shell().session();
        session.state().race.as_ref().map(|r| r.serial)
    }

    /// The layout of the open track.
    fn open_print(&self) -> Option<[u8; 20]> {
        let session = self.host.shell().session();
        let race = session.state().race.as_ref()?;
        Some(TrackLayout::of(race.layout()?).fingerprint())
    }

    /// Those that were in the recycle bin and are in the library again. What is in neither is gone for good.
    fn packs_come_back(&mut self) {
        let library = &self.desk.library;
        if library.index().is_none() || !self.desk.packs.held.iter().any(|h| h.is_away) {
            return;
        }
        self.desk.packs.held.retain_mut(|h| {
            h.is_away = h.is_away && library.with_file(&h.of.sha1).is_none();
            !h.is_away || library.binned_with(&h.of.sha1).is_some()
        });
    }

    /// Puts them onto their track once that is open. One that was taken off there is let go.
    pub(super) fn follow_packs(&mut self) {
        self.packs_come_back();
        if self.desk.packs.held.is_empty() {
            return;
        }
        let Some(serial) = self.open_serial() else {
            return;
        };
        let there: Vec<(u32, Arc<str>)> = {
            let session = self.host.shell().session();
            let all = session.state().crowds().iter();
            all.map(|c| (c.number, Arc::clone(&c.name))).collect()
        };
        self.desk.packs.held.retain(|h| match h.there {
            Some((race, number)) => race != serial || there.iter().any(|(n, _)| *n == number),
            None => true,
        });
        // One that is stored is called what the library calls it.
        for h in &self.desk.packs.held {
            let item = self.desk.library.with_file(&h.of.sha1);
            let its = |n: &u32| h.there == Some((serial, *n));
            let now = there.iter().find(|(n, _)| its(n));
            if let (Some(item), Some((number, name))) = (item, now)
                && *item.name != **name
            {
                let mut session = self.host.shell().session();
                session.name_crowd(*number, &item.name);
            }
        }
        let is_new = |h: &Held| !h.is_away && h.there.is_none_or(|(race, _)| race != serial);
        if !self.desk.packs.held.iter().any(is_new) {
            return;
        }
        // Not before it has been read.
        let Some(print) = self.open_print() else {
            return;
        };
        let on = self.open_race();
        let mut is_other = false;
        for h in self.desk.packs.held.iter_mut().filter(|h| is_new(h)) {
            if h.print() != print {
                // The same name, and another layout.
                if on.is_some() && h.wanted == on {
                    (is_other, h.wanted) = (true, None);
                }
                continue;
            }
            h.wanted = None;
            let item = self.desk.library.with_file(&h.of.sha1);
            let title = item.map_or_else(|| h.title(), |i| i.name.clone());
            let pack = Arc::clone(&h.of.pack);
            let opened = self.host.shell().session().open_crowd(&title, pack);
            if let Ok(number) = opened {
                h.there = Some((serial, number));
            }
        }
        if is_other {
            let text = "The tries can't be shown here: they were driven on a track with this name whose pieces are not the same as in your game.";
            self.warn(text.into(), None);
        }
    }
}
