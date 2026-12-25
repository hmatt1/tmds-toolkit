//! Where calls arrive in a program that the person has started: what it may do, files, and names in them. **All fronts go through [`Desk::call`]**, so
//! there is one place that says no.
//!
//! Behind it is a studio of its own ([`Own`]), or the app that is open ([`crate::join::Joined`]). Files are read and written here in both cases, with the
//! rights of this program: the app gives none.

use std::cell::RefMut;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::tracks::TrackSource;
use tmds_session::{
    Caller, CommandKind, Error, JobId, Kind, MAX_NAME, Needs, Options, Session, from_base64,
    to_base64,
};

use crate::folders::{self, Folder};
use crate::headless::{Headless, Tracks};
use crate::help::leave_out_names;
use crate::join::{Events, Joined};
use crate::seat::{Begun, Event, Host, Seat, called_off, known, not_for_programs};
use crate::stored;

pub use crate::seat::first_sentence;

/// The version of the interface: names, parameters, results and errors. Below 1.0 the second number changes with whatever a script could notice.
pub const API: &str = "0.1";

/// What a caller may do, chosen by the person who has started the program and by nobody else: nothing here comes from the environment, from a script or
/// from the current folder.
#[derive(Clone, Debug, Default)]
pub struct Rights {
    pub read: Vec<Folder>,
    pub write: Vec<Folder>,
    pub overwrite: bool,
    /// The place of the person's library, if its ghosts may be read. Nothing there is ever changed, whatever else is allowed.
    pub library: Option<PathBuf>,
}

impl Rights {
    /// Whether a call may do what it says it would.
    ///
    /// # Errors
    /// `not_allowed`, with the right that is missing.
    pub fn check(&self, needs: &Needs) -> Result<(), Error> {
        let no = |right: &'static str, text: &str| {
            Err(Error::new(Kind::NotAllowed, text)
                .with("why", "no_right")
                .with("right", right))
        };
        if needs.reads_file.is_some() && self.read.is_empty() {
            return no(
                "read",
                "no folder was allowed for reading: start with --allow-read and a folder",
            );
        }
        if needs.writes_file.is_some() && self.write.is_empty() {
            return no(
                "write",
                "no folder was allowed for writing: start with --allow-write and a folder",
            );
        }
        if needs.overwrites && !self.overwrite {
            return no(
                "overwrite",
                "replacing files was not allowed: start with --allow-overwrite",
            );
        }
        if needs.reads_stored.is_some() && self.library.is_none() {
            return no(
                "library",
                "the library was not allowed: start with --library",
            );
        }
        Ok(())
    }
}

/// Who runs commands, whatever way.
pub trait Calls {
    /// Runs a command, and answers when all of it is done. `cancelled` is asked while it takes time.
    ///
    /// # Errors
    /// The command's.
    fn call(
        &mut self,
        method: &str,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error>;

    /// What has changed since the last call, for whoever has asked to be told.
    fn take_events(&mut self) -> Vec<Event>;

    /// The answer to the last call is written: what it has changed can be told from here on by whoever tells of others' doings.
    fn is_answered(&mut self) {}
}

/// The studio behind a desk.
enum Behind {
    Own(Box<Own>),
    Joined(Joined),
}

/// A studio without a window, for one caller.
struct Own {
    host: Headless,
    seat: Seat,
}

impl Host for Headless {
    fn session(&self) -> RefMut<'_, Session> {
        Self::session(self)
    }

    fn tracks(&self) -> Result<&dyn Tracks, Error> {
        Self::tracks(self)
    }

    fn open(&self, track: TrackSource, balloon: Option<u8>) -> Result<JobId, Error> {
        Self::open(self, track, balloon.unwrap_or(0))
    }

    fn world(&self, balloon: u8) -> Result<tmds_sim::World, Error> {
        Self::world(self, balloon)
    }
}

impl Calls for Own {
    fn call(
        &mut self,
        method: &str,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        // What the last call has left to be done, such as trying the buttons of a new ghost: so nobody meets half a job.
        if !self.host.finish(cancelled) {
            return Err(called_off());
        }
        let answer = match self.seat.begin(&self.host, method, params, options) {
            Begun::Done(a) => a,
            Begun::Waits(w) => {
                // What is called off here goes on with the next call.
                let is_done = self.host.finish(cancelled);
                let answer = self.seat.poll(&self.host, &w).filter(|_| is_done);
                answer.unwrap_or_else(|| Err(w.called_off()))
            }
        };
        self.seat.notice(&self.host.session());
        answer
    }

    fn take_events(&mut self) -> Vec<Event> {
        self.seat.take_events()
    }
}

/// A studio with one caller, and what that caller may do.
pub struct Desk {
    behind: Behind,
    pub rights: Rights,
}

/// Nobody calls anything off.
pub fn never() -> bool {
    false
}

impl Desk {
    pub fn new(host: Headless, rights: Rights) -> Self {
        let seat = Seat::new(&host.session(), Caller::Connection(1));
        let own = Box::new(Own { host, seat });
        Self {
            behind: Behind::Own(own),
            rights,
        }
    }

    /// In front of the app that is open.
    pub fn joined(app: Joined, rights: Rights) -> Self {
        Self {
            behind: Behind::Joined(app),
            rights,
        }
    }

    fn behind(&mut self) -> &mut dyn Calls {
        match &mut self.behind {
            Behind::Own(own) => &mut **own,
            Behind::Joined(app) => app,
        }
    }

    /// The studio of its own.
    #[cfg(test)]
    pub fn host(&mut self) -> &mut Headless {
        match &mut self.behind {
            Behind::Own(own) => &mut own.host,
            Behind::Joined(_) => panic!("the app has its own"),
        }
    }

    /// And whether it is there still.
    pub fn is_joined_still(&self) -> bool {
        matches!(&self.behind, Behind::Joined(app) if !app.is_gone())
    }

    /// Whether a person works in this studio.
    pub fn is_joined(&self) -> bool {
        matches!(self.behind, Behind::Joined(_))
    }

    /// What the app tells of by itself, whoever has done it. `None`: here nobody else does anything.
    pub fn events(&self) -> Option<Arc<Events>> {
        match &self.behind {
            Behind::Own(_) => None,
            Behind::Joined(app) => Some(app.events()),
        }
    }

    /// The game's file, which is never a target, whatever it is called. Of the app's nobody here knows it: only the endings protect that one.
    fn game(&self) -> Option<&Path> {
        match &self.behind {
            Behind::Own(own) => own.host.tracks.as_deref().and_then(|t| t.file()),
            Behind::Joined(_) => None,
        }
    }

    /// Runs a command, and answers when all of it is done.
    ///
    /// `cancelled` is asked while it takes time.
    ///
    /// # Errors
    /// The command's, or `not_allowed`.
    pub fn call(
        &mut self,
        method: &str,
        mut params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        if params.is_null() {
            params = json!({});
        }
        let spec = match (known(method), &self.behind) {
            (Ok(s), _) => s,
            // The app may be a newer one, which knows it. A file it never touches, whatever the call says.
            (Err(_), Behind::Joined(_)) => {
                return self.behind().call(method, params, options, cancelled);
            }
            (Err(e), Behind::Own(_)) => return Err(e),
        };
        if self.is_joined() {
            // Before any right is asked for: with none of them would it work.
            not_for_programs(method, &params, true)?;
        }
        let needs = spec.needs(&mut params);
        self.rights.check(&needs)?;
        if method == "library.list" {
            return self.library_list(params, options, cancelled);
        }
        if let Some(path) = &needs.reads_file {
            params["from"] = bytes_of(&folders::read(&self.rights.read, path, ending(method))?);
        }
        if let Some(id) = &needs.reads_stored {
            let (item, bytes) = stored::read(self.library(), id)?;
            params["from"] = bytes_of(&bytes);
            // It keeps the name that the person knows it by. Whether anybody is told it is another question.
            if method == "ghosts.import" && params["name"].is_null() {
                let name: String = item.name.chars().take(MAX_NAME).collect();
                match params.as_object_mut() {
                    Some(p) if name.is_empty() => drop(p.remove("name")),
                    _ => params["name"] = name.into(),
                }
            }
        }
        // Everything is known before anything is worked out for it.
        let Some(path) = &needs.writes_file else {
            let mut answer = self.behind().call(method, params, options, cancelled)?;
            if method == "app.hello" {
                // Those of the app are the person's word there. They are beside our own, and never mixed with them.
                let app = answer["rights"]["app"].take();
                answer["rights"] = self.rights_in_words();
                if !app.is_null() {
                    answer["rights"]["app"] = app;
                }
            }
            return Ok(answer);
        };
        let place = folders::place(
            &self.rights.write,
            (path, ending(method)),
            needs.overwrites,
            self.game(),
        )?;
        params["to"] = "return".into();
        if let Some(p) = params.as_object_mut() {
            p.remove("overwrite");
        }
        // A file is for the person: it has the names, and the answer has none.
        let named = Options {
            names: true,
            ..*options
        };
        let mut answer = self.behind().call(method, params, &named, cancelled)?;
        let bytes = file_of(&mut answer)?;
        answer["path"] = path.as_str().into();
        answer["size"] = bytes.len().into();
        if options.dry_run {
            answer["dry_run"] = true.into();
            answer["would_replace"] = place.replaces.into();
        } else {
            answer["replaced"] = place.replaces.into();
            place.write(&bytes)?;
            self.is_saved(&answer);
        }
        if !options.names {
            leave_out_names(method, &mut answer);
        }
        Ok(answer)
    }

    /// Runs a query and writes its result: a ghost or a table as such, everything else as JSON.
    ///
    /// # Errors
    /// As [`Desk::call`]; `invalid` for a command that is no query.
    pub fn write(
        &mut self,
        method: &str,
        mut params: Json,
        path: &str,
        overwrite: bool,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        let spec = tmds_session::spec(method).filter(|s| s.kind == CommandKind::Query);
        let spec = spec.ok_or_else(|| Error::invalid("only a query has a result to write"))?;
        if params.is_null() {
            params = json!({});
        }
        if spec.fields.iter().any(|f| f.name == "to") {
            params["to"] = json!({ "path": path });
            params["overwrite"] = overwrite.into();
            return self.call(method, params, options, cancelled);
        }
        let needs = Needs {
            writes_file: Some(path.to_owned()),
            overwrites: overwrite,
            ..Needs::default()
        };
        self.rights.check(&needs)?;
        let place = folders::place(&self.rights.write, (path, "json"), overwrite, self.game())?;
        // A file is for the person: it has the names, and the answer has none.
        let named = Options {
            names: true,
            ..*options
        };
        let result = self.call(method, params, &named, cancelled)?;
        let bytes = result.to_string().into_bytes();
        let replaces = place.replaces;
        if options.dry_run {
            return Ok(
                json!({ "path": path, "size": bytes.len(), "dry_run": true, "would_replace": replaces }),
            );
        }
        place.write(&bytes)?;
        Ok(json!({ "path": path, "size": bytes.len(), "replaced": replaces }))
    }

    /// The person has this ghost as a file now. The app is not told: what a program has written into a folder of its own is no copy that the person knows of.
    fn is_saved(&self, answer: &Json) {
        let Behind::Own(own) = &self.behind else {
            return;
        };
        let number = answer["ghost"]
            .as_str()
            .and_then(|g| g.strip_prefix('g')?.parse().ok());
        let Some(n) = number else { return };
        let mut session = own.host.session();
        let run = session.state().doc.run(n).cloned();
        match run {
            Some(run) => session.mark_run_saved(n, &run),
            None => session.mark_saved(n),
        }
    }

    /// How many drives and changed runs are nowhere but here, with one that has finished and that nobody has kept yet. `None`: that is the app, where it is the
    /// person's business, and nothing is known of it here.
    pub fn unsaved(&self) -> Option<usize> {
        let Behind::Own(own) = &self.behind else {
            return None;
        };
        let session = own.host.session();
        let wheel = session.state().drive.wheel();
        let is_over = wheel.is_some_and(|w| {
            let persons = w.who == Caller::Person;
            !persons && w.finish_raw().is_some() && !w.is_kept
        });
        Some(session.unsaved().len() + usize::from(is_over))
    }

    /// What is so now: the revision, the track, who drives.
    ///
    /// # Errors
    /// The app is gone.
    pub fn hello(&mut self) -> Result<Json, Error> {
        self.call("app.hello", json!({}), &Options::default(), &never)
    }

    /// About what the ghosts and the undo steps take here, in bytes.
    pub fn memory(&self) -> usize {
        match &self.behind {
            Behind::Own(own) => own.host.session().memory(),
            Behind::Joined(_) => 0,
        }
    }

    fn library(&self) -> &Path {
        let place = self.rights.library.as_deref();
        place.unwrap_or_else(|| "".as_ref())
    }

    fn rights_in_words(&self) -> Json {
        let names = |all: &[Folder]| all.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        json!({
            "read": names(&self.rights.read),
            "write": names(&self.rights.write),
            "overwrite": self.rights.overwrite,
            "library": self.rights.library.is_some(),
        })
    }

    fn library_list(
        &mut self,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        tmds_session::read::<tmds_session::LibraryList>(params)?;
        let needs = Needs {
            reads_stored: Some(String::new()),
            ..Needs::default()
        };
        self.rights.check(&needs)?;
        if options.if_revision.is_some() {
            // It is said there whether it still is that one.
            self.behind()
                .call("app.hello", json!({}), options, cancelled)?;
        }
        let item = |i: stored::Item| json!({ "stored": i.id, "name": i.name, "track": i.on, "added_utc_s": i.added });
        let all: Vec<Json> = stored::list(self.library())?
            .into_iter()
            .map(item)
            .collect();
        let mut out = json!({ "ghosts": all });
        if !options.names {
            leave_out_names("library.list", &mut out);
        }
        Ok(out)
    }
}

impl Calls for Desk {
    fn call(
        &mut self,
        method: &str,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        Self::call(self, method, params, options, cancelled)
    }

    fn take_events(&mut self) -> Vec<Event> {
        self.behind().take_events()
    }

    fn is_answered(&mut self) {
        self.behind().is_answered();
    }
}

/// What the files of a command end in.
fn ending(method: &str) -> &'static str {
    match method {
        "ghosts.import" | "ghosts.export" => "ghost",
        "crowds.open" => "ghostpack",
        "build.import" | "build.export" => "tmdstrack",
        "build.import_nations" | "build.preview_nations" => "gbx",
        "models.export" => "glb",
        _ => "csv",
    }
}

fn bytes_of(file: &[u8]) -> Json {
    json!({ "bytes": to_base64(file) })
}

/// Takes the file out of an answer that was made for `return`.
fn file_of(answer: &mut Json) -> Result<Vec<u8>, Error> {
    let all = answer.as_object_mut();
    let found = all.and_then(|a| match (a.remove("bytes"), a.remove("text")) {
        (Some(Json::String(b)), None) => from_base64(&b),
        (None, Some(Json::String(t))) => Some(t.into_bytes()),
        _ => None,
    });
    found.ok_or_else(|| Error::new(Kind::Internal, "the answer has no file"))
}
