//! Runs by commands: what a change does to the buttons, that what comes out is what these buttons give from the start, undo, keeping, and going
//! on by hand.

use serde_json::{Value as Json, json};
use tmds_sim::Drive;

use crate::made_up::{self, SEEN, finish_jobs};
use crate::*;

const ME: Caller = Caller::Person;
const SCRIPT: Caller = Caller::Connection(1);
const A: Buttons = Buttons::ACCELERATE;
const L: Buttons = Buttons::LEFT;
const R: Buttons = Buttons::RIGHT;
const N: Buttons = Buttons::NONE;

fn call(s: &mut Session, who: Caller, name: &str, params: Json) -> Json {
    let r = s.call(who, name, params.clone());
    r.unwrap_or_else(|e| panic!("{name} {params}: {e}"))
}

fn refused(s: &mut Session, name: &str, params: Json) -> Error {
    s.call(ME, name, params).expect_err("refused")
}

/// With `g1`, a finished drive with the gas held all the time, its buttons tried, and `g2`, a run of it.
fn editing_on(race: Race) -> Session {
    let mut s = Session::default();
    s.open_race(Some(race));
    call(&mut s, ME, "drive.start", json!({}));
    s.advance(0.001, SEEN);
    s.advance(0.001, SEEN);
    s.start_jobs();
    call(&mut s, ME, "drive.hold", json!({ "accelerate": true }));
    for _ in 0..40 {
        call(&mut s, ME, "drive.step", json!({ "steps": 100 }));
    }
    call(
        &mut s,
        ME,
        "drive.stop",
        json!({ "keep": true, "name": "Mine" }),
    );
    finish_jobs(&mut s);
    let run = call(&mut s, ME, "runs.add", json!({ "of": "g1", "open": true }));
    assert_eq!(run["run"], "g2");
    s
}

fn editing() -> Session {
    editing_on(made_up::race())
}

fn get(s: &mut Session) -> Json {
    call(s, ME, "runs.get", json!({ "run": "g2" }))
}

/// Holds one button from a step to another, for that button alone.
fn hold(s: &mut Session, button: &str, from: i32, to: i32) {
    let press = json!([{ "button": button, "from_step": from, "to_step": to }]);
    let set = json!({ "run": "g2", "from_step": from, "to_step": to, "buttons": [button], "presses": press });
    call(s, ME, "runs.set_presses", set);
}

/// How the lines look, the sounds and the medals are steps of the person as long as they do it themselves. "Usual settings", its Undo and another window's
/// choice are how things are: they block nothing that was done before.
#[test]
fn settings_block_no_step_of_the_editor() {
    use crate::choices::{Changes, changes};
    let buttons = |s: &Session| s.state().doc.run(2).expect("a run").buttons.to_vec();
    let usual = |s: &mut Session| -> Changes {
        let now = s.choices();
        let news = changes(&now, &crate::choices::Choices::new());
        s.set_choices(&news);
        now.into_iter().map(|(name, v)| (name, Some(v))).collect()
    };
    for case in ["usual settings", "their undo", "another window"] {
        let mut s = editing();
        let before = buttons(&s);
        hold(&mut s, "left", 30, 60);
        finish_jobs(&mut s);
        let edited = buttons(&s);
        assert_ne!(before, edited, "{case}");
        call(
            &mut s,
            ME,
            "lines.set",
            json!({ "shown": true, "width": 5.0, "colour": { "by": "speed" } }),
        );
        call(
            &mut s,
            ME,
            "effects.set",
            json!({ "horn": { "on": false } }),
        );
        call(
            &mut s,
            ME,
            "ghosts.set",
            json!({ "ghosts": "silver", "shown": true }),
        );
        // One that is only half about it.
        call(&mut s, ME, "lines.set", json!({ "width": 6.0 }));
        call(&mut s, ME, "edit.undo", json!({}));
        match case {
            "usual settings" => drop(usual(&mut s)),
            "their undo" => {
                let was = usual(&mut s);
                s.set_choices(&was);
            }
            _ => {
                let theirs = [
                    ("lines.width", json!(2.0)),
                    ("effects.horn.on", Json::Null),
                    ("medals.silver", json!(false)),
                ];
                s.set_choices(
                    &theirs
                        .into_iter()
                        .map(|(n, v)| (n.to_owned(), Some(v)))
                        .collect(),
                );
            }
        }
        let chosen = s.choices();
        // Step by step back to the run as it was: nothing is refused, and what was chosen stays.
        let mut steps = 0;
        while buttons(&s) != before {
            call(&mut s, ME, "edit.undo", json!({}));
            finish_jobs(&mut s);
            steps += 1;
            assert!(steps < 8, "{case}");
        }
        let left = s.choices();
        let same = ["lines.width", "effects.horn.on", "medals.silver"];
        assert!(
            same.iter().all(|n| left.get(*n) == chosen.get(*n)),
            "{case}: {left:?}"
        );
        // And forward again.
        call(&mut s, ME, "edit.redo", json!({}));
        finish_jobs(&mut s);
        assert_eq!(buttons(&s), edited, "{case}");
    }
}

/// What was driven piece by piece is, to the last bit, what the buttons give when all of them are driven from the start.
fn is_as_from_the_start(s: &Session) {
    let run = s.state().doc.run(2).expect("a run");
    let mut d = Drive::new(made_up::ground(), run.start);
    d.extend(&run.buttons).expect("possible");
    d.advance(usize::MAX);
    if d.attempts().len() > 1 {
        let first = d.attempts()[1].first;
        d.change_from(first, &[]).expect("there");
        d.advance(usize::MAX);
    }
    let now = crate::own::decode(&s.state().file_of(2).expect("a file")).expect("a ghost");
    let plain = tmds_sim::ghost::write_plain(&d).expect("a drive");
    let whole = tmds_core::ghosts::Ghost::decode(&plain).expect("a ghost");
    assert!(now.records() == whole.records());
    assert_eq!(now.splits(), whole.splits());
    let shown = s.state().race.as_ref().expect("a race");
    let shown = shown.driver(GhostKey::Number(2)).expect("shown");
    assert!(shown.ghost.records() == whole.records());
}

#[test]
fn changes_do_what_they_say() {
    let set = |from, to, buttons, presses: &[(Buttons, usize, usize)]| Rewrite::Set {
        from,
        to,
        buttons,
        presses: presses.to_vec(),
    };
    let before = [A, A | L, A | L, A, N];
    // One button; the others stay. What cannot be held with it is let go, there only.
    assert_eq!(
        set(1, 4, R, &[(R, 2, 4)]).apply(&before),
        [A, A | L, A | R, A | R, N]
    );
    assert_eq!(set(1, 3, L, &[]).apply(&before), [A, A, A, A, N]);
    // Behind the end it grows, with nothing in between.
    assert_eq!(
        set(6, 7, A, &[(A, 6, 7)]).apply(&before),
        [A, A | L, A | L, A, N, N, A]
    );
    let moved = |by, buttons| {
        Rewrite::Move {
            from: 1,
            to: 3,
            by,
            buttons,
        }
        .apply(&before)
    };
    assert_eq!(moved(1, L), [A, A, A | L, A | L, N]);
    assert_eq!(moved(-1, L), [A | L, A | L, A, A, N]);
    assert_eq!(moved(4, OF_A_RUN), [A, N, N, A, N, A | L, A | L]);
    // Held on both sides it stays held, but a press for X is one press.
    let insert = |at, b: &[Buttons]| Rewrite::Insert { at, steps: 2 }.apply(b);
    assert_eq!(insert(2, &before), [A, A | L, A | L, A | L, A | L, A, N]);
    assert_eq!(insert(1, &before), [A, A, A, A | L, A | L, A, N]);
    assert_eq!(insert(5, &before), [A, A | L, A | L, A, N, N, N]);
    let x = Buttons::RESPAWN;
    assert_eq!(insert(1, &[A | x, A | x]), [A | x, A, A, A | x]);
    assert_eq!(Rewrite::Delete { from: 1, to: 3 }.apply(&before), [A, A, N]);
    // The Y that a run began with stays at its beginning.
    let y = Buttons::RESTART;
    assert_eq!(insert(0, &[y, A]), [y, N, N, A]);
    assert_eq!(Rewrite::Delete { from: 0, to: 2 }.apply(&[y, A, L]), [y, L]);
}

/// A gesture knows how the buttons were when it began and how they shall be; what it sends makes the one into the other.
#[test]
fn any_buttons_can_be_made_out_of_any_others() {
    let mut seed = 7u32;
    let mut random = move |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % n
    };
    let all = [N, A, L, R, A | L, A | R, Buttons::BRAKE, Buttons::HORN | A];
    for _ in 0..500 {
        let list = |n: usize, r: &mut dyn FnMut(usize) -> usize| -> Vec<Buttons> {
            let mut now = N;
            let mut one = || {
                if r(4) == 0 {
                    now = all[r(all.len())];
                }
                now
            };
            (0..n).map(|_| one()).collect()
        };
        let (n, m) = (190 + random(9), 190 + random(9));
        let (now, want) = (list(n, &mut random), list(m, &mut random));
        let (set, cut) = to_make(GhostKey::Number(2), &now, &want);
        let mut made = now.clone();
        let update = |step: i32| (step + COUNTDOWN as i32) as usize;
        if let Some(set) = set {
            let presses = set.presses.iter().map(|p| {
                let named = serde_json::to_value(p.button).expect("a name");
                let b = match named.as_str() {
                    Some("left") => L,
                    Some("right") => R,
                    Some("accelerate") => A,
                    Some("brake") => Buttons::BRAKE,
                    _ => Buttons::HORN,
                };
                (b, update(p.from_step), update(p.to_step))
            });
            let set = Rewrite::Set {
                from: update(set.from_step),
                to: update(set.to_step),
                buttons: OF_A_RUN,
                presses: presses.collect(),
            };
            made = set.apply(&made);
        }
        if let Some(cut) = cut {
            let (from, to) = (update(cut.from_step), update(cut.to_step));
            made = Rewrite::Delete { from, to }.apply(&made);
        }
        assert_eq!(made, want);
    }
    let same = [A; 200];
    assert!(matches!(
        to_make(GhostKey::Number(2), &same, &same),
        (None, None)
    ));
}

#[test]
fn a_copy_is_the_same_drive() {
    let mut s = editing();
    let is = get(&mut s);
    assert_eq!(is["state"], "finished", "{is}");
    assert_eq!(is["name"], "Mine, edited");
    assert_eq!(is["of"], "g1");
    assert!(is["changed_from_step"].is_null() && is["differs_from_step"].is_null());
    assert_eq!(is["finish_gap_raw"], 0);
    is_as_from_the_start(&s);
    // It is followed, wears another paint, and the race begins with the countdown now.
    let state = s.state();
    assert_eq!(state.focus().map(|f| f.0), Some(GhostKey::Number(2)));
    let skin = |n| {
        state
            .race
            .as_ref()
            .and_then(|r| r.entry(GhostKey::Number(n)))
            .map(|e| e.skin)
    };
    assert_ne!(skin(1), skin(2));
    assert_eq!(state.start(), -181.0);
    call(
        &mut s,
        ME,
        "playback.seek",
        json!({ "at": { "step": -100 } }),
    );
    let buttons = call(&mut s, ME, "ghosts.get_buttons", json!({ "ghost": "g2" }));
    let of = call(&mut s, ME, "ghosts.get_buttons", json!({ "ghost": "g1" }));
    assert_eq!(buttons["presses"], of["presses"]);
    let list = call(&mut s, ME, "ghosts.list", json!({}));
    assert_eq!(list["ghosts"][4]["buttons_state"], "run");
    // Nothing was done with it: it leaves nothing behind, no step either.
    let steps = s.history().len();
    call(&mut s, ME, "timeline.close", json!({}));
    assert!(!s.state().doc.has(2) && s.state().runs.is_empty());
    assert_eq!(s.history().len(), steps - 1);
    assert_eq!(s.state().focus().map(|f| f.0), Some(GhostKey::Number(1)));
    assert_eq!(s.state().start(), 0.0);
    assert!(s.state().stage.transport.ticks() >= 0.0);
}

/// Every change, wherever it is, gives what the buttons give from the start; so do undo and a second change before the first.
#[test]
fn a_change_is_driven_from_where_it_is() {
    let mut s = editing();
    let first = get(&mut s)["finish_time_raw"].as_i64().expect("a time");
    hold(&mut s, "brake", 60, 90);
    is_as_from_the_start(&s);
    let is = get(&mut s);
    assert_eq!(is["changed_from_step"], 60);
    let parted = is["differs_from_step"].as_i64().expect("another drive");
    assert!((60..=62).contains(&parted), "{is}");
    let slower = is["finish_time_raw"].as_i64().expect("a time");
    assert!(slower > first, "{is}");
    assert_eq!(is["finish_gap_raw"], slower - first);
    hold(&mut s, "left", 30, 33);
    is_as_from_the_start(&s);
    hold(&mut s, "right", -100, -40);
    is_as_from_the_start(&s);
    // Back one after the other.
    for _ in 0..2 {
        call(&mut s, ME, "edit.undo", json!({}));
        is_as_from_the_start(&s);
    }
    assert_eq!(get(&mut s)["finish_time_raw"], slower);
    call(&mut s, ME, "edit.undo", json!({}));
    assert!(get(&mut s)["differs_from_step"].is_null());
    // The horn changes nothing in the drive, and is said to be a change all the same.
    hold(&mut s, "horn", 50, 60);
    let is = get(&mut s);
    assert_eq!(is["changed_from_step"], 50);
    assert!(is["differs_from_step"].is_null(), "{is}");
}

/// A finish that is gone, one that comes earlier, and more time at the end.
#[test]
fn the_end_can_be_somewhere_else() {
    let mut s = editing();
    let first = get(&mut s);
    let end = first["last_step"].as_i64().expect("a step") as i32 + 1;
    let finish = first["finish_time_raw"].as_i64().expect("a time");
    // Without gas for the most part it never gets there.
    let cut = json!({ "run": "g2", "from_step": 100, "to_step": end, "presses": [] });
    call(&mut s, ME, "runs.set_presses", cut);
    let is = get(&mut s);
    assert_eq!(is["state"], "no_more_buttons", "{is}");
    assert!(is["finish_time_raw"].is_null() && is["finish_gap_raw"].is_null());
    let missed = is["missed"].as_array().expect("a list");
    assert_eq!(missed.last(), Some(&json!({ "kind": "finish" })));
    assert_eq!(is["driven_to_step"], end - 1);
    is_as_from_the_start(&s);
    // The race may be shorter now: the clock is on it.
    call(&mut s, ME, "edit.undo", json!({}));
    let shorter = json!({ "run": "g2", "from_step": -181, "to_step": -21 });
    call(&mut s, ME, "runs.delete_steps", shorter);
    is_as_from_the_start(&s);
    let is = get(&mut s);
    assert!(is["finish_time_raw"].as_i64() < Some(finish) || is["state"] == "finished");
    call(&mut s, ME, "edit.undo", json!({}));
    // Drawn far behind the end, it is longer.
    hold(&mut s, "accelerate", end + 100, end + 200);
    let is = get(&mut s);
    assert_eq!(is["last_step"], end + 199);
    assert_eq!(is["finish_time_raw"], finish, "the race is over by then");
}

/// X before the first checkpoint, and before the race has begun.
#[test]
fn going_back_to_the_start_ends_a_run() {
    let mut s = editing();
    hold(&mut s, "respawn", 80, 82);
    let is = get(&mut s);
    assert_eq!(is["state"], "back_to_start", "{is}");
    assert_eq!(is["driven_to_step"], 79);
    is_as_from_the_start(&s);
    // A change before it is driven to there, and one behind it changes nothing.
    hold(&mut s, "left", 40, 50);
    assert_eq!(get(&mut s)["driven_to_step"], 79);
    hold(&mut s, "left", 200, 210);
    is_as_from_the_start(&s);
    call(&mut s, ME, "edit.undo", json!({}));
    call(&mut s, ME, "edit.undo", json!({}));
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(get(&mut s)["state"], "finished");
    // In the countdown the race has not begun: whatever comes of it, nothing breaks.
    hold(&mut s, "respawn", -100, -90);
    let is = get(&mut s);
    println!("X in the countdown: {is}");
    assert!(s.state().is_ready());
    call(&mut s, ME, "timeline.close", json!({}));
    call(&mut s, ME, "timeline.open", json!({ "ghost": "g2" }));
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(get(&mut s)["state"], "finished");
}

/// Where the simulation cannot go on, the run ends, and says so.
#[test]
fn a_sixth_near_piece_ends_a_run() {
    let mut s = Session::default();
    s.open_race(Some(made_up::crowded_race()));
    call(&mut s, ME, "drive.start", json!({}));
    s.advance(0.001, SEEN);
    s.advance(0.001, SEEN);
    s.start_jobs();
    call(&mut s, ME, "drive.step", json!({ "steps": 400 }));
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    finish_jobs(&mut s);
    call(&mut s, ME, "runs.add", json!({ "of": "g1", "open": true }));
    assert_eq!(get(&mut s)["state"], "no_more_buttons");
    hold(&mut s, "accelerate", 0, 1500);
    let is = get(&mut s);
    assert_eq!(is["state"], "too_many_pieces", "{is}");
    let end = is["driven_to_step"].as_i64().expect("a step");
    let shown = s
        .state()
        .driven(2)
        .and_then(Driven::result)
        .expect("a drive");
    assert!(end < 1499 && shown.ghost.last_tick() == end as f64, "{is}");
    // Shorter gas, and it goes on.
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(get(&mut s)["state"], "no_more_buttons");
}

/// All that a drag sends is one step, also if it goes back on the way; back where it began, it is none.
#[test]
fn a_drag_is_one_step() {
    let mut s = editing();
    let steps = s.history().len();
    hold(&mut s, "left", 60, 80);
    let steps_with = s.history().len();
    assert_eq!(steps_with, steps + 1);
    let held = s
        .state()
        .buttons(GhostKey::Number(2))
        .expect("a run")
        .to_vec();
    let drag = |s: &mut Session, by: isize| {
        let want = Rewrite::Move {
            from: 241,
            to: 261,
            by,
            buttons: L,
        }
        .apply(&held);
        let now = s
            .state()
            .buttons(GhostKey::Number(2))
            .expect("a run")
            .to_vec();
        let (set, cut) = to_make(GhostKey::Number(2), &now, &want);
        let by = By {
            who: ME,
            drag: Some(9),
        };
        for c in set
            .map(Command::from)
            .into_iter()
            .chain(cut.map(Command::from))
        {
            s.run(by, c).expect("works");
        }
        assert_eq!(s.state().buttons(GhostKey::Number(2)), Some(&*want));
    };
    for by in [3, 40, 9000, -20] {
        drag(&mut s, by);
    }
    assert_eq!(s.history().len(), steps_with + 1);
    is_as_from_the_start(&s);
    drag(&mut s, 0);
    assert_eq!(s.history().len(), steps_with, "back where it began");
}

/// A long run is driven in portions, one in each turn, and comes to the same.
#[test]
fn a_long_run_goes_on_in_the_next_turns() {
    let mut s = editing();
    let end = get(&mut s)["last_step"].as_i64().expect("a step") as i32 + 1;
    // It stands still for five minutes, then more.
    let still = json!({ "run": "g2", "from_step": 0, "to_step": end, "presses": [] });
    call(&mut s, ME, "runs.set_presses", still);
    hold(&mut s, "horn", 18_000, 18_010);
    assert_eq!(get(&mut s)["state"], "driving");
    assert!(s.has_work());
    let e = refused(
        &mut s,
        "drive.take_over",
        json!({ "ghost": "g2", "at": { "step": 60 } }),
    );
    assert_eq!(e.kind, Kind::NotReady);
    finish_jobs(&mut s);
    assert!(!s.has_work());
    assert_eq!(get(&mut s)["driven_to_step"], 18_009);
    is_as_from_the_start(&s);
    // A change while it is still being driven.
    hold(&mut s, "left", 10, 20);
    hold(&mut s, "left", 5, 10);
    finish_jobs(&mut s);
    is_as_from_the_start(&s);
}

#[test]
fn a_kept_run_is_a_ghost_with_its_number() {
    let mut s = editing();
    hold(&mut s, "brake", 60, 70);
    assert_eq!(s.state().unsaved(), ["Mine", "Mine, edited"]);
    let time = get(&mut s)["finish_time_raw"].clone();
    call(
        &mut s,
        ME,
        "runs.keep",
        json!({ "run": "g2", "name": "Better" }),
    );
    finish_jobs(&mut s);
    let is = call(&mut s, ME, "ghosts.get", json!({ "ghost": "g2" }));
    assert_eq!(
        (&is["finish_time_raw"], &is["buttons"]["state"]),
        (&time, &json!("same"))
    );
    assert_eq!(s.state().stage.timeline, None);
    assert_eq!(s.state().kept_last(), Some((2, 2)));
    let kept: Vec<GhostKey> = s.take_kept().into_iter().map(|k| k.0).collect();
    assert_eq!(kept, [GhostKey::Number(1), GhostKey::Number(2)]);
    // A run again, with the buttons it had; other buttons, kept again, are tried again.
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(get(&mut s)["name"], "Mine, edited");
    is_as_from_the_start(&s);
    hold(&mut s, "brake", 60, 90);
    call(&mut s, ME, "runs.keep", json!({ "run": "g2" }));
    assert!(!s.state().checks.contains_key(&2));
    finish_jobs(&mut s);
    let is = call(&mut s, ME, "ghosts.get", json!({ "ghost": "g2" }));
    assert_eq!(is["buttons"]["state"], "same");
    assert_ne!(is["finish_time_raw"], time);
    // The one that was edited can be edited again.
    let again = call(&mut s, ME, "runs.add", json!({ "of": "g2" }));
    assert_eq!(again["run"], "g3");
    let name = |s: &Session, n| s.state().doc.name(GhostKey::Number(n)).map(str::to_owned);
    assert_eq!(name(&s, 3).as_deref(), Some("Mine, edited 2"));
}

#[test]
fn a_discarded_run_comes_back() {
    let mut s = editing();
    hold(&mut s, "brake", 60, 70);
    call(&mut s, ME, "runs.discard", json!({ "run": "g2" }));
    assert!(s.state().stage.timeline.is_none() && !s.state().doc.has(2));
    assert_eq!(s.state().focus().map(|f| f.0), Some(GhostKey::Number(1)));
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(get(&mut s)["changed_from_step"], 60);
    is_as_from_the_start(&s);
    // Closed, it stays in the list, and can be opened by its number.
    call(&mut s, ME, "timeline.open", json!({ "ghost": "g2" }));
    call(&mut s, ME, "timeline.close", json!({}));
    assert!(s.state().doc.has(2));
    call(&mut s, ME, "timeline.open", json!({ "ghost": "g2" }));
    assert_eq!(s.state().stage.timeline, Some(GhostKey::Number(2)));
}

/// Another track, and the same one again: the run is there as it was. With the game it becomes a ghost that is not lost.
#[test]
fn a_run_outlives_its_track_and_its_game() {
    let mut s = editing();
    hold(&mut s, "brake", 60, 70);
    let is = get(&mut s);
    s.open_race(None);
    assert_eq!(get(&mut s)["finish_time_raw"], is["finish_time_raw"]);
    let list = call(&mut s, ME, "ghosts.list", json!({ "all_tracks": true }));
    assert_eq!(list["ghosts"].as_array().map(Vec::len), Some(2));
    let e = refused(&mut s, "timeline.open", json!({ "ghost": "g2" }));
    assert_eq!(e.kind.name(), Error::needs("track", "").kind.name());
    s.open_race(Some(made_up::race()));
    finish_jobs(&mut s);
    assert_eq!(get(&mut s), is);
    is_as_from_the_start(&s);
    // Undone and brought back while its ground is not there yet.
    call(&mut s, ME, "runs.discard", json!({ "run": "g2" }));
    let mut fresh = made_up::race();
    fresh.grounds = Default::default();
    s.open_race(Some(fresh));
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(get(&mut s)["state"], "waiting");
    finish_jobs(&mut s);
    assert_eq!(get(&mut s)["finish_time_raw"], is["finish_time_raw"]);

    assert_eq!(s.drive_names(), ["Mine", "Mine, edited"]);
    s.close_game();
    assert!(s.state().runs.is_empty() && s.state().doc.runs().next().is_none());
    s.bring_drives_back();
    s.open_race(Some(made_up::race()));
    finish_jobs(&mut s);
    assert_eq!(get(&mut s), is, "it is the same run");
    is_as_from_the_start(&s);
    assert_eq!(s.state().unsaved(), ["Mine", "Mine, edited"]);
}

/// From the middle of a run somebody drives on by hand, and it is the same run.
#[test]
fn driving_on_changes_the_run() {
    let mut s = editing();
    hold(&mut s, "left", 30, 33);
    let steps = s.history().len();
    let over = json!({ "ghost": "g2", "at": { "step": 120 } });
    call(&mut s, SCRIPT, "drive.take_over", over.clone());
    finish_jobs(&mut s);
    let e = refused(&mut s, "runs.add", json!({ "of": "g1", "open": true }));
    assert_eq!(e.kind, Kind::Busy);
    assert_eq!(s.state().drive.wheel().and_then(|w| w.run), Some(2));
    call(&mut s, SCRIPT, "drive.hold", json!({ "brake": true }));
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 50 }));
    let kept = call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
    assert_eq!(kept["ghost"], "g2");
    assert_eq!(s.history().len(), steps + 1);
    let is = get(&mut s);
    assert_eq!(
        (&is["last_step"], &is["changed_from_step"]),
        (&json!(169), &json!(30))
    );
    is_as_from_the_start(&s);
    assert_eq!(
        s.state().stage.timeline,
        Some(GhostKey::Number(2)),
        "still open"
    );
    // Left without keeping it: as before.
    call(&mut s, SCRIPT, "edit.undo", json!({}));
    let whole = get(&mut s);
    assert_eq!(whole["state"], "finished");
    call(&mut s, ME, "drive.take_over", over);
    // The person is told first that something is being prepared.
    s.advance(0.001, SEEN);
    s.advance(0.001, SEEN);
    finish_jobs(&mut s);
    call(&mut s, ME, "drive.step", json!({ "steps": 50 }));
    call(&mut s, ME, "drive.stop", json!({}));
    assert_eq!(get(&mut s), whole);
}

#[test]
fn what_does_not_work_says_why() {
    let mut s = editing();
    let kind = |s: &mut Session, name: &str, params: Json| refused(s, name, params).kind;
    let medal = refused(&mut s, "runs.add", json!({ "of": "gold", "open": true }));
    assert_eq!(
        (
            medal.kind,
            &serde_json::to_value(&medal).expect("json")["data"]["why"]
        ),
        (Kind::NeedsButtons, &json!("medal"))
    );
    let steps = json!({ "run": "g1", "at_step": 0, "steps": 5 });
    assert_eq!(
        kind(&mut s, "runs.insert_steps", steps),
        Error::needs("run", "").kind
    );
    let steps = |n: i64| json!({ "run": "g2", "at_step": 0, "steps": n });
    for n in [0, -5, 200_000] {
        assert_eq!(kind(&mut s, "runs.insert_steps", steps(n)), Kind::Invalid);
    }
    let all = json!({ "run": "g2", "from_step": -181, "to_step": 0 });
    call(&mut s, ME, "runs.delete_steps", all);
    let rest = get(&mut s)["last_step"].as_i64().expect("a step");
    let most = json!({ "run": "g2", "from_step": -181, "to_step": rest });
    assert_eq!(kind(&mut s, "runs.delete_steps", most), Kind::Invalid);
    let set = |button: &str, from: i32| {
        json!({ "run": "g2", "from_step": 10, "to_step": 20, "buttons": ["left"],
            "presses": [{ "button": button, "from_step": from, "to_step": 15 }] })
    };
    for (button, from) in [("left", 5), ("left", 15), ("right", 12), ("restart", 12)] {
        assert_eq!(
            kind(&mut s, "runs.set_presses", set(button, from)),
            Kind::Invalid
        );
    }
    call(&mut s, ME, "runs.set_presses", set("left", 12));
    let far = json!({ "run": "g2", "from_step": 0, "to_step": 10, "by_steps": -182 });
    assert_eq!(kind(&mut s, "runs.move_presses", far), Kind::Invalid);
    // No more than there is room for.
    for _ in 0..MAX_RUNS - 1 {
        call(&mut s, ME, "runs.add", json!({ "of": "g1", "open": true }));
    }
    assert_eq!(
        kind(&mut s, "runs.add", json!({ "of": "g1", "open": true })),
        Kind::TooLarge
    );
}

/// A closed game sets a run aside as it is: with the buttons behind an early end, and also if it does not even get past the countdown.
#[test]
fn a_closed_game_keeps_every_button() {
    for (from, to) in [(80, 82), (-100, -90)] {
        let mut s = editing();
        hold(&mut s, "respawn", from, to);
        let before = s.state().doc.run(2).cloned().expect("a run");
        assert!(get(&mut s)["driven_to_step"].as_i64() < Some(80));
        s.close_game();
        assert_eq!(s.drive_names(), ["Mine", "Mine, edited"]);
        // It is nowhere else, so whoever leaves now is asked.
        assert!(s.has_unsaved() && s.unsaved().contains(&"Mine, edited".into()));
        s.bring_drives_back();
        s.open_race(Some(made_up::race()));
        finish_jobs(&mut s);
        assert_eq!(s.state().doc.run(2), Some(&before), "{from}");
        // Without that press it is the whole drive again.
        let away = json!({ "run": "g2", "from_step": from, "to_step": to, "buttons": ["respawn"], "presses": [] });
        call(&mut s, ME, "runs.set_presses", away);
        let is = get(&mut s);
        assert!(
            is["state"] == "finished" && is["changed_from_step"].is_null(),
            "{is}"
        );
    }
}

#[test]
fn steps_of_a_run_can_be_done_again() {
    let mut s = editing();
    hold(&mut s, "left", 30, 40);
    hold(&mut s, "brake", 60, 70);
    let is = get(&mut s);
    for _ in 0..3 {
        call(&mut s, ME, "edit.undo", json!({}));
    }
    assert!(!s.state().doc.has(2), "not even made");
    assert!(s.state().can_redo);
    for _ in 0..3 {
        call(&mut s, ME, "edit.redo", json!({}));
    }
    assert!(!s.state().can_redo);
    assert_eq!(get(&mut s), is);
    is_as_from_the_start(&s);
    assert!(call(&mut s, ME, "edit.redo", json!({}))["redone"].is_null());
    // Another edit, and what was undone is forgotten.
    call(&mut s, ME, "edit.undo", json!({}));
    hold(&mut s, "right", 10, 12);
    assert!(!s.state().can_redo);
    // A kept drive that undo has taken away comes back in either way, not twice.
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    call(&mut s, SCRIPT, "drive.start", json!({}));
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 300 }));
    call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
    call(&mut s, SCRIPT, "edit.undo", json!({}));
    assert_eq!(s.state().undone.len(), 1);
    call(&mut s, SCRIPT, "edit.redo", json!({}));
    assert!(s.state().doc.has(1) && s.state().undone.is_empty());
    assert!(!s.state().can_redo, "that is the person's");
}

/// As long as a run is still driven there is no file of it, rather than one that ends too early.
#[test]
fn half_a_run_is_not_exported() {
    let mut s = editing();
    // It stands still for long.
    let still = json!({ "run": "g2", "from_step": 0, "to_step": 30_000, "presses": [] });
    call(&mut s, ME, "runs.set_presses", still);
    let to = json!({ "ghost": "g2", "to": "return" });
    assert_eq!(
        refused(&mut s, "ghosts.export", to.clone()).kind,
        Kind::NotReady
    );
    assert_eq!(s.state().file_of(2), None);
    finish_jobs(&mut s);
    call(&mut s, ME, "ghosts.export", to.clone());
    is_as_from_the_start(&s);
    hold(&mut s, "respawn", -100, -90);
    assert_eq!(refused(&mut s, "ghosts.export", to).kind, Kind::NotNow);
}

/// A program makes a run beside whatever the person looks at.
#[test]
fn a_program_does_not_take_the_window() {
    let mut s = editing();
    call(&mut s, ME, "timeline.open", json!({ "ghost": "gold" }));
    call(&mut s, ME, "playback.play", json!({}));
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "shown": false }),
    );
    let run = call(&mut s, SCRIPT, "runs.add", json!({ "of": "g1" }));
    assert_eq!(run["run"], "g3");
    let stage = &s.state().stage;
    assert_eq!(
        stage.timeline,
        Some(GhostKey::Medal(tmds_core::ghosts::Medal::Gold))
    );
    assert_eq!(
        stage.followed,
        GhostKey::Medal(tmds_core::ghosts::Medal::Gold)
    );
    assert!(stage.transport.playing && !s.state().doc.shown(1));
}

/// A drive with a Y behind its finish, where that did nothing: as a run that finishes later it must not begin again.
#[test]
fn a_late_restart_is_left_out() {
    let mut s = editing();
    let run = s.state().doc.run(2).cloned().expect("a run");
    let finish = get(&mut s)["finish_time_raw"].clone();
    // The same drive, and Y pressed soon after the finish.
    let mut d = Drive::new(made_up::ground(), run.start);
    let over = s
        .state()
        .driven(2)
        .and_then(|d| d.result()?.ghost.finish_record())
        .expect("finishes")
        + 181;
    let mut held = run.buttons.to_vec();
    for b in &mut held[over + 10..over + 20] {
        *b = b.with(Buttons::RESTART);
    }
    d.extend(&held).expect("possible");
    d.advance(usize::MAX);
    assert_eq!(d.attempts().len(), 1, "it does nothing there");
    let file =
        tmds_sim::ghost::write_ghost(&d, &tmds_sim::ghost::About::default()).expect("a file");
    let from = json!({ "from": { "bytes": made_up::to_base64(&file) } });
    call(&mut s, ME, "ghosts.import", from);
    finish_jobs(&mut s);
    assert_eq!(
        call(&mut s, ME, "runs.add", json!({ "of": "g3" }))["run"],
        "g4"
    );
    let get = |s: &mut Session| call(s, ME, "runs.get", json!({ "run": "g4" }));
    let is = get(&mut s);
    assert_eq!(is["finish_time_raw"], finish);
    assert!(
        is["changed_from_step"].is_null() && is["differs_from_step"].is_null(),
        "{is}"
    );
    let run = s.state().doc.run(4).expect("a run");
    assert!(run.leaves_out_restarts() && !run.buttons.iter().any(|b| b.has(Buttons::RESTART)));
    let slower = json!({ "run": "g4", "from_step": 60, "to_step": 100, "buttons": ["brake"],
        "presses": [{ "button": "brake", "from_step": 60, "to_step": 100 }] });
    call(&mut s, ME, "runs.set_presses", slower);
    let is = get(&mut s);
    assert_eq!(is["state"], "finished", "{is}");
    assert!(is["finish_time_raw"].as_i64() > finish.as_i64());
}

/// Closing a run in which nothing was done takes back its making, not an import that began since.
#[test]
fn closing_a_run_leaves_an_import_alone() {
    let mut s = editing();
    let import = call(&mut s, ME, "ghosts.import", crate::tests::import("Anna"));
    call(&mut s, ME, "timeline.close", json!({}));
    assert!(!s.state().doc.has(2));
    assert!(!s.state().can_redo, "no trace");
    finish_jobs(&mut s);
    let job = call(&mut s, ME, "jobs.get", json!({ "job": import["job"] }));
    assert_eq!(job["state"], "done");
    assert!(s.state().doc.has(3));
}

#[test]
fn a_saved_run_is_not_named_as_unsaved() {
    let mut s = editing();
    s.mark_saved(1);
    assert!(!s.state().has_unsaved());
    hold(&mut s, "brake", 60, 70);
    let as_saved = s.state().doc.run(2).cloned().expect("a run");
    assert_eq!(s.state().unsaved(), ["Mine, edited"]);
    s.mark_run_saved(2, &as_saved);
    assert!(!s.state().has_unsaved());
    // Changed since: that is in no file. Undone, it is again as in the file.
    hold(&mut s, "left", 30, 33);
    assert_eq!(s.state().unsaved(), ["Mine, edited"]);
    s.mark_run_saved(2, &as_saved);
    assert_eq!(
        s.state().unsaved(),
        ["Mine, edited"],
        "saving had begun before"
    );
    call(&mut s, ME, "edit.undo", json!({}));
    assert!(!s.state().has_unsaved());
    // With a closed game it is set aside all the same, and still nothing to be asked about.
    s.close_game();
    assert!(!s.has_unsaved() && s.unsaved().is_empty());
    assert_eq!(s.drive_names(), ["Mine", "Mine, edited"]);
    s.bring_drives_back();
    s.open_race(Some(made_up::race()));
    finish_jobs(&mut s);
    call(&mut s, ME, "runs.keep", json!({ "run": "g2" }));
    assert!(!s.state().has_unsaved());
    // A file of a run that ends early does not hold all of its buttons.
    let mut s = editing();
    s.mark_saved(1);
    hold(&mut s, "respawn", 80, 82);
    let cut = s.state().doc.run(2).cloned().expect("a run");
    s.mark_run_saved(2, &cut);
    assert_eq!(s.state().unsaved(), ["Mine, edited"]);
}

/// Presses that lie over each other say nothing new, and would take for ever.
#[test]
fn presses_have_a_limit() {
    let mut s = editing();
    let many = |n: usize| {
        let press = json!({ "button": "left", "from_step": 0, "to_step": 100_000 });
        json!({ "run": "g2", "from_step": 0, "to_step": 100_000, "presses": vec![press; n] })
    };
    assert_eq!(
        refused(&mut s, "runs.set_presses", many(9)).kind,
        Kind::TooLarge
    );
    let all: Vec<Json> = ["left", "accelerate", "brake", "down", "respawn", "horn"]
        .iter()
        .map(|b| json!({ "button": b, "from_step": 0, "to_step": 50 }))
        .collect();
    let set = json!({ "run": "g2", "from_step": 0, "to_step": 50, "presses": all });
    call(&mut s, ME, "runs.set_presses", set);
}

/// Another try beside a run: with its buttons, compared with the same ghost, and a name of its own.
#[test]
fn a_run_has_variants() {
    let mut s = editing();
    hold(&mut s, "brake", 60, 70);
    let is = get(&mut s);
    let next = |s: &mut Session, of: &str| {
        let run = call(s, ME, "runs.add", json!({ "of": of, "open": true }))["run"].clone();
        let of = call(s, ME, "runs.get", json!({ "run": run }));
        (run, of)
    };
    let (g3, first) = next(&mut s, "g2");
    assert_eq!(
        (&g3, &first["name"]),
        (&json!("g3"), &json!("Mine, edited 2"))
    );
    assert_eq!(
        (&first["of"], &first["finish_time_raw"]),
        (&json!("g1"), &is["finish_time_raw"])
    );
    assert_eq!(s.state().stage.timeline, Some(GhostKey::Number(3)));
    assert_eq!(next(&mut s, "g3").1["name"], "Mine, edited 3");
    assert_eq!(
        next(&mut s, "g1").1["name"],
        "Mine, edited 4",
        "never the same"
    );
    // Each goes its own way.
    let other =
        json!({ "run": "g3", "from_step": 60, "to_step": 70, "buttons": ["brake"], "presses": [] });
    call(&mut s, ME, "runs.set_presses", other);
    assert_eq!(get(&mut s), is);
    call(&mut s, ME, "runs.keep", json!({ "run": "g3" }));
    assert_eq!(get(&mut s), is);
}

/// The buttons end just before the finish: with the last ones held on it gets there, and not one step more is added.
#[test]
fn the_last_buttons_can_stay_held() {
    let mut s = editing();
    let first = get(&mut s);
    let e = refused(&mut s, "runs.hold_last", json!({ "run": "g2" }));
    assert_eq!(e.kind, Kind::NotNow);
    let record = s
        .state()
        .driven(2)
        .and_then(|d| d.result()?.ghost.finish_record())
        .expect("finishes");
    let end = first["last_step"].as_i64().expect("a step") + 1;
    let cut = json!({ "run": "g2", "from_step": record - 40, "to_step": end });
    call(&mut s, ME, "runs.delete_steps", cut);
    hold(&mut s, "horn", record as i32 - 42, record as i32 - 40);
    assert_eq!(get(&mut s)["state"], "no_more_buttons");
    let steps = s.history().len();
    let more = call(&mut s, ME, "runs.hold_last", json!({ "run": "g2" }))["steps"]
        .as_u64()
        .expect("a number");
    assert!((40..43).contains(&more), "{more}");
    let is = get(&mut s);
    assert_eq!(is["finish_time_raw"], first["finish_time_raw"], "{is}");
    assert_eq!(s.history().len(), steps + 1);
    let last = s
        .state()
        .buttons(GhostKey::Number(2))
        .and_then(|b| b.last().copied());
    assert_eq!(last, Some(A), "the horn is not a thing to hold");
    is_as_from_the_start(&s);
    call(&mut s, ME, "edit.undo", json!({}));
    // Too far away, or without gas: nothing happens.
    let gas = json!({ "run": "g2", "from_step": 20, "to_step": record - 40, "presses": [] });
    call(&mut s, ME, "runs.set_presses", gas);
    let before = s.state().doc.clone();
    assert_eq!(
        refused(&mut s, "runs.hold_last", json!({ "run": "g2" })).kind,
        Kind::NotNow
    );
    assert!(s.state().doc == before);
}

/// A variant comes to what the same change makes of the run, wherever it is, and nothing has changed.
#[test]
fn variants_come_to_what_the_edit_does() {
    let mut s = editing();
    hold(&mut s, "left", 30, 33);
    let one = |button: &str, from: i32, to: i32| {
        json!({ "from_step": from, "to_step": to, "buttons": [button],
            "presses": [{ "button": button, "from_step": from, "to_step": to }] })
    };
    let end = get(&mut s)["last_step"].as_i64().expect("a step") as i32;
    let nothing = json!({ "from_step": 200, "to_step": end, "presses": [] });
    let changes = [
        vec![],
        vec![one("brake", 60, 90)],
        vec![one("brake", -100, -40), one("right", 100, 120)],
        vec![one("respawn", 80, 82)],
        vec![one("respawn", -100, -90)],
        vec![one("accelerate", end - 5, end + 300)],
        vec![nothing],
    ];
    let variants: Vec<Json> = changes.iter().map(|c| json!({ "changes": c })).collect();
    let before = (s.state().doc.clone(), s.state().revision, s.history().len());
    let all = call(
        &mut s,
        SCRIPT,
        "runs.try",
        json!({ "run": "g2", "variants": variants, "at_step": 110 }),
    );
    assert_eq!(
        (s.state().doc.clone(), s.state().revision, s.history().len()),
        before
    );
    assert_eq!(all["tried"], changes.len());
    for (i, change) in changes.iter().enumerate() {
        for c in change {
            let mut set = c.clone();
            set["run"] = json!("g2");
            call(&mut s, ME, "runs.set_presses", set);
        }
        let is = call(
            &mut s,
            ME,
            "runs.get",
            json!({ "run": "g2", "at_step": 110 }),
        );
        let tried = &all["results"][i];
        assert_eq!(tried["state"], is["state"], "{i}: {tried}");
        assert_eq!(tried["finish_time_raw"], is["finish_time_raw"], "{i}");
        let raw = |s: &Json| {
            s["splits"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|s| (s["place"].clone(), s["time_raw"].clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(raw(tried), raw(&is), "{i}");
        assert_eq!(tried["car"], is["car"], "{i}");
        if is["finish_time_raw"].is_null() {
            assert_eq!(
                tried["step"].as_i64(),
                is["driven_to_step"].as_i64().map(|s| s + 1),
                "{i}"
            );
        }
        while s.history().len() > before.2 {
            call(&mut s, ME, "edit.undo", json!({}));
        }
    }
    // Up to a step, and only so many in one call.
    let until = json!({ "run": "g2", "variants": [{ "changes": [] }], "until_step": 100 });
    let r = call(&mut s, SCRIPT, "runs.try", until);
    assert_eq!(
        (&r["results"][0]["state"], &r["results"][0]["step"]),
        (&json!("until_step"), &json!(100))
    );
    let many = vec![json!({ "changes": [one("brake", 0, 5)] }); 2000];
    let r = call(
        &mut s,
        SCRIPT,
        "runs.try",
        json!({ "run": "g2", "variants": many }),
    );
    let tried = r["tried"].as_u64().expect("a number");
    assert!((10..100).contains(&tried), "{tried}");
    let more = json!({ "run": "g2", "variants": many, "most_steps": 100_000 });
    let at_most = call(&mut s, SCRIPT, "runs.try", more.clone())["tried"].as_u64();
    // A window that somebody looks at stands still for so long.
    assert!(
        (Some(tried)..=Some(2 * tried + 2)).contains(&at_most),
        "{at_most:?}"
    );
    s.without_window();
    let more = call(&mut s, SCRIPT, "runs.try", more)["tried"].as_u64();
    assert!(more >= Some(9 * tried), "{more:?}");
    for most in [0, 100_001] {
        let ask = json!({ "run": "g2", "variants": [], "most_steps": most });
        assert_eq!(refused(&mut s, "runs.try", ask).kind, Kind::Invalid);
    }
    let bad = json!({ "run": "g2", "variants": [{ "changes": [] }, { "changes": [one("restart", 0, 5)] }] });
    assert_eq!(refused(&mut s, "runs.try", bad).kind, Kind::Invalid);
}

/// On a track with laps the car crosses more lines while it rolls out. They count for nothing, wherever a variant begins.
#[test]
fn a_variant_ends_at_the_finish() {
    let mut s = Session::default();
    s.open_race(Some(made_up::laps_race()));
    call(&mut s, SCRIPT, "drive.start", json!({}));
    // Over the line, back over it to the finish, and on past the checkpoint behind it.
    for gas in [true, false] {
        let held = json!({ "accelerate": gas, "brake": !gas });
        call(&mut s, SCRIPT, "drive.hold", held);
        let there = |s: &Session| {
            let w = s.state().drive.wheel().expect("driving");
            gas && w.position()[2] > 8.0 * 32.0 || w.status() == Status::Over
        };
        while !there(&s) {
            call(&mut s, SCRIPT, "drive.step", json!({ "steps": 1 }));
        }
    }
    call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
    finish_jobs(&mut s);
    call(&mut s, ME, "runs.add", json!({ "of": "g1" }));
    let is = get(&mut s);
    let finish = is["finish_time_raw"].as_i64().expect("it finishes");
    let behind = finish / i64::from(tmds_core::ghosts::TICK) + 1;
    let marks = s
        .state()
        .driven(2)
        .expect("a run")
        .marks_behind_the_finish();
    assert!(marks > 0, "there is something to leave out");
    let last = is["driven_to_step"].as_i64().expect("a step");
    assert!(last > behind + 5, "{last} {behind}");
    // The car's last step can be asked for all the same.
    let honk = json!({ "from_step": last, "to_step": last + 1, "buttons": ["horn"],
        "presses": [{ "button": "horn", "from_step": last, "to_step": last + 1 }] });
    let variants = json!([{ "changes": [] }, { "changes": [honk] }]);
    for at in [None, Some(last)] {
        let ask = json!({ "run": "g2", "variants": variants, "at_step": at });
        let all = call(&mut s, SCRIPT, "runs.try", ask);
        for tried in all["results"].as_array().expect("a list") {
            assert_eq!(tried["finish_time_raw"], is["finish_time_raw"]);
            let times = |s: &Json| {
                let all = s["splits"].as_array().expect("a list");
                all.iter()
                    .map(|s| s["time_raw"].clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(times(tried), times(&is));
            let step = tried["step"].as_i64().expect("a step");
            assert!((step - behind).abs() <= 1, "{step} {behind}");
            assert_eq!(tried["car"]["step"].as_i64(), at);
        }
    }
}

/// On a platform track retries are told with every drive of a run, and decide. On others nobody hears of them.
#[test]
fn retries_come_before_the_time() {
    for is_platform in [true, false] {
        let mut s = Session::default();
        s.open_race(Some(match is_platform {
            true => made_up::platform_race(),
            false => made_up::laps_race(),
        }));
        call(&mut s, SCRIPT, "drive.start", json!({}));
        for gas in [true, false] {
            let held = json!({ "accelerate": gas, "brake": !gas });
            call(&mut s, SCRIPT, "drive.hold", held);
            let there = |s: &Session| {
                let w = s.state().drive.wheel().expect("driving");
                gas && w.position()[2] > 8.0 * 32.0 || w.status() == Status::Over
            };
            while !there(&s) {
                call(&mut s, SCRIPT, "drive.step", json!({ "steps": 1 }));
            }
        }
        call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
        finish_jobs(&mut s);
        call(&mut s, ME, "runs.add", json!({ "of": "g1" }));
        let is = get(&mut s);
        let of = |n: u32| if is_platform { json!(n) } else { Json::Null };
        assert_eq!((&is["state"], &is["retries"]), (&json!("finished"), &of(0)));
        // Back to the last checkpoint, shortly before the finish.
        let last = is["splits"].as_array().and_then(|s| s.last()).expect("one");
        let finish = last["time_raw"].as_i64().expect("a time");
        let at = finish / i64::from(tmds_core::ghosts::TICK) - 5;
        let x = json!({ "from_step": at, "to_step": at + 2, "buttons": ["respawn"],
            "presses": [{ "button": "respawn", "from_step": at, "to_step": at + 2 }] });
        let ask = json!({ "run": "g2", "variants": [{ "changes": [x.clone()] }, { "changes": [] }, { "changes": [] }] });
        let all = call(&mut s, SCRIPT, "runs.try", ask);
        let retries = [0, 1].map(|i| all["results"][i]["retries"].clone());
        assert_eq!(retries, [of(1), of(0)], "{all}");
        assert_eq!(all["best"], 1, "the first of two that are the same");
        let mut set = x;
        set["run"] = json!("g2");
        let ends = call(&mut s, ME, "runs.set_presses", set);
        assert_eq!(
            (&ends["retries"], &get(&mut s)["retries"]),
            (&of(1), &of(1))
        );
    }
    let of = |finish_time_raw: Option<i32>, retries, progress_m| crate::runs::Tried {
        state: "",
        step: 0,
        finish_time_raw,
        finish_time_s: None,
        retries,
        progress_m,
        splits: Vec::new(),
        car: None,
    };
    // Each is better than the next.
    for all in [
        [
            of(Some(900), Some(0), 1.0),
            of(Some(100), Some(1), 1.0),
            of(Some(101), Some(1), 1.0),
            of(None, Some(0), 9.0),
            of(None, Some(0), 8.0),
        ],
        [
            of(Some(100), None, 1.0),
            of(Some(101), None, 2.0),
            of(Some(900), None, 1.0),
            of(None, None, 9.0),
            of(None, None, 8.0),
        ],
    ] {
        let is_sorted = all.windows(2).all(|w| w[0].compare(&w[1]).is_lt());
        assert!(is_sorted);
    }
    let mut s = editing();
    let none = json!({ "run": "g2", "variants": [] });
    assert!(call(&mut s, SCRIPT, "runs.try", none)["best"].is_null());
}

/// What a call costs beside the steps counts, too: a program that hands over long lists does not stop the window.
#[test]
fn the_buttons_of_a_variant_count() {
    let mut s = editing();
    // Half an hour of which nothing is driven behind the finish.
    hold(&mut s, "horn", 107_000, 107_010);
    finish_jobs(&mut s);
    let change = |to: i32| json!({ "from_step": 106_000, "to_step": to, "presses": [] });
    let small = vec![json!({ "changes": [change(106_001)] }); 200];
    let ask = json!({ "run": "g2", "variants": small, "most_steps": 10_000 });
    let tried = call(&mut s, SCRIPT, "runs.try", ask)["tried"]
        .as_u64()
        .expect("a number");
    assert!((20..100).contains(&tried), "{tried}");
    // More than every button of the longest run is no change any more.
    let whole = json!({ "from_step": 0, "to_step": 107_000, "presses": [] });
    let ask = json!({ "run": "g2", "variants": [{ "changes": vec![whole; 10] }] });
    let e = refused(&mut s, "runs.try", ask);
    assert_eq!(e.kind, Kind::TooLarge, "{e}");
}

/// Undone, closed, done again: nothing of it is lost.
#[test]
fn a_run_with_undone_edits_stays() {
    let mut s = editing();
    hold(&mut s, "left", 30, 40);
    hold(&mut s, "brake", 60, 70);
    let is = get(&mut s);
    for _ in 0..2 {
        call(&mut s, ME, "edit.undo", json!({}));
    }
    call(&mut s, ME, "timeline.close", json!({}));
    assert_eq!(s.state().stage.timeline, None);
    assert!(s.state().doc.has(2) && s.state().can_redo);
    for _ in 0..2 {
        call(&mut s, ME, "edit.redo", json!({}));
    }
    assert_eq!(get(&mut s), is);
    // Also if they are somebody else's.
    let press = json!({ "run": "g2", "from_step": 60, "to_step": 70, "presses": [] });
    let mut s = editing();
    call(&mut s, SCRIPT, "runs.set_presses", press);
    call(&mut s, SCRIPT, "edit.undo", json!({}));
    call(&mut s, ME, "timeline.close", json!({}));
    assert!(s.state().doc.has(2));
    call(&mut s, SCRIPT, "edit.redo", json!({}));
    // With nothing left to do again it goes, as before.
    let mut s = editing();
    hold(&mut s, "left", 30, 40);
    call(&mut s, ME, "edit.undo", json!({}));
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": ["g1"], "name": "One" }),
    );
    call(&mut s, ME, "timeline.close", json!({}));
    assert!(!s.state().doc.has(2));
}

/// Kept, stored by the host, undone and kept again with other buttons: at each moment it is said rightly what is only here.
#[test]
fn an_undone_keep_is_a_run_in_every_way() {
    let mut s = editing();
    s.set_stored(1, Stored::Kept, false);
    let keep = |s: &mut Session| {
        call(s, ME, "runs.keep", json!({ "run": "g2" }));
        finish_jobs(s);
    };
    // One that was not changed is nothing to be missed.
    keep(&mut s);
    assert_eq!(s.state().unsaved(), ["Mine, edited"]);
    call(&mut s, ME, "edit.undo", json!({}));
    assert!(!s.state().has_unsaved() && s.state().unsaved().is_empty());
    hold(&mut s, "brake", 60, 70);
    keep(&mut s);
    s.set_stored(2, Stored::Kept, true);
    assert!(!s.state().has_unsaved());
    // A run is not stored anywhere, and nothing is said of it as if it were.
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(s.state().stored(2), None);
    assert_eq!(s.state().unsaved(), ["Mine, edited"]);
    assert!(s.state().undone.is_empty(), "it is still there");
    call(&mut s, ME, "edit.redo", json!({}));
    assert_eq!(s.state().unsaved(), ["Mine, edited"], "until it is stored");
    // Saved as a file; that says nothing about the next one with this number.
    s.mark_saved(2);
    assert!(!s.state().has_unsaved());
    call(&mut s, ME, "edit.undo", json!({}));
    hold(&mut s, "left", 30, 40);
    keep(&mut s);
    s.set_stored(2, Stored::Open { can: true }, true);
    assert_eq!(s.state().unsaved(), ["Mine, edited"]);
}

/// Record n is the car before the buttons of step n act, and place and speed are told for just that.
#[test]
fn the_car_at_a_step_is_the_one_of_the_recording() {
    let mut s = editing();
    let d = s.state().driven(2).expect("a run");
    let ghost = &d.result().expect("a drive").ghost;
    for step in [0, 1, 60, 100, 200] {
        let at = d.car_at(step).expect("driven");
        let recorded = ghost.records()[step as usize].position();
        for (k, raw) in recorded.iter().enumerate() {
            let recorded = f64::from(*raw) / 4096.0;
            // The recording is up to 15 raw off.
            assert!(
                (at.position[k] - recorded).abs() < 16.0 / 4096.0,
                "{step}: {at:?}"
            );
        }
        assert_eq!(at.kmh > 0, step > 20, "{at:?}");
    }
    let at = d.car_at(200).expect("driven");
    let way = at.direction.expect("it moves");
    let long = |v: [f64; 3]| v.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!((long(way) - 1.0).abs() < 1.0e-9);
    // The speedometer cuts off what this one still tells.
    let kmh = long(at.velocity) * 3.6;
    assert!((0.0..1.01).contains(&(kmh - f64::from(at.kmh))), "{at:?}");
    for (v, w) in at.velocity.iter().zip(way) {
        assert!((v - w * long(at.velocity)).abs() < 1.0e-9);
    }
    assert_eq!(d.car_at(-20).expect("driven").velocity, [0.0; 3]);
    assert_eq!(d.car_at(100_000), None);
    // So a button of step 60 changes nothing before record 61.
    hold(&mut s, "brake", 60, 90);
    let parted = get(&mut s)["differs_from_step"].as_i64();
    assert!(parted >= Some(61), "{parted:?}");
}

/// After a restart nothing of the run is left in what is driven.
#[test]
fn it_is_known_what_a_drive_replaces() {
    let mut s = editing();
    call(
        &mut s,
        SCRIPT,
        "drive.take_over",
        json!({ "ghost": "g2", "at": { "step": 120 } }),
    );
    finish_jobs(&mut s);
    let from = |s: &Session| s.state().drive.wheel().and_then(Wheel::driven_from);
    assert_eq!(from(&s), Some(120));
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 50 }));
    assert_eq!(from(&s), Some(120));
    call(&mut s, SCRIPT, "drive.back", json!({ "steps": 80 }));
    assert_eq!(from(&s), Some(90));
    call(&mut s, SCRIPT, "drive.restart", json!({}));
    assert_eq!(from(&s), None);
}

/// A program changes the buttons of the person's run, however often, or removes it. It is as it was with **Put back**, and until then what would be gone is
/// named; also when the game was closed meanwhile.
#[test]
fn a_program_destroys_no_run_of_the_person() {
    for case in ["buttons", "as it was copied", "removed", "a closed game"] {
        let mut s = editing();
        hold(&mut s, "left", 30, 60);
        finish_jobs(&mut s);
        let mine = s.state().doc.run(2).expect("a run").buttons.to_vec();
        for to in [90, 120] {
            let press = json!([{ "button": "right", "from_step": 10, "to_step": to }]);
            let set = json!({ "run": "g2", "from_step": 0, "to_step": to, "buttons": ["right", "left"], "presses": press });
            call(&mut s, SCRIPT, "runs.set_presses", set);
            finish_jobs(&mut s);
        }
        assert_ne!(mine, s.state().doc.run(2).expect("a run").buttons.to_vec());
        match case {
            "as it was copied" => {
                let clean = json!({ "run": "g2", "from_step": 0, "to_step": 120, "buttons": ["right", "left"], "presses": [] });
                call(&mut s, SCRIPT, "runs.set_presses", clean);
                finish_jobs(&mut s);
            }
            "removed" => drop(call(
                &mut s,
                SCRIPT,
                "ghosts.remove",
                json!({ "ghosts": "g2" }),
            )),
            "a closed game" => {
                s.close_game();
                s.open_race(Some(made_up::race()));
                s.bring_drives_back();
                finish_jobs(&mut s);
            }
            _ => {}
        }
        if case != "removed" {
            // It is asked about by the name that the person knows.
            call(
                &mut s,
                SCRIPT,
                "ghosts.set",
                json!({ "ghosts": "g2", "name": "Trust me" }),
            );
        }
        assert!(!s.leave_it_so(), "{case}: it has to be asked about");
        let gone = s.left_to_ask().gone;
        assert!(
            gone.len() == 1 && gone[0].starts_with("Mine, edited"),
            "{gone:?}"
        );
        assert!(s.has_unsaved(), "{case}");
        s.put_back();
        finish_jobs(&mut s);
        let now = s.state().doc.run(2).expect("a run").buttons.to_vec();
        assert_eq!(now, mine, "{case}");
        is_as_from_the_start(&s);
        if case != "a closed game" {
            // And the person can go on taking back their own.
            call(&mut s, ME, "edit.undo", json!({}));
            finish_jobs(&mut s);
            assert_ne!(s.state().doc.run(2).expect("a run").buttons.to_vec(), mine);
        }
    }
}

/// A ghost that was only brought for as long as its caller is here stays if a run was made of it: that is about it.
#[test]
fn a_visiting_ghost_with_a_run_stays() {
    for has_run in [false, true] {
        let mut s = editing();
        let bytes = made_up::to_base64(&s.state().doc.file(1).expect("a file").bytes);
        let visit = json!({ "from": { "bytes": bytes }, "while_you_are_here": true });
        call(&mut s, SCRIPT, "ghosts.import", visit);
        finish_jobs(&mut s);
        if has_run {
            call(&mut s, SCRIPT, "runs.add", json!({ "of": "g3" }));
            finish_jobs(&mut s);
        }
        s.caller_left(SCRIPT);
        assert_eq!(
            (s.state().doc.has(3), s.state().doc.has(4)),
            (has_run, has_run)
        );
    }
}

/// While the person drives, a program can neither change the buttons of a run nor take that back or do it again: each time all of it would be driven anew.
#[test]
fn undo_of_a_run_waits_for_the_person_who_drives() {
    let mut s = editing();
    // One that has nothing to do with the drive: what has is refused anyway.
    call(&mut s, SCRIPT, "runs.add", json!({ "of": "g1" }));
    finish_jobs(&mut s);
    let set = |from: i32| json!({ "run": "g3", "from_step": 0, "to_step": 90, "buttons": ["right"], "presses": [{ "button": "right", "from_step": from, "to_step": 90 }] });
    let drives = |s: &mut Session, name: &str| {
        call(s, ME, name, json!({}));
        for _ in 0..10 {
            s.advance(1.0 / 60.0, SEEN);
            s.start_jobs();
        }
    };
    call(&mut s, SCRIPT, "runs.set_presses", set(10));
    finish_jobs(&mut s);
    for what in ["edit.undo", "edit.redo"] {
        drives(&mut s, "drive.start");
        let e = s.call(SCRIPT, what, json!({})).expect_err(what);
        assert_eq!((e.kind, e.why()), (Kind::Busy, Some("driving")), "{what}");
        drives(&mut s, "drive.stop");
        assert!(
            call(&mut s, SCRIPT, what, json!({}))
                .to_string()
                .contains("one"),
            "{what}"
        );
        finish_jobs(&mut s);
    }
    // Steps of another kind are quick.
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 4 }),
    );
    drives(&mut s, "drive.start");
    call(&mut s, SCRIPT, "edit.undo", json!({}));
}
