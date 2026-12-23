//! M8 reference: the game's own save writer and loader, host-built from the decompilation (see `docs/oracle.md`, "M8"). Packed
//! tracks are read and written by [`crate::tracks`].
//!
//! [`SaveGame`] is a session (it holds the one lock around game code while it lives) with one save chip of 64 KiB:
//!
//! - [`SaveGame::chip`] puts one in; [`SaveGame::read_chip`] reads it, and which bytes the game has written;
//!   [`SaveGame::power`] lets the power fail after so many more bytes;
//! - [`SaveGame::load`]: `SaveTables::load` and `SavedTracks::loadHeaders`, as at the game's start, with the repairs they make;
//! - [`SaveGame::store`], [`SaveGame::delete`], [`SaveGame::save`]: `storeTrack`, `deleteTrack`, `writeTrack`, `SaveTables::save`;
//! - [`SaveGame::track`]: `readTrack` and `getInfo`;
//! - [`SaveGame::probe`]: each table's own `load` and both copies of each track (`readCopy`), one by one, without changing anything;
//! - [`SaveGame::register`]: the check value's register; [`game_parse_info`]: `SavedTracks::parseInfo`; [`game_author_run`]:
//!   `TrackInfo::setAuthorTime`, `setAuthorRetries`, `isValidated`.
//!
//! The game reads as many bytes as the list of tracks says into a buffer of [`TRACK_BUFFER`]. A list that is good and says more is
//! refused ([`OracleError::SavesRejected`]).
//!
//! # Privacy
//! Saves hold personal data. No error and no `Debug` here has a byte of one. Tests use invented names and do not print bytes.

use std::fmt;

use crate::error::OracleError;
pub use crate::track_info::GameTrackInfo;

/// The size of the chip.
pub const CHIP_SIZE: usize = 0x10000;
/// Bytes of the game's buffer for one track (`SavedTracks::trackBuffer`).
pub const TRACK_BUFFER: usize = 0x21C;
/// Bytes of a packed track's header, the last one shared with the first piece.
pub const HEADER_BYTES: usize = 52;

fn rejected(why: impl Into<String>) -> OracleError {
    OracleError::SavesRejected(why.into())
}

/// One of the ten tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameTable {
    pub offset: usize,
    pub size: usize,
    /// The check value is right.
    pub good: bool,
    /// Markers met, and how many of them were right.
    pub markers: u32,
    pub good_markers: u32,
}

/// `readCopy`'s verdict on one copy of a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameCopy {
    Good,
    /// Its check value is wrong (error 3).
    Bad,
    /// The chip gave too few bytes (error 2).
    Unreadable,
}

/// Both copies of a used slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameSlot {
    pub size: usize,
    pub copies: [GameCopy; 2],
    /// Both hold the same bytes, right or wrong.
    pub same: bool,
    /// Wrong markers in each.
    pub wrong_markers: [u32; 2],
}

/// What lies on the chip, table by table and slot by slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameProbe {
    pub tables: [GameTable; 10],
    /// The 60 slots, `None` for a free one; `None` at all when the list's check value is wrong.
    pub slots: Option<Vec<Option<GameSlot>>>,
}

/// What `SaveTables::load` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameLoad {
    /// Its result: 0 good, 2 unreadable, 3 damaged. Also 0 when it takes the chip for a new one.
    pub result: i32,
    /// All ten tables have their defaults and will be written.
    pub reset: bool,
}

/// The game's list of tracks in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameList {
    /// By slot, 0 for a free one.
    pub sizes: Vec<usize>,
    /// Offset and size of each table, as `SaveTables::load` found them.
    pub tables: [(usize, usize); 10],
    /// `savedCount`.
    pub count: usize,
}

/// A track as a race gets it.
#[derive(Clone, PartialEq, Eq)]
pub struct GameSavedTrack {
    /// Where the track of this number is.
    pub slot: usize,
    /// `readTrack`'s; `false`: neither copy is good, and the game has freed the slot.
    pub good: bool,
    /// The packed bytes.
    pub data: Vec<u8>,
    /// The header the lists show (`getInfo`).
    pub info: GameTrackInfo,
}

impl fmt::Debug for GameSavedTrack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GameSavedTrack")
            .field("slot", &self.slot)
            .field("good", &self.good)
            .field("len", &self.data.len())
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
fn header(bytes: &[u8]) -> Result<&[u8; HEADER_BYTES], OracleError> {
    bytes.first_chunk().ok_or_else(|| {
        rejected(format!(
            "{} bytes, fewer than a header's {HEADER_BYTES}",
            bytes.len()
        ))
    })
}

/// `SavedTracks::parseInfo`, the menus' reader of a packed track's header, on any bytes, at least [`HEADER_BYTES`].
pub fn game_parse_info(bytes: &[u8]) -> Result<GameTrackInfo, OracleError> {
    let bytes = header(bytes)?;
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        session::failed(crate::ffi::saves_parse_info(bytes))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = bytes;
        Err(OracleError::NotBuilt)
    }
}

/// A new `TrackInfo` after `setAuthorTime` and `setAuthorRetries`, and whether it `isValidated`.
pub fn game_author_run(
    platform: bool,
    time: i32,
    retries: u8,
) -> Result<(GameTrackInfo, bool), OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        session::failed(crate::ffi::saves_author_run(platform, time, retries))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = (platform, time, retries);
        Err(OracleError::NotBuilt)
    }
}

#[cfg(tmds_oracle_game)]
pub use session::SaveGame;
#[cfg(not(tmds_oracle_game))]
pub use stub::SaveGame;

#[cfg(not(tmds_oracle_game))]
mod stub {
    use super::*;
    use std::convert::Infallible;

    /// Not built: [`SaveGame::open`] always fails, so no value exists and the other methods cannot be reached.
    #[derive(Debug)]
    pub struct SaveGame {
        never: Infallible,
    }

    macro_rules! unreachable_methods {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
            impl SaveGame {
                $(pub fn $name(&mut self $(, _: $arg)*) -> Result<$ret, OracleError> {
                    match self.never {}
                })*
            }
        };
    }

    impl SaveGame {
        pub fn open() -> Result<Self, OracleError> {
            Err(OracleError::NotBuilt)
        }
        pub fn read_chip(&self) -> (Vec<u8>, Vec<bool>) {
            match self.never {}
        }
        pub fn power(&mut self, _: Option<u32>) -> usize {
            match self.never {}
        }
    }

    unreachable_methods! {
        chip(&[u8]) -> ();
        probe() -> GameProbe;
        load() -> GameLoad;
        list() -> GameList;
        fill(&[u8]) -> ();
        names(u8, &str, &str) -> ();
        store(usize, &[u8]) -> usize;
        delete(usize) -> ();
        save(bool) -> i32;
        track(usize) -> GameSavedTrack;
        register(&[u8], usize, usize) -> u32;
    }
}

#[cfg(tmds_oracle_game)]
mod session {
    use super::*;
    use crate::ffi::{self, UiFailure};
    use std::ffi::CString;
    use std::sync::MutexGuard;

    /// A session with the game's saves. Holds the lock; dropping it frees everything the game made.
    pub struct SaveGame {
        _guard: MutexGuard<'static, ()>,
    }

    pub(super) fn failed<T>(r: Result<T, UiFailure>) -> Result<T, OracleError> {
        r.map_err(|f| match f {
            UiFailure::Refused(why) => OracleError::SavesRejected(why),
            UiFailure::Fault(why) => OracleError::SavesFault(why),
        })
    }

    fn size(v: i32) -> usize {
        usize::try_from(v).unwrap_or(usize::MAX)
    }

    fn chip_bytes(bytes: &[u8]) -> Result<&[u8; CHIP_SIZE], OracleError> {
        bytes
            .try_into()
            .map_err(|_| rejected(format!("a chip of {} bytes", bytes.len())))
    }

    impl SaveGame {
        /// Takes the lock. The chip is all 0xFF, the game off.
        pub fn open() -> Result<Self, OracleError> {
            let guard = crate::lock::game();
            ffi::saves_chip(&[0xFF; CHIP_SIZE]);
            Ok(Self { _guard: guard })
        }

        /// Turns the game off and puts another chip in.
        pub fn chip(&mut self, bytes: &[u8]) -> Result<(), OracleError> {
            ffi::saves_chip(chip_bytes(bytes)?);
            Ok(())
        }

        /// The chip's bytes, and which of them the game has written since it was put in.
        pub fn read_chip(&self) -> (Vec<u8>, Vec<bool>) {
            let (bytes, touched) = ffi::saves_chip_read();
            (bytes, touched.iter().map(|t| *t != 0).collect())
        }

        /// The power fails after this many more bytes written: the rest is lost. `None`: it does not. Returns how many bytes the game
        /// asked to write since the last call.
        pub fn power(&mut self, left: Option<u32>) -> usize {
            let left = left.map_or(-1, |n| i32::try_from(n).unwrap_or(i32::MAX));
            size(ffi::saves_power(left))
        }

        /// Looks at the chip piece by piece. The game is off afterwards.
        pub fn probe(&mut self) -> Result<GameProbe, OracleError> {
            let p = failed(ffi::saves_probe())?;
            let tables = p.tables.map(|t| GameTable {
                offset: size(t.offset),
                size: size(t.size),
                good: t.good != 0,
                markers: t.markers as u32,
                good_markers: t.good_markers as u32,
            });
            let copy = |e: i32| match e {
                0 => GameCopy::Good,
                3 => GameCopy::Bad,
                _ => GameCopy::Unreadable,
            };
            let slots = p.slots.iter().map(|s| {
                (s.size != 0).then(|| GameSlot {
                    size: size(s.size),
                    copies: s.error.map(copy),
                    same: s.same != 0,
                    wrong_markers: s.wrong_markers.map(|n| n as u32),
                })
            });
            Ok(GameProbe {
                slots: tables[9].good.then(|| slots.collect()),
                tables,
            })
        }

        /// The game starts: `SaveTables::load`.
        pub fn load(&mut self) -> Result<GameLoad, OracleError> {
            let (result, reset) = failed(ffi::saves_load())?;
            Ok(GameLoad { result, reset })
        }

        pub fn list(&mut self) -> Result<GameList, OracleError> {
            let (sizes, tables, count) = failed(ffi::saves_state())?;
            Ok(GameList {
                sizes: sizes.iter().map(|s| size(*s)).collect(),
                tables: tables.map(|[at, len]| (size(at), size(len))),
                count: size(count),
            })
        }

        /// Contents for the profiles' nine tables: what their `load` makes of these bytes (a chip's size of them).
        pub fn fill(&mut self, bytes: &[u8]) -> Result<(), OracleError> {
            failed(ffi::saves_fill(chip_bytes(bytes)?))
        }

        /// A profile's name (0..=2), and one for all its hot-seat players: `profileSetName`, `profileSetHotSeatName`.
        pub fn names(&mut self, profile: u8, name: &str, player: &str) -> Result<(), OracleError> {
            let c = |s: &str| CString::new(s).map_err(|_| rejected("a NUL in a name"));
            failed(ffi::saves_names(profile.into(), &c(name)?, &c(player)?))
        }

        /// `storeTrack` for track number `n` (the game's own count, without the free slots); `n` = the number of tracks: a new one.
        /// The slot it goes to.
        pub fn store(&mut self, n: usize, packed: &[u8]) -> Result<usize, OracleError> {
            let n = i32::try_from(n).map_err(|_| rejected("no such track number"))?;
            failed(ffi::saves_store(n, packed)).map(size)
        }

        pub fn delete(&mut self, n: usize) -> Result<(), OracleError> {
            let n = i32::try_from(n).map_err(|_| rejected("no such track number"))?;
            failed(ffi::saves_delete(n))
        }

        /// The save screen's work, with or without a stored track: the game's result, 0 when all went well.
        pub fn save(&mut self, track: bool) -> Result<i32, OracleError> {
            failed(ffi::saves_save(track))
        }

        /// Track number `n`.
        pub fn track(&mut self, n: usize) -> Result<GameSavedTrack, OracleError> {
            let n = i32::try_from(n).map_err(|_| rejected("no such track number"))?;
            let t = failed(ffi::saves_track(n))?;
            Ok(GameSavedTrack {
                slot: size(t.slot),
                good: t.error == 0,
                data: t.data,
                info: t.info,
            })
        }

        /// The register after `bits` payload bits of a record at offset `at` of these bytes (a chip's size of them).
        pub fn register(
            &mut self,
            bytes: &[u8],
            at: usize,
            bits: usize,
        ) -> Result<u32, OracleError> {
            let int = |v: usize| i32::try_from(v).map_err(|_| rejected("no such place"));
            failed(ffi::saves_register(
                chip_bytes(bytes)?,
                int(at)?,
                int(bits)?,
            ))
        }
    }

    impl Drop for SaveGame {
        fn drop(&mut self) {
            ffi::saves_chip(&[0xFF; CHIP_SIZE]);
        }
    }
}

#[cfg(all(test, tmds_oracle_game))]
mod tests {
    use super::*;
    use crate::ffi::{self, UiFailure};

    /// The glue's own checks, called directly.
    #[test]
    fn the_glue_refuses_on_its_own() {
        let _g = crate::lock::game();
        ffi::saves_chip(&[0xFF; CHIP_SIZE]);
        fn refuses<T>(r: Result<T, UiFailure>, what: &str) {
            match r {
                Err(UiFailure::Refused(why)) => assert!(why.contains(what), "{why}"),
                Err(UiFailure::Fault(why)) => panic!("{what}: a fault: {why}"),
                Ok(_) => panic!("{what}: not refused"),
            }
        }
        let off = "no save is loaded";
        refuses(ffi::saves_state(), off);
        refuses(ffi::saves_fill(&[0; CHIP_SIZE]), off);
        refuses(ffi::saves_names(0, c"A", c"B"), off);
        refuses(ffi::saves_store(0, &[0; 52]), off);
        refuses(ffi::saves_delete(0), off);
        refuses(ffi::saves_save(true), off);
        refuses(ffi::saves_track(0), off);
        ffi::saves_load().unwrap();
        refuses(ffi::saves_names(3, c"A", c"B"), "no such profile");
        refuses(ffi::saves_store(-1, &[0; 52]), "no such track number");
        refuses(ffi::saves_store(1, &[0; 52]), "no such track number");
        refuses(ffi::saves_store(0, &[]), "or none");
        refuses(ffi::saves_store(0, &[0; TRACK_BUFFER + 1]), "larger");
        refuses(ffi::saves_delete(0), "no such track number");
        refuses(ffi::saves_track(0), "no such track number");
        let past = "past the end";
        refuses(ffi::saves_register(&[0; CHIP_SIZE], -1, 8), past);
        refuses(ffi::saves_register(&[0; CHIP_SIZE], 0x8001, 8), past);
        refuses(ffi::saves_register(&[0; CHIP_SIZE], 0, 8 * 0x8001), past);
        // The buffer's size is what this module says.
        assert!(ffi::saves_store(0, &[0; TRACK_BUFFER]).is_ok());
        ffi::saves_chip(&[0xFF; CHIP_SIZE]);
    }

    #[test]
    fn no_name_in_debug() {
        let info = GameTrackInfo {
            track_name: *b"INVENTEDONE\0",
            author_name: *b"INVENTEDTWO\0",
            ..GameTrackInfo::default()
        };
        let t = GameSavedTrack {
            slot: 0,
            good: true,
            data: b"INVENTEDTHREE".to_vec(),
            info,
        };
        let text = format!("{t:?}");
        assert!(!text.contains("INVENTED") && !text.contains("73"), "{text}");
    }
}
