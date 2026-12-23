//! What an agent sees, and the named fields of a car (`docs/studio/training.md` 3 and 4).

use tmds_sim::State;
use tmds_sim::math::{kmh, to_f64};

use crate::cars::Car;
use crate::course::Course;
use crate::line::{V3, dot, minus, plain};

/// Numbers in an observation.
pub const OBSERVATION: usize = 57;
/// Nothing in it is larger, whatever the car does.
pub const LIMIT: f32 = 5.0;
/// The places ahead on the line.
pub const AHEAD_M: [f32; 10] = [5.0, 10.0, 15.0, 20.0, 30.0, 40.0, 55.0, 70.0, 90.0, 110.0];

fn number(raw: i32) -> f32 {
    to_f64(raw) as f32
}

pub fn observe(course: &Course, car: &Car, out: &mut [f32]) {
    let c = &car.state.car;
    let axes = [c.body.forward, c.body.left, c.body.up].map(plain);
    let place = plain(c.body.position);
    // As seen from the car: forward, left, up.
    let seen = |v: V3| axes.map(|a| dot(a, v));
    let mut at = 0;
    let mut put = |values: &[f32], over: f32| {
        for v in values {
            out[at] = (v / over).clamp(-LIMIT, LIMIT);
            at += 1;
        }
    };
    put(&seen(plain(c.velocity)), 50.0);
    put(&seen(plain(c.spin)), 5.0);
    put(&axes.map(|a| a[1]), 1.0);
    put(&c.wheels.map(|w| f32::from(u8::from(w.touches))), 1.0);
    put(&[c.steps_in_air.clamp(0, 60) as f32], 60.0);
    put(
        &[c.steering, c.slowed_steering, c.lost_grip, c.pull_factor].map(number),
        1.0,
    );
    put(&[c.gear as f32], 5.0);
    put(&[f32::from(u8::from(c.on_trap))], 1.0);
    put(&seen(minus(course.line.place(car.at_m), place)), 10.0);
    put(&seen(course.line.direction(car.at_m)), 1.0);
    for ahead in AHEAD_M {
        put(
            &seen(minus(course.line.place(car.at_m + ahead), place)),
            ahead,
        );
    }
    put(&[car.to_next_gate_m(course)], 100.0);
    debug_assert_eq!(at, OBSERVATION);
}

/// How a field of a car is read: some numbers for each car.
#[derive(Clone, Copy)]
pub enum Field {
    Floats(usize, fn(&State, &mut [f32])),
    Whole(fn(&State) -> i32),
    Truth(usize, fn(&State, &mut [bool])),
}

/// The fields that every state has, by their names with their units.
pub const FIELDS: [(&str, Field); 19] = {
    use Field::{Floats, Truth, Whole};
    [
        (
            "position_m",
            Floats(3, |s, o| o.copy_from_slice(&plain(s.car.body.position))),
        ),
        (
            "velocity_m_per_s",
            Floats(3, |s, o| o.copy_from_slice(&plain(s.car.velocity))),
        ),
        (
            "forward",
            Floats(3, |s, o| o.copy_from_slice(&plain(s.car.body.forward))),
        ),
        (
            "up",
            Floats(3, |s, o| o.copy_from_slice(&plain(s.car.body.up))),
        ),
        (
            "left",
            Floats(3, |s, o| o.copy_from_slice(&plain(s.car.body.left))),
        ),
        (
            "spin_rad_per_s",
            Floats(3, |s, o| o.copy_from_slice(&plain(s.car.spin))),
        ),
        (
            "speed_m_per_s",
            Floats(1, |s, o| o[0] = number(s.car.speed)),
        ),
        ("steering", Floats(1, |s, o| o[0] = number(s.car.steering))),
        ("race_time_s", Floats(1, |s, o| o[0] = number(s.race.clock))),
        // The speedometer's whole number.
        ("kmh", Whole(|s| kmh(s.car.speed))),
        ("gear", Whole(|s| s.car.gear)),
        ("steps_in_air", Whole(|s| s.car.steps_in_air)),
        ("checkpoints", Whole(|s| s.race.checkpoints_passed as i32)),
        ("laps_left", Whole(|s| s.race.laps_left)),
        ("respawns", Whole(|s| s.race.respawn_count as i32)),
        (
            "wheels_touch",
            Truth(4, |s, o| {
                for (o, w) in o.iter_mut().zip(&s.car.wheels) {
                    *o = w.touches;
                }
            }),
        ),
        ("started", Truth(1, |s, o| o[0] = s.race.started)),
        ("finished", Truth(1, |s, o| o[0] = s.race.finish_time != 0)),
        ("stopped", Truth(1, |s, o| o[0] = s.stopped.is_some())),
    ]
};

pub fn field(name: &str) -> Option<Field> {
    FIELDS.iter().find(|f| f.0 == name).map(|f| f.1)
}
