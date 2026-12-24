//! Tracks that are built here, in the library and in the project: a part of `flow.rs` (`docs/studio/track-builder.md` 4).
//!
//! All tracks of the library are in the project while a game is open. In every frame both places are compared, by numbers that grow with each change: what
//! somebody has built is stored a second later, at once when they leave the builder, and what another window has stored comes in here. **Nobody's work is
//! lost:** where both have changed the same track, the one that comes later is kept as a track of its own.
//!
//! The list of the library never has a track's name, only which environment it is and how many blocks it has. The name is in the track's file.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use tmds_core::pieces::Environment;
use tmds_session::build::{self, BuiltTrack, TrackKept};
use tmds_session::{BuildOpen, Wish};
use web_time::{Duration, Instant};

use super::bin::Leaving;
use super::{TmdsApp, say};
use crate::library::bytes_to_keep;
use crate::library::index::{Edit, Item, Meant, NewItem, OTHER, TRACK, how};
use crate::library::store::{Answer, Trouble};

/// So long after the last change a track is stored.
const REST: Duration = Duration::from_secs(1);

/// A track of the project, and what is known of it in the library.
struct Link {
    number: u32,
    /// Its thing in the library, with the bytes that this window has seen last. `None`: it is only open.
    item: Option<Meant>,
    /// Its version when it was stored or read.
    stored: u64,
    /// Its version when this was looked at last, and since when it has been that.
    seen: u64,
    since: Instant,
    /// The version that is on its way into the library, by the hash of its bytes.
    writing: Option<(String, u64)>,
    /// Why it could not be stored. It is tried again with the next change.
    trouble: Option<Trouble>,
    /// The library has newer bytes, which are to come in here.
    is_old: bool,
    /// It is stored without a rest.
    at_once: bool,
}

impl Link {
    fn new(number: u32, seen: u64) -> Self {
        Self {
            number,
            item: None,
            stored: 0,
            seen,
            since: Instant::now(),
            writing: None,
            trouble: None,
            is_old: false,
            at_once: false,
        }
    }
}

#[derive(Default)]
pub struct Built {
    links: Vec<Link>,
    /// The list that was compared last.
    list: Option<u64>,
    /// Files among the others that are none of ours, by their hash.
    not_ours: HashSet<String>,
    /// What this version or this game cannot read, by its id, and why.
    refused: HashMap<String, String>,
    /// To be opened in the builder as soon as it is there, by its id.
    to_open: Option<String>,
    /// In the list with this number, and with so many things that cannot be read, there was no track to read: nobody goes through it again until something
    /// has changed.
    none_in: Cell<Option<(u64, usize)>>,
}

impl Built {
    /// The number of a thing of the library in the project.
    pub fn number_of(&self, id: &str) -> Option<u32> {
        let is_it = |l: &&Link| l.item.as_ref().is_some_and(|(i, _)| i == id);
        self.links.iter().find(is_it).map(|l| l.number)
    }

    /// Whether something is still to be stored, or being stored.
    pub fn waits(&self) -> bool {
        let waits = |l: &Link| l.writing.is_some() || l.stored != l.seen;
        self.links.iter().any(waits)
    }

    /// The game is closed: its tracks have gone out of the project.
    pub fn clear(&mut self) {
        let not_ours = std::mem::take(&mut self.not_ours);
        *self = Self {
            not_ours,
            ..Self::default()
        };
    }

    pub fn refused(&self, id: &str) -> Option<&str> {
        self.refused.get(id).map(String::as_str)
    }

    /// Whether this may be a track that has to be read. An older version files a track that somebody has opened there among the others.
    fn is_wanted(&self, i: &Item) -> bool {
        let is_other = i.kind == OTHER
            && i.len <= build::MAX_TRACK_FILE as u64
            && !self.not_ours.contains(&i.file);
        (i.kind == TRACK || is_other)
            && !self.refused.contains_key(&i.id)
            && self.links.iter().all(|l| {
                let item = l.item.as_ref();
                item.is_none_or(|(id, _)| *id != i.id) || l.is_old && l.writing.is_none()
            })
    }
}

/// What the list of the library says of a track.
pub fn list_name(t: &BuiltTrack) -> String {
    let n = t.layout.len();
    let s = if n == 1 { "" } else { "s" };
    let env = match t.layout.environment() {
        Environment::Stadium => "Stadium",
        Environment::Desert => "Desert",
        Environment::Rally => "Rally",
    };
    format!("A {env} track, {n} block{s}")
}

impl TmdsApp {
    /// Compares the tracks of the project with those of the library. In every frame.
    pub(super) fn follow_tracks(&mut self) {
        if self.desk.game.is_none() {
            return self.desk.built.clear();
        }
        let lists = self.desk.library.lists;
        if self.desk.built.list.replace(lists) != Some(lists) {
            self.compare_tracks();
        }
        self.see_changes();
        self.store_tracks();
        self.tell_tracks();
    }

    /// Another list has come.
    fn compare_tracks(&mut self) {
        let desk = &mut self.desk;
        let index = desk.library.index();
        let mut gone = Vec::new();
        for l in &mut desk.built.links {
            let Some((id, file)) = &mut l.item else {
                continue;
            };
            let there = index.and_then(|i| i.item(id));
            let is_new = l.stored != l.seen || l.writing.is_some();
            match there.filter(|i| !i.is_in_bin()) {
                Some(i) if i.file != *file => l.is_old = true,
                Some(_) => {}
                // Another window has moved it to the bin while something was being built here: that is kept as a track of its own.
                None if is_new => l.item = None,
                None => gone.push(l.number),
            }
        }
        desk.built.links.retain(|l| !gone.contains(&l.number));
        // One that was refused may have been stored again by another version.
        let is_there = |id: &String| index.is_some_and(|i| i.item(id).is_some());
        desk.built.refused.retain(|id, _| is_there(id));
        for number in gone {
            self.host.shell().session().drop_track(number);
        }
    }

    /// Notices what was built since.
    fn see_changes(&mut self) {
        let session = self.host.shell().session();
        let all = session.track_versions();
        let built = &mut self.desk.built;
        let links = &mut built.links;
        let before = links.len();
        links.retain(|l| all.contains_key(&l.number));
        if links.len() != before {
            built.none_in.set(None);
        }
        for (number, version) in all {
            let link = links.iter_mut().find(|l| l.number == number);
            match link {
                Some(l) if l.seen != version => {
                    (l.seen, l.since, l.trouble) = (version, Instant::now(), None);
                }
                Some(_) => {}
                None => links.push(Link::new(number, version)),
            }
        }
    }

    /// Stores what has rested for a moment, or at once what is not in the builder.
    fn store_tracks(&mut self) {
        let desk = &self.desk;
        if desk.library.is_busy() || !desk.library.keeps_new() {
            return;
        }
        let open = {
            let session = self.host.shell().session();
            let s = session.state();
            // A test drive ends the rest, too.
            let drives = s.drive.is_on();
            s.building.open().filter(|_| !drives)
        };
        let is_ripe = |l: &&Link| {
            l.stored != l.seen
                && l.writing.is_none()
                && l.trouble.is_none()
                && (l.at_once || Some(l.number) != open || l.since.elapsed() >= REST)
        };
        let Some(number) = desk.built.links.iter().find(is_ripe).map(|l| l.number) else {
            return;
        };
        self.store_track(number);
    }

    fn store_track(&mut self, number: u32) {
        let (bytes, name) = {
            let session = self.host.shell().session();
            let track = session.state().doc.built(number).cloned();
            let (Some(track), Some(bytes)) = (track, session.track_file(number)) else {
                return;
            };
            (bytes, list_name(&track))
        };
        let new = NewItem {
            kind: TRACK,
            name,
            file: sha1_smol::Sha1::from(&bytes[..]).digest().to_string(),
            len: bytes.len() as u64,
            source: None,
            ghost: None,
            on: None,
            look: None,
        };
        let mut links = self.desk.built.links.iter_mut();
        let Some(link) = links.find(|l| l.number == number) else {
            return;
        };
        (link.writing, link.at_once) = (Some((new.file.clone(), link.seen)), false);
        let edit = match link.item.clone() {
            Some((id, file)) => Edit::Rewrite { id, file, new },
            None => Edit::Keep(new),
        };
        self.desk.library.change(edit, Some(bytes_to_keep(&bytes)));
    }

    /// An answer about a track that this window has stored. Whether it was one.
    pub(super) fn track_is_stored(&mut self, edit: &Edit, answer: Answer<()>) -> bool {
        let Some(new) = edit.new_item().filter(|n| n.kind == TRACK) else {
            return false;
        };
        self.desk.built.none_in.set(None);
        let is_it = |w: &mut (String, u64)| w.0 == new.file;
        let mut links = self.desk.built.links.iter_mut();
        let found = links.find_map(|l| l.writing.take_if(is_it).map(|w| (l, w.1)));
        let Some((link, version)) = found else {
            // The game was closed meanwhile.
            return true;
        };
        match answer {
            Ok(()) => {
                let item = self.desk.library.with_file(&new.file);
                link.item = item.map(Item::meant);
                (link.stored, link.is_old) = (version, false);
            }
            Err(Trouble::Changed) => {
                let number = link.number;
                self.split_track(number);
            }
            Err(why) => {
                link.trouble = Some(why);
                say(&format!("a track cannot be stored: {why:?}"));
                self.library_trouble(why);
            }
        }
        true
    }

    /// Another window has stored this track meanwhile, too. What was built here becomes a track of its own, and this window goes on with it.
    fn split_track(&mut self, number: u32) {
        self.desk.built.none_in.set(None);
        let new = {
            let mut session = self.host.shell().session();
            let name = session.state().doc.built(number).map(|t| t.name.clone());
            let name = name.unwrap_or_else(|| "Track".into());
            const MARK: &str = " (other window)";
            let short: String = name.chars().take(64 - MARK.len()).collect();
            let name = format!("{}{MARK}", short.trim_end());
            session.split_track(number, &name).map(|n| (n, name))
        };
        match new {
            Ok((new, name)) => {
                // The old one comes in as the other window has it.
                let mut links = self.desk.built.links.iter_mut();
                if let Some(l) = links.find(|l| l.number == number) {
                    (l.is_old, l.stored) = (true, l.seen);
                }
                let version = self.host.shell().session().track_version(new);
                self.desk.built.links.push(Link {
                    at_once: true,
                    ..Link::new(new, version.unwrap_or_default())
                });
                say("another window has changed the same track");
                let text = format!(
                    "This track was changed in another window, too. Nothing is lost: what you have built here is \"{name}\" from now on."
                );
                self.warn(text, None);
            }
            Err(e) => self.warn(e.message, None),
        }
    }

    // --- out of the library ----------------------------------------------------------------------------------

    /// The next track that has to be read.
    pub(super) fn next_track(&self) -> Option<Item> {
        let desk = &self.desk;
        {
            // What a block is only the game knows.
            let session = self.host.shell().session();
            session.state().building.kit()?;
        }
        let now = (desk.library.lists, desk.unread.len());
        if desk.built.none_in.get() == Some(now) {
            return None;
        }
        let mut all = desk.library.index()?.kept();
        let found = all.find(|i| desk.built.is_wanted(i) && !desk.unread.contains_key(&i.id));
        desk.built.none_in.set(found.is_none().then_some(now));
        found.cloned()
    }

    pub(super) fn track_out_of_library(&mut self, item: &Item, bytes: &[u8]) {
        if item.kind == OTHER && !build::is_ours(bytes) {
            self.desk.built.not_ours.insert(item.file.clone());
            return;
        }
        let links = &self.desk.built.links;
        let is_it = |l: &&Link| l.item.as_ref().is_some_and(|(id, _)| *id == item.id);
        let old = links
            .iter()
            .find(is_it)
            .map(|l| (l.number, l.stored != l.seen));
        if let Some((number, true)) = old {
            // Something was built here while it was being read.
            return self.split_track(number);
        }
        let number = {
            let mut session = self.host.shell().session();
            match old {
                Some((number, _)) => session.renew_track(number, bytes).map(|()| number),
                None => session.bring_track(bytes),
            }
        };
        match number {
            Ok(number) => {
                let version = self.host.shell().session().track_version(number);
                let version = version.unwrap_or_default();
                let links = &mut self.desk.built.links;
                links.retain(|l| l.number != number);
                links.push(Link {
                    item: Some(item.meant()),
                    stored: version,
                    ..Link::new(number, version)
                });
                if self
                    .desk
                    .built
                    .to_open
                    .take_if(|id| *id == item.id)
                    .is_some()
                {
                    self.show_builder(number);
                }
            }
            Err(e) => {
                // It stays in the library: another version, or another game, may read it.
                say("a track of the library cannot be opened");
                let mut text = e.message;
                if let Some(first) = text.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                self.desk
                    .built
                    .refused
                    .insert(item.id.clone(), text.clone());
                if self
                    .desk
                    .built
                    .to_open
                    .take_if(|id| *id == item.id)
                    .is_some()
                {
                    self.warn(format!("{text}."), None);
                }
            }
        }
    }

    /// Shows a track of the library in the builder.
    pub(super) fn show_track(&mut self, id: &str) {
        match self.desk.built.number_of(id) {
            Some(number) => self.show_builder(number),
            None => {
                if let Some(why) = self.desk.built.refused(id) {
                    let text = format!("{why}.");
                    return self.warn(text, None);
                }
                self.desk.built.to_open = Some(id.to_owned());
                // The blocks come with that view, and only then the track can be read.
                self.show_first_view();
            }
        }
    }

    fn show_builder(&mut self, number: u32) {
        self.host
            .studio()
            .send(BuildOpen::of(build::TrackRef::Number(number)));
        self.show_first_view();
    }

    // --- what the view asks for, and is told ------------------------------------------------------------------

    /// Whether this was a wish about a track.
    pub(super) fn grant_track(&mut self, w: Wish) -> bool {
        let Wish::BinTrack(number) = w else {
            return false;
        };
        self.desk.built.none_in.set(None);
        let links = &self.desk.built.links;
        let item = links.iter().find(|l| l.number == number);
        let item = item.and_then(|l| l.item.as_ref());
        let index = self.desk.library.index();
        let item = item.and_then(|(id, _)| index?.item(id)).cloned();
        match item {
            // The state that is stored last goes there; what was built in the last second goes with it.
            Some(item) if self.desk.library.with_file(&item.file).is_some() => {
                let links = &mut self.desk.built.links;
                if let Some(l) = links.iter_mut().find(|l| l.number == number) {
                    (l.stored, l.writing) = (l.seen, None);
                }
                self.move_to_bin(vec![(item, Leaving::Close)], how::MOVED);
            }
            // It was only open.
            _ => {
                self.host.shell().session().drop_track(number);
                self.desk.built.links.retain(|l| l.number != number);
            }
        }
        true
    }

    /// The view says whether a track is kept, and closing the window asks for one that is not.
    fn tell_tracks(&mut self) {
        let can = self.desk.library.keeps_new();
        let mut session = self.host.shell().session();
        let mut only_open = Vec::new();
        for l in &self.desk.built.links {
            let is_new = l.stored != l.seen || l.writing.is_some();
            let kept = match (&l.item, is_new) {
                (Some(_), false) => TrackKept::Kept,
                (_, true) if can && l.trouble.is_none() => TrackKept::Waits,
                _ => TrackKept::Open,
            };
            if kept == TrackKept::Open
                && let Some(t) = session.state().doc.built(l.number)
            {
                only_open.push(format!("the track \"{}\"", t.name));
            }
            session.set_track_kept(l.number, kept);
        }
        drop(session);
        self.host.only_open.extend(only_open);
        self.host.keeping |= can && self.desk.built.waits();
    }

    /// The window is being closed: whatever is not stored yet is stored now.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn store_tracks_now(&mut self) {
        self.see_changes();
        if !self.desk.library.keeps_new() {
            return;
        }
        let links = self.desk.built.links.iter();
        let waits = links.filter(|l| l.stored != l.seen && l.trouble.is_none());
        // One that is being stored in an older state gets its thing in the library only with the answer, which nobody waits for any more.
        let waits = waits.filter(|l| l.writing.is_none() || l.item.is_some());
        let all: Vec<u32> = waits.map(|l| l.number).collect();
        for number in all {
            self.store_track(number);
        }
    }
}
