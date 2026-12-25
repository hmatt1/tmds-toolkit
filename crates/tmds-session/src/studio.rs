//! The two ends of a session: [`Studio`] for the views, [`Shell`] for the app around them.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;

use crate::cameras::Cameras;
use crate::commands::Command;
use crate::error::Error;
use crate::history::{By, Caller};
use crate::race::Race;
use crate::session::{Session, State};

/// How a view got on with the picture of the race.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Shown,
    /// The track is still being made, which comes before its ghosts.
    Loading,
    /// It cannot be shown.
    Unable,
}

/// What the views have told in one pass of the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// `None`: no view has shown the race.
    pub picture: Option<Picture>,
    /// The timeline is held.
    pub held: bool,
    /// All there is for somebody to drive: the car, its paint, and nobody reading what the keys are.
    pub ready_to_drive: bool,
    /// The physics lab cannot be shown, however open it is: on a phone.
    pub no_room_for_the_lab: bool,
}

/// Makes what a car drives on, with one of the three balloons.
pub type Grounds = Box<dyn Fn(u8) -> Result<Build, String>>;

/// Makes the world of what [`Grounds`] has read. That is a job, on a thread where there are any.
pub type Build = Box<dyn FnOnce() -> Result<tmds_sim::World, String> + Send>;

/// Reads a medal's file.
pub type Reader = Box<dyn Fn(&tmds_core::ghosts::MedalGhost) -> Result<Vec<u8>, String>>;

/// What a view asks the app to do with a ghost of the project, by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Keep it on this device.
    Keep(u32),
    /// Do not, or not any more. It stays on its track.
    DontKeep(u32),
    /// Bring all ghosts of the open track that the host has in its storage.
    Older,
    /// A track that is built here goes into the recycle bin, or is gone if it is stored nowhere.
    BinTrack(u32),
    /// Give a track that is built here to somebody else, as a file.
    ShareTrack(u32),
    /// Put a track that is built here into copies of the person's own save and game.
    TrackIntoGame(u32),
    /// Watch the drive that was finished last. The host has it, whether it is written or not.
    Watch,
    /// The person has driven this ghost, or has not.
    Mine(u32, bool),
    /// The person saves this ghost as a file: somebody cares for it.
    Touched(u32),
    /// All ghosts of the open track are the person's of which nobody has said anything ([`State::unknown_here`]), or they want to say it one by one.
    AllMine(bool),
}

#[derive(Default)]
struct Inner {
    session: RefCell<Session>,
    sent: RefCell<Vec<(By, Command)>>,
    /// Drags of the person so far. The last one's number is its own.
    drags: Cell<u64>,
    problems: RefCell<Vec<Error>>,
    wishes: RefCell<Vec<Wish>>,
    report: Cell<Report>,
    reader: RefCell<Option<Reader>>,
    grounds: RefCell<Option<Grounds>>,
}

impl Inner {
    /// Runs what was sent. Whether there was anything, so that another frame is needed.
    fn apply(&self) -> bool {
        let sent = std::mem::take(&mut *self.sent.borrow_mut());
        if sent.is_empty() {
            return false;
        }
        let Ok(mut s) = self.session.try_borrow_mut() else {
            // A bug, but not worth a crash for a visitor: they run the next time, which must come.
            debug_assert!(false, "commands are applied while somebody reads the state");
            self.sent.borrow_mut().splice(0..0, sent);
            return true;
        };
        for (by, c) in sent {
            if let Err(e) = s.run(by, c) {
                self.problems.borrow_mut().push(e);
            }
        }
        true
    }

    fn send(&self, by: impl Into<By>, command: Command) {
        self.sent.borrow_mut().push((by.into(), command));
    }
}

/// What a view has: it can read the state and send commands. Everything else here only tells the clock what can be seen.
#[derive(Clone)]
pub struct Studio(Rc<Inner>);

impl Studio {
    pub fn read(&self) -> Ref<'_, State> {
        Ref::map(self.0.session.borrow(), Session::state)
    }

    /// The race as it is now, for a film ([`Session::for_film`]).
    ///
    /// # Errors
    /// There is nothing to film.
    pub fn for_film(&self, countdown: bool) -> Result<Shell, Error> {
        let film = self.0.session.borrow().for_film(countdown)?;
        Ok(Shell::around(film))
    }

    /// Runs a command for the person at the app, before the picture is drawn or at the end of this pass of the UI.
    pub fn send(&self, command: impl Into<Command>) {
        self.0.send(Caller::Person, command.into());
    }

    /// The person has pressed something that can be dragged: what [`Studio::send_drag`] sends from now on belongs together.
    pub fn begin_drag(&self) {
        self.0.drags.set(self.0.drags.get() + 1);
    }

    /// The same as [`Studio::send`] for what a drag sends in every frame. All of it is one undo step.
    pub fn send_drag(&self, command: impl Into<Command>) {
        let by = By {
            who: Caller::Person,
            drag: Some(self.0.drags.get()),
        };
        self.0.send(by, command.into());
    }

    /// For tests: a command by its name, at once.
    ///
    /// # Panics
    /// If it does not work.
    #[cfg(any(test, feature = "made-up"))]
    pub fn call_for_tests(&self, name: &str, params: serde_json::Value) {
        let r = self
            .0
            .session
            .borrow_mut()
            .call(Caller::Person, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"));
    }

    /// For the options the app was started with: Ctrl+Z does not take them back.
    pub fn send_at_start(&self, command: impl Into<Command>) {
        self.0.send(Caller::Start, command.into());
    }

    /// Runs what was sent now. **Only the picture may do this**, between its gestures and its drawing, so that a drag is seen in the
    /// same frame; Clippy keeps everything else from it. Whether anything was sent, so that another frame is needed.
    pub fn apply_before_the_picture(&self) -> bool {
        self.0.apply()
    }

    /// The race was shown in this pass, or could not be.
    pub fn tell_picture(&self, p: Picture) {
        let mut r = self.0.report.get();
        r.picture = Some(p);
        self.0.report.set(r);
    }

    /// The timeline is held in this pass: the clock waits.
    pub fn tell_held(&self) {
        let mut r = self.0.report.get();
        r.held = true;
        self.0.report.set(r);
    }

    /// Everything is there for somebody to drive.
    pub fn tell_ready_to_drive(&self) {
        let mut r = self.0.report.get();
        r.ready_to_drive = true;
        self.0.report.set(r);
    }

    /// The window is too small for the physics lab.
    pub fn tell_no_room_for_the_lab(&self) {
        let mut r = self.0.report.get();
        r.no_room_for_the_lab = true;
        self.0.report.set(r);
    }

    /// For the app, which has the storage.
    pub fn wish(&self, w: Wish) {
        self.0.wishes.borrow_mut().push(w);
    }

    /// The person has this kept drive as a file now.
    pub fn tell_saved(&self, number: u32) {
        self.0.session.borrow_mut().mark_saved(number);
    }

    /// Takes a block out of its file into the block editor: [`Session::bring_block`].
    ///
    /// # Errors
    /// What of it can't be changed here.
    pub fn bring_block(
        &self,
        file: tmds_core::blocks::BlockFile,
        item: Option<crate::own_blocks::Item>,
    ) -> Result<u32, Error> {
        self.0.session.borrow_mut().bring_block(file, item)
    }

    /// See [`Session::settle_block`].
    pub fn settle_block(&self, number: u32) {
        self.0.session.borrow_mut().settle_block(number);
    }

    /// The blocks that the host has not stored as they are now. None, if somebody is at the session just now.
    pub fn blocks_to_put_aside(&self) -> Vec<crate::own_blocks::LeftBlock> {
        let s = self.0.session.try_borrow();
        s.map_or_else(|_| Vec::new(), |s| s.blocks_to_put_aside())
    }

    /// The person has this run as a file now, as it was when that began.
    pub fn tell_run_saved(&self, number: u32, run: &std::sync::Arc<crate::Run>) {
        self.0.session.borrow_mut().mark_run_saved(number, run);
    }

    /// The files of the tracks that the host has not stored as they are now. None, if somebody is at the session just now.
    pub fn tracks_not_stored(&self) -> Vec<(u32, Vec<u8>)> {
        let Ok(s) = self.0.session.try_borrow() else {
            return Vec::new();
        };
        let all = s.tracks_not_stored().into_iter();
        all.filter_map(|n| Some((n, s.track_to_put_aside(n)?)))
            .collect()
    }

    /// See [`Session::track_of_last_step`].
    pub fn track_of_last_step(&self) -> Option<u32> {
        self.0.session.borrow().track_of_last_step()
    }

    /// See [`Session::block_of_last_step`].
    pub fn block_of_last_step(&self) -> Option<u32> {
        self.0.session.borrow().block_of_last_step()
    }

    /// See [`Session::take_also_undone`].
    pub fn take_also_undone(&self) -> Option<crate::Also> {
        self.0.session.borrow_mut().take_also_undone()
    }

    /// Somebody listens to these ghosts: see [`Session::want_sounds`].
    pub fn want_sounds(&self, keys: &[crate::names::GhostKey]) {
        self.0.session.borrow_mut().want_sounds(keys);
    }

    /// The ghost that the followed one is compared with. It stays on its track.
    pub fn tell_compared(&self, key: Option<crate::GhostKey>) {
        if self.read().compared != key {
            self.0.session.borrow_mut().state_mut().compared = key;
        }
    }

    /// See [`Session::race_against`].
    pub fn race_against(&self, choice: Option<crate::Against>) {
        self.0.session.borrow_mut().race_against(choice);
    }

    /// See [`Session::set_against`].
    pub fn set_against(&self, choice: crate::Against) {
        self.0.session.borrow_mut().set_against(choice);
    }

    /// Whether the person wants finished drives to be stored by themselves.
    pub fn want_finished_stored(&self, yes: bool) {
        self.0.session.borrow_mut().want_finished_stored(yes);
    }

    /// See [`Session::want_short_countdown`].
    pub fn want_short_countdown(&self, yes: bool) {
        self.0.session.borrow_mut().want_short_countdown(yes);
    }

    /// The window goes, or nobody can see it any more: a finished drive at the wheel is handed over, and here are all that are not written yet, the oldest
    /// first. `None`: something is at work just now.
    pub fn before_it_goes(&self) -> Option<Vec<crate::LastDrive>> {
        let mut s = self.0.session.try_borrow_mut().ok()?;
        s.hand_over();
        // With the box unticked nothing is written anywhere. The switch is only about drives that are still to come.
        let may = s.may_leave_notes();
        let all = s.finished_not_written().filter(|_| may);
        Some(all.cloned().collect())
    }

    /// The person does not want the undone drives back.
    pub fn let_undone_go(&self) {
        self.0.session.borrow_mut().let_undone_go();
    }

    /// The open track can be driven on. `balloon`: the ones it is shown with. To be called again when that changes.
    pub fn bring_grounds(&self, balloon: u8, grounds: Option<Grounds>) {
        if let Some(race) = self.0.session.borrow_mut().race_to_change() {
            race.balloon = balloon.min(2);
        }
        if grounds.is_some() {
            *self.0.grounds.borrow_mut() = grounds;
        }
    }

    /// What `config/cameras` says about the car of the open race.
    pub fn bring_cameras(&self, cameras: Cameras) {
        if let Some(race) = self.0.session.borrow_mut().race_to_change() {
            race.cameras = cameras;
        }
    }

    /// The blocks of the open game: from now on something can be built.
    pub fn bring_blocks(&self, kit: Option<std::sync::Arc<crate::build::BlockKit>>) {
        self.0.session.borrow_mut().set_blocks(kit);
    }

    /// The track that is looked at now, whether or not anybody can drive on it: to build on a copy of it.
    pub fn bring_shown(&self, track: Option<std::sync::Arc<tmds_core::tracks::Track>>) {
        self.0.session.borrow_mut().set_shown(track);
    }

    /// Another track is open. Until tracks are opened by a command, the view that opens them says so here, and nobody else.
    pub fn bring_race(&self, race: Option<Race>, reader: Option<Reader>) {
        *self.0.reader.borrow_mut() = reader;
        *self.0.grounds.borrow_mut() = None;
        self.0.session.borrow_mut().open_race(race);
        // The track comes first.
        self.tell_picture(Picture::Loading);
    }
}

/// What the app's shell has.
pub struct Shell(Rc<Inner>);

impl Default for Shell {
    fn default() -> Self {
        Self(Rc::new(Inner::default()))
    }
}

impl Shell {
    /// Around a session that is there already, such as a film's ([`Session::for_film`]).
    pub fn around(session: Session) -> Self {
        Self(Rc::new(Inner {
            session: RefCell::new(session),
            ..Inner::default()
        }))
    }

    /// The end for the views.
    pub fn studio(&self) -> Studio {
        Studio(Rc::clone(&self.0))
    }

    pub fn session(&self) -> RefMut<'_, Session> {
        self.0.session.borrow_mut()
    }

    /// Runs what the views have sent. Whether there was anything, so that another frame is needed.
    pub fn apply(&self) -> bool {
        self.0.apply()
    }

    /// The game is closed or replaced: see [`Session::close_game`]. With it goes whoever reads its files, and what was still to be done
    /// for its views.
    pub fn close_game(&self) {
        *self.0.reader.borrow_mut() = None;
        *self.0.grounds.borrow_mut() = None;
        self.0.sent.borrow_mut().clear();
        self.0.report.take();
        self.session().close_game();
    }

    /// What the last pass of the UI has told, once.
    pub fn take_report(&self) -> Report {
        self.0.report.take()
    }

    /// The same without taking it.
    pub fn report(&self) -> Report {
        self.0.report.get()
    }

    /// What the views have asked for since the last call.
    pub fn take_wishes(&self) -> Vec<Wish> {
        std::mem::take(&mut *self.0.wishes.borrow_mut())
    }

    /// Commands of the person that did not work.
    pub fn take_problems(&self) -> Vec<Error> {
        let mut all = std::mem::take(&mut *self.0.problems.borrow_mut());
        all.append(&mut self.session().take_troubles());
        all
    }

    /// What is driven on where the open track lies, at once and for whoever only looks: the session gets it by [`Shell::answer_asks`].
    ///
    /// # Errors
    /// No track that can be driven on is open, or its files cannot be read.
    pub fn world(&self, balloon: u8) -> Result<tmds_sim::World, String> {
        match &*self.0.grounds.borrow() {
            Some(make) => make(balloon)?(),
            None => Err("this track cannot be driven here".into()),
        }
    }

    /// Reads the files the jobs have asked for, for as long as `more` says yes, at least one.
    pub fn answer_asks(&self, mut more: impl FnMut() -> bool) {
        // Somebody waits for this one.
        loop {
            let ask = self.session().next_ground();
            let Some(balloon) = ask else { break };
            let ground = match &*self.0.grounds.borrow() {
                Some(make) => make(balloon),
                None => Err("this track cannot be driven here".into()),
            };
            match ground {
                Ok(build) => self.session().build_ground(balloon, build),
                Err(e) => self.session().answer_ground(balloon, Err(e)),
            }
        }
        let reader = self.0.reader.borrow();
        loop {
            // In a line of its own: the reader must not run while the session is borrowed.
            let ask = self.session().next_ask();
            let Some(ask) = ask else { return };
            let file = match &*reader {
                Some(read) => read(&ask.ghost),
                None => Err("no ROM is open".into()),
            };
            self.session().answer(ask, file);
            if !more() {
                return;
            }
        }
    }
}
