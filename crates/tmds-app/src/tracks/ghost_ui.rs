//! The Tracks view's ghosts besides the bar ([`super::ghost_bar`]): handing the race to the session, loading the cars, the details
//! beside the picture. The lines are in [`super::ghost_lines`], the names in the picture in [`super::over`].

use std::sync::Arc;

use eframe::egui;
use tmds_core::cars::{CarLibrary, CarRig};
use tmds_core::ghosts::{Medal, MedalGhost, StreamEnd};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Medals, Track};
use tmds_session::{GhostKey, Placed, Race, Recording, point_name};

use super::garage::Car;
use super::picture::TrackPicture;
use super::{TracksView, scene};

/// The colours of gaps.
const AHEAD: egui::Color32 = egui::Color32::from_rgb(80, 205, 225);
const BEHIND: egui::Color32 = egui::Color32::from_rgb(235, 120, 100);

/// The colour of a ghost's line, name and marks while nobody has chosen one ([`super::ghosts::Playback::color`]). The project's own take turns.
pub fn usual_color(key: GhostKey) -> [u8; 3] {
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
pub fn gap_color(gap: &str) -> egui::Color32 {
    if gap.starts_with('-') { AHEAD } else { BEHIND }
}

pub fn gap_text(ui: &mut egui::Ui, gap: &str) {
    ui.monospace(egui::RichText::new(gap).color(gap_color(gap)))
        .on_hover_text("- is ahead, + is behind, as in the game");
}

impl From<&Placed> for Car {
    fn from(p: &Placed) -> Self {
        Self {
            skin: p.skin,
            parts: p.parts,
            shadow: p.shadow,
            lamps: None,
            solid: p.solid,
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
        let opened = self.opened.as_ref();
        // What is copied from it has the game's blocks.
        let bare = opened.map(|o| Arc::clone(&o.bare));
        self.playback.studio.bring_shown(bare);
        let track = opened.map(|o| Arc::clone(&o.track));
        let race = track.map_or_else(|| self.no_race(), |t| self.drive_on(t));
        self.no_drive = race.err().map(|e| e.message);
        self.screen.picture.lines.clear();
        self.screen.picture.garage.retry();
    }

    fn no_race(&self) -> Result<(), tmds_session::Error> {
        self.driven.replace(None);
        self.playback.studio.bring_race(None, None);
        Ok(())
    }

    /// From now on this track is the one that is driven on, whoever has built it and wherever it lies: one of the game, of a save, of a file, or one that is
    /// being built just now. It has to be placed with the balloons that are shown (`self.options`). The session knows a built one by its layout, so its ghosts and the
    /// drives held for it are there again whenever the same layout is.
    ///
    /// # Errors
    /// [`Race::of`] says why, for the person. Then no race is open.
    pub(super) fn drive_on(&self, track: Arc<Track>) -> Result<(), tmds_session::Error> {
        let super::DataState::Ready(data) = &self.state else {
            return self.no_race();
        };
        let chase = *data.library.chase1_params(track.placement.environment);
        let race = match Race::of(Arc::clone(&track), chase) {
            Ok(race) => race,
            Err(e) => {
                self.no_race()?;
                return Err(e);
            }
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
        self.playback.studio.bring_race(Some(race), reader);
        let balloon = self.options.balloon_variant;
        self.driven.replace(Some((track, balloon)));
        self.playback.studio.bring_grounds(balloon, self.grounds());
        Ok(())
    }

    /// What somebody should know before they drive on the open track. It stays there, however many have driven.
    fn before_the_drive(&self) -> Option<String> {
        let o = self.opened.as_ref()?;
        match &o.own {
            Some(own) => own.before_the_drive(),
            None if o.track.source.kind == tmds_core::tracks::TrackKind::Puzzle => {
                Some(scene::PUZZLE_AS_GIVEN.into())
            }
            None => None,
        }
    }

    /// The ghosts' part of a frame, before the picture: keys, loading, and the bar under the picture.
    pub(super) fn ghost_frame(&mut self, ui: &mut egui::Ui) {
        self.ghost_keys(ui);
        if self.playback.has_race() {
            if self.is_editing() {
                self.editor_panel(ui);
                return;
            }
            egui::Panel::bottom("tracks_ghosts").show(ui, |ui| self.ghost_bar(ui));
            self.puzzle_line(ui);
            self.kept_line(ui);
        }
    }

    /// What is to be known before somebody drives here, and beside a puzzle the way to its missing blocks.
    pub(super) fn puzzle_line(&mut self, ui: &mut egui::Ui) {
        let Some(text) = self.before_the_drive() else {
            return;
        };
        let puzzle = self.opened.as_ref().map(|o| o.track.source);
        let puzzle = puzzle.filter(|t| t.puzzle() == Some(*t));
        // Beside the puzzle there is the same button.
        let puzzle = puzzle.filter(|_| !self.panels.is_some_and(|p| p.info));
        egui::Panel::bottom("tracks_before").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(puzzle) = puzzle {
                    self.solve_button(ui, puzzle);
                }
                ui.weak(text);
            });
        });
    }

    /// Without the bar.
    pub(super) fn ghost_keys(&mut self, ui: &mut egui::Ui) {
        // It stays on its track as long as somebody looks at the two.
        let versus = Some(self.playback.versus);
        self.playback.studio.tell_compared(versus);
        if self.playback.has_race() {
            let timeline = if self.is_editing() {
                super::editor::surface_id()
            } else {
                super::ghost_bar::timeline_id()
            };
            // Whoever changes a run, or chooses what is to be in a video, means something else.
            let may_drive = !self.is_editing() && !self.has_film_card();
            let studio = &self.playback.studio;
            crate::keys::race(ui.ctx(), studio, timeline, self.view_id, may_drive);
        }
        self.step_ghosts(ui.ctx());
    }

    /// Loads one more thing the ghosts' cars need, once the track itself is complete: opening a track takes no longer because it
    /// has ghosts. Whether there was one.
    pub(super) fn step_ghosts(&mut self, ctx: &egui::Context) -> bool {
        let picture = &self.screen.picture;
        if picture.loading.is_some() || picture.shown.is_none() || self.screen.device_lost() {
            return false;
        }
        let Some(env) = self.playback.env() else {
            return false;
        };
        // The recordings come first; the session asks for the next frame itself while it reads them.
        let ready = self.playback.state().is_ready();
        let any = ready && (self.step_cars(env) || self.step_lines());
        if any {
            self.screen.render_needed = true;
            ctx.request_repaint();
        }
        any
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
        if self
            .screen
            .load_car(env, self.playback.detailed, skins.iter().copied())
        {
            return true;
        }
        // Those that are drawn together are always the simple ones.
        let is_crowd = {
            let s = self.playback.state();
            let shown = s.race.iter().flat_map(|r| r.shown(&s.doc));
            shown.count() > super::garage::NEAREST
        };
        is_crowd && self.screen.load_car(env, false, skins)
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
        let following = self.mode.needs_ghost() && !self.is_driving();
        let mut cars = self.playback.cars(rig, following, painted);
        cars.retain_mut(|c| {
            let (is_seen, has_shadow) = self.beside_the_driver(c.parts.body.m[3]);
            c.shadow &= has_shadow;
            is_seen
        });
        cars
    }

    pub(super) fn moved(&mut self, ctx: &egui::Context) {
        self.screen.render_needed = true;
        ctx.request_repaint();
    }

    /// This part of the ghosts' page alone, as the recorded walks have it.
    #[cfg(test)]
    pub(super) fn ghost_info(&mut self, ui: &mut egui::Ui) {
        if !self.playback.has_race() {
            return;
        }
        ui.add_space(6.0);
        ui.strong("Ghosts");
        self.ghost_more(ui);
    }

    /// The driven lines, how the cars look, what is odd about the ghosts, and the followed ghost's checkpoints.
    pub(super) fn ghost_more(&mut self, ui: &mut egui::Ui) {
        self.lines_option(ui);
        let before = self.playback.detailed;
        ui.checkbox(&mut self.playback.detailed, "Detailed cars")
            .on_hover_text(
                "This shows the car as in the game's replay of your last race. After hard landings its wheels can sink into \
                 the road, because the recording doesn't hold the full spring travel. Wheels that roll with the road are this \
                 viewer's addition.",
            );
        if before != self.playback.detailed {
            self.moved(ui.ctx());
        }
        for (m, d) in self.playback.shown() {
            for n in &d.notes {
                let text = format!("{}: {n}", self.playback.name(m));
                ui.colored_label(ui.visuals().warn_fg_color, text);
            }
        }
        self.splits(ui);
        let is_medal = |(k, _): (GhostKey, _)| k.medal().is_some();
        if self.playback.focus().is_none_or(is_medal) {
            ui.weak(
                "A ghost holds where the car was, how it leaned and how it was steered. It doesn't hold which buttons were \
                 pressed.",
            );
        }
    }

    fn splits(&mut self, ui: &mut egui::Ui) {
        let Some((focus, _)) = self.playback.focus() else {
            return;
        };
        let versus = self.playback.versus().map(|(m, _)| m);
        let mut chosen = versus;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} against", self.playback.name(focus)));
            // Of many, those that somebody would look for here; every other one can be compared from the list.
            let all = self.playback.list();
            let is_long = all.len() > super::ghost_list::FEW;
            let others = all
                .into_iter()
                .filter(|k| *k != focus && (!is_long || k.medal().is_some() || Some(*k) == versus));
            for k in others {
                ui.selectable_value(&mut chosen, Some(k), self.playback.name_inside(k));
            }
        });
        if let Some(m) = chosen.filter(|_| chosen != versus) {
            self.playback.versus = m;
            self.screen.render_needed = true;
        }
        let (Some((k, d)), other) = (self.playback.focus(), self.playback.versus()) else {
            return;
        };
        let other = other.map(|(o, _)| o);
        if other.is_some_and(|o| self.playback.state().start_apart(k, o)) {
            // Only then the two are not the same.
            ui.horizontal_wrapped(|ui| {
                let p = &mut self.playback;
                ui.selectable_value(&mut p.on_the_timeline, false, "Race time")
                    .on_hover_text("Who drives faster: each counted from its own start");
                ui.selectable_value(&mut p.on_the_timeline, true, "On the timeline")
                    .on_hover_text(
                        "Who is there first when you watch both, though they do not start together",
                    );
            });
        }
        let passed = d.live(self.playback.ticks_of(k)).passed;
        egui::Grid::new("tracks_splits")
            .min_row_height(crate::phone::TEXT_ROW)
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
                    match other.and_then(|o| self.playback.gap(s, k, o)) {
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
        self.smooth_option(
            ui,
            "Glide between the recorded moments",
            "For screens that show more than 60 pictures a second. The game shows each recorded moment as it is; the pictures between them \
             are this viewer's addition.",
        );
        let w = &mut crate::widgets::Widgets::new(ui, &self.playback.studio);
        super::drive::pixels_switch(&self.playback, w, false);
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

    /// Shows ghosts by their medals (`gold,silver`; the first is followed) at a race time in seconds, as the command line asks.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_ghosts(
        &mut self,
        medals: Option<&str>,
        seconds: Option<f64>,
    ) -> Result<(), String> {
        use tmds_session::{GhostsFollow, GhostsSet, Moment, PlaybackPause, PlaybackSeek};
        let has_medals = {
            let s = self.playback.state();
            let mut all = s.race.iter().flat_map(|r| &r.ghosts);
            all.any(|e| e.key.medal().is_some())
        };
        if !has_medals {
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
        self.set_mode(super::Mode::Follow);
        Ok(())
    }
}
