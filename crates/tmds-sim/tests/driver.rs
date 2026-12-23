//! Driving live, with made-up clocks and fingers, on the made-up course.

mod made_up;

use std::time::Duration;

use made_up::Rng;
use tmds_core::ghosts::Ghost;
use tmds_core::pieces::Environment;
use tmds_sim::driver::{COUNTDOWN, IN_SECONDS, MOST_PER_TURN, UPDATES};
use tmds_sim::ghost::{self, About, Extra, Verdict};
use tmds_sim::{Buttons, Drive, Driver, PutBack, RunStart, Status, Stop, World};

const A: Buttons = Buttons::ACCELERATE;
const B: Buttons = Buttons::BRAKE;
const L: Buttons = Buttons::LEFT;
const R: Buttons = Buttons::RIGHT;
const X: Buttons = Buttons::RESPAWN;
const Y: Buttons = Buttons::RESTART;
const NONE: Buttons = Buttons::NONE;

fn world() -> World {
    made_up::course(Environment::Stadium)
}

fn going() -> Driver {
    let mut d = Driver::new(world());
    d.resume();
    d
}

/// The buttons of the last updates.
fn last(d: &Driver, n: usize) -> Vec<Buttons> {
    let all = d.drive().buttons();
    all[all.len() - n..].to_vec()
}

fn updates(d: &mut Driver, n: usize) {
    for _ in 0..n {
        d.update().unwrap();
    }
}

#[test]
fn time_becomes_updates_without_drifting() {
    let ms = Duration::from_micros(16_667);
    // 60, 144, 240 and 30 pictures a second, and one that stutters: never more or fewer updates than the time holds.
    let mut rng = Rng(5);
    for rate in [60u64, 144, 240, 30, 0] {
        let mut d = going();
        let (mut nanos, mut count) = (0u128, 0);
        for _ in 0..1500 {
            let step = match rate {
                0 => 1_000_000 + rng.below(45_000_000) as u64,
                r => 1_000_000_000 / r,
            };
            nanos += u128::from(step);
            let turn = d.turn(Duration::from_nanos(step));
            assert_eq!(turn.late, 0);
            count += turn.events().len();
            let due = nanos * u128::from(UPDATES) / (u128::from(IN_SECONDS) * 1_000_000_000);
            if d.status() == Status::Driving {
                assert_eq!(count as u128, due, "{rate}");
            }
        }
        assert_eq!(count, d.drive().progress().driven);
    }
    // 59.83 a second.
    assert_eq!(Driver::updates_in(Duration::from_secs(512)), 30_631);
    assert_eq!(Driver::updates_in(Duration::from_secs(2)), 120);
    // A slow computer: at most three per turn, the rest is late and not left out. Nothing is made up for later.
    let mut d = going();
    let turn = d.turn(Duration::from_millis(200));
    assert_eq!((turn.events().len(), turn.late), (MOST_PER_TURN, 8));
    let turn = d.turn(ms);
    assert!(turn.events().len() <= 2 && turn.late == 0);
    let turn = d.turn(Duration::from_secs(86_400 * 365));
    assert_eq!(turn.events().len(), 3);
    assert_eq!(d.turn(Duration::MAX).late, u32::MAX);
    assert!(d.turn(Duration::ZERO).events().is_empty());
}

#[test]
fn a_press_lasts_at_least_one_update() {
    let mut d = going();
    updates(&mut d, 200);
    d.press(L);
    d.release(L);
    updates(&mut d, 2);
    assert_eq!(last(&d, 2), [L, NONE]);
    // Held, and named again by the keyboard's repeat.
    d.press(A);
    updates(&mut d, 1);
    d.press(A);
    updates(&mut d, 1);
    d.release(A);
    updates(&mut d, 1);
    assert_eq!(last(&d, 3), [A, A, NONE]);
    // Let go and pressed again between two updates: the race has to see that it was up.
    d.press(A | Y);
    updates(&mut d, 2);
    d.release(Y);
    d.press(Y);
    assert_eq!(d.update().unwrap().put_back, None);
    assert_eq!(d.update().unwrap().put_back, Some(PutBack::Start));
    d.release(Y);
    updates(&mut d, 1);
    assert_eq!(last(&d, 5), [A | Y, A | Y, A, A | Y, A]);
    // The same, but up again at once.
    d.release(A);
    d.press(A);
    d.release(A);
    updates(&mut d, 3);
    assert_eq!(last(&d, 3), [NONE, A, NONE]);
    // Left and right: the one held longer.
    d.press(L);
    updates(&mut d, 1);
    d.press(R);
    updates(&mut d, 1);
    d.release(L);
    updates(&mut d, 1);
    assert_eq!(last(&d, 3), [L, L, R]);
    // A button the race does not have.
    d.press(Buttons(0x200C));
    updates(&mut d, 1);
    assert_eq!(last(&d, 1), [R]);
}

#[test]
fn lost_focus_lets_everything_go() {
    let mut d = going();
    d.press(A | L);
    updates(&mut d, 3);
    // Pressed, but not read yet: that is forgotten too.
    d.press(X);
    d.release_all();
    updates(&mut d, 2);
    assert_eq!(last(&d, 3), [A | L, NONE, NONE]);
    d.release(A);
    d.press(A);
    updates(&mut d, 1);
    assert_eq!(last(&d, 1), [A]);
}

/// After a jump in time the update before is not what the fingers did last: a new press of X or Y is one all the same.
#[test]
fn a_press_after_a_jump_in_time_counts() {
    let mut d = going();
    d.press(A);
    updates(&mut d, 250);
    d.press(X);
    updates(&mut d, 3);
    d.release(X);
    updates(&mut d, 5);
    let put_back = |mut d: Driver| {
        d.press(X);
        d.release(X);
        let mut events = (0..2).map(|_| d.update().unwrap().put_back);
        events.any(|p| p.is_some())
    };
    // Back into the middle of the old press, and just behind it.
    for n in [6, 7, 5, 1] {
        let mut back = d.clone();
        back.back(n);
        assert!(put_back(back.clone()), "back by {n}");
        back.pause();
        back.resume();
        assert!(put_back(back), "back by {n}, after a pause");
    }
    let driven = d.drive().progress().driven;
    for n in [5, 6, 7] {
        let over = Driver::take_over(d.drive().clone(), driven - n).unwrap();
        let mut over = over;
        over.resume();
        assert!(put_back(over), "taken over {n} before the end");
    }
    // Held all the time, it is no press.
    d.press(X);
    updates(&mut d, 1);
    d.back(1);
    assert_eq!(d.update().unwrap().put_back, None);
}

#[test]
fn a_pause_holds_the_race() {
    let ms = Duration::from_millis(17);
    let mut d = Driver::new(world());
    assert_eq!(
        (d.status(), d.step()),
        (Status::Paused, -(COUNTDOWN as i64))
    );
    assert!(d.turn(ms * 10).events().is_empty());
    d.resume();
    d.press(A);
    while d.step() < 20 {
        d.turn(ms);
    }
    d.pause();
    let state = *d.state();
    for _ in 0..100 {
        assert_eq!(d.turn(ms).events().len(), 0);
    }
    // In the pause: gas let go, brake held, X tapped, Y held.
    d.release(A);
    d.press(B | X | Y);
    d.release(X);
    assert!(*d.state() == state);
    d.resume();
    // The time of the pause is gone.
    assert!(d.turn(ms / 2).events().is_empty());
    updates(&mut d, 2);
    assert_eq!(last(&d, 3), [A, B, B]);
    // Y counts when it is pressed anew.
    d.release(Y);
    d.press(Y);
    assert_eq!(d.update().unwrap().put_back, Some(PutBack::Start));
    assert_eq!(d.step(), 1 - COUNTDOWN as i64);
}

#[test]
fn back_and_restart() {
    let mut d = going();
    d.press(A);
    updates(&mut d, 400);
    let before = d.clone();
    d.press(L);
    updates(&mut d, 119);
    // Y by mistake: two seconds back undo it.
    d.press(Y);
    updates(&mut d, 1);
    assert_eq!(d.drive().attempts().len(), 2);
    d.release(L | Y);
    d.back(Driver::updates_in(Duration::from_secs(2)));
    assert!((d.state(), d.step()) == (before.state(), before.step()));
    assert_eq!(
        (d.drive().attempts().len(), d.status()),
        (1, Status::Driving)
    );
    // Exactly as if nothing had been.
    let mut other = before;
    updates(&mut d, 300);
    updates(&mut other, 300);
    assert!((d.state(), d.drive().records()) == (other.state(), other.drive().records()));
    // X held while going back does not put the car back.
    d.press(X);
    d.back(10);
    assert_eq!(d.update().unwrap().put_back, None);
    // Farther back than there is.
    d.back(usize::MAX);
    assert_eq!(d.drive().progress().driven, 0);
    updates(&mut d, 250);
    // A restart begins a new drive and gives back the old one.
    let old = d.restart();
    assert_eq!(
        (old.progress().driven, d.drive().progress().driven),
        (250, 0)
    );
    assert_eq!(d.status(), Status::Driving);
    updates(&mut d, 1);
    assert_eq!(last(&d, 1), [A]);
    d.pause();
    d.back(1);
    d.restart();
    assert_eq!(d.status(), Status::Paused);
}

/// Everything at once with random fingers and a random clock: what was recorded is what was driven, and a ghost of it checks.
#[test]
fn whatever_happens_the_ghost_is_right() {
    let mut rng = Rng(8);
    let mut finished = 0;
    for round in 0..40 {
        let w = made_up::course(Environment::ALL[round % 3]);
        let mut d = Driver::new(w.clone());
        d.resume();
        d.press(A);
        for _ in 0..1500 {
            let buttons = [L, R, B, A, X, Y, Buttons::HORN, Buttons::DOWN][rng.below(8)];
            match rng.below([4000, 400, 60, 60][round % 4]) {
                0..=6 => d.press(buttons),
                7..=30 => d.release(buttons),
                31 => d.release_all(),
                32 => d.pause(),
                33 => d.back(rng.below(200)),
                34 if rng.below(4) == 0 => drop(d.restart()),
                _ => {}
            }
            if rng.below(8) == 0 {
                d.press(A);
            }
            if d.status() == Status::Paused {
                d.resume();
            }
            let turn = d.turn(Duration::from_micros(rng.below(40_000) as u64));
            assert!(turn.events().len() <= MOST_PER_TURN);
        }
        let drive = d.drive();
        assert!(drive.buttons().iter().all(|b| b.is_possible()));
        let mut again = Drive::new(w.clone(), RunStart::default());
        again.extend(drive.buttons()).unwrap();
        again.advance(usize::MAX);
        assert!((again.state(), again.records()) == (drive.state(), drive.records()));
        assert!((again.marks(), again.attempts()) == (drive.marks(), drive.attempts()));
        finished += usize::from(d.status() == Status::Over);
        if drive.record_count() > 0 {
            let file = ghost::write_ghost(drive, &About::default()).unwrap();
            let g = Ghost::decode(&file).unwrap();
            let Extra::Good(b) = ghost::read_extra(&file, &g) else {
                panic!("no block");
            };
            let mut again = b.drive(w).unwrap();
            again.advance(usize::MAX);
            assert_eq!(b.compare(&again, &g, &file), Verdict::Same);
        }
    }
    assert!(finished > 3, "{finished}");
}

#[test]
fn taking_over_a_recorded_ghost() {
    let w = world();
    // Somebody's ghost, from its file.
    let mut first = going();
    first.press(A);
    updates(&mut first, 300);
    first.press(L);
    updates(&mut first, 20);
    first.release(L);
    updates(&mut first, 200);
    let file = ghost::write_ghost(first.drive(), &About::default()).unwrap();
    let g = Ghost::decode(&file).unwrap();
    let Extra::Good(b) = ghost::read_extra(&file, &g) else {
        panic!("no block");
    };
    let whole = b.drive(w.clone()).unwrap();
    for at in [0, 1, 181, 310, 519, 520] {
        let mut d = Driver::take_over(whole.clone(), at).unwrap();
        assert_eq!((d.status(), d.step()), (Status::Paused, at as i64 - 181));
        assert!(Some(*d.state()) == first.drive().state_at(at));
        // With the same fingers it is the same drive.
        let mut same = d.clone();
        same.resume();
        for i in at..520 {
            same.release(Buttons::ALL.without(b.buttons[i]));
            same.press(b.buttons[i]);
            same.update().unwrap();
        }
        assert!((same.state(), same.drive().records()) == (first.state(), first.drive().records()));
        // With others it is ours from there on.
        d.resume();
        d.press(B);
        updates(&mut d, 60);
        assert_eq!(d.drive().buttons()[..at], b.buttons[..at]);
        assert_eq!(last(&d, 60), [B; 60]);
    }
    assert!(Driver::take_over(whole, 521).is_err());
}

#[test]
fn after_the_finish() {
    let mut d = going();
    d.press(A);
    let mut turns = 0;
    while d.status() == Status::Driving {
        d.turn(Duration::from_millis(50));
        turns += 1;
        assert!(turns < 2000);
    }
    assert_eq!(d.status(), Status::Over);
    let driven = d.drive().progress().driven;
    assert!(d.turn(Duration::from_millis(50)).events().is_empty());
    assert_eq!(
        (d.update(), d.drive().progress().driven),
        (Err(Stop::RaceOver), driven)
    );
    // A little back, and once more over the line.
    d.back(200);
    assert_eq!(d.status(), Status::Driving);
    while d.status() == Status::Driving {
        d.turn(Duration::from_millis(16));
    }
    assert_eq!(
        (d.status(), d.drive().progress().driven),
        (Status::Over, driven)
    );
    // Y does nothing any more, a restart does.
    d.press(Y);
    assert!(d.turn(Duration::from_millis(50)).events().is_empty());
    let old = d.restart();
    assert!(old.finish_time().is_some());
    assert_eq!((d.status(), d.step()), (Status::Driving, -181));
}

/// Thirty minutes are the end of one attempt, not of an evening.
#[test]
fn only_one_attempt_has_a_limit() {
    let mut d = Driver::new(world());
    for _ in 0..60_000 {
        d.update().unwrap();
    }
    d.press(Y);
    d.update().unwrap();
    d.release(Y);
    for _ in 0..60_000 {
        d.update().unwrap();
    }
    assert_eq!(
        (d.drive().attempts().len(), d.drive().run().len()),
        (1, 60_001)
    );
    for _ in 0..47_999 {
        d.update().unwrap();
    }
    assert_eq!(d.update(), Err(Stop::Longest));
    d.resume();
    assert_eq!(d.update(), Err(Stop::Longest));
    assert_eq!((d.status(), d.drive().run().len()), (Status::Full, 108_000));
    d.back(10);
    assert_eq!(d.status(), Status::Driving);
    d.update().unwrap();
}
