//! A program's end: the app that is open, as a studio like any other.

use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use tmds_session::{Error, Kind, MAX_CALL, Options};

use super::pipe::{Stopper, Writer, connect};
use super::place;
use super::{Events, GREETING};
use crate::desk::{API, Calls};
use crate::protocol::{Line, Lines};
use crate::seat::{Event, fits, which_is_older};

/// How often somebody who waits looks whether the call was called off.
const LOOK: Duration = Duration::from_millis(10);
/// How long an app may take to say who it is.
const PATIENCE: Duration = Duration::from_secs(10);
/// An answer can have a picture or a long list in it.
const MAX_ANSWER: usize = 16 * MAX_CALL;

pub struct Joined {
    to: Writer,
    /// Answers, by the `id` of their call.
    answers: Receiver<(Json, Result<Json, Error>)>,
    events: Arc<Events>,
    line: Stopper,
    last: u64,
    is_gone: bool,
    /// Which toolkit the app is.
    version: String,
}

fn gone() -> Error {
    let text = "the app has let go: it was closed, or the person has stopped programs from joining";
    Error::unavailable("app_gone", text)
}

fn no_answer() -> Error {
    let text = "the app does not answer: it may be busy, or ask you something";
    Error::new(Kind::Busy, text).with("why", "no_answer")
}

impl Joined {
    /// Finds the app by what it has written into this folder ([`super::folder`]), and joins it. `which`: the number of its process, if there are several. `name`: what the person sees.
    ///
    /// # Errors
    /// `unavailable`: no app can be joined, or it is another version. `conflict`: there are several.
    pub fn new(folder: &Path, which: Option<u32>, name: &str) -> Result<Self, Error> {
        Self::with_patience(folder, which, name, PATIENCE)
    }

    pub(super) fn with_patience(
        folder: &Path,
        which: Option<u32>,
        name: &str,
        patience: Duration,
    ) -> Result<Self, Error> {
        let mut there = Vec::new();
        for app in place::apps(folder) {
            if which.is_some_and(|w| w != app.process) {
                continue;
            }
            // Those that are gone have left their files.
            if let Ok(ends) = connect(&app.name, app.process) {
                there.push((app, ends));
            }
        }
        if there.len() > 1 {
            let all: Vec<u32> = there.iter().map(|t| t.0.process).collect();
            let words: Vec<String> = all.iter().map(|p| format!("--join={p}")).collect();
            let text = format!(
                "several apps can be joined: say which one, {}",
                words.join(" or ")
            );
            let e = Error::new(Kind::Conflict, text);
            return Err(e.with("why", "several_apps").with("apps", all));
        }
        let Some((at, (reader, to, line))) = there.pop() else {
            let text = "no app can be joined: open the TMDS toolkit, press Programs and AI at the bottom, and let programs join";
            return Err(Error::unavailable("no_app", text));
        };
        let (put, answers) = channel();
        let events = Arc::new(Events::default());
        let told = Arc::clone(&events);
        let read = move || {
            let mut is_first = true;
            for line in Lines::new(BufReader::new(reader), MAX_ANSWER) {
                let Line::Text(text) = line else { continue };
                let Ok(mut m) = serde_json::from_slice::<Json>(&text) else {
                    continue;
                };
                if std::mem::take(&mut is_first) {
                    let is_it = m["method"] == GREETING;
                    let who = if is_it {
                        m["params"].take()
                    } else {
                        Json::Null
                    };
                    if put.send((Json::Null, Ok(who))).is_err() || !is_it {
                        break;
                    }
                    continue;
                }
                if let (Some(method), true) = (m["method"].as_str(), m["id"].is_null()) {
                    let method = method.to_owned();
                    let params = m["params"].take();
                    told.put(Event { method, params });
                    continue;
                }
                let result = match m.get("error") {
                    Some(e) => Err(Error::read(e)),
                    None => Ok(m["result"].take()),
                };
                told.wait_for_an_answer(true);
                if put.send((m["id"].take(), result)).is_err() {
                    break;
                }
            }
        };
        let thread = std::thread::Builder::new().name("app".into()).spawn(read);
        thread.map_err(|_| gone())?;
        let mut app = Self {
            to,
            answers,
            events,
            line,
            last: 0,
            is_gone: false,
            version: String::new(),
        };
        let since = Instant::now();
        // Who it is comes first, before anything is said to it.
        let who = match app.answers.recv_timeout(patience) {
            Ok((_, Ok(who))) => who,
            Ok((_, Err(_))) | Err(RecvTimeoutError::Disconnected) => return Err(gone()),
            Err(RecvTimeoutError::Timeout) => return Err(no_answer()),
        };
        if at.proof.is_empty() || who["proof"] != at.proof.as_str() {
            let text = "what answers there is not the app that says it can be joined: let programs join anew, with Programs and AI at the bottom of the app";
            return Err(Error::unavailable("not_the_app", text));
        }
        app.version = who["version"].as_str().unwrap_or_default().to_owned();
        let api = who["api"].as_str().unwrap_or_default();
        if !fits(api) {
            let text = format!(
                "the app and this tmds do not fit together: {}",
                which_is_older(api, &app.version)
            );
            let e = Error::unavailable("other_version", text);
            return Err(e.with("api", api).with("version", app.version.as_str()));
        }
        let hello = json!({ "api": API, "name": name });
        let is_late = || since.elapsed() > patience;
        match app.call("app.hello", hello, &Options::default(), &is_late) {
            Err(e) if e.kind == Kind::Cancelled => Err(no_answer()),
            Err(e) => Err(e),
            Ok(_) => Ok(app),
        }
    }

    /// Which toolkit the app is.
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn is_gone(&self) -> bool {
        self.is_gone
    }

    /// What the app tells of by itself.
    pub fn events(&self) -> Arc<Events> {
        Arc::clone(&self.events)
    }

    /// A command that only one of the two knows: which of them is to be renewed.
    fn of_another(&self, e: Error) -> Error {
        if e.kind != Kind::NoSuchCommand || self.version == env!("CARGO_PKG_VERSION") {
            return e;
        }
        let text = format!(
            "the app has no such command: {}",
            which_is_older(API, &self.version)
        );
        Error { message: text, ..e }.with("version", self.version.as_str())
    }

    fn send(&mut self, message: &Json) -> Result<(), Error> {
        let mut line = message.to_string().into_bytes();
        line.push(b'\n');
        self.to.write_all(&line).map_err(|_| {
            self.is_gone = true;
            gone()
        })
    }
}

impl Calls for Joined {
    fn call(
        &mut self,
        method: &str,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        if self.is_gone {
            return Err(gone());
        }
        self.last += 1;
        let id = self.last;
        let mut said =
            json!({ "dry_run": options.dry_run, "names": options.names, "wait": options.waits() });
        if let Some(r) = options.if_revision {
            said["if_revision"] = r.into();
        }
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params, "options": said }))?;
        let mut is_off = false;
        loop {
            match self.answers.recv_timeout(LOOK) {
                Ok((of, result)) if of == id => return result.map_err(|e| self.of_another(e)),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    if !is_off && cancelled() {
                        is_off = true;
                        // Its own answer says what has become of it.
                        self.send(&json!({ "jsonrpc": "2.0", "method": "calls.cancel", "params": { "id": id } }))?;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.is_gone = true;
                    return Err(gone());
                }
            }
        }
    }

    fn take_events(&mut self) -> Vec<Event> {
        self.events.take()
    }

    fn is_answered(&mut self) {
        self.events.wait_for_an_answer(false);
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        self.events.close();
        self.line.stop();
    }
}
