//! The few figures that compare the three cars, in everyday units, each with a sentence that says what it means
//! (`docs/formats/cars.md` §5.6: what the game's code supports; there is no single number for handling).

use tmds_core::cars::{CarLibrary, Figures, HUD_SPEED_FACTOR, kmh};
use tmds_core::pieces::Environment;

/// A car's value of a figure.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub amount: f64,
    pub text: String,
}

/// One figure for the three cars.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub name: &'static str,
    pub meaning: &'static str,
    /// By [`Environment::index`]; an error says why it cannot be given.
    pub values: [Result<Value, String>; 3],
}

impl Figure {
    /// How long a car's bar is, as a share of the longest.
    pub fn share(&self, amount: f64) -> f32 {
        let most = self
            .values
            .iter()
            .flatten()
            .map(|v| v.amount)
            .fold(0.0, f64::max);
        if most > 0.0 {
            (amount / most) as f32
        } else {
            0.0
        }
    }
}

/// 100 km/h in the game's units per second (metres per second).
const HUNDRED: f64 = 100.0 / 3.6;

pub fn figures(library: &CarLibrary) -> Vec<Figure> {
    let cars = Environment::ALL.map(|car| library.figures(car).map_err(|e| e.to_string()));
    let raw = |v: i32| f64::from(v) / 4096.0;
    let figure = |name, meaning, of: &dyn Fn(&Figures) -> Result<Value, String>| Figure {
        name,
        meaning,
        values: std::array::from_fn(|k| cars[k].as_ref().map_err(Clone::clone).and_then(of)),
    };
    let time = |speed: f64| {
        move |f: &Figures| {
            let t = f.time_to(speed).map_err(|e| e.to_string())?;
            Ok(Value {
                amount: t,
                text: format!("{t:.1} s"),
            })
        }
    };
    vec![
        figure(
            "Top speed",
            "The fastest the engine can push the car on a flat road. Boost pads get it there sooner, but not beyond it. \
             Long drops and hard landings can: a few of the game's own medal ghosts go much faster for a moment.",
            &|f| {
                let v = kmh(f.top_speed) * HUD_SPEED_FACTOR;
                Ok(Value {
                    amount: v,
                    // The speedometer cuts the decimals off (`Speedometer::update`, `src/hud/speedometer.cpp:97`).
                    text: format!("{:.0} km/h", v.floor()),
                })
            },
        ),
        figure(
            "From 0 to 100 km/h",
            "How long it takes to get going, without boost pads. A shorter bar is better.",
            &time(HUNDRED),
        ),
        figure(
            "From 0 to 200 km/h",
            "How long it takes to get really fast, without boost pads. A shorter bar is better.",
            &time(2.0 * HUNDRED),
        ),
        figure(
            "Braking",
            "How far the car still rolls when you brake fully at 100 km/h. A shorter bar is better.",
            &|f| {
                if f.braking <= 0 {
                    return Err("the car has no brakes".into());
                }
                let d = HUNDRED * HUNDRED / (2.0 * raw(f.braking));
                Ok(Value {
                    amount: d,
                    text: format!("{d:.1} m"),
                })
            },
        ),
        figure(
            "Grip",
            "How strongly the tyres stop the car from sliding sideways in a bend, compared with the car that has the \
             most. A longer bar is better.",
            &|f| {
                let most = cars.iter().flatten().map(|f| f.grip).max().unwrap_or(0);
                if most <= 0 {
                    return Err("no car has any".into());
                }
                let g = f64::from(f.grip) / f64::from(most) * 100.0;
                Ok(Value {
                    amount: g,
                    text: format!("{g:.0} %"),
                })
            },
        ),
    ]
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use tmds_core::cars::{CarNumbers, CarParams, Gear, Skin, SkinShop, Vehicles};

    const ONE: i32 = 4096;

    /// Made-up cars: the first with one gear to 360 km/h, the others 1.5 and 2 times as fast.
    pub fn made_up_library() -> CarLibrary {
        let car = |car: Environment| {
            let speed = 50 * ONE * (2 + car.index() as i32);
            let gear = |speed, seconds| Gear {
                mph: speed,
                speed,
                seconds,
            };
            CarParams {
                car,
                numbers: CarNumbers {
                    front_radius: ONE / 4,
                    rear_radius: ONE / 4,
                    wheel_travel_phys: ONE,
                    wheel_travel_visual_min: 10,
                    wheel_travel_visual_max: 900,
                    suspension_force_linear_y: 400 * ONE,
                    rpm_min: 1000 * ONE,
                    rpm_max: 10_000 * ONE,
                    rpm_auto_upshift: 10_000 * ONE,
                    rpm_full_engine_braking: 11_000 * ONE,
                    brake_friction: 20 * ONE,
                    falling_rpm_friction: 5 * ONE,
                    side_friction: (car.index() as i32 + 1) * 10 * ONE,
                    ..CarNumbers::default()
                },
                front_wheel: [ONE / 2, -ONE / 4, ONE],
                rear_wheel: [ONE / 2, -ONE / 4, -ONE],
                chassis_right_front: [0; 3],
                chassis_right_rear: [0; 3],
                use_spring_steering: false,
                reverse: gear(-10 * ONE, ONE),
                gears: vec![gear(speed, 10 * ONE)],
            }
        };
        let skins = (0..48u8)
            .map(|i| Skin {
                car: Environment::ALL[usize::from(i / 16)],
                skin: i % 16,
                lock_bit: usize::from(i),
                price: if i % 16 < 6 { 0 } else { 1234 },
                free: i % 16 < 6,
                name_key: b"MadeUp".to_vec(),
                placeholder_name: true,
                unknown_1: i,
            })
            .collect();
        CarLibrary {
            vehicles: Vehicles {
                cars: Environment::ALL.map(car),
                surfaces: [None; 7],
                ignored: Vec::new(),
            },
            skins: SkinShop { skins },
        }
    }

    fn text(f: &Figure, car: usize) -> &str {
        f.values[car].as_ref().expect("a value").text.as_str()
    }

    #[test]
    fn made_up_cars_have_the_expected_figures() {
        let all = figures(&made_up_library());
        let names: Vec<&str> = all.iter().map(|f| f.name).collect();
        assert_eq!(
            names,
            [
                "Top speed",
                "From 0 to 100 km/h",
                "From 0 to 200 km/h",
                "Braking",
                "Grip"
            ]
        );
        // 100 m/s, less what the speedometer lacks: 357.55.
        assert_eq!(text(&all[0], 0), "357 km/h");
        // Constant pull: 27.8 m/s of 100 m/s in 10 s.
        assert_eq!([text(&all[1], 0), text(&all[2], 0)], ["2.8 s", "5.6 s"]);
        // 27.8² / (2 · 25).
        assert_eq!(text(&all[3], 0), "15.4 m");
        assert_eq!([text(&all[4], 1), text(&all[4], 2)], ["67 %", "100 %"]);
        assert!((all[4].share(50.0) - 0.5).abs() < 1e-6);
        assert!((all[4].share(100.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn what_is_not_known_is_not_guessed() {
        let mut l = made_up_library();
        l.vehicles.cars[1].numbers.normal_driving_friction = 1;
        // Too slow for 200 km/h.
        l.vehicles.cars[2].gears[0].speed = 40 * ONE;
        let all = figures(&l);
        for f in &all {
            assert!(f.values[0].is_ok() && f.values[1].is_err(), "{f:?}");
        }
        assert!(all[1].values[2].is_ok() && all[2].values[2].is_err());
    }
}
