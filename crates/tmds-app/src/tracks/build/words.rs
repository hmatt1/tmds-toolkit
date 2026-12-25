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

/// A start and a finish are there, and blocks between them are missing.
pub const STILL_HAS_GAPS: &str = "It has a start and a finish, and gaps are left in it.";

/// Nobody can tell from where.
pub const NO_BLOCK_HERE: &str =
    "There is no block in the middle of the picture. Click on the one to drive from.";

/// A hole, a pillar: the car would fall through, or stand on top.
pub const NOT_ON_THIS_BLOCK: &str =
    "There is no road in the middle of this block to put the car on. Take the block before it.";

/// What a drive from the middle of the track is not. `between`: what is between the two sentences, a new line on a phone.
pub fn from_here(has_laps: bool, is_platform: bool, between: &str) -> String {
    let laps = if has_laps { "laps, " } else { "" };
    let retries = if is_platform { "retries, " } else { "" };
    format!("Just a try from here.{between}Nothing counts: checkpoints, {laps}{retries}the finish.")
}

/// From a track that is only looked at into the builder.
pub const BUILD_ON: &str = "Build on it";
/// What **Race it** does.
pub const RACE_IT: &str = "As on every track: what you drive there can be kept, with its ghost";
/// From a track that is not one's own.
pub const BUILD_ON_A_COPY: &str = "Build on this track";
/// The same beside a puzzle, whose blocks and goals the copy does not go by.
pub const COPY_OF_A_PUZZLE: &str = "Copy as a track of your own";

/// To give it to somebody else.
pub const SHARE: &str = "Share it";

/// Beside a puzzle, into the builder with it, and back to what is there already.
pub const SOLVE: &str = "Build the missing blocks";
pub const GO_ON_SOLVING: &str = "Go on building";
/// All that somebody has placed in a puzzle.
pub const CLEAR: &str = "Take all my blocks away";

/// What a solution is called that nobody has given a name. `build.solve` calls it that.
pub fn my_solution(puzzle: &str) -> String {
    format!("{puzzle}, my solution")
}

/// How many blocks a puzzle still gives.
pub fn left(n: usize, all: usize) -> String {
    format!("{n} of {all} left")
}

/// On a block that belongs to the puzzle.
pub const GIVEN: &str = "This block belongs to the puzzle. It stays where it is.";
/// None of its kind is left.
pub const USED_UP: &str =
    "All blocks of this kind are used. Take one of them away to use it elsewhere.";

/// A puzzle on whose blocks nobody has driven yet.
pub fn to_solve(has_checkpoints: bool) -> &'static str {
    match has_checkpoints {
        true => {
            "To solve it, drive from the start through every checkpoint to the finish. Build the road for that."
        }
        false => "To solve it, drive from the start to the finish. Build the road for that.",
    }
}

/// The best time on these blocks of a puzzle.
pub fn solved(time: &str, medal: Option<&str>, is_one_go: bool) -> String {
    match (is_one_go, medal) {
        (false, _) => format!("Driven in {time}, but not in one go. That solves nothing yet."),
        (true, Some(medal)) => format!("Solved in {time}: {medal} medal."),
        (true, None) => format!("Solved in {time}, without a medal."),
    }
}

/// On the card of such a drive.
pub const NOT_IN_ONE_GO: &str = "It was not driven in one go, so it doesn't count.";

/// Beside a place where many blocks are close together.
pub const CROWDED: &str = "Many blocks are close together at one place. If 6 of them are near the car at once, the game goes wrong, and a test drive stops there.";

/// Of blocks of one's own there are none.
pub const NONE_YET: &str = "You have none yet.";

/// Why one of one's own can't be put on a track.
pub const OPEN_END: &str =
    "One of its roads ends higher or lower than the game's, so no other block would fit there yet.";
pub const NOT_THIS_KIND: &str = "So far you can only build with blocks of your own that fill one cell and are no start, checkpoint or finish.";
pub const FROM_ELSEWHERE: &str =
    "It has a shape or a look from another program. You can't build with such blocks yet.";
pub const MADE_BY_NEWER: &str =
    "A newer version of TMDS Studio has made it. This one can't build with it.";
pub const NOBODY_KNOWS: &str =
    "Nobody can tell yet whether it fits: where its roads end isn't known.";

/// One on the track has been changed since. `n`: how often it stands there.
pub fn newer(name: &str, n: usize) -> String {
    let places = match n {
        1 => "1 place".to_owned(),
        n => format!("{n} places"),
    };
    format!("{name} has changed since. Use the new one here? It is in {places}.")
}

/// For whoever wants the track in the real game, which knows none of them.
pub const WITH_YOUR_BLOCKS: &str = "It has blocks of your own, so it needs a copy of your game with them in it. You can make one here.";

/// Why the block in the hand can't be there.
pub fn cannot(e: &Error) -> String {
    let text = match (e.kind, e.why()) {
        (_, Some("own_blocks_full")) => {
            "The track has no room for another block of your own: it can have 32 different ones."
        }
        (Kind::TooLarge, _) => "The game takes no more than 126 blocks.",
        (_, Some("outside")) => "It would stick out of the building area.",
        (_, Some("too_high")) => "This block can't stand any higher.",
        (_, Some("only_ground")) => "This block only stands on the ground.",
        (_, Some("only_raised")) => "This block only stands above the ground.",
        (_, Some("on_given")) => "It can't stand on a block that belongs to the puzzle.",
        (_, Some("given")) => GIVEN,
        (_, Some("used_up")) => USED_UP,
        (_, Some("too_many_alike")) => {
            "The game can't load a block with so many of its own kind around it."
        }
        _ => return e.message.clone(),
    };
    text.to_owned()
}

/// Where the car last touched a block before it fell.
pub const LEFT_HERE: &str = "You left the road here";

/// Where a test drive could not go on.
pub const REFUSED_HERE: &str = "Too many blocks are close together here";

/// For whoever wants a checkpoint, or anything else, in a road that is whole.
pub const INTO_THE_ROAD: &str =
    "Click on a straight piece of road: the checkpoint takes its place.";

/// The track was whole, and is not any more.
pub const OPEN_AGAIN: &str = "The road is open here now. Go on from the green arrow, or undo.";

/// The best time on these blocks. `is_one_go`: nobody has gone back in time in it.
pub fn best_time(time: &str, is_one_go: bool) -> String {
    match is_one_go {
        true => format!("Your best time: {time}."),
        false => format!("Your best time: {time}, with going back."),
    }
}

/// The same on a platform track, where the retries count.
pub fn fewest_retries(retries: u32, time: &str, is_one_go: bool) -> String {
    let how = if is_one_go { "" } else { ", with going back" };
    match retries {
        0 => format!("Your best drive: no retry, in {time}{how}."),
        1 => format!("Your best drive: 1 retry, in {time}{how}."),
        n => format!("Your best drive: {n} retries, in {time}{how}."),
    }
}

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
    /// The hints that are left, for the mouse and the keys. What one needs first comes first, and the others once that was done.
    pub fn hints(&self) -> Vec<&'static str> {
        let first = [
            (self.put, "Click: put it here"),
            (self.turn, "R: turn"),
            (self.look, "Drag: look around"),
        ];
        let later = [
            (self.height, "Page up, Page down: height"),
            (self.nothing, "Esc: nothing in the hand"),
        ];
        let left = |all: &[(bool, &'static str)]| {
            let left = all.iter().filter(|(done, _)| !done);
            left.map(|(_, text)| *text).collect::<Vec<_>>()
        };
        let now = left(&first);
        if now.is_empty() { left(&later) } else { now }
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
        let first = ["Click: put it here", "R: turn", "Drag: look around"];
        assert_eq!(l.hints(), first);
        (l.put, l.look) = (true, true);
        assert_eq!(l.hints(), ["R: turn"]);
        l.turn = true;
        let later = ["Page up, Page down: height", "Esc: nothing in the hand"];
        assert_eq!(l.hints(), later);
        (l.height, l.nothing) = (true, true);
        assert!(l.hints().is_empty());
    }
}
