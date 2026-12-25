//! An example for every command, by area. Each area begins with a session of its own, so that a new command changes nothing in another
//! area's file: whoever adds a group of commands adds a file, and one line to [`areas`].

mod build;
mod camera;
mod crowds;
mod drive;
mod edit;
mod ghosts;
mod lines;
mod own;
mod physics;
mod playback;
mod runs;
mod sound;

use serde_json::{Value as Json, json};
use tmds_core::ghosts::Medal;

use crate::registry::CommandKind;
use crate::tests::started;
use crate::*;

/// A name and parameters for a command, run after the ones before it, and what must be true then. With a `+` before the name it is no example, but
/// what the next one needs.
pub type Example = (&'static str, Json, fn(&Json, &State) -> bool);

/// Examples that build on each other. A race is open, and its three ghosts have been read by the jobs 1 to 3.
pub struct Area {
    /// What is done first, and is no example.
    pub before: Vec<(&'static str, Json)>,
    pub examples: Vec<Example>,
}

fn areas() -> Vec<Area> {
    vec![
        playback::area(),
        camera::area(),
        drive::area(),
        drive::over_area(),
        drive::last_area(),
        ghosts::area(),
        crowds::area(),
        runs::area(),
        lines::area(),
        edit::area(),
        sound::area(),
        physics::area(),
        physics::look_area(),
        build::area(),
        own::area(),
    ]
}

fn run(area: Area, left: &mut Vec<&Spec>) {
    let (mut s, slices) = started();
    for mut w in slices {
        w.go(|| true);
        s.give_back(w);
    }
    let who = Caller::Connection(1);
    s.set_blocks(Some(std::sync::Arc::new(crate::build::made_up::kit())));

    for (name, params) in area.before {
        s.call(who, name, params)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    if s.state().doc.has(1) {
        // Its buttons are tried first.
        made_up::finish_jobs(&mut s);
        made_up::hold_drives(&mut s);
    }
    for (name, params, holds) in area.examples {
        if let Some(name) = name.strip_prefix('+') {
            s.call(who, name, params)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            continue;
        }
        // Theirs alone.
        let persons = ["drive.set_keys", "drive.keep_last", "drive.bring_back"];
        let who = if persons.contains(&name) {
            Caller::Person
        } else {
            who
        };
        let at = left.iter().position(|s| s.name == name);
        let spec = left.remove(at.unwrap_or_else(|| panic!("{name}: twice, or not there")));
        let before = (s.state().doc.clone(), s.state().revision);
        let r = s.call(who, name, params.clone());
        let r = r.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(holds(&r, s.state()), "{name}: {r}");
        if name == "build.place" {
            // Somebody begins another visit, for `build.go_back`.
            s.keep_track_state(1, 60);
        }
        let changed = s.state().doc != before.0;
        match spec.kind {
            CommandKind::Edit => {
                assert!(changed, "{name}: an example should change something");
                let after = s.state().doc.clone();
                s.call(who, "edit.undo", json!({})).expect("undoes");
                assert_eq!(s.state().doc, before.0, "{name}: undone");
                s.call(who, name, params).expect("again");
                let shown = |d: &Document| Medal::ALL.map(|m| d.medal_shown(m));
                assert_eq!(shown(&s.state().doc), shown(&after));
            }
            CommandKind::Query => assert_eq!(s.state().revision, before.1, "{name}"),
            CommandKind::View => assert!(!changed, "{name}: changes the document"),
            // What it makes is a ghost, if anything.
            CommandKind::Undo | CommandKind::Drive | CommandKind::Run => {}
            // Its result comes when the work is done.
            CommandKind::Job => {
                assert!(!changed, "{name}: not at once");
                made_up::finish_jobs(&mut s);
                assert!(
                    s.state().doc != before.0,
                    "{name}: it should make something"
                );
            }
        }
    }
}

#[test]
fn every_command_has_a_working_example_and_documentation() {
    // What the host does has its examples in `tmds-rpc`, where one is.
    let mut left: Vec<&Spec> = commands::specs().filter(|s| !s.of_the_host).collect();
    for area in areas() {
        run(area, &mut left);
    }
    let left: Vec<&str> = left.iter().map(|s| s.name).collect();
    assert!(left.is_empty(), "no example: {left:?}");

    for s in commands::specs() {
        let (group, verb) = s.name.split_once('.').expect("group.verb");
        for part in [group, verb] {
            let plain = part.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            assert!(plain && !part.is_empty() && part != "rpc", "{}", s.name);
        }
        assert!(!verb.contains("toggle"), "{}", s.name);
        let is_text = |t: &str| t.trim().len() > 5 && t.trim_end().ends_with('.');
        assert!(is_text(s.doc), "{}: {:?}", s.name, s.doc);
        for f in s.fields {
            assert!(is_text(f.doc), "{} {}: {:?}", s.name, f.name, f.doc);
        }
    }
}
