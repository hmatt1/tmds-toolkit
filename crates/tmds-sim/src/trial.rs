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
use tmds_core::tracks::{PlaceOptions, RALLY_FIRST_ID, Track, TrackLibrary};
use tmds_core::vfs::Vfs;

use crate::math::Vec3;
use crate::{Buttons, Drive, DriveError, Driver, RunStart, SetupError, Stop, World, step};

/// How many straights are before the block, for each of the three speeds.
pub const RUN_UPS: [u8; 3] = [1, 3, 9];
/// Straights behind it: enough for the longest flight.
const BEHIND: u8 = 6;
/// Where the start stands, by z; the road goes on towards 0.
const FIRST: u8 = 18;
const ACROSS: u8 = 8;
const ONE: i32 = 4096;
const CELL: i32 = 32 * ONE;
/// Behind the block it is watched for two blocks, and on until it stands on its wheels again.
const WATCHED: i32 = 2 * CELL;
/// So many updates on the ground, a fifth of a second: it has landed.
const LANDED: u32 = 12;
/// So many on its roof, a second: it stays there.
const ON_ITS_ROOF: u32 = 60;
/// Grass, gravel, sand: what lies beside a road, and what a block can have itself.
const SOFT: std::ops::RangeInclusive<i16> = 1..=3;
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

/// The plain road first, then others on which blocks go on: Desert's in the tunnel, Rally's high one, the one of wood and the
/// one of the castle.
fn roads(environment: Environment) -> &'static [Road] {
    const STADIUM: [Road; 1] = [road(4, 2)];
    const DESERT: [Road; 2] = [road(4, 2), road(4, 0x65)];
    const RALLY: [Road; 4] = [
        road(0x3a, 2),
        road(0x2a, 0x14),
        road(0x2a, 0x22),
        road(0x2a, 0x2d),
    ];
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

impl Place {
    /// For a block through which no road goes straight, only to show it and to drive there by hand: beside the plain road of its environment.
    pub fn beside_the_plain_road(environment: Environment, block: u8, is_raised: bool) -> Self {
        let road = roads(environment)[0];
        Self {
            environment,
            block,
            turn: road.turn,
            is_raised,
            road,
        }
    }
}

/// A track with a start, a road, the block and a road behind it.
#[derive(Debug, Clone)]
pub struct Course {
    pub world: World,
    /// It, placed: for whoever shows it, or lets somebody drive there.
    pub track: Arc<Track>,
    /// The place of the block among the track's pieces ([`tmds_core::tracks::Placement::pieces`]).
    pub piece: usize,
    /// How far the block begins behind the start, along the road.
    from: i32,
    level: i32,
    /// How far the car's body reaches before its middle: from there on what happens is the block's doing.
    nose: i32,
    /// The block has grass, gravel or sand itself.
    is_soft: bool,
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
    /// It lies there with its wheels up.
    OnItsRoof,
    /// Here the simulation can't go on.
    Stopped(Stop),
}

/// What became of the car.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trial {
    /// When its nose reaches the block, and two blocks behind it, u/s x 4096.
    pub speed_before: i32,
    pub speed_behind: i32,
    /// Updates in the air, all together and the longest time.
    pub in_the_air: u32,
    pub longest_flight: u32,
    /// Updates with a wheel on grass, gravel or sand that is not the block's own: beside the road.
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
    /// It gets on the grass or the sand beside the road.
    BesideTheRoad,
    OffTheRoad,
    OnItsRoof,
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
            Verdict::BesideTheRoad => "gets beside the road",
            Verdict::OffTheRoad => "leaves the road",
            Verdict::OnItsRoof => "ends on its roof",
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
            End::OnItsRoof => Verdict::OnItsRoof,
            End::Stopped(_) => Verdict::Unknown,
            End::Through if self.on_soft_ground > 0 => Verdict::BesideTheRoad,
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
        let is_it = |n: u8| n == run_up + 1;
        let id = |n: u8| match n {
            0 => place.road.start,
            n if is_it(n) => place.block,
            _ => place.road.straight,
        };
        // The game loads every one of these before all others, and a layout has the order of the race.
        let is_first = |n: &u8| place.environment == Environment::Rally && id(*n) == RALLY_FIRST_ID;
        let mut order: Vec<u8> = (0..row as u8).collect();
        order.sort_by_key(|n| !is_first(n));
        for n in &order {
            let turn = match *n {
                0 => 0,
                n if is_it(n) => place.turn,
                _ => place.road.turn,
            };
            let z = FIRST.checked_sub(*n);
            let z = z.ok_or_else(|| SetupError::Track("the way to it is too long".into()))?;
            bytes.extend([id(*n), ACROSS, level, z, turn]);
        }
        let track = |e: String| SetupError::Track(e);
        // Only the one piece wears it: where it stands for the plain straight, all of the road would be hills otherwise. So the layout says who wears what.
        let catalog = &game.tracks.catalog.env(place.environment).pieces;
        let has_one = catalog.get(&place.block).is_some_and(|p| p.has_one_shape());
        let own = own.map(|own| (own, own.part(place.is_raised && !has_one).shape.as_ref()));
        let shape = own.and_then(|o| o.1);
        let is_soft = shape.is_some_and(|s| s.mesh().surfaces.iter().any(|s| SOFT.contains(s)));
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
            bytes.extend(order.iter().map(|n| u8::from(is_it(*n))));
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
        let car = game.cars.params(place.environment);
        let nth = order.iter().position(|n| is_it(*n)).unwrap_or_default();
        let piece = made.placement.pieces.iter();
        let piece = piece.enumerate().find(|(_, p)| p.file_index == nth);
        let (piece, _) = piece.ok_or_else(|| track("the block is not on it".into()))?;
        Ok(Self {
            world: World::load(game.vfs, game.tracks, game.cars, &made)?,
            track: Arc::new(made),
            piece,
            from: i32::from(run_up) * CELL,
            level: i32::from(level) * 8 * ONE,
            nose: car.chassis_right_front[2],
            is_soft,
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
        Self::find_along(game, environment, block, is_raised, None)
    }

    /// The same for whoever knows which way the road goes (as [`Place::turn`]): that is tried first. A car gets across some blocks as well.
    pub fn find_along(
        game: Game<'_>,
        environment: Environment,
        block: u8,
        is_raised: bool,
        way: Option<u8>,
    ) -> Option<Place> {
        let turns = |road: &Road| {
            let all = [road.turn, road.turn + 1, road.turn + 2, road.turn + 3].map(|t| t % 4);
            let others = all.into_iter().filter(move |t| Some(*t) != way);
            let road = *road;
            way.into_iter().chain(others).map(move |t| (road, t))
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
                    trial.verdict() <= Verdict::LandsWell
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
        let (mut flight, mut on_ground, mut on_its_roof) = (0, 0, 0);
        let mut since_hit = APART;
        let mut last = -CELL;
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
            let before = last;
            last = last.max(at[0]);
            let passes = |place: i32| before < place && last >= place;
            if passes(-self.nose) {
                out.speed_before = car.speed;
            }
            if passes(CELL + WATCHED) {
                out.speed_behind = car.speed;
            }
            if last < -self.nose {
                continue;
            }
            (flight, on_ground) = if car.on_ground {
                (0, on_ground + 1)
            } else {
                (flight + 1, 0)
            };
            out.in_the_air += u32::from(!car.on_ground);
            out.longest_flight = out.longest_flight.max(flight);
            on_its_roof = if car.upside_down { on_its_roof + 1 } else { 0 };
            let is_soft = |w: &crate::Wheel| {
                w.touches && i16::try_from(w.surface).is_ok_and(|s| SOFT.contains(&s))
            };
            let is_its_own = self.is_soft && (-self.nose..CELL + self.nose).contains(&at[0]);
            out.on_soft_ground += u32::from(!is_its_own && car.wheels.iter().any(is_soft));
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
            if at[2].abs() > CELL / 2 || at[1] < -6 * ONE {
                out.end = End::OffTheRoad;
                break;
            }
            if on_its_roof >= ON_ITS_ROOF {
                out.end = End::OnItsRoof;
                break;
            }
            if at[0] >= CELL + WATCHED && on_ground >= LANDED {
                out.end = End::Through;
                break;
            }
        }
        out
    }

    /// So many updates the trial car drives, the countdown among them, until it is one second before the block.
    pub fn updates_before(&self) -> usize {
        const A_SECOND: usize = 60;
        let mut state = self.world.start(Buttons::NONE);
        let mut updates = 0;
        while updates < MOST && self.moment(state.car.body.position)[0] < 0 {
            if step(&self.world, &mut state, Buttons::ACCELERATE, &mut ()).is_err() {
                break;
            }
            updates += 1;
        }
        updates.saturating_sub(A_SECOND)
    }

    /// The test drive: the trial car has driven up to one second before the block, and the person has the wheel from there on. It waits ([`Driver::resume`]).
    ///
    /// # Errors
    /// As [`Driver::take_over`].
    pub fn take_the_wheel(&self) -> Result<Driver, DriveError> {
        let before = self.updates_before();
        let mut drive = Drive::new(self.world.clone(), RunStart::default());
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
        assert_eq!(trial(End::OnItsRoof, 90, &[9]), Verdict::OnItsRoof);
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
