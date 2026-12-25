//! What a block is called in the builder (`docs/studio/track-builder.md` 2.6): as the game's shop calls it, in the chosen language, or with a name of ours
//! for the many that the game has no text for.

use tmds_core::build::OwnKey;
use tmds_core::pieces::{EnvCatalog, Environment, Piece, Role};
use tmds_core::strings::{TextTable, latin1};

use super::hand::What;
use crate::blocks::scene::internal_name;

/// A block in the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: u8,
    /// One of somebody's own, which is made from that.
    pub own: Option<OwnKey>,
    /// Why it can't be put on the track.
    pub why_not: Option<&'static str>,
    pub name: String,
    pub group: Group,
    /// More about it, for whoever points at it.
    pub hint: &'static str,
    /// What the search looks through: all its names, in small letters.
    find: String,
}

/// Which list it is in. In the order in which they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// Blocks of one's own. Whoever has any looks for them first.
    Yours,
    Straight,
    Curve,
    Junction,
    Slope,
    Tilt,
    Jump,
    Speed,
    Checkpoint,
    Finish,
    Start,
    Obstacle,
    Scenery,
}

impl Group {
    pub const ALL: [Self; 13] = [
        Self::Yours,
        Self::Straight,
        Self::Curve,
        Self::Junction,
        Self::Slope,
        Self::Tilt,
        Self::Jump,
        Self::Speed,
        Self::Checkpoint,
        Self::Finish,
        Self::Start,
        Self::Obstacle,
        Self::Scenery,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Yours => "Yours",
            Self::Straight => "Straights",
            Self::Curve => "Curves",
            Self::Junction => "Junctions",
            Self::Slope => "Slopes",
            Self::Tilt => "Tilted",
            Self::Jump => "Jumps and loops",
            Self::Speed => "Boost, and engine off",
            Self::Checkpoint => "Checkpoints",
            Self::Finish => "Finish",
            Self::Start => "Start",
            Self::Obstacle => "Obstacles",
            Self::Scenery => "Scenery",
        }
    }
}

/// `SlopeCornerLeftSCurve4x3` as its words: `Slope`, `Corner`, `Left`, `S`, `Curve`, `4x3`.
fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in name.chars() {
        if c == '_' {
            out.push(String::new());
            continue;
        }
        let in_number = out
            .last()
            .is_some_and(|w| w.starts_with(|f: char| f.is_ascii_digit()));
        let goes_on = if c.is_ascii_digit() || c == 'x' {
            in_number || c == 'x'
        } else {
            !c.is_ascii_uppercase() && !in_number
        };
        if !goes_on {
            out.push(String::new());
        }
        match out.last_mut() {
            Some(last) => last.push(c),
            None => out.push(c.into()),
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// A name of ours, out of the name in the game's files.
fn ours(env: Environment, file: &str) -> String {
    let all = words(file);
    let has = |w: &str| all.iter().any(|x| x == w);
    let first = all.first().map_or("", String::as_str);
    // What kind of road it is, where an environment has several; the usual one is not said.
    let road = match (env, first) {
        (_, "Platform") => "Platform",
        (_, "Slope") => "Slope",
        (_, "Tilt") => "Tilted",
        (_, "Tunnel") => "Tunnel",
        (_, "Parking") => "Car park",
        (_, "Wood") => "Wooden",
        (_, "Castle") => "Castle",
        (_, "High") => "High",
        _ => "",
    };
    let size = all.iter().find_map(|w| {
        let (a, b) = w.split_once('x')?;
        let is_number = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        (is_number(a) && is_number(b)).then(|| format!("{a} x {b}"))
    });
    let number = {
        let is_number = |w: &&String| w.bytes().all(|b| b.is_ascii_digit());
        let digits: Vec<&str> = all.iter().filter(is_number).map(String::as_str).collect();
        (!digits.is_empty()).then(|| digits.join("-"))
    };
    let way = match (has("Left"), has("Right"), has("Up"), has("Down")) {
        (true, ..) => Some("left"),
        (_, true, ..) => Some("right"),
        (_, _, true, _) => Some("up"),
        (.., true) => Some("down"),
        _ => None,
    };
    // In the Stadium the second ones, and those of a platform, go up: there a climb begins or ends. The first ones are as high on both sides.
    let climbs = env == Environment::Stadium && (first == "Platform" || has("2"));
    let (begins, ends) = match first {
        "Slope" => ("begins", "ends"),
        _ => ("Slope begins", "Slope ends"),
    };
    let what = if has("Multilap") {
        "Start for laps"
    } else if has("Checkpoint") {
        if has("Grass") || has("Sand") {
            "Checkpoint beside the road"
        } else {
            "Checkpoint"
        }
    } else if has("Finish") {
        "Finish"
    } else if has("Line") && has("Start") {
        "Start"
    } else if has("Boost") {
        "Boost"
    } else if has("Trap") {
        "Engine off"
    } else if has("Curve") {
        "S-curve"
    } else if has("Hook") {
        "Hook"
    } else if has("Fork") {
        "Fork"
    } else if has("Crossover") {
        "Crossing over"
    } else if has("Connector") {
        "Connection"
    } else if has("Hole") {
        "Hole"
    } else if has("Pillar") {
        "Pillar"
    } else if has("Barrier") {
        "Barrier"
    } else if has("Slope") && first != "Slope" && has("Dip") {
        "Slope dip"
    } else if has("Slope") && first != "Slope" && has("Crest") {
        "Slope crest"
    } else if has("Slope") && first != "Slope" && has("Start") {
        "Slope begins"
    } else if has("Slope") && first != "Slope" && has("End") {
        "Slope ends"
    } else if has("Slope") && first != "Slope" && has("Straight") {
        "Slope straight"
    } else if has("Slope") && first != "Slope" {
        "Slope"
    } else if has("Dip") && climbs {
        begins
    } else if has("Crest") && climbs {
        ends
    } else if has("Dip") {
        "Dip"
    } else if has("Crest") {
        "Crest"
    } else if has("Inside") {
        "Inner corner"
    } else if has("Outside") {
        "Outer corner"
    } else if has("Corner") && (size.is_some() || number.is_some()) {
        "Curve"
    } else if has("Corner") {
        "Tight curve"
    } else if has("T") {
        "Junction"
    } else if has("X") {
        "Crossing"
    } else if has("Slope") && has("High") {
        "steep"
    } else if has("Slope") && has("Low") {
        "gentle"
    } else if has("Flat") {
        "flat"
    } else if has("Straight") {
        "Straight"
    } else {
        ""
    };
    // Blocks beside the road keep the words they have.
    if first == "Special" {
        let word = |w: &String| match w.as_str() {
            "T" => "junction".to_owned(),
            "X" => "crossing".to_owned(),
            w => w.to_lowercase(),
        };
        let rest: Vec<String> = all[1..].iter().map(word).collect();
        return sentence(&rest.join(" "));
    }
    let mut extra = Vec::new();
    if has("Obstacle") || has("Pillar") || has("Hole") {
        // Of which shape the road around it is.
        for (w, text) in [
            ("Corner", "in a curve"),
            ("T", "in a junction"),
            ("X", "in a crossing"),
            ("Slope", "on a slope"),
        ] {
            if has(w) && first != w {
                extra.push(text);
            }
        }
    }
    if has("Rocks") {
        extra.push("with rocks");
    }
    for (w, text) in [("Medium", "low to medium"), ("To", "")] {
        if has("Low") && has(w) && has("Connector") && !text.is_empty() {
            extra.push(text);
        }
    }
    if has("Low") && has("High") && has("Connector") {
        extra.push("low to high");
    }
    if has("Wood") && has("Castle") {
        extra.push("to the castle road");
    }
    let mut parts: Vec<&str> = Vec::new();
    let low;
    if road.is_empty() {
        parts.push(if what.is_empty() { "Road" } else { what });
    } else {
        low = what.to_lowercase();
        parts.push(road);
        if !low.is_empty() && !(road == "Slope" && low == "slope") {
            parts.push(if low == "s-curve" { "S-curve" } else { &low });
        }
    }
    parts.extend(way);
    parts.extend(size.as_deref());
    // Those have a name of their own now, and need no number.
    let is_named = env == Environment::Stadium && (has("Dip") || has("Crest"));
    if size.is_none() && !is_named {
        parts.extend(number.as_deref());
    }
    parts.extend(extra);
    parts.join(" ")
}

fn sentence(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// The shop's texts are cut to the width of its screen.
fn written_out(text: &str) -> String {
    let text = text.replace("w/", "with ").replace("Plat.", "Platform");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a block is just road: straight on or round a curve.
pub fn is_plain(cat: &EnvCatalog, id: u8) -> bool {
    let piece = cat.pieces.get(&id).filter(|p| p.tp_name.is_some());
    piece.is_some_and(|p| {
        let group = group(cat, id, &internal_name(cat.env, p));
        matches!(group, Group::Straight | Group::Curve)
    })
}

/// Whether it matters which way round a block stands although its road looks the same: a boost pushes one way.
pub fn has_direction(cat: &EnvCatalog, id: u8) -> bool {
    let piece = cat.pieces.get(&id);
    piece.is_none_or(|p| {
        let group = group(cat, id, &internal_name(cat.env, p));
        matches!(
            group,
            Group::Speed | Group::Start | Group::Finish | Group::Jump
        )
    })
}

fn group(cat: &EnvCatalog, id: u8, file: &str) -> Group {
    let roles = cat.roles_of(id);
    let is = |r| roles.contains(&r);
    let all = words(file);
    let has = |w: &str| all.iter().any(|x| x == w);
    if is(Role::Start) || is(Role::Multilap) {
        Group::Start
    } else if is(Role::Finish) {
        Group::Finish
    } else if is(Role::Checkpoint) {
        Group::Checkpoint
    } else if all.first().is_some_and(|w| w == "Special") || has("Tower") || has("Tree") {
        Group::Scenery
    } else if has("Boost") || has("Trap") {
        Group::Speed
    } else if has("Ramp") || has("Loop") || has("Spin") || has("Drawbridge") {
        Group::Jump
    } else if has("Obstacle")
        || has("Wall")
        || has("Rocks")
        || has("Trunks")
        || has("Hole")
        || has("Pillar")
        || has("Narrow")
        || has("Bump")
    {
        Group::Obstacle
    } else if has("Fork") || has("T") || has("X") || has("Over") || has("Crossover") {
        Group::Junction
    } else if all.first().is_some_and(|w| w == "Tilt") {
        Group::Tilt
    } else if has("Slope") || has("Connector") || has("Dip") || has("Crest") {
        Group::Slope
    } else if has("Corner") || has("Curve") {
        Group::Curve
    } else {
        Group::Straight
    }
}

/// Every block the editor offers, group by group, in the editor's own order. No two of a group have the same name.
pub fn named(cat: &EnvCatalog, texts: Option<&TextTable>) -> Vec<Named> {
    let offered = cat.pieces_in_walk_order();
    let offered = offered.into_iter().filter(|p| p.tp_name.is_some());
    let mut all: Vec<Named> = offered.map(|p| one(cat, p, texts)).collect();
    all.sort_by_key(|n| n.group);
    let names: Vec<String> = all.iter().map(|n| n.name.clone()).collect();
    for (i, n) in all.iter_mut().enumerate() {
        let before = names[..i].iter().filter(|o| **o == n.name).count();
        if before > 0 {
            n.name = format!("{} ({})", n.name, before + 1);
        }
    }
    all
}

fn one(cat: &EnvCatalog, p: &Piece, texts: Option<&TextTable>) -> Named {
    let file = internal_name(cat.env, p);
    let sold = cat.shop_entry(p.id).and_then(|s| {
        // The key's own bytes, as the game looks them up.
        let t = texts?.get(&s.key);
        (!t.is_empty()).then(|| written_out(&latin1(t)))
    });
    let own = ours(cat.env, &file);
    let name = sold.unwrap_or_else(|| own.clone());
    let group = group(cat, p.id, &file);
    // Whoever looks for a road means any of these.
    let road = match group {
        Group::Straight | Group::Curve | Group::Junction | Group::Slope | Group::Tilt => "road",
        _ => "",
    };
    let find = format!(
        "{name} {own} {road} {} {file} 0x{:02x}",
        group.title(),
        p.id
    );
    Named {
        id: p.id,
        own: None,
        why_not: None,
        name,
        group,
        hint: match file.contains("Trap") {
            true => ". The engine is off from here to the next checkpoint or boost",
            false => "",
        },
        find: find.to_lowercase(),
    }
}

impl Named {
    /// One of somebody's own. `base`: the game's that it is made from, if that has a name.
    pub fn yours(
        base: Option<&Self>,
        id: u8,
        own: Option<OwnKey>,
        name: &str,
        why_not: Option<&'static str>,
    ) -> Self {
        let from = base.map_or("", |b| &b.find);
        Self {
            id,
            own,
            why_not,
            name: name.to_owned(),
            group: Group::Yours,
            hint: "",
            find: format!("{} yours own {from}", name.to_lowercase()),
        }
    }

    pub fn what(&self) -> What {
        What {
            id: self.id,
            own: self.own,
        }
    }

    /// Whether every word that was typed is in one of its names.
    pub fn is_found(&self, typed: &str) -> bool {
        let typed = typed.to_lowercase();
        typed.split_whitespace().all(|w| self.find.contains(w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_the_files_become_words() {
        let all = |n| words(n).join(" ");
        assert_eq!(all("StandardCornerBasic2x2"), "Standard Corner Basic 2x2");
        assert_eq!(
            all("SlopeCornerLeftSCurve4x3"),
            "Slope Corner Left S Curve 4x3"
        );
        assert_eq!(all("TiltConnector1_3"), "Tilt Connector 1 3");
        assert_eq!(all("StandardBasicT"), "Standard Basic T");
    }

    #[test]
    fn a_block_has_a_name_that_one_can_read() {
        let sta = |n| ours(Environment::Stadium, n);
        for (file, name) in [
            ("StandardBasicStraight", "Straight"),
            ("StandardBasicCorner", "Tight curve"),
            ("StandardBasicT", "Junction"),
            ("StandardBasicX", "Crossing"),
            ("StandardCornerBasic2x2", "Curve 2 x 2"),
            ("StandardCornerLeftSCurve3x2", "S-curve left 3 x 2"),
            ("StandardGameplayLineStart", "Start"),
            ("StandardGameplayLineFinish", "Finish"),
            ("StandardGameplayCheckpointRoad", "Checkpoint"),
            (
                "StandardGameplayCheckpointGrass",
                "Checkpoint beside the road",
            ),
            ("SlopeBasicHigh", "Slope steep"),
            ("SlopeCornerRightSCurve4x3", "Slope S-curve right 4 x 3"),
            ("SlopeGameplayCheckpointUp", "Slope checkpoint up"),
            ("TiltBasicCorner", "Tilted tight curve"),
            ("TiltConnector1_3", "Tilted connection 1-3"),
            ("PlatformBasicFlat", "Platform flat"),
            ("PlatformBasicSlope", "Platform slope"),
            ("PlatformBasicDip", "Platform slope begins"),
            ("SlopeBasicDip1", "Slope dip"),
            ("SlopeBasicDip2", "Slope begins"),
            ("SlopeBasicCrest2", "Slope ends"),
            ("StandardSpecialSpeedTrap", "Engine off"),
            ("PlatformSpecialWallBarrier", "Platform barrier"),
            ("SpecialMetalSculpture1", "Metal sculpture 1"),
        ] {
            assert_eq!(sta(file), name, "{file}");
        }
        assert_eq!(
            ours(Environment::Desert, "ParkingObstacleHoleT"),
            "Car park hole in a junction"
        );
        for (file, name) in [
            ("StandardSlopeBasic", "Slope"),
            ("StandardSlopeStart", "Slope begins"),
            ("ParkingSlopeDip", "Car park slope dip"),
            ("ParkingSlopeEnd", "Car park slope ends"),
            ("SpecialPipeT", "Pipe junction"),
        ] {
            assert_eq!(ours(Environment::Desert, file), name, "{file}");
        }
        assert_eq!(
            ours(Environment::Rally, "StandardConnectorLowToHigh"),
            "Connection low to high"
        );
        assert_eq!(
            ours(Environment::Rally, "WoodToCastleConnector"),
            "Wooden connection to the castle road"
        );
        assert_eq!(written_out("Road w/Pillars 1"), "Road with Pillars 1");
        assert_eq!(written_out("Plat. Boost Up"), "Platform Boost Up");
    }
}
