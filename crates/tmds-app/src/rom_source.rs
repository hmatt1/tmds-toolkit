//! A [`DataSource`] backed by tmds-core: the ROM's own file system (`rom/...`) and the game's VFS
//! (`vfs/...`, the files inside `vfs.zip`).
//!
//! `Rom` and `Vfs` borrow the ROM's bytes. This source owns the bytes and, next to them, the
//! lifetime-free results of parsing once when it is built: the ROM layout (header, NitroFS and
//! overlay tables), the VFS index, and `vfs.zip`'s file ID and end-of-central-directory record.
//! Each `read`/`info` re-attaches them to the bytes as borrowed views (`Rom::with_layout`,
//! `ZipArchive::with_layout`, `Vfs::from_parts`), which parses nothing. No self-referential structs.
//!
//! Identification compares the SHA-1 that this app's loader computed over these same bytes (in time
//! slices) with the supported ROM's, so building the source does not hash the 32 MiB a second time.
//! The trust is local to the app: only the loader creates a [`LoadedFile`] with a digest.
//! tmds-core itself has no function that accepts a caller's digest.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use tmds_core::rom::{Rom, RomLayout, SUPPORTED_SHA1_HEX, SUPPORTED_SIZE, unsupported_error};
use tmds_core::vfs::{NodeId, VFS_ZIP, Vfs, VfsIndex, ZipArchive, ZipLayout};

use crate::data_source::{DataSource, DataSourceError, Entry, LoadedFile, human_size};
use crate::library::rules::GAME_NAME;

const ROM_PREFIX: &str = "rom/";
const VFS_PREFIX: &str = "vfs/";

/// Everything parsed once when the source is built (no borrows).
struct Parsed {
    entries: Vec<Entry>,
    targets: HashMap<String, Target>,
    title: String,
    layout: RomLayout,
    index: VfsIndex,
    zip_file: u16,
    zip_layout: ZipLayout,
}

/// What an entry path stands for.
#[derive(Clone, Copy, Debug)]
enum Target {
    /// A NitroFS file, by file ID.
    Fs(u16),
    Arm9,
    Arm7,
    /// A file inside `vfs.zip`.
    Vfs(NodeId),
}

pub struct RomSource {
    sha1_hex: String,
    entries: Vec<Entry>,
    targets: HashMap<String, Target>,
    title: String,
    files: Arc<GameFiles>,
}

/// The game's bytes and how they are laid out: all that it takes to read a file of it. There is one of it, whoever holds it.
pub struct GameFiles {
    bytes: Vec<u8>,
    layout: RomLayout,
    index: VfsIndex,
    /// NitroFS file ID of `vfs.zip`.
    zip_file: u16,
    zip_layout: ZipLayout,
}

impl GameFiles {
    /// The ROM view over the bytes (no parsing).
    fn rom(&self) -> Result<Rom<'_>, String> {
        Rom::with_layout(&self.bytes, &self.layout)
            .ok_or_else(|| "the ROM's layout does not match its bytes".to_owned())
    }

    /// The VFS view over the bytes (no parsing).
    fn vfs(&self) -> Result<Vfs<'_>, String> {
        let rom = self.rom()?;
        let zip = rom
            .file_by_id(self.zip_file)
            .and_then(|bytes| ZipArchive::with_layout(bytes, &self.zip_layout))
            .ok_or_else(|| format!("{VFS_ZIP} does not match its parsed layout"))?;
        Ok(Vfs::from_parts(&self.index, zip))
    }

    /// A file inside `vfs.zip` by its path in the game.
    ///
    /// # Errors
    /// There is none, or it cannot be read.
    pub fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        let bytes = self.vfs()?.read_path(path).map(Vec::from);
        bytes.map_err(|e| e.to_string())
    }
}

impl RomSource {
    /// Builds the source if `file` is the supported ROM; otherwise gives the file back with the reason.
    ///
    /// The identity check is `tmds_core::rom::identify`'s rule (SHA-1 and size), applied to the digest
    /// the loader computed over exactly `file.bytes()` ([`LoadedFile::sha1_hex`]), so nothing is
    /// hashed again here and a non-ROM is refused at once.
    pub fn try_new(file: LoadedFile) -> Result<Self, (LoadedFile, String)> {
        let built = Self::parse(file.bytes(), file.sha1_hex());
        match built {
            Ok(p) => {
                // Its file can be called anything, also something personal. The game has a name.
                let (_, bytes, sha1_hex) = file.into_parts();
                Ok(Self {
                    sha1_hex,
                    entries: p.entries,
                    targets: p.targets,
                    title: p.title,
                    files: Arc::new(GameFiles {
                        bytes,
                        layout: p.layout,
                        index: p.index,
                        zip_file: p.zip_file,
                        zip_layout: p.zip_layout,
                    }),
                })
            }
            Err(reason) => Err((file, reason)),
        }
    }

    fn parse(bytes: &[u8], sha1_hex: &str) -> Result<Parsed, String> {
        // Same rule as tmds_core::rom::identify, on the loader's digest of exactly these bytes.
        if !(sha1_hex.eq_ignore_ascii_case(SUPPORTED_SHA1_HEX) && bytes.len() == SUPPORTED_SIZE) {
            return Err(unsupported_error(bytes, sha1_hex).to_string());
        }
        let rom = Rom::parse_unverified(bytes).map_err(|e| e.to_string())?;
        let zip_file = rom
            .fs()
            .find(VFS_ZIP)
            .ok_or_else(|| format!("the game's file system: {VFS_ZIP} is missing"))?;
        let vfs = Vfs::from_rom(&rom).map_err(|e| format!("the game's file system: {e}"))?;

        let mut entries = Vec::new();
        let mut targets = HashMap::new();
        let mut add = |path: String, size: u64, target: Target| {
            targets.insert(path.clone(), target);
            entries.push(Entry { path, size });
        };

        if let Some(arm9) = rom.arm9() {
            add(
                format!("{ROM_PREFIX}arm9.bin"),
                arm9.len() as u64,
                Target::Arm9,
            );
        }
        if let Some(arm7) = rom.arm7() {
            add(
                format!("{ROM_PREFIX}arm7.bin"),
                arm7.len() as u64,
                Target::Arm7,
            );
        }
        for f in rom.files() {
            let size = rom.file_by_id(f.id).map_or(0, |b| b.len() as u64);
            add(format!("{ROM_PREFIX}{}", f.path), size, Target::Fs(f.id));
        }
        for node in vfs.files() {
            let info = vfs
                .file_info(node)
                .map_err(|e| format!("the game's file system: {e}"))?;
            add(
                format!("{VFS_PREFIX}{}", info.zip_name()),
                u64::from(info.uncompressed_size()),
                Target::Vfs(node),
            );
        }
        let title = rom.header().title_str();
        let zip_layout = vfs.zip().layout();
        Ok(Parsed {
            entries,
            targets,
            title,
            index: vfs.into_index(),
            layout: rom.into_layout(),
            zip_file,
            zip_layout,
        })
    }

    /// The whole file.
    pub fn bytes(&self) -> &[u8] {
        &self.files.bytes
    }

    /// For whoever has to read files of the game later, wherever that is.
    pub fn files(&self) -> Arc<GameFiles> {
        Arc::clone(&self.files)
    }

    pub fn summary(&self) -> String {
        format!(
            "{} — {} ROM files, {} game files",
            self.title,
            self.entries
                .iter()
                .filter(|e| e.path.starts_with(ROM_PREFIX))
                .count(),
            self.entries
                .iter()
                .filter(|e| e.path.starts_with(VFS_PREFIX))
                .count()
        )
    }

    /// Runs `f` with the ROM and VFS views (no parsing), for readers that need both (the block catalog reads
    /// overlay 2 and the VFS's Lua chunks).
    pub fn with_views<T>(&self, f: impl FnOnce(&Rom<'_>, &Vfs<'_>) -> T) -> Result<T, String> {
        let rom = self.rom()?;
        let vfs = self.vfs()?;
        Ok(f(&rom, &vfs))
    }

    fn rom(&self) -> Result<Rom<'_>, String> {
        self.files.rom()
    }

    fn vfs(&self) -> Result<Vfs<'_>, String> {
        self.files.vfs()
    }
}

impl DataSource for RomSource {
    fn label(&self) -> &str {
        GAME_NAME
    }

    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn info(&self, path: &str) -> Vec<(String, String)> {
        let Some(&target) = self.targets.get(path) else {
            return Vec::new();
        };
        let size = |n: u64| format!("{n} bytes (0x{n:X}, {})", human_size(n));
        let mut lines = vec![("Path".to_owned(), path.to_owned())];
        let Ok(rom) = self.rom() else {
            return lines;
        };
        match target {
            Target::Arm9 | Target::Arm7 => {
                let bin = if matches!(target, Target::Arm9) {
                    &rom.header().arm9
                } else {
                    &rom.header().arm7
                };
                let region = bin.region();
                lines.push((
                    "Kind".to_owned(),
                    "Program binary (from the ROM header)".to_owned(),
                ));
                lines.push(("ROM offset".to_owned(), format!("0x{:X}", region.offset)));
                lines.push(("Size".to_owned(), size(u64::from(region.size))));
            }
            Target::Fs(id) => {
                lines.push(("Kind".to_owned(), "ROM file system (NitroFS)".to_owned()));
                lines.push(("File ID".to_owned(), id.to_string()));
                if let Some(b) = rom.file_by_id(id) {
                    lines.push(("Size".to_owned(), size(b.len() as u64)));
                }
            }
            Target::Vfs(node) => {
                lines.push((
                    "Kind".to_owned(),
                    "Game file system (vfs.zip, via vfs.bin)".to_owned(),
                ));
                match self
                    .vfs()
                    .and_then(|v| v.file_info(node).map_err(|e| e.to_string()))
                {
                    Ok(info) => {
                        lines.push(("Game path".to_owned(), info.path.clone()));
                        lines.push(("Index word".to_owned(), info.word_index.to_string()));
                        lines.push(("Compression".to_owned(), info.method().name().into_owned()));
                        lines.push(("Size".to_owned(), size(u64::from(info.uncompressed_size()))));
                        lines.push((
                            "Compressed".to_owned(),
                            size(u64::from(info.compressed_size())),
                        ));
                        lines.push(("CRC-32".to_owned(), format!("{:08X}", info.crc32())));
                    }
                    Err(e) => lines.push(("Error".to_owned(), e)),
                }
            }
        }
        lines.push(("ROM SHA-1".to_owned(), self.sha1_hex.clone()));
        lines
    }

    fn read(&self, path: &str) -> Result<Cow<'_, [u8]>, DataSourceError> {
        let target = *self
            .targets
            .get(path)
            .ok_or_else(|| DataSourceError::NotFound(path.to_owned()))?;
        let fail = |reason: String| DataSourceError::Read {
            path: path.to_owned(),
            reason,
        };
        let missing = || fail("missing from the ROM".to_owned());
        match target {
            Target::Arm9 => self
                .rom()
                .map_err(fail)?
                .arm9()
                .map(Cow::Borrowed)
                .ok_or_else(missing),
            Target::Arm7 => self
                .rom()
                .map_err(fail)?
                .arm7()
                .map(Cow::Borrowed)
                .ok_or_else(missing),
            Target::Fs(id) => self
                .rom()
                .map_err(fail)?
                .file_by_id(id)
                .map(Cow::Borrowed)
                .ok_or_else(missing),
            Target::Vfs(node) => self
                .vfs()
                .map_err(fail)?
                .read(node)
                .map_err(|e| fail(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_rom_is_given_back() {
        let file = LoadedFile::new("x.bin".into(), vec![0; 64], "00".into());
        let Err((back, reason)) = RomSource::try_new(file) else {
            panic!("a 64-byte file must not open as a ROM");
        };
        assert_eq!(back.label(), "x.bin");
        assert!(!reason.is_empty());
    }

    #[test]
    fn identity_check_uses_the_loaders_digest_and_the_size() {
        // The supported digest alone is not enough: the size must be the supported ROM's too
        // (the same rule as `tmds_core::rom::identify`).
        let file = LoadedFile::new(
            "x.bin".into(),
            vec![0; 64],
            tmds_core::rom::SUPPORTED_SHA1_HEX.to_owned(),
        );
        let Err((_, reason)) = RomSource::try_new(file) else {
            panic!("a 64-byte file must not open as a ROM");
        };
        assert!(reason.contains("unsupported ROM"), "{reason}");
    }

    /// Needs the ROM; fails (never passes) without it.
    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn rom_source_lists_and_reads_everything() {
        let path = std::env::var("TMDS_ROM").expect("TMDS_ROM is not set");
        let bytes = std::fs::read(&path).expect("reading TMDS_ROM");
        let sha1 = tmds_core::rom::sha1_hex(&bytes);
        let start = std::time::Instant::now();
        let src = RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1))
            .map_err(|(_, reason)| reason)
            .expect("the supported ROM opens");
        eprintln!("RomSource::try_new: {:?}", start.elapsed());

        let rom_files = src
            .entries()
            .iter()
            .filter(|e| e.path.starts_with(ROM_PREFIX))
            .count();
        let vfs_files = src
            .entries()
            .iter()
            .filter(|e| e.path.starts_with(VFS_PREFIX))
            .count();
        assert_eq!(vfs_files, 3457, "game files");
        assert_eq!(rom_files, 2 + 9, "arm9 + arm7 + NitroFS files");

        // Every entry reads, with the size the listing promised, and has info lines.
        let start = std::time::Instant::now();
        for e in src.entries() {
            let data = src
                .read(&e.path)
                .unwrap_or_else(|err| panic!("{}: {err}", e.path));
            assert_eq!(data.len() as u64, e.size, "{}", e.path);
            assert!(src.info(&e.path).len() > 2, "{}", e.path);
        }
        eprintln!(
            "read + info of {} entries: {:?}",
            src.entries().len(),
            start.elapsed()
        );
        assert!(matches!(
            src.read("vfs/nope"),
            Err(DataSourceError::NotFound(_))
        ));
    }
}
