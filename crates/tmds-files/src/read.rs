//! Files of a limited size.

use std::io::Read as _;
use std::path::Path;

/// Why a file was not read. It names what it was to be, not its path.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("reading {what}: {error}")]
    Io { what: String, error: std::io::Error },
    #[error("{what} has {len} bytes, more than the {max} it can have")]
    TooLong { what: String, len: u64, max: usize },
}

/// Reads a file of at most `max` bytes. `what` names it in errors.
///
/// # Errors
/// [`ReadError`].
pub fn read(path: &Path, what: &str, max: usize) -> Result<Vec<u8>, ReadError> {
    let fail = |error| ReadError::Io {
        what: what.to_owned(),
        error,
    };
    let too_long = |len| ReadError::TooLong {
        what: what.to_owned(),
        len,
        max,
    };
    let file = std::fs::File::open(path).map_err(fail)?;
    let len = file.metadata().map_err(fail)?.len();
    if len > max as u64 {
        return Err(too_long(len));
    }
    let mut out = Vec::new();
    // The file can have grown since.
    file.take(max as u64 + 1)
        .read_to_end(&mut out)
        .map_err(fail)?;
    if out.len() > max {
        return Err(too_long(out.len() as u64));
    }
    Ok(out)
}
