use std::fmt;

/// Why an oracle call could not run. A reference that cannot run is an error, never a "not found".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OracleError {
    /// The game code was not compiled: `TMDS_DECOMP_DIR` was not set when this crate was built.
    NotBuilt,
    /// `vfs.dat` did not parse as the game parses it (`"%d, %d, %d"`); `fields` is sscanf's result.
    BadVfsDat { fields: i32 },
    /// A count from `vfs.dat` is outside what the index format can address.
    CountOutOfRange {
        what: &'static str,
        value: i32,
        min: u32,
        max: u32,
    },
    /// `vfs.bin` is not exactly root + entries + words + names for the counts in `vfs.dat`.
    VfsBinLength { expected: usize, actual: usize },
    /// The index would make the game's unchecked code read out of bounds or loop forever.
    MalformedIndex(String),
    /// The path cannot be passed to the game's `find` (interior NUL, or longer than its 0x200-byte buffer).
    BadPath(String),
}

impl fmt::Display for OracleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotBuilt => write!(
                f,
                "the game-code oracle was not built: set TMDS_DECOMP_DIR to a decompilation checkout and rebuild"
            ),
            Self::BadVfsDat { fields } => {
                write!(
                    f,
                    "vfs.dat: expected three counts \"%d, %d, %d\", sscanf read {fields}"
                )
            }
            Self::CountOutOfRange {
                what,
                value,
                min,
                max,
            } => {
                write!(f, "vfs.dat: {what} = {value} is outside {min}..={max}")
            }
            Self::VfsBinLength { expected, actual } => {
                write!(
                    f,
                    "vfs.bin: expected {expected} bytes for the counts in vfs.dat, got {actual}"
                )
            }
            Self::MalformedIndex(why) => write!(f, "vfs.bin: {why}"),
            Self::BadPath(why) => write!(f, "path: {why}"),
        }
    }
}

impl std::error::Error for OracleError {}
