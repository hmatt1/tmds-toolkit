//! A track of TrackMania Nations Forever in the whole app (`docs/studio/tmnf-import.md` 8): from the file over its page into the builder, and what becomes of its gaps there. The files are made
//! up of a track of the DS, so these need the ROM.

use tmds_session::build::made_up::gbx::Made;

use super::*;
use crate::viewers::nations_made_up::theirs;

/// A track of the DS with much plain road.
const THEIRS: &str = "sta/practice/2";

impl App {
    /// That track in a file of the other game, with some blocks of its own names.
    fn theirs(&mut self, called: impl Fn(usize, u8) -> Option<&'static str>) -> Made {
        self.track(THEIRS);
        let made = self.call("build.copy", json!({ "of": THEIRS }));
        let got = self.call("build.get", json!({ "track": made["track"] }));
        let kit = {
            let session = self.app.host.shell().session();
            session.state().building.kit().expect("the game").clone()
        };
        theirs(&got, &kit, called)
    }

    fn add_theirs(&mut self, name: &str, bytes: &[u8]) {
        let folder = Folder::new("a track of theirs");
        let path = folder.0.join(name);
        std::fs::write(&path, bytes).expect("a temporary file");
        self.open(&path);
        self.rest();
    }

    fn all_built(&self) -> Vec<(String, usize)> {
        let session = self.app.host.shell().session();
        let all = session.state().doc.all_built();
        all.map(|(_, t)| (t.name.to_string(), t.layout.len()))
            .collect()
    }

    fn gaps_left(&mut self) -> usize {
        let got = self.call("build.gaps", json!({}));
        got["gaps"].as_array().expect("a list").len()
    }
}

/// Some straights are dirt there, and the first corner a trench.
fn with_gaps(a: &mut App) -> (Made, usize) {
    let made = a.theirs(|i, id| match id {
        0x02 if i % 3 == 0 => Some("StadiumRoadDirt"),
        0x01 if i % 7 == 0 => Some("StadiumTrenchCorner"),
        _ => None,
    });
    let is_gone = |n: &str| n.contains("Dirt") || n.contains("Trench");
    let n = made.blocks.iter().filter(|b| is_gone(&b.0)).count();
    (made, n)
}

/// Writes what `tests/browser/visits.py` brings along into `TMDS_RENDER_DIR`: a track of theirs with gaps, and thirty tries on the game's first track. All of it is made up.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR, writes files"]
fn write_files_for_browser_visits() {
    let dir = std::path::PathBuf::from(std::env::var_os("TMDS_RENDER_DIR").expect("a folder"));
    let mut a = with_game(&Memory::default());
    let world = a.app.host.shell().world(0).expect("its ground");
    let pack = tmds_session::made_up::pack_file(&world, 30);
    std::fs::write(dir.join("training.ghostpack"), pack).expect("writes");
    let (made, missing) = with_gaps(&mut a);
    assert!(missing > 3, "{missing}");
    std::fs::write(dir.join("theirs.Challenge.Gbx"), made.file()).expect("writes");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_of_theirs_is_built_on() {
    let mut maker = with_game(&Memory::default());
    let (made, missing) = with_gaps(&mut maker);
    drop(maker);
    assert!(missing > 3, "{missing}");
    let all = made.blocks.len();

    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.add_theirs("Hill climb.Challenge.Gbx", &made.file());
    // The page, before anything is opened.
    a.says("Hill climb");
    a.says("By Jo, for TrackMania Nations Forever.");
    a.says(&format!("{} of {all} blocks fit.", all - missing));
    a.says("2 blocks of scenery stay away: nobody drives there.");
    a.says("What is missing");
    a.says("It is its author's work.");
    assert!(!a.w.text.contains("the.account") && !a.w.text.contains("Somewhere"));
    assert!(a.all_built().is_empty(), "nothing is opened by itself");
    a.press("Open what fits");
    a.rest();
    // Nobody drives on a sculpture: that stays away.
    let scenery = made
        .blocks
        .iter()
        .filter(|b| b.0.contains("Sculpt"))
        .count();
    let there = all - missing - scenery;
    assert_eq!(a.all_built(), [("Hill climb".to_owned(), there)]);
    // It is in the builder, though it has a start and a finish, and says that it is not whole.
    a.says(&format!("{missing} gaps:"));
    a.says("gaps are left in it");
    assert!(!a.sees("Your track is ready."));
    assert_eq!(a.gaps_left(), missing);
    a.press("Show the first gap");
    a.rest();
    a.says(&format!("Gap 1 of {missing}:"));
    a.says("The nearest is plain road, which drives differently.");
    assert!(
        !a.w.text.contains("Click: put it here"),
        "nothing else is in the hand"
    );
    a.press("Put plain road here");
    a.rest();
    assert_eq!(a.gaps_left(), missing - 1);
    a.press("Undo");
    a.rest();
    assert_eq!(a.gaps_left(), missing);
    // The same place is looked at again, and now all of its kind.
    a.says(&format!("Gap 1 of {missing}:"));
    let same = {
        let got = a.call("build.gaps", json!({}));
        let all = got["gaps"].as_array().expect("a list").iter();
        let all = all.filter(|g| g["block"] == "StadiumRoadDirt" && !g["nearest"].is_null());
        all.count()
    };
    a.press(&format!("In all {same} places"));
    a.rest();
    assert_eq!(a.gaps_left(), missing - same);
    // As it is stored: another visit finds the rest of them.
    a.app.store_the_last();
    a.rest();
    drop(a);
    let mut a = with_game(&memory);
    assert_eq!(a.all_built().len(), 1);
    a.call("build.open", json!({ "track": "t1" }));
    a.rest();
    assert_eq!(a.gaps_left(), missing - same);
}

/// The button for this gap that begins so, as it is written.
fn button(a: &App, begins: &str) -> Option<String> {
    let mut all = a.w.places.iter().map(|(t, _)| t.trim());
    all.find(|t| t.starts_with(begins)).map(str::to_owned)
}

/// The first number in it.
fn number(text: &str) -> Option<usize> {
    let mut words = text.split_whitespace();
    words.find_map(|w| w.parse().ok())
}

/// Wherever in a row of gaps somebody looks: each button does what it says, whole.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_offer_for_a_gap_can_be_taken() {
    let mut maker = with_game(&Memory::default());
    let made = maker.theirs(|i, id| match (id, i % 9) {
        (0x02, 0) => None,
        (0x02, 3 | 6) => Some("StadiumTrenchMain"),
        (0x02, _) => Some("StadiumRoadDirt"),
        _ => None,
    });
    drop(maker);
    let mut a = with_game(&Memory::default());
    a.add_theirs("x.Challenge.Gbx", &made.file());
    a.press("Open what fits");
    a.rest();
    let all = a.gaps_left();
    a.press("Show the first gap");
    a.rest();
    let (mut with_others, mut some_of) = (0, 0);
    for i in 1..=all {
        a.says(&format!("Gap {i} of {all}:"));
        if let Some(put) = button(&a, "Put plain road here") {
            let before = match put.contains("the gap before it") {
                true => 1,
                false => number(&put).unwrap_or(0),
            };
            with_others += usize::from(before > 0);
            a.press(&put);
            a.rest();
            assert_eq!(a.gaps_left(), all - before - 1, "gap {i}: {put}");
            a.press("Undo");
            a.rest();
        }
        if let Some(same) = button(&a, "In ").filter(|t| t.ends_with(" places")) {
            let n = number(&same).expect("how many");
            some_of += usize::from(!same.contains("all"));
            a.press(&same);
            a.rest();
            assert_eq!(a.gaps_left(), all - n, "gap {i}: {same}");
            a.press("Undo");
            a.rest();
        }
        a.press("Next gap");
        a.rest();
    }
    assert!(with_others > 2 && some_of > 0, "{with_others} {some_of}");
}

/// Whoever wants a gap as it is, is not asked about it again: neither by the line, nor by the mark, and the track is ready when no other is left.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_gap_can_be_left_open() {
    let mut a = with_game(&Memory::default());
    let mut beside = Made::default();
    for x in [14, 16] {
        let dirt = ("StadiumRoadDirt".to_owned(), 0, [x, 1, 7], 0);
        beside.blocks.push(dirt);
    }
    a.add_theirs("x.Challenge.Gbx", &beside.file());
    a.press("Open what fits");
    a.rest();
    assert!(!a.w.text.contains("Your track is ready."));
    a.press("Show the first gap");
    a.rest();
    a.press("Leave it open");
    a.rest();
    a.says("Gap 1 of 1:");
    a.press("Leave it open");
    a.rest();
    a.says("2 gaps are left open.");
    a.says("Your track is ready.");
    assert_eq!(a.gaps_left(), 2, "nothing was put there");
    a.press("Show them again");
    a.rest();
    a.says("2 gaps:");
    assert!(!a.w.text.contains("Your track is ready."));
}

/// A road from the start to the finish is ready, but not as long as something is missing beside it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_with_a_gap_is_not_ready() {
    let mut beside = Made::default();
    let dirt = ("StadiumRoadDirt".to_owned(), 0, [14, 1, 7], 0);
    beside.blocks.push(dirt);
    for (made, button, is_ready) in [
        (Made::default(), "Open this track", true),
        (beside, "Open what fits", false),
    ] {
        let mut a = with_game(&Memory::default());
        a.add_theirs("x.Challenge.Gbx", &made.file());
        a.press(button);
        a.rest();
        let says_so = a.w.text.contains("Your track is ready.");
        assert_eq!(says_so, is_ready, "{}", a.w.text);
    }
}

/// Added a second time it is the one that is there, and it can't be given away.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_of_theirs_stays_here() {
    let mut a = with_game(&Memory::default());
    let made = with_gaps(&mut a).0;
    let mut a = with_game(&Memory::default());
    for _ in 0..2 {
        a.add_theirs("x.Challenge.Gbx", &made.file());
        a.press("Open what fits");
        a.rest();
    }
    assert_eq!(a.all_built().len(), 1);
    a.says("You have this track already: \"Hill climb\".");
    let mut all = a.w.places.iter();
    let more = all
        .find(|(t, _)| t.trim() == "More")
        .map(|(t, _)| t.clone());
    a.press(&more.expect("the menu"));
    a.press("Share it");
    a.rest();
    a.says("This track was made out of somebody's track for TrackMania Nations Forever.");
    assert!(!a.sees("Save the file"));
}

/// Two of them, one behind the other, have no room: the first part is what begins at the start.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_that_is_too_large_is_opened_in_parts() {
    let mut a = with_game(&Memory::default());
    let mut made = a.theirs(|_, _| None);
    let one = made.blocks.len();
    let more = made.blocks.clone();
    made.blocks.extend(
        more.into_iter()
            .filter(|b| !b.0.contains("Start"))
            .map(|mut b| {
                b.2[2] += 25;
                b
            }),
    );
    let mut a = with_game(&Memory::default());
    a.add_theirs("x.Challenge.Gbx", &made.file());
    a.says("It is too large for the DS");
    a.says("blocks, from the start");
    a.press("Open this part");
    a.rest();
    let built = a.all_built();
    assert_eq!(built.len(), 1);
    assert!(
        built[0].1 <= one && built[0].1 > one / 2,
        "{built:?} of {one}"
    );
    a.add_theirs("x.Challenge.Gbx", &made.file());
    let second = a.w.places.iter().find(|(t, _)| t.starts_with("2: "));
    let second = second.expect("another part").0.clone();
    a.press(&second);
    a.says("This part has no start. Put one there in the builder.");
    a.press("Open this part");
    a.rest();
    assert_eq!(a.all_built()[1].0, "Hill climb, part 2");
}

/// What can't be opened says why, and nothing out of the file is told.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_no_such_track_is_refused() {
    let mut a = with_game(&Memory::default());
    let locked = Made {
        is_locked: true,
        ..Made::default()
    };
    a.add_theirs("x.Challenge.Gbx", &locked.file());
    a.says("Its author has locked this track with a password");
    assert!(!a.sees("Open what fits") && !a.sees("Open this track"));
    let good = Made::default().file();
    a.add_theirs("x.Challenge.Gbx", &good[..60]);
    a.says("This track can't be opened: it is cut off or damaged");
    assert!(a.all_built().is_empty());
}

/// Without the DS game nobody knows what fits; as soon as it is there the page says it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_page_waits_for_the_game() {
    let mut a = App::new([1280, 800]);
    a.add_theirs("x.Challenge.Gbx", &Made::default().file());
    a.says("Add your DS game, and you can see how much of it there is here");
    a.open(std::path::Path::new(
        &std::env::var_os("TMDS_ROM").expect("TMDS_ROM"),
    ));
    a.rest();
    a.add_theirs("x.Challenge.Gbx", &Made::default().file());
    a.says("4 of 4 blocks fit.");
    a.press("Open this track");
    a.rest();
    assert_eq!(a.all_built().len(), 1);
}
