//! `tmds ghosts list|show`: the medal ghosts (`docs/formats/ghosts.md`).

use std::fmt::Write as _;

use tmds_core::ghosts::{
    Ghost, GhostError, Medal, MedalGhost, RECORDS_PER_SECOND, SplitPoint, StreamEnd, TICK,
    TrackRun, compare_splits, ghost_skins, load_medals, run_track,
};
use tmds_core::tracks::{HudTime, PlaceOptions, Track, TrackKind, TrackLibrary, TrackSource, fx};
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The race a name means; tracks without ghosts are an error that says so.
pub fn race(name: &str) -> Result<TrackSource> {
    let source = crate::tracks_cmd::source(name)?;
    if source.kind == TrackKind::Race {
        Ok(source)
    } else {
        Err(GhostError::NoGhosts(source.name()).into())
    }
}

pub fn medal(name: &str) -> Result<Medal> {
    Medal::parse(name)
        .ok_or_else(|| format!("unknown medal {name:?}: bronze, silver or gold").into())
}

/// A ghost with everything the commands print about it.
pub struct Loaded {
    pub id: MedalGhost,
    pub ghost: Ghost,
    pub run: TrackRun,
    skin: u8,
}

/// The three ghosts of a race.
pub fn load(lib: &TrackLibrary, vfs: &Vfs<'_>, source: &TrackSource) -> Result<[Loaded; 3]> {
    let track: Track = lib
        .load(vfs, source, PlaceOptions::default())
        .map_err(|e| format!("{}: {e}", source.name()))?;
    let skins = ghost_skins(source, None).ok_or("the track has no ghosts")?;
    let [bronze, silver, gold] = load_medals(vfs, source)?;
    let one = |medal: Medal, ghost: Ghost| -> Result<Loaded> {
        Ok(Loaded {
            id: MedalGhost {
                source: *source,
                medal,
            },
            run: run_track(&ghost, &track)?,
            ghost: ghost.with_track(&track)?,
            skin: skins[medal.index()],
        })
    };
    Ok([
        one(Medal::Bronze, bronze)?,
        one(Medal::Silver, silver)?,
        one(Medal::Gold, gold)?,
    ])
}

pub fn load_all(lib: &TrackLibrary, vfs: &Vfs<'_>) -> Result<Vec<Loaded>> {
    let mut out = Vec::with_capacity(270);
    for s in TrackSource::all() {
        if s.kind == TrackKind::Race {
            out.extend(load(lib, vfs, &s)?);
        }
    }
    Ok(out)
}

// ---- Shared. ----

fn time(raw: u32) -> String {
    HudTime::from_raw(i32::try_from(raw).unwrap_or(i32::MAX)).to_string()
}

/// Seconds as a decimal.
fn seconds(raw: i64) -> f64 {
    raw as f64 / 4096.0
}

/// Clocks that run ahead by more than the one record the trigger test can be off.
fn clock_ahead(run: &TrackRun) -> Option<i64> {
    run.clock_ahead_ticks().filter(|t| *t > 1)
}

/// The recording's end in a word. Whether it is complete goes by the car, not the clock: two ghosts whose clock runs ahead
/// end before their finish time and still cross the line.
fn end_name(l: &Loaded) -> &'static str {
    match l.ghost.end() {
        StreamEnd::Declared if l.run.finish().is_none() => "ends before the finish",
        StreamEnd::Declared => "complete",
        StreamEnd::CheckStopped(_) => "declared size too large",
        StreamEnd::Damaged(_) => "damaged",
    }
}

fn notes(l: &Loaded) -> String {
    let mut n = Vec::new();
    match l.ghost.end() {
        StreamEnd::Declared if l.run.finish().is_none() => n.push(end_name(l).to_owned()),
        StreamEnd::Declared => {}
        StreamEnd::CheckStopped(_) => n.push("declares too many bytes, complete".to_owned()),
        StreamEnd::Damaged(s) => n.push(format!(
            "damaged in the game's data after {:.1} s",
            seconds(s.record as i64 * i64::from(TICK))
        )),
    }
    if let Some(t) = clock_ahead(&l.run) {
        n.push(format!(
            "its car is {:.2} s ahead of its times",
            seconds(t * i64::from(TICK))
        ));
    }
    n.join("; ")
}

/// What to tell someone who takes a path for the whole drive, `None` when it is.
pub fn path_warning(l: &Loaded) -> Option<String> {
    let reason = match l.ghost.end() {
        StreamEnd::Damaged(s) => format!("damaged in the game's data ({})", s.reason.text()),
        _ if l.run.finish().is_none() => end_name(l).to_owned(),
        _ => return None,
    };
    let n = l.ghost.records().len();
    Some(format!(
        "the path of {} is cut short after {n} records, {:.1} s: {reason}",
        l.id.name(),
        seconds(n as i64 * i64::from(TICK))
    ))
}

fn top_speed_kmh(g: &Ghost) -> i32 {
    (0..g.records().len())
        .filter_map(|i| g.speed_kmh(i))
        .max()
        .unwrap_or(0)
}

fn point_text(p: SplitPoint) -> String {
    match p {
        SplitPoint::Checkpoint { lap, checkpoint } => {
            // From 1 like the laps and the app's markers.
            format!("lap {} checkpoint {}", lap + 1, checkpoint + 1)
        }
        SplitPoint::LapEnd { lap } => format!("lap {} end", lap + 1),
        SplitPoint::Finish => "finish".to_owned(),
    }
}

// ---- JSON pieces: each returns a complete value. Every string here is ASCII without quotes. ----

fn quoted(s: &str) -> String {
    format!("{s:?}")
}

fn array(items: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = items.into_iter().collect();
    format!("[{}]", v.join(", "))
}

fn object(fields: &[(&str, String)]) -> String {
    let v: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    format!("{{{}}}", v.join(", "))
}

fn or_null(v: Option<impl ToString>) -> String {
    v.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

/// The fields `list` and `show` share.
fn summary_json(l: &Loaded) -> Vec<(&'static str, String)> {
    let g = &l.ghost;
    let h = g.header();
    let stop = g.end().stop();
    vec![
        ("track", quoted(&l.id.source.name())),
        ("medal", quoted(l.id.medal.name())),
        ("path", quoted(&l.id.path().unwrap_or_default())),
        ("finish_time_raw", h.finish_time.to_string()),
        (
            "finish_time_s",
            format!("{:.4}", seconds(h.finish_time.into())),
        ),
        ("laps", h.lap_count.to_string()),
        ("checkpoints_per_lap", h.checkpoint_count.to_string()),
        ("records", g.records().len().to_string()),
        ("finish_record", or_null(g.finish_record())),
        (
            "path_finish_record",
            or_null(l.run.finish().map(|c| c.record)),
        ),
        ("clock_ahead_ticks", or_null(l.run.clock_ahead_ticks())),
        ("end", quoted(end_name(l))),
        ("reaches_finish", l.run.finish().is_some().to_string()),
        ("end_reason", or_null(stop.map(|s| quoted(s.reason.text())))),
        ("header_bytes", g.stream_offset().to_string()),
        ("declared_bytes", h.declared_size.to_string()),
        ("valid_bytes", g.stream_len().to_string()),
        ("leftover_bytes", g.leftover_bytes().to_string()),
        ("missing_bytes", g.missing_bytes().to_string()),
        ("top_speed_kmh", top_speed_kmh(g).to_string()),
        ("path_length_u", format!("{:.3}", g.length_u())),
        ("suggested_skin", l.skin.to_string()),
    ]
}

// ---- list ----

pub fn list_text(all: &[Loaded]) -> String {
    let mut o = String::new();
    let _ = writeln!(
        o,
        "{:<16} {:<6} {:>8}  {:>4} {:>11} {:>7}  {:>8}  notes",
        "track", "medal", "time", "laps", "checkpoints", "records", "top km/h"
    );
    for l in all {
        let h = l.ghost.header();
        let line = format!(
            "{:<16} {:<6} {:>8}  {:>4} {:>11} {:>7}  {:>8}  {}",
            l.id.source.name(),
            l.id.medal.name(),
            time(h.finish_time),
            h.lap_count,
            h.checkpoint_count,
            l.ghost.records().len(),
            top_speed_kmh(&l.ghost),
            notes(l)
        );
        let _ = writeln!(o, "{}", line.trim_end());
    }
    o
}

pub fn list_json(all: &[Loaded]) -> String {
    let v: Vec<String> = all.iter().map(|l| object(&summary_json(l))).collect();
    format!("[{}]\n", v.join(",\n "))
}

// ---- show ----

pub fn show_text(medals: &[Loaded; 3], medal: Medal) -> Result<String> {
    let l = &medals[medal.index()];
    let (g, h) = (&l.ghost, l.ghost.header());
    let mut o = String::new();
    writeln!(o, "{}", l.id.name())?;
    writeln!(o, "File:       {}", l.id.path().unwrap_or_default())?;
    writeln!(
        o,
        "Time:       {} ({} raw), {} lap(s) with {} checkpoint(s)",
        time(h.finish_time),
        h.finish_time,
        h.lap_count,
        h.checkpoint_count
    )?;
    writeln!(
        o,
        "Records:    {}, one per frame ({RECORDS_PER_SECOND:.2} per second); the finish time is record {}",
        g.records().len(),
        g.finish_record()
            .map_or("none".to_owned(), |r| r.to_string())
    )?;
    write!(o, "Recording:  {}", end_name(l))?;
    if let Some(s) = g.end().stop() {
        write!(
            o,
            ": stops at record {}, byte {} of the stream ({})",
            s.record,
            s.offset,
            s.reason.text()
        )?;
    }
    writeln!(o)?;
    writeln!(
        o,
        "Bytes:      {} header, {} records ({} declared), {} left over, {} missing",
        g.stream_offset(),
        g.stream_len(),
        h.declared_size,
        g.leftover_bytes(),
        g.missing_bytes()
    )?;
    writeln!(
        o,
        "Path:       {:.1} u (1 u = 1 m), top speed {} km/h on the game's speedometer",
        g.length_u(),
        top_speed_kmh(g)
    )?;
    writeln!(
        o,
        "Skin:       folder {} (this tool's fixed choice; the game picks one at random)",
        l.skin
    )?;
    let note = notes(l);
    if !note.is_empty() {
        writeln!(o, "Note:       {note}")?;
    }
    writeln!(o, "Splits (- is ahead of the other medal):")?;
    let others: Vec<&Loaded> = medals.iter().filter(|o| o.id.medal != medal).collect();
    let mut head = format!("  {:<22} {:>8}", "", "time");
    for other in &others {
        write!(head, "  {:>9}", other.id.medal.name())?;
    }
    writeln!(o, "{head}  record  clock ahead (ticks)")?;
    let compared = others
        .iter()
        .map(|o| compare_splits(g, &o.ghost))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for s in g.splits() {
        write!(o, "  {:<22} {:>8}", point_text(s.point), time(s.time_raw))?;
        for c in &compared {
            let d = c.iter().find(|c| c.point == s.point);
            let text = d.map_or("-".to_owned(), |c| c.difference.to_string());
            write!(o, "  {text:>9}")?;
        }
        match l.run.crossings.iter().find(|c| c.point == s.point) {
            Some(c) => writeln!(
                o,
                "  {:>6}  {}",
                c.record,
                c.clock_ahead_ticks().unwrap_or(0)
            )?,
            None => writeln!(o, "  not reached")?,
        }
    }
    let laps = g.lap_times();
    if laps.len() > 1 {
        let laps: Vec<String> = laps.iter().map(|t| time(*t)).collect();
        writeln!(o, "Laps:       {}", laps.join("  "))?;
    }
    Ok(o)
}

/// `tmds ghosts show --json`. The unit is in every key: `_raw` is fx32 raw (an integer, value x 4096; times in seconds,
/// positions in u), `_s`, `_u` and `_kmh` are decimals or whole numbers, `_ticks` steps of the race clock.
pub fn show_json(medals: &[Loaded; 3], medal: Medal) -> Result<String> {
    let l = &medals[medal.index()];
    let g = &l.ghost;
    let compared = medals
        .iter()
        .filter(|o| o.id.medal != medal)
        .map(|o| Ok((o.id.medal, compare_splits(g, &o.ghost)?)))
        .collect::<Result<Vec<_>>>()?;
    let splits = g.splits().into_iter().map(|s| {
        let (kind, lap, checkpoint) = match s.point {
            SplitPoint::Checkpoint { lap, checkpoint } => {
                ("checkpoint", Some(lap), Some(checkpoint))
            }
            SplitPoint::LapEnd { lap } => ("lap end", Some(lap), None),
            SplitPoint::Finish => ("finish", None, None),
        };
        let crossing = l.run.crossings.iter().find(|c| c.point == s.point);
        let minus: Vec<(&str, String)> = compared
            .iter()
            .map(|(m, c)| {
                let d = c.iter().find(|c| c.point == s.point);
                (m.name(), or_null(d.map(|c| c.difference.raw)))
            })
            .collect();
        object(&[
            ("kind", quoted(kind)),
            ("lap_from_0", or_null(lap)),
            ("checkpoint_from_0", or_null(checkpoint)),
            ("time_raw", s.time_raw.to_string()),
            ("time_s", format!("{:.4}", seconds(s.time_raw.into()))),
            ("path_record", or_null(crossing.map(|c| c.record))),
            (
                "clock_ahead_ticks",
                or_null(crossing.and_then(|c| c.clock_ahead_ticks())),
            ),
            ("minus_other_medal_raw", object(&minus)),
        ])
    });
    let mut fields = summary_json(l);
    fields.extend([
        ("tick_raw", TICK.to_string()),
        ("records_per_second", format!("{RECORDS_PER_SECOND:.4}")),
        (
            "lap_times_raw",
            array(g.lap_times().iter().map(u32::to_string)),
        ),
        ("splits", array(splits)),
    ]);
    let lines: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    Ok(format!("{{{}}}\n", lines.join(",\n ")))
}

/// `tmds ghosts show --path`: one line per record.
pub fn path_csv(g: &Ghost) -> String {
    let mut o = String::from(
        "record,race_time_s,x_u,y_u,z_u,speed_kmh,distance_u,left_x,left_y,left_z,up_x,up_y,up_z,forward_x,\
         forward_y,forward_z,steering,lean_rad\n",
    );
    let distances = g.distances_u();
    for (i, (r, distance)) in g.records().iter().zip(distances).enumerate() {
        let m = r.matrix().to_f64();
        let s = r.state();
        let [x, y, z] = m[3];
        let _ = write!(
            o,
            "{i},{:.4},{x:.4},{y:.4},{z:.4},{},{distance:.3}",
            seconds(i as i64 * i64::from(TICK)),
            g.speed_kmh(i).unwrap_or(0)
        );
        for v in m[..3].iter().flatten() {
            let _ = write!(o, ",{v:.4}");
        }
        let _ = writeln!(
            o,
            ",{:.4},{:.4}",
            fx::to_f64(s.steering_raw()),
            fx::to_f64(s.lean_raw())
        );
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tmds_core::ghosts::Crossing;

    // ---- A strict JSON reader, so that the hand-written output is checked by parsing it. ----

    #[derive(Debug, Clone, PartialEq)]
    enum J {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<J>),
        Obj(BTreeMap<String, J>),
    }

    impl J {
        fn get(&self, key: &str) -> &J {
            let J::Obj(o) = self else {
                panic!("{key}: not an object")
            };
            o.get(key).unwrap_or_else(|| panic!("no key {key}"))
        }
        fn arr(&self) -> &[J] {
            let J::Arr(a) = self else {
                panic!("not an array")
            };
            a
        }
        fn num(&self) -> f64 {
            let J::Num(n) = self else {
                panic!("{self:?} is not a number")
            };
            *n
        }
        fn str(&self) -> &str {
            let J::Str(s) = self else {
                panic!("{self:?} is not a string")
            };
            s
        }
    }

    /// Takes one value off the front of `t`. Strings here have no escapes, and one is a failure.
    fn value(t: &mut &str) -> J {
        fn skip(t: &mut &str, lit: &str) -> bool {
            *t = t.trim_start();
            let rest = t.strip_prefix(lit);
            *t = rest.unwrap_or(t);
            rest.is_some()
        }
        fn string(t: &mut &str) -> String {
            let (s, rest) = t.split_once('"').expect("the end of a string");
            assert!(!s.contains('\\') && !s.contains(char::is_control), "{s:?}");
            *t = rest;
            s.to_owned()
        }
        for (lit, v) in [
            ("null", J::Null),
            ("true", J::Bool(true)),
            ("false", J::Bool(false)),
        ] {
            if skip(t, lit) {
                return v;
            }
        }
        if skip(t, "\"") {
            return J::Str(string(t));
        }
        if skip(t, "[") {
            let mut v = Vec::new();
            while !skip(t, "]") {
                assert!(v.is_empty() || skip(t, ","), "no comma");
                v.push(value(t));
            }
            return J::Arr(v);
        }
        if skip(t, "{") {
            let mut v = BTreeMap::new();
            while !skip(t, "}") {
                assert!(v.is_empty() || skip(t, ","), "no comma");
                assert!(skip(t, "\""), "no key");
                let k = string(t);
                assert!(skip(t, ":"), "no colon");
                assert_eq!(v.insert(k.clone(), value(t)), None, "{k} twice");
            }
            return J::Obj(v);
        }
        let end = t
            .find(|c: char| !c.is_ascii_digit() && !"-.".contains(c))
            .unwrap_or(t.len());
        let (n, rest) = t.split_at(end);
        *t = rest;
        let whole = n.trim_start_matches('-').split('.').next().unwrap();
        assert!(
            whole == "0" || !whole.is_empty() && !whole.starts_with('0'),
            "bad number {n:?}"
        );
        J::Num(n.parse().unwrap_or_else(|_| panic!("bad number {n:?}")))
    }

    fn parse(text: &str) -> J {
        let mut t = text;
        let v = value(&mut t);
        assert_eq!(t.trim(), "", "trailing text");
        v
    }

    // ---- Ghosts made up here (no ROM values). ----

    /// One lap, checkpoints 0 and 1 driven 1 then 0; 12 records of 1 u each; `finish` in ticks.
    fn loaded(medal: Medal, finish: u32, damaged: bool) -> Loaded {
        let tick = TICK as u32;
        let mut stream = vec![0x20];
        for c in [0i32, 4096, 0x8000] {
            stream.extend(c.to_le_bytes());
        }
        for _ in 0..11 {
            stream.extend([0x08, 0, 0, 0, 0x10]);
        }
        if damaged {
            stream.extend([0x40, 0]);
        }
        let head = [
            4,
            finish * tick,
            stream.len() as u32,
            1,
            2,
            6 * tick,
            3 * tick,
        ];
        let mut file: Vec<u8> = head.iter().flat_map(|w| w.to_le_bytes()).collect();
        file.extend(stream);
        file.extend([9, 9, 9]);
        let ghost = Ghost::decode(&file).unwrap();
        let crossings = ghost
            .splits()
            .iter()
            .map(|s| Crossing {
                point: s.point,
                record: (s.time_raw / tick) as usize
                    - usize::from(s.point == SplitPoint::Finish) * 3,
                time_raw: Some(s.time_raw),
            })
            .collect();
        Loaded {
            id: MedalGhost {
                source: TrackSource::parse("des/easy/3").unwrap(),
                medal,
            },
            ghost,
            run: TrackRun { crossings },
            skin: 5,
        }
    }

    fn medals() -> [Loaded; 3] {
        [
            loaded(Medal::Bronze, 20, true),
            loaded(Medal::Silver, 9, true),
            loaded(Medal::Gold, 8, false),
        ]
    }

    #[test]
    fn list_says_what_is_odd() {
        let t = list_text(&medals());
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[1].contains("des/easy/3") && lines[1].contains("bronze"));
        assert!(
            lines[1].contains("damaged in the game's data after 0.2 s; its car is 0.05 s ahead"),
            "{t}"
        );
        assert!(lines[2].contains("declares too many bytes, complete"));
        assert!(!lines[3].contains("declares"));
        // 1 u per record.
        assert!(lines[3].contains(" 215 "), "{t}");

        let j = parse(&list_json(&medals()));
        let ends: Vec<&str> = j.arr().iter().map(|g| g.get("end").str()).collect();
        assert_eq!(ends, ["damaged", "declared size too large", "complete"]);
        let g = &j.arr()[2];
        assert_eq!(g.get("end_reason"), &J::Null);
        assert_eq!(g.get("path").str(), "ghosts/des/easy/3/gold.bin");
        assert_eq!(g.get("finish_time_raw").num(), f64::from(8 * TICK));
        assert_eq!(g.get("finish_time_s").num(), 0.1328);
        assert_eq!(g.get("records").num(), 12.0);
        assert_eq!(g.get("path_finish_record").num(), 5.0);
        assert_eq!(g.get("clock_ahead_ticks").num(), 3.0);
        assert_eq!(g.get("leftover_bytes").num(), 3.0);
        assert_eq!(g.get("path_length_u").num(), 11.0);
        assert_eq!(g.get("top_speed_kmh").num(), 215.0);
    }

    #[test]
    fn show_compares_with_the_other_medals() {
        let all = medals();
        let t = show_text(&all, Medal::Silver).unwrap();
        // The same checkpoints; 11 ticks before bronze and 1 after gold.
        assert!(t.contains("des/easy/3 silver"), "{t}");
        assert!(
            t.contains("stops at record 12, byte 68 of the stream"),
            "{t}"
        );
        let finish = t.lines().find(|l| l.trim_start().starts_with("finish"));
        let words: Vec<&str> = finish.unwrap().split_whitespace().collect();
        assert_eq!(
            words,
            ["finish", "0:00.14", "-0:00.18", "+0:00.01", "6", "3"]
        );
        // Counted from 1: the game's number 1 is driven before its number 0.
        let order: Vec<usize> = ["lap 1 checkpoint 2", "lap 1 checkpoint 1"]
            .iter()
            .map(|c| t.find(c).unwrap())
            .collect();
        assert!(order.is_sorted());

        let j = parse(&show_json(&all, Medal::Silver).unwrap());
        let s = j.get("splits").arr();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].get("checkpoint_from_0").num(), 1.0);
        assert_eq!(s[2].get("kind").str(), "finish");
        assert_eq!(s[2].get("lap_from_0"), &J::Null);
        let d = s[2].get("minus_other_medal_raw");
        assert_eq!(d.get("bronze").num(), f64::from(-11 * TICK));
        assert_eq!(d.get("gold").num(), f64::from(TICK));
        assert_eq!(j.get("lap_times_raw").arr().len(), 1);
        assert_eq!(j.get("medal").str(), "silver");
    }

    #[test]
    fn a_drive_without_its_finish_is_not_complete() {
        let mut all = medals();
        // Valid to its declared size, but the car never gets to the line.
        all[2].run.crossings.pop();
        let gold = &all[2];
        assert_eq!(gold.ghost.end(), &StreamEnd::Declared);
        assert_eq!(end_name(gold), "ends before the finish");
        let j = parse(&list_json(&all));
        let reaches: Vec<bool> = j
            .arr()
            .iter()
            .map(|g| *g.get("reaches_finish") == J::Bool(true))
            .collect();
        assert_eq!(reaches, [true, true, false]);
        assert_eq!(j.arr()[2].get("end").str(), "ends before the finish");
        let t = show_text(&all, Medal::Gold).unwrap();
        assert!(t.contains("Recording:  ends before the finish"), "{t}");
        assert!(t.contains("Note:       ends before the finish"), "{t}");

        // --path says so on stderr, for a damaged ghost with the reason; not when only the declared size is wrong.
        let w = path_warning(gold).unwrap();
        assert!(
            w.contains("des/easy/3 gold is cut short after 12 records, 0.2 s: ends before"),
            "{w}"
        );
        let w = path_warning(&all[0]).unwrap();
        assert!(
            w.contains("damaged in the game's data (the game would"),
            "{w}"
        );
        assert_eq!(path_warning(&all[1]), None);
        assert_eq!(path_warning(&medals()[2]), None);
    }

    #[test]
    fn the_path_is_one_line_per_record() {
        let csv = path_csv(&loaded(Medal::Gold, 8, false).ghost);
        let lines: Vec<Vec<&str>> = csv.lines().map(|l| l.split(',').collect()).collect();
        assert_eq!(lines.len(), 13);
        assert!(lines.iter().all(|l| l.len() == 18));
        assert_eq!(
            lines[0][..7],
            [
                "record",
                "race_time_s",
                "x_u",
                "y_u",
                "z_u",
                "speed_kmh",
                "distance_u"
            ]
        );
        assert_eq!(
            lines[1][..7],
            ["0", "0.0000", "0.0000", "1.0000", "8.0000", "0", "0.000"]
        );
        assert_eq!(
            lines[3][..7],
            ["2", "0.0332", "0.0000", "1.0000", "10.0000", "215", "2.000"]
        );
        assert_eq!(lines[3][7..10], ["1.0000", "0.0000", "0.0000"]);
    }

    #[test]
    fn names_are_checked() {
        assert_eq!(race("STA/easy/2").unwrap().name(), "sta/easy/2");
        assert!(race("nope").is_err());
        let e = race("puz/easy/1").unwrap_err().to_string();
        assert!(e.contains("no medal ghosts"), "{e}");
        assert_eq!(medal("GOLD").unwrap(), Medal::Gold);
        assert!(medal("author").is_err());
    }

    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn every_rom_ghost_prints() {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md");
        let data = std::fs::read(path).expect("reading TMDS_ROM");
        let rom = tmds_core::rom::Rom::open(&data).expect("the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let lib = TrackLibrary::from_rom(&rom, &vfs).expect("library");
        let all = load_all(&lib, &vfs).expect("ghosts");
        let j = parse(&list_json(&all));
        assert_eq!(j.arr().len(), 270);
        let noted = |what: &str| list_text(&all).lines().filter(|l| l.contains(what)).count();
        assert_eq!(noted("declares too many bytes"), 2);
        assert_eq!(noted("damaged"), 1);
        assert_eq!(noted("ahead of its times"), 9);
        // The two that are short by the clock only are not called unfinished.
        assert_eq!(noted("before the finish"), 0);
        let cut: Vec<String> = all.iter().filter_map(path_warning).collect();
        assert_eq!(cut.len(), 1);
        assert!(cut[0].contains("ral/extreme/0 silver"), "{cut:?}");
        let mut shown = 0;
        for medals in all.as_chunks::<3>().0 {
            for l in medals {
                let medal = l.id.medal;
                let j = parse(&show_json(medals, medal).expect("json"));
                assert_eq!(j.get("splits").arr().len(), l.ghost.splits().len());
                let text = show_text(medals, medal).expect("text");
                assert_eq!(text.contains("not reached"), l.ghost.end().is_damaged());
                assert_eq!(
                    path_csv(&l.ghost).lines().count(),
                    l.ghost.records().len() + 1
                );
                shown += 1;
            }
        }
        assert_eq!(shown, 270);
    }
}
