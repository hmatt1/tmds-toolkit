//! The trial car (`docs/studio/block-editor.md` 4.1): it drives over one block on a small track made for it, straight on and with the accelerator down, and says what
//! became of it. Three speeds, by how many blocks it has to gather speed.
//!
//! **It claims no more than it did.** It does not steer, so it is only for blocks with a road straight through: [`Course::find`] tries that with the game's own block.

use std::sync::Arc;

use tmds_core::blocks::OwnBlock;
use tmds_core::cars::CarLibrary;
use tmds_core::custom::CustomTrack;
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::Environment;
use tmds_core::tracks::{PlaceOptions, TrackLibrary};
use tmds_core::vfs::Vfs;

use crate::math::Vec3;
use crate::{Buttons, Drive, DriveError, Driver, RunStart, SetupError, Stop, World, step};

/// How many straights are before the block, for each of the three speeds.
pub const RUN_UPS: [u8; 3] = [1, 3, 9];
/// Straights behind it.
const BEHIND: u8 = 4;
/// Where the start stands, by z; the road goes on towards 0.
const FIRST: u8 = 18;
const ACROSS: u8 = 8;
const ONE: i32 = 4096;
const CELL: i32 = 32 * ONE;
/// Behind the block it is watched for so long: two blocks.
const WATCHED: i32 = 2 * CELL;
/// Long enough for the slowest one, about 50 seconds.
const MOST: usize = 3000;
/// So many updates, a fifth of a second, are a flight. Shorter ones nobody notices.
const A_FLIGHT: u32 = 12;
/// Two hits less than a tenth of a second apart are one.
const APART: u32 = 6;
/// A corner that goes into the road with 5 m/s or more: that shakes the car, and costs much speed.
pub const HARD: i32 = 5 * ONE;

/// The road before and behind the block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Road {
    start: u8,
    straight: u8,
    turn: u8,
}

const fn road(start: u8, straight: u8) -> Road {
    Road {
        start,
        straight,
        turn: 1,
    }
}

/// The plain road first, then others on which blocks go on: Desert's in the tunnel, Rally's high one and the one of wood.
fn roads(environment: Environment) -> &'static [Road] {
    const STADIUM: [Road; 1] = [road(4, 2)];
    const DESERT: [Road; 2] = [road(4, 2), road(4, 0x65)];
    const RALLY: [Road; 3] = [road(0x3a, 2), road(0x2a, 0x14), road(0x2a, 0x22)];
    match environment {
        Environment::Stadium => &STADIUM,
        Environment::Desert => &DESERT,
        Environment::Rally => &RALLY,
    }
}

/// How a block stands in the trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub environment: Environment,
    /// The number of the game's block: it, or the one for which an own one stands.
    pub block: u8,
    /// Quarters.
    pub turn: u8,
    /// On the ground, or one level up.
    pub is_raised: bool,
    pub road: Road,
}

/// A track with a start, a road, the block and a road behind it.
#[derive(Debug, Clone)]
pub struct Course {
    pub world: World,
    /// How far the block begins behind the start, along the road.
    from: i32,
    level: i32,
}

/// What it needs of the game.
#[derive(Clone, Copy)]
pub struct Game<'a> {
    pub vfs: &'a Vfs<'a>,
    pub tracks: &'a TrackLibrary,
    pub cars: &'a CarLibrary,
}

/// One moment of a trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// Along the road, from where the block begins; up; and aside. In 1/4096 m.
    pub at: Vec3,
    pub is_in_the_air: bool,
}

/// The car's body hit something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// As in [`Moment::at`].
    pub at: Vec3,
    /// How fast a corner went into it, u/s x 4096: the hardest of its updates.
    pub speed: i32,
}

/// How it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum End {
    /// On the road behind the block.
    Through,
    /// It did not get there.
    Stuck,
    /// It left the road, or fell from it.
    OffTheRoad,
    /// Here the simulation can't go on.
    Stopped(Stop),
}

/// What became of the car.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trial {
    /// Where the block begins, and two blocks behind it, u/s x 4096.
    pub speed_before: i32,
    pub speed_behind: i32,
    /// Updates in the air, all together and the longest time.
    pub in_the_air: u32,
    pub longest_flight: u32,
    /// Updates with a wheel on grass, gravel or sand between where the block begins and where it ends: it may be beside the road there.
    pub on_soft_ground: u32,
    pub hits: Vec<Hit>,
    pub end: End,
    /// From one block before it on.
    pub way: Vec<Moment>,
}

/// The same in a word, from good to bad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Verdict {
    Rolls,
    LandsWell,
    /// It hits the road with its body, but not hard.
    Bumps,
    HitsHard,
    OffTheRoad,
    Stuck,
    /// Nobody can say.
    Unknown,
}

impl Verdict {
    /// For the person, behind the speed: "180 km/h: flies, lands well".
    pub fn words(self) -> &'static str {
        match self {
            Verdict::Rolls => "rolls over it",
            Verdict::LandsWell => "flies, lands well",
            Verdict::Bumps => "bumps on the road",
            Verdict::HitsHard => "hits the road hard",
            Verdict::OffTheRoad => "leaves the road",
            Verdict::Stuck => "gets stuck",
            Verdict::Unknown => "can't be tried here",
        }
    }
}

impl Trial {
    pub fn verdict(&self) -> Verdict {
        match self.end {
            End::Stuck => Verdict::Stuck,
            End::OffTheRoad => Verdict::OffTheRoad,
            End::Stopped(_) => Verdict::Unknown,
            End::Through if self.hits.iter().any(|h| h.speed >= HARD) => Verdict::HitsHard,
            End::Through if !self.hits.is_empty() => Verdict::Bumps,
            End::Through if self.longest_flight >= A_FLIGHT => Verdict::LandsWell,
            End::Through => Verdict::Rolls,
        }
    }
}

/// Speed x 4096 in whole km/h: "180 km/h".
pub fn kmh(speed: i32) -> i32 {
    ((i64::from(speed) * 36 + 5 * i64::from(ONE)).div_euclid(10 * i64::from(ONE))) as i32
}

impl Course {
    /// The track, with the block that is given in the place of the game's, or with the game's.
    ///
    /// # Errors
    /// [`SetupError`]: there is no such block, or it does not fit there.
    pub fn new(
        game: Game<'_>,
        place: Place,
        own: Option<&Arc<OwnBlock>>,
        run_up: u8,
    ) -> Result<Self, SetupError> {
        let level = u8::from(place.is_raised);
        let row = 1 + usize::from(run_up) + 1 + usize::from(BEHIND);
        let mut bytes = b"tmds-layout-1\0".to_vec();
        bytes.extend([place.environment.index() as u8, 1]);
        bytes.extend((row as u16).to_le_bytes());
        for n in 0..row as u8 {
            let (id, turn) = match n {
                0 => (place.road.start, 0),
                n if n == run_up + 1 => (place.block, place.turn),
                _ => (place.road.straight, place.road.turn),
            };
            let z = FIRST.checked_sub(n);
            let z = z.ok_or_else(|| SetupError::Track("the way to it is too long".into()))?;
            bytes.extend([id, ACROSS, level, z, turn]);
        }
        let track = |e: String| SetupError::Track(e);
        // Only the one piece wears it: where it stands for the plain straight, all of the road would be hills otherwise. So the layout says who wears what.
        let catalog = &game.tracks.catalog.env(place.environment).pieces;
        let has_one = catalog.get(&place.block).is_some_and(|p| p.has_one_shape());
        let own = own.map(|own| (own, own.part(place.is_raised && !has_one).shape.as_ref()));
        if let Some((_, Some(shape))) = own {
            let sums = [shape.sum(), [0; 20]];
            let sums = if place.is_raised && !has_one {
                [sums[1], sums[0]]
            } else {
                sums
            };
            bytes.splice(..b"tmds-layout-1".len(), *b"tmds-layout-2");
            bytes.extend([1, place.block]);
            bytes.extend(sums.as_flattened());
            bytes.extend((0..row).map(|n| u8::from(n == usize::from(run_up) + 1)));
        }
        let layout = TrackLayout::parse(&bytes);
        let layout = layout.ok_or_else(|| track("it does not fit there".into()))?;
        let made = CustomTrack::load_layout(
            game.tracks,
            game.vfs,
            &layout,
            false,
            PlaceOptions::default(),
            &own.map(|o| Arc::clone(o.0)).into_iter().collect::<Vec<_>>(),
        );
        let made = made.map_err(|e| track(e.to_string()))?.track;
        Ok(Self {
            world: World::load(game.vfs, game.tracks, game.cars, &made)?,
            from: i32::from(run_up) * CELL,
            level: i32::from(level) * 8 * ONE,
        })
    }

    /// How the game's own block has to stand so that the road goes straight through it: the first way in which the car gets over it at all three speeds without a hit, and
    /// never drives beside the road. `None`: there is none, and no trial car for this block.
    pub fn find(
        game: Game<'_>,
        environment: Environment,
        block: u8,
        is_raised: bool,
    ) -> Option<Place> {
        let turns = |road: &Road| {
            [road.turn, road.turn + 1, road.turn + 2, road.turn + 3].map(|t| (*road, t % 4))
        };
        let mut ways = roads(environment).iter().flat_map(turns);
        ways.find_map(|(road, turn)| {
            let place = Place {
                environment,
                block,
                turn,
                is_raised,
                road,
            };
            let is_good = RUN_UPS.iter().all(|run_up| {
                let course = Self::new(game, place, None, *run_up);
                course.is_ok_and(|c| {
                    let trial = c.drive();
                    trial.verdict() <= Verdict::LandsWell && trial.on_soft_ground == 0
                })
            });
            is_good.then_some(place)
        })
    }

    /// Where the car is: along the road from where the block begins, up from the level of the road, and aside.
    fn moment(&self, at: Vec3) -> Vec3 {
        let start = i32::from(FIRST) * CELL - CELL / 2;
        [
            start - at[2] - self.from,
            at[1] - self.level,
            at[0] - i32::from(ACROSS) * CELL,
        ]
    }

    pub fn drive(&self) -> Trial {
        let mut state = self.world.start(Buttons::NONE);
        let mut out = Trial {
            speed_before: 0,
            speed_behind: 0,
            in_the_air: 0,
            longest_flight: 0,
            on_soft_ground: 0,
            hits: Vec::new(),
            end: End::Stuck,
            way: Vec::new(),
        };
        let (mut flight, mut since_hit, mut is_over) = (0, APART, false);
        for _ in 0..MOST {
            let events = match step(&self.world, &mut state, Buttons::ACCELERATE, &mut ()) {
                Ok(events) => events,
                Err(stop) => {
                    out.end = End::Stopped(stop);
                    break;
                }
            };
            let car = &state.car;
            let at = self.moment(car.body.position);
            if at[0] < -CELL {
                continue;
            }
            out.way.push(Moment {
                at,
                is_in_the_air: !car.on_ground,
            });
            if at[0] < 0 && !is_over {
                continue;
            }
            if !std::mem::replace(&mut is_over, true) {
                out.speed_before = car.speed;
            }
            flight = if car.on_ground { 0 } else { flight + 1 };
            out.in_the_air += u32::from(!car.on_ground);
            out.longest_flight = out.longest_flight.max(flight);
            let is_soft = |w: &crate::Wheel| w.touches && (1..=3).contains(&w.surface);
            out.on_soft_ground += u32::from(at[0] < CELL && car.wheels.iter().any(is_soft));
            since_hit += 1;
            if events.step.corner_hits > 0 {
                let speed = events.step.hardest_hit;
                match out.hits.last_mut().filter(|_| since_hit <= APART) {
                    Some(last) => last.speed = last.speed.max(speed),
                    None => out.hits.push(Hit { at, speed }),
                }
                since_hit = 0;
            }
            // Beside the road, or a level below it.
            if at[2].abs() > CELL / 2 || at[1] < -4 * ONE {
                out.end = End::OffTheRoad;
                break;
            }
            if at[0] >= CELL + WATCHED {
                out.end = End::Through;
                break;
            }
        }
        out.speed_behind = state.car.speed;
        out
    }

    /// The test drive: the trial car has driven up to one second before the block, and the person has the wheel from there on. It waits ([`Driver::resume`]).
    ///
    /// # Errors
    /// As [`Driver::take_over`].
    pub fn take_the_wheel(&self) -> Result<Driver, DriveError> {
        const A_SECOND: usize = 60;
        let mut state = self.world.start(Buttons::NONE);
        let mut updates = 0;
        while updates < MOST && self.moment(state.car.body.position)[0] < 0 {
            if step(&self.world, &mut state, Buttons::ACCELERATE, &mut ()).is_err() {
                break;
            }
            updates += 1;
        }
        let mut drive = Drive::new(self.world.clone(), RunStart::default());
        let before = updates.saturating_sub(A_SECOND);
        drive.extend(&vec![Buttons::ACCELERATE; before])?;
        Driver::take_over(drive, before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trial(end: End, longest_flight: u32, hits: &[i32]) -> Verdict {
        let hit = |speed: &i32| Hit {
            at: [0; 3],
            speed: speed * ONE,
        };
        let t = Trial {
            speed_before: 50 * ONE,
            speed_behind: 50 * ONE,
            in_the_air: longest_flight,
            longest_flight,
            on_soft_ground: 0,
            hits: hits.iter().map(hit).collect(),
            end,
            way: Vec::new(),
        };
        t.verdict()
    }

    #[test]
    fn a_word_for_each() {
        assert_eq!(trial(End::Through, 3, &[]), Verdict::Rolls);
        assert_eq!(trial(End::Through, 30, &[]), Verdict::LandsWell);
        assert_eq!(trial(End::Through, 30, &[2, 3]), Verdict::Bumps);
        assert_eq!(trial(End::Through, 30, &[2, 9]), Verdict::HitsHard);
        assert_eq!(trial(End::Stuck, 0, &[]), Verdict::Stuck);
        assert_eq!(trial(End::OffTheRoad, 90, &[]), Verdict::OffTheRoad);
        let stop = Stop::SixthNearPiece { piece: 3 };
        assert_eq!(trial(End::Stopped(stop), 0, &[]), Verdict::Unknown);
        // From good to bad: the worst of three speeds is the largest.
        assert!(Verdict::Rolls < Verdict::LandsWell && Verdict::Bumps < Verdict::HitsHard);
    }

    #[test]
    fn speeds_in_kmh() {
        assert_eq!([0, 50 * ONE, 100 * ONE].map(kmh), [0, 180, 360]);
    }
}
