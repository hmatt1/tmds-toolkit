//! What is heard while a race plays or is driven, on made-up ghosts and the made-up course of `tmds-sim`.

use tmds_core::ghosts::Medal;
use tmds_core::sound::{EngineRange, EngineSounds, SideTables};

use std::sync::Arc;

use crate::heard::{Heard, Moment, Motion, Rules, Sound, Worth};
use crate::made_up::{Playback, SEEN, finish_jobs, playback};
use crate::*;

fn rules() -> Rules {
    // One layer that is heard at any speed, and two that never are.
    let always = EngineRange {
        max_volume: 100,
        start: 0,
        sustain: 0,
        decay: 20_000,
        release: 20_000,
    };
    let never = EngineRange {
        start: 30_000,
        sustain: 30_000,
        decay: 30_000,
        release: 30_000,
        ..always
    };
    Rules {
        engine: EngineSounds {
            max_rpm: 10_000,
            reverse: 0,
            gears: [[always, never, never]; 6],
        },
        side: SideTables::made_up(),
        gear_speeds: [10, 20, 30, 40, 50, 60].map(|v| v << 12),
        lengths: Vec::new(),
    }
}

fn listening(p: &Playback) -> Listening {
    let race = p.state().race.as_ref().expect("a race");
    Listening::new(p.state(), race, rules())
}

/// Lets about so many steps go by.
fn go(p: &mut Playback, l: &mut Listening, steps: u32) -> Vec<Turn> {
    let turns = (0..steps).map(|_| {
        p.0.advance(512.0 / 30_631.0, SEEN);
        l.turn(p.state(), None)
    });
    turns.collect()
}

fn on(p: &mut Playback) {
    p.run(SoundSet {
        on: true.into(),
        ..SoundSet::of()
    });
}

fn steps_of(all: &[Turn]) -> Vec<&Vec<Heard>> {
    let mut out = Vec::new();
    for t in all {
        if let Turn::On(s) | Turn::Anew(s) = t {
            out.extend(s);
        }
    }
    out
}

#[test]
fn it_is_silent_unless_it_plays_at_the_games_speed() {
    let mut p = playback();
    let mut l = listening(&p);
    p.play().expect("plays");
    assert!(
        go(&mut p, &mut l, 5).iter().all(|t| *t == Turn::Silence),
        "off at first"
    );
    on(&mut p);
    let turns = go(&mut p, &mut l, 5);
    assert!(matches!(turns[0], Turn::Anew(_)), "{:?}", turns[0]);
    assert!(turns[1..].iter().all(|t| matches!(t, Turn::On(_))));
    assert!(steps_of(&turns).iter().all(|s| !s.is_empty()), "an engine");
    p.run(PlaybackSet {
        speed: Some(2.0),
        ..PlaybackSet::of()
    });
    assert!(go(&mut p, &mut l, 3).iter().all(|t| *t == Turn::Silence));
    p.run(PlaybackSet {
        speed: Some(1.0),
        ..PlaybackSet::of()
    });
    assert!(matches!(go(&mut p, &mut l, 1)[0], Turn::Anew(_)));
    p.run(PlaybackPause::of());
    assert_eq!(l.turn(p.state(), None), Turn::Silence);
    // Another race: nothing to be heard until somebody listens to that one.
    p.0.open_race(Some(crate::made_up::race()));
    p.play().expect("plays");
    assert_eq!(l.turn(p.state(), None), Turn::Silence);
}

#[test]
fn no_step_is_missing_or_heard_twice() {
    let mut p = playback();
    let mut l = listening(&p);
    on(&mut p);
    p.play().expect("plays");
    // Pictures that take as long as two and a half steps.
    let mut last = None;
    for _ in 0..40 {
        p.0.advance(2.5 * 512.0 / 30_631.0, SEEN);
        let now = p.state().stage.transport.ticks().floor() as i64;
        let n = match l.turn(p.state(), None) {
            Turn::On(s) => s.len() as i64,
            Turn::Anew(s) => {
                assert!(last.is_none(), "it did not jump");
                // With the one that it stood at.
                s.len() as i64
            }
            Turn::Silence => panic!("silent"),
        };
        assert_eq!(last.unwrap_or(-1) + n, now);
        last = Some(now);
    }
    p.run(PlaybackSeek::of(crate::Moment::Step(20.0)));
    p.seek(200.0);
    assert_eq!(l.turn(p.state(), None), Turn::Silence, "it jumped");
    assert!(matches!(go(&mut p, &mut l, 1)[0], Turn::Anew(_)));
}

/// A film hears what whoever watches hears, step by step: from the start, and from the middle as after a jump there.
#[test]
fn a_film_sounds_like_the_race() {
    let mut p = crate::made_up::crowd(4);
    on(&mut p);
    // Everybody's sounds, and every one is worked out.
    p.run(EffectsSet {
        preset: Some(Preset::Everything),
        ..EffectsSet::of()
    });
    for from in [0, 150] {
        let mut l = listening(&p);
        l.turn(p.state(), None);
        p.seek(from as f64);
        p.play().expect("plays");
        for _ in 0..3 {
            let keys: Vec<GhostKey> = p
                .state()
                .race
                .iter()
                .flat_map(|r| &r.ghosts)
                .map(|e| e.key)
                .collect();
            p.0.want_sounds(&keys);
            finish_jobs(&mut p.0);
        }
        let mut live = Vec::new();
        while live.len() < 60 {
            live.extend(steps_of(&go(&mut p, &mut l, 1)).into_iter().cloned());
        }
        p.run(PlaybackPause::of());
        let first = p.state().stage.transport.ticks().floor() as i64 - live.len() as i64 + 1;
        let mut film = p.0.for_film(false).expect("a film");
        let race = film.state().race.clone().expect("a race");
        let mut heard = Listening::new(film.state(), &race, rules());
        assert!(film.prepare_sounds(first, None), "known already");
        heard.begin_film(film.state(), first, None);
        for (step, live) in (first..).zip(&live) {
            // Where its clock stands does not matter.
            film.show_moment(7.0);
            assert!(film.prepare_sounds(step, None));
            let now = heard.film_step(film.state(), step, None);
            assert!(!now.is_empty());
            assert_eq!(&now, live, "step {step}");
        }
    }
}

/// A hidden window has a turn once in a while. That must not give a blip each time.
#[test]
fn big_strides_are_silent() {
    let mut p = playback();
    let mut l = listening(&p);
    on(&mut p);
    p.play().expect("plays");
    go(&mut p, &mut l, 3);
    for _ in 0..5 {
        p.0.advance(0.5, SEEN);
        assert_eq!(l.turn(p.state(), None), Turn::Silence);
    }
    assert!(matches!(go(&mut p, &mut l, 1)[0], Turn::Anew(_)));
}

/// After a jump the engines are as if they had been heard all the time, and what ended by itself does not come again.
#[test]
fn a_jump_lands_in_the_middle() {
    let mut p = playback();
    on(&mut p);
    p.play().expect("plays");
    let mut l = listening(&p);
    // Past the first checkpoint, and not on the next one.
    let all = go(&mut p, &mut l, 120);
    let led = steps_of(&all).last().expect("steps").to_vec();
    let at = p.state().stage.transport.ticks().floor() as i64;
    let mut l = listening(&p);
    let Turn::Anew(steps) = l.turn(p.state(), None) else {
        panic!("it begins");
    };
    let of = |all: &[Heard]| -> Vec<(Sound, u8, i8, i16)> {
        let loops = all.iter().filter(|h| h.sound.is_loop());
        loops.map(|h| (h.sound, h.volume, h.pan, h.pitch)).collect()
    };
    assert_eq!(of(&steps[0]), of(&led), "step {at}");
    assert!(steps[0].iter().all(|h| h.sound.is_loop()));
}

#[test]
fn who_is_heard() {
    let mut p = playback();
    on(&mut p);
    p.run(GhostsSet {
        shown: true.into(),
        ..GhostsSet::of(Medal::Silver)
    });
    p.play().expect("plays");
    let engines = |p: &mut Playback| {
        let mut l = listening(p);
        let all = go(p, &mut l, 30);
        let last = steps_of(&all).last().expect("steps").to_vec();
        let is_engine = |h: &&Heard| matches!(h.sound, Sound::Engine(..));
        last.iter().filter(is_engine).count()
    };
    // The full one, and the nearest one's: idle and driving.
    assert_eq!(engines(&mut p), 3);
    let only = EffectChange {
        on: Some(false),
        ..EffectChange::default()
    };
    p.run(EffectsSet::one(Effect::NearestEngine, only));
    assert_eq!(engines(&mut p), 1);
    p.run(EffectsSet {
        preset: Some(Preset::Everything),
        ..EffectsSet::of()
    });
    assert_eq!(engines(&mut p), 2, "the full one of both");
    p.run(EffectsSet {
        preset: Some(Preset::Quiet),
        ..EffectsSet::of()
    });
    assert_eq!(engines(&mut p), 0);
}

#[test]
fn presets_and_switches() {
    let mut p = playback();
    assert_eq!(p.state().doc.preset(), Some(Preset::AsInTheGame));
    for preset in Preset::ALL {
        p.run(EffectsSet {
            preset: Some(preset),
            ..EffectsSet::of()
        });
        assert_eq!(p.state().doc.preset(), Some(preset));
    }
    p.run(EditUndo::of());
    assert_eq!(p.state().doc.preset(), Some(Preset::Everything), "undone");
    // What is seen at the start is another matter: no preset is lost with it, and none brings it back.
    let off = EffectChange {
        on: Some(false),
        ..EffectChange::default()
    };
    p.run(EffectsSet::one(Effect::StartLamps, off));
    assert_eq!(p.state().doc.preset(), Some(Preset::Everything));
    p.run(EffectsSet {
        preset: Some(Preset::Everything),
        ..EffectsSet::of()
    });
    assert!(!p.state().doc.effect(Effect::StartLamps).on);
    let nobodys = EffectChange {
        whose: Some(ForWhom::All),
        ..EffectChange::default()
    };
    let e = p.try_run(EffectsSet::one(Effect::CountdownBeeps, nobodys));
    assert!(e.is_err(), "the countdown is nobody's");
    assert_eq!(p.state().doc.preset(), Some(Preset::Everything));
    // Whether there is any sound outlives the game that is open.
    on(&mut p);
    p.0.close_game();
    assert!(p.state().stage.sound.on);
    let too_loud = SoundSet {
        volume: 1.5.into(),
        ..SoundSet::of()
    };
    assert!(p.try_run(too_loud).is_err());
}

/// The environment's piece is there in every step, always the same one, for whoever watches and whatever is jumped to. It is nobody's.
#[test]
fn music_goes_on_with_the_race() {
    let mut p = playback();
    on(&mut p);
    let env = p.state().race.as_ref().expect("a race").env;
    let mut l = listening(&p);
    p.play().expect("plays");
    let is_there = |all: &[Turn]| {
        let steps = steps_of(all);
        let has = |s: &&&Vec<Heard>| s.first().is_some_and(|h| h.sound == Sound::Music(env));
        (steps.len(), steps.iter().filter(has).count())
    };
    let all = go(&mut p, &mut l, 20);
    let (steps, with) = is_there(&all);
    assert!(steps >= 20 && with == steps, "{with} of {steps}");
    p.seek(50.0);
    let after = go(&mut p, &mut l, 5);
    let both: Vec<Turn> = all.into_iter().chain(after).collect();
    let music = |s| matches!(s, Sound::Music(_));
    assert_eq!(begins(&both, music).len(), 1, "it does not begin anew");

    assert_eq!(p.state().how(Effect::Music), How::PartlyOurs);
    assert!(p.state().in_the_game(Effect::Music));
    let set = |p: &mut Playback, preset| {
        p.run(EffectsSet {
            preset: Some(preset),
            ..EffectsSet::of()
        });
    };
    set(&mut p, Preset::Quiet);
    assert_eq!(is_there(&go(&mut p, &mut l, 5)).1, 0, "only signals");
    set(&mut p, Preset::Everything);
    assert!(is_there(&go(&mut p, &mut l, 5)).1 > 0);
    let change = |on, whose| EffectsSet::one(Effect::Music, EffectChange { on, whose });
    p.run(change(Some(false), None));
    assert_eq!(p.state().doc.preset(), None);
    assert_eq!(is_there(&go(&mut p, &mut l, 5)).1, 0);
    assert!(p.try_run(change(None, Some(ForWhom::All))).is_err());
}

fn is(all: &[Heard], sound: impl Fn(Sound) -> bool) -> Option<Heard> {
    all.iter().find(|h| sound(h.sound)).copied()
}

/// The step in which each of these began, counted from the first one heard.
fn begins(all: &[Turn], sound: impl Fn(Sound) -> bool) -> Vec<usize> {
    let mut known = Vec::new();
    let mut out = Vec::new();
    for (i, step) in steps_of(all).into_iter().enumerate() {
        for h in step.iter().filter(|h| sound(h.sound)) {
            if !known.contains(&h.play) {
                known.push(h.play);
                out.push(i);
            }
        }
    }
    out
}

const STEP: f64 = 512.0 / 30_631.0;

fn countdown(p: &mut Playback, on: bool) {
    p.run(PlaybackSet {
        countdown: Some(on),
        ..PlaybackSet::of()
    });
}

/// Whoever plays from the start hears step 0, however late the first picture comes.
#[test]
fn go_is_never_lost() {
    let is_go = |s| s == Sound::Go;
    for (late, was_there) in [(1.0, true), (1.0, false), (7.0, false), (0.2, true)] {
        let mut p = playback();
        on(&mut p);
        let mut l = listening(&p);
        if was_there {
            assert_eq!(l.turn(p.state(), None), Turn::Silence);
        }
        p.play().expect("plays");
        p.0.advance(late * STEP, SEEN);
        let mut all = vec![l.turn(p.state(), None)];
        assert_eq!(begins(&all, is_go), [0], "{late} {was_there}");
        all.extend(go(&mut p, &mut l, 10));
        assert_eq!(begins(&all, is_go).len(), 1, "once");
        // Again from the start, while it plays.
        p.seek(0.0);
        let all = go(&mut p, &mut l, 3);
        assert_eq!(begins(&all, is_go), [0]);
        // And after the end.
        let end = p.state().end();
        p.seek(end - 1.0);
        go(&mut p, &mut l, 5);
        assert!(!p.playing());
        p.play().expect("plays");
        assert_eq!(begins(&go(&mut p, &mut l, 3), is_go), [0]);
        // From the middle there is none.
        p.seek(50.0);
        assert!(begins(&go(&mut p, &mut l, 5), is_go).is_empty());
    }
}

#[test]
fn the_countdown_can_be_part_of_the_race() {
    let mut p = playback();
    on(&mut p);
    assert_eq!(p.state().start(), 0.0);
    countdown(&mut p, true);
    assert_eq!(
        (p.state().start(), p.ticks()),
        (-181.0, -181.0),
        "it waits there"
    );
    let mut l = listening(&p);
    l.turn(p.state(), None);
    p.play().expect("plays");
    let all = go(&mut p, &mut l, 200);
    let beeps = begins(&all, |s| s == Sound::Beep);
    let go_at = begins(&all, |s| s == Sound::Go);
    assert_eq!((beeps, go_at), (vec![1, 61, 121], vec![181]));
    // The person's own choice, for every track.
    p.0.open_race(Some(crate::made_up::race()));
    assert_eq!((p.state().start(), p.ticks()), (-181.0, -181.0));
    p.0.close_game();
    assert!(p.state().stage.transport.countdown);
    // Switched off, whoever was in it is at the start, and nobody else is moved.
    p.0.open_race(Some(crate::made_up::race()));
    p.seek(-20.0);
    countdown(&mut p, false);
    assert_eq!(p.ticks(), 0.0);
    p.seek(30.0);
    countdown(&mut p, true);
    assert_eq!(p.ticks(), 30.0);
}

/// The finish is no checkpoint.
#[test]
fn checkpoints_and_laps_sound_and_the_finish_does_not() {
    let mut p = playback();
    on(&mut p);
    p.play().expect("plays");
    let mut l = listening(&p);
    let all = go(&mut p, &mut l, 340);
    let at = begins(&all, |s| matches!(s, Sound::Checkpoint(_)));
    // Of 300 steps: a quarter, half, three quarters.
    assert_eq!(at, [75, 150, 225]);
}

#[test]
fn the_horn_has_a_button() {
    let is_horn = |s| matches!(s, Sound::Horn(_));
    let mut p = playback();
    on(&mut p);
    let mut l = listening(&p);
    p.play().expect("plays");
    assert!(begins(&go(&mut p, &mut l, 5), is_horn).is_empty());
    p.run(SoundHorn::of());
    assert_eq!(begins(&go(&mut p, &mut l, 5), is_horn), [0]);
    // Also when the horn of the recording is switched off.
    let off = EffectChange {
        on: Some(false),
        ..EffectChange::default()
    };
    p.run(EffectsSet::one(Effect::Horn, off));
    go(&mut p, &mut l, 90);
    p.run(SoundHorn::of());
    assert_eq!(begins(&go(&mut p, &mut l, 5), is_horn), [0]);
    // Pressed in silence, it does not come later.
    p.run(PlaybackPause {});
    p.run(SoundHorn::of());
    assert_eq!(l.turn(p.state(), None), Turn::Silence);
    p.play().expect("plays");
    assert!(begins(&go(&mut p, &mut l, 5), is_horn).is_empty());
}

/// A car that comes nearer to a camera that stands sounds higher than one that is followed.
#[test]
fn ears_can_stand() {
    let pitch = |follows: bool| {
        let mut p = playback();
        on(&mut p);
        p.run(EffectsSet::one(
            Effect::Engine,
            EffectChange {
                on: Some(false),
                ..EffectChange::default()
            },
        ));
        p.run(EffectsSet::one(
            Effect::NearestEngine,
            EffectChange {
                whose: Some(ForWhom::All),
                ..EffectChange::default()
            },
        ));
        p.play().expect("plays");
        p.seek(200.0);
        p.0.advance(0.0, SEEN);
        let mut l = listening(&p);
        let race = p.state().race.as_ref().expect("a race");
        let d = race.driver(Medal::Gold.into()).expect("gold");
        // 40 u in front of it.
        let car = crate::heard::Moment::of_record(&d.ghost, 200, None).frame;
        let mut camera = car;
        for k in 0..3 {
            camera.position[k] += 40 * car.forward[k];
        }
        let eyes = Eyes { camera, follows };
        let Turn::Anew(steps) = l.turn(p.state(), Some(&eyes)) else {
            panic!("it begins");
        };
        let engine = is(&steps[0], |s| matches!(s, Sound::Engine(..)));
        engine.expect("an engine").pitch
    };
    assert!(
        pitch(false) > pitch(true),
        "{} {}",
        pitch(false),
        pitch(true)
    );
}

/// What can be heard of a ghost is worked out by a job, and what is said about it is what is used.
#[test]
fn ghosts_are_worked_out_by_jobs() {
    let mut p = playback();
    on(&mut p);
    let mut l = listening(&p);
    p.play().expect("plays");
    go(&mut p, &mut l, 2);
    let gold = GhostKey::Medal(Medal::Gold);
    assert_eq!(l.wanted(), [gold], "silver and bronze are not shown");
    let wanted = l.wanted().to_vec();
    p.0.want_sounds(&wanted);
    assert!(
        p.0.has_work() || p.0.next_ground().is_some(),
        "something to do"
    );
    finish_jobs(&mut p.0);
    p.0.want_sounds(&wanted);
    finish_jobs(&mut p.0);
    assert!(!p.0.has_work());
    assert_eq!(p.state().worth_of(gold), Worth::WorkedOut);
    assert_eq!(p.state().how(Effect::Skid), How::WorkedOut);
    assert_eq!(p.state().how(Effect::Checkpoint), How::Ours);
    assert_eq!(p.state().how(Effect::CountdownBeeps), How::Exact);
    // Another track: nothing is left of it.
    p.0.open_race(Some(crate::made_up::race()));
    p.0.want_sounds(&[gold]);
    assert!(p.0.has_work());
}

/// Of a big crowd the ones that nobody listens to any more are forgotten, and nobody else.
#[test]
fn what_is_used_is_kept() {
    let mut p = crate::made_up::crowd(60);
    let work_out = |p: &mut Playback, keys: &[GhostKey]| {
        for _ in 0..3 {
            p.0.want_sounds(keys);
            finish_jobs(&mut p.0);
        }
    };
    let key = GhostKey::Number;
    let jobs = |p: &Playback| {
        let next = (1..2000).find(|n| p.0.job(JobId(*n)).is_none());
        next.expect("an end")
    };
    work_out(&mut p, &[key(1), key(2)]);
    for n in 3..=50 {
        // The first one is always listened to.
        work_out(&mut p, &[key(1), key(n)]);
    }
    let before = jobs(&p);
    work_out(&mut p, &[key(1), key(50), key(49)]);
    assert_eq!(jobs(&p), before, "all three are there");
    work_out(&mut p, &[key(2)]);
    assert_eq!(jobs(&p), before + 1, "that one had to go");
}

/// A host's turn, for a drive that is on its way: it goes on with time, not with work alone.
fn host(p: &mut Playback) {
    p.0.start_jobs();
    while let Some(balloon) = p.0.next_ground() {
        p.0.answer_ground(balloon, Ok(crate::made_up::ground()));
    }
}

/// The person drives: the own car is heard in full, from the first beep on, and every update is heard once.
#[test]
fn whoever_drives_hears_the_own_car() {
    let mut p = playback();
    on(&mut p);
    let mut l = listening(&p);
    p.run(DriveStart::of());
    let mut all = Vec::new();
    let mut steps = 0;
    for i in 0..4000 {
        p.0.advance(1.0 / 144.0, SEEN);
        host(&mut p);
        if i == 20 {
            p.0.press(Buttons::ACCELERATE);
        }
        let turn = l.turn(p.state(), None);
        if let Turn::On(s) | Turn::Anew(s) = &turn {
            steps += s.len() as i64;
        }
        all.push(turn);
        let Some(w) = p.state().drive.wheel() else {
            continue;
        };
        if w.has_begun() {
            assert_eq!(steps, w.step_now() + COUNTDOWN, "turn {i}");
            if w.step_now() == 100 {
                break;
            }
        }
    }
    assert_eq!(p.state().how(Effect::Skid), How::Exact);
    let anew = all.iter().filter(|t| matches!(t, Turn::Anew(_))).count();
    assert_eq!(anew, 1);
    assert_eq!(begins(&all, |s| s == Sound::Beep), [0, 60, 120]);
    assert_eq!(begins(&all, |s| s == Sound::Go), [180]);
    let last = steps_of(&all).last().expect("steps").to_vec();
    assert!(is(&last, |s| matches!(s, Sound::Engine(..))).is_some());

    // The horn on its key.
    p.0.press(Buttons::HORN);
    let mut all = Vec::new();
    for _ in 0..10 {
        p.0.advance(STEP, SEEN);
        all.push(l.turn(p.state(), None));
    }
    assert_eq!(begins(&all, |s| matches!(s, Sound::Horn(_))).len(), 1);

    // A pause is silent, and it goes on without what was heard before.
    p.run(DrivePause {});
    assert_eq!(l.turn(p.state(), None), Turn::Silence);
    p.run(DriveResume {});
    let mut anew = 0;
    for _ in 0..5 {
        p.0.advance(STEP, SEEN);
        let turn = l.turn(p.state(), None);
        assert_ne!(turn, Turn::Silence);
        anew += usize::from(matches!(turn, Turn::Anew(_)));
    }
    assert_eq!(anew, 1);
    // From the countdown again, with its beeps.
    p.run(DriveRestart::of());
    let mut all = Vec::new();
    for _ in 0..70 {
        p.0.advance(STEP, SEEN);
        all.push(l.turn(p.state(), None));
    }
    assert_eq!(begins(&all, |s| s == Sound::Beep).len(), 2);
}

/// A drive that is kept is heard exactly as it was driven.
#[test]
fn a_kept_drive_is_exact() {
    let mut p = playback();
    p.0.call(Caller::Person, "drive.start", serde_json::json!({}))
        .expect("starts");
    for _ in 0..5 {
        p.0.advance(STEP, SEEN);
        host(&mut p);
    }
    p.0.press(Buttons::ACCELERATE);
    p.0.call(
        Caller::Person,
        "drive.step",
        serde_json::json!({ "steps": 700 }),
    )
    .expect("drives");
    p.0.call(
        Caller::Person,
        "drive.stop",
        serde_json::json!({ "keep": true }),
    )
    .expect("keeps");
    let key = GhostKey::Number(1);
    for _ in 0..3 {
        finish_jobs(&mut p.0);
        p.0.want_sounds(&[key]);
    }
    finish_jobs(&mut p.0);
    assert_eq!(p.state().checks.get(&1), Some(&Check::Same));
    assert_eq!(p.state().worth_of(key), Worth::Exact);
    assert_eq!(p.state().how(Effect::Skid), How::Exact);
    assert_eq!(p.state().how(Effect::Checkpoint), How::Exact);
}

/// With a drive of the person's, `g1`, and `g2`, a run of it that is open in the editor.
fn with_a_run() -> Playback {
    let mut p = playback();
    for (name, params) in [
        ("drive.start", serde_json::json!({})),
        ("drive.step", serde_json::json!({ "steps": 1 })),
        ("drive.hold", serde_json::json!({ "accelerate": true })),
        ("drive.step", serde_json::json!({ "steps": 700 })),
        ("drive.stop", serde_json::json!({ "keep": true })),
        ("runs.add", serde_json::json!({ "of": "g1", "open": true })),
    ] {
        p.0.call(Caller::Person, name, params).expect(name);
        for _ in 0..3 {
            p.0.advance(0.0, SEEN);
            host(&mut p);
        }
        if !p.state().drive.is_on() {
            finish_jobs(&mut p.0);
        }
    }
    p
}

/// Holds a button of the run from one step to another, and nothing else of that button there.
fn hold(p: &mut Playback, button: &str, from: i32, to: i32) {
    let press = serde_json::json!([{ "button": button, "from_step": from, "to_step": to }]);
    let set = serde_json::json!({ "run": "g2", "from_step": from, "to_step": to, "buttons": [button], "presses": press });
    p.0.call(Caller::Person, "runs.set_presses", set)
        .expect("changes");
}

/// Somebody listens to it for a few turns. What is known of it then.
fn listen_to(p: &mut Playback, key: GhostKey) -> Arc<Motion> {
    for _ in 0..3 {
        p.0.want_sounds(&[key]);
        finish_jobs(&mut p.0);
    }
    let s = p.state();
    let d = s.race.as_ref().and_then(|r| r.driver(key)).expect("driven");
    Arc::clone(s.motions.get(key, d).expect("worked out"))
}

/// The steps, from the "go" on, of which something is so.
fn when(m: &Motion, is: impl Fn(&Moment) -> bool) -> Vec<i64> {
    let all = m.moments.iter().zip(m.first..);
    all.filter(|(m, _)| is(m)).map(|(_, step)| step).collect()
}

/// A run is heard from its buttons, whatever becomes of them, and also when it is a ghost afterwards.
#[test]
fn a_run_is_heard_from_its_buttons() {
    let mut p = with_a_run();
    let run = GhostKey::Number(2);
    assert_eq!(p.state().worth_of(run), Worth::Exact, "even before");
    let as_it_is = |p: &Playback, m: &Motion| {
        let run = p.state().doc.run(2).expect("a run");
        let whole = Motion::from_buttons(&crate::made_up::ground(), &run.start, &run.buttons);
        assert_eq!(m.worth, Worth::Exact);
        assert_eq!((m.first, &m.moments), (whole.first, &whole.moments));
    };
    let before = listen_to(&mut p, run);
    as_it_is(&p, &before);
    assert_eq!(when(&before, |m| m.horn), [0; 0]);
    let crashes = when(&before, |m| m.crash.is_some());

    // Another horn, and another way that does not end in the same crashes.
    hold(&mut p, "horn", 50, 60);
    let m = listen_to(&mut p, run);
    as_it_is(&p, &m);
    let horns = when(&m, |m| m.horn);
    assert_eq!(horns.len(), 1, "{horns:?}");
    hold(&mut p, "left", 100, 260);
    let m = listen_to(&mut p, run);
    as_it_is(&p, &m);
    assert_ne!(when(&m, |m| m.crash.is_some()), crashes);
    assert_eq!(p.state().how(Effect::Horn), How::Exact);
    p.run(EditUndo::of());
    let m = listen_to(&mut p, run);
    assert_eq!(when(&m, |m| m.crash.is_some()), crashes);

    // It is heard where it is pressed.
    on(&mut p);
    let mut l = listening(&p);
    p.seek(30.0);
    p.play().expect("plays");
    let turns = go(&mut p, &mut l, 60);
    assert_eq!(l.wanted(), [run]);
    let heard = begins(&turns, |s| matches!(s, Sound::Horn(_)));
    assert_eq!(heard.len(), 1, "{heard:?}");

    // Kept, it is what it was, at once and after its file has been tried. Undone, too.
    p.0.call(
        Caller::Person,
        "runs.keep",
        serde_json::json!({ "run": "g2" }),
    )
    .expect("keeps");
    assert_eq!(p.state().worth_of(run), Worth::Exact);
    let m = listen_to(&mut p, run);
    assert_eq!((m.worth, when(&m, |m| m.horn)), (Worth::Exact, horns));
    p.run(EditUndo::of());
    let m = listen_to(&mut p, run);
    as_it_is(&p, &m);
}

/// A run that nobody has listened to before it was kept.
#[test]
fn a_run_that_is_kept_unheard_is_exact() {
    let mut p = with_a_run();
    hold(&mut p, "horn", 50, 60);
    p.0.call(
        Caller::Person,
        "runs.keep",
        serde_json::json!({ "run": "g2" }),
    )
    .expect("keeps");
    let m = listen_to(&mut p, GhostKey::Number(2));
    assert_eq!((m.worth, when(&m, |m| m.horn).len()), (Worth::Exact, 1));
}

/// While somebody drags a press, the run is another one in every picture: none of them is worked out, and no work is left behind.
#[test]
fn a_run_that_is_being_dragged_is_not_worked_out() {
    let mut p = with_a_run();
    let run = GhostKey::Number(2);
    for i in 0..40 {
        hold(&mut p, "horn", 50 + i, 60 + i);
        p.0.want_sounds(&[run]);
        assert!(p.0.next_slice().is_none(), "at {i}");
    }
    // It has stopped for a moment: work, which the next change makes needless.
    p.0.want_sounds(&[run]);
    let mut slice = p.0.next_slice().expect("a job");
    let job = slice.job;
    slice.go(|| false);
    p.0.give_back(slice);
    hold(&mut p, "horn", 20, 25);
    p.0.want_sounds(&[run]);
    assert!(matches!(p.0.job(job), Some(JobState::Failed(_))));
    assert!(p.0.next_slice().is_none());
    let m = listen_to(&mut p, run);
    assert_eq!(when(&m, |m| m.horn).len(), 2, "the dragged one, and this");
    // One that nobody listens to is no work at all.
    hold(&mut p, "horn", 30, 35);
    finish_jobs(&mut p.0);
    assert!(p.0.next_slice().is_none());
}

/// A run that is longer than one portion waits until all of it is driven.
#[test]
fn a_long_run_is_heard_when_it_is_driven() {
    let mut p = with_a_run();
    let run = GhostKey::Number(2);
    let still = serde_json::json!({ "run": "g2", "from_step": 0, "to_step": 700, "presses": [] });
    p.0.call(Caller::Person, "runs.set_presses", still)
        .expect("stands");
    hold(&mut p, "horn", 18_000, 18_010);
    for _ in 0..3 {
        p.0.want_sounds(&[run]);
        assert!(p.0.next_slice().is_none(), "it is still being driven");
    }
    let m = listen_to(&mut p, run);
    assert_eq!(when(&m, |m| m.horn).len(), 1);
}

/// Somebody has chosen their sounds for themselves, not for one game.
#[test]
fn the_choice_of_sounds_outlives_the_game() {
    let mut p = playback();
    p.run(EffectsSet {
        preset: Some(Preset::Quiet),
        ..EffectsSet::of()
    });
    p.run(GhostsSet {
        shown: false.into(),
        ..GhostsSet::of(Medal::Gold)
    });
    p.0.close_game();
    assert_eq!(p.state().doc.preset(), Some(Preset::Quiet));
    assert!(!p.state().doc.medal_shown(Medal::Gold), "and so has this");
    // There is nothing to undo in the new project.
    p.run(EditUndo::of());
    assert_eq!(p.state().doc.preset(), Some(Preset::Quiet));
}

/// A jump goes through hundreds of steps in silence. With a hundred ghosts that must not hold up the picture.
#[test]
fn a_jump_among_many_ghosts_is_quick() {
    for preset in [Preset::AsInTheGame, Preset::Everything] {
        let mut p = crate::made_up::crowd(100);
        on(&mut p);
        p.run(EffectsSet {
            preset: Some(preset),
            ..EffectsSet::of()
        });
        p.play().expect("plays");
        p.seek(330.0);
        p.0.advance(STEP, SEEN);
        let mut l = listening(&p);
        let start = std::time::Instant::now();
        let turn = l.turn(p.state(), None);
        let took = start.elapsed();
        assert!(matches!(turn, Turn::Anew(_)));
        println!("{preset:?}: {took:?}");
        // A computer that is busy needs longer than the 2 ms it takes else, but not that much.
        assert!(took.as_millis() < 250, "{took:?}");
    }
}

/// What cannot be worked out is not tried again in every turn.
#[test]
fn a_ghost_that_cannot_be_heard_is_tried_once() {
    let mut p = playback();
    let gold = [GhostKey::Medal(Medal::Gold)];
    p.0.want_sounds(&gold);
    let slice = p.0.next_slice().expect("a job");
    p.0.job_broke(slice.job);
    assert!(matches!(p.0.job(slice.job), Some(JobState::Failed(_))));
    for _ in 0..3 {
        p.0.want_sounds(&gold);
        assert!(p.0.next_slice().is_none());
    }
    // It still has an engine.
    assert_eq!(p.state().worth_of(gold[0]), Worth::WorkedOut);
}

/// The files of the ground are read where the game is, and the rest is a job.
#[test]
fn the_ground_is_made_by_a_job() {
    let mut p = playback();
    let forget = |p: &mut Playback| p.0.race_mut().expect("a race").grounds = Default::default();
    forget(&mut p);
    p.0.want_sounds(&[GhostKey::Medal(Medal::Gold)]);
    let balloon = p.0.next_ground().expect("asked for");
    p.0.build_ground(balloon, Box::new(|| Ok(crate::made_up::ground())));
    let ground = |p: &Playback| p.state().race.as_ref().is_some_and(|r| r.world().is_some());
    assert!(!ground(&p) && p.0.next_ground().is_none());
    let mut slice = p.0.next_slice().expect("a job");
    assert!(slice.go(|| false), "in one piece");
    p.0.give_back(slice);
    assert!(ground(&p));

    // One that cannot be made says so, once.
    forget(&mut p);
    p.run(DriveStart::of());
    let mut asked = 0;
    for _ in 0..4 {
        p.0.advance(STEP, SEEN);
        p.0.start_jobs();
        if let Some(balloon) = p.0.next_ground() {
            asked += 1;
            p.0.build_ground(balloon, Box::new(|| Err("no".into())));
        }
        while let Some(mut slice) = p.0.next_slice() {
            slice.go(|| true);
            p.0.give_back(slice);
        }
    }
    assert_eq!((asked, p.state().drive.is_on()), (1, false));
}

/// The physics lab has its camera behind the car, and so the ears are there: on board it sounds as with the near camera.
#[test]
fn the_ears_go_with_the_labs_camera() {
    let heard = |camera: CarCamera, has_lab: bool, room: bool| {
        let mut p = playback();
        finish_jobs(&mut p.0);
        on(&mut p);
        p.run(CameraChoose {
            camera: Some(camera.into()),
            ..CameraChoose::of()
        });
        if has_lab {
            p.0.call(Caller::Person, "physics.open", serde_json::json!({}))
                .expect("opens");
        }
        p.play().expect("plays");
        let seen = Report {
            no_room_for_the_lab: !room,
            ..SEEN
        };
        let mut l = listening(&p);
        let mut all = Vec::new();
        for _ in 0..200 {
            p.0.advance(512.0 / 30_631.0, seen);
            if let Turn::On(steps) | Turn::Anew(steps) = l.turn(p.state(), None) {
                all.extend(steps);
            }
        }
        assert!(all.len() > 100);
        all
    };
    let (near, bumper) = (CarCamera::Near, CarCamera::Bumper);
    let plain = heard(bumper, false, true);
    assert!(plain != heard(near, false, true));
    assert!(heard(bumper, true, true) == heard(near, false, true));
    assert!(heard(bumper, true, false) == plain, "a phone has no lab");
}

/// The same for whoever drives.
#[test]
fn a_drivers_ears_go_with_the_labs_camera() {
    let heard = |camera: CarCamera, has_lab: bool| {
        let mut p = playback();
        on(&mut p);
        p.run(CameraChoose {
            camera: Some(camera.into()),
            ..CameraChoose::of()
        });
        if has_lab {
            p.0.call(Caller::Person, "physics.open", serde_json::json!({}))
                .expect("opens");
        }
        p.run(DriveStart::of());
        let mut l = listening(&p);
        let mut all = Vec::new();
        for i in 0..1500 {
            p.0.advance(1.0 / 144.0, SEEN);
            host(&mut p);
            if i == 20 {
                p.0.press(Buttons::ACCELERATE);
            }
            if let Turn::On(steps) | Turn::Anew(steps) = l.turn(p.state(), None) {
                all.extend(steps);
            }
        }
        assert!(all.len() > 300, "{}", all.len());
        all
    };
    let (near, bumper) = (CarCamera::Near, CarCamera::Bumper);
    let in_the_lab = heard(bumper, true);
    assert!(in_the_lab == heard(near, true), "it is behind the car");
    // The near camera goes on board in the loop of this drive, and the lab's does not.
    assert!(in_the_lab != heard(near, false));
    assert!(in_the_lab != heard(bumper, false));
}

/// The ears are where the chosen camera of the game is, for whoever watches and for whoever drives. As it is seen, so it is heard.
#[test]
fn the_ears_are_at_the_chosen_camera() {
    use crate::{CarCamera, Chase};
    let mut heard = Vec::new();
    for camera in CarCamera::ALL {
        let mut p = playback();
        finish_jobs(&mut p.0);
        // Without the game's files it is as near as the near one.
        p.0.race_mut().expect("a race").cameras.far.distance *= 4;
        on(&mut p);
        p.run(CameraChoose {
            camera: Some(camera.into()),
            ..CameraChoose::of()
        });
        p.play().expect("plays");
        let (mut own, mut told) = (listening(&p), listening(&p));
        let mut chase = Chase::new(p.state().race.as_ref().expect("a race").cameras);
        let mut all = Vec::new();
        for _ in 0..200 {
            p.0.advance(512.0 / 30_631.0, SEEN);
            let s = p.state();
            let (key, _) = s.focus().expect("somebody");
            let watched = s.watched(key).expect("there");
            let step = s.own_ticks(key).floor() as i64;
            let shot = chase.shot(&watched, &s.cameras(), step);
            let eyes = Eyes {
                camera: shot.expect("records").matrix,
                follows: true,
            };
            let (a, b) = (own.turn(s, None), told.turn(s, Some(&eyes)));
            // One step at a time, so that both ears are there in each.
            if let (Turn::On(a), Turn::On(b)) = (a, b) {
                assert_eq!(a, b, "{camera:?} {step}");
                all.extend(a);
            }
        }
        assert!(all.len() > 100);
        heard.push(all);
    }
    assert!(heard[0] != heard[1] && heard[1] != heard[2] && heard[0] != heard[2]);
}

/// A puzzle's "go" comes one update later than a race's, and its first record with it. What is heard and seen of a drive is in the same steps on both.
#[test]
fn a_puzzle_is_heard_in_step_with_its_picture() {
    use tmds_sim::{Buttons, RunStart};
    let race = crate::made_up::laps_race();
    let world = race.world().expect("a ground").clone();
    let puzzle = world.clone().with_rules(tmds_sim::Rules::Puzzle);
    let keys = [Buttons::ACCELERATE; 700];
    let of = |w| Motion::from_buttons(w, &RunStart::default(), &keys);
    let (a, b) = (of(&world), of(&puzzle));
    let is_go = |m: &Moment| m.go;
    assert_eq!((when(&a, is_go), when(&b, is_go)), (vec![0], vec![1]));
    let mut moved = false;
    for step in -180..500 {
        let (Some(a), Some(b)) = (a.at(step), b.at(step)) else {
            break;
        };
        assert_eq!(a.frame, b.frame, "step {step}");
        moved |= step > 100;
    }
    assert!(moved);
}
