//! The library: what the toolkit keeps between visits, and the pages that show it (`docs/studio/library.md`).
//!
//! - [`index`] and [`rules`] are pure.
//! - [`folder`] (desktop) and [`web`] (browsers) store the list and the files.
//! - [`Library`], here, is what the app holds: it sends jobs to the store, one after the other and away from the UI, and has the last
//!   known list.
//! - [`pages`] draws the start page and the Library page.
//! - `flow.rs`, a part of `app.rs`, decides what happens with a file, and says it.

pub mod block_facts;
#[cfg(all(feature = "browser-tests", target_arch = "wasm32"))]
mod browser_tests;
pub mod bundle;
#[cfg(not(target_arch = "wasm32"))]
pub mod folder;
pub mod ghost;
pub mod index;
pub mod laid_out;
#[cfg(any(test, target_arch = "wasm32"))]
pub mod left;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub mod left_blocks;
pub mod left_tracks;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub mod live;
pub mod made_looks;
pub mod pack_facts;
pub mod pages;
pub mod rules;
pub mod store;
#[cfg(target_arch = "wasm32")]
pub mod web;

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use tmds_core::blocks::{BlockFile, FromTheGame};
use web_time::{Duration, Instant};

use index::{Edit, Index, Item, Meant, Setting, Settings};
use store::{Answer, Before, Found, Trouble};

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
    /// The bytes are there when it has some to store.
    Change(Edit, Option<Bytes>),
    Choose(Setting),
    /// This list with all its files as one. `true`: it is for oneself, and blocks with something of the game in them come along.
    Export(Index, bool),
    Clear,
}

/// The library as a file.
pub struct Exported {
    /// `None`: it would be too large.
    pub zip: Option<Vec<u8>>,
    /// What is in it.
    pub kinds: Vec<String>,
    /// How many things could not be read.
    pub lost: usize,
    /// Blocks with something of the game in them that the list did not know as that, by the names of their files. They are not in it.
    pub blocks_left_out: Vec<String>,
    /// So many trainings that this version can't read, because a newer one has made them or they are damaged. They are not in it: nobody here knows whether the blocks of a puzzle are in them,
    /// which are the game's ([`bundle`]).
    pub packs_left_out: usize,
}

/// What came of a job.
pub enum Done {
    /// The list is there, or there is none to be had. `true`: it was damaged and has been made again.
    Loaded(Answer<(bool, Before)>),
    /// The bytes of an item, whole, and how long that took.
    Read(Item, Answer<Vec<u8>>, Duration),
    Changed(Edit, Answer<()>),
    /// Something has been remembered. If not, it counts until the window is closed.
    Chosen(Setting, Answer<()>),
    Cleared(Answer<()>),
    Exported(Box<Exported>),
    /// The storage has not answered for so long that it is not waited for any more. If it does answer after all, that counts.
    Silent,
}

/// A job's answer, with the list as the store has it now.
struct Reply {
    done: Done,
    index: Option<Index>,
    /// Whether games and saves are to be kept, and the rest of the settings, where they have been read.
    settings: Option<(bool, Settings)>,
}

/// The list as the app has it, with what every frame asks of it. That is found out once for each list that comes, and not for each of thousands of things in
/// every picture.
struct Listed {
    index: Index,
    /// Where on the list a file is: [`Index::with_file`].
    files: HashMap<String, usize>,
    /// The same for [`Index::binned_with`].
    binned: HashMap<String, usize>,
    bin: InBin,
    is_full: bool,
    is_full_for_drives: bool,
    /// The highest number in the name of a drive, also of one in the bin: that can come back.
    highest_drive: u32,
}

/// What there is to say about the recycle bin.
#[derive(Default)]
pub struct InBin {
    /// Where its things are on the list, what went there last first.
    pub order: Vec<usize>,
    pub all: Vec<Meant>,
    /// "1 save and 12 ghosts". Nothing, if nothing is in it.
    pub what: String,
    pub len: u64,
    pub has_ghosts: bool,
}

impl Listed {
    fn new(index: Index) -> Self {
        let mut files = HashMap::new();
        let mut binned: HashMap<String, usize> = HashMap::new();
        let mut order = Vec::new();
        for (at, i) in index.items.iter().enumerate() {
            files.entry(i.file.clone()).or_insert(at);
            if !i.is_in_bin() {
                continue;
            }
            order.push(at);
            if !i.can_come_back() {
                continue;
            }
            // Of several the one that was moved there last.
            let is_older = |old: &usize| index.items[*old].binned_at() > i.binned_at();
            if !binned.get(i.own_file()).is_some_and(is_older) {
                binned.insert(i.own_file().to_owned(), at);
            }
        }
        order.sort_by_key(|at| std::cmp::Reverse(index.items[*at].binned_at()));
        let there: Vec<&Item> = order.iter().map(|at| &index.items[*at]).collect();
        let kinds: Vec<&str> = there.iter().map(|i| i.own_kind()).collect();
        let bin = InBin {
            all: there.iter().map(|i| i.meant()).collect(),
            what: match kinds.is_empty() {
                true => String::new(),
                false => rules::list_of(&kinds),
            },
            len: Index::len_of(there.iter().copied()),
            has_ghosts: kinds.contains(&index::GHOST),
            order,
        };
        let ghosts = index.items.iter().filter(|i| i.own_kind() == index::GHOST);
        let numbers = ghosts.filter_map(|i| tmds_session::drive_number(&i.name));
        Self {
            highest_drive: numbers.max().unwrap_or(0),
            is_full: index.is_full(),
            is_full_for_drives: index.is_full_for_drives(),
            files,
            binned,
            bin,
            index,
        }
    }
}

/// The settings, as [`Library::settings`] tells them.
pub struct Stored<'a> {
    pub all: &'a Settings,
    /// Grows whenever they are read: another window may have changed them.
    pub read: u64,
    /// Grows whenever they may be others, by whomever.
    pub version: u64,
}

/// How long the app stops for a file that is still being written when it is closed.
#[cfg(not(target_arch = "wasm32"))]
const LAST_WRITE: Duration = Duration::from_secs(5);

/// How long an answer may take. The slowest that is all right is another window that holds the library, which is given up after 5 s.
const PATIENCE: Duration = Duration::from_secs(10);

pub struct Library {
    jobs: Option<Sender<Job>>,
    rx: Receiver<Reply>,
    /// How many jobs have no answer yet.
    open: usize,
    /// How many of them change something.
    changing: usize,
    /// How many store a choice: nobody has to wait for that.
    remembering: usize,
    /// Since when the next answer is waited for.
    since: Instant,
    /// It has not come in time.
    silent: bool,
    pub patience: Duration,
    index: Option<Listed>,
    /// How many lists have come: by that one knows whether it is another one.
    pub lists: u64,
    /// There were things on the list, and what has just been changed was another one, as new as on a first visit.
    pub has_lost_all: bool,
    /// Whether games and saves are to be kept, as it is stored.
    keep: bool,
    /// The same as it has been chosen in this window, until it is stored.
    chosen: Option<bool>,
    trouble: Option<Trouble>,
    /// As they are stored, as far as this window knows. `None`: they have not been read.
    settings: Option<Settings>,
    /// That something is being opened as it was another time.
    pub note: Box<dyn store::Note>,
    /// How often they have been read, as another window may have changed them; and how often they have become others, by whomever.
    read: u64,
    version: u64,
    /// Whom to wake when an answer comes. Not known yet while the window is being made.
    ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl Library {
    /// The user's own.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn of_this_user() -> Self {
        match folder::place() {
            Some(place) => {
                let mut library = Self::new(Box::new(folder::Folder::new(place.clone())));
                library.note = Box::new(folder::Opening::new(place));
                library
            }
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
        let mut library = Self::start(jobs, move |reply, ctx| {
            web::work_on(todo, move |done| send(&reply, &ctx, done));
        });
        library.note = Box::new(web::Opening);
        library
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
            changing: 0,
            remembering: 0,
            since: Instant::now(),
            silent: false,
            patience: PATIENCE,
            index: None,
            lists: 0,
            has_lost_all: false,
            keep: true,
            chosen: None,
            trouble: None,
            settings: None,
            note: Box::new(store::NoNote),
            read: 0,
            version: 0,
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
        let remembers = matches!(job, Job::Choose(Setting::Choices(_)));
        let changes = !remembers && matches!(job, Job::Change(..) | Job::Choose(_) | Job::Clear);
        if self.jobs.as_ref().is_some_and(|j| j.send(job).is_ok()) {
            if self.open == 0 {
                self.since = Instant::now();
            }
            self.open += 1;
            self.changing += usize::from(changes);
            self.remembering += usize::from(remembers);
            #[cfg(target_arch = "wasm32")]
            web::wake();
        }
    }

    /// Reads the list again: another window may have changed it.
    pub fn load(&mut self) {
        // One that does not answer is not asked again and again.
        if !self.silent {
            self.ask(Job::Load);
        }
    }

    pub fn read(&mut self, item: &Item) {
        self.ask(Job::Read(item.clone()));
    }

    /// `bytes`: when the change has some to store.
    pub fn change(&mut self, edit: Edit, bytes: Option<Bytes>) {
        self.ask(Job::Change(edit, bytes));
    }

    /// Sends this change later, from where nobody has the library: a page that is being hidden. Its answer comes like any other.
    #[cfg(target_arch = "wasm32")]
    pub fn sends(&self, edit: Edit) -> Box<dyn FnOnce()> {
        let jobs = self.jobs.clone();
        Box::new(move || {
            if jobs.is_some_and(|j| j.send(Job::Change(edit, None)).is_ok()) {
                web::wake();
            }
        })
    }

    pub fn clear(&mut self) {
        self.ask(Job::Clear);
    }

    /// Makes one file of these things. `is_for_oneself`: also blocks with something of the game in them.
    pub fn export(&mut self, index: Index, is_for_oneself: bool) {
        self.ask(Job::Export(index, is_for_oneself));
    }

    /// Whether games and saves are to be kept: the box. It counts at once.
    pub fn choose(&mut self, keep: bool) {
        self.chosen = Some(keep);
        self.ask(Job::Choose(Setting::Keep(keep)));
    }

    /// The settings as they are stored, but for what is on its way there. `None`: they have not been read.
    pub fn settings(&self) -> Option<Stored<'_>> {
        let all = self.settings.as_ref()?;
        let (read, version) = (self.read, self.version);
        Some(Stored { all, read, version })
    }

    /// Whether something that somebody has chosen for themselves is stored.
    pub fn has_choices(&self) -> bool {
        self.settings.as_ref().is_some_and(index::has_choices)
    }

    /// Remembers what somebody has chosen for themselves.
    pub fn remember(&mut self, changes: tmds_session::choices::Changes) {
        self.ask(Job::Choose(Setting::Choices(changes)));
    }

    pub fn keeps(&self) -> bool {
        self.chosen.unwrap_or(self.keep)
    }

    /// Whether something new is to be kept without a word: the choice is known, it says so, and there is a place for it.
    pub fn keeps_new(&self) -> bool {
        self.keeps() && self.index.is_some() && self.trouble().is_none()
    }

    /// Whether answers are still to come.
    pub fn is_busy(&self) -> bool {
        self.open > 0 && !self.silent
    }

    /// Whether something is being changed: until that is done, nothing else is to be.
    pub fn is_changing(&self) -> bool {
        self.changing > 0 && !self.silent
    }

    /// Whether the settings are on their way into the storage: until they are there, what is known of them is old.
    pub fn is_storing_settings(&self) -> bool {
        (self.remembering > 0 || self.changing > 0) && !self.silent
    }

    /// The list could not be read, though there is one: another window is holding it.
    pub fn is_unread(&self) -> bool {
        self.index.is_none() && self.trouble().is_none() && !self.is_busy()
    }

    /// There is no list, and there will be none: nothing can be stored here.
    pub fn has_no_place(&self) -> bool {
        self.index.is_none() && !self.silent && self.trouble == Some(Trouble::Refused)
    }

    /// Nobody knows yet what is stored, nor whether anything is to be: the list has not come, or could not be read just now.
    pub fn is_unknown(&self) -> bool {
        self.index.is_none() && (self.silent || self.trouble.is_none())
    }

    /// The list as it was last seen. `None`: it has not been read, or cannot be.
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref().map(|l| &l.index)
    }

    /// [`Index::with_file`], for every frame.
    pub fn with_file(&self, file: &str) -> Option<&Item> {
        let l = self.index.as_ref()?;
        l.files.get(file).map(|at| &l.index.items[*at])
    }

    /// [`Index::binned_with`], for every frame.
    pub fn binned_with(&self, own_file: &str) -> Option<&Item> {
        let l = self.index.as_ref()?;
        l.binned.get(own_file).map(|at| &l.index.items[*at])
    }

    /// [`Index::is_full`], for every frame.
    pub fn is_full(&self) -> bool {
        self.index.as_ref().is_some_and(|l| l.is_full)
    }

    /// [`Index::is_full_for_drives`], for every frame.
    pub fn is_full_for_drives(&self) -> bool {
        self.index.as_ref().is_some_and(|l| l.is_full_for_drives)
    }

    pub fn bin(&self) -> Option<&InBin> {
        self.index.as_ref().map(|l| &l.bin)
    }

    /// The highest number that a drive has in its name.
    pub fn highest_drive(&self) -> u32 {
        self.index.as_ref().map_or(0, |l| l.highest_drive)
    }

    /// Why nothing can be kept, if that is so.
    pub fn trouble(&self) -> Option<Trouble> {
        if self.silent {
            Some(Trouble::Refused)
        } else {
            self.trouble
        }
    }

    /// The next answer, in the order of the jobs.
    pub fn poll(&mut self) -> Option<Done> {
        let Ok(Reply {
            done,
            index,
            settings,
        }) = self.rx.try_recv()
        else {
            return self.is_out_of_patience().then_some(Done::Silent);
        };
        self.open = self.open.saturating_sub(1);
        self.since = Instant::now();
        self.silent = false;
        if let Some((keep, settings)) = settings {
            self.keep = keep;
            // What is still on its way into the storage comes behind it.
            self.settings = Some(settings);
            self.read += 1;
            self.version += 1;
        }
        if let Done::Chosen(..) | Done::Cleared(_) = &done {
            self.version += 1;
            let all = self.settings.get_or_insert_default();
            match &done {
                Done::Chosen(choice, Ok(())) => {
                    choice.put_into(all);
                    if let Setting::Keep(keep) = *choice {
                        self.keep = keep;
                        self.chosen = self.chosen.filter(|c| *c != keep);
                    }
                }
                Done::Cleared(Ok(())) => index::forgotten(all),
                _ => {}
            }
        }
        let failed = match &done {
            Done::Loaded(a) => a.as_ref().err(),
            Done::Chosen(Setting::Choices(_), a) => {
                self.remembering = self.remembering.saturating_sub(1);
                // A choice that cannot be stored just now is no reason not to keep a drive.
                if !matches!(a, Err(Trouble::Newer)) {
                    return Some(done);
                }
                a.as_ref().err()
            }
            Done::Changed(_, a) | Done::Chosen(_, a) | Done::Cleared(a) => {
                self.changing = self.changing.saturating_sub(1);
                a.as_ref().err()
            }
            // Of one file, not of the library.
            Done::Read(..) | Done::Exported(_) | Done::Silent => return Some(done),
        };
        // For all the rest there is no room only now, or somebody else is busy: the next time it may work.
        self.trouble = failed
            .copied()
            .filter(|t| matches!(t, Trouble::Refused | Trouble::Newer));
        if self.trouble == Some(Trouble::Newer) {
            self.index = None;
        } else if let Some(index) = index {
            let had = self.index().is_some_and(|i| !i.items.is_empty());
            self.has_lost_all = had && matches!(done, Done::Changed(..)) && index.was_new();
            self.index = Some(Listed::new(index));
            self.lists += 1;
        }
        Some(done)
    }

    /// Whether the time for an answer has just run out.
    fn is_out_of_patience(&mut self) -> bool {
        if !self.is_busy() {
            return false;
        }
        let left = self.patience.saturating_sub(self.since.elapsed());
        self.silent = left.is_zero();
        // Nothing else may happen until then.
        if !self.silent
            && let Ok(ctx) = self.ctx.lock()
            && let Some(ctx) = &*ctx
        {
            ctx.request_repaint_after(left);
        }
        self.silent
    }
}

/// On the desktop a file may still be on its way to the disk when the window is closed.
#[cfg(not(target_arch = "wasm32"))]
impl Drop for Library {
    fn drop(&mut self) {
        self.jobs = None;
        let end = Instant::now() + LAST_WRITE;
        while self.open > 0 && !self.silent {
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
                settings: None,
            }
        }
        Job::Change(edit, bytes) => {
            let answer = store.change(&edit, bytes.as_deref().unwrap_or(&[]));
            changed(answer, |a| Done::Changed(edit, a))
        }
        Job::Choose(choice) => {
            let answer = store.choose(&choice);
            chosen(choice, answer)
        }
        Job::Export(index, is_for_oneself) => {
            let read = |i: &Item| store.read(&i.file, i.len);
            let files = index.items.iter().map(read).collect();
            exported(index, files, is_for_oneself)
        }
        Job::Clear => changed(store.clear().map(|()| Index::default()), Done::Cleared),
    }
}

fn loaded(found: Answer<Found>) -> Reply {
    let what = found.as_ref().map(|f| (f.remade, f.before)).map_err(|e| *e);
    let (index, settings) = match found {
        Ok(f) => (Some(f.index), Some((f.keep, f.settings))),
        Err(_) => (None, None),
    };
    Reply {
        done: Done::Loaded(what),
        index,
        settings,
    }
}

/// `files`: what came of reading each item. **What a block says of itself counts here once more, whatever the list calls it:** an older version may have made that anew, and without the game
/// nobody has looked at the block since.
fn exported(index: Index, files: Vec<Answer<Vec<u8>>>, is_for_oneself: bool) -> Reply {
    let is_the_games = |i: &Item, bytes: &[u8]| {
        !is_for_oneself
            && [index::BLOCK, index::OTHER].contains(&i.kind.as_str())
            && BlockFile::read(bytes).is_ok_and(|f| f.origin(None).answer() == FromTheGame::Yes)
    };
    let (mut blocks_left_out, mut packs_left_out) = (Vec::new(), 0);
    let all = index.items.iter().zip(files);
    let whole = all.filter_map(|(i, bytes)| {
        let bytes = bytes.ok()?;
        if is_the_games(i, &bytes) {
            blocks_left_out.push(i.file.clone());
            return None;
        }
        if tmds_sim::pack::is_pack(&bytes) && tmds_sim::pack::Pack::read(&bytes).is_err() {
            packs_left_out += 1;
            return None;
        }
        Some((i.file.clone(), bytes))
    });
    let whole: Vec<(String, Vec<u8>)> = whole.collect();
    let wanted = index.items.len() - blocks_left_out.len() - packs_left_out;
    let index = index.only(|i| whole.iter().any(|(hash, _)| *hash == i.file));
    let done = Exported {
        zip: bundle::write(&index, &whole),
        kinds: index.items.iter().map(|i| i.kind.clone()).collect(),
        lost: wanted - index.items.len(),
        blocks_left_out,
        packs_left_out,
    };
    Reply {
        done: Done::Exported(Box::new(done)),
        index: None,
        settings: None,
    }
}

fn chosen(choice: Setting, answer: Answer<()>) -> Reply {
    Reply {
        done: Done::Chosen(choice, answer),
        index: None,
        settings: None,
    }
}

fn changed(index: Answer<Index>, done: impl FnOnce(Answer<()>) -> Done) -> Reply {
    Reply {
        done: done(index.as_ref().map(|_| ()).map_err(|e| *e)),
        index: index.ok(),
        settings: None,
    }
}
