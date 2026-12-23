//! Ghost files that hold the buttons (`docs/formats/studio-ghost.md`): a normal ghost of the game, and behind its records our block.
//! Writing one from a [`Drive`], reading it, driving it again and comparing.

use tmds_core::ghosts::{Ghost, RawRecord, StreamEnd, track_layout};
use tmds_core::pieces::Environment;
use tmds_core::rom::sha1;
use tmds_core::tracks::{Track, TrackKind, TrackSource};

use crate::drive::{Drive, DriveError, MAX_UPDATES, SAVE_EVERY};
use crate::{Buttons, Rules, RunStart, SIM_VERSION, Stop, World};

/// The block's first bytes. 0xFF is the first byte of no valid record.
pub const MARK: [u8; 8] = *b"\xFFTMDSg\r\n";
/// The block's version that is written here.
pub const VERSION: u16 = 1;
/// Updates between two check values.
const INTERVAL: usize = 4 * SAVE_EVERY;
/// Bytes before the names.
const FIXED: usize = 68;
const SHA1: usize = 20;
const NONE: u8 = 0xFF;
/// The most characters of a driver's name.
pub const MAX_NAME: usize = 64;
const MAX_TRACK_NAME: usize = 32;

/// What kind of race a ghost was driven in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Race,
    Platform,
    Puzzle,
    TestDrive,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::Race, Kind::Platform, Kind::Puzzle, Kind::TestDrive];

    /// The kind a track is driven in.
    pub fn of(source: &TrackSource) -> Self {
        match source.kind {
            TrackKind::Platform => Kind::Platform,
            TrackKind::Puzzle => Kind::Puzzle,
            _ => Kind::Race,
        }
    }

    pub fn rules(self) -> Rules {
        match self {
            Kind::Race | Kind::Platform => Rules::Race,
            Kind::Puzzle => Rules::Puzzle,
            Kind::TestDrive => Rules::TestDrive,
        }
    }
}

/// Which track a ghost belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackId {
    /// The fingerprint of its layout, which decides.
    pub layout: [u8; 20],
    /// The name of a built-in track, as a hint.
    pub name: Option<String>,
}

impl TrackId {
    pub fn of(track: &Track) -> Self {
        Self {
            layout: track_layout(track),
            name: track
                .source
                .as_custom()
                .is_none()
                .then(|| track.source.name()),
        }
    }
}

/// What a file says about a drive besides the drive itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub track: TrackId,
    pub kind: Kind,
    /// Which balloons the track was loaded with, 0 to 2.
    pub balloon: u8,
    /// The skin's folder, 0 to 15.
    pub skin: Option<u8>,
    /// At most [`MAX_NAME`] characters: see [`is_name`].
    pub driver: Option<String>,
    /// Days since 1970-01-01.
    pub date: Option<u32>,
}

impl About {
    /// Of a drive on a loaded track, without a name or a date.
    pub fn of(track: &Track, balloon: u8) -> Self {
        Self {
            track: TrackId::of(track),
            kind: Kind::of(&track.source),
            balloon,
            skin: None,
            driver: None,
            date: None,
        }
    }
}

/// Whether a text can be a driver's name: 1 to [`MAX_NAME`] characters, no control characters, none that turn the direction of
/// text, no space at either end.
pub fn is_name(s: &str) -> bool {
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    };
    (1..=MAX_NAME).contains(&s.chars().count())
        && s.len() <= 255
        && s.trim() == s
        && !s.chars().any(odd)
}

fn is_track_name(s: &str) -> bool {
    (1..=MAX_TRACK_NAME).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/')
}

/// Our part of a ghost file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub about: About,
    /// [`SIM_VERSION`] of the program that wrote it.
    pub sim_version: u16,
    pub car: Environment,
    pub start: RunStart,
    /// Of every update from the reset on.
    pub buttons: Vec<Buttons>,
    pub respawns: u32,
    /// Updates between two check values: a multiple of [`SAVE_EVERY`].
    pub interval: u16,
    pub checks: Vec<u64>,
}

/// What is behind a ghost's records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Extra {
    /// Nothing of ours: a medal ghost or a plain one. The bytes there are leftovers.
    None,
    /// Our block, but it is not as it was written: the reason.
    Damaged(&'static str),
    /// A block of a newer version.
    Newer(u16),
    Good(Box<Block>),
}

/// Why a drive cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// It ended before the "go": there is nothing to see.
    NotStarted,
    /// Name, skin, balloon or kind are not what the format can hold, or not what was driven.
    About(&'static str),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::NotStarted => {
                f.write_str("the drive ends before the start, so there is nothing to record")
            }
            WriteError::About(what) => write!(f, "this cannot be written into a ghost: {what}"),
        }
    }
}

impl std::error::Error for WriteError {}

// ---- writing ----

/// The game's part alone: the file its own recorder would have made of the last attempt.
pub fn write_plain(drive: &Drive) -> Result<Vec<u8>, WriteError> {
    if drive.record_count() == 0 {
        return Err(WriteError::NotStarted);
    }
    Ok(drive.header().to_file(drive.records()))
}

/// The whole file: the game's part and our block, for the last attempt as far as it is driven.
pub fn write_ghost(drive: &Drive, about: &About) -> Result<Vec<u8>, WriteError> {
    let mut out = write_plain(drive)?;
    let world = drive.world();
    let bad = |what| Err(WriteError::About(what));
    if about.kind.rules() != world.rules {
        return bad("the kind of race is not the one that was driven");
    }
    if about.balloon > 2 {
        return bad("balloon variants are 0, 1 and 2");
    }
    if about.skin.is_some_and(|s| s > 15) {
        return bad("skins are 0 to 15");
    }
    if about.driver.as_deref().is_some_and(|n| !is_name(n)) {
        return bad("the name is empty, too long, or has characters that are not allowed");
    }
    if about
        .track
        .name
        .as_deref()
        .is_some_and(|n| !is_track_name(n))
    {
        return bad("the track's name");
    }
    if about.date == Some(0) {
        return bad("the date");
    }
    let block = Block {
        about: about.clone(),
        sim_version: SIM_VERSION,
        car: world.car.car,
        start: drive.attempt().start,
        buttons: drive.run().to_vec(),
        respawns: drive.state().race.respawn_count,
        interval: INTERVAL as u16,
        checks: drive.checks(INTERVAL),
    };
    block.append_to(&mut out);
    Ok(out)
}

impl Block {
    /// Writes the block behind `out`, which holds the game's part. Everything in it fits its field.
    fn append_to(&self, out: &mut Vec<u8>) {
        let begin = out.len();
        let mut presses: Vec<(Buttons, u16)> = Vec::new();
        for &b in &self.buttons {
            match presses.last_mut() {
                Some((held, n)) if *held == b && *n < u16::MAX => *n += 1,
                _ => presses.push((b, 1)),
            }
        }
        let track = self.about.track.name.as_deref().unwrap_or("");
        let driver = self.about.driver.as_deref().unwrap_or("");
        let length =
            FIXED + track.len() + driver.len() + 4 * presses.len() + 8 * self.checks.len() + SHA1;
        out.extend_from_slice(&MARK);
        for v in [VERSION, self.sim_version] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(length as u32).to_le_bytes());
        out.extend_from_slice(&self.about.track.layout);
        out.extend_from_slice(&[
            self.about.kind as u8,
            self.car.index() as u8,
            self.about.balloon,
            self.about.skin.unwrap_or(NONE),
            self.start.piece_ahead,
            0,
        ]);
        out.extend_from_slice(&self.start.before.0.to_le_bytes());
        for v in [
            self.respawns,
            self.about.date.unwrap_or(0),
            self.buttons.len() as u32,
            presses.len() as u32,
            self.checks.len() as u32,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.interval.to_le_bytes());
        out.extend_from_slice(&[track.len() as u8, driver.len() as u8]);
        out.extend_from_slice(track.as_bytes());
        out.extend_from_slice(driver.as_bytes());
        for (b, n) in presses {
            out.extend_from_slice(&b.0.to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
        }
        for c in &self.checks {
            out.extend_from_slice(&c.to_le_bytes());
        }
        debug_assert_eq!(out.len() + SHA1, begin + length);
        let sum = sha1(out);
        out.extend_from_slice(&sum);
    }

    /// Reads a block whose length and SHA-1 are right. `data` ends before the SHA-1.
    fn parse(data: &[u8]) -> Result<Self, &'static str> {
        let byte = |at: usize| data.get(at).copied().ok_or("too short");
        let u16_at = |at: usize| -> Result<u16, &'static str> {
            Ok(u16::from_le_bytes([byte(at)?, byte(at + 1)?]))
        };
        let u32_at = |at: usize| -> Result<u32, &'static str> {
            Ok(u32::from(u16_at(at)?) | u32::from(u16_at(at + 2)?) << 16)
        };
        let count = |at: usize| usize::try_from(u32_at(at)?).map_err(|_| "a count");
        let (updates, presses, checks) = (count(52)?, count(56)?, count(60)?);
        let interval = u16_at(64)?;
        let (track_len, driver_len) = (usize::from(byte(66)?), usize::from(byte(67)?));
        // Before any memory is taken: the counts against each other, the limits and the length.
        if !(1..=MAX_UPDATES).contains(&updates) || presses > updates {
            return Err("the number of updates");
        }
        if interval == 0
            || !usize::from(interval).is_multiple_of(SAVE_EVERY)
            || checks != updates.div_ceil(interval.into())
        {
            return Err("the number of check values");
        }
        if FIXED + track_len + driver_len + 4 * presses + 8 * checks != data.len() {
            return Err("its parts do not fill it");
        }
        let (track, rest) = data[FIXED..].split_at(track_len);
        let (driver, rest) = rest.split_at(driver_len);
        let (presses, checks) = rest.split_at(4 * presses);
        let text = |b: &[u8], fits: fn(&str) -> bool| match std::str::from_utf8(b) {
            Ok("") => Ok(None),
            Ok(s) if fits(s) => Ok(Some(s.to_owned())),
            _ => Err("a name"),
        };
        let mut buttons = Vec::with_capacity(updates);
        for p in presses.as_chunks::<4>().0 {
            let held = Buttons(u16::from_le_bytes([p[0], p[1]]));
            let n = usize::from(u16::from_le_bytes([p[2], p[3]]));
            if n == 0 || !held.is_possible() || n > updates - buttons.len() {
                return Err("the buttons");
            }
            buttons.resize(buttons.len() + n, held);
        }
        if buttons.len() != updates {
            return Err("the buttons do not add up");
        }
        let start = RunStart {
            before: Buttons(u16_at(42)?),
            piece_ahead: byte(40)?,
        };
        if !start.before.is_possible() {
            return Err("the buttons before the start");
        }
        let mut layout = [0; 20];
        layout.copy_from_slice(data.get(16..36).ok_or("too short")?);
        let skin = Some(byte(39)?).filter(|&s| s != NONE);
        let date = Some(u32_at(48)?).filter(|&d| d != 0);
        if byte(38)? > 2 || skin.is_some_and(|s| s > 15) {
            return Err("balloon or skin");
        }
        Ok(Self {
            about: About {
                track: TrackId {
                    layout,
                    name: text(track, is_track_name)?,
                },
                kind: *Kind::ALL.get(usize::from(byte(36)?)).ok_or("the kind")?,
                balloon: byte(38)?,
                skin,
                driver: text(driver, is_name)?,
                date,
            },
            sim_version: u16_at(10)?,
            car: *Environment::ALL
                .get(usize::from(byte(37)?))
                .ok_or("the car")?,
            start,
            buttons,
            respawns: u32_at(44)?,
            interval,
            checks: checks
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| u64::from_le_bytes(*c))
                .collect(),
        })
    }

    /// The drive that these buttons give in this world, not driven yet: call [`Drive::advance`]. The world has to be the block's:
    /// [`Block::belongs_to`].
    pub fn drive(&self, world: World) -> Result<Drive, DriveError> {
        let mut d = Drive::new(world, self.start);
        d.extend(&self.buttons)?;
        Ok(d)
    }

    /// Whether a drive in this world, on this track, can be the one in the block. The balloon variant is not in a world: load the track
    /// with the block's.
    pub fn belongs_to(&self, world: &World, track: &TrackId) -> bool {
        self.about.track.layout == track.layout
            && self.car == world.car.car
            && self.about.kind.rules() == world.rules
    }

    /// Compares a drive of [`Block::drive`], driven as far as it goes, with the file. `ghost` is the file, decoded.
    pub fn compare(&self, drive: &Drive, ghost: &Ghost, file: &[u8]) -> Verdict {
        let updates = self.buttons.len();
        let interval = usize::from(self.interval);
        let mut found: Vec<Difference> = Vec::new();
        let mut note = |from: usize, to: usize, what| found.push(Difference { from, to, what });
        if let Some(again) = drive.attempts().get(1) {
            note(again.first, again.first, What::BackToStart);
        }
        let p = drive.progress();
        if p.driven < updates {
            note(
                p.driven,
                p.driven,
                What::Stopped(p.stop.unwrap_or(Stop::RaceOver)),
            );
        }
        let checked = self.checks.iter().enumerate().find_map(|(i, &want)| {
            let to = ((i + 1) * interval).min(updates);
            let state = drive.state_at(to)?;
            (drive.world().check_v1(&state) != want).then_some((i * interval, to - 1))
        });
        if let Some((from, to)) = checked {
            note(from, to, What::State);
        }
        let first = drive.first_record_update().unwrap_or(updates);
        let stream = file
            .get(ghost.stream_offset()..ghost.stream_offset() + ghost.stream_len())
            .unwrap_or(&[]);
        if let Some(record) = first_different_record(stream, drive.records()) {
            // A record holds the car after the update before.
            let at = (first + record).saturating_sub(1).min(updates - 1);
            note(at, at, What::Record(record));
        }
        let header = drive.header();
        let h = ghost.header();
        if (header.finish_time, header.times()) != (h.finish_time, ghost.checkpoint_times()) {
            note(0, updates - 1, What::Times);
        }
        if drive.state().race.respawn_count != self.respawns {
            note(0, updates - 1, What::Respawns);
        }
        // The earliest proof; of two that end at the same update, the more exact one.
        match found.into_iter().min_by_key(|d| (d.to, updates - d.from)) {
            None => Verdict::Same,
            Some(d) => Verdict::Differs(d),
        }
    }
}

/// The number of the first record that is not the same in both, `None` when all are.
fn first_different_record(a: &[u8], b: &[u8]) -> Option<usize> {
    if a == b {
        return None;
    }
    let (mut a, mut b) = (a, b);
    let mut n = 0;
    loop {
        match (RawRecord::parse(a), RawRecord::parse(b)) {
            (Some(x), Some(y)) if x.len == y.len && a[..x.len] == b[..y.len] => {
                (a, b) = (&a[x.len..], &b[y.len..]);
                n += 1;
            }
            _ => return Some(n),
        }
    }
}

/// Whether a file's buttons still give the drive that was recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// To the last bit.
    Same,
    Differs(Difference),
}

/// The earliest proof of a difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Difference {
    /// It arose in one of these updates of the run, both included, or before in something the proof does not show.
    pub from: usize,
    pub to: usize,
    pub what: What,
}

/// What shows a difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// A check value of the whole state.
    State,
    /// This record of the ghost: the car is elsewhere, or turned, or steered in another way.
    Record(usize),
    /// Finish or checkpoint times.
    Times,
    /// How often X went back to a checkpoint.
    Respawns,
    /// The drive cannot go on here.
    Stopped(Stop),
    /// Y in the middle of a run, which the format does not allow.
    BackToStart,
}

// ---- reading ----

/// What is behind the records of a file. `ghost` is the same file, decoded.
pub fn read_extra(file: &[u8], ghost: &Ghost) -> Extra {
    let declared = usize::try_from(ghost.header().declared_size).unwrap_or(usize::MAX);
    let begin = ghost.stream_offset().saturating_add(declared);
    let Some(block) = file.get(begin..).filter(|b| b.starts_with(&MARK)) else {
        return Extra::None;
    };
    if ghost.end() != &StreamEnd::Declared {
        return Extra::Damaged("the recording in front of it is damaged");
    }
    let number = |at: usize, n: usize| -> Option<u32> {
        let mut v = 0;
        for (i, b) in block.get(at..at + n)?.iter().enumerate() {
            v |= u32::from(*b) << (8 * i);
        }
        Some(v)
    };
    let (Some(version), Some(length)) = (number(8, 2), number(12, 4)) else {
        return Extra::Damaged("it is cut off");
    };
    if usize::try_from(length) != Ok(block.len()) || block.len() < 16 + SHA1 {
        return Extra::Damaged("its length");
    }
    let (covered, sum) = file.split_at(file.len() - SHA1);
    if sha1(covered) != sum {
        return Extra::Damaged("its check value");
    }
    match version {
        0 => return Extra::Damaged("its version"),
        1 => {}
        v => return Extra::Newer(v as u16),
    }
    let inside = &block[..block.len() - SHA1];
    match Block::parse(inside) {
        Err(why) => Extra::Damaged(why),
        Ok(b) => {
            // There is one way to write a block.
            let mut again = file[..begin].to_vec();
            b.append_to(&mut again);
            if again == file {
                Extra::Good(Box::new(b))
            } else {
                Extra::Damaged("it is not written as it should be")
            }
        }
    }
}
