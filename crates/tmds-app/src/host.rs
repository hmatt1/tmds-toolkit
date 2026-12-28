//! The app's side of the session (`tmds-session`): real time, files, threads, and commands from outside.
//!
//! [`Host::turn`] runs in `App::logic`, before every pass of the UI and, while the window is hidden, without one.
//! [`Host::after_ui`] runs at the end of a pass.

use eframe::egui;
use tmds_session::own_blocks::MadeBlock;
use tmds_session::{Picture, Shell, Studio};
use web_time::{Duration, Instant};

use crate::keys::Hands;

#[cfg(not(target_arch = "wasm32"))]
pub mod crew;
#[cfg(not(target_arch = "wasm32"))]
pub mod door;
#[cfg(target_arch = "wasm32")]
mod goes;
#[cfg(target_arch = "wasm32")]
mod goes_tracks;
#[cfg(target_arch = "wasm32")]
mod leave;
mod pace;
pub mod pads;
#[cfg(target_arch = "wasm32")]
pub mod team;
#[cfg(not(target_arch = "wasm32"))]
pub mod videos;

/// Time for the session's work in one turn between two frames.
const JOBS_BUDGET: Duration = Duration::from_millis(4);
/// The same with the tries of trainings, where there are no threads for them and nothing plays or is driven: somebody waits for them then, and little moves.
const TRIES_BUDGET: Duration = Duration::from_millis(12);
/// So much before a step is due the next picture may already come: rather one too many than one too late.
const EARLY: Duration = Duration::from_millis(1);
/// How often a gamepad is looked at while the race waits. While it runs, that is once a frame.
const PAD: Duration = Duration::from_millis(100);

/// Another number in every window.
pub fn chance() -> u64 {
    #[cfg(target_arch = "wasm32")]
    let any = web_sys::js_sys::Math::random().to_bits();
    #[cfg(not(target_arch = "wasm32"))]
    let any = {
        // The standard library has its own for its tables.
        use std::hash::{BuildHasher as _, RandomState};
        RandomState::new().hash_one(crate::library::store::now())
    };
    any
}

/// The day in UTC, as days since 1970-01-01, if the clock can be right.
pub fn today() -> Option<u32> {
    let since = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH);
    u32::try_from(since.ok()?.as_secs() / 86_400).ok()
}

/// Who does the work of the jobs.
enum Runner {
    /// This thread, between frames: in a browser, in tests, and where the system gives no other thread.
    Here,
    #[cfg(not(target_arch = "wasm32"))]
    Thread(worker::Worker),
}

pub struct Host {
    shell: Shell,
    runner: Runner,
    /// They drive the tries of crowds. `None`: this thread does, or there have been none.
    #[cfg(not(target_arch = "wasm32"))]
    crew: Option<crew::Crew>,
    /// The same in a browser. Without them this thread does it.
    #[cfg(target_arch = "wasm32")]
    team: team::Team,
    /// The last turn's time.
    last: Option<Instant>,
    pace: pace::Pace,
    /// Of whoever drives.
    hands: Hands,
    pub pads: pads::Pads,
    /// The person has been told which drives go with the game that is closed next.
    pub drives_may_go: bool,
    /// What the question before the window closes has named: drives, and whether a video. And what the person has said may go.
    #[cfg(not(target_arch = "wasm32"))]
    pub asked_about: (Vec<String>, bool),
    #[cfg(not(target_arch = "wasm32"))]
    pub window_may_close: Option<(Vec<String>, bool)>,
    /// The versions of the tracks that were there when all was done to store them, and the window was to close after that.
    #[cfg(not(target_arch = "wasm32"))]
    pub tracks_tried: Option<std::collections::BTreeMap<u32, u64>>,
    /// The same for those of which the person has said that they may go as they are.
    #[cfg(not(target_arch = "wasm32"))]
    pub tracks_may_go: Option<std::collections::BTreeMap<u32, u64>>,
    /// Something is being written into the library, and would be lost with the page.
    pub keeping: bool,
    /// The names of drives that are only open, and on no track, so that the session does not know of them.
    pub only_open: Vec<String>,
    /// The tracks that are built here and not stored, in words. They come back when the game is only closed.
    pub open_tracks: Vec<String>,
    /// The blocks of a game that is closed, in words, as long as they are not stored.
    pub open_blocks: Vec<String>,
    /// What the storage has of each track, for a tab that goes.
    #[cfg(target_arch = "wasm32")]
    goes_tracks: goes_tracks::Goes,
    /// How ghosts look could not be stored yet, and would be lost with the window.
    pub looks_wait: bool,
    /// A film is being made, or waits to be downloaded, and would be lost with the window.
    pub films: bool,
    /// Whether something would be gone with the window, as of the last turn.
    would_lose: bool,
    /// Asks before the page is left.
    #[cfg(target_arch = "wasm32")]
    leave: leave::Leave,
    /// Finished drives that are not written yet when the page goes.
    #[cfg(target_arch = "wasm32")]
    pub goes: goes::Goes,
    /// Programs that work beside the person.
    #[cfg(not(target_arch = "wasm32"))]
    pub door: door::Door,
}

/// A session's jobs on this thread, for as long as `more` says so. `more_tries`: the same for the tries of trainings.
fn go_on(shell: &Shell, more: impl Fn() -> bool + Copy, more_tries: impl Fn() -> bool + Copy) {
    loop {
        let slice = shell.session().next_slice();
        let Some(mut slice) = slice else { break };
        slice.go(more);
        shell.session().give_back(slice);
        if !more() {
            break;
        }
    }
    // The tries of crowds, once nothing else is to be done.
    while more_tries() {
        let next = shell.session().next_portion();
        let Some(mut portion) = next else { break };
        portion.go(more_tries);
        shell.session().give_portion(portion);
    }
}

/// A turn of the jobs of a session that has no window, as a film's: all on this thread.
pub fn work_here(shell: &Shell, more: impl Fn() -> bool + Copy) {
    shell.session().start_jobs();
    shell.answer_asks(more);
    go_on(shell, more, more);
}

impl Host {
    /// With a thread for the jobs, where there are threads.
    pub fn new(ctx: &egui::Context) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let runner = worker::Worker::new(ctx.clone(), |slice, stands_back| {
            // A check stops as soon as somebody wants to drive.
            let can_wait = slice.can_wait();
            let goes_on = || !(can_wait && stands_back());
            while goes_on() && !slice.go(goes_on) {}
        })
        .map_or(Runner::Here, Runner::Thread);
        #[cfg(target_arch = "wasm32")]
        let runner = Runner::Here;
        Self::with(runner, ctx)
    }

    /// With everything on this thread.
    #[cfg(test)]
    pub fn here(ctx: &egui::Context) -> Self {
        Self::with(Runner::Here, ctx)
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables))]
    fn with(runner: Runner, ctx: &egui::Context) -> Self {
        let shell = Shell::default();
        shell.session().set_chance(chance());
        // Tracks are small, and drives take the room that is left: so they are put aside first.
        #[cfg(target_arch = "wasm32")]
        let goes_tracks = goes_tracks::Goes::new(shell.studio());
        Self {
            #[cfg(target_arch = "wasm32")]
            goes: goes::Goes::new(shell.studio()),
            shell,
            runner,
            #[cfg(not(target_arch = "wasm32"))]
            crew: None,
            #[cfg(target_arch = "wasm32")]
            team: team::Team::default(),
            last: None,
            pace: pace::Pace::default(),
            hands: Hands::default(),
            pads: pads::Pads::default(),
            drives_may_go: false,
            #[cfg(not(target_arch = "wasm32"))]
            asked_about: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            window_may_close: None,
            #[cfg(not(target_arch = "wasm32"))]
            tracks_tried: None,
            #[cfg(not(target_arch = "wasm32"))]
            tracks_may_go: None,
            keeping: false,
            only_open: Vec::new(),
            open_tracks: Vec::new(),
            open_blocks: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            goes_tracks,
            looks_wait: false,
            films: false,
            would_lose: false,
            #[cfg(target_arch = "wasm32")]
            leave: leave::Leave::default(),
            #[cfg(not(target_arch = "wasm32"))]
            door: door::Door::new(ctx.clone()),
        }
    }

    pub fn studio(&self) -> Studio {
        self.shell.studio()
    }

    /// The game is closed, or about to be replaced, be it by the same file. **To be called wherever the views of a game are dropped**: else
    /// the old race goes on, the whole game stays in memory, and the next one starts with the settings of the last.
    pub fn close_game(&self) {
        self.shell.close_game();
    }

    /// A game is open: the drives that were kept in it before are back.
    pub fn bring_drives_back(&self) {
        self.shell.session().bring_drives_back();
    }

    /// Whether the page can be loaded anew without taking anything from anybody: nobody drives, edits or builds, and all there is is kept.
    pub fn is_at_ease(&self) -> bool {
        let session = self.shell.session();
        let s = session.state();
        // One that is changed, or one of which something is nowhere else yet.
        let open = s.building.blocks.open().and_then(|n| s.doc.own_block(n));
        let has_blocks =
            open.is_some_and(|b| !b.is_level()) || s.blocks_only_here().next().is_some();
        let is_building = s.building.open().is_some() || has_blocks;
        !self.would_lose && !s.drive.is_on() && s.stage.timeline.is_none() && !is_building
    }

    /// The changed blocks that are not stored as they are now. `is_coming`: but for these, by their number and state.
    pub fn changed_blocks(&self, is_coming: &dyn Fn(u32, &MadeBlock) -> bool) -> Vec<String> {
        let s = self.shell.session();
        let blocks = s.state().blocks_only_here();
        let changed = blocks.filter(|(n, b)| !is_coming(*n, b));
        changed
            .map(|(n, b)| {
                let name = s.state().block_name(n).unwrap_or(&b.name);
                format!("the block \"{name}\"")
            })
            .collect()
    }

    /// What is gone with this window: the names of drives, and how ghosts look.
    pub fn unsaved(&self) -> Vec<String> {
        let mut all = self.shell.session().unsaved();
        all.extend(self.only_open.iter().cloned());
        all.extend(self.open_tracks.iter().cloned());
        all.extend(self.changed_blocks(&|_, _| false));
        all.extend(self.open_blocks.iter().cloned());
        all.extend(self.looks_wait.then(|| "how your ghosts look".to_owned()));
        all
    }

    /// See [`goes_tracks::Goes`].
    #[cfg(target_arch = "wasm32")]
    pub fn left_by_others(&mut self) -> Vec<crate::library::left_tracks::LeftTrack> {
        self.goes_tracks.left_by_others()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn nothing_is_left(&mut self) {
        self.goes_tracks.nothing_is_left();
    }

    /// The same for changed blocks.
    #[cfg(target_arch = "wasm32")]
    pub fn blocks_left_by_others(&mut self) -> Vec<tmds_session::own_blocks::LeftBlock> {
        self.goes_tracks.blocks_left_by_others()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn no_block_is_left(&mut self) {
        self.goes_tracks.no_block_is_left();
    }

    #[cfg(target_arch = "wasm32")]
    pub fn tell_blocks_aside(&mut self, all: Vec<tmds_session::own_blocks::LeftBlock>) {
        self.goes_tracks.tell_blocks_aside(all);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn forget_left_tracks(&mut self) {
        self.goes_tracks.forget();
    }

    /// What the library has of each track ([`goes_tracks`]), and whether anything may be kept. On a desktop the window waits instead.
    pub fn tell_bases(
        &mut self,
        bases: std::collections::BTreeMap<u32, Option<crate::library::index::Meant>>,
        may_keep: bool,
    ) {
        #[cfg(target_arch = "wasm32")]
        self.goes_tracks.tell(bases, may_keep);
        #[cfg(not(target_arch = "wasm32"))]
        drop((bases, may_keep));
    }

    /// Everything is forgotten.
    pub fn forget_drives(&self) {
        self.shell.session().forget_drives();
    }

    /// One turn with the time that has passed since the last one. egui's own time stands still while the window is hidden.
    pub fn turn(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let passed = self.last.replace(now).map(|t| now.duration_since(t));
        let passed = passed.map_or(0.0, |d| d.as_secs_f64());
        let seconds = self.pace.next(passed);
        self.turn_by(ctx, seconds);
    }

    /// One turn after `seconds`.
    pub fn turn_by(&mut self, ctx: &egui::Context, seconds: f64) {
        // What the last pass of the UI has told. No view may have shown the race; that does not mean that the window is hidden.
        let seen = self.shell.take_report();
        {
            let mut session = self.shell.session();
            // Keys first, then time: what is pressed now is in the picture of this frame.
            if self.hands.turn(ctx, &mut session, &mut self.pads, seen) {
                ctx.request_repaint_after(PAD);
            }
            #[cfg(all(feature = "browser-tests", target_arch = "wasm32"))]
            crate::browser_eyes::drive(&mut session);
            session.advance(seconds, seen);
            session.set_today(today());
            session.set_now(crate::library::store::now());
            self.would_lose = self.keeping
                || self.looks_wait
                || self.films
                || !self.only_open.is_empty()
                || !self.open_tracks.is_empty()
                || !self.open_blocks.is_empty()
                || session.state().blocks_only_here().next().is_some()
                || session.has_unsaved()
                || session.state().is_on_the_way();
            #[cfg(target_arch = "wasm32")]
            self.leave.asks(self.would_lose);
        }
        // The track comes first, unless nobody looks.
        let waits = seen.picture == Some(Picture::Loading);
        if !waits {
            self.work(ctx);
        }
        let session = self.shell.session();
        // A thread that works on a job asks for a turn itself when it is done.
        if session.has_work() && !waits {
            ctx.request_repaint();
        } else if session.is_running(seen) {
            self.goes_on(ctx, &session);
        }
    }

    /// The next picture of a race that runs. Phones often have 90 or 120 pictures a second, and the game has 60 steps: between two of them nothing moves, and
    /// each picture that is not painted keeps the phone cooler. Elsewhere there is one whenever the screen has one, as clocks of computers can be late.
    fn goes_on(&self, ctx: &egui::Context, session: &tmds_session::Session) {
        let rest = session
            .rests()
            .filter(|_| !crate::phone::has_mouse(ctx))
            .map(|r| r.saturating_sub(EARLY + self.last.map_or(Duration::ZERO, |t| t.elapsed())));
        match rest {
            Some(rest) if !rest.is_zero() => ctx.request_repaint_after(rest),
            _ => ctx.request_repaint(),
        }
    }

    /// Runs the jobs, or takes back what the thread has done.
    fn work(&mut self, ctx: &egui::Context) {
        let start = Instant::now();
        let more = || start.elapsed() < JOBS_BUDGET;
        self.shell.session().start_jobs();
        self.shell.answer_asks(more);
        match &mut self.runner {
            Runner::Here => {
                let is_quiet = {
                    let session = self.shell.session();
                    let s = session.state();
                    !s.stage.transport.playing && !s.drive.is_on()
                };
                let most = if is_quiet { TRIES_BUDGET } else { JOBS_BUDGET };
                #[cfg(target_arch = "wasm32")]
                let most = match self.team.turn(&mut self.shell.session(), ctx) {
                    true => Duration::ZERO,
                    false => most,
                };
                go_on(&self.shell, more, || start.elapsed() < most);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Runner::Thread(w) => {
                let mut session = self.shell.session();
                w.stand_back(session.state().drive.is_on());
                while let Some(slice) = session.next_slice() {
                    w.hand(slice);
                }
                while let Some(done) = w.done() {
                    match done {
                        Ok(slice) => session.give_back(slice),
                        Err(job) => session.job_broke(job),
                    }
                }
                if self.crew.is_some() || session.is_driving_crowds() {
                    let crew = self.crew.get_or_insert_with(|| crew::Crew::new(ctx));
                    crew.turn(&mut session);
                }
            }
        }
    }

    /// Runs what the views have sent, and asks for the next frame if there is something to see or to do. What did not work, in
    /// words.
    pub fn after_ui(&mut self, ctx: &egui::Context) -> Vec<String> {
        let sent = self.shell.apply();
        let seen = self.shell.report();
        let session = self.shell.session();
        let waits = seen.picture == Some(Picture::Loading);
        if sent || session.has_work() && !waits {
            ctx.request_repaint();
        } else if session.is_running(seen) {
            self.goes_on(ctx, &session);
        }
        drop(session);
        let problems = self.shell.take_problems();
        let session = self.shell.session();
        let told = |e: tmds_session::Error| {
            let mut text = session.state().for_people(&e.message);
            let by = e.data.iter().find(|(k, _)| *k == "by");
            let is_programs = by
                .and_then(|(_, v)| v.as_str())
                .is_some_and(|w| w != "person");
            if e.kind == tmds_session::Kind::Conflict && is_programs {
                text += " A program did that: Put back, at the top, takes it back.";
            }
            text
        };
        problems.into_iter().map(told).collect()
    }

    /// The programs' turn. It comes after [`Host::turn`]: whoever waits for something that is done by now hears of it in this turn, and not in the next one, which
    /// can be long in coming while the window is hidden. Whether a program has opened another track.
    ///
    /// # Errors
    /// See [`door::Door::serve`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn serve(&mut self, ctx: &egui::Context, around: door::Around<'_>) -> Result<bool, String> {
        let hidden = crate::widgets::window_is_hidden(ctx);
        let has_opened = self.door.serve(&self.shell, around, hidden);
        let session = self.shell.session();
        if session.has_work() || session.is_running(self.shell.report()) {
            // What they have begun.
            ctx.request_repaint();
        }
        has_opened
    }

    /// See [`door::Door::stop`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn stop_programs(&mut self) {
        self.door.stop(&self.shell);
    }

    /// A program without a pipe.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn caller(&self) -> door::Remote {
        self.door.entrance().caller()
    }

    pub fn shell(&self) -> &Shell {
        &self.shell
    }
}

/// A thread that works on what it is handed, in that order.
#[cfg(not(target_arch = "wasm32"))]
mod worker {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

    use eframe::egui;
    use tmds_session::{JobId, Slice};

    pub struct Worker {
        to: Sender<Slice>,
        from: Receiver<Result<Slice, JobId>>,
        /// What the thread has been handed and has not given back.
        out: Vec<JobId>,
        /// Somebody drives, or wants to: what can wait is given back at once.
        stands_back: Arc<AtomicBool>,
    }

    /// Asks for a turn when the thread ends, whatever the reason.
    struct Last(egui::Context);

    impl Drop for Last {
        fn drop(&mut self) {
            self.0.request_repaint();
        }
    }

    impl Worker {
        /// `None` if the system gives no thread.
        pub fn new(ctx: egui::Context, work: fn(&mut Slice, &dyn Fn() -> bool)) -> Option<Self> {
            let stands_back = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stands_back);
            let (to, slices) = channel::<Slice>();
            let (done, from) = channel();
            // It ends when the app drops its end of the channel.
            let run = move || {
                let last = Last(ctx);
                // Dropped before `last`, so that whoever is woken by that finds the channel closed.
                let done = done;
                for mut slice in slices {
                    let job = slice.job;
                    // A panic is a mistake of ours in one job. It ends that job, and neither the thread nor the others.
                    let flag = Arc::clone(&flag);
                    let r = catch_unwind(AssertUnwindSafe(move || {
                        work(&mut slice, &|| flag.load(Ordering::Relaxed));
                        slice
                    }));
                    if done.send(r.map_err(|_| job)).is_err() {
                        break;
                    }
                    last.0.request_repaint();
                }
            };
            let thread = std::thread::Builder::new().name("jobs".into()).spawn(run);
            thread.ok()?;
            Some(Self {
                to,
                from,
                out: Vec::new(),
                stands_back,
            })
        }

        pub fn stand_back(&self, yes: bool) {
            self.stands_back.store(yes, Ordering::Relaxed);
        }

        pub fn hand(&mut self, slice: Slice) {
            self.out.push(slice.job);
            // If the thread is gone, `done` says so of this one, too.
            let _ = self.to.send(slice);
        }

        /// What has come back, or the job that nothing will come of any more.
        pub fn done(&mut self) -> Option<Result<Slice, JobId>> {
            match self.from.try_recv() {
                Ok(r) => {
                    let job = r.as_ref().map_or_else(|job| *job, |slice| slice.job);
                    self.out.retain(|j| *j != job);
                    Some(r)
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => self.out.pop().map(Err),
            }
        }

        /// One whose thread is gone.
        #[cfg(test)]
        pub fn without_thread() -> Self {
            Self {
                to: channel().0,
                from: channel().1,
                out: Vec::new(),
                stands_back: Arc::default(),
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;

    use tmds_session::made_up::{Drive, file, finish_of, race};
    use tmds_session::{Caller, Recording};

    use super::worker::Worker;
    use super::*;

    /// How the ghosts of a race come out that are read by this worker: gold, silver, bronze.
    fn read_with(worker: Worker) -> Vec<Result<(), String>> {
        let ctx = egui::Context::default();
        let mut host = Host::with(Runner::Thread(worker), &ctx);
        {
            let mut s = host.shell.session();
            s.open_race(Some(tmds_session::made_up::unread_race()));
            s.start_jobs();
            while let Some(ask) = s.next_ask() {
                let bytes = file(Drive::Circle, finish_of(ask.ghost.medal));
                s.answer(ask, Ok(bytes));
            }
        }
        let patience = crate::test_ui::Patience::new();
        loop {
            host.turn_by(&ctx, 0.0);
            if !host.shell.session().is_busy() {
                break;
            }
            patience.check("the end of the jobs");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let studio = host.studio();
        let s = studio.read();
        let ghosts = &s.race.as_ref().expect("a race").ghosts;
        let how = ghosts.iter().map(|e| match &e.recording {
            Recording::Ready(_) => Ok(()),
            Recording::Failed(why) => Err(why.clone()),
            Recording::Waiting | Recording::Reading(_) => panic!("{} never ends", e.key),
        });
        how.collect()
    }

    /// A panic in one job ends that job, and the thread goes on with the next one.
    #[test]
    fn a_panic_ends_one_job() {
        static FIRST: AtomicBool = AtomicBool::new(true);
        let ctx = egui::Context::default();
        let worker = Worker::new(ctx, |slice, _| {
            assert!(!FIRST.swap(false, Ordering::Relaxed), "made up");
            while !slice.go(|| true) {}
        });
        let how = read_with(worker.expect("a thread"));
        let why = how[0].as_ref().expect_err("gold's job broke");
        assert!(why.contains("mistake"), "{why}");
        assert_eq!(how[1..], [Ok(()), Ok(())]);
    }

    /// Trying the buttons of a kept drive waits while somebody drives, on a thread as well, and goes on afterwards.
    #[test]
    fn checks_stand_back() {
        let ctx = egui::Context::default();
        let mut host = Host::new(&ctx);
        let who = Caller::Connection(1);
        let call = |host: &Host, name: &str, params| {
            let answer = host.shell.session().call(who, name, params);
            answer.unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        host.shell.session().open_race(Some(race()));
        call(&host, "drive.start", serde_json::json!({}));
        call(&host, "drive.step", serde_json::json!({ "steps": 400 }));
        call(&host, "drive.stop", serde_json::json!({ "keep": true }));
        call(&host, "drive.start", serde_json::json!({}));
        for _ in 0..50 {
            host.turn_by(&ctx, 0.0);
            std::thread::sleep(Duration::from_millis(1));
            assert!(host.studio().read().checks.get(&1) != Some(&tmds_session::Check::Same));
        }
        call(&host, "drive.stop", serde_json::json!({}));
        let patience = crate::test_ui::Patience::new();
        while host.studio().read().checks.get(&1) != Some(&tmds_session::Check::Same) {
            host.turn_by(&ctx, 0.0);
            patience.check("the check");
        }
    }

    #[test]
    fn without_its_thread_no_job_waits_for_ever() {
        let how = read_with(Worker::without_thread());
        assert!(how.len() == 3 && how.iter().all(Result::is_err), "{how:?}");
    }

    /// Whether the window is hidden is the window's to say, not whether a view with a race is open.
    #[test]
    fn another_view_is_not_a_hidden_window() {
        let ctx = egui::Context::default();
        let hidden = |minimized, occluded| {
            let mut input = egui::RawInput::default();
            let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            (info.minimized, info.occluded) = (minimized, occluded);
            let mut hidden = None;
            let _ = ctx.run_logic(&input, |ctx| {
                hidden = Some(crate::widgets::window_is_hidden(ctx));
            });
            hidden.expect("runs")
        };
        assert!(!hidden(None, None), "a system that does not say");
        assert!(!hidden(Some(false), Some(false)));
        assert!(hidden(Some(true), None));
        assert!(hidden(Some(false), Some(true)));
    }

    /// A call that starts a job is answered when that is done, in that very turn, and holds up nobody else.
    #[test]
    fn a_job_is_waited_for() {
        let ctx = egui::Context::default();
        let mut host = Host::here(&ctx);
        host.shell.session().open_race(Some(race()));
        let (to, answers) = channel();
        let entrance = host.door.entrance();
        std::thread::scope(|threads| {
            let ask = |name: &'static str, params: serde_json::Value| {
                let (mut remote, to) = (entrance.caller(), to.clone());
                threads.spawn(move || to.send((name, remote.ask(name, params))).expect("sends"));
            };
            let bytes = tmds_session::to_base64(&file(Drive::Straight, 200));
            let import = serde_json::json!({ "from": { "bytes": bytes } });
            ask("ghosts.import", import);
            let patience = crate::test_ui::Patience::new();
            // Taken, and not worked on yet.
            while !host.shell.session().is_busy() {
                host.serve(&ctx, door::Around::default())
                    .expect("no mistake of ours");
                patience.check("the import");
            }
            ask("ghosts.list", serde_json::json!({}));
            // The other one is answered while the job still waits.
            let first = loop {
                host.serve(&ctx, door::Around::default())
                    .expect("no mistake of ours");
                if let Ok(a) = answers.try_recv() {
                    break a;
                }
                patience.check("the list");
            };
            assert!(first.0 == "ghosts.list" && first.1.is_ok(), "{first:?}");
            while host.shell.session().is_busy() {
                host.turn_by(&ctx, 0.0);
                patience.check("the end of the job");
            }
            // One look is enough: it is done.
            host.serve(&ctx, door::Around::default())
                .expect("no mistake of ours");
            let wait = std::time::Duration::from_secs(5);
            let (_, second) = answers.recv_timeout(wait).expect("in the same turn");
            let answer = second.expect("it is a ghost");
            assert_eq!(
                (&answer["state"], &answer["ghost"]),
                (&"done".into(), &"g1".into())
            );
        });
    }
}
