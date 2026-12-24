//! The seam between the app and whatever provides files to browse.
//!
//! The UI only talks to [`DataSource`]. There are two implementations:
//! - [`crate::rom_source::RomSource`] (tmds-core): the supported ROM, as its NitroFS files
//!   (`rom/...`) plus the game's `vfs.zip` files (`vfs/...`);
//! - [`LoadedFile`]: a single file of the game (a model, a script) that the user picked or dropped, shown as one entry.
//!
//! `intake::sort` tells what a finished load is (a save is neither); either is handed to
//! [`crate::app::TmdsApp`] as a `Box<dyn DataSource>`.
//!
//! Contract for implementations:
//! - [`DataSource::entries`] is computed once (when the source is built), not per call: the UI
//!   calls it every frame.
//! - Entry paths use `/` as the separator and no leading `/`. Directories are implied by the
//!   paths; the UI builds the tree itself.
//! - [`DataSource::read`] may borrow (zero-copy slice of a ROM) or allocate (inflated zip
//!   member). The UI calls it once per selection and keeps the result, so it may be slow-ish.
//! - Nothing panics on bad input: failures come back as [`DataSourceError`].

use std::borrow::Cow;
use std::cell::OnceCell;
use std::fmt;
use std::rc::Rc;

use tmds_models::open::{Opened, Opening, open};

/// One file the source can provide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `/`-separated path, no leading `/`.
    pub path: String,
    /// Size in bytes of what [`DataSource::read`] returns for this path.
    pub size: u64,
}

/// Why a read failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataSourceError {
    /// No entry has this path.
    NotFound(String),
    /// The entry exists but could not be produced (corrupt data, unsupported method, ...).
    Read { path: String, reason: String },
}

impl fmt::Display for DataSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "no such entry: {path}"),
            Self::Read { path, reason } => write!(f, "cannot read {path}: {reason}"),
        }
    }
}

impl std::error::Error for DataSourceError {}

/// A browsable set of files.
pub trait DataSource {
    /// Short label for the whole source (file name of the ROM, ...).
    fn label(&self) -> &str;

    /// Every entry, in display order.
    fn entries(&self) -> &[Entry];

    /// Key/value lines shown in the info panel for one entry (sizes, hashes, compression...).
    /// Unknown paths give an empty list.
    fn info(&self, path: &str) -> Vec<(String, String)>;

    /// The bytes of one entry.
    fn read(&self, path: &str) -> Result<Cow<'_, [u8]>, DataSourceError>;

    /// The 3D model that the source is, if it is a `.glb`: opened already, as that can take a second.
    fn model(&self) -> Option<Rc<Opened>> {
        None
    }
}

/// The picked or dropped file itself, as a one-entry source.
pub struct LoadedFile {
    name: String,
    sha1_hex: Box<str>,
    bytes: Vec<u8>,
    entries: Vec<Entry>,
    model: OnceCell<Box<Result<Rc<Opened>, String>>>,
}

impl LoadedFile {
    /// `sha1_hex` must be the SHA-1 of exactly `bytes` (computed by the loader in slices so the UI
    /// stays live). `RomSource::try_new` identifies the ROM by it, without hashing again.
    pub fn new(name: String, bytes: Vec<u8>, sha1_hex: String) -> Self {
        let entries = vec![Entry {
            path: name.clone(),
            size: bytes.len() as u64,
        }];
        Self {
            name,
            sha1_hex: sha1_hex.into(),
            bytes,
            entries,
            model: OnceCell::new(),
        }
    }

    /// Whether it begins like a 3D model as a `.glb`.
    pub fn is_model(bytes: &[u8]) -> bool {
        bytes.starts_with(b"glTF")
    }

    /// The 3D model in it, or why it can't be opened. `None`: it is none. The first call does the work.
    pub fn open_model(&self) -> Option<&Result<Rc<Opened>, String>> {
        let all = || {
            let opened = open(&self.bytes, &Opening::default());
            Box::new(opened.map(Rc::new).map_err(|e| e.to_string()))
        };
        Self::is_model(&self.bytes).then(|| &**self.model.get_or_init(all))
    }

    pub fn sha1_hex(&self) -> &str {
        &self.sha1_hex
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// `(name, bytes, sha1_hex)`, for sources built on top of the loaded file.
    pub fn into_parts(self) -> (String, Vec<u8>, String) {
        (self.name, self.bytes, self.sha1_hex.into())
    }
}

impl DataSource for LoadedFile {
    fn label(&self) -> &str {
        &self.name
    }

    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn info(&self, path: &str) -> Vec<(String, String)> {
        if path != self.name {
            return Vec::new();
        }
        let len = self.bytes.len();
        vec![
            ("Name".to_owned(), self.name.clone()),
            (
                "Size".to_owned(),
                format!("{len} bytes (0x{len:X}, {})", human_size(len as u64)),
            ),
            ("SHA-1".to_owned(), self.sha1_hex.to_string()),
        ]
    }

    fn read(&self, path: &str) -> Result<Cow<'_, [u8]>, DataSourceError> {
        if path == self.name {
            Ok(Cow::Borrowed(&self.bytes))
        } else {
            Err(DataSourceError::NotFound(path.to_owned()))
        }
    }
    fn model(&self) -> Option<Rc<Opened>> {
        self.open_model()?.as_ref().ok().cloned()
    }
}

/// `1536` -> `"1.5 KiB"`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_file_is_one_entry() {
        let f = LoadedFile::new("a.bin".into(), vec![1, 2, 3], "x".into());
        assert_eq!(f.entries().len(), 1);
        assert_eq!(f.entries()[0].path, "a.bin");
        assert_eq!(f.entries()[0].size, 3);
        assert_eq!(f.read("a.bin").as_deref(), Ok(&[1u8, 2, 3][..]));
        assert_eq!(
            f.read("b.bin"),
            Err(DataSourceError::NotFound("b.bin".into()))
        );
        assert!(f.info("b.bin").is_empty());
        assert_eq!(f.info("a.bin").len(), 3);
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1536), "1.5 KiB");
        assert_eq!(human_size(32 * 1024 * 1024), "32.0 MiB");
    }
}
