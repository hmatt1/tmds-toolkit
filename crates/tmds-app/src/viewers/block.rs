//! The page of a block of one's own, a `.tmdsblock` (`docs/studio/own-blocks.md` 8): what it is and whose, what is worth knowing before one drives on it, and the way onto a track. Everything
//! in such a file but its shapes can be a stranger's words: names are checked by the reader, those inside of a look here, and nothing else of them is shown.

use std::rc::Rc;

use eframe::egui;
use tmds_core::blocks::{
    BlockFile, Finding, Footprint, FromTheGame, GamesShapes, Licence, Part, Thing, findings,
};
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Catalog;
use tmds_core::vfs::Vfs;
use tmds_models::open::{Game, not_as_seen};
use tmds_models::race_colours;

use super::{OpenContext, Tabs, Viewer, extension};
use crate::app::INTO_THE_GAME;
use crate::tracks::shape::can_be_changed;

/// How a block's file ends.
pub const ENDING: &str = "tmdsblock";

pub fn matches(path: &str, bytes: &[u8]) -> bool {
    extension(path) == ENDING || BlockFile::read(bytes).is_ok()
}

pub fn open(cx: &OpenContext<'_>) -> Tabs {
    vec![Box::new(BlockPage::new(cx))]
}

struct BlockPage {
    file: Result<Rc<BlockFile>, String>,
    /// Name and value.
    rows: Vec<(&'static str, String)>,
    /// What is worth knowing.
    said: Vec<String>,
    /// There is a game, and the block stands for one of its blocks.
    can_use: bool,
    wanted: bool,
    wanted_in_the_game: bool,
    /// Or why the block editor can't change it.
    can_change: Result<(), String>,
    wants_change: bool,
}

/// `The game's block sta/0x02`, as every command calls it.
fn thing(t: &Thing) -> String {
    match t {
        Thing::Block(b) => format!("the game's block {b}"),
        Thing::Car(..) => format!("the game's car {t}"),
    }
}

/// What a file has for one height. `is_lifted`: what is seen came out of its recipe.
fn part(p: &Part, is_lifted: bool) -> String {
    let seen = match (&p.look, is_lifted) {
        (_, true) => "the game's block, lifted",
        (Some(_), false) => "a look of its own",
        (None, false) => "the game's block",
    };
    match &p.shape {
        Some(s) => format!(
            "Seen: {seen}. Driven on: its own shape, {} triangles",
            s.mesh().triangles.len()
        ),
        None => format!("Seen: {seen}. Driven on: the game's block"),
    }
}

/// So many names are shown, and so much of each.
const NAMES: usize = 40;
const LONGEST: usize = 80;

/// The names inside of its looks, but for those that came out of its recipe and only have the game's: whoever gets the file can read them, and they can be those of people and folders.
fn names_inside(file: &BlockFile) -> Vec<String> {
    let (mut names, mut is_unread) = (std::collections::BTreeSet::new(), false);
    for (_, look) in file.looks_from_elsewhere() {
        match look.words() {
            Some(words) => names.extend(words.names),
            None => is_unread = true,
        }
    }
    let never = tmds_core::names::is_never_in_a_name;
    let shown = |n: &String| -> String {
        let short = n.chars().take(LONGEST);
        short.map(|c| if never(c) { '?' } else { c }).collect()
    };
    let mut said = Vec::new();
    if !names.is_empty() {
        let first: Vec<String> = names.iter().take(NAMES).map(shown).collect();
        let more = names.len().saturating_sub(NAMES);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        said.push(format!(
            "Names inside of its look, which everybody can read who gets the file: {}{more}.",
            first.join(", ")
        ));
    }
    if file.looks_from_elsewhere().next().is_some() {
        said.push(
            "Pictures can hold more than names: a photo often says where and when it was taken."
                .into(),
        );
    }
    if is_unread {
        said.push(
            "The names inside of a look can't be read, so nobody can say here what stands in it."
                .into(),
        );
    }
    said
}

/// What is seen of its looks against what is driven on, for each height. Nothing where that cannot be compared.
fn seen_and_driven(file: &BlockFile, vfs: &Vfs<'_>, catalog: &Catalog) -> [Vec<Finding>; 2] {
    let read = |p: &str| vfs.read_path(p).ok().map(|b| b.into_owned());
    let seen = || {
        // Without a look there is nothing new to be seen, and the rest is not read for that. One that came out of the recipe was lifted by the same rule as the shape.
        file.looks_from_elsewhere().next()?;
        let game = Game {
            catalog,
            cars: &CarLibrary::from_vfs(vfs).ok()?,
            colours: &race_colours(&read).ok()?,
            read: &read,
        };
        Some(not_as_seen(file, &game).map(|s| s.and_then(Result::ok).unwrap_or_default()))
    };
    seen().unwrap_or_default()
}

impl BlockPage {
    fn new(cx: &OpenContext<'_>) -> Self {
        let mut page = Self {
            file: BlockFile::read(cx.bytes)
                .map(Rc::new)
                .map_err(|e| format!("This block can't be opened: {e}.")),
            rows: Vec::new(),
            said: Vec::new(),
            can_use: false,
            wanted: false,
            wanted_in_the_game: false,
            can_change: Ok(()),
            wants_change: false,
        };
        let Ok(file) = &page.file else { return page };
        let from_game = cx.game.as_ref().and_then(|rom| {
            let both = rom.with_views(|rom, vfs| {
                let catalog = Catalog::from_rom(rom, vfs).ok()?;
                let games = GamesShapes::read(vfs, &catalog);
                let is_one = BlockFile::fits(file, &catalog).is_ok();
                let seen = is_one.then(|| seen_and_driven(file, vfs, &catalog));
                let can_change = can_be_changed(file, &catalog, vfs);
                Some((catalog, games, seen.unwrap_or_default(), can_change))
            });
            both.ok()?
        });
        let name = file.stands_for();
        let mut on = Footprint::of_size(file.size);
        match &from_game {
            None => page
                .said
                .push("Add your game, and you can use this block on its tracks.".into()),
            Some((catalog, .., can_change)) => match file.fits(catalog) {
                Ok(()) => {
                    page.can_use = true;
                    page.can_change.clone_from(can_change);
                    let piece = catalog.env(name.environment).pieces.get(&name.id);
                    on = piece.and_then(|p| Footprint::of(catalog, p)).unwrap_or(on);
                }
                Err(e) => page.said.push(format!("It can't be used: {e}.")),
            },
        }
        let [x, y, z] = file.size;
        let by = file.author.clone();
        let licence = match &file.licence {
            None => "Not said".to_owned(),
            Some(Licence::Ask) => "Ask before you use it".into(),
            Some(l) => l.name().to_owned(),
        };
        page.rows = vec![
            ("Version", file.revision.to_string()),
            ("Made by", by.unwrap_or_else(|| "Not said".into())),
            ("Licence", licence),
            (
                "Stands for",
                format!("{} {name}, {x} x {y} x {z} cells", name.environment.name()),
            ),
        ];
        let recipe = file.recipe().and_then(Result::ok);
        for (is_raised, height) in [(false, "On the ground"), (true, "Raised")] {
            let p = file.block.part(is_raised);
            if *p == Part::default() {
                continue;
            }
            let made = |r: &tmds_core::blocks::Recipe| {
                let shape = p.shape.as_ref();
                let look = p.look.as_ref();
                r.is_understood()
                    && shape.is_some_and(|s| r.has_made(is_raised, s))
                    && look.is_none_or(|l| r.has_made_look(is_raised, l))
            };
            let is_lifted = recipe.as_ref().is_some_and(made);
            page.rows.push((height, part(p, is_lifted)));
            let of_shape = p.shape.iter();
            let of_shape = of_shape.flat_map(|s| findings(s, &on, name.environment));
            let seen = from_game.iter().flat_map(|g| &g.2[usize::from(is_raised)]);
            for f in of_shape.chain(seen.cloned()) {
                // Corners beside each other are no gap in what the lifting rule has made: over all blocks it was 1 mm at most (block-editor.md 2.2).
                if is_lifted && matches!(f, Finding::Cracks { .. }) {
                    continue;
                }
                page.said.push(format!("{height}: {f}."));
            }
        }
        for b in &file.based_on {
            let name = b.name.as_deref().unwrap_or("a block without a name");
            let by = b.author.as_deref().map(|a| format!(" by {a}"));
            let text = format!("{name}, version {}{}", b.revision, by.unwrap_or_default());
            page.rows.push(("Based on", text));
        }
        let origin = file.origin(from_game.as_ref().map(|g| &g.1));
        if origin.answer() == FromTheGame::Yes {
            let mut from: Vec<String> = file
                .made_from
                .things()
                .flatten()
                .map(|t| thing(&t))
                .collect();
            from.extend(origin.looks.iter().map(thing));
            from.sort();
            from.dedup();
            let from = match from.is_empty() {
                true => "something of the game".to_owned(),
                false => from.join(", "),
            };
            page.said.push(format!(
                "It was made from {from}, so it is for your own computer, not for giving away."
            ));
        }
        if origin.answer() == FromTheGame::NobodyCanSay {
            let text = "Nobody can say here whether something of the game is in it. Give it away only if you know that there is nothing.";
            page.said.push(text.into());
        }
        page.said.extend(names_inside(file));
        page
    }
}

impl Viewer for BlockPage {
    fn title(&self) -> &str {
        "Block"
    }

    fn wants_use(&mut self) -> Option<Rc<BlockFile>> {
        let file = self.file.as_ref().ok()?;
        std::mem::take(&mut self.wanted).then(|| Rc::clone(file))
    }

    fn wants_into_game(&mut self) -> Option<Rc<BlockFile>> {
        let file = self.file.as_ref().ok()?;
        std::mem::take(&mut self.wanted_in_the_game).then(|| Rc::clone(file))
    }

    fn wants_change(&mut self) -> Option<Rc<BlockFile>> {
        let file = self.file.as_ref().ok()?;
        std::mem::take(&mut self.wants_change).then(|| Rc::clone(file))
    }

    fn ui(&mut self, ui: &mut egui::Ui, _bytes: &[u8]) {
        let file = match &self.file {
            Ok(file) => file,
            Err(e) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return;
            }
        };
        egui::ScrollArea::vertical()
            .id_salt("own_block")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading(&file.name);
                let has_shape = [&file.block.ground, &file.block.raised]
                    .iter()
                    .any(|p| p.shape.is_some());
                ui.label(match has_shape {
                    true => "A block of somebody's own, in place of one of the game's: you see it and drive on it.",
                    false => "Another look for one of the game's blocks. You drive on it as before.",
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
                    let button = egui::Button::new("Use it on a track").min_size(least);
                    let hover = "In place of the game's block, on the open track and on every other that you open, until you take it away";
                    let button = ui.add_enabled(self.can_use, button).on_hover_text(hover);
                    self.wanted |= button.clicked();
                    let can = self.can_use && self.can_change.is_ok();
                    let button = egui::Button::new("Change this block").min_size(least);
                    let is_theirs = file.author.is_some() || file.licence.is_some();
                    let hover = match is_theirs {
                        true => "Make it higher, or give it another shape. Yours becomes a block of its own, and this one stays",
                        false => "Make it higher, or give it another shape",
                    };
                    let button = ui.add_enabled(can, button).on_hover_text(hover);
                    self.wants_change |= button.clicked();
                    let button = egui::Button::new(INTO_THE_GAME).min_size(least);
                    let hover = "Into a copy of your game, for an emulator or your DS";
                    let button = ui.add_enabled(self.can_use, button).on_hover_text(hover);
                    self.wanted_in_the_game |= button.clicked();
                });
                if let (true, Err(why)) = (self.can_use, &self.can_change) {
                    let text = format!("This block can't be changed: {why}.");
                    ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
                }
                ui.add_space(6.0);
                egui::Grid::new("own_block_rows")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for (k, v) in &self.rows {
                            ui.label(*k);
                            ui.add(egui::Label::new(v).wrap());
                            ui.end_row();
                        }
                    });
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
