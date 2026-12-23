//! The Tracks view's ghosts: loading them once the track is there, the bar with the play button and the timeline, the
//! details beside the picture, and the keys. What it all means is in [`super::ghosts`].

use eframe::egui;
use tmds_core::cars::{CarLibrary, CarRig};
use tmds_core::ghosts::{Medal, MedalGhost, StreamEnd, TICK, load_ghost};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Medals, Track};
use tmds_render::Camera;

use super::camera::Mode;
use super::garage::Placed;
use super::ghosts::{Driver, LONG_STEP, Race, SPEEDS, gap, point_name};
use super::{Opened, TracksView, project, scene};
use crate::viewers::swatch;

/// The timeline's id, which decides what the arrow keys do.
const TIMELINE: &str = "tracks_timeline";
/// The bar's width from which everything but the timeline fits one row, and from which the ghosts' buttons and the live line
/// need one row each.
const ONE_ROW: f32 = 1240.0;
const TWO_ROWS: f32 = 640.0;
/// Room for a ghost's colour, name and time.
const GHOST_WIDTH: f32 = 135.0;
/// The timeline's height; higher where the bar is as narrow as on a phone, for a finger.
const TIMELINE_HEIGHT: [f32; 2] = [24.0, 40.0];

/// A part of the live line.
#[derive(Clone, Copy, PartialEq)]
enum LinePart {
    /// Clock, speed and lap.
    Now,
    /// The last checkpoint and the gap there.
    Last,
}

/// How high above a car its name is (u).
const NAME_HEIGHT: f32 = 2.4;

/// The colours of gaps.
const AHEAD: egui::Color32 = egui::Color32::from_rgb(80, 205, 225);
const BEHIND: egui::Color32 = egui::Color32::from_rgb(235, 120, 100);

/// A medal's name at the start of a line.
pub fn title(m: Medal) -> &'static str {
    match m {
        Medal::Bronze => "Bronze",
        Medal::Silver => "Silver",
        Medal::Gold => "Gold",
    }
}

fn color(m: Medal) -> [u8; 3] {
    [scene::BRONZE, scene::SILVER, scene::GOLD][m.index()]
}

fn raw_time(raw: u32) -> String {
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

/// The sign for play, or for pause, at the left of a button.
fn play_symbol(ui: &egui::Ui, button: egui::Rect, playing: bool) {
    let color = ui.visuals().strong_text_color();
    let c = egui::pos2(button.left() + 20.0, button.center().y);
    let at = |x: f32, y: f32| egui::pos2(c.x + x, c.y + y);
    if playing {
        for x in [-6.0, 1.0] {
            let bar = egui::Rect::from_min_max(at(x, -7.0), at(x + 4.0, 7.0));
            ui.painter().rect_filled(bar, 1.0, color);
        }
    } else {
        let triangle = vec![at(-5.0, -8.0), at(8.0, 0.0), at(-5.0, 8.0)];
        let none = egui::Stroke::NONE;
        ui.painter()
            .add(egui::Shape::convex_polygon(triangle, color, none));
    }
}

impl TracksView {
    /// The ghosts of a track that has just been opened, waiting at the start.
    pub(super) fn open_ghosts(&mut self) {
        let race = match (&self.state, &self.opened) {
            (super::DataState::Ready(data), Some(Opened { track, .. })) => {
                let env = track.table.environment;
                Race::new(track.source, env, *data.library.chase1_params(env))
            }
            _ => None,
        };
        self.playback.open(race);
        self.ghost_lines = [None, None, None];
        self.errors.lines = None;
        self.garage.retry();
    }

    /// The ghosts' part of a frame, before the picture: keys, loading, the clock, and the bar under the picture.
    pub(super) fn ghost_frame(&mut self, ui: &mut egui::Ui) {
        self.ghost_keys(ui.ctx());
        self.step_ghosts(ui.ctx());
        self.advance_ghosts(ui);
        if self.playback.race.is_some() {
            egui::Panel::bottom("tracks_ghosts").show(ui, |ui| self.ghost_bar(ui));
        }
    }

    /// Loads one more thing the ghosts need, once the track itself is complete: opening a track takes no longer because it
    /// has ghosts.
    pub(super) fn step_ghosts(&mut self, ctx: &egui::Context) {
        if self.loading.is_some() || self.device_lost() {
            return;
        }
        let Some(config) = self.shown.as_ref().map(|s| s.plan.config) else {
            return;
        };
        let Some(race) = &self.playback.race else {
            return;
        };
        let (env, skins) = (race.env, race.skins);
        let next = self.playback.next_to_decode();
        let shown = next.filter(|m| self.playback.on[m.index()]);
        let on = self.playback.on;
        let did = if let Some(m) = shown {
            self.decode(m);
            true
        } else if self.step_garage(env, config, on, skins) {
            true
        } else if let Some(m) = next {
            self.decode(m);
            true
        } else {
            self.step_lines()
        };
        if did {
            self.render_needed = true;
            ctx.request_repaint();
        }
    }

    pub(super) fn decode(&mut self, medal: Medal) {
        let (Some(race), Some(opened)) = (&mut self.playback.race, &self.opened) else {
            return;
        };
        let id = MedalGhost {
            source: race.source,
            medal,
        };
        let ghost = match &self.rom {
            Some(rom) => rom
                .with_views(|_, vfs| load_ghost(vfs, &id).map_err(|e| e.to_string()))
                .and_then(|g| g),
            None => Err("no ROM is open".into()),
        };
        race.drivers[medal.index()] = Some(ghost.and_then(|g| Driver::on_track(g, &opened.track)));
        if self.playback.is_ready() {
            // A moment that was asked for before may be past the end.
            self.playback.seek(self.playback.ticks());
        }
    }

    fn step_garage(
        &mut self,
        env: Environment,
        config: tmds_render::presets::RaceConfig,
        on: [bool; 3],
        skins: [u8; 3],
    ) -> bool {
        if on == [false; 3] {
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
        let library = &self.library;
        let mut renderer = self.gpu.as_ref().map(|g| g.shared.renderer.borrow_mut());
        let skins = skins.into_iter().zip(on).filter(|(_, on)| *on);
        self.garage.step(
            env,
            config,
            self.playback.detailed,
            skins.map(|(s, _)| s),
            &|p| library.read(p),
            renderer.as_deref_mut(),
        )
    }

    /// Uploads a driven line that is shown and not there yet.
    fn step_lines(&mut self) -> bool {
        let Some(gpu) = self.gpu.as_ref().filter(|_| self.playback.lines) else {
            return false;
        };
        let lines = &self.ghost_lines;
        let missing = self
            .playback
            .shown()
            .find(|(m, _)| lines[m.index()].is_none());
        let Some((m, d)) = missing else { return false };
        let line = d.line(color(m));
        let uploaded = gpu.shared.renderer.borrow_mut().upload_overlay(&line);
        match uploaded {
            Ok(g) => self.ghost_lines[m.index()] = Some(g),
            Err(e) => self.fail_lines(&e.to_string()),
        }
        true
    }

    /// Switches the driven lines off, so that they are not tried again in every frame.
    pub(super) fn fail_lines(&mut self, error: &str) {
        self.playback.lines = false;
        self.ghost_lines = [None, None, None];
        self.errors.lines = Some(format!("The driven lines cannot be shown: {error}"));
    }

    pub(super) fn rig(&self) -> Option<&CarRig> {
        let env = self.playback.race.as_ref()?.env;
        self.rigs.as_ref()?.as_ref().ok().map(|r| &r[env.index()])
    }

    /// The cars of this frame, by medal.
    pub(super) fn ghost_cars(&self) -> [Option<Placed>; 3] {
        let Some(rig) = self.rig() else {
            return [None; 3];
        };
        let painted = |skin| self.garage.has_paint(skin);
        self.playback.cars(rig, self.mode.needs_ghost(), painted)
    }

    /// Lets the clock run, and asks for the next frame while it does.
    fn advance_ghosts(&mut self, ui: &egui::Ui) {
        let stuck = self.gpu.as_ref().is_some_and(|g| g.is_stuck());
        if !self.playback.is_running() || self.loading.is_some() || stuck || self.device_lost() {
            return;
        }
        let dt = ui.input(|i| i.stable_dt);
        self.render_needed |= self.playback.advance(f64::from(dt));
        // Also after the last step, for the panels.
        ui.ctx().request_repaint();
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.render_needed = true;
        ctx.request_repaint();
    }

    /// Play or pause. From the view of the whole track in which a track opens, the camera goes behind the car: from up there
    /// it is a dot. Not once the user has chosen a camera or turned this one, and wherever the clock is.
    fn toggle_play(&mut self, ctx: &egui::Context) {
        self.playback.toggle();
        let chosen = self.camera_chosen || !self.orbit_untouched;
        if self.playback.playing && self.mode == Mode::Overview && !chosen {
            self.set_mode(Mode::Follow);
        }
        self.moved(ctx);
    }

    /// Space plays and pauses, comma and full stop go one moment back and on. So do the arrow keys, unless the picture has
    /// the keyboard, where they move the camera. Not while a button or a list has it.
    fn ghost_keys(&mut self, ctx: &egui::Context) {
        if self.playback.race.is_none() || ctx.text_edit_focused() {
            return;
        }
        let timeline = egui::Id::unique(TIMELINE);
        let focused = ctx.memory(|m| m.focused());
        if focused.is_some_and(|f| f != timeline && Some(f) != self.view_id) {
            return;
        }
        let arrows = focused.is_none() || focused == Some(timeline);
        let (space, steps) = ctx.input_mut(|i| {
            use egui::{Key, Modifiers};
            let mut count = |m, k| i.count_and_consume_key(m, k) as i32;
            let mut steps =
                count(Modifiers::NONE, Key::Period) - count(Modifiers::NONE, Key::Comma);
            if arrows {
                let long = count(Modifiers::SHIFT, Key::ArrowRight)
                    - count(Modifiers::SHIFT, Key::ArrowLeft);
                steps += long * LONG_STEP;
                steps += count(Modifiers::NONE, Key::ArrowRight)
                    - count(Modifiers::NONE, Key::ArrowLeft);
            }
            // Once per press: a key that is held repeats, and the race would start and stop all the time.
            let mut presses = 0;
            i.events.retain(|e| match e {
                egui::Event::Key {
                    key: Key::Space,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } if modifiers.is_none() => {
                    presses += u32::from(!repeat);
                    false
                }
                _ => true,
            });
            (presses, steps)
        });
        if space % 2 == 1 {
            self.toggle_play(ctx);
        }
        if steps != 0 {
            self.playback.step(steps);
            self.moved(ctx);
        }
    }

    /// Under the picture: play, the timeline, and which ghosts are shown. Its height and the places of its buttons depend on
    /// the width alone, or a click would miss the button that has just moved, and the picture would change its size.
    fn ghost_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(4.0);
        let anyone = self.playback.focus().is_some();
        // In one row where there is room for all of it, else each in its own, which may wrap.
        if ui.available_width() >= ONE_ROW {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(anyone, |ui| self.transport(ui));
                ui.separator();
                self.medals(ui, &ctx);
                self.follow(ui, &ctx);
            });
        } else {
            ui.add_enabled_ui(anyone, |ui| {
                ui.horizontal_wrapped(|ui| self.transport(ui));
            });
            if ui.available_width() >= TWO_ROWS {
                ui.horizontal(|ui| {
                    self.medals(ui, &ctx);
                    self.follow(ui, &ctx);
                });
            } else {
                ui.horizontal_wrapped(|ui| self.medals(ui, &ctx));
                ui.horizontal(|ui| self.follow(ui, &ctx));
            }
        }
        self.timeline(ui);
        // What changes while a ghost drives never wraps. Where it is too long for one line it has two.
        let line = |ui: &mut egui::Ui, parts: &[LinePart]| {
            let size = egui::vec2(ui.available_width(), 24.0);
            let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            let mut line = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(layout));
            line.set_clip_rect(row.intersect(ui.clip_rect()));
            for part in parts {
                self.live_text(&mut line, *part);
            }
        };
        if ui.available_width() >= TWO_ROWS {
            line(ui, &[LinePart::Now, LinePart::Last]);
        } else {
            line(ui, &[LinePart::Now]);
            line(ui, &[LinePart::Last]);
        }
        ui.add_space(2.0);
    }

    fn transport(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let playing = self.playback.playing;
        let text = if playing { "Pause" } else { "Play" };
        // Room for the symbol, which egui's fonts do not have.
        let text = egui::RichText::new(format!("      {text}")).size(18.0);
        let play = egui::Button::new(text.strong()).min_size(egui::vec2(112.0, 30.0));
        let r = ui.add(play).on_hover_text("Space");
        play_symbol(ui, r.rect, playing);
        if r.clicked() {
            self.toggle_play(&ctx);
        }
        if ui
            .button("Restart")
            .on_hover_text("Back to the start")
            .clicked()
        {
            self.playback.restart();
            self.moved(&ctx);
        }
        for (text, step, hover) in [
            ("‹", -1, "One moment back (comma)"),
            ("›", 1, "One moment on (full stop)"),
        ] {
            if ui.button(text).on_hover_text(hover).clicked() {
                self.playback.step(step);
                self.moved(&ctx);
            }
        }
        let before = self.playback.speed;
        for (speed, label) in SPEEDS {
            let r = ui.selectable_value(&mut self.playback.speed, speed, label);
            if speed < 1.0 {
                r.on_hover_text(
                    "Slow motion. The car glides from one recorded moment to the next, which this viewer adds.",
                );
            }
        }
        if before != self.playback.speed {
            self.moved(&ctx);
        }
    }

    /// The followed ghost's clock, speed, lap and last checkpoint.
    fn live_text(&self, ui: &mut egui::Ui, part: LinePart) {
        let Some((m, d)) = self.playback.focus() else {
            if part == LinePart::Last {
                return;
            }
            let waiting = self.playback.race.is_some() && self.playback.on != [false; 3];
            let failed = waiting && self.playback.is_ready();
            ui.weak(if failed {
                "This ghost cannot be read. Technical details say why."
            } else if waiting {
                "Loading the ghosts…"
            } else {
                "No ghost is shown."
            });
            return;
        };
        let l = self.playback.live(d);
        if part == LinePart::Last {
            self.last_split(ui, d, &l);
            return;
        }
        swatch(ui, color(m));
        // Of one width whatever the digits are, so that nothing beside it jumps.
        let clock = egui::RichText::new(l.clock.to_string())
            .monospace()
            .size(18.0);
        ui.label(clock.strong()).on_hover_text(
            "The race time as the game shows it. It stops at the finish, while the car rolls on.",
        );
        ui.monospace(format!("{:3} km/h", l.kmh))
            .on_hover_text("What the game's speedometer would show");
        if l.lap.1 > 1 {
            ui.label(format!("Lap {} of {}", l.lap.0, l.lap.1));
        }
    }

    /// The last checkpoint, the gap there, and whether the race or the recording is over.
    fn last_split(&self, ui: &mut egui::Ui, d: &Driver, l: &super::ghosts::Live) {
        let last = l.passed.checked_sub(1).and_then(|i| d.splits.get(i));
        if let Some(s) = last {
            let name = if l.finished {
                "Finished".to_owned()
            } else {
                point_name(s.point)
            };
            ui.label(name);
            if let Some((other, o)) = self.playback.versus()
                && let Some(gap) = gap(s, o)
            {
                self.gap_text(ui, &gap);
                ui.weak(format!("to {}", other.name()));
            }
        }
        if l.ended && !l.finished {
            ui.label("The recording ends here.");
        }
    }

    /// A gap in the game's colours: cyan is ahead, red behind (`SplitTimeDisplay::setAhead`, `setBehind`).
    fn gap_text(&self, ui: &mut egui::Ui, gap: &str) {
        let color = if gap.starts_with('-') { AHEAD } else { BEHIND };
        ui.monospace(egui::RichText::new(gap).color(color))
            .on_hover_text("- is ahead, + is behind, as in the game");
    }

    fn timeline(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let narrow = usize::from(ui.available_width() < TWO_ROWS);
        let size = egui::vec2(ui.available_width().max(60.0), TIMELINE_HEIGHT[narrow]);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let id = egui::Id::unique(TIMELINE);
        let end = self.playback.end();
        let sense = if end > 0.0 {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::hover()
        };
        let r = ui.interact(rect, id, sense);
        let rail = rect.shrink2(egui::vec2(9.0, 0.0));
        let ticks_at = |x: f32| f64::from((x - rail.left()) / rail.width().max(1.0)) * end;
        self.playback.held = r.is_pointer_button_down_on();
        if self.playback.held {
            r.request_focus();
            if let Some(p) = r.interact_pointer_pos() {
                self.playback.seek(ticks_at(p.x).round());
                self.moved(&ctx);
            }
        }
        if r.has_focus() {
            // Its arrow keys step; see `ghost_keys`.
            let filter = egui::EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        let now = self.playback.ticks();
        let time = |ticks: f64| scene::time_text((ticks as i32).saturating_mul(TICK));
        r.widget_info(|| {
            let seconds = now * f64::from(TICK) / 4096.0;
            egui::WidgetInfo::slider(end > 0.0, seconds, "Time")
        });

        let x_at = |ticks: f64| rail.left() + (ticks / end.max(1.0)) as f32 * rail.width();
        let v = ui.visuals();
        let painter = ui.painter();
        let bar = |from: f32, to: f32| {
            let y = rect.center().y;
            egui::Rect::from_min_max(egui::pos2(from, y - 3.0), egui::pos2(to, y + 3.0))
        };
        painter.rect_filled(bar(rail.left(), rail.right()), 3.0, v.extreme_bg_color);
        let focus = self.playback.focus();
        let marks = || {
            focus
                .into_iter()
                .flat_map(|(_, d)| d.splits.iter().map(|s| (s, d.tick_of(s))))
        };
        if let Some((_, finish)) = marks().last() {
            // The race; what follows is the car rolling out.
            let to = x_at(finish.min(end));
            painter.rect_filled(bar(rail.left(), to), 3.0, v.widgets.inactive.bg_fill);
        }
        painter.rect_filled(bar(rail.left(), x_at(now)), 3.0, v.selection.bg_fill);
        let mark_color = focus.map_or(v.text_color(), |(m, _)| {
            let [r, g, b] = color(m);
            egui::Color32::from_rgb(r, g, b)
        });
        for (_, at) in marks() {
            let x = x_at(at);
            if x <= rail.right() + 1.0 {
                let stroke = egui::Stroke::new(2.0, mark_color);
                painter.vline(x, rect.top() + 3.0..=rect.bottom() - 3.0, stroke);
            }
        }
        if end > 0.0 {
            let w = ui.style().interact(&r);
            let centre = egui::pos2(x_at(now), rect.center().y);
            painter.circle(centre, 7.0, w.bg_fill, w.fg_stroke);
        }
        if r.has_focus() {
            let stroke = v.selection.stroke;
            painter.rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
        }
        if let Some(p) = r.hover_pos().filter(|_| end > 0.0) {
            let near = marks().find(|(_, at)| (x_at(*at) - p.x).abs() < 5.0);
            let text = match near {
                Some((s, _)) => format!("{}: {}", point_name(s.point), raw_time(s.time_raw)),
                None => time(ticks_at(p.x).clamp(0.0, end)),
            };
            r.on_hover_text_at_pointer(text);
        }
    }

    /// Which ghosts are shown.
    fn medals(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label("Ghosts").on_hover_text(
            "The recorded drives that you race against in the game. Beat one to win its medal.",
        );
        let before = self.playback.on;
        for m in Medal::ALL.into_iter().rev() {
            let time = self.opened.as_ref().and_then(|o| goal(&o.track, m));
            // The colour and its box stay in one row.
            if ui.available_size_before_wrap().x < GHOST_WIDTH {
                ui.end_row();
                ui.set_row_height(ui.spacing().interact_size.y);
            }
            swatch(ui, color(m));
            let text = format!("{} {}", title(m), time.unwrap_or_default());
            ui.checkbox(&mut self.playback.on[m.index()], text);
        }
        if before != self.playback.on {
            self.playback.ghosts_changed();
            self.moved(ctx);
        }
    }

    /// Which ghost is followed. All three choices are always there, so that nothing moves when a ghost is switched on.
    fn follow(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.add_space(4.0);
        ui.label("Follow").on_hover_text(
            "The ghost the camera, the clock and the details are about. The clock runs for all of them.",
        );
        let now = self.playback.focus().map(|(m, _)| m);
        for m in Medal::ALL.into_iter().rev() {
            let button = egui::Button::selectable(now == Some(m), title(m));
            let r = ui
                .add_enabled(self.playback.on[m.index()], button)
                .on_disabled_hover_text("Switch this ghost on to follow it.");
            if r.clicked() {
                self.playback.set_focus(m);
                self.moved(ctx);
            }
        }
    }

    /// Beside the picture: the followed ghost's checkpoints, what is odd about the ghosts, and what can be switched on.
    pub(super) fn ghost_info(&mut self, ui: &mut egui::Ui) {
        if self.playback.race.is_none() {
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
            self.errors.lines = None;
            self.moved(ui.ctx());
        }
        for (m, d) in self.playback.shown() {
            for n in &d.notes {
                let text = format!("{}: {n}", title(m));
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
            ui.label(format!("{} against", title(focus)));
            for m in Medal::ALL.into_iter().rev().filter(|m| *m != focus) {
                ui.selectable_value(&mut chosen, Some(m), m.name());
            }
        });
        if let Some(m) = chosen.filter(|_| chosen != versus) {
            self.playback.versus = m;
        }
        let (Some((_, d)), other) = (self.playback.focus(), self.playback.versus()) else {
            return;
        };
        let passed = self.playback.live(d).passed;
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
                    match other.and_then(|(_, o)| gap(s, o)) {
                        Some(g) => self.gap_text(ui, &g),
                        None => {
                            ui.label("");
                        }
                    }
                    ui.end_row();
                }
            });
    }

    pub(super) fn ghost_options(&mut self, ui: &mut egui::Ui) {
        if self.playback.race.is_none() {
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
        let Some(race) = &self.playback.race else {
            return;
        };
        ui.add_space(6.0);
        for m in Medal::ALL.into_iter().rev() {
            let id = MedalGhost {
                source: race.source,
                medal: m,
            };
            let path = id.path().unwrap_or_default();
            let skin = race.skins[m.index()];
            match &race.drivers[m.index()] {
                None => {
                    ui.label(format!("{path}: not read yet"));
                }
                Some(Err(e)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
                Some(Ok(d)) => {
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
        for p in self.garage.problems() {
            ui.colored_label(ui.visuals().warn_fg_color, p);
        }
    }

    /// What is wrong with the ghosts' cars, for a line over the picture.
    pub(super) fn ghost_problem(&self) -> Option<String> {
        let broken = self.garage.problems().next().is_some();
        let broken = broken || matches!(self.rigs, Some(Err(_)));
        (broken && self.playback.focus().is_some()).then(|| {
            "The ghosts' cars could not be shown completely. Technical details say why.".into()
        })
    }

    /// The names over the cars, but for the one the camera is behind. They make room for the labels at `taken` and for each
    /// other, the best medal first; one that finds no room is left out.
    pub(super) fn ghost_names(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        camera: &Camera,
        cars: &[Option<Placed>; 3],
        taken: &mut Vec<egui::Rect>,
    ) {
        if !self.playback.names {
            return;
        }
        let followed = self.playback.focus().map(|(m, _)| m);
        for m in Medal::ALL.into_iter().rev() {
            let Some(c) = &cars[m.index()] else { continue };
            if self.mode == Mode::Follow && followed == Some(m) {
                continue;
            }
            let mut at = c.parts.body.m[3].map(|v| v as f32 / 4096.0);
            at[1] += NAME_HEIGHT;
            if let Some(p) = project(rect, camera, at) {
                taken.extend(super::draw_label(ui, rect, p, title(m), color(m), taken));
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
        if self.playback.race.is_none() {
            return Err("this track has no ghosts, only the 90 races have".into());
        }
        if let Some(list) = medals {
            let mut on = [false; 3];
            let mut first = None;
            for name in list.split(',') {
                let m = Medal::parse(name.trim())
                    .ok_or_else(|| format!("no such medal: {name} (bronze, silver, gold)"))?;
                on[m.index()] = true;
                first = first.or(Some(m));
            }
            self.playback.on = on;
            self.playback.focus = first.unwrap_or(Medal::Gold);
        }
        if let Some(s) = seconds {
            self.playback.seek_seconds(s);
        }
        self.playback.playing = false;
        self.set_mode(Mode::Follow);
        Ok(())
    }
}
