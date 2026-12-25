//! The files a save comes in (`docs/formats/save.md` §5.1).

use super::{MAX_FILE_LEN, SaveError};
use crate::bytes::{slice, u32_at, usize_from};

/// The kind of file a save image came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// The bare image (melonDS, cartridge dumps, flash cartridges).
    Raw,
    /// DeSmuME's `.dsv`: the image with a footer.
    Desmume,
}

impl Container {
    pub fn name(self) -> &'static str {
        match self {
            Container::Raw => "raw",
            Container::Desmume => "DeSmuME",
        }
    }
}

const DESMUME_COOKIE: &[u8; 16] = b"|-DESMUME SAVE-|";
/// 82 characters of text, six u32, the cookie.
const DESMUME_FOOTER_LEN: usize = 122;
const DESMUME_NUMBERS: usize = 82;
const NOCASH_START: &[u8] = b"NocashGbaBackupMediaSavDataFile";
const ACTION_REPLAY_START: &[u8] = b"ARDS000000000001";

pub(super) struct Unwrapped<'a> {
    pub data: &'a [u8],
    pub container: Container,
    /// The file ends like a `.dsv`, but the footer does not belong to it. It is read as a raw file then.
    pub odd_footer: bool,
}

/// Takes the save out of its file. Decides by content; a file's name proves nothing.
pub(super) fn unwrap(file: &[u8]) -> Result<Unwrapped<'_>, SaveError> {
    if file.is_empty() {
        return Err(SaveError::NoBytes);
    }
    if file.len() > MAX_FILE_LEN {
        return Err(SaveError::TooLarge { len: file.len() });
    }
    if file.starts_with(NOCASH_START) {
        return Err(SaveError::NoCash);
    }
    if file.starts_with(ACTION_REPLAY_START) {
        return Err(SaveError::ActionReplay);
    }
    let mut odd_footer = false;
    if file.ends_with(DESMUME_COOKIE) {
        if let Some(data) = desmume_data(file) {
            return Ok(Unwrapped {
                data,
                container: Container::Desmume,
                odd_footer,
            });
        }
        odd_footer = true;
    }
    Ok(Unwrapped {
        data: file,
        container: Container::Raw,
        odd_footer,
    })
}

/// The footer of a file that has grown to the whole chip, as DeSmuME writes it when it has padded one (`BackupDevice::ensure`): the text, then the
/// size twice, its number for a 512 kbit EEPROM, two bytes of address, the size once more, version 0. The text is taken from the old footer.
pub(super) fn desmume_footer(old: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = old.iter().take(DESMUME_NUMBERS).copied().collect();
    let len = super::IMAGE_LEN as u32;
    for n in [len, len, 3, 2, len, 0] {
        out.extend(n.to_le_bytes());
    }
    out.extend(DESMUME_COOKIE);
    out
}

/// Whether an emulator or another program says in the file that it is a save, of whatever game.
pub(super) fn is_an_emulators(file: &[u8]) -> bool {
    file.starts_with(NOCASH_START)
        || file.starts_with(ACTION_REPLAY_START)
        || file.ends_with(DESMUME_COOKIE)
}

/// What is before the footer, if its version is 0 and its padded size is the size before it.
fn desmume_data(file: &[u8]) -> Option<&[u8]> {
    let len = file
        .len()
        .checked_sub(DESMUME_FOOTER_LEN)
        .filter(|&n| n > 0)?;
    let numbers = slice(file, len + DESMUME_NUMBERS, 24)?;
    let padded = usize_from(u32_at(numbers, 4)?);
    let version = u32_at(numbers, 20)?;
    (version == 0 && padded == len).then(|| slice(file, 0, len))?
}
