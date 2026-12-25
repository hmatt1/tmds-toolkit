//! The library in a browser: one IndexedDB database of our own (`docs/studio/library.md` §7.1).
//!
//! The site shares its address, and so its storage, with other pages. **So everything here goes by our own exact name:** one database,
//! two stores in it, and one mark outside ([`MARK`]). Nothing else is opened, listed or deleted.
//!
//! The list and the bytes change in one transaction. The browser makes sure that all of it happens or nothing, also when the page is
//! closed in the middle, and lets the changes of several tabs wait for each other. The database is opened for each job and closed
//! again, so that a tab with an older version of the site is never in the way of a newer one that wants to change its form.
//!
//! **A browser may never answer.** Chrome and Edge do that now and then where a page was closed in the middle of writing, and the database was deleted and
//! made again later (`docs/studio/library.md` 7.2). Each request of a transaction that stores a file is answered then, its end is never told, and it cannot be
//! taken back. Nothing at this address gets any answer from then on, no other database and no other tab, also after a reload; closing the whole browser
//! helps. So nothing here waits for ever ([`in_time`]). What has got no answer is taken back, counts as not done, and is [`Trouble::Busy`]; the next job
//! opens the database anew. If it was done all the same, whoever asks again finds it there: a thing with the same bytes is never stored twice.
//!
//! What is in the recycle bin has its bytes under another name (`index::bin_name`). Moving something there writes them under that, takes them away
//! under the old one, and writes the list, all in one transaction.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::task::Poll;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use web_sys::{
    Blob, IdbDatabase, IdbFactory, IdbObjectStore, IdbOpenDbRequest, IdbRequest, IdbTransaction,
    IdbTransactionMode, Storage,
};
use web_time::Instant;

use super::index::{
    Edit, Index, MAX_INDEX_LEN, NewItem, Setting, Settings, Unusable, bin_name, is_hash, keeps,
    settings, settings_with, settings_without_choices,
};
use super::store::{Answer, Before, Found, Note, Trouble, now};
use super::{Done, Job, Reply, changed, chosen, exported, loaded};

/// Nobody else's: `docs/studio/library.md` §6.3.
pub const DATABASE: &str = "tmds-toolkit.library";
/// Of the database's form. The list has a version of its own.
const VERSION: u32 = 1;
const LISTS: &str = "lists";
const FILES: &str = "files";
/// The entries in [`LISTS`], as JSON texts: the list, and whether games and saves are to be kept, once somebody has chosen.
const LIST: &str = "library";
const SETTINGS: &str = "settings";
/// In `localStorage`: there as long as something is kept. If it is there and the whole database is not, that has been lost, and nobody is
/// treated as a new visitor. It says nothing else. A browser that clears the whole address takes it along.
///
/// Browsers write it to the disk some seconds later. So it can be there although everything was forgotten, if the browser was killed right
/// after that: a database that is there, and empty, counts more.
const MARK: &str = "tmds-toolkit.library-kept";

fn marks() -> Option<Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn is_marked() -> bool {
    marks().is_some_and(|m| m.get_item(MARK).ok().flatten().is_some())
}

/// Only a help: where it cannot be written, nothing else is different.
fn mark(kept: bool) {
    if let Some(marks) = marks() {
        let _ = if kept {
            marks.set_item(MARK, "1")
        } else {
            marks.remove_item(MARK)
        };
    }
}

/// In `localStorage`, as [`MARK`]: that something is being opened as it was another time ([`Note`]). The database would answer too late. In it is
/// when that began, in seconds, or [`FAILED`]. `index.html` takes it away when somebody leaves the page, and writes [`FAILED`] if the app stops.
const OPENING: &str = "tmds-toolkit.opening";
const FAILED: &str = "failed";
/// One that is older has been left. A younger one can be another tab's.
const LEFT_AFTER: u64 = 15;

pub struct Opening;

impl Opening {
    fn text() -> Option<String> {
        marks()?.get_item(OPENING).ok().flatten()
    }

    fn put(text: &str) {
        if let Some(marks) = marks() {
            let _ = marks.set_item(OPENING, text);
        }
    }

    /// Since when, if it is no other tab's future.
    fn age(text: &str) -> Option<u64> {
        now().checked_sub(text.parse().ok()?)
    }
}

impl Note for Opening {
    fn was_left(&mut self) -> bool {
        let is_left = Self::text()
            .is_some_and(|t| t == FAILED || Self::age(&t).is_none_or(|a| a > LEFT_AFTER));
        if is_left {
            self.end();
        }
        is_left
    }

    fn begin(&mut self) {
        // One that is there stays as old as it is: otherwise nobody who comes back quickly would ever get away from it.
        if Self::text().and_then(|t| Self::age(&t)).is_none() {
            Self::put(&now().to_string());
        }
    }

    fn end(&mut self) {
        if let Some(marks) = marks() {
            let _ = marks.remove_item(OPENING);
        }
    }

    fn failed(&mut self) {
        Self::put(FAILED);
    }
}

// --- one job after the other --------------------------------------------------------------------------------

thread_local! {
    /// Lets the worker look for jobs.
    static WAKE: RefCell<Option<Function>> = const { RefCell::new(None) };
}

/// There is a new job.
pub fn wake() {
    let wake = WAKE.with(|w| w.borrow_mut().take());
    if let Some(wake) = wake {
        let _ = wake.call0(&JsValue::NULL);
    }
}

/// Works on jobs as long as the page is there.
pub(super) fn work_on(todo: Receiver<Job>, reply: impl Fn(Reply) + 'static) {
    PATIENCE.set(AT_FIRST);
    spawn_local(async move {
        loop {
            while let Ok(job) = todo.try_recv() {
                reply(work(job).await);
                PATIENCE.set(USUAL);
            }
            let next = Promise::new(&mut |resolve, _| {
                WAKE.with(|w| *w.borrow_mut() = Some(resolve));
            });
            let _ = JsFuture::from(next).await;
        }
    });
}

async fn work(job: Job) -> Reply {
    let start = Instant::now();
    match job {
        Job::Load => loaded(load().await),
        Job::Read(item) => {
            let bytes = read(&item.file, item.len).await;
            Reply {
                done: Done::Read(item, bytes, start.elapsed()),
                index: None,
                settings: None,
            }
        }
        Job::Change(edit, bytes) => {
            let answer = change(&edit, bytes.as_ref()).await;
            changed(answer, |a| Done::Changed(edit, a))
        }
        Job::Export(index, is_for_oneself) => {
            let mut files = Vec::new();
            for i in &index.items {
                let is_silent = matches!(files.last(), Some(Err(Trouble::Busy)));
                // One that does not answer is not asked for each of a thousand files.
                files.push(match is_silent {
                    true => Err(Trouble::Busy),
                    false => read(&i.file, i.len).await,
                });
            }
            exported(index, files, is_for_oneself)
        }
        Job::Choose(choice) => {
            let answer = choose(&choice).await;
            chosen(choice, answer)
        }
        Job::Clear => changed(clear().await.map(|()| Index::default()), Done::Cleared),
    }
}

// --- IndexedDB as futures -----------------------------------------------------------------------------------

/// What an error of the browser means. Its own words are not kept.
fn trouble(e: &JsValue) -> Trouble {
    let name = Reflect::get(e, &"name".into())
        .ok()
        .and_then(|n| n.as_string());
    match name.as_deref() {
        Some("QuotaExceededError") => Trouble::Full,
        // The database has a newer form than we know.
        Some("VersionError") => Trouble::Newer,
        _ => Trouble::Refused,
    }
}

fn refused(e: JsValue) -> Trouble {
    trouble(&e)
}

/// So many seconds a single answer may take. Another tab that changes something is a reason to wait, and a slow phone is.
const USUAL: u64 = 8;
/// For the first job, which reads the list: a browser that has just begun may be slow, nothing is lost by waiting, and what comes late is shown without a click.
const AT_FIRST: u64 = 30;
/// And one more for each so many bytes that are on their way to the disk or from it: a phone may need long for a game.
const A_SECOND_HAS: u64 = 2 << 20;

fn patience(bytes: f64) -> u64 {
    PATIENCE.get() + bytes as u64 / A_SECOND_HAS
}

thread_local! {
    /// How many it is for the job that is worked on.
    static PATIENCE: Cell<u64> = const { Cell::new(USUAL) };
    /// How long a second is, in milliseconds. Tests have shorter ones.
    static SECOND: Cell<i32> = const { Cell::new(1000) };
}

#[cfg(feature = "browser-tests")]
pub fn a_second_is(ms: i32) {
    SECOND.set(ms);
}

/// A second of the page's time. Its timer goes with it.
struct Second(Option<i32>, JsFuture);

impl Second {
    fn new() -> Self {
        let mut id = None;
        let over = Promise::new(&mut |resolve, _| {
            let set = web_sys::window().map(|w| {
                w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, SECOND.get())
            });
            id = set.and_then(Result::ok);
        });
        Self(id, JsFuture::from(over))
    }
}

impl Drop for Second {
    fn drop(&mut self) {
        if let (Some(id), Some(w)) = (self.0, web_sys::window()) {
            w.clear_timeout_with_handle(id);
        }
    }
}

/// What this brings, if it comes in time. **Seconds are counted one by one:** a phone stops a page in the background, and when it goes on, both the answer and
/// the end of one long timer would be there, in any order.
async fn in_time<T>(seconds: u64, answer: impl Future<Output = T>) -> Answer<T> {
    let mut answer = pin!(answer);
    for _ in 0..seconds {
        let mut second = Second::new();
        let mut is_over = pin!(&mut second.1);
        let got = poll_fn(|cx| match answer.as_mut().poll(cx) {
            Poll::Ready(got) => Poll::Ready(Some(got)),
            Poll::Pending => is_over.as_mut().poll(cx).map(|_| None),
        });
        if let Some(got) = got.await {
            return Ok(got);
        }
    }
    log::warn!("the browser's storage has not answered in {seconds} s");
    Err(Trouble::Busy)
}

type Hook = Closure<dyn FnMut()>;

/// The result of a request, or [`Trouble::Busy`] if there is none in time. What is done with it in the same turn is still part of its transaction.
async fn answer(request: &IdbRequest) -> Answer<JsValue> {
    // Both are freed at the end. One of them is never called, and would hold the request for ever, with the bytes it has brought.
    let mut hooks: Option<[Hook; 2]> = None;
    let promise = Promise::new(&mut |resolve, reject| {
        let r = request.clone();
        let ok = Closure::once(move || {
            let _ = resolve.call1(&JsValue::NULL, &r.result().unwrap_or(JsValue::UNDEFINED));
        });
        let r = request.clone();
        let no = Closure::once(move || {
            let e = r
                .error()
                .ok()
                .flatten()
                .map_or(JsValue::UNDEFINED, Into::into);
            let _ = reject.call1(&JsValue::NULL, &e);
        });
        request.set_onsuccess(Some(ok.as_ref().unchecked_ref()));
        request.set_onerror(Some(no.as_ref().unchecked_ref()));
        hooks = Some([ok, no]);
    });
    let answer = in_time(patience(0.0), JsFuture::from(promise)).await;
    let answer = answer.and_then(|a| a.map_err(refused));
    request.set_onsuccess(None);
    request.set_onerror(None);
    drop(hooks);
    answer
}

/// A transaction. Only when [`Change::done`] has said so has anything happened: one that is left before that is taken back whole.
struct Change {
    transaction: IdbTransaction,
    end: Promise,
    _no: Option<Hook>,
    is_done: Cell<bool>,
    /// How many bytes are to be written.
    bytes: Cell<f64>,
}

impl Drop for Change {
    fn drop(&mut self) {
        self.transaction.set_oncomplete(None);
        self.transaction.set_onabort(None);
        if !self.is_done.get() {
            // One that has only read may be over already. One whose end is not told in time may still come to it, if it cannot be taken back any more.
            let _ = self.transaction.abort();
        }
    }
}

impl Change {
    fn begin(db: &IdbDatabase, mode: IdbTransactionMode) -> Answer<Self> {
        let stores = Array::of2(&LISTS.into(), &FILES.into());
        // "Stored" is said only once it is on the disk: a power cut could otherwise take older things as well, which the bin and Undo write anew.
        let options = Object::new();
        let _ = Reflect::set(&options, &"durability".into(), &"strict".into());
        let begin = Reflect::get(db, &"transaction".into()).map_err(refused)?;
        let begin: Function = begin.dyn_into().map_err(refused)?;
        let mode: JsValue = mode.into();
        let transaction = begin.call3(db, &stores, &mode, &options).map_err(refused)?;
        let transaction: IdbTransaction = transaction.dyn_into().map_err(refused)?;
        let mut hook = None;
        let end = Promise::new(&mut |resolve, reject| {
            transaction.set_oncomplete(Some(&resolve));
            let t = transaction.clone();
            let no = Closure::once(move || {
                let e = t.error().map_or(JsValue::UNDEFINED, Into::into);
                let _ = reject.call1(&JsValue::NULL, &e);
            });
            transaction.set_onabort(Some(no.as_ref().unchecked_ref()));
            hook = Some(no);
        });
        Ok(Self {
            transaction,
            end,
            _no: hook,
            is_done: Cell::new(false),
            bytes: Cell::new(0.0),
        })
    }

    fn store(&self, name: &str) -> Answer<IdbObjectStore> {
        self.transaction.object_store(name).map_err(refused)
    }

    async fn list(&self) -> Answer<Index> {
        let request = self.store(LISTS)?.get(&LIST.into()).map_err(refused)?;
        let list = answer(&request).await?;
        if list.is_undefined() {
            // Each change writes it, together with the files. So where there are some, it was there.
            return if self.files().await?.is_empty() {
                Ok(Index::default())
            } else {
                Err(Trouble::Damaged)
            };
        }
        let text = list.as_string().ok_or(Trouble::Damaged)?;
        if text.len() as u64 > MAX_INDEX_LEN {
            return Err(Trouble::Damaged);
        }
        Index::parse(text.as_bytes()).map_err(|e| match e {
            Unusable::Newer => Trouble::Newer,
            Unusable::Damaged => Trouble::Damaged,
        })
    }

    fn put_list(&self, index: &Index) -> Answer<()> {
        self.put_text(LIST, index.to_json())
    }

    fn put_text(&self, key: &str, json: Vec<u8>) -> Answer<()> {
        let text = String::from_utf8(json).map_err(|_| Trouble::Damaged)?;
        let store = self.store(LISTS)?;
        let put = store.put_with_key(&text.into(), &key.into());
        put.map(drop).map_err(refused)
    }

    /// The settings as text. Something else in their place is no text of ours, and is read as damaged.
    async fn settings(&self) -> Answer<Option<Vec<u8>>> {
        let request = self.store(LISTS)?.get(&SETTINGS.into()).map_err(refused)?;
        let settings = answer(&request).await?;
        let there = !settings.is_undefined();
        Ok(there.then(|| settings.as_string().unwrap_or_default().into_bytes()))
    }

    /// The names of all stored files.
    async fn files(&self) -> Answer<Vec<String>> {
        let keys = self.store(FILES)?.get_all_keys().map_err(refused)?;
        let keys: Array = answer(&keys).await?.dyn_into().map_err(refused)?;
        Ok(keys.iter().filter_map(|k| k.as_string()).collect())
    }

    fn put_file(&self, name: &str, bytes: &Blob) -> Answer<()> {
        let put = self.store(FILES)?.put_with_key(bytes, &name.into());
        self.bytes.set(self.bytes.get() + bytes.size());
        put.map(drop).map_err(refused)
    }

    /// Waits until the browser says that all of it is on the disk.
    async fn done(self) -> Answer<()> {
        let end = JsFuture::from(self.end.clone());
        let end = in_time(patience(self.bytes.get()), end).await?;
        self.is_done.set(true);
        end.map(drop).map_err(refused)
    }
}

fn factory() -> Answer<IdbFactory> {
    let window = web_sys::window().ok_or(Trouble::Refused)?;
    window.indexed_db().ok().flatten().ok_or(Trouble::Refused)
}

/// The database, closed again when this goes.
struct Open(IdbDatabase);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.close();
    }
}

async fn open() -> Answer<Open> {
    let is_new = Rc::new(Cell::new(false));
    open_or_make(true, &is_new).await
}

/// `make`: if there is no database, a new one is made. Without that it is only noticed, and there is none afterwards either.
async fn open_or_make(make: bool, is_new: &Rc<Cell<bool>>) -> Answer<Open> {
    let request: IdbOpenDbRequest = factory()?
        .open_with_u32(DATABASE, VERSION)
        .map_err(refused)?;
    let r = request.clone();
    let made = Rc::clone(is_new);
    let upgrade = Closure::once(move || {
        // It is new: older forms don't exist yet.
        made.set(true);
        if !make {
            let _ = r.transaction().map(|t| t.abort());
            return;
        }
        let db = r
            .result()
            .ok()
            .and_then(|db| db.dyn_into::<IdbDatabase>().ok());
        for store in [LISTS, FILES] {
            let _ = db.as_ref().map(|db| db.create_object_store(store));
        }
    });
    request.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
    let db = answer(&request).await;
    if let Err(Trouble::Busy) = db {
        // It may still come. Then it gets its form as ever, or there would be a database without any; and it is closed, or it would be in everybody's way.
        let r = request.clone();
        let closes = Closure::once_into_js(move || {
            let db = r.result().ok();
            if let Some(db) = db.and_then(|db| db.dyn_into::<IdbDatabase>().ok()) {
                db.close();
            }
        });
        request.set_onsuccess(Some(closes.unchecked_ref()));
        upgrade.forget();
        return Err(Trouble::Busy);
    }
    request.set_onupgradeneeded(None);
    drop(upgrade);
    db?.dyn_into().map(Open).map_err(refused)
}

// --- the calls ----------------------------------------------------------------------------------------------

pub async fn load() -> Answer<Found> {
    let is_new = Rc::new(Cell::new(false));
    // What is lost stays lost until something is kept again, so that it is said on the next visit, too.
    let db = match open_or_make(!is_marked(), &is_new).await {
        Err(_) if is_new.get() => {
            return Ok(Found {
                index: Index::default(),
                before: Before::Lost,
                remade: false,
                keep: true,
                settings: Settings::new(),
            });
        }
        db => db?,
    };
    let change = Change::begin(&db.0, IdbTransactionMode::Readonly)?;
    let json = change.settings().await?;
    let own = (keeps(json.as_deref()), settings(json.as_deref()));
    let list = change.list().await;
    let list = match list {
        Ok(index) => find_lost(&db.0, change, index).await,
        Err(e) => Err(e),
    };
    match list {
        Ok(index) => {
            let before = if is_new.get() {
                Before::None
            } else {
                Before::There
            };
            mark(!index.items.is_empty());
            Ok(Found {
                index,
                before,
                remade: false,
                keep: own.0,
                settings: own.1,
            })
        }
        Err(Trouble::Damaged) => remake(&db.0, own).await,
        Err(e) => Err(e),
    }
}

/// Things that were in the recycle bin and are on no list any more: an older version has made the list anew. They come back into the bin. If that does
/// not work now, it is tried again the next time. `change`: the transaction that the list was read in.
async fn find_lost(db: &IdbDatabase, change: Change, index: Index) -> Answer<Index> {
    let names = change.files().await?;
    let is_lost = |index: &Index, n: &String| is_hash(n) && index.with_file(n).is_none();
    let names: Vec<String> = names.into_iter().filter(|n| is_lost(&index, n)).collect();
    if names.is_empty() {
        return Ok(index);
    }
    drop(change);
    // One that cannot be read now is no reason to have no library.
    let Ok((_, things)) = recognise(db, &names).await else {
        return Ok(index);
    };
    if things.is_empty() {
        return Ok(index);
    }
    // Another tab may have been faster.
    let change = Change::begin(db, IdbTransactionMode::Readwrite)?;
    let mut now_there = change.list().await?;
    let files = change.files().await?;
    let still = |t: &NewItem| {
        let name = bin_name(&t.file);
        files.contains(&name) && is_lost(&now_there, &name)
    };
    let things: Vec<NewItem> = things.into_iter().filter(still).collect();
    if things.is_empty() || !now_there.found(&things, now()) {
        return Ok(now_there);
    }
    let is_stored = change.put_list(&now_there).is_ok() && change.done().await.is_ok();
    Ok(if is_stored { now_there } else { index })
}

/// What these stored files are: things of the library, and things of the recycle bin, which their names tell.
async fn recognise(db: &IdbDatabase, names: &[String]) -> Answer<(Vec<NewItem>, Vec<NewItem>)> {
    let (mut kept, mut binned) = (Vec::new(), Vec::new());
    for name in names.iter().filter(|n| is_hash(n)) {
        match whole(db, name, None).await {
            Ok((bytes, own)) => {
                let new = super::rules::recognise(&own, &bytes);
                if own == *name { &mut kept } else { &mut binned }.push(new);
            }
            // Not what it was: of no use to anybody.
            Err(Trouble::Damaged) => {}
            // It would be missing from the new list for good.
            Err(_) => return Err(Trouble::Busy),
        }
    }
    Ok((kept, binned))
}

/// The list is damaged: a new one, made of the files. Reading them ends a transaction, so what they are is found out first. It is
/// written only if the list is still damaged then and the files are the same: another tab may have been faster.
/// `own`: the settings.
async fn remake(db: &IdbDatabase, own: (bool, Settings)) -> Answer<Found> {
    for _ in 0..3 {
        let names = Change::begin(db, IdbTransactionMode::Readonly)?
            .files()
            .await?;
        let (things, binned) = recognise(db, &names).await?;
        let change = Change::begin(db, IdbTransactionMode::Readwrite)?;
        match change.list().await {
            Err(Trouble::Damaged) => {}
            Ok(index) => {
                return Ok(Found {
                    index,
                    before: Before::There,
                    remade: false,
                    keep: own.0,
                    settings: own.1,
                });
            }
            Err(e) => return Err(e),
        }
        if change.files().await? != names {
            continue;
        }
        let mut index = Index::of(things, now());
        // Without room for them they stay where they are.
        index.found(&binned, now());
        change.put_list(&index)?;
        change.done().await?;
        return Ok(Found {
            index,
            before: Before::There,
            remade: true,
            keep: own.0,
            settings: own.1,
        });
    }
    // Another tab goes on adding things without a list, which none does.
    Err(Trouble::Refused)
}

/// The bytes that are stored under a hash, if it is theirs, in the library or in the recycle bin; and their own SHA-1. `len`: how many there have to be,
/// if that is known.
async fn whole(db: &IdbDatabase, hash: &str, len: Option<u64>) -> Answer<(Vec<u8>, String)> {
    let change = Change::begin(db, IdbTransactionMode::Readonly)?;
    let request = change.store(FILES)?.get(&hash.into()).map_err(refused)?;
    let blob: Blob = answer(&request)
        .await?
        .dyn_into()
        .map_err(|_| Trouble::Damaged)?;
    // Before anything of it is in our memory.
    let size = blob.size();
    if size > crate::loader::MAX_FILE_LEN as f64 || len.is_some_and(|len| size != len as f64) {
        return Err(Trouble::Damaged);
    }
    let buffer = in_time(patience(size), JsFuture::from(blob.array_buffer())).await?;
    let buffer = buffer.map_err(|e| {
        let name = Reflect::get(&e, &"name".into()).ok();
        // The browser has lost the file behind it. Anything else may be better the next time.
        if name.and_then(|n| n.as_string()).as_deref() == Some("NotFoundError") {
            Trouble::Damaged
        } else {
            Trouble::Refused
        }
    })?;
    let bytes = Uint8Array::new(&buffer).to_vec();
    let digest = match sha1(&buffer).await {
        Some(digest) => digest,
        // No fault of the file's.
        None => sha1_smol::Sha1::from(&bytes).digest().to_string(),
    };
    if digest != hash && bin_name(&digest) != hash {
        return Err(Trouble::Damaged);
    }
    Ok((bytes, digest))
}

/// By the browser, which does it off the page's thread. It offers that only where it also offers WebGPU.
async fn sha1(buffer: &JsValue) -> Option<String> {
    let crypto = web_sys::window()?.crypto().ok()?;
    let digest = crypto
        .subtle()
        .digest_with_str_and_buffer_source("SHA-1", buffer.unchecked_ref::<Object>())
        .ok()?;
    let hash = Uint8Array::new(&JsFuture::from(digest).await.ok()?).to_vec();
    Some(hash.iter().map(|b| format!("{b:02x}")).collect())
}

pub async fn read(file: &str, len: u64) -> Answer<Vec<u8>> {
    let db = open().await?;
    let whole = whole(&db.0, file, Some(len)).await;
    whole.map(|(bytes, _)| bytes)
}

/// Makes one change, list and bytes at once. The new item has the hash of these bytes: the loader has just computed it.
pub async fn change(edit: &Edit, bytes: Option<&Blob>) -> Answer<Index> {
    let new = match (edit.new_item(), bytes) {
        (Some(new), Some(bytes)) if is_hash(&new.file) && bytes.size() == new.len as f64 => {
            Some((new, bytes))
        }
        (None, _) => None,
        _ => return Err(Trouble::Damaged),
    };
    let db = open().await?;
    let change = Change::begin(&db.0, IdbTransactionMode::Readwrite)?;
    let mut index = change.list().await?;
    let files = change.store(FILES)?;
    // Whether they are what they were would take longer than a transaction waits: that they are there has to do.
    let (mut there, mut damaged) = (HashMap::new(), Vec::new());
    for name in index.renamed_by(edit) {
        // As long as each request is made while another one is answered, it is still the same transaction.
        let bytes = files.get(&name.as_str().into()).map_err(refused)?;
        match answer(&bytes).await?.dyn_into::<Blob>() {
            Ok(bytes) => drop(there.insert(name, bytes)),
            Err(_) => damaged.push(name),
        }
    }
    let second = index.make_with(edit, now(), &damaged)?;
    if let Some((new, bytes)) = new {
        change.put_file(&new.file, bytes)?;
    }
    for (from, to) in second {
        let bytes = there.get(&from).ok_or(Trouble::Damaged)?;
        change.put_file(&to, bytes)?;
    }
    // Both at once: nothing is left to be removed later.
    for gone in index.gone.drain(..) {
        files.delete(&gone.into()).map_err(refused)?;
    }
    change.put_list(&index)?;
    change.done().await?;
    mark(!index.items.is_empty());
    Ok(index)
}

/// Remembers whether games and saves are to be kept, or what somebody has chosen for themselves.
pub async fn choose(choice: &Setting) -> Answer<()> {
    let db = open().await?;
    let change = Change::begin(&db.0, IdbTransactionMode::Readwrite)?;
    if let Err(Trouble::Newer) = change.list().await {
        return Err(Trouble::Newer);
    }
    let old = change.settings().await?;
    change.put_text(SETTINGS, settings_with(old.as_deref(), choice))?;
    change.done().await
}

/// Empties our database, but for the choice whether something is to be kept, which says nothing of anybody. The empty one stays: to delete it could take along what another tab has just put there.
pub async fn clear() -> Answer<()> {
    let db = open().await?;
    let change = Change::begin(&db.0, IdbTransactionMode::Readwrite)?;
    if let Err(Trouble::Newer) = change.list().await {
        return Err(Trouble::Newer);
    }
    let old = change.settings().await?;
    match settings_without_choices(old.as_deref()) {
        Some(left) => change.put_text(SETTINGS, left)?,
        None => {
            let gone = change.store(LISTS)?.delete(&SETTINGS.into());
            gone.map_err(refused)?;
        }
    }
    let list = change.store(LISTS)?.delete(&LIST.into());
    list.map_err(refused)?;
    change.store(FILES)?.clear().map_err(refused)?;
    change.done().await?;
    mark(false);
    Ok(())
}

/// Bytes as the browser stores them best: measured in `docs/studio/library.md` §7.1.
pub fn blob(bytes: &[u8]) -> Blob {
    let parts = Array::of1(&Uint8Array::from(bytes));
    // Only a page without any memory left cannot make one; an empty one is refused later, by its size.
    Blob::new_with_u8_array_sequence(&parts).unwrap_or_else(|_| JsValue::NULL.unchecked_into())
}

// --- the browser itself -------------------------------------------------------------------------------------

/// Asks the browser not to clear the storage of this address. `None`: it cannot be asked.
pub async fn ask_to_keep() -> Option<bool> {
    let storage = web_sys::window()?.navigator().storage();
    if storage.is_undefined() {
        return None;
    }
    let asked = JsFuture::from(storage.persist().ok()?).await.ok()?;
    asked.as_bool()
}

pub fn reload_page() {
    if let Some(w) = web_sys::window() {
        let _ = w.location().reload();
    }
}
