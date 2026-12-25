//! The files of the way into the real game: the person's save is picked and read, and what is new is written, each on a thread of its own. **Nothing that is there is ever written over**
//! (`tmds-files`), and no error names a path.
//!
//! In a browser there are no folders: the picked file is read once more just before the download.

use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use tmds_core::custom::NewTrack;
use tmds_core::save::{CopyError, SaveCopy};
use tmds_files::Written;

/// Where a picked file is, to read it once more.
#[cfg(not(target_arch = "wasm32"))]
pub type Source = std::path::PathBuf;
#[cfg(target_arch = "wasm32")]
pub type Source = web_sys::File;

/// A save that somebody has picked, as it was then.
pub struct Picked {
    /// Its own name, without folders: for the page, and for no log.
    pub name: String,
    pub bytes: Vec<u8>,
    pub source: Source,
    pub written: Written,
    /// So many seconds ago, if the file's date can be right.
    pub age: Option<u64>,
    /// Other saves that belong to the same game, by their names. In a browser nobody knows them.
    pub beside: Vec<Beside>,
}

/// A save that has the name of the picked one, but for the ending or the folder.
pub struct Beside {
    pub name: String,
    pub age: Option<u64>,
}

/// What becomes of a save's copy.
#[derive(Clone)]
pub struct Put {
    pub track: NewTrack,
    /// The place of the track that goes for it. `None`: the first free one.
    pub instead: Option<u8>,
}

/// The copy of a save, not finished yet. Without a track it is as it was.
pub fn with(mut copy: SaveCopy, put: Option<&Put>) -> Result<SaveCopy, CopyError> {
    match put {
        None => {}
        Some(Put {
            track,
            instead: Some(place),
        }) => copy.replace(*place, track)?,
        Some(Put {
            track,
            instead: None,
        }) => drop(copy.add(track)?),
    }
    Ok(copy)
}

pub enum Msg {
    /// The dialog was closed, with a file or without.
    Save(Option<Result<Picked, String>>),
    #[cfg(not(target_arch = "wasm32"))]
    Folder(Option<std::path::PathBuf>),
    #[cfg(not(target_arch = "wasm32"))]
    Stored(Result<(), NotStored>),
    /// The picked file as it is now.
    #[cfg(target_arch = "wasm32")]
    Again(Result<Picked, String>),
}

pub struct Files {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// A dialog is open, or something is read or written.
    pub is_busy: bool,
    /// Copies are on their way: it has to be told what becomes of them.
    pub is_writing: bool,
}

impl Default for Files {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            is_busy: false,
            is_writing: false,
        }
    }
}

fn send(tx: &Sender<Msg>, ctx: &egui::Context, msg: Msg) {
    // Nobody waits for it any more if the page is gone.
    let _ = tx.send(msg);
    ctx.request_repaint();
}

impl Files {
    pub fn poll(&mut self) -> Option<Msg> {
        let msg = self.rx.try_recv().ok()?;
        (self.is_busy, self.is_writing) = (false, false);
        Some(msg)
    }

    /// Lets somebody pick their save.
    pub fn pick_save(&mut self, ctx: &egui::Context) {
        self.is_busy = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        // A test must not open a window of the system: it goes on with [`Files::picked`].
        #[cfg(test)]
        drop((tx, ctx));
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().add_filter("Saves", &["sav", "dsv"]);
            let path = dialog.add_filter("All files", &["*"]).pick_file();
            send(&tx, &ctx, Msg::Save(path.map(here::read)));
        });
        #[cfg(all(not(test), target_arch = "wasm32"))]
        wasm_bindgen_futures::spawn_local(async move {
            let file = rfd::AsyncFileDialog::new().pick_file().await;
            let read = match file {
                Some(f) => Some(web::read(f.inner().clone()).await),
                None => None,
            };
            send(&tx, &ctx, Msg::Save(read));
        });
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub use here::others;
#[cfg(not(target_arch = "wasm32"))]
pub use here::{Job, NotStored, SaveJob, is_there, read};

#[cfg(not(target_arch = "wasm32"))]
mod here {
    use std::path::{Path, PathBuf};

    use tmds_files::{Left, NewFileError, OwnSave, StoreError, Whole, Written, prepare, saves_of};

    use super::super::CHANGED;
    use super::*;
    use crate::viewers::track::sentence;

    /// Why there is nothing new.
    #[derive(Debug)]
    pub struct NotStored {
        /// For the person, in whole sentences.
        pub why: String,
        /// The save is another one than when it was picked.
        pub is_changed: bool,
        /// The copy of the save is there, and that of the game is not.
        pub is_half: bool,
    }

    /// The copy of a save, and where it goes.
    pub struct SaveJob {
        pub from: PathBuf,
        /// As it was when the page said what becomes of it.
        pub was: Vec<u8>,
        pub put: Option<Put>,
        pub to: PathBuf,
    }

    /// All that is to be written.
    pub struct Job {
        pub save: Option<SaveJob>,
        pub game: Option<(PathBuf, Vec<u8>)>,
    }

    /// Whether something has this name, be it a link that leads nowhere.
    pub fn is_there(path: &Path) -> bool {
        path.symlink_metadata().is_ok()
    }

    /// How old a file is, in seconds.
    fn age(path: &Path) -> Option<u64> {
        let date = path.metadata().and_then(|m| m.modified()).ok()?;
        Some(date.elapsed().ok()?.as_secs())
    }

    /// The other saves that a game of this one's name could get: DeSmuME has a `.dsv` beside the `.sav` of others, and only one of them goes on.
    pub fn others(path: &Path) -> Vec<Beside> {
        let mut game = path.with_extension("");
        if !game
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("nds"))
        {
            let mut name = game.into_os_string();
            name.push(".nds");
            game = name.into();
        }
        let same = |a: &Path| match (a.canonicalize(), path.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => a == path,
        };
        let all = saves_of(&game).into_iter().filter(|p| !same(p));
        let one = |p: PathBuf| Beside {
            name: (p.file_name().unwrap_or_default().to_string_lossy()).into_owned(),
            age: age(&p),
        };
        all.map(one).collect()
    }

    pub fn read(path: PathBuf) -> Result<Picked, String> {
        let name = path.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let max = tmds_core::save::MAX_FILE_LEN;
        let bytes = tmds_files::read(&path, "the save file", max).map_err(|e| e.to_string())?;
        // Only for the date of the file: whether a copy can be made of it the page asks itself, and says why not.
        let written = OwnSave::open(&path).map_or(Written::LongAgo, |s| s.written());
        Ok(Picked {
            name,
            bytes,
            written,
            age: age(&path),
            beside: others(&path),
            source: path,
        })
    }

    fn failed(why: &str) -> NotStored {
        NotStored {
            why: sentence(why.trim_end_matches('.')),
            is_changed: false,
            is_half: false,
        }
    }

    impl SaveJob {
        /// Reads the save as it is now, and puts the track into its copy.
        fn begin(&self) -> Result<OwnSave, NotStored> {
            let mut save = OwnSave::open(&self.from).map_err(|e| failed(&e.to_string()))?;
            if save.bytes() != self.was {
                let is_changed = true;
                return Err(NotStored {
                    is_changed,
                    ..failed(CHANGED)
                });
            }
            let copy = with(save.copy.clone(), self.put.as_ref());
            save.copy = copy.map_err(|e| failed(&e.to_string()))?;
            Ok(save)
        }
    }

    /// All of it is on the disk and good, and nothing has its name yet.
    pub struct Ready {
        save: Option<Whole>,
        game: Option<Whole>,
    }

    impl Ready {
        /// The save comes first: a game with this name and without its save would begin anew, and somebody could play on in that.
        pub fn name(self) -> Result<(), NotStored> {
            let is_half = self.save.is_some();
            if let Some(save) = self.save {
                let named = save.name();
                named.map_err(|e| not_written(e, "the copy of your save"))?;
            }
            let Some(game) = self.game else {
                return Ok(());
            };
            game.name().map_err(|e| NotStored {
                is_half,
                ..not_written(e, "the copy of your game")
            })
        }
    }

    impl Job {
        pub fn run(&self) -> Result<(), NotStored> {
            self.prepare()?.name()
        }

        /// Everything that can be wrong is found before anything is written. The game is written first, as it takes longer: the save is looked at once more after that.
        pub fn prepare(&self) -> Result<Ready, NotStored> {
            let save = self.save.as_ref().map(|s| Ok((s, s.begin()?)));
            let save = save.transpose()?;
            let game = self.game.as_ref();
            let mut all = game
                .map(|g| &g.0)
                .into_iter()
                .chain(save.iter().map(|(s, _)| &s.to));
            if all.any(|p| is_there(p)) {
                return Err(failed(
                    "there is a file of that name already, and nothing is ever written over. Choose another name",
                ));
            }
            if game.is_some_and(|(to, _)| !saves_of(to).is_empty()) {
                return Err(failed(
                    "a save of that name is there already, and the copy of the game would write over it. Choose another name",
                ));
            }
            let game = game.map(|(to, bytes)| prepare(to, bytes, &|| Ok(())));
            let game = game.transpose();
            let game = game.map_err(|e| not_written(e, "the copy of your game"))?;
            let save = save.map(|(job, save)| save.prepare(&job.to)).transpose();
            let save = save.map_err(|e| match e {
                StoreError::NewFile(e) => not_written(e, "the copy of your save"),
                StoreError::Changed => NotStored {
                    is_changed: true,
                    ..failed(CHANGED)
                },
                e => failed(&e.to_string()),
            })?;
            Ok(Ready { save, game })
        }
    }

    fn not_written(e: NewFileError, what: &str) -> NotStored {
        match e {
            NewFileError::NoGood { why, left } => {
                let left = match left {
                    Left::Nothing => return failed(&why),
                    Left::Emptied => "An empty new file is left there. You can delete it.",
                    Left::Full => {
                        "A new file is left there that is no good: don't use it, delete it."
                    }
                };
                let no = failed(&why);
                NotStored {
                    why: format!("{} {left}", no.why),
                    ..no
                }
            }
            NewFileError::NotMade(e) => failed(&format!("{what} can't be written there: {e}")),
            e => failed(&e.to_string()),
        }
    }

    impl Files {
        pub fn pick_folder(&mut self, ctx: &egui::Context) {
            self.is_busy = true;
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            #[cfg(test)]
            drop((tx, ctx));
            #[cfg(not(test))]
            std::thread::spawn(move || {
                let path = rfd::FileDialog::new().pick_folder();
                send(&tx, &ctx, Msg::Folder(path));
            });
        }

        /// Writes what is new, on a thread for which the program waits before it ends.
        pub fn store(&mut self, ctx: &egui::Context, job: Job) {
            (self.is_busy, self.is_writing) = (true, true);
            let (tx, to) = (self.tx.clone(), ctx.clone());
            let work = move || send(&tx, &to, Msg::Stored(job.run()));
            if tmds_video::beside::beside(work).is_err() {
                let no = failed("this computer has no room for one more task: try again");
                send(&self.tx, ctx, Msg::Stored(Err(no)));
            }
        }

        /// As if the dialog had been closed with this file.
        #[cfg(test)]
        pub fn picked(&self, path: &Path) {
            let read = read(path.to_owned());
            self.tx.send(Msg::Save(Some(read))).expect("somebody waits");
        }

        /// As if the disk had taken what is new, or not.
        #[cfg(test)]
        pub fn has_stored(&self, done: Result<(), &str>) {
            let done = Msg::Stored(done.map_err(failed));
            self.tx.send(done).expect("somebody waits");
        }

        #[cfg(test)]
        pub fn picked_folder(&self, path: &Path) {
            let folder = Msg::Folder(Some(path.to_owned()));
            self.tx.send(folder).expect("somebody waits");
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use web_sys::js_sys::Uint8Array;

    use super::*;
    use crate::library::store;

    const LOST: &str = "your browser can't read the file any more. It may have been moved or changed: pick it again";

    pub async fn read(file: Source) -> Result<Picked, String> {
        let max = tmds_core::save::MAX_FILE_LEN;
        if file.size() > max as f64 {
            return Err("this file is far larger than any save of the game".into());
        }
        let bytes = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await;
        let bytes = Uint8Array::new(&bytes.map_err(|_| LOST.to_owned())?).to_vec();
        let age = store::now() as f64 - file.last_modified() / 1000.0;
        // A browser gives a file without a date the present one.
        let written = match age {
            a if a >= 600.0 => Written::LongAgo,
            a if a >= 0.0 => Written::JustNow,
            _ => Written::NoTelling,
        };
        Ok(Picked {
            name: file.name(),
            bytes,
            source: file,
            written,
            age: (age >= 0.0).then_some(age as u64),
            beside: Vec::new(),
        })
    }

    impl Files {
        /// Reads the picked file as it is now.
        pub fn read_again(&mut self, ctx: &egui::Context, file: &Source) {
            (self.is_busy, self.is_writing) = (true, true);
            let (tx, ctx, file) = (self.tx.clone(), ctx.clone(), file.clone());
            wasm_bindgen_futures::spawn_local(async move {
                let read = read(file).await;
                send(&tx, &ctx, Msg::Again(read));
            });
        }
    }
}

/// Why a file cannot be called this, whatever the system: it may go onto a card.
pub fn wrong_name(name: &str) -> Option<&'static str> {
    let never = |c: char| c.is_control() || "\\/:*?\"<>|".contains(c);
    let bare = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let is_a_device = matches!(&bare[..], "CON" | "PRN" | "AUX" | "NUL")
        || bare.len() == 4
            && (bare.starts_with("COM") || bare.starts_with("LPT"))
            && bare.ends_with(|c: char| c.is_ascii_digit());
    if name.trim().is_empty() {
        Some("Type a name for it.")
    } else if name.contains(never) {
        Some("A file's name can't have any of these: \\ / : * ? \" < > |")
    } else if is_a_device || name.ends_with(['.', ' ']) || name.starts_with(' ') {
        Some("A file can't be called this. Choose another name.")
    } else if name.len() > 120 {
        Some("This name is too long.")
    } else {
        None
    }
}

/// "3 days ago". There is no date in it, as nobody tells us a computer's time zone.
pub fn ago(seconds: u64) -> String {
    let (n, what) = match seconds {
        0..60 => return "less than a minute ago".to_owned(),
        60..3600 => (seconds / 60, "minute"),
        3600..172_800 => (seconds / 3600, "hour"),
        _ => (seconds / 86400, "day"),
    };
    format!("{n} {what}{} ago", if n == 1 { "" } else { "s" })
}

/// `game.sav` and `Game.nds` have one name, and would belong together.
pub fn is_called_like(name: &str, file: &str) -> bool {
    let bare = std::path::Path::new(file).file_stem().unwrap_or_default();
    let bare = bare.to_string_lossy().to_lowercase();
    let bare = bare.strip_suffix(".nds").unwrap_or(&bare);
    name.trim().to_lowercase() == bare
}

/// The person's clock, in seconds since 1970. A computer's time zone nobody tells us, so there it is UTC, as in the command line.
pub fn clock() -> i64 {
    let now = i64::try_from(crate::library::store::now()).unwrap_or(0);
    #[cfg(target_arch = "wasm32")]
    let now = now - web_sys::js_sys::Date::new_0().get_timezone_offset() as i64 * 60;
    now
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::super::CHANGED;
    use super::*;

    fn folder(test: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tmds-app-FOLDERNAME-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    /// What is there stays as it is, whatever goes wrong, and no error says where anything is.
    #[test]
    fn nothing_that_is_there_is_written_over() {
        let dir = folder("job");
        let mut i = crate::test_saves::Image::default();
        i.save(0, &crate::test_saves::Packed::race().pack());
        let save = i.build();
        let mine = dir.join("mine.sav");
        std::fs::write(&mine, &save).expect("a file");
        let job = |to_game: Option<&str>, to_save: &str| Job {
            game: to_game.map(|n| (dir.join(n), b"a game".to_vec())),
            save: Some(SaveJob {
                from: mine.clone(),
                was: save.clone(),
                put: None,
                to: dir.join(to_save),
            }),
        };
        let there = |name: &str| std::fs::read(dir.join(name)).ok();
        for (name, bytes) in [("a.sav", "x"), ("b.nds", "x"), ("c.dsv", "x")] {
            std::fs::write(dir.join(name), bytes).expect("a file");
        }
        for (game, to, why) in [
            (None, "a.sav", "There is a file of that name already"),
            (
                Some("b.nds"),
                "new.sav",
                "There is a file of that name already",
            ),
            (
                Some("a.nds"),
                "a.sav",
                "There is a file of that name already",
            ),
            (
                Some("c.nds"),
                "c.sav",
                "A save of that name is there already",
            ),
        ] {
            let no = job(game, to).run().expect_err("refused");
            assert!(
                no.why.starts_with(why) && !no.is_changed && !no.is_half,
                "{}",
                no.why
            );
        }
        assert_eq!(there("a.sav").as_deref(), Some(&b"x"[..]));
        assert_eq!(std::fs::read_dir(&dir).expect("the folder").count(), 4);

        // The save can't be written: then the game does not come either.
        let no = job(Some("d.nds"), "nowhere/d.sav")
            .run()
            .expect_err("there is no such folder");
        assert!(
            !no.is_half
                && no
                    .why
                    .starts_with("The copy of your save can't be written there"),
            "{}",
            no.why
        );
        assert!(there("d.nds").is_none() && !no.why.contains("FOLDERNAME"));
        assert_eq!(std::fs::read_dir(&dir).expect("the folder").count(), 4);

        // Until both are whole nothing has its name. Then somebody puts a game there: it stays, and the copy of the save is what is left.
        let ready = job(Some("d.nds"), "d.sav").prepare().expect("both");
        assert!(there("d.nds").is_none() && there("d.sav").is_none());
        std::fs::write(dir.join("d.nds"), "x").expect("a file");
        let no = ready.name().expect_err("it is there");
        assert!(no.is_half && !no.is_changed, "{}", no.why);
        assert_eq!(there("d.nds").as_deref(), Some(&b"x"[..]));
        assert_eq!(there("d.sav").as_ref(), Some(&save));
        // The other way round no game is there without its save.
        let ready = job(Some("g.nds"), "g.sav").prepare().expect("both");
        std::fs::write(dir.join("g.sav"), "x").expect("a file");
        assert!(!ready.name().expect_err("it is there").is_half);
        assert!(there("g.nds").is_none());
        assert_eq!(std::fs::read_dir(&dir).expect("the folder").count(), 7);
        let no = job(Some("nowhere/e.nds"), "e.sav")
            .run()
            .expect_err("there is no such folder");
        assert!(!no.is_half && there("e.sav").is_none());

        // Somebody plays on: neither of the two is made.
        std::fs::write(&mine, crate::test_saves::Image::default().build()).expect("a file");
        let no = job(Some("f.nds"), "f.sav").run().expect_err("another save");
        assert!(no.is_changed && no.why == CHANGED);
        assert!(there("f.nds").is_none() && there("f.sav").is_none());
        std::fs::remove_file(&mine).expect("a file");
        let no = job(None, "f.sav").run().expect_err("it is gone");
        assert!(no.why.starts_with("Reading the save file") && !no.why.contains("FOLDERNAME"));
        std::fs::write(&mine, &save).expect("a file");
        job(Some("f.nds"), "f.sav").run().expect("both");
        assert_eq!(
            (there("f.nds"), there("f.sav")),
            (Some(b"a game".to_vec()), Some(save.clone()))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// DeSmuME's save and that of another emulator beside each other: both are named, and how old they are.
    #[test]
    fn saves_of_one_name_are_found() {
        let dir = folder("beside");
        let put = |name: &str, hours: u64| {
            let path = dir.join(name);
            std::fs::write(&path, b"x").expect("a file");
            let date =
                std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600 + 60);
            let file = std::fs::File::options().write(true).open(&path);
            file.and_then(|f| f.set_modified(date)).expect("a date");
            path
        };
        let mine = put("Game.sav", 72);
        assert!(others(&mine).is_empty());
        put("game.dsv", 5);
        put("game 2.sav", 1);
        let of = |path: &std::path::Path| -> Vec<(String, String)> {
            let all = others(path).into_iter();
            all.map(|b| (b.name, ago(b.age.expect("a date")))).collect()
        };
        assert_eq!(of(&mine), [("game.dsv".into(), "5 hours ago".into())]);
        let other = [("Game.sav".into(), "3 days ago".into())];
        assert_eq!(of(&dir.join("game.dsv")), other);
        let long = put("Game.nds.sav", 24);
        assert_eq!(of(&long).len(), 2);
        let said = [0, 60, 3599, 3600, 172_799, 172_800].map(ago);
        let want = [
            "less than a minute ago",
            "1 minute ago",
            "59 minutes ago",
            "1 hour ago",
            "47 hours ago",
            "2 days ago",
        ];
        assert_eq!(said, want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_that_every_system_takes() {
        for good in [
            "trackmania-ds with my track",
            "a.b",
            "COMET",
            "com10",
            "\u{E9}lan",
        ] {
            assert_eq!(wrong_name(good), None, "{good}");
        }
        for bad in [
            "", "  ", "a/b", "my.sav:x", "a?", "a.", "a ", " a", "nul", "Com1", "lpt9.x", "a\u{7}",
        ] {
            assert!(wrong_name(bad).is_some(), "{bad:?}");
        }
        assert!(wrong_name(&"x".repeat(121)).is_some());
        for (name, file, is) in [
            ("Game", "game.sav", true),
            ("game", "GAME.nds.sav", true),
            ("game ", "game.dsv", true),
            ("game 2", "game.sav", false),
        ] {
            assert_eq!(is_called_like(name, file), is, "{name} {file}");
        }
    }
}
