//! Ghost packs (`docs/formats/ghost-pack.md`): thousands of tries on one track in one file, each with its buttons only. [`Pack::read`] for
//! whoever shows them, [`Writer`] for whoever makes them.
//!
//! Nothing is driven here but in [`Pack::drive`], which gives a [`Drive`] to be driven in portions. What a list or colours need is in
//! [`Pack::rows`].

use std::collections::BTreeSet;

use tmds_core::pieces::Environment;
use tmds_core::rom::sha1;

use crate::ghost::{
    About, Kind, LAYOUT_PART, MadeIn, Misfit, NONE, OWN_PART, OwnGround, PART_HEAD, Part, SHA1,
    TEXT_TRANSFER, TrackRef, Unusable, WriteError, driver_part, is_by_program, is_name,
    is_track_name, read_parts, take_ground,
};
use crate::{
    Buttons, Drive, DriveError, MAX_UPDATES, RunStart, SIM_VERSION, State, TrackId, World,
};

/// The first bytes of a pack.
pub const MARK: [u8; 8] = *b"\xFFTMDSp\r\n";
pub const VERSION: u16 = 1;
/// The longest file.
pub const MAX_FILE: usize = 8 << 20;
pub const MAX_TRIES: usize = 20_000;
/// The most characters of a training's name.
pub const MAX_TRAINING_NAME: usize = 40;
/// Bytes before the names.
const FIXED: usize = 88;
/// Bytes of a try's numbers.
const ROW: usize = 44;
/// Of [`Row::end`]: it has finished.
pub const FINISHED: u8 = 1;
/// So long a car rolls on after the finish until the race is over.
const ROLL_OUT: usize = 100;

/// Which training a pack is from. Several packs can be of one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Training {
    /// Drawn at random when it began.
    pub number: u64,
    /// Only what the person has typed: see [`is_training_name`].
    pub name: Option<String>,
}

/// [`is_name`], at most [`MAX_TRAINING_NAME`] characters, and without the signs of a path.
pub fn is_training_name(s: &str) -> bool {
    is_name(s) && s.chars().count() <= MAX_TRAINING_NAME && !s.contains(['/', '\\'])
}

/// What all tries of a pack have in common.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Common {
    pub track: TrackRef,
    pub kind: Kind,
    pub balloon: u8,
    /// The blocks of one's own that it was driven on.
    pub own_ground: Option<OwnGround>,
    pub about: About,
    pub training: Training,
    /// [`SIM_VERSION`] of the program that wrote it.
    pub sim_version: u16,
    pub car: Environment,
    pub car_numbers: u64,
    pub meshes: u64,
    /// With these every try begins, from the defined start on: the countdown, or a drive up to where all of them go on.
    pub beginning: Vec<Buttons>,
    /// Those that this version cannot use, and the one that says who drove.
    pub other_parts: Vec<Part>,
}

/// The tries of a training on the solution of a puzzle as they can be given to somebody else: without the layout, as with a single drive
/// ([`super::ghost::to_give_away`]), since the blocks that a puzzle gives are the game's. They are still known by their track's fingerprint. `None`: the file is not
/// of that kind, or has no layout, and is as it can be given away.
pub fn to_give_away(file: &[u8]) -> Option<Vec<u8>> {
    if !is_pack(file) {
        return None;
    }
    let mut pack = Pack::read(file).ok()?;
    let c = &mut pack.common;
    let is_layout = |p: &Part| p.number == LAYOUT_PART;
    let has_layout = c.track.layout.is_some() || c.other_parts.iter().any(is_layout);
    if c.kind != Kind::Puzzle || !has_layout {
        return None;
    }
    (c.track.layout, c.about.with_track) = (None, false);
    c.other_parts.retain(|p| !is_layout(p));
    Writer::from_pack(&pack).to_file().ok()
}

impl Common {
    /// For the tries of a training in this world. It is said that a program drove them.
    ///
    /// # Errors
    /// The world cannot be named in a file, or its car is not the game's.
    pub fn of_training(
        world: &World,
        beginning: Vec<Buttons>,
        about: About,
        training: Training,
    ) -> Result<Self, WriteError> {
        if world.car.is_modified() {
            return Err(WriteError::ModifiedCar);
        }
        let TrackId {
            layout,
            name,
            is_platform,
            balloon,
        } = world.track.id.as_ref().ok_or(WriteError::NoTrack)?;
        Ok(Self {
            track: TrackRef {
                fingerprint: layout.fingerprint(),
                name: name.clone().filter(|n| is_track_name(n)),
                layout: about.with_track.then(|| layout.clone()),
            },
            kind: Kind::of(world.rules, *is_platform),
            balloon: *balloon,
            own_ground: OwnGround::of(layout),
            about,
            training,
            sim_version: SIM_VERSION,
            car: world.car.car,
            car_numbers: world.car.fingerprint(),
            meshes: world.track.meshes_fingerprint(),
            beginning,
            other_parts: vec![driver_part()],
        })
    }

    /// Whether whoever wrote the file says that a program held the buttons. Nobody can prove it.
    pub fn driven_by_program(&self) -> bool {
        is_by_program(&self.other_parts)
    }

    /// Whether the tries were driven in just this world, or what is not the same. Then ask [`Common::sim_version`] as well.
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

    fn check(&self) -> Result<(), PackError> {
        let bad = |what| Err(WriteError::About(what).into());
        let About {
            skin,
            driver,
            date_utc,
            with_track,
        } = &self.about;
        if skin.is_some_and(|s| s > 15) {
            return bad("skins are 0 to 15");
        }
        if driver.as_deref().is_some_and(|n| !is_name(n)) {
            return bad("the name is empty, too long, or has characters that are not allowed");
        }
        if self
            .training
            .name
            .as_deref()
            .is_some_and(|n| !is_training_name(n))
        {
            return bad("a training's name has 1 to 40 characters, and none that belong to a path");
        }
        if *date_utc == Some(0) {
            return bad("the date");
        }
        if *with_track && self.track.name.is_some() {
            return bad("the layout of one of the game's own tracks belongs to the game");
        }
        if self.beginning.len() >= MAX_UPDATES || self.beginning.iter().any(|b| !b.is_possible()) {
            return bad("the buttons that all tries begin with");
        }
        Ok(())
    }
}

/// The numbers of a try.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// Decisions that the whole training had made when the try ended.
    pub decisions: u64,
    /// Its number in the training, from 1. Not every try is kept, so some are missing.
    pub number: u32,
    /// Updates driven, without [`Common::beginning`].
    pub updates: u32,
    /// Seconds x 4096, if it has finished.
    pub finish_time: Option<i32>,
    /// Metres that were left, if that is known. 0 after a finish.
    pub to_finish_m: Option<f32>,
    /// What it has earned.
    pub points: f32,
    /// Why it ended: [`FINISHED`], 2 refused, 3 stuck, 4 out of time, 5 off the track, 6 on its roof, from 100 on a reason of one's own.
    pub end: u8,
    /// How often it was put back to a checkpoint, the result on a platform track: [`Row::respawns_of`].
    pub respawns: u16,
    /// [`World::check_v1`] of the state after the last update.
    pub check: u64,
}

impl Row {
    /// `u16::MAX` for that many or more.
    pub fn respawns_of(state: &State) -> u16 {
        u16::try_from(state.race.respawn_count).unwrap_or(u16::MAX)
    }

    fn check(&self) -> Result<(), &'static str> {
        if (self.end == FINISHED) != self.finish_time.is_some() {
            return Err("a try has a finish time if it has finished, and only then");
        }
        if self.finish_time.is_some_and(|t| t <= 0) {
            return Err("a finish time");
        }
        if !self.points.is_finite() || self.to_finish_m.is_some_and(|m| !m.is_finite()) {
            return Err("points or metres that are no number");
        }
        if self.end == FINISHED && self.to_finish_m != Some(0.0) {
            return Err("metres that are left after a finish");
        }
        Ok(())
    }

    fn to_bytes(self, length: u32) -> [u8; ROW] {
        let mut out = [0; ROW];
        let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &self.decisions.to_le_bytes());
        put(8, &self.number.to_le_bytes());
        put(12, &self.updates.to_le_bytes());
        put(16, &length.to_le_bytes());
        put(20, &self.finish_time.unwrap_or(0).to_le_bytes());
        put(24, &self.to_finish_m.unwrap_or(f32::NAN).to_le_bytes());
        put(28, &self.points.to_le_bytes());
        put(32, &[self.end]);
        put(34, &self.respawns.to_le_bytes());
        put(36, &self.check.to_le_bytes());
        out
    }

    /// And the length of its buttons in bytes.
    fn parse(b: &[u8; ROW]) -> Result<(Self, u32), &'static str> {
        let four = |at: usize| [b[at], b[at + 1], b[at + 2], b[at + 3]];
        let eight = |at: usize| {
            u64::from(u32::from_le_bytes(four(at)))
                | u64::from(u32::from_le_bytes(four(at + 4))) << 32
        };
        if b[33] != 0 {
            return Err("something where nothing should be");
        }
        let row = Self {
            decisions: eight(0),
            number: u32::from_le_bytes(four(8)),
            updates: u32::from_le_bytes(four(12)),
            finish_time: Some(i32::from_le_bytes(four(20))).filter(|t| *t != 0),
            to_finish_m: Some(f32::from_le_bytes(four(24))).filter(|m| !m.is_nan()),
            points: f32::from_le_bytes(four(28)),
            end: b[32],
            respawns: u16::from_le_bytes([b[34], b[35]]),
            check: eight(36),
        };
        row.check()?;
        Ok((row, u32::from_le_bytes(four(16))))
    }
}

/// Why a file cannot be used as a pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    NotAPack,
    /// It is not as it was written: the reason.
    Damaged(&'static str),
    /// Only a newer toolkit can use it.
    Newer {
        version: u16,
        part: Option<u16>,
    },
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAPack => f.write_str("this is no ghost pack"),
            Self::Damaged(why) => write!(f, "this ghost pack is damaged: {why}"),
            Self::Newer { .. } => {
                f.write_str("this ghost pack was made by a newer version of the toolkit")
            }
        }
    }
}

impl std::error::Error for ReadError {}

impl From<&'static str> for ReadError {
    fn from(why: &'static str) -> Self {
        Self::Damaged(why)
    }
}

impl From<Unusable> for ReadError {
    fn from(why: Unusable) -> Self {
        match why {
            Unusable::Damaged(why) => Self::Damaged(why),
            Unusable::Part(number) => Self::Newer {
                version: VERSION,
                part: Some(number),
            },
        }
    }
}

/// Whether a file says that it is a pack, whole or not.
pub fn is_pack(file: &[u8]) -> bool {
    file.starts_with(&MARK)
}

/// A pack that was read. It takes about as much memory as its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    common: Common,
    sets: Vec<Buttons>,
    rows: Vec<Row>,
    /// Where the buttons of each try end in `held`.
    ends: Vec<usize>,
    held: Vec<u8>,
}

impl Pack {
    /// Every count is compared with the file before memory is taken, and nothing is driven.
    ///
    /// # Errors
    /// [`ReadError`].
    pub fn read(file: &[u8]) -> Result<Self, ReadError> {
        if !is_pack(file) {
            // The mark after a text transfer: other line ends, or its first byte as something else.
            let head = &file[..file.len().min(MARK.len() + 2)];
            let has_letters = head.windows(5).any(|w| w == &MARK[1..6]);
            return Err(match has_letters {
                true => ReadError::Damaged(TEXT_TRANSFER),
                false => ReadError::NotAPack,
            });
        }
        if file.len() > MAX_FILE {
            return Err("it is longer than one can be".into());
        }
        if file.len() < FIXED + SHA1 {
            return Err("it is cut off".into());
        }
        let (data, sum) = file.split_at(file.len() - SHA1);
        // Everything up to FIXED is there.
        let u16_at = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
        let u32_at = |at: usize| u32::from(u16_at(at)) | u32::from(u16_at(at + 2)) << 16;
        let u64_at = |at: usize| u64::from(u32_at(at)) | u64::from(u32_at(at + 4)) << 32;
        let count = |at: usize| usize::try_from(u32_at(at)).unwrap_or(usize::MAX);
        if count(12) != file.len() {
            return Err("its length".into());
        }
        if sha1(data) != sum {
            return Err("its check value".into());
        }
        match u16_at(8) {
            0 => return Err("its version".into()),
            VERSION => {}
            version => {
                return Err(ReadError::Newer {
                    version,
                    part: None,
                });
            }
        }
        // The parts first: one that has to be understood may change what the rest means.
        let split = data.len().checked_sub(count(60)).filter(|at| *at >= FIXED);
        let (data, parts) = data.split_at(split.ok_or("the length of its parts")?);
        let mut other_parts = read_parts(parts)?;

        let mut rest = &data[FIXED..];
        let mut take = |n: usize| -> Result<&[u8], &'static str> {
            let (first, more) = rest.split_at_checked(n).ok_or("its lists do not fill it")?;
            rest = more;
            Ok(first)
        };
        let text = |b: &[u8], is_good: fn(&str) -> bool| {
            let text = std::str::from_utf8(b).ok().filter(|s| is_good(s));
            text.map(str::to_owned)
        };
        let track = text(take(usize::from(data[41]))?, is_track_name);
        let driver = text(take(usize::from(data[42]))?, is_name);
        let training = text(take(usize::from(data[43]))?, is_training_name);
        let sets = take(2 * usize::from(data[40]))?.as_chunks::<2>().0;
        let sets: Vec<Buttons> = sets
            .iter()
            .map(|b| Buttons(u16::from_le_bytes(*b)))
            .collect();
        if sets.is_empty()
            || !sets.iter().all(|s| s.is_possible())
            || !sets.is_sorted_by(|a, b| a.0 < b.0)
        {
            return Err("its sets of buttons".into());
        }
        let tries = count(44);
        if !(1..=MAX_TRIES).contains(&tries) {
            return Err("the number of tries".into());
        }
        let begins = take(count(52))?;
        let list = take(ROW * tries)?.as_chunks::<ROW>().0;
        let held = rest;

        let mut used = vec![false; sets.len()];
        let long = updates_of(begins, &mut used).ok_or("the buttons")?;
        if long != count(48) || long >= MAX_UPDATES {
            return Err("the beginning of its tries".into());
        }
        let (mut rows, mut ends): (Vec<Row>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut at = 0;
        for bytes in list {
            let (row, length) = Row::parse(bytes)?;
            if rows.last().map_or(0, |r| r.number) >= row.number {
                return Err("the order of its tries".into());
            }
            let length = usize::try_from(length).unwrap_or(usize::MAX);
            let of_it = held[at..].split_at_checked(length);
            let (of_it, _) = of_it.ok_or("its lists do not fill it")?;
            at += length;
            let updates = updates_of(of_it, &mut used).ok_or("the buttons")?;
            if updates == 0 || updates > MAX_UPDATES - long || Ok(updates) != row.updates.try_into()
            {
                return Err("the number of updates".into());
            }
            rows.push(row);
            ends.push(at);
        }
        if at != held.len() {
            return Err("its lists do not fill it".into());
        }
        if used.contains(&false) {
            return Err("its sets of buttons".into());
        }

        let mut fingerprint = [0; 20];
        fingerprint.copy_from_slice(&data[16..36]);
        let (layout, own_ground) = take_ground(&mut other_parts, fingerprint);
        let skin = Some(data[39]).filter(|s| *s != NONE);
        if data[38] > 2 || skin.is_some_and(|s| s > 15) {
            return Err("balloon or skin".into());
        }
        let beginning = Presses::new(begins, &sets).flat_map(spread).collect();
        let common = Common {
            about: About {
                skin,
                driver,
                date_utc: Some(u32_at(56)).filter(|d| *d != 0),
                with_track: layout.is_some(),
            },
            track: TrackRef {
                fingerprint,
                name: track,
                layout,
            },
            kind: *Kind::ALL.get(usize::from(data[36])).ok_or("the kind")?,
            car: *Environment::ALL
                .get(usize::from(data[37]))
                .ok_or("the car")?,
            balloon: data[38],
            own_ground,
            training: Training {
                number: u64_at(80),
                name: training,
            },
            sim_version: u16_at(10),
            car_numbers: u64_at(64),
            meshes: u64_at(72),
            beginning,
            other_parts,
        };
        Ok(Self {
            held: held.to_vec(),
            common,
            sets,
            rows,
            ends,
        })
    }

    pub fn common(&self) -> &Common {
        &self.common
    }

    /// The tries, by rising number. A try is named by its place in this list.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// What was held in a try after [`Common::beginning`], and for how many updates.
    ///
    /// # Panics
    /// If there is no such try.
    pub fn presses(&self, i: usize) -> Presses<'_> {
        let from = if i == 0 { 0 } else { self.ends[i - 1] };
        Presses::new(&self.held[from..self.ends[i]], &self.sets)
    }

    /// The buttons of a try, one for each update from the defined start on, [`Common::beginning`] included. A few bytes can be half an hour.
    ///
    /// # Panics
    /// If there is no such try.
    pub fn buttons(&self, i: usize) -> Vec<Buttons> {
        let mut all = self.common.beginning.clone();
        all.extend(self.presses(i).flat_map(spread));
        all
    }

    /// A try to be driven: call [`Drive::advance`], then [`Pack::is_same`]. After a finish the car rolls on until the race is over, as in the
    /// game. The world has to be the pack's ([`Common::fits`]); in another one it is only another drive.
    ///
    /// # Errors
    /// None for a pack that was read.
    ///
    /// # Panics
    /// If there is no such try.
    pub fn drive(&self, i: usize, world: World) -> Result<Drive, DriveError> {
        let mut buttons = self.buttons(i);
        if self.rows[i].finish_time.is_some() {
            let long = (buttons.len() + ROLL_OUT).min(MAX_UPDATES);
            buttons.resize(long, Buttons::NONE);
        }
        let mut drive = Drive::new(world, RunStart::default());
        drive.extend(&buttons)?;
        Ok(drive)
    }

    /// Whether a drive of [`Pack::drive`], driven as far as it goes, is the try as it was in the training, to the last bit. If not, do not show it.
    ///
    /// # Panics
    /// If there is no such try.
    pub fn is_same(&self, i: usize, drive: &Drive) -> bool {
        let row = &self.rows[i];
        let updates = self.common.beginning.len() + row.updates as usize;
        let state = drive.state_at(updates);
        let is_it = |s: State| {
            drive.world().check_v1(&s) == row.check && Row::respawns_of(&s) == row.respawns
        };
        state.is_some_and(is_it) && drive.finish_time() == row.finish_time
    }
}

// ---- buttons ----

fn spread((held, updates): (Buttons, u32)) -> impl Iterator<Item = Buttons> {
    std::iter::repeat_n(held, updates as usize)
}

/// Reads one number, 7 bits to a byte. `None`: there is no whole one, it is too large, or it could be shorter.
fn number(bytes: &mut &[u8]) -> Option<u32> {
    let mut v = 0;
    for i in 0..4 {
        let (b, rest) = bytes.split_first()?;
        *bytes = rest;
        v |= u32::from(b & 0x7F) << (7 * i);
        if b & 0x80 == 0 {
            return (i == 0 || *b != 0).then_some(v);
        }
    }
    None
}

fn put_number(mut v: u32, out: &mut Vec<u8>) {
    while v > 0x7F {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// How many updates a list of presses has, if it is written as it should be. Marks the sets that are in it.
fn updates_of(mut bytes: &[u8], used: &mut [bool]) -> Option<usize> {
    let (mut sum, mut last) = (0usize, None);
    while !bytes.is_empty() {
        let v = number(&mut bytes)? as usize;
        let (updates, set) = (v / used.len(), v % used.len());
        if updates == 0 || last == Some(set) {
            return None;
        }
        last = Some(set);
        used[set] = true;
        sum = sum.checked_add(updates).filter(|s| *s <= MAX_UPDATES)?;
    }
    Some(sum)
}

/// What was held, and for how many updates.
#[derive(Debug, Clone)]
pub struct Presses<'a> {
    bytes: &'a [u8],
    sets: &'a [Buttons],
}

impl<'a> Presses<'a> {
    /// For bytes that [`updates_of`] has looked at.
    fn new(bytes: &'a [u8], sets: &'a [Buttons]) -> Self {
        Self { bytes, sets }
    }
}

impl Iterator for Presses<'_> {
    type Item = (Buttons, u32);

    fn next(&mut self) -> Option<Self::Item> {
        let (v, sets) = (number(&mut self.bytes)?, self.sets.len() as u32);
        Some((self.sets[(v % sets) as usize], v / sets))
    }
}

// ---- writing ----

/// Why a pack, or a try for it, was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackError {
    /// No try is in it.
    Empty,
    /// More than [`MAX_TRIES`], or longer than [`MAX_FILE`].
    Full,
    Try(&'static str),
    Write(WriteError),
}

impl From<WriteError> for PackError {
    fn from(why: WriteError) -> Self {
        Self::Write(why)
    }
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("there is no try to write into a ghost pack"),
            Self::Full => write!(
                f,
                "a ghost pack holds at most {MAX_TRIES} tries and {} MiB",
                MAX_FILE >> 20
            ),
            Self::Try(what) => write!(f, "this try cannot be in a ghost pack: {what}"),
            Self::Write(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for PackError {}

/// A pack that is being made.
#[derive(Debug, Clone)]
pub struct Writer {
    common: Common,
    tries: Vec<(Row, Vec<(Buttons, u32)>)>,
}

impl Writer {
    /// # Errors
    /// Something of `common` is not what the format can hold.
    pub fn new(common: Common) -> Result<Self, PackError> {
        common.check()?;
        Ok(Self {
            common,
            tries: Vec::new(),
        })
    }

    /// To go on with a pack: for a training that was stopped.
    pub fn from_pack(pack: &Pack) -> Self {
        let one = |(i, row): (usize, &Row)| (*row, pack.presses(i).collect());
        Self {
            common: pack.common.clone(),
            tries: pack.rows.iter().enumerate().map(one).collect(),
        }
    }

    pub fn common(&self) -> &Common {
        &self.common
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Row> {
        self.tries.iter().map(|t| &t.0)
    }

    /// Adds a try behind the others: its number is higher than theirs. `presses`: what was held after [`Common::beginning`], and for how many
    /// updates; [`Row::updates`] is counted from them. An update that could not be driven does not belong to it, and [`check`](field@Row::check) is of the
    /// state before that one.
    ///
    /// # Errors
    /// The pack is as it was.
    pub fn push(
        &mut self,
        row: Row,
        presses: impl IntoIterator<Item = (Buttons, u32)>,
    ) -> Result<(), PackError> {
        if self.tries.len() >= MAX_TRIES {
            return Err(PackError::Full);
        }
        row.check().map_err(PackError::Try)?;
        if self.tries.last().map_or(0, |t| t.0.number) >= row.number {
            return Err(PackError::Try("its number is not higher than the last one"));
        }
        let most = MAX_UPDATES - self.common.beginning.len();
        let mut list: Vec<(Buttons, u32)> = Vec::new();
        let mut updates = 0usize;
        for (held, n) in presses.into_iter().filter(|p| p.1 > 0) {
            if !held.is_possible() {
                return Err(PackError::Try("buttons that cannot be held together"));
            }
            updates = updates.saturating_add(n as usize);
            if updates > most {
                return Err(PackError::Try("it is longer than a drive can be"));
            }
            match list.last_mut() {
                Some((last, sum)) if *last == held => *sum += n,
                _ => list.push((held, n)),
            }
        }
        if updates == 0 {
            return Err(PackError::Try("it has no buttons"));
        }
        let row = Row {
            updates: updates as u32,
            ..row
        };
        self.tries.push((row, list));
        Ok(())
    }

    /// Leaves out every try for which `keep` says no.
    pub fn retain(&mut self, mut keep: impl FnMut(&Row) -> bool) {
        self.tries.retain(|t| keep(&t.0));
    }

    /// The whole file. It was read back when this returns.
    ///
    /// # Errors
    /// [`PackError::Empty`], [`PackError::Full`] if it is too long, or a mistake in this program.
    pub fn to_file(&self) -> Result<Vec<u8>, PackError> {
        if self.tries.is_empty() {
            return Err(PackError::Empty);
        }
        let Common {
            track,
            kind,
            balloon,
            own_ground,
            about,
            training,
            sim_version,
            car,
            car_numbers,
            meshes,
            beginning,
            other_parts,
        } = &self.common;
        let held = self.tries.iter().flat_map(|t| &t.1).map(|p| p.0.0);
        let sets: BTreeSet<u16> = held.chain(beginning.iter().map(|b| b.0)).collect();
        let sets: Vec<u16> = sets.into_iter().collect();
        let p = u8::try_from(sets.len()).map_err(|_| {
            PackError::Try("the tries hold more than 255 different sets of buttons")
        })?;
        let put = |out: &mut Vec<u8>, (held, updates): (Buttons, u32)| {
            // It is in the list, which was made of them all.
            let set = sets.binary_search(&held.0).unwrap_or_default();
            put_number(updates * u32::from(p) + set as u32, out);
        };
        let mut begins = Vec::new();
        for same in beginning.chunk_by(|a, b| a == b) {
            put(&mut begins, (same[0], same.len() as u32));
        }
        let (mut rows, mut buttons) = (Vec::new(), Vec::new());
        for (row, presses) in &self.tries {
            let from = buttons.len();
            for press in presses {
                put(&mut buttons, *press);
            }
            rows.extend(row.to_bytes((buttons.len() - from) as u32));
        }

        let own_ground = own_ground.as_ref().map(OwnGround::to_bytes);
        let mut list: Vec<(u16, &[u8])> = Vec::new();
        list.extend(own_ground.as_ref().map(|b| (OWN_PART, &b[..])));
        list.extend(track.layout.as_ref().map(|l| (LAYOUT_PART, l.bytes())));
        list.extend(other_parts.iter().map(|p| (p.number, &p.data[..])));
        list.sort_by_key(|p| p.0);
        let mut parts = Vec::with_capacity(list.iter().map(|p| PART_HEAD + p.1.len()).sum());
        for (number, data) in list {
            parts.extend(number.to_le_bytes());
            parts.extend((data.len() as u32).to_le_bytes());
            parts.extend(data);
        }

        let name = |n: &Option<String>| n.clone().unwrap_or_default().into_bytes();
        let names = [name(&track.name), name(&about.driver), name(&training.name)];
        let sets: Vec<u8> = sets.iter().flat_map(|s| s.to_le_bytes()).collect();
        let lists = [&sets, &begins, &rows, &buttons, &parts];
        let length = FIXED
            + names.iter().map(Vec::len).sum::<usize>()
            + lists.iter().map(|l| l.len()).sum::<usize>()
            + SHA1;
        if length > MAX_FILE {
            return Err(PackError::Full);
        }
        let mut out = Vec::with_capacity(length);
        out.extend(MARK);
        out.extend(VERSION.to_le_bytes());
        out.extend(sim_version.to_le_bytes());
        out.extend((length as u32).to_le_bytes());
        out.extend(track.fingerprint);
        out.extend([
            *kind as u8,
            car.index() as u8,
            *balloon,
            about.skin.unwrap_or(NONE),
            p,
            names[0].len() as u8,
            names[1].len() as u8,
            names[2].len() as u8,
        ]);
        for v in [
            self.tries.len(),
            beginning.len(),
            begins.len(),
            about.date_utc.unwrap_or(0) as usize,
            parts.len(),
        ] {
            out.extend((v as u32).to_le_bytes());
        }
        for v in [*car_numbers, *meshes, training.number] {
            out.extend(v.to_le_bytes());
        }
        for part in names.iter().chain(lists) {
            out.extend(part);
        }
        let sum = sha1(&out);
        out.extend(sum);
        let is_it = |back: Pack| {
            back.common == self.common
                && back.rows.iter().eq(self.rows())
                && self
                    .tries
                    .iter()
                    .enumerate()
                    .all(|(i, t)| back.presses(i).eq(t.1.iter().copied()))
        };
        if out.len() == length && Pack::read(&out).is_ok_and(is_it) {
            Ok(out)
        } else {
            Err(WriteError::ReadBack.into())
        }
    }
}
