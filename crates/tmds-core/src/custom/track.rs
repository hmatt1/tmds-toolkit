//! From a packed track to a placed one, and what it lacks for a race to the end (`docs/formats/custom-tracks.md` §2, §5).

use std::sync::Arc;

use super::CustomError;
use super::header::{Note, TrackHeader};
use super::packed::PackedTrack;
use crate::blocks::OwnBlock;
use crate::ghosts::TrackLayout;
use crate::hzc::Hzc;
use crate::pieces::{Catalog, Role};
use crate::tracks::{
    CollisionBody, CustomSource, KindSums, Medals, PlaceOptions, Placement, TimeOfDay, Track,
    TrackError, TrackKind, TrackLibrary, TrackSource, Wears, place_wearing, vfs_model_exists,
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
        let none = Wears::default();
        Self::load_worn(lib, vfs, source, packed, &none, time_of_day, options)
    }

    /// The same with blocks of one's own on some of its pieces. `wears` has them in the order of `packed`.
    ///
    /// # Errors
    /// As [`CustomTrack::load`], and for a piece that wears a block which stands for another one.
    pub fn load_worn(
        lib: &TrackLibrary,
        vfs: &Vfs<'_>,
        source: CustomSource,
        packed: &PackedTrack,
        wears: &Wears,
        time_of_day: Option<TimeOfDay>,
        options: PlaceOptions,
    ) -> Result<Self, CustomError> {
        Self::load_wearing(
            lib,
            source,
            packed,
            time_of_day,
            options,
            &vfs_model_exists(vfs),
            &|p, b| crate::tracks::read_collision(vfs, p, b),
            wears,
        )
    }

    /// The track of a layout, with the blocks of one's own that it names, out of `blocks`. It is shown by day, and has no goals.
    ///
    /// # Errors
    /// As [`CustomTrack::load`]; [`CustomError::MissingBlock`]; and [`CustomError::Layout`] if [`TrackLayout::of`] would not write it like that: only now is it
    /// known which shapes are driven on.
    pub fn load_layout(
        lib: &TrackLibrary,
        vfs: &Vfs<'_>,
        layout: &TrackLayout,
        is_platform: bool,
        options: PlaceOptions,
        blocks: &[Arc<OwnBlock>],
    ) -> Result<Self, CustomError> {
        let environment = layout.environment();
        let mut find = |kind: &KindSums| {
            let mut all = blocks.iter().filter(|b| Some(b.environment) == environment);
            let found = all.find_map(|b| kind.found_in(b));
            found.ok_or(CustomError::MissingBlock(kind.stands_for))
        };
        let (packed, wears) = layout.to_track_with(is_platform, &mut find)?;
        let own = Self::load_wearing(
            lib,
            CustomSource::Layout(layout.fingerprint()),
            &packed,
            None,
            options,
            &vfs_model_exists(vfs),
            &|p, b| crate::tracks::read_collision(vfs, p, b),
            &wears,
        )?;
        if TrackLayout::of(&own.track) != *layout {
            return Err(CustomError::Layout);
        }
        Ok(own)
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
        Self::load_wearing(
            lib,
            source,
            packed,
            time_of_day,
            options,
            model_exists,
            &|_, b| meshes(b),
            &Wears::default(),
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the last three are what `load` knows by itself"
    )]
    fn load_wearing(
        lib: &TrackLibrary,
        source: CustomSource,
        packed: &PackedTrack,
        time_of_day: Option<TimeOfDay>,
        options: PlaceOptions,
        model_exists: &dyn Fn(&str) -> bool,
        meshes: &dyn Fn(&Placement, &CollisionBody) -> Result<Hzc, TrackError>,
        wears: &Wears,
    ) -> Result<Self, CustomError> {
        let path = source.name();
        let table = packed.table(&path, time_of_day)?;
        let placement = place_wearing(
            &path,
            &table,
            &lib.catalog,
            &lib.code,
            options,
            model_exists,
            wears,
        )?;
        let start = lib.start(&placement, &|b| meshes(&placement, b))?;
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

/// A track that somebody has built, before it is placed: what a save can hold of it, and what it can't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WornTrack {
    /// With the game's blocks everywhere.
    pub packed: PackedTrack,
    /// Those of one's own, in the order of its pieces.
    pub wears: Wears,
}

impl WornTrack {
    /// See [`CustomTrack::load_worn`].
    ///
    /// # Errors
    /// Those of [`CustomTrack::load_worn`].
    pub fn load(
        &self,
        lib: &TrackLibrary,
        vfs: &Vfs<'_>,
        source: CustomSource,
        time_of_day: Option<TimeOfDay>,
        options: PlaceOptions,
    ) -> Result<CustomTrack, CustomError> {
        let (packed, wears) = (&self.packed, &self.wears);
        CustomTrack::load_worn(lib, vfs, source, packed, wears, time_of_day, options)
    }
}

/// With the game's blocks only.
impl From<PackedTrack> for WornTrack {
    fn from(packed: PackedTrack) -> Self {
        let wears = Wears::default();
        Self { packed, wears }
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
        let wears = self.placement.own.wears();
        let placement = place_wearing(
            &self.path, table, catalog, &lib.code, options, &exists, wears,
        )?;
        let start = lib.start(&placement, &|b| {
            crate::tracks::read_collision(vfs, &placement, b)
        })?;
        Ok(Track {
            placement,
            start,
            ..self.clone()
        })
    }

    /// The same track with these blocks of one's own **in place of the game's** that they stand for, everywhere on it. A piece that wears one already keeps it. Of two that stand
    /// for the same block the first counts.
    ///
    /// **If a car is driven on any of it, it is another track:** one that somebody has built, known by its layout, without medals and without ghosts of the game. With other
    /// looks alone it stays what it was.
    ///
    /// # Errors
    /// The game's files cannot be read; and for a puzzle, which is not driven on own blocks yet.
    pub fn wearing(
        &self,
        lib: &TrackLibrary,
        vfs: &Vfs<'_>,
        blocks: &[Arc<OwnBlock>],
    ) -> Result<Track, CustomError> {
        let environment = self.placement.environment;
        let mut wears = self.placement.own.wears().clone();
        let ids: Vec<u8> = self.table.pieces.iter().map(|p| p.id).collect();
        wears.add_in_place(blocks, environment, &ids);
        let options = PlaceOptions {
            balloon_variant: self.placement.balloons_placed(),
        };
        let exists = vfs_model_exists(vfs);
        let placement = place_wearing(
            &self.path,
            &self.table,
            &lib.catalog,
            &lib.code,
            options,
            &exists,
            &wears,
        )?;
        let start = lib.start(&placement, &|b| {
            crate::tracks::read_collision(vfs, &placement, b)
        })?;
        let mut track = Track {
            placement,
            start,
            ..self.clone()
        };
        if track.placement.has_own_ground() {
            let kind = self.source.kind;
            if !matches!(kind, TrackKind::Race | TrackKind::Platform) {
                return Err(CustomError::OwnBlocks);
            }
            let print = TrackLayout::of(&track).fingerprint();
            track.source = TrackSource::custom(
                CustomSource::Layout(print),
                environment,
                kind == TrackKind::Platform,
            );
            track.path = track.source.name();
            track.medals = Medals::None;
        }
        Ok(track)
    }
}
