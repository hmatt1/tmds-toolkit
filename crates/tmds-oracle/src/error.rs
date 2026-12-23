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
    /// The Lua oracle's input gate refused the chunk: running it could make the game's unchecked code read out of
    /// bounds, call a function, or not terminate (see `tmds_oracle::lua`). Says nothing about what the game does.
    LuaRejected(String),
    /// The game's Lua could not open its state or snapshot the globals (out of memory).
    LuaOpen(String),
    /// The game's `luaL_loadbuffer` failed (undump or header error, or a text chunk): Lua status and message.
    LuaLoad { status: i32, message: String },
    /// The game's `lua_pcall` of the chunk failed: Lua status and message.
    LuaRun { status: i32, message: String },
    /// Walking the globals failed, or what the walk produced is not what the glue promises.
    LuaWalk(String),
    /// The g3d oracle's input gate refused the model file: g3d's unchecked accessors could read outside it (see
    /// `tmds_oracle::g3d`). Says nothing about what the game does with it.
    G3dRejected(String),
    /// A g3d oracle call with an index or command the file does not have, or a g3d result of an unexpected shape.
    G3dIndex(String),
    /// An M3 oracle call with an argument the game's code cannot take (an index, rotation, language or part out of
    /// range, a call out of order), or a glue failure.
    M3Input(String),
    /// The `.hzc` oracle's input gate refused the file or name: the game's unchecked loader would misbehave on the
    /// host (see `tmds_oracle::m3::hzc`). Says nothing about what the game does with it.
    HzcRejected(String),
    /// The text-table oracle's input gate refused the files or the query (see `tmds_oracle::m3::strings`). Says
    /// nothing about what the game does with them.
    StringsRejected(String),
    /// The track oracle's input gate refused a file, a table or a call (see `tmds_oracle::tracks`). Says nothing about
    /// what the game does with it.
    TracksRejected(String),
    /// A guard in the track glue stopped the run: the game code went where the host cannot follow the DS (a cell outside
    /// the grid, a withheld or missing file, `pieces[255]` that could be an address), or threw.
    TracksFault(String),
    /// The car oracle's input gate refused a file or a call (see `tmds_oracle::cars`). Says nothing about what the game does
    /// with it.
    CarsRejected(String),
    /// A guard in the car glue stopped the call, or the game code reached something this oracle does not provide.
    CarsFault(String),
    /// The ghost oracle's input gate refused a file or a call (see `tmds_oracle::ghosts`). Says nothing about what the game does
    /// with it.
    GhostsRejected(String),
    /// A guard in the ghost glue stopped the call.
    GhostsFault(String),
    /// The input gate for texts, pictures and sounds refused a file or a call (see `tmds_oracle::ui`). Says nothing about what the
    /// game does with it.
    UiRejected(String),
    /// A guard in that glue stopped the call, or the game code reached something this oracle does not provide.
    UiFault(String),
    /// The save oracle refused a chip or a call (see `tmds_oracle::saves`). Says nothing about what the game does with it, and
    /// holds none of its bytes.
    SavesRejected(String),
    /// A guard in the save glue stopped the call.
    SavesFault(String),
    /// The race oracle refused a track or a call (see `tmds_oracle::sim`). Says nothing about what the game does with it.
    SimRejected(String),
    /// A guard in the race glue stopped the call.
    SimFault(String),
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
            Self::LuaRejected(why) => write!(f, "Lua chunk not run by the oracle: {why}"),
            Self::LuaOpen(why) => write!(f, "game Lua: opening the state failed: {why}"),
            Self::LuaLoad { status, message } => {
                write!(
                    f,
                    "game Lua: luaL_loadbuffer failed (status {status}): {message}"
                )
            }
            Self::LuaRun { status, message } => {
                write!(f, "game Lua: lua_pcall failed (status {status}): {message}")
            }
            Self::LuaWalk(why) => write!(f, "game Lua: walking the globals failed: {why}"),
            Self::G3dRejected(why) => write!(f, "model file not run by the g3d oracle: {why}"),
            Self::G3dIndex(why) => write!(f, "g3d oracle: {why}"),
            Self::M3Input(why) => write!(f, "M3 oracle: {why}"),
            Self::HzcRejected(why) => write!(f, ".hzc not run by the oracle: {why}"),
            Self::StringsRejected(why) => {
                write!(f, "text table input not run by the oracle: {why}")
            }
            Self::TracksRejected(why) => write!(f, "track input not run by the oracle: {why}"),
            Self::TracksFault(why) => write!(f, "track oracle: the run was stopped: {why}"),
            Self::CarsRejected(why) => write!(f, "car input not run by the oracle: {why}"),
            Self::CarsFault(why) => write!(f, "car oracle: the call was stopped: {why}"),
            Self::GhostsRejected(why) => write!(f, "ghost input not run by the oracle: {why}"),
            Self::GhostsFault(why) => write!(f, "ghost oracle: the call was stopped: {why}"),
            Self::UiRejected(why) => write!(
                f,
                "input not run by the text, picture and sound oracle: {why}"
            ),
            Self::UiFault(why) => write!(
                f,
                "text, picture and sound oracle: the call was stopped: {why}"
            ),
            Self::SavesRejected(why) => write!(f, "save input not run by the oracle: {why}"),
            Self::SavesFault(why) => write!(f, "save oracle: the call was stopped: {why}"),
            Self::SimRejected(why) => write!(f, "track not run by the race oracle: {why}"),
            Self::SimFault(why) => write!(f, "race oracle: the call was stopped: {why}"),
        }
    }
}

impl std::error::Error for OracleError {}
