//! From a packed track to a placed one, and what it lacks for a race to the end (`docs/formats/custom-tracks.md` §2, §5).

use super::CustomError;
use super::header::{Note, TrackHeader};
use super::packed::PackedTrack;
use crate::ghosts::TrackLayout;
use crate::hzc::Hzc;
use crate::pieces::{Catalog, Role};
use crate::tracks::{
    CollisionBody, CustomSource, PlaceOptions, TimeOfDay, Track, TrackError, TrackKind,
    TrackLibrary, TrackSource, place, vfs_model_exists,
};
use crate::vfs::Vfs;

/// What a track lacks before it can be raced to the end (§5): the conditions of the editor's check
/// (`TrackCheckScreen::enter`) and the author's run. `Display` says it in plain words.
///
/// This is not what the game asks before a race: its lists go by the author's run alone, and the race itself checks
/// nothing. Nobody tests whether the blocks connect or the checkpoints can be reached, and neither does this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    #[error("No blocks")]
    Blocks,
    #[error("No start: place a start block or a multilap block")]
    Start,
    #[error("More than one start: {0} start or multilap blocks")]
    SingleStart(usize),
    #[error("No finish")]
    Finish,
    #[error("A multilap track cannot have a separate finish")]
    SeparateFinish,
    #[error("A multilap track needs at least one checkpoint")]
    Checkpoint,
    /// Only on a multilap track: elsewhere the number of laps has no effect.
    #[error("0 laps: cannot be finished")]
    Laps,
    #[error("The author has not finished this track yet")]
    AuthorRun,
}

/// The number of pieces with one of these roles.
fn count(t: &PackedTrack, catalog: &Catalog, roles: &[Role]) -> usize {
    let Some(env) = t.header.environment else {
        return 0;
    };
    let sets = &catalog.env(env).roles;
    let is = |id: u8| roles.iter().any(|&r| sets.get(r).contains(&id));
    t.pieces.iter().filter(|p| is(p.id)).count()
}

/// Whether the start is a multilap block: the first start or multilap piece is the start.
pub(super) fn starts_multilap(t: &PackedTrack, catalog: &Catalog) -> bool {
    let Some(env) = t.header.environment else {
        return false;
    };
    let sets = &catalog.env(env).roles;
    let start = t
        .pieces
        .iter()
        .find(|p| sets.start.contains(&p.id) || sets.multilap.contains(&p.id));
    // `raceTrackGetStart`, then `trackPieceIsMultilap` of that piece.
    start.is_some_and(|p| sets.multilap.contains(&p.id))
}

/// Everything the track lacks before it can be raced to the end: empty when nothing of [`Missing`] is. Needs no placing,
/// so it is quick enough for a list. Of a track without a real environment only the author's run can be told.
pub fn missing(t: &PackedTrack, catalog: &Catalog) -> Vec<Missing> {
    let mut out = Vec::new();
    if t.pieces.is_empty() {
        out.push(Missing::Blocks);
    } else if t.header.environment.is_some() {
        let starts = count(t, catalog, &[Role::Start, Role::Multilap]);
        let finishes = count(t, catalog, &[Role::Finish]);
        match starts {
            0 => out.push(Missing::Start),
            1 => {}
            n => out.push(Missing::SingleStart(n)),
        }
        if starts_multilap(t, catalog) {
            if finishes > 0 {
                out.push(Missing::SeparateFinish);
            }
            if count(t, catalog, &[Role::Checkpoint]) == 0 {
                out.push(Missing::Checkpoint);
            }
            if t.header.lap_count == 0 {
                out.push(Missing::Laps);
            }
        } else if count(t, catalog, &[Role::Finish, Role::Multilap]) == 0 {
            out.push(Missing::Finish);
        }
    }
    if !t.header.has_author_run() {
        out.push(Missing::AuthorRun);
    }
    out
}

/// A custom track placed like a built-in one, with what only custom tracks have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomTrack {
    /// The track as the rest of this crate and a viewer know it. Its `path` is `slot 12` or `packed track`, its medals are
    /// the stored goals, and it holds no name.
    pub track: Track,
    /// Names, date, difficulty and all stored goals, the platform author's retries among them.
    pub header: TrackHeader,
    /// Laps the race really has: the stored number on a multilap track, else 1 (`Track::table` has the stored one).
    pub laps: u8,
    /// See [`missing`].
    pub missing: Vec<Missing>,
    /// Oddities, those of [`PackedTrack::notes`] first.
    pub notes: Vec<Note>,
}

impl CustomTrack {
    /// Places a custom track with the ROM's catalog, exactly as the race does (§2.2): unfinished ones too.
    ///
    /// `time_of_day` replaces the track's own; one without a valid time of day cannot be loaded without it.
    ///
    /// # Errors
    /// [`CustomError::Refused`] for the [`super::Problem`]s, [`CustomError::Track`] for what only the ROM can tell (a
    /// piece that is not in the catalog, a footprint outside the grid). Both name the piece.
    pub fn load(
        lib: &TrackLibrary,
        vfs: &Vfs<'_>,
        source: CustomSource,
        packed: &PackedTrack,
        time_of_day: Option<TimeOfDay>,
        options: PlaceOptions,
    ) -> Result<Self, CustomError> {
        Self::load_with(
            lib,
            source,
            packed,
            time_of_day,
            options,
            &vfs_model_exists(vfs),
            &|b| crate::tracks::read_collision(vfs, b),
        )
    }

    /// [`CustomTrack::load`] with the two questions it has for the game's files: whether a model exists, and the
    /// collision mesh of a part of the start.
    ///
    /// # Errors
    /// As [`CustomTrack::load`].
    pub fn load_with(
        lib: &TrackLibrary,
        source: CustomSource,
        packed: &PackedTrack,
        time_of_day: Option<TimeOfDay>,
        options: PlaceOptions,
        model_exists: &dyn Fn(&str) -> bool,
        meshes: &dyn Fn(&CollisionBody) -> Result<Hzc, TrackError>,
    ) -> Result<Self, CustomError> {
        let path = source.name();
        let table = packed.table(&path, time_of_day)?;
        let placement = place(
            &path,
            &table,
            &lib.catalog,
            &lib.code,
            options,
            model_exists,
        )?;
        let start = lib.start(&placement, meshes)?;
        let header = packed.header.clone();
        let multilap = starts_multilap(packed, &lib.catalog);
        let mut notes = packed.notes();
        // Without a start there is nothing to drive once.
        if placement.start.is_some() && !multilap && header.lap_count != 1 {
            notes.push(Note::LapsIgnored(header.lap_count));
        }
        if !placement.overlaps.is_empty() {
            notes.push(Note::SharedCells(placement.overlaps.len()));
        }
        Ok(Self {
            laps: if multilap { header.lap_count } else { 1 },
            missing: missing(packed, &lib.catalog),
            notes,
            track: Track {
                source: TrackSource::custom(source, table.environment, header.is_platform),
                path,
                table,
                placement,
                start,
                medals: header.medals(),
            },
            header,
        })
    }

    /// Whether nothing is [`CustomTrack::missing`] for a race to the end.
    pub fn is_raceable(&self) -> bool {
        self.missing.is_empty()
    }
}

impl PackedTrack {
    /// What it will be known by once it is placed ([`Track::identity`]): quick enough for a list. `None` without a known environment.
    pub fn identity(&self) -> Option<TrackSource> {
        let layout = CustomSource::Layout(TrackLayout::of_packed(self)?.fingerprint());
        let h = &self.header;
        Some(TrackSource::custom(layout, h.environment?, h.is_platform))
    }
}

impl Track {
    /// Which track it is, for whoever drives on it and for the ghosts there: one of the game by its name, and one that somebody has built by its layout,
    /// wherever it lies. The solution of a puzzle has both in its name already ([`TrackLibrary::solution`]).
    pub fn identity(&self) -> TrackSource {
        if let None | Some(CustomSource::Solution { .. }) = self.source.as_custom() {
            return self.source;
        }
        let print = TrackLayout::of(self).fingerprint();
        TrackSource::custom(
            CustomSource::Layout(print),
            self.placement.environment,
            self.source.kind == TrackKind::Platform,
        )
    }

    /// The same track with other balloons. Nothing but itself is needed, neither the save it is from nor its place among the game's.
    ///
    /// # Errors
    /// The game's files cannot be read.
    pub fn with_balloons(
        &self,
        lib: &TrackLibrary,
        vfs: &Vfs<'_>,
        balloon_variant: u8,
    ) -> Result<Track, TrackError> {
        let options = PlaceOptions { balloon_variant };
        let exists = vfs_model_exists(vfs);
        let (table, catalog) = (&self.table, &lib.catalog);
        let placement = place(&self.path, table, catalog, &lib.code, options, &exists)?;
        let start = lib.start(&placement, &|b| crate::tracks::read_collision(vfs, b))?;
        Ok(Track {
            placement,
            start,
            ..self.clone()
        })
    }
}
