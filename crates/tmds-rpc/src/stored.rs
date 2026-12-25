//! The ghosts that the person keeps in the app's library (`docs/studio/library.md` 7), **only to be read**. There is no function here that writes, and no
//! command that would want one: what is deleted for good, and what is in the recycle bin, is the person's business, in the app.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value as Json;
use tmds_session::{Error, Kind};

const LIST: &str = "library.json";
const FILES: &str = "files";
const MAX_LIST: u64 = 4 << 20;
const MAX_GHOST: u64 = 4 << 20;

/// Where the app keeps its library, as `tmds-app` has it.
pub fn place() -> Option<PathBuf> {
    if let Some(chosen) = std::env::var_os("TMDS_LIBRARY_DIR").filter(|v| !v.is_empty()) {
        let dir = std::path::absolute(Path::new(&chosen)).ok()?;
        return Some(dir.join("tmds-toolkit-library"));
    }
    system_place().map(|b| b.join("library"))
}

/// All of the toolkit's own data for this person.
fn system_place() -> Option<PathBuf> {
    let var = |name: &str| {
        let value = std::env::var_os(name).map(PathBuf::from);
        value.filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library").join("Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")))
    };
    base.map(|b| b.join("tmds-toolkit"))
}

/// Where an app that can be joined says so ([`crate::join`]). Always among the toolkit's own data of this user, wherever the library is: a program goes there to
/// find the app, and nobody else may write there.
pub fn join_place() -> Option<PathBuf> {
    system_place().map(|b| b.join("join"))
}

/// Folders that nobody is let into by a path.
pub fn places() -> impl Iterator<Item = PathBuf> {
    place()
        .into_iter()
        .chain(join_place())
        .chain(system_place())
}

#[derive(Deserialize)]
struct List {
    format: String,
    version: u64,
    items: Vec<Item>,
}

/// As the app writes it, as far as it matters here.
#[derive(Clone, Deserialize)]
pub struct Item {
    pub id: String,
    kind: String,
    pub name: String,
    file: String,
    pub added: u64,
    /// The race it is on, if the app knows.
    #[serde(default)]
    pub on: Option<String>,
}

fn unavailable(why: &'static str, text: &str) -> Error {
    Error::unavailable(why, text)
}

/// What the library says of itself: the ghosts in it, the newest first.
///
/// # Errors
/// `unavailable`: there is none, or it is damaged, or a newer toolkit has written it.
pub fn list(place: &Path) -> Result<Vec<Item>, Error> {
    let none = || unavailable("no_library", "the app keeps no library on this computer");
    let file = File::open(place.join(LIST)).map_err(|_| none())?;
    let mut json = Vec::new();
    let read = file.take(MAX_LIST + 1).read_to_end(&mut json);
    let damaged = || unavailable("library_damaged", "the library's list cannot be read");
    if read.is_err() || json.len() as u64 > MAX_LIST {
        return Err(damaged());
    }
    // The version first: a newer one may look different everywhere else.
    let all: Json = serde_json::from_slice(&json).map_err(|_| damaged())?;
    if all["version"].as_u64() > Some(1) {
        return Err(unavailable(
            "newer_version",
            "a newer toolkit has written this library",
        ));
    }
    let all: List = serde_json::from_value(all).map_err(|_| damaged())?;
    if all.format != "tmds-library" || all.version != 1 {
        return Err(damaged());
    }
    let mut ghosts: Vec<Item> = all
        .items
        .into_iter()
        .filter(|i| i.kind == "ghost" && is_hash(&i.file))
        .collect();
    // The list may be older than the rule for names, or somebody has edited it.
    for g in &mut ghosts {
        g.name = tmds_session::clean_text(&g.name);
    }
    ghosts.sort_by_key(|i| std::cmp::Reverse(i.added));
    Ok(ghosts)
}

/// Nothing else may become the name of a file.
fn is_hash(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A ghost out of the library, with its bytes compared with what the list says they are.
///
/// # Errors
/// `not_found`, `failed` if it is damaged, or as [`list`].
pub fn read(place: &Path, id: &str) -> Result<(Item, Vec<u8>), Error> {
    let item = list(place)?.into_iter().find(|i| i.id == id);
    let item =
        item.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost in the library"))?;
    let at = place.join(FILES).join(&item.file);
    let broken = || {
        Error::new(
            Kind::Failed,
            "this ghost's file in the library is damaged or gone",
        )
        .with("why", "cannot_read")
    };
    let is_file = fs::symlink_metadata(&at).is_ok_and(|m| m.is_file());
    let file = File::open(&at)
        .ok()
        .filter(|_| is_file)
        .ok_or_else(broken)?;
    let mut bytes = Vec::new();
    let read = file.take(MAX_GHOST + 1).read_to_end(&mut bytes);
    let hash: String = tmds_core::rom::sha1(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if read.is_err() || hash != item.file {
        return Err(broken());
    }
    Ok((item, bytes))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::folders::tests::Room;
    use serde_json::json;

    /// A library as the app writes it, with one ghost, `gf3`, whose name is `Anna` with letters in it that nobody sees.
    pub fn library(room: &Room, bytes: &[u8]) -> PathBuf {
        let hash: String = tmds_core::rom::sha1(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let place = room.0.join("library");
        fs::create_dir_all(place.join(FILES)).expect("a folder");
        fs::write(place.join(FILES).join(&hash), bytes).expect("writes");
        let item = |id: &str, kind: &str, file: &str| json!({ "id": id, "kind": kind, "name": "An\u{200b}na\u{e0041}", "file": file, "len": 5, "added": 1, "on": "sta/practice/0", "new": 1 });
        let list = json!({ "format": "tmds-library", "version": 1, "generation": 4, "next": 9,
            "items": [item("gf3", "ghost", &hash), item("s2", "save", &hash), item("gf4", "ghost", "../../x"), item("gf5", "ghost", &"0".repeat(40)),
                // In the recycle bin.
                item("gf6", "deleted_ghost", &hash)] });
        fs::write(place.join(LIST), list.to_string()).expect("writes");
        place
    }

    #[test]
    fn only_ghosts_are_seen_and_only_whole_ones() {
        let room = Room::new();
        let place = library(&room, b"bytes");
        let ids: Vec<String> = list(&place)
            .expect("reads")
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(
            ids,
            ["gf3", "gf5"],
            "no save, no file that is named like a path, and nothing out of the recycle bin"
        );
        // The list may have been written before names were cleaned as they are now.
        let names = list(&place).expect("reads").into_iter().map(|i| i.name);
        assert!(names.eq(["Anna", "Anna"]));
        assert_eq!(read(&place, "gf3").expect("there").1, b"bytes");
        for (id, kind) in [
            ("s2", Kind::NotFound),
            ("gf4", Kind::NotFound),
            ("gf6", Kind::NotFound),
            ("gf9", Kind::NotFound),
            ("gf5", Kind::Failed),
        ] {
            let e = read(&place, id).map(drop).expect_err(id);
            assert_eq!(e.kind, kind, "{id}");
        }
        let file = fs::read_dir(place.join(FILES))
            .expect("there")
            .flatten()
            .next()
            .expect("a file")
            .path();
        fs::write(file, b"other").expect("writes");
        assert_eq!(
            read(&place, "gf3").map(drop).expect_err("changed").kind,
            Kind::Failed
        );
        fs::write(
            place.join(LIST),
            r#"{ "format": "tmds-library", "version": 2 }"#,
        )
        .expect("writes");
        assert_eq!(
            list(&place).map(drop).expect_err("newer").why(),
            Some("newer_version")
        );
        assert_eq!(
            list(&room.0).map(drop).expect_err("none").why(),
            Some("no_library")
        );
    }
}
