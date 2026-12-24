//! Whom somebody races, who is on the track with them, and what is said of a finish.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::ghosts::Medal;
use tmds_sim::ghost::{FROM_ANOTHER, WENT_BACK};

use crate::made_up::{self, SEEN};
use crate::*;

const ME: Caller = Caller::Person;
const GOLD: GhostKey = GhostKey::Medal(Medal::Gold);
const SILVER: GhostKey = GhostKey::Medal(Medal::Silver);

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(ME, name, params.clone());
    r.unwrap_or_else(|e| panic!("{name} {params}: {e}"))
}

fn session() -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    s.store_finished(true);
    s
}

fn turns(s: &mut Session, n: usize) {
    for _ in 0..n {
        s.advance(1.0 / 144.0, SEEN);
        s.start_jobs();
        while let Some(mut slice) = s.next_slice() {
            slice.go(|| true);
            s.give_back(slice);
        }
    }
}

fn start(s: &mut Session) {
    call(s, "drive.start", json!({}));
    turns(s, 10);
    call(s, "drive.pause", json!({}));
}

/// Its time. `late`: so many steps later than it could be.
fn finish(s: &mut Session, late: i64) -> u32 {
    if s.state().drive.wheel().is_none() {
        start(s);
    }
    made_up::to_the_line(s, late)
}

fn to_the_line(s: &mut Session) -> u32 {
    call(s, "drive.resume", json!({}));
    made_up::on_to_the_line(s, i64::MIN)
}

fn raced(s: &Session) -> Option<GhostKey> {
    s.state().drive.wheel().expect("somebody drives").against
}

fn there(s: &Session) -> Vec<GhostKey> {
    let s = s.state();
    let race = s.race.as_ref().expect("a race");
    race.on(&s.doc).map(|e| e.key).collect()
}

fn source(s: &Session) -> tmds_core::tracks::TrackSource {
    s.state().race.as_ref().expect("a race").source
}

/// A host that knows of this one, and brings it as the best. It is on the track without a tick, as all of them.
fn bring(s: &mut Session, file: &[u8], time: u32) -> u32 {
    let n = s.bring_ghost("Best", file).expect("comes");
    s.tick_brought(n, false);
    let mut whence = BTreeMap::new();
    whence.insert(n, Whence::Mine);
    s.tell_whence(whence, 0);
    let track = source(s);
    s.set_best(
        track,
        Some(Best {
            score: timed(time),
            ghost: Some(n),
        }),
    );
    n
}

/// A finished file of the person's, and its time.
fn a_drive(late: i64) -> (Arc<[u8]>, u32) {
    let mut s = session();
    let time = finish(&mut s, late);
    s.hand_over();
    (Arc::clone(s.take_finished()[0].file()), time)
}

/// Without a best it is gold; a best is raced from the next start on, and only it is on the track. Gold comes along if somebody has ticked it.
#[test]
fn the_best_is_raced_from_the_next_start() {
    let (file, time) = a_drive(0);
    let mut s = session();
    start(&mut s);
    assert_eq!((raced(&s), there(&s)), (Some(GOLD), vec![GOLD]));
    let best = GhostKey::Number(bring(&mut s, &file, time));
    assert_eq!(raced(&s), Some(GOLD), "never in the middle of a drive");
    call(&mut s, "drive.restart", json!({}));
    assert_eq!((raced(&s), there(&s)), (Some(best), vec![best]));
    assert!(!s.state().doc.shown(1), "it is not ticked for that");
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(there(&s), [GOLD], "as it was");
    // Whoever ticks somebody has them there.
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "silver", "shown": true }),
    );
    start(&mut s);
    assert_eq!(there(&s), [SILVER, best]);
    call(&mut s, "drive.stop", json!({}));
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "gold", "shown": false }),
    );
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "gold", "shown": true }),
    );
    start(&mut s);
    assert_eq!(there(&s), [GOLD, SILVER, best]);
}

#[test]
fn it_can_be_gold_or_nobody() {
    let (file, time) = a_drive(0);
    let mut s = session();
    let best = GhostKey::Number(bring(&mut s, &file, time));
    start(&mut s);
    assert_eq!(raced(&s), Some(best));
    // At once, in the middle of a drive.
    s.race_against(Some(Against::Gold));
    assert_eq!((raced(&s), there(&s)), (Some(GOLD), vec![GOLD]));
    s.race_against(Some(Against::Nobody));
    assert_eq!((raced(&s), there(&s)), (None, vec![]));
    call(&mut s, "drive.restart", json!({}));
    assert_eq!((raced(&s), there(&s)), (None, vec![]));
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(there(&s), [GOLD]);
    // It stays for other tracks and other games.
    s.close_game();
    s.open_race(Some(made_up::race()));
    turns(&mut s, 3);
    start(&mut s);
    assert_eq!((s.state().against(), raced(&s)), (Against::Nobody, None));
    s.race_against(Some(Against::MyBest));
    assert_eq!(raced(&s), Some(GOLD), "there is none here");
    // Whoever has gold switched off, and nothing else, has nobody, as before.
    call(&mut s, "drive.stop", json!({}));
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "gold", "shown": false }),
    );
    start(&mut s);
    assert_eq!((raced(&s), there(&s)), (None, vec![]));
    s.race_against(Some(Against::Gold));
    assert_eq!((raced(&s), there(&s)), (Some(GOLD), vec![GOLD]));
}

/// Somebody watches a friend's ghost and presses Drive: that one is raced, whatever is chosen otherwise, but for nobody. Their own is not such a one.
#[test]
fn a_followed_ghost_of_somebody_else_comes_first() {
    let (file, time) = a_drive(0);
    let (other, _) = a_drive(20);
    for choice in [Against::MyBest, Against::Gold] {
        let mut s = session();
        let best = GhostKey::Number(bring(&mut s, &file, time));
        let friend = s.bring_ghost("From a friend", &other).expect("comes");
        s.set_against(choice);
        call(
            &mut s,
            "ghosts.follow",
            json!({ "ghost": format!("g{friend}") }),
        );
        let friend = GhostKey::Number(friend);
        assert_eq!(s.state().followed_rival(), Some(friend));
        start(&mut s);
        assert_eq!(raced(&s), Some(friend));
        assert!(there(&s).contains(&friend));
        call(&mut s, "drive.restart", json!({}));
        assert_eq!(raced(&s), Some(friend));
        // Somebody else is chosen: that counts, also after the next start. And the other way round.
        s.race_against(Some(Against::MyBest));
        call(&mut s, "drive.restart", json!({}));
        assert_eq!(raced(&s), Some(best));
        s.race_against(None);
        assert_eq!(raced(&s), Some(friend));
        s.race_against(Some(Against::Nobody));
        assert_eq!(raced(&s), None);
        s.race_against(None);
        assert_eq!(raced(&s), Some(friend));
        // One's own that is followed is no other one.
        call(&mut s, "drive.stop", json!({}));
        call(&mut s, "ghosts.follow", json!({ "ghost": "g1" }));
        assert_eq!(s.state().followed_rival(), None);
        s.set_against(Against::MyBest);
        start(&mut s);
        assert_eq!(raced(&s), Some(best));
        // Whoever says it with the command means it.
        call(&mut s, "drive.start", json!({ "against": "silver" }));
        turns(&mut s, 5);
        call(&mut s, "drive.restart", json!({}));
        assert_eq!(raced(&s), Some(SILVER));
    }
    // A program's drive is as it was: the followed one, and whoever is switched on.
    let mut s = session();
    bring(&mut s, &file, time);
    s.call(Caller::Connection(1), "drive.start", json!({}))
        .expect("starts");
    turns(&mut s, 5);
    assert_eq!((raced(&s), there(&s)), (Some(GOLD), vec![GOLD]));
}

/// Each line under a finish. What the host learns afterwards changes nothing in it.
#[test]
fn a_finish_is_held_against_the_best_before_it() {
    let mut s = session();
    let track = source(&s);
    let quick = finish(&mut s, 0);
    assert_eq!(s.state().verdict(), None, "nobody has said anything");
    s.set_best(track, None);
    let (first, _) = s.state().verdict().expect("one");
    assert_eq!(first, Verdict::First);
    s.hand_over();
    let is_best = |time_raw: u32| {
        Some(Best {
            score: timed(time_raw),
            ghost: None,
        })
    };
    s.set_best(track, is_best(quick));
    let (still, _) = s.state().verdict().expect("one");
    assert_eq!(still, Verdict::First, "that is this very drive");
    let worth = |s: &mut Session, late: i64| {
        let time = finish(s, late);
        turns(s, 1);
        (s.state().verdict().expect("one").0, time)
    };
    assert_eq!(worth(&mut s, 0), (Verdict::AsGood, quick));
    let (slower, time) = worth(&mut s, 60);
    assert_eq!(slower, Verdict::Worse(timed(quick)));
    s.set_best(track, is_best(time));
    assert_eq!(worth(&mut s, 0).0, Verdict::Better(timed(time)));
    // Another track's best is none of this one.
    s.set_best(
        tmds_core::tracks::TrackSource::parse("des/easy/1").expect("a track"),
        is_best(1),
    );
    finish(&mut s, 0);
    assert_eq!(s.state().verdict(), None);
    // One that was not driven in one go is no best, however fast it is, and that is said.
    s.set_best(track, is_best(time));
    finish(&mut s, 0);
    call(&mut s, "drive.back", json!({ "steps": 200 }));
    assert_eq!(s.state().verdict(), None, "there is no finish any more");
    to_the_line(&mut s);
    assert_eq!(s.state().verdict(), Some((Verdict::Apart(WENT_BACK), None)));
}

#[test]
fn what_goes_on_from_another_drive_is_no_best() {
    let (file, time) = a_drive(0);
    let mut s = session();
    let n = bring(&mut s, &file, time + 500);
    turns(&mut s, 5);
    let from = json!({ "ghost": format!("g{n}"), "at": { "step": 30 } });
    call(&mut s, "drive.take_over", from);
    turns(&mut s, 5);
    assert_eq!(raced(&s), Some(GhostKey::Number(n)));
    to_the_line(&mut s);
    assert_eq!(
        s.state().verdict(),
        Some((Verdict::Apart(FROM_ANOTHER), None))
    );
}

/// The host may only tell of the best when this very drive is stored already: then nothing is said, and not that it is as fast as itself.
#[test]
fn a_drive_is_not_held_against_itself() {
    let mut s = session();
    let track = source(&s);
    let time = finish(&mut s, 0);
    s.hand_over();
    let score = timed(time);
    s.set_best(track, Some(Best { score, ghost: None }));
    s.advance(1.0 / 60.0, SEEN);
    assert_eq!(s.state().verdict(), None);
    // The next one is.
    finish(&mut s, 0);
    assert_eq!(s.state().verdict().map(|v| v.0), Some(Verdict::AsGood));
}

/// A finish on a track that is rated by time.
fn timed(time_raw: u32) -> Score {
    Score {
        time_raw: time_raw.cast_signed(),
        retries: Retries::DontCount,
    }
}
