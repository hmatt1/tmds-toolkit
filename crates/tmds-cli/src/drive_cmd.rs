//! `tmds ghosts drive|check`: ghosts made of buttons (`docs/formats/studio-ghost.md`).

use std::fmt::Write as _;

use tmds_core::cars::CarLibrary;
use tmds_core::custom::{CustomTrack, PackedTrack};
use tmds_core::ghosts::{Ghost, TICK, TrackLayout, track_layout};
use tmds_core::tracks::{
    CustomSource, HudTime, PlaceOptions, TimeOfDay, Track, TrackLibrary, TrackSource,
};
use tmds_core::vfs::Vfs;
use tmds_sim::driver::COUNTDOWN;
use tmds_sim::ghost::{self, About, Block, Extra, Kind, Misfit, TrackRef, Verdict, What};
use tmds_sim::{Buttons, Drive, MAX_UPDATES, RunStart, SIM_VERSION, Stop, World};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// ---- buttons as text ----

const NAMES: [(&str, Buttons); 9] = [
    ("a", Buttons::ACCELERATE),
    ("b", Buttons::BRAKE),
    ("left", Buttons::LEFT),
    ("right", Buttons::RIGHT),
    ("up", Buttons::UP),
    ("down", Buttons::DOWN),
    ("r", Buttons::HORN),
    ("x", Buttons::RESPAWN),
    ("y", Buttons::RESTART),
];

/// Reads a list of buttons: `a+left:40` holds A and left for 40 updates, `-:10` nothing for 10. Spaces and lines part them; `#` begins a
/// remark up to the end of the line.
pub fn parse_buttons(text: &str) -> Result<Vec<Buttons>> {
    let mut out: Vec<Buttons> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("");
        for word in line.split_whitespace() {
            let wrong = |why: String| format!("line {}: {word:?}: {why}", n + 1);
            let (names, count) = word
                .split_once(':')
                .ok_or_else(|| wrong("write it like a+left:40, that is buttons:updates".into()))?;
            let count: usize = count
                .parse()
                .map_err(|_| wrong(format!("{count:?} is not a number of updates")))?;
            let mut held = Buttons::NONE;
            for name in names.split('+').filter(|_| names != "-") {
                let (_, b) = NAMES
                    .iter()
                    .find(|(k, _)| name.eq_ignore_ascii_case(k))
                    .ok_or_else(|| {
                        let all: Vec<&str> = NAMES.iter().map(|(k, _)| *k).collect();
                        wrong(format!(
                            "no button {name:?}. There are {}, and - for none",
                            all.join(", ")
                        ))
                    })?;
                held = held | *b;
            }
            if !held.is_possible() {
                return Err(wrong(
                    "left with right, or up with down: the game never sees both".into(),
                )
                .into());
            }
            if count > MAX_UPDATES - out.len() {
                return Err(wrong(format!("a drive has at most {MAX_UPDATES} updates")).into());
            }
            out.resize(out.len() + count, held);
        }
    }
    if out.is_empty() {
        return Err("the list of buttons is empty".into());
    }
    Ok(out)
}

/// What the remarks of a list say about it. The files of `tools/emulator-trace` name the race in the first line, and begin where the
/// emulator's saved state is, inside the countdown.
#[derive(Debug, Default, PartialEq, Eq)]
struct Remarks {
    /// `# RallyB2`: `ral/easy/1`.
    race: Option<String>,
    /// `# begins at update 19`.
    begins_at: Option<usize>,
}

impl Remarks {
    fn of(text: &str) -> Self {
        let mut out = Self::default();
        for line in text.lines() {
            let Some((_, remark)) = line.split_once('#') else {
                continue;
            };
            let remark = remark.trim();
            if let Some(n) = remark.strip_prefix("begins at update ") {
                out.begins_at = out.begins_at.or(n.trim().parse().ok());
            }
            out.race = out.race.or_else(|| race_of(remark));
        }
        out
    }
}

/// The game's name of a race, such as RallyB2, as `ral/easy/1`.
fn race_of(name: &str) -> Option<String> {
    let (folder, rest) = [("Stadium", "sta"), ("Desert", "des"), ("Rally", "ral")]
        .iter()
        .find_map(|(n, folder)| Some((folder, name.strip_prefix(n)?)))?;
    let &[group @ b'A'..=b'F', number @ b'1'..=b'5'] = rest.as_bytes() else {
        return None;
    };
    let group =
        ["practice", "easy", "medium", "hard", "extreme", "bonus"][usize::from(group - b'A')];
    Some(format!("{folder}/{group}/{}", number - b'1'))
}

/// Days since 1970-01-01 of a date like 2026-12-23.
pub fn parse_date(s: &str) -> Result<u32> {
    let wrong = || format!("{s:?} is not a date like 2026-12-23");
    let parts: Vec<&str> = s.split('-').collect();
    let [y, m, d] = parts[..] else {
        return Err(wrong().into());
    };
    let (y, m, d): (i64, i64, i64) = (
        y.parse().map_err(|_| wrong())?,
        m.parse().map_err(|_| wrong())?,
        d.parse().map_err(|_| wrong())?,
    );
    if !(1971..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Err(wrong().into());
    }
    let days = days_of(y, m, d);
    // The 31st of a shorter month would come back as another day.
    if date_of(days) != (y, m, d) {
        return Err(wrong().into());
    }
    Ok(u32::try_from(days)?)
}

/// The proleptic Gregorian calendar, with years that begin in March.
fn days_of(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + day - 719_468
}

fn date_of(days: i64) -> (i64, i64, i64) {
    // Year by year from an estimate that is never too early.
    let mut y = 1970 + days / 365 + 1;
    while days_of(y, 1, 1) > days {
        y -= 1;
    }
    let mut m = 12;
    while days_of(y, m, 1) > days {
        m -= 1;
    }
    (y, m, days - days_of(y, m, 1) + 1)
}

fn date_text(days: u32) -> String {
    let (y, m, d) = date_of(days.into());
    format!("{y:04}-{m:02}-{d:02}")
}

// ---- tracks ----

/// The game's files a drive needs.
pub struct Game<'a> {
    pub vfs: Vfs<'a>,
    pub tracks: TrackLibrary,
    pub cars: CarLibrary,
}

/// An own track as it comes from a save, a packed file or a ghost.
pub struct OwnTrack {
    pub from: CustomSource,
    pub track: PackedTrack,
}

/// A track to drive on.
pub enum Which {
    BuiltIn(TrackSource),
    Own(Box<OwnTrack>),
}

/// A track that was found for a ghost, and what to call it. Never by the name its author gave it.
struct Found {
    which: Which,
    name: String,
}

impl Game<'_> {
    fn load(&self, which: &Which, balloon: u8) -> Result<(Track, World)> {
        let options = PlaceOptions {
            balloon_variant: balloon,
        };
        let (track, name) = match which {
            Which::BuiltIn(source) => (
                self.tracks
                    .load(&self.vfs, source, options)
                    .map_err(|e| format!("{}: {e}", source.name()))?,
                source.name(),
            ),
            Which::Own(own) => {
                let name = own.from.name();
                // The time of day changes nothing for a car.
                let day = Some(TimeOfDay::Day);
                let track =
                    CustomTrack::load(&self.tracks, &self.vfs, own.from, &own.track, day, options)?;
                (track.track, name)
            }
        };
        let world = World::load(&self.vfs, &self.tracks, &self.cars, &track)
            .map_err(|e| format!("{name}: {e}"))?;
        Ok((track, world))
    }

    /// The built-in track with this fingerprint. `hint` is tried first.
    fn built_in(&self, fingerprint: &[u8; 20], hint: Option<&str>) -> Option<TrackSource> {
        let hint = hint.and_then(TrackSource::parse);
        hint.into_iter()
            .filter(|s| s.has_track_table())
            .chain(TrackSource::with_track_table())
            .find(|s| {
                self.tracks
                    .load(&self.vfs, s, PlaceOptions::default())
                    .is_ok_and(|t| track_layout(&t) == *fingerprint)
            })
    }

    /// The track of a ghost: one of the game's, one of `own`, or the one in the file.
    fn find(&self, t: &TrackRef, is_platform: bool, own: Vec<OwnTrack>) -> Option<Found> {
        if let Some(source) = self.built_in(&t.fingerprint, t.name.as_deref()) {
            return Some(Found {
                name: source.name(),
                which: Which::BuiltIn(source),
            });
        }
        let in_file = t
            .layout
            .as_ref()
            .and_then(|l| l.to_track(is_platform).ok())
            .map(|track| OwnTrack {
                from: CustomSource::PackedFile,
                track,
            });
        let has_it = |o: &OwnTrack| {
            let day = Some(TimeOfDay::Day);
            let options = PlaceOptions::default();
            // Race or platform is not in the fingerprint, but it is what was driven.
            o.track.header.is_platform == is_platform
                && CustomTrack::load(&self.tracks, &self.vfs, o.from, &o.track, day, options)
                    .is_ok_and(|c| track_layout(&c.track) == t.fingerprint)
        };
        let own = own.into_iter().map(|o| (o.from.name(), o));
        own.chain(in_file.map(|o| ("own track, in the file".to_owned(), o)))
            .find(|(_, o)| has_it(o))
            .map(|(name, o)| Found {
                name,
                which: Which::Own(Box::new(o)),
            })
    }
}

// ---- text and JSON ----

fn time(raw: u32) -> String {
    HudTime::from_raw(i32::try_from(raw).unwrap_or(i32::MAX)).to_string()
}

/// A JSON string. Names can hold anything but control characters.
fn quoted(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                o.push('\\');
                o.push(c);
            }
            c if c.is_control() => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn or_null(v: Option<impl ToString>) -> String {
    v.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

fn object(fields: &[(&str, String)]) -> String {
    let lines: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("\"{k}\": {v}"))
        .collect();
    format!("{{{}}}\n", lines.join(",\n "))
}

/// Where an update of a run is, for people: before the "go", or a race time.
fn moment(update: usize) -> String {
    let tick = |n: usize| time((n * TICK as usize) as u32);
    match update.checked_sub(COUNTDOWN) {
        None => format!(
            "update {update}, {} before the start",
            tick(COUNTDOWN - update)
        ),
        Some(n) => format!("update {update}, race time {}", tick(n)),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Race => "race",
        Kind::Platform => "platform",
        Kind::Puzzle => "puzzle",
        Kind::TestDrive => "test drive",
    }
}

/// What both commands say about the game's part.
fn ghost_text(o: &mut String, g: &Ghost) {
    let h = g.header();
    let _ = match h.finish_time {
        0 => writeln!(o, "Finish:     none, the drive was given up"),
        t => writeln!(o, "Finish:     {} ({t} raw)", time(t)),
    };
    let passed = g.checkpoint_times().iter().filter(|t| **t != 0).count();
    let splits: Vec<String> = g
        .splits()
        .iter()
        .map(|s| time(s.time_raw))
        .take(passed)
        .collect();
    if !splits.is_empty() {
        let _ = writeln!(o, "Splits:     {}", splits.join("  "));
    }
    let _ = writeln!(
        o,
        "Records:    {} from the start on ({:.1} s), {:.0} m driven",
        g.records().len(),
        g.records().len() as f64 / tmds_core::ghosts::RECORDS_PER_SECOND,
        g.length_u()
    );
}

fn ghost_json(g: &Ghost, file: usize) -> Vec<(&'static str, String)> {
    let h = g.header();
    let times: Vec<String> = g.checkpoint_times().iter().map(u32::to_string).collect();
    vec![
        ("file_bytes", file.to_string()),
        ("finished", (h.finish_time != 0).to_string()),
        ("finish_time_raw", h.finish_time.to_string()),
        (
            "finish_time_s",
            format!("{:.4}", f64::from(h.finish_time) / 4096.0),
        ),
        ("laps", h.lap_count.to_string()),
        ("checkpoints_per_lap", h.checkpoint_count.to_string()),
        ("checkpoint_times_raw", format!("[{}]", times.join(", "))),
        ("records", g.records().len().to_string()),
        ("path_length_u", format!("{:.3}", g.length_u())),
    ]
}

// ---- drive ----

pub struct DriveOptions {
    pub balloon: u8,
    pub about: About,
    /// The update of the countdown the list begins at.
    pub from: Option<usize>,
}

pub struct Driven {
    pub file: Vec<u8>,
    pub text: String,
    pub json: String,
}

/// Drives a list of buttons and makes the ghost of it.
pub fn drive(game: &Game<'_>, which: &Which, list: &str, options: DriveOptions) -> Result<Driven> {
    let mut notes: Vec<String> = Vec::new();
    let given = parse_buttons(list)?;
    let remarks = Remarks::of(list);
    let name = match which {
        Which::BuiltIn(s) => s.name(),
        Which::Own(o) => o.from.name(),
    };
    let from = options.from.or(remarks.begins_at).unwrap_or(0);
    if from > COUNTDOWN {
        return Err(format!(
            "a list can begin at update 0 to {COUNTDOWN}, the \"go\", not at {from}"
        )
        .into());
    }
    if options.from.is_none() && remarks.begins_at.is_some() {
        notes.push(format!("the list says that it begins at update {from}, inside the countdown; nothing is pressed before"));
    }
    if let Some(race) = &remarks.race {
        if *race != name {
            notes.push(format!("the list says that it is made for {race}"));
        }
        if options.from.is_none() && remarks.begins_at.is_none() {
            notes.push(
                "the list names its race as those of the emulator tool do. They begin inside the countdown, at update 17 or 19: if the \
                 drive is not the expected one, try --from 19 or --from 17"
                    .into(),
            );
        }
    }
    // Nothing is pressed before the list begins. So with the "go" as its beginning the car starts one update later than one whose
    // driver held the accelerator before.
    let mut buttons = vec![Buttons::NONE; from];
    buttons.extend(given);
    let (track, world) = game.load(which, options.balloon)?;
    let mut about = options.about;
    if about.with_track {
        let own = matches!(which, Which::Own(_));
        if !own {
            return Err(
                "--include-track is for your own tracks; everybody with the game has this one"
                    .into(),
            );
        }
        // Of the game with other blocks on it is still the game's.
        let plain = TrackLayout::of(&track).plain().fingerprint();
        if let Some(s) = game.built_in(&plain, None) {
            about.with_track = false;
            notes.push(format!(
                "this layout is the game's own {}, so it was not put into the file",
                s.name()
            ));
        }
    }
    let with_track = about.with_track;
    let mut d = Drive::new(world, RunStart::default());
    d.extend(&buttons)?;
    d.advance(usize::MAX);
    // The race goes on after the finish; without buttons for it the car rolls out.
    let mut rolled = 0;
    while d.state().race.finish_noted && d.live(Buttons::NONE, &mut ()).is_ok() {
        rolled += 1;
    }
    if rolled > 0 {
        notes.push(format!("the list ends after the finish; {rolled} updates of rolling out were added, as in the game"));
    }
    let p = d.progress();
    match p.stop {
        Some(Stop::RaceOver) if p.left > 0 => notes.push(format!(
            "the race is over after update {}; the last {} updates of the list are not used",
            p.driven, p.left
        )),
        Some(stop @ Stop::SixthNearPiece { .. }) => {
            notes.push(format!("it ends at update {}: {stop}", p.driven))
        }
        _ => {}
    }
    if d.attempts().len() > 1 {
        notes.push(format!(
            "the car went back to the start {} time(s); the ghost holds what came after the last one",
            d.attempts().len() - 1
        ));
    }
    if d.record_count() == 0 {
        let first = d.attempt().first;
        let why = if d.attempts().len() > 1 {
            format!(
                "Update {first} put the car back to the start (y does, and x before the first checkpoint), and the countdown that follows \
                 takes {COUNTDOWN} updates. The list has only {} more",
                p.driven - first
            )
        } else {
            format!(
                "The countdown takes the first {COUNTDOWN} updates of the list; with --from-go it is added for you"
            )
        };
        return Err(format!("the drive ends before the start. {why}").into());
    }
    let kind = Kind::of(
        d.world().rules,
        d.world().track.id.as_ref().is_some_and(|i| i.is_platform),
    );
    let file = ghost::write_ghost(&d, &about)?;
    let g = Ghost::decode(&file)?;
    let respawns = d.state().race.respawn_count;
    let top = (0..g.records().len())
        .filter_map(|i| g.speed_kmh(i))
        .max()
        .unwrap_or(0);

    let mut text = format!("{name}, {} car\n", d.world().car.car.name());
    ghost_text(&mut text, &g);
    let _ = writeln!(text, "Top speed:  {top} km/h on the game's speedometer");
    if respawns > 0 {
        let _ = writeln!(text, "Respawns:   {respawns}");
    }
    if with_track {
        let _ = writeln!(
            text,
            "Track:      its layout is in the file, for everybody who gets it"
        );
    }
    for n in &notes {
        let _ = writeln!(text, "Note:       {n}");
    }
    let mut fields = vec![("track", quoted(&name)), ("kind", quoted(kind_name(kind)))];
    fields.extend(ghost_json(&g, file.len()));
    let quoted_notes: Vec<String> = notes.iter().map(|n| quoted(n)).collect();
    fields.extend([
        ("updates", d.run().len().to_string()),
        ("updates_not_used", p.left.to_string()),
        ("respawns", respawns.to_string()),
        ("restarts", (d.attempts().len() - 1).to_string()),
        ("top_speed_kmh", top.to_string()),
        ("includes_track", with_track.to_string()),
        ("notes", format!("[{}]", quoted_notes.join(", "))),
    ]);
    Ok(Driven {
        file,
        text,
        json: object(&fields),
    })
}

// ---- check ----

/// What a check comes to, and the command's exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The buttons give exactly this ghost.
    Same,
    /// They give another one.
    Differs,
    /// The file is not as it was written.
    Damaged,
    /// There is nothing to check, or no way to.
    NotChecked,
}

impl Outcome {
    pub fn exit_code(self) -> u8 {
        match self {
            Outcome::Same => 0,
            Outcome::Differs | Outcome::Damaged => 1,
            Outcome::NotChecked => 3,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Outcome::Same => "same",
            Outcome::Differs => "differs",
            Outcome::Damaged => "damaged",
            Outcome::NotChecked => "not_checked",
        }
    }
}

pub struct Checked {
    pub text: String,
    pub json: String,
    pub outcome: Outcome,
}

/// The answer in both languages: a word that never changes and a sentence.
struct Answer {
    outcome: Outcome,
    reason: Option<&'static str>,
    sentence: String,
    /// First and last update in which the difference arose.
    place: Option<(usize, usize)>,
}

impl Answer {
    fn new(outcome: Outcome, reason: &'static str, sentence: impl Into<String>) -> Self {
        Self {
            outcome,
            reason: Some(reason),
            sentence: sentence.into(),
            place: None,
        }
    }
}

/// What a ghost file holds, and whether its buttons still give its drive. `own`: own tracks to look for the ghost's among.
pub fn check(game: &Game<'_>, file: &[u8], names: bool, own: Vec<OwnTrack>) -> Checked {
    let mut text = String::new();
    let mut fields = Vec::new();
    let answer = look(game, file, names, own, &mut text, &mut fields);
    let _ = writeln!(text, "Check:      {}", answer.sentence);
    fields.extend([
        ("check", quoted(answer.outcome.name())),
        ("reason", or_null(answer.reason.map(quoted))),
        (
            "message",
            quoted(&answer.sentence.replace("\n            ", " ")),
        ),
    ]);
    if let Some((from, to)) = answer.place {
        fields.extend([
            ("differs_from_update", from.to_string()),
            ("differs_to_update", to.to_string()),
        ]);
    }
    Checked {
        text,
        json: object(&fields),
        outcome: answer.outcome,
    }
}

fn look(
    game: &Game<'_>,
    file: &[u8],
    names: bool,
    own: Vec<OwnTrack>,
    text: &mut String,
    fields: &mut Vec<(&'static str, String)>,
) -> Answer {
    use Outcome::{Damaged, NotChecked};
    const TRANSFER: &str = "damaged by a text transfer: something changed its line ends or took it for text. Send it again as a binary file, for \
                            example in a zip";
    let g = match Ghost::decode(file) {
        Ok(g) => g,
        Err(_) if ghost::is_text_transfer(file) => {
            fields.push(("file_bytes", file.len().to_string()));
            return Answer::new(Damaged, "text_transfer", TRANSFER);
        }
        Err(e) => {
            fields.push(("file_bytes", file.len().to_string()));
            return Answer::new(
                Damaged,
                "not_a_ghost",
                format!("this is not a ghost file, or a damaged one: {e}"),
            );
        }
    };
    fields.extend(ghost_json(&g, file.len()));
    ghost_text(text, &g);
    let extra = ghost::read_extra(file, &g);
    fields.push((
        "buttons",
        quoted(match &extra {
            Extra::None => "none",
            Extra::Damaged(_) => "damaged",
            Extra::Newer { .. } => "newer",
            Extra::Good(_) => "good",
        }),
    ));
    match &extra {
        Extra::None if g.end().is_damaged() => Answer::new(
            Damaged,
            "recording",
            "the recording itself is damaged, and there are no buttons",
        ),
        Extra::None => Answer::new(
            NotChecked,
            "no_buttons",
            "not possible: there are no buttons in it. It is a medal ghost, or one that another program made. It can be watched, not checked",
        ),
        Extra::Damaged(why) if *why == ghost::TEXT_TRANSFER => {
            Answer::new(Damaged, "text_transfer", TRANSFER)
        }
        Extra::Damaged(why) => Answer::new(
            Damaged,
            "block",
            format!(
                "damaged ({why}). So nobody can tell which track it was driven on, or drive its buttons again. Try to get the file again"
            ),
        ),
        Extra::Newer { version, part } => {
            let what = match part {
                Some(n) => format!("part {n}"),
                None => format!("version {version}"),
            };
            Answer::new(
                NotChecked,
                "newer",
                format!(
                    "not possible: a newer toolkit wrote it ({what}). It can be watched, not checked"
                ),
            )
        }
        Extra::Good(b) => check_block(game, file, &g, b, names, own, text, fields),
    }
}

#[allow(clippy::too_many_arguments)]
fn check_block(
    game: &Game<'_>,
    file: &[u8],
    g: &Ghost,
    b: &Block,
    names: bool,
    own: Vec<OwnTrack>,
    text: &mut String,
    fields: &mut Vec<(&'static str, String)>,
) -> Answer {
    use Outcome::{Differs, NotChecked, Same};
    let a = &b.about;
    let found = game.find(&b.track, b.kind == Kind::Platform, own);
    let presses = 1 + b.buttons.windows(2).filter(|w| w[0] != w[1]).count();
    let kind = match b.kind {
        Kind::TestDrive => "test drive in the track editor, where the game itself records nothing",
        k => kind_name(k),
    };
    let _ = match &found {
        Some(f) => writeln!(text, "Track:      {}, {kind}", f.name),
        None => writeln!(
            text,
            "Track:      not known here (fingerprint {}), {kind}",
            hex(&b.track.fingerprint[..6])
        ),
    };
    let mut car = vec![format!("{} car", b.car.name())];
    car.extend(a.skin.map(|s| format!("skin {s}")));
    car.extend(
        a.date_utc
            .map(|d| format!("driven on {} (UTC)", date_text(d))),
    );
    let _ = writeln!(text, "Car:        {}", car.join(", "));
    let _ = match (&a.driver, names) {
        (Some(d), true) => writeln!(text, "Driver:     {d}"),
        (Some(_), false) => writeln!(
            text,
            "Driver:     there is a name in the file; --names shows it"
        ),
        (None, _) if b.name_refused => {
            writeln!(
                text,
                "Driver:     the name in the file has characters that are not allowed, so it is left out"
            )
        }
        (None, _) => Ok(()),
    };
    let _ = writeln!(
        text,
        "Buttons:    {} updates, countdown included, in {presses} presses; {} respawn(s)",
        b.buttons.len(),
        b.respawns
    );
    fields.extend([
        ("track", or_null(found.as_ref().map(|f| quoted(&f.name)))),
        ("fingerprint", quoted(&hex(&b.track.fingerprint))),
        ("includes_track", b.track.layout.is_some().to_string()),
        ("kind", quoted(kind_name(b.kind))),
        ("car", quoted(b.car.name())),
        ("balloon_variant", b.balloon.to_string()),
        ("skin", or_null(a.skin)),
        ("has_driver_name", a.driver.is_some().to_string()),
    ]);
    if names {
        fields.push(("driver_name", or_null(a.driver.as_deref().map(quoted))));
    }
    fields.extend([
        (
            "date_utc",
            or_null(a.date_utc.map(|d| quoted(&date_text(d)))),
        ),
        ("updates", b.buttons.len().to_string()),
        ("presses", presses.to_string()),
        ("respawns", b.respawns.to_string()),
        ("sim_version", b.sim_version.to_string()),
        ("unknown_parts", b.other_parts.len().to_string()),
    ]);
    let Some(found) = found else {
        return Answer::new(
            NotChecked,
            "no_track",
            "not possible without the track. If it is one of yours, name the save with --save or its packed file with --packed",
        );
    };
    let world = match game.load(&found.which, b.balloon) {
        Ok((_, world)) => world.with_rules(b.kind.rules()),
        Err(e) => {
            return Answer::new(
                NotChecked,
                "no_track",
                format!("not possible: the track cannot be driven: {e}"),
            );
        }
    };
    if let Err(misfit) = b.fits(&world) {
        let (reason, what) = match misfit {
            Misfit::Track => ("other_track", "the track is another one"),
            Misfit::Kind => (
                "other_kind",
                "this kind of drive is not possible on this track",
            ),
            Misfit::Balloon => ("other_balloon", "the track has no such balloons"),
            Misfit::Car => ("other_car", "the car is not the one of this track"),
            Misfit::CarNumbers => (
                "other_car_numbers",
                "the car had other numbers than the one of this game",
            ),
            Misfit::Meshes => (
                "other_meshes",
                "the track's blocks had other shapes than those of this game",
            ),
        };
        return Answer::new(NotChecked, reason, format!("not possible: {what}"));
    }
    let mut d = match b.drive(world) {
        Ok(d) => d,
        Err(e) => return Answer::new(NotChecked, "start", format!("not possible: {e}")),
    };
    d.advance(usize::MAX);
    match b.compare(&d, g, file) {
        Verdict::Same => Answer {
            outcome: Same,
            reason: None,
            sentence: "the same. Driven again, these buttons give exactly this ghost".into(),
            place: None,
        },
        Verdict::Differs(x) => {
            let (reason, what) = match x.what {
                What::State => ("state", "the state of car or race".to_owned()),
                What::Record(r) => (
                    "record",
                    format!("record {r}: the car is elsewhere, or turned"),
                ),
                What::Times => ("times", "the finish or a checkpoint time".to_owned()),
                What::Header => ("header", "the numbers of laps and checkpoints".to_owned()),
                What::Respawns => ("respawns", "the number of respawns".to_owned()),
                What::Stopped(stop) => ("stopped", format!("the drive cannot go on: {stop}")),
                What::BackToStart => (
                    "back_to_start",
                    "the car goes back to the start in the middle".to_owned(),
                ),
            };
            let place = if x.from == x.to {
                format!("at {}", moment(x.to))
            } else {
                format!("between {} and {}", moment(x.from), moment(x.to))
            };
            let mut sentence = format!("IT DIFFERS {place}\n            Proof: {what}");
            if b.sim_version != SIM_VERSION {
                let _ = write!(
                    sentence,
                    "\n            The file is from version {} of the physics, this is {SIM_VERSION}: probably that is why",
                    b.sim_version
                );
            }
            Answer {
                outcome: Differs,
                reason: Some(reason),
                sentence,
                place: Some((x.from, x.to)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_read() {
        let b = parse_buttons("# StadiumA1\na:2  A+Left:1 # a turn\n-:1\nx:1 r+down:1").unwrap();
        let (a, left) = (Buttons::ACCELERATE, Buttons::LEFT);
        assert_eq!(
            b,
            [
                a,
                a,
                a | left,
                Buttons::NONE,
                Buttons::RESPAWN,
                Buttons::HORN | Buttons::DOWN
            ]
        );
        for (text, why) in [
            ("a", "a+left:40"),
            ("a:x", "not a number"),
            ("\nb:3 q:1", "line 2"),
            ("left+right:3", "never sees both"),
            ("", "empty"),
            ("a:99999999", "at most"),
        ] {
            let e = parse_buttons(text).unwrap_err().to_string();
            assert!(e.contains(why), "{text:?}: {e}");
        }
    }

    #[test]
    fn remarks_are_read() {
        let r = Remarks::of("# RallyB2\n# begins at update 19\na:3 # RallyC1\n");
        assert_eq!(
            (r.race.as_deref(), r.begins_at),
            (Some("ral/easy/1"), Some(19))
        );
        assert_eq!(
            Remarks::of("a:3 # a turn\n# StadiumG1 StadiumA6 begins at update"),
            Remarks::default()
        );
        assert_eq!(race_of("StadiumA1").as_deref(), Some("sta/practice/0"));
        assert_eq!(race_of("DesertF5").as_deref(), Some("des/bonus/4"));
    }

    #[test]
    fn dates_are_read() {
        assert_eq!(parse_date("1971-01-01").unwrap(), 365);
        assert_eq!(parse_date("2026-12-23").unwrap(), 20_810);
        for s in ["2000-02-29", "2026-12-23", "2100-02-28", "1999-12-31"] {
            assert_eq!(date_text(parse_date(s).unwrap()), s);
        }
        for s in [
            "2026-02-29",
            "2026-13-01",
            "23.12.2026",
            "1970-01-01",
            "2026-12",
        ] {
            assert!(parse_date(s).is_err(), "{s}");
        }
    }

    #[test]
    fn moments_and_strings() {
        assert_eq!(moment(181), "update 181, race time 0:00.00");
        assert!(moment(0).contains("before the start"));
        assert_eq!(quoted("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }
}
