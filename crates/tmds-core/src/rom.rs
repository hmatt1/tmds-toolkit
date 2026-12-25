//! Nintendo DS ROM image: identification, header, NitroFS (FNT + FAT) and overlay tables.
//!
//! Spec: `docs/formats/nds-rom.md`. Files are returned as zero-copy slices of the image.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::bytes::{array, crc16_modbus, hex, slice, u8_at, u16_at, u32_at, u64_at, usize_from};

/// SHA-1 of the one supported image: TrackMania DS (USA), game code `CTRE`.
pub const SUPPORTED_SHA1_HEX: &str = "cb3d7bc711edd63b3a079375bbab719d8f6f1ade";

/// Size of the supported image in bytes (32 MiB).
pub const SUPPORTED_SIZE: usize = 0x0200_0000;

/// The check value of the supported ROM's header.
pub const SUPPORTED_HEADER_CRC: u16 = 0x890F;

/// Bytes of the header the decoder reads.
pub const HEADER_LEN: usize = 0x200;

/// Directory IDs are `0xF000 + index`; at most 4096 directories.
const MAX_DIRS: usize = 0x1000;

/// Longest NitroFS path (bytes, `/`-separated, no leading slash) the decoder accepts. The supported ROM's longest
/// is 28 bytes (`audio/sound_dataNetwork.sdat`, depth 1). Bounds every path string built while parsing the FNT,
/// and with it the directory depth (at most 128).
pub const MAX_FS_PATH_LEN: usize = 256;

/// Errors from identifying or parsing a ROM image.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RomError {
    #[error(
        "unsupported ROM: SHA-1 {sha1} ({detail}). Only TrackMania DS (USA), SHA-1 {SUPPORTED_SHA1_HEX}, is supported"
    )]
    Unsupported { sha1: String, detail: String },
    /// As large as the supported ROM and with its header, but something in it is other than there: a copy with blocks of one's own ([`crate::game_copy`]) for example.
    #[error(
        "this is a changed copy of the game, or a damaged one: its SHA-1 is {sha1}. Open the original, SHA-1 {SUPPORTED_SHA1_HEX}"
    )]
    ChangedCopy { sha1: String },
    #[error("file too short for an NDS header: {len} bytes (need {HEADER_LEN})")]
    TooShort { len: usize },
    #[error("NDS header CRC-16 mismatch: stored {stored:#06x}, computed {computed:#06x}")]
    HeaderCrc { stored: u16, computed: u16 },
    #[error("{what} at {offset:#x} (+{size:#x}) is outside the {len:#x}-byte image")]
    RegionOutOfBounds {
        what: &'static str,
        offset: u32,
        size: u32,
        len: usize,
    },
    #[error("{what} size {size:#x} is not a multiple of {unit}")]
    BadTableSize {
        what: &'static str,
        size: u32,
        unit: u32,
    },
    #[error("FNT: directory count {count} is invalid (FNT holds at most {max})")]
    FntDirCount { count: u16, max: usize },
    #[error("FNT: read past the table at FNT offset {offset:#x}")]
    FntTruncated { offset: usize },
    #[error("FNT: reserved entry type 0x80 at FNT offset {offset:#x}")]
    FntReservedEntry { offset: usize },
    #[error("FNT: invalid name at FNT offset {offset:#x}")]
    FntBadName { offset: usize },
    #[error("FNT: directory ID {id:#06x} out of range")]
    FntBadDirId { id: u16 },
    #[error("FNT: directory ID {id:#06x} is reached twice")]
    FntDirReachedTwice { id: u16 },
    #[error("FNT: file ID {id} is out of range (FAT has {fat_count} entries)")]
    FntFileIdOutOfRange { id: u32, fat_count: usize },
    #[error("FNT: file ID {id} is named twice")]
    FntFileNamedTwice { id: u16 },
    #[error("FNT: path {path:?} appears twice")]
    FntDuplicatePath { path: String },
    #[error("FNT: path at FNT offset {offset:#x} would be {len} bytes (limit {MAX_FS_PATH_LEN})")]
    FntPathTooLong { offset: usize, len: usize },
    #[error("FAT entry {id}: {start:#x}..{end:#x} is not inside the {len:#x}-byte image")]
    FatEntryOutOfBounds {
        id: usize,
        start: u32,
        end: u32,
        len: usize,
    },
    #[error(
        "{table} overlay {index}: file ID {file_id} is out of range (FAT has {fat_count} entries)"
    )]
    OverlayFileOutOfRange {
        table: &'static str,
        index: usize,
        file_id: u32,
        fat_count: usize,
    },
}

/// SHA-1 of `data`.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    sha1_smol::Sha1::from(data).digest().bytes()
}

/// Lower-case hex SHA-1 of `data`.
pub fn sha1_hex(data: &[u8]) -> String {
    hex(&sha1(data))
}

/// Checks that `data` is the supported ROM: hashes all of it and compares SHA-1 and size. Returns its SHA-1 (hex)
/// on success. This is the only identity check in tmds-core; there is deliberately no variant that takes a digest
/// from the caller, because such a function would let any bytes pass as the supported ROM.
pub fn identify(data: &[u8]) -> Result<String, RomError> {
    let sha1 = sha1_hex(data);
    if sha1 == SUPPORTED_SHA1_HEX && data.len() == SUPPORTED_SIZE {
        return Ok(sha1);
    }
    Err(unsupported_error(data, &sha1))
}

/// The error [`identify`] gives for `data` whose SHA-1 is `sha1_hex`. Only builds a message: it accepts nothing.
/// For callers that hashed the bytes themselves (an app hashing in time slices) and found a mismatch.
pub fn unsupported_error(data: &[u8], sha1_hex: &str) -> RomError {
    let sha1 = sha1_hex.to_ascii_lowercase();
    let is_ours = |h: &Header| h.header_crc == SUPPORTED_HEADER_CRC && &h.game_code == b"CTRE";
    if data.len() == SUPPORTED_SIZE && Header::parse(data).is_ok_and(|h| is_ours(&h)) {
        return RomError::ChangedCopy { sha1 };
    }
    let detail = match (slice(data, 0, 12), slice(data, 0x0C, 4)) {
        (Some(title), Some(code)) => format!(
            "header title {:?}, game code {:?}, {} bytes",
            printable(title),
            printable(code),
            data.len()
        ),
        _ => format!("{} bytes, too short for an NDS header", data.len()),
    };
    RomError::Unsupported { sha1, detail }
}

/// ASCII text of a NUL-padded header field; other bytes shown as `?`.
fn printable(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes
        .iter()
        .take(end)
        .map(|&b| {
            if (0x20..0x7F).contains(&b) {
                char::from(b)
            } else {
                '?'
            }
        })
        .collect()
}

/// `(offset, size)` of a block in the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub offset: u32,
    pub size: u32,
}

impl Region {
    fn read(data: &[u8], at: usize) -> Option<Self> {
        Some(Self {
            offset: u32_at(data, at)?,
            size: u32_at(data, at + 4)?,
        })
    }

    /// The bytes of this region, if inside `data`.
    pub fn bytes<'a>(&self, data: &'a [u8]) -> Option<&'a [u8]> {
        slice(data, usize_from(self.offset), usize_from(self.size))
    }

    fn check(&self, what: &'static str, data: &[u8]) -> Result<(), RomError> {
        if self.size == 0 || self.bytes(data).is_some() {
            Ok(())
        } else {
            Err(RomError::RegionOutOfBounds {
                what,
                offset: self.offset,
                size: self.size,
                len: data.len(),
            })
        }
    }
}

/// Where an ARM binary is in the image and where it loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinaryInfo {
    pub rom_offset: u32,
    pub entry_address: u32,
    pub ram_address: u32,
    pub size: u32,
}

impl BinaryInfo {
    fn read(data: &[u8], at: usize) -> Option<Self> {
        Some(Self {
            rom_offset: u32_at(data, at)?,
            entry_address: u32_at(data, at + 4)?,
            ram_address: u32_at(data, at + 8)?,
            size: u32_at(data, at + 12)?,
        })
    }

    /// The binary's bytes in the image.
    pub fn region(&self) -> Region {
        Region {
            offset: self.rom_offset,
            size: self.size,
        }
    }
}

/// The NDS cartridge header (first 0x200 bytes). Field offsets in `docs/formats/nds-rom.md` §2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub title: [u8; 12],
    pub game_code: [u8; 4],
    pub maker_code: [u8; 2],
    pub unit_code: u8,
    pub seed_select: u8,
    pub device_capacity: u8,
    pub reserved_015: [u8; 9],
    pub rom_version: u8,
    pub autostart: u8,
    pub arm9: BinaryInfo,
    pub arm7: BinaryInfo,
    pub fnt: Region,
    pub fat: Region,
    pub arm9_overlay_table: Region,
    pub arm7_overlay_table: Region,
    pub normal_cmd_setting: u32,
    pub key1_cmd_setting: u32,
    pub banner_offset: u32,
    pub secure_area_crc: u16,
    pub secure_area_delay: u16,
    pub arm9_autoload_hook: u32,
    pub arm7_autoload_hook: u32,
    pub secure_area_disable: u64,
    pub total_used_rom_size: u32,
    pub header_size: u32,
    pub reserved_088: [u8; 56],
    pub logo_crc: u16,
    pub header_crc: u16,
    /// CRC-16 of the logo (0x0C0..0x15C) as computed. Reported, not checked against `logo_crc` by the parser.
    pub computed_logo_crc: u16,
    /// CRC-16 of 0x000..0x15E as computed. [`Header::parse`] requires it to equal `header_crc`.
    pub computed_header_crc: u16,
}

impl Header {
    /// Parses the header and checks the header CRC-16 (0x15E, over 0x000..0x15E): a mismatch is
    /// [`RomError::HeaderCrc`]. The logo CRC-16 (0x15C) is computed into `computed_logo_crc` but not checked. Does
    /// not check regions against the image.
    pub fn parse(data: &[u8]) -> Result<Self, RomError> {
        let header = Self::parse_unchecked(data)?;
        if header.header_crc != header.computed_header_crc {
            return Err(RomError::HeaderCrc {
                stored: header.header_crc,
                computed: header.computed_header_crc,
            });
        }
        Ok(header)
    }

    /// [`Header::parse`] without the header CRC-16 check (both CRCs are still computed), for diagnostics.
    pub fn parse_unchecked(data: &[u8]) -> Result<Self, RomError> {
        let h = slice(data, 0, HEADER_LEN).ok_or(RomError::TooShort { len: data.len() })?;
        Self::parse_fields(h).ok_or(RomError::TooShort { len: data.len() })
    }

    fn parse_fields(h: &[u8]) -> Option<Self> {
        let header = Self {
            title: array(h, 0x000)?,
            game_code: array(h, 0x00C)?,
            maker_code: array(h, 0x010)?,
            unit_code: u8_at(h, 0x012)?,
            seed_select: u8_at(h, 0x013)?,
            device_capacity: u8_at(h, 0x014)?,
            reserved_015: array(h, 0x015)?,
            rom_version: u8_at(h, 0x01E)?,
            autostart: u8_at(h, 0x01F)?,
            arm9: BinaryInfo::read(h, 0x020)?,
            arm7: BinaryInfo::read(h, 0x030)?,
            fnt: Region::read(h, 0x040)?,
            fat: Region::read(h, 0x048)?,
            arm9_overlay_table: Region::read(h, 0x050)?,
            arm7_overlay_table: Region::read(h, 0x058)?,
            normal_cmd_setting: u32_at(h, 0x060)?,
            key1_cmd_setting: u32_at(h, 0x064)?,
            banner_offset: u32_at(h, 0x068)?,
            secure_area_crc: u16_at(h, 0x06C)?,
            secure_area_delay: u16_at(h, 0x06E)?,
            arm9_autoload_hook: u32_at(h, 0x070)?,
            arm7_autoload_hook: u32_at(h, 0x074)?,
            secure_area_disable: u64_at(h, 0x078)?,
            total_used_rom_size: u32_at(h, 0x080)?,
            header_size: u32_at(h, 0x084)?,
            reserved_088: array(h, 0x088)?,
            logo_crc: u16_at(h, 0x15C)?,
            header_crc: u16_at(h, 0x15E)?,
            computed_logo_crc: crc16_modbus(slice(h, 0x0C0, 0x9C)?),
            computed_header_crc: crc16_modbus(slice(h, 0, 0x15E)?),
        };
        Some(header)
    }

    /// The title, without NUL padding (non-ASCII shown as `?`).
    pub fn title_str(&self) -> String {
        printable(&self.title)
    }

    /// The four-character game code (non-ASCII shown as `?`).
    pub fn game_code_str(&self) -> String {
        printable(&self.game_code)
    }

    /// The two-character maker code (non-ASCII shown as `?`).
    pub fn maker_code_str(&self) -> String {
        printable(&self.maker_code)
    }

    /// Cartridge capacity in bytes (`128 KiB << device_capacity` = `2^(17 + n)`), or `None` when that does not
    /// fit in a `u64` (`n > 46`).
    pub fn capacity_bytes(&self) -> Option<u64> {
        capacity_bytes(self.device_capacity)
    }
}

/// `2^(17 + n)`, exact: `None` when it does not fit in a `u64`. (`u64::checked_shl` only rejects shift amounts
/// of 64 or more and would silently drop the high bits for `n` in 47..=63.)
fn capacity_bytes(n: u8) -> Option<u64> {
    let shift = 17 + u32::from(n);
    if shift < u64::BITS {
        Some(1u64 << shift)
    } else {
        None
    }
}

/// One FAT entry: a file's bytes `start..end` in the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FatEntry {
    pub start: u32,
    pub end: u32,
}

impl FatEntry {
    /// Size in bytes (FAT entries are checked `start <= end` when parsed).
    pub fn len(&self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    /// True for a zero-length file.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A named NitroFS file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsFile {
    /// File ID (index into the FAT).
    pub id: u16,
    /// Path from the root, `/`-separated, no leading slash.
    pub path: String,
}

/// A NitroFS directory (the root has an empty path).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsDir {
    /// Directory ID (`0xF000 + index`).
    pub id: u16,
    pub path: String,
}

/// An overlay table entry (32 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overlay {
    pub id: u32,
    pub ram_address: u32,
    pub ram_size: u32,
    pub bss_size: u32,
    pub sinit_start: u32,
    pub sinit_end: u32,
    pub file_id: u32,
    /// Bits 0-23 compressed size, bit 24 compressed, bit 25 authenticated.
    pub flags: u32,
}

impl Overlay {
    fn read(data: &[u8], at: usize) -> Option<Self> {
        Some(Self {
            id: u32_at(data, at)?,
            ram_address: u32_at(data, at + 0x04)?,
            ram_size: u32_at(data, at + 0x08)?,
            bss_size: u32_at(data, at + 0x0C)?,
            sinit_start: u32_at(data, at + 0x10)?,
            sinit_end: u32_at(data, at + 0x14)?,
            file_id: u32_at(data, at + 0x18)?,
            flags: u32_at(data, at + 0x1C)?,
        })
    }

    /// Bit 24 of the flags word.
    pub fn is_compressed(&self) -> bool {
        self.flags & (1 << 24) != 0
    }

    /// Bit 25 of the flags word.
    pub fn is_authenticated(&self) -> bool {
        self.flags & (1 << 25) != 0
    }

    /// Bits 0-23 of the flags word.
    pub fn compressed_size(&self) -> u32 {
        self.flags & 0x00FF_FFFF
    }
}

/// The NitroFS: directories and named files from the FNT, file extents from the FAT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NitroFs {
    /// Directories, root first, then in order of directory ID.
    pub dirs: Vec<FsDir>,
    /// Named files, in order of file ID.
    pub files: Vec<FsFile>,
    /// Every FAT entry, by file ID (overlays included).
    pub fat: Vec<FatEntry>,
    /// FNT bytes not read as part of the main table or a reachable sub-table (0 for a fully accounted FNT).
    pub fnt_unaccounted_bytes: usize,
    /// FNT bytes read more than once: sub-tables that overlap each other or the main table (0 for the ROM).
    pub fnt_overlapping_bytes: usize,
    by_path: BTreeMap<String, u16>,
}

impl NitroFs {
    fn parse(data: &[u8], header: &Header) -> Result<Self, RomError> {
        header.fnt.check("FNT", data)?;
        header.fat.check("FAT", data)?;
        let fat = parse_fat(data, header.fat)?;
        let fnt = header.fnt.bytes(data).unwrap_or(&[]);
        let parsed = if fnt.is_empty() {
            Fnt {
                dirs: vec![FsDir {
                    id: 0xF000,
                    path: String::new(),
                }],
                files: Vec::new(),
                unaccounted_bytes: 0,
                overlapping_bytes: 0,
            }
        } else {
            parse_fnt(fnt, fat.len())?
        };
        let Fnt {
            dirs,
            files,
            unaccounted_bytes: fnt_unaccounted_bytes,
            overlapping_bytes: fnt_overlapping_bytes,
        } = parsed;
        let mut by_path = BTreeMap::new();
        for f in &files {
            if by_path.insert(f.path.clone(), f.id).is_some() {
                return Err(RomError::FntDuplicatePath {
                    path: f.path.clone(),
                });
            }
        }
        Ok(Self {
            dirs,
            files,
            fat,
            fnt_unaccounted_bytes,
            fnt_overlapping_bytes,
            by_path,
        })
    }

    /// File ID of the file at `path` (exact, case-sensitive, `/`-separated, no leading slash).
    pub fn find(&self, path: &str) -> Option<u16> {
        self.by_path.get(path).copied()
    }
}

fn parse_fat(data: &[u8], region: Region) -> Result<Vec<FatEntry>, RomError> {
    if !region.size.is_multiple_of(8) {
        return Err(RomError::BadTableSize {
            what: "FAT",
            size: region.size,
            unit: 8,
        });
    }
    let bytes = region.bytes(data).unwrap_or(&[]);
    let mut fat = Vec::with_capacity(bytes.len() / 8);
    for (id, chunk) in bytes.as_chunks::<8>().0.iter().enumerate() {
        let start = u32_at(chunk, 0).unwrap_or(0);
        let end = u32_at(chunk, 4).unwrap_or(0);
        if start > end || usize_from(end) > data.len() {
            return Err(RomError::FatEntryOutOfBounds {
                id,
                start,
                end,
                len: data.len(),
            });
        }
        fat.push(FatEntry { start, end });
    }
    Ok(fat)
}

/// A NitroFS name: printable ASCII, no separators, not `.`/`..`.
fn valid_name(name: &[u8]) -> Option<&str> {
    let ok = !name.is_empty()
        && name
            .iter()
            .all(|&b| (0x20..0x7F).contains(&b) && b != b'/' && b != b'\\')
        && name != b"."
        && name != b"..";
    if ok {
        std::str::from_utf8(name).ok()
    } else {
        None
    }
}

/// What [`parse_fnt`] found.
struct Fnt {
    dirs: Vec<FsDir>,
    files: Vec<FsFile>,
    unaccounted_bytes: usize,
    overlapping_bytes: usize,
}

fn parse_fnt(fnt: &[u8], fat_count: usize) -> Result<Fnt, RomError> {
    let trunc = |offset| RomError::FntTruncated { offset };
    let dir_count = u16_at(fnt, 6).ok_or(trunc(6))?;
    let max = (fnt.len() / 8).min(MAX_DIRS);
    if dir_count == 0 || usize::from(dir_count) > max {
        return Err(RomError::FntDirCount {
            count: dir_count,
            max,
        });
    }
    let dir_count = usize::from(dir_count);
    // How many times each FNT byte was read (saturating; only 0, 1 and "more" matter).
    let mut reads = vec![0u8; fnt.len()];
    let mut mark = |from: usize, len: usize| {
        if let Some(r) = reads.get_mut(from..from.saturating_add(len)) {
            r.iter_mut().for_each(|b| *b = b.saturating_add(1));
        }
    };
    mark(0, dir_count * 8);

    let mut visited = vec![false; dir_count];
    let mut named = vec![false; fat_count];
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    // Work stack of (directory index, path prefix).
    let mut stack = vec![(0usize, String::new())];
    if let Some(v) = visited.first_mut() {
        *v = true;
    }
    while let Some((index, path)) = stack.pop() {
        let main = index * 8;
        let mut pos = usize_from(u32_at(fnt, main).ok_or(trunc(main))?);
        let mut next_id = u32::from(u16_at(fnt, main + 4).ok_or(trunc(main + 4))?);
        let dir_id = 0xF000u16.saturating_add(u16::try_from(index).unwrap_or(u16::MAX));
        dirs.push(FsDir {
            id: dir_id,
            path: path.clone(),
        });
        loop {
            let t = u8_at(fnt, pos).ok_or(trunc(pos))?;
            mark(pos, 1);
            pos += 1;
            if t == 0 {
                break;
            }
            if t == 0x80 {
                return Err(RomError::FntReservedEntry { offset: pos - 1 });
            }
            let len = usize::from(t & 0x7F);
            let raw = slice(fnt, pos, len).ok_or(trunc(pos))?;
            let name = valid_name(raw).ok_or(RomError::FntBadName { offset: pos })?;
            // Checked before the path is built, so no path string exceeds MAX_FS_PATH_LEN.
            let full_len = if path.is_empty() {
                len
            } else {
                path.len() + 1 + len
            };
            if full_len > MAX_FS_PATH_LEN {
                return Err(RomError::FntPathTooLong {
                    offset: pos,
                    len: full_len,
                });
            }
            mark(pos, len);
            pos += len;
            let full = if path.is_empty() {
                name.to_owned()
            } else {
                format!("{path}/{name}")
            };
            if t & 0x80 != 0 {
                let id = u16_at(fnt, pos).ok_or(trunc(pos))?;
                mark(pos, 2);
                pos += 2;
                let sub = usize::from(id.wrapping_sub(0xF000));
                if id <= 0xF000 || sub >= dir_count {
                    return Err(RomError::FntBadDirId { id });
                }
                match visited.get_mut(sub) {
                    Some(v) if !*v => *v = true,
                    _ => return Err(RomError::FntDirReachedTwice { id }),
                }
                stack.push((sub, full));
            } else {
                let id = u16::try_from(next_id)
                    .ok()
                    .filter(|&id| usize::from(id) < fat_count)
                    .ok_or(RomError::FntFileIdOutOfRange {
                        id: next_id,
                        fat_count,
                    })?;
                match named.get_mut(usize::from(id)) {
                    Some(n) if !*n => *n = true,
                    _ => return Err(RomError::FntFileNamedTwice { id }),
                }
                files.push(FsFile { id, path: full });
                next_id += 1;
            }
        }
    }
    dirs.sort_by_key(|d| d.id);
    files.sort_by_key(|f| f.id);
    Ok(Fnt {
        dirs,
        files,
        unaccounted_bytes: reads.iter().filter(|&&n| n == 0).count(),
        overlapping_bytes: reads.iter().filter(|&&n| n > 1).count(),
    })
}

fn parse_overlays(
    data: &[u8],
    table: Region,
    which: &'static str,
    fat_count: usize,
) -> Result<Vec<Overlay>, RomError> {
    if !table.size.is_multiple_of(32) {
        return Err(RomError::BadTableSize {
            what: which,
            size: table.size,
            unit: 32,
        });
    }
    table.check(which, data)?;
    let bytes = table.bytes(data).unwrap_or(&[]);
    let mut out = Vec::with_capacity(bytes.len() / 32);
    for index in 0..bytes.len() / 32 {
        let o = Overlay::read(bytes, index * 32).ok_or(RomError::RegionOutOfBounds {
            what: which,
            offset: table.offset,
            size: table.size,
            len: data.len(),
        })?;
        if usize_from(o.file_id) >= fat_count {
            return Err(RomError::OverlayFileOutOfRange {
                table: which,
                index,
                file_id: o.file_id,
                fat_count,
            });
        }
        out.push(o);
    }
    Ok(out)
}

/// Everything a parsed image holds except its bytes: header, NitroFS tables and overlay tables. It has no
/// lifetime, so it can be kept next to the bytes it was parsed from and re-attached with [`Rom::with_layout`]
/// without parsing again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RomLayout {
    /// Length of the image it was parsed from.
    len: usize,
    header: Header,
    fs: NitroFs,
    arm9_overlays: Vec<Overlay>,
    arm7_overlays: Vec<Overlay>,
}

/// The check value of the logo in the header (0x15C). The logo is the same in every DS game, and so is this.
const LOGO_CRC: u16 = 0xCF56;

/// Whether a file is a DS game, of whatever region and make: for whoever must not write over one. Its first 0x200 bytes are enough.
pub fn is_a_ds_game(file: &[u8]) -> bool {
    u16_at(file, 0x15C) == Some(LOGO_CRC) || Header::parse(file).is_ok()
}

/// A parsed ROM image. Borrows the image; files are slices of it.
#[derive(Debug, Clone)]
pub struct Rom<'a> {
    data: &'a [u8],
    layout: Cow<'a, RomLayout>,
}

impl<'a> Rom<'a> {
    /// Identifies the image by SHA-1 (only the supported USA ROM is accepted), then parses it.
    pub fn open(data: &'a [u8]) -> Result<Self, RomError> {
        identify(data)?;
        Self::parse_unverified(data)
    }

    /// Re-attaches a layout to the image it was parsed from, without parsing. `None` if the length differs.
    ///
    /// `data` must be the bytes `layout` came from ([`Rom::layout`]). Only the length is re-checked: a different
    /// image of the same length gives wrong results, though every access stays bounds-checked and never panics.
    pub fn with_layout(data: &'a [u8], layout: &'a RomLayout) -> Option<Self> {
        (data.len() == layout.len).then_some(Self {
            data,
            layout: Cow::Borrowed(layout),
        })
    }

    /// The parsed tables, without the bytes.
    pub fn layout(&self) -> &RomLayout {
        &self.layout
    }

    /// The parsed tables, owned (no copy if this `Rom` was parsed rather than re-attached).
    pub fn into_layout(self) -> RomLayout {
        self.layout.into_owned()
    }

    /// Parses any image without the SHA-1 check (for tests and diagnostics). The header CRC-16 is checked
    /// ([`Header::parse`]).
    pub fn parse_unverified(data: &'a [u8]) -> Result<Self, RomError> {
        let header = Header::parse(data)?;
        header.arm9.region().check("ARM9 binary", data)?;
        header.arm7.region().check("ARM7 binary", data)?;
        let fs = NitroFs::parse(data, &header)?;
        let arm9_overlays = parse_overlays(
            data,
            header.arm9_overlay_table,
            "ARM9 overlay table",
            fs.fat.len(),
        )?;
        let arm7_overlays = parse_overlays(
            data,
            header.arm7_overlay_table,
            "ARM7 overlay table",
            fs.fat.len(),
        )?;
        Ok(Self {
            data,
            layout: Cow::Owned(RomLayout {
                len: data.len(),
                header,
                fs,
                arm9_overlays,
                arm7_overlays,
            }),
        })
    }

    /// The whole image.
    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    pub fn header(&self) -> &Header {
        &self.layout.header
    }

    pub fn fs(&self) -> &NitroFs {
        &self.layout.fs
    }

    /// Named NitroFS files, in order of file ID.
    pub fn files(&self) -> &[FsFile] {
        &self.layout.fs.files
    }

    pub fn arm9_overlays(&self) -> &[Overlay] {
        &self.layout.arm9_overlays
    }

    pub fn arm7_overlays(&self) -> &[Overlay] {
        &self.layout.arm7_overlays
    }

    /// Bytes of the file with this FAT ID.
    pub fn file_by_id(&self, id: u16) -> Option<&'a [u8]> {
        let e = self.layout.fs.fat.get(usize::from(id))?;
        self.data.get(usize_from(e.start)..usize_from(e.end))
    }

    /// Bytes of the NitroFS file at `path` (exact match, `/`-separated, no leading slash).
    pub fn file(&self, path: &str) -> Option<&'a [u8]> {
        self.file_by_id(self.layout.fs.find(path)?)
    }

    /// The ARM9 binary as stored (header region).
    pub fn arm9(&self) -> Option<&'a [u8]> {
        self.layout.header.arm9.region().bytes(self.data)
    }

    /// The ARM7 binary as stored (header region).
    pub fn arm7(&self) -> Option<&'a [u8]> {
        self.layout.header.arm7.region().bytes(self.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identify_rejects_other_data_with_detail() {
        let err = identify(b"short").unwrap_err();
        match err {
            RomError::Unsupported { sha1, detail } => {
                assert_eq!(sha1.len(), 40);
                assert!(detail.contains("too short"), "{detail}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn sha1_known_value() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn capacity_is_exact_for_every_value() {
        for n in 0..=u8::MAX {
            // Computed in u128 (exact up to n = 110); anything larger is far past u64 anyway.
            let expected = if n <= 110 {
                u64::try_from(0x2_0000u128 << n).ok()
            } else {
                None
            };
            assert_eq!(capacity_bytes(n), expected, "device capacity {n}");
            assert_eq!(capacity_bytes(n).is_some(), n <= 46, "device capacity {n}");
        }
        assert_eq!(capacity_bytes(8), Some(32 << 20));
        assert_eq!(capacity_bytes(46), Some(1 << 63));
    }

    fn header_with_crc() -> Vec<u8> {
        let mut h = vec![0u8; HEADER_LEN];
        h[..4].copy_from_slice(b"TEST");
        let crc = crc16_modbus(&h[..0x15E]);
        h[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        h
    }

    #[test]
    fn header_parse_checks_the_header_crc_only() {
        let mut h = header_with_crc();
        let parsed = Header::parse(&h).unwrap();
        // The logo CRC is computed and reported, not checked (stored 0, computed over 0x9C zero bytes).
        assert_ne!(parsed.logo_crc, parsed.computed_logo_crc);
        h[0] ^= 1;
        assert!(matches!(Header::parse(&h), Err(RomError::HeaderCrc { .. })));
        let unchecked = Header::parse_unchecked(&h).unwrap();
        assert_ne!(unchecked.header_crc, unchecked.computed_header_crc);
        assert!(matches!(
            Header::parse(&h[..HEADER_LEN - 1]),
            Err(RomError::TooShort { .. })
        ));
    }

    #[test]
    fn unsupported_error_is_identifys_error() {
        let data = b"not a rom";
        assert_eq!(
            unsupported_error(data, &sha1_hex(data).to_ascii_uppercase()),
            identify(data).unwrap_err()
        );
    }

    /// One root directory whose sub-table holds `entries`.
    fn fnt_one_dir(sub: &[u8]) -> Vec<u8> {
        let mut fnt = Vec::new();
        fnt.extend_from_slice(&8u32.to_le_bytes());
        fnt.extend_from_slice(&0u16.to_le_bytes());
        fnt.extend_from_slice(&1u16.to_le_bytes());
        fnt.extend_from_slice(sub);
        fnt
    }

    #[test]
    fn fnt_accounting_counts_overlaps() {
        let ok = fnt_one_dir(b"\x01a\x00");
        let parsed = parse_fnt(&ok, 1).unwrap();
        assert_eq!((parsed.unaccounted_bytes, parsed.overlapping_bytes), (0, 0));
        assert_eq!(parsed.files.first().map(|f| f.path.as_str()), Some("a"));

        // A sub-table inside the main table: the root's sub-table offset is 0, whose first byte (0x00, the low
        // byte of that offset) ends it at once. That byte is read twice; the trailing sub-table is unread.
        let mut inside = ok.clone();
        inside[..4].copy_from_slice(&0u32.to_le_bytes());
        let parsed = parse_fnt(&inside, 1).unwrap();
        assert_eq!((parsed.unaccounted_bytes, parsed.overlapping_bytes), (3, 1));

        // Overlapping sub-tables: the root's sub-table [16, 21) is `0x81 'd' F001 00`; directory 0xF001's
        // sub-table starts at 20, the root's terminating 0x00, so that byte is read twice.
        let mut fnt = Vec::new();
        for (sub_at, parent) in [(16u32, 2u16), (20, 0xF000)] {
            fnt.extend_from_slice(&sub_at.to_le_bytes());
            fnt.extend_from_slice(&0u16.to_le_bytes());
            fnt.extend_from_slice(&parent.to_le_bytes());
        }
        fnt.extend_from_slice(b"\x81d\x01\xF0\x00");
        let parsed = parse_fnt(&fnt, 0).unwrap();
        assert_eq!(parsed.dirs.len(), 2);
        assert_eq!((parsed.unaccounted_bytes, parsed.overlapping_bytes), (0, 1));
    }

    #[test]
    fn fnt_path_length_is_limited() {
        let name_at_limit = vec![b'n'; 127];
        let mut sub = vec![127u8];
        sub.extend_from_slice(&name_at_limit);
        sub.push(0);
        assert!(parse_fnt(&fnt_one_dir(&sub), 1).is_ok());

        // Root -> d1 -> d2 -> file: 3 components of 100 bytes = 302 bytes > MAX_FS_PATH_LEN.
        let n = [b'x'; 100];
        let mut fnt = Vec::new();
        let subs_at = 3 * 8;
        let dir_sub_len = 1 + 100 + 2 + 1;
        for (i, parent) in [(0u32, 3u16), (1, 0xF000), (2, 0xF001)] {
            fnt.extend_from_slice(&(subs_at + i * dir_sub_len).to_le_bytes());
            fnt.extend_from_slice(&0u16.to_le_bytes());
            fnt.extend_from_slice(&parent.to_le_bytes());
        }
        for child in [0xF001u16, 0xF002] {
            fnt.push(0x80 | 100);
            fnt.extend_from_slice(&n);
            fnt.extend_from_slice(&child.to_le_bytes());
            fnt.push(0);
        }
        fnt.push(100);
        fnt.extend_from_slice(&n);
        fnt.push(0);
        assert!(matches!(
            parse_fnt(&fnt, 1),
            Err(RomError::FntPathTooLong { len: 302, .. })
        ));
    }

    #[test]
    fn valid_names() {
        assert_eq!(valid_name(b"vfs.zip"), Some("vfs.zip"));
        assert_eq!(valid_name(b".."), None);
        assert_eq!(valid_name(b"a/b"), None);
        assert_eq!(valid_name(b"a\0"), None);
        assert_eq!(valid_name(b""), None);
    }
}
