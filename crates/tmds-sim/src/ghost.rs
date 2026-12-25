//! Ghost files that hold the buttons (`docs/formats/studio-ghost.md`): a normal ghost of the game, and behind its records our block.
//! Writing one from a [`Drive`], reading it, driving it again and comparing.

use tmds_core::ghosts::{Ghost, RawRecord, StreamEnd, TrackLayout};
use tmds_core::pieces::Environment;
use tmds_core::rom::sha1;
use tmds_core::tracks::{KindSums, MAX_PIECES};

use crate::drive::{Drive, DriveError, MAX_UPDATES, SAVE_EVERY};
use crate::{Buttons, NO_PIECE, Rules, RunStart, SIM_VERSION, Stop, TrackId, World};
pub use tmds_core::names::{MAX_NAME, MAX_NAME_BYTES, is_name};

/// The block's first bytes. 0xFF is the first byte of no valid record.
pub const MARK: [u8; 8] = *b"\xFFTMDSg\r\n";
/// The block's version that is written here.
pub const VERSION: u16 = 1;
/// Updates between two check values.
const INTERVAL: usize = 4 * SAVE_EVERY;
/// Bytes before the names.
const FIXED: usize = 88;
pub(crate) const SHA1: usize = 20;
pub(crate) const NONE: u8 = 0xFF;
/// A part's tag and length.
pub(crate) const PART_HEAD: usize = 6;
/// In a part's tag: who does not know this part must not use the buttons.
const MUST_UNDERSTAND: u16 = 0x8000;
/// The part with the track's layout.
pub(crate) const LAYOUT_PART: u16 = 1;
/// The part that says who held the buttons, and what is in it for a program.
const DRIVER_PART: u16 = 2;
const PROGRAM: [u8; 1] = [1];

/// The part that says why a drive was not driven in one go: a u32 of these bits, 0 if it was. Whoever does not know a bit keeps it. Without the part nobody
/// knows ([`Block::not_in_one_go`]).
const GOING_PART: u16 = 3;
/// Somebody has gone back in time in it.
pub const WENT_BACK: u32 = 1;
/// It goes on from another drive.
pub const FROM_ANOTHER: u32 = 2;
/// Its buttons were changed by hand.
pub const BY_HAND: u32 = 4;
/// Somebody has paused in the middle of it and gone on. That can be done in the game, too, so it is still one go.
pub const WAS_PAUSED: u32 = 8;
/// It was driven step by step, or a part of it.
pub const STEPPED: u32 = 16;

/// Whether these bits say that it was driven in one go. A bit that nobody knows here says no.
pub fn is_one_go(bits: u32) -> bool {
    bits & !WAS_PAUSED == 0
}

/// The part that says on which blocks of one's own it was driven.
pub(crate) const OWN_PART: u16 = 4;
/// What [`Extra::Damaged`] says of a file that was sent or saved as text.
pub const TEXT_TRANSFER: &str = "a text transfer changed it; it has to be sent as a binary file";
const MAX_TRACK_NAME: usize = 32;

/// What kind of race a ghost was driven in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Race,
    Platform,
    Puzzle,
    /// A drive in the track editor. The game itself records nothing there; the file is what its recorder would have made.
    TestDrive,
}

impl Kind {
    pub(crate) const ALL: [Kind; 4] = [Kind::Race, Kind::Platform, Kind::Puzzle, Kind::TestDrive];

    /// The kind of a drive with these rules.
    pub fn of(rules: Rules, is_platform: bool) -> Self {
        match rules {
            Rules::Puzzle => Kind::Puzzle,
            Rules::TestDrive => Kind::TestDrive,
            Rules::Race if is_platform => Kind::Platform,
            Rules::Race => Kind::Race,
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
pub struct TrackRef {
    /// [`TrackLayout::fingerprint`], which decides.
    pub fingerprint: [u8; 20],
    /// The name of a built-in track, as a hint.
    pub name: Option<String>,
    /// The track itself, if whoever made the file put it in: [`TrackLayout::to_track`].
    pub layout: Option<TrackLayout>,
}

/// The blocks of one's own that a ghost was driven on. **It only helps to find them:** the fingerprint decides whether it is the right track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnGround {
    /// The fingerprint of the same track with the game's blocks ([`TrackLayout::plain`]).
    pub plain: [u8; 20],
    /// The checksums of the shapes. As long as a drive names one it is needed, whatever newer version there is.
    pub kinds: Vec<KindSums>,
}

impl OwnGround {
    /// `None` for a track of the game's blocks.
    pub(crate) fn of(layout: &TrackLayout) -> Option<Self> {
        let kinds = layout.own_kinds();
        (!kinds.is_empty()).then(|| Self {
            plain: layout.plain().fingerprint(),
            kinds,
        })
    }

    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.plain.to_vec();
        // At most one for each piece of a track.
        out.push(self.kinds.len() as u8);
        out.extend(self.kinds.iter().flat_map(|k| k.to_bytes()));
        out
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let (plain, rest) = bytes.split_first_chunk::<20>()?;
        let (count, kinds) = rest.split_first()?;
        let kinds = KindSums::read_all(kinds)?;
        let is_right =
            kinds.len() == usize::from(*count) && (1..=MAX_PIECES).contains(&kinds.len());
        is_right.then_some(Self {
            plain: *plain,
            kinds,
        })
    }
}

/// What whoever makes a file says about a drive. Track, car and kind are not among it: the world that was driven in knows them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    /// The skin's folder, 0 to 15.
    pub skin: Option<u8>,
    /// See [`is_name`].
    pub driver: Option<String>,
    /// The day of the drive **in UTC**, as days since 1970-01-01.
    pub date_utc: Option<u32>,
    /// Puts the layout of an own track into the file, so that the ghost can be watched and checked without it. Whoever gets the file gets the
    /// track: ask first, and say that whoever gets several such files sees which drives belong to one track. Not for the game's own tracks, **also with blocks of one's
    /// own on them:** ask [`TrackLayout::plain`] whether it is one.
    pub with_track: bool,
}

/// A to Z, a to z, 0 to 9 and `/`; at most 32.
pub(crate) fn is_track_name(s: &str) -> bool {
    (1..=MAX_TRACK_NAME).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/')
}

/// A part of the block that this version cannot use. It is kept as it is when the file is written again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub number: u16,
    pub data: Vec<u8>,
}

/// Our part of a ghost file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub track: TrackRef,
    pub kind: Kind,
    /// The balloons the track has to be placed with, 0 to 2. 0 where they have a shape of one's own.
    pub balloon: u8,
    /// The blocks of one's own that it was driven on.
    pub own_ground: Option<OwnGround>,
    pub about: About,
    /// The file has a driver's name that is none ([`is_name`]). It is left out, and nothing else.
    pub name_refused: bool,
    /// [`SIM_VERSION`] of the program that wrote it.
    pub sim_version: u16,
    pub car: Environment,
    /// [`crate::CarModel::fingerprint`] of the car that was driven.
    pub car_numbers: u64,
    /// [`crate::TrackMap::meshes_fingerprint`] of the track that was driven on.
    pub meshes: u64,
    pub start: RunStart,
    /// Of every update from the reset on.
    pub buttons: Vec<Buttons>,
    pub respawns: u32,
    /// Updates between two check values: a multiple of [`SAVE_EVERY`].
    pub interval: u16,
    pub checks: Vec<u64>,
    pub other_parts: Vec<Part>,
}

/// What is behind a ghost's records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Extra {
    /// Nothing of ours: a medal ghost or a plain one. The bytes there are leftovers.
    None,
    /// Our block, but it is not as it was written: the reason.
    Damaged(&'static str),
    /// Only a newer toolkit can use it: because of the block's version, or of a part that has to be understood.
    Newer {
        version: u16,
        part: Option<u16>,
    },
    Good(Box<Block>),
}

/// Why a drive cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// It ended before the "go": there is nothing to see. A test drive from the middle of a track never has one.
    NotStarted,
    /// The car has numbers that are not its own. A ghost with it would look like a real one.
    ModifiedCar,
    /// The track was made of parts and has no [`TrackId`].
    NoTrack,
    /// Blocks of one's own were driven on. The game's part alone cannot say that, and would look like a drive on the game's track.
    OwnGround,
    /// Name, skin, date or `with_track` are not what the format can hold.
    About(&'static str),
    /// What was written could not be read back: a mistake in this program.
    ReadBack,
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::NotStarted => {
                f.write_str("the drive ends before the start, so there is nothing to record")
            }
            WriteError::ModifiedCar => f.write_str(
                "the car's physics was changed, and a drive with it is never written as a ghost",
            ),
            WriteError::NoTrack => f.write_str("the track cannot be named in a file"),
            WriteError::OwnGround => f.write_str(
                "this was driven on blocks of your own. Without the toolkit's part of the file it would look like a drive on the game's track",
            ),
            WriteError::About(what) => write!(f, "this cannot be written into a ghost: {what}"),
            WriteError::ReadBack => f.write_str(
                "the ghost could not be read back, so it was not kept: a mistake in this program",
            ),
        }
    }
}

impl std::error::Error for WriteError {}

// ---- writing ----

/// The game's part alone: the file its own recorder would have made of the last attempt. For giving it away: not for a drive on blocks of one's own.
///
/// # Errors
/// [`WriteError`].
pub fn write_plain(drive: &Drive) -> Result<Vec<u8>, WriteError> {
    let id = drive.world().track.id.as_ref();
    if id.is_some_and(|id| !id.layout.own_kinds().is_empty()) {
        return Err(WriteError::OwnGround);
    }
    games_part(drive)
}

/// What the game's recorder would have made of the last attempt, wherever it was driven: to look at, and to put our block behind it.
///
/// # Errors
/// [`WriteError`].
pub fn games_part(drive: &Drive) -> Result<Vec<u8>, WriteError> {
    if drive.world().car.is_modified() {
        return Err(WriteError::ModifiedCar);
    }
    if drive.record_count() == 0 {
        return Err(WriteError::NotStarted);
    }
    Ok(drive.header().to_file(drive.records()))
}

/// The whole file: the game's part and our block, for the last attempt as far as it is driven. It was read back when this returns.
pub fn write_ghost(drive: &Drive, about: &About) -> Result<Vec<u8>, WriteError> {
    write_with(drive, about, Vec::new())
}

/// The same, and how it was driven: [`WENT_BACK`] and the like, 0 for in one go. `None`: nobody knows, and the file does not say.
pub fn write_ghost_driven(
    drive: &Drive,
    about: &About,
    not_in_one_go: Option<u32>,
) -> Result<Vec<u8>, WriteError> {
    write_with(
        drive,
        about,
        not_in_one_go.map(going_part).into_iter().collect(),
    )
}

/// [`write_ghost`] for a drive whose buttons a program has chosen, such as an agent that was trained: the file says so
/// ([`Block::driven_by_program`]), also when it is written again with another name.
pub fn write_ghost_of_program(drive: &Drive, about: &About) -> Result<Vec<u8>, WriteError> {
    write_with(drive, about, vec![driver_part()])
}

pub(crate) fn driver_part() -> Part {
    Part {
        number: DRIVER_PART,
        data: PROGRAM.to_vec(),
    }
}

/// Whether one of these parts says that a program held the buttons.
pub(crate) fn is_by_program(parts: &[Part]) -> bool {
    parts
        .iter()
        .any(|p| p.number == DRIVER_PART && p.data == PROGRAM)
}

fn write_with(drive: &Drive, about: &About, other_parts: Vec<Part>) -> Result<Vec<u8>, WriteError> {
    let plain = games_part(drive)?;
    let world = drive.world();
    let TrackId {
        layout,
        name,
        is_platform,
        balloon,
    } = world.track.id.as_ref().ok_or(WriteError::NoTrack)?;
    let block = Block {
        track: TrackRef {
            fingerprint: layout.fingerprint(),
            name: name.clone().filter(|n| is_track_name(n)),
            layout: about.with_track.then(|| layout.clone()),
        },
        kind: Kind::of(world.rules, *is_platform),
        balloon: *balloon,
        own_ground: OwnGround::of(layout),
        about: about.clone(),
        name_refused: false,
        sim_version: SIM_VERSION,
        car: world.car.car,
        car_numbers: world.car.fingerprint(),
        meshes: world.track.meshes_fingerprint(),
        start: drive.attempt().start,
        buttons: drive.run().to_vec(),
        respawns: drive.state().race.respawn_count,
        interval: INTERVAL as u16,
        checks: drive.checks(INTERVAL),
        other_parts,
    };
    block.behind(plain)
}

/// A ghost file with another skin, name or date, or without its track. The drive, and every part that this version does not know, stay as
/// they are. `None` when the file has no block that can be used.
pub fn write_again(file: &[u8], about: &About) -> Option<Result<Vec<u8>, WriteError>> {
    let ghost = Ghost::decode(file).ok()?;
    let Extra::Good(mut block) = read_extra(file, &ghost) else {
        return None;
    };
    if about.with_track && block.track.layout.is_none() {
        return Some(Err(WriteError::About("the file does not have its track")));
    }
    if !about.with_track {
        block.track.layout = None;
        block.other_parts.retain(|p| p.number != LAYOUT_PART);
    }
    block.about = about.clone();
    block.name_refused = false;
    let plain = file[..ghost.stream_offset() + ghost.stream_len()].to_vec();
    Some(block.behind(plain))
}

/// The same drive for giving away: without the driver's name, the day, the layout of the track and every part that this version does not know, since nobody could
/// say what is in it. The skin stays, how it was driven and whether by a program, and the checksums of the blocks of one's own that it was driven on. `None` when the file has no block that can
/// be used.
pub fn write_to_share(file: &[u8]) -> Option<Vec<u8>> {
    let ghost = Ghost::decode(file).ok()?;
    let Extra::Good(mut block) = read_extra(file, &ghost) else {
        return None;
    };
    block.about = About {
        skin: block.about.skin,
        ..About::default()
    };
    block.name_refused = false;
    block.track.layout = None;
    let is_known = |p: &Part| match p.number {
        GOING_PART => p.data.len() == 4,
        DRIVER_PART => p.data == PROGRAM,
        _ => false,
    };
    block.other_parts.retain(is_known);
    let plain = file[..ghost.stream_offset() + ghost.stream_len()].to_vec();
    block.behind(plain).ok()
}

/// A drive on the solution of a puzzle as it can be given to somebody else: without the layout, since the blocks that a puzzle gives are the game's. `None`: the
/// file is not of that kind, or has no layout, and is as it can be given away.
pub fn to_give_away(file: &[u8]) -> Option<Vec<u8>> {
    let ghost = Ghost::decode(file).ok()?;
    let Extra::Good(block) = read_extra(file, &ghost) else {
        return None;
    };
    let is_there = |p: &Part| p.number == LAYOUT_PART;
    let has_layout = block.track.layout.is_some() || block.other_parts.iter().any(is_there);
    if block.kind != Kind::Puzzle || !has_layout {
        return None;
    }
    let about = About {
        with_track: false,
        ..block.about
    };
    write_again(file, &about)?.ok()
}

fn going_part(bits: u32) -> Part {
    Part {
        number: GOING_PART,
        data: bits.to_le_bytes().to_vec(),
    }
}

impl Block {
    /// Whether whoever wrote the file says that a program held the buttons. `false` also for files that say nothing about it: a person's, and
    /// those of older programs. Nobody can prove it either way.
    pub fn driven_by_program(&self) -> bool {
        is_by_program(&self.other_parts)
    }

    /// Why it was not driven in one go, in bits such as [`WENT_BACK`]; 0 if it was. `None`: the file does not say, so nobody knows. It is only what the
    /// file says: anybody can write that.
    pub fn not_in_one_go(&self) -> Option<u32> {
        let part = self.other_parts.iter().find(|p| p.number == GOING_PART)?;
        Some(u32::from_le_bytes(part.data[..].try_into().ok()?))
    }

    /// The game's part with this block behind it, read back.
    fn behind(&self, mut out: Vec<u8>) -> Result<Vec<u8>, WriteError> {
        let bad = |what| Err(WriteError::About(what));
        let about = &self.about;
        if about.skin.is_some_and(|s| s > 15) {
            return bad("skins are 0 to 15");
        }
        if about.driver.as_deref().is_some_and(|n| !is_name(n)) {
            return bad("the name is empty, too long, or has characters that are not allowed");
        }
        if about.date_utc == Some(0) {
            return bad("the date");
        }
        if about.with_track && self.track.name.is_some() {
            return bad("the layout of one of the game's own tracks belongs to the game");
        }
        let track = self.track.name.as_deref().unwrap_or("");
        let driver = about.driver.as_deref().unwrap_or("");
        self.append_to(&mut out, track.as_bytes(), driver.as_bytes());
        let good = Ghost::decode(&out)
            .is_ok_and(|g| matches!(read_extra(&out, &g), Extra::Good(b) if *b == *self));
        if good {
            Ok(out)
        } else {
            Err(WriteError::ReadBack)
        }
    }

    /// Writes the block behind `out`, which holds the game's part. Everything in it fits its field.
    fn append_to(&self, out: &mut Vec<u8>, track: &[u8], driver: &[u8]) {
        let begin = out.len();
        let mut presses: Vec<(Buttons, u16)> = Vec::new();
        for &b in &self.buttons {
            match presses.last_mut() {
                Some((held, n)) if *held == b && *n < u16::MAX => *n += 1,
                _ => presses.push((b, 1)),
            }
        }
        let mut parts: Vec<(u16, &[u8])> = Vec::new();
        let own_ground = self.own_ground.as_ref().map(OwnGround::to_bytes);
        parts.extend(own_ground.as_ref().map(|b| (OWN_PART, &b[..])));
        parts.extend(self.track.layout.as_ref().map(|l| (LAYOUT_PART, l.bytes())));
        parts.extend(self.other_parts.iter().map(|p| (p.number, &p.data[..])));
        parts.sort_by_key(|p| p.0);
        let parts_length: usize = parts.iter().map(|p| PART_HEAD + p.1.len()).sum();
        let length = FIXED
            + track.len()
            + driver.len()
            + 4 * presses.len()
            + 8 * self.checks.len()
            + parts_length
            + SHA1;
        out.extend_from_slice(&MARK);
        for v in [VERSION, self.sim_version] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(length as u32).to_le_bytes());
        out.extend_from_slice(&self.track.fingerprint);
        out.extend_from_slice(&[
            self.kind as u8,
            self.car.index() as u8,
            self.balloon,
            self.about.skin.unwrap_or(NONE),
            self.start.piece_ahead,
            0,
        ]);
        out.extend_from_slice(&self.start.before.0.to_le_bytes());
        for v in [
            self.respawns,
            self.about.date_utc.unwrap_or(0),
            self.buttons.len() as u32,
            presses.len() as u32,
            self.checks.len() as u32,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.interval.to_le_bytes());
        out.extend_from_slice(&[track.len() as u8, driver.len() as u8]);
        for v in [self.car_numbers, self.meshes] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(parts_length as u32).to_le_bytes());
        out.extend_from_slice(track);
        out.extend_from_slice(driver);
        for (b, n) in presses {
            out.extend_from_slice(&b.0.to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
        }
        for c in &self.checks {
            out.extend_from_slice(&c.to_le_bytes());
        }
        for (number, data) in parts {
            out.extend_from_slice(&number.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
        }
        debug_assert_eq!(out.len() + SHA1, begin + length);
        let sum = sha1(out);
        out.extend_from_slice(&sum);
    }

    /// Reads a block whose length and SHA-1 are right. `data` ends before the SHA-1. With it, the bytes of the two names.
    fn parse(data: &[u8]) -> Result<(Self, &[u8], &[u8]), Unusable> {
        let byte = |at: usize| data.get(at).copied().ok_or("too short");
        let u16_at = |at: usize| -> Result<u16, &'static str> {
            Ok(u16::from_le_bytes([byte(at)?, byte(at + 1)?]))
        };
        let u32_at = |at: usize| -> Result<u32, &'static str> {
            Ok(u32::from(u16_at(at)?) | u32::from(u16_at(at + 2)?) << 16)
        };
        let count = |at: usize| usize::try_from(u32_at(at)?).map_err(|_| "a count");
        // The parts first: one that has to be understood may change what the rest means.
        let split = data
            .len()
            .checked_sub(count(84)?)
            .filter(|&at| at >= FIXED)
            .ok_or("the length of its parts")?;
        let (data, parts) = data.split_at(split);
        let mut other_parts = read_parts(parts)?;
        let (updates, presses, checks) = (count(52)?, count(56)?, count(60)?);
        let interval = u16_at(64)?;
        let (track_len, driver_len) = (usize::from(byte(66)?), usize::from(byte(67)?));
        // Before any memory is taken: the counts against each other, the limits and the length.
        if !(1..=MAX_UPDATES).contains(&updates) || presses > updates {
            return Err("the number of updates".into());
        }
        if interval == 0
            || !usize::from(interval).is_multiple_of(SAVE_EVERY)
            || checks != updates.div_ceil(interval.into())
        {
            return Err("the number of check values".into());
        }
        if FIXED + track_len + driver_len + 4 * presses + 8 * checks != data.len() {
            return Err("its lists do not fill it".into());
        }
        let (track, rest) = data[FIXED..].split_at(track_len);
        let (driver, rest) = rest.split_at(driver_len);
        let (presses, checks) = rest.split_at(4 * presses);
        let text = |b: &[u8], fits: fn(&str) -> bool| {
            std::str::from_utf8(b)
                .ok()
                .filter(|s| fits(s))
                .map(str::to_owned)
        };
        let mut buttons = Vec::with_capacity(updates);
        for p in presses.as_chunks::<4>().0 {
            let held = Buttons(u16::from_le_bytes([p[0], p[1]]));
            let n = usize::from(u16::from_le_bytes([p[2], p[3]]));
            if n == 0 || !held.is_possible() || n > updates - buttons.len() {
                return Err("the buttons".into());
            }
            buttons.resize(buttons.len() + n, held);
        }
        if buttons.len() != updates {
            return Err("the buttons do not add up".into());
        }
        let start = RunStart {
            before: Buttons(u16_at(42)?),
            piece_ahead: byte(40)?,
        };
        if !start.before.is_possible() {
            return Err("the buttons before the start".into());
        }
        let mut fingerprint = [0; 20];
        fingerprint.copy_from_slice(data.get(16..36).ok_or("too short")?);
        let (layout, own_ground) = take_ground(&mut other_parts, fingerprint);
        let pieces = layout.as_ref().map_or(MAX_PIECES, TrackLayout::piece_count);
        if start.piece_ahead != NO_PIECE && usize::from(start.piece_ahead) >= pieces {
            return Err("the piece ahead does not exist".into());
        }
        let skin = Some(byte(39)?).filter(|&s| s != NONE);
        let date = Some(u32_at(48)?).filter(|&d| d != 0);
        if byte(38)? > 2 || skin.is_some_and(|s| s > 15) {
            return Err("balloon or skin".into());
        }
        let name = text(driver, is_name);
        let hash_at = |at: usize| -> Result<u64, &'static str> {
            Ok(u64::from(u32_at(at)?) | u64::from(u32_at(at + 4)?) << 32)
        };
        let block = Self {
            kind: *Kind::ALL.get(usize::from(byte(36)?)).ok_or("the kind")?,
            balloon: byte(38)?,
            own_ground,
            name_refused: name.is_none() && !driver.is_empty(),
            about: About {
                skin,
                driver: name,
                date_utc: date,
                with_track: layout.is_some(),
            },
            track: TrackRef {
                fingerprint,
                name: text(track, is_track_name),
                layout,
            },
            sim_version: u16_at(10)?,
            car_numbers: hash_at(68)?,
            meshes: hash_at(76)?,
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
            other_parts,
        };
        Ok((block, track, driver))
    }

    /// The drive that these buttons give in this world, not driven yet: call [`Drive::advance`]. The world has to be the block's:
    /// [`Block::fits`]. In another one it is only another drive.
    pub fn drive(&self, world: World) -> Result<Drive, DriveError> {
        if self.start.piece_ahead != NO_PIECE
            && usize::from(self.start.piece_ahead) >= world.track.pieces.len()
        {
            return Err(DriveError::NoSuchPiece);
        }
        let mut d = Drive::new(world, self.start);
        d.extend(&self.buttons)?;
        Ok(d)
    }

    /// Whether the drive in the block was made in just this world, or what is not the same.
    pub fn fits(&self, world: &World) -> Result<(), Misfit> {
        MadeIn {
            fingerprint: self.track.fingerprint,
            kind: self.kind,
            balloon: self.balloon,
            car: self.car,
            car_numbers: self.car_numbers,
            meshes: self.meshes,
        }
        .fits(world)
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
        // All of the game's part, not only what was looked at one by one.
        let game_part = file.get(..ghost.stream_offset() + ghost.stream_len());
        if Some(&header.to_file(drive.records())[..]) != game_part {
            note(0, updates - 1, What::Header);
        }
        if drive.state().race.respawn_count != self.respawns {
            note(0, updates - 1, What::Respawns);
        }
        // The earliest proof; of two that end at the same update, the more exact one.
        let vague = |w: What| u8::from(w == What::Header);
        match found
            .into_iter()
            .min_by_key(|d| (d.to, updates - d.from, vague(d.what)))
        {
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
    /// Something else in front of the records, such as the numbers of laps and checkpoints.
    Header,
    /// How often X went back to a checkpoint.
    Respawns,
    /// The drive cannot go on here.
    Stopped(Stop),
    /// Y in the middle of a run, which the format does not allow.
    BackToStart,
}

/// What of a world is not that of the drive in a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Misfit {
    Track,
    /// The rules, or a platform track instead of a race.
    Kind,
    /// Placed with other balloons.
    Balloon,
    Car,
    /// The right kind of car with other numbers: changed, or of another version of the game.
    CarNumbers,
    /// Other collision meshes: of another version of the game.
    Meshes,
}

/// What a file says of the world it was made in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MadeIn {
    pub fingerprint: [u8; 20],
    pub kind: Kind,
    pub balloon: u8,
    pub car: Environment,
    pub car_numbers: u64,
    pub meshes: u64,
}

impl MadeIn {
    pub fn fits(&self, world: &World) -> Result<(), Misfit> {
        let Some(id) = &world.track.id else {
            return Err(Misfit::Track);
        };
        // The cheap ones first, and the track before all others: it is what one can do something about.
        if id.layout.fingerprint() != self.fingerprint {
            return Err(Misfit::Track);
        }
        if self.kind != Kind::of(world.rules, id.is_platform) {
            return Err(Misfit::Kind);
        }
        if self.balloon != id.balloon {
            return Err(Misfit::Balloon);
        }
        if self.car != world.car.car {
            return Err(Misfit::Car);
        }
        if self.car_numbers != world.car.fingerprint() {
            return Err(Misfit::CarNumbers);
        }
        if self.meshes != world.track.meshes_fingerprint() {
            return Err(Misfit::Meshes);
        }
        Ok(())
    }
}

// ---- reading ----

/// Why a block cannot be used.
pub(crate) enum Unusable {
    Damaged(&'static str),
    /// A part with this number has to be understood, and is not known here.
    Part(u16),
}

impl From<&'static str> for Unusable {
    fn from(why: &'static str) -> Self {
        Unusable::Damaged(why)
    }
}

/// The track's layout and the blocks of one's own, out of the parts. What does not fit is of no use, costs nothing else, and stays a part.
pub(crate) fn take_ground(
    parts: &mut Vec<Part>,
    fingerprint: [u8; 20],
) -> (Option<TrackLayout>, Option<OwnGround>) {
    let at = |parts: &[Part], number| parts.iter().position(|p| p.number == number);
    let layout = at(parts, LAYOUT_PART).and_then(|i| {
        let layout = TrackLayout::parse(&parts[i].data)?;
        (layout.fingerprint() == fingerprint).then(|| {
            parts.remove(i);
            layout
        })
    });
    // If the layout is there the two have to say the same.
    let own_ground = at(parts, OWN_PART).and_then(|i| {
        let own = OwnGround::read(&parts[i].data)?;
        let is_it = |l: &TrackLayout| OwnGround::of(l).as_ref() == Some(&own);
        layout.as_ref().is_none_or(is_it).then(|| {
            parts.remove(i);
            own
        })
    });
    (layout, own_ground)
}

/// The parts, each at most once, by rising number.
pub(crate) fn read_parts(mut rest: &[u8]) -> Result<Vec<Part>, Unusable> {
    let mut out: Vec<Part> = Vec::new();
    let mut unknown = None;
    while !rest.is_empty() {
        let (&[a, b, length @ ..], more) = rest
            .split_first_chunk::<PART_HEAD>()
            .ok_or("a part is cut off")?;
        let tag = u16::from_le_bytes([a, b]);
        let number = tag & !MUST_UNDERSTAND;
        let length = usize::try_from(u32::from_le_bytes(length)).unwrap_or(usize::MAX);
        let (data, more) = more
            .split_at_checked(length)
            .ok_or("the length of a part")?;
        if out.last().is_some_and(|p| p.number >= number) || number == 0 {
            return Err("the order of its parts".into());
        }
        if tag != number {
            unknown = unknown.or(Some(number));
        }
        out.push(Part {
            number,
            data: data.to_vec(),
        });
        rest = more;
    }
    match unknown {
        // Version 1 has no part that must be understood.
        Some(number) => Err(Unusable::Part(number)),
        None => Ok(out),
    }
}

/// Whether a file, also one that cannot be read at all, was one of ours before something changed its line ends or took it for text.
pub fn is_text_transfer(file: &[u8]) -> bool {
    changed_mark(file) == Some(TEXT_TRANSFER)
}

/// What happened to a file that has no mark where it should be.
fn changed_mark(file: &[u8]) -> Option<&'static str> {
    let letters = &MARK[1..6];
    let at = file.windows(letters.len()).position(|w| w == letters)?;
    let (before, after) = (&file[..at], &file[at + letters.len()..]);
    if before.ends_with(&MARK[..1]) && after.starts_with(b"\r\n") {
        return Some("bytes are missing or too many in front of it");
    }
    // 0xFF as UTF-8, as "cannot be read", or without its highest bit.
    let first = [&b"\xFF"[..], b"\xC3\xBF", b"\xEF\xBF\xBD", b"\x7F", b"?"];
    let ends = [&b"\n"[..], b"\r"];
    (first.iter().any(|f| before.ends_with(f)) && ends.iter().any(|e| after.starts_with(e)))
        .then_some(TEXT_TRANSFER)
}

/// What is behind the records of a file. `ghost` is the same file, decoded.
pub fn read_extra(file: &[u8], ghost: &Ghost) -> Extra {
    let declared = usize::try_from(ghost.header().declared_size).unwrap_or(usize::MAX);
    let begin = ghost.stream_offset().saturating_add(declared);
    let block = file.get(begin..).unwrap_or(&[]);
    if !block.starts_with(&MARK) {
        if let Some(why) = changed_mark(file) {
            return Extra::Damaged(why);
        }
        // One or two bytes of it are wrong.
        let right = block.iter().zip(&MARK).filter(|(a, b)| a == b).count();
        return if right >= MARK.len() - 2 {
            Extra::Damaged("its mark")
        } else {
            Extra::None
        };
    }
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
        v => {
            return Extra::Newer {
                version: v as u16,
                part: None,
            };
        }
    }
    let inside = &block[..block.len() - SHA1];
    match Block::parse(inside) {
        Err(Unusable::Damaged(why)) => Extra::Damaged(why),
        Err(Unusable::Part(number)) => Extra::Newer {
            version: VERSION,
            part: Some(number),
        },
        Ok((b, track, driver)) => {
            // There is one way to write a block.
            let mut again = file[..begin].to_vec();
            b.append_to(&mut again, track, driver);
            if again == file {
                Extra::Good(Box::new(b))
            } else {
                Extra::Damaged("it is not written as it should be")
            }
        }
    }
}
