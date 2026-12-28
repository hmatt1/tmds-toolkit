//! Finished drives go into the library by themselves (`docs/studio/hunting.md` 3). A part of `flow.rs`.
//!
//! The session hands each one over once ([`tmds_session::Session::take_finished`]). Here it becomes a ghost that is only open, like one that somebody has
//! added, so everything that is there for those counts for it, too: it is named before the window goes, it is on the Library page and comes onto its
//! track. Then it is written, one after the other and in the order in which they were driven. **What cannot be written waits:** it is tried again after the
//! next finish, when something has made room, and when somebody comes back to the window. As long as one waits like that, a line says so in every view.

use tmds_session::{Fate, LastDrive};

use super::*;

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
    /// What is left is kept for tracks ([`crate::library::index::FOR_TRACKS`]).
    IsForTracks,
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
    /// Saves them as a file. A dialog of its own, so that no other file is taken for theirs.
    saver: Saver,
    /// Those that are in that file.
    in_file: Vec<String>,
    /// So many were not stored when somebody has last read that on a phone: other messages come before it then.
    read: usize,
    /// So many were not stored when somebody has put that line away over a picture: a small button is left of it.
    folded: usize,
    /// The window goes as soon as everything is written.
    #[cfg(not(target_arch = "wasm32"))]
    closes: bool,
    #[cfg(target_arch = "wasm32")]
    has_looked: bool,
    #[cfg(test)]
    pub as_in_a_browser: bool,
}

impl Hunt {
    /// Something has made room, or somebody is here again.
    pub fn try_again(&mut self) {
        self.tries = true;
    }

    /// Whether this one is being written just now without anybody having asked for it.
    pub fn is_writing(&self, file: &str) -> bool {
        self.busy.as_deref() == Some(file)
    }

    /// The window goes as soon as everything is written.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_closing(&self) -> bool {
        self.closes
    }

    /// Whether one is being written just now.
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// Whether this one is not written yet.
    pub fn waits(&self, file: &str) -> bool {
        self.waiting.iter().any(|w| w.file == file)
    }

    /// The files that were saved.
    #[cfg(test)]
    pub fn saver(&mut self) -> &mut Saver {
        &mut self.saver
    }

    pub fn watch(&mut self) {
        self.watches = true;
    }
}

impl TmdsApp {
    /// In every frame, before the library and the track are compared.
    pub(super) fn follow_finished(&mut self, ctx: &egui::Context) {
        self.has_saved_them(ctx);
        let library = &self.desk.library;
        let hunt = &mut self.desk.hunt;
        // As long as nobody knows what is stored, all of them are held: they are written as soon as the list is there, if the box says so.
        let is_unknown = library.is_unknown();
        // It may have been unknown until now, and the answer is that nothing can ever be stored: then nothing could.
        let could_before = hunt.could && !library.has_no_place();
        let could = library.keeps() && (could_before || library.keeps_new() || is_unknown);
        // The box is ticked again.
        hunt.tries |= could && !hunt.could;
        hunt.could = could;
        {
            let mut session = self.host.shell().session();
            session.store_finished(could);
            // The box may not be ticked: until that is known, nothing is left behind anywhere either.
            session.leaves_no_notes(is_unknown);
        }
        #[cfg(target_arch = "wasm32")]
        self.look_for_left_ones();
        if self.can_add() {
            let new = self.host.shell().session().take_finished();
            if !new.is_empty() {
                self.desk.hunt.try_again();
                let library = &mut self.desk.library;
                // It may only have been refused for a moment, or not have answered.
                let is_refused = library.trouble() == Some(Trouble::Refused);
                if (is_refused || library.is_unread()) && !library.is_busy() {
                    library.load();
                }
            }
            for d in new {
                self.take_finished_drive(&d);
            }
            let (last, is_driving) = {
                let shell = self.host.shell();
                let session = shell.session();
                let s = session.state();
                (s.handed_last(), s.drive.is_on())
            };
            // The wish can be here before the drive is.
            if self.desk.hunt.watches && !is_driving {
                self.desk.hunt.watches = false;
                let own = self.desk.hunt.last.clone();
                if let Some((_, file, _)) = own.filter(|l| Some(l.0) == last) {
                    self.watch(&file);
                }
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
            if is_empty && self.desk.hunt.has_looked && self.host.goes.nothing_is_left() {
                // Another tab has left something since.
                self.desk.hunt.has_looked = false;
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
        // On a track that is built here, or is in a save, it stays on that one, also if a track of the game is laid out like it.
        let on = self.driven_on(d.track, &whole.facts);
        self.desk.links.is_of(&file, on, DRIVE);
        let is_one_go = best::is_in_one_go(d.file());
        self.desk.links.going.insert(file.clone(), is_one_go);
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
        let mut stored = Vec::new();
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
            if item.is_some() {
                stored.push(w.file.clone());
            }
            stays
        });
        drop(session);
        // Another window may have written it: then it is not open besides.
        let is_open = |f: &String| !stored.contains(f);
        desk.ghosts.retain(|g| is_open(&g.held.file.sha1));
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
        // Whoever has had ghosts here for long knows what a browser is.
        let ghosts = items.filter(|i| i.own_kind() == GHOST).count();
        if ghosts == 1 && self.is_in_a_browser() {
            let text = "Your first drive is stored in this browser. It may clear what it keeps when it needs room.";
            self.tell(text.into(), Some(Do::AskToKeep));
        }
    }

    pub(in crate::app) fn is_in_a_browser(&self) -> bool {
        #[cfg(test)]
        if self.desk.hunt.as_in_a_browser {
            return true;
        }
        HERE == Place::Browser
    }

    fn write_next(&mut self) {
        let hunt = &self.desk.hunt;
        let may = hunt.why.is_none() || hunt.tries;
        let is_full = self.desk.library.is_full_for_drives();
        if hunt.busy.is_some() || !may || is_full || !self.keeps_ghosts() || !self.can_add() {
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
        } else if library.binned_with(file).is_some() {
            Fate::Binned
        } else if self.because().is_some() {
            Fate::OnlyHere
        } else {
            Fate::Waits
        };
        self.host.shell().session().tell_finish(*id, name, fate);
    }

    /// What those are called that are not written yet.
    pub(in crate::app) fn names_not_stored(&self) -> Vec<String> {
        let open = self.desk.ghosts.iter().map(|g| &g.held);
        let waits = open.filter(|h| self.desk.hunt.waits(&h.file.sha1));
        waits.map(|h| h.name.clone()).collect()
    }

    /// The same without those that somebody has as a file.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn names_only_here(&self) -> Vec<String> {
        let open = self.desk.ghosts.iter().map(|g| &g.held);
        let is_only_here = |h: &&Held| self.only_here().any(|w| w.file == h.file.sha1);
        open.filter(is_only_here).map(|h| h.name.clone()).collect()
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
        if let Some(index) = library.index().filter(|_| library.is_full_for_drives()) {
            if !index.is_full() {
                return Some(Because::IsForTracks);
            }
            let bin = !index.has_all_drives();
            return Some(Because::IsFull { bin });
        }
        hunt.why.map(Because::Trouble)
    }

    pub(super) fn has_only_here(&self) -> bool {
        self.because().is_some()
    }

    /// Whether nobody has read of all of them yet.
    pub(super) fn only_here_is_new(&mut self) -> bool {
        let n = match self.has_only_here() {
            true => self.only_here().count(),
            false => 0,
        };
        self.desk.hunt.read = self.desk.hunt.read.min(n);
        n > self.desk.hunt.read
    }

    /// The line in every view, for as long as finished drives are only here. `whole`: with what can be done. Nobody clicks while they drive.
    /// `folds`: it lies over a picture, and can be made small there. It never goes.
    pub(super) fn only_here_bar(&mut self, ui: &mut egui::Ui, whole: bool, folds: bool) {
        let Some(because) = self.because() else {
            return;
        };
        let n = self.only_here().count();
        self.desk.hunt.folded = self.desk.hunt.folded.min(n);
        if folds && self.desk.hunt.folded == n {
            let text = match n {
                1 => "1 drive is not stored".to_owned(),
                n => format!("{n} drives are not stored"),
            };
            if ui.button(text).clicked() {
                self.desk.hunt.folded = 0;
            }
            return;
        }
        let why = match because {
            Because::IsFull { bin: false } => "your library is full",
            Because::IsFull { bin: true } => "your library is full with what is in its recycle bin",
            Because::IsForTracks => {
                "the last 50 places in your library are kept for tracks you build"
            }
            Because::Trouble(Trouble::Full) => "there is no room left on this device",
            Because::Trouble(Trouble::Busy) if HERE == Place::Browser => {
                "your browser's storage doesn't answer"
            }
            Because::Trouble(_) if n == 1 => "it can't be stored just now",
            Because::Trouble(_) => "they can't be stored just now",
            Because::NotWanted => "you have chosen to store no files",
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
        let mut makes_way = false;
        let mut is_read = false;
        let is_phone = crate::phone::held(ui.ctx()) != crate::phone::Held::No;
        let others_wait = is_phone && !self.desk.notices.is_empty();
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{drives} not stored: {why}."));
            if !whole {
                return;
            }
            if HERE == Place::Browser && because == Because::Trouble(Trouble::Busy) {
                ui.label(format!("If it stays so, save {them} as a file and close the whole browser. Loading the page again is not enough."));
            }
            // One dialog at a time: what comes of it is about those that were in its file.
            let button = egui::Button::new(format!("Save {them} as a file"));
            let can = !self.desk.hunt.saver.is_busy();
            save = ui.add_enabled(can, button).clicked();
            if makes_room && bin > 0 {
                let text = format!("Empty the bin ({})", rules::size(bin));
                if ui.button(text).clicked() {
                    let index = self.desk.library.index();
                    let all = index.into_iter().flat_map(Index::binned);
                    act = Some(Act::AskDelete(all.map(Item::meant).collect()));
                }
            } else if [Because::IsForTracks, Because::IsFull { bin: false }].contains(&because) {
                makes_way = ui.button("Make room\u{2026}").clicked();
            } else if !matches!(because, Because::Trouble(_))
                && self.desk.page != Page::Library
                && ui.button("Open the library").clicked()
            {
                act = Some(Act::OpenLibrary);
            }
            // It comes again after them, and at once when there are more.
            is_read = (others_wait || folds) && ui.button("OK").clicked();
        });
        if is_read {
            self.desk.hunt.read = n;
            self.desk.hunt.folded = if folds { n } else { 0 };
        }
        if save {
            let ctx = ui.ctx().clone();
            self.save_only_here(&ctx);
        }
        if makes_way {
            self.offer_room();
        }
        if let Some(act) = act {
            let ctx = ui.ctx().clone();
            self.act(&act, &ctx);
        }
    }

    /// All of them as one library, which can be added like any other file.
    fn save_only_here(&mut self, ctx: &egui::Context) {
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
            ghost: Some(h.file.facts.clone()),
            block: None,
            pack: None,
            on: h.on.clone(),
            look: None,
            from: Some(DRIVE),
            by_itself: false,
        });
        let index = Index::of(items, 0).only(|_| true);
        let files = held
            .iter()
            .map(|h| (h.file.sha1.clone(), h.file.bytes.clone()));
        let files: Vec<(String, Vec<u8>)> = files.collect();
        if let Some(zip) = bundle::write(&index, &files) {
            let name = format!("{}, not stored", bundle::file_name(now()));
            let hunt = &mut self.desk.hunt;
            hunt.saver.start(ctx, &name, Kind::Zip, zip);
            hunt.in_file = files.into_iter().map(|f| f.0).collect();
        }
    }

    /// What has become of that file.
    fn has_saved_them(&mut self, _ctx: &egui::Context) {
        let message = self.desk.hunt.saver.take_message();
        if self.desk.hunt.saver.is_busy() {
            return;
        }
        // Whoever has closed the dialog has no file.
        let files = std::mem::take(&mut self.desk.hunt.in_file);
        let Some(message) = message else { return };
        if message.is_ok() && !self.is_in_a_browser() {
            // In a browser nobody can say that ([`Saver::is_saved`]).
            files.iter().for_each(|f| self.has_file(f));
        }
        let (text, warn) = match message {
            Ok(text) => (text, false),
            Err(text) => (text, true),
        };
        self.name_it(text, warn, Vec::new());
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
    pub(in crate::app) fn waits_for_finished(&mut self, ctx: &egui::Context) -> bool {
        self.host.shell().session().hand_over();
        self.follow_finished(ctx);
        // The library writes to its end what it has begun.
        self.write_tries();
        self.desk.hunt.closes = self.is_writing_finished();
        self.desk.hunt.closes
    }

    /// It was to be closed, and nothing is in the way any more.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn can_close_now(&mut self, ctx: &egui::Context) -> bool {
        if self.desk.hunt.closes {
            // A window that is minimized has no other pass than this one, and nobody else would ask the library for its answer.
            self.poll_library(ctx);
            ctx.request_repaint_after(Duration::from_millis(50));
        }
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
        let (all, missing) = self.host.goes.left_by_others();
        for (track, file) in all {
            self.host.shell().session().found_finished(track, &file);
        }
        if missing > 0 {
            // The tab may still be there: nobody can say from here.
            let (n, are, them, they) = match missing {
                1 => ("1 finished drive".to_owned(), "is", "it was", "it is"),
                n => (
                    format!("{n} finished drives"),
                    "are",
                    "they were",
                    "they are",
                ),
            };
            let text = format!(
                "{n} {are} not stored. If the tab in which {them} driven is still open, go back to it. If not, {they} lost: there was no room to leave more."
            );
            self.warn(text, None);
        }
    }
}
