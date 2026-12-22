//! The one lock around every call into host-built game code. The references share globals across their libraries (the
//! name tables and string pool of M3's library serve the track reference, the Lua allocator's budget and `lmathlib.c`'s
//! statics serve both Lua users, each glue has records of its own), so they must not run at the same time.

use std::sync::{Mutex, MutexGuard, PoisonError};

static GAME: Mutex<()> = Mutex::new(());

/// Taken by the safe layer for the whole of a call (or, for `tracks::TrackGame`, a session). Not re-entrant: nothing
/// that holds it calls another reference's public functions. A panic while it is held leaves nothing the next call
/// depends on (each sets up what it reads), so a poisoned lock is still usable.
pub(crate) fn game() -> MutexGuard<'static, ()> {
    GAME.lock().unwrap_or_else(PoisonError::into_inner)
}
