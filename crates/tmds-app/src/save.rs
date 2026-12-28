//! Saving something the app made (a picture, a sound) as a file of the user's.
//!
//! - Native: the save dialog and the writing run on a worker thread, as opening a file does ([`crate::loader`]).
//! - Web: the browser downloads the bytes from this page's own memory. Nothing is sent anywhere.
//! - Tests: the file is kept in [`Saver::saved`], so that no test opens a dialog.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;

/// What kind of file it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The game's own format, with our block behind it.
    Ghost,
    Png,
    Wav,
    Zip,
    /// A table for a spreadsheet.
    Csv,
    /// A 3D model.
    Model,
    /// A track that somebody has built, for others.
    Track,
    /// The tries of a training.
    Pack,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Ghost => "ghost",
            Self::Png => "png",
            Self::Wav => "wav",
            Self::Zip => "zip",
            Self::Csv => "csv",
            Self::Model => "glb",
            Self::Track => "tmdstrack",
            Self::Pack => "ghostpack",
        }
    }

    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    fn label(self) -> &'static str {
        match self {
            Self::Ghost => "Ghost of TrackMania DS",
            Self::Png => "PNG picture",
            Self::Wav => "WAV sound",
            Self::Zip => "Library of the toolkit",
            Self::Csv => "Table (CSV)",
            Self::Model => "3D model (glTF)",
            Self::Track => "Track of TMDS Studio",
            Self::Pack => "Training of the toolkit",
        }
    }

    #[cfg(all(not(test), target_arch = "wasm32"))]
    fn mime(self) -> &'static str {
        match self {
            Self::Ghost => "application/octet-stream",
            Self::Png => "image/png",
            Self::Wav => "audio/wav",
            Self::Zip => "application/zip",
            Self::Csv => "text/csv",
            Self::Model => "model/gltf-binary",
            // As JSON some phones would show it instead of storing it.
            Self::Track | Self::Pack => "application/octet-stream",
        }
    }
}

/// What the worker thread reports. `Ok(None)`: the user changed their mind.
#[cfg(not(target_arch = "wasm32"))]
type Outcome = Result<Option<String>, String>;

/// How the worker thread reports.
#[cfg(not(target_arch = "wasm32"))]
struct Channel(Sender<Outcome>, Receiver<Outcome>);

#[cfg(not(target_arch = "wasm32"))]
impl Default for Channel {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self(tx, rx)
    }
}

#[derive(Default)]
pub struct Saver {
    #[cfg(not(target_arch = "wasm32"))]
    channel: Channel,
    /// A dialog is open or a file is being written.
    busy: bool,
    message: Option<Result<String, String>>,
    /// That message is on its way to the others of the app.
    is_told: bool,
    #[cfg(test)]
    pub saved: Vec<(String, Vec<u8>)>,
    /// As with a real dialog: nothing comes back before [`Saver::answers`].
    #[cfg(test)]
    pub asks: bool,
}

impl Saver {
    /// Saves `bytes`, asking the user where (in a browser: into its downloads). `name` is without the extension.
    pub fn start(&mut self, ctx: &egui::Context, name: &str, kind: Kind, bytes: Vec<u8>) {
        let name = match kind {
            // No name of the game's or of a person: we have made it, with spaces.
            Kind::Zip => name.to_owned(),
            Kind::Ghost
            | Kind::Png
            | Kind::Wav
            | Kind::Csv
            | Kind::Model
            | Kind::Track
            | Kind::Pack => safe_name(name),
        };
        let file = format!("{name}.{}", kind.extension());
        (self.message, self.is_told) = (None, false);
        self.deliver(ctx, file, kind, bytes);
    }

    #[cfg(test)]
    fn deliver(&mut self, _ctx: &egui::Context, file: String, _kind: Kind, bytes: Vec<u8>) {
        self.busy = self.asks;
        self.message = (!self.asks).then(|| Ok(format!("Saved as {file}.")));
        self.saved.push((file, bytes));
    }

    /// What somebody has done with the dialog. `None`: closed it.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn answers(&mut self, saved_as: Option<&str>) {
        let told = self.channel.0.send(Ok(saved_as.map(str::to_owned)));
        told.expect("somebody waits");
    }

    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    fn deliver(&mut self, ctx: &egui::Context, file: String, kind: Kind, bytes: Vec<u8>) {
        self.busy = true;
        let (tx, ctx) = (self.channel.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .set_file_name(file)
                .add_filter(kind.label(), &[kind.extension()])
                .save_file();
            let outcome = path.map(|p| write(&p, &bytes)).transpose();
            // The receiver lives as long as the view; a failed send means it is gone.
            let _ = tx.send(outcome);
            ctx.request_repaint();
        });
    }

    #[cfg(all(not(test), target_arch = "wasm32"))]
    fn deliver(&mut self, _ctx: &egui::Context, file: String, kind: Kind, bytes: Vec<u8>) {
        self.message = Some(match web::download(&file, kind.mime(), &bytes) {
            // What has no original elsewhere. The download can still be called off, and nobody tells us.
            Ok(()) if matches!(kind, Kind::Ghost | Kind::Zip) => Ok(format!(
                "Your browser is downloading {file}. Check that it arrived."
            )),
            Ok(()) => Ok(format!("Your browser is downloading {file}.")),
            Err(e) => Err(format!("The browser did not take the file: {e:?}")),
        });
    }

    /// Something could not even be made into a file.
    pub fn fail(&mut self, why: String) {
        (self.message, self.is_told) = (Some(Err(why)), false);
    }

    /// Forgets the last message: it was about something else.
    pub fn clear(&mut self) {
        self.message = None;
    }

    /// Forgets the last file as well: a browser holds it for its download.
    pub fn forget(&mut self) {
        self.message = None;
        #[cfg(all(not(test), target_arch = "wasm32"))]
        web::forget();
    }

    /// Whether a dialog is open or a file is being written.
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// What became of the last file, once. The text can have the name in it that somebody has typed.
    pub fn take_message(&mut self) -> Option<Result<String, String>> {
        self.poll();
        self.message.take()
    }

    /// Whether there is good news of the last file: it is written, or the browser has begun with it.
    pub fn went_well(&self) -> bool {
        matches!(self.message, Some(Ok(_)))
    }

    /// Whether the last file has arrived where it was to go, for certain: a browser only says that a download has begun.
    pub fn is_saved(&self) -> bool {
        !cfg!(target_arch = "wasm32") && matches!(self.message, Some(Ok(_)))
    }

    /// Takes notice of what the worker thread reports. The button does it as well.
    pub fn poll(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        while let Ok(outcome) = self.channel.1.try_recv() {
            self.busy = false;
            self.message = outcome
                .map(|p| p.map(|p| format!("Saved as {p}.")))
                .transpose();
        }
    }

    /// The button. Returns whether it was clicked.
    pub fn button(&mut self, ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
        self.poll();
        ui.add_enabled(enabled && !self.busy, egui::Button::new(text))
            .clicked()
    }

    /// Gives what became of the last file to the app, which says it where all messages are: below a button it would push away what comes after that.
    pub fn tell(&mut self, ctx: &egui::Context) {
        self.poll();
        let Some(message) = &self.message else {
            self.is_told = false;
            return;
        };
        if !std::mem::replace(&mut self.is_told, true) {
            let message = message.clone();
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<Vec<Result<String, String>>>(told_id())
                    .push(message);
            });
            ctx.request_repaint();
        }
    }

    /// What became of the last file, if there is anything to say.
    pub fn show_message(&self, ui: &mut egui::Ui) {
        match &self.message {
            Some(Ok(text)) => {
                ui.weak(text);
            }
            Some(Err(text)) => {
                ui.colored_label(ui.visuals().error_fg_color, text);
            }
            None => {}
        }
    }
}

fn told_id() -> egui::Id {
    egui::Id::unique("what became of files")
}

/// What pages have told with [`Saver::tell`].
pub fn take_told(ctx: &egui::Context) -> Vec<Result<String, String>> {
    ctx.data_mut(|d| d.remove_temp(told_id()))
        .unwrap_or_default()
}

/// Letters, digits, `-` and `_`; everything else becomes `_`, so that every system takes the name.
fn safe_name(name: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let name: String = name
        .chars()
        .map(|c| if safe(c) { c } else { '_' })
        .collect();
    if name.is_empty() {
        "file".to_owned()
    } else {
        name
    }
}

/// Writes the file and gives back its name, without the folders, which can hold the user's.
#[cfg(not(target_arch = "wasm32"))]
fn write(path: &std::path::Path, bytes: &[u8]) -> Result<String, String> {
    use std::io::Write as _;
    let shown = path
        .file_name()
        .map_or_else(|| "The file".into(), |n| n.to_string_lossy().into_owned());
    // The dialog has asked, and somebody has said yes: to a name, and not to losing their game.
    if let Err(why) = tmds_rpc::never_over(path, &[]) {
        return Err(format!(
            "{shown} was not touched: {why}. Choose another name"
        ));
    }
    match replace(path, |f| f.write_all(bytes)) {
        Ok(()) => Ok(shown),
        Err(e) => Err(format!("{shown} could not be written: {e}")),
    }
}

/// Fills a new file beside `path`, then gives it that name. If anything fails (a full disk), what was there stays as it is,
/// and nothing else is left behind.
#[cfg(not(target_arch = "wasm32"))]
fn replace(
    path: &std::path::Path,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let unique = now.map_or(0, |d| d.as_nanos());
    let mut part = std::ffi::OsString::from(".");
    part.push(name);
    part.push(format!(".{}-{unique}.part", std::process::id()));
    let part = path.with_file_name(part);
    // Never one that is there already: it would not be ours to remove.
    let mut file = std::fs::File::create_new(&part)?;
    let filled = fill(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let done = filled.and_then(|()| std::fs::rename(&part, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

#[cfg(all(not(test), target_arch = "wasm32"))]
pub use web::{Download, blob, hand_over};

#[cfg(all(not(test), target_arch = "wasm32"))]
mod web {
    use std::cell::RefCell;

    use wasm_bindgen::{JsCast as _, JsValue};
    use web_sys::js_sys::{Array, Uint8Array};
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

    thread_local! {
        /// The last download's address. The browser may still read from it after the click, so it is let go of when the
        /// next file is saved.
        static LAST: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    /// Lets go of the last file.
    pub fn forget() {
        if let Some(old) = LAST.with(|l| l.borrow_mut().take()) {
            let _ = Url::revoke_object_url(&old);
        }
    }

    /// Has the browser download `bytes` as a file: a link to them is made and clicked.
    pub fn download(file: &str, mime: &str, bytes: &[u8]) -> Result<(), JsValue> {
        let url = Url::create_object_url_with_blob(&blob_of(bytes, mime)?)?;
        if let Some(old) = LAST.with(|l| l.borrow_mut().replace(url.clone())) {
            let _ = Url::revoke_object_url(&old);
        }
        click(file, &url)
    }

    /// The same for a file of a program that is not this one: no browser knows what it is.
    ///
    /// # Errors
    /// In words: the browser does not take it.
    pub fn hand_over(file: &str, bytes: &[u8]) -> Result<(), String> {
        let done = download(file, "application/octet-stream", bytes);
        done.map_err(|e| format!("the browser did not take the file: {e:?}"))
    }

    fn blob_of(bytes: &[u8], mime: &str) -> Result<Blob, JsValue> {
        let parts = Array::new();
        parts.push(&Uint8Array::from(bytes));
        let options = BlobPropertyBag::new();
        options.set_type(mime);
        Blob::new_with_u8_array_sequence_and_options(&parts, &options)
    }

    /// Bytes in the browser's hands.
    pub fn blob(bytes: &[u8], mime: &str) -> Result<Blob, String> {
        blob_of(bytes, mime).map_err(|e| format!("{e:?}"))
    }

    /// A file that the browser holds already, such as a film. It can be read for as long as this lives, however often it is downloaded.
    pub struct Download {
        name: String,
        url: String,
    }

    impl Download {
        pub fn new(name: &str, blob: &Blob) -> Result<Self, String> {
            let url = Url::create_object_url_with_blob(blob).map_err(|e| format!("{e:?}"))?;
            Ok(Self {
                name: name.to_owned(),
                url,
            })
        }

        pub fn begin(&self) -> Result<(), String> {
            click(&self.name, &self.url).map_err(|e| format!("{e:?}"))
        }
    }

    impl Drop for Download {
        fn drop(&mut self) {
            let _ = Url::revoke_object_url(&self.url);
        }
    }

    /// Clicks on a link to it.
    fn click(file: &str, url: &str) -> Result<(), JsValue> {
        let document = web_sys::window().and_then(|w| w.document());
        let link = document.ok_or("no document")?.create_element("a")?;
        let link: HtmlAnchorElement = link.dyn_into().map_err(JsValue::from)?;
        link.set_href(url);
        link.set_download(file);
        link.click();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_suit_every_system() {
        assert_eq!(
            safe_name("FrontEnd/Screen/A b:..\\c"),
            "FrontEnd_Screen_A_b____c"
        );
        assert_eq!(safe_name(""), "file");
        assert_eq!(safe_name("menu-1_a"), "menu-1_a");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_file_that_cannot_be_written_is_an_error_with_its_name() {
        let dir = std::env::temp_dir().join(format!("tmds-app-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let good = dir.join("a.png");
        let written = write(&good, b"abc");
        let bytes = std::fs::read(&good);
        // A folder that does not exist.
        let bad = write(&dir.join("none").join("a.png"), b"abc");
        std::fs::remove_dir_all(&dir).expect("removed");
        assert_eq!(written, Ok("a.png".to_owned()));
        assert_eq!(bytes.expect("the file"), b"abc");
        let error = bad.expect_err("no such folder");
        assert!(error.contains("could not be written"), "{error}");
        assert!(error.starts_with("a.png"), "{error}");
        assert!(!error.contains("tmds-app-save"), "its folder: {error}");
    }

    /// The dialog asks before it replaces a file, and whoever is quick says yes.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_yes_in_the_dialog_does_not_cost_a_game_or_a_save() {
        let dir = std::env::temp_dir().join(format!("tmds-app-never-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let mut game = vec![7; 0x4000];
        game[0x15c..0x15e].copy_from_slice(&0xcf56_u16.to_le_bytes());
        for (name, bytes, said) in [
            ("mine.nds", &b"any game"[..], "a DS game is there"),
            ("mine.png", &game, "a DS game is there"),
            ("mine.sav", b"any save", "a save is there"),
            ("mine.ghost", &[0xff; 0x10000], "a save is there"),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).expect("writes");
            let e = write(&path, b"new").expect_err("not over this");
            assert!(e.starts_with(name) && e.contains(said), "{e}");
            assert!(!e.contains("tmds-app-never"), "its folder: {e}");
            assert!(std::fs::read(&path).expect("there") == bytes, "{name}");
        }
        let files = std::fs::read_dir(&dir).expect("the folder").count();
        std::fs::remove_dir_all(&dir).expect("removed");
        assert_eq!(files, 4, "nothing half done is left");
    }

    /// A disk that is full in the middle of it costs nobody the file that was there.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_failed_save_leaves_the_old_file() {
        use std::io::Write as _;
        let dir = std::env::temp_dir().join(format!("tmds-app-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let names = || {
            let files = std::fs::read_dir(&dir).expect("the folder");
            let names = files.map(|f| f.expect("a file").file_name().into_string());
            names.collect::<Result<Vec<_>, _>>().expect("names")
        };
        let path = dir.join("a.wav");
        let first = write(&path, b"old");
        let full = replace(&path, |f| {
            f.write_all(b"ne")?;
            Err(std::io::ErrorKind::StorageFull.into())
        });
        let after_full = (std::fs::read(&path), names());
        let second = write(&path, b"new");
        let after_second = (std::fs::read(&path), names());
        // A folder is in the way of the name.
        let folder = dir.join("b.wav");
        std::fs::create_dir(&folder).expect("a folder");
        let blocked = write(&folder, b"x");
        let after_blocked = names().len();
        std::fs::remove_dir_all(&dir).expect("removed");
        assert!(first.is_ok() && second.is_ok());
        assert_eq!(
            full.expect_err("full").kind(),
            std::io::ErrorKind::StorageFull
        );
        assert_eq!(after_full.0.expect("still there"), b"old");
        assert_eq!(after_full.1, ["a.wav"], "nothing else is left");
        assert_eq!(after_second.0.expect("there"), b"new");
        assert_eq!(after_second.1, ["a.wav"]);
        assert!(blocked.is_err());
        assert_eq!(after_blocked, 2);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_dialog_that_is_closed_says_nothing() {
        let mut w = crate::test_ui::Window::new(None, [400, 200]);
        let mut s = Saver {
            busy: true,
            ..Saver::default()
        };
        for (outcome, said) in [
            (Ok(None), ""),
            (Ok(Some("x.png".to_owned())), "Saved as x.png."),
            (Err("no room".to_owned()), "no room"),
        ] {
            s.busy = true;
            s.channel.0.send(outcome).expect("sent");
            w.frame(Vec::new(), |ui| {
                s.button(ui, "Save", true);
                s.show_message(ui);
            });
            assert!(!s.busy);
            assert_eq!(w.text.trim(), format!("Save\n{said}").trim());
        }
    }
}
