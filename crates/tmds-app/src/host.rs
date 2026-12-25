//! The app's side of the session (`tmds-session`): real time, files, threads, and commands from outside.
//!
//! [`Host::turn`] runs in `App::logic`, before every pass of the UI and, while the window is hidden, without one.
//! [`Host::after_ui`] runs at the end of a pass.

use eframe::egui;
use tmds_session::{Picture, Shell, Studio};
use web_time::{Duration, Instant};

use crate::keys::Hands;

#[cfg(target_arch = "wasm32")]
mod goes;
#[cfg(target_arch = "wasm32")]
mod goes_tracks;
#[cfg(target_arch = "wasm32")]
mod leave;
mod pace;
pub mod pads;

/// Time for the session's work in one turn between two frames.
const JOBS_BUDGET: Duration = Duration::from_millis(4);
/// How often a gamepad is looked at while the race waits. While it runs, that is once a frame.
const PAD: Duration = Duration::from_millis(100);

/// Another number in every window.
fn chance() -> u64 {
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
fn today() -> Option<u32> {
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
    #[cfg(not(target_arch = "wasm32"))]
    door: door::Door,
}

/// A session's jobs on this thread, for as long as `more` says so.
fn go_on(shell: &Shell, more: impl Fn() -> bool + Copy) {
    loop {
        let slice = shell.session().next_slice();
        let Some(mut slice) = slice else { break };
        slice.go(more);
        shell.session().give_back(slice);
        if !more() {
            break;
        }
    }
}

/// A turn of the jobs of a session that has no window, as a film's: all on this thread.
pub fn work_here(shell: &Shell, more: impl Fn() -> bool + Copy) {
    shell.session().start_jobs();
    shell.answer_asks(more);
    go_on(shell, more);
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
            #[cfg(target_arch = "wasm32")]
            goes_tracks,
            looks_wait: false,
            films: false,
            would_lose: false,
            #[cfg(target_arch = "wasm32")]
            leave: leave::Leave::default(),
            #[cfg(not(target_arch = "wasm32"))]
            door: door::Door::new(ctx.clone(), door::WAITING),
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
        let is_building = s.building.open().is_some();
        !self.would_lose && !s.drive.is_on() && s.stage.timeline.is_none() && !is_building
    }

    /// What is gone with this window: the names of drives, and how ghosts look.
    pub fn unsaved(&self) -> Vec<String> {
        let mut all = self.shell.session().unsaved();
        all.extend(self.only_open.iter().cloned());
        all.extend(self.open_tracks.iter().cloned());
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
                || session.has_unsaved()
                || session.state().is_on_the_way();
            #[cfg(target_arch = "wasm32")]
            self.leave.asks(self.would_lose);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.door
            .serve(&self.shell, crate::widgets::window_is_hidden(ctx));
        // The track comes first, unless nobody looks.
        let waits = seen.picture == Some(Picture::Loading);
        if !waits {
            self.work();
        }
        let session = self.shell.session();
        // A thread that works on a job asks for a turn itself when it is done.
        if session.is_running(seen) || session.has_work() && !waits {
            ctx.request_repaint();
        }
    }

    /// Runs the jobs, or takes back what the thread has done.
    fn work(&mut self) {
        let start = Instant::now();
        let more = || start.elapsed() < JOBS_BUDGET;
        self.shell.session().start_jobs();
        self.shell.answer_asks(more);
        match &mut self.runner {
            Runner::Here => go_on(&self.shell, more),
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
        if sent || session.is_running(seen) || session.has_work() && !waits {
            ctx.request_repaint();
        }
        drop(session);
        let problems = self.shell.take_problems();
        let session = self.shell.session();
        let told = |e: tmds_session::Error| session.state().for_people(&e.message);
        problems.into_iter().map(told).collect()
    }

    /// A way in for other threads.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn caller(&self) -> door::Outside {
        self.door.outside()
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

/// Commands from other threads, answered between two frames, and when their job is done, if they start one. There is no server yet: only tests use it.
#[cfg(not(target_arch = "wasm32"))]
pub mod door {
    use std::cell::RefCell;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, sync_channel};
    #[cfg(test)]
    use std::sync::mpsc::{TrySendError, channel};
    use std::time::{Duration, Instant};

    use eframe::egui;
    use tmds_session::{Caller, Error, Options, Shell, Waiting};

    /// How long calls may take of a turn: little while somebody looks. A hidden window has only about ten turns per second, and
    /// nothing else to do: there it also waits that long for the next call of a program that thinks between two.
    const SEEN: Duration = Duration::from_millis(4);
    const HIDDEN: Duration = Duration::from_millis(50);

    /// Calls that may wait, of all programs together. Whoever comes then is told `busy`: a program that does not wait for its answers
    /// must not fill the memory.
    pub const WAITING: usize = 100;

    type Json = serde_json::Value;
    pub type Answer = Result<Json, Error>;

    pub struct Call {
        who: Caller,
        name: String,
        params: Json,
        answer: Sender<Answer>,
    }

    pub struct Door {
        calls: Receiver<Call>,
        /// Calls that wait for their job. Only whoever sent them waits, and calls of others go on.
        waiting: RefCell<Vec<(Waiting, Sender<Answer>)>>,
        #[cfg_attr(not(test), expect(dead_code))]
        way_in: SyncSender<Call>,
        #[cfg_attr(not(test), expect(dead_code))]
        ctx: egui::Context,
    }

    impl Door {
        pub fn new(ctx: egui::Context, waiting: usize) -> Self {
            let (way_in, calls) = sync_channel(waiting);
            Self {
                calls,
                waiting: RefCell::default(),
                way_in,
                ctx,
            }
        }

        pub fn serve(&self, shell: &Shell, hidden: bool) {
            let start = Instant::now();
            let budget = if hidden { HIDDEN } else { SEEN };
            let mut any = false;
            self.waiting.borrow_mut().retain(|(w, asks)| {
                let answer = shell.session().answer_of(w);
                // Whoever asked may be gone.
                answer.map(|a| drop(asks.send(a))).is_none()
            });
            while let Some(left) = budget.checked_sub(start.elapsed()) {
                // Nobody waits before the first call.
                let patience = if any && hidden { left } else { Duration::ZERO };
                let c = match self.calls.recv_timeout(patience) {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
                };
                any = true;
                let options = Options::default();
                let mut session = shell.session();
                match session.call_from_outside(c.who, &c.name, c.params, &options) {
                    tmds_session::Answer::Now(answer) => drop(c.answer.send(answer)),
                    tmds_session::Answer::Later(w) => {
                        self.waiting.borrow_mut().push((w, c.answer));
                    }
                }
            }
        }

        #[cfg(test)]
        pub fn outside(&self) -> Outside {
            Outside {
                way_in: self.way_in.clone(),
                ctx: self.ctx.clone(),
            }
        }
    }

    /// What another thread has.
    #[cfg(test)]
    #[derive(Clone)]
    pub struct Outside {
        way_in: SyncSender<Call>,
        ctx: egui::Context,
    }

    #[cfg(test)]
    impl Outside {
        /// Sends a command and waits for its answer, unless too many wait already. `None` when the app is gone.
        pub fn call(&self, who: Caller, name: &str, params: Json) -> Option<Answer> {
            let (answer, wait) = channel();
            let name = name.to_owned();
            let call = Call {
                who,
                name,
                params,
                answer,
            };
            match self.way_in.try_send(call) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) => {
                    let busy = "too many calls are waiting for an answer";
                    return Some(Err(Error::new(tmds_session::Kind::Busy, busy)));
                }
                Err(TrySendError::Disconnected(_)) => return None,
            }
            // Also wakes a hidden window.
            self.ctx.request_repaint();
            wait.recv().ok()
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;

    use tmds_session::made_up::{Drive, file, finish_of, race};
    use tmds_session::{Caller, Kind, Recording};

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

    /// A call that starts a job is answered when that is done, and holds up nobody else: in the app's own turns, which answer calls before they work.
    #[test]
    fn a_job_is_waited_for() {
        let ctx = egui::Context::default();
        let mut host = Host::here(&ctx);
        host.shell.session().open_race(Some(race()));
        let (to, answers) = channel();
        std::thread::scope(|threads| {
            let ask = |who: u32, name: &'static str, params: serde_json::Value| {
                let (outside, to) = (host.caller(), to.clone());
                threads.spawn(move || {
                    let answer = outside.call(Caller::Connection(who), name, params);
                    to.send((who, answer.expect("the app is there")))
                        .expect("sends");
                });
            };
            let bytes = tmds_session::to_base64(&file(Drive::Straight, 200));
            ask(
                1,
                "ghosts.import",
                serde_json::json!({ "from": { "bytes": bytes } }),
            );
            let patience = crate::test_ui::Patience::new();
            // Taken, and not worked on yet.
            while !host.shell.session().is_busy() {
                host.door.serve(&host.shell, false);
                patience.check("the import");
            }
            ask(2, "ghosts.list", serde_json::json!({}));
            let mut all = Vec::new();
            while all.len() < 2 {
                // The other one is answered while the job still waits.
                if all.is_empty() {
                    host.door.serve(&host.shell, false);
                } else {
                    host.turn_by(&ctx, 0.0);
                }
                all.extend(answers.try_iter());
                patience.check("both answers");
            }
            let (first, second) = (&all[0], &all[1]);
            assert!(first.0 == 2 && first.1.is_ok(), "{first:?}");
            let answer = second.1.as_ref().expect("it is a ghost");
            assert_eq!(
                (second.0, &answer["state"]),
                (1, &serde_json::json!("done"))
            );
            assert_eq!(answer["ghost"], "g1");
        });
    }

    /// With more calls than may wait, the last one is told so at once; the others are answered.
    #[test]
    fn a_full_queue_says_so() {
        let ctx = egui::Context::default();
        let shell = Shell::default();
        shell.session().open_race(Some(race()));
        let door = door::Door::new(ctx, 2);
        let (to, answers) = channel();
        std::thread::scope(|threads| {
            for n in 0..3 {
                let (outside, to) = (door.outside(), to.clone());
                threads.spawn(move || {
                    let params = serde_json::json!({ "ghost": "gold" });
                    let answer = outside.call(Caller::Connection(n), "ghosts.get", params);
                    to.send(answer.expect("the app is there")).expect("sends");
                });
            }
            // Nobody serves yet, so this can only be the one that found no room.
            let refused = answers.recv().expect("an answer");
            assert_eq!(refused.map_err(|e| e.kind), Err(Kind::Busy));
            for _ in 0..2 {
                door.serve(&shell, false);
                assert!(answers.recv().expect("an answer").is_ok());
            }
        });
    }
}
