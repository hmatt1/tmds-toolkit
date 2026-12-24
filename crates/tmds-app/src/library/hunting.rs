//! Finished drives go into the library by themselves (`docs/studio/hunting.md` 3). A part of `flow.rs`.
//!
//! The session hands each one over once ([`tmds_session::Session::take_finished`]). Here it becomes a ghost that is only open, like one that somebody has
//! added, so everything that is there for those counts for it, too: it is named before the window goes, it is on the Library page and comes onto its
//! track. Then it is written, one after the other and in the order in which they were driven. **What cannot be written waits:** it is tried again after the
//! next finish, when something has made room, and when somebody comes back to the window. As long as one waits like that, a line says so in every view.

use tmds_session::{Fate, LastDrive};

use super::*;
use crate::library::index::{DRIVE, MAX_KEPT};

/// One that is not written yet.
struct Waits {
    /// The session's number for it.
    id: u64,
    /// The hash of its file.
    file: String,
    /// Another window had not written it when it went.
    was_found: bool,
}

/// Why finished drives are only here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Because {
    /// The library has as many things as it can have: what has to go is in it, or in the bin.
    IsFull {
        bin: bool,
    },
    Trouble(Trouble),
    /// The box is not ticked any more.
    NotWanted,
}

/// What only this needs.
#[derive(Default)]
pub struct Hunt {
    /// The oldest first.
    waiting: Vec<Waits>,
    /// This one is being written, by its hash.
    busy: Option<String>,
    /// The last one could not be written.
    why: Option<Trouble>,
    /// Something has happened since, so it may work now.
    tries: bool,
    /// Drives could be stored in this window, and the box is still ticked. If the storage fails later, they are all held and tried again.
    could: bool,
    /// The one that was finished last: the session's number, its hash, its name.
    last: Option<(u64, String, String)>,
    /// Somebody wants to watch that one.
    watches: bool,
    /// Those that are in the file that is being saved.
    in_file: Vec<String>,
    /// The window goes as soon as everything is written.
    #[cfg(not(target_arch = "wasm32"))]
    closes: bool,
    #[cfg(target_arch = "wasm32")]
    has_looked: bool,
}

impl Hunt {
    /// Something has made room, or somebody is here again.
    pub fn try_again(&mut self) {
        self.tries = true;
    }

    /// What was saved is somebody's file now.
    pub fn take_file(&mut self) -> Vec<String> {
        std::mem::take(&mut self.in_file)
    }

    pub fn watch(&mut self) {
        self.watches = true;
    }
}

impl TmdsApp {
    /// In every frame, before the library and the track are compared.
    pub(super) fn follow_finished(&mut self) {
        let library = &self.desk.library;
        let hunt = &mut self.desk.hunt;
        let could = library.keeps() && (hunt.could || library.keeps_new());
        // The box is ticked again.
        hunt.tries |= could && !hunt.could;
        hunt.could = could;
        self.host.shell().session().store_finished(could);
        #[cfg(target_arch = "wasm32")]
        self.look_for_left_ones();
        if self.can_add() {
            let new = self.host.shell().session().take_finished();
            if !new.is_empty() {
                self.desk.hunt.try_again();
                let library = &mut self.desk.library;
                // It may only have been refused for a moment.
                if library.trouble() == Some(Trouble::Refused) && !library.is_busy() {
                    library.load();
                }
            }
            for d in new {
                self.take_finished_drive(&d);
            }
            if std::mem::take(&mut self.desk.hunt.watches)
                && let Some((_, file, _)) = self.desk.hunt.last.clone()
            {
                self.watch(&file);
            }
        }
        self.look_what_is_written();
        self.write_next();
        self.tell_the_finish();
        #[cfg(target_arch = "wasm32")]
        {
            let is_empty = {
                let session = self.host.shell().session();
                session.finished_not_written().next().is_none()
            };
            if is_empty && self.desk.hunt.has_looked {
                self.host.goes.nothing_is_left();
            }
        }
    }

    fn take_finished_drive(&mut self, d: &LastDrive) {
        self.name_drives();
        let name = self.host.shell().session().next_drive();
        let Some(whole) = on_track::whole_ghost(&name, d.file().to_vec()) else {
            // Then it is offered as it was before drives were stored by themselves.
            log::warn!("a finished drive is no ghost that the library takes");
            return self.host.shell().session().offer_finished(d.id());
        };
        let file = whole.sha1.clone();
        if let Some(there) = self.desk.library.with_file(&file) {
            // The very same one: another window has written it.
            self.desk.hunt.last = Some((d.id(), file, there.name.clone()));
            return self.host.shell().session().finished_is_safe(d.id());
        }
        self.desk.links.is_of(&file, d.track, DRIVE);
        self.push_ghost(Held {
            file: Rc::new(whole),
            name: name.clone(),
            on: Some(d.track.name()),
            look: None,
        });
        self.desk.hunt.last = Some((d.id(), file.clone(), name));
        let was_found = self.host.shell().session().was_found(d.id());
        self.desk.hunt.waiting.push(Waits {
            id: d.id(),
            file,
            was_found,
        });
    }

    /// Takes out what is safe, and what somebody has decided about.
    fn look_what_is_written(&mut self) {
        let mut found = Vec::new();
        let mut is_written = false;
        let desk = &mut self.desk;
        let mut session = self.host.shell().session();
        desk.hunt.waiting.retain(|w| {
            let item = desk.library.with_file(&w.file);
            let item = item.or(desk.library.binned_with(&w.file));
            is_written |= item.is_some();
            found.extend(item.filter(|_| w.was_found).map(|i| i.name.clone()));
            // Closed by hand: its message has it, and can bring it back.
            let is_open = desk.ghosts.iter().any(|g| g.held.file.sha1 == w.file);
            let stays = item.is_none() && (is_open || desk.keeping.contains_key(&w.file));
            if !stays {
                session.finished_is_safe(w.id);
            }
            stays
        });
        drop(session);
        if is_written {
            // The others may go, too.
            desk.hunt.why = None;
            self.offer_a_promise();
        }
        for name in found {
            let text = format!(
                "\"{name}\" was not stored yet when the page was closed the last time. It is now."
            );
            self.name_it(text, false, Vec::new());
        }
    }

    /// The first one of all is stored in a browser: from now on somebody has something to lose.
    fn offer_a_promise(&mut self) {
        let index = self.desk.library.index();
        let items = index.into_iter().flat_map(|i| &i.items);
        let driven = items.filter(|i| i.from.as_deref() == Some(DRIVE));
        if HERE == Place::Browser && driven.count() == 1 {
            let text = "Your first drive is stored in this browser. It may clear what it keeps when it needs room.";
            self.tell(text.into(), Some(Do::AskToKeep));
        }
    }

    fn write_next(&mut self) {
        let hunt = &self.desk.hunt;
        let may = hunt.why.is_none() || hunt.tries;
        if hunt.busy.is_some() || !may || !self.keeps_ghosts() || !self.can_add() {
            return;
        }
        let Some(file) = hunt.waiting.first().map(|w| w.file.clone()) else {
            return;
        };
        let mut open = self.desk.ghosts.iter();
        let id = open.find(|g| g.held.file.sha1 == file).map(|g| g.id);
        if let Some(id) = id {
            self.desk.hunt.busy = Some(file.clone());
            self.desk.hunt.tries = false;
            self.keep_quietly(&file, id);
        }
    }

    /// An answer for one that is being written. Whether it was one: then the line says what there is to say.
    pub(super) fn finished_was_tried(&mut self, file: &str, answer: Answer<()>) -> bool {
        let hunt = &mut self.desk.hunt;
        if hunt.busy.take_if(|b| b == file).is_none() {
            return false;
        }
        if let Err(why) = answer {
            say(&format!("a finished drive could not be stored: {why:?}"));
            hunt.why = Some(why);
            if why == Trouble::Newer {
                self.library_trouble(why);
            }
        }
        true
    }

    fn tell_the_finish(&self) {
        let Some((id, file, name)) = &self.desk.hunt.last else {
            return;
        };
        let library = &self.desk.library;
        let fate = if library.with_file(file).is_some() {
            Fate::Stored
        } else if self.because().is_some() {
            Fate::OnlyHere
        } else {
            Fate::Waits
        };
        self.host.shell().session().tell_finish(*id, name, fate);
    }

    /// Those that nobody has as a file either.
    fn only_here(&self) -> impl Iterator<Item = &Waits> {
        let desk = &self.desk;
        let all = desk.hunt.waiting.iter();
        all.filter(|w| !desk.links.have_files.contains(&w.file))
    }

    /// Why some are only here. `None`: they are on their way, or there are none.
    fn because(&self) -> Option<Because> {
        self.only_here().next()?;
        let (library, hunt) = (&self.desk.library, &self.desk.hunt);
        if !library.keeps() {
            return Some(Because::NotWanted);
        }
        let is_held = library.is_unread().then_some(Trouble::Busy);
        if let Some(why) = library.trouble().or(is_held) {
            return Some(Because::Trouble(why));
        }
        if let Some(index) = library.index().filter(|i| i.is_full()) {
            let bin = index.kept().count() < MAX_KEPT;
            return Some(Because::IsFull { bin });
        }
        hunt.why.map(Because::Trouble)
    }

    /// The line in every view, for as long as finished drives are only here.
    pub(super) fn only_here_bar(&mut self, ui: &mut egui::Ui) {
        let Some(because) = self.because() else {
            return;
        };
        let n = self.only_here().count();
        let why = match because {
            Because::IsFull { bin: false } => "your library is full",
            Because::IsFull { bin: true } => "your library is full with what is in its recycle bin",
            Because::Trouble(Trouble::Full) => "there is no room left on this device",
            Because::Trouble(_) => "they can't be stored just now",
            Because::NotWanted => "you have chosen not to keep files",
        };
        let (drives, them) = match n {
            1 => ("1 finished drive is".to_owned(), "it"),
            n => (format!("{n} finished drives are"), "them"),
        };
        let bin = self.desk.library.bin().map_or(0, |b| b.len);
        let makes_room = matches!(
            because,
            Because::IsFull { bin: true } | Because::Trouble(Trouble::Full)
        );
        let mut act = None;
        let mut save = false;
        egui::Panel::top("only_here").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("{drives} only here: {why}."));
                save = ui.button(format!("Save {them} as a file")).clicked();
                if makes_room && bin > 0 {
                    let text = format!("Empty the bin ({})", rules::size(bin));
                    if ui.button(text).clicked() {
                        let index = self.desk.library.index();
                        let all = index.into_iter().flat_map(Index::binned);
                        act = Some(Act::AskDelete(all.map(Item::meant).collect()));
                    }
                } else if !matches!(because, Because::Trouble(_))
                    && self.desk.page != Page::Library
                    && ui.button("Open the library").clicked()
                {
                    act = Some(Act::OpenLibrary);
                }
            });
        });
        if save {
            self.save_only_here();
        }
        if let Some(act) = act {
            let ctx = ui.ctx().clone();
            self.act(&act, &ctx);
        }
    }

    /// All of them as one library, which can be added like any other file.
    fn save_only_here(&mut self) {
        let wanted: Vec<String> = self.only_here().map(|w| w.file.clone()).collect();
        let open = self.desk.ghosts.iter().map(|g| &g.held);
        let held = open.filter(|h| wanted.contains(&h.file.sha1));
        let held: Vec<&Held> = held.take(bundle::MAX_THINGS).collect();
        let items = held.iter().map(|h| NewItem {
            kind: GHOST,
            name: h.name.clone(),
            file: h.file.sha1.clone(),
            len: h.file.bytes.len() as u64,
            source: None,
            ghost: Some(h.file.facts),
            on: h.on.clone(),
            look: None,
            from: None,
        });
        let index = Index::of(items, 0).only(|_| true);
        let files = held
            .iter()
            .map(|h| (h.file.sha1.clone(), h.file.bytes.clone()));
        let files: Vec<(String, Vec<u8>)> = files.collect();
        let done = Exported {
            zip: bundle::write(&index, &files),
            kinds: index.items.iter().map(|i| i.kind.clone()).collect(),
            lost: 0,
        };
        self.has_exported(done);
        self.desk.hunt.in_file = files.into_iter().map(|f| f.0).collect();
    }

    /// Whether finished drives are still on their way into the library, and there is hope.
    #[cfg(not(target_arch = "wasm32"))]
    fn is_writing_finished(&self) -> bool {
        let waits = self.only_here().next().is_some() && self.because().is_none();
        waits || self.host.shell().session().finished_untold() > 0
    }

    /// The window is to be closed: a finished drive at the wheel is taken as it is, and the window waits until it is written. Whether it does. If that
    /// does not work, somebody is asked, as before.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn waits_for_finished(&mut self) -> bool {
        self.host.shell().session().hand_over();
        self.follow_finished();
        self.desk.hunt.closes = self.is_writing_finished();
        self.desk.hunt.closes
    }

    /// It was to be closed, and nothing is in the way any more.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn can_close_now(&mut self) -> bool {
        let is_done = self.desk.hunt.closes && !self.is_writing_finished();
        self.desk.hunt.closes &= !is_done;
        is_done
    }

    /// What tabs have left that were closed before everything was written. Once, when it is known what there is.
    #[cfg(target_arch = "wasm32")]
    fn look_for_left_ones(&mut self) {
        if self.desk.hunt.has_looked || !self.can_add() {
            return;
        }
        self.desk.hunt.has_looked = true;
        for (track, file) in self.host.goes.left_by_others() {
            self.host.shell().session().found_finished(track, &file);
        }
    }
}
