//! Where calls arrive, whichever way they came: what this caller may do, files, names, and the commands that need more than a session. **All fronts go
//! through [`Desk::call`]**, so there is one place that says no.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{Value as Json, json};
use tmds_core::tracks::TrackSource;
use tmds_models::Light;
use tmds_models::wanted::{self, Refused, Wishes};
use tmds_session::{
    Answer, AppHello, Caller, CommandKind, CommandsGet, CommandsList, Error, EventName,
    EventsSubscribe, JobState, JobsWait, Kind, MAX_NAME, ModelLight, ModelsExport, Needs, Options,
    Spec, TracksGet, TracksList, TracksOpen, can_drive, from_base64, read, spec, specs, to_base64,
    track_title,
};

use crate::folders::{self, Folder};
use crate::headless::{Headless, environment, kind};
use crate::help::{help, leave_out_names};
use crate::picture::Look;
use crate::stored;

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

/// Something that has changed, for whoever wants to know.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub method: &'static str,
    pub params: Json,
}

/// What is compared to notice that something has changed.
#[derive(Clone, PartialEq)]
struct Seen {
    revision: u64,
    track: Option<String>,
    playback: (bool, u64),
}

/// A studio with one caller.
pub struct Desk {
    pub host: Headless,
    pub rights: Rights,
    who: Caller,
    /// Tells this studio from every other one.
    id: String,
    wanted: BTreeSet<EventName>,
    seen: Seen,
    events: Vec<Event>,
}

/// Nobody calls anything off.
pub fn never() -> bool {
    false
}

impl Desk {
    pub fn new(host: Headless, rights: Rights) -> Self {
        let mut desk = Self {
            host,
            rights,
            who: Caller::Connection(1),
            id: folders::random()[..12].to_owned(),
            wanted: BTreeSet::new(),
            seen: Seen {
                revision: 0,
                track: None,
                playback: (false, 0),
            },
            events: Vec::new(),
        };
        desk.seen = desk.look();
        desk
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
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        let answer = self.answer(method, params, options, cancelled);
        self.notice();
        answer
    }

    fn answer(
        &mut self,
        method: &str,
        mut params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        let spec = spec(method);
        let spec = spec.ok_or_else(|| {
            Error::new(
                Kind::NoSuchCommand,
                "there is no such command; commands.list has them all",
            )
        })?;
        if params.is_null() {
            params = json!({});
        }
        let needs = spec.needs(&mut params);
        self.rights.check(&needs)?;
        // What the last call has left to be done, such as trying the buttons of a new ghost: so nobody meets half a job.
        if !self.host.finish(cancelled) {
            return Err(called_off());
        }
        if spec.of_the_host {
            return self.of_the_host((spec, &needs), params, options, cancelled);
        }
        if let Some(path) = &needs.reads_file {
            params["from"] = bytes_of(&folders::read(
                &self.rights.read,
                path,
                ending(method, &params),
            )?);
        }
        if let Some(id) = &needs.reads_stored {
            let place = self
                .rights
                .library
                .as_deref()
                .unwrap_or_else(|| "".as_ref());
            let (item, bytes) = stored::read(place, id)?;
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
        let place = self.place(method, &mut params, &needs)?;
        let began = self
            .host
            .session()
            .call_from_outside(self.who, method, params, options);
        let mut answer = match began {
            Answer::Now(a) => a?,
            Answer::Later(w) => {
                self.host.finish(cancelled);
                let done = self.host.session().answer_of(&w);
                done.unwrap_or_else(|| Err(called_off().with("job", w.job.to_string())))?
            }
        };
        if let Some(to) = place {
            let bytes = file_of(&mut answer)?;
            put(to, &bytes, &mut answer, options)?;
            if !options.dry_run {
                self.is_saved(&answer);
            }
        }
        if !options.names {
            leave_out_names(method, &mut answer);
        }
        Ok(answer)
    }

    /// Where the result goes, if that is a file. The command itself is told to give it back.
    fn place(&self, method: &str, params: &mut Json, needs: &Needs) -> Result<Option<To>, Error> {
        let Some(path) = &needs.writes_file else {
            return Ok(None);
        };
        let game = self.host.tracks.as_deref().and_then(|t| t.file());
        params["to"] = "return".into();
        let what = (path.as_str(), ending(method, params));
        let place = folders::place(&self.rights.write, what, needs.overwrites, game)?;
        Ok(Some((path.clone(), place)))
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
        let spec = spec(method).filter(|s| s.kind == CommandKind::Query);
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
        let game = self.host.tracks.as_deref().and_then(|t| t.file());
        let place = folders::place(&self.rights.write, (path, "json"), overwrite, game)?;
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

    /// The person has this ghost as a file now.
    fn is_saved(&self, answer: &Json) {
        let number = answer["ghost"]
            .as_str()
            .and_then(|g| g.strip_prefix('g')?.parse().ok());
        let Some(n) = number else { return };
        let mut session = self.host.session();
        let run = session.state().doc.run(n).cloned();
        match run {
            Some(run) => session.mark_run_saved(n, &run),
            None => session.mark_saved(n),
        }
    }

    /// How many drives and changed runs are nowhere but here, with one that has finished and that nobody has kept yet.
    pub fn unsaved(&self) -> usize {
        let session = self.host.session();
        let wheel = session.state().drive.wheel();
        let is_over = wheel.is_some_and(|w| {
            let persons = w.who == Caller::Person;
            !persons && w.finish_raw().is_some() && !w.is_kept
        });
        session.unsaved().len() + usize::from(is_over)
    }

    pub fn revision(&self) -> u64 {
        self.host.session().revision()
    }

    /// About what the ghosts and the undo steps take, in bytes.
    pub fn memory(&self) -> usize {
        self.host.session().memory()
    }

    /// The open track from above, as a PNG, and in numbers what is where on it.
    ///
    /// # Errors
    /// `not_now` without a track, `invalid`.
    pub fn picture(&mut self, look: &Look) -> Result<(Vec<u8>, Json), Error> {
        self.host.finish(&never);
        let session = self.host.session();
        let race = session.state().race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track is open"))?;
        let world = match race.world() {
            Some(w) => w.clone(),
            None => self.host.world(race.balloon)?,
        };
        crate::picture::draw(session.state(), &world, look)
    }

    /// What has changed since the last call, for whoever has asked to be told.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn look(&self) -> Seen {
        let session = self.host.session();
        let s = session.state();
        Seen {
            revision: session.revision(),
            track: s.race.as_ref().map(|r| r.source.name()),
            playback: (
                s.stage.transport.playing,
                s.stage.transport.ticks().to_bits(),
            ),
        }
    }

    fn notice(&mut self) {
        let now = self.look();
        let was = std::mem::replace(&mut self.seen, now.clone());
        let by = self.who.to_string();
        let mut tell = |e: EventName, changed: bool, params: Json| {
            if changed && self.wanted.contains(&e) {
                self.events.push(Event {
                    method: e.name(),
                    params,
                });
            }
        };
        tell(
            EventName::Track,
            now.track != was.track,
            json!({ "track": now.track }),
        );
        tell(
            EventName::Document,
            now.revision != was.revision,
            json!({ "revision": now.revision, "by": by }),
        );
        tell(
            EventName::Playback,
            now.playback != was.playback,
            json!({ "step": f64::from_bits(now.playback.1), "playing": now.playback.0 }),
        );
    }

    // --- what needs more than a session ---------------------------------------------------------------------

    fn of_the_host(
        &mut self,
        (spec, needs): (&Spec, &Needs),
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        if options.dry_run && spec.kind != CommandKind::Query {
            let text = "only edits and what writes a file can say what they would do";
            return Err(Error::unavailable("no_dry_run", text));
        }
        let now = self.host.session().revision();
        if options.if_revision.is_some_and(|r| r != now) {
            let e = Error::new(Kind::Conflict, "the project has been changed since then");
            return Err(e.with("why", "revision").with("revision", now));
        }
        match spec.name {
            "app.hello" => self.hello(&read(params)?),
            "commands.list" => Ok(list(&read(params)?)),
            "commands.get" => get(&read(params)?),
            "jobs.wait" => self.wait(&read(params)?, cancelled),
            "events.subscribe" => {
                let EventsSubscribe { events } = read(params)?;
                self.wanted = events.into_iter().collect();
                let names: Vec<&str> = self.wanted.iter().map(|e| e.name()).collect();
                Ok(json!({ "events": names }))
            }
            // One that comes in a batch, or alone in a script: whatever it could mean is done already.
            "calls.cancel" => {
                read::<tmds_session::CallsCancel>(params)?;
                Ok(json!({ "asked_to_stop": 0 }))
            }
            "tracks.list" => self.tracks_list(&read(params)?),
            "tracks.get" => self.tracks_get(&read(params)?),
            "tracks.open" => self.tracks_open(&read(params)?, options, cancelled),
            "library.list" => self.library_list(options),
            "models.export" => self.models_export(params, needs, options),
            "video.get_plan" | "video.export" => {
                let text = "a video is drawn by the app, and this studio has no window: use Save as video there";
                Err(Error::unavailable("needs_app", text))
            }
            _ => Err(Error::new(Kind::Internal, "the command is not connected")),
        }
    }

    fn hello(&self, p: &AppHello) -> Result<Json, Error> {
        if let Some(theirs) = &p.api {
            // Below 1.0 the second number counts like the first one does later.
            let of = |v: &str| {
                let mut n = v.split('.').map(|n| n.parse::<u32>().ok());
                let (first, second) = (n.next().flatten()?, n.next().unwrap_or(Some(0))?);
                Some(if first == 0 { (0, second) } else { (first, 0) })
            };
            if of(theirs).is_none() || of(theirs) != of(API) {
                let text = format!("this toolkit speaks version {API} of the interface");
                return Err(Error::unavailable("other_version", text).with("api", API));
            }
        }
        let session = self.host.session();
        let names = |all: &[Folder]| all.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        Ok(json!({
            "api": API,
            "version": env!("CARGO_PKG_VERSION"),
            "studio": "own",
            "session": self.id,
            "you": self.who.to_string(),
            "window": false,
            "game": self.host.tracks.is_some(),
            "track": session.state().race.as_ref().map(|r| r.source.name()),
            "revision": session.revision(),
            "rights": {
                "read": names(&self.rights.read),
                "write": names(&self.rights.write),
                "overwrite": self.rights.overwrite,
                "library": self.rights.library.is_some(),
            },
        }))
    }

    fn wait(&self, p: &JobsWait, cancelled: &dyn Fn() -> bool) -> Result<Json, Error> {
        if !self.host.finish(cancelled) {
            return Err(called_off());
        }
        let Some(id) = p.job else {
            return Ok(json!({ "state": "done" }));
        };
        let session = self.host.session();
        let made = session.made(id).map(|g| g.to_string());
        let file = session.made_file(id).and_then(tmds_session::last_part);
        match session.job(id) {
            None => Err(Error::new(Kind::NotFound, "there is no such job")),
            Some(JobState::Failed(e)) => Err(e.clone().with("job", id.to_string())),
            Some(state) => Ok(
                json!({ "job": id.to_string(), "state": word(state), "ghost": made, "file": file }),
            ),
        }
    }

    fn tracks_list(&self, p: &TracksList) -> Result<Json, Error> {
        let all = self.host.tracks()?.list().into_iter().filter_map(|t| {
            // Of platform and puzzle tracks only the file says it: tracks.get.
            let env = t.folder_environment;
            let has_ghosts = is_race(&t);
            let there = p.environment.is_none_or(|w| env.is_some_and(|e| w.is(e)));
            let fits = there && (has_ghosts || !p.with_ghosts);
            let env = env.map(environment);
            fits.then(|| json!({ "track": t.name(), "name": track_title(&t), "environment": env, "kind": kind(t.kind), "has_ghosts": has_ghosts, "can_drive": can_drive(&t) }))
        });
        Ok(json!({ "tracks": all.collect::<Vec<_>>() }))
    }

    fn tracks_get(&self, p: &TracksGet) -> Result<Json, Error> {
        let open = self.host.session().state().race.as_ref().map(|r| r.source);
        let track = p.track.map(|t| t.0).or(open);
        let track =
            track.ok_or_else(|| Error::needs("track", "no track is open: say which one"))?;
        let mut about = self.host.tracks()?.about(track)?;
        about["open"] = (open == Some(track)).into();
        Ok(about)
    }

    fn tracks_open(
        &mut self,
        p: &TracksOpen,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        let balloon = p.balloon.unwrap_or(0);
        let balloon = u8::try_from(balloon).ok().filter(|b| *b <= 2);
        let balloon = balloon.ok_or_else(|| Error::out_of_range("balloon", 0.0, 2.0))?;
        let job = self.host.open(p.track.0, balloon)?;
        // What is called off here goes on with the next call.
        if options.waits() && !self.host.finish(cancelled) {
            return Err(called_off().with("job", job.to_string()));
        }
        let session = self.host.session();
        let ghosts = session.state().race.iter().flat_map(|r| &r.ghosts);
        let ghosts: Vec<String> = ghosts.map(|g| g.key.to_string()).collect();
        let state = session.job(job).map_or("done", word);
        Ok(
            json!({ "job": job.to_string(), "state": state, "track": p.track.0.name(), "name": track_title(&p.track.0), "ghosts": ghosts }),
        )
    }

    fn models_export(
        &self,
        mut params: Json,
        needs: &Needs,
        options: &Options,
    ) -> Result<Json, Error> {
        let place = self.place("models.export", &mut params, needs)?;
        let p: ModelsExport = read(params)?;
        let own = self.host.session().own_track(&p.what, self.who);
        let own = own.transpose().map_err(|e| e.with("field", "what"))?;
        let what = crate::what(&p.what);
        if own.is_none() && what.is_none() {
            let text = format!("what: name {}", wanted::EXAMPLES);
            return Err(Error::invalid(text).with("field", "what"));
        }
        let wishes = Wishes {
            raised: p.raised,
            distance: p.distance,
            collision: p.collision,
            landscape: p.landscape,
            time_of_day: p.time_of_day.map(Into::into),
        };
        let failed = |why: String| Error::new(Kind::Failed, why).with("why", "cannot_read");
        let game = self.host.tracks()?;
        let made = match (&own, &what) {
            (Some(track), _) => game.model_of_own(track, &wishes),
            (None, Some(what)) => game.model(what, &wishes),
            (None, None) => Err(Refused::NotFound("there is no such thing".into())),
        };
        let made = made.map_err(|e| match e {
            Refused::NotFound(why) => Error::new(Kind::NotFound, why),
            Refused::Wish(why) => Error::invalid(why),
            Refused::Unreadable(why) => failed(why),
        })?;
        // Never a file with something missing that nobody was told of.
        if let Some(problem) = made.problems.first() {
            return Err(failed(problem.clone()));
        }
        let light = match p.light {
            ModelLight::Game => Light::Game,
            ModelLight::Program => Light::Program,
        };
        let file = made.write(light, made.first_look());
        let file = file.map_err(|e| failed(e.to_string()))?;
        let mut answer =
            json!({ "name": made.name, "triangles": file.triangles, "lost": file.lost });
        match place {
            Some(to) => put(to, &file.bytes, &mut answer, options)?,
            None => answer["bytes"] = to_base64(&file.bytes).into(),
        }
        Ok(answer)
    }

    fn library_list(&self, options: &Options) -> Result<Json, Error> {
        let needs = Needs {
            reads_stored: Some(String::new()),
            ..Needs::default()
        };
        self.rights.check(&needs)?;
        let place = self
            .rights
            .library
            .as_deref()
            .unwrap_or_else(|| "".as_ref());
        let item = |i: stored::Item| json!({ "stored": i.id, "name": i.name, "track": i.on, "added_utc_s": i.added });
        let all: Vec<Json> = stored::list(place)?.into_iter().map(item).collect();
        let mut out = json!({ "ghosts": all });
        if !options.names {
            leave_out_names("library.list", &mut out);
        }
        Ok(out)
    }
}

fn word(s: &JobState) -> &'static str {
    match s {
        JobState::Running => "running",
        JobState::Done => "done",
        JobState::Failed(_) => "failed",
    }
}

/// What the files of a command end in. Nothing: it makes a new folder.
fn ending(method: &str, params: &Json) -> &'static str {
    match method {
        "ghosts.import" | "ghosts.export" => "ghost",
        "video.export" if params["kind"] == "pictures" => "",
        "video.export" => "mp4",
        "models.export" => "glb",
        _ => "csv",
    }
}

fn is_race(t: &TrackSource) -> bool {
    t.kind == tmds_core::tracks::TrackKind::Race
}

fn called_off() -> Error {
    Error::new(Kind::Cancelled, "this call was called off")
}

fn bytes_of(file: &[u8]) -> Json {
    json!({ "bytes": to_base64(file) })
}

/// A place for a file, and how the caller has written it.
type To = (String, folders::Place);

/// Writes the file, or says what would happen.
fn put((path, place): To, bytes: &[u8], answer: &mut Json, options: &Options) -> Result<(), Error> {
    answer["path"] = path.into();
    answer["size"] = bytes.len().into();
    if options.dry_run {
        answer["dry_run"] = true.into();
        answer["would_replace"] = place.replaces.into();
        return Ok(());
    }
    answer["replaced"] = place.replaces.into();
    place.write(bytes)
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

/// The commands that fit, with a sentence each.
fn list(p: &CommandsList) -> Json {
    let words: Vec<String> = p
        .find
        .iter()
        .flat_map(|f| f.split_whitespace())
        .map(str::to_lowercase)
        .collect();
    let fits = |s: &&Spec| {
        let in_group = p
            .group
            .as_ref()
            .is_none_or(|g| s.name.split('.').next() == Some(g));
        let text = format!("{} {}", s.name, s.words()).to_lowercase();
        in_group && words.iter().all(|w| text.contains(w.as_str()))
    };
    let one = |s: &Spec| json!({ "method": s.name, "changes": s.changes(), "undo": s.can_be_undone(), "words": first_sentence(&s.words()) });
    let all: Vec<Json> = specs().filter(fits).map(one).collect();
    json!({ "commands": all })
}

/// Up to the first full stop that ends a sentence.
pub fn first_sentence(text: &str) -> &str {
    text.find(". ").map_or(text, |at| &text[..=at])
}

/// Everything about a command.
fn get(p: &CommandsGet) -> Result<Json, Error> {
    let found = spec(&p.method).and_then(|s| Some((s, help(s.name)?)));
    let (s, h) = found.ok_or_else(|| {
        Error::new(
            Kind::NotFound,
            "there is no such command; commands.list has them all",
        )
    })?;
    let example: Json = serde_json::from_str(h.example).unwrap_or_default();
    Ok(json!({
        "method": s.name,
        "changes": s.changes(),
        "undo": s.can_be_undone(),
        "words": s.words(),
        "params": s.schema(),
        "options": Options::schema(),
        "returns": h.returns,
        "example": { "method": s.name, "params": example },
        "dry_run": s.has_dry_run(),
        "needs": h.place.words(),
        "strangers": h.strangers,
    }))
}
