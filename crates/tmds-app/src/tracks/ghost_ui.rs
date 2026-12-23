//! The Tracks view's ghosts besides the bar ([`super::ghost_bar`]): handing the race to the session, loading the cars, the details
//! beside the picture, and the names in it.

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui;
use tmds_core::cars::{CarLibrary, CarRig};
use tmds_core::ghosts::{Medal, MedalGhost, StreamEnd};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Medals, Track};
use tmds_render::Camera;
use tmds_session::{GhostKey, Placed, Race, Recording, gap, point_name};

use super::camera::Mode;
use super::garage::Car;
use super::ghosts::line;
use super::picture::{LineDraw, LineId, TrackPicture};
use super::{Opened, TracksView, project, scene};

/// How high above a car its name is (u).
const NAME_HEIGHT: f32 = 2.4;

/// The colours of gaps.
const AHEAD: egui::Color32 = egui::Color32::from_rgb(80, 205, 225);
const BEHIND: egui::Color32 = egui::Color32::from_rgb(235, 120, 100);

/// The colour of a ghost's line, name and marks. The project's own take turns until they have a colour of their own (R4.2).
pub fn color(key: GhostKey) -> [u8; 3] {
    const OWN: [[u8; 3]; 6] = [
        [120, 190, 255],
        [255, 140, 200],
        [150, 230, 130],
        [255, 170, 90],
        [190, 160, 255],
        [110, 225, 215],
    ];
    match key {
        GhostKey::Medal(m) => [scene::BRONZE, scene::SILVER, scene::GOLD][m.index()],
        GhostKey::Number(n) => OWN[n as usize % OWN.len()],
    }
}

pub fn raw_time(raw: u32) -> String {
    scene::time_text(i32::try_from(raw).unwrap_or(i32::MAX))
}

/// A medal's time as the track's list of goals has it, before its ghost is decoded.
pub fn goal(track: &Track, m: Medal) -> Option<String> {
    let Medals::Race {
        gold,
        silver,
        bronze,
        ..
    } = track.medals
    else {
        return None;
    };
    [bronze, silver, gold][m.index()].map(raw_time)
}

/// A gap in the game's colours: cyan is ahead, red behind (`SplitTimeDisplay::setAhead`, `setBehind`).
pub fn gap_text(ui: &mut egui::Ui, gap: &str) {
    let color = if gap.starts_with('-') { AHEAD } else { BEHIND };
    ui.monospace(egui::RichText::new(gap).color(color))
        .on_hover_text("- is ahead, + is behind, as in the game");
}

/// What a ghost's line is called in the picture: no two ghosts have the same.
pub fn line_id(key: GhostKey) -> LineId {
    LineId(match key {
        GhostKey::Number(n) => n.into(),
        GhostKey::Medal(m) => (1 << 32) + m.index() as u64,
    })
}

impl From<&Placed> for Car {
    fn from(p: &Placed) -> Self {
        Self {
            skin: p.skin,
            parts: p.parts,
            shadow: p.shadow,
        }
    }
}

/// What is wrong with the ghosts' cars, for a line over the picture. `any`: whether there is one to be seen.
pub fn car_problem(
    picture: &TrackPicture,
    rigs: &Option<Result<[CarRig; 3], String>>,
    any: bool,
) -> Option<String> {
    let broken = picture.garage.problems().next().is_some() || matches!(rigs, Some(Err(_)));
    let said = "The ghosts' cars could not be shown completely. Technical details say why.";
    (broken && any).then(|| said.into())
}

impl TracksView {
    /// The ghosts of a track that has just been opened, waiting at the start. The session reads them.
    pub(super) fn open_ghosts(&mut self) {
        let race = match (&self.state, &self.opened) {
            (super::DataState::Ready(data), Some(Opened { track, .. })) => {
                let env = track.table.environment;
                let chase = *data.library.chase1_params(env);
                Race::new(track.source, env, chase, Some(Arc::clone(track)))
            }
            _ => None,
        };
        let reader = self.rom.clone().map(|rom| -> tmds_session::Reader {
            Box::new(move |g: &MedalGhost| {
                let path = g.path().ok_or("this track has no ghosts")?;
                let read = rom.with_views(|_, vfs| {
                    let bytes = vfs.read_path(&path).map(|b| b.to_vec());
                    bytes.map_err(|e| format!("{path}: {e}"))
                });
                read.and_then(|r| r)
            })
        });
        self.playback.studio.bring_race(race, reader);
        self.screen.picture.clear_lines();
        self.screen.picture.garage.retry();
    }

    /// The ghosts' part of a frame, before the picture: keys, loading, and the bar under the picture.
    pub(super) fn ghost_frame(&mut self, ui: &mut egui::Ui) {
        if self.playback.has_race() {
            let timeline = super::ghost_bar::timeline_id();
            crate::keys::race(ui.ctx(), &self.playback.studio, timeline, self.view_id);
        }
        self.step_ghosts(ui.ctx());
        if self.playback.has_race() {
            egui::Panel::bottom("tracks_ghosts").show(ui, |ui| self.ghost_bar(ui));
        }
    }

    /// Loads one more thing the ghosts' cars need, once the track itself is complete: opening a track takes no longer because it
    /// has ghosts.
    pub(super) fn step_ghosts(&mut self, ctx: &egui::Context) {
        let picture = &self.screen.picture;
        if picture.loading.is_some() || picture.shown.is_none() || self.screen.device_lost() {
            return;
        }
        let Some(env) = self.playback.env() else {
            return;
        };
        // The recordings come first; the session asks for the next frame itself while it reads them.
        let ready = self.playback.state().is_ready();
        if ready && (self.step_cars(env) || self.step_lines()) {
            self.screen.render_needed = true;
            ctx.request_repaint();
        }
    }

    /// Loads one more thing for the cars of the ghosts that are on. Whether there was one.
    fn step_cars(&mut self, env: Environment) -> bool {
        let skins = self.playback.skins();
        if skins.is_empty() {
            return false;
        }
        if self.rigs.is_none() {
            let library = match &self.rom {
                Some(rom) => rom
                    .with_views(|_, vfs| CarLibrary::from_vfs(vfs).map_err(|e| e.to_string()))
                    .and_then(|l| l),
                None => Err("no ROM is open".into()),
            };
            self.rigs = Some(library.map(|l| Environment::ALL.map(|e| l.rig(e))));
            return true;
        }
        self.screen.load_car(env, self.playback.detailed, skins)
    }

    /// Uploads a driven line that is shown and not there yet.
    fn step_lines(&mut self) -> bool {
        if !self.playback.lines {
            return false;
        }
        // Of those that have been removed nothing is kept.
        let list: BTreeSet<LineId> = self.playback.list().into_iter().map(line_id).collect();
        self.screen.picture.lines.retain(|id, _| list.contains(id));
        let lines = &self.screen.picture.lines;
        let mut shown = self.playback.shown().into_iter();
        let Some((m, d)) = shown.find(|(m, _)| !lines.contains_key(&line_id(*m))) else {
            return false;
        };
        let put = self.screen.put_line(line_id(m), &line(&d, color(m)));
        self.stop_what_failed();
        put
    }

    /// The driven lines of this frame.
    pub(super) fn ghost_lines(&self) -> Vec<LineDraw> {
        if !self.playback.lines {
            return Vec::new();
        }
        // Close by, a line that shows through everything would only confuse.
        let through = self.on_top && self.mode != Mode::Follow;
        let shown = self.playback.shown().into_iter();
        let id = |(m, _)| LineDraw {
            id: line_id(m),
            through,
        };
        shown.map(id).collect()
    }

    pub(super) fn rig(&self) -> Option<&CarRig> {
        let env = self.playback.env()?;
        self.rigs.as_ref()?.as_ref().ok().map(|r| &r[env.index()])
    }

    /// The cars of this frame.
    pub(super) fn ghost_cars(&self) -> Vec<Placed> {
        let Some(rig) = self.rig() else {
            return Vec::new();
        };
        let painted = |skin| self.screen.picture.garage.has_paint(skin);
        self.playback.cars(rig, self.mode.needs_ghost(), painted)
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.screen.render_needed = true;
        ctx.request_repaint();
    }

    /// Beside the picture: the followed ghost's checkpoints, what is odd about the ghosts, and what can be switched on.
    pub(super) fn ghost_info(&mut self, ui: &mut egui::Ui) {
        if !self.playback.has_race() {
            return;
        }
        ui.add_space(6.0);
        ui.strong("Ghosts");
        let before = (self.playback.lines, self.playback.detailed);
        ui.checkbox(&mut self.playback.lines, "Driven lines")
            .on_hover_text("The way each ghost takes, in the colour of its medal");
        ui.checkbox(&mut self.playback.detailed, "Detailed cars")
            .on_hover_text(
                "This shows the car as in the game's replay of your last race. After hard landings its wheels can sink into \
                 the road, because the recording doesn't hold the full spring travel. Wheels that roll with the road are this \
                 viewer's addition.",
            );
        if before != (self.playback.lines, self.playback.detailed) {
            self.screen.picture.errors.lines = None;
            self.moved(ui.ctx());
        }
        for (m, d) in self.playback.shown() {
            for n in &d.notes {
                let text = format!("{}: {n}", self.playback.name(m));
                ui.colored_label(ui.visuals().warn_fg_color, text);
            }
        }
        self.splits(ui);
        ui.weak(
            "A ghost holds where the car was, how it leaned and how it was steered. It doesn't hold which buttons were \
             pressed.",
        );
    }

    fn splits(&mut self, ui: &mut egui::Ui) {
        let Some((focus, _)) = self.playback.focus() else {
            return;
        };
        let versus = self.playback.versus().map(|(m, _)| m);
        let mut chosen = versus;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} against", self.playback.name(focus)));
            let others = self.playback.list().into_iter().filter(|k| *k != focus);
            for k in others {
                ui.selectable_value(&mut chosen, Some(k), self.playback.name_inside(k));
            }
        });
        if let Some(m) = chosen.filter(|_| chosen != versus) {
            self.playback.versus = m;
        }
        let (Some((k, d)), other) = (self.playback.focus(), self.playback.versus()) else {
            return;
        };
        let passed = d.live(self.playback.ticks_of(k)).passed;
        egui::Grid::new("tracks_splits")
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                for (i, s) in d.splits.iter().enumerate() {
                    let text = |t: String| {
                        let t = egui::RichText::new(t);
                        if i < passed { t.strong() } else { t.weak() }
                    };
                    ui.label(text(point_name(s.point)))
                        .on_hover_text("The number is the one on the track's markers.");
                    ui.label(text(raw_time(s.time_raw)).monospace());
                    match other.as_ref().and_then(|(_, o)| gap(s, o)) {
                        Some(g) => gap_text(ui, &g),
                        None => {
                            ui.label("");
                        }
                    }
                    ui.end_row();
                }
            });
    }

    pub(super) fn ghost_options(&mut self, ui: &mut egui::Ui) {
        if !self.playback.has_race() {
            return;
        }
        let p = &mut self.playback;
        let before = (p.hide_overlaps, p.names);
        ui.checkbox(&mut p.hide_overlaps, "Hide ghosts that overlap")
            .on_hover_text(
                "Where cars are in the same place, the game shows only one of them, else they would flicker through each \
                 other. At the start all three are in one place.",
            );
        ui.checkbox(&mut p.names, "Names over the ghosts");
        if before != (p.hide_overlaps, p.names) {
            self.moved(ui.ctx());
        }
    }

    /// For people who know the files.
    pub(super) fn ghost_technical(&self, ui: &mut egui::Ui) {
        let Some(source) = self.playback.race().map(|r| r.source) else {
            return;
        };
        ui.add_space(6.0);
        for k in self.playback.list() {
            // Where it is in the game's files, or its name.
            let path = match k {
                GhostKey::Medal(medal) => MedalGhost { source, medal }.path().unwrap_or_default(),
                GhostKey::Number(_) => self.playback.name(k),
            };
            let skin = self.playback.skin(k);
            match self.playback.recording(k) {
                None | Some(Recording::Waiting | Recording::Reading(_)) => {
                    ui.label(format!("{path}: not read yet"));
                }
                Some(Recording::Failed(e)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
                Some(Recording::Ready(d)) => {
                    let g = &d.ghost;
                    let end = match g.end() {
                        StreamEnd::Declared => "complete".to_owned(),
                        StreamEnd::CheckStopped(s) | StreamEnd::Damaged(s) => format!(
                            "ends at record {} (byte {}): {}",
                            s.record,
                            s.offset,
                            s.reason.text()
                        ),
                    };
                    ui.label(format!(
                        "{path}: {} records, one per frame, {end}; {} bytes after them; {:.0} u long; wears skin folder {skin}",
                        g.records().len(),
                        g.leftover_bytes(),
                        d.length(),
                    ));
                }
            }
        }
        ui.weak(
            "The game picks three of the first 13 skins at random, never the one you drive with yourself. This viewer \
             doesn't know yours, and a track always has the same three here.",
        );
        if let Some(Err(e)) = &self.rigs {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        for p in self.screen.picture.garage.problems() {
            ui.colored_label(ui.visuals().warn_fg_color, p);
        }
    }

    /// The names over the cars, but for the one the camera is behind. They make room for the labels at `taken` and for each
    /// other, the first of the list first; one that finds no room is left out.
    pub(super) fn ghost_names(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        camera: &Camera,
        cars: &[Placed],
        taken: &mut Vec<egui::Rect>,
    ) {
        if !self.playback.names {
            return;
        }
        let followed = self.playback.focus().map(|(m, _)| m);
        for c in cars {
            if self.mode == Mode::Follow && followed == Some(c.key) {
                continue;
            }
            let mut at = c.parts.body.m[3].map(|v| v as f32 / 4096.0);
            at[1] += NAME_HEIGHT;
            if let Some(p) = project(rect, camera, at) {
                let name = self.playback.name(c.key);
                taken.extend(super::draw_label(ui, rect, p, &name, color(c.key), taken));
            }
        }
    }

    /// Shows ghosts by their medals (`gold,silver`; the first is followed) at a race time in seconds, as the command line asks.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_ghosts(
        &mut self,
        medals: Option<&str>,
        seconds: Option<f64>,
    ) -> Result<(), String> {
        use tmds_session::{GhostsFollow, GhostsSet, Moment, PlaybackPause, PlaybackSeek};
        if !self.playback.has_race() {
            return Err("this track has no ghosts, only the 90 races have".into());
        }
        let studio = self.playback.studio.clone();
        if let Some(list) = medals {
            let mut on = [false; 3];
            let mut first = None;
            for name in list.split(',') {
                let m = Medal::parse(name.trim()).ok_or("no such medal (bronze, silver, gold)")?;
                on[m.index()] = true;
                first = first.or(Some(m));
            }
            for m in Medal::ALL {
                let on = on[m.index()];
                if on != self.playback.is_on(m) {
                    studio.send_at_start(GhostsSet {
                        shown: on.into(),
                        ..GhostsSet::of(m)
                    });
                }
            }
            let first = first.unwrap_or(Medal::Gold);
            if studio.read().stage.followed != GhostKey::Medal(first) {
                studio.send_at_start(GhostsFollow::of(first));
            }
        }
        if let Some(s) = seconds {
            studio.send_at_start(PlaybackSeek::of(Moment::RaceS(s)));
        }
        if studio.read().stage.transport.playing {
            studio.send_at_start(PlaybackPause {});
        }
        self.set_mode(Mode::Follow);
        Ok(())
    }
}
