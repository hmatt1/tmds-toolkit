//! The library in a browser: one IndexedDB database of our own (`docs/studio/library.md` §7.1).
//!
//! The site shares its address, and so its storage, with other pages. **So everything here goes by our own exact name:** one database,
//! two stores in it, nothing else is opened, listed or deleted.
//!
//! The list and the bytes change in one transaction. The browser makes sure that all of it happens or nothing, also when the page is
//! closed in the middle, and lets the changes of several tabs wait for each other. The database is opened for each job and closed
//! again, so that a tab with an older version of the site is never in the way of a newer one that wants to change its form.

use std::cell::RefCell;
use std::sync::mpsc::Receiver;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use web_sys::{
    Blob, IdbDatabase, IdbFactory, IdbObjectStore, IdbOpenDbRequest, IdbRequest, IdbTransaction,
    IdbTransactionMode,
};
use web_time::Instant;

use super::index::{Index, MAX_INDEX_LEN, NewItem, Unusable, is_hash};
use super::store::{Answer, Found, Trouble, now};
use super::{Done, Job, Reply, changed, loaded};

/// Nobody else's: `docs/studio/library.md` §6.3.
pub const DATABASE: &str = "tmds-toolkit.library";
/// Of the database's form. The list has a version of its own.
const VERSION: u32 = 1;
const LISTS: &str = "lists";
const FILES: &str = "files";
/// The one entry in [`LISTS`]: the list as JSON text.
const LIST: &str = "library";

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
    spawn_local(async move {
        loop {
            while let Ok(job) = todo.try_recv() {
                reply(work(job).await);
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
            }
        }
        Job::Keep(new, bytes) => changed(keep(&new, &bytes).await, Done::Kept),
        Job::Forget(item) => changed(forget(&item.id, &item.file).await, Done::Forgotten),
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

/// The result of a request. What is done with it in the same turn is still part of its transaction.
async fn answer(request: &IdbRequest) -> Answer<JsValue> {
    let promise = Promise::new(&mut |resolve, reject| {
        let r = request.clone();
        let ok = Closure::once_into_js(move || {
            let _ = resolve.call1(&JsValue::NULL, &r.result().unwrap_or(JsValue::UNDEFINED));
        });
        let r = request.clone();
        let no = Closure::once_into_js(move || {
            let e = r
                .error()
                .ok()
                .flatten()
                .map_or(JsValue::UNDEFINED, Into::into);
            let _ = reject.call1(&JsValue::NULL, &e);
        });
        request.set_onsuccess(Some(ok.unchecked_ref()));
        request.set_onerror(Some(no.unchecked_ref()));
    });
    JsFuture::from(promise).await.map_err(refused)
}

/// A transaction and how it ends: only then has anything happened.
struct Change {
    transaction: IdbTransaction,
    end: Promise,
}

impl Change {
    fn begin(db: &IdbDatabase, mode: IdbTransactionMode) -> Answer<Self> {
        let stores = Array::of2(&LISTS.into(), &FILES.into());
        // Not finished before it is on the disk.
        let options = Object::new();
        let _ = Reflect::set(&options, &"durability".into(), &"strict".into());
        let begin = Reflect::get(db, &"transaction".into()).map_err(refused)?;
        let begin: Function = begin.dyn_into().map_err(refused)?;
        let mode: JsValue = mode.into();
        let transaction = begin.call3(db, &stores, &mode, &options).map_err(refused)?;
        let transaction: IdbTransaction = transaction.dyn_into().map_err(refused)?;
        let end = Promise::new(&mut |resolve, reject| {
            transaction.set_oncomplete(Some(&resolve));
            let t = transaction.clone();
            let no = Closure::once_into_js(move || {
                let e = t.error().map_or(JsValue::UNDEFINED, Into::into);
                let _ = reject.call1(&JsValue::NULL, &e);
            });
            transaction.set_onabort(Some(no.unchecked_ref()));
        });
        Ok(Self { transaction, end })
    }

    fn store(&self, name: &str) -> Answer<IdbObjectStore> {
        self.transaction.object_store(name).map_err(refused)
    }

    async fn list(&self) -> Answer<Index> {
        let request = self.store(LISTS)?.get(&LIST.into()).map_err(refused)?;
        let list = answer(&request).await?;
        if list.is_undefined() {
            return Ok(Index::default());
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
        let text = String::from_utf8(index.to_json()).map_err(|_| Trouble::Damaged)?;
        let store = self.store(LISTS)?;
        let put = store.put_with_key(&text.into(), &LIST.into());
        put.map(drop).map_err(refused)
    }

    /// Waits until all of it is on the disk.
    async fn done(self) -> Answer<()> {
        JsFuture::from(self.end).await.map(drop).map_err(refused)
    }

    /// Nothing of it happens.
    fn give_up<T>(self, why: Trouble) -> Answer<T> {
        let _ = self.transaction.abort();
        // Its end is known; nobody has to hear of it.
        spawn_local(async move {
            let _ = JsFuture::from(self.end).await;
        });
        Err(why)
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
    let request: IdbOpenDbRequest = factory()?
        .open_with_u32(DATABASE, VERSION)
        .map_err(refused)?;
    let r = request.clone();
    let make = Closure::once_into_js(move || {
        // It is new: older forms don't exist yet.
        let db = r
            .result()
            .ok()
            .and_then(|db| db.dyn_into::<IdbDatabase>().ok());
        for store in [LISTS, FILES] {
            let _ = db.as_ref().map(|db| db.create_object_store(store));
        }
    });
    request.set_onupgradeneeded(Some(make.unchecked_ref()));
    let db = answer(&request).await?;
    db.dyn_into().map(Open).map_err(refused)
}

// --- the calls ----------------------------------------------------------------------------------------------

pub async fn load() -> Answer<Found> {
    let db = open().await?;
    let change = Change::begin(&db.0, IdbTransactionMode::Readonly)?;
    let list = change.list().await;
    match list {
        Ok(index) => Ok(Found {
            index,
            remade: false,
        }),
        Err(Trouble::Damaged) => remake(&db.0).await,
        Err(e) => Err(e),
    }
}

/// The list is damaged: a new one, made of the files.
async fn remake(db: &IdbDatabase) -> Answer<Found> {
    let change = Change::begin(db, IdbTransactionMode::Readonly)?;
    let keys = change.store(FILES)?.get_all_keys().map_err(refused)?;
    let keys: Array = answer(&keys).await?.dyn_into().map_err(refused)?;
    let mut index = Index::default();
    for key in keys
        .iter()
        .filter_map(|k| k.as_string())
        .filter(|k| is_hash(k))
    {
        if let Ok(bytes) = stored(db, &key).await {
            index.keep(&super::rules::recognise(&key, &bytes), now());
        }
    }
    let change = Change::begin(db, IdbTransactionMode::Readwrite)?;
    change.put_list(&index)?;
    change.done().await?;
    Ok(Found {
        index,
        remade: true,
    })
}

/// The bytes that are stored under a hash, if it is theirs.
async fn stored(db: &IdbDatabase, hash: &str) -> Answer<Vec<u8>> {
    let change = Change::begin(db, IdbTransactionMode::Readonly)?;
    let request = change.store(FILES)?.get(&hash.into()).map_err(refused)?;
    let blob: Blob = answer(&request)
        .await?
        .dyn_into()
        .map_err(|_| Trouble::Damaged)?;
    // A browser that has lost the file behind it says so only here.
    let buffer = JsFuture::from(blob.array_buffer()).await;
    let buffer = buffer.map_err(|_| Trouble::Damaged)?;
    if sha1(&buffer).await != hash {
        return Err(Trouble::Damaged);
    }
    Ok(Uint8Array::new(&buffer).to_vec())
}

/// By the browser, which does it off the page's thread. It offers that only where it also offers WebGPU.
async fn sha1(buffer: &JsValue) -> String {
    let digest = web_sys::window()
        .and_then(|w| w.crypto().ok())
        .and_then(|c| {
            c.subtle()
                .digest_with_str_and_buffer_source("SHA-1", buffer.unchecked_ref::<Object>())
                .ok()
        });
    let bytes = match digest {
        Some(promise) => match JsFuture::from(promise).await {
            Ok(hash) => Uint8Array::new(&hash).to_vec(),
            Err(_) => Vec::new(),
        },
        None => Vec::new(),
    };
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn read(file: &str, len: u64) -> Answer<Vec<u8>> {
    let db = open().await?;
    let bytes = stored(&db.0, file).await?;
    if bytes.len() as u64 == len {
        Ok(bytes)
    } else {
        Err(Trouble::Damaged)
    }
}

/// `new` has the hash of these bytes: the loader has just computed it.
pub async fn keep(new: &NewItem, bytes: &Blob) -> Answer<Index> {
    if !is_hash(&new.file) || bytes.size() != new.len as f64 {
        return Err(Trouble::Damaged);
    }
    let db = open().await?;
    let change = Change::begin(&db.0, IdbTransactionMode::Readwrite)?;
    let mut index = match change.list().await {
        Ok(index) => index,
        Err(e) => return change.give_up(e),
    };
    let put = change
        .store(FILES)?
        .put_with_key(bytes, &new.file.as_str().into());
    if let Err(e) = put {
        return change.give_up(trouble(&e));
    }
    index.keep(new, now());
    if let Err(e) = change.put_list(&index) {
        return change.give_up(e);
    }
    change.done().await?;
    Ok(index)
}

pub async fn forget(id: &str, file: &str) -> Answer<Index> {
    let db = open().await?;
    let change = Change::begin(&db.0, IdbTransactionMode::Readwrite)?;
    let mut index = match change.list().await {
        Ok(index) => index,
        Err(e) => return change.give_up(e),
    };
    if index.forget(id, file, now()) {
        // Both at once: nothing is left to be removed later.
        index.gone.clear();
        let deleted = change.store(FILES)?.delete(&file.into());
        if let Err(e) = deleted {
            return change.give_up(trouble(&e));
        }
        if let Err(e) = change.put_list(&index) {
            return change.give_up(e);
        }
    }
    change.done().await?;
    Ok(index)
}

/// Empties our database, which is what counts, and then removes it.
pub async fn clear() -> Answer<()> {
    {
        let db = open().await?;
        let change = Change::begin(&db.0, IdbTransactionMode::Readwrite)?;
        if let Err(Trouble::Newer) = change.list().await {
            return change.give_up(Trouble::Newer);
        }
        for store in [LISTS, FILES] {
            change.store(store)?.clear().map_err(refused)?;
        }
        change.done().await?;
    }
    // If another tab is reading, the browser does it afterwards.
    let _ = factory()?.delete_database(DATABASE);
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
