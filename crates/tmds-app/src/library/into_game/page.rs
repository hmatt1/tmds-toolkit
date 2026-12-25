//! What is on the page *Into the real game*, step by step.

use eframe::egui;
use tmds_core::custom::{GameName, Missing, NameProblem, Ready};
use tmds_core::save::SaveCopy;
use tmds_files::Written;
use tmds_session::build::DrivenHere;

use super::blocks::{Choice, Kind};
use super::files::{Beside, Picked, ago};
use super::{
    Asks, Goes, IntoGame, Made, Page, Save, TITLE, Taken, TmdsApp, TrackPart, Wanted, beside,
};
use crate::viewers::track::{places, sentence};

const IS_WEB: bool = cfg!(target_arch = "wasm32");
const FOR_YOURSELF: &str =
    "The copy of the game is for yourself, made from your own. Don't give it to anybody.";
const TRIED: &str =
    "Such copies were tried in the emulator melonDS. Nobody has tried them on a real DS yet.";
/// What is in the old save since then is not in the new one.
const PLAYED: &str = "If you have played since, make the copy again.";
/// How wide the lines get: longer ones are hard to read.
const WIDEST: f32 = 760.0;

fn wrapped(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).wrap());
}

fn step(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    wrapped(ui, egui::RichText::new(text).strong().size(15.0));
}

fn warning(ui: &mut egui::Ui, text: &str) {
    let color = ui.visuals().warn_fg_color;
    wrapped(ui, egui::RichText::new(text).color(color));
}

/// A button that a finger finds.
fn button(ui: &mut egui::Ui, is_free: bool, text: &str) -> bool {
    let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
    let button = egui::Button::new(text).min_size(least);
    ui.add_enabled(is_free, button).clicked()
}

/// A field for a name in the game, with what is wrong with it. Whether it has changed.
fn name_field(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    typed: &mut String,
    problem: impl Fn(&str) -> Option<NameProblem>,
) -> bool {
    let mut has_changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        let field = egui::TextEdit::singleline(typed)
            .char_limit(40)
            .hint_text(hint);
        has_changed = ui.add(field.desired_width(140.0)).changed();
    });
    let Some(e) = problem(typed) else {
        return has_changed;
    };
    warning(
        ui,
        &match e {
            NameProblem::Empty => "Type a name for it.".to_owned(),
            NameProblem::TooLong(n) => {
                format!("A name in the game has 10 characters at most, and this one has {n}.")
            }
            NameProblem::OuterSpace => "A name in the game can't begin or end with a space.".into(),
            NameProblem::Character(_) => {
                "The game's keyboard has only capital letters, digits, spaces and ' ! , . ?".into()
            }
        },
    );
    if let Some(near) = GameName::suggest(typed)
        && button(ui, true, &format!("Take {}", near.text()))
    {
        *typed = near.text().to_owned();
        has_changed = true;
    }
    has_changed
}

/// A track that is in the save, for the page only.
fn there(copy: &SaveCopy, place: u8) -> String {
    let Some(t) = copy.track_at(place) else {
        return "something that can't be read".to_owned();
    };
    let blocks = match t.blocks {
        1 => "1 block".to_owned(),
        n => format!("{n} blocks"),
    };
    let date = t.date.text().map(|d| format!(", saved {d}"));
    format!("\"{}\", {blocks}{}", t.name, date.unwrap_or_default())
}

/// Where the game has it, and what may go wrong there.
fn in_the_game(ui: &mut egui::Ui, ready: &Ready, driven: DrivenHere, is_as_built: bool) {
    if ready.track.is_driven() {
        wrapped(
            ui,
            "Your best time here goes along, so you can race it at once: Solo, then Custom.",
        );
    } else {
        let why = if !ready.missing.is_empty() {
            let all: Vec<String> = ready.missing.iter().map(Missing::to_string).collect();
            format!("It isn't finished yet: {}.", all.join("; "))
        } else if !is_as_built {
            "In the game some of its blocks are others, and nobody has driven it like that yet."
                .to_owned()
        } else {
            format!("{}.", driven.says())
        };
        wrapped(
            ui,
            format!(
                "{why} So the game has it in its editor first: Editor, then Load. Touch the flag there, drive to the finish without cheats, and save it. After that it is under Solo, Custom, too."
            ),
        );
        if is_as_built && ready.missing.is_empty() {
            wrapped(
                ui,
                "Or make a test drive here first, in one go: then your time goes along.",
            );
        }
    }
    if let Some(text) = ready.warning() {
        warning(ui, text);
    }
}

impl IntoGame {
    fn body(&mut self, ui: &mut egui::Ui) {
        if let Some(why) = &self.refused {
            wrapped(ui, egui::RichText::new(why).strong());
            return;
        }
        if self.is_all_made() {
            return self.how_to_play(ui);
        }
        wrapped(
            ui,
            match (self.track.is_some(), self.blocks.needs_a_copy()) {
                (true, false) => {
                    "Here you make a copy of your save with this track in it, for an emulator or your DS. Your own save stays as it is."
                }
                (true, true) => {
                    "Your game doesn't know the blocks of your own on this track. So you get two new files: a copy of your save with the track in it, and a copy of your game with the blocks. Your own files stay as they are."
                }
                (false, _) => {
                    "Here you make a copy of your game with this block in it, for an emulator or your DS. Your own game stays as it is."
                }
            },
        );
        let mut n = 0;
        let mut next = |ui: &mut egui::Ui, text: &str| {
            n += 1;
            step(ui, &format!("{n}. {text}"));
        };
        let has_track = self.track.is_some();
        if !self.blocks.kinds.is_empty() {
            next(
                ui,
                if has_track {
                    "Your blocks"
                } else {
                    "Your block"
                },
            );
            let is_free = !self.is_half_way();
            ui.add_enabled_ui(is_free, |ui| self.blocks_part(ui));
        }
        next(ui, "Your save");
        self.save_part(ui);
        if has_track {
            next(ui, "The track in the game");
            // Not after the copy of the save was downloaded: that has it as it was then.
            let has_save = self.made.as_ref().is_some_and(|m| m.save.is_some());
            ui.add_enabled_ui(!has_save, |ui| self.track_part(ui));
        }
        next(ui, "The new files");
        self.files_part(ui);
    }

    fn blocks_part(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        let has_track = self.track.is_some();
        for (k, kind) in self.blocks.kinds.iter().enumerate() {
            if has_track && let Some(i) = one_kind(ui, kind) {
                chosen = Some((k, i));
            }
        }
        if let Some((k, i)) = chosen {
            self.blocks.choose(k, i);
            if let Some(t) = &mut self.track {
                t.ready = None;
            }
        }
        if self.blocks.has_work() {
            ui.weak("Your blocks are being made ready for the game.");
            return;
        }
        match self.blocks.together() {
            Some(Err(why)) => {
                let text = match has_track {
                    true => "These blocks can't go into the game together",
                    false => "It can't go into the game",
                };
                warning(ui, &format!("{text}: {}.", why.trim_end_matches('.')));
            }
            Some(Ok(t)) if self.blocks.needs_a_copy() => {
                wrapped(ui, match t.tracks {
                    0 => "None of the game's own tracks has such a block, so they all stay as they are.".to_owned(),
                    1 => format!("1 of the game's own 123 tracks has such a block, and changes in the copy. {}", t.medals),
                    n => format!("{n} of the game's own 123 tracks have such blocks, and change in the copy. {}", t.medals),
                });
                wrapped(
                    ui,
                    "Other tracks of your own that have such blocks change as well.",
                );
                if t.may_freeze {
                    warning(
                        ui,
                        "On some of the game's tracks this may be too much for its memory: it can freeze there, also at the finish. Simpler blocks need less.",
                    );
                }
                if self.blocks.is_unseen() {
                    warning(
                        ui,
                        "It has no look of its own at some height. In the game you see the game's block there and drive on yours: where the two differ, the car floats or sinks in.",
                    );
                }
                for s in self.blocks.said() {
                    wrapped(ui, s);
                }
            }
            _ => {}
        }
    }

    fn save_part(&mut self, ui: &mut egui::Ui) {
        let has_track = self.track.is_some();
        match &self.save {
            None if has_track => wrapped(
                ui,
                "Close the game first: while it runs, your last changes may not be in the file yet.",
            ),
            None => wrapped(
                ui,
                "Without it, the game begins anew in the copy. If you want to go on there with what you have, close the game and pick your save: then you get a copy of that, too.",
            ),
            Some(s) => save_facts(ui, s, has_track),
        }
        let text = match &self.save {
            None => "Pick your save",
            Some(_) => "Pick another one",
        };
        if button(ui, !self.files.is_busy, text) {
            self.files.pick_save(ui.ctx());
        }
        if self.save.is_none() {
            let text = "An emulator keeps it beside the game: it has the game's name and ends in .sav, or in .dsv for DeSmuME.";
            wrapped(ui, egui::RichText::new(text).weak());
        }
    }

    fn track_part(&mut self, ui: &mut egui::Ui) {
        let is_as_built = self.blocks.is_as_built();
        let Some(t) = &mut self.track else { return };
        let problem = |s: &str| GameName::new(s).err();
        let hint = "MY TRACK";
        if name_field(ui, "Its name there", hint, &mut t.called, problem) {
            // The answer was about another name.
            self.taken = None;
        }
        let problem = |s: &str| (!s.is_empty()).then(|| GameName::new(s).err())?;
        let hint = "can stay empty";
        name_field(ui, "Who has built it", hint, &mut t.author, problem);
        let Some(t) = &self.track else { return };
        match &t.ready {
            // Then the blocks have to be chosen first, and that is said there.
            None if self.blocks.has_work() || self.blocks.is_chosen() => {
                ui.weak("The track is being looked at.");
            }
            None => {}
            Some(Err(why)) => warning(ui, &format!("It can't go into the game. {why}")),
            Some(Ok((ready, driven))) => in_the_game(ui, ready, *driven, is_as_built),
        }
        let (Some(copy), Ok(name)) = (self.copy(), t.name()) else {
            return;
        };
        let goes = self.goes(copy, &name);
        let mut answer = (self.taken, self.over);
        // It is still there once it is answered, so that somebody can think better of it.
        if let Some(place) = copy.place_of(name.text()) {
            let track = there(copy, place);
            wrapped(
                ui,
                format!("Your save has a track of this name already: {track}. What do you want?"),
            );
            let both = beside(copy, &name);
            let both = format!("Keep both: the new one is called {}", both.text());
            for (text, taken) in [
                ("Put the new one in its place", Taken::Instead),
                (&both[..], Taken::Beside),
            ] {
                if ui.radio(self.taken == Some(taken), text).clicked() {
                    answer.0 = Some(taken);
                }
            }
        }
        let is_asked = !matches!(goes, Err(Asks::Taken)) && self.taken != Some(Taken::Instead);
        if copy.first_free().is_none() && is_asked {
            wrapped(
                ui,
                "All 60 places of your save are taken. Which track makes room for the new one?",
            );
            let now = self.over.map(|place| there(copy, place));
            let wide = ui.available_width().min(360.0);
            let list = egui::ComboBox::from_id_salt("into_game_over").width(wide);
            let now = now.unwrap_or_else(|| "Choose a track".to_owned());
            list.truncate().selected_text(now).show_ui(ui, |ui| {
                for place in 0..60 {
                    let is_it = self.over == Some(place);
                    if ui.selectable_label(is_it, there(copy, place)).clicked() {
                        answer.1 = Some(place);
                    }
                }
            });
        }
        match goes {
            Ok((_, Goes::Free)) => wrapped(
                ui,
                "It goes into the first free place of your save. Your other tracks stay.",
            ),
            Ok((_, Goes::Instead(place))) => wrapped(
                ui,
                format!(
                    "In the copy it takes the place of {}. In your own save that one stays.",
                    there(copy, place)
                ),
            ),
            Err(_) => {}
        }
        (self.taken, self.over) = answer;
    }

    fn files_part(&mut self, ui: &mut egui::Ui) {
        let needs_a_copy = self.blocks.needs_a_copy();
        let has_save = self.save.is_some() || self.track.is_some();
        let is_half_way = self.is_half_way();
        ui.horizontal_wrapped(|ui| {
            ui.label("Name");
            let wide = ui.available_width().min(300.0);
            let field = egui::TextEdit::singleline(&mut self.file).char_limit(120);
            ui.add_enabled(!is_half_way, field.desired_width(wide));
        });
        let why = self.name_trouble();
        let (game, save) = (self.game_name(), self.save_name());
        match (why, has_save, needs_a_copy) {
            (Some(why), ..) => warning(ui, why),
            (None, true, true) => wrapped(
                ui,
                format!(
                    "You get \"{game}\" and \"{save}\". Both have one name, because the game finds its save by that."
                ),
            ),
            (None, true, false) => wrapped(ui, format!("You get \"{save}\".")),
            (None, false, _) => wrapped(ui, format!("You get \"{game}\".")),
        }
        let old = self.old_ending().filter(|_| self.copy().is_some());
        if let Some(old) = old.filter(|old| old != self.ending()) {
            let now = self.ending();
            wrapped(
                ui,
                match &old[..] {
                    "" => format!(
                        "Your save's name has no ending. The new one ends in .{now}, as saves of this kind do."
                    ),
                    _ => format!(
                        "Your save ends in .{old}, but the new one ends in .{now}, as saves of this kind do."
                    ),
                },
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.folder_part(ui);
        ui.add_space(6.0);
        let waits = self.waits_for();
        let is_ready = waits.is_none() && why.is_none() && !self.files.is_busy;
        for (text, wanted) in self.buttons(has_save, needs_a_copy) {
            let high = ui.spacing().interact_size.y.max(32.0);
            let text = egui::RichText::new(text).strong();
            let button = egui::Button::new(text).fill(crate::tracks::DRIVE);
            let button = button.min_size(egui::vec2(160.0, high));
            if ui.add_enabled(is_ready, button).clicked() {
                self.wanted = Some(wanted);
                ui.ctx().request_repaint();
            }
        }
        if self.made.is_some() {
            wrapped(
                ui,
                "One of the two files is on its way. The other one is still missing.",
            );
            wrapped(
                ui,
                "They belong together, so the name and the blocks stay as they are until you have both.",
            );
            if button(ui, !self.files.is_busy, "Begin anew") {
                (self.made, self.trouble) = (None, None);
            }
        }
        if let Some(waits) = waits {
            ui.weak(waits);
        }
        if let Some(why) = &self.trouble {
            let color = ui.visuals().error_fg_color;
            wrapped(ui, egui::RichText::new(why).color(color));
        }
        ui.add_space(4.0);
        if needs_a_copy {
            wrapped(ui, egui::RichText::new(FOR_YOURSELF).weak());
        }
        wrapped(ui, egui::RichText::new(TRIED).weak());
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn buttons(&self, has_save: bool, needs_a_copy: bool) -> Vec<(&'static str, Wanted)> {
        let text = match has_save && needs_a_copy {
            true => "Make both copies",
            false => "Make the copy",
        };
        vec![(text, Wanted::All)]
    }

    /// One for each file: browsers stop a second download that begins by itself.
    #[cfg(target_arch = "wasm32")]
    fn buttons(&self, has_save: bool, needs_a_copy: bool) -> Vec<(&'static str, Wanted)> {
        let game = needs_a_copy.then_some(("Download the new game", Wanted::Game));
        let save = has_save.then_some(("Download the new save", Wanted::Save));
        game.into_iter().chain(save).collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn folder_part(&mut self, ui: &mut egui::Ui) {
        if let Some(folder) = &self.folder {
            let is_beside = |s: &Save| s.picked.source.parent() == Some(folder);
            let is_beside = self.save.as_ref().is_some_and(is_beside);
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            let name = name.to_string_lossy();
            wrapped(
                ui,
                match is_beside {
                    true => format!("In the folder \"{name}\", beside your save."),
                    false => format!("In the folder \"{name}\"."),
                },
            );
        }
        let text = match &self.folder {
            Some(_) => "Another folder",
            None => "Choose a folder",
        };
        if button(ui, !self.files.is_busy, text) {
            self.files.pick_folder(ui.ctx());
        }
    }

    /// Once all of it is there.
    fn how_to_play(&self, ui: &mut egui::Ui) {
        let Some(Made {
            save,
            game,
            old: kept,
        }) = &self.made
        else {
            return;
        };
        let is_two = save.is_some() && game.is_some();
        step(
            ui,
            match (IS_WEB, is_two) {
                (false, true) => "Both copies are ready",
                (false, false) => "The copy is ready",
                (true, true) => "Your browser is downloading both copies",
                (true, false) => "Your browser is downloading the copy",
            },
        );
        for name in game.iter().chain(save) {
            wrapped(ui, egui::RichText::new(name).strong());
        }
        wrapped(
            ui,
            match IS_WEB {
                false => {
                    "What was written was read again, and it is good. Your own files were not changed."
                }
                true => {
                    "What you get was checked before it was handed over. Your own files were not changed."
                }
            },
        );
        if IS_WEB && is_two {
            wrapped(
                ui,
                "Look at the names in your downloads: they have to be the same but for the ending. Some browsers put a number behind one of them.",
            );
        }
        let old = self.save.as_ref().map(|s| &s.picked.name);
        match (game, save, old) {
            (Some(game), Some(_), _) => {
                step(ui, "In an emulator");
                wrapped(
                    ui,
                    format!(
                        "Leave both files in one folder and open \"{game}\": the emulator finds the new save by itself. If your emulator keeps all saves in a folder of their own, put the new save there. Don't load a save state from before: the old save is in it."
                    ),
                );
                wrapped(ui, PLAYED);
                step(ui, "On a flash card");
                wrapped(
                    ui,
                    "Copy both files to where your game and its save are on the card, and eject the card properly before you take it out.",
                );
            }
            (Some(game), None, _) => {
                step(ui, "In an emulator");
                wrapped(
                    ui,
                    format!(
                        "Open \"{game}\". The game begins anew there, with a save of its own. What you have done in your own game stays apart."
                    ),
                );
                step(ui, "On a flash card");
                wrapped(
                    ui,
                    "Copy the file to where your game is on the card, and eject the card properly before you take it out.",
                );
            }
            (None, Some(save), Some(old)) => {
                let kept = kept.as_deref().unwrap_or_default();
                let or_another = match IS_WEB {
                    true => " If there is such a file already, take another name.",
                    false => "",
                };
                step(ui, "In an emulator or on a flash card");
                for (n, text) in [
                    format!("Close the game. {PLAYED}"),
                    format!("Rename your old save \"{old}\" to \"{kept}\", and keep it.{or_another}"),
                    format!("Rename the new one, \"{save}\", to \"{old}\", and put it where the old one was."),
                    "Start the game anew. Don't load a save state from before: the old save is in it.".to_owned(),
                ].iter().enumerate() {
                    wrapped(ui, format!("{}. {text}", n + 1));
                }
                wrapped(ui, "Eject a flash card properly before you take it out.");
            }
            _ => {}
        }
        match &self.track {
            Some(TrackPart {
                ready: Some(Ok((ready, driven))),
                ..
            }) => {
                step(ui, "Where the track is");
                in_the_game(ui, ready, *driven, self.blocks.is_as_built());
            }
            _ => {
                step(ui, "Where the block is");
                wrapped(
                    ui,
                    "On every track that has the block in whose place it stands. In the game's editor it is there, too, but in the list it still has the old picture.",
                );
            }
        }
        step(ui, "Good to know");
        wrapped(ui, TRIED);
        if game.is_some() {
            wrapped(ui, FOR_YOURSELF);
        }
        if save.is_some() {
            wrapped(
                ui,
                "The new save has all that yours has, also the names of all players. Think of that before you give it to anybody.",
            );
        }
    }
}

/// The blocks of one number on the track. What somebody has chosen for all its places.
fn one_kind(ui: &mut egui::Ui, kind: &Kind) -> Option<usize> {
    for c in &kind.choices {
        if let Some(why) = c.why_not() {
            let why = why.trim_end_matches('.');
            warning(ui, &format!("{} can't go into the game: {why}.", c.name()));
        }
    }
    if !kind.is_asked() {
        if let Some(own) = kind.choices.first() {
            wrapped(ui, format!("{}, in {}.", own.name(), places(own.places)));
        }
        return None;
    }
    let unlike = kind.choices.iter().filter(|c| c.places > 0).count() > 1;
    let kind_is = &kind.called;
    wrapped(
        ui,
        match unlike {
            true => format!(
                "In the game all blocks of one kind look and drive the same. On this track those of the kind {kind_is} are not all alike. Which one should all of them be there?"
            ),
            false => format!(
                "So the blocks of the kind {kind_is} have to be others there. Which one should all of them be?"
            ),
        },
    );
    let mut chosen = None;
    for (i, c) in kind.choices.iter().enumerate() {
        let now = match c.places {
            0 => String::new(),
            n => format!(", now in {}", places(n)),
        };
        let text = sentence(&format!("{}{now}", c.name()));
        let is_chosen = kind.chosen == Some(i);
        let radio = egui::RadioButton::new(is_chosen, text.trim_end_matches('.'));
        let can = Choice::why_not(c).is_none();
        if ui.add_enabled(can, radio).clicked() {
            chosen = Some(i);
        }
    }
    chosen
}

/// What there is to say of a save that was picked.
fn save_facts(ui: &mut egui::Ui, s: &Save, has_track: bool) {
    wrapped(ui, egui::RichText::new(&s.picked.name).strong());
    let copy = match &s.copy {
        Ok(copy) => copy,
        // Its age says nothing any more.
        Err(why) => return warning(ui, &format!("There can be no copy of it. {why}")),
    };
    if has_track {
        let free = copy.free_places();
        let has = match 60 - free {
            1 => "1 track of your own".to_owned(),
            n => format!("{n} tracks of your own"),
        };
        wrapped(ui, format!("It has {has}, and room for {free} more."));
    }
    for note in copy.notes() {
        wrapped(ui, sentence(&note.to_string()));
    }
    const THEN: &str = "If the game is still running, close it, and pick the save again.";
    match s.picked.written {
        Written::LongAgo => {
            if let Some(age) = s.picked.age {
                wrapped(ui, format!("It was last written {}.", ago(age)));
            }
        }
        Written::JustNow => warning(ui, &format!("It was written only minutes ago. {THEN}")),
        Written::NoTelling => warning(
            ui,
            &format!("Its date can't be right, so it may have been written just now. {THEN}"),
        ),
    }
    others_beside(ui, &s.picked);
}

/// Another save belongs to the same game: only one of them goes on, and it may be the other one.
fn others_beside(ui: &mut egui::Ui, picked: &Picked) {
    let youngest = |b: &&Beside| b.age.unwrap_or(u64::MAX);
    let Some(other) = picked.beside.iter().min_by_key(youngest) else {
        return;
    };
    let name = &other.name;
    let there = match picked.beside.len() {
        1 => format!("There are two saves of this name here: this one and \"{name}\"."),
        n => format!(
            "There are {} saves of this name here. The newest of the others is \"{name}\".",
            n + 1
        ),
    };
    const PICK: &str = "Pick the one that you play with.";
    match (picked.age, other.age) {
        (Some(this), Some(that)) if that < this => warning(
            ui,
            &format!(
                "{there} The other one is newer: it was last written {}. {PICK}",
                ago(that)
            ),
        ),
        (Some(this), Some(that)) if this < that => wrapped(
            ui,
            format!(
                "{there} This one is newer: the other one was last written {}.",
                ago(that)
            ),
        ),
        _ => warning(
            ui,
            &format!("{there} Their dates don't say which one is newer. {PICK}"),
        ),
    }
}

impl TmdsApp {
    pub(in crate::app::flow) fn real_game_page(&mut self, ui: &mut egui::Ui) {
        let Some(mut one) = self.desk.into_game.take() else {
            self.desk.page = Page::Views;
            return;
        };
        let mut leaves = false;
        let page = egui::ScrollArea::vertical().id_salt("into_game");
        page.auto_shrink([false, false]).show(ui, |ui| {
            leaves = ui.button("Back").clicked();
            ui.add_space(4.0);
            ui.heading(TITLE);
            wrapped(ui, format!("\"{}\". {}.", one.name, one.about));
            ui.add_space(4.0);
            ui.scope(|ui| {
                ui.set_max_width(ui.available_width().min(WIDEST));
                one.body(ui);
            });
            ui.add_space(12.0);
        });
        if leaves {
            self.desk.page = one.back();
        }
        self.desk.into_game = Some(one);
    }
}
