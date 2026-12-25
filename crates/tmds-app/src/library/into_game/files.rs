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
}

impl Default for Files {
    fn default() -> Self {
        let (tx, rx) = channel();
        let is_busy = false;
        Self { tx, rx, is_busy }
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
        self.is_busy = false;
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

#[cfg(not(target_arch = "wasm32"))]
pub use here::{Job, NotStored, SaveJob, is_there, read};

#[cfg(not(target_arch = "wasm32"))]
mod here {
    use std::path::{Path, PathBuf};

    use tmds_files::{Left, NewFileError, OwnSave, StoreError, Written, saves_of, write_new};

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
        /// The copy of the game is there, and that of the save is not.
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
            source: path,
            written,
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

    impl Job {
        /// Everything that can be wrong is found before anything is written. The game comes first: it is the larger one, and without the save beside it nothing is lost.
        pub fn run(&self) -> Result<(), NotStored> {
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
            if let Some((to, bytes)) = game {
                let written = write_new(to, bytes, &|| Ok(()));
                written.map_err(|e| not_written(e, "the copy of your game"))?;
            }
            let Some((job, save)) = save else {
                return Ok(());
            };
            save.store(&job.to).map_err(|e| {
                let no = match e {
                    StoreError::NewFile(e) => not_written(e, "the copy of your save"),
                    StoreError::Changed => NotStored {
                        is_changed: true,
                        ..failed(CHANGED)
                    },
                    e => failed(&e.to_string()),
                };
                NotStored {
                    is_half: game.is_some(),
                    ..no
                }
            })
        }
    }

    fn not_written(e: NewFileError, what: &str) -> NotStored {
        match e {
            NewFileError::NoGood { why, left } => {
                let left = match left {
                    Left::Emptied => "An empty file of that name is left. You can delete it.",
                    Left::Full => "The file of that name is no good: don't use it, delete it.",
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

        /// Writes what is new.
        pub fn store(&mut self, ctx: &egui::Context, job: Job) {
            self.is_busy = true;
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || send(&tx, &ctx, Msg::Stored(job.run())));
        }

        /// As if the dialog had been closed with this file.
        #[cfg(test)]
        pub fn picked(&self, path: &Path) {
            let read = read(path.to_owned());
            self.tx.send(Msg::Save(Some(read))).expect("somebody waits");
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
        })
    }

    impl Files {
        /// Reads the picked file as it is now.
        pub fn read_again(&mut self, ctx: &egui::Context, file: &Source) {
            self.is_busy = true;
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

        // The save can't be written, after the game was.
        let no = job(Some("d.nds"), "nowhere/d.sav")
            .run()
            .expect_err("there is no such folder");
        assert!(
            no.is_half
                && no
                    .why
                    .starts_with("The copy of your save can't be written there"),
            "{}",
            no.why
        );
        assert!(there("d.nds").is_some() && !no.why.contains("FOLDERNAME"));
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
