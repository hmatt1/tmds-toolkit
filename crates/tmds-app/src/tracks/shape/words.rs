//! What the block editor says. One sentence at a time, the most important one.

use tmds_core::blocks::lift::{Kind, Ready};
use tmds_session::own_blocks::TriedOut;
use tmds_sim::trial::{Trial, Verdict, kmh};

use super::stand::Counts;

pub const NOT_STORED: &str =
    "Nothing is being stored on this device: this block goes when you close the program";
pub const LEVEL: &str = "Still as the game has it. Click on a shape, or pull at a point.";
pub const LEVEL_SMALL: &str = "Still as the game has it. Tap a shape, or a point of the block.";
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

/// "259 km/h: flies, lands well".
pub fn of_a_car(t: &Trial) -> String {
    format!("{} km/h: {}", kmh(t.speed_before), t.verdict().words())
}

/// Whether the block meets whatever stands beside it, at so many ends.
pub fn meets(ends: usize) -> &'static str {
    match ends {
        2 => "It meets the road at both ends.",
        _ => "It meets the road at every end.",
    }
}

/// The hardest thing to say, and whether it is a warning. `ends`: how many roads end there. `None` on a phone, which has no room for that and no mouse.
pub fn sentence(
    tried: &TriedOut,
    is_level: bool,
    is_level_here: bool,
    ends: Option<usize>,
) -> (String, bool) {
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
        let speeds: Vec<String> = its.map(|t| kmh(t.speed_before).to_string()).collect();
        let speeds = match speeds.split_last() {
            Some((last, before)) if !before.is_empty() => {
                format!("{} and {last}", before.join(", "))
            }
            _ => speeds.concat(),
        };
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
    let text = match (is_level, ends) {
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

/// Whether the block is richer than that.
pub fn is_rich(now: Counts) -> bool {
    now.iter().zip(GOOD).any(|(n, good)| *n > good)
}

/// What that means, in one line. The numbers are for whoever clicks on it.
pub fn real_ds(now: Counts) -> &'static str {
    match is_rich(now) {
        true => "Real DS: may stutter",
        false => "Real DS: fine",
    }
}

pub fn real_ds_more(now: Counts) -> [String; 5] {
    let means = match is_rich(now) {
        true => {
            "A real DS can draw and work out much less than this device. With this block the game may stutter there."
        }
        false => "This block is small enough for a real DS.",
    };
    [
        means.to_owned(),
        "It only matters if you want to put the block into a copy of the real game. Here it makes no difference."
            .to_owned(),
        format!("Seen from near: {} polygons. Up to about {} are good", now[0], GOOD[0]),
        format!("Seen from far: {}. Up to about {} are good", now[1], GOOD[1]),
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
        assert_eq!(real_ds([112, 40, 90]), "Real DS: fine");
        assert_eq!(real_ds([84, 40, 144]), "Real DS: may stutter");
        assert!(is_rich([112, 60, 90]));
        // Even slopes rise by whole centimetres from point to point.
        assert_eq!([98, 152, 100, 335].map(about), [100, 150, 100, 335]);
        let hill = |height| Ready {
            height,
            ..Kind::Hill.usual(1)
        };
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
