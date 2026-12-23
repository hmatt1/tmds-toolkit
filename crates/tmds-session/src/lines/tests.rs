//! The lines of ghosts: where they run, what the colours say, and the commands.

use serde_json::{Value as Json, json};
use tmds_core::ghosts::{CarSample, Ghost, Interpolation, Medal, RecordWriter, TICK};
use tmds_core::tracks::Mtx43;

use super::*;
use crate::made_up::{Drive, Playback, crowd, ghost, playback};
use crate::race::Recording;
use crate::{By, Caller, Kind};

const GOLD: GhostKey = GhostKey::Medal(Medal::Gold);
const SCRIPT: Caller = Caller::Connection(1);

/// A drive through these places, one per step, looking along `ahead`.
fn driven(places: &[[f64; 3]], ahead: [f64; 3]) -> Arc<Driver> {
    let f = |v: f64| (v * 4096.0).round() as i32;
    let mut stream = Vec::new();
    let mut w = RecordWriter::default();
    let forward = ahead.map(f);
    for p in places {
        let car = CarSample {
            matrix: Mtx43 {
                m: [
                    [forward[2], 0, -forward[0]],
                    [0, 4096, 0],
                    forward,
                    p.map(f),
                ],
            },
            steering: 0,
            body_roll: 0,
            compression: [200; 4],
        };
        stream.extend_from_slice(w.write(&car, true).as_bytes());
    }
    let mut out = Vec::new();
    let finish = (places.len() as u32 - 1) * TICK as u32;
    for v in [4, finish, stream.len() as u32, 1, 1, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(stream);
    let ghost = Ghost::decode(&out).expect("a valid ghost");
    assert_eq!(ghost.records().len(), places.len());
    Arc::new(Driver::new(ghost, None))
}

/// Along +z with these speeds, in u per step.
fn at_speeds(speeds: &[f64]) -> Vec<[f64; 3]> {
    let mut z = 100.0;
    let mut out = vec![[320.0, 5.0, z]];
    for v in speeds {
        z += v;
        out.push([320.0, 5.0, z]);
    }
    out
}

const PER_STEP: f32 = (RECORDS_PER_SECOND * 3.6) as f32;

fn near(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() <= by
}

// --- where it runs ------------------------------------------------------------------------------------------

/// Whatever is left out: at every step the line says where the car was, how fast, and how it stood.
#[test]
fn a_line_with_fewer_points_tells_the_same() {
    // Standing, speeding up, a bend, braking hard, standing, and off again.
    let mut places = vec![[320.0, 5.0, 100.0]; 30];
    let (mut speed, mut turn, mut at) = (0.0_f64, 0.0_f64, [320.0, 5.0, 100.0]);
    for i in 0..500 {
        match i {
            0..120 => speed += 0.01,
            120..260 => turn += 0.015,
            300..320 => speed = (speed - 0.07).max(0.0),
            320..400 => speed = 0.0,
            400.. => speed += 0.012,
            _ => {}
        }
        at[0] += speed * turn.sin();
        at[2] += speed * turn.cos();
        places.push(at);
    }
    let d = driven(&places, [0.0, 0.0, 1.0]);
    let path = d.path();
    let speeds = d.values(LineBy::Speed);
    assert!(path.windows(2).all(|w| w[0].b == w[1].a), "one piece");
    assert!(path.windows(2).all(|w| w[0].steps[1] == w[1].steps[0]));
    assert!(path.len() < places.len() / 2, "{} stretches", path.len());
    let mut covered = 0;
    for s in &path {
        let [from, to] = s.steps;
        assert_eq!(s.up, [[0.0, 1.0, 0.0]; 2]);
        for i in from..=to {
            let t = (i - from) as f32 / (to - from) as f32;
            let said = mix(s.a, s.b, t);
            let mut was = d.ghost.records()[i].position().map(|v| v as f32 / 4096.0);
            was[1] += LINE_HEIGHT;
            let off = length(sub(said, was));
            assert!(off <= LINE_STEP + 0.01, "step {i}: {off}");
            let speed = speeds[from] + (speeds[to] - speeds[from]) * t;
            // While it creeps the line may stay behind; else it is close.
            if length(sub(s.b, s.a)) >= LINE_STEP {
                assert!(near(speed, speeds[i], FASTER + 0.1), "step {i}");
            }
            covered += 1;
        }
    }
    assert!(covered >= 500);
    // Where nothing moves there is no line at all.
    assert!(
        driven(&[[320.0, 5.0, 100.0]; 20], [0.0, 0.0, 1.0])
            .path()
            .is_empty()
    );
}

/// Back at a checkpoint: no line leads there, and no speed.
#[test]
fn a_jump_is_a_gap() {
    let mut places = at_speeds(&[1.0; 50]);
    places.extend(at_speeds(&[1.0; 50]));
    let d = driven(&places, [0.0, 0.0, 1.0]);
    assert!(d.ghost.is_jump(51));
    let path = d.path();
    let gaps: Vec<_> = path.windows(2).filter(|w| w[0].b != w[1].a).collect();
    assert_eq!(gaps.len(), 1);
    assert_eq!((gaps[0][0].steps[1], gaps[0][1].steps[0]), (50, 51));
    for by in LineBy::ALL {
        let all = d.values(by);
        assert_eq!(all.len(), 102, "{by:?}");
        // Nothing of the 50 u back is in them: around the jump all is as before it.
        let there = &all[30..70];
        assert!(
            there.iter().all(|v| near(*v, all[20], 0.5)),
            "{by:?}: {there:?}"
        );
    }
}

// --- what the colours stand for -----------------------------------------------------------------------------

#[test]
fn the_values_are_what_they_say() {
    // Half a second even, then 0.01 u per step faster in every step, then even again.
    let mut speeds = vec![0.5; 40];
    speeds.extend((1..=60).map(|i| 0.5 + f64::from(i) * 0.01));
    speeds.extend([1.1; 40]);
    let d = driven(&at_speeds(&speeds), [0.0, 0.0, 1.0]);
    let speed = d.values(LineBy::Speed);
    assert_eq!(speed[0], 0.0, "standing at the start");
    assert!(near(speed[20], 0.5 * PER_STEP, 0.2) && near(speed[130], 1.1 * PER_STEP, 0.2));
    // The same as the bar shows, but for its whole numbers.
    for i in [20, 70, 130] {
        let shown = d.ghost.speed_kmh(i).expect("there") as f32;
        assert!(
            (0.0..1.01).contains(&(speed[i] - shown)),
            "{} {shown}",
            speed[i]
        );
    }
    let faster = d.values(LineBy::Acceleration);
    let want = 0.01 * PER_STEP * RECORDS_PER_SECOND as f32;
    assert!(near(faster[70], want, 1.0), "{} for {want}", faster[70]);
    assert!(near(faster[25], 0.0, 0.5) && near(faster[125], 0.0, 0.5));
    let slide = d.values(LineBy::Slide);
    assert!(slide.iter().all(|v| near(*v, 0.0, 0.1)));
    assert!(
        d.values(LineBy::Height)
            .iter()
            .all(|v| near(*v, 5.0, 0.001))
    );
    // Looking 30 degrees beside the way it goes; backwards is no slide; and falling is none either.
    let (sin, cos) = 30f64.to_radians().sin_cos();
    for (ahead, want) in [([sin, 0.0, cos], 30.0), ([0.0, 0.0, -1.0], 0.0)] {
        let d = driven(&at_speeds(&[1.0; 20]), ahead);
        let slide = d.values(LineBy::Slide);
        assert!(slide.iter().all(|v| near(*v, want, 0.2)), "{slide:?}");
    }
    let falls: Vec<[f64; 3]> = (0..20)
        // Hardly to the side.
        .map(|i| [320.0 + f64::from(i) * 0.02, 50.0 - f64::from(i), 100.0])
        .collect();
    assert_eq!(
        driven(&falls, [0.0, 0.0, 1.0]).values(LineBy::Slide),
        [0.0; 20]
    );
}

/// Puts these drives into the places of gold, silver and bronze.
fn race_of(speeds: [&[f64]; 3]) -> Playback {
    let mut p = playback();
    let race = p.0.race_mut().expect("a race");
    for (e, speeds) in race.ghosts.iter_mut().zip(speeds) {
        e.recording = Recording::Ready(driven(&at_speeds(speeds), [0.0, 0.0, 1.0]));
    }
    p
}

#[test]
fn a_range_is_found_or_given() {
    // About 108, 215 and 323 km/h.
    let mut p = race_of([&[0.5; 100], &[1.0; 100], &[1.5; 100]]);
    let mut spreads = Spreads::default();
    let silver = GhostKey::Medal(Medal::Silver);
    let by = |range| Gradient {
        range,
        ..Gradient::default()
    };
    let shown = by(LineRange::Shown);
    let range = |p: &Playback, key, g: &Gradient, s: &mut Spreads| p.state().line_range(key, g, s);
    // Gold alone, in tens around it; then with silver, the same for both.
    assert_eq!(range(&p, GOLD, &shown, &mut spreads), [100.0, 110.0]);
    p.show([false, true, true]);
    for key in [GOLD, silver] {
        assert_eq!(range(&p, key, &shown, &mut spreads), [100.0, 220.0]);
    }
    let own = by(LineRange::Ghost);
    assert_eq!(range(&p, GOLD, &own, &mut spreads), [100.0, 110.0]);
    assert_eq!(range(&p, silver, &own, &mut spreads), [210.0, 220.0]);
    let fixed = by(LineRange::Fixed(Fixed {
        min: 5050,
        max: 30000,
    }));
    assert_eq!(range(&p, silver, &fixed, &mut spreads), [50.5, 300.0]);
    // A start from standing and one bad moment do not take up the colours.
    let mut speeds: Vec<f64> = (0..5).map(|i| f64::from(i) * 0.1).collect();
    speeds.extend([1.0; 300]);
    speeds[150] = 3.0;
    p = race_of([&speeds, &[], &[]]);
    let mut spreads = Spreads::default();
    assert_eq!(range(&p, GOLD, &shown, &mut spreads), [210.0, 220.0]);
    // It is another recording under the same name: nothing old is told of it.
    let race = p.0.race_mut().expect("a race");
    race.ghosts[0].recording = Recording::Ready(driven(&at_speeds(&[0.5; 100]), [0.0, 0.0, 1.0]));
    assert_eq!(range(&p, GOLD, &shown, &mut spreads), [100.0, 110.0]);
    assert_eq!(spreads.own.len(), 1, "and nothing old is kept");
    // However many lines ask, it is worked out once for each value.
    let before = spreads.counted;
    for _ in 0..100 {
        range(&p, GOLD, &shown, &mut spreads);
        range(&p, silver, &shown, &mut spreads);
    }
    assert_eq!(spreads.counted, before);
}

// --- colours ------------------------------------------------------------------------------------------------

/// How a person who has no cones for green (or red) sees a colour, after Viénot, Brettel and Mollon (1999), in linear light.
fn as_seen(Rgb(c): Rgb, without_green: bool) -> Rgb {
    let linear = c.map(|v| (f32::from(v) / 255.0).powf(2.2));
    let [r, g, b] = linear;
    let (yellow, blue) = if without_green {
        (0.29275 * r + 0.70725 * g, -0.02234 * r + 0.02234 * g + b)
    } else {
        (0.11238 * r + 0.88762 * g, 0.00401 * r - 0.00401 * g + b)
    };
    let screen = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
    Rgb([screen(yellow), screen(yellow), screen(blue)])
}

fn difference(a: Rgb, b: Rgb) -> f32 {
    length(sub(a.to_oklab(), b.to_oklab()))
}

#[test]
fn colours_change_evenly() {
    // There and back.
    for c in [
        [0, 0, 0],
        [255, 255, 255],
        [255, 0, 0],
        [12, 200, 77],
        [250, 220, 40],
    ] {
        assert_eq!(Rgb::from_oklab(Rgb(c).to_oklab()), Rgb(c));
    }
    for p in &PRESETS {
        let g = Gradient {
            stops: p.stops(),
            ..Gradient::default()
        };
        assert_eq!(g.check(), Ok(()));
        // The chosen colours are met exactly.
        for s in &g.stops {
            assert_eq!(
                g.colour_at(f32::from(s.at) / 1000.0),
                s.colour,
                "{}",
                p.name
            );
        }
        // Between two of them each step looks as large as the others.
        for (i, w) in g.stops.windows(2).enumerate() {
            let at = |t: f32| (f32::from(w[0].at) + f32::from(w[1].at - w[0].at) * t) / 1000.0;
            let whole = difference(w[0].colour, w[1].colour);
            for k in 0..8 {
                let (a, b) = (k as f32 / 8.0, (k + 1) as f32 / 8.0);
                let step = difference(g.colour_at(at(a)), g.colour_at(at(b)));
                assert!(
                    near(step, whole / 8.0, 0.006),
                    "{} {i} {k}: {step} of {whole}",
                    p.name
                );
            }
        }
        let ramp = g.ramp();
        assert_eq!(ramp[0], g.stops[0].colour.0);
        assert_eq!(ramp[RAMP - 1], g.stops[g.stops.len() - 1].colour.0);
    }
    assert_eq!(
        Gradient::default().stops,
        PRESETS[0].stops(),
        "green, yellow, red"
    );
}

/// Whoever sees red and green alike can order the colours of the presets that say so: each step is brighter, and no two places that are
/// a quarter apart look the same. The first preset is not one of them, and does not say so.
#[test]
fn presets_for_all_eyes_can_be_read_by_all() {
    let reads = |p: &LinePreset, without_green| {
        let g = Gradient {
            stops: p.stops(),
            ..Gradient::default()
        };
        let seen: Vec<Rgb> = (0..=16)
            .map(|i| as_seen(g.colour_at(i as f32 / 16.0), without_green))
            .collect();
        let brighter = seen
            .windows(2)
            .all(|w| w[1].to_oklab()[0] > w[0].to_oklab()[0] + 0.01);
        let apart = seen.windows(5).all(|w| difference(w[0], w[4]) > 0.08);
        brighter && apart
    };
    let mut all = 0;
    for p in &PRESETS {
        for without_green in [true, false] {
            let can = reads(p, without_green);
            assert_eq!(
                can, p.for_all_eyes,
                "{}, without green: {without_green}",
                p.name
            );
        }
        all += usize::from(p.for_all_eyes);
    }
    assert!(all >= 2);
}

// --- commands -----------------------------------------------------------------------------------------------

fn call(p: &mut Playback, who: Caller, name: &str, params: Json) -> Result<Json, crate::Error> {
    p.0.call(who, name, params)
}

fn is(p: &mut Playback, ghost: Option<&str>) -> Json {
    let params = ghost.map_or(json!({}), |g| json!({ "ghost": g }));
    call(p, SCRIPT, "lines.get", params).expect("tells")
}

#[test]
fn a_ghost_goes_with_all_others_but_where_it_differs() {
    let mut p = crowd(2);
    let set = |p: &mut Playback, params| {
        call(p, Caller::Person, "lines.set", params).expect("sets");
    };
    let usual = is(&mut p, None);
    assert_eq!(usual["shown"], false);
    assert_eq!(
        (&usual["width"], &usual["width_in"]),
        (&json!(3.0), &json!("screen"))
    );
    assert_eq!(
        (&usual["part"], &usual["through"]),
        (&json!("whole"), &json!("faint"))
    );
    assert_eq!(
        (&usual["colour"], &usual["legend"]),
        (&json!("own"), &json!(true))
    );

    set(&mut p, json!({ "shown": true, "width": 6 }));
    set(
        &mut p,
        json!({ "ghosts": ["g1", "gold"], "colour": "#ff8800", "width": 9 }),
    );
    set(&mut p, json!({ "opacity": 0.5 }));
    for (ghost, width, colour, as_all_others) in [
        (None, 6.0, json!("own"), true),
        (Some("silver"), 6.0, json!("own"), true),
        (Some("gold"), 9.0, json!("#ff8800"), false),
        (Some("g1"), 9.0, json!("#ff8800"), false),
    ] {
        let l = is(&mut p, ghost);
        let got = (&l["shown"], &l["width"], &l["opacity"]);
        assert_eq!(got, (&json!(true), &json!(width), &json!(0.5)), "{ghost:?}");
        assert_eq!(
            (&l["colour"], &l["as_all_others"]),
            (&colour, &json!(as_all_others)),
            "{ghost:?}"
        );
    }
    // Back to what holds for all, field by field.
    set(
        &mut p,
        json!({ "ghosts": "gold", "colour": null, "width": null }),
    );
    let gold = is(&mut p, Some("gold"));
    assert_eq!(
        (&gold["as_all_others"], &gold["width"]),
        (&json!(true), &json!(6.0))
    );
    // Its own colour again, though all others have a gradient.
    set(&mut p, json!({ "colour": { "by": "speed" } }));
    assert_eq!(is(&mut p, Some("gold"))["colour"]["by"], "speed");
    set(&mut p, json!({ "ghosts": "gold", "colour": "own" }));
    assert_eq!(is(&mut p, Some("gold"))["colour"], "own");
    assert_eq!(is(&mut p, Some("silver"))["colour"]["by"], "speed");
    // Off for one, though on for all.
    set(&mut p, json!({ "ghosts": "g2", "shown": false }));
    assert_eq!(is(&mut p, Some("g2"))["shown"], false);
    assert_eq!(is(&mut p, None)["shown"], true);
    // What a ghost had goes and comes with it.
    let who = Caller::Person;
    call(&mut p, who, "ghosts.remove", json!({ "ghosts": "g1" })).expect("removes");
    let gone = Part::Line(Some(Whose::Own(1)), LineField::Colour);
    assert_eq!(p.state().doc.get(gone), None);
    call(&mut p, who, "edit.undo", json!({})).expect("undoes");
    assert_eq!(is(&mut p, Some("g1"))["colour"], "#ff8800");
}

/// What `lines.get` tells can be given to `lines.set` again, and is the same then.
#[test]
fn what_is_told_can_be_set() {
    let mut p = playback();
    let stops = json!([{ "share": 0.0, "colour": "#0000ff" }, { "share": 0.25, "colour": "#00ff00" }, { "share": 1.0, "colour": "#ffffff" }]);
    for range in [
        json!("shown"),
        json!("ghost"),
        json!({ "min": -5.25, "max": 80.0 }),
    ] {
        let colour = json!({ "by": "height", "stops": stops, "range": range });
        let sent = json!({ "colour": colour, "width": 0.75, "width_in": "world", "part": "next", "next_s": 2.5 });
        call(&mut p, SCRIPT, "lines.set", sent).expect("sets");
        let first = is(&mut p, None);
        assert_eq!(first["colour"], colour);
        assert_eq!(
            (&first["width"], &first["next_s"]),
            (&json!(0.75), &json!(2.5))
        );
        let (again, before) = (first.clone(), p.state().doc.clone());
        call(&mut p, SCRIPT, "lines.set", again.clone()).expect("sets what is");
        assert!(p.state().doc == before, "nothing has changed");
        call(&mut p, SCRIPT, "lines.set", json!({ "colour": null })).expect("resets");
        assert_eq!(is(&mut p, None)["colour"], "own");
        call(&mut p, SCRIPT, "lines.set", again).expect("sets it again");
        assert_eq!(is(&mut p, None), first);
    }
    // For a ghost, too: whatever it has by itself, or nothing; and nothing is changed by giving it what it has.
    for own in [
        json!({}),
        json!({ "colour": "own", "width": 2 }),
        json!({ "part": "driven", "shown": true, "through": "full" }),
    ] {
        call(
            &mut p,
            SCRIPT,
            "lines.set",
            json!({ "ghosts": "gold", "as_all_others": true }),
        )
        .expect("joins");
        let mut set = own.clone();
        set["ghosts"] = json!("gold");
        call(&mut p, SCRIPT, "lines.set", set).expect("sets");
        let first = is(&mut p, Some("gold"));
        assert_eq!(first["as_all_others"], own == json!({}));
        let mut again = first.clone();
        again["ghosts"] = json!("gold");
        let before = p.state().doc.clone();
        call(&mut p, SCRIPT, "lines.set", again.clone()).expect("takes what was told");
        assert!(p.state().doc == before, "{own}");
        // Onto another one, which then looks the same and has as much of its own.
        again["ghosts"] = json!("silver");
        call(&mut p, SCRIPT, "lines.set", again).expect("takes what was told");
        assert_eq!(is(&mut p, Some("silver")), first);
        call(
            &mut p,
            SCRIPT,
            "lines.set",
            json!({ "ghosts": "silver", "as_all_others": true }),
        )
        .expect("joins");
        assert_eq!(is(&mut p, Some("silver"))["as_all_others"], true);
    }
    // The least that has to be said.
    let least = json!({ "colour": { "by": "speed" } });
    call(&mut p, SCRIPT, "lines.set", least).expect("sets");
    let g = p.state().line(GOLD);
    assert_eq!(
        g.gradient().map(|g| (**g).clone()),
        Some(Gradient::default())
    );
}

#[test]
fn a_width_and_a_part_go_with_their_kind() {
    let mut p = playback();
    let mut set = |params: Json| {
        call(&mut p, SCRIPT, "lines.set", params).expect("sets");
        let l = is(&mut p, None);
        (
            l["width"].as_f64(),
            l["width_in"].clone(),
            l["part"].clone(),
            l["next_s"].as_f64(),
        )
    };
    let whole = |w, of: &str| (Some(w), json!(of), json!("whole"), Some(3.0));
    assert_eq!(set(json!({ "width": 20 })), whole(20.0, "screen"));
    // 20 points are not 20 u.
    assert_eq!(set(json!({ "width_in": "world" })), whole(0.5, "world"));
    assert_eq!(set(json!({ "width": 4 })), whole(4.0, "world"));
    assert_eq!(set(json!({ "width": null })), whole(3.0, "screen"));
    let next = |s| (Some(3.0), json!("screen"), json!("next"), Some(s));
    assert_eq!(set(json!({ "part": "next" })), next(3.0));
    assert_eq!(set(json!({ "next_s": 8 })), next(8.0));
    assert_eq!(set(json!({ "part": "whole" })).2, "whole");
    assert_eq!(set(json!({ "part": "next" })), next(8.0), "as it was");
    assert_eq!(set(json!({ "next_s": null })), next(3.0));
    // The seconds can be chosen before.
    assert_eq!(set(json!({ "part": "driven", "next_s": 5 })).3, Some(5.0));
    assert_eq!(set(json!({ "part": "next" })), next(5.0));
}

#[test]
fn what_makes_no_sense_changes_nothing() {
    let mut p = playback();
    let before = p.state().doc.clone();
    let stop = |at: f64| json!({ "at": at, "colour": "#112233" });
    let by = |stops: Vec<Json>, range: Json| json!({ "colour": { "by": "speed", "stops": stops, "range": range } });
    let two = || vec![stop(0.0), stop(1.0)];
    for (params, field) in [
        (json!({ "width": 41 }), None),
        (json!({ "width": 0.4 }), None),
        (json!({ "width": 9, "width_in": "world" }), None),
        (json!({ "opacity": 0 }), None),
        (json!({ "opacity": 1.1 }), None),
        (json!({ "part": "next", "next_s": 61 }), None),
        (json!({ "part": "some" }), Some("part")),
        (json!({ "through": "maybe" }), Some("through")),
        (json!({ "colour": "red" }), Some("colour")),
        (json!({ "colour": "#12345" }), Some("colour")),
        (json!({ "colour": "#+12345" }), Some("colour")),
        (json!({ "colour": { "by": "luck" } }), Some("colour")),
        (by(vec![stop(0.0)], json!("shown")), Some("colour")),
        (by(vec![stop(0.0); 9], json!("shown")), Some("colour")),
        (
            by(vec![stop(0.5), stop(0.2)], json!("shown")),
            Some("colour"),
        ),
        (
            by(vec![stop(0.0), stop(1.5)], json!("shown")),
            Some("colour"),
        ),
        (by(two(), json!({ "min": 100, "max": 100 })), Some("colour")),
        (by(two(), json!({ "min": 0, "max": 1e12 })), Some("colour")),
        (by(two(), json!("all")), Some("colour")),
        (json!({ "ghosts": "g7", "shown": true }), None),
    ] {
        let e = call(&mut p, SCRIPT, "lines.set", params.clone()).expect_err("refused");
        let kind = if params["ghosts"] == "g7" {
            Kind::NotFound
        } else {
            Kind::Invalid
        };
        assert_eq!(e.kind, kind, "{params}: {e}");
        if let Some(f) = field {
            let named = e.data.iter().any(|(k, v)| *k == "field" && v == f);
            assert!(named, "{params}: {:?}", e.data);
        }
        assert!(p.state().doc == before, "{params}");
    }
}

/// A slider is one step however long it is dragged, and what somebody else changes of the same lines meanwhile is not taken along.
#[test]
fn a_dragged_slider_is_one_step() {
    let mut p = playback();
    let person = Caller::Person;
    let drag = By {
        who: person,
        drag: Some(7),
    };
    p.0.run(
        person,
        LinesSet {
            shown: true.into(),
            ..LinesSet::of()
        }
        .into(),
    )
    .expect("shows");
    for i in 0..60 {
        let width = f64::from(i) * 0.2 + 4.0;
        let set = LinesSet {
            width: width.into(),
            ..LinesSet::of()
        };
        p.0.run(drag, set.into()).expect("sets");
        if i == 30 {
            let other = json!({ "opacity": 0.3 });
            call(&mut p, SCRIPT, "lines.set", other).expect("sets");
        }
    }
    assert_eq!(p.0.history().len(), 3);
    let words: Vec<&str> = p.0.history().words().map(|(_, w)| w).collect();
    assert_eq!(
        words,
        ["Show the lines", "Change the lines", "Change the lines"]
    );
    let undone = call(&mut p, person, "edit.undo", json!({})).expect("undoes");
    assert_eq!(undone["undone"], "Change the lines");
    let l = is(&mut p, None);
    assert_eq!((&l["width"], &l["opacity"]), (&json!(3.0), &json!(0.3)));
    call(&mut p, person, "edit.undo", json!({})).expect("undoes");
    assert_eq!(is(&mut p, None)["shown"], false);
}

#[test]
fn a_legend_says_what_the_colours_mean() {
    let mut p = race_of([&[0.5; 100], &[1.0; 100], &[]]);
    p.show([false, true, true]);
    let legend =
        |p: &mut Playback, ghost: Json| call(p, SCRIPT, "lines.get_legend", ghost).expect("tells");
    let none = legend(&mut p, json!({}));
    assert_eq!((&none["by"], &none["stops"]), (&json!(null), &json!([])));
    let set = json!({ "ghosts": "silver", "colour": { "by": "speed" } });
    call(&mut p, SCRIPT, "lines.set", set).expect("sets");
    assert_eq!(legend(&mut p, json!({}))["by"], json!(null), "gold's");
    let l = legend(&mut p, json!({ "ghost": "silver" }));
    assert_eq!(
        (&l["ghost"], &l["by"], &l["unit"]),
        (&json!("silver"), &json!("speed"), &json!("km/h"))
    );
    assert_eq!((&l["min"], &l["max"]), (&json!(100.0), &json!(220.0)));
    assert_eq!(
        l["stops"][1],
        json!({ "value": 160.0, "colour": "#fadc28" })
    );
}

/// The ghosts that everything is tried with elsewhere.
#[test]
fn a_made_up_ghost_has_a_line() {
    let d = Driver::new(ghost(Drive::Circle, 200), None);
    let path = d.path();
    assert!(path.len() > 20, "{}", path.len());
    let on_the_circle = |p: [f32; 3]| near((p[0] - 320.0).hypot(p[2] - 320.0), 60.0, 0.01);
    assert!(path.iter().all(|s| on_the_circle(s.b)));
}

// --- trails -------------------------------------------------------------------------------------------------

/// Between two steps, too, the line is where the car is shown: that is where a trail ends.
#[test]
fn a_line_goes_through_the_car_between_the_steps() {
    for drive in [Drive::Straight, Drive::Circle] {
        let d = Driver::new(ghost(drive, 200), None);
        let path = d.path();
        for i in 0..790 {
            let ticks = f64::from(i) * 0.25;
            let pose = d.ghost.pose_at(ticks, Interpolation::Linear);
            let m = pose.expect("a car").matrix.m;
            let f = |v: i32| v as f32 / 4096.0;
            let car: V = std::array::from_fn(|k| f(m[3][k]) + f(m[1][k]) * LINE_HEIGHT);
            let is_here = |s: &&Segment| s.steps[0] as f64 <= ticks && ticks <= s.steps[1] as f64;
            // Where the car stands there is no line.
            let Some(s) = path.iter().find(is_here) else {
                continue;
            };
            let t = (ticks - s.steps[0] as f64) / (s.steps[1] - s.steps[0]) as f64;
            let off = length(sub(mix(s.a, s.b, t as f32), car));
            assert!(off < EARLY + 0.05, "{ticks}: {off}");
        }
    }
}

/// What a trail is if nobody says anything, and that everything said about it can be read and given back.
#[test]
fn a_trail_has_a_length_and_a_usual_look() {
    let mut p = playback();
    call(&mut p, SCRIPT, "lines.set", json!({ "shown": true })).expect("sets");
    let whole = is(&mut p, None);
    assert_eq!(p.state().doc.line(None).steps(), None);
    call(&mut p, SCRIPT, "lines.set", json!({ "part": "trail" })).expect("sets");
    let usual = is(&mut p, None);
    let of = |l: &Json| {
        (
            l["width"].clone(),
            l["width_in"].clone(),
            l["opacity"].clone(),
        )
    };
    assert_eq!(of(&usual), (json!(0.7), json!("world"), json!(0.65)));
    assert_eq!(of(&whole), (json!(3.0), json!("screen"), json!(1.0)));
    assert_eq!(usual["trail_s"], 2.5);
    let steps = p.state().doc.line(None).steps().expect("a part");
    assert!(
        (steps[0] + 2.5 * 59.83).abs() < 0.2 && steps[1] == 0.0,
        "{steps:?}"
    );
    // Both lengths are kept apart.
    let both = json!({ "trail_s": 4.5, "next_s": 7 });
    call(&mut p, SCRIPT, "lines.set", both).expect("sets");
    call(&mut p, SCRIPT, "lines.set", json!({ "part": "next" })).expect("sets");
    assert!((p.state().doc.line(None).steps().expect("a part")[1] - 7.0 * 59.83).abs() < 0.2);
    call(
        &mut p,
        SCRIPT,
        "lines.set",
        json!({ "part": "trail", "next_s": null }),
    )
    .expect("sets");
    let l = is(&mut p, None);
    assert_eq!((&l["trail_s"], &l["next_s"]), (&json!(4.5), &json!(3.0)));
    // Another kind of width begins with what is usual for a trail.
    call(&mut p, SCRIPT, "lines.set", json!({ "width_in": "screen" })).expect("sets");
    assert_eq!(of(&is(&mut p, None)).0, 10.0);
    // A whole look given to a ghost that has another part: it looks the same then, also in what is usual for only one of them.
    for (all, one) in [("trail", "whole"), ("whole", "trail")] {
        let reset = json!({ "width": null, "width_in": null, "opacity": null, "part": all });
        call(&mut p, SCRIPT, "lines.set", reset).expect("sets");
        let gold = json!({ "ghosts": "gold", "as_all_others": true, "part": one });
        call(&mut p, SCRIPT, "lines.set", gold).expect("sets");
        let mut look = is(&mut p, None);
        assert_ne!(of(&look), of(&is(&mut p, Some("gold"))));
        look["ghosts"] = json!("gold");
        call(&mut p, SCRIPT, "lines.set", look.clone()).expect("takes what was told");
        look.as_object_mut().expect("an object").remove("ghosts");
        assert_eq!(is(&mut p, Some("gold")), look, "{one} becomes {all}");
    }
    let e = call(&mut p, SCRIPT, "lines.set", json!({ "trail_s": 61 }));
    assert_eq!(e.expect_err("too long").kind, Kind::Invalid);
    // Nothing but the part goes with it, and nothing but the length is the length.
    let words = |p: &Playback| p.0.history().words().last().map(|(_, w)| w.to_owned());
    for (set, said) in [
        (json!({ "trail_s": 5 }), "Change the length of the trails"),
        (
            json!({ "ghosts": "gold", "trail_s": 5 }),
            "Change the length of the trail of gold",
        ),
        (json!({ "trail_s": 6, "opacity": 0.5 }), "Change the lines"),
    ] {
        call(&mut p, Caller::Person, "lines.set", set).expect("sets");
        assert_eq!(words(&p).as_deref(), Some(said));
    }
    let show = json!({ "shown": true, "part": "trail" });
    call(&mut p, SCRIPT, "lines.set", json!({ "shown": false })).expect("sets");
    call(&mut p, Caller::Person, "lines.set", show).expect("sets");
    assert_eq!(words(&p).as_deref(), Some("Show the trails"));
}

/// A trail and the other parts each have a thickness and a strength of their own, for all and for one ghost: what is chosen for the one is not
/// carried over to the other, and is there again when it comes back.
#[test]
fn a_trail_has_its_own_thickness_and_strength() {
    let mut p = playback();
    let mut set = |params: Json| {
        call(&mut p, SCRIPT, "lines.set", params).expect("sets");
        ["gold", "silver"].map(|g| {
            let l = is(&mut p, Some(g));
            let of = |k: &str| l[k].as_f64().expect("a number");
            (of("width"), l["width_in"] == "world", of("opacity"))
        })
    };
    let (line, trail) = ((3.0, false, 1.0), (0.7, true, 0.65));
    assert_eq!(set(json!({ "shown": true })), [line; 2]);
    let thick = (6.0, false, 0.9);
    assert_eq!(set(json!({ "width": 6, "opacity": 0.9 })), [thick; 2]);
    assert_eq!(set(json!({ "part": "trail" })), [trail; 2], "as usual");
    let broad = (1.2, true, 0.4);
    assert_eq!(set(json!({ "width": 1.2, "opacity": 0.4 })), [broad; 2]);
    for part in ["whole", "driven", "next"] {
        assert_eq!(set(json!({ "part": part })), [thick; 2], "{part}");
    }
    assert_eq!(set(json!({ "part": "trail" })), [broad; 2], "and back");
    // In one command they are those of the part it chooses.
    let both = json!({ "part": "whole", "width": 5 });
    assert_eq!(set(both), [(5.0, false, 0.9); 2]);
    // One ghost with a trail, all others with lines: each has what was chosen for its own kind.
    let one = set(json!({ "ghosts": "gold", "part": "trail" }));
    assert_eq!(one, [broad, (5.0, false, 0.9)]);
    let all = json!({ "ghosts": ["gold", "silver"], "opacity": 0.3 });
    assert_eq!(set(all), [(1.2, true, 0.3), (5.0, false, 0.3)]);
    let gone = set(json!({ "ghosts": ["gold", "silver"], "as_all_others": true }));
    assert_eq!(gone, [(5.0, false, 0.9); 2]);
    assert_eq!(
        set(json!({ "part": "trail" })),
        [broad; 2],
        "nothing is left"
    );
    // Each back to what is usual.
    let reset = json!({ "width": null, "width_in": null, "opacity": null });
    assert_eq!(set(reset), [trail; 2]);
    assert_eq!(set(json!({ "part": null })), [(5.0, false, 0.9); 2]);
}

/// The length of one ghost's trail does not tie it to trails, and another part leaves the lengths alone.
#[test]
fn a_length_chooses_no_part() {
    let mut p = playback();
    let mut set = |params: Json| {
        call(&mut p, SCRIPT, "lines.set", params).expect("sets");
        [None, Some("gold")].map(|g| {
            let l = is(&mut p, g);
            let of = |k: &str| l[k].as_f64().expect("a number");
            (l["part"].clone(), of("next_s"), of("trail_s"))
        })
    };
    set(json!({ "shown": true, "part": "trail" }));
    let longer = set(json!({ "ghosts": "gold", "trail_s": 9 }));
    assert_eq!(longer[1], (json!("trail"), 3.0, 9.0));
    // It goes with all others, and has its length again when trails come back.
    let lines = set(json!({ "part": "whole" }));
    assert_eq!(
        lines,
        [(json!("whole"), 3.0, 2.5), (json!("whole"), 3.0, 9.0)]
    );
    set(json!({ "next_s": 7, "trail_s": 4 }));
    let usual = set(json!({ "part": null }));
    assert_eq!(usual[0], (json!("whole"), 7.0, 4.0));
    let reset = set(json!({ "ghosts": "gold", "trail_s": null }));
    assert_eq!(reset[1].2, 4.0);
    assert_eq!(
        set(json!({ "trail_s": null }))[0],
        (json!("whole"), 7.0, 2.5)
    );
}

/// All of a line, whatever part is chosen, has the thickness and the strength of a line.
#[test]
fn all_of_a_line_can_be_asked_for() {
    let mut p = playback();
    let look = json!({ "shown": true, "width": 4, "opacity": 0.8 });
    call(&mut p, SCRIPT, "lines.set", look).expect("sets");
    let line = p.state().line(GOLD);
    let trail = json!({ "part": "trail", "width": 1.5, "opacity": 0.2 });
    call(&mut p, SCRIPT, "lines.set", trail).expect("sets");
    assert_ne!(p.state().line(GOLD), line);
    assert_eq!(p.state().whole_line(GOLD), line);
}

/// Whatever a ghost has of its own, for whichever part: nothing is left once it goes with the others again.
#[test]
fn a_ghost_that_joins_the_others_keeps_nothing() {
    let mut p = playback();
    let mut set = |params: Json| {
        call(&mut p, SCRIPT, "lines.set", params).expect("sets");
    };
    let look = json!({ "ghosts": "gold", "shown": false, "width": 5, "opacity": 0.4, "through": "full", "part": "next", "next_s": 9, "trail_s": 9, "colour": "#123456" });
    set(look);
    let trail = json!({ "ghosts": "gold", "part": "trail", "width": 5, "opacity": 0.4 });
    set(trail);
    use LineField::*;
    let all = [
        Shown,
        Width,
        Opacity,
        Through,
        Part,
        Colour,
        NextMs,
        TrailMs,
        TrailWidth,
        TrailOpacity,
    ];
    let own = |p: &Playback| {
        let s = p.state();
        let whose = Whose::of(s.race.as_ref().expect("a race").source, GOLD);
        let has = |f: &LineField| {
            let part = crate::document::Part::Line(Some(whose), *f);
            s.doc.get(part).is_some()
        };
        assert_eq!(s.doc.has_own_line(whose), all.iter().any(has));
        all.iter().filter(|f| has(f)).count()
    };
    assert_eq!(own(&p), all.len());
    let join = json!({ "ghosts": "gold", "as_all_others": true });
    call(&mut p, SCRIPT, "lines.set", join).expect("joins");
    assert_eq!(own(&p), 0);
}
