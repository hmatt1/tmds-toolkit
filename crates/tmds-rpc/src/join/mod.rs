//! Joining the app that is open (`docs/studio/scripting.md` 8): the lines of [`crate::protocol`] over a named pipe, or a socket file where there are none.
//!
//! - **The app** has a [`Server`] while the person lets programs join. Each connection has a thread, and what comes is handed to whoever the app names
//!   ([`Guest`]). No file is read or written for anybody on that side.
//! - **A program** finds the app by a file that only this user can read ([`place`]), and is [`Joined`] then.
//!
//! There is no port. What keeps others out is the access list of the pipe, or the folder of the socket. And nobody can play the app: it shows a secret first that
//! stands in its file ([`GREETING`]), before anything is said to it.

mod client;
mod pipe;
mod place;
mod server;
#[cfg(test)]
mod tests;

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

pub use client::Joined;
pub use place::folder;
pub use server::{Guest, Server};

use crate::seat::Event;

/// Programs that can be joined at once.
pub const MOST: usize = 8;

/// The first line of an app to whoever comes, a notification: its `proof`, the version of the interface, `api`, and that of the toolkit, `version`. It is the same in
/// every version, so that two that do not fit can say so.
const GREETING: &str = "app.here";

/// Whether this program has more rights than its user's others: then nobody is let in, or they would get more through us than they have.
pub fn has_too_many_rights() -> bool {
    pipe::has_too_many_rights()
}

/// Events on their way to somebody who may read slowly, or not at all. One says that something has changed, so of several about the same thing the last
/// is enough, and there is never much to hold.
#[derive(Default)]
pub struct Events {
    held: Mutex<Held>,
    more: Condvar,
}

#[derive(Default)]
struct Held {
    all: Vec<Event>,
    closed: bool,
    /// An answer has come, and is still to be passed on. What comes after it was perhaps its doing, and is told after it.
    after_an_answer: bool,
}

/// Jobs are told of one by one. More than these nobody has waited for.
const HELD: usize = 200;

impl Events {
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn put(&self, e: Event) {
        let mut held = self.lock();
        let is_same = |o: &Event| o.method == e.method && o.params["job"] == e.params["job"];
        held.all.retain(|o| !is_same(o));
        if held.all.len() >= HELD {
            held.all.remove(0);
        }
        held.all.push(e);
        drop(held);
        self.more.notify_all();
    }

    /// Without waiting.
    pub fn take(&self) -> Vec<Event> {
        std::mem::take(&mut self.lock().all)
    }

    /// Waits for some. `None`: there will be none any more.
    pub fn wait(&self) -> Option<Vec<Event>> {
        let mut held = self.lock();
        loop {
            if held.closed {
                return None;
            }
            if !held.all.is_empty() && !held.after_an_answer {
                return Some(std::mem::take(&mut held.all));
            }
            held = self.more.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn wait_for_an_answer(&self, yes: bool) {
        self.lock().after_an_answer = yes;
        self.more.notify_all();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.more.notify_all();
    }
}
