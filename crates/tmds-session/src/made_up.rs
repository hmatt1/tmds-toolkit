//! Tests only, here and in the app: made-up ghosts, a race with three of them, and a session to play it in.

/// Cars and a course that were made up for the tests of `tmds-sim`.
#[path = "../../tmds-sim/tests/made_up/mod.rs"]
mod course;

use std::sync::Arc;

use tmds_core::cars::CarRig;
use tmds_core::ghosts::{CarSample, Ghost, Medal, RecordWriter, TICK};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Chase1Params, Mtx43, TrackSource};

use crate::commands::{
    Command, GhostsFollow, GhostsSet, PlaybackPause, PlaybackPlay, PlaybackSeek, PlaybackStep,
};
use crate::error::Error;
use crate::history::Caller;
use crate::names::Moment;
use crate::own::GhostFile;
use crate::race::{Driver, Ground, Race, Recording};
use crate::session::{Session, State};
use crate::studio::{Picture, Report};
use crate::{PlaybackSet, WhenHidden};

/// How a made-up ghost drives.
#[derive(Clone, Copy, PartialEq)]
pub enum Drive {
    /// Along +z, 0.5 u per record after the first ten.
    Straight,
    /// Round (320, 5, 320), 60 u wide.
    Circle,
    /// Facing +z and going the other way.
    Backwards,
}

/// A ghost file: 2 laps with a checkpoint and the start line, `finish` ticks long and 50 records longer. The checkpoint is
/// at a quarter and three quarters, the lap ends at half.
pub fn file(drive: Drive, finish: u32) -> Vec<u8> {
    let time = |t: u32| (t * TICK as u32).to_le_bytes();
    let mut stream = Vec::new();
    let mut w = RecordWriter::default();
    let f = |v: f64| (v * 4096.0).round() as i32;
    for i in 0..finish + 50 {
        let along = f64::from(i.saturating_sub(10)) * 0.5;
        let (p, dir) = match drive {
            Drive::Straight => ([320.0, 5.0, 100.0 + along], [0.0, 0.0, 1.0]),
            Drive::Backwards => ([320.0, 5.0, 500.0 - along], [0.0, 0.0, 1.0]),
            Drive::Circle => {
                let (s, c) = (along / 60.0).sin_cos();
                ([320.0 + 60.0 * c, 5.0, 320.0 + 60.0 * s], [-s, 0.0, c])
            }
        };
        let forward = dir.map(f);
        let left = [forward[2], 0, -forward[0]];
        let car = CarSample {
            matrix: Mtx43 {
                m: [left, [0, 4096, 0], forward, p.map(f)],
            },
            steering: 1024,
            body_roll: 0,
            compression: [200; 4],
        };
        stream.extend_from_slice(w.write(&car, true).as_bytes());
    }
    let mut out = Vec::new();
    out.extend(4u32.to_le_bytes());
    out.extend(time(finish));
    out.extend((stream.len() as u32).to_le_bytes());
    out.extend(2u32.to_le_bytes());
    out.extend(2u32.to_le_bytes());
    for t in [finish / 4, finish / 2, finish * 3 / 4, 0] {
        out.extend(time(t));
    }
    out.extend(stream);
    out
}

/// # Panics
/// Never: the file is a valid one.
pub fn ghost(drive: Drive, finish: u32) -> Ghost {
    let g = Ghost::decode(&file(drive, finish)).expect("a valid ghost");
    assert_eq!(g.records().len(), finish as usize + 50);
    g
}

/// A race whose ghosts have not been read yet.
///
/// # Panics
/// Never: the track is a race.
pub fn unread_race() -> Race {
    let source = TrackSource::parse("sta/practice/0").expect("a race");
    let r = Race::new(source, Environment::Stadium, Chase1Params::default(), None);
    let mut r = r.expect("a race");
    r.grounds[0] = Ground::Ready(ground());
    r
}

/// How long the ghost of a medal takes in [`race`]: gold is the fastest.
pub fn finish_of(m: Medal) -> u32 {
    [400, 360, 300][m.index()]
}

/// A pack with so many tries in this world: all with the pedal down, each for another time and with a turn at another moment. Every tenth one is said to have come
/// out in another way than it does.
///
/// # Panics
/// Never: the world is a sound one.
pub fn pack(world: &tmds_sim::World, tries: u32) -> tmds_sim::pack::Pack {
    tmds_sim::pack::Pack::read(&pack_file(world, tries)).expect("it was just written")
}

/// The same as a file.
///
/// # Panics
/// Never: the world is a sound one.
pub fn pack_file(world: &tmds_sim::World, tries: u32) -> Vec<u8> {
    use tmds_sim::pack::{Common, FINISHED, Row, Training, Writer};
    use tmds_sim::{Buttons, RunStart};
    let begin = vec![Buttons::NONE; crate::heard::COUNTDOWN];
    let training = Training {
        number: 7,
        name: Some("Made up".into()),
    };
    let common = Common::of_training(world, begin.clone(), Default::default(), training);
    let mut writer = Writer::new(common.expect("a world with a name")).expect("a pack");
    let gas = Buttons::ACCELERATE;
    for n in 1..=tries {
        let (first, turns) = (60 + n * 13 % 90, 4 + n % 9);
        let long = if n % 4 == 0 { 900 } else { 120 + n * 37 % 200 };
        let held = |i: u32| match i {
            i if (first..first + turns).contains(&i) => gas | Buttons::LEFT,
            _ => gas,
        };
        let mut drive = tmds_sim::Drive::new(world.clone(), RunStart::default());
        drive.extend(&begin).expect("the countdown");
        drive.advance(usize::MAX);
        let mut presses = Vec::new();
        for i in 0..long {
            let before = drive.progress().driven;
            drive.extend(&[held(i)]).expect("not too long");
            if drive.advance(1).driven == before {
                break;
            }
            presses.push((held(i), 1));
            if drive.finish_time().is_some() {
                break;
            }
        }
        let finish_time = drive.finish_time();
        let state = drive.state_at(begin.len() + presses.len()).expect("driven");
        let row = Row {
            decisions: u64::from(n) * 500,
            number: n,
            updates: 0,
            finish_time,
            to_finish_m: Some(if finish_time.is_some() {
                0.0
            } else {
                900.0 - long as f32
            }),
            points: long as f32,
            end: if finish_time.is_some() { FINISHED } else { 4 },
            respawns: Row::respawns_of(&state),
            check: world.check_v1(&state) ^ u64::from(n % 10 == 0),
        };
        writer.push(row, presses).expect("a try");
    }
    writer.to_file().expect("a file")
}

/// What can be driven on in [`race`]. It has nothing to do with where the made-up ghosts go.
pub fn ground() -> tmds_sim::World {
    course::course(Environment::Stadium)
}

/// The same race with a road that the simulation cannot drive to its end: six pieces reach over all of it, so none of them is ever far, and
/// where a sixth is near the game itself goes wrong.
pub fn crowded_race() -> Race {
    let mut r = race();
    r.grounds[0] = Ground::Ready(straight(13, &[], true));
    r
}

/// A straight road along +z, with the finish line across cell `finish`. With checkpoints that line also ends the laps, of which there is one.
fn straight(finish: u8, checkpoints: &[u8], crowded: bool) -> tmds_sim::World {
    use tmds_core::tracks::TriggerKind;
    use tmds_sim::{PieceParts, TrackMap, TrackParts, Trigger};
    const ROAD: i32 = course::ROAD;
    let piece = |z: i32| PieceParts {
        id: 1,
        cell: [5, 0, z],
        cells: vec![[5, 0, z]],
        bodies: vec![(format!("road{z}"), 0, course::at([5, 0, z], ROAD))],
        ..PieceParts::default()
    };
    let mut pieces: Vec<PieceParts> = (1..14).map(piece).collect();
    let crowd = if crowded { 6 } else { 0 };
    for (i, piece) in pieces.iter_mut().take(crowd).enumerate() {
        let (x, y) = (4 + i as i32 % 3, 1 + i as i32 / 3);
        piece.cells.extend((4..=9).map(|z| [x, y, z]));
    }
    pieces[0].respawn = Some(course::at([5, 0, 1], ROAD + 4096));
    let across = |cell: u8| tmds_sim::Frame {
        left: [32 * 4096, 0, 0],
        up: [0, 16 * 4096, 0],
        ..course::at([5, 0, cell.into()], ROAD)
    };
    let mut triggers = vec![Trigger::new(
        TriggerKind::Finish,
        finish - 1,
        &across(finish),
    )];
    for (number, cell) in checkpoints.iter().enumerate() {
        let kind = TriggerKind::Checkpoint {
            number: number as _,
        };
        let piece = &mut pieces[usize::from(*cell) - 1];
        piece.checkpoint_number = Some(number as _);
        piece.respawn = Some(course::at([5, 0, i32::from(*cell)], ROAD + 4096));
        // Close to the line: a car that rolls out after the finish gets there.
        let mut place = across(finish);
        place.position[2] += (i32::from(*cell) - i32::from(finish)).signum() * 5 * 4096;
        triggers.push(Trigger::new(kind, cell - 1, &place));
    }
    let multilap = !checkpoints.is_empty();
    let map = TrackMap::from_parts(TrackParts {
        id: Some(course::track_id(Environment::Stadium, 1, &pieces)),
        environment: Environment::Stadium,
        laps: 1,
        multilap,
        checkpoint_count: checkpoints.len() as u8 + u8::from(multilap),
        pieces,
        meshes: vec![course::plate(0, 0)],
        triggers,
        start: 0,
    });
    let map = map.expect("a track");
    let car = course::car(Environment::Stadium);
    tmds_sim::World::new(map.into(), car.into())
}

/// The road of another track than [`ground`].
pub fn other_ground() -> tmds_sim::World {
    straight(8, &[], false)
}

/// The same race with laps, on a straight road: the first time over the line does not count, and whoever comes back over it has finished.
/// There is a checkpoint on each side of it.
pub fn laps_race() -> Race {
    let mut r = race();
    r.grounds[0] = Ground::Ready(straight(4, &[3, 5], false));
    r
}

/// The same as a platform track, where retries count.
///
/// # Panics
/// Never: the road says which track it is.
pub fn platform_race() -> Race {
    let mut r = race();
    let mut road = straight(4, &[3, 5], false);
    let track = Arc::make_mut(&mut road.track);
    track.id.as_mut().expect("a track").is_platform = true;
    r.grounds[0] = Ground::Ready(road);
    r
}

/// As if the person had finished a drive like the ghost `g1` without keeping it, and had undone another one, `g3`.
pub fn hold_drives(s: &mut Session) {
    let last = crate::kept::LastDrive::like(s.state(), 1);
    let undone = last.clone().map(|l| l.once(3, "Undone"));
    let state = s.state_mut();
    (state.last, state.undone) = (last, undone.into_iter().collect());
}

/// The person at the wheel begins again, holds the gas from `late` steps after the start on, and drives to just behind the line, in real time. Its time.
pub fn to_the_line(s: &mut Session, late: i64) -> u32 {
    let call = |s: &mut Session, name: &str| {
        let done = s.call(crate::Caller::Person, name, serde_json::json!({}));
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    call(s, "drive.restart");
    s.let_go(false);
    call(s, "drive.resume");
    on_to_the_line(s, late)
}

/// The same from where it is.
pub fn on_to_the_line(s: &mut Session, late: i64) -> u32 {
    for _ in 0..200_000 {
        let w = s.state().drive.wheel().expect("somebody drives");
        if let Some(time) = w.finish_raw() {
            return time.unsigned_abs();
        }
        if w.step_now() >= late && !w.held().has(tmds_sim::Buttons::ACCELERATE) {
            s.press(tmds_sim::Buttons::ACCELERATE);
        }
        s.advance(1.0 / 60.0, SEEN);
    }
    panic!("never gets to the finish");
}

/// Drives of the person that are finished one after the other, each a little later than the one before, as the host is told of them.
pub fn finished(s: &mut Session, n: usize) -> Vec<crate::LastDrive> {
    let call = |s: &mut Session, name: &str, params: serde_json::Value| {
        let done = s.call(crate::Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    s.open_race(Some(race()));
    call(s, "drive.start", serde_json::json!({}));
    for _ in 0..10 {
        s.advance(1.0 / 144.0, SEEN);
        s.start_jobs();
    }
    for late in 0..n {
        to_the_line(s, 3 * late as i64);
        s.hand_over();
    }
    s.take_finished()
}

/// Three made-up ghosts on a race.
pub fn race() -> Race {
    let mut r = unread_race();
    for e in &mut r.ghosts {
        let finish = e.key.medal().map_or(100, finish_of);
        e.recording = Recording::Ready(Arc::new(Driver::new(ghost(Drive::Circle, finish), None)));
    }
    r
}

pub fn rig() -> CarRig {
    CarRig {
        car: Environment::Stadium,
        wheels: [
            [2000, 1000, 4000],
            [-2000, 1000, 4000],
            [2000, 1000, -4000],
            [-2000, 1000, -4000],
        ],
        radius: [1024; 4],
        visual_min: 0,
        visual_max: 2048,
    }
}

/// Everything can be seen.
pub const SEEN: Report = Report {
    picture: Some(Picture::Shown),
    held: false,
    ready_to_drive: true,
    no_room_for_the_lab: false,
};

/// A session and a person at it, who does everything with commands.
pub struct Playback(pub Session);

/// With the made-up race open.
pub fn playback() -> Playback {
    let mut s = Session::default();
    s.open_race(Some(race()));
    Playback(s)
}

pub use crate::own::to_base64;

/// Opens the made-up race with `n` ghosts of the project besides the medals: `g1`, `g2` and so on, which is what they are called, too.
pub fn open_crowd(s: &mut Session, n: u32) {
    s.open_race(Some(race()));
    let bytes = file(Drive::Circle, 200);
    let one = Ghost::decode(&bytes).expect("a valid ghost");
    let track = unread_race().source;
    s.put_ghosts(vec![GhostFile::new(track, &bytes, &one); n as usize]);
    finish_jobs(s);
}

/// Does all that is waiting, at once.
pub fn finish_jobs(s: &mut Session) {
    loop {
        s.start_jobs();
        while let Some(balloon) = s.next_ground() {
            s.answer_ground(balloon, Ok(ground()));
        }
        while let Some(mut slice) = s.next_slice() {
            slice.go(|| true);
            s.give_back(slice);
        }
        // What has just been read may have buttons to be tried. Files that only a host can read stay unread.
        if !s.has_work() || s.is_waiting_for_files() {
            break;
        }
    }
}

/// A session with [`open_crowd`].
pub fn crowd(n: u32) -> Playback {
    let mut s = Session::default();
    open_crowd(&mut s, n);
    Playback(s)
}

impl Playback {
    pub fn state(&self) -> &State {
        self.0.state()
    }

    /// # Panics
    /// If the command does not work.
    pub fn run(&mut self, c: impl Into<Command>) {
        self.try_run(c).expect("the command works");
    }

    /// # Errors
    /// The command's.
    pub fn try_run(&mut self, c: impl Into<Command>) -> Result<(), Error> {
        self.0.run(Caller::Person, c.into())
    }

    pub fn play(&mut self) -> Result<(), Error> {
        self.try_run(PlaybackPlay {
            when_hidden: WhenHidden::Wait,
            ..PlaybackPlay::of()
        })
    }

    /// As the space key does.
    pub fn toggle(&mut self) {
        if self.state().stage.transport.playing {
            self.run(PlaybackPause {});
        } else {
            self.play().expect("plays");
        }
    }

    pub fn seek(&mut self, step: f64) {
        self.run(PlaybackSeek {
            at: Moment::Step(step),
        });
    }

    pub fn step(&mut self, steps: i32) {
        self.run(PlaybackStep { steps });
    }

    pub fn speed(&mut self, speed: f64) {
        self.run(PlaybackSet {
            speed: Some(speed),
            smooth: None,
            countdown: None,
        });
    }

    /// By medal.
    pub fn show(&mut self, on: [bool; 3]) {
        for m in Medal::ALL {
            self.run(GhostsSet {
                shown: on[m.index()].into(),
                ..GhostsSet::of(m)
            });
        }
    }

    pub fn follow(&mut self, m: Medal) {
        self.run(GhostsFollow::of(m));
    }

    pub fn advance(&mut self, seconds: f64) -> bool {
        self.0.advance(seconds, SEEN)
    }

    pub fn ticks(&self) -> f64 {
        self.state().stage.transport.ticks()
    }

    pub fn playing(&self) -> bool {
        self.state().stage.transport.playing
    }
}
