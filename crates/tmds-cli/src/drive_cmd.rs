//! `tmds ghosts drive|check`: ghosts made of buttons (`docs/formats/studio-ghost.md`).

use std::fmt::Write as _;

use tmds_core::cars::CarLibrary;
use tmds_core::ghosts::{Ghost, TICK, track_layout};
use tmds_core::tracks::{HudTime, PlaceOptions, Track, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_sim::ghost::{self, About, Block, Extra, Kind, TrackId, Verdict, What};
use tmds_sim::{Buttons, Drive, MAX_UPDATES, RunStart, SIM_VERSION, Stop, World};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The updates of the countdown. The next one has the first record.
const COUNTDOWN: usize = 181;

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

impl Game<'_> {
    fn load(&self, source: &TrackSource, balloon: u8) -> Result<(Track, World)> {
        let options = PlaceOptions {
            balloon_variant: balloon,
        };
        let track = self
            .tracks
            .load(&self.vfs, source, options)
            .map_err(|e| format!("{}: {e}", source.name()))?;
        let world = World::load(&self.vfs, &self.tracks, &self.cars, &track)
            .map_err(|e| format!("{}: {e}", source.name()))?;
        Ok((track, world))
    }

    /// The built-in track with this layout. The name in the file is tried first; it is only a hint.
    fn find(&self, id: &TrackId) -> Option<TrackSource> {
        let hint = id.name.as_deref().and_then(TrackSource::parse);
        let all = TrackSource::with_track_table();
        hint.into_iter()
            .filter(|s| s.has_track_table())
            .chain(all)
            .find(|s| {
                self.tracks
                    .load(&self.vfs, s, PlaceOptions::default())
                    .is_ok_and(|t| track_layout(&t) == id.layout)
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
    pub skin: Option<u8>,
    pub driver: Option<String>,
    pub date: Option<u32>,
    /// The list begins at the "go" instead of the countdown.
    pub from_go: bool,
}

pub struct Driven {
    pub file: Vec<u8>,
    pub text: String,
    pub json: String,
}

/// Drives a list of buttons and makes the ghost of it.
pub fn drive(game: &Game<'_>, name: &str, list: &str, options: DriveOptions) -> Result<Driven> {
    let source = crate::tracks_cmd::table_source(name)?;
    let mut buttons = parse_buttons(list)?;
    if options.from_go {
        // Held in the last update of the countdown already, so the car starts with the "go".
        let first = buttons[0];
        let mut all = vec![Buttons::NONE; COUNTDOWN - 1];
        all.push(first.without(Buttons::RESPAWN | Buttons::RESTART));
        all.append(&mut buttons);
        buttons = all;
    }
    let (track, world) = game.load(&source, options.balloon)?;
    let mut d = Drive::new(world, RunStart::default());
    d.extend(&buttons)?;
    d.advance(usize::MAX);
    let mut notes: Vec<String> = Vec::new();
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
    let about = About {
        skin: options.skin,
        driver: options.driver,
        date: options.date,
        ..About::of(&track, options.balloon)
    };
    let file = ghost::write_ghost(&d, &about)?;
    let g = Ghost::decode(&file)?;
    let respawns = d.state().race.respawn_count;
    let top = (0..g.records().len())
        .filter_map(|i| g.speed_kmh(i))
        .max()
        .unwrap_or(0);

    let mut text = format!("{}, {} car\n", source.name(), d.world().car.car.name());
    ghost_text(&mut text, &g);
    let _ = writeln!(text, "Top speed:  {top} km/h on the game's speedometer");
    if respawns > 0 {
        let _ = writeln!(text, "Respawns:   {respawns}");
    }
    for n in &notes {
        let _ = writeln!(text, "Note:       {n}");
    }
    let mut fields = vec![
        ("track", quoted(&source.name())),
        ("kind", quoted(kind_name(about.kind))),
    ];
    fields.extend(ghost_json(&g, file.len()));
    let quoted_notes: Vec<String> = notes.iter().map(|n| quoted(n)).collect();
    fields.extend([
        ("updates", d.run().len().to_string()),
        ("updates_not_used", p.left.to_string()),
        ("respawns", respawns.to_string()),
        ("restarts", (d.attempts().len() - 1).to_string()),
        ("top_speed_kmh", top.to_string()),
        ("notes", format!("[{}]", quoted_notes.join(", "))),
    ]);
    Ok(Driven {
        file,
        text,
        json: object(&fields),
    })
}

// ---- check ----

pub struct Checked {
    pub text: String,
    pub json: String,
    /// False when the file is damaged, or its buttons give another drive.
    pub fine: bool,
}

/// What a ghost file holds, and whether its buttons still give its drive.
pub fn check(game: &Game<'_>, file: &[u8], names: bool) -> Result<Checked> {
    let g = Ghost::decode(file)?;
    let mut text = String::new();
    let mut fields = ghost_json(&g, file.len());
    ghost_text(&mut text, &g);
    let extra = ghost::read_extra(file, &g);
    let (state, fine, sentence) = match &extra {
        Extra::None if g.end().is_damaged() => (
            "none",
            false,
            "the recording itself is damaged, and there are no buttons".to_owned(),
        ),
        Extra::None => (
            "none",
            true,
            "none in it: a medal ghost, or one that another program made. It can be watched, not checked".to_owned(),
        ),
        Extra::Damaged(why) => (
            "damaged",
            false,
            format!("damaged ({why}). The ghost can still be watched, without its buttons"),
        ),
        Extra::Newer(v) => (
            "newer",
            true,
            format!("written by a newer toolkit (version {v}). The ghost can be watched, not checked"),
        ),
        Extra::Good(b) => ("good", true, format!("{} updates", b.buttons.len())),
    };
    fields.push(("buttons", quoted(state)));
    let mut fine = fine;
    if let Extra::Good(b) = &extra {
        fine = check_block(game, file, &g, b, names, &mut text, &mut fields)?;
    } else {
        let _ = writeln!(text, "Buttons:    {sentence}");
    }
    Ok(Checked {
        text,
        json: object(&fields),
        fine,
    })
}

fn check_block(
    game: &Game<'_>,
    file: &[u8],
    g: &Ghost,
    b: &Block,
    names: bool,
    text: &mut String,
    fields: &mut Vec<(&'static str, String)>,
) -> Result<bool> {
    let a = &b.about;
    let source = game.find(&a.track);
    let track = source.map(|s| s.name());
    let presses = 1 + b.buttons.windows(2).filter(|w| w[0] != w[1]).count();
    let _ = match (&track, &a.track.name) {
        (Some(t), _) => writeln!(text, "Track:      {t}, {}", kind_name(a.kind)),
        (None, _) => writeln!(
            text,
            "Track:      not one of the game's (fingerprint {}), {}",
            hex(&a.track.layout[..6]),
            kind_name(a.kind)
        ),
    };
    let mut who = vec![format!("{} car", b.car.name())];
    who.extend(a.skin.map(|s| format!("skin {s}")));
    who.extend(a.driver.clone().map(|d| format!("driven by {d}")));
    who.extend(a.date.map(|d| format!("on {}", date_text(d))));
    let _ = writeln!(text, "Car:        {}", who.join(", "));
    let _ = writeln!(
        text,
        "Buttons:    {} updates, countdown included, in {presses} presses; {} respawn(s)",
        b.buttons.len(),
        b.respawns
    );
    let mut result = |word: &str, more: Vec<(&'static str, String)>| {
        fields.extend([
            ("track", or_null(track.as_deref().map(quoted))),
            ("layout", quoted(&hex(&a.track.layout))),
            ("kind", quoted(kind_name(a.kind))),
            ("car", quoted(b.car.name())),
            ("balloon_variant", a.balloon.to_string()),
            ("skin", or_null(a.skin)),
            ("has_driver_name", a.driver.is_some().to_string()),
        ]);
        if names {
            fields.push(("driver_name", or_null(a.driver.as_deref().map(quoted))));
        }
        fields.extend([
            ("date", or_null(a.date.map(|d| quoted(&date_text(d))))),
            ("updates", b.buttons.len().to_string()),
            ("presses", presses.to_string()),
            ("respawns", b.respawns.to_string()),
            ("sim_version", b.sim_version.to_string()),
            ("check", quoted(word)),
        ]);
        fields.extend(more);
    };
    let Some(source) = source else {
        let _ = writeln!(
            text,
            "Check:      not possible without the track. It can still be watched on it"
        );
        result("no_track", Vec::new());
        return Ok(true);
    };
    let (loaded, world) = game.load(&source, a.balloon)?;
    let world = world.with_rules(a.kind.rules());
    if !b.belongs_to(&world, &TrackId::of(&loaded)) {
        let _ = writeln!(
            text,
            "Check:      WRONG. The car in the file is not the one of this track"
        );
        result("differs", vec![("proof", quoted("the car"))]);
        return Ok(false);
    }
    let mut d = b.drive(world)?;
    d.advance(usize::MAX);
    match b.compare(&d, g, file) {
        Verdict::Same => {
            let _ = writeln!(
                text,
                "Check:      the same. Driven again, these buttons give exactly this ghost"
            );
            result("same", Vec::new());
            Ok(true)
        }
        Verdict::Differs(x) => {
            let what = match x.what {
                What::State => "the state of car or race".to_owned(),
                What::Record(r) => format!("record {r}: the car is elsewhere, or turned"),
                What::Times => "the finish or a checkpoint time".to_owned(),
                What::Respawns => "the number of respawns".to_owned(),
                What::Stopped(stop) => format!("the drive cannot go on: {stop}"),
                What::BackToStart => "the car goes back to the start in the middle".to_owned(),
            };
            let place = if x.from == x.to {
                format!("at {}", moment(x.to))
            } else {
                format!("between {} and {}", moment(x.from), moment(x.to))
            };
            let _ = writeln!(
                text,
                "Check:      IT DIFFERS {place}\n            Proof: {what}"
            );
            if b.sim_version != SIM_VERSION {
                let _ = writeln!(
                    text,
                    "            The file is from version {} of the physics, this is {SIM_VERSION}: probably that is why",
                    b.sim_version
                );
            }
            result(
                "differs",
                vec![
                    ("differs_from_update", x.from.to_string()),
                    ("differs_to_update", x.to.to_string()),
                    ("proof", quoted(&what)),
                ],
            );
            Ok(false)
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
