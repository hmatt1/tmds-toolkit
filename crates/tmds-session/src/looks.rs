//! What a car shows besides itself: its lamps, the smoke of its tyres, and how far a boost pad widens the view behind it
//! (`docs/formats/car-effects.md`). All of it hangs on the last steps, so it is worked out step by step, from the same moments as the sounds, and
//! can be looked up for any of them. How it is drawn is the business of whoever draws.

use tmds_core::ghosts::Interpolation;
use tmds_core::pieces::Environment;
use tmds_sim::math::{Vec3, add, mul, sub};

use crate::heard::{Moment, Worth};
use crate::names::GhostKey;
use crate::session::State;
use crate::sounds::{Effect, ForWhom};

/// How bright a car's lamps are, as the alpha of their pictures (0 to 31).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CarLamps {
    pub brake: u8,
    pub reverse: u8,
}

/// A puff of smoke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Puff {
    /// Front left, front right, rear left, rear right.
    pub wheel: usize,
    /// Which of the wheel's four it is.
    pub place: usize,
    /// From the middle of its wheel, along the world's axes, u x 4096.
    pub at: Vec3,
    /// The side of its square, u x 4096.
    pub size: i32,
    /// 1 to 21, of 31.
    pub alpha: u8,
}

/// Puffs of a wheel at once.
pub const PUFFS: usize = 4;
/// Updates of an emitter from puff to puff.
const EVERY: u8 = 10;
/// How much of the car's way a puff stays behind.
const BEHIND: i32 = 0x66;
/// How far below the wheel's middle the emitter is.
const BELOW: i32 = 0x400;

/// What differs from car to car.
#[derive(Clone, Copy)]
struct Numbers {
    brake: (u8, u8),
    /// The speeds from which on the tyres smoke, u/s x 4096: forwards for the front ones, sideways for the rear ones.
    front: i32,
    rear: i32,
}

impl Numbers {
    fn of(car: Environment) -> Self {
        match car {
            Environment::Stadium => Self {
                brake: (0, 16),
                front: 0x24000,
                rear: 0xA000,
            },
            Environment::Desert => Self {
                brake: (10, 23),
                front: 0x2C000,
                rear: 0xC000,
            },
            Environment::Rally => Self {
                brake: (0, 16),
                front: 0x26000,
                rear: 0x14000,
            },
        }
    }
}

/// `playerCarSetBrakeLights`, `playerCarSetReverseLights`.
fn towards(level: u8, on: bool, (least, most): (u8, u8)) -> u8 {
    let next = if on {
        level.saturating_add(3)
    } else {
        level.saturating_sub(3)
    };
    next.clamp(least, most)
}

/// After a step.
#[derive(Clone, Copy, Debug)]
struct Step {
    lamps: CarLamps,
    /// Degrees x 4096, and whether they still grow.
    kick: i32,
    grows: bool,
    /// Updates of each emitter since its last puff.
    calls: [u8; 4],
    /// How far all puffs that began before the first step would be behind by now.
    behind: Vec3,
    /// Puffs that began before this step are gone, however young: the car was put back.
    cleared: u32,
}

/// Where a puff began, from its wheel's middle.
#[derive(Clone, Copy, Debug)]
struct Begun {
    step: u32,
    at: Vec3,
}

/// Step by step of one car.
#[derive(Clone, Debug)]
pub struct Looks {
    numbers: Numbers,
    steps: Vec<Step>,
    puffs: [Vec<Begun>; 4],
    /// Where the car was in the last step.
    was: Option<Vec3>,
}

impl std::fmt::Debug for Numbers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("..")
    }
}

/// The game rolls dice for a puff's place; here the same puff always has the same one.
fn die(wheel: usize, count: usize, k: u64) -> i32 {
    let n = (count as u64 * 4 + wheel as u64) * 3 + k;
    let mixed = (n + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mixed = (mixed ^ (mixed >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    (mixed >> 52) as i32
}

impl Looks {
    /// Before its first step. Lamps are as they are at rest.
    pub fn new(car: Environment) -> Self {
        Self {
            numbers: Numbers::of(car),
            steps: Vec::new(),
            puffs: Default::default(),
            was: None,
        }
    }

    /// Of a car that has done all this.
    pub fn of(car: Environment, moments: &[Moment]) -> Self {
        let mut all = Self::new(car);
        all.steps.reserve_exact(moments.len());
        moments.iter().for_each(|m| all.push(m));
        all
    }

    /// One step more.
    pub fn push(&mut self, m: &Moment) {
        let n = self.numbers;
        let last = self.steps.last().copied().unwrap_or(Step {
            lamps: CarLamps {
                brake: n.brake.0,
                reverse: 0,
            },
            kick: 0,
            grows: false,
            calls: [0; 4],
            behind: [0; 3],
            cleared: 0,
        });
        let here = m.frame.position;
        let moved = match self.was.replace(here).filter(|_| m.put_back.is_none()) {
            Some(was) => sub(here, was),
            None => [0; 3],
        };
        let mut next = Step {
            lamps: CarLamps {
                brake: towards(last.lamps.brake, m.brakes, n.brake),
                reverse: towards(last.lamps.reverse, m.reverses, (0, 24)),
            },
            behind: add(last.behind, moved.map(|v| mul(v, BEHIND))),
            grows: last.grows || m.boost,
            ..last
        };
        let step = self.steps.len() as u32;
        // `raceTrackRestart` and `playerCarResetParticles`. The emitters count on, and the lamps stay as they are.
        if m.put_back.is_some() {
            (next.kick, next.grows, next.cleared) = (0, false, step);
        }
        // `cameraManagerUpdateFov`.
        if next.grows {
            next.kick += 0xA66;
            next.grows = next.kick <= 0x9000;
        }
        next.kick = (next.kick - 0x10A).max(0);
        // `playerCarUpdate`.
        let front = m.brakes && m.forward_speed > n.front;
        let rear = m.side_speed > n.rear || m.side_speed < -n.rear;
        for (wheel, on) in [front, front, rear, rear].into_iter().enumerate() {
            if !on || !m.touches[wheel] {
                continue;
            }
            next.calls[wheel] += 1;
            if next.calls[wheel] < EVERY {
                continue;
            }
            next.calls[wheel] = 0;
            let all = &mut self.puffs[wheel];
            let count = all.len();
            let place =
                |k: u64, from: i32, to: i32| from + ((die(wheel, count, k) * (to - from)) >> 12);
            all.push(Begun {
                step,
                at: [
                    place(0, -0x199, 0x19A),
                    place(1, 0, 0x19A) - 0x266,
                    place(2, -0x199, 0x19A),
                ],
            });
        }
        self.steps.push(next);
    }

    /// Only so many steps have been: the others are taken back. `at`: where the car was then.
    pub(crate) fn truncate(&mut self, steps: usize, at: Vec3) {
        self.steps.truncate(steps);
        for p in &mut self.puffs {
            let left = p.partition_point(|p| (p.step as usize) < steps);
            p.truncate(left);
        }
        self.was = Some(at);
    }

    /// Steps so far.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// After the step with this number; before the first one as at rest, and after the last one as in that.
    fn at(&self, step: i64) -> Option<(usize, &Step)> {
        let i = usize::try_from(step)
            .ok()?
            .min(self.steps.len().checked_sub(1)?);
        Some((i, &self.steps[i]))
    }

    pub fn lamps(&self, step: i64) -> CarLamps {
        let rest = CarLamps {
            brake: self.numbers.brake.0,
            reverse: 0,
        };
        self.at(step).map_or(rest, |(_, s)| s.lamps)
    }

    /// How much wider the view is, in degrees x 4096.
    pub fn kick(&self, step: i64) -> i32 {
        self.at(step).map_or(0, |(_, s)| s.kick)
    }

    /// The same between two steps, for a car that glides there: else the view would jump beside it.
    fn kick_between(&self, at: f64) -> f64 {
        let step = at.floor() as i64;
        let (a, b) = (self.kick(step), self.kick(step + 1));
        f64::from(a) + f64::from(b - a) * at.fract()
    }

    /// Puffs glide with their wheel, and grow meanwhile. How opaque they are changes step by step.
    fn puffs_between(&self, at: f64) -> Vec<Puff> {
        let step = at.floor() as i64;
        let mut now = self.puffs(step);
        let part = at - at.floor();
        if part > 0.0 {
            let next = self.puffs(step + 1);
            let mix = |a: i32, b: i32| a + (f64::from(b - a) * part).round() as i32;
            for p in &mut now {
                let is_same =
                    |q: &&Puff| (q.wheel, q.place) == (p.wheel, p.place) && q.size > p.size;
                if let Some(q) = next.iter().find(is_same) {
                    p.at = std::array::from_fn(|k| mix(p.at[k], q.at[k]));
                    p.size = mix(p.size, q.size);
                }
            }
        }
        now
    }

    pub fn puffs(&self, step: i64) -> Vec<Puff> {
        let mut out = Vec::new();
        let Some((now, s)) = self.at(step) else {
            return out;
        };
        for (wheel, all) in self.puffs.iter().enumerate() {
            let begun = all.partition_point(|p| p.step as usize <= now);
            // An older one has given its place to one of these.
            for (i, p) in all[..begun].iter().enumerate().rev().take(PUFFS) {
                // The update in which it began is its first.
                let updates = (now - p.step as usize) as i32 + 1;
                // In which updates it fades depends on where it began.
                let age = (p.at[0]) & 15;
                let faded =
                    |updates: i32| (age + updates - 1).div_euclid(3) - (age - 1).div_euclid(3);
                let size = |updates: i32| 205 + 197 * updates;
                let is_gone = 21 - faded(updates - 1) < 2 || size(updates - 1) > 0x3800;
                if is_gone || p.step < s.cleared {
                    continue;
                }
                let before = (p.step as usize).checked_sub(1);
                let since = before.map_or([0; 3], |b| self.steps[b].behind);
                let mut at = sub(p.at, sub(s.behind, since));
                at[1] -= BELOW;
                out.push(Puff {
                    wheel,
                    place: i % PUFFS,
                    at,
                    size: size(updates),
                    alpha: (21 - faded(updates)) as u8,
                });
            }
        }
        out
    }
}

/// What of a car's looks is to be seen now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// `None`: as at rest.
    pub lamps: Option<CarLamps>,
    pub puffs: Vec<Puff>,
}

impl crate::Session {
    /// For a film: has worked out what the ghosts show in this moment, and tells whether all of it is there. Until then [`State::looks_of`] and
    /// [`State::wider_view`] have nothing for some of them. To be called again after some turns of the jobs, and for every picture: with the lamps
    /// and the smoke of all cars it depends on the moment whose they are. What has failed is not waited for.
    pub fn prepare_looks(&mut self) -> bool {
        let keys = self.state().looked_at();
        self.want_sounds(&keys);
        let s = self.state();
        keys.into_iter().all(|key| {
            let driver = s.race.as_ref().and_then(|r| r.driver(key));
            driver.is_some_and(|d| s.motions.has(key, d)) && !self.is_at_sounds_of(key)
        })
    }
}

/// Cars that show more than themselves, if all may: as many as are heard.
const MOST_CARS: usize = 16;

impl State {
    /// The ghosts whose lamps, smoke or view are to be seen: the followed one first, then, if somebody wants those of all, the nearest ones. For
    /// [`crate::Session::want_sounds`], which works them out together with the sounds.
    pub fn looked_at(&self) -> Vec<GhostKey> {
        let on = |e: Effect| self.doc.effect(e).on;
        let kinds = [Effect::TyreSmoke, Effect::CarLights];
        if self.drive.is_on() && !kinds.into_iter().any(|e| self.is_of_all(e)) {
            return Vec::new();
        }
        let any = kinds.into_iter().any(on) || on(Effect::BoostView);
        let Some((followed, d)) = self.focus().filter(|_| any) else {
            return Vec::new();
        };
        let mut out = vec![followed];
        if !kinds.into_iter().any(|e| self.is_of_all(e)) {
            return out;
        }
        let place = |key, d: &crate::Driver| {
            let own = self.own_ticks(key).floor() as i64;
            Moment::of_record(&d.ghost, own, None).frame.position
        };
        let centre = place(followed, d);
        let race = self.race.as_ref();
        let others = race.into_iter().flat_map(|r| r.shown(&self.doc));
        let mut others: Vec<(i64, GhostKey)> = others
            .filter(|(k, _)| *k != followed)
            .map(|(k, d)| {
                let away = sub(place(k, d), centre);
                (away.iter().map(|&v| i64::from(v).pow(2)).sum(), k)
            })
            .collect();
        others.sort_unstable();
        out.extend(others.into_iter().take(MOST_CARS - 1).map(|(_, k)| k));
        out
    }

    fn is_of_all(&self, e: Effect) -> bool {
        let s = self.doc.effect(e);
        s.on && s.whose == ForWhom::All
    }

    /// Lamps and smoke of a ghost that is among those of [`State::looked_at`], as far as they are worked out.
    pub fn looks_of(&self, key: GhostKey) -> Seen {
        let mut seen = Seen::default();
        let is_followed = !self.drive.is_on() && self.focus().is_some_and(|(k, _)| k == key);
        let wanted = |e: Effect| self.doc.effect(e).on && is_followed || self.is_of_all(e);
        let driver = self.race.as_ref().and_then(|r| r.driver(key));
        let Some(motion) = driver.and_then(|d| self.motions.get(key, d)) else {
            return seen;
        };
        let at = self.place_of(key) - motion.first as f64;
        let is_known = motion.worth == Worth::Exact || self.doc.effect(Effect::GuessedBraking).on;
        if wanted(Effect::CarLights) && is_known {
            seen.lamps = Some(motion.looks.lamps(at.floor() as i64));
        }
        if wanted(Effect::TyreSmoke) {
            seen.puffs = motion.looks.puffs_between(at);
            // The front ones smoke when the car brakes.
            seen.puffs.retain(|p| is_known || p.wheel > 1);
        }
        seen
    }

    /// The same of the car that is driven.
    pub fn looks_of_the_driver(&self) -> Seen {
        let Some(w) = self.drive.wheel() else {
            return Seen::default();
        };
        let at = place_of_driver(w);
        let on = |e| self.doc.effect(e).on;
        Seen {
            lamps: on(Effect::CarLights).then(|| w.looks().lamps(at.floor() as i64)),
            puffs: if on(Effect::TyreSmoke) {
                w.looks().puffs_between(at)
            } else {
                Vec::new()
            },
        }
    }

    /// How much wider the view behind the car is after a boost pad, in radians: of the car that is driven, or of the followed ghost.
    pub fn wider_view(&self) -> f32 {
        if !self.doc.effect(Effect::BoostView).on {
            return 0.0;
        }
        let kick = if self.drive.is_on() {
            let wheel = self.drive.wheel();
            wheel.map_or(0.0, |w| w.looks().kick_between(place_of_driver(w)))
        } else {
            let ghost = self.focus().and_then(|(key, d)| {
                let m = self.motions.get(key, d)?;
                let at = self.place_of(key) - m.first as f64;
                Some(m.looks.kick_between(at))
            });
            ghost.unwrap_or(0.0)
        };
        (kick as f32 / 4096.0).to_radians()
    }

    /// The step in which the picture shows a ghost, by its own count: between two of them where the cars glide.
    fn place_of(&self, key: GhostKey) -> f64 {
        let own = self.own_ticks(key);
        match self.stage.transport.interpolation() {
            Interpolation::Linear => own,
            Interpolation::Off => own.floor(),
        }
    }
}

/// The same for the car that is driven, by the count of its [`Looks`].
fn place_of_driver(w: &crate::Wheel) -> f64 {
    (w.looks().len() as f64 - 1.0 - w.to_go()).max(-1.0)
}

#[cfg(test)]
mod tests {
    use tmds_sim::Frame;

    use super::*;

    /// A car that moves by 0.5 u a step along z.
    fn moment(step: i32) -> Moment {
        Moment {
            touches: [true; 4],
            ..Moment::standing(Frame {
                position: [0, 0, step * 2048],
                ..Frame::LEVEL
            })
        }
    }

    fn looks(car: Environment, n: i32, change: impl Fn(i32, &mut Moment)) -> Looks {
        let mut out = Looks::new(car);
        for i in 0..n {
            let mut m = moment(i);
            change(i, &mut m);
            out.push(&m);
        }
        out
    }

    #[test]
    fn lamps_go_up_and_down_by_three() {
        let l = looks(Environment::Stadium, 40, |i, m| {
            m.brakes = (10..20).contains(&i);
            m.reverses = i >= 20;
        });
        let brake = |i| l.lamps(i).brake;
        assert_eq!(
            [-1, 9, 10, 11, 14, 15, 19, 20, 24, 25].map(brake),
            [0, 0, 3, 6, 15, 16, 16, 13, 1, 0]
        );
        let reverse = |i| l.lamps(i).reverse;
        assert_eq!([19, 20, 27, 28, 100].map(reverse), [0, 3, 24, 24, 24]);
        // Desert's never go out.
        let l = looks(Environment::Desert, 20, |i, m| m.brakes = i < 10);
        assert_eq!(
            [0, 4, 9, 13, 14, 19].map(|i| l.lamps(i).brake),
            [13, 23, 23, 11, 10, 10]
        );
    }

    #[test]
    fn the_view_grows_for_sixteen_steps() {
        let l = looks(Environment::Rally, 400, |i, m| m.boost = i == 5);
        assert_eq!((l.kick(4), l.kick(5)), (0, 0xA66 - 0x10A));
        let most = (0..400).max_by_key(|i| l.kick(*i)).expect("one");
        assert_eq!(most, 5 + 15);
        let degrees = f64::from(l.kick(most)) / 4096.0;
        assert!((9.0..9.7).contains(&degrees), "{degrees}");
        let gone = (most..400).find(|i| l.kick(*i) == 0).expect("over");
        assert!((140..160).contains(&(gone - most)), "{gone}");
    }

    #[test]
    fn a_tyre_lets_go_a_puff_every_tenth_step() {
        // It slides from step 5 to 24 and from 30 on.
        let l = looks(Environment::Stadium, 200, |i, m| {
            m.side_speed = if (5..25).contains(&i) || (30..60).contains(&i) {
                -0xA001
            } else {
                0xA000
            };
        });
        assert_eq!(l.puffs(13), []);
        let first = l.puffs(14);
        let wheels: Vec<usize> = first.iter().map(|p| p.wheel).collect();
        assert_eq!(wheels, [2, 3], "the rear ones");
        assert_eq!(first[0].size, 205 + 197);
        assert!((20..=21).contains(&first[0].alpha));
        // Near the wheel, and a little below it.
        assert!(first[0].at[0].abs() < 0x200 && (-0x800..-0x400).contains(&first[0].at[1]));
        let count = |i| l.puffs(i).iter().filter(|p| p.wheel == 2).count();
        // The next ones in steps 24, 39, 49, 59: the fifth takes the place of the first.
        assert_eq!([23, 24, 38, 39, 49, 59].map(count), [1, 2, 2, 3, 4, 4]);
        // They fade by one in three steps, and are gone after about a second.
        let of = |i: i64| {
            l.puffs(i)
                .into_iter()
                .find(|p| p.wheel == 2 && p.place == 0)
        };
        let last = of(119)
            .or_else(|| of(118))
            .or_else(|| of(117))
            .or_else(|| of(116));
        assert_eq!(last.map(|p| p.alpha), Some(1));
        assert_eq!(count(125), 0);
        // It goes with the wheel, but for a fortieth of the way.
        let [a, b] = [60, 100].map(|i| of(i).expect("still there").at[2]);
        assert!((b - a + 40 * 2048 / 40).abs() < 60, "{a} {b}");
    }

    #[test]
    fn front_tyres_smoke_when_a_fast_car_brakes() {
        let at = |speed: i32, brakes: bool| {
            let l = looks(Environment::Desert, 10, |_, m| {
                (m.forward_speed, m.brakes) = (speed, brakes);
                m.touches[1] = false;
            });
            l.puffs(9).iter().map(|p| p.wheel).collect::<Vec<_>>()
        };
        assert_eq!(at(0x2C001, true), [0], "only the one on the ground");
        assert!(at(0x2C000, true).is_empty());
        assert!(at(0x40000, false).is_empty());
    }

    /// With X the view is as usual and all smoke gone at once. The lamps go on, and so do the emitters: each has its next puff when it would have
    /// had it, in the next place.
    #[test]
    fn a_car_that_is_put_back_has_left_its_smoke() {
        let drive = |back: Option<i32>| {
            looks(Environment::Stadium, 120, move |i, m| {
                m.side_speed = 0x20000;
                m.brakes = true;
                m.boost = i == 40;
                m.put_back = (Some(i) == back).then_some(tmds_sim::PutBack::Checkpoint);
            })
        };
        let (l, plain) = (drive(Some(45)), drive(None));
        assert!(l.kick(44) > 0 && l.puffs(44).len() == 8);
        assert_eq!((l.kick(45), l.puffs(45)), (0, Vec::new()));
        assert_eq!(l.kick(60), 0, "it does not go on growing");
        assert_eq!(l.lamps(45), plain.lamps(45));
        let first = |l: &Looks, i| {
            l.puffs(i)
                .iter()
                .map(|p| (p.wheel, p.place))
                .collect::<Vec<_>>()
        };
        assert_eq!(l.puffs(48), []);
        // The fifth of each wheel: it takes the first place.
        assert_eq!(first(&l, 49), [(2, 0), (3, 0)]);
        assert_eq!(first(&plain, 49)[0], (2, 0));
        assert_eq!(l.puffs(100).len(), plain.puffs(100).len());
    }

    /// With a picture between the steps nothing beside the car jumps: neither the view nor the smoke at its wheels.
    #[test]
    fn what_glides_glides_all_the_way() {
        let l = looks(Environment::Stadium, 120, |i, m| {
            m.side_speed = 0x20000;
            m.boost = i == 40;
        });
        // In whole steps it is what it is in the steps.
        assert_eq!(l.kick_between(45.0), f64::from(l.kick(45)));
        assert_eq!(l.puffs_between(45.0), l.puffs(45));
        let most = (0..120).map(|i| (l.kick(i + 1) - l.kick(i)).abs()).max();
        let most = f64::from(most.expect("steps"));
        for i in 300..800 {
            let [a, b] = [i, i + 1].map(|i| f64::from(i) / 10.0);
            let jump = (l.kick_between(b) - l.kick_between(a)).abs();
            assert!(jump <= most / 10.0 + 1.0, "{a}: {jump}");
            for p in l.puffs_between(a) {
                let q = l.puffs_between(b);
                let q = q.iter().find(|q| (q.wheel, q.place) == (p.wheel, p.place));
                let Some(q) = q.filter(|q| q.size >= p.size) else {
                    continue;
                };
                // A tenth of what a step brings: 197 in size, and a fortieth of the 2048 that the car drives.
                assert!(q.size - p.size <= 21, "{a}");
                assert!((q.at[2] - p.at[2]).abs() <= 7, "{a}");
            }
        }
        // Before the first step and after the last one it stands.
        assert_eq!(l.kick_between(-0.5), f64::from(l.kick(0)) / 2.0);
        assert_eq!(l.kick_between(500.5), f64::from(l.kick(119)));
        assert_eq!(l.puffs_between(500.5), l.puffs(119));
    }

    #[test]
    fn steps_can_be_taken_back() {
        let change = |i: i32, m: &mut Moment| {
            m.side_speed = 0x20000;
            m.brakes = i % 7 < 4;
            m.boost = i == 50;
        };
        let whole = looks(Environment::Rally, 120, change);
        let mut l = looks(Environment::Rally, 90, change);
        l.truncate(63, moment(62).frame.position);
        assert_eq!(l.len(), 63);
        for i in 63..120 {
            let mut m = moment(i);
            change(i, &mut m);
            l.push(&m);
        }
        for i in 0..120 {
            assert_eq!(l.lamps(i), whole.lamps(i), "{i}");
            assert_eq!(l.kick(i), whole.kick(i), "{i}");
            assert_eq!(l.puffs(i), whole.puffs(i), "{i}");
        }
    }
}
