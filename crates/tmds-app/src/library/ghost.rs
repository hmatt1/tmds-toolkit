//! Ghost files in the library: what one is told by, what is said about it, and which races it fits (`docs/studio/library.md` 5.2). Only
//! the game's own part is read (`docs/formats/ghosts.md`); what lies behind it is kept with the file. Of our own block there, only what every
//! version of it has is looked at (`docs/formats/studio-ghost.md` 2.1). Pure.

use serde::{Deserialize, Serialize};
use tmds_core::ghosts::{Ghost, Medal, MedalGhost, StreamEnd, TICK, flags, load_ghost};
use tmds_core::tracks::{HUD_MAX_TIME, HudTime, TrackSource};
use tmds_core::vfs::Vfs;

/// Four times as much as the longest drive that anything of ours records (30 minutes).
const MAX_LEN: usize = 8 << 20;
/// The game stores laps and checkpoints of a track in a byte each.
const MAX_COUNT: u32 = 255;
/// A second: less is no drive.
const MIN_RECORDS: usize = 60;
/// Records in which the car does something. An empty record is a single 0, so a file full of zeros has as many as one likes.
const MIN_MOVES: usize = 30;
/// Raw. The game's map reaches from 0 to 640 u; the medal ghosts go from -47 to 656.
const FAR: u32 = 4096 << 12;
/// How many records may follow the finish where the header's size is wrong. The game stops after 99.
const RUN_OUT: usize = 200;
/// Raw. The medal ghosts of a track begin at most 22 apart; other tracks with as many laps and checkpoints begin 1 u (4096) away or more.
const SAME_START: u32 = 256;

/// How our own block begins, right behind the records.
const MARK: &[u8] = b"\xFFTMDSg\r\n";
/// Mark, version and length, and the check value at the end.
const MIN_BLOCK: usize = 16 + 20;

/// Whether our own block begins here, and is whole: then the file is a ghost, however short its drive is. Its last 20 bytes are the SHA-1 of
/// everything before them, the game's part included.
fn has_our_block(file: &[u8], at: usize) -> bool {
    let Some(block) = file.get(at..).filter(|b| b.len() >= MIN_BLOCK) else {
        return false;
    };
    let (rest, check) = file.split_at(file.len() - 20);
    block.starts_with(MARK)
        && block[12..16] == (block.len() as u32).to_le_bytes()
        && sha1_smol::Sha1::from(rest).digest().bytes() == check
}

/// What the list says about a ghost. All of it can be read from its file again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// The finish time, raw. 0: it does not finish.
    pub time: u32,
    pub laps: u32,
    /// Per lap.
    pub checkpoints: u32,
    /// Where the car stands when the clock starts, raw.
    pub start: [i32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Ghost(Facts),
    /// It is one, but its drive breaks off in the middle.
    Damaged,
    No,
}

/// Whether a file is a ghost of the game. It has no mark of its own, so everything in it has to fit: the version, the counts, times that
/// the game can show, and above all the records. Each of them is written again by the game's rules and compared, up to the size that the
/// header names; and there has to be a drive in them.
pub fn look(file: &[u8]) -> Look {
    if file.len() > MAX_LEN {
        return Look::No;
    }
    // Checks the version, and that the tables fit into the file.
    let Ok(ghost) = Ghost::decode(file) else {
        return Look::No;
    };
    let h = ghost.header();
    let in_time = |t: u32| t <= HUD_MAX_TIME.unsigned_abs();
    let times = ghost.checkpoint_times();
    if h.lap_count > MAX_COUNT
        || h.checkpoint_count > MAX_COUNT
        || !in_time(h.finish_time)
        || !times.iter().all(|t| in_time(*t))
    {
        return Look::No;
    }
    let records = ghost.records();
    let Some(first) = records.first() else {
        return Look::No;
    };
    let start = first.position();
    let moves = records.iter().filter(|r| r.flags() != 0).count();
    // The first record says where the car is; without it, it would be in the corner of the map.
    let is_a_drive = records.len() >= MIN_RECORDS
        && moves >= MIN_MOVES
        && first.flags() & flags::MOVED != 0
        && start.iter().all(|p| p.unsigned_abs() < FAR);
    let behind = ghost.stream_offset() + ghost.stream_len();
    let is_ours = *ghost.end() == StreamEnd::Declared && has_our_block(file, behind);
    if !is_a_drive && !is_ours {
        return Look::No;
    }
    let is_whole = match ghost.end() {
        StreamEnd::Declared => true,
        // Two of the game's own files name a size that is too large, and nothing is missing.
        StreamEnd::CheckStopped(s) => {
            let finish = ghost.finish_record().unwrap_or(0);
            finish >= MIN_RECORDS && s.record - finish <= RUN_OUT
        }
        StreamEnd::Damaged(_) => false,
    };
    if !is_whole {
        return Look::Damaged;
    }
    Look::Ghost(Facts {
        time: h.finish_time,
        laps: h.lap_count,
        checkpoints: h.checkpoint_count,
        start,
    })
}

impl Facts {
    /// "1:02.18", or that it does not finish.
    pub fn time_text(&self) -> String {
        // The game shows a time that has just begun as 0:00.00; that is none.
        match i32::try_from(self.time) {
            Ok(t) if t >= TICK => HudTime::from_raw(t).to_string(),
            _ => "not finished".into(),
        }
    }
}

/// Where the game's 90 races begin, with their laps and checkpoints: as its own ghosts have them.
pub struct Races(Vec<(TrackSource, Facts)>);

impl Races {
    /// Reads the gold ghosts, 27 ms for all.
    pub fn read(vfs: &Vfs<'_>) -> Self {
        let gold = MedalGhost::all().into_iter();
        let gold = gold.filter(|g| g.medal == Medal::Gold);
        let races = gold.filter_map(|g| {
            let ghost = load_ghost(vfs, &g).ok()?;
            let (h, first) = (ghost.header(), ghost.records().first()?);
            let facts = Facts {
                time: h.finish_time,
                laps: h.lap_count,
                checkpoints: h.checkpoint_count,
                start: first.position(),
            };
            Some((g.source, facts))
        });
        Self(races.collect())
    }

    /// The races that a ghost can be of. Nearly always one; two of the 90 have the same start, laps and checkpoints. None: it is of a
    /// platform track, a puzzle or a track that somebody has built, or it was made up.
    pub fn of(&self, ghost: &Facts) -> Vec<&TrackSource> {
        let fits = |f: &Facts| {
            let near = |(a, b): (&i32, &i32)| a.abs_diff(*b) <= SAME_START;
            (f.laps, f.checkpoints) == (ghost.laps, ghost.checkpoints)
                && f.start.iter().zip(&ghost.start).all(near)
        };
        let all = self.0.iter().filter(|(_, f)| fits(f));
        all.map(|(t, _)| t).collect()
    }

    /// "fits Stadium B1".
    pub fn text(&self, ghost: &Facts) -> String {
        let names: Vec<String> = self.of(ghost).into_iter().map(race_name).collect();
        if names.is_empty() {
            return "fits none of the game's races".into();
        }
        format!("fits {}", names.join(" or "))
    }
}

/// As the list of tracks calls it in English.
fn race_name(t: &TrackSource) -> String {
    let suffix = t.display_suffix().unwrap_or_default();
    let place = t.folder_environment.map_or("", |e| e.name());
    format!("{place} {suffix}")
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "ghost_tests.rs"]
mod tests;
