//! Writing a ghost file as the game's recorder makes one in memory (`docs/formats/studio-ghost.md` 1).

use crate::rom::sha1;
use crate::tracks::{GHOST_VERSION, Track};

/// `recordingBufferSize`: the game's recorder has this many bytes.
pub const GAME_BUFFER: usize = 0x1_E000;
/// It stops, without notice, when this many or fewer are left.
pub const GAME_BUFFER_REST: usize = 0x30;

/// What stands before the records: `CarRecording`'s times, kept by its rules. The records come from [`super::RecordWriter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingHeader {
    /// The race clock at the finish, fx32 raw seconds; 0 for a drive without one.
    pub finish_time: u32,
    laps: u32,
    checkpoint_count: u32,
    times: Vec<u32>,
}

impl RecordingHeader {
    /// `CarRecording::begin`: the race's laps and checkpoints, and no time yet.
    pub fn new(laps: u8, checkpoint_count: u8) -> Self {
        Self {
            finish_time: 0,
            laps: laps.into(),
            checkpoint_count: checkpoint_count.into(),
            times: vec![0; usize::from(laps) * usize::from(checkpoint_count)],
        }
    }

    pub fn times(&self) -> &[u32] {
        &self.times
    }

    /// `setCheckpointTime`. `lap` counts from 0 and is the lap **after** crossing: the last checkpoint number, on a track with laps
    /// the start line, means the lap before. What does not fit into the table is dropped, as in the game.
    pub fn set_checkpoint_time(&mut self, checkpoint: u32, lap: u32, time: u32) {
        let row = if checkpoint == self.checkpoint_count.wrapping_sub(1) && lap != 0 {
            lap - 1
        } else {
            lap
        };
        let i = row
            .wrapping_mul(self.checkpoint_count)
            .wrapping_add(checkpoint);
        if let Some(t) = self.times.get_mut(crate::bytes::usize_from(i)) {
            *t = time;
        }
    }

    /// The whole file: this header, then the records' bytes.
    pub fn to_file(&self, records: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(20 + 4 * self.times.len() + records.len());
        let size = u32::try_from(records.len()).unwrap_or(u32::MAX);
        for word in [
            GHOST_VERSION,
            self.finish_time,
            size,
            self.laps,
            self.checkpoint_count,
        ]
        .iter()
        .chain(&self.times)
        {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(records);
        out
    }
}

/// The fingerprint of a track's layout: SHA-1 over all that a drive on it depends on (`docs/formats/studio-ghost.md` 2.4). A built-in
/// track and your own one with the same layout have the same.
pub fn track_layout(track: &Track) -> [u8; 20] {
    let t = &track.table;
    let mut bytes = b"tmds-layout-1\0".to_vec();
    bytes.push(t.environment.index() as u8);
    bytes.push(t.lap_count);
    // A track has at most 126 pieces.
    bytes.extend_from_slice(&(t.pieces.len() as u16).to_le_bytes());
    for p in &t.pieces {
        let [x, y, z] = p.cell;
        bytes.extend_from_slice(&[p.id, x, y, z, p.rotation]);
    }
    sha1(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ghosts::{Ghost, StreamEnd};

    #[test]
    fn times_go_where_the_reader_looks() {
        let mut h = RecordingHeader::new(3, 2);
        h.finish_time = 900;
        h.set_checkpoint_time(0, 0, 100);
        // The line at the end of a lap: the lap has already moved on.
        h.set_checkpoint_time(1, 1, 200);
        h.set_checkpoint_time(0, 1, 300);
        h.set_checkpoint_time(1, 2, 400);
        h.set_checkpoint_time(0, 2, 500);
        h.set_checkpoint_time(0xFF, 0, 1);
        h.set_checkpoint_time(1, 9, 1);
        assert_eq!(h.times(), [100, 200, 300, 400, 500, 0]);
        let g = Ghost::decode(&h.to_file(&[0, 0])).unwrap();
        assert_eq!(g.checkpoint_time(1, 2), 400);
        assert_eq!((g.records().len(), g.end()), (2, &StreamEnd::Declared));
        assert!(g.is_multilap() && g.lap_times() == [200, 200, 500]);
        assert_eq!(RecordingHeader::new(0, 5).to_file(&[]).len(), 20);
    }
}
