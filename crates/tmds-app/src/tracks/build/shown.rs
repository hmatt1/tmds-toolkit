//! A track that is built here, shown like any other race: with the ghosts that were driven on it, and with the game's cameras. *Watch it* in the library
//! leads here (`docs/studio/more-tracks.md` 6). Back into the builder leads one button.

#![forbid(clippy::disallowed_methods)]

use std::sync::Arc;

use eframe::egui;
use tmds_core::build::{Block, Layout};
use tmds_core::custom::{CustomTrack, WornTrack};
use tmds_core::ghosts::TrackLayout;
use tmds_core::tracks::{CustomSource, TimeOfDay, Track, TrackKind, TrackLibrary, TrackSource};

use tmds_session::build::BuiltTrack;
use tmds_session::{BuildCopy, MAX_NAME, TrackName, track_title};

use super::super::hills::Hills;
use super::super::own::OwnTrack;
use super::super::{DataState, Opened, TracksView};
use super::{open, solving, words};
use crate::rom_source::RomSource;
use crate::widgets::Widgets;

impl TracksView {
    /// The first track built here that is this one: its number, what is placed of it, and its own blocks. A solution of a puzzle is no race with the same blocks.
    fn built_as(&self, track: TrackSource) -> Option<(u32, WornTrack, Hills)> {
        let s = self.playback.state();
        let kit = s.building.kit()?;
        let is_it = |(number, t): (u32, &Arc<BuiltTrack>)| {
            let record = s.building.record(number)?;
            let packed = || Some((number, kit.to_place(t, record).ok()?, Hills::of(&t.layout)));
            (kit.source(t, record) == track).then(packed)?
        };
        // A copy is laid out like the other one until somebody changes it.
        let raced = self.builder.raced;
        let raced = raced.and_then(|n| is_it((n, s.doc.built(n)?)));
        raced.or_else(|| s.doc.all_built().find_map(is_it))
    }

    /// Leaves the builder for the race on the track that is in it.
    pub(super) fn race_it(&mut self) {
        let found = self.builder.work.as_ref().and_then(|w| {
            let s = self.playback.state();
            let record = s.building.record(w.number)?;
            Some((w.number, w.kit.source(&w.track, record)))
        });
        let Some((number, track)) = found else { return };
        self.leave_the_builder_for_another();
        self.builder.raced = Some(number);
        if track.layout.is_some() {
            self.open_built(track);
        } else {
            // Nothing is placed: that is the puzzle itself.
            self.own.leave();
            self.open(track);
            self.reveal = true;
        }
    }

    /// Below what is said of a track that is not built here: a copy of it goes into the builder. That of a puzzle is a race, and no way to solve it.
    pub(in crate::tracks) fn copy_button(&self, ui: &mut egui::Ui, o: &Opened) {
        let mut w = Widgets::new(ui, &self.playback.studio);
        let (text, hover) = match o.track.source.kind {
            TrackKind::Puzzle => (
                words::COPY_OF_A_PUZZLE,
                "Makes a race with the same blocks, which is yours to change with any block of the game. The puzzle stays as it is.",
            ),
            _ => (
                words::BUILD_ON_A_COPY,
                "Makes a copy with the same blocks, which is yours to change. This track stays as it is.",
            ),
        };
        if !w.button_here(egui::Button::new(text), hover) {
            return;
        }
        // With the game's blocks: a track that is built can't have others yet.
        let (of, base) = (o.bare.identity(), self.copy_base(o));
        // One that is still as the track is would only be the same once more.
        let there = self.playback.state().untouched_copy(of, base.as_deref());
        let studio = &self.playback.studio;
        match there {
            Some(number) => studio.send(open(number)),
            None => studio.send(BuildCopy {
                of: Some(TrackName(of)),
                name: base.map(|b| self.free_name(b)),
                open: true,
                ..BuildCopy::of()
            }),
        }
    }

    /// The name that somebody has typed in the game is not taken over: which save it is from says enough.
    fn copy_base(&self, o: &Opened) -> Option<String> {
        o.bare.source.as_custom()?;
        let save = self.own.shown_save()?;
        let name: String = save.chars().take(MAX_NAME - 24).collect();
        Some(format!("Copy of a track from {}", name.trim_end()))
    }

    fn free_name(&self, name: String) -> String {
        let s = self.playback.state();
        let is_free = |n: &String| s.doc.all_built().all(|(_, t)| *t.name != **n);
        let mut more = (2..1000).map(|i| format!("{name} {i}"));
        match is_free(&name) {
            true => name,
            false => more.find(is_free).unwrap_or(name),
        }
    }

    /// Shows the track with this layout, if one is built here. Whether there is one.
    pub(in crate::tracks) fn open_built(&mut self, track: TrackSource) -> bool {
        let is_laid_out = self.laid_out.as_ref().is_some_and(|l| l.0 == track);
        if self.built_as(track).is_none() && !is_laid_out {
            return false;
        }
        self.own.leave();
        // A solution is on the list below its puzzle.
        self.own.listed = track.puzzle().is_none();
        self.open(track);
        self.reveal = !self.own.listed;
        true
    }

    /// Places it for [`TracksView::open`].
    pub(in crate::tracks) fn place_built(
        &self,
        library: &TrackLibrary,
        rom: &RomSource,
        track: TrackSource,
        keep: Option<TimeOfDay>,
    ) -> Result<(Track, OwnTrack), String> {
        let from = track.as_custom().unwrap_or(CustomSource::PackedFile);
        let found = self.built_as(track);
        if let Some((_, layout)) = self
            .laid_out
            .as_ref()
            .filter(|l| found.is_none() && l.0 == track)
        {
            return self.place_laid_out(library, rom, track, layout);
        }
        let (number, packed, hills) = found.ok_or("it has been changed since, or is gone")?;
        let time = keep.or(packed.packed.header.time_of_day);
        let placed =
            rom.with_views(|_, vfs| packed.load(library, vfs, from, time, self.options))?;
        let placed = placed.map_err(|e| e.to_string())?;
        let (mut track, mut own) = OwnTrack::of(placed, library, Vec::new());
        own.built_here(number);
        own.hills = hills;
        let s = self.playback.state();
        let built = s.doc.built(number).zip(s.building.record(number));
        if let Some((kit, (t, record))) = s.building.kit().zip(built)
            && let Some(solution) = solving::placed(kit, (t, record), (library, rom), self.options)?
        {
            track = solution;
        }
        Ok((track, own))
    }

    /// A solution as it was when somebody drove on it: to be watched, and driven on. It is not in the builder.
    pub(in crate::tracks) fn show_laid_out(
        &mut self,
        track: TrackSource,
        layout: &TrackLayout,
    ) -> bool {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        self.leave_the_builder_for_another();
        self.open_no_last_built();
        self.laid_out = Some((track, layout.clone()));
        self.open_built(track) && self.open_error.is_none()
    }

    fn place_laid_out(
        &self,
        library: &TrackLibrary,
        rom: &RomSource,
        track: TrackSource,
        layout: &TrackLayout,
    ) -> Result<(Track, OwnTrack), String> {
        let packed = layout.to_track(false).map_err(|e| e.to_string())?;
        let env = packed.header.environment.ok_or("no environment")?;
        let blocks: Vec<Block> = packed
            .pieces
            .iter()
            .map(|p| Block {
                id: p.id,
                cell: p.cell,
                turn: p.rotation,
                own: None,
            })
            .collect();
        let blocks = Layout::from_blocks(env, &blocks).ok_or("too many blocks")?;
        let puzzle = {
            let s = self.playback.state();
            let puzzle = s.building.kit().and_then(|k| k.puzzle(track));
            Arc::clone(puzzle.ok_or("the open game has no such puzzle")?)
        };
        let from = track.as_custom().unwrap_or(CustomSource::PackedFile);
        let options = self.options;
        let placed = rom.with_views(|_, vfs| {
            // As with everything that comes from a file: whether it is a solution the rules say.
            let solution = library.solution(vfs, &puzzle, &blocks, options);
            let solution = solution.map_err(|e| e.to_string())?;
            let time = Some(puzzle.time_of_day);
            let placed = CustomTrack::load(library, vfs, from, &packed, time, options);
            Ok::<_, String>((solution, placed.map_err(|e| e.to_string())?))
        })??;
        if placed.0.source != track {
            return Err("its blocks are others".into());
        }
        let (_, own) = OwnTrack::of(placed.1, library, Vec::new());
        Ok((placed.0, own))
    }

    /// The number of the one that is shown.
    pub(in crate::tracks) fn shown_built(&self) -> Option<u32> {
        self.opened.as_ref()?.own.as_ref()?.built
    }

    /// What it is called now, and the way back into the builder.
    pub(in crate::tracks) fn built_heading(&self, ui: &mut egui::Ui, number: u32) {
        let (name, of) = {
            let s = self.playback.state();
            let record = s.building.record(number);
            let of = record.and_then(|r| Some((r.solves()?, solving::is_by_program(r))));
            (s.doc.built(number).map(|t| t.name.to_string()), of)
        };
        let is_there = name.is_some();
        ui.heading(name.unwrap_or_else(|| "A track that is gone".into()));
        ui.label(match of {
            Some((puzzle, false)) => format!("Your solution of {}", track_title(&puzzle)),
            Some((puzzle, true)) => format!("A program's solution of {}", track_title(&puzzle)),
            None => "Built here".to_owned(),
        });
        if is_there {
            let mut w = Widgets::new(ui, &self.playback.studio);
            w.button(egui::Button::new(words::BUILD_ON), "", || open(number));
        }
    }
}
