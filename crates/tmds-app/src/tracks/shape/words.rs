//! What the block editor says. One sentence at a time, the most important one.

use tmds_core::blocks::Ground;
use tmds_core::blocks::lift::{Kind, Ready};
use tmds_session::own_blocks::{GroundName, MadeBlock, TriedOut};
use tmds_sim::trial::{Trial, Verdict, kmh};

use super::stand::Counts;

pub const NOT_STORED: &str =
    "Nothing is being stored on this device: this block goes when you close the program";
pub const LEVEL: &str = "Still as the game has it. Click on a shape, or pull at a point.";
pub const LEVEL_SMALL: &str = "Still as the game has it. Tap a shape, or a point of the block.";
pub const PAINT_LEVEL: &str = "Still as the game has it. Choose a ground, and drag over the block.";
pub const PAINT_LEVEL_SMALL: &str = "Still as the game has it. Choose a ground, and tap the block.";
pub const WELL: &str = "All three cars get over it well.";
pub const DELETED: &str =
    "You have deleted this block in your library. It is stored again with your next change.";
pub const NO_CAR: &str = "No road goes straight through this block, so no trial car can say how it drives. Try it yourself.";
pub const NO_DIP: &str = "This block has no form of its own one level up, and on the ground nothing can be lower than the road: the game has a floor there";
pub const NO_DIP_HERE: &str = "On the ground nothing can be lower than the road: the game has a floor there. Choose \"One level up\" first";
pub const LEVEL_HERE: &str = "What is lower than the road is level on the ground, as the game has a floor there. One level up it is a dip.";
pub const TOO_HIGH: &str =
    "It is very high: up there the game may lose the road under the car, and it sinks in.";
pub const PILLAR: &str = "It goes down into its own pillar: a car hits that.";
pub const DEEP: &str =
    "It goes down 4 m or more: a car that drives below it can be pulled up through the road.";
pub const SHUT: &str =
    "A road ends there. Those points stay where they are, so that it meets the next block.";
pub const FINGER: &str = "Tap a point, then Higher or Lower";
pub const PAINT_FINGER: &str = "Tap a field to paint it";
pub const PAINT_MOUSE: [&str; 2] = [
    "Drag over the block to paint",
    "Drag beside the block: look around",
];
/// Where the numbers of a painted block come from: nobody steers there.
pub const TRY_IT: &str = "They don't steer: try a turn on it yourself.";
pub const MOUSE: [&str; 2] = [
    "Drag a point up or down",
    "Drag beside the block: look around",
];

pub fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Flat => "Flat",
        Kind::Hill => "Hill",
        Kind::Ramp => "Ramp",
        Kind::Jump => "Jump",
        Kind::Waves => "Waves",
        Kind::Table => "Table",
        Kind::Bank => "Bank",
        Kind::Dip => "Dip",
    }
}

pub fn ground(name: GroundName) -> &'static str {
    match name {
        GroundName::AsItWas => "As it was",
        GroundName::Grass => "Grass",
        GroundName::Boost => "Boost",
    }
}

pub fn ground_does(name: GroundName) -> &'static str {
    match name {
        GroundName::AsItWas => "What the game has there. This takes paint away",
        GroundName::Grass => "The most slippery ground there is: a car slides away in a turn",
        GroundName::Boost => "Full throttle and more, as soon as one wheel is on it",
    }
}

pub fn hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Flat => "As the game has it",
        Kind::Hill => "Round, up and down again",
        Kind::Ramp => "Evenly up, and off its end",
        Kind::Jump => "Evenly up to an edge, and a slope to land on",
        Kind::Waves => "One hill after the other",
        Kind::Table => "Up, level on top, and down",
        Kind::Bank => "Its right side goes up",
        Kind::Dip => "Down, level, and up again",
    }
}

/// "1 m", "1.5 m".
pub fn metres(cm: i32) -> String {
    let m = f64::from(cm) / 100.0;
    if cm % 100 == 0 {
        format!("{m:.0} m")
    } else if cm % 10 == 0 {
        format!("{m:.1} m")
    } else {
        format!("{m:.2} m")
    }
}

/// A height as somebody has asked for it: a ramp of 1 m has 98 cm, so that it is even.
pub fn about(cm: i16) -> i32 {
    let cm = i32::from(cm);
    let near = (cm + 5).div_euclid(10) * 10;
    if (near - cm).abs() <= 3 { near } else { cm }
}

/// "259 km/h: flies, lands well". `is_painted`: with its speed behind the block, "140 km/h: rolls over it, 236 behind".
pub fn of_a_car(t: &Trial, is_painted: bool) -> String {
    let text = format!("{} km/h: {}", kmh(t.speed_before), t.verdict().words());
    match is_painted {
        true => format!("{text}, {} behind", kmh(t.speed_behind)),
        false => text,
    }
}

/// "140, 181 and 259".
fn listed(all: impl Iterator<Item = i32>) -> String {
    let all: Vec<String> = all.map(|n| n.to_string()).collect();
    match all.split_last() {
        Some((last, before)) if !before.is_empty() => {
            format!("{} and {last}", before.join(", "))
        }
        _ => all.concat(),
    }
}

/// What a sentence is about, besides the cars.
pub struct About<'a> {
    pub block: &'a MadeBlock,
    /// What is lower than the road is not there at this height.
    pub is_level_here: bool,
    /// How many roads end there. `None` on a phone, which has no room for that and no mouse.
    pub ends: Option<usize>,
    pub paints: bool,
}

/// Whether the block meets whatever stands beside it, at so many ends.
pub fn meets(ends: usize) -> &'static str {
    match ends {
        2 => "It meets the road at both ends.",
        _ => "It meets the road at every end.",
    }
}

/// The hardest thing to say, and whether it is a warning.
pub fn sentence(tried: &TriedOut, about: &About<'_>) -> (String, bool) {
    let (is_level_here, ends) = (about.is_level_here, about.ends);
    let is_level = about.block.is_level();
    // What no car on a plain road can show, and what spoils a drive: before anything that is a matter of taste.
    let t = &tried.told;
    let serious = [
        (t.is_too_high, TOO_HIGH),
        (t.lowest <= -400, DEEP),
        (t.is_in_its_pillar, PILLAR),
    ];
    if let Some((_, text)) = serious.into_iter().find(|(is_so, _)| *is_so) {
        return (text.to_owned(), true);
    }
    let all = || tried.cars.iter().map(|(_, t)| t);
    let worst = all().map(Trial::verdict).max().unwrap_or(Verdict::Rolls);
    if worst >= Verdict::Bumps {
        let its = all().filter(|t| t.verdict() == worst);
        let speeds = listed(its.map(|t| kmh(t.speed_before)));
        let text = format!(
            "At {speeds} km/h the car {}. You can leave it like that.",
            worst.words()
        );
        return (text, true);
    }
    let said = [(is_level_here, LEVEL_HERE), (tried.cars.is_empty(), NO_CAR)];
    if let Some((_, text)) = said.into_iter().find(|(is_so, _)| *is_so) {
        return (text.to_owned(), true);
    }
    let is_soft = [Ground::Grass, Ground::Gravel, Ground::Sand]
        .into_iter()
        .any(|g| about.block.has_ground(g));
    if is_soft {
        return (format!("{WELL} {TRY_IT}"), false);
    }
    if about.block.has_ground(Ground::Boost) {
        let behind = listed(all().map(|t| kmh(t.speed_behind)));
        let text = format!("All three cars get over it well, and leave it with {behind} km/h.");
        return (text, false);
    }
    let text = match (is_level, ends) {
        (true, None) if about.paints => PAINT_LEVEL_SMALL.to_owned(),
        (true, _) if about.paints => PAINT_LEVEL.to_owned(),
        (true, None) => LEVEL_SMALL.to_owned(),
        (true, _) => LEVEL.to_owned(),
        (_, None) => WELL.to_owned(),
        (_, Some(ends)) => format!("{WELL} {}", meets(ends)),
    };
    (text, false)
}

/// The shape as a first click makes it, if this one is higher or shorter, and what a button for that says: what helps when a car hits something. Longer ones stay so.
pub fn tamer(now: Ready) -> Option<(Ready, String)> {
    let usual = now.kind.usual(now.turn);
    let is_high = now.height > usual.height + 2;
    let is_short = now.length < usual.length;
    let to = Ready {
        height: now.height.min(usual.height),
        length: now.length.max(usual.length),
        ..usual
    };
    let height = metres(about(to.height));
    let text = match (is_high, is_short) {
        (false, false) => return None,
        (true, false) => format!("Make it {height}"),
        (false, true) => format!("Make it {} m long", to.length),
        (true, true) => format!("Make it {height}, {} m long", to.length),
    };
    Some((to, text))
}

/// What a block of a plain road has room for on a DS: polygons near and far, and triangles to drive on (`docs/studio/block-editor.md` 5).
const GOOD: Counts = [120, 50, 100];
/// And corners near and far, which run out first in Stadium's races: half of its blocks have up to as many.
const GOOD_CORNERS: [usize; 2] = [330, 140];

/// What a copy of the real game would show of the block.
pub enum InACopy<'a> {
    /// What is there: the game's own block, or this one as soon as it is stored. Counted by what is seen here.
    AsItIs,
    /// This block, with so many polygons and corners near and in the distance.
    Seen([[usize; 2]; 2]),
    /// The game's own block in its place. Why, in a whole sentence.
    NotSeen(&'a str),
}

/// A copy is made out of a file.
pub const NOT_IN_A_FILE: &str = "A copy of the real game is made with the stored block, and this one is not stored as it is now.";
/// Nobody has looked at one in the real game yet (own-blocks.md 7).
const SEEN: &str = "A copy of the real game has this block in it as you see it here, near and far. How that looks on a DS nobody has tried yet.";

/// Whether the block is richer than what is good.
pub fn is_rich(now: Counts, copy: &InACopy<'_>) -> bool {
    let mut now = now;
    let mut has_many_corners = false;
    if let InACopy::Seen(all) = copy {
        (now[0], now[1]) = (all[0][0], all[1][0]);
        has_many_corners = all.iter().zip(GOOD_CORNERS).any(|(n, good)| n[1] > good);
    }
    has_many_corners || now.iter().zip(GOOD).any(|(n, good)| *n > good)
}

/// What that means, in one line. The numbers are for whoever clicks on it.
pub fn real_ds(now: Counts, copy: &InACopy<'_>) -> &'static str {
    match (copy, is_rich(now, copy)) {
        (InACopy::NotSeen(_), _) => "Real DS: not yet",
        (_, true) => "Real DS: may stutter",
        (_, false) => "Real DS: fine",
    }
}

/// First whether a copy shows it at all, if there is anything to say about that.
pub fn real_ds_first<'a>(copy: &InACopy<'a>) -> Option<&'a str> {
    match copy {
        InACopy::AsItIs => None,
        InACopy::Seen(_) => Some(SEEN),
        InACopy::NotSeen(why) => Some(why),
    }
}

pub fn real_ds_more(now: Counts, copy: &InACopy<'_>) -> [String; 5] {
    let means = match is_rich(now, copy) {
        true => {
            "A real DS can draw and work out much less than this device. With this block the game may stutter there, or leave something out."
        }
        false => "This block is small enough for a real DS.",
    };
    let seen = |k: usize, from: &str| match copy {
        InACopy::Seen(all) => format!(
            "Seen from {from}: {} polygons with {} corners. Up to about {} and {} are good",
            all[k][0], all[k][1], GOOD[k], GOOD_CORNERS[k]
        ),
        _ => format!(
            "Seen from {from}: {} polygons. Up to about {} are good",
            now[k], GOOD[k]
        ),
    };
    [
        means.to_owned(),
        "It only matters if you want to put the block into a copy of the real game. Here it makes no difference."
            .to_owned(),
        seen(0, "near"),
        seen(1, "far"),
        format!("To drive on: {} triangles. Up to about {} are good", now[2], GOOD[2]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_words() {
        assert_eq!(
            [100, 150, 98, -100, 0].map(metres),
            ["1 m", "1.5 m", "0.98 m", "-1 m", "0 m"]
        );
        let here = InACopy::AsItIs;
        assert_eq!(real_ds([112, 40, 90], &here), "Real DS: fine");
        assert_eq!(real_ds([84, 40, 144], &here), "Real DS: may stutter");
        assert!(is_rich([112, 60, 90], &here) && real_ds_first(&here).is_none());
        // What is in the file counts, and corners as well.
        let seen = |near, far| InACopy::Seen([near, far]);
        assert_eq!(
            real_ds([999, 999, 90], &seen([88, 204], [18, 42])),
            "Real DS: fine"
        );
        let many = seen([88, 331], [18, 42]);
        assert_eq!(real_ds([88, 18, 90], &many), "Real DS: may stutter");
        assert!(real_ds_more([88, 18, 90], &many)[2].contains("88 polygons with 331 corners"));
        let not = InACopy::NotSeen("No.");
        assert_eq!(real_ds([84, 40, 90], &not), "Real DS: not yet");
        assert_eq!(real_ds_first(&not), Some("No."));
        // Even slopes rise by whole centimetres from point to point.
        assert_eq!([98, 152, 100, 335].map(about), [100, 150, 100, 335]);
        let hill = |height| Ready {
            height,
            ..Kind::Hill.usual(1)
        };
        let speeds = |all: &[i32]| listed(all.iter().copied());
        assert_eq!(speeds(&[140, 181, 259]), "140, 181 and 259");
        assert_eq!([speeds(&[7]), speeds(&[])], ["7", ""]);
        let tamer = |r| tamer(r).map(|(r, text)| (r, text.clone()));
        assert_eq!(tamer(hill(300)), Some((hill(100), "Make it 1 m".into())));
        assert_eq!(tamer(hill(100)), None);
        let short = |height| Ready {
            length: 8,
            ..hill(height)
        };
        let long = Some((hill(100), "Make it 1 m, 32 m long".into()));
        assert_eq!(tamer(short(300)), long);
        let long = Some((hill(50), "Make it 32 m long".into()));
        assert_eq!(tamer(short(50)), long, "no higher than it is");
    }
}
