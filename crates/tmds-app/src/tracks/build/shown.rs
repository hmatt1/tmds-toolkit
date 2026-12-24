//! A track that is built here, shown like any other race: with the ghosts that were driven on it, and with the game's cameras. *Watch it* in the library
//! leads here (`docs/studio/more-tracks.md` 6). Back into the builder leads one button.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::custom::{CustomTrack, PackedTrack};
use tmds_core::tracks::{CustomSource, TimeOfDay, Track, TrackLibrary, TrackSource};

use super::super::TracksView;
use super::super::own::OwnTrack;
use super::{open, words};
use crate::rom_source::RomSource;
use crate::widgets::Widgets;

impl TracksView {
    /// The first track built here that is laid out like this: its number, and what is placed of it.
    fn built_as(&self, track: TrackSource) -> Option<(u32, PackedTrack)> {
        let s = self.playback.state();
        let kit = s.building.kit()?;
        s.doc.all_built().find_map(|(number, t)| {
            let packed = kit.packed(t, s.building.record(number)?).ok()?;
            (packed.identity() == Some(track)).then_some((number, packed))
        })
    }

    /// Shows the track with this layout, if one is built here.
    pub(in crate::tracks) fn open_built(&mut self, track: TrackSource) {
        if self.built_as(track).is_none() {
            return;
        }
        self.own.leave();
        self.own.listed = true;
        self.open(track);
        self.reveal = false;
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
        let (number, packed) = found.ok_or("it has been changed since, or is gone")?;
        let time = keep.or(packed.header.time_of_day);
        let placed = rom.with_views(|_, vfs| {
            CustomTrack::load(library, vfs, from, &packed, time, self.options)
        })?;
        let placed = placed.map_err(|e| e.to_string())?;
        let (track, mut own) = OwnTrack::of(placed, library, Vec::new());
        own.built_here(number);
        Ok((track, own))
    }

    /// The number of the one that is shown.
    pub(super) fn shown_built(&self) -> Option<u32> {
        self.opened.as_ref()?.own.as_ref()?.built
    }

    /// What it is called now, and the way back into the builder.
    pub(in crate::tracks) fn built_heading(&self, ui: &mut egui::Ui, number: u32) {
        let name = {
            let s = self.playback.state();
            s.doc.built(number).map(|t| t.name.to_string())
        };
        let is_there = name.is_some();
        ui.heading(name.unwrap_or_else(|| "A track that is gone".into()));
        ui.label("Built here");
        if is_there {
            let mut w = Widgets::new(ui, &self.playback.studio);
            w.button(egui::Button::new(words::BUILD_ON), "", || open(number));
        }
    }
}
