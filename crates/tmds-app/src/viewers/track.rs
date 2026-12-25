//! The page of a track that somebody has given away, a `.tmdstrack` (`docs/studio/track-builder.md` 4.6): what it is and whose, what of it comes out of the reader's own game, and the way onto
//! it. Everything in such a file can be a stranger's: it is read and checked before anything of it is shown.

use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::blocks::{BlockFile, Licence};
use tmds_core::build::shared::GameTrack;
use tmds_core::build::{Carried, NAMELESS};
use tmds_core::tracks::{TrackKind, TrackLibrary};
use tmds_session::build::{self, BlockKit, TrackFromFile};
use tmds_session::track_title;

use super::{OpenContext, Tabs, Viewer, extension};
use crate::rom_source::RomSource;

/// How a track's file ends.
pub const ENDING: &str = "tmdstrack";
/// The one button.
const OPEN: &str = "Open this track";
/// Beside each block of somebody's own, here and in the builder.
pub const KEEP: &str = "Keep this block";

pub fn matches(path: &str, bytes: &[u8]) -> bool {
    extension(path) == ENDING || build::is_a_track(bytes)
}

pub fn open(cx: &OpenContext<'_>) -> Tabs {
    vec![Box::new(TrackPage::new(cx))]
}

/// A refusal as a sentence of its own.
pub fn sentence(text: &str) -> String {
    let mut all = text.chars();
    let first = all.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), all.as_str())
}

/// `1 place`, `5 places`.
pub fn places(n: usize) -> String {
    match n {
        1 => "1 place".to_owned(),
        n => format!("{n} places"),
    }
}

struct TrackPage {
    /// `None`: there is no game yet, and nobody can put it together.
    track: Option<Result<Rc<TrackFromFile>, String>>,
    /// Name and value.
    rows: Vec<(&'static str, String)>,
    /// What is worth knowing.
    said: Vec<String>,
    /// The blocks of somebody's own on the track, in words, each as this game has made it.
    blocks: Vec<(String, Rc<BlockFile>)>,
    wanted: bool,
    /// Which of these somebody wants to have in their library.
    keeps: Option<usize>,
}

/// What it takes to put a track together, out of the reader's own game.
pub(super) fn kit(game: &RomSource) -> Option<BlockKit> {
    let read = game.with_views(|rom, vfs| {
        let library = TrackLibrary::from_rom(rom, vfs).ok()?;
        let puzzles = library.puzzles(vfs);
        let kit = BlockKit::new(Arc::new(library)).with_puzzles(puzzles);
        let files = game.files();
        let kit = kit.with_files(Box::new(move |path| files.read(path)));
        kit.set_games_tracks(GameTrack::all(vfs).ok()?);
        Some(kit)
    });
    read.ok()?
}

fn count(n: usize, one: &str, more: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {more}"),
    }
}

/// `"Small hill" by Jo (CC-BY-4.0), in 5 places. Made from "Hill" by Al (CC0-1.0).`
fn in_words(own: &Carried, count: usize) -> String {
    let about = own.about();
    let name = match about.name.as_str() {
        NAMELESS => "A block without a name".to_owned(),
        name => format!("\"{name}\""),
    };
    let by = |author: &Option<String>, licence: &Option<Licence>| {
        let author = author.as_ref().map(|a| format!(" by {a}"));
        let licence = licence.as_ref().map(|l| format!(" ({})", l.name()));
        author.unwrap_or_default() + &licence.unwrap_or_default()
    };
    let places = places(count);
    let mut text = format!("{name}{}, in {places}.", by(&about.author, &about.licence));
    let before = about.based_on.iter().map(|b| {
        let name = b.name.as_deref().unwrap_or("one without a name");
        format!("\"{name}\"{}", by(&b.author, &b.licence))
    });
    let before: Vec<String> = before.collect();
    if !before.is_empty() {
        text.push_str(&format!(" Made from {}.", before.join(", then ")));
    }
    text
}

impl TrackPage {
    fn new(cx: &OpenContext<'_>) -> Self {
        let mut page = Self {
            track: None,
            rows: Vec::new(),
            said: Vec::new(),
            blocks: Vec::new(),
            wanted: false,
            keeps: None,
        };
        let Some(rom) = &cx.game else { return page };
        let Some(kit) = kit(rom) else {
            page.track = Some(Err("The blocks of your game can't be read.".into()));
            return page;
        };
        let one = match kit.read_shared(cx.bytes) {
            Ok(one) => one,
            Err(e) => {
                page.track = Some(Err(sentence(&e.message)));
                return page;
            }
        };
        let layout = &one.track.layout;
        let kind = match (one.solves(), one.kind()) {
            (Some(p), _) => format!("A solution of {}", track_title(&p)),
            (None, TrackKind::Platform) => "Platform track".into(),
            (None, _) => "Race".into(),
        };
        page.rows = vec![
            (
                "Built by",
                one.author.clone().unwrap_or_else(|| "Not said".into()),
            ),
            ("Kind", format!("{kind}, {}", layout.environment().name())),
            ("Blocks", layout.len().to_string()),
        ];
        if one.track.laps_driven(&kit) > 1 {
            page.rows.push(("Laps", one.track.laps.to_string()));
        }
        if !one.goes_on_from.is_empty() {
            let from: Vec<String> = one.goes_on_from.iter().map(track_title).collect();
            let text = format!("{}. That part comes out of your game", from.join(", "));
            page.rows.push(("Goes on from", text));
        }
        if !one.ghosts.is_empty() {
            let text = count(one.ghosts.len(), "drive", "drives");
            page.rows.push((
                "In the file",
                format!("{text} to watch and to race against"),
            ));
        }
        for (own, count) in layout.own() {
            let Ok(file) = kit.file_of(own) else { continue };
            page.blocks.push((in_words(own, count), Rc::new(file)));
        }
        for bytes in &one.blocks {
            if let Ok(b) = BlockFile::read(bytes) {
                let by = b.author.map(|a| format!(" by {a}")).unwrap_or_default();
                page.rows.push(("Its block", format!("{}{by}", b.name)));
            }
        }
        if !one.missing_blocks.is_empty() {
            page.said.push(format!(
                "Somebody has driven on it with a block of their own, in place of the game's block {}. That block is not in the file. Ask your friend for it: without it you can't watch that drive. The track itself is whole.",
                build::missing_in_words(&one.missing_blocks)
            ));
        }
        if one.left_out > 0 {
            page.said.push(format!(
                "{} in the file can't be used, and {} left out. The track itself is whole.",
                count(one.left_out, "drive or block", "drives or blocks"),
                if one.left_out == 1 { "is" } else { "are" }
            ));
        }
        page.track = Some(Ok(Rc::new(one)));
        page
    }
}

impl Viewer for TrackPage {
    fn title(&self) -> &str {
        "Track"
    }

    fn wants_track(&mut self) -> Option<Rc<TrackFromFile>> {
        let one = self.track.as_ref()?.as_ref().ok()?;
        std::mem::take(&mut self.wanted).then(|| Rc::clone(one))
    }

    fn wants_to_keep(&mut self) -> Option<Rc<BlockFile>> {
        let (_, file) = self.blocks.get(self.keeps.take()?)?;
        Some(Rc::clone(file))
    }

    fn ui(&mut self, ui: &mut egui::Ui, _bytes: &[u8]) {
        let page = egui::ScrollArea::vertical().id_salt("track_from_a_file");
        page.auto_shrink([false, false]).show(ui, |ui| {
            let one = match &self.track {
                None => {
                    ui.heading("A track that somebody has built");
                    ui.label("Add your game, and you can open it: the blocks come from there.");
                    return;
                }
                Some(Err(why)) => {
                    ui.heading("This track can't be opened");
                    ui.add(egui::Label::new(why).wrap());
                    return;
                }
                Some(Ok(one)) => one,
            };
            let name = match one.has_name {
                true => &*one.track.name,
                false => "A track that somebody has built",
            };
            ui.add(egui::Label::new(egui::RichText::new(name).heading()).wrap());
            ui.add_space(4.0);
            let high = ui.spacing().interact_size.y.max(32.0);
            let text = egui::RichText::new(OPEN).strong();
            let button = egui::Button::new(text)
                .fill(crate::tracks::DRIVE)
                .min_size(egui::vec2(160.0, high));
            self.wanted |= ui.add(button).clicked();
            ui.add(
                egui::Label::new(
                    "You can drive on it at once, and build on it. It is a track of yours then, and what you change is not changed for your friend.",
                )
                .wrap(),
            );
            ui.add_space(6.0);
            // Not a table: beside a long value it would be wider than a phone.
            for (k, v) in &self.rows {
                ui.horizontal_wrapped(|ui| {
                    ui.weak(format!("{k}:"));
                    ui.label(v);
                });
            }
            if !self.blocks.is_empty() {
                ui.add_space(8.0);
                ui.strong("Blocks of their own on it");
                ui.add(
                    egui::Label::new(
                        "Your own game has just made them. They are on the track in any case. Keep one to build with it on your other tracks.",
                    )
                    .wrap(),
                );
                let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
                for (i, (text, _)) in self.blocks.iter().enumerate() {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(text).wrap());
                    let button = egui::Button::new(KEEP).min_size(least);
                    if ui.add(button).clicked() {
                        self.keeps = Some(i);
                    }
                }
            }
            if !self.said.is_empty() {
                ui.add_space(6.0);
                ui.strong("Good to know");
                for s in &self.said {
                    ui.add(egui::Label::new(s).wrap());
                }
            }
        });
    }
}
