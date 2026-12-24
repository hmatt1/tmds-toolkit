//! Work with files on threads of their own. A disk can take seconds, or a minute for the last bytes on a USB stick, and whoever has a window must not
//! wait for that.
//!
//! What was cancelled is removed on such a thread too. So **before the program ends, [`wait_for_all`]**, or a half file could stay.

use std::io;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, PoisonError};
use std::thread::{Builder, JoinHandle};

static ALL: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Does this on a thread. What it comes to is dropped there if nobody waits for it any more.
///
/// # Errors
/// There is no thread to be had.
pub fn beside<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> io::Result<Receiver<T>> {
    let (to, answer) = channel();
    let thread = Builder::new()
        .name("tmds-video files".into())
        .spawn(move || drop(to.send(work())))?;
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|t| !t.is_finished());
    all.push(thread);
    Ok(answer)
}

/// Waits until all of them are done. Nothing new begins meanwhile, so that nobody else who waits goes on too early.
pub fn wait_for_all() {
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    for t in all.drain(..) {
        // One that has panicked is done, too.
        let _ = t.join();
    }
}
