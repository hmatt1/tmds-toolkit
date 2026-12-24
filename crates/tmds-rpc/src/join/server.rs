//! The app's end: who may come in, and a thread for each.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value as Json;
use tmds_session::{Error, Kind, Options};

use super::pipe::{Ends, Listener, Stopper, connect};
use super::place::{self, App};
use super::{Events, MOST};
use crate::desk::Calls;
use crate::protocol::serve_guest;
use crate::seat::Event;

/// How often somebody looks whether anybody has come, or whether it is over.
const LOOK: Duration = Duration::from_millis(20);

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
    all: Mutex<Vec<(u64, Stopper)>>,
}

impl Lines {
    fn with<T>(&self, run: impl FnOnce(&mut Vec<(u64, Stopper)>) -> T) -> T {
        run(&mut self.all.lock().unwrap_or_else(PoisonError::into_inner))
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
        mut welcome: impl FnMut(Option<u32>) -> Option<Guest> + Send + 'static,
    ) -> io::Result<Self> {
        let listener = Listener::new(&crate::folders::random())?;
        let app = App {
            name: listener.name.clone(),
            process: std::process::id(),
        };
        let is_there = |a: &App| connect(&a.name, a.process).is_ok();
        let file = place::write(folder, &app, is_there)?;
        let lines = Arc::new(Lines::default());
        let server = Self {
            lines: Arc::clone(&lines),
            file,
        };
        let mut number = 0;
        let run = move || {
            while !lines.over.load(Ordering::Relaxed) {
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
                            begin(&lines, number, ends, guest);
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

fn begin(lines: &Arc<Lines>, number: u64, ends: Ends, guest: Guest) {
    let (reader, writer, stopper) = ends;
    lines.with(|all| all.push((number, stopper.clone())));
    // It may have ended between the two.
    if lines.over.load(Ordering::Relaxed) {
        stopper.stop();
    }
    let ours = Arc::clone(lines);
    let run = move || {
        let mut guest = guest;
        serve_guest(&mut *guest.calls, reader, writer, &guest.events);
        stopper.stop();
        ours.with(|all| all.retain(|(n, _)| *n != number));
    };
    let began = std::thread::Builder::new().name("joined".into()).spawn(run);
    if began.is_err() {
        lines.with(|all| all.retain(|(n, _)| *n != number));
    }
}

impl Drop for Server {
    /// Everybody is gone at once, whatever they are doing.
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
        self.lines.over.store(true, Ordering::Relaxed);
        self.lines
            .with(|all| all.iter().for_each(|(_, s)| s.stop()));
    }
}
