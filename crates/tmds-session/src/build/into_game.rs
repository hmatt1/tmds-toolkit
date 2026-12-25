//! A track of the builder on its way into the real game (`docs/studio/into-the-game.md` 6.2): its blocks as a save has them, and whether the time somebody has driven here goes along.

use tmds_core::cars::CarLibrary;
use tmds_core::custom::{MAX_AUTHOR_RETRIES, PackedTrack, RetryGoals, TimeGoals};
use tmds_core::tracks::{CustomSource, PlaceOptions, TrackKind};
use tmds_core::vfs::Vfs;
use tmds_sim::World;

use super::{BestTime, BlockKit, BuiltTrack, Record, file};
use crate::error::Error;

/// Whether somebody has driven the track to its finish here, as far as the game may be told so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrivenHere {
    /// In one go, on exactly this layout and these laps, and it was driven once more just now, with the same result.
    Yes,
    No,
    NotInOneGo,
    /// By another version of the physics, or the file is not to be trusted.
    NotAgain,
}

impl DrivenHere {
    /// For the person, as a sentence without its full stop.
    pub fn says(self) -> &'static str {
        match self {
            Self::Yes => "Your best time here goes along",
            Self::No => "Nobody has driven it to the finish here as it is now",
            Self::NotInOneGo => {
                "Your best time here was not driven in one go, so it does not count for the game"
            }
            Self::NotAgain => {
                "Your best time here can't be driven once more as it is stored, so it stays here"
            }
        }
    }
}

/// A track with the game's blocks only, as a save has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForASave {
    /// With its goals, if they go along.
    pub packed: PackedTrack,
    pub driven: DrivenHere,
}

/// What it takes to drive on it.
#[derive(Clone, Copy)]
pub struct GameFiles<'a> {
    pub vfs: &'a Vfs<'a>,
    pub cars: &'a CarLibrary,
}

impl BlockKit {
    /// A track for a save of the person's game.
    ///
    /// # Errors
    /// `why`: `own_blocks`, as [`BlockKit::packed`]; `solution`: it belongs to a puzzle.
    pub fn for_a_save(
        &self,
        of: &BuiltTrack,
        record: &Record,
        game: GameFiles<'_>,
    ) -> Result<ForASave, Error> {
        self.packed(of, record)?;
        self.for_a_copy(of, record, true, game)
    }

    /// The same for a save that is played with a copy of the game which has the track's own blocks, each in place of the game's. `is_as_built`: every place has the block that it has here. If not, nobody
    /// has driven that track.
    ///
    /// # Errors
    /// `why`: `solution`.
    pub fn for_a_copy(
        &self,
        of: &BuiltTrack,
        record: &Record,
        is_as_built: bool,
        game: GameFiles<'_>,
    ) -> Result<ForASave, Error> {
        if record.solves().is_some() {
            let text = "it is a solution of a puzzle of the game, and a save has no place for one";
            return Err(Error::invalid(text).with("why", "solution"));
        }
        let mut packed = self.with_the_games(of, record)?;
        let best = record.best(self.fingerprint(of)).filter(|_| is_as_built);
        let driven = match best {
            None => DrivenHere::No,
            Some(b) if !b.is_one_go() => DrivenHere::NotInOneGo,
            Some(b) => match self.drives_again(of, record, b, game) {
                true => DrivenHere::Yes,
                false => DrivenHere::NotAgain,
            },
        };
        if let Some(b) = best.filter(|_| driven == DrivenHere::Yes) {
            let h = &mut packed.header;
            // The game keeps the one that counts.
            if b.kind == TrackKind::Platform {
                let most = MAX_AUTHOR_RETRIES;
                h.retries = RetryGoals::of_author(u8::try_from(b.retries).unwrap_or(most));
            } else {
                h.times = TimeGoals::of_author(b.time_raw.try_into().unwrap_or(0));
            }
        }
        Ok(ForASave { packed, driven })
    }

    /// Whether the buttons that are stored with a time still lead to it: a goal tells the game that somebody has reached the finish.
    fn drives_again(
        &self,
        of: &BuiltTrack,
        record: &Record,
        best: &BestTime,
        game: GameFiles<'_>,
    ) -> bool {
        let again = || {
            let drive = best.drive()?;
            let options = PlaceOptions {
                balloon_variant: drive.balloon,
            };
            let from = CustomSource::Layout(best.layout);
            let (library, vfs) = (self.library(), game.vfs);
            let track = self.to_place(of, record).ok()?;
            let track = track.load(library, vfs, from, None, options).ok()?.track;
            let world = World::load(vfs, library, game.cars, &track).ok()?;
            let mut d = drive.again(world).ok()?;
            d.advance(usize::MAX);
            Some((d.finish_time()?, d.state().race.respawn_count))
        };
        again() == Some((i32::try_from(best.time_raw).unwrap_or(-1), best.retries))
    }

    /// Reads a file of a track for that: one of the person's own with its times, or one that somebody has given away.
    ///
    /// # Errors
    /// Those of [`BlockKit::read_shared`].
    pub fn read_with_times(&self, bytes: &[u8]) -> Result<(BuiltTrack, Record), Error> {
        let given = self.read_shared(bytes)?;
        // What it is for others leaves the times out. One that goes on from a track of the game is not whole by itself.
        let own = file::read(bytes).ok();
        let own = own.filter(|(t, _)| self.fingerprint(t) == self.fingerprint(&given.track));
        let record = own.map_or_else(|| given.record().clone(), |(_, record)| record);
        Ok((given.track, record))
    }
}

/// Whether a file of a track has blocks of somebody's own. Then it takes the game's files to read it ([`BlockKit::with_files`]).
pub fn has_own(bytes: &[u8]) -> bool {
    let json = serde_json::from_slice::<serde_json::Value>(bytes);
    let own = json
        .ok()
        .and_then(|j| Some(!j.get("own")?.as_array()?.is_empty()));
    own.unwrap_or(false)
}
