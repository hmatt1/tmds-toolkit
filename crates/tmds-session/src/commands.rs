//! The commands and queries of the trial. Their documentation is what is written above them here (`docs/studio/commands.md`).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tmds_core::ghosts::{Medal, Split, SplitPoint, split_difference};

use crate::clock::{Sight, WhenHidden};
use crate::document::{Document, EditCx, Part, StepId, Value, Whose};
use crate::drive::{COUNTDOWN, Driving, why_no_buttons};
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::jobs::{Import, JobId, JobState, Jobs};
use crate::kept::{LastDrive, finished, hold};
use crate::keys::Does;
use crate::lines::{LineColour, LinePart, Through, WidthIn};
use crate::names::{Change, GhostKey, GhostRef, Ghosts, Moment, TrackName, Which, steps_of};
use crate::own::{FileFrom, MAX_FILE, MAX_GHOSTS, MAX_MEMORY, MAX_OFFSET, SKINS, clean_name};
use crate::physics::StageName;
use crate::race::{Driver, Race, Recording};
use crate::registry::{Spec, commands, queries};
use crate::runs::{Press, RunButton, Variant};
use crate::session::{Behind, Session, Stage};
use crate::sounds::{EffectChange, Preset, SeenPreset};

/// What an edit is told besides the document.
pub struct Around<'a>(pub(crate) Sight<'a>);

/// A command that changes the document, and nothing else.
pub trait Edit {
    type Out: Serialize;
    /// For the list of steps, in words.
    fn words(&self) -> String;
    /// # Errors
    /// Why it does not work. Nothing has changed then.
    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Self::Out, Error>;
}

/// What a view command can change: everything but the document.
pub struct ViewCx<'a> {
    pub(crate) sight: Sight<'a>,
    pub(crate) stage: &'a mut Stage,
    pub(crate) drive: &'a mut Driving,
    /// The person's finished drives that are held, and the day: for what takes a drive's finish away.
    pub(crate) last: &'a mut Option<LastDrive>,
    pub(crate) earlier: &'a mut Vec<LastDrive>,
    pub(crate) today: Option<u32>,
    pub(crate) by: Caller,
    /// An edit to run right after it, as a step of its own.
    pub(crate) then: Option<GhostsSet>,
}

pub trait View {
    type Out: Serialize;
    /// # Errors
    /// Why it does not work. Nothing has changed then.
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Self::Out, Error>;
}

/// What a command that starts a job can do: nothing but that.
pub struct JobCx<'a> {
    pub(crate) sight: Sight<'a>,
    pub(crate) jobs: &'a mut Jobs,
    /// The number of the last ghost.
    pub(crate) ghosts: &'a mut u32,
    pub(crate) by: By,
    /// The place of what begins now among everybody's steps.
    pub(crate) begun: StepId,
}

pub trait Start {
    type Out: Serialize;
    /// # Errors
    /// Why it cannot begin. What goes wrong later is the job's error.
    fn run(self, cx: &mut JobCx<'_>) -> Result<Self::Out, Error>;
}

pub(crate) fn read<T: DeserializeOwned>(params: Json) -> Result<T, Error> {
    let mut params = match params {
        // No parameters at all are the same as none in it.
        Json::Null => serde_json::Map::new(),
        Json::Object(o) => o,
        _ => return Err(Error::invalid("parameters are an object, by their names")),
    };
    params.values_mut().for_each(write_whole);
    let params = Json::Object(params);
    T::deserialize(&params).map_err(|e| explain::<T>(&params, &e.to_string()))
}

/// Writes `-60.0` as `-60`: in many languages all numbers look like that, and it is the same number.
fn write_whole(v: &mut Json) {
    /// Up to here every whole number can be told from its neighbours.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    match v {
        Json::Array(all) => all.iter_mut().for_each(write_whole),
        Json::Object(all) => all.values_mut().for_each(write_whole),
        Json::Number(n) if n.is_f64() => {
            let whole = n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < EXACT);
            if let Some(f) = whole {
                *v = (f as i64).into();
            }
        }
        _ => {}
    }
}

/// What is wrong with parameters, and with which one. Each is tried alone: the first that is refused for its value is the one. Its name
/// is one of ours then, or it would have been refused for that.
fn explain<T: DeserializeOwned>(params: &Json, text: &str) -> Error {
    let refused = |(name, value): (&String, &Json)| {
        let alone = Json::Object([(name.clone(), value.clone())].into_iter().collect());
        let text = T::deserialize(&alone).err()?.to_string();
        let is_strange = text.starts_with(&format!("unknown field `{name}`"));
        (!is_strange && !text.starts_with("missing field")).then(|| (name.clone(), text))
    };
    // An unknown field is refused before any value is looked at, if it comes first.
    let found = params.as_object().into_iter().flatten().find_map(refused);
    match found {
        Some((name, text)) => {
            Error::invalid(format!("{name}: {}", without_input(&text))).with("field", name)
        }
        None => Error::invalid(without_input(text)),
    }
}

/// What serde says, without what was typed: that can be anything. Kept are its lists of what is possible, a field that is missing,
/// and our own sentences, which quote nothing.
fn without_input(text: &str) -> String {
    for what in ["unknown field", "unknown variant"] {
        if text.starts_with(what) {
            let possible = text.rsplit_once("`, expected ").map_or("", |(_, p)| p);
            return format!("{what}, expected {possible}");
        }
    }
    if text.ends_with("expected i32") {
        return "this has to be a whole number, and not a very large one".to_owned();
    }
    if text.starts_with("invalid") || text.starts_with("data did not match") {
        return "this is a value of the wrong kind".to_owned();
    }
    text.to_owned()
}

pub(crate) fn write(out: impl Serialize) -> Result<Json, Error> {
    serde_json::to_value(out)
        .map_err(|_| Error::new(Kind::Internal, "the result cannot be written"))
}

/// Nothing to say but that it worked.
#[derive(Serialize)]
pub struct Done {}

/// The rule for every number: outside its limits it is an error that names them.
pub(crate) fn within(what: &str, v: f64, (min, max): (f64, f64)) -> Result<f64, Error> {
    let fits = (min..=max).contains(&v);
    fits.then_some(v)
        .ok_or_else(|| Error::out_of_range(what, min, max))
}

const SPEEDS: (f64, f64) = (0.25, 4.0);
/// Steps that one command may drive: three minutes.
const DRIVEN: (f64, f64) = (-10_800.0, 10_800.0);
/// Not over the top, nor quite under the car.
const PITCH_DEG: (f64, f64) = (-89.0, 89.0);

/// Which cameras can be set so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhichCamera {
    Behind,
}

commands! {
    /// Plays from where the clock is, or from the start if it is at the end.
    View PlaybackPlay = "playback.play" {}
    optional {
        /// Whether the race goes on (`run`, the default) or waits (`wait`) while nobody can see it.
        when_hidden: WhenHidden,
        /// Whether the camera goes behind the car, if it is still at the view of the whole track in which a track opens. Not if it is
        /// left out; the app's own button asks for it.
        go_behind: bool,
    }

    /// Pauses.
    View PlaybackPause = "playback.pause" {} optional {}

    /// Goes to a moment of the race. Whether it plays or not stays as it is. While its ghosts are still being read nobody knows how long
    /// the race is: then a moment after its end becomes the end.
    View PlaybackSeek = "playback.seek" {
        /// The moment, from the start of the timeline to its last step: `{ "step": 753 }`, or `{ "race_s": 12.5 }`, which is the timeline
        /// in seconds. That is the race time of every ghost without an offset. In one ghost's own time, whatever its offset:
        /// `{ "of": { "ghost": "g12", "race_s": 12.5 } }`, or with `step`.
        at: Moment,
    } optional {}

    /// Goes some steps on, or back, from the step that is shown, and pauses there. The start and the end stop it. While the caller drives,
    /// these are updates of the drive, with the buttons that are held, or taken back from it: exactly so many, without any time, and from its end,
    /// also while the physics lab looks back. To look only there is `physics.step`. The person's finished drive is held as with `drive.back`.
    View PlaybackStep = "playback.step" {
        /// How many; below zero is back.
        steps: i32,
    } optional {}

    /// Changes how it plays. Fields that are left out stay.
    View PlaybackSet = "playback.set" {} optional {
        /// From 0.25 to 4; 1 is the game's speed. Below 1 the cars glide from step to step.
        speed: Option<f64>,
        /// Whether they glide at every speed, for screens that show more pictures than there are steps. Whoever drives then sees each step
        /// one later. The steps themselves stay as they are.
        smooth: Option<bool>,
        /// Whether the timeline begins with the countdown, 181 steps before the race clock, as a race does. A preference: it stays when
        /// another track is opened.
        countdown: Option<bool>,
    }

    /// Turns a camera. Fields that are left out stay, `null` puts one back.
    View CameraSet = "camera.set" {
        /// Which camera. So far only the one `behind` the car.
        of: WhichCamera,
    } optional {
        /// Around the car, in degrees; 0 is behind it, and 360 is once round.
        yaw_deg: Change<f64>,
        /// Up and down, in degrees, from -89 to 89; 0 is as in the game.
        pitch_deg: Change<f64>,
        /// How far away, as a share of the game's distance; from 0.5 to 8.
        distance: Change<f64>,
    }

    /// Changes ghosts. Fields that are left out stay, `null` puts one back to its default.
    Edit GhostsSet = "ghosts.set" {
        /// One or several of `gold`, `silver`, `bronze`, a ghost of the project like `g12`, `own` (all of those on the open track), `all`,
        /// `shown`, `followed`.
        ghosts: Ghosts,
    } optional {
        /// Whether they are shown. For medals this holds for every track. Of the project's own, 500 can be shown on one track.
        shown: Change<bool>,
        /// What one is called, in 1 to 64 letters. Medals keep their names.
        name: Change<String>,
        /// Which of the car's paints it wears, from 0 to 15.
        skin: Change<i32>,
        /// How many steps after the race clock it starts, from -108000 to 108000; below 0 is earlier.
        offset_steps: Change<i32>,
    }

    /// Adds a ghost from a file in the game's own format to the open track, as a ghost of the project. The answer has the job that reads the
    /// file, and the number the ghost will have. Undo takes it away again, or calls it off if it is not done yet. If 500 ghosts of the
    /// project are shown on this track, it comes in hidden. If the file has our block, the ghost has its buttons and its paint, and a job of its
    /// own drives them again to see whether they give this drive: `ghosts.get` tells.
    Job GhostsImport = "ghosts.import" {
        /// Where the file comes from. So far only `{ "bytes": "..." }`, in base64, at most 4 MiB.
        from: FileFrom,
    } optional {
        /// What it is called, in 1 to 64 letters. Its number, if it is left out.
        name: Option<String>,
        /// Where it was driven, like `sta/easy/0`. So far only the open track.
        track: Option<TrackName>,
    }

    /// Takes ghosts out of the project, with everything they have. Undo brings them back. A medal cannot be removed, only hidden.
    Edit GhostsRemove = "ghosts.remove" {
        /// One or several, like `g12`, or `own` for all of the open track.
        ghosts: Ghosts,
    } optional {}

    /// Makes the camera, the clock and the details follow a ghost. One that is hidden is shown, which is an edit of its own.
    View GhostsFollow = "ghosts.follow" {
        /// Which one, like `gold`.
        ghost: GhostRef,
    } optional {}

    /// Changes how the lines look that ghosts drive: for all ghosts, or for some of them where they differ. Fields that are left out stay,
    /// `null` puts one back to its default, or for a ghost to what holds for all.
    Edit LinesSet = "lines.set" {} optional {
        /// The ghosts this is for, as in `ghosts.set`. Without them it is for all that have no choice of their own.
        ghosts: Option<Ghosts>,
        /// Whether lines are drawn. Of a hidden ghost there is none in any case.
        shown: Change<bool>,
        /// How thick: from 0.5 to 40 points on the screen, or from 0.05 to 8 u in the world. **A trail has a thickness and a strength of its own**:
        /// `width`, `width_in` and `opacity` are for a trail if `part` is `trail`, by this command or already, and else for the other parts. What
        /// was chosen for the one is there again when it comes back.
        width: Change<f64>,
        /// What the width means: `screen`, the same everywhere, or `world`, a ribbon that lies on the track. Changed without a width, it
        /// begins with the usual one.
        width_in: Change<WidthIn>,
        /// How strong it is, from 0.05 to 1.
        opacity: Change<f64>,
        /// What is seen of it behind the track and the cars: `hidden`, `faint` or `full`, which puts it in front of everything.
        through: Change<Through>,
        /// Which part is shown: `whole`, `driven` (up to where the ghost is), `next` (where it will be soon) or `trail` (where it was just now,
        /// thinner and fainter the longer ago). With `trail` for all, the car that somebody drives has one, too. If nobody says, a trail is a ribbon in
        /// the world, 0.7 u broad and 0.65 strong; other lines are 3 points on the screen and 1. Another part changes neither length.
        part: Change<LinePart>,
        /// How many seconds `next` shows, from 0.5 to 60. Kept for later while another part is shown.
        next_s: Change<f64>,
        /// How many seconds a `trail` goes back, from 0.5 to 60; usually 2.5. Kept for later, too.
        trail_s: Change<f64>,
        /// `own`, which tells each ghost from the others, one colour like `#ff8800`, or colours by a value: `{ "by": "speed", "stops": [{ "at": 0, "colour": "#28be46" }, ...],
        /// "range": "shown" }`. `by` is `speed` (km/h), `acceleration` (km/h per second), `slide` (degrees) or `height` (m). 2 to 8 stops,
        /// each at a place from 0 to 1 in the range; without them green, yellow and red. `range` is what the `shown` ghosts have
        /// together, what each `ghost` has by itself, or `{ "min": 80, "max": 250 }`.
        colour: Change<LineColour>,
        /// Whether the scale of the colours is shown. The same for all, also if `ghosts` are given.
        legend: Change<bool>,
        /// `false` lets the ghosts go with all others again, before anything else that is given. With `true` or `false`, only what differs
        /// from how the line looks now is changed.
        own: Change<bool>,
    }

    /// Changes which sounds of the race are heard, and whose. All of it belongs to the project; whether there is any sound is `sound.set`.
    /// Fields that are left out stay, `null` puts one back to how it is in the game.
    Edit EffectsSet = "effects.set" {} optional {
        /// All sounds at once, before the others here: `as_in_the_game`, `everything`, `quiet`. What is seen stays as it is.
        preset: Option<Preset>,
        /// All that is seen at once, before the others here: `as_in_the_game`, `everything`, `nothing`. The sounds stay as they are. `everything` is
        /// without `guessed_braking`, and `nothing` leaves the pictures and lamps of the start. Without the game's race display whoever drives has
        /// the app's own.
        seen: Option<SeenPreset>,
        /// The full engine, by revolutions and gear: `{ "on": true, "whose": "all" }`. `whose` is `followed` or `all`; either can be left out.
        engine: Change<EffectChange>,
        /// The simple engine the game gives to the nearest other car. A car with the full one does not have this one, too.
        nearest_engine: Change<EffectChange>,
        /// The sound at a checkpoint and at the end of a lap. In the game only the player's own car has it.
        checkpoint: Change<EffectChange>,
        /// Tyres that slide.
        skid: Change<EffectChange>,
        /// Crashes.
        crash: Change<EffectChange>,
        /// The horn, for ghosts whose buttons are known.
        horn: Change<EffectChange>,
        /// The sound of a boost pad.
        boost_sound: Change<EffectChange>,
        /// The beeps of the countdown. It has no `whose`.
        countdown_beeps: Change<EffectChange>,
        /// 3, 2, 1, go over the picture. It has no `whose`.
        countdown_pictures: Change<EffectChange>,
        /// The lamps at the start: red, amber, green. Without them they stay red. It has no `whose`.
        start_lamps: Change<EffectChange>,
        /// The game's race display over the picture: clock, speed, laps and splits of whoever drives, or of the followed ghost. Without it
        /// whoever drives has the app's own. It has no `whose`.
        race_display: Change<EffectChange>,
        /// The picture comes from white where a race that is watched begins, and goes to white after the end of a drive. It has no `whose`.
        fades: Change<EffectChange>,
        /// The sky of the day turns slowly while the race goes on. It has no `whose`.
        turning_sky: Change<EffectChange>,
        /// The smoke of tyres that slide sideways, or of the front ones when a fast car brakes.
        tyre_smoke: Change<EffectChange>,
        /// The lamps for braking and for reverse gear, of cars whose buttons are known.
        car_lights: Change<EffectChange>,
        /// The lamps, and the smoke of front tyres, also for ghosts without buttons, whose braking can only be guessed. Often wrong, so it is off at
        /// first. It has no `whose`: that is for `car_lights` and `tyre_smoke` to say.
        guessed_braking: Change<EffectChange>,
        /// The view behind the car gets wider for a moment after a boost pad. It has no `whose`: there is only one view.
        boost_view: Change<EffectChange>,
    }

    /// Switches the sound on or off, and sets how loud it is. It is off at first, and no project switches it on. There is no sound while the
    /// race stands, is moved by hand, or plays at another speed than 1.
    View SoundSet = "sound.set" {} optional {
        /// Whether there is any.
        on: Change<bool>,
        /// From 0 to 1.
        volume: Change<f64>,
    }

    /// Gets the caller to the wheel on the open track, at the countdown, with the track's own car. The shown ghosts drive along. The answer has
    /// the job, which is done as soon as the car stands at the start. Whoever drives already begins anew. The person's race begins by itself when
    /// they can see it; a program's waits, paused, for `drive.resume` or `playback.step`.
    Drive DriveStart = "drive.start" {} optional {
        /// The car's paint, from 0 to 15. One that no ghost here wears, if it is left out.
        skin: Option<i32>,
        /// The ghost whose times are compared. The followed one, if it is left out.
        against: Option<GhostRef>,
    }

    /// Gets the caller to the wheel in the middle of a ghost's drive: everything before that moment is the ghost's. Only for a ghost whose
    /// buttons give exactly its drive. It waits, paused.
    Drive DriveTakeOver = "drive.take_over" {
        /// Which one, like `g12`.
        ghost: GhostRef,
        /// The moment, as in `playback.seek`.
        at: Moment,
    } optional {}

    /// Holds buttons, or lets them go. Fields that are left out stay as they are. A button that is pressed counts for one step at least.
    Drive DriveHold = "drive.hold" {} optional {
        /// Steers left. Left and right together: the one that was held first wins.
        left: Option<bool>,
        /// Steers right.
        right: Option<bool>,
        /// The console's A.
        accelerate: Option<bool>,
        /// The console's B: brakes and drives backwards; in the air it slows the car.
        brake: Option<bool>,
        /// The console's Down: slows the car in the air, and does nothing on the ground.
        down: Option<bool>,
        /// The console's Up, which does nothing in a race. A ghost's buttons can have it.
        up: Option<bool>,
        /// The console's X: back to the last checkpoint, when it is pressed. Before the first one, back to the start.
        respawn: Option<bool>,
        /// The console's Y: back to the start, when it is pressed. After the finish only `drive.restart` works.
        restart: Option<bool>,
        /// The console's R, the horn.
        horn: Option<bool>,
    }

    /// Holds the race while somebody drives.
    Drive DrivePause = "drive.pause" {} optional {}

    /// Lets the race go on. Where the simulation could not go on, it tries the same step again.
    Drive DriveResume = "drive.resume" {} optional {}

    /// Forgets what was driven after the moment that the physics lab looks at (`physics.step`), and waits there: `drive.resume` goes on. The person's
    /// finished drive is held first (`drive.keep_last`).
    Drive DriveFromHere = "drive.from_here" {} optional {}

    /// Goes back in time, at most to the first step there is, and forgets what was driven since: from the drive's end, also while the physics lab looks
    /// back (to look further back there is `physics.step`). It undoes a restart by the console's button,
    /// too. The race goes on from there, or still waits if it was paused.
    Drive DriveBack = "drive.back" {
        /// How many steps; 120 are two seconds.
        steps: i32,
    } optional {}

    /// Begins at the countdown again, also after the finish. What was driven is gone, unless it is kept; only the person's last finished drive and
    /// their fastest one are held (`drive.keep_last`). The clock runs on if it was running, else it stands still.
    Drive DriveRestart = "drive.restart" {} optional {
        /// Keeps what was driven until now as a ghost first.
        keep: bool,
    }

    /// Ends driving. The race can be watched again.
    Drive DriveStop = "drive.stop" {} optional {
        /// Keeps the drive as a ghost of the project, finished or not, with its buttons. That is an edit of its own.
        keep: bool,
        /// What that ghost is called, in 1 to 64 letters.
        name: Option<String>,
    }

    /// Makes a ghost of the person's last finished drive that they have not kept: after a restart, on another track, whenever. Of the open track, if there
    /// is one, or else of the track that was driven last.
    Drive DriveKeepLast = "drive.keep_last" {} optional {
        /// The fastest finished drive there that nobody has decided about, instead of the last one.
        fastest: bool,
        /// What that ghost is called, in 1 to 64 letters.
        name: Option<String>,
    }

    /// Brings back the kept drive that was undone last, with its number and its name.
    Drive DriveBringBack = "drive.bring_back" {} optional {}

    /// Sets the keys for one thing that the person can do while driving. Only the person can.
    Drive DriveSetKeys = "drive.set_keys" {
        /// What they do: `left`, `right`, `accelerate`, `brake`, `air_brake`, `respawn`, `horn`, `restart`, `back` (two seconds) or `pause`.
        does: Does,
        /// Up to 4 keys, like `["Up", "X"]`, each named by its place, as on an American keyboard. They do nothing else from now on. `null` puts the
        /// usual ones back.
        keys: Change<Vec<String>>,
    } optional {}

    /// Opens the timeline of a ghost: its buttons, or the steering of one that has none. The clock, the camera and the details follow it, and with
    /// buttons the race begins with its countdown.
    View TimelineOpen = "timeline.open" {
        /// Whose, like `g12` or `gold`.
        ghost: GhostRef,
    } optional {}

    /// Closes the timeline. A run in which nothing was changed goes with it; every other one stays in the list of ghosts.
    Run TimelineClose = "timeline.close" {} optional {}

    /// Makes a run: a copy whose buttons can be changed, beside what it is a copy of, which stays as it is. Of a ghost only if its buttons give exactly
    /// its drive; Y that was pressed after its finish is left out, since it would begin the race again if the run finishes later. Of a run it is a variant
    /// beside it, compared with the same ghost. At most 20 runs.
    Run RunsAdd = "runs.add" {
        /// The ghost or the run it is a copy of, like `g12`.
        of: GhostRef,
    } optional {
        /// What the run is called, in 1 to 64 letters.
        name: Option<String>,
        /// Whether its timeline opens and the view follows it. That is the person's window: not if it is left out.
        open: bool,
    }

    /// Replaces what some buttons of a run do in a stretch of time: drawing, stretching, deleting and pasting are all this. The run is driven again
    /// at once. Left and right cannot be held together, nor up and down: of two presses in one step the later one of the list counts.
    Edit RunsSetPresses = "runs.set_presses" {
        /// Which run, like `g13`.
        run: GhostRef,
        /// The first step of the stretch. The countdown is -181 to -1.
        from_step: i32,
        /// The end of the stretch, which is not included. Behind the end of the run it makes the run longer.
        to_step: i32,
        /// What is held then: `{ "button": "left", "from_step": 12, "to_step": 45 }`, each within the stretch.
        presses: Vec<Press>,
    } optional {
        /// The buttons that this is about: `left`, `right`, `accelerate`, `brake`, `down`, `up`, `respawn`, `horn`. All of them, if it is left out.
        buttons: Option<Vec<RunButton>>,
    }

    /// Moves what some buttons of a run do in a stretch of time to a later or an earlier one. It replaces what they did there.
    Edit RunsMovePresses = "runs.move_presses" {
        /// Which run, like `g13`.
        run: GhostRef,
        /// The first step of the stretch.
        from_step: i32,
        /// The end of the stretch, which is not included.
        to_step: i32,
        /// How many steps later; below 0 is earlier.
        by_steps: i32,
    } optional {
        /// The buttons that this is about, as in `runs.set_presses`.
        buttons: Option<Vec<RunButton>>,
    }

    /// Puts more time into a run. What is behind it happens later; a button that is held on both sides of the place stays held.
    Edit RunsInsertSteps = "runs.insert_steps" {
        /// Which run, like `g13`.
        run: GhostRef,
        /// The new steps come before this one.
        at_step: i32,
        /// How many.
        steps: i32,
    } optional {}

    /// Takes time out of a run, with everything that is pressed in it. What is behind it happens earlier.
    Edit RunsDeleteSteps = "runs.delete_steps" {
        /// Which run, like `g13`.
        run: GhostRef,
        /// The first step that goes.
        from_step: i32,
        /// The first one that stays again.
        to_step: i32,
    } optional {}

    /// Makes an ordinary ghost of a run, with the same number. Undo makes it a run again.
    Run RunsKeep = "runs.keep" {
        /// Which run, like `g13`.
        run: GhostRef,
    } optional {
        /// What the ghost is called, in 1 to 64 letters. As the run, if it is left out.
        name: Option<String>,
    }

    /// Makes a run longer that ends before the finish because its buttons do: those of its last step stay held until the car has finished. If it does
    /// not within ten seconds, nothing happens, and that is an error.
    Run RunsHoldLast = "runs.hold_last" {
        /// Which run, like `g13`.
        run: GhostRef,
    } optional {}

    /// Takes a run away. Undo brings it back.
    Run RunsDiscard = "runs.discard" {
        /// Which run, like `g13`.
        run: GhostRef,
    } optional {}

    /// Sounds the horn of the followed ghost, now and once. It is heard while the race plays and the sound is on. Whoever drives has it on a
    /// key of theirs: `drive.hold`.
    View SoundHorn = "sound.horn" {} optional {}

    /// Opens the physics lab: what happened to the followed ghost, or to whoever drives, in the step that led to the picture.
    View PhysicsOpen = "physics.open" {} optional {}

    /// Closes the physics lab. What it shows stays chosen. A drive that was looked back into shows its end again.
    View PhysicsClose = "physics.close" {} optional {}

    /// Chooses what the physics lab draws into the picture. Fields that are left out stay, `null` puts one back to how it is at first. Of a ghost without
    /// buttons only what is known or can be estimated is drawn.
    View PhysicsSetOverlays = "physics.set_overlays" {} optional {
        /// An arrow for each cause that changes the car's speed or direction: accelerations, all in one scale. The game gives the car no weight, so there
        /// are no forces in newtons.
        forces: Change<bool>,
        /// Where the car goes, and where it looks.
        speed: Change<bool>,
        /// Where each wheel meets the road, what was hit, and the triangles of the track that were touched.
        contacts: Change<bool>,
        /// The grip there is, and how much of it is needed. The game has one for the whole car, and only sideways.
        grip: Change<bool>,
        /// The shapes that can be hit now. The game drives on them, not on what is seen.
        collision: Change<bool>,
        /// The same, coloured by surface.
        surface: Change<bool>,
        /// The planes of checkpoints and finish lines.
        checkpoints: Change<bool>,
    }

    /// Looks at another step, so many on or back, and pauses there. Of a ghost that is `playback.step`. Of the caller's own drive it only looks: the
    /// drive stays whole and waits at its end, nothing new is driven, and `drive.resume` goes on from that end. `drive.from_here` goes on from the step
    /// that is looked at. Looking back reaches to the start of this attempt.
    View PhysicsStep = "physics.step" {
        /// How many; below zero is back. The first step and the last one stop it.
        steps: i32,
    } optional {}

    /// Goes some stages of a step on, or back, and pauses there. After the last stage comes the next step. The picture then shows the car as that
    /// stage has left it. Of the caller's own drive it only looks, as `physics.step` does.
    View PhysicsStepStages = "physics.step_stages" {
        /// How many of the ten stages in `physics.explain`; below zero is back.
        stages: i32,
    } optional {}

    /// Takes back the caller's own last edit. If somebody else has changed the same thing since, nothing happens.
    Undo EditUndo = "edit.undo" {} optional {}

    /// Does again what the caller has undone last, step by step, until their next edit. If somebody else has changed the same thing since, nothing
    /// happens.
    Undo EditRedo = "edit.redo" {} optional {}
}

queries! {
    /// Tells where the clock is, what it waits for, and what the followed ghost's race display would show: time, speed, lap, the last
    /// place where a time was taken, and the gap to every other ghost there.
    Query PlaybackGet = "playback.get" {} optional {}

    /// Lists the ghosts of the open track.
    Query GhostsList = "ghosts.list" {} optional {
        /// The project's ghosts of all other tracks as well, after them. This works without an open track, too.
        all_tracks: bool,
    }

    /// Tells about one ghost: its times and what is odd about it. While it is still being read, the error `not_ready` names the job. Of a
    /// ghost of the project whose track is not open, what is odd is not known, and `notes` is `null`.
    Query GhostsGet = "ghosts.get" {
        /// Which one, like `gold`.
        ghost: GhostRef,
    } optional {}

    /// Tells which sounds of the race are on, whose they are, and how sure they are for the followed ghost: `exact`, `worked_out` from where
    /// its car was, or `ours`, which the game does not play for a ghost.
    Query EffectsGet = "effects.get" {} optional {}

    /// Tells where a car is after a step, what it stands on, and what changed its velocity in it: of the followed ghost, or of whoever drives. Everything
    /// is exact for a drive whose buttons are known. Of other ghosts place, speed and steering are as recorded, what the wheels touch is estimated, and the
    /// rest is unknown.
    Query PhysicsGetStep = "physics.get_step" {} optional {
        /// Which ghost, like `gold`.
        ghost: Option<GhostRef>,
        /// Which moment, as in `playback.seek`. The one that is shown, if it is left out.
        at: Option<Moment>,
    }

    /// Explains a step: sentences, and every equation of the game with its numbers, their units and where each of them is from. The step is the one that led to
    /// the moment. Without usable buttons there are only sentences.
    Query PhysicsExplain = "physics.explain" {} optional {
        /// Which ghost, like `g12`. The followed one, or whoever drives, if it is left out.
        ghost: Option<GhostRef>,
        /// Which moment, as in `playback.seek`. The one that is shown, if it is left out.
        at: Option<Moment>,
        /// Only this stage: `input`, `surface`, `engine`, `push`, `grip`, `move`, `air`, `contacts`, `springs` or `result`.
        stage: Option<StageName>,
    }

    /// Gives a ghost of the project as a file: the game's own format, with the buttons behind it if it has them, and the paint it wears now.
    Query GhostsExport = "ghosts.export" {
        /// Which one, like `g12`.
        ghost: GhostRef,
        /// Where it goes. So far only `return`: the answer has the bytes, in base64.
        to: Target,
    } optional {}

    /// Tells which buttons a ghost was driven with. Only for one that has them.
    Query GhostsGetButtons = "ghosts.get_buttons" {
        /// Which one, like `g12`.
        ghost: GhostRef,
    } optional {
        /// Only from this step of its own on. The countdown is below 0.
        from_step: Option<i32>,
        /// Only up to this one, which is not included.
        to_step: Option<i32>,
    }

    /// Tells what a run comes to: how it ends, its times against those of the ghost it was copied from, and from which step on it is another drive.
    Query RunsGet = "runs.get" {
        /// Which run, like `g13`.
        run: GhostRef,
    } optional {
        /// Tells where the car is before this step, how fast it is and which way it goes.
        at_step: Option<i32>,
    }

    /// Drives variants of a run without changing anything, for programs that search for a better one. A call stops after `most_steps` and says how many
    /// variants it has tried; the others are for the next call. Each variant is driven from its first other button on, so late changes cost little.
    Query RunsTry = "runs.try" {
        /// The run they are variants of, like `g13`.
        run: GhostRef,
        /// `{ "changes": [{ "from_step": 60, "to_step": 90, "presses": [...], "buttons": [...] }] }`, each change as in `runs.set_presses`.
        variants: Vec<Variant>,
    } optional {
        /// Where to stop. The end of the buttons, or the finish, if it is left out.
        until_step: Option<i32>,
        /// Tells for each variant where the car is before this step, how fast it is and which way it goes.
        at_step: Option<i32>,
        /// After how many steps the call stops, at most 100000. 10000, if it is left out: the window stands still for as long as a call takes, and that is
        /// about a hundredth of a second. More is for when nobody looks.
        most_steps: Option<u32>,
    }

    /// Tells how lines look. All of the answer can be given to `lines.set`. `own`: whether the ghost has any choice of its own.
    Query LinesGet = "lines.get" {} optional {
        /// The line of this ghost, like `gold`. Without it, what holds for all that have no choice of their own.
        ghost: Option<GhostRef>,
    }

    /// Tells what the colours of a line stand for: the values from the lowest to the highest colour, and their unit. What is beyond them has the
    /// same colour as they. A range that is found by itself leaves out a twentieth of the drive at each end. All of it is `null` for a line
    /// of one colour.
    Query LinesGetLegend = "lines.get_legend" {} optional {
        /// Whose line, like `gold`. The followed ghost's, if it is left out.
        ghost: Option<GhostRef>,
    }

    /// Tells who drives, how, and what has happened; and after a drive what it came to.
    Query DriveGet = "drive.get" {} optional {}

    /// Tells how far a job is.
    Query JobsGet = "jobs.get" {
        /// Which one, like `j7`.
        job: JobId,
    } optional {}
}

/// Where something is written to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Return,
}

/// Every command and query.
pub fn specs() -> impl Iterator<Item = &'static Spec> {
    COMMANDS.iter().chain(QUERIES)
}

// --- playback -----------------------------------------------------------------------------------------------

impl ViewCx<'_> {
    /// The clock is nobody else's while somebody drives.
    fn nobody_drives(&self) -> Result<(), Error> {
        self.drive.in_the_way_of(self.by).map_or(Ok(()), Err)
    }

    /// There is a race, and somebody in it, as far as is known yet.
    fn needs_ghosts(&self) -> Result<(), Error> {
        let race = self.sight.race;
        let Some(race) = race else {
            return Err(Error::needs("track", "no track with ghosts is open"));
        };
        let any = race.on(self.sight.doc).next().is_some();
        if !any || self.sight.is_ready() && !self.sight.anyone() {
            return Err(Error::needs("ghost", "no ghost is shown"));
        }
        Ok(())
    }
}

impl View for PlaybackPlay {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.nobody_drives()?;
        cx.needs_ghosts()?;
        let t = &mut cx.stage.transport;
        t.when_hidden = self.when_hidden;
        t.play(cx.sight);
        t.went_behind += u64::from(self.go_behind);
        Ok(Done {})
    }
}

impl View for PlaybackPause {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.stage.transport.playing = false;
        Ok(Done {})
    }
}

/// Where the clock is now.
#[derive(Serialize)]
pub struct AtStep {
    pub step: f64,
    /// While the caller drives: how many steps it were, which can be fewer than asked for, and how the drive stands, as in `drive.get`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub driven: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<&'static str>,
}

impl AtStep {
    fn at(step: f64) -> Self {
        Self {
            step,
            driven: None,
            state: None,
        }
    }
}

/// The step of the timeline that is meant.
pub(crate) fn step_of(sight: &Sight<'_>, at: Moment) -> Result<f64, Error> {
    Ok(match at {
        Moment::Step(n) => n,
        Moment::RaceS(s) => steps_of(s),
        Moment::Of(own) => {
            let key = resolve(sight, own.ghost)?;
            let entry = sight.race.and_then(|r| r.entry(key));
            own.step + entry.map_or(0.0, |e| f64::from(e.offset))
        }
    })
}

impl View for PlaybackSeek {
    type Out = AtStep;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<AtStep, Error> {
        cx.nobody_drives()?;
        if cx.sight.race.is_none() {
            return Err(Error::needs("track", "no track with ghosts is open"));
        }
        let ticks = step_of(&cx.sight, self.at)?;
        let start = cx.sight.start();
        if !cx.sight.is_ready() {
            if !(ticks.is_finite() && ticks >= start) {
                let text = format!("the race begins at step {start}");
                return Err(Error::invalid(text).with("min", start));
            }
        } else if cx.sight.anyone() {
            within("the step", ticks, (start, cx.sight.end()))?;
        }
        let t = &mut cx.stage.transport;
        t.seek(cx.sight, ticks);
        Ok(AtStep::at(t.ticks()))
    }
}

impl View for PlaybackStep {
    type Out = AtStep;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<AtStep, Error> {
        // Whole steps are looked at whole.
        cx.stage.lab.at = None;
        if cx.sight.race.is_none() {
            return Err(Error::needs("track", "no track with ghosts is open"));
        }
        if let Some(e) = cx.drive.not_there_yet(cx.by) {
            return Err(e);
        }
        if let Driving::At(w) = &mut *cx.drive
            && w.who == cx.by
        {
            within("steps", f64::from(self.steps), DRIVEN)?;
            let race = cx.sight.race.filter(|_| self.steps < 0);
            let finished = race.and_then(|r| finished(r, w, cx.today, false));
            let driven = Some(w.step(self.steps));
            // As with `drive.back`: whatever goes back over a finish, the finished drive is not lost.
            if let Some(new) = finished.filter(|_| w.finish_raw().is_none()) {
                hold(cx.last, cx.earlier, new);
            }
            return Ok(AtStep {
                step: w.step_now() as f64,
                driven,
                state: Some(w.state_name()),
            });
        }
        cx.nobody_drives()?;
        let t = &mut cx.stage.transport;
        t.playing = false;
        t.seek(cx.sight, t.ticks().floor() + f64::from(self.steps));
        Ok(AtStep::at(t.ticks()))
    }
}

impl View for PlaybackSet {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        let speed = self.speed.map(|v| within("speed", v, SPEEDS));
        let t = &mut cx.stage.transport;
        t.speed = speed.transpose()?.unwrap_or(t.speed);
        t.smooth = self.smooth.unwrap_or(t.smooth);
        t.countdown = self.countdown.unwrap_or(t.countdown);
        Ok(Done {})
    }
}

// --- camera -------------------------------------------------------------------------------------------------

/// How the camera behind the car stands now.
#[derive(Serialize)]
pub struct CameraIs {
    pub yaw_deg: f64,
    pub pitch_deg: f64,
    pub distance: f64,
}

impl View for CameraSet {
    type Out = CameraIs;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<CameraIs, Error> {
        let WhichCamera::Behind = self.of;
        let b = cx.stage.behind;
        // What stays does not go there and back through degrees, which would turn it a little each time.
        let yaw = match self.yaw_deg {
            Change::Keep => b.yaw,
            Change::Reset => 0.0,
            Change::To(deg) if deg.is_finite() => (deg % 360.0).to_radians() as f32,
            Change::To(_) => return Err(Error::invalid("yaw_deg is not a number")),
        };
        let pitch = match self.pitch_deg {
            Change::Keep => b.pitch,
            Change::Reset => 0.0,
            Change::To(deg) => within("pitch_deg", deg, PITCH_DEG)?.to_radians() as f32,
        };
        let (near, far) = Behind::DISTANCES;
        let distance = match self.distance {
            Change::Keep => b.distance,
            Change::Reset => 1.0,
            Change::To(d) => within("distance", d, (near.into(), far.into()))? as f32,
        };
        let b = &mut cx.stage.behind;
        *b = Behind {
            yaw,
            pitch,
            distance,
        };
        Ok(CameraIs {
            yaw_deg: f64::from(b.yaw).to_degrees(),
            pitch_deg: f64::from(b.pitch).to_degrees(),
            distance: f64::from(b.distance),
        })
    }
}

// --- ghosts -------------------------------------------------------------------------------------------------

pub(crate) fn still_read(job: JobId) -> Error {
    let e = Error::new(Kind::NotReady, "this ghost is still being read");
    e.with("job", job.to_string())
}

/// The ghost that is meant, if it is one of the open track.
pub(crate) fn resolve(sight: &Sight<'_>, g: GhostRef) -> Result<GhostKey, Error> {
    let elsewhere = || Error::needs("track", "that ghost's track is not open");
    let here = sight.race.map(|r| r.source);
    if g.track.is_some() && g.track != here {
        return Err(elsewhere());
    }
    let is_here = sight.race.is_some_and(|r| r.entry(g.key).is_some());
    match g.key {
        // Whether medals are shown can be chosen before there is a race.
        GhostKey::Medal(_) => Ok(g.key),
        GhostKey::Number(_) if is_here => Ok(g.key),
        GhostKey::Number(n) => Err(match (sight.coming.get(&n), sight.doc.track_of(n)) {
            (Some(job), _) => still_read(*job),
            (_, Some(track)) => elsewhere().with("track", track.name()),
            (None, None) => Error::new(Kind::NotFound, "there is no such ghost"),
        }),
    }
}

/// For the list of steps: `gold, silver, g3, ...`.
pub(crate) fn names(ghosts: &Ghosts) -> String {
    let name = |w: &Which| match w {
        Which::All => "all".to_owned(),
        Which::Own => "all of the project's".to_owned(),
        Which::Shown => "the shown".to_owned(),
        Which::Followed => "the followed".to_owned(),
        Which::One(g) => g.key.to_string(),
    };
    let names: Vec<String> = ghosts.0.iter().take(3).map(name).collect();
    let more = if ghosts.0.len() > 3 { ", ..." } else { "" };
    format!("{}{more}", names.join(", "))
}

/// The ghosts an edit is about. The project's own can be of a track that is not open.
pub(crate) fn meant(ghosts: &Ghosts, sight: &Sight<'_>) -> Result<Vec<GhostKey>, Error> {
    // Of the open track; without one the medals, which are the same for all.
    let all = || match sight.race {
        Some(r) => r.ghosts.iter().map(|e| e.key).collect(),
        None => Medal::ALL.map(GhostKey::Medal).to_vec(),
    };
    let mut keys = Vec::new();
    for w in &ghosts.0 {
        match w {
            Which::All => keys.extend(all()),
            Which::Own => {
                if sight.race.is_none() {
                    return Err(Error::needs("track", "no track with ghosts is open"));
                }
                keys.extend(all().into_iter().filter(|k| k.medal().is_none()));
            }
            Which::Shown => {
                let on = all().into_iter().filter(|k| Race::is_on(sight.doc, *k));
                keys.extend(on);
            }
            Which::Followed => {
                let focus = sight.race.and_then(|r| r.focus(sight.doc, sight.followed));
                let nobody = || Error::needs("ghost", "no ghost is followed");
                keys.push(focus.ok_or_else(nobody)?.0);
            }
            Which::One(g) => match g.key {
                GhostKey::Number(n) if sight.doc.has(n) => keys.push(g.key),
                _ => keys.push(resolve(sight, *g)?),
            },
        }
    }
    Ok(keys)
}

/// A field that was given as the value of a part; `None` if it was left out.
pub(crate) fn given<T, V>(
    field: Change<T>,
    value: impl FnOnce(T) -> Result<V, Error>,
) -> Result<Option<Option<V>>, Error> {
    Ok(match field {
        Change::Keep => None,
        Change::Reset => Some(None),
        Change::To(v) => Some(Some(value(v)?)),
    })
}

fn whole(what: &str, v: i32, (min, max): (i32, i32)) -> Result<Value, Error> {
    within(what, f64::from(v), (f64::from(min), f64::from(max)))?;
    Ok(Value::Number(v))
}

impl Edit for GhostsSet {
    type Out = Done;

    fn words(&self) -> String {
        let fields = [
            (self.name != Change::Keep, "Rename"),
            (self.skin != Change::Keep, "Repaint"),
            (self.offset_steps != Change::Keep, "Move the start of"),
        ];
        let mut given = fields.iter().filter(|(given, _)| *given);
        let what = match (self.shown, given.next(), given.next()) {
            (Change::To(true), None, _) => "Show",
            (Change::To(false), None, _) => "Hide",
            (Change::Keep, Some((_, what)), None) => what,
            _ => "Change",
        };
        format!("{what} {}", names(&self.ghosts))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        let sight = &around.0;
        let keys = meant(&self.ghosts, sight)?;
        let shown = given(self.shown, |on| Ok(Value::Flag(on)))?;
        let name = given(self.name, |n| Ok(Value::Text(clean_name(&n)?)))?;
        let skin = given(self.skin, |v| whole("skin", v, (0, i32::from(SKINS) - 1)))?;
        let limits = (-MAX_OFFSET, MAX_OFFSET);
        let offset = given(self.offset_steps, |v| whole("offset_steps", v, limits))?;
        for key in keys {
            if let Some(v) = &shown {
                let part = match key {
                    GhostKey::Medal(m) => Part::MedalShown(m),
                    GhostKey::Number(n) => Part::Shown(n),
                };
                cx.set(part, v.clone());
            }
            if let Some(v) = &name {
                let GhostKey::Number(n) = key else {
                    return Err(Error::invalid("a medal keeps its name"));
                };
                // Without a name it would be gone.
                let number = || Value::Text(key.to_string().into());
                cx.set(Part::Name(n), Some(v.clone().unwrap_or_else(number)));
            }
            if skin.is_none() && offset.is_none() {
                continue;
            }
            let whose = match (key, sight.race) {
                (GhostKey::Number(n), _) => Whose::Own(n),
                (_, Some(r)) => Whose::of(r.source, key),
                (_, None) => return Err(Error::needs("track", "no track with ghosts is open")),
            };
            if let Some(v) = &skin {
                cx.set(Part::Skin(whose), v.clone());
            }
            if let Some(v) = &offset {
                cx.set(Part::Offset(whose), v.clone());
            }
        }
        Ok(Done {})
    }
}

impl Edit for GhostsRemove {
    type Out = Done;

    fn words(&self) -> String {
        format!("Remove {}", names(&self.ghosts))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        for key in meant(&self.ghosts, &around.0)? {
            match key {
                GhostKey::Number(n) => cx.remove(n),
                GhostKey::Medal(_) => {
                    let text = "a medal cannot be removed, only hidden; own means all others";
                    return Err(Error::invalid(text));
                }
            }
        }
        Ok(Done {})
    }
}

/// Whether the project can take one more file of so many bytes, with those that are on their way. What they take once they are decoded is
/// known only then, and checked again ([`Document::check`]).
fn room_for(
    doc: &Document,
    (mut count, mut memory): (usize, usize),
    bytes: usize,
) -> Result<(), Error> {
    for (_, file) in doc.own_ghosts() {
        count += 1;
        memory += file.memory();
    }
    if count >= MAX_GHOSTS {
        return Err(Error::too_large("ghosts in a project", MAX_GHOSTS));
    }
    if memory + bytes > MAX_MEMORY {
        return Err(Error::too_large("bytes of ghosts in a project", MAX_MEMORY));
    }
    Ok(())
}

/// The job, and what it will make.
#[derive(Serialize)]
pub struct Importing {
    pub job: String,
    pub ghost: String,
}

impl Start for GhostsImport {
    type Out = Importing;

    fn run(self, cx: &mut JobCx<'_>) -> Result<Importing, Error> {
        let race = cx.sight.race;
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        if self.track.is_some_and(|t| t.0 != race.source) {
            return Err(Error::needs("track", "that track is not open"));
        }
        if self.from.0.len() > MAX_FILE {
            return Err(Error::too_large("bytes in a ghost file", MAX_FILE));
        }
        let name = self.name.map(|n| clean_name(&n)).transpose()?;
        room_for(cx.sight.doc, cx.jobs.load(), self.from.0.len())?;
        *cx.ghosts += 1;
        let import = Import {
            by: cx.by,
            begun: cx.begun,
            track: race.source,
            number: *cx.ghosts,
            name,
            file: self.from,
        };
        let job = cx.jobs.import(import, race.track.clone());
        Ok(Importing {
            job: job.to_string(),
            ghost: GhostKey::Number(*cx.ghosts).to_string(),
        })
    }
}

impl View for GhostsFollow {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        let key = resolve(&cx.sight, self.ghost)?;
        cx.stage.followed = key;
        let hidden = !Race::is_on(cx.sight.doc, key);
        cx.then = hidden.then(|| GhostsSet {
            shown: true.into(),
            ..GhostsSet::of(key)
        });
        Ok(Done {})
    }
}

/// What was taken back.
#[derive(Serialize)]
pub struct Undone {
    /// In words; `null` when there was nothing to undo.
    pub undone: Option<String>,
}

/// What was done again.
#[derive(Serialize)]
pub struct Redone {
    /// In words; `null` when there was nothing.
    pub redone: Option<String>,
}

impl EditUndo {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Undone, Error> {
        s.run_undo(by)
    }
}

impl EditRedo {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Redone, Error> {
        s.run_redo(by)
    }
}

// --- queries ------------------------------------------------------------------------------------------------

/// Where a time is taken. Numbers and laps count from 1, and a checkpoint's number is the one on the track's markers.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PointIs {
    Checkpoint { number: u32, lap: u32 },
    LapEnd { lap: u32 },
    Finish,
}

impl From<SplitPoint> for PointIs {
    fn from(p: SplitPoint) -> Self {
        match p {
            SplitPoint::Checkpoint { lap, checkpoint } => Self::Checkpoint {
                number: checkpoint + 1,
                lap: lap + 1,
            },
            SplitPoint::LapEnd { lap } => Self::LapEnd { lap: lap + 1 },
            SplitPoint::Finish => Self::Finish,
        }
    }
}

#[derive(Serialize)]
pub struct SplitIs {
    pub at: PointIs,
    pub time_raw: u32,
}

impl From<&Split> for SplitIs {
    fn from(s: &Split) -> Self {
        Self {
            at: s.point.into(),
            time_raw: s.time_raw,
        }
    }
}

/// The time at a place minus another ghost's there: below zero is ahead.
#[derive(Serialize)]
pub struct GapIs {
    pub to: String,
    pub gap_raw: i32,
}

#[derive(Serialize)]
pub struct LastSplitIs {
    #[serde(flatten)]
    pub split: SplitIs,
    /// To every other ghost of the track that has been read, shown or not.
    pub gaps: Vec<GapIs>,
}

pub(crate) fn gaps(race: &Race, but: Option<GhostKey>, s: &Split) -> Vec<GapIs> {
    let others = race.ghosts.iter().filter(|e| Some(e.key) != but);
    let gap = |e: &crate::race::Entry| {
        let theirs = race.driver(e.key)?.ghost.time_at(s.point)?;
        Some(GapIs {
            to: e.key.to_string(),
            gap_raw: split_difference(s.time_raw, theirs).raw,
        })
    };
    others.filter_map(gap).collect()
}

#[derive(Serialize)]
pub struct PlaybackIs {
    pub track: Option<String>,
    pub playing: bool,
    /// Why the clock stands though it is playing: `loading`, `held`, `hidden`, `no_picture`.
    pub waiting: Option<&'static str>,
    pub step: f64,
    /// Where the timeline begins and ends. Below 0 is a ghost that starts before the race clock.
    pub first_step: f64,
    pub last_step: f64,
    pub speed: f64,
    pub followed: Option<String>,
    /// As the game's clock shows it: it stops at the finish.
    pub race_time_raw: Option<i32>,
    pub kmh: Option<i32>,
    pub lap: Option<u32>,
    pub laps: Option<u32>,
    pub last_split: Option<LastSplitIs>,
    pub finished: Option<bool>,
    /// The recording is over, and the car only stands there.
    pub ended: Option<bool>,
}

impl PlaybackGet {
    fn get(self, s: &Session) -> Result<PlaybackIs, Error> {
        let s = s.state();
        let t = &s.stage.transport;
        let race = s.race.as_ref();
        let focus = s.focus();
        let live = focus.map(|(k, d)| d.live(s.own_ticks(k)));
        let live = live.as_ref();
        let last_split = || {
            let (key, d) = focus?;
            let s = d.splits.get(live?.passed.checked_sub(1)?)?;
            Some(LastSplitIs {
                split: s.into(),
                gaps: gaps(race?, Some(key), s),
            })
        };
        Ok(PlaybackIs {
            track: race.map(|r| r.source.name()),
            playing: t.playing,
            waiting: s.waiting(),
            step: t.ticks(),
            // The countdown of whoever drives is before it.
            first_step: s.start().min(t.ticks()),
            last_step: s.end(),
            speed: t.speed,
            followed: focus.map(|(k, _)| k.to_string()),
            race_time_raw: live.map(|l| l.raw),
            kmh: live.map(|l| l.kmh),
            lap: live.map(|l| l.lap.0),
            laps: live.map(|l| l.lap.1),
            last_split: last_split(),
            finished: live.map(|l| l.finished),
            ended: live.map(|l| l.ended),
        })
    }
}

#[derive(Serialize)]
pub struct GhostIs {
    pub ghost: String,
    pub track: String,
    pub name: String,
    /// `null` until it has been read, and for one that has not finished.
    pub time_raw: Option<u32>,
    pub shown: bool,
    pub skin: u8,
    pub offset_steps: i32,
    /// `waiting`, `reading`, `ready`, `failed`, or `elsewhere` while its track is not open.
    pub state: &'static str,
    pub job: Option<String>,
    pub why: Option<String>,
    /// Whether it has buttons, and what is known of them: see [`ButtonsAre`].
    pub buttons: &'static str,
}

/// What is known of a ghost's buttons.
#[derive(Serialize)]
pub struct ButtonsAre {
    /// Without any: `medal`, `plain_file`, `damaged`, `newer`. With: `not_yet`, `checking`, `same`, `differs`, `not_checked`; and
    /// `run`, whose buttons can be changed.
    pub state: &'static str,
    /// While it is checking.
    pub job: Option<String>,
    /// Where the difference arose: in one of these steps, both included.
    pub from_step: Option<i64>,
    pub to_step: Option<i64>,
    /// What has shown it: `state`, `place`, `times`, `header`, `respawns`, `stopped` or `back_to_start`.
    pub what: Option<&'static str>,
    /// The version of the physics that wrote them, and of these here. With another one a difference is no wonder.
    pub sim_version: Option<u16>,
    pub sim_version_here: u16,
    pub why: Option<String>,
}

fn buttons_of(s: &crate::session::State, key: GhostKey) -> ButtonsAre {
    use crate::drive::Check;
    let mut out = ButtonsAre {
        state: "not_yet",
        job: None,
        from_step: None,
        to_step: None,
        what: None,
        sim_version: None,
        sim_version_here: tmds_sim::SIM_VERSION,
        why: None,
    };
    let GhostKey::Number(n) = key else {
        out.state = "medal";
        return out;
    };
    if s.doc.run(n).is_some() {
        (out.state, out.sim_version) = ("run", Some(tmds_sim::SIM_VERSION));
        return out;
    }
    if let Some(none) = why_no_buttons(s.doc.file(n).map(|f| &f.extra)) {
        out.state = none;
        return out;
    }
    let block = s.doc.file(n).and_then(|f| f.block());
    out.sim_version = block.map(|b| b.sim_version);
    match s.checks.get(&n) {
        None => {}
        Some(Check::Checking(job)) => (out.state, out.job) = ("checking", Some(job.to_string())),
        Some(Check::Same) => out.state = "same",
        Some(Check::Differs {
            from_step,
            to_step,
            what,
            ..
        }) => {
            out.state = "differs";
            (out.from_step, out.to_step) = (Some(*from_step), Some(*to_step));
            (out.what, out.why) = (Some(*what), Some(Check::words(what).to_owned()));
        }
        Some(Check::NotChecked(why)) => (out.state, out.why) = ("not_checked", Some(why.clone())),
    }
    out
}

/// A ghost as a file.
#[derive(Serialize)]
pub struct Exported {
    pub ghost: String,
    /// In base64.
    pub bytes: String,
    /// Whether the buttons are in it.
    pub buttons: bool,
}

impl GhostsExport {
    fn get(self, s: &Session) -> Result<Exported, Error> {
        let Target::Return = self.to;
        let s = s.state();
        let GhostKey::Number(n) = self.ghost.key else {
            let text = "a medal ghost belongs to the game; only ghosts of the project are exported";
            return Err(Error::invalid(text));
        };
        if s.doc.run(n).is_some() && s.driven(n).is_none_or(|d| !d.is_done()) {
            return Err(Error::new(
                Kind::NotReady,
                "this run is not driven to its end yet",
            ));
        }
        let Some(bytes) = s.file_of(n) else {
            if s.doc.run(n).is_some() {
                let text = "this run does not get past the countdown, so there is nothing in it";
                return Err(Error::new(Kind::NotNow, text));
            }
            return Err(match s.coming.get(&n) {
                Some(job) => still_read(*job),
                None => Error::new(Kind::NotFound, "there is no such ghost"),
            });
        };
        Ok(Exported {
            ghost: self.ghost.key.to_string(),
            bytes: crate::own::to_base64(&bytes),
            buttons: s.buttons(self.ghost.key).is_some(),
        })
    }
}

/// The buttons of a ghost, from when to when each was held.
#[derive(Serialize)]
pub struct GhostButtons {
    pub ghost: String,
    /// Its first and its last step with buttons.
    pub first_step: i64,
    pub last_step: i64,
    /// By their beginning.
    pub presses: Vec<PressIs>,
}

#[derive(Serialize)]
pub struct PressIs {
    /// As in `drive.hold`.
    pub button: &'static str,
    pub from_step: i64,
    /// Not included.
    pub to_step: i64,
}

impl GhostsGetButtons {
    fn get(self, s: &Session) -> Result<GhostButtons, Error> {
        use tmds_sim::Buttons;
        const ALL: [(Buttons, &str); 9] = [
            (Buttons::LEFT, "left"),
            (Buttons::RIGHT, "right"),
            (Buttons::ACCELERATE, "accelerate"),
            (Buttons::BRAKE, "brake"),
            (Buttons::DOWN, "down"),
            (Buttons::UP, "up"),
            (Buttons::RESPAWN, "respawn"),
            (Buttons::RESTART, "restart"),
            (Buttons::HORN, "horn"),
        ];
        let s = s.state();
        let key = self.ghost.key;
        let file = match key {
            GhostKey::Number(n) => match (s.doc.file(n), s.coming.get(&n)) {
                (Some(f), _) => Some(f),
                (None, Some(job)) => return Err(still_read(*job)),
                (None, None) if s.doc.run(n).is_some() => None,
                (None, None) => return Err(Error::new(Kind::NotFound, "there is no such ghost")),
            },
            GhostKey::Medal(_) => None,
        };
        let Some(held) = s.buttons(key) else {
            let why = why_no_buttons(file.map(|f| &f.extra)).unwrap_or("medal");
            let e = Error::new(Kind::NeedsButtons, "this ghost has no buttons");
            return Err(e.with("ghost", key.to_string()).with("why", why));
        };
        let index = |step: Option<i32>, else_: usize| {
            step.map_or(else_, |v| {
                usize::try_from(i64::from(v) + COUNTDOWN)
                    .unwrap_or(0)
                    .min(held.len())
            })
        };
        let (from, to) = (index(self.from_step, 0), index(self.to_step, held.len()));
        let mut presses = Vec::new();
        for (button, name) in ALL {
            let mut since = None;
            // One more than there are, in which everything is up.
            for at in from..=to.max(from) {
                let down = at < to && held.get(at).is_some_and(|b| b.has(button));
                match (since, down) {
                    (None, true) => since = Some(at),
                    (Some(first), false) => {
                        presses.push(PressIs {
                            button: name,
                            from_step: first as i64 - COUNTDOWN,
                            to_step: at as i64 - COUNTDOWN,
                        });
                        since = None;
                    }
                    _ => {}
                }
            }
        }
        presses.sort_by_key(|p| p.from_step);
        Ok(GhostButtons {
            ghost: key.to_string(),
            first_step: -COUNTDOWN,
            last_step: held.len() as i64 - 1 - COUNTDOWN,
            presses,
        })
    }
}

#[derive(Serialize)]
pub struct GhostList {
    pub ghosts: Vec<GhostIs>,
}

impl GhostsList {
    fn get(self, s: &Session) -> Result<GhostList, Error> {
        let s = s.state();
        let name = |key: GhostKey| {
            s.doc
                .name(key)
                .map_or_else(|| key.to_string(), str::to_owned)
        };
        let here = |race: &Race, e: &crate::race::Entry| {
            let (state, job, why) = match &e.recording {
                Recording::Waiting => ("waiting", None, None),
                Recording::Reading(j) => ("reading", Some(j.to_string()), None),
                Recording::Ready(_) => ("ready", None, None),
                Recording::Failed(why) => ("failed", None, Some(why.clone())),
            };
            GhostIs {
                ghost: e.key.to_string(),
                track: race.source.name(),
                name: name(e.key),
                time_raw: race.driver(e.key).and_then(|d| d.time_raw()),
                shown: Race::is_on(&s.doc, e.key),
                skin: e.skin,
                offset_steps: e.offset,
                state,
                job,
                why,
                buttons: buttons_of(s, e.key).state,
            }
        };
        let mut ghosts = Vec::new();
        match &s.race {
            Some(race) => ghosts.extend(race.ghosts.iter().map(|e| here(race, e))),
            None if self.all_tracks => {}
            None => return Err(Error::needs("track", "no track with ghosts is open")),
        }
        if self.all_tracks {
            let open = s.race.as_ref().map(|r| r.source);
            let runs = s.doc.runs().filter(|(_, r)| Some(r.track) != open);
            ghosts.extend(runs.map(|(n, run)| {
                let d = s.driven(n).and_then(|d| d.result());
                GhostIs {
                    ghost: GhostKey::Number(n).to_string(),
                    track: run.track.name(),
                    name: name(GhostKey::Number(n)),
                    time_raw: d.and_then(|d| d.time_raw()),
                    shown: s.doc.shown(n),
                    skin: s.doc.skin(Whose::Own(n)).unwrap_or(0),
                    offset_steps: s.doc.offset(Whose::Own(n)),
                    state: "elsewhere",
                    job: None,
                    why: None,
                    buttons: "run",
                }
            }));
            let others = s.doc.own_ghosts().filter(|(_, f)| Some(f.track) != open);
            ghosts.extend(others.map(|(n, file)| GhostIs {
                ghost: GhostKey::Number(n).to_string(),
                track: file.track.name(),
                name: name(GhostKey::Number(n)),
                time_raw: file.time_raw(),
                shown: s.doc.shown(n),
                skin: s.doc.skin(Whose::Own(n)).unwrap_or(0),
                offset_steps: s.doc.offset(Whose::Own(n)),
                state: "elsewhere",
                job: None,
                why: None,
                buttons: buttons_of(s, GhostKey::Number(n)).state,
            }));
        }
        Ok(GhostList { ghosts })
    }
}

#[derive(Serialize)]
pub struct GhostDetails {
    pub ghost: String,
    pub track: String,
    /// `null` if it has not finished.
    pub time_raw: Option<u32>,
    pub last_step: f64,
    pub splits: Vec<SplitIs>,
    /// `null` if nobody knows, because its track is not open.
    pub notes: Option<Vec<String>>,
    pub buttons: ButtonsAre,
}

impl GhostsGet {
    fn get(self, s: &Session) -> Result<GhostDetails, Error> {
        let s = s.state();
        let race = s.race.as_ref();
        if let GhostKey::Number(n) = self.ghost.key
            && let Some(file) = s.doc.file(n)
            && race.is_none_or(|r| r.source != file.track)
        {
            return Ok(GhostDetails {
                ghost: self.ghost.key.to_string(),
                track: file.track.name(),
                time_raw: file.time_raw(),
                last_step: file.records.saturating_sub(1) as f64,
                splits: file.splits.iter().map(SplitIs::from).collect(),
                notes: None,
                buttons: buttons_of(s, self.ghost.key),
            });
        }
        let key = resolve(&s.sight(), self.ghost)?;
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let entry = race.entry(key);
        let entry = entry.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
        let d: &Driver = match &entry.recording {
            Recording::Ready(d) => d,
            Recording::Waiting => {
                return Err(Error::new(Kind::NotReady, "this ghost is still being read"));
            }
            Recording::Reading(j) => return Err(still_read(*j)),
            Recording::Failed(why) => return Err(Error::new(Kind::Failed, why.clone())),
        };
        Ok(GhostDetails {
            ghost: key.to_string(),
            track: race.source.name(),
            time_raw: d.time_raw(),
            last_step: d.ghost.last_tick(),
            splits: d.splits.iter().map(SplitIs::from).collect(),
            notes: Some(d.notes.clone()),
            buttons: buttons_of(s, key),
        })
    }
}

#[derive(Serialize)]
pub struct JobIs {
    pub job: String,
    /// `running`, `done` or `failed`.
    pub state: &'static str,
    /// What it has made, once it is done.
    pub ghost: Option<String>,
    pub error: Option<Error>,
}

impl JobsGet {
    fn get(self, s: &Session) -> Result<JobIs, Error> {
        let state = s.job(self.job);
        let state = state.ok_or_else(|| Error::new(Kind::NotFound, "there is no such job"))?;
        let (state, error) = match state {
            JobState::Running => ("running", None),
            JobState::Done => ("done", None),
            JobState::Failed(e) => ("failed", Some(e.clone())),
        };
        Ok(JobIs {
            job: self.job.to_string(),
            state,
            ghost: s.made(self.job).map(|k| k.to_string()),
            error,
        })
    }
}
