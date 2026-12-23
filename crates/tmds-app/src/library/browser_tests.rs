//! For `tests/browser/run.py`: the store of the web version, called from a page in a real browser. Only with the feature
//! `browser-tests`, which the published site never has.

use wasm_bindgen::prelude::*;

use super::index::{Driving, Edit, Index, NewItem, SAVE, Setting};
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
        on: None,
        look: None,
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
    let edit = Edit::Replace { id, file, new };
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

/// Remembers a key for the horn, and nothing else about driving.
#[wasm_bindgen]
pub async fn library_choose_horn(key: String) -> String {
    let keys = serde_json::json!({ "horn": [key] });
    let keys = keys.as_object().cloned().unwrap_or_default();
    let driving = Driving {
        keys,
        smooth: false,
    };
    web::choose(&Setting::Driving(driving))
        .await
        .map_or_else(trouble, |()| "chosen".to_owned())
}

#[wasm_bindgen]
pub async fn library_horn() -> String {
    web::load().await.map_or_else(trouble, |f| {
        let horn = f.driving.keys.get("horn");
        horn.map_or_else(|| "usual".to_owned(), ToString::to_string)
    })
}
