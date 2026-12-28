use std::collections::BTreeSet;

use tmds_core::ghosts::Medal;

use super::*;
use crate::made_up::{ground, pack, race};
use crate::studio::Report;
use crate::{Change, GhostsSet};

fn session() -> Session {
    let mut s = Session::default();
    s.open_race(Some(race()));
    s
}

fn row(number: u32, finish: Option<i32>, left: Option<f32>, respawns: u16) -> Row {
    Row {
        decisions: number.into(),
        number,
        updates: 1,
        finish_time: finish,
        to_finish_m: left,
        points: 0.0,
        end: 1,
        respawns,
        check: 0,
    }
}

/// Drives all there is to drive, some updates at a time.
fn drive_all(s: &mut Session) {
    let mut turns = 0;
    while let Some(mut p) = s.next_portion() {
        p.go(|| false);
        s.give_portion(p);
        turns += 1;
        assert!(turns < 100_000, "it comes to an end");
    }
}

#[test]
fn the_best_tries_are_known_without_driving() {
    let rows = [
        row(1, None, None, 0),
        row(2, None, Some(80.0), 0),
        row(3, Some(9000), Some(0.0), 0),
        row(4, None, Some(12.0), 0),
        row(5, Some(8000), Some(0.0), 3),
        row(6, Some(9000), Some(0.0), 0),
    ];
    assert_eq!(by_rank(RaceKind::Race, &rows), [4, 2, 5, 3, 1, 0]);
    // There the retries count, and the time only after them.
    assert_eq!(by_rank(RaceKind::Platform, &rows), [2, 5, 4, 3, 1, 0]);
}

/// However many are wanted, the best ones are among them, and the others are from all of the training.
#[test]
fn any_number_of_them_is_a_fair_choice() {
    for n in [1, 2, 3, 49, 50, 51, 64, 1000, 4097] {
        // The later the better, as in a training that goes well.
        let best: Vec<u32> = (0..n).rev().collect();
        let order = in_order(&best);
        assert_eq!(order.iter().collect::<BTreeSet<_>>().len(), n as usize);
        assert_eq!(order.len(), n as usize, "each of them once");
        let first = order.len().min(BEST_FIRST);
        assert_eq!(order[..first], best[..first]);
    }
    let best: Vec<u32> = (0..10_000).rev().collect();
    for some in [300, 1000, 5000] {
        let own = &in_order(&best)[..some];
        assert!(own.contains(&0), "the very first one, too");
        for tenth in 0..10 {
            let of_it = own.iter().filter(|i| **i / 1000 == tenth).count();
            assert!(of_it > some / 20, "{some}: {of_it} of tenth {tenth}");
        }
    }
}

/// Drives all there is to drive as workers would: each portion goes there and comes back as bytes. How many went.
fn drive_all_elsewhere(s: &mut Session) -> usize {
    let mut other: Option<(Portion, Elsewhere)> = None;
    let mut n = 0;
    while let Some(mut p) = s.next_portion() {
        if other.as_ref().is_none_or(|(of, _)| !of.is_of_the_same(&p)) {
            let [pack, world] = p.to_go_elsewhere().expect("it can go");
            let there = Elsewhere::open(&pack, &world).expect("it is the same there");
            other = Some((p.clone(), there));
        }
        let (_, there) = other.as_ref().expect("a worker");
        // Some were begun here.
        if n % 3 == 0 {
            p.go(|| false);
        }
        let mut before = p.tries();
        assert!(p.come_back(&there.drive(&before)) && p.tries().is_empty());
        before.extend(p.done.iter().map(|d| d.0));
        n += 1;
        s.give_portion(p);
    }
    n
}

/// A worker's tries are the same as those that are driven here, to the last bit, and those that are not as in the training are found there as well.
#[test]
fn tries_can_be_driven_elsewhere() {
    let pack = Arc::new(pack(&ground(), 150));
    let [mut here, mut there] = [session(), session()];
    for s in [&mut here, &mut there] {
        s.open_crowd("A training", Arc::clone(&pack))
            .expect("opens");
    }
    drive_all(&mut here);
    assert!(drive_all_elsewhere(&mut there) > SINGLE);
    let [a, b] = [&here, &there].map(|s| &s.state().crowds()[0]);
    assert_eq!((a.count(), b.count().other), (b.count(), 15));
    let ways =
        |c: &Crowd| -> Vec<(u32, Way)> { c.ways().map(|(i, w)| (i, (**w).clone())).collect() };
    assert!(ways(a) == ways(b));
}

/// What comes back is another thing, or only half of it: then the portion is as it was, and is driven here.
#[test]
fn what_comes_back_wrong_is_driven_here() {
    let mut s = session();
    s.open_crowd("A training", Arc::new(pack(&ground(), 80)))
        .expect("opens");
    let mut p = s.next_portion().expect("something to do");
    let [pack_bytes, world] = p.to_go_elsewhere().expect("it can go");
    let there = Elsewhere::open(&pack_bytes, &world).expect("the same");
    let good = there.drive(&p.tries());
    let twice = [&good[..], &good].concat();
    let own = p.tries()[0];
    let another = there.drive(&[if own == 0 { 1 } else { 0 }]);
    for bad in [
        &[][..],
        &good[..good.len() - 1],
        &good[1..],
        &twice,
        &another,
        &[7; 40],
    ] {
        assert!(!p.come_back(bad));
        assert_eq!(p.tries(), [own]);
    }
    // Any byte changed: an answer each time, and never a panic.
    for at in (0..good.len()).step_by(7) {
        let mut bad = good.clone();
        bad[at] ^= 0x55;
        p.clone().come_back(&bad);
    }
    assert!(p.come_back(&good));
    s.give_portion(p);
    drive_all(&mut s);
    assert_eq!(s.state().crowds()[0].count().shown, 72);
    // Numbers that nobody has do no harm there, and a worker never drives on another track, nor on half of one.
    assert!(there.drive(&[80, u32::MAX]).is_empty());
    let other = crate::made_up::other_ground().to_bytes().expect("bytes");
    assert!(Elsewhere::open(&pack_bytes, &other).is_none());
    for n in (0..world.len()).step_by(97) {
        assert!(Elsewhere::open(&pack_bytes, &world[..n]).is_none());
    }
}

#[test]
fn tries_come_in_and_are_counted() {
    let mut s = session();
    let number = s
        .open_crowd("A training", Arc::new(pack(&ground(), 80)))
        .expect("opens");
    let count = |s: &Session| s.state().crowds()[0].count();
    let want = CrowdCount {
        shown: 0,
        coming: 80,
        other: 0,
        no_room: 0,
        all: 80,
    };
    assert_eq!(count(&s), want);
    assert!(s.is_driving_crowds() && s.has_work());
    let end = s.state().end();
    // The first one is there after one portion, and it is the best one.
    let mut p = s.next_portion().expect("something to do");
    assert!(p.go(|| true));
    s.give_portion(p);
    assert_eq!(count(&s).shown, 1);
    let first = s.state().crowds()[0].ways().next().expect("there").0;
    assert_eq!(s.state().crowds()[0].rank(first), 0);

    drive_all(&mut s);
    // Every tenth one is not what the pack says of it, and nobody is left out without a word.
    let want = CrowdCount {
        shown: 72,
        coming: 0,
        other: 8,
        no_room: 0,
        all: 80,
    };
    assert_eq!(count(&s), want);
    assert!(!s.is_driving_crowds() && !s.has_work());
    assert!(s.state().end() <= end + 100.0, "the timeline was known");
    let c = &s.state().crowds()[0];
    for (i, way) in c.ways() {
        // The countdown is not in it, and a car rolls on after the finish.
        let steps = f64::from(c.row(i).updates);
        assert!((steps - 2.0..=steps + 101.0).contains(&way.last()), "{i}");
    }

    s.close_crowd(number);
    assert!(s.state().crowds().is_empty());
}

/// Fewer are forgotten at once, more only have to be driven where they are new, and what comes back late does no harm.
#[test]
fn as_many_as_are_wanted() {
    let mut s = session();
    let pack = Arc::new(pack(&ground(), 60));
    let number = s.open_crowd("A training", pack).expect("opens");
    let late = s.next_portion().expect("something to do");
    s.want_tries(number, 20);
    drive_all(&mut s);
    let count = |s: &Session| s.state().crowds()[0].count();
    // The best one is still in somebody's hands.
    assert_eq!((count(&s).coming, count(&s).all), (1, 60));
    let mut late = late;
    assert!(late.go(|| true));
    s.give_portion(late);
    assert_eq!(count(&s).shown + count(&s).other, 20);

    let before: Vec<Arc<Way>> = ways(&s);
    s.want_tries(number, 60);
    assert_eq!(count(&s).coming, 40);
    drive_all(&mut s);
    let after = ways(&s);
    assert!(
        before
            .iter()
            .all(|w| after.iter().any(|a| Arc::ptr_eq(a, w)))
    );
    assert_eq!((count(&s).shown, count(&s).other), (54, 6));

    // A portion that comes back when its crowd is gone.
    s.close_crowd(number);
    s.open_crowd("Another", Arc::new(crate::made_up::pack(&ground(), 3)))
        .expect("opens");
    let late = s.next_portion().expect("something to do");
    s.open_race(Some(race()));
    s.give_portion(late);
    assert!(s.state().crowds().is_empty());
}

/// A part of the training: only tries from there, and whoever goes back to where they were waits for nothing.
#[test]
fn a_part_of_the_training() {
    let mut s = session();
    let number = s
        .open_crowd("A training", Arc::new(pack(&ground(), 60)))
        .expect("opens");
    assert_eq!(s.state().crowds()[0].part(), [0.0, 1.0]);
    drive_all(&mut s);
    let numbers = |s: &Session| -> Vec<u32> {
        let mut all: Vec<u32> = s.state().crowds()[0].ways().map(|w| w.0).collect();
        all.sort_unstable();
        all
    };
    let before = s.state().crowds()[0].changes();
    s.want_part_of(number, [0.5, 0.75]);
    let c = &s.state().crowds()[0];
    assert!(c.changes() > before);
    assert_eq!(c.count().coming, 0, "all of them have been driven");
    assert_eq!(c.count().all, 60);
    assert!(numbers(&s).iter().all(|i| (30..45).contains(i)));
    assert!(c.shows(31) && !c.shows(29));
    // There is always one.
    for part in [[1.0, 1.0], [0.3, 0.1], [2.0, -1.0]] {
        s.want_part_of(number, part);
        let c = &s.state().crowds()[0];
        assert_eq!(c.chosen.len(), 1, "{part:?}");
    }
    s.want_part_of(number, [0.0, 1.0]);
    assert_eq!(numbers(&s).len(), 54);
}

/// What a colour stands for: the best one is the brightest, the first of the training another one than the last.
#[test]
fn colours_say_something() {
    let mut s = session();
    let number = s
        .open_crowd("A training", Arc::new(pack(&ground(), 60)))
        .expect("opens");
    let bright = |c: [u8; 3]| c.iter().map(|v| u32::from(*v)).sum::<u32>();
    let dress = |s: &mut Session, by| {
        let look = s.state().crowds()[0].look();
        s.dress_crowd(number, CrowdLook { by, ..look });
    };
    dress(&mut s, CrowdBy::Rank);
    let c = &s.state().crowds()[0];
    let of_rank = |rank| {
        (0..60)
            .find(|i| c.rank(*i) == rank)
            .and_then(|i| c.colour(i))
    };
    let of_rank = [0, 30, 59].map(|r| bright(of_rank(r).expect("a colour")));
    assert!(of_rank.is_sorted_by(|a, b| a > b), "{of_rank:?}");
    dress(&mut s, CrowdBy::Training);
    let c = &s.state().crowds()[0];
    assert!(bright(c.colour(0).expect("one")) < bright(c.colour(59).expect("one")));
    for by in CROWD_BY {
        dress(&mut s, by);
        let c = &s.state().crowds()[0];
        assert_eq!(c.colour(5).is_some(), by != CrowdBy::Paint, "{by:?}");
    }
}

/// One of them as an ordinary ghost: the same drive, and it is said that a program drove it.
#[test]
fn a_try_is_kept_as_a_ghost() {
    let mut s = session();
    let who = crate::Caller::Person;
    s.open_crowd("A training", Arc::new(pack(&ground(), 12)))
        .expect("opens");
    drive_all(&mut s);
    let keep = |number: u32| serde_json::json!({ "crowd": 1, "number": number });
    s.call(who, "crowds.keep", keep(4)).expect("keeps it");
    crate::made_up::finish_jobs(&mut s);
    let doc = &s.state().doc;
    assert_eq!(
        doc.name(crate::GhostKey::Number(1)),
        Some("A training, try 4")
    );
    let file = doc.file(1).expect("a file");
    let block = file.block().expect("its buttons");
    assert!(block.driven_by_program());
    let c = &s.state().crowds()[0];
    let row = *c.row(3);
    assert_eq!(
        (row.number, file.time_raw()),
        (4, row.finish_time.map(|t| t as u32))
    );
    let way = c.ways().find(|w| w.0 == 3).expect("it can be seen").1;
    assert_eq!(way.last() as usize + 1, file.records);
    // One that does not come out the same, and one that is not in it.
    for (number, kind) in [(10, Kind::Unavailable), (99, Kind::NotFound)] {
        let e = s.call(who, "crowds.keep", keep(number)).expect_err("no");
        assert_eq!(e.kind, kind);
    }
}

/// Nothing changes if one part of a command is wrong, and the best ones are those of the part that is looked at.
#[test]
fn commands_say_what_is_wrong() {
    let mut s = session();
    let who = crate::Caller::Person;
    let call = |s: &mut Session, name: &str, p| s.call(who, name, p);
    s.open_crowd("A training", Arc::new(pack(&ground(), 40)))
        .expect("opens");
    let before = s.state().crowds()[0].changes();
    for (field, bad) in [
        (
            "most",
            serde_json::json!({ "crowd": 1, "most": 0, "lines": true }),
        ),
        (
            "part",
            serde_json::json!({ "crowd": 1, "part": [0, 1.5], "most": 3 }),
        ),
        (
            "part",
            serde_json::json!({ "crowd": 1, "part": [0.7, 0.2] }),
        ),
    ] {
        let e = call(&mut s, "crowds.set", bad).expect_err("wrong");
        assert_eq!(
            (e.kind, e.message.is_empty()),
            (Kind::Invalid, false),
            "{field}"
        );
        assert_eq!(s.state().crowds()[0].changes(), before);
    }
    let none = call(&mut s, "crowds.set", serde_json::json!({ "crowd": 2 }));
    assert_eq!(none.expect_err("no such one").kind, Kind::NotFound);
    let all = s.state().crowds()[0].best(5);
    assert_eq!(s.state().crowds()[0].rank(all[0].number - 1), 0);
    s.want_part_of(1, [0.5, 1.0]);
    let later = s.state().crowds()[0].best(100);
    assert_eq!(later.len(), 20);
    assert!(later.iter().all(|t| t.number > 20));
    // What is no pack.
    for (bytes, why) in [
        (b"Dear diary".to_vec(), "not_recognised"),
        (
            crate::made_up::pack_file(&ground(), 2)[..200].to_vec(),
            "damaged",
        ),
    ] {
        let from = serde_json::json!({ "from": { "bytes": crate::to_base64(&bytes) } });
        let e = call(&mut s, "crowds.open", from).expect_err("no pack");
        assert_eq!((e.kind, e.why()), (Kind::RefusedFile, Some(why)));
        assert!(!e.message.contains("diary"));
    }
}

fn ways(s: &Session) -> Vec<Arc<Way>> {
    let all = s.state().crowds()[0].ways();
    all.map(|(_, w)| Arc::clone(w)).collect()
}

/// A crowd plays without any ghost, and not beside somebody who drives.
#[test]
fn a_crowd_plays_by_itself() {
    let mut s = session();
    for m in Medal::ALL {
        let hide = GhostsSet {
            shown: Change::To(false),
            ..GhostsSet::of(m)
        };
        s.run(crate::Caller::Person, hide.into()).expect("hides it");
    }
    let play = || crate::PlaybackPlay::of().into();
    let _ = s.run(crate::Caller::Person, play());
    assert!(!s.advance(1.0, Report::default()), "there is nobody");
    s.open_crowd("A training", Arc::new(pack(&ground(), 5)))
        .expect("opens");
    s.run(crate::Caller::Person, play()).expect("plays");
    let seen = Report::default();
    assert!(s.advance(0.1, seen), "while they still come in");
    assert!(s.state().stage.transport.ticks() > 1.0);
}

#[test]
fn another_world_is_not_theirs() {
    let mut s = session();
    let other = crate::made_up::other_ground();
    s.open_crowd("A training", Arc::new(pack(&other, 5)))
        .expect("the track is not known here");
    assert!(s.next_portion().is_none());
    let c = &s.state().crowds()[0];
    assert_eq!(
        c.trouble(),
        Some("These tries were driven on another track.")
    );
    assert_eq!((c.count().coming, c.count().shown), (0, 0));
    assert!(!s.has_work(), "nothing is tried again and again");
    let none = Session::default().open_crowd("A training", Arc::new(pack(&other, 1)));
    assert!(none.is_err(), "no track is open");
}

/// The same tries as from another version of the physics, or as if none came out the same.
fn otherwise(p: &Pack, version: u16, is_same: bool) -> Pack {
    let mut common = p.common().clone();
    common.sim_version = version;
    let mut new = tmds_sim::pack::Writer::new(common).expect("as it was");
    for (i, row) in p.rows().iter().enumerate() {
        let row = Row {
            check: row.check ^ if is_same { 0 } else { 2 },
            ..*row
        };
        new.push(row, p.presses(i)).expect("as it was");
    }
    Pack::read(&new.to_file().expect("a file")).expect("reads")
}

/// Where another version of the physics leads elsewhere nothing can be shown, and that is the reason that is said. What comes out the same is shown, whoever has made it.
#[test]
fn a_training_of_another_version_says_so() {
    let own = pack(&ground(), 20);
    let another = SIM_VERSION + 1;
    for (version, is_same, said) in [
        (another, false, Some(OF_ANOTHER_VERSION)),
        (SIM_VERSION, false, Some(NONE_IS_THE_SAME)),
        (another, true, None),
    ] {
        let mut s = session();
        let pack = otherwise(&own, version, is_same);
        s.open_crowd("A training", Arc::new(pack)).expect("opens");
        assert_eq!(s.state().crowds()[0].trouble(), None, "nobody knows yet");
        drive_all(&mut s);
        let c = &s.state().crowds()[0];
        assert_eq!(c.trouble(), said, "{version} {is_same}");
        assert_eq!(c.is_of_another_version(), version == another);
        assert!(!s.has_work() && !s.is_driving_crowds());
        let shown = s.state().crowds()[0].count().shown;
        assert_eq!(shown > 0, said.is_none(), "{shown}");
    }
}

/// Nothing is driven for one that is switched off, and nobody says that it is.
#[test]
fn a_training_that_is_off_is_not_driven() {
    let mut s = session();
    let number = s
        .open_crowd("A training", Arc::new(pack(&ground(), 30)))
        .expect("opens");
    let coming = |s: &Session| s.state().crowds()[0].count().coming;
    assert_eq!(coming(&s), 30);
    s.show_crowd(number, false);
    assert_eq!(coming(&s), 0);
    assert!(s.next_portion().is_none());
    s.show_crowd(number, true);
    assert_eq!(coming(&s), 30, "it goes on where it was");
}

/// Memory for some of them: the best ones have it, and it is said how many have not.
#[test]
fn what_has_no_room_is_counted() {
    let mut s = session();
    let number = s
        .open_crowd("A training", Arc::new(pack(&ground(), 40)))
        .expect("opens");
    let all = s.state().crowds()[0].memory();
    let c = s.crowd_mut(number).expect("it");
    c.choose(all / 2);
    let count = c.count();
    assert!((5..35).contains(&count.coming), "{count:?}");
    assert_eq!(count.coming + count.no_room, 40);
    assert!(c.memory() <= all / 2);
    c.set_part([0.0, 0.25]);
    c.choose(all);
    assert_eq!(c.count().no_room, 0, "those that nobody wants need none");
    c.choose(0);
    assert_eq!((c.count().coming, c.count().no_room), (0, 10));
    assert!(!s.has_work());
}

/// A video of a crowd has all of it, also what was still in somebody's hands.
#[test]
fn a_video_has_them_all() {
    let mut s = session();
    s.open_crowd("A training", Arc::new(pack(&ground(), 30)))
        .expect("opens");
    for _ in 0..5 {
        let mut p = s.next_portion().expect("something to do");
        p.go(|| true);
        s.give_portion(p);
    }
    let _out = s.next_portion();
    let mut film = s.for_film(false).expect("a race");
    drive_all(&mut film);
    assert_eq!(film.state().crowds()[0].count().shown, 27);
    assert_eq!(
        film.state().end(),
        film.state().crowds()[0].end().unwrap_or(0.0).max(450.0)
    );
}
