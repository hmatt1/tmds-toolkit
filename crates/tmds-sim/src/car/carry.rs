//! See [`crate::carry`].

use super::{CarModel, Source, Surfaces};
use crate::carry::{In, Out};
use tmds_core::cars::{CarNumbers, CarParams, Gear, SurfaceNumbers, vehicle_fields};

fn surface(s: &SurfaceNumbers) -> [i32; 5] {
    [
        s.side_friction,
        s.steer_when_fast,
        s.steer_when_slow,
        s.angular_friction_y_ground,
        s.normal_driving_friction,
    ]
}

fn surface_of(own: &mut In<'_>) -> Option<SurfaceNumbers> {
    let [a, b, c, d, e] = own.numbers()?;
    Some(SurfaceNumbers {
        side_friction: a,
        steer_when_fast: b,
        steer_when_slow: c,
        angular_friction_y_ground: d,
        normal_driving_friction: e,
    })
}

impl CarModel {
    /// What it was made from. One that was changed since is another one then: whoever calls this has looked at that.
    pub(crate) fn carry(&self, out: &mut Out) {
        let Source {
            params: p,
            surfaces,
            model_height,
        } = &self.source;
        out.number(p.car.index() as i32);
        out.numbers(vehicle_fields().filter_map(|f| p.numbers.get(f.key)));
        for v in [
            p.front_wheel,
            p.rear_wheel,
            p.chassis_right_front,
            p.chassis_right_rear,
        ] {
            out.numbers(v);
        }
        out.number(p.use_spring_steering.into());
        out.count(p.gears.len() + 1);
        for g in std::iter::once(&p.reverse).chain(&p.gears) {
            out.numbers([g.mph, g.speed, g.seconds]);
        }
        match surfaces {
            Surfaces::Table(all) => {
                out.number(0);
                for s in all {
                    out.maybe(s.as_ref(), |out, s| out.numbers(surface(s)));
                }
            }
            Surfaces::Given(all) => {
                out.number(1);
                out.numbers(all.iter().flat_map(surface));
            }
        }
        out.number(*model_height);
    }

    pub(crate) fn carried(own: &mut In<'_>) -> Option<Self> {
        let car = own.environment()?;
        let mut numbers = CarNumbers::default();
        for f in vehicle_fields() {
            if numbers.get(f.key).is_some() {
                numbers.set(f.key, own.number()?);
            }
        }
        let (front_wheel, rear_wheel) = (own.numbers()?, own.numbers()?);
        let (chassis_right_front, chassis_right_rear) = (own.numbers()?, own.numbers()?);
        let use_spring_steering = own.yes()?;
        let mut gears = own.list(|own| {
            let [mph, speed, seconds] = own.numbers()?;
            Some(Gear {
                mph,
                speed,
                seconds,
            })
        })?;
        if gears.is_empty() {
            return None;
        }
        let reverse = gears.remove(0);
        let surfaces = match own.number()? {
            0 => {
                let mut all = [None; 7];
                for s in &mut all {
                    *s = own.maybe(surface_of)?;
                }
                Surfaces::Table(all)
            }
            _ => {
                let mut all = [SurfaceNumbers::default(); 13];
                for s in &mut all {
                    *s = surface_of(own)?;
                }
                Surfaces::Given(all)
            }
        };
        let params = CarParams {
            car,
            numbers,
            front_wheel,
            rear_wheel,
            chassis_right_front,
            chassis_right_rear,
            use_spring_steering,
            reverse,
            gears,
        };
        let model_height = own.number()?;
        Self::from_source(Source {
            params,
            surfaces,
            model_height,
        })
        .ok()
    }
}
