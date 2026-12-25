//! What the block editor says. One sentence at a time, the most important one.

use tmds_core::blocks::lift::{Kind, Ready};
use tmds_session::own_blocks::TriedOut;
use tmds_sim::trial::{Trial, Verdict, kmh};

use super::stand::Counts;

pub const LATER: &str = "Later. So far a block can only be given another shape";
pub const NOT_STORED: &str = "Not stored yet: it goes when you close the program";
pub const LEVEL: &str = "Still as the game has it. Click on a shape, or pull at a point.";
pub const WELL: &str = "It meets the road at both ends.";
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

/// The hardest thing to say, and whether it is a warning.
pub fn sentence(tried: &TriedOut, is_level: bool, is_level_here: bool) -> (String, bool) {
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
        return (format!("At {speeds} km/h the car {}.", worst.words()), true);
    }
    let t = &tried.told;
    let said = [
        (t.is_too_high, TOO_HIGH),
        (t.lowest <= -400, DEEP),
        (t.is_in_its_pillar, PILLAR),
        (is_level_here, LEVEL_HERE),
        (tried.cars.is_empty(), NO_CAR),
    ];
    if let Some((_, text)) = said.into_iter().find(|(is_so, _)| *is_so) {
        return (text.to_owned(), true);
    }
    (if is_level { LEVEL } else { WELL }.to_owned(), false)
}

/// The height with which a first click makes this shape, if that is lower: what helps when a car hits something.
pub fn lower(now: Ready) -> Option<Ready> {
    let usual = now.kind.usual(now.turn);
    (now.height > usual.height + 2).then_some(Ready {
        length: now.length,
        ..usual
    })
}

/// What a block of a plain road has room for on a DS: polygons near and far, and triangles to drive on (`docs/studio/block-editor.md` 5).
const GOOD: Counts = [120, 50, 100];

/// One line, the same as short as it gets, and whether the block is richer than that.
pub fn real_ds(now: Counts) -> (String, String, bool) {
    let what = ["polygons", "polygons far away", "triangles to drive on"];
    let over = (0..3).find(|i| now[*i] > GOOD[*i]);
    let i = over.unwrap_or(0);
    let text = format!("Real DS: {} of about {} {}", now[i], GOOD[i], what[i]);
    (text, format!("Real DS: {}", now[i]), over.is_some())
}

pub fn real_ds_more(now: Counts) -> [String; 4] {
    [
        format!("Near: {} polygons, {} are good", now[0], GOOD[0]),
        format!("Far away: {} polygons, {} are good", now[1], GOOD[1]),
        format!("To drive on: {} triangles, {} are good", now[2], GOOD[2]),
        "Here in the toolkit it works with more. This is for a block that is to go into a copy of the real game."
            .to_owned(),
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
        let (text, short, is_rich) = real_ds([112, 40, 90]);
        assert_eq!(short, "Real DS: 112");
        assert_eq!(
            (text.as_str(), is_rich),
            ("Real DS: 112 of about 120 polygons", false)
        );
        // What there is too much of is what is said.
        let (text, _, is_rich) = real_ds([84, 40, 144]);
        assert_eq!(text, "Real DS: 144 of about 100 triangles to drive on");
        assert!(is_rich && real_ds([112, 60, 90]).2);
        // Even slopes rise by whole centimetres from point to point.
        assert_eq!([98, 152, 100, 335].map(about), [100, 150, 100, 335]);
        let hill = |height| Ready {
            height,
            ..Kind::Hill.usual(1)
        };
        assert_eq!(lower(hill(300)), Some(hill(100)));
        assert_eq!(lower(hill(100)), None);
    }
}
