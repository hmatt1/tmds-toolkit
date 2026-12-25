//! A copy of the person's own game with some of its files replaced (`docs/studio/own-blocks.md` 7).
//!
//! **Nothing outside of `vfs.zip` changes, and that keeps its place and its size.** So the header, both programs, the overlays and the table of files are the original's to the
//! last bit, and with them everything that the signature behind the header covers. Within the archive a file that needs more room pushes the next ones on, and these give up the
//! second copy of their name, which stands in front of each file and which the game skips (`docs/formats/vfs.md` 5.4). Their contents are never packed anew: a patch can say
//! *copy from there*, and has nothing of the game in it.

mod beside;
mod blocks;
pub mod bps;
pub mod numbers;

pub use beside::{Beside, beside};
pub use blocks::{DsLooks, ForTheGame, SAVE, TRIED, changes, size_with};

use std::collections::BTreeMap;

use crate::blocks::{BlockFile, BlockName, FromTheGame, GamesShapes};
use crate::pieces::Catalog;
use crate::rom::{Rom, RomError};
use crate::vfs::{GrowError, VFS_BIN, VFS_DAT, VFS_ZIP, Vfs, VfsError};

/// A file of the game with other contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// As in [`Vfs::find`].
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Why there is no copy.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    #[error(transparent)]
    Rom(#[from] RomError),
    #[error(transparent)]
    Vfs(#[from] VfsError),
    #[error(transparent)]
    Grow(#[from] GrowError),
    #[error("{0} cannot be added: {1}")]
    CannotAdd(BlockName, &'static str),
    #[error("the game has no file {0}")]
    NoSuchFile(String),
    #[error("the game has no block {0}")]
    NoSuchBlock(BlockName),
    #[error("two of these blocks stand for {0}: a copy of the game can have only one of them")]
    SameBlock(BlockName),
    #[error("the file {0} is there twice among the new ones")]
    Twice(String),
    #[error("a new file is larger than the game could load")]
    TooLarge,
    #[error(
        "there is no room in the game for this: {missing} bytes are missing. Use fewer blocks, or simpler ones"
    )]
    NoRoom { missing: usize },
    /// A patch is for giving away. It never has anything in it that could be the game's.
    #[error("no patch with {block}: {}", if *.is_the_games { "something of the game is in it, and a patch is for giving away" } else { "nobody can say whether something of the game is in it, and a patch is for giving away" })]
    NotForAPatch {
        /// The block's own name.
        block: String,
        is_the_games: bool,
    },
    /// A mistake in this program, or an archive that is not laid out as the supported game's.
    #[error("the copy is not what it should be, so it was not kept: {0}")]
    Wrong(&'static str),
}

/// A stretch of the copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stretch {
    /// From this place of the original.
    Same {
        from: usize,
        len: usize,
    },
    New(Vec<u8>),
    /// Room that nobody uses.
    Empty(usize),
}

impl Stretch {
    fn len(&self) -> usize {
        match self {
            Self::Same { len, .. } | Self::Empty(len) => *len,
            Self::New(b) => b.len(),
        }
    }
}

const LOCAL_LEN: usize = 30;
const CENTRAL_LEN: usize = 46;
/// Where a local header has the length of the name.
const NAME_LEN: usize = 26;

/// A file in the archive. All places are relative to its beginning.
struct Record {
    /// Of its entry in the list at the end.
    entry: usize,
    at: usize,
    name: usize,
    data: usize,
}

impl Record {
    fn len(&self) -> usize {
        LOCAL_LEN + self.name + self.data
    }
}

/// What a new file is packed to.
struct Packed {
    method: u16,
    crc: u32,
    unpacked: u32,
    data: Vec<u8>,
}

fn pack(bytes: &[u8]) -> Result<Packed, CopyError> {
    let unpacked = u32::try_from(bytes.len()).ok();
    let unpacked = unpacked.filter(|n| *n <= crate::vfs::MAX_UNCOMPRESSED);
    let deflated = miniz_oxide::deflate::compress_to_vec(bytes, 10);
    let (method, data) = if deflated.len() < bytes.len() {
        (8, deflated)
    } else {
        (0, bytes.to_vec())
    };
    Ok(Packed {
        method,
        crc: crc32fast::hash(bytes),
        unpacked: unpacked.ok_or(CopyError::TooLarge)?,
        data,
    })
}

/// A copy that was compared with its original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameCopy {
    bytes: Vec<u8>,
    stretches: Vec<Stretch>,
    changes: Vec<Change>,
    /// How many files the game does not have.
    added: usize,
    /// How many bytes of new files would still fit.
    pub room_left: usize,
    /// How many files of the game are in another place.
    pub moved: usize,
}

impl GameCopy {
    /// The copy of the supported game with these files changed.
    ///
    /// # Errors
    /// [`CopyError`]. Nothing is given out that was not read again and compared with the original.
    pub fn make(original: &[u8], changes: &[Change]) -> Result<Self, CopyError> {
        Self::of(&Rom::open(original)?, changes)
    }

    /// The same of a game that somebody has identified already.
    pub fn of(rom: &Rom<'_>, changes: &[Change]) -> Result<Self, CopyError> {
        Self::with_new(rom, changes, &[])
    }

    /// The same with files that the game does not have, in folders that it has. The archive keeps its place and its size, and so does its index beside it: of all that lies outside of
    /// the archive only the contents of `vfs.bin` and `vfs.dat` change.
    pub fn with_new(
        rom: &Rom<'_>,
        changes: &[Change],
        added: &[Change],
    ) -> Result<Self, CopyError> {
        let vfs = Vfs::from_rom(rom)?;
        let wrong = CopyError::Wrong;
        let id = rom.fs().find(VFS_ZIP).ok_or(wrong("no archive"))?;
        let place = rom.fs().fat.get(usize::from(id));
        let begin = place.ok_or(wrong("no archive"))?.start as usize;
        let eocd = *vfs.zip().eocd();
        let list = eocd.cd_offset as usize;
        if eocd.byte_before != 0 {
            return Err(wrong("something is in front of the archive"));
        }

        // Files in their order. In the game each begins where the last one ends, in the order of the list.
        let mut records = Vec::new();
        let mut at = 0;
        for r in vfs.zip().central_records().map_err(VfsError::from)? {
            let local = vfs.zip().local_entry(&r).map_err(VfsError::from)?;
            let name = local.header_len - LOCAL_LEN;
            if local.header_offset != at || name != r.name.len() {
                return Err(wrong("the game's archive is not laid out as it was"));
            }
            records.push(Record {
                entry: r.offset,
                at,
                name,
                data: local.data_len,
            });
            at = local.data_offset + local.data_len;
        }
        if at != list {
            return Err(wrong("the game's archive is not laid out as it was"));
        }

        let mut new: BTreeMap<usize, Packed> = BTreeMap::new();
        for c in changes {
            let node = vfs.find(&c.path);
            let node = node.ok_or_else(|| CopyError::NoSuchFile(c.path.clone()))?;
            let entry = vfs.file_info(node)?.record.offset;
            let i = records.iter().position(|r| r.entry == entry);
            let i = i.ok_or_else(|| CopyError::NoSuchFile(c.path.clone()))?;
            if new.insert(i, pack(&c.bytes)?).is_some() {
                return Err(CopyError::Twice(c.path.clone()));
            }
        }

        // Files that are new stand behind the others, without a name, and their entries behind those of the others. The list begins earlier for that.
        let mut later = Vec::new();
        let (mut words, mut entries) = (Vec::new(), eocd.cd_size as usize);
        for c in added {
            words.push((&c.path[..], entries as u32));
            entries += CENTRAL_LEN + c.path.len();
            later.push((c, pack(&c.bytes)?));
        }
        let room_for_new: usize = later.iter().map(|l| LOCAL_LEN + l.1.data.len()).sum();
        let is_full = |missing| CopyError::NoRoom { missing };
        let list_is = eocd
            .offset
            .checked_sub(entries)
            .ok_or(is_full(entries - eocd.offset.min(entries)))?;
        let end = list_is.checked_sub(room_for_new);
        let end = end.ok_or(is_full(room_for_new.saturating_sub(list_is)))?;

        let plan = plan(&records, &new, end)?;
        let mut out = Writer::default();
        if added.is_empty() {
            out.same(0, begin);
        } else {
            let (bin, dat) = vfs.index().with_files(&words)?;
            let mut both = [
                (place_of(rom, VFS_BIN)?, bin),
                (place_of(rom, VFS_DAT)?, dat),
            ];
            both.sort_by_key(|b| b.0.0);
            let mut at = 0;
            for ((from, to), bytes) in &both {
                if *from < at || *to > begin || bytes.len() != to - from {
                    return Err(wrong("the index is not where it was"));
                }
                out.same(at, from - at);
                out.add(bytes);
                at = *to;
            }
            out.same(at, begin - at);
        }
        let mut moved = 0;
        for (i, (r, to)) in records.iter().zip(&plan).enumerate() {
            out.empty_up_to(begin + to.at);
            let from = begin + r.at;
            let name = if to.named { r.name } else { 0 };
            let len = u16::try_from(name).unwrap_or(u16::MAX).to_le_bytes();
            if let Some(p) = new.get(&i) {
                // Signature, version and flags; the method; time and date; then what is new.
                out.same(from, 8);
                out.add(&p.method.to_le_bytes());
                out.same(from + 10, 4);
                out.add(&p.sums());
                out.add(&len);
                out.same(from + 28, 2 + name);
                out.add(&p.data);
            } else if to.named {
                out.same(from, r.len());
            } else {
                out.same(from, NAME_LEN);
                out.add(&len);
                out.same(from + 28, 2);
                out.same(from + LOCAL_LEN + r.name, r.data);
            }
            moved += usize::from(to.at != r.at);
        }
        out.empty_up_to(begin + end);
        for (_, p) in &later {
            out.add(&p.header());
            out.add(&p.data);
        }
        for (i, (r, to)) in records.iter().zip(&plan).enumerate() {
            let from = begin + r.entry;
            if let Some(p) = new.get(&i) {
                out.same(from, 10);
                out.add(&p.method.to_le_bytes());
                out.same(from + 12, 4);
                out.add(&p.sums());
                out.same(from + 28, 14);
            } else {
                out.same(from, 42);
            }
            let at = u32::try_from(to.at).map_err(|_| wrong("a place"))?;
            if to.at == r.at {
                out.same(from + 42, 4);
            } else {
                out.add(&at.to_le_bytes());
            }
            out.same(from + CENTRAL_LEN, r.name);
        }
        let mut at = end;
        for (c, p) in &later {
            out.add(&p.entry(&c.path, at));
            at += LOCAL_LEN + p.data.len();
        }
        let behind = begin + eocd.offset;
        if added.is_empty() {
            out.same(behind, rom.data().len() - behind);
        } else {
            out.same(behind, 8);
            out.add(&end_of_list(records.len() + later.len(), entries, list_is));
            out.same(behind + 20, rom.data().len() - behind - 20);
        }

        let made = Self {
            bytes: out.bytes(rom.data()),
            stretches: out.0,
            changes: changes.to_vec(),
            added: added.len(),
            room_left: room_left(&records, &new, end),
            moved,
        };
        compare(rom, &made.bytes, changes, added)?;
        Ok(made)
    }

    /// The whole copy, to be written into a file.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The difference to the original as a BPS file, for giving away. **All it has of its own are the blocks, numbers** (lengths, places and check values) **and a remark**
    /// with what the blocks' files say of themselves. `blocks`: the files that this copy was made of, each with its looks as they were put in.
    ///
    /// **This is the only way to a patch, so nobody has to think of asking:** each block has to be one of which [`BlockFile::origin`] says that nothing of the game was found in it.
    ///
    /// # Errors
    /// [`CopyError::NotForAPatch`]; [`CopyError::Wrong`]: the copy was made of something else, or the patch does not give this copy.
    pub fn patch(
        &self,
        original: &[u8],
        blocks: &[(BlockFile, DsLooks)],
        catalog: &Catalog,
        games: &GamesShapes,
    ) -> Result<Vec<u8>, CopyError> {
        for (file, _) in blocks {
            let answer = file.origin(Some(games)).answer();
            if answer != FromTheGame::NothingFound {
                return Err(CopyError::NotForAPatch {
                    block: file.name.clone(),
                    is_the_games: answer == FromTheGame::Yes,
                });
            }
        }
        let own = blocks.iter().map(|(file, looks)| ForTheGame {
            block: file.block.clone(),
            looks: looks.clone(),
        });
        let own: Vec<_> = own.collect();
        let rom = Rom::parse_unverified(original)?;
        let vfs = Vfs::from_rom(&rom)?;
        // Whoever adds a block changes the game's own catalogue, and that would be in the patch.
        if self.added > 0 || changes(&own, &vfs, catalog)? != self.changes {
            return Err(CopyError::Wrong("it was made of other blocks"));
        }
        let files = blocks.iter().map(|b| &b.0);
        self.patch_without_asking(original, &blocks::remark(files))
    }

    /// The same of any files, for tests. **Nobody looks at what is in it.**
    #[doc(hidden)]
    pub fn patch_without_asking(
        &self,
        original: &[u8],
        remark: &str,
    ) -> Result<Vec<u8>, CopyError> {
        let patch = bps::write(original, &self.bytes, &self.stretches, remark);
        match bps::apply(original, &patch) {
            Ok(b) if b == self.bytes => Ok(patch),
            _ => Err(CopyError::Wrong("the patch")),
        }
    }
}

/// Whether this is the game with these files changed and nothing else: **every byte is looked at.** Written without a look at how a copy is made.
///
/// # Errors
/// What is wrong with it.
pub fn compare(
    rom: &Rom<'_>,
    copy: &[u8],
    changes: &[Change],
    added: &[Change],
) -> Result<(), CopyError> {
    let wrong = |what| Err(CopyError::Wrong(what));
    let vfs = Vfs::from_rom(rom)?;
    let (old, new) = (rom.data(), copy);
    let (begin, end) = place_of(rom, VFS_ZIP)?;
    let (bin, dat) = (place_of(rom, VFS_BIN)?, place_of(rom, VFS_DAT)?);
    let is_index =
        |at: usize| !added.is_empty() && [bin, dat].iter().any(|p| (p.0..p.1).contains(&at));
    let outside = (0..begin).chain(end..old.len());
    if new.len() != old.len()
        || outside
            .into_iter()
            .any(|at| new[at] != old[at] && !is_index(at))
    {
        return wrong("something outside of the archive changed");
    }
    let copy = Rom::parse_unverified(new)?;
    let there = Vfs::from_rom(&copy)?;
    let (zip, copied) = (vfs.zip().data(), there.zip().data());
    let (eocd, is) = (vfs.zip().eocd(), there.zip().eocd());
    let grown: usize = added.iter().map(|c| CENTRAL_LEN + c.path.len()).sum();
    let mut tail = zip[eocd.offset..].to_vec();
    if !added.is_empty() {
        let entries = eocd.cd_size as usize + grown;
        let count = usize::from(eocd.entry_count) + added.len();
        let list = eocd.offset.saturating_sub(entries);
        tail[8..20].copy_from_slice(&end_of_list(count, entries, list));
    }
    if is.offset != eocd.offset || copied[is.offset..] != tail {
        return wrong("the end of the archive");
    }
    // The index: what was there is the same as before, down to the last byte of the names and of the room behind them.
    let words: Vec<(&str, u32)> = added
        .iter()
        .scan(eocd.cd_size, |at, c| {
            let word = *at;
            *at += (CENTRAL_LEN + c.path.len()) as u32;
            Some((&c.path[..], word))
        })
        .collect();
    let good = vfs.index().with_files(&words)?;
    if !added.is_empty() && (new[bin.0..bin.1] != good.0 || new[dat.0..dat.1] != good.1) {
        return wrong("the index");
    }
    if there.files().count() != vfs.files().count() + added.len() {
        return wrong("the number of files");
    }
    let mut met = 0;
    let mut places = Vec::new();
    for node in vfs.files() {
        let (a, b) = (vfs.file_info(node)?, there.file_info(node)?);
        if a.path != b.path {
            return wrong("a file's name");
        }
        let (r, s) = (&a.record, &b.record);
        let rest = |r: &crate::vfs::CentralRecord<'_>| {
            let versions = (r.version_made_by, r.version_needed, r.flags);
            let dates = (r.dos_time, r.dos_date, r.disk_start);
            (
                versions,
                dates,
                r.internal_attributes,
                r.external_attributes,
            )
        };
        let same_entry = r.cd_relative_offset == s.cd_relative_offset
            && (r.name, r.extra, r.comment) == (s.name, s.extra, s.comment)
            && rest(r) == rest(s);
        if !same_entry {
            return wrong("the list of files");
        }
        let was = zip[a.local.header_offset..a.local.data_offset].to_vec();
        places.push((b.local.header_offset, was, b.local, b.record));
        if let Some(c) = changes.iter().find(|c| vfs.find(&c.path) == Some(node)) {
            if there.read(node)?[..] != c.bytes[..] {
                return wrong("a new file");
            }
            met += 1;
            continue;
        }
        let sums = |r: &crate::vfs::CentralRecord<'_>| {
            (r.method, r.crc32, r.compressed_size, r.uncompressed_size)
        };
        let data = |zip: &[u8], l: &crate::vfs::LocalEntry| {
            zip[l.data_offset..l.data_offset + l.data_len].to_vec()
        };
        if sums(r) != sums(s) || data(zip, &a.local) != data(copied, &b.local) {
            return wrong("a file that should have stayed as it was");
        }
    }
    if met != changes.len() {
        return wrong("a new file is not there");
    }
    for (c, (_, word)) in added.iter().zip(&words) {
        let node = there.find(&c.path);
        let node = node.filter(|_| vfs.find(&c.path).is_none());
        let node = node.ok_or(CopyError::Wrong("a new file is not there"))?;
        let b = there.file_info(node)?;
        let p = pack(&c.bytes)?;
        let entry = &copied[b.record.offset..b.record.offset + b.record.record_len()];
        if there.read(node)?[..] != c.bytes[..]
            || b.record.cd_relative_offset != *word
            || entry != p.entry(&c.path, b.local.header_offset)
        {
            return wrong("a new file");
        }
        places.push((
            b.local.header_offset,
            p.header().to_vec(),
            b.local,
            b.record,
        ));
    }
    // What the game skips: the headers in front of the files, and the room between them.
    places.sort_unstable_by_key(|p| p.0);
    let mut free = 0;
    for (at, was, b, record) in &places {
        let head = &copied[*at..b.data_offset];
        if *at < free {
            return wrong("two files lie over each other");
        }
        let mut good = was.to_vec();
        good[8..10].copy_from_slice(&record.method.to_le_bytes());
        good[14..18].copy_from_slice(&record.crc32.to_le_bytes());
        good[18..22].copy_from_slice(&record.compressed_size.to_le_bytes());
        good[22..26].copy_from_slice(&record.uncompressed_size.to_le_bytes());
        let mut without_name = good[..LOCAL_LEN].to_vec();
        without_name[NAME_LEN..NAME_LEN + 2].fill(0);
        if head != good && head != without_name {
            return wrong("what stands in front of a file");
        }
        if copied[free..*at].iter().any(|b| *b != 0) {
            return wrong("something between two files");
        }
        free = b.data_offset + b.data_len;
    }
    let list = is.cd_offset as usize;
    if free > list || copied[free..list].iter().any(|b| *b != 0) {
        return wrong("something behind the files");
    }
    Ok(())
}

/// Where a file of the ROM is, by its table of files.
fn place_of(rom: &Rom<'_>, name: &str) -> Result<(usize, usize), CopyError> {
    let place = rom.fs().find(name);
    let place = place.and_then(|id| rom.fs().fat.get(usize::from(id)));
    let place = place.ok_or(CopyError::Wrong("no archive"))?;
    Ok((place.start as usize, place.end as usize))
}

/// What the end of an archive says about its list: the number of files twice, its length and its place.
fn end_of_list(count: usize, len: usize, at: usize) -> [u8; 12] {
    let count = (count as u16).to_le_bytes();
    let (len, at) = ((len as u32).to_le_bytes(), (at as u32).to_le_bytes());
    let all = [&count[..], &count, &len, &at].concat();
    std::array::from_fn(|i| all[i])
}

/// 1 January 1980, the first day there is in an archive: a copy says nothing of when it was made.
const DAY: [u8; 4] = [0, 0, 0x21, 0];

impl Packed {
    /// What stands in front of a file that the game does not have. Without its name, as in front of every file that has moved.
    fn header(&self) -> [u8; LOCAL_LEN] {
        let method = self.method.to_le_bytes();
        let all = [
            &b"PK\x03\x04\x14\0\0\0"[..],
            &method,
            &DAY,
            &self.sums(),
            &[0; 4],
        ]
        .concat();
        std::array::from_fn(|i| all[i])
    }

    /// Its entry in the list.
    fn entry(&self, path: &str, at: usize) -> Vec<u8> {
        let method = self.method.to_le_bytes();
        let name = (path.len() as u16).to_le_bytes();
        let at = (at as u32).to_le_bytes();
        let head = &b"PK\x01\x02\x14\0\x14\0\0\0"[..];
        [
            head,
            &method,
            &DAY,
            &self.sums(),
            &name,
            &[0; 12],
            &at,
            path.as_bytes(),
        ]
        .concat()
    }

    /// Check value and both lengths, as both headers have them behind each other.
    fn sums(&self) -> [u8; 12] {
        let packed = u32::try_from(self.data.len()).unwrap_or(u32::MAX);
        let all = [self.crc, packed, self.unpacked].map(u32::to_le_bytes);
        std::array::from_fn(|i| all[i / 4][i % 4])
    }
}

/// Where a file is in the copy, and whether its header still has the name.
#[derive(Clone, Copy)]
struct To {
    at: usize,
    named: bool,
}

/// A place for every file: as few as possible in another one.
///
/// Each has a latest place, from which on it and all behind it fit without their names. A file stays where it was if that is free and not too late; else it comes right behind the one
/// before. So none is ever later than its latest place, and there is a way whenever there is room at all.
fn plan(
    records: &[Record],
    new: &BTreeMap<usize, Packed>,
    end: usize,
) -> Result<Vec<To>, CopyError> {
    let data = |i: usize| new.get(&i).map_or(records[i].data, |p| p.data.len());
    let bare: usize = (0..records.len()).map(|i| LOCAL_LEN + data(i)).sum();
    let mut latest = end.checked_sub(bare).ok_or(CopyError::NoRoom {
        missing: bare.saturating_sub(end),
    })?;
    let mut out = Vec::with_capacity(records.len());
    let mut free = 0;
    for (i, r) in records.iter().enumerate() {
        let stays = free <= r.at && r.at <= latest;
        let at = if stays { r.at } else { free };
        latest += LOCAL_LEN + data(i);
        // The name stays if that moves nobody: neither the next one from its place, nor any behind it.
        let next = records.get(i + 1).map_or(end, |n| n.at);
        let with_name = at + LOCAL_LEN + r.name + data(i);
        let named = stays && with_name <= latest.min(next);
        free = at + LOCAL_LEN + if named { r.name } else { 0 } + data(i);
        out.push(To { at, named });
    }
    Ok(out)
}

fn room_left(records: &[Record], new: &BTreeMap<usize, Packed>, end: usize) -> usize {
    let data = |i: usize| new.get(&i).map_or(records[i].data, |p| p.data.len());
    let used: usize = (0..records.len()).map(|i| LOCAL_LEN + data(i)).sum();
    end.saturating_sub(used)
}

/// The stretches of a copy, those that belong together as one.
#[derive(Default)]
struct Writer(Vec<Stretch>);

impl Writer {
    fn len(&self) -> usize {
        self.0.iter().map(Stretch::len).sum()
    }

    fn same(&mut self, from: usize, len: usize) {
        match self.0.last_mut() {
            _ if len == 0 => {}
            Some(Stretch::Same { from: f, len: l }) if *f + *l == from => *l += len,
            _ => self.0.push(Stretch::Same { from, len }),
        }
    }

    fn add(&mut self, bytes: &[u8]) {
        match self.0.last_mut() {
            _ if bytes.is_empty() => {}
            Some(Stretch::New(b)) => b.extend_from_slice(bytes),
            _ => self.0.push(Stretch::New(bytes.to_vec())),
        }
    }

    fn empty_up_to(&mut self, at: usize) {
        let n = at.saturating_sub(self.len());
        if n > 0 {
            self.0.push(Stretch::Empty(n));
        }
    }

    fn bytes(&self, original: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(original.len());
        for s in &self.0 {
            match s {
                Stretch::Same { from, len } => {
                    out.extend_from_slice(original.get(*from..from + len).unwrap_or(&[]));
                }
                Stretch::New(b) => out.extend_from_slice(b),
                Stretch::Empty(n) => out.resize(out.len() + n, 0),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small made-up archives, where every edge comes up often: there is a way exactly when there is room, nothing lies over anything else, and nobody moves without need.
    #[test]
    fn every_file_finds_its_place() {
        let mut seed = 1u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % n
        };
        let mut met = [0; 4];
        for _ in 0..200_000 {
            let mut end = 0;
            let mut records = Vec::new();
            for entry in 0..1 + next(6) {
                let (name, data) = (next(4), next(6));
                records.push(Record {
                    entry,
                    at: end,
                    name,
                    data,
                });
                end += LOCAL_LEN + name + data;
            }
            let mut new = BTreeMap::new();
            for i in 0..records.len() {
                if next(3) == 0 {
                    let data = vec![0; next(12)];
                    new.insert(
                        i,
                        Packed {
                            method: 0,
                            crc: 0,
                            unpacked: 0,
                            data,
                        },
                    );
                }
            }
            let data = |i: usize| new.get(&i).map_or(records[i].data, |p| p.data.len());
            let bare: usize = (0..records.len()).map(|i| LOCAL_LEN + data(i)).sum();
            let plan = match plan(&records, &new, end) {
                Ok(plan) => plan,
                Err(e) => {
                    assert_eq!(
                        e,
                        CopyError::NoRoom {
                            missing: bare - end
                        }
                    );
                    met[0] += 1;
                    continue;
                }
            };
            assert!(bare <= end);
            met[1] += usize::from(bare == end);
            let mut free = 0;
            for (i, (r, to)) in records.iter().zip(&plan).enumerate() {
                assert!(to.at >= free);
                free = to.at + LOCAL_LEN + if to.named { r.name } else { 0 } + data(i);
                // Whoever moves had to: something was there, and not only a name, or what is behind would not have fitted.
                let behind: usize = (i..records.len()).map(|k| LOCAL_LEN + data(k)).sum();
                let before = i
                    .checked_sub(1)
                    .map_or(0, |k| plan[k].at + LOCAL_LEN + data(k));
                assert!(to.at == r.at || before > r.at || r.at + behind > end);
                met[2] += usize::from(to.at != r.at);
                met[3] += usize::from(to.named);
            }
            assert!(free <= end);
            if new.is_empty() {
                assert!(
                    records
                        .iter()
                        .zip(&plan)
                        .all(|(r, to)| to.at == r.at && to.named)
                );
            }
        }
        assert!(met.iter().all(|n| *n > 1000), "{met:?}");
    }
}
