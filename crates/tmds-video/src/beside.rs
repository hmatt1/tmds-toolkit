//! Work with files on threads of their own. A disk can take seconds, or a minute for the last bytes on a USB stick, and whoever has a window must not
//! wait for that.
//!
//! What was cancelled is removed on such a thread too. So **before the program ends, [`wait_for_all`]**, or a half file could stay.

use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Mutex, PoisonError};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use crate::Error;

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

/// Waits until all of them are done, but no longer than this: a drive that has gone may never answer. Whether they are.
pub fn wait_for_all(at_most: Duration) -> bool {
    let start = Instant::now();
    loop {
        {
            let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
            // One that has panicked is done, too.
            all.retain(|t| !t.is_finished());
            if all.is_empty() {
                return true;
            }
        }
        if start.elapsed() >= at_most {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What a thread has come to, if it is done.
pub(crate) fn answer<T>(from: &Receiver<Result<T, Error>>) -> Result<Option<T>, Error> {
    match from.try_recv() {
        Ok(done) => done.map(Some),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => {
            Err(Error::Encoder("its files could not be looked after".into()))
        }
    }
}

/// Waits until all of a file is on its disk.
///
/// # Errors
/// It is not. A drive that cannot tell, as some in a network, is believed: nobody could know more.
pub fn settle(file: &File) -> io::Result<()> {
    file.sync_all().or_else(|e| match e {
        e if cannot_tell(&e) => Ok(()),
        e => Err(e),
    })
}

fn cannot_tell(e: &io::Error) -> bool {
    use io::ErrorKind::{InvalidInput, Unsupported};
    // `ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED`, `ERROR_INVALID_PARAMETER`, `ERROR_CALL_NOT_IMPLEMENTED`: the drive does not know what is asked.
    let unknown = matches!(e.raw_os_error(), Some(1 | 50 | 87 | 120));
    cfg!(windows) && unknown || matches!(e.kind(), InvalidInput | Unsupported)
}

/// Whether there will be a film. Whoever cancels it and the thread that has finished it may come at the same moment: the first one decides.
#[derive(Default)]
pub(crate) struct Verdict(AtomicU8);

const STOPPED: u8 = 1;
const KEPT: u8 = 2;

impl Verdict {
    fn is(&self, wish: u8) -> bool {
        let old = self
            .0
            .compare_exchange(0, wish, Ordering::Relaxed, Ordering::Relaxed);
        old.map_or_else(|old| old == wish, |_| true)
    }

    /// Somebody has cancelled it. `false`: too late, it is there.
    pub fn stop(&self) -> bool {
        self.is(STOPPED)
    }

    /// It is whole. `false`: nobody wants it any more.
    pub fn keep(&self) -> bool {
        self.is(KEPT)
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed) == STOPPED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_drive_that_cannot_tell_is_believed() {
        let of = |code| cannot_tell(&io::Error::from_raw_os_error(code));
        if cfg!(windows) {
            assert!([1, 50, 87, 120].into_iter().all(of));
            // Write protected, not ready, a bad sector, the network name is gone, the disk is full, a device error.
            assert!(![19, 21, 23, 64, 112, 1117].into_iter().any(of));
        } else {
            // `EINVAL`; and `EIO`, `ENOSPC`.
            assert!(of(22) && !of(5) && !of(28));
        }
    }

    #[test]
    fn the_first_one_decides() {
        let v = Verdict::default();
        assert!(!v.is_stopped() && v.keep() && v.keep() && !v.stop());
        let v = Verdict::default();
        assert!(v.stop() && v.is_stopped() && !v.keep());
    }

    /// A drive that never answers does not keep the program for ever.
    #[test]
    fn nobody_waits_without_end() {
        let (go, wait) = channel::<()>();
        let done = beside(move || wait.recv().is_err()).expect("a thread");
        assert!(!wait_for_all(Duration::from_millis(1)));
        drop(go);
        assert_eq!(done.recv(), Ok(true));
    }
}
