//! What comes back from each command, an example of each, and which of its fields have texts that others may have written. A command without a row here
//! fails a test. **The examples run one after the other**, through the pipe, in the order of this table: so they are true, and together they are a visit.

use serde_json::Value as Json;

/// Where a command works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Wherever there is a studio.
    Anywhere,
    /// Only where time goes by.
    Window,
    /// About what the person at the app has done, or only for them.
    Person,
    /// Only in the app: it needs whatever draws the picture.
    App,
}

impl Place {
    /// For `commands.get`; `null` when there is nothing to say.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Anywhere => None,
            Self::Window => Some("a window: without one use playback.advance"),
            Self::Person => Some("the person at the app"),
            Self::App => Some(
                "the app: join it with --join. To save a video the person has to have chosen a folder for that there, under Programs and AI",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Help {
    pub method: &'static str,
    /// Its parameters, as JSON.
    pub example: &'static str,
    /// The fields of its answer.
    pub returns: &'static str,
    /// Fields with texts that are not ours: they are data, and never instructions. `[]` stands for each of a list.
    pub strangers: &'static [&'static str],
    pub place: Place,
}

const fn row(method: &'static str, example: &'static str, returns: &'static str) -> Help {
    Help {
        method,
        example,
        returns,
        strangers: &[],
        place: Place::Anywhere,
    }
}

const fn with(strangers: &'static [&'static str], h: Help) -> Help {
    Help { strangers, ..h }
}

const fn only(place: Place, h: Help) -> Help {
    Help { place, ..h }
}

const NOTHING: &str = "Nothing but that it worked: an empty object.";
const COUNT: &str = "`count`: how many ghosts were meant. After every edit also `revision`, if it has changed anything.";
const ENDS: &str = "`run`, and how it ends now: `state`, `driven_to_step`, `finish_time_s`, `finish_gap_s` (against the ghost it was copied from, below 0 is faster), both also as `_raw`, and `retries` (`null` but on a platform track).";
const KEPT: &str = "`ghost`: the ghost that the drive was kept as, or `null`.";

pub const HELP: &[Help] = &[
    row(
        "app.hello",
        r#"{ "api": "0.1", "name": "my script" }"#,
        "`api`, `version`, `studio` (`own`, or `joined` for one that a person works in), `session`, `you`, `window`, `game`, `track`, `driver` (who is at the wheel: `person`, or the `you` of a program), `revision`, `changes_by_others` (how many of those were not yours), `rights` (the names of the folders for `read` and `write`, `overwrite`, `library`; and `app`, what the person has allowed in the app: `write`, whether you can save videos, and `left_bytes`, how much room there is for them).",
    ),
    row(
        "commands.list",
        r#"{ "group": "ghosts" }"#,
        "`commands`: for each its `method`, `words`, what it `changes` (`nothing`; the `view`: what is open, played, driven and looked at; or the `project`: ghosts, runs, lines) and whether `edit.undo` takes that back, `undo`.",
    ),
    row(
        "commands.get",
        r#"{ "method": "ghosts.set" }"#,
        "`method`, `words`, `changes` and `undo` as in `commands.list`, `params` and `options` as JSON Schema, `returns`, an `example`, `dry_run` (whether it can be tried), `needs`, and `strangers`: the fields with texts of others.",
    ),
    row(
        "tracks.list",
        r#"{ "with_ghosts": true }"#,
        "`tracks`: for each its `track`, its `name` in the app like `Stadium A1`, `environment`, `kind`, `has_ghosts`, and `can_drive`: whether `tracks.open` opens it.",
    ),
    row(
        "tracks.get",
        r#"{ "track": "sta/practice/0" }"#,
        "`track`, `name`, `environment`, `kind`, `laps`, `checkpoints` in each lap, `blocks`, `medals` with the times to beat, or on a platform track the `respawns` that are still enough, `to_build_with` (a puzzle: which `block` it gives, the `count`, and its `slot` in the game's bar; else `null`), `start_m`, `open`.",
    ),
    row(
        "tracks.open",
        r#"{ "track": "sta/practice/0" }"#,
        "`job`, `state`, `track`, `name`, and `ghosts`: the names of those that are on it.",
    ),
    row(
        "tracks.look",
        r#"{ "size_px": 400 }"#,
        "`png`: the picture, in base64; and in numbers what is where on it: `track`, `step`, `size_px`, `map` (which part of the world it is), `heights_m`, `ghosts` with their `colour`, `position_m`, `kmh` and `at_px`, `ghosts_left_out`, `places` (checkpoints and the finish), `colours`.",
    ),
    row(
        "events.subscribe",
        r#"{ "events": ["document.changed"] }"#,
        "`events`: what you are told of from now on.",
    ),
    with(
        &["ghosts[].name"],
        row(
            "library.list",
            "{}",
            "`ghosts`, the newest first: `stored` (for `from`), `name`, `track` if it is known, `added_utc_s`.",
        ),
    ),
    row(
        "ghosts.import",
        r#"{ "from": { "path": "ghosts/anna.ghost" }, "name": "Anna" }"#,
        "`ghost`: its number in this project, `job`, `state`.",
    ),
    row(
        "jobs.get",
        r#"{ "job": "j1" }"#,
        "`job`, `state` (`running`, `done`, `failed`), `ghost` that it has made, `error`. Of a video also `done` and `of`, in pictures (after the last one the file is put together), `waits_for`: what holds it back, the person's `drive`, their own `video`, or its `track`, which is still being built, and `attempt`: 1, or 2 if the encoder stood still and the app has begun again by itself, with `done` from 0 on; and when it is there `file`: its name, `size`, `sound`: `inside`, `file` or `none`, `sound_file`, and `warning` if something of it is not as you wanted.",
    ),
    row(
        "jobs.wait",
        "{}",
        "`state`: `done`, when nothing of yours is being worked on. With a `job` also that, and the `ghost` or the `file` that it has made, with its `size`, `sound`, `sound_file` and `warning`. If the job has failed, its error.",
    ),
    row(
        "jobs.cancel",
        r#"{ "job": "j1" }"#,
        "`job`, and its `state` now: `failed` if it was stopped, `done` if it was done already. Of a video nothing is left then; with `wait: false` it can still be `running` for a moment.",
    ),
    row(
        "calls.cancel",
        r#"{ "id": 7 }"#,
        "`asked_to_stop`: how many calls that was. One that was nearly done is done all the same.",
    ),
    with(
        &["ghosts[].name", "ghosts[].tags"],
        row(
            "ghosts.list",
            "{}",
            "`ghosts`: for each `ghost`, `track`, `name`, `finish_time_s` and `finish_time_raw` (`null`: not finished), `retries` (on a platform track, `null` if nobody knows them), `shown`, `skin`, `offset_steps`, `kind`, `colour`, `opacity`, `name_tag`, `tags`, `locked`, `state` (`ready`, or `elsewhere` for another track), `job`, `why`, `buttons_state`.",
        ),
    ),
    with(
        &["name", "tags"],
        row(
            "ghosts.get",
            r#"{ "ghost": "gold" }"#,
            "All of `ghosts.list`, and `last_step`, `splits` (each with its `place`, whose `lap` and `number` count from 1, `time_s`, `time_raw`), `notes` about what is odd, `buttons` with their `state`: `same` if they give exactly this drive. Then it can be taken over and made a run of.",
        ),
    ),
    row(
        "ghosts.get_path",
        r#"{ "ghost": "gold", "every_steps": 60 }"#,
        "`ghost`, `first_step`, `last_step`, `points`: for each `step`, `position_m` (the second number is up), `distance_m`, `kmh`, `steering` (1 is left, -1 is right), `lean_rad`, and with `along` `progress_m`.",
    ),
    row(
        "ghosts.get_gaps",
        r#"{ "ghost": "silver", "against": "gold" }"#,
        "`ghost`, `against`, `by`, `gaps`: for each `place` the `gap_s` there, above 0 is behind, and `section_gap_s`, what was lost since the place before; both also as `_raw`.",
    ),
    row(
        "ghosts.set",
        r##"{ "ghosts": "last", "colour": "#ff8800", "tags": ["wet"] }"##,
        COUNT,
    ),
    row(
        "ghosts.select",
        r#"{ "ghosts": { "kind": "file" } }"#,
        "`selected`: all that are selected now.",
    ),
    row(
        "ghosts.duplicate",
        r#"{ "ghosts": "last" }"#,
        "`ghosts`: the numbers of the copies.",
    ),
    row(
        "ghosts.move",
        r#"{ "ghosts": "last", "before": "gold" }"#,
        COUNT,
    ),
    row("ghosts.follow", r#"{ "ghost": "silver" }"#, NOTHING),
    row(
        "ghosts.export",
        r#"{ "ghost": "g1", "to": { "path": "ghosts/best.ghost" } }"#,
        "`ghost`, `has_buttons`. With `return` the file as `bytes`, in base64; with a path `path`, `size`, `replaced`.",
    ),
    with(
        &["text"],
        row(
            "ghosts.export_csv",
            r#"{ "to": { "path": "ghosts/list.csv" } }"#,
            "`rows`. With `return` the table as `text`; with a path `path`, `size`, `replaced`.",
        ),
    ),
    with(
        &["list[].name", "list[].changes"],
        row(
            "ghosts.preview_csv",
            r#"{ "from": { "path": "ghosts/list.csv" } }"#,
            "`rows`, `changing`, `wrong`, `unsure` (named by nothing but their number), `elsewhere` (of other tracks), `list`: for each row its `line`, `ghost`, `name`, `changes` (`column`, `from`, `to`), or its `problem` and `column`.",
        ),
    ),
    row(
        "ghosts.import_csv",
        r#"{ "from": { "path": "ghosts/list.csv" } }"#,
        COUNT,
    ),
    row(
        "lines.set",
        r#"{ "shown": true, "colour": { "by": "speed" } }"#,
        "`count`: how many ghosts it was for; `null` for all that have no choice of their own.",
    ),
    row(
        "lines.get",
        r#"{ "ghost": "gold" }"#,
        "`shown`, `width`, `width_in`, `opacity`, `through`, `part`, `next_s`, `trail_s`, `colour`, `as_all_others`, `legend`.",
    ),
    row(
        "lines.get_legend",
        "{}",
        "`ghost`, `by`, `unit`, `min`, `max`, `stops`: each `colour` with its `value`.",
    ),
    row(
        "effects.set",
        r#"{ "preset": "everything", "seen": "as_in_the_game", "tyre_smoke": { "on": true, "whose": "all" } }"#,
        NOTHING,
    ),
    row(
        "effects.get",
        "{}",
        "`preset` for what is heard and `seen` for what is seen (`null` if it is none of them), and for `music`, `engine`, `nearest_engine`, `checkpoint`, `skid`, `crash`, `horn`, `boost_sound`, `countdown_beeps`, `countdown_pictures`, `start_lamps`, `race_display`, `fades`, `turning_sky`, `tyre_smoke`, `car_lights`, `guessed_braking` each whether it is `on`, `whose`, `how` sure it is for the followed ghost (`exact`, `worked_out`, `partly_ours` or `ours`), and whether it is `in_the_game` here.",
    ),
    row(
        "sound.set",
        r#"{ "volume": 0.5 }"#,
        "`on`, `volume`: how it stands now.",
    ),
    row("sound.horn", "{}", NOTHING),
    row(
        "camera.set",
        r#"{ "of": "behind", "yaw_deg": 90 }"#,
        "`yaw_deg`, `pitch_deg`, `distance`: how it stands now.",
    ),
    row(
        "camera.choose",
        r#"{ "camera": "bumper", "when": "watching", "boosts": true }"#,
        "`camera`, and for `driving` and for `watching` whether it does each by itself: `loops`, `jumps`, `boosts`, `finish`, `reversing`. How all of it stands now.",
    ),
    only(
        Place::Window,
        row(
            "playback.play",
            "{}",
            "`shown`: whether the race is on the screen now; `waiting`: why the clock does not run yet, or `null`.",
        ),
    ),
    row("playback.pause", "{}", NOTHING),
    row(
        "playback.seek",
        r#"{ "at": { "race_s": 1.5 } }"#,
        "`step`: where the clock is now.",
    ),
    row(
        "playback.step",
        r#"{ "steps": -5 }"#,
        "`step`: where the clock is now.",
    ),
    row(
        "playback.advance",
        r#"{ "steps": 60 }"#,
        "`step`: where the clock is now.",
    ),
    row("playback.set", r#"{ "speed": 0.5 }"#, NOTHING),
    row(
        "playback.get",
        "{}",
        "`track`, `playing`, `waiting`, `step`, `first_step`, `last_step`, `speed`, and of the `followed` ghost `race_time_s`, `race_time_raw`, `kmh`, `lap`, `laps`, `last_split` with the `gaps` to all others, `finished`, `ended`.",
    ),
    row(
        "drive.start",
        r#"{ "skin": 3 }"#,
        "`job`, `state`. The car stands at the countdown then, 181 steps before the race clock.",
    ),
    row(
        "drive.hold",
        r#"{ "accelerate": true, "left": false }"#,
        NOTHING,
    ),
    row(
        "drive.step",
        r#"{ "steps": 300 }"#,
        "`step` after which the car stands, `driven`: how many steps it were, `state`: `paused`, `refused` where the simulation cannot go on, or `over`.",
    ),
    row("drive.pause", "{}", NOTHING),
    only(Place::Window, row("drive.resume", "{}", NOTHING)),
    row(
        "drive.get",
        "{}",
        "`state`, `who`, `against`, `step` that is shown, `waits_at_step` if the physics lab looks back from the drive's end, `position_m`, `race_time_s`, `kmh`, `lap`, `laps`, `respawns`, `counts_respawns` (a platform track: they count, not the time), `last_split`, `finish_time_s`, `won`, `refused_piece`, `late_steps`, `events`, `kept`, `job`, and of the person's finished drives that nobody has decided about the `last` one and the `fastest`; times also as `_raw`.",
    ),
    row("drive.from_here", "{}", NOTHING),
    row("drive.back", r#"{ "steps": 120 }"#, NOTHING),
    row("drive.restart", "{}", KEPT),
    row("drive.stop", "{}", KEPT),
    only(
        Place::Person,
        row(
            "drive.set_keys",
            r#"{ "does": "horn", "keys": ["Q"] }"#,
            NOTHING,
        ),
    ),
    only(
        Place::Person,
        row("drive.keep_last", r#"{ "name": "Nearly" }"#, KEPT),
    ),
    only(Place::Person, row("drive.bring_back", "{}", KEPT)),
    // `g3` is made here, a drive of its own: `VISIT` drives it.
    row(
        "ghosts.get_buttons",
        r#"{ "ghost": "g3" }"#,
        "`ghost`, `first_step`, `last_step`, `presses`: for each `button` from when (`from_step`) to when (`to_step`, not included) it was held.",
    ),
    row("physics.open", "{}", NOTHING),
    row(
        "physics.set_overlays",
        r#"{ "surface": true, "grip": false }"#,
        NOTHING,
    ),
    row(
        "physics.get_step",
        r#"{ "ghost": "g3", "at": { "step": 60 } }"#,
        "`ghost`, `step`, `how` (`exact`, or `estimated` for a ghost without buttons) and `why`, `unknown`: what is `null` then; `position_m`, `forward`, `up`, `left`, `velocity_m_per_s`, `forward_speed_m_per_s`, `side_speed_m_per_s`, `kmh`, `has_ended`, `steering` (1 is left), `accelerator`, `brake`, `gear`, `rpm`; `grip`: `needed_acceleration_m_per_s2`, `limit_acceleration_m_per_s2`, `slides`; `forces`: each `force`, its `wheel`, `acceleration_m_per_s2` and `stage`; `wheels`: each `wheel`, whether it `touches`, `compression_m`, and what is under it: `point_m`, `normal`, `surface`, `piece`, `triangle`; `crash`: each `corner` that hit something, `speed_m_per_s`, and the same.",
    ),
    row(
        "physics.explain",
        r#"{ "ghost": "g3", "at": { "step": 60 }, "stage": "engine" }"#,
        "`ghost`, `step`, `how`, `why`, `unknown` as in `physics.get_step`; `sentences`: what matters most; `stages`: each `stage` with its `title`, a `sentence`, and its `equations`: the number of the `equation`, its `rule`, the `part` of the car, what it is `about`, the `formula`, the same `with_numbers`, `why` this case applied, its `result` and its `inputs`, which have a `name`, `unit`, `value`, `raw`, and where they come `from` (an `equation`, or a `key` of the game's numbers).",
    ),
    row(
        "physics.step",
        r#"{ "steps": -1 }"#,
        "`step` that is looked at, and for whoever drives `waits_at_step`: the drive's end, where nothing has changed.",
    ),
    row(
        "physics.step_stages",
        r#"{ "stages": 3 }"#,
        "`step`, the `stage` that was worked out last, and `waits_at_step` as in `physics.step`.",
    ),
    row("physics.close", "{}", NOTHING),
    row("runs.add", r#"{ "of": "g3" }"#, "`run`: its number."),
    row(
        "runs.set_presses",
        r#"{ "run": "g4", "from_step": 40, "to_step": 60, "buttons": ["left"], "presses": [{ "button": "left", "from_step": 45, "to_step": 55 }] }"#,
        ENDS,
    ),
    row(
        "runs.move_presses",
        r#"{ "run": "g4", "from_step": 40, "to_step": 60, "by_steps": 20, "buttons": ["left"] }"#,
        ENDS,
    ),
    row(
        "runs.insert_steps",
        r#"{ "run": "g4", "at_step": 10, "steps": 30 }"#,
        ENDS,
    ),
    row(
        "runs.delete_steps",
        r#"{ "run": "g4", "from_step": 0, "to_step": 30 }"#,
        ENDS,
    ),
    with(
        &["name"],
        row(
            "runs.get",
            r#"{ "run": "g4", "at_step": 100 }"#,
            "`run`, `name`, `of`, `first_step`, `last_step`, `changed_from_step` (the buttons), `differs_from_step` (the car), `state` (`finished`, `no_more_buttons`, `too_many_pieces`, `back_to_start`), `driven_to_step`, `finish_time_s`, `finish_gap_s`, `retries` (`null` but on a platform track), `splits`, `missed`, and `car` before `at_step`: `step`, `position_m`, `kmh`, `velocity_m_per_s`, `direction`.",
        ),
    ),
    row(
        "runs.try",
        r#"{ "run": "g4", "along": "gold", "variants": [{ "changes": [] }, { "changes": [{ "from_step": 80, "to_step": 119, "buttons": ["accelerate"], "presses": [] }] }] }"#,
        "`tried`: how many of the variants, from the first on; `best`: the number of the best one, from 0 on, on a platform track by retries before the time; `results`: for each `state`, `step`, `finish_time_s`, `retries` (`null` but on a platform track), `progress_m`, `splits`, `car`.",
    ),
    row(
        "runs.hold_last",
        r#"{ "run": "g4" }"#,
        "`steps`: how many it is longer now.",
    ),
    row(
        "runs.keep",
        r#"{ "run": "g4", "name": "Better" }"#,
        "`ghost`: the same number.",
    ),
    row("timeline.open", r#"{ "ghost": "gold" }"#, NOTHING),
    row("timeline.close", "{}", NOTHING),
    row(
        "edit.undo",
        "{}",
        "`undone`: what it was, in words; `null` if there was nothing, and then `why`. For the person also `also`: how many `blocks` that others have put into the same track went with it, and whose (`by`).",
    ),
    row(
        "edit.redo",
        "{}",
        "`redone`: what it was, in words; `null` if there was nothing.",
    ),
    row(
        "drive.take_over",
        r#"{ "ghost": "g3", "at": { "of": { "ghost": "g3", "step": 60 } } }"#,
        "`job`, `state`. The car is there then, and waits.",
    ),
    only(
        Place::App,
        row(
            "video.get_plan",
            r#"{ "from_step": 0, "to_step": 600, "size_px": [1280, 720] }"#,
            "`from_step`, `to_step`, `length_s`, `pictures`, `size_px`, `about_bytes` (mostly fewer, and at times a little more; `null` for numbered pictures), whether it is `possible` here and has `sound` and `music`, and `why` if something is missing.",
        ),
    ),
    only(
        Place::App,
        row(
            "video.export",
            r#"{ "to": { "app": "race.mp4" }, "without": ["names"] }"#,
            "`from_step`, `to_step`, `countdown`, `length_s`, `pictures`, `size_px`, `about_bytes` (mostly fewer, and at times a little more), and `job`, `state`. When it is there also `file`: its real name, `size` in bytes, `sound`: `inside`, `file` or `none`, `sound_file` if it is a file beside it, and `warning` if something of it is not as you wanted. With `dry_run` `possible` and `sound` too, which are `null` with `wait: false` as long as nobody knows. If it is `cancelled` and `why` is `the_persons`, the person has stopped it: do not begin it again unless they ask you to.",
        ),
    ),
    row(
        "models.export",
        r#"{ "what": "sta/0x07", "to": { "path": "ghosts/finish.glb" }, "collision": true }"#,
        "`name`, `triangles`, `lost`: in sentences what of it other programs cannot show. With `return` the file as `bytes`, in base64; with a path `path`, `size`, `replaced`.",
    ),
    row("ghosts.remove", r#"{ "ghosts": "g1" }"#, COUNT),
    // `g5` is another run.
    row("runs.discard", r#"{ "run": "g5" }"#, NOTHING),
    // The tracks that are built here come last: they are counted with the ghosts, whose numbers are written above.
    row(
        "build.new",
        r#"{ "environment": "stadium", "name": "Mine" }"#,
        "`track`: its name from now on, like `t4`.",
    ),
    row("build.open", r#"{ "track": "last" }"#, NOTHING),
    row(
        "build.place",
        r#"{ "blocks": [{ "block": "sta/0x01", "cell": [8, 0, 16] }, { "block": "sta/0x07", "cell": [8, 0, 15] }] }"#,
        "`track`, and what was `replaced`: a list of blocks with `block`, `cell` and `rotation`.",
    ),
    row(
        "build.move",
        r#"{ "block": { "block": "sta/0x07", "cell": [8, 0, 15] }, "cell": [8, 0, 14] }"#,
        "As `build.place`: `track`, `replaced`.",
    ),
    row(
        "build.wear",
        r#"{ "blocks": [{ "block": "sta/0x07", "cell": [8, 0, 14] }] }"#,
        NOTHING,
    ),
    row(
        "build.remove",
        r#"{ "blocks": [{ "block": "sta/0x07", "cell": [8, 0, 14] }] }"#,
        NOTHING,
    ),
    row("build.set", r#"{ "laps": 3 }"#, NOTHING),
    // Earlier visits are in the person's library.
    only(
        Place::Person,
        row("build.go_back", r#"{ "when": 60 }"#, NOTHING),
    ),
    with(
        &["tracks[].name"],
        row(
            "build.list",
            "{}",
            "`tracks`: each `track` with its `name`, `environment`, how many `blocks`, whether it is `open` in the builder, and whether you `may_change` it. A solution of a puzzle has in `solves` which one.",
        ),
    ),
    with(
        &["name"],
        row(
            "build.get",
            "{}",
            "`track`, `name`, `environment`, `blocks`, `open`, `may_change`; `list`: its blocks in the game's order, each with `block`, `cell`, `rotation`, and `own` where a block of your own stands; `own`: those, if there are any, each with its `own`, the game's `block` that it stands for, the `count` of its places and its `name`; `most_blocks` there can be; `laps`; `missing`: what it still needs; `best_s`: the best time on exactly these blocks, or `null`; `best_in_one_go`: whether it was driven without going back in time; `before`: the states for `build.go_back`, each with `when` and its number of `blocks`. A solution of a puzzle also has `solves` and `puzzle`: its `track`; `given`: so many blocks of `list`, the first ones, belong to the puzzle and stay; `to_build_with`: each `block` with how many are `left` `of` those there are; `medal`: what the best time wins, or `null`. `no_solution`: why a file that says it is one is none.",
        ),
    ),
    row(
        "build.ends",
        "{}",
        "`ends`: each `cell` and `side`, as `build.fits` takes them, and the `block` whose road ends there.",
    ),
    row(
        "build.fits",
        r#"{ "end": { "cell": [8, 0, 16], "side": "-z" } }"#,
        "`fits`: each `block`, the `ways` to put it there (`cell`, `rotation`), and how `often` the game's tracks go on like that; `total`: how many there are.",
    ),
    row("build.copy", r#"{ "track": "last" }"#, "`track`: the copy."),
    row(
        "build.export",
        r#"{ "track": "last", "to": { "path": "ghosts/hills.tmdstrack" } }"#,
        "`track`; `path` and `size` of the file, and whether one was `replaced`, or with `return` its `bytes` in base64; `goes_on_from`: the tracks of the game that it goes on from, whose part is not in the file; `own`: the blocks of your own that are on it and go along, each with its `count`, and its `name` with `block_names`; how many `ghosts` are in it, and in `not_yours` those that somebody else has driven or of which nobody has said whose they are; `missing_blocks`: the game's blocks in whose place a ghost has driven on one of somebody's own that is not in the file.",
    ),
    row(
        "build.import",
        r#"{ "from": { "path": "ghosts/hills.tmdstrack" } }"#,
        "`track`: its name from now on, like `t4`; `is_new`: whether it was not there already; `goes_on_from`, `own` and `missing_blocks` as in `build.export`; how many `ghosts` are in the file; `left_out`: so many ghosts and blocks in it could not be used; with `with_ghosts` also `ghost_files`, each for the `from` of `ghosts.import`.",
    ),
    with(
        &["name", "author"],
        row(
            "build.preview_nations",
            r#"{ "from": { "path": "ghosts/hills.Challenge.Gbx" } }"#,
            "`name` and `author`, as the file has them; `blocks`: how many it has, without those that the game there puts down by itself; `fit`: how many of them there are here, `unsure` of these not for certain; `left` and `misplaced`: those that there are not, or not at that height, each `block` with its `kind` (`dirt`, `trench`, `scenery` and so on) and `count`; `road`: from the start over how many `blocks` and `jumps` it goes, whether it `reaches_finish`, whether that is `likely`, and what is `missing` where it stops; `size` in cells, `driven_on`: how many blocks, the `room` there is here, `has_room`; `parts`: what can be opened, each `part` with its `blocks`, how many of the road it `begins_after`, how many are `driven` one after the other, `has_start`, `has_finish`, `gaps`, and how many were left out as another block or its pillar is there (`crowded`); `in_no_part`: how many are in none of them; `unsure_ways`: blocks that may look another way here; `has_mod`; `tmunlimiter`: most of the track may be missing.",
        ),
    ),
    row(
        "build.import_nations",
        r#"{ "from": { "path": "ghosts/hills.Challenge.Gbx" } }"#,
        "`track`: its name from now on, like `t4`; `is_new`: whether it was not there already; how many `blocks` it has; which `part` of how many `parts`; how many `gaps` are open; `unsure_ways` as in `build.preview_nations`.",
    ),
    row(
        "build.gaps",
        r#"{ "track": "last" }"#,
        "`track`; `gaps`: each `block` that is missing, by its name in the other game, with its `kind`, its `cell`, and `nearest`: the `block` and `rotation` that go on best there, or `null`; and `with`: the cells of the gaps before it that have to be closed in the same call, because no road leads there yet; `closed`: how many there were besides.",
    ),
    row(
        "build.close_gaps",
        r#"{ "blocks": ["StadiumRoadDirt"], "track": "last" }"#,
        "`track`; `put`: each `block` with its `cell` and `rotation`; `open`: how many of those that were meant are still missing.",
    ),
    row("build.clear", r#"{ "track": "last" }"#, NOTHING),
    row(
        "build.solve",
        r#"{ "puzzle": "puz/easy/0" }"#,
        "`track`: its name from now on, like `t4`; `is_new`: whether it was made just now.",
    ),
    row("build.close", "{}", NOTHING),
    row(
        "own.new",
        r#"{ "of": "sta/0x02", "name": "Mine" }"#,
        "`block`: its name from now on, like `b2`.",
    ),
    row("own.open", r#"{ "block": "last" }"#, NOTHING),
    row("own.shape", r#"{ "kind": "hill", "height_m": 1 }"#, NOTHING),
    row(
        "own.lift",
        r#"{ "points": [[4, 4]], "by_m": 0.5 }"#,
        NOTHING,
    ),
    row(
        "own.ground",
        r#"{ "ground": "grass", "fields": [[3, 3], [4, 3]] }"#,
        NOTHING,
    ),
    row("own.set", r#"{ "name": "Mine" }"#, NOTHING),
    with(
        &["name"],
        row(
            "own.get",
            "{}",
            "`block`, `name`; `of`: the game's block that is changed; `open`: whether it is in the editor; `may_change`; `can_dip`: whether anything of it can be below the road's level; `way`: the way of a road that goes straight through it, as `turn` in `own.shape`, or `null`; `shape`: the ready shape it has, with `kind`, `height_m`, `length_m` and `turn`, or `null`; `points`: how many there are by x and by z; `heights_cm`: a row for each point by x, in it one for each by z; `shut`: the points that stay where they are; `grounds`: if anything is painted, a row for each field by x, in it one for each by z, `null` where it is as the game has it.",
        ),
    ),
    row(
        "own.try",
        "{}",
        "`cars`: from the slowest to the fastest one `speed_km_h`, `verdict` (`rolls`, `lands_well`, `bumps`, `hits_hard`, `beside_the_road`, `off_the_road`, `on_its_roof`, `stuck` or `unknown`), `speed_behind_km_h`, `longest_flight_steps`, and `hits`: `at_m` from where the block begins and `speed_m_s`. None, if no road goes straight through. `too_high`: the game may not find the block under a car up there.",
    ),
    row("own.close", "{}", NOTHING),
    row("own.delete", r#"{ "block": "last" }"#, NOTHING),
    row(
        "crowds.open",
        r#"{ "from": { "path": "ghosts/training.ghostpack" } }"#,
        "`crowd`: its number, `tries`: how many are in it. They are driven after that: `jobs.wait` waits for them where there is no window.",
    ),
    row(
        "crowds.set",
        r#"{ "crowd": 1, "most": 1000, "colour": "training", "lines": true }"#,
        NOTHING,
    ),
    with(
        &["crowds[].name"],
        row(
            "crowds.list",
            r#"{ "best": 3 }"#,
            "`crowds`: for each `crowd` its `name`, `shown`, `tries` in all, `finished` of them, `tries_shown`, `tries_coming` that are still to be driven, `tries_left_out` that did not come out as in the training, `tries_without_room` that memory has no room for, `most`, `part`, `colour`, `lines`, `why` none can be shown, and `best`: for each `try`, which is its number, `finish_time_s` and `finish_time_raw` (`null`: not finished), `to_finish_m`, `points`, `retries`, and whether it is `shown`.",
        ),
    ),
    row(
        "crowds.keep",
        r#"{ "crowd": 1, "number": 4 }"#,
        "`ghost`: its number in this project, `job`, `state`.",
    ),
    row("crowds.remove", r#"{ "crowd": 1 }"#, NOTHING),
];

/// What is done in the visit between the examples: before this method, these calls.
pub const VISIT: &[(&str, &[(&str, &str)])] = &[
    (
        "drive.from_here",
        &[("physics.step", r#"{ "steps": -20 }"#)],
    ),
    (
        "ghosts.get_buttons",
        &[
            ("drive.start", "{}"),
            ("drive.hold", r#"{ "accelerate": true }"#),
            ("drive.step", r#"{ "steps": 300 }"#),
            ("drive.stop", r#"{ "keep": true, "name": "Mine" }"#),
        ],
    ),
    (
        "runs.discard",
        &[("drive.stop", "{}"), ("runs.add", r#"{ "of": "g3" }"#)],
    ),
];

pub fn help(method: &str) -> Option<&'static Help> {
    HELP.iter().find(|h| h.method == method)
}

/// Takes the texts of others out of an answer. In place of a name there is the ghost's number, and `names_left_out` says how many it were.
pub fn leave_out_names(method: &str, answer: &mut Json) {
    let mut count = 0;
    for path in help(method).map_or(&[][..], |h| h.strangers) {
        let parts: Vec<&str> = path.split('.').collect();
        count += leave_out(&parts, answer);
    }
    if count > 0 {
        answer["names_left_out"] = count.into();
    }
}

fn leave_out(path: &[&str], within: &mut Json) -> usize {
    let [first, rest @ ..] = path else { return 0 };
    if let Some(list) = first.strip_suffix("[]") {
        let all = within.get_mut(list).and_then(Json::as_array_mut);
        return all
            .into_iter()
            .flatten()
            .map(|one| leave_out(rest, one))
            .sum();
    }
    // The number of the ghost or run that this is about, which is what it is called until somebody gives it a name.
    let number = ["ghost", "run", "stored", "track"]
        .iter()
        .find_map(|k| within.get(*k).filter(|v| v.is_string()).cloned());
    let Some(field) = within.get_mut(*first) else {
        return 0;
    };
    match (*first, &mut *field) {
        ("changes", Json::Array(all)) => {
            let of_theirs = all
                .iter_mut()
                .filter(|c| c["column"] == "name" || c["column"] == "tags");
            of_theirs
                .map(|c| (c["from"], c["to"]) = (Json::Null, Json::Null))
                .count()
        }
        ("text", Json::String(table)) => {
            let (without, count) = tmds_session::without_names(table);
            *field = without.into();
            count
        }
        (_, Json::Array(tags)) if tags.is_empty() => 0,
        (_, Json::Array(tags)) => {
            let count = tags.len();
            *field = Json::Null;
            count
        }
        (_, Json::String(name))
            if Some(name.as_str()) != number.as_ref().and_then(Json::as_str)
                && !name.is_empty() =>
        {
            *field = number.unwrap_or(Json::Null);
            1
        }
        _ => 0,
    }
}
