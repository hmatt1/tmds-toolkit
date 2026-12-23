//! The library: what the toolkit keeps between visits, and the pages that show it (`docs/studio/library.md`). So far that is the game.
//!
//! - [`index`] and [`rules`] are pure.
//! - [`folder`] (desktop) and [`web`] (browsers) store the list and the files.
//! - [`Library`], here, is what the app holds: it sends jobs to the store, one after the other and away from the UI, and has the last
//!   known list.
//! - [`pages`] draws the start page and the Library page.
//! - `flow.rs`, a part of `app.rs`, decides what happens with a file, and says it.

#[cfg(all(feature = "browser-tests", target_arch = "wasm32"))]
mod browser_tests;
#[cfg(not(target_arch = "wasm32"))]
pub mod folder;
pub mod index;
pub mod pages;
pub mod rules;
pub mod store;
#[cfg(target_arch = "wasm32")]
pub mod web;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use web_time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use web_time::Instant;

use index::{Index, Item, NewItem};
use store::{Answer, Found, Trouble};

/// Bytes on their way into the store. In a browser they are out of our memory at once.
#[cfg(not(target_arch = "wasm32"))]
pub type Bytes = Vec<u8>;
#[cfg(target_arch = "wasm32")]
pub type Bytes = web_sys::Blob;

#[cfg(not(target_arch = "wasm32"))]
pub fn bytes_to_keep(bytes: &[u8]) -> Bytes {
    bytes.to_vec()
}
#[cfg(target_arch = "wasm32")]
pub use web::blob as bytes_to_keep;

enum Job {
    Load,
    Read(Item),
    Keep(NewItem, Bytes),
    Forget(Item),
    Clear,
}

/// What came of a job.
pub enum Done {
    /// The list is there, or there is none to be had. `true`: it was damaged and has been made again.
    Loaded(Answer<bool>),
    /// The bytes of an item, whole, and how long that took.
    Read(Item, Answer<Vec<u8>>, Duration),
    Kept(Answer<()>),
    Forgotten(Answer<()>),
    Cleared(Answer<()>),
}

/// A job's answer, with the list as the store has it now.
struct Reply {
    done: Done,
    index: Option<Index>,
}

/// How long the app stops for a file that is still being written when it is closed.
#[cfg(not(target_arch = "wasm32"))]
const LAST_WRITE: Duration = Duration::from_secs(5);

pub struct Library {
    jobs: Option<Sender<Job>>,
    rx: Receiver<Reply>,
    /// How many jobs have no answer yet.
    open: usize,
    index: Option<Index>,
    trouble: Option<Trouble>,
    /// Whom to wake when an answer comes. Not known yet while the window is being made.
    ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl Library {
    /// The user's own.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn of_this_user() -> Self {
        match folder::place() {
            Some(place) => Self::new(Box::new(folder::Folder::new(place))),
            None => Self::new(Box::new(store::Nowhere)),
        }
    }

    /// Asks for the list at once.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(mut store: Box<dyn store::Store>) -> Self {
        let (jobs, todo) = channel();
        Self::start(jobs, move |reply, ctx| {
            std::thread::spawn(move || {
                while let Ok(job) = todo.recv() {
                    send(&reply, &ctx, work(store.as_mut(), job));
                }
            });
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn of_this_user() -> Self {
        let (jobs, todo) = channel();
        Self::start(jobs, move |reply, ctx| {
            web::work_on(todo, move |done| send(&reply, &ctx, done));
        })
    }

    fn start(
        jobs: Sender<Job>,
        begin: impl FnOnce(Sender<Reply>, Arc<Mutex<Option<egui::Context>>>),
    ) -> Self {
        let (tx, rx) = channel();
        let ctx = Arc::new(Mutex::new(None));
        begin(tx, Arc::clone(&ctx));
        let mut library = Self {
            jobs: Some(jobs),
            rx,
            open: 0,
            index: None,
            trouble: None,
            ctx,
        };
        library.ask(Job::Load);
        library
    }

    pub fn attach(&self, ctx: &egui::Context) {
        if let Ok(mut c) = self.ctx.lock() {
            *c = Some(ctx.clone());
        }
    }

    fn ask(&mut self, job: Job) {
        if self.jobs.as_ref().is_some_and(|j| j.send(job).is_ok()) {
            self.open += 1;
            #[cfg(target_arch = "wasm32")]
            web::wake();
        }
    }

    /// Reads the list again: another window may have changed it.
    pub fn load(&mut self) {
        self.ask(Job::Load);
    }

    pub fn read(&mut self, item: &Item) {
        self.ask(Job::Read(item.clone()));
    }

    pub fn keep(&mut self, new: NewItem, bytes: Bytes) {
        self.ask(Job::Keep(new, bytes));
    }

    pub fn forget(&mut self, item: &Item) {
        self.ask(Job::Forget(item.clone()));
    }

    pub fn clear(&mut self) {
        self.ask(Job::Clear);
    }

    /// Whether answers are still to come.
    pub fn is_busy(&self) -> bool {
        self.open > 0
    }

    /// The list as it was last seen. `None`: it has not been read, or cannot be.
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref()
    }

    /// Why nothing can be kept, if that is so.
    pub fn trouble(&self) -> Option<Trouble> {
        self.trouble
    }

    /// The next answer, in the order of the jobs.
    pub fn poll(&mut self) -> Option<Done> {
        let Reply { done, index } = self.rx.try_recv().ok()?;
        self.open = self.open.saturating_sub(1);
        let failed = match &done {
            Done::Loaded(a) => a.as_ref().err(),
            Done::Kept(a) | Done::Forgotten(a) | Done::Cleared(a) => a.as_ref().err(),
            // Of one file, not of the library.
            Done::Read(..) => return Some(done),
        };
        // For all the rest there is no room only now, or somebody else is busy: the next time it may work.
        self.trouble = failed
            .copied()
            .filter(|t| matches!(t, Trouble::Refused | Trouble::Newer));
        if self.trouble == Some(Trouble::Newer) {
            self.index = None;
        } else if index.is_some() {
            self.index = index;
        }
        Some(done)
    }
}

/// On the desktop a file may still be on its way to the disk when the window is closed.
#[cfg(not(target_arch = "wasm32"))]
impl Drop for Library {
    fn drop(&mut self) {
        self.jobs = None;
        let end = Instant::now() + LAST_WRITE;
        while self.open > 0 {
            let left = end.saturating_duration_since(Instant::now());
            if self.rx.recv_timeout(left).is_err() {
                break;
            }
            self.open -= 1;
        }
    }
}

fn send(tx: &Sender<Reply>, ctx: &Mutex<Option<egui::Context>>, reply: Reply) {
    // A failed send means that the app is gone.
    let _ = tx.send(reply);
    if let Ok(ctx) = ctx.lock()
        && let Some(ctx) = &*ctx
    {
        ctx.request_repaint();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn work(store: &mut dyn store::Store, job: Job) -> Reply {
    let start = Instant::now();
    match job {
        Job::Load => loaded(store.load()),
        Job::Read(item) => {
            let bytes = store.read(&item.file, item.len);
            Reply {
                done: Done::Read(item, bytes, start.elapsed()),
                index: None,
            }
        }
        Job::Keep(new, bytes) => changed(store.keep(&new, &bytes), Done::Kept),
        Job::Forget(item) => changed(store.forget(&item.id, &item.file), Done::Forgotten),
        Job::Clear => changed(store.clear().map(|()| Index::default()), Done::Cleared),
    }
}

fn loaded(found: Answer<Found>) -> Reply {
    let remade = found.as_ref().map(|f| f.remade).map_err(|e| *e);
    Reply {
        done: Done::Loaded(remade),
        index: found.ok().map(|f| f.index),
    }
}

fn changed(index: Answer<Index>, done: fn(Answer<()>) -> Done) -> Reply {
    Reply {
        done: done(index.as_ref().map(|_| ()).map_err(|e| *e)),
        index: index.ok(),
    }
}
