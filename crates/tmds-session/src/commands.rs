//! The commands and queries of the trial. Their documentation is what is written above them here (`docs/studio/commands.md`).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tmds_core::ghosts::{Medal, Split, SplitPoint, split_difference};

use crate::build::{BlockAt, Building, EndAt, NewBlock, OwnRef, PlaceAt, TrackRef};
use crate::cameras::{CameraChoice, CarCamera, Habits};
use crate::clock::{Sight, WhenHidden};
use crate::crowd::CrowdBy;
use crate::document::{Document, EditCx, StepId, Whose};
use crate::drive::{COUNTDOWN, Driving, why_no_buttons};
use crate::error::{Error, Kind};
use crate::film::{InTheApp, VideoKind, VideoOver, VideoQuality, VideoSize};
use crate::ghost_looks::{GapsBy, GhostKind, SelectHow};
use crate::history::{By, Caller};
use crate::jobs::{Import, JobId, JobState, Jobs};
use crate::keys::Does;
use crate::lines::{LineColour, LinePart, Rgb, Through, WidthIn};
use crate::names::{
    Change, GhostKey, GhostRef, Ghosts, Moment, TrackName, Which, seconds, steps_of,
};
use crate::own::{FileFrom, MAX_FILE, MAX_GHOSTS, MAX_MEMORY, clean_name};
use crate::own_blocks::{BlockRef, FieldAt, GroundName, PointAt, ShapeName};
use crate::physics::StageName;
use crate::race::{Driver, Race, Recording};
use crate::registry::{Spec, commands, of_the_host, queries};
use crate::runs::{Press, RunButton, Variant};
use crate::session::{Behind, Session, Stage, State};
use crate::shape::{EnvironmentName, EventName, Overwrite};
use crate::sounds::{EffectChange, Preset, SeenPreset};

/// What an edit is told besides the document: what is open, the tracks that are built here, and who makes the edit.
pub struct Around<'a>(
    pub(crate) Sight<'a>,
    pub(crate) &'a Building,
    pub(crate) Caller,
);

/// A command that changes the document, and nothing else.
pub trait Edit {
    type Out: Serialize;
    /// For the list of steps, in words.
    fn words(&self) -> String;
    /// # Errors
    /// Why it does not work. Nothing has changed then.
    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Self::Out, Error>;
    /// Whether it puts a track back to how it was: what it is now is kept with its earlier states then.
    fn goes_back(&self) -> bool {
        false
    }
    /// What more there is to say once it has taken effect, for whoever reads the answer.
    fn after(out: Self::Out, _: &mut Session) -> Self::Out {
        out
    }
}

/// What a view command can change: everything but the document.
pub struct ViewCx<'a> {
    pub(crate) sight: Sight<'a>,
    pub(crate) stage: &'a mut Stage,
    pub(crate) drive: &'a mut Driving,
    pub(crate) building: &'a mut Building,
    pub(crate) by: Caller,
    /// What could be seen in the last turn.
    pub(crate) seen: crate::Report,
    /// See [`crate::State::is_in_the_lab`].
    pub(crate) in_the_lab: bool,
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

/// Reads the parameters of a command. Also for whoever holds the session, with the structs of what it does itself.
///
/// # Errors
/// `invalid`, with the `field`.
pub fn read<T: DeserializeOwned>(params: Json) -> Result<T, Error> {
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

/// How many ghosts it was about: a filter may find nobody, and that is no error.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Meant {
    pub count: usize,
}

/// The rule for every number: outside its limits it is an error that names them.
pub(crate) fn within(what: &str, v: f64, (min, max): (f64, f64)) -> Result<f64, Error> {
    let fits = (min..=max).contains(&v);
    fits.then_some(v)
        .ok_or_else(|| Error::out_of_range(what, min, max))
}

const SPEEDS: (f64, f64) = (0.25, 4.0);
/// Steps that one command may drive: three minutes.
pub(crate) const DRIVEN: (f64, f64) = (-10_800.0, 10_800.0);
/// Not over the top, nor quite under the car.
const PITCH_DEG: (f64, f64) = (-89.0, 89.0);

/// Which cameras can be set so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhichCamera {
    Behind,
}

commands! {
    /// Plays from where the clock is, or from the start if it is at the end. The answer says whether anybody sees it: in the app another page can be open.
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

    /// Goes some steps on, or back, from the step that is shown, and pauses there. The start and the end stop it. Whoever drives has
    /// `drive.step`, and `physics.step` to look only.
    View PlaybackStep = "playback.step" {
        /// How many; below zero is back. 60 are about a second.
        steps: i32,
    } optional {}

    /// Lets so many steps go by, as if the race had played for so long: for whoever has no window, where no time goes by. The end stops it. While the caller
    /// drives, the car drives on with the buttons that are held.
    View PlaybackAdvance = "playback.advance" {
        /// How many, from 1 to 10800. 60 are about a second.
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

    /// Turns the game's cameras round the car, all three of them, for whoever watches: what is set for one holds for the others. Whoever drives sees
    /// them as in the game, and on board nothing is turned. Fields that are left out stay, `null` puts one back.
    View CameraSet = "camera.set" {
        /// Which cameras. So far only those that go with the car, called `behind`.
        of: WhichCamera,
    } optional {
        /// Around the car, in degrees; 0 is behind it, and 360 is once round.
        yaw_deg: Change<f64>,
        /// Up and down, in degrees, from -89 to 89; 0 is as in the game.
        pitch_deg: Change<f64>,
        /// How far away, as a share of the game's distance; from 0.5 to 8. Not on board.
        distance: Change<f64>,
    }

    /// Chooses which of the game's cameras goes with the car, for whoever watches and whoever drives, and what it does by itself. It does not
    /// switch the view to that camera: a view from above stays there, and the button "Behind the car" goes to the chosen one. Fields that are left
    /// out stay. A preference: it stays when another game is opened. While the physics lab is open its arrows need a car: the view is behind it then, near
    /// or far, also in loops and after the finish, whatever is chosen here.
    View CameraChoose = "camera.choose" {} optional {
        /// `near` the car, on its `bumper`, `far` behind it, or `next`: the one that comes after it with the game's SELECT, in the physics lab
        /// without the bumper.
        camera: Option<WhichCar>,
        /// For which of the two the rest is: `driving`, or `watching` a ghost. The rest needs it. As in the game all of it is on for driving, and only
        /// `reversing` for watching, as in its replay. `null` puts one back to that.
        when: Option<When>,
        /// Goes on board in loops.
        loops: Change<bool>,
        /// Keeps its direction in jumps, and rises in long ones.
        jumps: Change<bool>,
        /// The view gets wider for a moment on boost pads.
        boosts: Change<bool>,
        /// Stops at the finish and draws back.
        finish: Change<bool>,
        /// Swings round a car that reverses.
        reversing: Change<bool>,
    }

    /// Changes ghosts. Fields that are left out stay, `null` puts one back to its default. The answer's `count` says how many were meant: a filter may
    /// find nobody.
    Edit GhostsSet = "ghosts.set" {
        /// One or several of `gold`, `silver`, `bronze`, a ghost of the project like `g12`, `last` (the one you have made last), `own` (all of the
        /// project's on the open track), `all`, `shown`, `followed`, `selected`; or a filter, which names those for which all of it is so: `{ "kind": "drive", "tag": "wet", "name":
        /// "ann", "shown": true, "locked": false, "finished": true, "faster_than_s": 54 }`. `kind` is `medal`, `drive`, `file` or `run`. On a platform track the time does not count: there
        /// `"retries_at_most": 2` names the good ones.
        ghosts: Ghosts,
    } optional {
        /// Whether they are shown. For medals this holds for every track. Of the project's own, 500 can be shown on one track.
        shown: Change<bool>,
        /// What one is called, in 1 to 64 letters. Medals keep their names.
        name: Change<String>,
        /// Which of the car's paints it wears, from 0 to 15. The app shows them as 1 to 16.
        skin: Change<i32>,
        /// How many steps after the race clock it starts, from -108000 to 108000; below 0 is earlier.
        offset_steps: Change<i32>,
        /// So many steps later than it starts now, or earlier.
        offset_by_steps: Option<i32>,
        /// Starts them in a row: each so many steps later than the one before it, in the order in which they are named. The first one stays.
        offset_each_steps: Option<i32>,
        /// The colour that tells it from the others, like `#ff8800`: that of its name, its marks and its line, if that has no other.
        colour: Change<Rgb>,
        /// How solid its car is, from 0.05 to 1. Below 1 it can be seen through, and has no shadow.
        opacity: Change<f64>,
        /// Whether its name is over its car.
        name_tag: Change<bool>,
        /// Its tags: up to 8, each one word of 1 to 24 letters.
        tags: Change<Vec<String>>,
        /// Tags that it gets besides those it has.
        add_tags: Option<Vec<String>>,
        /// Tags that it loses.
        remove_tags: Option<Vec<String>>,
        /// Whether it takes no edit but this one, showing it and moving it in the list. If one of several is locked, none of them is changed.
        locked: Change<bool>,
    }

    /// Selects ghosts of the open track, which are then named by `selected`. Without `ghosts` nobody is selected.
    View GhostsSelect = "ghosts.select" {} optional {
        /// Which ones, as in `ghosts.set`.
        ghosts: Option<Ghosts>,
        /// `set` (the default) selects these alone; `add` and `remove` leave the others as they are.
        how: SelectHow,
    }

    /// Makes a copy of each ghost, with its looks and its start, behind the others in the list. It shares the recording; that of a medal is a
    /// reference to the game's. The answer has their numbers.
    Run GhostsDuplicate = "ghosts.duplicate" {
        /// Which ones, as in `ghosts.set`. Of the open track.
        ghosts: Ghosts,
    } optional {}

    /// Puts ghosts elsewhere in the list, one behind the other in the order in which they are named. Say either `before` or `after`.
    Edit GhostsMove = "ghosts.move" {
        /// Which ones, as in `ghosts.set`. Of the open track.
        ghosts: Ghosts,
    } optional {
        /// The ghost that is to come right after them.
        before: Option<GhostRef>,
        /// The ghost that is to come right before them.
        after: Option<GhostRef>,
    }

    /// Changes ghosts as a table says, one row for each. Nothing is changed if one row is wrong, or if the table is of another track: `ghosts.preview_csv`
    /// tells which. A ghost is found by its `id`, which stays the same from visit to visit; its number does not.
    Edit GhostsImportCsv = "ghosts.import_csv" {
        /// The table, at most 1 MiB. Its columns are those of `ghosts.export_csv`; `offset_steps` can also be the name of `start_steps`.
        from: FileFrom,
    } optional {}

    /// Adds a ghost from a file in the game's own format to the open track, as a ghost of the project. The answer has the job that reads the
    /// file, and the number the ghost will have. Undo takes it away again, or calls it off if it is not done yet. If 500 ghosts of the
    /// project are shown on this track, it comes in hidden. If the file has our block, the ghost has its buttons and its paint, and a job of its
    /// own drives them again to see whether they give this drive: `ghosts.get` tells.
    Job GhostsImport = "ghosts.import" {
        /// Where the file comes from; at most 4 MiB.
        from: FileFrom,
    } optional {
        /// What it is called, in 1 to 64 letters. Its number, if it is left out.
        name: Option<String>,
        /// Where it was driven, like `sta/easy/0`. So far only the open track.
        track: Option<TrackName>,
        /// In the app: it leaves the track when you do, unless the person has done something with it, or a run was made of it.
        while_you_are_here: bool,
    }

    /// Puts the tries of a training onto the open track, from a ghost pack: thousands of drives with their buttons only. They are driven again, the best ones first,
    /// and those that come out as they were in the training are shown, as one thing that has no part in the list of ghosts. `crowds.list` tells how many are
    /// there. The answer has its number. It is not undone: `crowds.remove` takes it away.
    Run CrowdsOpen = "crowds.open" {
        /// Where the file comes from; at most 8 MiB.
        from: FileFrom,
    } optional {
        /// What it is called, in 1 to 64 letters. The name of the training, if it is left out.
        name: Option<String>,
    }

    /// Changes how a training on the open track is shown: only what is named. It is not undone.
    Run CrowdsSet = "crowds.set" {
        /// Its number, as in `crowds.list`.
        crowd: u32,
    } optional {
        /// Whether its tries are seen.
        shown: Option<bool>,
        /// How many of them, from 1 to 10000 (5000 in a browser). Fewer are shown if there are no more, or no memory for them.
        most: Option<u32>,
        /// Only tries from one share of the training to another, both from 0 to 1: `[0, 0.1]` is its first tenth.
        part: Option<[f64; 2]>,
        /// What the colours of cars and lines stand for.
        colour: Option<CrowdBy>,
        /// Whether the ways they drive are drawn. Which part of them is seen is as `lines.set` has it for all.
        lines: Option<bool>,
    }

    /// Takes a training off the track. Its file stays as it is, and so do tries of it that were kept as ghosts.
    Run CrowdsRemove = "crowds.remove" {
        /// Its number, as in `crowds.list`.
        crowd: u32,
    } optional {}

    /// Keeps one try of a training as an ordinary ghost of the project, with its buttons, and with the word that a program drove it. The answer is that of
    /// `ghosts.import`.
    Run CrowdsKeep = "crowds.keep" {
        /// The training's number, as in `crowds.list`.
        crowd: u32,
        /// The try's number in the training, as in `crowds.list`.
        number: u32,
    } optional {
        /// What it is called, in 1 to 64 letters. The training and its number, if it is left out.
        name: Option<String>,
    }

    /// Takes ghosts off their track and out of this project, with everything they have here. `edit.undo` brings them back. No file is deleted, and nothing in
    /// the person's library. A medal cannot be removed, only hidden.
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
        /// `own`, which tells each ghost from the others, one colour like `#ff8800`, or colours by a value: `{ "by": "speed", "stops": [{ "share": 0, "colour": "#28be46" }, ...],
        /// "range": "shown" }`. `by` is `speed` (km/h), `acceleration` (km/h per second), `slide` (degrees) or `height` (m). 2 to 8 stops,
        /// each with its `share` of the range, from 0 to 1; without them green, yellow and red. `range` is what the `shown` ghosts have
        /// together, what each `ghost` has by itself, or `{ "min": 80, "max": 250 }`.
        colour: Change<LineColour>,
        /// Whether the scale of the colours is shown. The same for all, also if `ghosts` are given.
        legend: Change<bool>,
        /// `true` lets the ghosts go with all others again, before anything else that is given. With `true` or `false`, only what differs
        /// from how the line looks now is changed.
        as_all_others: Change<bool>,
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
        /// The game's music for this environment. It goes on while the race does, and stands when that stands. It has no `whose`.
        music: Change<EffectChange>,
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
    /// they can see it; a program's waits, paused, for `drive.resume` or `drive.step`.
    Drive DriveStart = "drive.start" {} optional {
        /// The car's paint, from 0 to 15, which the app shows as 1 to 16. One that no ghost here wears, if it is left out.
        skin: Option<i32>,
        /// The ghost whose times are compared. If it is left out, the followed one, and for the person in the app whom they have chosen to race.
        against: Option<GhostRef>,
        /// Only to try something: the car is put down in this cell, or on the next block below it, and drives at once. **Nothing counts then:** there is no countdown,
        /// no checkpoint, lap, retry or finish, and no ghost can be made of it.
        place: Option<PlaceAt>,
        /// Begins with the last second of the countdown, as in `drive.restart`.
        short: bool,
        /// Only to try something, like a block at full speed: so many steps are driven at once, from the countdown on, with the accelerator held and nothing else. Then the caller
        /// has the wheel, and it waits, paused. **Nothing counts then,** and `drive.restart` leads back to that moment. From 1 to 10800; the countdown has 181 of them.
        run_up_steps: Option<i32>,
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

    /// Drives exactly so many steps on with the buttons that are held, without any time, or takes so many back; then it waits. The end of the race, or a place
    /// where the simulation cannot go on, may come first: the answer says how many it were, `driven`, and how the drive stands, as in `drive.get`. Back is from the
    /// drive's end, also while the physics lab looks back; the person's finished drive is held then as with `drive.back`. To look only there is `physics.step`.
    Drive DriveStep = "drive.step" {
        /// How many, up to 10800; below zero is back. 60 are about a second. The countdown has 181.
        steps: i32,
    } optional {}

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
        /// Begins with the last second of the countdown. The two before it are driven at once with the pedals that are held now, and the drive has them like
        /// any other. Steering that is held counts from then on.
        short: bool,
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
        /// The best finished drive there that is not kept, instead of the last one: the fastest, or on a platform track the one with the fewest retries.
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
    /// at once, and the answer says how it ends. Left and right cannot be held together, nor up and down: of two presses in one step the later one of the list counts.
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
        /// The lines with which the car feels the track, all the hitbox it has: down through each wheel, and from inside the car out to four corners of
        /// its body. A body line that meets something is a crash.
        hit_lines: Change<bool>,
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

    /// Makes a new track with a start block on it, to be built with `build.place`. The answer has its name, like `t4`. Undo does not take it away.
    Run BuildNew = "build.new" {
        /// `stadium`, `desert` or `rally`.
        environment: EnvironmentName,
    } optional {
        /// What it is called, in 1 to 64 letters. `My track`, if it is left out.
        name: Option<String>,
        /// Whether it goes into the builder; the app's own button asks for it.
        open: bool,
    }

    /// Makes a copy of a track that is built here, without its earlier states and times, or with `of` of another one. A track of the person's takes no edits
    /// from a program: this is the way to go on from one.
    Run BuildCopy = "build.copy" {} optional {
        /// Which one. The one in the builder, if it is left out.
        track: Option<TrackRef>,
        /// Instead of `track`: a track of the game, like `sta/easy/0`, or the one that is open, wherever it is from.
        of: Option<TrackName>,
        /// What the copy is called, in 1 to 64 letters.
        name: Option<String>,
        /// Whether the copy goes into the builder.
        open: bool,
    }

    /// Begins to solve a puzzle: a track with the blocks that stand there, to be built with `build.place` out of those that the puzzle gives. If you have begun
    /// already, that one is it. The answer has its name, like `t4`. In `build.get` its `puzzle` says what is left. Undo does not take it away.
    Run BuildSolve = "build.solve" {
        /// Which one, like `puz/easy/0`.
        puzzle: TrackName,
    } optional {
        /// What a new one is called, in 1 to 64 letters.
        name: Option<String>,
        /// Whether it goes into the builder.
        open: bool,
    }

    /// Takes a track out of a file that somebody has made for others with `build.export`. What the file lacks comes out of the open game. The answer has its name, like
    /// `t4`; if a track of yours is laid out like it already, that is the one. Undo does not take it away.
    Run BuildImport = "build.import" {
        /// Where the file comes from; at most 3 MiB.
        from: FileFrom,
    } optional {
        /// What it is called, in 1 to 64 letters. As the file says, if it is left out.
        name: Option<String>,
        /// Whether it goes into the builder.
        open: bool,
        /// Whether the answer has the ghosts in the file, too, each as `ghosts.import` takes it. First open the track.
        with_ghosts: bool,
    }

    /// Makes a track of yours out of a track of TrackMania Nations Forever, with the blocks that there are here. What is missing is a gap: `build.gaps` has them, and nothing is put
    /// there by itself. One that is too large comes in parts. Such a track can't be exported: it is its author's work. Undo does not take it away.
    Run BuildImportNations = "build.import_nations" {
        /// Where the `.Challenge.Gbx` comes from. `build.preview_nations` tells what is in it.
        from: FileFrom,
    } optional {
        /// Which of its `parts`, from 1 on. The first one, with the start, if it is left out.
        part: Option<i32>,
        /// What it is called, in 1 to 64 letters. As the file says, if it is left out.
        name: Option<String>,
        /// Whether it goes into the builder.
        open: bool,
    }

    /// Puts a track into the builder.
    View BuildOpen = "build.open" {
        /// Which one, like `t4`.
        track: TrackRef,
    } optional {}

    /// Leaves the builder. The track stays as it is.
    View BuildClose = "build.close" {} optional {}

    /// Puts blocks down, one after the other: all of them, or none if one can't be there. `why` says it then: `outside`, `too_high`, `only_ground`,
    /// `only_raised` or `too_many_alike`. A track has 126 blocks at most. In a puzzle it can also be `on_given`, where a block of the puzzle or its pillars are;
    /// `used_up`, if none of that kind is left; or `not_in_stock`.
    Edit BuildPlace = "build.place" {
        /// `{ "block": "sta/0x07", "cell": [12, 0, 6], "rotation": 0 }`, from 1 to 126 of them. A cell is x, y and z from 0 to 19, with the ground at y 0.
        /// A larger block reaches from its cell towards lower x and higher z. With `own` a block of your own stands there, as in `build.wear`.
        blocks: Vec<NewBlock>,
    } optional {
        /// Whether what is in the way is taken away. Without it that is the error `occupied`, and `by` names the blocks.
        replace: bool,
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Moves a block, turns it, or both. The blocks that belong to a puzzle stay where they are: `why` is `given` then.
    Edit BuildMove = "build.move" {
        /// The block, by what it is and its cell. If another one is there by now, nothing happens.
        block: BlockAt,
    } optional {
        /// Where it is to be.
        cell: Option<[i32; 3]>,
        /// How often it is to be turned by a quarter, from 0 to 3.
        rotation: Option<i32>,
        /// Whether what is in the way is taken away.
        replace: bool,
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Puts a block of your own in the place of blocks that are there, or the game's again: in all of them, or in none if one can't have it. It has to stand for the same block:
    /// otherwise `why` is `stands_for_another`. The track keeps what the block is made of, so whatever becomes of the block elsewhere changes nothing here. A track has 32
    /// different ones at most, and a puzzle none.
    Edit BuildWear = "build.wear" {
        /// Which ones, each by what it is and its cell.
        blocks: Vec<BlockAt>,
    } optional {
        /// One that the track has already, by its `own` in `build.get`, or a new one, as a track's file has it. The game's block, if it is left out.
        own: Option<OwnRef>,
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Takes blocks away: all of them, or none if one is not there any more.
    Edit BuildRemove = "build.remove" {
        /// Which ones, each by what it is and its cell.
        blocks: Vec<BlockAt>,
    } optional {
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Puts the nearest blocks into gaps of a track that was made out of one of Nations Forever, as `build.gaps` names them. They drive differently from what stood there. Gaps where
    /// nothing goes on stay open; if that is so for all of them, `why` is `nothing_goes_on`.
    Edit BuildCloseGaps = "build.close_gaps" {
        /// The names of the missing blocks that are meant, like `StadiumRoadDirt`.
        blocks: Vec<String>,
    } optional {
        /// Only those in these cells.
        cells: Vec<[i32; 3]>,
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Takes all blocks away, in one step. In a puzzle its own stay, and all others can be used again.
    Edit BuildClear = "build.clear" {} optional {
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Changes what a track is called, or how many laps it has.
    Edit BuildSet = "build.set" {} optional {
        /// In 1 to 64 letters.
        name: Option<String>,
        /// From 2 to 50. They only count if the track begins with a multilap block. A puzzle has one lap.
        laps: Option<i32>,
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Goes back to how a track was before an earlier visit. That is an edit like any other, so undo leads forward again.
    Edit BuildGoBack = "build.go_back" {
        /// The `when` of one of the states in `build.get`.
        when: u32,
    } optional {
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Takes a block of the game to change it: how high it is at each point. The game's own stays as it is. The answer has its name, like `b2`. The app
    /// stores it once it is changed; elsewhere it goes with the project. Undo does not take it away.
    Run OwnNew = "own.new" {
        /// Which one, like `sta/0x02`.
        of: String,
    } optional {
        /// What it is called, in 1 to 64 letters. `My block`, if it is left out.
        name: Option<String>,
        /// Whether it goes into the editor; the app's own button asks for it.
        open: bool,
    }

    /// Puts a changed block into the editor.
    View OwnOpen = "own.open" {
        /// Which one, like `b2`.
        block: BlockRef,
    } optional {}

    /// Leaves the block editor. The block stays as it is.
    View OwnClose = "own.close" {} optional {}

    /// Gives a block a ready shape, in place of the one that it has. Where a road ends it stays as high as it is, so that it meets the next block.
    Edit OwnShape = "own.shape" {
        /// `hill`, `ramp`, `jump`, `waves`, `table`, `bank`, `dip` or `flat`. A dip is only there one level up: on the ground it is flat, and a block that is the same at
        /// both heights can have none (`why`: `below_the_ground`).
        kind: ShapeName,
    } optional {
        /// How high, or how deep for a dip: up to 11 m, a dip up to 5. If it is left out, as high as every car gets over it well on a plain road.
        height_m: Option<f64>,
        /// How long, in steps of 8 m up to the whole block; of waves each one.
        length_m: Option<i32>,
        /// The way a car goes over it in the block's own directions, from 0 to 3: towards less z, more x, more z, less x. The road's own way, if it is left out.
        turn: Option<i32>,
        /// Which block. The one in the editor, if it is left out.
        block: Option<BlockRef>,
    }

    /// Pulls points of a block up or down, and their neighbours a part of the way; or sets the height of every point. There is one every 4 m, and it can be from 0 to 11 m
    /// high, one level up also down to -5 m. Points where a road ends stay where they are: `why` is `end_is_shut` for those.
    Edit OwnLift = "own.lift" {} optional {
        /// Which points, each as `[x, z]` from `[0, 0]` on, in the block's own directions. A block of one cell has 9 x 9.
        points: Option<Vec<PointAt>>,
        /// How far, in metres; below 0 is down.
        by_m: Option<f64>,
        /// Or to which height.
        to_m: Option<f64>,
        /// How wide what is pulled gets, down to its foot on both sides: from 8, for the point alone, to 64 m. 16, if it is left out.
        width_m: Option<i32>,
        /// Instead of all that: the height of every point in whole centimetres, one row of z after the other by x, as `own.get` has them.
        heights_cm: Option<Vec<i32>>,
        /// Which block. The one in the editor, if it is left out.
        block: Option<BlockRef>,
    }

    /// Paints fields of a block, each 4 x 4 m, with what they look like and how they drive. On grass a car has 30 % of its grip. A boost gives full throttle and more, as soon as one wheel is on
    /// it. Both heights of the block are painted at once, and every road above another one in that field.
    Edit OwnGround = "own.ground" {
        /// `grass`, `boost`, or `as_it_was`: what the game has there.
        ground: GroundName,
    } optional {
        /// Which fields, each as `[x, z]` from `[0, 0]` on, in the block's own directions. A block of one cell has 8 x 8. All of them, if it is left out.
        fields: Option<Vec<FieldAt>>,
        /// Which block. The one in the editor, if it is left out.
        block: Option<BlockRef>,
    }

    /// Changes what a block is called.
    Edit OwnSet = "own.set" {} optional {
        /// In 1 to 64 letters.
        name: Option<String>,
        /// Which block. The one in the editor, if it is left out.
        block: Option<BlockRef>,
    }

    /// Takes a changed block out of the project. Undo brings it back. What the app has stored of it stays in its library.
    Run OwnDelete = "own.delete" {} optional {
        /// Which block. The one in the editor, if it is left out.
        block: Option<BlockRef>,
    }

    /// Takes back the caller's own last edit. If somebody else has changed the same thing since, nothing happens. Only the person's undo in a track that
    /// is built here goes back to how it was before, whoever has changed it since; `also` says what else that has taken back. Whoever joins the app is somebody new each
    /// time: what a program has done that is gone, the person takes back there.
    Undo EditUndo = "edit.undo" {} optional {}

    /// Does again what the caller has undone last, step by step, until their next edit. If somebody else has changed the same thing since, nothing
    /// happens.
    Undo EditRedo = "edit.redo" {} optional {}
}

queries! {
    /// Tells where the clock is, what it waits for, and what the followed ghost's race display would show: time, speed, lap, the last
    /// place where a time was taken, and the gap to every other ghost there.
    Query PlaybackGet = "playback.get" {} optional {}

    /// Lists the ghosts of the open track, the medals too.
    Query GhostsList = "ghosts.list" {} optional {
        /// The project's ghosts of all other tracks as well, after them. This works without an open track, too.
        all_tracks: bool,
    }

    /// Tells about one ghost: all that `ghosts.list` does, its times, and what is odd about it. While it is still being read, the error `not_ready` names the job. Of a
    /// ghost of the project whose track is not open, what is odd is not known, and `notes` is `null`.
    Query GhostsGet = "ghosts.get" {
        /// Which one, like `gold`.
        ghost: GhostRef,
    } optional {}

    /// Tells how far a ghost is behind another one at every place where a time is taken, below 0 it is ahead; and how much of that it has lost in the section
    /// before that place, `section_gap_s`.
    Query GhostsGetGaps = "ghosts.get_gaps" {
        /// Which one, like `g12`.
        ghost: GhostRef,
        /// The one it is compared with, like `gold`.
        against: GhostRef,
    } optional {
        /// `race` (the default): each from its own start, whenever that was. `timeline`: who is there first when both are seen together.
        by: GapsBy,
    }

    /// Gives ghosts of the open track as a table in CSV, one row for each, for a spreadsheet. A text that a spreadsheet would run as a formula has
    /// a `'` before it.
    Query GhostsExportCsv = "ghosts.export_csv" {
        /// Where it goes. With `return` the answer has the `text`.
        to: Target,
    } optional {
        /// Which ones, as in `ghosts.set`. All, if it is left out.
        ghosts: Option<Ghosts>,
        /// The project's ghosts of all other tracks as well, after them. This works without an open track, too.
        all_tracks: bool,
        /// Whether a file that is there already is replaced.
        overwrite: Overwrite,
    }

    /// Tells where a ghost drives, step by step: place, distance, speed, steering and lean. At most 5000 steps in one answer: say from which on, or take only
    /// every tenth.
    Query GhostsGetPath = "ghosts.get_path" {
        /// Which one, like `gold`. Of the open track.
        ghost: GhostRef,
    } optional {
        /// Only from this step of its own on. 0 is its start.
        from_step: Option<i32>,
        /// Only up to this one, which is not included.
        to_step: Option<i32>,
        /// Only every so many steps: 60 for about one in a second. Every one, if it is left out.
        every_steps: Option<u32>,
        /// Tells for each step how far that is along the way of this other ghost, as `progress_m`: so two can be compared at the same moment.
        along: Option<GhostRef>,
    }

    /// Tells what `ghosts.import_csv` would change, and what is wrong with each bad row. Changes nothing.
    Query GhostsPreviewCsv = "ghosts.preview_csv" {
        /// The table, as in `ghosts.import_csv`.
        from: FileFrom,
    } optional {}

    /// Lists the tracks that are built here.
    Query BuildList = "build.list" {} optional {
        /// Whether their names are told, too. They can be personal.
        names: bool,
    }

    /// Tells about a track: its blocks, its laps, what it still needs to be raced to the end (`start`, `single_start`, `finish`, `no_other_finish`, `checkpoint`),
    /// and the states one can go back to. Of a solution of a puzzle also how many blocks belong to the puzzle, what is left to build with, and the medal of the best
    /// time. Whether the road leads from the start to the finish nobody has looked.
    Query BuildGet = "build.get" {} optional {
        /// Which one. The one in the builder, if it is left out.
        track: Option<TrackRef>,
        /// Whether its name is told, too. It can be personal.
        names: bool,
    }

    /// Lists the open ends of a track: places where a road ends and nothing goes on. Worked out from the shape of the road.
    Query BuildEnds = "build.ends" {} optional {
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Tells which blocks go on from an open end, each with its cell and rotation, those first that follow most often in the game's own tracks. Worked out from
    /// the shape of the road, not by the game: whether a car can take it nobody has looked.
    Query BuildFits = "build.fits" {
        /// One of `build.ends`, as `{ "cell": [8, 0, 17], "side": "-z" }`.
        end: EndAt,
    } optional {
        /// How many blocks, from 1 to 200; 8 if it is left out.
        limit: Option<i32>,
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Tells what becomes of a track of TrackMania Nations Forever here, before `build.import_nations`: which blocks fit, which are missing, how far the road goes, and whether there is room.
    /// Blocks are compared by their names, not by their shapes. Changes nothing.
    Query BuildPreviewNations = "build.preview_nations" {
        /// Where the `.Challenge.Gbx` comes from.
        from: FileFrom,
    } optional {}

    /// Lists the places on a track where a block of Nations Forever is missing and nothing stands yet, each with the block that would go on best from the roads around it. If several of a
    /// row are missing, `with` names the cells before it that have to be closed in the same call, from the end of the road on.
    Query BuildGaps = "build.gaps" {} optional {
        /// Which track. The one in the builder, if it is left out.
        track: Option<TrackRef>,
    }

    /// Gives a track as a small file for others. What is the game's is not in it: whoever opens the file has it in their own game. A track that is still the game's, with
    /// fewer than 5 blocks changed, is refused with `why`: `the_games`. Earlier states and times stay here.
    Query BuildExport = "build.export" {
        /// Where it goes. With `return` the answer has the `bytes`, in base64.
        to: Target,
    } optional {
        /// Which one. The one in the builder, if it is left out.
        track: Option<TrackRef>,
        /// Whether its name goes along. It can be personal.
        name: bool,
        /// Who has built it, in 1 to 64 letters. If it is left out, the file does not say.
        author: Option<String>,
        /// Whether it goes along what the blocks of your own on it are called and who has made them. Those names can be personal, too. Where a licence asks for them they always do.
        block_names: bool,
        /// The ghosts that go along, like `["g12"]`, at most 10: driven on the track as it is now. Their names and the day stay here.
        ghosts: Vec<GhostRef>,
        /// Whether ghosts may go along that somebody else has driven, or of which nobody has said whose they are. Without it they are refused with `why`: `not_yours`.
        ghosts_of_others: bool,
        /// Whether a file that is there already is replaced.
        overwrite: Overwrite,
    }

    /// Tells about a block that is changed here: its heights, which ready shape that is, and which of its points stay where they are because a road ends there.
    Query OwnGet = "own.get" {} optional {
        /// Which one. The one in the editor, if it is left out.
        block: Option<BlockRef>,
        /// Whether its name is told, too. It can be personal.
        names: bool,
    }

    /// Drives over a changed block with three trial cars, on a small track made for it: straight on, with the accelerator held, at three speeds. Tells what
    /// becomes of each. They do not steer, so there are none for a block through which no road goes straight.
    Query OwnTry = "own.try" {} optional {
        /// Which one. The one in the editor, if it is left out.
        block: Option<BlockRef>,
        /// Whether it stands one level up. On the ground, if it is left out.
        raised: bool,
    }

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
        /// Where it goes. With `return` the answer has the `bytes`, in base64.
        to: Target,
    } optional {
        /// Whether a file that is there already is replaced.
        overwrite: Overwrite,
    }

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

    /// Tells what a run comes to: how it ends, its times against those of the ghost it was copied from, on a platform track its retries, and from which step on it is another drive.
    Query RunsGet = "runs.get" {
        /// Which run, like `g13`.
        run: GhostRef,
    } optional {
        /// Tells where the car is before this step, how fast it is and which way it goes, as `car`.
        at_step: Option<i32>,
    }

    /// Drives variants of a run without changing anything, for programs that search for a better one. A call stops after `most_steps` and says how many
    /// variants it has tried; the others are for the next call. Each variant is driven from its first other button on, so late changes cost little. `best`
    /// is the number of the best one, from 0 on: whoever finishes, by `finish_time_s`, on a platform track first by the fewest `retries`; or if nobody does, whoever has the largest
    /// `progress_m`: how far along the track it has got.
    Query RunsTry = "runs.try" {
        /// The run they are variants of, like `g13`.
        run: GhostRef,
        /// `{ "changes": [{ "from_step": 60, "to_step": 90, "presses": [...], "buttons": [...] }] }`, each change as in `runs.set_presses`.
        variants: Vec<Variant>,
    } optional {
        /// Where to stop. The end of the buttons, or the finish, if it is left out.
        until_step: Option<i32>,
        /// Tells for each variant where the car is before this step, how fast it is and which way it goes, as `car`.
        at_step: Option<i32>,
        /// The ghost along whose way `progress_m` is measured, like `gold`. The one that the run was copied from, if it is left out: then nobody gets farther
        /// than that one did.
        along: Option<GhostRef>,
        /// After how many steps the call stops, at most 100000. If it is left out, 10000: the window stands still for as long
        /// as a call takes, and that is about a hundredth of a second. So with a window it stops after 20000 at the latest, and `tried` says how
        /// many variants that were. Without a window it is 100000.
        most_steps: Option<u32>,
    }

    /// Tells how lines look. All of the answer can be given to `lines.set`. `as_all_others`: whether the ghost has no choice of its own.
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

    /// Tells which trainings are on the open track, how many of their tries are seen, and which are the best ones.
    Query CrowdsList = "crowds.list" {} optional {
        /// How many of the best tries, from 0 to 100; 5 if it is left out. Of the part of the training that is chosen.
        best: Option<u32>,
    }

    /// Tells how far a job is.
    Query JobsGet = "jobs.get" {
        /// Which one, like `j7`.
        job: JobId,
    } optional {}
}

of_the_host! {
    /// Tells which studio this is: its version, what is open, whether it is a studio of your own or one that a person works in, and what you may do.
    Query AppHello = "app.hello" {} optional {
        /// The version of this interface that you are written for, like `0.1`. Another one is refused. Below 1.0 the second number counts, too.
        api: Option<String>,
        /// What you are called where a person can see who works with them, in 1 to 40 letters.
        name: Option<String>,
    }

    /// Lists the commands, with a sentence each.
    Query CommandsList = "commands.list" {} optional {
        /// Only those of this group, like `ghosts`.
        group: Option<String>,
        /// Only those that have these words in their name or their description.
        find: Option<String>,
    }

    /// Tells all about a command: its parameters as JSON Schema, what comes back, and an example.
    Query CommandsGet = "commands.get" {
        /// Its name, like `ghosts.set`.
        method: String,
    } optional {}

    /// Waits until a job is done, and tells what became of it. Without one it waits for everything of yours that is still being worked on, also for your ghosts
    /// whose buttons are tried. Nobody else waits meanwhile.
    Query JobsWait = "jobs.wait" {} optional {
        /// Which one, like `j7`.
        job: Option<JobId>,
    }

    /// Stops a job of yours, such as a video, or an import that you have not waited for. Nothing comes of it, and whoever waits for it gets the error `cancelled`.
    /// If it is done already, it stays done: `state` tells.
    View JobsCancel = "jobs.cancel" {
        /// Which one, like `j7`.
        job: JobId,
    } optional {}

    /// Asks calls of yours to stop. It is answered at once, before them. One that has not begun does not run; one that is running may be done before it notices. What
    /// has been done stays done, and what a call has started goes on. Its own answer says what became of it.
    View CallsCancel = "calls.cancel" {
        /// The `id` of the call.
        id: CallId,
    } optional {
        /// The rest of the batch that the call is in as well.
        batch: bool,
    }

    /// Chooses what you are told of without asking, instead of what you have chosen before. A notification says that something has changed, not what it is now.
    View EventsSubscribe = "events.subscribe" {
        /// Which ones. An empty list ends it.
        events: Vec<EventName>,
    } optional {}

    /// Lists the game's tracks.
    Query TracksList = "tracks.list" {} optional {
        /// Only those of `stadium`, `desert` or `rally`.
        environment: Option<EnvironmentName>,
        /// Only those with medal ghosts: the 90 races.
        with_ghosts: bool,
    }

    /// Tells about a track: laps, checkpoints, what its medals take, where it starts.
    Query TracksGet = "tracks.get" {} optional {
        /// Which one, like `sta/easy/0` or `Stadium B1`. The open one, if it is left out.
        track: Option<TrackName>,
    }

    /// Draws the open track from above, with the lines of the shown ghosts and where they are at a moment. There is no name in the picture.
    Query TracksLook = "tracks.look" {} optional {
        /// The moment. Where the clock is, if it is left out.
        at: Option<Moment>,
        /// Only what is around this place: `[x, z]`, the first and the third number of a `position_m`.
        centre_m: Option<[f64; 2]>,
        /// How far around `centre_m`. 50, if it is left out.
        radius_m: Option<f64>,
        /// How wide and high the picture is. 800, if it is left out.
        size_px: Option<u32>,
    }

    /// Opens a race, with its medal ghosts and the project's own, or a platform track or a puzzle as it is given, which have only the project's. Whoever drives on the one before does not any more; the ghosts stay in the project.
    Job TracksOpen = "tracks.open" {
        /// Which one, like `sta/easy/0`, or by its name in the app, like `Stadium B1`.
        track: TrackName,
    } optional {
        /// Which balloons it has, from 0 to 2: the game picks them at random, and on eight tracks cars can hit them. 0, if it is left out.
        balloon: Option<u32>,
    }

    /// Saves something of the game as a 3D model for Blender and other programs: a model, a block, a car or a whole track, as one `.glb` file (glTF 2.0). One
    /// unit is a metre, up is Y. Light and reflections stand still, as seen from in front of it. The models belong to the makers of the game.
    Query ModelsExport = "models.export" {
        /// What: a block like `sta/0x07`, a car like `desert/3` or `desert/3/shop` (its skin from 1 to 16; then `race`, `others`, `shop` or `choose`), a track
        /// like `sta/easy/0` or `Stadium B1`, one that is built here like `t4` or `last`, one that somebody has built by the name it has while it is open, or the
        /// path of a model like `graphics/tracks/sta/road.nsbmd`.
        what: String,
        /// Where it goes: a file ending in `.glb`. With `return` the answer has the `bytes`, in base64; a track can have a megabyte.
        to: Target,
    } optional {
        /// Whose light it has. `game`, if it is left out.
        light: ModelLight,
        /// A block or a track: also what cars really drive on, in a scene of its own, which most programs don't show at first.
        collision: bool,
        /// Also the simpler models that the game shows from far away, in a scene of their own. Not every block has one; of cars only the one of a race.
        distance: bool,
        /// A track: also its ground, its sky and what stands around it. They are far larger than the track.
        landscape: bool,
        /// A block as it is above the ground.
        raised: bool,
        /// Only for a track. Its own, if it is left out.
        time_of_day: Option<TimeOfDayName>,
        /// Whether a file that is there already is replaced.
        overwrite: Overwrite,
    }

    /// Tells about a video of the race as it is on the screen now, without making it: how long and about how big it gets, and whether this computer can make it.
    Query VideoGetPlan = "video.get_plan" {} optional {
        /// The first step in it. If it is left out, the start of the first ghost, or of the countdown if that is wanted, which is from -181 on.
        from_step: Option<i32>,
        /// The step after the last one. If it is left out, the video ends a moment after the followed ghost has finished.
        to_step: Option<i32>,
        /// Whether the game's countdown is shown and heard before step 0. If it is left out, only if `from_step` lies before the start of the first ghost. With `true`
        /// and without `from_step` the video begins with it: at step -181, or where a ghost starts even earlier.
        countdown: Option<bool>,
        /// Width and height in pixels, both even. `[1920, 1080]`, if it is left out.
        size_px: Option<VideoSize>,
        /// Pictures a second. 60, if it is left out.
        rate: Option<u32>,
        /// How much room it may take for how good it looks. `good`, if it is left out.
        quality: Option<VideoQuality>,
        /// How fast the race goes by: 0.25 is slow motion. At any other speed than 1 a video is silent for now.
        speed: Option<f64>,
        /// Whether it has the sound of the race. If it is left out, it has.
        sound: Option<bool>,
        /// Whether the game's music is in that sound. If it is left out, as `effects.get` says for the screen. It belongs to those who made the game: leave it out if a
        /// video is for a place that objects to such music.
        music: Option<bool>,
        /// What of the things over the picture is left out, even if it is on the screen.
        without: Vec<VideoOver>,
        /// `pictures`: numbered PNG files and a WAV file in a new folder, where no .mp4 can be made. `mp4`, if it is left out.
        kind: Option<VideoKind>,
    }

    /// Saves the race as it is on the screen now as a video: the same track, ghosts, looks, lines, effects and camera, with its sound. Whatever changes meanwhile
    /// is not in it. It goes into the folder that the person has chosen for videos in the app, and never over a file that is there. It is done when the file is
    /// there; `jobs.get` tells how far it is, and `jobs.cancel` stops it.
    Job VideoExport = "video.export" {
        /// What it is to be called. If there is a file of this name already, it gets the next free one, like `race 2.mp4`: `file` in the answer is its real name.
        to: InTheApp,
    } optional {
        /// The first step in it. If it is left out, the start of the first ghost, or of the countdown if that is wanted, which is from -181 on.
        from_step: Option<i32>,
        /// The step after the last one. If it is left out, the video ends a moment after the followed ghost has finished.
        to_step: Option<i32>,
        /// Whether the game's countdown is shown and heard before step 0. If it is left out, only if `from_step` lies before the start of the first ghost. With `true`
        /// and without `from_step` the video begins with it: at step -181, or where a ghost starts even earlier.
        countdown: Option<bool>,
        /// Width and height in pixels, both even. `[1920, 1080]`, if it is left out.
        size_px: Option<VideoSize>,
        /// Pictures a second. 60, if it is left out.
        rate: Option<u32>,
        /// How much room it may take for how good it looks. `good`, if it is left out.
        quality: Option<VideoQuality>,
        /// How fast the race goes by: 0.25 is slow motion. At any other speed than 1 a video is silent for now.
        speed: Option<f64>,
        /// Whether it has the sound of the race. If it is left out, it has.
        sound: Option<bool>,
        /// Whether the game's music is in that sound. If it is left out, as `effects.get` says for the screen. It belongs to those who made the game: leave it out if a
        /// video is for a place that objects to such music.
        music: Option<bool>,
        /// What of the things over the picture is left out, even if it is on the screen.
        without: Vec<VideoOver>,
        /// `mp4`, if it is left out. The `pictures` of `video.get_plan` are not for programs.
        kind: Option<VideoKind>,
    }

    /// Lists the ghosts that the person keeps in their library, for `{ "stored": "gf7" }` in `ghosts.import`. Nothing can be changed there.
    Query LibraryList = "library.list" {} optional {}
}

/// The `id` of a call: a text or a number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallId(pub Json);

impl<'de> Deserialize<'de> for CallId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let id = Json::deserialize(d)?;
        let is_one = id.is_string() || id.is_number();
        let no = || serde::de::Error::custom("an id is a text or a number");
        is_one.then_some(Self(id)).ok_or_else(no)
    }
}

impl crate::shape::Shape for CallId {
    fn schema() -> Json {
        serde_json::json!({ "type": ["string", "integer"] })
    }
}

/// Whose light a saved model has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelLight {
    /// The game's, in the colours: it looks as in the game everywhere.
    #[default]
    Game,
    /// That of the program that opens it, for a scene with lamps of its own.
    Program,
}

/// A time of day, as the game's files call it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeOfDayName {
    Rise,
    Day,
    Set,
}

impl From<TimeOfDayName> for tmds_core::tracks::TimeOfDay {
    fn from(t: TimeOfDayName) -> Self {
        match t {
            TimeOfDayName::Rise => Self::Rise,
            TimeOfDayName::Day => Self::Day,
            TimeOfDayName::Set => Self::Set,
        }
    }
}

/// Where something is written to. The session knows only `return`: whoever has files writes what it gets that way ([`crate::Needs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Return,
}

/// The command with this name.
pub fn spec(name: &str) -> Option<&'static Spec> {
    specs().find(|s| s.name == name)
}

/// Every command and query, also those that the host does itself.
pub fn specs() -> impl Iterator<Item = &'static Spec> {
    COMMANDS.iter().chain(QUERIES).chain(HOST)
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
        let any = self.sight.crowds_end.is_some() || race.on(self.sight.doc).next().is_some();
        if !any || self.sight.is_ready() && !self.sight.anyone() {
            return Err(Error::needs("ghost", "no ghost is shown"));
        }
        Ok(())
    }
}

/// Whether anybody sees it play.
#[derive(Serialize)]
pub struct Plays {
    /// Why the clock does not run yet, as in `playback.get`.
    pub waiting: Option<&'static str>,
    /// Whether the race is on the screen now.
    pub shown: bool,
}

impl View for PlaybackPlay {
    type Out = Plays;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Plays, Error> {
        cx.nobody_drives()?;
        cx.needs_ghosts()?;
        let t = &mut cx.stage.transport;
        t.when_hidden = self.when_hidden;
        t.play(cx.sight);
        t.went_behind += u64::from(self.go_behind);
        Ok(Plays {
            waiting: t.hindrance(cx.sight, cx.seen),
            shown: cx.seen.picture.is_some(),
        })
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
        Ok(AtStep { step: t.ticks() })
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
        let theirs = cx.drive.who() == Some(cx.by);
        cx.nobody_drives().map_err(|e| match theirs {
            true => e.with("instead", "drive.step"),
            false => e,
        })?;
        let t = &mut cx.stage.transport;
        t.playing = false;
        t.seek(cx.sight, t.ticks().floor() + f64::from(self.steps));
        Ok(AtStep { step: t.ticks() })
    }
}

impl View for PlaybackAdvance {
    type Out = AtStep;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<AtStep, Error> {
        within("steps", f64::from(self.steps), (1.0, DRIVEN.1))?;
        if let Some(e) = cx.drive.not_there_yet(cx.by) {
            return Err(e);
        }
        if let Driving::At(w) = &mut *cx.drive
            && w.who == cx.by
        {
            w.step(self.steps);
            let step = w.step_now() as f64;
            return Ok(AtStep { step });
        }
        cx.nobody_drives()?;
        cx.needs_ghosts()?;
        let t = &mut cx.stage.transport;
        t.seek(cx.sight, t.ticks() + f64::from(self.steps));
        Ok(AtStep { step: t.ticks() })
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

/// A camera of the car, or the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhichCar {
    Near,
    Bumper,
    Far,
    Next,
}

impl From<CarCamera> for WhichCar {
    fn from(c: CarCamera) -> Self {
        match c {
            CarCamera::Near => Self::Near,
            CarCamera::Bumper => Self::Bumper,
            CarCamera::Far => Self::Far,
        }
    }
}

/// When a camera does something by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Driving,
    Watching,
}

impl View for CameraChoose {
    type Out = CameraChoice;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<CameraChoice, Error> {
        let all = [
            self.loops,
            self.jumps,
            self.boosts,
            self.finish,
            self.reversing,
        ];
        if self.when.is_none() && all.iter().any(|c| *c != Change::Keep) {
            let text = "say for whom that is: `when` is `driving` or `watching`";
            return Err(Error::invalid(text).with("field", "when"));
        }
        let c = &mut cx.stage.cameras;
        c.camera = match self.camera {
            None => c.camera,
            Some(WhichCar::Near) => CarCamera::Near,
            Some(WhichCar::Bumper) => CarCamera::Bumper,
            Some(WhichCar::Far) => CarCamera::Far,
            Some(WhichCar::Next) if cx.in_the_lab => c.camera.next_in_the_lab(),
            Some(WhichCar::Next) => c.camera.next(),
        };
        let (habits, usual) = match self.when {
            None | Some(When::Driving) => (&mut c.driving, Habits::DRIVING),
            Some(When::Watching) => (&mut c.watching, Habits::WATCHING),
        };
        for (now, usual, change) in [
            (&mut habits.loops, usual.loops, self.loops),
            (&mut habits.jumps, usual.jumps, self.jumps),
            (&mut habits.boosts, usual.boosts, self.boosts),
            (&mut habits.finish, usual.finish, self.finish),
            (&mut habits.reversing, usual.reversing, self.reversing),
        ] {
            *now = match change {
                Change::Keep => *now,
                Change::Reset => usual,
                Change::To(on) => on,
            };
        }
        Ok(*c)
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
        Which::Selected => "the selected".to_owned(),
        Which::Where(_) => "those of a filter".to_owned(),
        Which::One(g) => g.key.to_string(),
    };
    let names: Vec<String> = ghosts.0.iter().take(3).map(name).collect();
    let more = if ghosts.0.len() > 3 { ", ..." } else { "" };
    format!("{}{more}", names.join(", "))
}

/// The ghosts an edit is about, each once. The project's own can be of a track that is not open.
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
            Which::Selected => {
                if sight.selected.is_empty() {
                    return Err(Error::needs("ghost", "no ghost is selected"));
                }
                keys.extend(all().into_iter().filter(|k| sight.selected.contains(k)));
            }
            Which::Where(filter) => {
                if sight.race.is_none() {
                    return Err(Error::needs("track", "no track with ghosts is open"));
                }
                keys.extend(filter.find(sight));
            }
            Which::One(g) => match g.key {
                GhostKey::Number(n) if sight.doc.has(n) => keys.push(g.key),
                _ => keys.push(resolve(sight, *g)?),
            },
        }
    }
    let mut known = std::collections::BTreeSet::new();
    keys.retain(|k| known.insert(*k));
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

impl Edit for GhostsRemove {
    type Out = Meant;

    fn words(&self) -> String {
        format!("Remove {}", names(&self.ghosts))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Meant, Error> {
        let keys = meant(&self.ghosts, &around.0)?;
        let count = keys.len();
        for key in keys {
            match key {
                GhostKey::Number(n) => cx.remove(n),
                GhostKey::Medal(_) => {
                    let text = "a medal cannot be removed, only hidden; own means all others";
                    return Err(Error::invalid(text));
                }
            }
        }
        Ok(Meant { count })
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
            visits: self.while_you_are_here,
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
    /// Why there was nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
    /// What others had done to the same track since, which is gone with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also: Option<Also>,
}

/// What undo has taken back besides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Also {
    pub blocks: usize,
    pub by: Vec<String>,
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
    pub place: PointIs,
    pub time_raw: u32,
    pub time_s: f64,
}

impl From<&Split> for SplitIs {
    fn from(s: &Split) -> Self {
        Self {
            place: s.point.into(),
            time_raw: s.time_raw,
            time_s: seconds(s.time_raw),
        }
    }
}

/// The time at a place minus another ghost's there: below zero is ahead.
#[derive(Serialize)]
pub struct GapIs {
    pub to: String,
    pub gap_raw: i32,
    pub gap_s: f64,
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
        let gap = split_difference(s.time_raw, theirs).raw;
        Some(GapIs {
            to: e.key.to_string(),
            gap_raw: gap,
            gap_s: seconds(gap),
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
    pub race_time_s: Option<f64>,
    pub kmh: Option<i32>,
    /// Laps count from 1.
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
            race_time_s: live.map(|l| seconds(l.raw)),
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
    pub finish_time_raw: Option<u32>,
    pub finish_time_s: Option<f64>,
    /// How often X put the car back. Only on a platform track, where that counts and not the time, and `null` if nobody knows it: the file is not one of
    /// this toolkit.
    pub retries: Option<u32>,
    pub shown: bool,
    pub skin: u8,
    pub offset_steps: i32,
    #[serde(flatten)]
    pub look: LookIs,
    /// `waiting`, `reading`, `ready`, `failed`, or `elsewhere` while its track is not open.
    pub state: &'static str,
    pub job: Option<String>,
    pub why: Option<String>,
    /// Whether it has buttons, and what is known of them: see [`ButtonsAre`].
    pub buttons_state: &'static str,
}

/// The rest of how a ghost looks.
#[derive(Serialize)]
pub struct LookIs {
    pub kind: GhostKind,
    /// `null` until somebody has chosen one.
    pub colour: Option<Rgb>,
    pub opacity: f64,
    pub name_tag: bool,
    pub tags: Vec<String>,
    pub locked: bool,
}

impl LookIs {
    fn of(doc: &Document, key: GhostKey, whose: Whose) -> Self {
        Self {
            kind: doc.kind(key),
            colour: doc.colour(whose),
            opacity: f64::from(doc.solid(whose)) / 100.0,
            name_tag: doc.name_tag(whose),
            tags: doc.tags(whose).iter().map(|t| t.to_string()).collect(),
            locked: doc.locked(whose),
        }
    }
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
    pub first_step: Option<i64>,
    pub last_step: Option<i64>,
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
        first_step: None,
        last_step: None,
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
    if s.doc.copy_of(n).is_some() {
        out.state = "medal";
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
            (out.first_step, out.last_step) = (Some(*from_step), Some(*to_step));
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
    pub has_buttons: bool,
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
        if s.doc.copy_of(n).is_some() {
            let text = "a copy of a medal ghost belongs to the game, as the medal does";
            return Err(Error::invalid(text));
        }
        let Some(bytes) = s.file_of(n) else {
            if s.doc.run(n).is_some() {
                let text = "this run does not get past the countdown, so there is nothing in it";
                return Err(Error::not_now("not_started", text));
            }
            return Err(match s.coming.get(&n) {
                Some(job) => still_read(*job),
                None => Error::new(Kind::NotFound, "there is no such ghost"),
            });
        };
        Ok(Exported {
            ghost: self.ghost.key.to_string(),
            bytes: crate::own::to_base64(&bytes),
            has_buttons: s.buttons(self.ghost.key).is_some(),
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
                (None, None) if s.doc.has(n) => None,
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

/// What the list says of a ghost, `None` if there is none with this name. One of the project's can be of a track that is not open.
fn ghost_is(s: &State, key: GhostKey) -> Option<GhostIs> {
    let race = s.race.as_ref();
    let entry = race.and_then(|r| Some((r, r.entry(key)?)));
    let track = match (entry, key) {
        (Some((race, _)), _) => race.source,
        (None, GhostKey::Number(n)) => s.doc.track_of(n)?,
        (None, GhostKey::Medal(_)) => return None,
    };
    let whose = Whose::of(track, key);
    let (state, job, why) = match entry.map(|(_, e)| &e.recording) {
        None => ("elsewhere", None, None),
        Some(Recording::Waiting) => ("waiting", None, None),
        Some(Recording::Reading(j)) => ("reading", Some(j.to_string()), None),
        Some(Recording::Ready(_)) => ("ready", None, None),
        Some(Recording::Failed(why)) => ("failed", None, Some(why.clone())),
    };
    let time = match (entry, key) {
        (Some((race, _)), _) => race.driver(key).and_then(|d| d.time_raw()),
        (None, GhostKey::Number(n)) => match s.driven(n) {
            Some(run) => run.result().and_then(|d| d.time_raw()),
            None => s.doc.file(n).and_then(|f| f.time_raw()),
        },
        (None, GhostKey::Medal(_)) => None,
    };
    let name = s.doc.name(key);
    Some(GhostIs {
        ghost: key.to_string(),
        track: track.name(),
        name: name.map_or_else(|| key.to_string(), str::to_owned),
        finish_time_raw: time,
        finish_time_s: time.map(seconds),
        retries: s.retries_of(key),
        shown: Race::is_on(&s.doc, key),
        skin: entry.map_or_else(|| s.doc.skin(whose).unwrap_or(0), |(_, e)| e.skin),
        offset_steps: s.doc.offset(whose),
        look: LookIs::of(&s.doc, key, whose),
        state,
        job,
        why,
        buttons_state: buttons_of(s, key).state,
    })
}

/// The ghosts of the open track in the list's order, and with `all_tracks` the project's of all others behind them.
pub(crate) fn listed(s: &State, all_tracks: bool) -> Result<Vec<GhostKey>, Error> {
    let mut keys = Vec::new();
    match &s.race {
        Some(race) => keys.extend(race.ghosts.iter().map(|e| e.key)),
        None if all_tracks => {}
        None => return Err(Error::needs("track", "no track with ghosts is open")),
    }
    if all_tracks {
        let open = s.race.as_ref().map(|r| r.source);
        let others = s.doc.numbers().into_iter();
        let others = others.filter(|(_, track)| Some(*track) != open);
        keys.extend(others.map(|(n, _)| GhostKey::Number(n)));
    }
    Ok(keys)
}

impl GhostsList {
    fn get(self, s: &Session) -> Result<GhostList, Error> {
        let s = s.state();
        let keys = listed(s, self.all_tracks)?.into_iter();
        Ok(GhostList {
            ghosts: keys.filter_map(|k| ghost_is(s, k)).collect(),
        })
    }
}

/// All that the list says, and more.
#[derive(Serialize)]
pub struct GhostDetails {
    #[serde(flatten)]
    pub is: GhostIs,
    /// Of its own drive; 0 is its start.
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
        let gone = || Error::new(Kind::NotFound, "there is no such ghost");
        if let GhostKey::Number(n) = self.ghost.key
            && let Some(file) = s.doc.file(n)
            && race.is_none_or(|r| r.source != file.track)
        {
            return Ok(GhostDetails {
                is: ghost_is(s, self.ghost.key).ok_or_else(gone)?,
                last_step: file.records.saturating_sub(1) as f64,
                splits: file.splits.iter().map(SplitIs::from).collect(),
                notes: None,
                buttons: buttons_of(s, self.ghost.key),
            });
        }
        let key = resolve(&s.sight(), self.ghost)?;
        let d = read_ghost(s, key)?;
        Ok(GhostDetails {
            is: ghost_is(s, key).ok_or_else(gone)?,
            last_step: d.ghost.last_tick(),
            splits: d.splits.iter().map(SplitIs::from).collect(),
            notes: Some(d.notes.clone()),
            buttons: buttons_of(s, key),
        })
    }
}

/// The drive of a ghost of the open track, or why it is not there.
pub(crate) fn read_ghost(s: &State, key: GhostKey) -> Result<&Driver, Error> {
    let race = s.race.as_ref();
    let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
    let entry = race.entry(key);
    let entry = entry.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
    match &entry.recording {
        Recording::Ready(d) => Ok(d),
        Recording::Waiting => Err(Error::new(Kind::NotReady, "this ghost is still being read")),
        Recording::Reading(j) => Err(still_read(*j)),
        Recording::Failed(why) => Err(Error::new(Kind::Failed, why.clone())),
    }
}

/// Steps in one answer: about 700 KB of JSON.
const MAX_PATH: usize = 5000;

#[derive(Serialize)]
pub struct PathIs {
    pub ghost: String,
    /// Of its whole drive; both are there.
    pub first_step: i64,
    pub last_step: i64,
    pub points: Vec<PathPoint>,
}

#[derive(Serialize)]
pub struct PathPoint {
    pub step: i64,
    /// 1 m is 1 u of the game. The second number is up.
    pub position_m: [f64; 3],
    /// Driven up to here.
    pub distance_m: f64,
    pub kmh: i32,
    /// Along the way of the other ghost, if there is one: as in `runs.try`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_m: Option<f64>,
    /// From -1 to 1; above 0 is left.
    pub steering: f64,
    pub lean_rad: f64,
}

impl GhostsGetPath {
    fn get(self, s: &Session) -> Result<PathIs, Error> {
        use tmds_core::tracks::fx::to_f64;
        let s = s.state();
        let key = resolve(&s.sight(), self.ghost)?;
        let d = read_ghost(s, key)?;
        let all = d.ghost.records();
        // As for every number: outside of its limits it is an error, and not cut to fit.
        let index = |what: &str, step: Option<i32>, else_: usize| {
            let Some(step) = step else { return Ok(else_) };
            let found = usize::try_from(step).ok().filter(|v| *v <= all.len());
            found.ok_or_else(|| Error::out_of_range(what, 0.0, all.len() as f64))
        };
        let from = index("from_step", self.from_step, 0)?;
        let to = index("to_step", self.to_step, all.len())?;
        let along = match self.along {
            Some(g) => Some(read_ghost(s, resolve(&s.sight(), g)?)?),
            None => None,
        };
        let every = self.every_steps.map_or(1, |n| n as usize);
        if every == 0 {
            return Err(Error::invalid("every_steps is 1 or more").with("field", "every_steps"));
        }
        let steps = (from..to.max(from)).step_by(every);
        if steps.len() > MAX_PATH {
            let e = Error::too_large("steps in one answer", MAX_PATH);
            return Err(e.with("steps", steps.len()));
        }
        let point = |i: usize| {
            let r = &all[i];
            let state = r.state();
            PathPoint {
                step: i as i64,
                position_m: r.position().map(to_f64),
                distance_m: d.distance(i as f64),
                kmh: d.ghost.speed_kmh(i).unwrap_or(0),
                progress_m: along.map(|a| a.progress_of(d.passed_at(i as f64), r.position())),
                steering: to_f64(state.steering_raw()),
                lean_rad: to_f64(state.lean_raw()),
            }
        };
        Ok(PathIs {
            ghost: key.to_string(),
            first_step: 0,
            last_step: all.len() as i64 - 1,
            points: steps.map(point).collect(),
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
    /// The name of the video's file, or of the folder with its pictures. It is in the folder that was asked for, but can have another name there.
    pub file: Option<String>,
    /// How many bytes that file has.
    pub size: Option<u64>,
    /// The sound of a video, where that had to be a file of its own beside it.
    pub sound_file: Option<String>,
    /// How many pictures of a video are done.
    pub done: Option<u64>,
    /// And how many it will have.
    pub of: Option<u64>,
    /// Of a video: 1, or 2 if the encoder stood still and it was begun again by itself. Then `done` counts from 0 again.
    pub attempt: Option<u8>,
    /// What holds it back while it is `running`: the person's `drive`, their own `video`, or its `track`, which is still being built.
    pub waits_for: Option<&'static str>,
    /// Where the sound of a video that is there is: `inside`, a `file` beside it, or `none`.
    pub sound: Option<&'static str>,
    /// What of it is not as it was wanted.
    pub warning: Option<String>,
    pub error: Option<Error>,
}

/// A path without its folders.
pub fn last_part(path: &std::path::Path) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().into_owned())
}

impl JobsGet {
    fn get(self, s: &Session) -> Result<JobIs, Error> {
        let state = s
            .job(self.job)
            .filter(|_| !s.is_anothers_film(self.job, s.asker()));
        let state = state.ok_or_else(|| Error::new(Kind::NotFound, "there is no such job"))?;
        let (state, error) = match state {
            JobState::Running => ("running", None),
            JobState::Done => ("done", None),
            JobState::Failed(e) => ("failed", Some(e.clone())),
        };
        let made = s.film_made(self.job);
        let sound = made.and_then(|m| m.sound.as_ref());
        let progress = s.film_progress(self.job);
        Ok(JobIs {
            size: made.and_then(|m| m.film.size),
            sound_file: sound.and_then(|f| last_part(&f.path)),
            done: progress.map(|p| p.0),
            of: progress.map(|p| p.1),
            attempt: s.film_attempt(self.job),
            waits_for: s.film_waits_for(self.job),
            sound: made.map(crate::film::FilmMade::sound_is),
            warning: made.and_then(|m| m.warning.clone()),
            job: self.job.to_string(),
            state,
            ghost: s.made(self.job).map(|k| k.to_string()),
            file: s.made_file(self.job).and_then(last_part),
            error,
        })
    }
}
