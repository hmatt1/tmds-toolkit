//! The app's end: who may come in, and a thread for each.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use tmds_session::{Error, Kind, Options};

use super::pipe::{Ends, Listener, Stopper, connect, is_gone};
use super::place::{self, App};
use super::{Events, GREETING, MOST};
use crate::desk::{API, Calls};
use crate::protocol::serve_guest;
use crate::seat::Event;

/// How often somebody looks whether anybody has come, or whether it is over.
const LOOK: Duration = Duration::from_millis(20);
/// How long somebody who has come may say nothing at all: they would keep a place from others.
const SILENT: Duration = Duration::from_secs(10);

/// Somebody who has come: who runs their calls, and what they are told of meanwhile.
pub struct Guest {
    pub calls: Box<dyn Calls + Send>,
    pub events: Arc<Events>,
}

/// Lets programs join for as long as it is there.
pub struct Server {
    lines: Arc<Lines>,
    /// The file that says how.
    file: PathBuf,
}

#[derive(Default)]
struct Lines {
    over: AtomicBool,
    all: Mutex<Vec<Place>>,
}

/// Somebody's place.
struct Place {
    number: u64,
    line: Stopper,
    since: Instant,
    has_called: Arc<AtomicBool>,
}

impl Lines {
    fn with<T>(&self, run: impl FnOnce(&mut Vec<Place>) -> T) -> T {
        run(&mut self.all.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn send_the_silent_away(&self, patience: Duration) {
        self.with(|all| {
            let is_silent =
                |p: &&Place| !p.has_called.load(Ordering::Relaxed) && p.since.elapsed() > patience;
            all.iter().filter(is_silent).for_each(|p| p.line.stop());
        });
    }
}

/// Notes that somebody has called.
struct Heard {
    calls: Box<dyn Calls + Send>,
    has_called: Arc<AtomicBool>,
}

impl Calls for Heard {
    fn call(
        &mut self,
        method: &str,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        self.has_called.store(true, Ordering::Relaxed);
        self.calls.call(method, params, options, cancelled)
    }

    fn take_events(&mut self) -> Vec<Event> {
        self.calls.take_events()
    }

    fn is_answered(&mut self) {
        self.calls.is_answered();
    }
}

/// For whoever comes when there are too many already.
struct Full;

impl Calls for Full {
    fn call(&mut self, _: &str, _: Json, _: &Options, _: &dyn Fn() -> bool) -> Result<Json, Error> {
        let text = "too many programs have joined the app already";
        Err(Error::new(Kind::Busy, text)
            .with("why", "too_many")
            .with("limit", MOST))
    }

    fn take_events(&mut self) -> Vec<Event> {
        Vec::new()
    }
}

impl Server {
    /// Begins, and says so in this folder ([`super::folder`]). `welcome` makes somebody of each who comes, with the number of their process if the system tells it; it is asked on another thread.
    ///
    /// # Errors
    /// The system does not let us, or there is no place for the file.
    pub fn new(
        folder: &Path,
        welcome: impl FnMut(Option<u32>) -> Option<Guest> + Send + 'static,
    ) -> io::Result<Self> {
        Self::with_patience(folder, SILENT, welcome)
    }

    pub(super) fn with_patience(
        folder: &Path,
        patience: Duration,
        mut welcome: impl FnMut(Option<u32>) -> Option<Guest> + Send + 'static,
    ) -> io::Result<Self> {
        let listener = Listener::new(&crate::folders::random())?;
        let app = App {
            name: listener.name.clone(),
            process: std::process::id(),
            proof: crate::folders::random(),
        };
        let has_gone = |a: &App| connect(&a.name, a.process).is_err_and(|e| is_gone(&e));
        let file = place::write(folder, &app, has_gone)?;
        let params =
            json!({ "proof": app.proof, "api": API, "version": env!("CARGO_PKG_VERSION") });
        let greeting = json!({ "jsonrpc": "2.0", "method": GREETING, "params": params });
        let greeting = greeting.to_string() + "\n";
        let lines = Arc::new(Lines::default());
        let server = Self {
            lines: Arc::clone(&lines),
            file,
        };
        let mut number = 0;
        let run = move || {
            while !lines.over.load(Ordering::Relaxed) {
                lines.send_the_silent_away(patience);
                match listener.accept() {
                    Ok(Some((ends, process))) => {
                        number += 1;
                        let is_full = lines.with(|all| all.len()) >= MOST;
                        // Beyond that nobody is even answered.
                        if lines.with(|all| all.len()) < 2 * MOST {
                            let guest = (!is_full).then(|| welcome(process)).flatten();
                            let guest = guest.unwrap_or_else(|| Guest {
                                calls: Box::new(Full),
                                events: Arc::default(),
                            });
                            begin(&lines, number, ends, guest, greeting.clone());
                        }
                    }
                    Ok(None) => std::thread::sleep(LOOK),
                    // One that was gone before it was let in.
                    Err(_) => std::thread::sleep(LOOK),
                }
            }
        };
        std::thread::Builder::new().name("join".into()).spawn(run)?;
        Ok(server)
    }
}

fn begin(lines: &Arc<Lines>, number: u64, ends: Ends, guest: Guest, greeting: String) {
    let (reader, mut writer, stopper) = ends;
    let has_called = Arc::new(AtomicBool::new(false));
    let place = Place {
        number,
        line: stopper.clone(),
        since: Instant::now(),
        has_called: Arc::clone(&has_called),
    };
    lines.with(|all| all.push(place));
    // It may have ended between the two.
    if lines.over.load(Ordering::Relaxed) {
        stopper.stop();
    }
    let ours = Arc::clone(lines);
    let run = move || {
        let Guest { calls, events } = guest;
        let mut calls = Heard { calls, has_called };
        if writer.write_all(greeting.as_bytes()).is_ok() {
            serve_guest(&mut calls, reader, writer, &events);
        }
        stopper.stop();
        ours.with(|all| all.retain(|p| p.number != number));
    };
    let began = std::thread::Builder::new().name("joined".into()).spawn(run);
    if began.is_err() {
        lines.with(|all| all.retain(|p| p.number != number));
    }
}

impl Drop for Server {
    /// Everybody is gone at once, whatever they are doing.
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
        self.lines.over.store(true, Ordering::Relaxed);
        self.lines
            .with(|all| all.iter().for_each(|p| p.line.stop()));
    }
}
