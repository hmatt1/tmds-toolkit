//! A track's header (`TrackInfo`, `src/io/save_tables.h`) as the track and the save references give it.

use std::fmt;

/// `TmdsTrackInfo` in `cpp/track_info_abi.h`. The names are personal in a real save: `Debug` leaves them out, so that a failed test
/// does not print them.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct GameTrackInfo {
    /// Twelve bytes each, whatever they hold.
    pub track_name: [u8; 12],
    pub author_name: [u8; 12],
    pub lap_count: i32,
    pub is_platform: i32,
    pub author_retries: i32,
    pub piece_count: i32,
    pub environment: i32,
    pub time_of_day: i32,
    pub difficulty: i32,
    /// Year, month, day, hour, minute, second.
    pub date: [i32; 6],
    /// Author, gold, silver, bronze.
    pub times: [i32; 4],
    /// Gold, silver, bronze.
    pub retries: [i32; 3],
}

impl fmt::Debug for GameTrackInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GameTrackInfo")
            .field("lap_count", &self.lap_count)
            .field("is_platform", &self.is_platform)
            .field("author_retries", &self.author_retries)
            .field("piece_count", &self.piece_count)
            .field("environment", &self.environment)
            .field("time_of_day", &self.time_of_day)
            .field("difficulty", &self.difficulty)
            .field("times", &self.times)
            .field("retries", &self.retries)
            .finish_non_exhaustive()
    }
}
