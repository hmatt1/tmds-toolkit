//! A studio without a window: a session, the game's tracks, and somebody who does its jobs at once.

use std::cell::Cell;
use std::hash::{Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::blocks::BlockName;
use tmds_core::build::Fits;
use tmds_core::build::shared::GameTrack;
use tmds_core::cars::CarLibrary;
use tmds_core::custom::{PackedTrack, WornTrack};
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{
    CustomSource, Medals, PlaceOptions, TimeOfDay, Track, TrackKind, TrackLibrary, TrackSource, fx,
};
use tmds_core::vfs::Vfs;
use tmds_models::Thing;
use tmds_models::wanted::{self, Refused, What, Wishes};
use tmds_session::build::BlockKit;
use tmds_session::own_blocks::{MadeBlock, try_out};
use tmds_session::{
    Error, Grounds, JobId, Kind, Race, Reader, Session, Shell, TrackName, can_drive,
};
use tmds_sim::trial::Course;

/// A track that has been read, for a session.
pub struct Opened {
    pub race: Race,
    pub reader: Option<Reader>,
    pub grounds: Option<Grounds>,
}

/// Where tracks come from: the game, or for tests something that is made up.
pub trait Tracks {
    fn list(&self) -> Vec<TrackSource> {
        TrackSource::with_track_table()
    }
    /// For a studio without a window. The app opens tracks its own way ([`crate::Host::open`]).
    ///
    /// # Errors
    /// It cannot be read, or nobody can drive on it here.
    fn open(&self, _track: TrackSource, _balloon: u8) -> Result<Opened, Error> {
        Err(Error::new(Kind::Internal, "tracks are opened by the app"))
    }
    /// Reads a track that somebody has built, wherever it comes from ([`Race::of`]).
    ///
    /// # Errors
    /// It cannot be placed or driven, or there is no game to place it with.
    fn open_own(&self, _track: &WornTrack, _balloon: u8) -> Result<Opened, Error> {
        Err(Error::unavailable("no_game", "no game is open"))
    }
    /// What `tracks.get` tells.
    ///
    /// # Errors
    /// It cannot be read.
    fn about(&self, track: TrackSource) -> Result<Json, Error>;
    /// The blocks to build with, if there is a game.
    fn blocks(&self) -> Option<Arc<BlockKit>> {
        None
    }
    /// Something to save as a 3D model.
    ///
    /// # Errors
    /// There is no such thing, it does not have what was wished for, or it cannot be read.
    fn model(&self, _what: &What, _wishes: &Wishes) -> Result<Thing, Refused> {
        Err(Refused::Unreadable("models are saved by the app".into()))
    }
    /// The same with a track that somebody has built.
    ///
    /// # Errors
    /// As [`Tracks::model`], or there is no game to place it with.
    fn model_of_own(&self, _track: &PackedTrack, _wishes: &Wishes) -> Result<Thing, Refused> {
        Err(Refused::NotFound("no game is open".into()))
    }
    /// The game's file, which is never written.
    fn file(&self) -> Option<&Path> {
        None
    }
}

/// The game, read once and only read. It stays until the program ends.
pub struct Game {
    file: PathBuf,
    vfs: Vfs<'static>,
    library: Arc<TrackLibrary>,
    cars: CarLibrary,
}

impl Game {
    /// # Errors
    /// In words: it cannot be read, or it is no game of ours.
    pub fn open(file: &Path) -> Result<&'static Self, String> {
        let bytes = std::fs::read(file).map_err(|e| format!("reading {}: {e}", file.display()))?;
        // One game for as long as the program runs, for all studios in it: so nobody has to own what others look into.
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let rom = Rom::open(bytes).map_err(|e| e.to_string())?;
        let vfs = Vfs::from_rom(&rom).map_err(|e| e.to_string())?;
        let library = TrackLibrary::from_rom(&rom, &vfs).map_err(|e| e.to_string())?;
        let cars = CarLibrary::from_vfs(&vfs).map_err(|e| e.to_string())?;
        Ok(Box::leak(Box::new(Self {
            file: std::fs::canonicalize(file).unwrap_or_else(|_| file.to_owned()),
            vfs,
            library: Arc::new(library),
            cars,
        })))
    }

    fn load(&self, track: TrackSource, balloon_variant: u8) -> Result<Track, String> {
        let options = PlaceOptions { balloon_variant };
        let track = self.library.load(&self.vfs, &track, options);
        track.map_err(|e| e.to_string())
    }

    /// Any track that has been placed with these balloons.
    fn placed(&'static self, track: Track, balloon: u8) -> Result<Opened, Error> {
        let game: &'static Game = self;
        let track = Arc::new(track);
        let chase = *game.library.chase1_params(track.placement.environment);
        let race = Race::of(Arc::clone(&track), chase)?;
        let reader: Reader = Box::new(move |g| {
            let path = g.path().ok_or("this track has no ghosts")?;
            let bytes = game.vfs.read_path(&path);
            bytes
                .map(|b| b.to_vec())
                .map_err(|e| format!("{path}: {e}"))
        });
        let grounds: Grounds = Box::new(move |with| {
            let placed;
            let on = if with == balloon {
                &*track
            } else {
                placed = track.with_balloons(&game.library, &game.vfs, with);
                placed.as_ref().map_err(ToString::to_string)?
            };
            let world = tmds_sim::World::load(&game.vfs, &game.library, &game.cars, on);
            let world = world.map_err(|e| e.to_string())?;
            Ok(Box::new(move || Ok(world)))
        });
        Ok(Opened {
            race,
            reader: Some(reader),
            grounds: Some(grounds),
        })
    }
}

/// What somebody means who asks for a model: a track also by its name in the app.
pub fn what(text: &str) -> Option<What> {
    let track = TrackName::parse(text).map(|t| What::Track(t.0));
    track.or_else(|| What::parse(text))
}

/// It cannot be read.
pub fn failed(why: String) -> Error {
    Error::new(Kind::Failed, why).with("why", "cannot_read")
}

/// The game's units of time in seconds.
fn seconds(raw: impl Into<f64>) -> f64 {
    raw.into() / 4096.0
}

pub fn environment(e: Environment) -> &'static str {
    match e {
        Environment::Stadium => "stadium",
        Environment::Desert => "desert",
        Environment::Rally => "rally",
    }
}

pub fn kind(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Race => "race",
        TrackKind::Platform => "platform",
        TrackKind::Puzzle => "puzzle",
        TrackKind::PuzzleLayout => "puzzle_layout",
        TrackKind::Prebuild => "prebuild",
    }
}

impl Tracks for &'static Game {
    fn open(&self, source: TrackSource, balloon: u8) -> Result<Opened, Error> {
        if source.as_custom().is_some() {
            let text = "a track that somebody has built is in a save, and saves are only opened in the app";
            return Err(Error::unavailable("own_track", text));
        }
        if !can_drive(&source) {
            let text = "only races, platform tracks and puzzles can be opened here; in tracks.list they have can_drive";
            return Err(Error::unavailable("no_race", text));
        }
        self.placed(self.load(source, balloon).map_err(failed)?, balloon)
    }

    fn open_own(&self, track: &WornTrack, balloon: u8) -> Result<Opened, Error> {
        let options = PlaceOptions {
            balloon_variant: balloon,
        };
        let from = CustomSource::PackedFile;
        // It may have no time of day yet. Nobody looks at it here.
        let time = Some(TimeOfDay::Day);
        let own = track.load(&self.library, &self.vfs, from, time, options);
        self.placed(own.map_err(|e| failed(e.to_string()))?.track, balloon)
    }

    fn about(&self, source: TrackSource) -> Result<Json, Error> {
        let t = self.load(source, 0).map_err(failed)?;
        about(&source, &t, &self.library, &self.vfs).map_err(failed)
    }

    fn blocks(&self) -> Option<Arc<BlockKit>> {
        let game: &'static Game = self;
        let work_out = move |env| Fits::from_game(&game.library, &game.vfs, env).ok();
        let kit = BlockKit::with_game(Arc::clone(&game.library), Box::new(work_out));
        let read = |of: TrackSource| of.has_track_table().then(|| game.load(of, 0).ok())?;
        let kit = kit.with_puzzles(self.library.puzzles(&self.vfs));
        let kit = kit.with_files(Box::new(|path| {
            let bytes = game.vfs.read_path(path);
            bytes.map(|b| b.to_vec()).map_err(|e| e.to_string())
        }));
        if let Ok(all) = GameTrack::all(&self.vfs) {
            kit.set_games_tracks(all);
        }
        // The way through a block takes some drives to find, and stays the same.
        let ways = std::sync::Mutex::new(std::collections::HashMap::new());
        let try_out = move |block: &MadeBlock, is_raised: bool, road: Option<u8>| {
            let game = tmds_sim::trial::Game {
                vfs: &game.vfs,
                tracks: &game.library,
                cars: &game.cars,
            };
            let BlockName { environment, id } = block.base;
            let mut ways = ways.lock().map_err(|e| e.to_string())?;
            let way = ways.entry((environment.index(), id, is_raised));
            let find = || Course::find_along(game, environment, id, is_raised, road);
            let way = *way.or_insert_with(find);
            drop(ways);
            try_out(game, block, way)
        };
        let kit = kit.with_trials(Box::new(try_out));
        Some(Arc::new(kit.with_tracks(Box::new(read))))
    }

    fn model(&self, what: &What, wishes: &Wishes) -> Result<Thing, Refused> {
        let title = tmds_session::track_title;
        wanted::make(what, wishes, &self.vfs, &self.library, &self.cars, title)
    }

    fn model_of_own(&self, track: &PackedTrack, wishes: &Wishes) -> Result<Thing, Refused> {
        let (from, options) = (CustomSource::PackedFile, PlaceOptions::default());
        let time = track.header.time_of_day.or(Some(TimeOfDay::Day));
        let track = WornTrack::from(track.clone());
        let own = track.load(&self.library, &self.vfs, from, time, options);
        let own = own.map_err(|e| Refused::Unreadable(e.to_string()))?;
        let title = tmds_session::track_title;
        wanted::track(&own.track, wishes, &self.vfs, &self.library, title)
    }

    fn file(&self) -> Option<&Path> {
        Some(&self.file)
    }
}

/// What `tracks.get` tells of a track that has been read.
///
/// # Errors
/// What a puzzle gives cannot be read.
pub fn about(
    source: &TrackSource,
    t: &Track,
    library: &TrackLibrary,
    vfs: &Vfs<'_>,
) -> Result<Json, String> {
    let time = |raw: Option<u32>| json!({ "time_raw": raw, "time_s": raw.map(seconds) });
    let medals = match t.medals {
        Medals::Race {
            author,
            gold,
            silver,
            bronze,
        } => json!({
            "author": time(u32::try_from(author).ok().filter(|t| *t > 0)),
            "gold": time(gold), "silver": time(silver), "bronze": time(bronze),
        }),
        // As few retries as that are enough; a time has to be less.
        Medals::Platform {
            gold_retries,
            silver_retries,
            bronze_retries,
        } => {
            let of = |n: Option<i32>| json!({ "respawns": n });
            json!({ "gold": of(gold_retries), "silver": of(silver_retries), "bronze": of(bronze_retries) })
        }
        _ => Json::Null,
    };
    // What a puzzle gives to build with.
    let stock = (source.kind == TrackKind::Puzzle)
        .then(|| library.puzzle_stock(vfs, source))
        .transpose()
        .map_err(|e| e.to_string())?;
    let environment_of = tmds_core::tracks::env_short(t.table.environment);
    let stock = stock.map(|all| {
        let one = |s: &tmds_core::tracks::Stock| {
            json!({ "block": format!("{environment_of}/{:#04x}", s.id), "count": s.count, "slot": s.slot })
        };
        all.iter().map(one).collect::<Vec<Json>>()
    });
    // With laps the line itself is counted as one by the game.
    let line = u8::from(t.table.lap_count > 1);
    let checkpoints = t.placement.checkpoint_count.saturating_sub(line);
    Ok(json!({
        "track": source.name(),
        "name": tmds_session::track_title(source),
        "environment": environment(t.table.environment),
        "kind": kind(source.kind),
        "laps": t.table.lap_count,
        "checkpoints": checkpoints,
        "blocks": t.table.pieces.len(),
        "medals": medals,
        "to_build_with": stock,
        "start_m": t.start.as_ref().map(|s| s.matrix.m[3].map(fx::to_f64)),
    }))
}

/// The session, and who works for it.
pub struct Headless {
    shell: Shell,
    /// The job of the track that was opened last, until its ghosts have been read.
    opening: Cell<Option<JobId>>,
    pub tracks: Option<Arc<dyn Tracks>>,
}

impl Headless {
    pub fn new(tracks: Option<Arc<dyn Tracks>>) -> Self {
        let shell = Shell::default();
        {
            let mut s = shell.session();
            s.without_window();
            s.set_blocks(tracks.as_ref().and_then(|t| t.blocks()));
            let since_1970 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let since_1970 = since_1970.unwrap_or_default();
            s.set_now(since_1970.as_secs());
            // Two studios do not begin in the same nanosecond of the same process.
            let mut chance = std::hash::DefaultHasher::new();
            (since_1970.as_nanos(), std::process::id()).hash(&mut chance);
            s.set_chance(chance.finish());
        }
        Self {
            shell,
            opening: Cell::new(None),
            tracks,
        }
    }

    pub fn session(&self) -> std::cell::RefMut<'_, Session> {
        self.shell.session()
    }

    /// Does everything that is waiting. `false` if `cancelled` said so before.
    pub fn finish(&self, cancelled: &dyn Fn() -> bool) -> bool {
        // Turns in which nothing was done: more than a few, and something waits that nobody will do.
        let mut idle = 0;
        while self.session().is_busy() && idle < 8 {
            if cancelled() {
                return false;
            }
            self.session().start_jobs();
            self.shell.answer_asks(|| !cancelled());
            idle += 1;
            loop {
                // In a line of its own: the work must not run while the session is borrowed.
                let slice = self.session().next_slice();
                let Some(mut slice) = slice else { break };
                let done = slice.go(|| !cancelled());
                self.session().give_back(slice);
                idle = 0;
                if !done {
                    return false;
                }
            }
            loop {
                let portion = self.session().next_portion();
                let Some(mut portion) = portion else { break };
                let done = portion.go(|| !cancelled());
                self.session().give_portion(portion);
                idle = 0;
                if !done {
                    return false;
                }
            }
            // Nothing else is left: the track is as open as it can be.
            if idle > 0
                && let Some(job) = self.opening.take()
            {
                self.session().end_job(job, Ok(()));
            }
        }
        true
    }

    /// Opens a track. Its job is done when its ghosts have been read ([`Headless::finish`]).
    ///
    /// # Errors
    /// No game, or the track's.
    pub fn open(&self, track: TrackSource, balloon: u8) -> Result<JobId, Error> {
        let opened = self.tracks()?.open(track, balloon)?;
        Ok(self.bring(opened, balloon))
    }

    /// Opens a track that somebody has built. It does not matter where it comes from: a save, a file, or an editor in which it has just been changed.
    ///
    /// # Errors
    /// No game, or the track's.
    pub fn open_own(&self, track: &WornTrack, balloon: u8) -> Result<JobId, Error> {
        let opened = self.tracks()?.open_own(track, balloon)?;
        Ok(self.bring(opened, balloon))
    }

    fn bring(&self, opened: Opened, balloon: u8) -> JobId {
        let studio = self.shell.studio();
        studio.bring_race(Some(opened.race), opened.reader);
        studio.bring_grounds(balloon, opened.grounds);
        let job = self.session().begin_job();
        self.opening.set(Some(job));
        job
    }

    /// What is driven on where the open track lies, with these balloons.
    ///
    /// # Errors
    /// No track is open, or it cannot be driven on.
    pub fn world(&self, balloon: u8) -> Result<tmds_sim::World, Error> {
        self.shell.world(balloon).map_err(failed)
    }

    /// # Errors
    /// Nobody has named a game.
    pub fn tracks(&self) -> Result<&dyn Tracks, Error> {
        let text = "there is no game: start with --game and the game's file";
        self.tracks
            .as_deref()
            .ok_or_else(|| Error::needs("game", text))
    }
}
