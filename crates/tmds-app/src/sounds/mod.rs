//! Sounds view: the game's 47 sound effects and its four pieces of music, to look at, to hear and to save.
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]). The sound archive's names are read once, when the view is first
//! shown. Only the chosen effect is decoded, and its waveform is worked out again only for another width. A sound plays
//! after a click, never by itself ([`player`]), and stops when another view is shown; then the decoded one is freed. A piece of music is opened in
//! the same way: its notes and instruments, from which it is made while it plays.

// In a browser only the length of its fades is used, and without a device nothing at all.
#[cfg_attr(not(any(test, windows, target_os = "macos")), allow(dead_code))]
mod feed;
// Without a device there are only films to mix for.
#[cfg_attr(
    not(any(windows, target_os = "macos", target_arch = "wasm32")),
    allow(dead_code)
)]
pub mod mixer;
mod music;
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
use tmds_core::sound::{
    FADE_S, MIXER_HZ, Music, Note, Pcm, Playback, SOUND_DATA_PATH, Song, SoundEffect, SoundGroup,
    SoundLibrary,
};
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

/// The chosen piece of music, with its number among all sounds.
type Opened = (usize, Result<Piece, String>);

struct Piece {
    song: Arc<Song>,
    /// For the picture.
    notes: Vec<Note>,
}

struct SoundsView {
    source: Rc<dyn DataSource>,
    state: State,
    /// The effects are counted first, then the music.
    selected: usize,
    decoded: Option<Decoded>,
    opened: Option<Opened>,
    player: Box<dyn Player>,
    /// The sound that is playing, or that is held.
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
            opened: None,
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

    fn music(&self) -> &[Music] {
        match &self.state {
            State::Ready(l) => &l.music,
            _ => &[],
        }
    }

    /// The chosen piece of music, if it is one.
    fn piece(&self) -> Option<&Music> {
        self.music()
            .get(self.selected.checked_sub(self.effects().len())?)
    }

    fn open(&self) -> Option<&Piece> {
        let (index, piece) = self.opened.as_ref()?;
        piece.as_ref().ok().filter(|_| *index == self.selected)
    }

    fn song(&self) -> Option<&Arc<Song>> {
        self.open().map(|p| &p.song)
    }

    /// Reads the chosen piece, unless it is there.
    fn open_piece(&mut self) {
        let is_there = matches!(&self.opened, Some((i, _)) if *i == self.selected);
        let Some(piece) = self.piece().filter(|_| !is_there) else {
            return;
        };
        let song = match self.source.read(&archive_path()) {
            Ok(bytes) => piece.open(&bytes).map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        let piece = song.map(|song| Piece {
            notes: song.notes(),
            song: Arc::new(song),
        });
        self.opened = Some((self.selected, piece));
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
        if self.piece().is_some() {
            return self.play_piece();
        }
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

    fn play_piece(&mut self) {
        self.open_piece();
        let Some(song) = self.song().map(Arc::clone) else {
            self.error = Some("This piece could not be read.".to_owned());
            return;
        };
        match self.player.play_music(song) {
            Ok(()) => self.playing = Some(self.selected),
            Err(e) => self.error = Some(e),
        }
    }

    fn stop(&mut self) {
        if self.playing.take().is_some() {
            self.player.stop();
        }
    }

    /// While a sound plays there is a next frame, whatever is shown: it moves the line and notices the end. And one for a held piece, to let go of
    /// the device.
    fn tick(&self, ctx: &egui::Context) {
        let next = if self.player.is_paused() {
            self.player.lets_go()
        } else {
            Some(TICK)
        };
        if let Some(next) = next.filter(|_| self.playing.is_some()) {
            ctx.request_repaint_after(next);
        }
    }

    /// Where the sound is that plays, in samples, or the music, in seconds; notices when it has ended.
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
                let first = self.effects().len();
                for (i, m) in (first..).zip(self.music()) {
                    if i == first {
                        ui.strong("Music");
                    }
                    ui.horizontal(|ui| {
                        let playing = self.playing == Some(i) && !self.player.is_paused();
                        if play_button(ui, playing, "Pause", &m.title).clicked() {
                            toggled = Some((i, playing));
                        }
                        let r = ui.selectable_label(self.selected == i, &m.title);
                        if reveal && self.selected == i {
                            r.scroll_to_me(Some(egui::Align::Center));
                        }
                        if r.clicked() {
                            clicked = Some(i);
                        }
                    });
                }
                if !self.music().is_empty() {
                    ui.add_space(8.0);
                }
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
                        let r = play_button(ui, playing, "Stop", &e.title);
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
            });
        if let Some(i) = clicked {
            self.choose(i);
        }
        match toggled {
            // It is held: what is stopped would begin anew.
            Some((i, true)) if i >= self.effects().len() => self.player.set_paused(true),
            Some((i, false)) if self.playing == Some(i) => self.player.set_paused(false),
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
        let is_music = self.piece().is_some();
        let there = if is_music {
            self.song().is_some()
        } else {
            matches!(&self.decoded, Some(d) if d.pcm.is_ok())
        };
        let title = self.effect().map(|e| &e.title);
        if let Some(title) = title.or(self.piece().map(|m| &m.title))
            && self.panels.is_some_and(|p| !p.info)
        {
            // Otherwise the details say what it is.
            ui.strong(title);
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
            let paused = self.player.is_paused();
            let text = match (playing, is_music) {
                (true, true) if !paused => "Pause",
                (true, false) => "Stop",
                _ => "Play",
            };
            let button = egui::Button::new(egui::RichText::new(text).strong());
            let button = button.min_size(egui::vec2(64.0, 0.0));
            if ui.add_enabled(there, button).clicked() {
                match (playing, is_music) {
                    (true, true) => self.player.set_paused(!paused),
                    (true, false) => self.stop(),
                    _ => self.play(),
                }
            }
            if is_music {
                let hover = "Stops it. The next time it plays from the beginning.";
                let stop = ui.add_enabled(playing, egui::Button::new("Stop"));
                if stop.on_hover_text(hover).clicked() {
                    self.stop();
                }
            } else if ui.checkbox(&mut self.repeat, "Repeat").changed() {
                self.player.set_repeat(self.repeat);
            }
            ui.separator();
            if self.saver.button(ui, "Save as WAV…", there) {
                self.save(ui.ctx());
            }
        });
        if is_music {
            ui.weak(format!(
                "In the file it plays once, goes back as in the game, and fades out over {FADE_S:.0} seconds."
            ));
        }
        self.saver.show_message(ui);
        self.show_error(ui);
    }

    fn save(&mut self, ctx: &egui::Context) {
        self.player.will_be_busy();
        if let (Some(m), Some(song)) = (self.piece(), self.song()) {
            let (name, file) = (m.id.clone(), wav::music_wav(song));
            match file {
                Some(file) => self.saver.start(ctx, &name, Kind::Wav, file),
                None => self
                    .saver
                    .fail("This piece is too long for a WAV file.".to_owned()),
            }
            return;
        }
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

    /// The notes of a piece of music, how far it is, and where it goes back to. `at`: the seconds it has played.
    fn progress(&self, ui: &mut egui::Ui, at: Option<f64>) {
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        let font = egui::TextStyle::Body.resolve(ui.style());
        let Some(Piece { song, notes }) = self.open() else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "This piece could not be read. Technical details say why.",
                font,
                ui.visuals().error_fg_color,
            );
            return;
        };
        let whole = song.duration_s();
        // As tall as a waveform, with room for the text around it.
        let height = (rect.height() - 120.0).clamp(28.0, 320.0);
        let bar = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), height));
        let x = |s: f64| bar.left() + bar.width() * (s / whole).clamp(0.0, 1.0) as f32;
        painter.rect_filled(bar, 4.0, ui.visuals().extreme_bg_color);
        let place = at.map(|played| song.place_s(played));
        let keys = notes.iter().map(|n| n.key);
        let (low, high) = (keys.clone().min().unwrap_or(0), keys.max().unwrap_or(0));
        let row = (bar.height() - 8.0) / f32::from(high - low + 1);
        let brightness = if ui.visuals().dark_mode { 0.9 } else { 0.65 };
        let mut mesh = egui::Mesh::default();
        for n in notes {
            // A golden part of the circle further each time: no two of the tracks look alike.
            let hue = (f32::from(n.track) * 0.618).fract();
            let color = egui::ecolor::Hsva::new(hue, 0.6, brightness, 1.0);
            let middle = bar.bottom() - 4.0 - (f32::from(n.key - low) + 0.5) * row;
            let half = (row / 2.0).clamp(1.0, 4.0);
            let to = x(n.start_s + n.length_s).max(x(n.start_s) + 1.0);
            let min = egui::pos2(x(n.start_s), middle - half);
            let bar = egui::Rect::from_min_max(min, egui::pos2(to, middle + half));
            mesh.add_colored_rect(bar, color.into());
        }
        painter.add(mesh);
        if let Some(place) = place {
            let stroke = (2.0, ui.visuals().strong_text_color());
            painter.vline(x(place), bar.y_range(), stroke);
        }
        let color = ui.visuals().text_color();
        let text = match place {
            Some(place) => format!("{} of {}", minutes(place), minutes(whole)),
            None => minutes(whole),
        };
        let above = bar.left_top() - egui::vec2(0.0, 6.0);
        painter.text(above, egui::Align2::LEFT_BOTTOM, text, font.clone(), color);
        let back = song.loop_start_s();
        let begins = back < 0.5;
        if !begins {
            painter.vline(x(back), bar.y_range(), (1.0, color));
        }
        let text = if begins {
            "Every bar is a note, higher up if it is higher, with a colour for each track. At the end it goes back to the beginning, as in the game."
                .to_owned()
        } else {
            format!(
                "Every bar is a note, higher up if it is higher, with a colour for each track. At the end it goes back to {}, as in the game: to the thin \
                 line.",
                minutes(back)
            )
        };
        let text = painter.layout(text, font, ui.visuals().weak_text_color(), bar.width());
        let below = bar.left_bottom() + egui::vec2(0.0, 6.0);
        painter.galley(below, text, color);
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
                if let Some(m) = self.piece() {
                    self.about_piece(ui, m);
                    return;
                }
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

    fn about_piece(&self, ui: &mut egui::Ui, m: &Music) {
        ui.heading(&m.title);
        ui.label(played_when(m));
        ui.add_space(6.0);
        ui.strong("Played from the game's notes");
        ui.label(
            "The game has no recording of its music. It stores the notes and short recordings of the instruments, and the DS plays them. This app does \
             the same by the game's own rules.",
        );
        ui.add_space(8.0);
        egui::CollapsingHeader::new("Technical details")
            .id_salt("sounds_technical")
            .show(ui, |ui| {
                if let Some((_, Err(why))) = &self.opened {
                    ui.colored_label(ui.visuals().error_fg_color, why);
                }
                let mut rows = vec![
                    ("Name in the files", m.name.clone()),
                    ("File", SOUND_DATA_PATH.to_owned()),
                ];
                if let Some(s) = self.song() {
                    let [tracks, notes, instruments] = s.counts();
                    rows.extend([
                        ("Tempo", format!("{} beats per minute", s.tempo())),
                        ("Tracks", tracks.to_string()),
                        // One command can be played many times.
                        ("Notes written", notes.to_string()),
                        ("Instruments", instruments.to_string()),
                        ("Notes at once", format!("at most {}", s.channels())),
                        ("Length", format!("{:.2} s", s.duration_s())),
                        ("Goes back to", format!("{:.2} s", s.loop_start_s())),
                        ("Mixed at", format!("{MIXER_HZ:.0} samples per second")),
                    ]);
                }
                technical_grid(ui, rows);
            });
    }

    fn technical(&self, ui: &mut egui::Ui, e: &SoundEffect) {
        if let Some(Err(why)) = self.decoded.as_ref().map(|d| &d.pcm) {
            ui.colored_label(ui.visuals().error_fg_color, why);
        }
        let rate = format!("{:.0} samples per second", e.wave.rate_hz());
        let loop_start = e.wave.loop_start();
        let repeats = loop_start.map_or("plays once".to_owned(), |s| format!("sample {s}"));
        let rows = vec![
            ("Name in the files", e.name.clone()),
            ("Archive", e.archive.clone()),
            ("File", SOUND_DATA_PATH.to_owned()),
            ("Use", e.playback.label().to_owned()),
            ("Stored as", e.wave.format().label().to_owned()),
            ("Rate", rate),
            ("Length", format!("{} samples", e.wave.sample_count())),
            ("Repeats from", repeats),
        ];
        technical_grid(ui, rows);
    }
}

fn technical_grid(ui: &mut egui::Ui, rows: Vec<(&str, String)>) {
    egui::Grid::new("sounds_technical_grid")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            for (k, v) in rows {
                ui.label(k);
                ui.add(egui::Label::new(v).selectable(true).wrap());
                ui.end_row();
            }
        });
}

/// When the game plays a piece (sound.md 5.7).
fn played_when(m: &Music) -> String {
    let place = match m.id.as_str() {
        "frontendmusic" => {
            return "In all of the game's menus.".to_owned();
        }
        "stadiummusic" => "Stadium",
        "desertmusic" => "Desert",
        "rallymusic" => "Rally",
        _ => return "It is not known when the game plays it.".to_owned(),
    };
    format!(
        "On every {place} track that you drive, from the loading screen until you leave. It goes on when you pause or start again. The track \
         editor has its own background sound instead."
    )
}

/// Minutes and seconds, like `1:05`.
fn minutes(s: f64) -> String {
    let s = s as u64;
    format!("{}:{:02}", s / 60, s % 60)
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

/// A small button with a painted triangle. While the sound plays, it `ends` that: a square to stop it, two bars to pause it.
fn play_button(ui: &mut egui::Ui, playing: bool, ends: &str, title: &str) -> egui::Response {
    let side = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    let action = if playing { ends } else { "Play" };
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
        if playing && ends == "Pause" {
            for side in [-0.6, 0.6] {
                let size = egui::vec2(0.7 * r, 2.0 * r);
                let bar = egui::Rect::from_center_size(c + egui::vec2(side * r, 0.0), size);
                painter.rect_filled(bar, 0.0, color);
            }
        } else if playing {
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
        let effects = self.effects().iter().map(|e| (&e.id, &e.title));
        let mut all = effects.chain(self.music().iter().map(|m| (&m.id, &m.title)));
        let index =
            all.position(|(id, t)| id.eq_ignore_ascii_case(name) || t.eq_ignore_ascii_case(name));
        let index = index.ok_or("no such sound (e.g. \"Horn 3\" or driving/countdown_1)")?;
        self.choose(index);
        self.reveal = true;
        if self.piece().is_some() {
            self.open_piece();
            return match &self.opened {
                Some((_, Err(e))) => Err(e.clone()),
                _ => Ok(()),
            };
        }
        self.decode();
        match self.decoded.as_ref().map(|d| &d.pcm) {
            Some(Err(e)) => Err(e.clone()),
            _ => Ok(()),
        }
    }

    fn hide(&mut self) {
        let is_open = self.opened.take().is_some();
        if self.decoded.take().is_some() || is_open {
            self.playing = None;
            self.player.release();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        crate::phone::dress_usual(ui);
        if matches!(self.state, State::NotRead) {
            self.read();
        }
        if let State::Failed(e) = &self.state {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        // Before anything is drawn: this may be the last frame for a while, and all of it must know that a sound has ended.
        let was_playing = self.playing.is_some();
        let mut at = self.follow();
        if was_playing && self.playing.is_none() && self.error.is_some() {
            // Its line makes the bar higher only in the next frame, and until then nobody could read it.
            ui.ctx().request_repaint();
        }
        let panels = Panels::begin(&mut self.panels, &mut self.width, ui, PANELS);
        if panels.covers(self.width) {
            if panels.info {
                self.decode();
                self.open_piece();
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
        self.open_piece();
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
        if self.piece().is_some() {
            self.progress(ui, at);
        } else {
            self.waveform(ui, at);
        }
        self.tick(ui.ctx());
    }
}
