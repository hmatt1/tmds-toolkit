//! Sounds view: the game's 47 sound effects, to look at, to hear and to save.
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]). The sound archive's names are read once, when the view is first
//! shown. Only the chosen effect is decoded, and its waveform is worked out again only for another width. A sound plays
//! after a click, never by itself ([`player`]), and stops when another view is shown; then the decoded one is freed.

// In a browser only the length of its fades is used, and without a device nothing at all.
#[cfg_attr(not(any(test, windows, target_os = "macos")), allow(dead_code))]
mod feed;
// Without a device there is nothing to mix for, until there is video.
#[cfg_attr(
    not(any(windows, target_os = "macos", target_arch = "wasm32")),
    allow(dead_code)
)]
mod mixer;
pub mod output;
pub mod panel;
mod player;
pub mod race;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod race_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod view_tests;
mod wav;

use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::sound::{Pcm, Playback, SOUND_DATA_PATH, SoundEffect, SoundGroup, SoundLibrary};
use web_time::Duration;

use crate::data_source::DataSource;
use crate::save::{Kind, Saver};
use crate::viewers::{Panels, SourceContext, SourceView};
use player::{Clip, Player};

/// How often the line in the waveform moves while a sound plays.
const TICK: Duration = Duration::from_millis(33);
/// What the buttons of the side panels say when pointed at.
const PANELS: [&str; 2] = [
    "Show or hide the list of sounds",
    "Show or hide what is known about this sound",
];
/// Columns of the waveform at most.
const MAX_COLUMNS: usize = 2048;

const MUSIC: &str = "The game's four pieces of music are not here yet: they are stored as notes, not as recordings, and \
                     this app cannot play notes on the game's instruments.";

pub fn open(cx: &SourceContext) -> Box<dyn SourceView> {
    Box::new(SoundsView::new(Rc::clone(&cx.source), player::player()))
}

/// Whether somebody has clicked, touched or pressed a key in this window yet. Before that no sound begins, even if it was on the last time. To be
/// asked in every picture, whatever is shown.
pub fn has_clicked(ctx: &egui::Context) -> bool {
    let id = egui::Id::unique("somebody_has_clicked");
    if ctx.data(|d| d.get_temp(id).unwrap_or(false)) {
        return true;
    }
    let is_one = |e: &egui::Event| {
        matches!(
            e,
            egui::Event::PointerButton { pressed: true, .. }
                | egui::Event::Key { pressed: true, .. }
                | egui::Event::Touch { .. }
        )
    };
    let clicks = ctx.input(|i| i.events.iter().any(is_one));
    if clicks {
        ctx.data_mut(|d| d.insert_temp(id, true));
    }
    clicks
}

/// The archive's path in the source.
fn archive_path() -> String {
    format!("rom/{SOUND_DATA_PATH}")
}

enum State {
    NotRead,
    Ready(SoundLibrary),
    Failed(String),
}

/// The chosen effect, decoded.
struct Decoded {
    index: usize,
    pcm: Result<Pcm, String>,
    /// Lowest and highest sample per column, −1 to 1.
    peaks: Vec<(f32, f32)>,
    /// How many columns were asked for.
    columns: usize,
}

struct SoundsView {
    source: Rc<dyn DataSource>,
    state: State,
    selected: usize,
    decoded: Option<Decoded>,
    player: Box<dyn Player>,
    /// The effect that is playing.
    playing: Option<usize>,
    repeat: bool,
    /// Why the last one did not play.
    error: Option<String>,
    saver: Saver,
    panels: Option<Panels>,
    /// The view's width in the last frame.
    width: f32,
    /// Bring the chosen effect into view (it was not chosen by clicking it).
    reveal: bool,
}

impl SoundsView {
    fn new(source: Rc<dyn DataSource>, player: Box<dyn Player>) -> Self {
        Self {
            source,
            state: State::NotRead,
            selected: 0,
            decoded: None,
            player,
            playing: None,
            repeat: false,
            error: None,
            saver: Saver::default(),
            panels: None,
            width: 0.0,
            reveal: false,
        }
    }

    fn read(&mut self) {
        let library = match self.source.read(&archive_path()) {
            Ok(bytes) => SoundLibrary::parse(&bytes).map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        self.state = match library {
            Ok(l) => State::Ready(l),
            Err(e) => State::Failed(format!("The sounds cannot be read: {e}")),
        };
        self.repeat = self.effect().is_some_and(loops);
    }

    fn effects(&self) -> &[SoundEffect] {
        match &self.state {
            State::Ready(l) => &l.effects,
            _ => &[],
        }
    }

    fn effect(&self) -> Option<&SoundEffect> {
        self.effects().get(self.selected)
    }

    fn choose(&mut self, index: usize) {
        if self.selected != index {
            self.stop();
            self.selected = index;
            self.repeat = self.effect().is_some_and(loops);
            self.error = None;
            self.saver.clear();
        }
    }

    /// Decodes the chosen effect, unless it is there.
    fn decode(&mut self) {
        if self
            .decoded
            .as_ref()
            .is_some_and(|d| d.index == self.selected)
        {
            return;
        }
        self.decoded = None;
        let Some(effect) = self.effect() else { return };
        let pcm = match self.source.read(&archive_path()) {
            Ok(bytes) => effect.decode(&bytes).map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        self.decoded = Some(Decoded {
            index: self.selected,
            pcm,
            peaks: Vec::new(),
            columns: 0,
        });
    }

    fn play(&mut self) {
        self.stop();
        self.error = None;
        self.decode();
        let Some(Ok(pcm)) = self.decoded.as_ref().map(|d| &d.pcm) else {
            self.error = Some("This sound could not be read.".to_owned());
            return;
        };
        let start = pcm.loop_start().unwrap_or(0);
        let clip = Arc::new(Clip::new(pcm.samples(), pcm.rate_hz(), start));
        match self.player.play(clip, self.repeat) {
            Ok(()) => self.playing = Some(self.selected),
            Err(e) => self.error = Some(e),
        }
    }

    fn stop(&mut self) {
        if self.playing.take().is_some() {
            self.player.stop();
        }
    }

    /// While a sound plays there is a next frame, whatever is shown: it moves the line and notices the end.
    fn tick(&self, ctx: &egui::Context) {
        if self.playing.is_some() {
            ctx.request_repaint_after(TICK);
        }
    }

    /// Where the sound is that plays, in samples; notices when it has ended.
    fn follow(&mut self) -> Option<f64> {
        self.playing?;
        let at = self.player.position();
        if at.is_none() {
            self.playing = None;
            // The device is not needed until the next click.
            self.player.stop();
            self.error = self.player.take_error();
        }
        at
    }

    // --- the list -----------------------------------------------------------------------------------------------

    /// Returns whether a sound's name was clicked. Its play button is for listening from here.
    fn list(&mut self, ui: &mut egui::Ui) -> bool {
        let mut clicked = None;
        let mut toggled = None;
        let reveal = std::mem::take(&mut self.reveal);
        egui::ScrollArea::vertical()
            .id_salt("sounds_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut group = None;
                for (i, e) in self.effects().iter().enumerate() {
                    if group != Some(e.group) {
                        if group.is_some() {
                            ui.add_space(8.0);
                        }
                        ui.strong(e.group.label());
                        group = Some(e.group);
                    }
                    ui.horizontal(|ui| {
                        let playing = self.playing == Some(i);
                        let r = play_button(ui, playing, &e.title);
                        if r.clicked() {
                            toggled = Some((i, playing));
                        }
                        let mut text = egui::RichText::new(&e.title);
                        if e.playback == Playback::Never {
                            text = text.italics();
                        }
                        let r = ui.selectable_label(self.selected == i, text);
                        if reveal && self.selected == i {
                            r.scroll_to_me(Some(egui::Align::Center));
                        }
                        if r.clicked() {
                            clicked = Some(i);
                        }
                        ui.weak(seconds(e.wave.duration_s()));
                        if e.playback == Playback::Never {
                            ui.weak("never played");
                        }
                    });
                }
                ui.add_space(12.0);
                ui.separator();
                ui.weak(MUSIC);
            });
        if let Some(i) = clicked {
            self.choose(i);
        }
        match toggled {
            Some((_, true)) => self.stop(),
            Some((i, false)) => {
                self.choose(i);
                self.play();
            }
            None => {}
        }
        clicked.is_some()
    }

    /// Why the last sound did not play.
    fn show_error(&self, ui: &mut egui::Ui) {
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
    }

    // --- the sound ----------------------------------------------------------------------------------------------

    fn controls(&mut self, ui: &mut egui::Ui) {
        let there = matches!(&self.decoded, Some(d) if d.pcm.is_ok());
        if let Some(e) = self.effect()
            && self.panels.is_some_and(|p| !p.info)
        {
            // Otherwise the details say what it is.
            ui.strong(&e.title);
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(p) = &mut self.panels
                && Panels::toggles_beside(self.width)
            {
                let [list, info] = PANELS;
                p.toggles(ui, list, info);
                ui.separator();
            }
            let playing = self.playing.is_some();
            let text = if playing { "Stop" } else { "Play" };
            let button = egui::Button::new(egui::RichText::new(text).strong());
            let button = button.min_size(egui::vec2(64.0, 0.0));
            if ui.add_enabled(there, button).clicked() {
                if playing {
                    self.stop();
                } else {
                    self.play();
                }
            }
            if ui.checkbox(&mut self.repeat, "Repeat").changed() {
                self.player.set_repeat(self.repeat);
            }
            ui.separator();
            if self.saver.button(ui, "Save as WAV…", there) {
                self.save(ui.ctx());
            }
        });
        self.saver.show_message(ui);
        self.show_error(ui);
    }

    fn save(&mut self, ctx: &egui::Context) {
        let Some(name) = self.effect().map(|e| e.id.clone()) else {
            return;
        };
        let Some(Ok(pcm)) = self.decoded.as_ref().map(|d| &d.pcm) else {
            return;
        };
        match wav::wav(pcm) {
            Some(file) => self.saver.start(ctx, &name, Kind::Wav, file),
            None => self
                .saver
                .fail("This sound is too long for a WAV file.".to_owned()),
        }
    }

    fn waveform(&mut self, ui: &mut egui::Ui, at: Option<f64>) {
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let Some(d) = &mut self.decoded else { return };
        let painter = ui.painter().with_clip_rect(rect);
        let pcm = match &d.pcm {
            Ok(p) => p,
            Err(_) => {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "This sound could not be read. Technical details say why.",
                    egui::TextStyle::Body.resolve(ui.style()),
                    ui.visuals().error_fg_color,
                );
                return;
            }
        };
        let columns = (rect.width() as usize).clamp(1, MAX_COLUMNS);
        if d.columns != columns {
            let part = |s: i16| f32::from(s) / 32768.0;
            let peaks = pcm.peaks(columns).into_iter();
            d.peaks = peaks.map(|(lo, hi)| (part(lo), part(hi))).collect();
            d.columns = columns;
        }
        // Not taller than looks like a sound, in the middle.
        let height = rect.height().min(320.0);
        let wave = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), height));
        painter.rect_filled(wave, 4.0, ui.visuals().extreme_bg_color);
        let middle = wave.center().y;
        let half = height / 2.0 - 4.0;
        let width = wave.width() / d.peaks.len().max(1) as f32;
        let color = ui.visuals().selection.bg_fill;
        let mut mesh = egui::Mesh::default();
        for (i, (lo, hi)) in d.peaks.iter().enumerate() {
            let x = wave.left() + i as f32 * width;
            let top = egui::pos2(x, middle - hi * half - 0.5);
            let bottom = egui::pos2(x + width, middle - lo * half + 0.5);
            mesh.add_colored_rect(egui::Rect::from_min_max(top, bottom), color);
        }
        painter.add(mesh);
        let total = pcm.duration_s();
        let mut text = seconds(total);
        if let Some(at) = at {
            let share = at / pcm.samples().len().max(1) as f64;
            let x = wave.left() + wave.width() * share.clamp(0.0, 1.0) as f32;
            let stroke = (2.0, ui.visuals().strong_text_color());
            painter.vline(x, wave.y_range(), stroke);
            text = format!("{} of {text}", seconds(at / pcm.rate_hz()));
        }
        painter.text(
            wave.left_top() + egui::vec2(8.0, 6.0),
            egui::Align2::LEFT_TOP,
            text,
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().text_color(),
        );
    }

    fn info(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("sounds_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let Some(e) = self.effect() else { return };
                ui.heading(&e.title);
                ui.label(used_for(e));
                if let Some(text) = not_as_heard(e) {
                    ui.add_space(6.0);
                    ui.strong("This is the recording, not as heard in a race");
                    ui.label(text);
                }
                if loops(e) {
                    ui.add_space(6.0);
                    ui.label("In the game it goes on and on until it is stopped.");
                }
                ui.add_space(8.0);
                egui::CollapsingHeader::new("Technical details")
                    .id_salt("sounds_technical")
                    .show(ui, |ui| self.technical(ui, e));
            });
    }

    fn technical(&self, ui: &mut egui::Ui, e: &SoundEffect) {
        if let Some(Err(why)) = self.decoded.as_ref().map(|d| &d.pcm) {
            ui.colored_label(ui.visuals().error_fg_color, why);
        }
        egui::Grid::new("sounds_technical_grid")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                let mut row = |k: &str, v: String| {
                    ui.label(k);
                    ui.add(egui::Label::new(v).selectable(true).wrap());
                    ui.end_row();
                };
                row("Name in the files", e.name.clone());
                row("Archive", e.archive.clone());
                row("File", SOUND_DATA_PATH.to_owned());
                row("Use", e.playback.label().to_owned());
                row("Stored as", e.wave.format().label().to_owned());
                row(
                    "Rate",
                    format!("{:.0} samples per second", e.wave.rate_hz()),
                );
                row("Length", format!("{} samples", e.wave.sample_count()));
                row(
                    "Repeats from",
                    e.wave
                        .loop_start()
                        .map_or_else(|| "plays once".to_owned(), |s| format!("sample {s}")),
                );
            });
    }
}

/// Whether the game repeats it.
fn loops(e: &SoundEffect) -> bool {
    e.wave.loop_start().is_some()
}

fn seconds(s: f64) -> String {
    format!("{s:.2} s")
}

/// What the game changes in a race, for those sounds that it changes (sound.md 2.1).
fn not_as_heard(e: &SoundEffect) -> Option<&'static str> {
    let text = match e.playback {
        Playback::AsRecorded | Playback::Never | Playback::Unknown => return None,
        Playback::Engine => {
            "The game makes it louder, quieter, higher and lower all the time, following the engine."
        }
        Playback::Skid if e.name.eq_ignore_ascii_case("skid_dirt") => {
            "The game fades it in and out with the skid, and never plays it louder than a quarter of the volume you set."
        }
        Playback::Skid => "The game fades it in and out with the skid.",
        Playback::Crash {
            also_in_editor: false,
        } => "The harder the crash, the louder it is.",
        Playback::Crash {
            also_in_editor: true,
        } => {
            "The harder the crash, the louder it is. In the track editor it sounds exactly like this."
        }
        Playback::Horn => "How loud it is, and on which side, depends on where the camera is.",
    };
    debug_assert!(e.playback.changes_while_driving());
    Some(text)
}

/// When one hears it in the game.
fn used_for(e: &SoundEffect) -> String {
    if e.playback == Playback::Never {
        return "It is in the game's files, but the game never plays it.".to_owned();
    }
    let (set, name) = e.id.split_once('/').unwrap_or((&e.id, ""));
    let text = match (e.group, name) {
        (_, "menu_move") => "When you go to another item of a menu.",
        (_, "menu_select") => "When you choose something.",
        (_, "menu_back") => "When you go back, or delete a letter of a name.",
        (_, "menu_error") => "When something is not possible.",
        (_, "menu_slide") => "When you enter one of the game's secret codes as your name.",
        (_, "menu_keypress") => "When you type a letter of a name.",
        // In a puzzle the archive with these three is not loaded (sound.md 2).
        (_, "editor_stamp") => {
            "In the track editor, when you put a block on the track, and for undo and redo. As far as the game's code \
             shows, not in puzzles."
        }
        (_, "editor_delete") => {
            "In the track editor, when you delete a block. As far as the game's code shows, not in puzzles."
        }
        (_, "editor_rotate") => {
            "In the track editor, when you turn a block. As far as the game's code shows, not in puzzles."
        }
        (_, "countdown_1") => "For each number counted down before the start.",
        (_, "countdown_2") => "At the start of the race.",
        (_, "skid_tarmac") => "When the tyres slide on tarmac.",
        (_, "skid_dirt") => "When the tyres slide on anything but tarmac.",
        (_, "collision_wood_1") => {
            "When the car hits something: the game picks one of four sounds at random, whatever it hits. And in the track \
             editor, when a block has no room to turn."
        }
        (_, "collision_metal_1") => {
            "When the car hits something: the game picks one of four sounds at random, whatever it hits. Always this one when \
             you drive against the edge of the world."
        }
        (_, "collision_metal_2" | "collision_metal_3") => {
            "When the car hits something: the game picks one of four sounds at random, whatever it hits."
        }
        (_, "checkpoint") => "When you drive through a checkpoint in this environment.",
        (_, "speedboost") => "When you drive onto a boost in this environment.",
        (SoundGroup::Engines, "car_idle") => {
            "The engine of this environment's car when it is hardly running. The game mixes it with the two others."
        }
        (SoundGroup::Engines, "car_low") => {
            "The engine of this environment's car when it runs slowly. The game mixes it with the two others."
        }
        (SoundGroup::Engines, _) => {
            "The engine of this environment's car when it runs faster. The game mixes it with the two others."
        }
        (SoundGroup::Horns, _) => {
            let number = set.strip_prefix("horn_").and_then(|n| n.parse::<u8>().ok());
            // Skins are counted from 1, and the horn is the skin's folder number modulo 8.
            return match number {
                Some(n) => format!(
                    "When you press R in a race with skin {} or {} of any car.",
                    n + 1,
                    n + 9
                ),
                None => "When you press R in a race.".to_owned(),
            };
        }
        (SoundGroup::Ambience, _) => {
            "In the background, instead of music, in the track editor and when you try out your track there."
        }
        _ => "It is not known when the game plays it.",
    };
    text.to_owned()
}

/// A small button with a painted triangle, or a square while the sound plays.
fn play_button(ui: &mut egui::Ui, playing: bool, title: &str) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    let action = if playing { "Stop" } else { "Play" };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{action} {title}"))
    });
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact(&response);
        let painter = ui.painter();
        painter.rect_filled(rect, v.corner_radius, v.weak_bg_fill);
        let c = rect.center();
        let r = side * 0.24;
        let color = v.text_color();
        if playing {
            let square = egui::Rect::from_center_size(c, egui::Vec2::splat(2.0 * r));
            painter.rect_filled(square, 0.0, color);
        } else {
            let points = vec![
                c + egui::vec2(-r * 0.8, -r),
                c + egui::vec2(r * 1.1, 0.0),
                c + egui::vec2(-r * 0.8, r),
            ];
            painter.add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
        }
    }
    response.on_hover_text(action)
}

impl SourceView for SoundsView {
    fn choices(&mut self, s: &mut crate::stays::Stays<'_>) {
        let panels = [Some("sounds.list"), Some("sounds.details")];
        s.panels(panels, &mut self.panels, &mut self.width);
    }

    fn title(&self) -> &str {
        "Sounds"
    }

    /// By the name in the files (`driving/countdown_1`) or the title.
    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String> {
        if matches!(self.state, State::NotRead) {
            self.read();
        }
        if let State::Failed(e) = &self.state {
            return Err(e.clone());
        }
        let name = name.trim();
        let named =
            |e: &SoundEffect| e.id.eq_ignore_ascii_case(name) || e.title.eq_ignore_ascii_case(name);
        let index = self.effects().iter().position(named);
        let index = index.ok_or("no such sound (e.g. \"Horn 3\" or driving/countdown_1)")?;
        self.choose(index);
        self.reveal = true;
        self.decode();
        match self.decoded.as_ref().map(|d| &d.pcm) {
            Some(Err(e)) => Err(e.clone()),
            _ => Ok(()),
        }
    }

    fn hide(&mut self) {
        if self.decoded.take().is_some() {
            self.playing = None;
            self.player.release();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        if matches!(self.state, State::NotRead) {
            self.read();
        }
        if let State::Failed(e) = &self.state {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        // Before anything is drawn: this may be the last frame for a while, and all of it must know that a sound has ended.
        let mut at = self.follow();
        let panels = Panels::begin(&mut self.panels, &mut self.width, ui, PANELS);
        if panels.covers(self.width) {
            if panels.info {
                self.decode();
                self.info(ui);
            } else {
                // The controls, which say it otherwise, are not there.
                self.show_error(ui);
                if self.list(ui) {
                    // It was the list's turn; now the sound's.
                    self.panels = Some(Panels::for_width(self.width));
                    ui.ctx().request_repaint();
                }
            }
            self.tick(ui.ctx());
            return;
        }
        if panels.list {
            egui::Panel::left("sounds_list")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.list(ui));
        }
        self.decode();
        if panels.info {
            egui::Panel::right("sounds_info")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.info(ui));
        }
        egui::Panel::top("sounds_controls").show(ui, |ui| self.controls(ui));
        if self.playing.is_none() {
            // Stopped in this frame.
            at = None;
        }
        self.waveform(ui, at);
        self.tick(ui.ctx());
    }
}
