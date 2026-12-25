//! Getting file bytes into the app without freezing the UI.
//!
//! - Native: the file dialog and the reading run on worker threads; what they have comes back through a channel.
//! - Web: the browser's dialog and the reading of its `File` are futures run with `spawn_local`; they report through the same
//!   channel.
//!
//! Files are read **one at a time**, in the order in which they were asked for, and not at all when they are larger than
//! [`MAX_FILE_LEN`]. Then the SHA-1 is computed on the UI thread in slices of a few milliseconds per frame ([`Loader::poll`]), the
//! same way on both platforms, so a 32 MiB file never blocks a frame.
//!
//! Files are only read locally. Nothing is uploaded anywhere. A file can be a save, whose name and folder can be personal:
//! neither is in anything this module reports or logs. The name goes with the bytes ([`LoadedFile`]), for the ROM and single
//! files of the game.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use web_time::{Duration, Instant};

use crate::data_source::LoadedFile;

/// Larger files are refused unread (save.md §8): twice the supported ROM's size.
pub const MAX_FILE_LEN: u64 = tmds_core::save::MAX_FILE_LEN as u64;
const _: () = assert!(tmds_core::rom::SUPPORTED_SIZE as u64 <= MAX_FILE_LEN);

/// How long a file that begins like this may be: a library that was exported can hold more than a game.
fn limit_for(head: &[u8]) -> u64 {
    if crate::library::bundle::is_one(head) {
        crate::library::bundle::MAX_LEN
    } else {
        MAX_FILE_LEN
    }
}

/// Hash work done per frame before yielding back to the UI.
const HASH_BUDGET: Duration = Duration::from_millis(8);
/// Bytes hashed between budget checks.
const HASH_SLICE: usize = 256 * 1024;

/// Where a file's bytes come from.
#[cfg(not(target_arch = "wasm32"))]
type Source = std::path::PathBuf;
#[cfg(target_arch = "wasm32")]
type Source = web_sys::File;

/// A file that somebody wants to open, numbered in the order of asking.
struct Request {
    number: u64,
    source: Source,
}

enum Msg {
    /// The file dialog was closed, with a file or without.
    Picked(Option<Source>),
    /// What came of reading a request's file.
    Read {
        number: u64,
        read: Result<(String, Vec<u8>), String>,
        read_time: Duration,
    },
}

/// Timings of the last finished load, shown in the status bar.
#[derive(Clone, Copy, Debug)]
pub struct LoadTimings {
    pub size: usize,
    /// From the start of the read (after the dialog closed) until the bytes arrived.
    pub read: Duration,
    /// Wall time of the sliced SHA-1, across frames.
    pub hash: Duration,
}

struct HashJob {
    number: u64,
    name: String,
    bytes: Vec<u8>,
    pos: usize,
    hasher: sha1_smol::Sha1,
    read_time: Duration,
    started: Instant,
    /// It is a 3D model, and it is on the screen that it is being opened: that takes up to a second, in which nothing moves.
    opens_a_model: bool,
}

/// What [`Loader::poll`] produced this frame.
pub enum LoadEvent {
    Done {
        file: LoadedFile,
        timings: LoadTimings,
        /// Which request it was; see [`Loader::next_number`].
        number: u64,
    },
    /// Why a file could not be read. Names no file.
    Failed(String),
}

pub struct Loader {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// The file dialog is open.
    picking: bool,
    next_number: u64,
    waiting: VecDeque<Request>,
    /// The request whose file is being read.
    reading: Option<u64>,
    hashing: Option<HashJob>,
}

impl Default for Loader {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            picking: false,
            next_number: 0,
            waiting: VecDeque::new(),
            reading: None,
            hashing: None,
        }
    }
}

impl Loader {
    /// A human-readable progress line while busy.
    pub fn progress(&self) -> Option<String> {
        const READING: &str = "Reading the file…";
        if self.hashing.as_ref().is_some_and(|job| job.opens_a_model) {
            Some("Opening the 3D model\u{2026}".to_owned())
        } else if let Some(job) = &self.hashing {
            let pct = if job.bytes.is_empty() {
                100.0
            } else {
                job.pos as f64 * 100.0 / job.bytes.len() as f64
            };
            Some(format!("{READING} ({pct:.0}%)"))
        } else if self.is_busy() {
            Some(READING.to_owned())
        } else {
            None
        }
    }

    pub fn is_busy(&self) -> bool {
        self.picking || self.reading.is_some() || self.hashing.is_some() || !self.waiting.is_empty()
    }

    /// The number the next request will get: all that were made until now have a lower one.
    pub fn next_number(&self) -> u64 {
        self.next_number
    }

    /// Whether there is a read that [`Loader::cancel`] would give up. The file dialog has a button of its own for that.
    pub fn can_cancel(&self) -> bool {
        self.reading.is_some() || self.hashing.is_some()
    }

    /// Gives up the file that is being read, and goes on with the next one. A read can take for ever, as from a network drive
    /// that is gone, and nothing can stop it: its thread stays behind, and what still comes of it is dropped.
    pub fn cancel(&mut self, ctx: &egui::Context) {
        self.reading = None;
        self.hashing = None;
        self.read_next(ctx);
    }

    /// Show the platform's file picker and load the chosen file.
    pub fn pick_file(&mut self, ctx: &egui::Context) {
        self.picking = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());

        // A test must not open a window of the system: it goes on with [`Loader::picked`].
        #[cfg(test)]
        drop((tx, ctx));

        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        std::thread::spawn(move || {
            send(&tx, &ctx, Msg::Picked(rfd::FileDialog::new().pick_file()));
        });

        // Not rfd's own reading: it waits for ever when the browser cannot read the file.
        #[cfg(all(not(test), target_arch = "wasm32"))]
        wasm_bindgen_futures::spawn_local(async move {
            let file = rfd::AsyncFileDialog::new().pick_file().await;
            send(&tx, &ctx, Msg::Picked(file.map(|f| f.inner().clone())));
        });
    }

    /// Load a file dropped on the window.
    pub fn load_dropped(&mut self, ctx: &egui::Context, file: &egui::DroppedFileHandle) {
        #[cfg(not(target_arch = "wasm32"))]
        self.request(ctx, file.path().to_owned());
        #[cfg(target_arch = "wasm32")]
        if let Some(file) = file.web_file() {
            self.request(ctx, file.clone());
        }
    }

    fn request(&mut self, ctx: &egui::Context, source: Source) {
        let number = self.next_number;
        self.next_number += 1;
        self.waiting.push_back(Request { number, source });
        self.read_next(ctx);
    }

    /// Starts reading the next file, if none is being read or hashed.
    fn read_next(&mut self, ctx: &egui::Context) {
        if self.reading.is_some() || self.hashing.is_some() {
            return;
        }
        let Some(Request { number, source }) = self.waiting.pop_front() else {
            return;
        };
        self.reading = Some(number);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());

        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let start = Instant::now();
            let read = read_path(&source, limit_for);
            let read_time = start.elapsed();
            let msg = Msg::Read {
                number,
                read,
                read_time,
            };
            send(&tx, &ctx, msg);
        });

        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let start = Instant::now();
            let read = read_file(&source).await;
            let read_time = start.elapsed();
            let msg = Msg::Read {
                number,
                read,
                read_time,
            };
            send(&tx, &ctx, msg);
        });
    }

    /// Call once per frame. Advances hashing by one time slice and returns a finished load, in the order of the requests.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<LoadEvent> {
        let mut event = None;
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Picked(source) => {
                    self.picking = false;
                    if let Some(source) = source {
                        self.request(ctx, source);
                    }
                }
                // Of a read that was cancelled.
                Msg::Read { number, .. } if self.reading != Some(number) => {}
                Msg::Read {
                    number,
                    read,
                    read_time,
                } => {
                    self.reading = None;
                    match read {
                        Ok((name, bytes)) => {
                            self.hashing = Some(HashJob {
                                number,
                                name,
                                bytes,
                                pos: 0,
                                hasher: sha1_smol::Sha1::new(),
                                read_time,
                                started: Instant::now(),
                                opens_a_model: false,
                            });
                        }
                        Err(reason) => event = Some(LoadEvent::Failed(reason)),
                    }
                }
            }
        }
        if event.is_none() {
            event = self.hash_on(ctx);
        }
        self.read_next(ctx);
        event
    }

    /// Hashes for one time slice; the file, when that was the last of it.
    fn hash_on(&mut self, ctx: &egui::Context) -> Option<LoadEvent> {
        let mut job = self.hashing.take()?;
        let frame_start = Instant::now();
        while job.pos < job.bytes.len() && frame_start.elapsed() < HASH_BUDGET {
            let end = job.bytes.len().min(job.pos + HASH_SLICE);
            if let Some(slice) = job.bytes.get(job.pos..end) {
                job.hasher.update(slice);
            }
            job.pos = end;
        }
        if job.pos < job.bytes.len() {
            self.hashing = Some(job);
            ctx.request_repaint();
            return None;
        }
        if LoadedFile::is_model(&job.bytes) && !job.opens_a_model {
            job.opens_a_model = true;
            self.hashing = Some(job);
            ctx.request_repaint();
            return None;
        }
        let timings = LoadTimings {
            size: job.bytes.len(),
            read: job.read_time,
            hash: job.started.elapsed(),
        };
        let sha1 = job.hasher.digest().to_string();
        let file = LoadedFile::new(job.name, job.bytes, sha1);
        // Whoever needs it finds it there.
        let _ = file.open_model();
        Some(LoadEvent::Done {
            file,
            timings,
            number: job.number,
        })
    }
}

fn send(tx: &Sender<Msg>, ctx: &egui::Context, msg: Msg) {
    // The receiver lives as long as the app; a failed send means the app is shutting down.
    let _ = tx.send(msg);
    ctx.request_repaint();
}

fn too_large(max: u64) -> String {
    format!(
        "it is larger than {} MiB, and nothing that the toolkit opens is.",
        max >> 20
    )
}

/// The file's own name and its bytes. The errors are the system's, which name no file.
#[cfg(not(target_arch = "wasm32"))]
fn read_path(
    path: &std::path::Path,
    limit_for: impl Fn(&[u8]) -> u64,
) -> Result<(String, Vec<u8>), String> {
    use std::io::Read as _;
    let name = path
        .file_name()
        .map_or_else(|| "file".to_owned(), |n| n.to_string_lossy().into_owned());
    let said = |e: std::io::Error| e.to_string();
    let mut file = std::fs::File::open(path).map_err(said)?;
    let len = file.metadata().map_err(said)?.len();
    let mut head = Vec::new();
    let mut begins = file.by_ref().take(crate::library::bundle::HEAD as u64);
    begins.read_to_end(&mut head).map_err(said)?;
    let max = limit_for(&head);
    let whole = std::io::Cursor::new(head).chain(file);
    Ok((name, read_capped(whole, len, max)?))
}

/// Everything in `file`, which is `len` bytes long, as its folder says. Nothing is read when that is more than `max`.
#[cfg(not(target_arch = "wasm32"))]
fn read_capped(file: impl std::io::Read, len: u64, max: u64) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    if len > max {
        return Err(too_large(max));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    // It can have grown since, and not everything with a name has a size.
    let read = file.take(max + 1).read_to_end(&mut bytes);
    read.map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err(too_large(max));
    }
    Ok(bytes)
}

/// The same for the browser's file.
#[cfg(target_arch = "wasm32")]
async fn read_file(file: &web_sys::File) -> Result<(String, Vec<u8>), String> {
    const LOST: &str =
        "the browser cannot read it. It may have been moved or changed; choose it again.";
    if file.size() > MAX_FILE_LEN as f64 {
        let head = file.slice_with_i32_and_i32(0, crate::library::bundle::HEAD as i32);
        let head = head.map_err(|_| LOST.to_owned())?.array_buffer();
        let head = wasm_bindgen_futures::JsFuture::from(head).await;
        let head = web_sys::js_sys::Uint8Array::new(&head.map_err(|_| LOST.to_owned())?);
        let max = limit_for(&head.to_vec());
        if file.size() > max as f64 {
            return Err(too_large(max));
        }
    }
    let buffer = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await;
    let buffer = buffer.map_err(|_| LOST.to_owned())?;
    let bytes = web_sys::js_sys::Uint8Array::new(&buffer).to_vec();
    Ok((file.name(), bytes))
}

/// Native only: load a path given on the command line (used for quick manual testing).
#[cfg(not(target_arch = "wasm32"))]
impl Loader {
    pub fn load_path(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        self.request(ctx, path);
    }

    /// Asks for a file whose reading does not end by itself: [`Loader::reply`] does that.
    #[cfg(test)]
    pub fn stuck(&mut self) -> u64 {
        assert!(!self.is_busy());
        self.reading = Some(self.next_number);
        self.next_number += 1;
        self.next_number - 1
    }

    #[cfg(test)]
    pub fn reply(&self, ctx: &egui::Context, number: u64, read: Result<Vec<u8>, String>) {
        let msg = Msg::Read {
            number,
            read: read.map(|bytes| ("late".to_owned(), bytes)),
            read_time: Duration::ZERO,
        };
        send(&self.tx, ctx, msg);
    }

    /// As if the file dialog had been closed with this file: from its thread, through the channel.
    #[cfg(test)]
    pub fn picked(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        self.picking = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || send(&tx, &ctx, Msg::Picked(Some(path))));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::data_source::DataSource as _;

    /// Polls until nothing is left to do: names and lengths of what came, or the reason, each with its request's number.
    fn run(loader: &mut Loader) -> Vec<(String, u64)> {
        let ctx = egui::Context::default();
        let mut got = Vec::new();
        for _ in 0..20_000 {
            // Never more than one file in memory.
            assert!(loader.reading.is_none() || loader.hashing.is_none());
            match loader.poll(&ctx) {
                Some(LoadEvent::Done {
                    file,
                    timings,
                    number,
                }) => {
                    assert_eq!(timings.size, file.bytes().len());
                    let sha1 = sha1_smol::Sha1::from(file.bytes()).digest().to_string();
                    assert_eq!(file.sha1_hex(), sha1);
                    got.push((format!("{} {}", file.label(), file.bytes().len()), number));
                }
                Some(LoadEvent::Failed(reason)) => got.push((reason, u64::MAX)),
                None if !loader.is_busy() => return got,
                None => std::thread::sleep(Duration::from_micros(200)),
            }
        }
        panic!("never finishes")
    }

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(label: &str) -> Self {
            let name = format!("tmds-app-FOLDERNAME-{label}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&path).expect("a folder");
            Self(path)
        }

        fn file(&self, name: &str, len: usize) -> std::path::PathBuf {
            let path = self.0.join(name);
            let bytes: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            std::fs::write(&path, bytes).expect("writes");
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Whatever their sizes, and however they come: dialog, drop or command line.
    #[test]
    fn files_arrive_one_at_a_time_in_the_order_of_asking() {
        let dir = Folder::new("order");
        let ctx = egui::Context::default();
        let mut loader = Loader::default();
        // Several slices, a small one, an empty one, one that is not there.
        loader.load_path(&ctx, dir.file("a", HASH_SLICE * 9 + 17));
        assert_eq!(loader.next_number(), 1);
        loader.load_path(&ctx, dir.file("b", 5));
        loader.load_path(&ctx, dir.0.join("not there"));
        loader.load_path(&ctx, dir.file("c", 0));
        assert_eq!(loader.next_number(), 4);
        assert!(loader.is_busy() && loader.reading == Some(0));
        let got = run(&mut loader);
        let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
        let a = format!("a {}", HASH_SLICE * 9 + 17);
        assert_eq!([names[0], names[1], names[3]], [a.as_str(), "b 5", "c 0"]);
        assert_eq!([got[0].1, got[1].1, got[3].1], [0, 1, 3]);
        assert!(!names[2].contains("not there") && !names[2].contains("FOLDERNAME"));

        loader.picked(&ctx, dir.file("d", 9));
        assert!(loader.is_busy(), "the dialog is open");
        assert_eq!(run(&mut loader), [("d 9".to_owned(), 4)]);
        // A dialog that is closed without a file.
        loader.picking = true;
        send(&loader.tx, &ctx, Msg::Picked(None));
        assert_eq!(run(&mut loader), []);
    }

    #[test]
    fn progress_names_no_file() {
        let dir = Folder::new("progress");
        let ctx = egui::Context::default();
        let mut loader = Loader::default();
        assert_eq!(loader.progress(), None);
        loader.load_path(&ctx, dir.file("personal", 10));
        assert_eq!(loader.progress().as_deref(), Some("Reading the file…"));
        while loader.hashing.is_none() {
            if let Ok(Msg::Read {
                read: Ok((name, bytes)),
                read_time,
                ..
            }) = loader.rx.try_recv()
            {
                loader.hashing = Some(HashJob {
                    number: 0,
                    name,
                    bytes,
                    pos: 5,
                    hasher: sha1_smol::Sha1::new(),
                    read_time,
                    started: Instant::now(),
                    opens_a_model: false,
                });
            }
        }
        assert_eq!(
            loader.progress().as_deref(),
            Some("Reading the file… (50%)")
        );
    }

    /// Opening it takes a while, and that is said first.
    #[test]
    fn a_3d_model_is_opened_with_a_word_about_it() {
        let ctx = egui::Context::default();
        let bytes = crate::model_view::made_up_glb();
        let mut loader = Loader::default();
        let number = loader.stuck();
        loader.reply(&ctx, number, Ok(bytes.clone()));
        assert!(loader.poll(&ctx).is_none());
        let said = loader.progress().expect("a word");
        assert!(said.starts_with("Opening the 3D model"), "{said}");
        let Some(LoadEvent::Done { file, .. }) = loader.poll(&ctx) else {
            panic!("it is there");
        };
        let model = file.model().expect("opened");
        assert!(Rc::ptr_eq(&model, &file.model().expect("the same")));
        assert!(!loader.is_busy());
    }

    /// Whether the file that was given up comes late, fails late or never comes.
    #[test]
    fn a_cancelled_read_is_dropped_and_the_next_file_opens() {
        let dir = Folder::new("cancel");
        let ctx = egui::Context::default();
        for late in [None, Some(Ok(vec![1; 9])), Some(Err("gone".to_owned()))] {
            let mut loader = Loader::default();
            assert!(!loader.can_cancel());
            let stuck = loader.stuck();
            loader.load_path(&ctx, dir.file("b", 5));
            assert!(loader.poll(&ctx).is_none() && loader.reading == Some(stuck));
            assert!(loader.can_cancel());
            loader.cancel(&ctx);
            assert_eq!(loader.reading, Some(1), "the next one's turn");
            if let Some(read) = &late {
                loader.reply(&ctx, stuck, read.clone());
            }
            assert_eq!(run(&mut loader), [("b 5".to_owned(), 1)]);
            // Later still, with nothing else to do; then another file.
            if let Some(read) = late {
                loader.reply(&ctx, stuck, read);
            }
            assert_eq!(run(&mut loader), []);
            loader.load_path(&ctx, dir.file("c", 7));
            assert_eq!(run(&mut loader), [("c 7".to_owned(), 2)]);
        }
        // Read, but not hashed to the end.
        let mut loader = Loader::default();
        let number = loader.stuck();
        loader.reply(&ctx, number, Ok(vec![0; MAX_FILE_LEN as usize]));
        assert!(loader.poll(&ctx).is_none() && loader.hashing.is_some());
        loader.cancel(&ctx);
        assert_eq!(run(&mut loader), []);
    }

    /// Never ends, and counts what is taken from it.
    struct Endless<'a>(&'a mut u64);

    impl std::io::Read for Endless<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            *self.0 += buf.len() as u64;
            Ok(buf.len())
        }
    }

    #[test]
    fn too_large_a_file_is_not_read() {
        // Not a byte of what is known to be too large, and no more than the limit of what turns out to be.
        for (len, most) in [(1001, 0), (0, 1001), (1000, 1001)] {
            let mut taken = 0;
            assert!(read_capped(Endless(&mut taken), len, 1000).is_err());
            assert!(taken <= most, "{len}: {taken}");
        }
        let dir = Folder::new("large");
        let small = dir.file("small", 1000);
        assert!(read_path(&small, |_| 1000).is_ok());
        let reason = read_path(&small, |_| 999).expect_err("too large");
        assert!(reason.contains("larger than"), "{reason}");
        // One byte over the real limit. It takes no room on the disk, and no time, as nothing of it is read.
        let huge = dir.0.join("huge");
        let file = std::fs::File::create(&huge).expect("a file");
        file.set_len(MAX_FILE_LEN + 1).expect("its length");
        drop(file);
        let mut loader = Loader::default();
        loader.load_path(&egui::Context::default(), huge);
        let got = run(&mut loader);
        assert_eq!(got.len(), 1);
        assert!(got[0].0.contains("larger than 64 MiB"), "{got:?}");
    }
}
