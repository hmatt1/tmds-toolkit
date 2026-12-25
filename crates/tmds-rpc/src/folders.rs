//! Files, only in folders that somebody has allowed at the start (`docs/studio/scripting.md` 6). A path is refused by its form first, before the
//! system is asked anything: a network path would already send the person's credentials.
//!
//! No error here repeats a path: it can hold a person's name, and whoever sent it knows it.

use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use tmds_session::{Error, Kind, clean_text};

use crate::never_over::{Kept, never_over};

/// The largest file that is read: a ghost pack of 8 MiB is the largest thing there is.
const MAX_READ: u64 = 8 << 20;
/// A folder, with the name by which calls know it. Where it is, nobody is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    /// Its real place, found once at the start.
    real: PathBuf,
}

fn refuse(why: &'static str, text: &str) -> Error {
    Error::new(Kind::NotAllowed, text).with("why", why)
}

/// What the system says, as far as it matters.
fn failed(e: &std::io::Error, writing: bool) -> Error {
    let (why, text) = match e.kind() {
        ErrorKind::NotFound => {
            return Error::new(Kind::NotFound, "there is no such file or folder");
        }
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => ("storage_full", "the disk is full"),
        _ if writing => (
            "cannot_write",
            "the system does not let this file be written",
        ),
        _ => ("cannot_read", "the system does not let this file be read"),
    };
    Error::new(Kind::Failed, text).with("why", why)
}

/// Names that Windows takes for devices, whatever comes behind them: `CON`, `con.csv`, `COM¹.ghost`.
fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    let stem = stem.to_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"].contains(&stem.as_str()) {
        return true;
    }
    let number = stem.strip_prefix("COM").or(stem.strip_prefix("LPT"));
    number.is_some_and(|n| {
        let mut letters = n.chars();
        let is_one = matches!(
            letters.next(),
            Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}')
        );
        is_one && letters.next().is_none()
    })
}

/// Why a part of a path cannot be one, whatever system this is: a script that works here works elsewhere.
fn wrong_part(part: &str) -> Option<&'static str> {
    let bad =
        |c: char| c.is_control() || matches!(c, ':' | '\\' | '*' | '?' | '"' | '<' | '>' | '|');
    let mut letters = part.chars().peekable();
    let mut is_short = false;
    while let Some(c) = letters.next() {
        // `ANNA~1.GHO` can be another name for a file.
        is_short |= c == '~' && letters.peek().is_some_and(char::is_ascii_digit);
    }
    match part {
        "" => {
            Some("a part of it is empty: it begins with the folder's name, without a / before it")
        }
        "." | ".." => Some("it goes only down, never up"),
        p if p.contains(bad) => {
            Some("letters like : \\ * ? \" < > | cannot be in it; between folders comes /")
        }
        _ if is_short => Some("a ~ with a digit cannot be in it"),
        p if p.ends_with(['.', ' ']) || p.starts_with(' ') => {
            Some("no part of it begins or ends with a space, or ends with a dot")
        }
        p if is_device(p) => Some("a part of it is the name of a device"),
        _ => None,
    }
}

/// Whether this is what the toolkit calls the folder of its own data. By the name, because the library can be in a place that only the app has been told of
/// (`TMDS_LIBRARY_DIR`), or not be there yet.
fn is_the_toolkits(part: &str) -> bool {
    let part = part.to_lowercase();
    ["tmds-toolkit", "tmds-toolkit-library", "tmds-toolkit-join"].contains(&part.as_str())
}

/// The real place of something that need not be there: that of the nearest folder above it that is, and the rest of the way.
fn real_place(p: &Path) -> Option<PathBuf> {
    let there = p
        .ancestors()
        .find_map(|a| Some((a, fs::canonicalize(a).ok()?)));
    let (above, real) = there?;
    Some(real.join(p.strip_prefix(above).ok()?))
}

/// Folders of the system and of this toolkit, in which nothing is read or written for anybody.
fn forbidden() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = Vec::new();
    let vars = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
    ];
    all.extend(vars.iter().filter_map(std::env::var_os).map(PathBuf::from));
    if cfg!(unix) {
        let system = [
            "/bin",
            "/boot",
            "/dev",
            "/etc",
            "/lib",
            "/lib64",
            "/proc",
            "/run",
            "/sbin",
            "/sys",
            "/usr",
            "/var/lib",
            "/System",
            "/Library",
            "/Applications",
            "/private/etc",
        ];
        all.extend(system.map(PathBuf::from));
    }
    all.extend(crate::stored::places());
    all.iter().filter_map(|p| real_place(p)).collect()
}

fn home() -> Option<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    fs::canonicalize(std::env::var_os(name).filter(|v| !v.is_empty())?).ok()
}

/// The real place of a folder that somebody allows.
fn allowed(dir: &str) -> Result<PathBuf, String> {
    let real = fs::canonicalize(dir).map_err(|_| format!("there is no folder {dir}"))?;
    if !real.is_dir() {
        return Err(format!("{dir} is no folder"));
    }
    if real.parent().is_none() {
        return Err(format!("{dir} is a whole drive: choose a folder in it"));
    }
    if home().is_some_and(|h| h.starts_with(&real)) {
        return Err(format!(
            "{dir} has everything of yours in it: choose a folder in your home folder"
        ));
    }
    if forbidden()
        .iter()
        .any(|f| real.starts_with(f) || f.starts_with(&real))
    {
        return Err(format!(
            "{dir} belongs to the system or to this toolkit's library: choose another folder"
        ));
    }
    let mut parts = real.components().filter_map(|c| c.as_os_str().to_str());
    if parts.any(is_the_toolkits) {
        return Err(format!(
            "{dir} is in a folder that has the name of the toolkit's own data, tmds-toolkit: choose one outside of it"
        ));
    }
    Ok(real)
}

/// The folder that the person has chosen in the app for programs' videos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideosFolder {
    /// As they have chosen it.
    pub chosen: PathBuf,
    /// Where that was then, whatever links were on the way. Videos go there and nowhere else.
    pub real: PathBuf,
}

/// Why no video goes into it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotThatFolder {
    Gone,
    /// Under its name there is another one, or it has become one that nobody may choose.
    Another,
}

impl VideosFolder {
    /// # Errors
    /// In words for them: it is one that is too much.
    pub fn choose(chosen: &Path) -> Result<Self, String> {
        let unwritten = "this folder has a name that cannot be written down: choose another one";
        let real = allowed(chosen.to_str().ok_or(unwritten)?)?;
        real.to_str().ok_or(unwritten)?;
        Ok(Self {
            chosen: chosen.to_owned(),
            real,
        })
    }

    /// Whether it is still that one. It asks the disk, which may take its time.
    ///
    /// # Errors
    /// It is not.
    pub fn check(&self) -> Result<(), NotThatFolder> {
        let real = fs::canonicalize(&self.chosen).map_err(|_| NotThatFolder::Gone)?;
        let is_allowed = Self::choose(&self.chosen).is_ok_and(|now| now == *self);
        if real == self.real && is_allowed {
            Ok(())
        } else {
            Err(NotThatFolder::Another)
        }
    }
}

/// The longest name of a video, in letters.
const MAX_VIDEO: usize = 100;

/// What a program's video is called, with its ending. A name and nothing else: no way leads out of the person's folder.
///
/// # Errors
/// `invalid`, and what is wrong with it. The name is not repeated.
pub fn video_name(given: &str) -> Result<String, Error> {
    let wrong = |text: &str| {
        let e = Error::invalid(format!("this name does not work: {text}"));
        Err(e.with("field", "to").with("why", "name"))
    };
    let dot = given.len().saturating_sub(4);
    let stem = match given.split_at_checked(dot) {
        Some((stem, end)) if end.eq_ignore_ascii_case(".mp4") => stem,
        _ => given,
    };
    if stem.is_empty() {
        return wrong("it is empty");
    }
    if stem.contains(['/', '\\']) {
        return wrong("it is a name and no path, as the person has chosen the folder in the app");
    }
    if stem.chars().count() > MAX_VIDEO {
        return wrong("it is too long");
    }
    if clean_text(stem) != stem {
        return wrong("there is something in it, or at an end of it, that cannot be seen");
    }
    if let Some(why) = wrong_part(stem) {
        return wrong(why);
    }
    Ok(format!("{stem}.mp4"))
}

impl Folder {
    /// A folder that somebody allows on the command line: `DIR`, or `NAME=DIR` for another name than its own.
    ///
    /// # Errors
    /// In words for whoever typed it: it is no folder, or one that is too much.
    pub fn allow(given: &str) -> Result<Self, String> {
        let (name, dir) = match given.split_once('=') {
            Some((name, dir)) if !Path::new(given).is_dir() => (Some(name), dir),
            _ => (None, given),
        };
        let real = allowed(dir)?;
        let own = real.file_name().and_then(|n| n.to_str()).map(str::to_owned);
        let name = name.map(str::to_owned).or(own).unwrap_or_default();
        if name.is_empty() || wrong_part(&name).is_some() || name.contains('/') {
            return Err(format!("{dir} needs a plain name: write NAME={dir}"));
        }
        Ok(Self { name, real })
    }

    /// Several of them, each by another name.
    ///
    /// # Errors
    /// As [`Folder::allow`]; or two have one name.
    pub fn allow_all(given: &[String]) -> Result<Vec<Self>, String> {
        let mut out: Vec<Self> = Vec::new();
        for g in given {
            let f = Self::allow(g)?;
            match out.iter().find(|o| o.name.eq_ignore_ascii_case(&f.name)) {
                Some(o) if o.real == f.real => {}
                Some(_) => {
                    return Err(format!(
                        "two folders are called {}: give one another name, NAME={g}",
                        f.name
                    ));
                }
                None => out.push(f),
            }
        }
        Ok(out)
    }
}

/// What a link is, on every system: on Windows junctions too, but not a file that OneDrive looks after.
fn is_link(m: &fs::Metadata) -> bool {
    m.file_type().is_symlink()
}

/// Whether the bytes are not on this computer: reading them would fetch them from the network.
#[cfg(windows)]
fn is_in_the_cloud(m: &fs::Metadata) -> bool {
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    let has = std::os::windows::fs::MetadataExt::file_attributes(m);
    has & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
fn is_in_the_cloud(_: &fs::Metadata) -> bool {
    false
}

/// The place that a call means, in one of these folders. The last part may not be there yet. `ending`: what files of this sort end in. So no program, script
/// or setting can be made, and no other file of the person can be read out. Without one it is a folder.
fn find(folders: &[Folder], path: &str, ending: &str) -> Result<PathBuf, Error> {
    let wrong =
        |text: &str| Error::invalid(format!("this path does not work: {text}")).with("why", "path");
    if path.chars().count() > 400 {
        return Err(wrong("it is too long"));
    }
    let parts: Vec<&str> = path.split('/').collect();
    if let Some(why) = parts.iter().find_map(|p| wrong_part(p)) {
        return Err(wrong(why));
    }
    let [name, inner @ .., file] = &parts[..] else {
        return Err(wrong("it is a folder's name, a / and the file's name"));
    };
    let own = file.rsplit_once('.').map(|(_, e)| e);
    if ending.is_empty() {
        if own.is_some() {
            return Err(wrong("this makes a folder: its name has no dot in it"));
        }
    } else if !own.is_some_and(|e| e.eq_ignore_ascii_case(ending)) {
        return Err(wrong(&format!("this file has to end in .{ending}")));
    }
    let folder = folders.iter().find(|f| f.name == *name);
    let folder = folder.ok_or_else(|| {
        let text = "no folder of this name was allowed for that; app.hello has their names";
        refuse("folder", text)
    })?;
    if parts.iter().any(|p| is_the_toolkits(p)) {
        let text = "a part of this path has the name of the toolkit's own data";
        return Err(refuse("folder", text));
    }
    let mut at = folder.real.clone();
    for part in inner {
        at.push(part);
        let m = fs::symlink_metadata(&at).map_err(|e| failed(&e, false))?;
        if is_link(&m) {
            return Err(refuse(
                "link",
                "a part of this path is a link to somewhere else",
            ));
        }
        if !m.is_dir() {
            return Err(wrong("a part of it is no folder"));
        }
    }
    // By its real place as well: whatever the system makes of it, it is in the folder.
    let is_inside = fs::canonicalize(&at).is_ok_and(|real| real.starts_with(&folder.real));
    if !is_inside {
        return Err(refuse("folder", "this path leaves its folder"));
    }
    at.push(file);
    Ok(at)
}

/// What is at a place: nothing, or a file. No link, no folder, no device.
fn look(at: &Path, writing: bool) -> Result<Option<fs::Metadata>, Error> {
    let m = match fs::symlink_metadata(at) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        m => m.map_err(|e| failed(&e, writing))?,
    };
    if is_link(&m) {
        return Err(refuse("link", "this file is a link to somewhere else"));
    }
    if !m.is_file() {
        return Err(Error::invalid("this is no file").with("why", "path"));
    }
    Ok(Some(m))
}

/// Reads a file out of one of these folders.
///
/// # Errors
/// `not_allowed`, `not_found`, `too_large`; `unavailable` for a file that is only in the cloud.
pub fn read(folders: &[Folder], path: &str, ending: &str) -> Result<Vec<u8>, Error> {
    let at = find(folders, path, ending)?;
    let m = look(&at, false)?;
    let m = m.ok_or_else(|| Error::new(Kind::NotFound, "there is no such file"))?;
    if is_in_the_cloud(&m) {
        let text = "this file is not on this computer: open it once, so that it is fetched";
        return Err(Error::unavailable("only_in_the_cloud", text));
    }
    let mut bytes = Vec::new();
    let file = File::open(&at).map_err(|e| failed(&e, false))?;
    let count = file.take(MAX_READ + 1).read_to_end(&mut bytes);
    count.map_err(|e| failed(&e, false))?;
    if bytes.len() as u64 > MAX_READ {
        return Err(Error::too_large("bytes in a file", MAX_READ as usize));
    }
    Ok(bytes)
}

/// A place to write to, looked at and found good.
#[derive(Debug)]
pub struct Place {
    at: PathBuf,
    /// Something is there, and may be replaced.
    pub replaces: bool,
}

/// Looks whether a file can be written in one of these folders, or a new folder be made if there is no `ending`. `overwrite`: it may replace a file that is there.
/// A folder is never replaced.
///
/// # Errors
/// `not_allowed`, `not_found` for a folder that is not there, `exists`.
pub fn place(
    folders: &[Folder],
    (path, ending): (&str, &str),
    overwrite: bool,
    never: Option<&Path>,
) -> Result<Place, Error> {
    let at = find(folders, path, ending)?;
    if ending.is_empty() {
        return match fs::symlink_metadata(&at) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Place {
                at,
                replaces: false,
            }),
            Err(e) => Err(failed(&e, true)),
            Ok(_) => Err(Error::new(
                Kind::Exists,
                "a folder or file of this name is there already: choose another name",
            )),
        };
    }
    let replaces = look(&at, true)?.is_some();
    // The game is what everything else comes from. Its ending is another one, but whoever has renamed it has the same file.
    if replaces {
        never_over(&at, never.as_slice()).map_err(kept)?;
    }
    if replaces && !overwrite {
        return Err(exists());
    }
    Ok(Place { at, replaces })
}

/// It stays, also with `overwrite`.
fn kept(why: Kept) -> Error {
    match why {
        Kept::Game | Kept::Input => refuse(
            "game",
            "this is a DS game, or the game itself: it is never replaced",
        ),
        Kept::Save => refuse("save", "this is a save: it is never replaced"),
        Kept::Colon | Kept::Unknown => refuse(
            "cannot_look",
            "it is not known what is there, so it is not replaced",
        ),
    }
}

fn exists() -> Error {
    let text = "a file of this name is there already: choose another name, or say overwrite: true";
    Error::new(Kind::Exists, text)
}

/// Digits that nobody can guess, for the names of files that are not done yet, and for studios.
pub fn random() -> String {
    // The keys of a new one come from the system.
    let mut h = RandomState::new().build_hasher();
    h.write_u32(std::process::id());
    let mut g = RandomState::new().build_hasher();
    g.write_u64(h.finish());
    format!("{:016x}{:016x}", h.finish(), g.finish())
}

/// A file that goes away again unless it has become what it was made for.
struct Passing(Option<PathBuf>);

impl Drop for Passing {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

impl Place {
    /// Writes beside the place first and then moves it there: a full disk or Ctrl+C leaves what was there, or all of the new file.
    ///
    /// # Errors
    /// `exists` if a file has come there meanwhile that nobody has allowed to replace; `failed`.
    pub fn write(self, bytes: &[u8]) -> Result<(), Error> {
        let new = |at: &Path| OpenOptions::new().write(true).create_new(true).open(at);
        let beside = self.at.with_file_name(format!(".tmds-{}.part", random()));
        let mut file = new(&beside).map_err(|e| failed(&e, true))?;
        let mut part = Passing(Some(beside.clone()));
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        written.map_err(|e| failed(&e, true))?;
        // Moving would replace whatever is there. So the name is taken, which only works if it is free, and right after that the file moves onto it.
        let mut claimed = Passing(None);
        if !self.replaces {
            match new(&self.at) {
                Ok(_) => claimed.0 = Some(self.at.clone()),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(exists()),
                Err(e) => return Err(failed(&e, true)),
            }
        }
        // Much time may have gone by since somebody has looked.
        if self.replaces {
            never_over(&self.at, &[]).map_err(kept)?;
        }
        fs::rename(&beside, &self.at).map_err(|e| failed(&e, true))?;
        (part.0, claimed.0) = (None, None);
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn a_video_has_a_name_and_no_path() {
        for (given, want) in [
            ("race", "race.mp4"),
            ("race.mp4", "race.mp4"),
            ("Race 2.MP4", "Race 2.mp4"),
            ("notes.exe", "notes.exe.mp4"),
            ("\u{fc}ber alles", "\u{fc}ber alles.mp4"),
        ] {
            assert_eq!(video_name(given).as_deref(), Ok(want));
        }
        let long = "x".repeat(MAX_VIDEO + 1);
        for bad in [
            "",
            ".mp4",
            "..",
            "...mp4",
            "../race",
            "a/race.mp4",
            "a\\race.mp4",
            "C:\\race.mp4",
            "C:race",
            "race.mp4:stream",
            "\\\\server\\share\\race",
            "CON",
            "nul.mp4",
            "COM1.mp4",
            "race ",
            " race",
            "race..mp4",
            "RACE~1.mp4",
            "a\nb",
            "gpj\u{202e}4pm",
            "a\u{200b}b",
            &long,
        ] {
            let e = video_name(bad).expect_err(bad);
            assert_eq!((e.kind, e.why()), (Kind::Invalid, Some("name")), "{bad:?}");
            assert!(e.data.contains(&("field", "to".into())));
        }
    }

    #[test]
    fn not_every_folder_is_for_videos() {
        let at = std::env::temp_dir().join(format!("tmds-rpc-videos-{}", std::process::id()));
        let own = at.join("tmds-toolkit").join("videos");
        fs::create_dir_all(&own).expect("a folder");
        fs::write(at.join("file"), "x").expect("a file");
        let good = VideosFolder::choose(&at).expect("a good one");
        assert_eq!((&good.chosen, good.check()), (&at, Ok(())));
        let drive = at.ancestors().last().expect("a drive");
        for bad in [&own, &at.join("file"), &at.join("none"), &drive.into()] {
            VideosFolder::choose(bad).expect_err("not that one");
        }
        // Remembered, and since then it has become another one, one that nobody may choose, or none.
        let another = VideosFolder {
            real: at.join("elsewhere"),
            ..good.clone()
        };
        assert_eq!(another.check(), Err(NotThatFolder::Another));
        let toolkits = VideosFolder {
            chosen: own.clone(),
            real: fs::canonicalize(&own).expect("there"),
        };
        assert_eq!(toolkits.check(), Err(NotThatFolder::Another));
        fs::remove_dir_all(&at).expect("removes");
        assert_eq!(good.check(), Err(NotThatFolder::Gone));
    }

    fn ending(path: &str) -> &str {
        let is_ghost = path.to_lowercase().ends_with(".ghost");
        if is_ghost { "ghost" } else { "csv" }
    }

    fn read(folders: &[Folder], path: &str) -> Result<Vec<u8>, Error> {
        super::read(folders, path, ending(path))
    }

    fn place(
        folders: &[Folder],
        path: &str,
        overwrite: bool,
        never: Option<&Path>,
    ) -> Result<Place, Error> {
        super::place(folders, (path, ending(path)), overwrite, never)
    }

    /// A folder of its own for a test, gone afterwards.
    pub struct Room(pub PathBuf);

    impl Room {
        pub fn new() -> Self {
            let at = std::env::temp_dir().join(format!("tmds-rpc-{}", random()));
            fs::create_dir_all(&at).expect("a folder");
            Self(at)
        }

        pub fn folder(&self, name: &str) -> Folder {
            let at = self.0.join(name);
            fs::create_dir_all(&at).expect("a folder");
            Folder::allow(at.to_str().expect("plain")).expect("allowed")
        }

        fn names(&self, name: &str) -> Vec<String> {
            let all = fs::read_dir(self.0.join(name)).expect("there").flatten();
            all.filter_map(|e| e.file_name().into_string().ok())
                .collect()
        }
    }

    impl Drop for Room {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn why(e: &Error) -> (Kind, &str) {
        (e.kind, e.why().unwrap_or_default())
    }

    /// Numbered pictures go into a folder that is made for them. It never takes the place of anything.
    #[test]
    fn a_new_folder_has_no_ending() {
        let room = Room::new();
        let all = [room.folder("out")];
        let place = |path: &str, overwrite| super::place(&all, (path, ""), overwrite, None);
        let new = place("out/race", false).expect("a place");
        assert!(!new.replaces && new.at.ends_with("race"));
        for bad in ["out/race.mp4", "out/run.bat", "out/.x", "out/..", "race"] {
            assert_eq!(
                place(bad, true).expect_err(bad).kind,
                Kind::Invalid,
                "{bad}"
            );
        }
        fs::create_dir(room.0.join("out/race")).expect("a folder");
        fs::write(room.0.join("out/file"), b"mine").expect("a file");
        for there in ["out/race", "out/file"] {
            let e = place(there, true).expect_err(there);
            assert_eq!(e.kind, Kind::Exists, "{there}: {e}");
        }
    }

    #[test]
    fn paths_are_refused_by_their_form() {
        let room = Room::new();
        let all = [room.folder("out")];
        for bad in [
            "",
            "out",
            "/out/a.csv",
            "out//a.csv",
            "out/../a.csv",
            "../a.csv",
            "out/./a.csv",
            "C:/a.csv",
            "out/C:a.csv",
            "\\\\server\\share\\a.csv",
            "//server/share/a.csv",
            "out\\a.csv",
            "out/a.csv:stream",
            "out/a\u{0}.csv",
            "out/a\n.csv",
            "out/ANNA~1.csv",
            "out/x~2/a.csv",
            "out/a.csv.",
            "out/a.csv ",
            "out/b /a.csv",
            "out/b./a.csv",
            "out/CON.csv",
            "out/con.ghost.csv",
            "out/COM\u{b9}.csv",
            "out/lpt9.csv",
            "out/CONIN$.csv",
            "out/NUL .csv",
            "out/AUX/a.csv",
            "out/a.exe",
            "out/a",
            "out/.csv/",
            "out/a.nds",
            "out/a.csv.bat",
            "~/a.csv",
            "out/a?.csv",
        ] {
            for r in [
                read(&all, bad).map(drop),
                place(&all, bad, true, None).map(drop),
            ] {
                let e = r.expect_err(bad);
                assert!(
                    matches!(e.kind, Kind::Invalid | Kind::NotAllowed),
                    "{bad}: {e:?}"
                );
                assert!(
                    bad.is_empty() || !e.message.contains(bad),
                    "{bad}: no path in it"
                );
            }
        }
        let e = read(&all, "other/a.csv").expect_err("no such folder");
        assert_eq!(why(&e), (Kind::NotAllowed, "folder"));
        // What is only unusual works.
        for good in [
            "out/a.csv",
            "out/Zo\u{eb} 1.ghost",
            "out/.hidden.csv",
            "out/a~b.csv",
            "out/COM10.csv",
            "out/console.CSV",
            "out/a.b.ghost",
        ] {
            place(&all, good, false, None).unwrap_or_else(|e| panic!("{good}: {e}"));
            assert_eq!(
                read(&all, good).expect_err("not there").kind,
                Kind::NotFound,
                "{good}"
            );
        }
    }

    #[test]
    fn nothing_is_replaced_unasked() {
        let room = Room::new();
        let all = [room.folder("out")];
        let write = |name: &str, bytes: &[u8], over| place(&all, name, over, None)?.write(bytes);
        write("out/a.csv", b"one", false).expect("writes");
        assert_eq!(
            write("out/a.csv", b"two", false)
                .expect_err("is there")
                .kind,
            Kind::Exists
        );
        assert_eq!(read(&all, "out/a.csv").expect("reads"), b"one");
        write("out/a.csv", b"two", true).expect("replaces");
        assert_eq!(read(&all, "out/a.csv").expect("reads"), b"two");
        // One that has come between looking and writing stays.
        let late = place(&all, "out/b.csv", false, None).expect("free");
        fs::write(room.0.join("out/b.csv"), "theirs").expect("writes");
        assert_eq!(late.write(b"ours").expect_err("taken").kind, Kind::Exists);
        assert_eq!(read(&all, "out/b.csv").expect("reads"), b"theirs");
        // A folder is no file.
        fs::create_dir(room.0.join("out/c.csv")).expect("a folder");
        assert_eq!(
            write("out/c.csv", b"", true).expect_err("a folder").kind,
            Kind::Invalid
        );
        let mut left = room.names("out");
        left.sort();
        assert_eq!(left, ["a.csv", "b.csv", "c.csv"], "nothing half done stays");
        // The game, whatever it is called.
        let game = fs::canonicalize(room.0.join("out/a.csv")).expect("there");
        let e = place(&all, "out/a.csv", true, Some(&game)).expect_err("the game");
        assert_eq!(why(&e), (Kind::NotAllowed, "game"));
        // Nor a save, or another game, that somebody has given this ending.
        let mut other = vec![7; 0x4000];
        other[0x15c..0x15e].copy_from_slice(&0xcf56_u16.to_le_bytes());
        let save = [0xff; 0x10000];
        for (bytes, what) in [(&other[..], "game"), (&save, "save")] {
            let at = room.0.join("out/a.csv");
            fs::write(&at, "harmless").expect("writes");
            let early = place(&all, "out/a.csv", true, None).expect("harmless so far");
            fs::write(&at, bytes).expect("writes");
            let e = place(&all, "out/a.csv", true, None).expect_err("kept");
            assert_eq!(why(&e), (Kind::NotAllowed, what));
            // It has come there after somebody had looked.
            let e = early.write(b"new").expect_err("kept");
            assert_eq!(why(&e), (Kind::NotAllowed, what));
            assert!(fs::read(&at).expect("there") == bytes);
        }
        assert_eq!(room.names("out").len(), 3, "nothing half done stays");
    }

    /// A write that fails leaves nothing, not even the name it had taken.
    #[test]
    fn what_fails_leaves_nothing() {
        let room = Room::new();
        let all = [room.folder("out")];
        let gone = place(&all, "out/a.csv", false, None).expect("free");
        fs::remove_dir(room.0.join("out")).expect("removes");
        assert_eq!(
            gone.write(b"x").expect_err("no folder").kind,
            Kind::NotFound
        );
        let e = place(&all, "out/sub/a.csv", false, None).expect_err("no such folder");
        assert_eq!(e.kind, Kind::NotFound);
    }

    #[test]
    fn links_are_not_followed() {
        let room = Room::new();
        let all = [room.folder("out")];
        room.folder("secret");
        fs::write(room.0.join("secret/a.csv"), "secret").expect("writes");
        let (to, at) = (room.0.join("secret"), room.0.join("out").join("way"));
        // Without rights on Windows a junction can still be made, which is why it matters.
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&at)
            .arg(&to)
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&to, &at).is_ok();
        assert!(made, "a link");
        for r in [
            read(&all, "out/way/a.csv").map(drop),
            place(&all, "out/way/b.csv", true, None).map(drop),
        ] {
            assert_eq!(why(&r.expect_err("a link")), (Kind::NotAllowed, "link"));
        }
        assert_eq!(
            fs::read(room.0.join("secret/a.csv")).expect("there"),
            b"secret"
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(to.join("a.csv"), room.0.join("out/b.csv")).expect("a link");
            assert_eq!(
                why(&read(&all, "out/b.csv").expect_err("a link")),
                (Kind::NotAllowed, "link")
            );
        }
        #[cfg(windows)]
        fs::remove_dir(at).expect("the junction alone");
    }

    /// The library stays closed also when nobody has told us where it is, and before it is there.
    #[test]
    fn the_toolkits_own_folders_stay_closed() {
        let room = Room::new();
        let all = [room.folder("out")];
        let text = |p: PathBuf| p.to_str().expect("plain").to_owned();
        for own in [
            "tmds-toolkit-library",
            "TMDS-Toolkit-Library",
            "tmds-toolkit",
            "Tmds-Toolkit",
        ] {
            let at = room.0.join("out").join(own);
            fs::create_dir_all(at.join("files")).expect("a folder");
            for bad in [format!("out/{own}/a.csv"), format!("out/{own}/files/a.csv")] {
                assert_eq!(
                    why(&read(&all, &bad).expect_err("ours")),
                    (Kind::NotAllowed, "folder")
                );
                let e = place(&all, &bad, true, None).expect_err("ours");
                assert_eq!(why(&e), (Kind::NotAllowed, "folder"));
            }
            for dir in [at.clone(), at.join("files")] {
                assert!(Folder::allow(&text(dir)).is_err(), "{own}");
            }
            fs::remove_dir_all(at).expect("removes");
        }
        // Like it is not it.
        for fine in ["tmds-toolkit-ghosts", "my tmds-toolkit"] {
            Folder::allow(&text({
                let at = room.0.join(fine);
                fs::create_dir_all(&at).expect("a folder");
                at
            }))
            .expect(fine);
        }
        // What is not there yet has a place all the same, below the nearest folder that is.
        let later = real_place(&room.0.join("out/not/there/yet")).expect("a place");
        let out = fs::canonicalize(room.0.join("out")).expect("there");
        assert!(later.starts_with(&out) && later != out);
        // The person's own data as a whole, whether or not the app has been there.
        for p in crate::stored::places() {
            let above = p.ancestors().skip(1).find(|a| a.is_dir());
            let above = above.expect("a folder above").to_path_buf();
            assert!(
                Folder::allow(&text(above.clone())).is_err(),
                "{}",
                above.display()
            );
        }
    }

    #[test]
    fn some_folders_cannot_be_allowed() {
        let room = Room::new();
        let mut never = vec![room.0.ancestors().last().expect("a root").to_path_buf()];
        never.extend(home());
        never.extend(home().and_then(|h| Some(h.parent()?.to_path_buf())));
        never.extend(std::env::var_os("SystemRoot").map(PathBuf::from));
        never.extend(std::env::var_os("SystemRoot").map(|r| Path::new(&r).join("System32")));
        never.push(room.0.join("not there"));
        for n in never {
            assert!(
                Folder::allow(n.to_str().expect("plain")).is_err(),
                "{}",
                n.display()
            );
        }
        room.folder("a/ghosts");
        room.folder("b/ghosts");
        let at = |n: &str| room.0.join(n).to_str().expect("plain").to_owned();
        let two = [at("a/ghosts"), at("b/ghosts")];
        assert!(Folder::allow_all(&two).is_err(), "one name for two");
        let named = [at("a/ghosts"), format!("other={}", at("b/ghosts"))];
        let names: Vec<String> = Folder::allow_all(&named)
            .expect("two names")
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, ["ghosts", "other"]);
    }
}
