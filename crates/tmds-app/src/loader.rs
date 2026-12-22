//! Getting file bytes into the app without freezing the UI.
//!
//! - Native: the file dialog and `std::fs::read` (or a dropped file's read) run on a worker
//!   thread and the bytes come back through a channel.
//! - Web: the browser read (`rfd::AsyncFileDialog` or a dropped file) is a future run with
//!   `spawn_local`; it also reports through the channel.
//!
//! Then the SHA-1 is computed on the UI thread in slices of a few milliseconds per frame
//! ([`Loader::poll`]), the same way on both platforms, so a 32 MiB file never blocks a frame.
//!
//! Files are only read locally. Nothing is uploaded anywhere.

use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use web_time::{Duration, Instant};

use crate::data_source::LoadedFile;

/// Hash work done per frame before yielding back to the UI.
const HASH_BUDGET: Duration = Duration::from_millis(8);
/// Bytes hashed between budget checks.
const HASH_SLICE: usize = 256 * 1024;

enum Msg {
    Read {
        name: String,
        bytes: Vec<u8>,
        read_time: Duration,
    },
    Failed(String),
    Cancelled,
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
    name: String,
    bytes: Vec<u8>,
    pos: usize,
    hasher: sha1_smol::Sha1,
    read_time: Duration,
    started: Instant,
}

/// What [`Loader::poll`] produced this frame.
pub enum LoadEvent {
    Done(LoadedFile, LoadTimings),
    Failed(String),
}

pub struct Loader {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// Reads started but not yet reported.
    in_flight: usize,
    hashing: Option<HashJob>,
}

impl Default for Loader {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            in_flight: 0,
            hashing: None,
        }
    }
}

impl Loader {
    /// A human-readable progress line while busy.
    pub fn progress(&self) -> Option<String> {
        if let Some(job) = &self.hashing {
            let pct = if job.bytes.is_empty() {
                100.0
            } else {
                job.pos as f64 * 100.0 / job.bytes.len() as f64
            };
            Some(format!("Hashing {} ({pct:.0}%)", job.name))
        } else if self.in_flight > 0 {
            Some("Reading file...".to_owned())
        } else {
            None
        }
    }

    pub fn is_busy(&self) -> bool {
        self.hashing.is_some() || self.in_flight > 0
    }

    /// Show the platform's file picker and load the chosen file.
    pub fn pick_file(&mut self, ctx: &egui::Context) {
        self.in_flight += 1;
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let msg = match rfd::FileDialog::new().pick_file() {
                Some(path) => read_path(&path),
                None => Msg::Cancelled,
            };
            send(&tx, &ctx, msg);
        });

        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let msg = match rfd::AsyncFileDialog::new().pick_file().await {
                Some(file) => {
                    let name = file.file_name();
                    let start = Instant::now();
                    let bytes = file.read().await;
                    Msg::Read {
                        name,
                        bytes,
                        read_time: start.elapsed(),
                    }
                }
                None => Msg::Cancelled,
            };
            send(&tx, &ctx, msg);
        });
    }

    /// Load a file dropped on the window. Only the first dropped file is used.
    pub fn load_dropped(&mut self, ctx: &egui::Context, file: egui::DroppedFileHandle) {
        self.in_flight += 1;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let name = file.path().file_name().map_or_else(
            || "dropped file".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );

        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            let start = Instant::now();
            let msg = match file.bytes() {
                Ok(bytes) => Msg::Read {
                    name,
                    bytes,
                    read_time: start.elapsed(),
                },
                Err(err) => Msg::Failed(format!("cannot read {name}: {err}")),
            };
            send(&tx, &ctx, msg);
        });

        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            let start = Instant::now();
            let msg = match file.bytes_async().await {
                Ok(bytes) => Msg::Read {
                    name,
                    bytes,
                    read_time: start.elapsed(),
                },
                Err(err) => Msg::Failed(format!("cannot read {name}: {err}")),
            };
            send(&tx, &ctx, msg);
        });
    }

    /// Call once per frame. Advances hashing by one time slice and returns a finished load.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<LoadEvent> {
        let mut event = None;
        while let Ok(msg) = self.rx.try_recv() {
            self.in_flight = self.in_flight.saturating_sub(1);
            match msg {
                Msg::Read {
                    name,
                    bytes,
                    read_time,
                } => {
                    // A newer file replaces one still being hashed.
                    self.hashing = Some(HashJob {
                        name,
                        bytes,
                        pos: 0,
                        hasher: sha1_smol::Sha1::new(),
                        read_time,
                        started: Instant::now(),
                    });
                }
                Msg::Failed(err) => event = Some(LoadEvent::Failed(err)),
                Msg::Cancelled => {}
            }
        }

        if let Some(job) = &mut self.hashing {
            let frame_start = Instant::now();
            while job.pos < job.bytes.len() && frame_start.elapsed() < HASH_BUDGET {
                let end = job.bytes.len().min(job.pos + HASH_SLICE);
                if let Some(slice) = job.bytes.get(job.pos..end) {
                    job.hasher.update(slice);
                }
                job.pos = end;
            }
            if job.pos >= job.bytes.len() {
                if let Some(job) = self.hashing.take() {
                    let timings = LoadTimings {
                        size: job.bytes.len(),
                        read: job.read_time,
                        hash: job.started.elapsed(),
                    };
                    let sha1 = job.hasher.digest().to_string();
                    let file = LoadedFile::new(job.name, job.bytes, sha1);
                    return Some(LoadEvent::Done(file, timings));
                }
            } else {
                ctx.request_repaint();
            }
        }
        event
    }
}

fn send(tx: &Sender<Msg>, ctx: &egui::Context, msg: Msg) {
    // The receiver lives as long as the app; a failed send means the app is shutting down.
    let _ = tx.send(msg);
    ctx.request_repaint();
}

#[cfg(not(target_arch = "wasm32"))]
fn read_path(path: &std::path::Path) -> Msg {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let start = Instant::now();
    match std::fs::read(path) {
        Ok(bytes) => Msg::Read {
            name,
            bytes,
            read_time: start.elapsed(),
        },
        Err(err) => Msg::Failed(format!("cannot read {}: {err}", path.display())),
    }
}

/// Native only: load a path given on the command line (used for quick manual testing).
#[cfg(not(target_arch = "wasm32"))]
impl Loader {
    pub fn load_path(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        self.in_flight += 1;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || send(&tx, &ctx, read_path(&path)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_in_slices_to_the_right_digest() {
        let ctx = egui::Context::default();
        let mut loader = Loader::default();
        // 3 slices and a bit, so the job spans several steps.
        let bytes: Vec<u8> = (0..(HASH_SLICE * 3 + 17))
            .map(|i| (i % 251) as u8)
            .collect();
        let expected = sha1_smol::Sha1::from(&bytes).digest().to_string();
        send(
            &loader.tx,
            &ctx,
            Msg::Read {
                name: "t.bin".into(),
                bytes,
                read_time: Duration::ZERO,
            },
        );
        loader.in_flight += 1;
        let mut done = None;
        for _ in 0..1000 {
            if let Some(ev) = loader.poll(&ctx) {
                done = Some(ev);
                break;
            }
        }
        match done {
            Some(LoadEvent::Done(file, timings)) => {
                assert_eq!(file.sha1_hex(), expected);
                assert_eq!(timings.size, HASH_SLICE * 3 + 17);
                assert!(!loader.is_busy());
            }
            _ => panic!("load did not finish"),
        }
    }
}
