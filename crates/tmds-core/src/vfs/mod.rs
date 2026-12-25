//! The game's file system: `vfs.dat` + `vfs.bin` (index) + `vfs.zip` (data). Spec: `docs/formats/vfs.md`.

mod dat;
mod grow;
mod index;
mod zip;

use std::borrow::Cow;

pub use dat::{DAT_MAX_LEN, MAX_ENTRIES, MAX_NAMES_SIZE, MAX_WORDS, VfsDat};
pub use grow::GrowError;
pub use index::{
    Children, DIR_WORD, IndexAccounting, MAX_PATH_LEN, NONE, NodeId, NodeKind, RawEntry, VfsIndex,
};
pub use zip::{
    CentralRecord, Eocd, LocalEntry, MAX_UNCOMPRESSED, ZipAccounting, ZipArchive, ZipError,
    ZipLayout,
};

use crate::rom::Rom;

/// NitroFS paths of the three files (`FileSystem::setUseZip`).
pub const VFS_DAT: &str = "vfs.dat";
pub const VFS_BIN: &str = "vfs.bin";
pub const VFS_ZIP: &str = "vfs.zip";

/// Errors from the VFS index or from reading its files.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VfsError {
    #[error("vfs.dat is {len} bytes; the game reads at most {DAT_MAX_LEN}")]
    DatTooLong { len: usize },
    #[error("vfs.dat: expected {expected} at byte {offset}")]
    DatSyntax {
        offset: usize,
        expected: &'static str,
    },
    #[error("vfs.dat: {field} = {value} exceeds the format's limit {max}")]
    DatCountTooLarge {
        field: &'static str,
        value: u64,
        max: u32,
    },
    #[error("vfs.bin is {actual} bytes; vfs.dat's counts require {expected}")]
    BinSize { expected: u64, actual: usize },
    #[error("vfs.bin entry {entry}: name offset {offset:#x} is past the {size}-byte names block")]
    NameOffsetOutOfRange { entry: u16, offset: u32, size: u32 },
    #[error("vfs.bin entry {entry}: name at {offset:#x} has no terminating NUL")]
    NameNotTerminated { entry: u16, offset: u32 },
    #[error("vfs.bin entry {entry}: name at {offset:#x} is not UTF-8")]
    NameNotUtf8 { entry: u16, offset: u32 },
    #[error("vfs.bin entry {entry}: name is {len} bytes (limit {MAX_PATH_LEN})")]
    NameTooLong { entry: u16, len: usize },
    #[error("vfs.bin entry {entry}: full path is {len} bytes (limit {MAX_PATH_LEN})")]
    PathTooLong { entry: u16, len: usize },
    #[error("vfs.bin entry {entry:?}: {field} {value} is out of range ({count} entries)")]
    EntryIndexOutOfRange {
        entry: Option<u16>,
        field: &'static str,
        value: u16,
        count: u32,
    },
    #[error("vfs.bin entry {entry} is reached twice from the root")]
    EntryReachedTwice { entry: u16 },
    #[error("vfs.bin entry {entry}: word index {word} is out of range ({count} words)")]
    WordIndexOutOfRange { entry: u16, word: u16, count: u32 },
    #[error("{name} not found in the ROM's file system")]
    MissingRomFile { name: &'static str },
    #[error("no such file or directory: {path:?}")]
    NotFound { path: String },
    #[error("{path:?} is a directory")]
    IsDirectory { path: String },
    #[error("{path:?} is not a directory")]
    NotADirectory { path: String },
    #[error("{path}: {source}")]
    Zip {
        path: String,
        #[source]
        source: ZipError,
    },
    #[error("vfs.zip: {0}")]
    Archive(#[from] ZipError),
}

/// Compression method of a file in the zip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Stored,
    Deflate,
    Other(u16),
}

impl Method {
    pub fn from_raw(raw: u16) -> Self {
        match raw {
            0 => Self::Stored,
            8 => Self::Deflate,
            m => Self::Other(m),
        }
    }

    pub fn name(&self) -> Cow<'static, str> {
        match self {
            Self::Stored => "stored".into(),
            Self::Deflate => "deflate".into(),
            Self::Other(m) => format!("method {m}").into(),
        }
    }
}

/// Everything known about one VFS file without decompressing it.
#[derive(Debug, Clone)]
pub struct FileInfo<'a> {
    pub node: NodeId,
    /// Index path (lower case), `/`-separated.
    pub path: String,
    /// Index into `entryWords` (= position of the record in the central directory, on the ROM).
    pub word_index: u16,
    /// The central record the index points at.
    pub record: CentralRecord<'a>,
    /// Its local header and data.
    pub local: LocalEntry,
}

impl FileInfo<'_> {
    /// The zip's own (mixed-case) name.
    pub fn zip_name(&self) -> Cow<'_, str> {
        self.record.name_str()
    }

    pub fn method(&self) -> Method {
        Method::from_raw(self.record.method)
    }

    pub fn compressed_size(&self) -> u32 {
        self.record.compressed_size
    }

    pub fn uncompressed_size(&self) -> u32 {
        self.record.uncompressed_size
    }

    pub fn crc32(&self) -> u32 {
        self.record.crc32
    }
}

/// One entry of a directory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub node: NodeId,
    pub name: String,
    pub kind: NodeKind,
}

/// The game's file system: the index plus the zip it points into.
#[derive(Debug, Clone)]
pub struct Vfs<'a> {
    index: Cow<'a, VfsIndex>,
    zip: ZipArchive<'a>,
}

impl<'a> Vfs<'a> {
    /// Builds the VFS from the three files' bytes (`FileSystem::openZip`).
    pub fn new(dat: &[u8], bin: &[u8], zip: &'a [u8]) -> Result<Self, VfsError> {
        let dat = VfsDat::parse(dat)?;
        let index = VfsIndex::parse(bin, dat)?;
        let zip = ZipArchive::parse(zip)?;
        Ok(Self {
            index: Cow::Owned(index),
            zip,
        })
    }

    /// Re-attaches a parsed index to its zip without parsing anything (see [`ZipArchive::with_layout`]).
    ///
    /// Both must come from the same VFS, and nothing here re-checks that. Like the game, a read does not compare
    /// the central record's name with the index path, so a mismatched index and zip can return **another
    /// file's** valid contents (with a passing CRC-32). Every access stays bounds-checked.
    pub fn from_parts(index: &'a VfsIndex, zip: ZipArchive<'a>) -> Self {
        Self {
            index: Cow::Borrowed(index),
            zip,
        }
    }

    /// The parsed index, owned (no copy if this `Vfs` was parsed rather than re-attached).
    pub fn into_index(self) -> VfsIndex {
        self.index.into_owned()
    }

    /// Builds the VFS from `vfs.dat`, `vfs.bin` and `vfs.zip` in the root of the ROM's NitroFS.
    pub fn from_rom(rom: &Rom<'a>) -> Result<Self, VfsError> {
        let get = |name: &'static str| rom.file(name).ok_or(VfsError::MissingRomFile { name });
        Self::new(get(VFS_DAT)?, get(VFS_BIN)?, get(VFS_ZIP)?)
    }

    pub fn index(&self) -> &VfsIndex {
        &self.index
    }

    pub fn zip(&self) -> &ZipArchive<'a> {
        &self.zip
    }

    /// The game's lookup (see [`VfsIndex::find`]): file or directory.
    pub fn find(&self, path: &str) -> Option<NodeId> {
        self.index.find(path)
    }

    /// Reachable files, in entry order.
    pub fn files(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.index.files()
    }

    /// Lists a directory. `""` and `"/"` are the root; otherwise the path goes through the game's lookup.
    pub fn list(&self, dir: &str) -> Result<Vec<DirEntry>, VfsError> {
        let node = if dir.is_empty() || dir == "/" || dir == "\\" {
            None
        } else {
            let id = self.find(dir).ok_or_else(|| VfsError::NotFound {
                path: dir.to_owned(),
            })?;
            if !self.index.is_dir(id) {
                return Err(VfsError::NotADirectory {
                    path: dir.to_owned(),
                });
            }
            Some(id)
        };
        Ok(self
            .index
            .children(node)
            .filter_map(|c| {
                Some(DirEntry {
                    node: c,
                    name: self.index.name(c).to_owned(),
                    kind: self.index.kind(c)?,
                })
            })
            .collect())
    }

    /// File info: index path, central record and local header (no decompression).
    pub fn file_info(&self, node: NodeId) -> Result<FileInfo<'a>, VfsError> {
        let path = self.index.path(node);
        let word_index = match self.index.kind(node) {
            Some(NodeKind::File { word }) => word,
            Some(NodeKind::Dir) => return Err(VfsError::IsDirectory { path }),
            None => {
                return Err(VfsError::NotFound {
                    path: format!("#{}", node.0),
                });
            }
        };
        let word = self
            .index
            .words()
            .get(usize::from(word_index))
            .copied()
            .ok_or(VfsError::NotFound { path: path.clone() })?;
        let zip_err = |path: &str| {
            let path = path.to_owned();
            move |source| VfsError::Zip { path, source }
        };
        let record = self.zip.central_record(word).map_err(zip_err(&path))?;
        let local = self.zip.local_entry(&record).map_err(zip_err(&path))?;
        Ok(FileInfo {
            node,
            path,
            word_index,
            record,
            local,
        })
    }

    /// Reads a file: borrowed when stored, decompressed when deflated; sizes and CRC-32 checked.
    pub fn read(&self, node: NodeId) -> Result<Cow<'a, [u8]>, VfsError> {
        let info = self.file_info(node)?;
        self.zip.read(&info.record).map_err(|source| VfsError::Zip {
            path: info.path,
            source,
        })
    }

    /// Finds `path` with the game's lookup and reads it.
    pub fn read_path(&self, path: &str) -> Result<Cow<'a, [u8]>, VfsError> {
        let node = self.find(path).ok_or_else(|| VfsError::NotFound {
            path: path.to_owned(),
        })?;
        self.read(node)
    }
}
