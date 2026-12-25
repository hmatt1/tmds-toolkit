//! Tries in the whole app: they are counted over all visits, in the library's list (`docs/studio/hunting.md` 6).

use web_time::Duration;

use super::*;

const A1: &str = "sta/practice/0";

impl App {
    /// As the person says it: over the start with the gas.
    fn begins(&mut self) {
        self.call("drive.restart", json!({ "short": true }));
        self.call("drive.resume", json!({}));
        self.seconds(1.3);
        let studio = self.app.host.studio();
        let step = studio.read().drive.wheel().map(|w| w.step_now());
        assert!(step.is_some_and(|s| s > 0), "{step:?}");
    }

    fn this_try(&self) -> Option<u64> {
        self.app.host.studio().read().this_try()
    }

    /// Whoever is at the wheel leaves it.
    fn leaves(&mut self) {
        self.call("drive.stop", json!({}));
        self.rest();
    }

    /// No card, and no step by a command, which is no try of anybody's.
    fn sits_down(&mut self) {
        self.call("drive.start", json!({}));
        self.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        if self.sees("How to drive") {
            self.press("Start");
        }
        self.turns(3);
    }
}

fn stored(memory: &Memory, track: &str) -> u64 {
    let kept = memory.0.lock().expect("the memory");
    kept.index.as_ref().map_or(0, |i| i.tries(track))
}

fn changes(memory: &Memory) -> usize {
    memory.0.lock().expect("the memory").changes
}

/// They are written when somebody leaves, and there the next time, for each track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn they_are_counted_over_all_visits() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.sits_down();
    let before = changes(&memory);
    for _ in 0..3 {
        a.begins();
    }
    a.says("Try 3");
    assert_eq!((stored(&memory, A1), changes(&memory)), (0, before));
    a.leaves();
    assert_eq!((stored(&memory, A1), changes(&memory)), (3, before + 1));
    // Once, however long it takes.
    a.rest();
    assert_eq!(changes(&memory), before + 1);
    a.track("des/easy/1");
    a.sits_down();
    a.begins();
    assert_eq!(a.this_try(), Some(1));
    a.leaves();
    a.track(A1);
    a.sits_down();
    assert_eq!(a.this_try(), Some(4), "the next one");
    a.begins();
    a.leaves();
    drop(a);
    let mut b = with_game(&memory);
    b.sits_down();
    b.begins();
    assert_eq!(b.this_try(), Some(5));
    b.says("Try 5");
    b.leaves();
    let all = [A1, "des/easy/1", "sta/practice/1"].map(|t| stored(&memory, t));
    assert_eq!(all, [5, 1, 0]);
}

/// Whoever knows the track from another visit has the short countdown at once, also after the page was loaded again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn another_visit_knows_the_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let has_tried = |a: &App| a.app.host.studio().read().has_tried_here();
    assert!(!has_tried(&a));
    a.sits_down();
    a.begins();
    a.leaves();
    drop(a);
    let mut b = with_game(&memory);
    assert!(has_tried(&b));
    b.track("des/easy/1");
    assert!(!has_tried(&b), "but not this one");
}

/// Never in the middle of a bend: a pause has them written, and a restart if they have waited for a minute.
#[test]
#[ignore = "needs TMDS_ROM"]
fn they_are_written_where_nobody_drives() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.sits_down();
    a.begins();
    // The minute is over, but the car drives.
    a.app.desk.tries.at_a_restart = Duration::ZERO;
    a.rest();
    assert_eq!(stored(&memory, A1), 0);
    a.call("drive.restart", json!({ "short": true }));
    a.call("drive.resume", json!({}));
    a.rest();
    assert_eq!(stored(&memory, A1), 1, "at the restart");
    // Not at every one.
    a.app.desk.tries.at_a_restart = Duration::from_secs(60);
    a.begins();
    a.begins();
    a.call("drive.restart", json!({ "short": true }));
    a.rest();
    assert_eq!(stored(&memory, A1), 1);
    a.begins();
    a.call("drive.pause", json!({}));
    a.rest();
    assert_eq!((stored(&memory, A1), a.this_try()), (4, Some(4)));
}

/// Underway they go along with a finished drive that is stored, and after a long time without any of that.
#[test]
#[ignore = "needs TMDS_ROM"]
fn they_are_written_underway() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.sits_down();
    a.begins();
    a.begins();
    a.rest();
    assert_eq!(stored(&memory, A1), 0);
    a.finish(1, 0);
    a.roll_out();
    a.rest();
    assert_eq!((stored(&memory, A1), a.names_kept().len()), (3, 1));
    assert_eq!(a.this_try(), Some(3), "none is counted twice");
    a.begins();
    a.rest();
    assert_eq!(stored(&memory, A1), 3);
    a.app.desk.tries.at_the_latest = Duration::ZERO;
    a.rest();
    assert_eq!((stored(&memory, A1), a.this_try()), (4, Some(4)));
    // The window is closed: what is missing is written to the end.
    a.app.desk.tries.at_the_latest = Duration::from_secs(300);
    a.begins();
    a.turns(2);
    let ctx = a.w.ctx.clone();
    a.app.waits_for_finished(&ctx);
    drop(a);
    assert_eq!(stored(&memory, A1), 5);
}

/// Two windows add up, and each sees what the other has written as soon as it looks at the list.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_windows_count_together() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let mut b = with_game(&memory);
    for w in [&mut a, &mut b] {
        w.sits_down();
        w.begins();
        w.begins();
    }
    a.leaves();
    b.leaves();
    assert_eq!(stored(&memory, A1), 4);
    a.app.desk.library.load();
    a.rest();
    for (w, next) in [(&mut a, 5), (&mut b, 5)] {
        w.sits_down();
        assert_eq!(w.this_try(), Some(next));
    }
}

/// Storage that refuses loses none and counts none twice.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_could_not_be_written_is_written_later() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.sits_down();
    a.begins();
    memory.0.lock().expect("the memory").on_forget = Some(Trouble::Busy);
    a.leaves();
    assert_eq!(stored(&memory, A1), 0);
    assert!(a.app.desk.notices.is_empty(), "nobody is told of that");
    a.sits_down();
    a.begins();
    assert_eq!(a.this_try(), Some(2));
    memory.0.lock().expect("the memory").on_forget = None;
    a.leaves();
    assert_eq!(
        stored(&memory, A1),
        0,
        "not at once, or it would never rest"
    );
    a.app.desk.tries.at_the_latest = Duration::ZERO;
    a.rest();
    assert_eq!(stored(&memory, A1), 2);
}

/// As soon as a drive can be stored again, they are as well, and not only a minute later: the tab may be gone by then.
#[test]
#[ignore = "needs TMDS_ROM"]
fn they_go_along_with_what_can_be_stored_again() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let refuses = |why| {
        let mut kept = memory.0.lock().expect("the memory");
        (kept.on_keep, kept.on_forget) = (why, why);
    };
    a.sits_down();
    refuses(Some(Trouble::Full));
    a.finish(1, 0);
    a.roll_out();
    assert_eq!((stored(&memory, A1), a.names_kept().len()), (0, 0));
    refuses(None);
    a.finish(2, 0);
    a.roll_out();
    assert_eq!((stored(&memory, A1), a.names_kept().len()), (2, 2));
}

/// With the box unticked nothing is written, and the window still counts. "Forget everything" begins anew.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_box_and_forgetting_rule_them() {
    let memory = Memory::default();
    let mut a = without_the_box(&memory);
    a.app.desk.tries.at_the_latest = Duration::ZERO;
    a.sits_down();
    a.begins();
    a.begins();
    a.says("Try 2");
    a.leaves();
    assert_eq!(stored(&memory, A1), 0);
    a.sits_down();
    assert_eq!(a.this_try(), Some(3));
    a.leaves();
    // Ticked before the window is closed: what it has counted is written as well.
    a.app.desk.library.choose(true);
    a.rest();
    assert_eq!(stored(&memory, A1), 2);

    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.sits_down();
    a.begins();
    a.leaves();
    assert_eq!(stored(&memory, A1), 1);
    a.app.host.drives_may_go = true;
    a.app.act(&pages::Act::ForgetEverything, &a.w.ctx);
    a.rest();
    assert_eq!(stored(&memory, A1), 0);
    let session = a.app.host.shell().session();
    assert!(session.state().tries_here().is_empty());
}

/// Whoever wants all of the countdown has said so once: it is so in the next visit, and "Forget everything" takes it back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_whole_countdown_stays() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let short = |a: &App| a.app.host.studio().read().wants_short_countdown();
    assert!(short(&a));
    a.sits_down();
    a.press("Keys");
    a.turns(3);
    a.press("A short countdown after a restart");
    a.rest();
    assert!(!short(&a));
    drop(a);
    let mut b = with_game(&memory);
    assert!(!short(&b));
    b.app.host.drives_may_go = true;
    b.app.act(&pages::Act::ForgetEverything, &b.w.ctx);
    b.rest();
    drop(b);
    assert!(short(&with_game(&memory)));
}
