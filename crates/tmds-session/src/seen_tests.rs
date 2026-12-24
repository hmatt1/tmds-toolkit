//! What whoever drives sees of the game's effects: the race display and the fades (`docs/formats/race-display.md` 5 to 7).

use serde_json::json;
use tmds_core::ghosts::{Medal, SplitPoint};

use crate::made_up::{self, SEEN};
use crate::*;

const ME: Caller = Caller::Person;
/// Shorter than an update.
const FRAME: f64 = 1.0 / 144.0;

/// The person at the wheel, before the race begins.
fn at_the_wheel() -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    let start = json!({ "against": "silver" });
    s.call(ME, "drive.start", start).expect("starts");
    for _ in 0..10 {
        // Nobody sees it yet.
        s.advance(FRAME, Report::default());
        s.start_jobs();
    }
    s
}

fn wheel(s: &Session) -> &Wheel {
    s.state().drive.wheel().expect("somebody drives")
}

/// Frames until something is so.
fn until(s: &mut Session, what: &str, is_so: impl Fn(&Wheel) -> bool) {
    for _ in 0..50_000 {
        if is_so(wheel(s)) {
            return;
        }
        s.advance(FRAME, SEEN);
    }
    panic!("never {what}");
}

#[test]
fn a_drive_goes_to_white_after_its_end() {
    let mut s = at_the_wheel();
    // It waits for the picture, which can be seen.
    assert!(!wheel(&s).has_begun());
    assert_eq!(s.state().over(None, Audience::Person).white, 0);
    // The game's race begins without a fade when somebody has chosen their opponent, and so does this one.
    s.press(Buttons::ACCELERATE);
    for step in 1..20 {
        until(&mut s, "runs", |w| w.step_now() == step - COUNTDOWN);
        assert_eq!(s.state().white(), 0, "{step}");
    }
    // After the end it goes to white and comes back, in 34 updates' time. The host has to go on drawing for that.
    until(&mut s, "is over", |w| w.status() == Status::Over);
    let mut most = 0;
    let mut frames = 0;
    while s.is_running(SEEN) {
        most = most.max(s.state().white());
        s.advance(FRAME, SEEN);
        frames += 1;
        assert!(frames < 200, "it never ends");
    }
    assert_eq!((most, s.state().white()), (16, 0));
    assert!((80..=84).contains(&frames), "{frames} frames of 1/144 s");
    // The next one begins without, too.
    s.call(ME, "drive.restart", json!({})).expect("again");
    s.call(ME, "drive.resume", json!({})).expect("goes on");
    until(&mut s, "runs again", |w| w.step_now() > -COUNTDOWN);
    assert_eq!(s.state().white(), 0);
}

#[test]
fn whoever_drives_has_the_games_numbers() {
    let mut s = at_the_wheel();
    // What a view compares a watched ghost with has nothing to do with it.
    let look = |s: &Session| {
        let bronze = Some(Medal::Bronze.into());
        s.state().race_display(bronze).expect("it is on")
    };
    let now = look(&s);
    assert_eq!((now.clock, now.kmh, now.split), (None, 0, None));
    s.press(Buttons::ACCELERATE);
    until(&mut s, "a checkpoint", |w| w.last_split().is_some());
    let (split, _) = wheel(&s).last_split().expect("a checkpoint");
    let race = s.state().race.as_ref().expect("a race");
    let silver = race.driver(Medal::Silver.into()).expect("silver");
    let theirs = silver.ghost.time_at(split.point).expect("its time");
    let shown = look(&s).split.expect("it is shown");
    assert_eq!(shown.time_raw, split.time_raw as i32);
    assert_eq!(shown.gap_raw, Some(split.time_raw as i32 - theirs as i32));
    assert_eq!(s.state().how(Effect::RaceDisplay), How::PartlyOurs);
    assert!(s.state().in_the_game(Effect::RaceDisplay));
    // The finish has one, too; the clock stops and blinks, until all of it stands.
    until(&mut s, "the finish", |w| w.finish_raw().is_some());
    let (split, at) = wheel(&s).last_split().expect("the finish");
    assert_eq!(split.point, SplitPoint::Finish);
    let time = wheel(&s).finish_raw();
    assert_eq!(look(&s).clock, time);
    assert!(look(&s).split.is_some() && look(&s).is_clock_seen);
    until(&mut s, "it blinks", |w| w.step_now() == at + 9);
    assert!(!look(&s).is_clock_seen);
    // Whoever stops there can read it.
    let seen = |s: &Session| s.state().over(None, Audience::Person).display;
    assert!(!seen(&s).expect("shown").is_clock_seen);
    s.call(ME, "drive.pause", json!({})).expect("stands");
    assert!(seen(&s).expect("shown").is_clock_seen);
    s.call(ME, "drive.resume", json!({})).expect("goes on");
    assert_eq!(look(&s).clock, time);
    until(&mut s, "is over", |w| w.status() == Status::Over);
    assert!(look(&s).is_clock_seen);
}

/// The medals hold no buttons: their lamps are only shown to whoever asks for a guess, their smoke behind always. Of others only if wanted.
#[test]
fn a_ghost_without_buttons_has_no_lamps_by_itself() {
    let mut p = made_up::playback();
    p.show([true; 3]);
    p.seek(120.0);
    let (gold, silver) = (Medal::Gold.into(), Medal::Silver.into());
    assert_eq!(p.state().looked_at(), [gold]);
    assert_eq!(p.state().looks_of(gold), Seen::default(), "not worked out");
    let set = |p: &mut made_up::Playback, e: Effect, on: bool, whose: Option<ForWhom>| {
        let on = Some(on);
        p.run(EffectsSet::one(e, EffectChange { on, whose }));
    };
    let work = |p: &mut made_up::Playback| {
        // The ground comes first, then the ghosts.
        for _ in 0..3 {
            let keys = p.state().looked_at();
            p.0.want_sounds(&keys);
            made_up::finish_jobs(&mut p.0);
        }
    };
    work(&mut p);
    assert_eq!(p.state().how(Effect::CarLights), How::WorkedOut);
    assert_eq!(p.state().looks_of(gold).lamps, None);
    set(&mut p, Effect::GuessedBraking, true, None);
    assert!(p.state().looks_of(gold).lamps.is_some());
    assert_eq!(p.state().looks_of(silver).lamps, None, "it is not followed");
    set(&mut p, Effect::CarLights, true, Some(ForWhom::All));
    assert_eq!(p.state().looked_at().len(), 3);
    work(&mut p);
    assert!(p.state().looks_of(silver).lamps.is_some());
    set(&mut p, Effect::CarLights, false, None);
    assert_eq!(p.state().looks_of(gold).lamps, None);
    // A command that asks whose sky it is makes no sense.
    let whose = json!({ "turning_sky": { "whose": "all" } });
    let e = p.0.call(ME, "effects.set", whose).expect_err("refused");
    assert_eq!(e.data, [("field", json!("turning_sky"))]);
    // Undo brings the choice back.
    p.0.call(ME, "edit.undo", json!({})).expect("undone");
    assert!(p.state().looks_of(gold).lamps.is_some());
}

/// The lamps go by the buttons and not by what the car does with them: they light up before "go" and after the finish, too.
#[test]
fn lamps_go_by_the_buttons_themselves() {
    let mut s = at_the_wheel();
    let brake = |s: &Session| s.state().looks_of_the_driver().lamps.expect("shown").brake;
    until(&mut s, "runs", |w| w.step_now() > 5 - COUNTDOWN);
    assert_eq!(brake(&s), 0);
    s.press(Buttons::BRAKE);
    let from = wheel(&s).step_now();
    let mut levels = Vec::new();
    for n in 1..=7 {
        until(&mut s, "a step", |w| w.step_now() == from + n);
        levels.push(brake(&s));
    }
    assert_eq!(levels, [3, 6, 9, 12, 15, 16, 16], "in the countdown");
    s.release(Buttons::BRAKE);
    s.press(Buttons::ACCELERATE);
    until(&mut s, "the finish", |w| w.finish_raw().is_some());
    assert_eq!(brake(&s), 0);
    s.press(Buttons::BRAKE);
    let from = wheel(&s).step_now();
    until(&mut s, "rolls out", |w| w.step_now() == from + 10);
    assert_eq!(brake(&s), 16, "after the finish");
}

/// What is seen has presets of its own, beside those of the sounds.
#[test]
fn presets_of_what_is_seen() {
    let mut p = made_up::playback();
    let now = |p: &made_up::Playback| (p.state().doc.preset(), p.state().doc.seen_preset());
    assert_eq!(
        now(&p),
        (Some(Preset::AsInTheGame), Some(SeenPreset::AsInTheGame))
    );
    for preset in SeenPreset::ALL {
        p.run(EffectsSet {
            seen: Some(preset),
            ..EffectsSet::of()
        });
        assert_eq!(now(&p), (Some(Preset::AsInTheGame), Some(preset)));
        assert!(
            !p.state().doc.effect(Effect::GuessedBraking).on,
            "too often wrong"
        );
        // Whoever drives has to know when to go.
        assert!(p.state().doc.effect(Effect::CountdownPictures).on);
    }
    assert!(!p.state().doc.effect(Effect::RaceDisplay).on);
    p.run(EditUndo::of());
    assert_eq!(now(&p).1, Some(SeenPreset::Everything));
    assert_eq!(p.state().doc.effect(Effect::TyreSmoke).whose, ForWhom::All);
    // The sounds' presets leave it alone, and a switch by itself ends it.
    p.run(EffectsSet {
        preset: Some(Preset::Quiet),
        ..EffectsSet::of()
    });
    assert_eq!(now(&p), (Some(Preset::Quiet), Some(SeenPreset::Everything)));
    let on = Some(true);
    let guessed = EffectChange { on, whose: None };
    p.run(EffectsSet::one(Effect::GuessedBraking, guessed));
    assert_eq!(now(&p).1, None);
    // `null` puts one back.
    p.0.call(ME, "effects.set", json!({ "guessed_braking": null }))
        .expect("as before");
    assert_eq!(now(&p).1, Some(SeenPreset::Everything));
}

/// A film waits until everything that a moment shows is there.
#[test]
fn a_film_waits_for_what_the_ghosts_show() {
    let mut p = made_up::playback();
    p.show([true; 3]);
    p.run(EffectsSet {
        seen: Some(SeenPreset::Everything),
        ..EffectsSet::of()
    });
    p.seek(120.0);
    let mut turns = 0;
    while !p.0.prepare_looks() {
        made_up::finish_jobs(&mut p.0);
        turns += 1;
        assert!(turns < 10, "it never ends");
    }
    assert!(turns > 0, "it took a job");
    let s = p.state();
    assert_eq!(s.looked_at().len(), 3);
    // What has failed is not waited for.
    let mut p = made_up::playback();
    p.seek(120.0);
    assert!(!p.0.prepare_looks());
    let slice = p.0.next_slice().expect("a job");
    assert!(!p.0.prepare_looks(), "somebody is at it");
    p.0.job_broke(slice.job);
    assert!(p.0.prepare_looks());
    // The camera waits for the same: what the wheels stood on. In the game's replay it needs nothing.
    let mut q = made_up::playback();
    let nothing = json!({ "seen": "nothing" });
    q.0.call(ME, "effects.set", nothing).expect("nothing");
    q.seek(120.0);
    assert!(q.0.prepare_looks());
    let boosts = json!({ "when": "watching", "boosts": true });
    q.0.call(ME, "camera.choose", boosts).expect("chosen");
    assert!(!q.0.prepare_looks());
    // Without any of it there is nothing to wait for.
    p.run(EffectsSet {
        seen: Some(SeenPreset::Nothing),
        ..EffectsSet::of()
    });
    assert!(p.0.prepare_looks());
}

/// With the effects of all cars nothing passes for more certain than it is for the least certain of them.
#[test]
fn all_cars_are_as_sure_as_the_least_certain_one() {
    let set = |s: &mut Session, whose: &str| {
        let all = json!({ "tyre_smoke": { "whose": whose }, "engine": { "whose": whose }, "guessed_braking": { "on": true } });
        s.call(ME, "effects.set", all).expect("set");
    };
    let mut s = at_the_wheel();
    let how = |s: &Session, e| (s.state().how(e), s.state().in_the_game(e));
    // The driver's own car is exact, and the game has it.
    set(&mut s, "followed");
    for e in [Effect::TyreSmoke, Effect::Engine] {
        assert_eq!(how(&s, e), (How::Exact, true));
    }
    // The medals beside it hold no buttons.
    set(&mut s, "all");
    for e in [Effect::TyreSmoke, Effect::Engine] {
        assert_eq!(how(&s, e), (How::WorkedOut, false));
    }
    assert_eq!(how(&s, Effect::GuessedBraking), (How::WorkedOut, false));
    assert_eq!(
        how(&s, Effect::Skid),
        (How::Exact, true),
        "only of the own car"
    );
    assert_eq!(
        how(&s, Effect::NearestEngine),
        (How::Exact, true),
        "the game has it for all"
    );
    // Without any other car there is nothing uncertain.
    let hide = json!({ "ghosts": "shown", "shown": false });
    s.call(ME, "ghosts.set", hide).expect("hidden");
    assert_eq!(how(&s, Effect::TyreSmoke), (How::Exact, true));
    assert_eq!(how(&s, Effect::GuessedBraking), (How::WorkedOut, false));
}
