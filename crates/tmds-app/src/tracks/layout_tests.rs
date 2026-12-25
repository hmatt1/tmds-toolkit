//! Tracks that somebody has built, driven on in the real window. The session knows them by their layout alone, so it makes no difference whether one comes
//! out of a save, out of another slot of another save, or is being built just now (`docs/studio/more-tracks.md` 2).

use std::rc::Rc;
use std::sync::Arc;

use tmds_core::custom::{CustomTrack, PackedTrack};
use tmds_core::save::SaveFile;
use tmds_core::tracks::{CustomSource, Track};

use super::platform::{drive_of, held};
use super::*;
use crate::test_saves::{Image, Packed};
use crate::tracks::saved;

/// A made-up save with this track in one slot.
fn save(slot: usize, p: &Packed) -> Rc<SaveFile> {
    let mut i = Image::default();
    i.save(slot, &p.pack());
    Rc::new(SaveFile::parse(&i.build()).expect("a save"))
}

/// The buttons of the emulator's drive to the finish of a race.
fn rally_finish() -> (String, Vec<(usize, Vec<String>)>) {
    let (name, count, unread, .., steps) = CASES[5];
    let (race, keys) = case_keys(name, unread, steps);
    let mut all = vec![(count - 17, Vec::new())];
    for now in keys {
        match all.last_mut() {
            Some((n, before)) if *before == now => *n += 1,
            _ => all.push((1, now)),
        }
    }
    (tracks_by_code(&race), all)
}

impl Hall {
    /// Drives with these buttons, and then lets go of the wheel. The time and the retries.
    fn drive_with(&mut self, all: &[(usize, Vec<String>)], keep: bool) -> (i64, i64) {
        self.call_person("drive.start", json!({ "skin": 0 }));
        self.wait("the car", |h| h.v.playback.state().drive.wheel().is_some());
        for (n, now) in all {
            self.call_person("drive.hold", held(now));
            self.call_person("drive.step", json!({ "steps": n }));
        }
        let is = self.call("drive.get", json!({}));
        self.call_person("drive.stop", json!({ "keep": keep }));
        self.frames(2);
        let of = |field: &str| is[field].as_i64().unwrap_or(-1);
        (of("finish_time_raw"), of("respawns"))
    }

    /// The ghosts of the open track, and its name for programs.
    fn there(&mut self) -> (Vec<String>, String) {
        let state = self.v.playback.state();
        let race = state.race.as_ref().expect("a race");
        let all = race.ghosts.iter().map(|g| g.key.to_string()).collect();
        (all, race.source.name())
    }

    fn placed(&self, p: &Packed) -> Track {
        let packed = PackedTrack::decode(&p.pack()).expect("a track");
        let super::super::DataState::Ready(data) = &self.v.state else {
            panic!("the tracks are not read");
        };
        let placed = crate::tracks::rom_tests::rom_source().with_views(|_, vfs| {
            let from = CustomSource::PackedFile;
            CustomTrack::load(&data.library, vfs, from, &packed, None, self.v.options)
        });
        placed.expect("the ROM").expect("placed").track
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_layout_is_driven_wherever_it_comes_from() {
    let mut h = rom_hall(None);
    let platform = "pla/practice/0".to_owned();
    let drives = [(platform.clone(), drive_of(&platform)), rally_finish()];
    let mut names = std::collections::BTreeSet::new();
    for (n, (track, buttons)) in drives.iter().enumerate() {
        // As the game's own track, which is compared with the game's code and with the emulator elsewhere.
        h.select(track);
        let want = h.drive_with(buttons, false);
        assert!(want.0 > 0, "{track}: {want:?}");
        let built_in = Arc::clone(&h.v.opened.as_ref().expect("open").track);
        let p = saved(&built_in, "INVENTED");

        // Out of a save. It has no ghosts, and those of the game are not its own.
        h.v.set_save(Some(&save(3, &p)));
        h.select("save/3");
        let (ghosts, name) = h.there();
        assert_eq!(ghosts, Vec::<String>::new(), "{track}");
        assert!(name.starts_with("own/") && names.insert(name.clone()));
        assert_eq!(h.drive_with(buttons, true), want, "{track}");
        let g = format!("g{}", n + 1);
        assert_eq!(h.there(), (vec![g.clone()], name.clone()));

        // The file says how it was driven, and nothing of what the track or its author is called.
        let file = h.file(n as u32 + 1);
        for text in ["INVENTED", "NOBODY"] {
            let found = file.windows(text.len()).any(|w| w == text.as_bytes());
            assert!(!found, "a name is in the file");
        }

        // Another track, and its ghost is not there. Then the same one in another slot of another save, renamed and with other goals.
        h.select("sta/practice/0");
        assert!(!h.there().0.contains(&g));
        let other = Packed {
            times: [40 << 12; 4],
            ..saved(&built_in, "RENAMED")
        };
        h.v.set_save(Some(&save(40, &other)));
        h.select("save/40");
        assert_eq!(h.there(), (vec![g.clone()], name.clone()), "{track}");

        // Being built: in no save and in no list.
        h.select("sta/practice/0");
        let own = Arc::new(h.placed(&p));
        h.v.drive_on(Arc::clone(&own)).expect("can be driven");
        assert_eq!(h.there(), (vec![g.clone()], name.clone()), "{track}");
        assert_eq!(h.drive_with(buttons, false), want, "{track}");

        // One block fewer is another track, and with the block again it is the same.
        let mut less = p.clone();
        less.pieces.pop();
        h.v.drive_on(Arc::new(h.placed(&less)))
            .expect("can be driven");
        let (ghosts, changed) = h.there();
        assert_eq!(ghosts, Vec::<String>::new());
        assert_ne!(changed, name);
        h.v.drive_on(own).expect("can be driven");
        assert_eq!(h.there(), (vec![g], name));

        // Without a start nobody can sit down, and it is said why.
        let start = built_in.placement.start.expect("a start");
        let mut none = p;
        none.pieces.remove(start);
        let e = h.v.drive_on(Arc::new(h.placed(&none)));
        let e = e.expect_err("no start").to_string();
        assert!(e.contains("no start"), "{e}");
        assert!(!h.v.playback.has_race());
    }
    h.no_problems();
}

/// What is said before somebody drives where something is missing, and where nobody can drive.
#[test]
#[ignore = "needs TMDS_ROM"]
fn it_is_said_what_a_track_lacks_for_a_drive() {
    let mut h = rom_hall(None);
    // One with laps, and one without.
    h.select("sta/practice/0");
    let track = Arc::clone(&h.v.opened.as_ref().expect("open").track);
    let whole = saved(&track, "WHOLE");
    let own = |p: Packed, pieces: Vec<[u8; 5]>| Packed { pieces, ..p };
    let with_role = |id: u8, role| {
        track
            .placement
            .pieces
            .iter()
            .any(|p| p.id == id && p.has_role(role))
    };
    use tmds_core::pieces::Role;
    let without = |role| {
        let all = whole.pieces.iter().filter(|p| !with_role(p[0], role));
        own(whole.clone(), all.copied().collect())
    };
    let start = *whole
        .pieces
        .iter()
        .find(|p| with_role(p[0], Role::Start))
        .expect("a start");
    let mut two = whole.clone();
    two.pieces.push([start[0], 0, 1, 0, 1]);
    let multilap = {
        h.select("sta/medium/0");
        let track = Arc::clone(&h.v.opened.as_ref().expect("open").track);
        assert!(track.table.lap_count > 1);
        saved(&track, "ENDLESS")
    };
    let endless = Packed {
        laps: 0,
        ..multilap
    };
    let mut lines = whole.clone();
    let line = |p: &&[u8; 5]| with_role(p[0], Role::Finish);
    let finish = *lines.pieces.iter().find(line).expect("a finish");
    lines.pieces.truncate(61);
    lines.pieces.extend([finish; 65]);
    let mut second = endless.clone();
    second.laps = 2;
    second.pieces.push([finish[0], 0, 1, 0, 1]);
    let cases = [
        (whole.clone(), true, "Nobody has driven here yet."),
        (
            second,
            true,
            "Here a lap ends at the start and at the finish, whichever you cross.",
        ),
        (
            without(Role::Finish),
            true,
            "This track has no finish: you can drive, but not arrive.",
        ),
        (
            endless,
            true,
            "This track is set to 0 laps: you can drive, but not arrive.",
        ),
        (
            two,
            true,
            "This track has more than one start. You begin at the one that comes first in the save.",
        ),
        (
            without(Role::Start),
            false,
            "This track has no start, so there is nowhere to put the car.",
        ),
        (lines, false, "With more than 64 it can't be driven here."),
    ];
    for (p, can_drive, says) in cases {
        h.v.set_save(Some(&save(5, &p)));
        h.v.select("save/5").expect("selects");
        h.frames(3);
        h.says(says);
        assert_eq!(h.v.playback.has_race(), can_drive, "{says}");
        if can_drive {
            h.select("save/5");
            let (time, _) = h.drive_with(&[(400, vec!["a".to_owned()])], true);
            assert_eq!(time, -1, "{says}: there is a time");
            assert_eq!(h.there().0.len(), 1, "{says}: kept without a finish");
            // And it is still said when somebody has driven.
            h.frames(3);
            assert_eq!(
                h.w.text.contains(says),
                !says.starts_with("Nobody"),
                "{says}"
            );
        }
    }
    // The tenth of one kind beside each other: nobody has built that yet.
    let mut track = h.placed(&whole);
    track.placement.pieces[3].dup.outcome = tmds_core::tracks::DupOutcome::Exhausted;
    let e = h.v.drive_on(Arc::new(track)).expect_err("no shape");
    assert!(e.message.contains("More than nine blocks of one kind"));
    h.no_problems();
}

/// Whoever builds drives on a track that is not the open one. What is changed about the open one, its balloons or the time of day, does not put its ground under
/// the car.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_built_track_keeps_its_ground() {
    let mut h = rom_hall(None);
    h.select("ral/practice/0");
    let track = Arc::clone(&h.v.opened.as_ref().expect("open").track);
    let mut p = saved(&track, "MINE");
    p.pieces.pop();
    let own = Arc::new(h.placed(&p));
    let is = own.identity();
    h.v.drive_on(own).expect("can be driven");
    let layout = |h: &Hall, balloon| {
        let build = h.v.grounds().expect("a ground")(balloon).expect("read");
        let world = build().expect("a world");
        let id = world.track.id.as_ref().expect("a track");
        id.layout.fingerprint()
    };
    let open = h.v.selected.expect("a track");
    for balloon in [1, 2, 0] {
        h.v.options.balloon_variant = balloon;
        h.v.place(open, Some(tmds_core::tracks::TimeOfDay::Set));
        assert_eq!(h.v.playback.race().map(|r| r.source), Some(is));
        assert_eq!(Some(layout(&h, balloon)), is.layout, "balloon {balloon}");
    }
    h.call_person("drive.start", json!({}));
    h.wait("the car", |h| h.v.playback.state().drive.wheel().is_some());
    let id = h.ground().track.id.clone().expect("a track");
    assert_eq!(Some(id.layout.fingerprint()), is.layout);
    // The open one again: it gets its own, with the balloons that are chosen now.
    h.call_person("drive.stop", json!({}));
    h.v.open_ghosts();
    h.v.options.balloon_variant = 2;
    h.v.place(open, Some(tmds_core::tracks::TimeOfDay::Day));
    assert_eq!(layout(&h, 2), tmds_core::ghosts::track_layout(&track));
    h.no_problems();
}
