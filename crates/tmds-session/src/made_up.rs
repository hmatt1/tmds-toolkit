//! Tests only, here and in the app: made-up ghosts, a race with three of them, and a session to play it in.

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
use crate::race::{Driver, Race, Recording};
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
    Race::new(source, Environment::Stadium, Chase1Params::default(), None).expect("a race")
}

/// How long the ghost of a medal takes in [`race`]: gold is the fastest.
pub fn finish_of(m: Medal) -> u32 {
    [400, 360, 300][m.index()]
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
};

/// A session and a person at it, who does everything with commands.
pub struct Playback(pub Session);

/// With the made-up race open.
pub fn playback() -> Playback {
    let mut s = Session::default();
    s.open_race(Some(race()));
    Playback(s)
}

/// As a script sends a file.
pub fn to_base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let group = |g: &[u8]| {
        let all = g.iter().fold(0u32, |a, b| a << 8 | u32::from(*b)) << (8 * (3 - g.len()));
        let digit = |k: usize| match k <= g.len() {
            true => DIGITS[(all >> (18 - 6 * k)) as usize & 63] as char,
            false => '=',
        };
        [0, 1, 2, 3].map(digit)
    };
    bytes.chunks(3).flat_map(group).collect()
}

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
    s.start_jobs();
    while let Some(mut slice) = s.next_slice() {
        slice.go(|| true);
        s.give_back(slice);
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
        self.run(PlaybackSet { speed });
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
