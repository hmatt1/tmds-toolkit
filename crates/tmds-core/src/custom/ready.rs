//! Whether a track can go into a save of the game, and what there is to say about that (`docs/studio/into-the-game.md` 3): the command line and the app ask here alike.

use super::track::{CustomTrack, Missing};
use super::write::{GameName, NewTrack, PackProblem};
use super::{CustomError, PackedTrack, SavedDate};
use crate::game_copy::{Change, size_with};
use crate::tracks::{CustomSource, GameMemory, PlaceOptions, TrackLibrary};
use crate::vfs::Vfs;

/// What the person decides about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub name: GameName,
    pub author: Option<GameName>,
    /// By their clock.
    pub date: SavedDate,
}

/// Why the game cannot have it. `Display` holds no name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotReady {
    #[error(transparent)]
    Track(#[from] CustomError),
    #[error(
        "more than nine blocks of one kind are around one of theirs. The game cannot load that"
    )]
    Crowded,
    #[error("{0}")]
    Pack(#[from] PackProblem),
    #[error("a file of the game that the track needs cannot be read")]
    Unread,
}

/// A track that the game can have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub track: NewTrack,
    /// What it needs before anybody can reach its finish, in the game as well as here. The author's run is not among it: [`NewTrack::is_driven`].
    pub missing: Vec<Missing>,
    /// It had an author's run, which was left out because something is missing.
    pub has_lost_goals: bool,
    /// What is left in the real game with it.
    pub memory: GameMemory,
}

impl Ready {
    /// Looks at a track against the person's game. `changes`: the files of the copy of the game that it is raced in, if it is not the game itself.
    ///
    /// # Errors
    /// [`NotReady`]. What is only likely to go wrong is a warning: [`Ready::warning`].
    pub fn new(
        library: &TrackLibrary,
        vfs: &Vfs<'_>,
        source: CustomSource,
        track: &PackedTrack,
        named: Named,
        changes: &[Change],
    ) -> Result<Self, NotReady> {
        let options = PlaceOptions::default();
        let placed = CustomTrack::load(library, vfs, source, track, None, options)?;
        let placement = &placed.track.placement;
        if placement.has_block_without_shape() {
            return Err(NotReady::Crowded);
        }
        let Named { name, author, date } = named;
        let new = NewTrack::of_packed(track, &library.catalog, name, author, date)?;
        let is_unread = std::cell::Cell::new(false);
        let size = size_with(vfs, changes);
        let memory = placement.game_memory(&|path| {
            is_unread.set(is_unread.get() || vfs.find(path).is_none());
            size(path)
        });
        if is_unread.get() {
            return Err(NotReady::Unread);
        }
        let mut missing = placed.missing;
        missing.retain(|m| *m != Missing::AuthorRun);
        Ok(Self {
            has_lost_goals: track.header.has_author_run() && !new.is_driven(),
            track: new,
            missing,
            memory,
        })
    }

    /// What to warn a person of: it may be too much for the game's memory.
    pub fn warning(&self) -> Option<&'static str> {
        self.memory.warning(self.track.is_driven())
    }
}
