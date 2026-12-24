//! `tmds tracks list|show`: the built-in tracks (`docs/formats/tracks.md`).

use std::fmt::Write as _;

use tmds_core::lua::fx32_decimal;
use tmds_core::strings::TextTable;
use tmds_core::tracks::{
    DropSurface, HudTime, Medals, PlaceOptions, Stock, Track, TrackLibrary, TrackSource,
    TriggerKind, fx,
};
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn source(name: &str) -> Result<TrackSource> {
    TrackSource::parse(name).ok_or_else(|| {
        format!(
            "unknown track {name:?} (e.g. sta/practice/0, pla/easy/1, puz/hard/2, tracks/prebuild0; \
             `tmds tracks list` lists them)"
        )
        .into()
    })
}

/// [`source`], for commands that need a `Track` table: a puzzle layout is an error that says how to read it.
pub fn table_source(name: &str) -> Result<TrackSource> {
    let s = source(name)?;
    if s.has_track_table() {
        return Ok(s);
    }
    let [_, _, _, path] = s.script_candidates();
    Err(format!(
        "{} is a puzzle's editor palette and has no Track table; `tmds lua eval ROM {path}` prints it",
        s.name()
    )
    .into())
}

/// The author the game shows (`getTrackNameAndAuthor`): the file's name, or `Firebrand` when it has none or an empty
/// one.
fn author(t: &Track) -> String {
    match &t.table.author_name {
        Some(n) if !n.is_empty() => tmds_core::lua::latin1(n),
        _ => "Firebrand".to_owned(),
    }
}

fn display_name(s: &TrackSource, texts: Option<&TextTable>) -> String {
    match (s.display_key(), texts) {
        (Some(key), Some(t)) => s.display_name(t.get(key.as_bytes())),
        _ => s.display_name(b""),
    }
}

fn time(raw: i32) -> String {
    format!("{} ({raw})", HudTime::from_raw(raw))
}

fn v3(v: [i32; 3]) -> String {
    format!(
        "({}, {}, {})",
        fx32_decimal(v[0]),
        fx32_decimal(v[1]),
        fx32_decimal(v[2])
    )
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn json_opt_str(out: &mut String, s: Option<&str>) {
    match s {
        Some(s) => json_str(out, s),
        None => out.push_str("null"),
    }
}

fn json_v3(v: [i32; 3]) -> String {
    format!("[{}, {}, {}]", v[0], v[1], v[2])
}

fn json_mtx(m: &fx::Mtx43) -> String {
    let rows: Vec<String> = m.m.iter().map(|r| json_v3(*r)).collect();
    format!("[{}]", rows.join(", "))
}

/// One loaded source for the list (layouts have no table).
pub struct Listed {
    pub source: TrackSource,
    pub display: String,
    pub track: Option<Track>,
}

pub fn load_all(
    lib: &TrackLibrary,
    vfs: &Vfs<'_>,
    texts: Option<&TextTable>,
) -> Result<Vec<Listed>> {
    let mut out = Vec::new();
    for s in TrackSource::all() {
        let track = if s.has_track_table() {
            Some(
                lib.load(vfs, &s, PlaceOptions::default())
                    .map_err(|e| format!("{}: {e}", s.name()))?,
            )
        } else {
            None
        };
        out.push(Listed {
            display: display_name(&s, texts),
            source: s,
            track,
        });
    }
    Ok(out)
}

/// `tmds tracks list`.
pub fn list_text(all: &[Listed]) -> String {
    let mut o = String::new();
    let _ = writeln!(
        o,
        "{:<20} {:<14} {:<14} {:<8} {:<4} {:>4} {:>6}  {:<18} display",
        "name", "kind", "environment", "tod", "laps", "pcs", "cps", "author time"
    );
    for l in all {
        let s = &l.source;
        match &l.track {
            Some(t) => {
                let _ = writeln!(
                    o,
                    "{:<20} {:<14} {:<14} {:<8} {:<4} {:>4} {:>6}  {:<18} {}",
                    s.name(),
                    s.kind.name(),
                    t.table.environment.name(),
                    t.table.time_of_day.name(),
                    format!(
                        "{}{}",
                        t.table.lap_count,
                        if t.table.has_lap_count_row { "" } else { "*" }
                    ),
                    t.placement.pieces.len(),
                    t.placement.checkpoints.len(),
                    t.table
                        .author_time
                        .map_or_else(|| "(none)".to_owned(), time),
                    l.display
                );
            }
            None => {
                let _ = writeln!(
                    o,
                    "{:<20} {:<14} {:<14} {:<8} {:<4} {:>4} {:>6}  {:<18} {}",
                    s.name(),
                    s.kind.name(),
                    "-",
                    "-",
                    "-",
                    "-",
                    "-",
                    "(no Track table)",
                    l.display
                );
            }
        }
    }
    let n = all.iter().filter(|l| l.track.is_some()).count();
    let _ = writeln!(
        o,
        "{} sources, {n} Track tables (laps `*`: no LapCount row, default 1)",
        all.len()
    );
    o
}

/// `tmds tracks list --json`.
pub fn list_json(all: &[Listed]) -> String {
    let mut o = String::from("[");
    for (i, l) in all.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str("\n  {\"name\": ");
        json_str(&mut o, &l.source.name());
        o.push_str(", \"kind\": ");
        json_str(&mut o, l.source.kind.name());
        o.push_str(", \"display\": ");
        json_str(&mut o, &l.display);
        match &l.track {
            Some(t) => {
                let _ = write!(
                    o,
                    ", \"track_table\": true, \"environment\": \"{}\", \"time_of_day\": \"{}\", \"laps\": {}, \
                     \"lap_count_row\": {}, \
                     \"pieces\": {}, \"checkpoints\": {}, \"author_time\": {}",
                    t.table.environment.name(),
                    t.table.time_of_day.name(),
                    t.table.lap_count,
                    t.table.has_lap_count_row,
                    t.placement.pieces.len(),
                    t.placement.checkpoints.len(),
                    t.table
                        .author_time
                        .map_or_else(|| "null".to_owned(), |v| v.to_string())
                );
            }
            None => o.push_str(", \"track_table\": false"),
        }
        o.push('}');
    }
    o.push_str("\n]\n");
    o
}

fn medals_text(m: &Medals) -> String {
    let t = |v: Option<u32>| {
        match v.map(|v| (v, i32::try_from(v))) {
            None => "(no ghost)".to_owned(),
            Some((_, Ok(raw))) => time(raw),
            // The game reads it as an s32, i.e. as a negative time.
            Some((v, Err(_))) => format!("(out of range: {v})"),
        }
    };
    match *m {
        Medals::Race {
            author,
            gold,
            silver,
            bronze,
        } => format!(
            "author {}, gold {}, silver {}, bronze {} (gold/silver/bronze: medal ghosts' finish times)",
            time(author),
            t(gold),
            t(silver),
            t(bronze)
        ),
        Medals::Platform {
            gold_retries,
            silver_retries,
            bronze_retries,
        } => {
            let n = |v: Option<i32>| v.map_or_else(|| "none".to_owned(), |v| v.to_string());
            format!(
                "retries: gold {}, silver {}, bronze {} (PlatformProgression)",
                n(gold_retries),
                n(silver_retries),
                n(bronze_retries)
            )
        }
        Medals::Puzzle {
            gold,
            silver,
            bronze,
        } => format!(
            "gold {}, silver {}, bronze {} (PuzzleProgression)",
            time(gold),
            time(silver),
            time(bronze)
        ),
        Medals::None => "none".into(),
    }
}

/// `tmds tracks show`.
/// `stock`: what a puzzle gives to build with.
pub fn show_text(
    lib: &TrackLibrary,
    t: &Track,
    display: &str,
    stock: Option<&[Stock]>,
) -> Result<String> {
    let mut o = String::new();
    let tab = &t.table;
    let p = &t.placement;
    writeln!(
        o,
        "Track {} ({}), {}",
        t.source.name(),
        t.source.kind.name(),
        t.path
    )?;
    writeln!(o, "  display:     {display}")?;
    writeln!(
        o,
        "  environment: {}{}   time of day: {}{}   laps: {}{}",
        tab.environment.name(),
        if tab.has_environment_row {
            ""
        } else {
            " (default)"
        },
        tab.time_of_day.name(),
        if tab.has_time_of_day_row {
            ""
        } else {
            " (default)"
        },
        tab.lap_count,
        if tab.has_lap_count_row {
            ""
        } else {
            " (default)"
        }
    )?;
    writeln!(
        o,
        "  author time: {}   author: {}",
        tab.author_time
            .map_or_else(|| "(no AuthorTime row)".to_owned(), time),
        match tab.author_name {
            Some(_) => author(t),
            None => format!("{} (no AuthorName row)", author(t)),
        }
    )?;
    writeln!(o, "  medals:      {}", medals_text(&t.medals))?;
    if let Some(stock) = stock {
        let all: Vec<String> = stock
            .iter()
            .map(|s| format!("{} x {}", s.count, s.id))
            .collect();
        writeln!(o, "  to build with (count x id): {}", all.join(", "))?;
    }
    let bounds = p.bounds().map_or_else(
        || "-".to_owned(),
        |(lo, hi)| {
            format!(
                "x {}-{}, y {}-{}, z {}-{}",
                lo[0], hi[0], lo[1], hi[1], lo[2], hi[2]
            )
        },
    );
    writeln!(
        o,
        "  pieces:      {} (grid cells {bounds}); highest dup index {}; cells claimed twice or more: {}",
        p.pieces.len(),
        p.max_dup_index(),
        p.overlaps.len()
    )?;

    match &t.start {
        Some(s) => {
            let sp = &s.point;
            let piece = &p.pieces[sp.piece];
            writeln!(
                o,
                "Start: piece #{} (id {}, rotation {})",
                sp.piece, piece.id, piece.rotation
            )?;
            writeln!(
                o,
                "  respawn point S {}  direction D {}",
                v3(sp.point),
                v3(sp.direction)
            )?;
            let on = match s.drop.hit.map(|h| h.surface) {
                None => "nothing (S unchanged)".to_owned(),
                Some(DropSurface::Ground) => "the ground plane".to_owned(),
                Some(DropSurface::Mesh { body, triangle }) => format!(
                    "{} triangle {triangle}",
                    s.bodies.get(body).map_or("?", |b| b.hzc_path.as_str())
                ),
            };
            writeln!(o, "  dropped onto {on}: {}", v3(s.drop.point))?;
            if let Some(c) = &s.camera {
                writeln!(
                    o,
                    "  start camera (Chase1, at rest): eye {}  target {}  fov {}",
                    v3(c.eye),
                    v3(c.target),
                    fx32_decimal(c.fov)
                )?;
            }
        }
        None => writeln!(o, "Start: none")?,
    }

    writeln!(o, "Triggers (checkpoint count {}):", p.checkpoint_count)?;
    for tr in &p.triggers {
        let kind = match tr.kind {
            TriggerKind::Checkpoint { number } => format!("checkpoint {number}"),
            TriggerKind::Finish => "finish".into(),
        };
        writeln!(
            o,
            "  {:<7} piece #{:<3} {kind:<13} centre {}",
            tr.name,
            tr.piece,
            v3(tr.matrix.translation())
        )?;
    }

    let sc = lib.scene(tab.environment, tab.time_of_day)?;
    let pr = &sc.preset;
    writeln!(
        o,
        "Scene ({}{}): sky {} (angle {}, spin {}/frame), ground {}, surroundings {}",
        tmds_core::tracks::preset_key(tab.environment, tab.time_of_day),
        if pr.from_config { "" } else { ", defaults" },
        sc.sky.model,
        fx32_decimal(pr.sky_angle),
        pr.sky_spin_speed,
        sc.ground.texture_model,
        sc.surroundings
            .iter()
            .map(|s| s.model.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )?;
    writeln!(
        o,
        "  fog {}  ground {}  slot0 ambient {} diffuse {} specular {}",
        v3(pr.fog_color),
        v3(pr.ground_color),
        v3(pr.material0_ambient),
        v3(pr.material0_diffuse),
        v3(pr.material0_specular)
    )?;
    writeln!(
        o,
        "  slot1 ambient {} diffuse {} specular {}",
        v3(pr.material1_ambient),
        v3(pr.material1_diffuse),
        v3(pr.material1_specular)
    )?;

    writeln!(
        o,
        "Pieces (game order; position = fx32 world units, without the model offset):"
    )?;
    writeln!(
        o,
        "  {:>3} {:>4} {:>4} {:>3} {:<10} {:<36} {:<34} {:>3} {:<16} {:>3}  pillars",
        "#", "file", "id", "rot", "cell", "position", "model", "dup", "roles", "cp"
    )?;
    for (i, x) in p.pieces.iter().enumerate() {
        let roles: Vec<&str> = x.roles.iter().map(|r| r.name()).collect();
        let pillars: Vec<String> = x
            .pillars
            .iter()
            .map(|pl| format!("{}@{}+{}", pl.id, pl.base, pl.height))
            .collect();
        writeln!(
            o,
            "  {:>3} {:>4} {:>4} {:>3} {:<10} {:<36} {:<34} {:>3} {:<16} {:>3}  {}{}",
            i,
            x.file_index,
            x.id,
            x.rotation,
            format!("{},{},{}", x.cell[0], x.cell[1], x.cell[2]),
            v3(x.position),
            format!(
                "{}{}",
                x.model,
                if x.low_model.is_some() { " +low" } else { "" }
            ),
            x.dup.index,
            if roles.is_empty() {
                "-".into()
            } else {
                roles.join(",")
            },
            x.checkpoint_number
                .map_or_else(|| "-".to_owned(), |n| n.to_string()),
            if pillars.is_empty() {
                "-".into()
            } else {
                pillars.join(" ")
            },
            if x.cells_over_57.is_empty() {
                String::new()
            } else {
                format!(" ({} pillar cells over piece 57)", x.cells_over_57.len())
            }
        )?;
    }
    Ok(o)
}

/// `tmds tracks show --json`: every value raw (fx32 as integers).
pub fn show_json(
    lib: &TrackLibrary,
    t: &Track,
    display: &str,
    stock: Option<&[Stock]>,
) -> Result<String> {
    let tab = &t.table;
    let p = &t.placement;
    let mut o = String::from("{\"name\": ");
    json_str(&mut o, &t.source.name());
    o.push_str(", \"kind\": ");
    json_str(&mut o, t.source.kind.name());
    o.push_str(", \"path\": ");
    json_str(&mut o, &t.path);
    o.push_str(", \"display\": ");
    json_str(&mut o, display);
    write!(
        o,
        ",\n \"header\": {{\"environment\": \"{}\", \"environment_row\": {}, \"time_of_day\": \"{}\", \
         \"time_of_day_row\": {}, \"laps\": {}, \"lap_count_row\": {}, \"author_time\": {}, \"author_name\": ",
        tab.environment.name(),
        tab.has_environment_row,
        tab.time_of_day.name(),
        tab.has_time_of_day_row,
        tab.lap_count,
        tab.has_lap_count_row,
        tab.author_time
            .map_or_else(|| "null".to_owned(), |v| v.to_string())
    )?;
    let name = tab.author_name.as_ref().map(|n| tmds_core::lua::latin1(n));
    json_opt_str(&mut o, name.as_deref());
    o.push_str(", \"author\": ");
    json_str(&mut o, &author(t));
    o.push('}');
    let opt = |v: Option<u32>| v.map_or_else(|| "null".to_owned(), |v| v.to_string());
    let medals = match t.medals {
        Medals::Race {
            author,
            gold,
            silver,
            bronze,
        } => format!(
            "{{\"mode\": \"race\", \"author\": {author}, \"gold\": {}, \"silver\": {}, \"bronze\": {}}}",
            opt(gold),
            opt(silver),
            opt(bronze)
        ),
        Medals::Platform {
            gold_retries,
            silver_retries,
            bronze_retries,
        } => {
            let n = |v: Option<i32>| v.map_or_else(|| "null".to_owned(), |v| v.to_string());
            format!(
                "{{\"mode\": \"platform\", \"gold_retries\": {}, \"silver_retries\": {}, \"bronze_retries\": {}}}",
                n(gold_retries),
                n(silver_retries),
                n(bronze_retries)
            )
        }
        Medals::Puzzle {
            gold,
            silver,
            bronze,
        } => format!(
            "{{\"mode\": \"puzzle\", \"gold\": {gold}, \"silver\": {silver}, \"bronze\": {bronze}}}"
        ),
        Medals::None => "null".into(),
    };
    write!(o, ",\n \"medals\": {medals}")?;
    if let Some(stock) = stock {
        let all: Vec<String> = stock
            .iter()
            .map(|s| {
                format!(
                    "{{\"id\": {}, \"count\": {}, \"slot\": {}}}",
                    s.id, s.count, s.slot
                )
            })
            .collect();
        write!(o, ",\n \"stock\": [{}]", all.join(", "))?;
    }
    match &t.start {
        Some(s) => {
            let hit = match s.drop.hit {
                None => "null".to_owned(),
                Some(h) => format!(
                    "{{\"surface\": {}, \"point\": {}, \"distance\": {}}}",
                    match h.surface {
                        DropSurface::Ground => "\"ground\"".to_owned(),
                        DropSurface::Mesh { body, triangle } =>
                            format!("{{\"body\": {body}, \"triangle\": {triangle}}}"),
                    },
                    json_v3(h.point),
                    h.distance
                ),
            };
            let bodies: Vec<String> = s
                .bodies
                .iter()
                .map(|b| {
                    let mut x = String::from("{\"collision\": ");
                    json_str(&mut x, &b.collision_name);
                    x.push_str(", \"hzc\": ");
                    json_str(&mut x, &b.hzc_path);
                    let _ = write!(x, ", \"matrix\": {}}}", json_mtx(&b.matrix));
                    x
                })
                .collect();
            let camera = s.camera.map_or_else(
                || "null".to_owned(),
                |c| {
                    format!(
                        "{{\"eye\": {}, \"target\": {}, \"up\": {}, \"fov\": {}, \"matrix\": {}}}",
                        json_v3(c.eye),
                        json_v3(c.target),
                        json_v3(c.up),
                        c.fov,
                        json_mtx(&c.matrix)
                    )
                },
            );
            write!(
                o,
                ",\n \"start\": {{\"piece\": {}, \"piece_position\": {}, \"offset\": {}, \"point\": {}, \
                 \"direction\": {}, \"bodies\": [{}], \"hit\": {hit}, \"dropped\": {}, \"matrix\": {}, \
                 \"camera\": {camera}}}",
                s.point.piece,
                json_v3(s.point.piece_position),
                json_v3(s.point.rotated_offset),
                json_v3(s.point.point),
                json_v3(s.point.direction),
                bodies.join(", "),
                json_v3(s.drop.point),
                json_mtx(&s.matrix)
            )?;
        }
        None => o.push_str(",\n \"start\": null"),
    }
    let triggers: Vec<String> = p
        .triggers
        .iter()
        .map(|tr| {
            format!(
                "{{\"name\": \"{}\", \"piece\": {}, \"checkpoint\": {}, \"matrix\": {}}}",
                tr.name,
                tr.piece,
                match tr.kind {
                    TriggerKind::Checkpoint { number } => number.to_string(),
                    TriggerKind::Finish => "null".into(),
                },
                json_mtx(&tr.matrix)
            )
        })
        .collect();
    write!(
        o,
        ",\n \"checkpoint_count\": {}, \"triggers\": [{}]",
        p.checkpoint_count,
        triggers.join(", ")
    )?;
    let sc = lib.scene(tab.environment, tab.time_of_day)?;
    let nums: Vec<String> = sc.preset.numbers().iter().map(|v| v.to_string()).collect();
    o.push_str(",\n \"scene\": {\"preset\": ");
    json_str(
        &mut o,
        &tmds_core::tracks::preset_key(tab.environment, tab.time_of_day),
    );
    write!(
        o,
        ", \"from_config\": {}, \"numbers\": [{}], \"sky_spin_speed\": {}, \"sky\": ",
        sc.preset.from_config,
        nums.join(", "),
        sc.preset.sky_spin_speed
    )?;
    json_str(&mut o, &sc.sky.model);
    o.push_str(", \"ground\": ");
    json_str(&mut o, &sc.ground.texture_model);
    o.push('}');
    o.push_str(",\n \"pieces\": [");
    for (i, x) in p.pieces.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        write!(
            o,
            "\n  {{\"index\": {i}, \"file_index\": {}, \"row\": {}, \"id\": {}, \"rotation\": {}, \"cell\": [{}, {}, {}], \
             \"position\": {}, \"raised\": {}, \"model\": ",
            x.file_index,
            x.row,
            x.id,
            x.rotation,
            x.cell[0],
            x.cell[1],
            x.cell[2],
            json_v3(x.position),
            x.raised
        )?;
        json_str(&mut o, &x.model);
        o.push_str(", \"low_model\": ");
        json_opt_str(&mut o, x.low_model.as_deref());
        write!(
            o,
            ", \"matrix\": {}, \"dup\": {}, \"collision\": ",
            json_mtx(&x.matrix),
            x.dup.index
        )?;
        json_opt_str(&mut o, x.collision_name.as_deref());
        let roles: Vec<String> = x
            .roles
            .iter()
            .map(|r| format!("\"{}\"", r.name()))
            .collect();
        write!(
            o,
            ", \"roles\": [{}], \"checkpoint_number\": {}, \"cells_over_57\": {}, \"pillars\": [",
            roles.join(", "),
            x.checkpoint_number
                .map_or_else(|| "null".to_owned(), |n| n.to_string()),
            x.cells_over_57.len()
        )?;
        for (k, pl) in x.pillars.iter().enumerate() {
            if k > 0 {
                o.push_str(", ");
            }
            write!(
                o,
                "{{\"id\": {}, \"base\": {}, \"height\": {}, \"position\": {}, \"model\": ",
                pl.id,
                pl.base,
                pl.height,
                json_v3(pl.position)
            )?;
            json_str(&mut o, &pl.model);
            write!(o, ", \"matrix\": {}}}", json_mtx(&pl.matrix))?;
        }
        o.push_str("]}");
    }
    o.push_str("\n ]}\n");
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_escape() {
        let mut s = String::new();
        json_str(&mut s, "a\"b\\c\n");
        assert_eq!(s, "\"a\\\"b\\\\c\\u000a\"");
    }

    #[test]
    fn sources_parse() {
        assert!(table_source("sta/practice/0").is_ok());
        let unknown = table_source("nope").unwrap_err().to_string();
        assert!(!unknown.contains("Layout"), "{unknown}");
        let layout = table_source("PUZ/hard/2-layout").unwrap_err().to_string();
        assert!(
            layout.contains("tmds lua eval ROM scenes/puz/hard/2-Layout.dcsc"),
            "{layout}"
        );
    }

    // ---- A strict JSON reader (RFC 8259), so that the hand-written output is checked by parsing it. ----

    #[derive(Debug, PartialEq)]
    enum J {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<J>),
        Obj(Vec<(String, J)>),
    }

    impl J {
        fn get(&self, key: &str) -> &J {
            let J::Obj(o) = self else {
                panic!("{key}: not an object")
            };
            &o.iter()
                .find(|(k, _)| k == key)
                .unwrap_or_else(|| panic!("no key {key}"))
                .1
        }
        fn arr(&self) -> &[J] {
            let J::Arr(a) = self else {
                panic!("not an array")
            };
            a
        }
    }

    struct Reader<'a> {
        s: &'a [u8],
        at: usize,
    }

    impl Reader<'_> {
        fn fail(&self, what: &str) -> ! {
            let near = &self.s[self.at.saturating_sub(40)..(self.at + 20).min(self.s.len())];
            panic!(
                "byte {}: {what} near {:?}",
                self.at,
                String::from_utf8_lossy(near)
            )
        }
        fn peek(&self) -> u8 {
            self.s.get(self.at).copied().unwrap_or(0)
        }
        fn ws(&mut self) {
            while matches!(self.peek(), b' ' | b'\n' | b'\r' | b'\t') {
                self.at += 1;
            }
        }
        fn eat(&mut self, lit: &str) {
            if !self.s[self.at..].starts_with(lit.as_bytes()) {
                self.fail(&format!("expected {lit:?}"));
            }
            self.at += lit.len();
        }
        fn value(&mut self) -> J {
            self.ws();
            let v = match self.peek() {
                b'n' => {
                    self.eat("null");
                    J::Null
                }
                b't' => {
                    self.eat("true");
                    J::Bool(true)
                }
                b'f' => {
                    self.eat("false");
                    J::Bool(false)
                }
                b'"' => J::Str(self.string()),
                b'[' => J::Arr(self.list(']', Self::value)),
                b'{' => {
                    let o = self.list('}', |r| {
                        r.ws();
                        let k = r.string();
                        r.ws();
                        r.eat(":");
                        (k, r.value())
                    });
                    for (i, (k, _)) in o.iter().enumerate() {
                        if o[..i].iter().any(|(other, _)| other == k) {
                            self.fail(&format!("duplicate key {k:?}"));
                        }
                    }
                    J::Obj(o)
                }
                _ => self.number(),
            };
            self.ws();
            v
        }
        fn list<T>(&mut self, close: char, mut item: impl FnMut(&mut Self) -> T) -> Vec<T> {
            self.at += 1;
            self.ws();
            let mut out = Vec::new();
            if self.peek() == close as u8 {
                self.at += 1;
                return out;
            }
            loop {
                out.push(item(self));
                self.ws();
                if self.peek() == close as u8 {
                    self.at += 1;
                    return out;
                }
                self.eat(",");
            }
        }
        fn number(&mut self) -> J {
            let from = self.at;
            if self.peek() == b'-' {
                self.at += 1;
            }
            let digits = self.at;
            while self.peek().is_ascii_digit() {
                self.at += 1;
            }
            // The output only has integers: no leading zeros, fractions or exponents.
            let n = self.at - digits;
            if n == 0 || (n > 1 && self.s[digits] == b'0') {
                self.fail("bad number");
            }
            let text = std::str::from_utf8(&self.s[from..self.at]).unwrap();
            J::Num(text.parse().unwrap())
        }
        fn string(&mut self) -> String {
            self.eat("\"");
            let mut out = Vec::new();
            loop {
                match self.peek() {
                    b'"' => break,
                    0..0x20 => self.fail("raw control character or end in a string"),
                    b'\\' => {
                        self.at += 1;
                        match self.peek() {
                            c @ (b'"' | b'\\' | b'/') => out.push(c),
                            b'u' => {
                                let hex = self.s.get(self.at + 1..self.at + 5).unwrap_or_default();
                                let code = u32::from_str_radix(&String::from_utf8_lossy(hex), 16);
                                let Some(c) = code.ok().and_then(char::from_u32) else {
                                    self.fail("bad \\u escape")
                                };
                                out.extend_from_slice(c.to_string().as_bytes());
                                self.at += 4;
                            }
                            _ => self.fail("bad escape"),
                        }
                    }
                    c => out.push(c),
                }
                self.at += 1;
            }
            self.at += 1;
            String::from_utf8(out).unwrap()
        }
    }

    fn parse(text: &str) -> J {
        let mut r = Reader {
            s: text.as_bytes(),
            at: 0,
        };
        let v = r.value();
        if r.at != r.s.len() {
            r.fail("trailing text");
        }
        v
    }

    // ---- A library and a track without ROM data. ----

    use tmds_core::hzc::Hzc;
    use tmds_core::pieces::{
        Catalog, CodeTables, EnvCatalog, Environment, Piece, PieceList, RoleSets, Shape,
    };
    use tmds_core::tracks::{
        PieceRow, Progression, ScenePreset, Stock, TimeOfDay, TrackCode, TrackTable, place,
    };

    fn library() -> TrackLibrary {
        let piece = |id: u8, name: &str| Piece {
            id,
            shape_id: 0,
            cost: 1,
            env_cost: 1,
            name1: Some(name.to_owned()),
            name2: None,
            list: PieceList::TopFolder,
            walk_index: usize::from(id),
            tp_name: None,
            combo_parts: None,
            ground_offset: [0, 4096, 0],
            raised_offset: [0; 3],
            direction: [0, 0, -0xFFF],
            trigger: Default::default(),
            marker_entries: 0,
        };
        let mut roles = RoleSets::default();
        roles.start.insert(4);
        roles.finish.insert(7);
        roles.checkpoint.insert(24);
        let env = |env: Environment| EnvCatalog {
            env,
            pieces: [piece(4, "Start"), piece(7, "Finish"), piece(24, "Cp")]
                .into_iter()
                .map(|p| (p.id, p))
                .collect(),
            folders: Vec::new(),
            shape_names: Default::default(),
            unreached_tp: Vec::new(),
            shop: Vec::new(),
            roles: roles.clone(),
        };
        TrackLibrary {
            catalog: Catalog {
                code: CodeTables {
                    shapes: vec![Shape {
                        id: 0,
                        size: [1, 1, 1],
                        unk_0b: 0,
                        grid_address: 0,
                        grid: vec![1],
                    }],
                    roles: [roles.clone(), roles.clone(), roles.clone()],
                    model_offsets: Vec::new(),
                },
                envs: Environment::ALL.map(env).to_vec(),
            },
            code: TrackCode {
                y_offset: [0; 3],
                rotation_angles: [0, 0x1922, 0x3244, 0x4B66],
                pillar_heights: [1, 2, 4, 8],
            },
            presets: [[ScenePreset::default(); 3]; 3],
            chase1: Default::default(),
            progression: Progression::default(),
        }
    }

    fn track(lib: &TrackLibrary, name: &str, author: Option<&[u8]>, medals: Medals) -> Track {
        let row = |row: usize, id: u8, x: u8| PieceRow {
            row,
            id,
            rotation: 1,
            raw: [i32::from(id) << 12, 1 << 12, i32::from(x) << 12, 0, 0],
            cell: [x, 0, 0],
            environment_at_row: Environment::Desert,
        };
        let table = TrackTable {
            rows: Vec::new(),
            environment: Environment::Desert,
            has_environment_row: true,
            time_of_day: TimeOfDay::Rise,
            has_time_of_day_row: false,
            author_time: author.map(|_| 5 << 12),
            author_name: author.map(<[u8]>::to_vec),
            lap_count: 1,
            has_lap_count_row: false,
            pieces: vec![row(0, 4, 3), row(1, 24, 5), row(2, 7, 7)],
        };
        let placement = place(
            "synthetic",
            &table,
            &lib.catalog,
            &lib.code,
            PlaceOptions::default(),
            &|_| true,
        )
        .unwrap();
        // One upward triangle at the piece's own height.
        let mut hzc = Vec::new();
        for v in [0x010Cu16, 3, 1, 0] {
            hzc.extend_from_slice(&v.to_le_bytes());
        }
        for v in [
            -0x10000i32,
            0,
            -0x10000,
            -0x10000,
            0,
            0x30000,
            0x30000,
            0,
            -0x10000,
        ] {
            hzc.extend_from_slice(&v.to_le_bytes());
        }
        for v in [0u16, 1, 2, 0, 0] {
            hzc.extend_from_slice(&v.to_le_bytes());
        }
        let start = lib
            .start(&placement, &|_| Ok(Hzc::parse(&hzc).unwrap()))
            .unwrap();
        assert!(start.is_some());
        Track {
            source: source(name).unwrap(),
            path: "scenes/\"x\".dcsc".into(),
            table,
            placement,
            start,
            medals,
        }
    }

    fn race(gold: Option<u32>) -> Medals {
        Medals::Race {
            author: 5 << 12,
            gold,
            silver: Some(7 << 12),
            bronze: Some(8 << 12),
        }
    }

    #[test]
    fn show_json_parses() {
        let lib = library();
        let platform = Medals::Platform {
            gold_retries: Some(1),
            silver_retries: Some(2),
            bronze_retries: Some(3),
        };
        let puzzle = Medals::Puzzle {
            gold: 1,
            silver: 2,
            bronze: 3,
        };
        for (name, author, medals, shown) in [
            (
                "sta/easy/0",
                Some(&b"a\"\\\n\xE9"[..]),
                race(None),
                "a\"\\\n\u{e9}",
            ),
            ("sta/easy/1", Some(b""), race(Some(u32::MAX)), "Firebrand"),
            ("pla/easy/0", None, platform, "Firebrand"),
            ("puz/easy/0", None, puzzle, "Firebrand"),
            ("tracks/prebuild1", None, Medals::None, "Firebrand"),
        ] {
            let t = track(&lib, name, author, medals);
            let j = parse(
                &show_json(
                    &lib,
                    &t,
                    "D\u{e9}sert \"A\"\t1",
                    Some(&[Stock {
                        id: 7,
                        count: 3,
                        slot: 0,
                    }]),
                )
                .unwrap(),
            );
            assert_eq!(j.get("name"), &J::Str(name.to_owned()));
            assert_eq!(j.get("display"), &J::Str("D\u{e9}sert \"A\"\t1".into()));
            assert_eq!(j.get("path"), &J::Str("scenes/\"x\".dcsc".into()));
            let h = j.get("header");
            assert_eq!(h.get("author"), &J::Str(shown.to_owned()));
            assert_eq!(h.get("author_name") == &J::Null, author.is_none(), "{name}");
            assert_eq!(j.get("pieces").arr().len(), 3);
            assert_eq!(j.get("scene").get("numbers").arr().len(), 26);
            assert_eq!(j.get("triggers").arr().len(), 2);
            let hit = j.get("start").get("hit");
            assert_eq!(hit.get("surface").get("triangle"), &J::Num(0.0));
            let first = &j.get("pieces").arr()[0];
            assert_eq!(first.get("matrix").arr().len(), 4);
            assert_eq!(first.get("model"), &J::Str("Tracks/des/Start".into()));
            match (medals, j.get("medals")) {
                (Medals::None, m) => assert_eq!(m, &J::Null),
                (Medals::Race { gold: None, .. }, m) => assert_eq!(m.get("gold"), &J::Null),
                (Medals::Race { .. }, m) => {
                    assert_eq!(m.get("gold"), &J::Num(f64::from(u32::MAX)));
                }
                (Medals::Platform { .. }, m) => assert_eq!(m.get("gold_retries"), &J::Num(1.0)),
                (Medals::Puzzle { .. }, m) => assert_eq!(m.get("gold"), &J::Num(1.0)),
            }
        }
        // Without a start piece.
        let mut t = track(&lib, "sta/easy/0", None, race(None));
        t.start = None;
        assert_eq!(
            parse(&show_json(&lib, &t, "", None).unwrap()).get("start"),
            &J::Null
        );
    }

    #[test]
    fn list_json_parses_and_every_row_says_whether_it_has_a_table() {
        let lib = library();
        let listed = |name: &str, with: bool| Listed {
            source: source(name).unwrap(),
            display: "\"\u{e9}\"".into(),
            track: with.then(|| track(&lib, name, None, race(None))),
        };
        let all = [
            listed("sta/easy/0", true),
            listed("puz/hard/2-Layout", false),
        ];
        let j = parse(&list_json(&all));
        let rows = j.arr();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get("track_table"), &J::Bool(true));
        assert_eq!(rows[0].get("pieces"), &J::Num(3.0));
        assert_eq!(rows[0].get("author_time"), &J::Null);
        assert_eq!(rows[1].get("track_table"), &J::Bool(false));
        assert_eq!(rows[1].get("display"), &J::Str("\"\u{e9}\"".into()));
        assert_eq!(parse(&list_json(&[])), J::Arr(Vec::new()));
    }

    #[test]
    fn medal_text_tells_a_missing_ghost_from_an_odd_time() {
        let missing = medals_text(&race(None));
        assert!(missing.contains("gold (no ghost)"), "{missing}");
        let odd = medals_text(&race(Some(0x8000_0000)));
        assert!(odd.contains("gold (out of range: 2147483648)"), "{odd}");
        assert!(!odd.contains("no ghost"), "{odd}");
    }

    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn json_of_every_rom_track_parses() {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md");
        let data = std::fs::read(path).expect("reading TMDS_ROM");
        let rom = tmds_core::rom::Rom::open(&data).expect("the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let lib = TrackLibrary::from_rom(&rom, &vfs).expect("library");
        let all = load_all(&lib, &vfs, None).expect("tracks");
        let list = parse(&list_json(&all));
        assert_eq!(list.arr().len(), 138);
        let mut shown = 0;
        for (l, row) in all.iter().zip(list.arr()) {
            assert_eq!(row.get("track_table"), &J::Bool(l.track.is_some()));
            let Some(t) = &l.track else { continue };
            let j = parse(&show_json(&lib, t, &l.display, None).expect("json"));
            assert_eq!(j.get("pieces").arr().len(), t.placement.pieces.len());
            shown += 1;
        }
        assert_eq!(shown, 123);
    }
}
