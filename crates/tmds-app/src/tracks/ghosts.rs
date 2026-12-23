//! Medal ghosts driving on the open track, without a GPU or any UI: which are shown, the one clock they share, where their
//! cars are, which of them hide each other, and what can be said about them (`docs/formats/ghosts.md`).
//!
//! The clock counts **ticks**, one per record: a car stands where its record says, as in the game. Between records it is moved on only in
//! slow motion ([`Playback::interpolation`]). Nothing here allocates per frame, except for texts.

use std::cell::OnceCell;

use tmds_core::cars::{CarPose, CarRig, PoseSource};
use tmds_core::ghosts::{
    Ghost, Interpolation, Medal, Split, SplitPoint, StreamEnd, TICK, TrackRun, advance_ticks,
    roll_wheels, split_difference,
};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Chase1Params, HudTime, Track, TrackSource, fx};
use tmds_render::LineOverlay;

use super::chase::{Chase, View};
use super::garage::Placed;

/// Playback speeds, with their labels.
pub const SPEEDS: [(f64, &str); 5] = [
    (0.25, "1/4x"),
    (0.5, "1/2x"),
    (1.0, "1x"),
    (2.0, "2x"),
    (4.0, "4x"),
];
/// A step of the arrow keys with Shift: about a second.
pub const LONG_STEP: i32 = 60;
/// Longest time one frame of the app moves the clock by, in seconds: after a pause (a hidden browser tab) the race goes on
/// where it was.
const MAX_FRAME: f64 = 0.25;
/// Ticks between a ghost's clock and its car worth a note: a sixth of a second.
const NOTABLE_TICKS: i64 = 10;
/// How far above the car's origin, along its up direction, the driven line runs: through the middle of the car (u).
const LINE_HEIGHT: f32 = 0.5;
/// Shorter steps of the driven line are left out (u).
const LINE_STEP: f32 = 0.2;

/// A decoded ghost and what is worked out once.
pub struct Driver {
    pub ghost: Ghost,
    /// In driving order, the finish last.
    pub splits: Vec<Split>,
    pub notes: Vec<String>,
    /// The recording ends a little before its own time, but its car has crossed the finish line (ghosts.md §7.3).
    short: bool,
    /// The distance driven up to each record, for wheels that roll.
    distances: OnceCell<Vec<f64>>,
}

impl Driver {
    /// `run`: the ghost's path through its track's checkpoints, if it is known.
    pub fn new(ghost: Ghost, run: Option<&TrackRun>) -> Self {
        Self {
            splits: ghost.splits(),
            notes: notes(&ghost, run),
            short: !ghost.reaches_finish_time() && run.is_some_and(|r| r.finish().is_some()),
            ghost,
            distances: OnceCell::new(),
        }
    }

    /// Decodes nothing: `ghost` is from [`tmds_core::ghosts::load_ghost`].
    ///
    /// # Errors
    /// The ghost is of another track.
    pub fn on_track(ghost: Ghost, track: &Track) -> Result<Self, String> {
        let ghost = ghost.with_track(track).map_err(|e| e.to_string())?;
        let run = tmds_core::ghosts::run_track(&ghost, track).ok();
        Ok(Self::new(ghost, run.as_ref()))
    }

    /// The clock time a split is passed at in this recording.
    pub fn tick_of(&self, s: &Split) -> f64 {
        let ticks = f64::from(s.time_raw / TICK as u32);
        if self.short {
            ticks.min(self.ghost.last_tick())
        } else {
            ticks
        }
    }

    fn distances(&self) -> &[f64] {
        self.distances.get_or_init(|| self.ghost.distances_u())
    }

    /// The length of the whole way (u).
    pub fn length(&self) -> f64 {
        self.distances().last().copied().unwrap_or(0.0)
    }

    /// The distance driven at a clock time.
    fn distance(&self, ticks: f64) -> f64 {
        let all = self.distances();
        let Some(i) = self.ghost.shown_record(ticks) else {
            return 0.0;
        };
        let here = all[i];
        let next = all.get(i + 1).copied().unwrap_or(here);
        here + (next - here) * (ticks - i as f64).clamp(0.0, 1.0)
    }

    /// The driven path as lines through the middle of the car.
    pub fn line(&self, [r, g, b]: [u8; 3]) -> LineOverlay {
        let mut o = LineOverlay::new();
        let point = |i: usize| -> Option<[f32; 3]> {
            let m = self.ghost.records().get(i)?.matrix().m;
            let f = |v: i32| v as f32 / 4096.0;
            Some(std::array::from_fn(|k| {
                f(m[3][k]) + f(m[1][k]) * LINE_HEIGHT
            }))
        };
        let Some(mut from) = point(0) else { return o };
        let last = self.ghost.records().len() - 1;
        for i in 1..=last {
            let Some(to) = point(i) else { break };
            if self.ghost.is_jump(i) {
                from = to;
                continue;
            }
            let long = tmds_render::math::length(tmds_render::math::sub(to, from)) >= LINE_STEP;
            if long || i == last {
                o.push(from, to, [r, g, b, 255]);
                from = to;
            }
        }
        o
    }
}

/// What a visitor should know about a ghost that is not as it should be, in plain words.
fn notes(g: &Ghost, run: Option<&TrackRun>) -> Vec<String> {
    let seconds = |ticks: f64| ticks * f64::from(TICK) / 4096.0;
    let mut out = Vec::new();
    if matches!(g.end(), StreamEnd::Damaged(_)) {
        out.push(format!(
            "This recording is damaged in the game's own files. It breaks off after {:.1} seconds, and in this viewer the car \
             stops there. Its times are not affected.",
            seconds(g.last_tick())
        ));
        // It never gets to the finish; how far the clock has drifted by then, the last point it passes tells.
        let ahead = run.and_then(TrackRun::clock_ahead_ticks).unwrap_or(0);
        if ahead >= NOTABLE_TICKS {
            out.push(format!(
                "Until then the clock of this recording runs ahead of its car: the car passes the last checkpoint before the \
                 break {:.1} seconds before its own time.",
                seconds(ahead as f64)
            ));
        }
        return out;
    }
    let Some(run) = run else { return out };
    let ahead = run
        .finish()
        .and_then(|c| c.clock_ahead_ticks())
        .unwrap_or(0);
    if ahead >= NOTABLE_TICKS {
        out.push(format!(
            "The clock of this recording runs ahead of its car: the car crosses the finish line {:.1} seconds before its \
             own time. The same happens in the game.",
            seconds(ahead as f64)
        ));
        return out;
    }
    for c in &run.crossings {
        let SplitPoint::Checkpoint { checkpoint, .. } = c.point else {
            continue;
        };
        let late = c.clock_ahead_ticks().unwrap_or(0);
        if late >= NOTABLE_TICKS {
            out.push(format!(
                "The time of checkpoint {} is {:.1} seconds later than the car gets there. The checkpoint was probably \
                 moved after the ghost was recorded.",
                checkpoint + 1,
                seconds(late as f64)
            ));
        }
    }
    out
}

/// The ghosts of the open track.
pub struct Race {
    pub source: TrackSource,
    pub env: Environment,
    /// By [`Medal::index`]; `None` until decoded.
    pub drivers: [Option<Result<Driver, String>>; 3],
    /// The skins the game's rule gives them, by medal.
    pub skins: [u8; 3],
    chase: Chase,
}

impl Race {
    /// `None` for a track without ghosts.
    pub fn new(source: TrackSource, env: Environment, chase: Chase1Params) -> Option<Self> {
        Some(Self {
            skins: tmds_core::ghosts::ghost_skins(&source, None)?,
            source,
            env,
            drivers: [None, None, None],
            chase: Chase::new(chase),
        })
    }

    pub fn driver(&self, m: Medal) -> Option<&Driver> {
        self.drivers[m.index()].as_ref()?.as_ref().ok()
    }
}

/// What the player's HUD would say about a ghost at a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub clock: HudTime,
    pub kmh: i32,
    /// The lap it is in, and how many there are.
    pub lap: (u32, u32),
    /// How many of [`Driver::splits`] are behind it.
    pub passed: usize,
    pub finished: bool,
    /// The recording is over: the car only stands there.
    pub ended: bool,
}

/// The ghosts and how they are shown. The choices outlive the track.
pub struct Playback {
    pub race: Option<Race>,
    pub on: [bool; 3],
    /// The ghost the clock, the details and the follow camera are about; see [`Playback::focus`].
    pub focus: Medal,
    /// The ghost it is compared with; see [`Playback::versus`].
    pub versus: Medal,
    pub playing: bool,
    pub speed: f64,
    /// The clock is held: the timeline is being dragged.
    pub held: bool,
    ticks: f64,
    /// The game hides a car on top of another one.
    pub hide_overlaps: bool,
    /// The near model with its wheels, as in the game's replay of the last race; else the one it draws for other cars.
    pub detailed: bool,
    pub lines: bool,
    pub names: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            race: None,
            on: [false, false, true],
            focus: Medal::Gold,
            versus: Medal::Silver,
            playing: false,
            speed: 1.0,
            held: false,
            ticks: 0.0,
            hide_overlaps: true,
            detailed: true,
            lines: false,
            names: true,
        }
    }
}

impl Playback {
    /// Another track, or none: its ghosts wait at the start.
    pub fn open(&mut self, race: Option<Race>) {
        self.race = race;
        self.playing = false;
        self.held = false;
        self.ticks = 0.0;
    }

    /// The next ghost to decode: the ones that are shown first, then the others, whose times are compared.
    pub fn next_to_decode(&self) -> Option<Medal> {
        let race = self.race.as_ref()?;
        let missing = |m: &Medal| race.drivers[m.index()].is_none();
        let shown = Medal::ALL.into_iter().rev().filter(|m| self.on[m.index()]);
        shown.chain(Medal::ALL).find(missing)
    }

    /// Whether every ghost that is on can be shown, or is known not to be.
    pub fn is_ready(&self) -> bool {
        self.race
            .as_ref()
            .is_some_and(|r| (0..3).all(|i| !self.on[i] || r.drivers[i].is_some()))
    }

    /// The ghosts that are on and can be shown, best first.
    pub fn shown(&self) -> impl Iterator<Item = (Medal, &Driver)> {
        let race = self.race.as_ref();
        Medal::ALL
            .into_iter()
            .rev()
            .filter(|m| self.on[m.index()])
            .filter_map(move |m| Some((m, race?.driver(m)?)))
    }

    /// The ghost that is followed: the chosen one, or the best one shown.
    pub fn focus(&self) -> Option<(Medal, &Driver)> {
        let chosen = self.shown().find(|(m, _)| *m == self.focus);
        chosen.or_else(|| self.shown().next())
    }

    /// The ghost [`Playback::focus`] is compared with: the chosen one, or another. It need not be shown.
    pub fn versus(&self) -> Option<(Medal, &Driver)> {
        let (focus, _) = self.focus()?;
        let others = [self.versus, Medal::Silver, Medal::Gold];
        let m = others.into_iter().find(|m| *m != focus)?;
        Some((m, self.race.as_ref()?.driver(m)?))
    }

    pub fn ticks(&self) -> f64 {
        self.ticks
    }

    /// Where the longest recording shown ends.
    pub fn end(&self) -> f64 {
        self.shown()
            .map(|(_, d)| d.ghost.last_tick())
            .fold(0.0, f64::max)
    }

    /// Goes to a moment, as far as there is one. The ghosts may not be decoded yet. While none is shown, the clock stays
    /// where it is: the next one that is switched on goes on from there.
    pub fn seek(&mut self, ticks: f64) {
        if self.is_ready() && self.focus().is_none() {
            return;
        }
        let end = if self.is_ready() {
            self.end()
        } else {
            f64::MAX
        };
        self.ticks = advance_ticks(ticks, 0.0, 0.0, 0.0..=end);
    }

    /// Goes to a race time in seconds, for the command line.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn seek_seconds(&mut self, seconds: f64) {
        // The nearest record.
        self.seek((seconds * 4096.0 / f64::from(TICK)).round());
    }

    /// Ghosts have been switched on or off: the race may be shorter now, and without any it stops.
    pub fn ghosts_changed(&mut self) {
        self.playing &= self.on != [false; 3];
        self.seek(self.ticks);
    }

    /// Whether the picture shows a moment after the start.
    pub fn has_started(&self) -> bool {
        self.moment() > 0.0
    }

    /// Moves by whole records and stops there.
    pub fn step(&mut self, records: i32) {
        self.playing = false;
        self.seek(self.ticks.floor() + f64::from(records));
    }

    pub fn restart(&mut self) {
        self.ticks = 0.0;
    }

    /// Play or pause; at the end, play from the start.
    pub fn toggle(&mut self) {
        self.playing = !self.playing && self.focus().is_some();
        if self.playing && self.ticks >= self.end() {
            self.ticks = 0.0;
        }
    }

    /// Whether the clock runs. Not before all ghosts that take part are there.
    pub fn is_running(&self) -> bool {
        self.playing && !self.held && self.is_ready() && self.focus().is_some()
    }

    /// Lets `seconds` go by. Whether anything has moved.
    pub fn advance(&mut self, seconds: f64) -> bool {
        if !self.is_running() {
            return false;
        }
        let before = self.moment();
        let end = self.end();
        self.ticks = advance_ticks(
            self.ticks,
            seconds.clamp(0.0, MAX_FRAME),
            self.speed,
            0.0..=end,
        );
        if self.ticks >= end {
            self.playing = false;
        }
        self.moment() != before
    }

    /// Between the records in slow motion, an addition of this viewer; else as the game.
    pub fn interpolation(&self) -> Interpolation {
        if self.speed < 1.0 {
            Interpolation::Linear
        } else {
            Interpolation::Off
        }
    }

    /// The clock as far as it can be seen: what the cars' places depend on.
    fn moment(&self) -> f64 {
        match self.interpolation() {
            Interpolation::Linear => self.ticks,
            Interpolation::Off => self.ticks.floor(),
        }
    }

    fn pose(&self, d: &Driver, rig: &CarRig) -> Option<CarPose> {
        let mut pose = d.ghost.pose_at(self.ticks, self.interpolation())?;
        if self.detailed {
            pose.spin = roll_wheels(d.distance(self.moment()), rig.radius);
        }
        Some(pose)
    }

    /// Where the followed car is, in u.
    pub fn focus_position(&self) -> Option<[f32; 3]> {
        let pose = self
            .focus()?
            .1
            .ghost
            .pose_at(self.ticks, self.interpolation())?;
        Some(pose.matrix.m[3].map(|v| fx::to_f64(v) as f32))
    }

    /// The cars to draw, by medal. `following`: the camera goes with [`Playback::focus`]. `painted`: whether a skin is there; a
    /// car without its skin waits, and hides no other one.
    pub fn cars(
        &self,
        rig: &CarRig,
        following: bool,
        painted: impl Fn(u8) -> bool,
    ) -> [Option<Placed>; 3] {
        let skins = self.race.as_ref().map_or([0; 3], |r| r.skins);
        let mut poses: [Option<CarPose>; 3] = [None; 3];
        for (m, d) in self.shown().filter(|(m, _)| painted(skins[m.index()])) {
            poses[m.index()] = self.pose(d, rig);
        }
        let at = poses.map(|p| p.map(|p| p.matrix.m[3].map(fx::to_f64)));
        let focus = self.focus().map(|(m, _)| m.index()).filter(|_| following);
        let seen = if self.hide_overlaps {
            visible(at, focus)
        } else {
            [Seen::Whole; 3]
        };
        std::array::from_fn(|i| {
            let pose = poses[i].filter(|_| seen[i] != Seen::Hidden)?;
            Some(Placed {
                skin: skins[i],
                // The only error is an angle that no recording holds.
                parts: rig.assemble(&pose, PoseSource::Recording).ok()?,
                shadow: seen[i] == Seen::Whole,
            })
        })
    }

    /// The game's camera behind [`Playback::focus`], and its vertical field of view on the DS screen.
    pub fn chase(&mut self) -> Option<(View, f32)> {
        let (m, _) = self.focus()?;
        let (ticks, smooth) = (self.ticks, self.interpolation() == Interpolation::Linear);
        let race = self.race.as_mut()?;
        let driver = race.drivers[m.index()].as_ref()?.as_ref().ok()?;
        let view = race.chase.view(m, &driver.ghost, ticks, smooth)?;
        Some((view, race.chase.fov_y()))
    }

    /// Chooses the ghost to follow and to talk about.
    pub fn set_focus(&mut self, m: Medal) {
        self.focus = m;
        self.on[m.index()] = true;
    }

    /// What the HUD would show for a ghost.
    pub fn live(&self, d: &Driver) -> Live {
        let g = &d.ghost;
        let ended = self.ticks >= g.last_tick();
        let raw = if ended && d.short {
            // Across the line: the official time, though the recording stops just before it.
            i32::try_from(g.header().finish_time).unwrap_or(i32::MAX)
        } else {
            g.race_time_raw(self.ticks)
        };
        let passed = d
            .splits
            .iter()
            .take_while(|s| i64::from(s.time_raw) <= i64::from(raw))
            .count();
        let done = &d.splits[..passed];
        let laps = g.header().lap_count.max(1);
        let ends = done
            .iter()
            .filter(|s| matches!(s.point, SplitPoint::LapEnd { .. }));
        let record = g.shown_record(self.ticks).unwrap_or(0);
        Live {
            clock: HudTime::from_raw(raw),
            // Where the recording ends the car stands still, whatever its last step was.
            kmh: g.speed_kmh(record).filter(|_| !ended).unwrap_or(0),
            lap: ((ends.count() as u32 + 1).min(laps), laps),
            passed,
            finished: done.iter().any(|s| s.point == SplitPoint::Finish),
            ended,
        }
    }
}

/// The name of a place where the time is taken, with the number the track's markers show.
pub fn point_name(p: SplitPoint) -> String {
    match p {
        SplitPoint::Checkpoint { checkpoint, .. } => format!("Checkpoint {}", checkpoint + 1),
        SplitPoint::LapEnd { lap } => format!("End of lap {}", lap + 1),
        SplitPoint::Finish => "Finish".into(),
    }
}

/// A split against another ghost's, as the HUD writes it: `-0:00.42` is ahead, `+0:00.42` behind.
pub fn gap(s: &Split, other: &Driver) -> Option<String> {
    let theirs = other.ghost.time_at(s.point)?;
    Some(split_difference(s.time_raw, theirs).to_string())
}

/// What of a car is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    Whole,
    WithoutShadow,
    Hidden,
}

/// Which cars hide others (ghosts.md §5.5). `at`: where the cars are, in u, for those that take part. `followed`: the car the
/// camera is behind, near which no other one is drawn. Of two others in one place the lower medal is.
fn visible(at: [Option<[f64; 3]>; 3], followed: Option<usize>) -> [Seen; 3] {
    // `playerCarUpdate`: squared distances of 0x19A, 0x5000 and 0x200 raw.
    const HIDE: f64 = 0x19A as f64 / 4096.0;
    const NO_SHADOW: f64 = 0x5000 as f64 / 4096.0;
    const PAIR: f64 = 0x200 as f64 / 4096.0;
    let apart = |a: usize, b: usize| -> Option<f64> {
        let (a, b) = (at[a]?, at[b]?);
        Some((0..3).map(|k| (a[k] - b[k]).powi(2)).sum())
    };
    let mut seen = [Seen::Whole; 3];
    for (i, seen) in seen.iter_mut().enumerate() {
        match followed.filter(|&f| f != i).and_then(|f| apart(f, i)) {
            Some(d) if d <= HIDE => *seen = Seen::Hidden,
            Some(d) if d < NO_SHADOW => *seen = Seen::WithoutShadow,
            _ => {}
        }
    }
    for i in 0..3 {
        for j in i + 1..3 {
            let takes_part = |k: usize| followed != Some(k) && seen[k] != Seen::Hidden;
            if takes_part(i) && takes_part(j) && apart(i, j).is_some_and(|d| d < PAIR) {
                seen[j] = Seen::Hidden;
            }
        }
    }
    seen
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub mod tests {
    use super::*;
    use tmds_core::ghosts::{CarSample, RECORDS_PER_SECOND, RecordWriter};
    use tmds_core::tracks::Mtx43;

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

    pub fn made_up(drive: Drive, finish: u32) -> Ghost {
        let g = Ghost::decode(&file(drive, finish)).expect("a valid ghost");
        assert_eq!(g.records().len(), finish as usize + 50);
        g
    }

    /// Three made-up ghosts on a race: gold is the fastest.
    pub fn race() -> Race {
        let source = TrackSource::parse("sta/practice/0").expect("a race");
        let mut r =
            Race::new(source, Environment::Stadium, Chase1Params::default()).expect("a race");
        for (m, finish) in Medal::ALL.into_iter().zip([400, 360, 300]) {
            r.drivers[m.index()] = Some(Ok(Driver::new(made_up(Drive::Circle, finish), None)));
        }
        r
    }

    fn playback() -> Playback {
        let mut p = Playback::default();
        p.open(Some(race()));
        p
    }

    #[test]
    fn the_clock_runs_as_the_games() {
        let mut p = playback();
        assert_eq!(p.end(), 349.0, "gold alone");
        assert!(!p.advance(1.0), "paused");
        p.toggle();
        for _ in 0..60 {
            p.advance(1.0 / RECORDS_PER_SECOND);
        }
        assert!((p.ticks() - 60.0).abs() < 1e-3, "{}", p.ticks());
        // Speeds, whatever the length of the frames.
        for (speed, _) in SPEEDS {
            p.restart();
            p.speed = speed;
            for dt in [0.004, 0.1, 0.016, 0.03] {
                p.advance(dt);
            }
            let expected = 0.15 * speed * RECORDS_PER_SECOND;
            assert!(
                (p.ticks() - expected).abs() < 1e-6,
                "{speed}: {}",
                p.ticks()
            );
        }
        // A hidden tab: the race goes on nearly where it was.
        p.speed = 1.0;
        p.restart();
        p.advance(3600.0);
        assert!(p.ticks() < 16.0, "{}", p.ticks());
        // A record that is still on screen is nothing new, except in slow motion.
        p.seek(20.0);
        assert!(!p.advance(0.001) && p.ticks() > 20.0);
        p.speed = 0.25;
        assert!(p.advance(0.001));
        // It stops at the end, and starts again from there.
        p.speed = 4.0;
        p.seek(345.0);
        assert!(p.advance(0.2));
        assert_eq!((p.ticks(), p.playing), (349.0, false));
        p.toggle();
        assert_eq!((p.ticks(), p.playing), (0.0, true));
        // Held while the timeline is dragged.
        p.held = true;
        assert!(!p.advance(0.1));
    }

    #[test]
    fn stepping_and_seeking_stay_in_the_race() {
        let mut p = playback();
        p.playing = true;
        p.step(3);
        assert_eq!((p.ticks(), p.playing), (3.0, false));
        p.step(-10);
        assert_eq!(p.ticks(), 0.0);
        for bad in [f64::NAN, -5.0, f64::NEG_INFINITY] {
            p.seek(bad);
            assert_eq!(p.ticks(), 0.0, "{bad}");
        }
        p.seek(1e300);
        assert_eq!(p.ticks(), 349.0);
        // A longer ghost makes the race longer, a shorter one ends it earlier.
        p.on = [true, false, true];
        assert_eq!(p.end(), 449.0);
        p.seek_seconds(1.0);
        assert_eq!(p.ticks(), 60.0);
        // Before they are decoded a moment can be asked for; it is kept.
        let mut q = Playback::default();
        let source = TrackSource::parse("sta/practice/0").expect("a race");
        q.open(Race::new(
            source,
            Environment::Stadium,
            Chase1Params::default(),
        ));
        q.seek_seconds(12.5);
        assert_eq!(q.ticks(), 753.0);
        assert_eq!(q.next_to_decode(), Some(Medal::Gold));
        q.on = [false, true, false];
        assert_eq!(q.next_to_decode(), Some(Medal::Silver));
        q.playing = true;
        assert!(!q.advance(0.1), "not before it is there");
    }

    #[test]
    fn switching_all_ghosts_off_stops_the_clock_where_it_is() {
        let mut p = playback();
        p.seek(120.0);
        p.toggle();
        p.on = [false; 3];
        p.ghosts_changed();
        assert_eq!((p.ticks(), p.playing), (120.0, false));
        p.seek(30.0);
        p.step(5);
        p.playing = true;
        assert!(!p.advance(0.1));
        assert_eq!(p.ticks(), 120.0, "nothing to go through");
        p.on = [true, false, false];
        p.ghosts_changed();
        assert_eq!(p.ticks(), 120.0, "it goes on from there");
        // A shorter race ends earlier.
        p.seek(440.0);
        p.on = [false, false, true];
        p.ghosts_changed();
        assert_eq!(p.ticks(), 349.0);
    }

    /// Two of the game's recordings stop just before their own time, with the car across the line.
    #[test]
    fn a_recording_that_stops_past_the_line_has_finished() {
        use tmds_core::ghosts::Crossing;
        let time = 360 * TICK as u32;
        let mut bytes = file(Drive::Straight, 300);
        bytes[4..8].copy_from_slice(&time.to_le_bytes());
        let ghost = || Ghost::decode(&bytes).expect("a ghost");
        assert!(!ghost().reaches_finish_time());
        let run = |point| TrackRun {
            crossings: vec![Crossing {
                point,
                record: 340,
                time_raw: Some(time),
            }],
        };
        let lap = SplitPoint::LapEnd { lap: 0 };
        for (point, home) in [(SplitPoint::Finish, true), (lap, false)] {
            let mut p = playback();
            let d = Driver::new(ghost(), Some(&run(point)));
            if let Some(r) = &mut p.race {
                r.drivers[2] = Some(Ok(d));
            }
            p.seek(348.0);
            let live = |p: &Playback| p.live(p.focus().expect("gold").1);
            assert!(!live(&p).finished && !live(&p).ended);
            p.seek(349.0);
            let l = live(&p);
            assert_eq!((l.ended, l.finished), (true, home));
            assert_eq!(l.clock == HudTime::from_raw(time as i32), home);
            // Its mark is on the timeline, which ends with the recording.
            let d = p.focus().expect("gold").1;
            let finish = d.splits.last().expect("the finish");
            assert_eq!(d.tick_of(finish), if home { 349.0 } else { 360.0 });
        }
    }

    #[test]
    fn the_details_follow_the_clock() {
        let mut p = playback();
        let at = |p: &mut Playback, t: f64| {
            p.seek(t);
            p.live(p.focus().expect("gold").1)
        };
        let l = at(&mut p, 0.0);
        assert_eq!((l.kmh, l.lap, l.passed, l.finished), (0, (1, 2), 0, false));
        let l = at(&mut p, 74.0);
        // 0.5 u per record.
        assert_eq!((l.kmh, l.passed), (107, 0));
        assert_eq!(at(&mut p, 75.0).passed, 1);
        assert_eq!(
            (at(&mut p, 150.0).lap, at(&mut p, 150.0).passed),
            ((2, 2), 2)
        );
        let l = at(&mut p, 300.0);
        assert!(l.finished && !l.ended && l.passed == 4);
        // The clock stops at the finish while the car rolls on.
        assert_eq!(at(&mut p, 340.0).clock, l.clock);
        let l = at(&mut p, 349.0);
        assert_eq!((l.ended, l.kmh), (true, 0), "it stands");

        let (focus, gold) = p.focus().expect("gold");
        let (other, silver) = p.versus().expect("silver");
        assert_eq!((focus, other), (Medal::Gold, Medal::Silver));
        let names: Vec<String> = gold.splits.iter().map(|s| point_name(s.point)).collect();
        assert_eq!(
            names,
            ["Checkpoint 1", "End of lap 1", "Checkpoint 1", "Finish"]
        );
        // 15 ticks of 0x44 are 0.249 s, cut off.
        assert_eq!(gap(&gold.splits[0], silver).as_deref(), Some("-0:00.24"));
        assert_eq!(gap(&silver.splits[0], gold).as_deref(), Some("+0:00.24"));
    }

    #[test]
    fn the_followed_ghost_is_one_that_is_shown() {
        let mut p = playback();
        p.focus = Medal::Bronze;
        assert_eq!(p.focus().map(|f| f.0), Some(Medal::Gold), "bronze is off");
        p.set_focus(Medal::Bronze);
        assert_eq!(p.focus().map(|f| f.0), Some(Medal::Bronze));
        p.versus = Medal::Bronze;
        assert_eq!(p.versus().map(|f| f.0), Some(Medal::Silver), "not itself");
        p.on = [false; 3];
        assert!(p.focus().is_none() && p.versus().is_none());
        p.toggle();
        assert!(!p.playing, "nobody drives");
        // One that cannot be read does not stand in the way.
        p.on = [true; 3];
        if let Some(r) = &mut p.race {
            r.drivers[2] = Some(Err("broken".into()));
        }
        assert!(p.is_ready());
        assert_eq!(p.shown().count(), 2);
    }

    #[test]
    fn cars_in_one_place_hide_each_other() {
        use Seen::{Hidden, Whole, WithoutShadow};
        let at = |x: [f64; 3]| x.map(|x| Some([x, 0.0, 0.0]));
        // At the start all three stand in one place: the lowest medal is drawn, or the one that is followed.
        assert_eq!(visible(at([0.0; 3]), None), [Whole, Hidden, Hidden]);
        assert_eq!(visible(at([0.0; 3]), Some(2)), [Hidden, Hidden, Whole]);
        // Near the followed car a shadow is left out, farther away nothing.
        assert_eq!(
            visible(at([2.2, 2.3, 0.0]), Some(2)),
            [WithoutShadow, Hidden, Whole]
        );
        assert_eq!(
            visible(at([2.2, 2.6, 0.0]), Some(2)),
            [WithoutShadow, Whole, Whole]
        );
        assert_eq!(
            visible(at([0.33, 5.0, 0.0]), Some(2)),
            [WithoutShadow, Whole, Whole]
        );
        assert_eq!(visible(at([0.0, 0.36, 0.0]), None), [Whole, Whole, Hidden]);
        // One that is hidden, or switched off, hides nobody.
        assert_eq!(
            visible(at([0.1, 0.4, 0.0]), Some(2)),
            [Hidden, WithoutShadow, Whole]
        );
        let without_bronze = [None, Some([0.0; 3]), Some([0.0; 3])];
        assert_eq!(visible(without_bronze, None), [Whole, Whole, Hidden]);
    }

    #[test]
    fn overlapping_cars_can_all_be_shown() {
        let mut p = playback();
        p.on = [true; 3];
        let rig = rig();
        let count =
            |p: &Playback, following| p.cars(&rig, following, |_| true).iter().flatten().count();
        assert_eq!((count(&p, false), count(&p, true)), (1, 1));
        p.hide_overlaps = false;
        assert_eq!(count(&p, false), 3);
        let all = p.cars(&rig, false, |_| true);
        assert!(all.iter().flatten().all(|c| c.shadow));
        // All drive alike here: they stay together.
        p.hide_overlaps = true;
        p.seek(200.0);
        assert_eq!(count(&p, true), 1);
        assert!(
            p.cars(&rig, true, |_| true)[2].is_some(),
            "gold is followed"
        );
        // Bronze would hide the others here, but not before it has its skin.
        let bronze = p.race.as_ref().expect("a race").skins[0];
        let there = p.cars(&rig, false, |s| s != bronze).map(|c| c.is_some());
        assert_eq!(there, [false, true, false]);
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

    #[test]
    fn detailed_wheels_roll_with_the_road() {
        let mut p = playback();
        p.detailed = true;
        let spin = |p: &mut Playback, t: f64| {
            p.seek(t);
            let d = p.focus().expect("gold").1;
            p.pose(d, &rig()).expect("a pose").spin[0]
        };
        let (a, b) = (spin(&mut p, 100.0), spin(&mut p, 101.0));
        // 0.5 u on a wheel of 0.25 u: 2 radians forwards.
        let turned = (b - a).rem_euclid(0x6488);
        assert!((turned - 8192).abs() < 60, "{turned}");
        p.detailed = false;
        assert_eq!(
            (spin(&mut p, 100.0) - spin(&mut p, 101.0)).rem_euclid(0x6488),
            0x800,
            "the game's"
        );
    }

    #[test]
    fn the_driven_line_is_whole() {
        let d = Driver::new(made_up(Drive::Straight, 200), None);
        let l = d.line([1, 2, 3]).lines;
        assert!(l.windows(2).all(|w| w[0].b == w[1].a), "no gap");
        let (first, last) = (l[0].a, l[l.len() - 1].b);
        assert!((first[2] - 100.0).abs() < 0.01 && (last[2] - 219.5).abs() < 0.01);
        assert!(
            (first[1] - 5.5).abs() < 0.01,
            "through the car, not the road"
        );
        assert!(l.len() < 245, "standing still adds nothing");
        assert_eq!(l[0].color, [1, 2, 3, 255]);
    }

    #[test]
    fn a_damaged_recording_is_explained() {
        let mut bytes = file(Drive::Straight, 600);
        // Junk in the middle of the stream.
        let at = bytes.len() / 2;
        bytes[at..at + 40].fill(0xFF);
        let g = Ghost::decode(&bytes).expect("a ghost");
        assert!(g.end().is_damaged());
        let d = Driver::new(g, None);
        assert_eq!(d.notes.len(), 1);
        for said in [
            "damaged in the game's own files",
            "in this viewer the car stops",
        ] {
            assert!(d.notes[0].contains(said), "{:?}", d.notes);
        }
        // Its clock may be ahead as well.
        let run = TrackRun {
            crossings: vec![tmds_core::ghosts::Crossing {
                point: SplitPoint::LapEnd { lap: 0 },
                record: 100,
                time_raw: Some(160 * TICK as u32),
            }],
        };
        let notes = Driver::new(d.ghost, Some(&run)).notes;
        assert_eq!(notes.len(), 2);
        assert!(notes[1].contains("break 1.0 seconds before"), "{notes:?}");
        assert!(
            Driver::new(made_up(Drive::Straight, 60), None)
                .notes
                .is_empty()
        );
    }
}
