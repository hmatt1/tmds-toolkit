//! What the builder says (`docs/studio/track-builder.md` 2.5), without a window.

use tmds_core::custom::Missing;
use tmds_session::{Also, Error, Kind};

use super::names::Group;

/// What a click on the sentence below the track does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Help {
    /// Shows the blocks of a group, and puts one that fits into the hand.
    Blocks(Group),
    /// Shows those of a group that are on the track.
    There(Group),
    Drive,
    /// Shows where so many blocks are close together.
    Crowd,
    /// Takes the finish away, and goes on from there.
    Longer,
}

/// The first thing that the track still needs, and the button that helps. Without one it has all it needs.
pub fn needs(missing: &[Missing]) -> (String, &'static str, Help) {
    let (text, button, help) = match missing.first() {
        Some(Missing::Blocks | Missing::Start) => (
            "A track needs a start.",
            "Show start blocks",
            Help::Blocks(Group::Start),
        ),
        Some(Missing::SingleStart(n)) => {
            let text = format!("It has {n} starts, but may only have one.");
            return (text, "Show them", Help::There(Group::Start));
        }
        Some(Missing::Finish) => (
            "To be raced it still needs a finish.",
            "Show finish blocks",
            Help::Blocks(Group::Finish),
        ),
        Some(Missing::Checkpoint) => (
            "With this start the track is driven in laps. It still needs a checkpoint.",
            "Show checkpoints",
            Help::Blocks(Group::Checkpoint),
        ),
        Some(Missing::SeparateFinish) => (
            "With this start the finish is there already. Take the other one away.",
            "Show it",
            Help::There(Group::Finish),
        ),
        // Laps are always at least two here, and nobody has to have driven it.
        Some(Missing::Laps | Missing::AuthorRun) | None => (
            "All it needs is there. Drive it to the finish.",
            "Test drive",
            Help::Drive,
        ),
    };
    (text.to_owned(), button, help)
}

/// Beside a place where many blocks are close together.
pub const CROWDED: &str = "Many blocks are close together at one place. If 6 of them are near the car at once, the game goes wrong, and a test drive stops there.";

/// Why the block in the hand can't be there.
pub fn cannot(e: &Error) -> String {
    let text = match (e.kind, e.why()) {
        (Kind::TooLarge, _) => "The game takes no more than 126 blocks.",
        (_, Some("outside")) => "It would stick out of the building area.",
        (_, Some("too_high")) => "This block can't stand any higher.",
        (_, Some("only_ground")) => "This block only stands on the ground.",
        (_, Some("only_raised")) => "This block only stands above the ground.",
        (_, Some("too_many_alike")) => {
            "The game can't load a block with so many of its own kind around it."
        }
        _ => return e.message.clone(),
    };
    text.to_owned()
}

/// Where the car last touched a block before it fell.
pub const LEFT_HERE: &str = "You left the road here";

/// The road leads out of the building area.
pub const DEAD_END: &str = "The building area ends here. Undo, and turn earlier.";

/// What has to go for the block in the hand.
pub fn replaces(n: usize) -> String {
    format!("Replaces {}", blocks(n))
}

/// The button that puts the block down.
pub fn put_it(replaced: usize) -> String {
    match replaced {
        0 => "Put it here".to_owned(),
        n => format!("Replace {n} and put it here"),
    }
}

pub fn blocks(n: usize) -> String {
    match n {
        1 => "1 block".to_owned(),
        n => format!("{n} blocks"),
    }
}

/// Undo has taken back something of others as well.
pub fn also_undone(a: &Also) -> String {
    let whose = match &a.by[..] {
        [] => String::new(),
        all => format!(" by {}", all.join(" and ")),
    };
    format!("This also takes back {}{whose}.", blocks(a.blocks))
}

/// What somebody has done here at least once. Whoever has done it needs no hint for it any more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Learnt {
    pub put: bool,
    pub turn: bool,
    pub height: bool,
    pub look: bool,
    pub nothing: bool,
}

impl Learnt {
    /// The hints that are left, for the mouse and the keys.
    pub fn hints(&self) -> Vec<&'static str> {
        let all = [
            (self.put, "Click: put it here"),
            (self.turn, "R: turn"),
            (self.height, "Page up, Page down: height"),
            (self.look, "Drag: look around"),
            (self.nothing, "Esc: nothing in the hand"),
        ];
        let left = all.into_iter().filter(|(done, _)| !done);
        left.map(|(_, text)| text).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_the_first_thing_that_is_missing() {
        let of = |m: &[Missing]| {
            let (text, button, help) = needs(m);
            (text, button, help)
        };
        let (text, _, help) = of(&[Missing::Finish]);
        assert_eq!(text, "To be raced it still needs a finish.");
        assert_eq!(help, Help::Blocks(Group::Finish));
        let (text, button, help) = of(&[]);
        assert_eq!(text, "All it needs is there. Drive it to the finish.");
        assert_eq!((button, help), ("Test drive", Help::Drive));
        let two = of(&[Missing::SingleStart(2), Missing::Finish]);
        assert_eq!(two.0, "It has 2 starts, but may only have one.");
    }

    #[test]
    fn numbers_are_said_as_people_do() {
        assert_eq!(put_it(0), "Put it here");
        assert_eq!(put_it(2), "Replace 2 and put it here");
        let also = Also {
            blocks: 1,
            by: vec!["tmds mcp".into()],
        };
        assert_eq!(
            also_undone(&also),
            "This also takes back 1 block by tmds mcp."
        );
    }

    #[test]
    fn a_hint_goes_once_it_was_done() {
        let mut l = Learnt::default();
        assert_eq!(l.hints().len(), 5);
        (l.put, l.look) = (true, true);
        assert_eq!(
            l.hints(),
            [
                "R: turn",
                "Page up, Page down: height",
                "Esc: nothing in the hand"
            ]
        );
    }
}
