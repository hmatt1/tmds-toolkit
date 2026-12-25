//! For `tests/browser/run.py`: the store of the web version, called from a page in a real browser. Only with the feature
//! `browser-tests`, which the published site never has.

use wasm_bindgen::prelude::*;

use super::index::{Edit, Index, NewItem, SAVE, Setting, chosen};
use super::store::{Answer, Trouble};
use super::web;

fn said(answer: Answer<Index>) -> String {
    match answer {
        Ok(index) => String::from_utf8(index.to_json()).unwrap_or_default(),
        Err(why) => trouble(why),
    }
}

fn trouble(why: Trouble) -> String {
    format!("{why:?}")
}

/// How long the store's seconds are, for tests that wait until it has no more patience.
#[wasm_bindgen]
pub fn library_second(ms: i32) {
    web::a_second_is(ms);
}

/// The list as JSON, or the name of the trouble.
#[wasm_bindgen]
pub async fn library_load() -> String {
    said(web::load().await.map(|f| f.index))
}

/// Whether the list had to be made again.
#[wasm_bindgen]
pub async fn library_load_remade() -> String {
    web::load()
        .await
        .map_or_else(trouble, |f| f.remade.to_string())
}

/// Whether there has been a library before.
#[wasm_bindgen]
pub async fn library_before() -> String {
    web::load()
        .await
        .map_or_else(trouble, |f| format!("{:?}", f.before))
}

fn save(bytes: &[u8]) -> NewItem {
    NewItem {
        kind: SAVE,
        name: "made up".into(),
        file: sha1_smol::Sha1::from(bytes).digest().to_string(),
        len: bytes.len() as u64,
        source: None,
        ghost: None,
        block: None,
        pack: None,
        on: None,
        look: None,
        from: None,
        by_itself: false,
    }
}

#[wasm_bindgen]
pub async fn library_keep(bytes: Vec<u8>) -> String {
    let edit = Edit::Keep(save(&bytes));
    said(web::change(&edit, Some(&web::blob(&bytes))).await)
}

#[wasm_bindgen]
pub async fn library_replace(id: String, file: String, bytes: Vec<u8>) -> String {
    let new = save(&bytes);
    let how = super::index::how::UPDATED;
    let edit = Edit::Replace { id, file, new, how };
    said(web::change(&edit, Some(&web::blob(&bytes))).await)
}

#[wasm_bindgen]
pub async fn library_rename(id: String, file: String, name: String) -> String {
    said(web::change(&Edit::Rename { id, file, name }, None).await)
}

/// The SHA-1 of the bytes that came back, computed here and not by the browser.
#[wasm_bindgen]
pub async fn library_read(file: String, len: u32) -> String {
    let bytes = web::read(&file, len.into()).await;
    bytes.map_or_else(trouble, |b| sha1_smol::Sha1::from(b).digest().to_string())
}

#[wasm_bindgen]
pub async fn library_forget(id: String, file: String) -> String {
    said(web::change(&Edit::Forget { id, file }, None).await)
}

/// Into the recycle bin.
#[wasm_bindgen]
pub async fn library_move(id: String, file: String) -> String {
    let items = vec![(id, file)];
    let (how, by) = (super::index::how::MOVED, super::index::by::PERSON);
    said(web::change(&Edit::Move { items, how, by }, None).await)
}

#[wasm_bindgen]
pub async fn library_put_back(id: String, file: String) -> String {
    said(web::change(&Edit::PutBack(vec![(id, file)]), None).await)
}

/// For good. `items`: `[["gf1", "<file>"]]`.
#[wasm_bindgen]
pub async fn library_delete(items: String) -> String {
    let items = serde_json::from_str(&items).unwrap_or_default();
    said(web::change(&Edit::Delete(items), None).await)
}

#[wasm_bindgen]
pub fn library_bin_name(file: &str) -> String {
    super::index::bin_name(file)
}

#[wasm_bindgen]
pub async fn library_clear() -> String {
    web::clear()
        .await
        .map_or_else(trouble, |()| "cleared".to_owned())
}

#[wasm_bindgen]
pub fn library_database() -> String {
    web::DATABASE.to_owned()
}

/// Whether games and saves are to be kept, once it is stored.
#[wasm_bindgen]
pub async fn library_choose(keep: bool) -> String {
    web::choose(&Setting::Keep(keep))
        .await
        .map_or_else(trouble, |()| "chosen".to_owned())
}

#[wasm_bindgen]
pub async fn library_keeps() -> String {
    web::load()
        .await
        .map_or_else(trouble, |f| f.keep.to_string())
}

/// Remembers a key for the horn, and nothing else.
#[wasm_bindgen]
pub async fn library_choose_horn(key: String) -> String {
    let horn = ("keys.horn".to_owned(), Some(serde_json::json!([key])));
    web::choose(&Setting::Choices([horn].into()))
        .await
        .map_or_else(trouble, |()| "chosen".to_owned())
}

#[wasm_bindgen]
pub async fn library_horn() -> String {
    web::load().await.map_or_else(trouble, |f| {
        let horn = chosen(&f.settings, &["keys.horn".to_owned()]);
        let horn = horn.values().next().map(ToString::to_string);
        horn.unwrap_or_else(|| "usual".to_owned())
    })
}
