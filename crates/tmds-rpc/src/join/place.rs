//! Where an app that is open says how it can be joined: one small file for each, among the toolkit's own data, which other users can neither read nor write.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value as Json, json};

const FORMAT: &str = "tmds-join";
/// No file of ours is longer.
const MAX: u64 = 4096;

/// An app that says that it can be joined. It may be gone all the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub process: u32,
}

/// The folder of these files.
pub fn folder() -> Option<PathBuf> {
    crate::stored::join_place()
}

/// All that say so, the newest first.
pub fn apps(folder: &Path) -> Vec<App> {
    let mut all = files(folder);
    all.sort_by_key(|(_, when, _)| std::cmp::Reverse(*when));
    all.into_iter().filter_map(|(_, _, app)| app).collect()
}

/// With when they were written. No app: it is none of ours, or half of one.
fn files(folder: &Path) -> Vec<(PathBuf, Option<std::time::SystemTime>, Option<App>)> {
    let there = fs::read_dir(folder).into_iter().flatten().flatten();
    let there = there.filter(|e| e.path().extension().is_some_and(|x| x == "json"));
    let one = |e: fs::DirEntry| {
        let is_small = e.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX);
        let when = e.metadata().and_then(|m| m.modified()).ok();
        let app = is_small.then(|| read(&e.path())).flatten();
        (e.path(), when, app)
    };
    there.map(one).collect()
}

fn read(at: &Path) -> Option<App> {
    let all: Json = serde_json::from_slice(&fs::read(at).ok()?).ok()?;
    if all["format"] != FORMAT || all["version"] != 1 {
        return None;
    }
    Some(App {
        name: all["name"].as_str()?.to_owned(),
        process: u32::try_from(all["process"].as_u64()?).ok()?,
    })
}

/// Says that this app can be joined. The files of those that cannot any more are taken away: one that was killed could not do so itself.
pub fn write(folder: &Path, app: &App, is_there: impl Fn(&App) -> bool) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    }
    for (at, _, old) in files(folder) {
        if !old.is_some_and(|o| o.process != app.process && is_there(&o)) {
            let _ = fs::remove_file(at);
        }
    }
    let at = folder.join(format!("{}.json", app.process));
    // Whole or not at all: somebody may be reading.
    let part = folder.join(format!("{}.part", crate::folders::random()));
    let all = json!({ "format": FORMAT, "version": 1, "name": app.name, "process": app.process });
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&part)
        .and_then(|mut f| f.write_all(all.to_string().as_bytes()))
        .and_then(|()| fs::rename(&part, &at));
    if let Err(e) = written {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    Ok(at)
}
