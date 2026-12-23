//! The start page and the Library page (`docs/studio/library.md` §3 and §5), and the line that says what has happened. They only draw
//! and say what was clicked; `flow.rs` does it.

use eframe::egui;

use super::rules::{GAME_NAME, size};
use super::store::Trouble;

/// Where things are kept, which decides about the words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Browser,
    Computer,
}

/// This app's.
pub const HERE: Place = if cfg!(target_arch = "wasm32") {
    Place::Browser
} else {
    Place::Computer
};

/// What was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Add,
    ShowGame,
    KeepGame,
    ForgetGame,
    CloseGame,
    ShowSave(u32),
    CloseSave(u32),
    ShowSingle,
    CloseSingle,
    ForgetEverything,
    /// Of the browser: that it does not clear our storage.
    AskToKeep,
    OpenFolder,
    Reload,
}

/// What came of asking the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Promise {
    Yes,
    No,
}

impl Place {
    /// "until you close ..."
    fn closing(self) -> &'static str {
        match self {
            Self::Browser => "until you close this tab",
            Self::Computer => "until you close this window",
        }
    }

    pub fn game_kept(self) -> &'static str {
        match self {
            Self::Browser => {
                "Your game is ready. It is kept in this browser and opens by itself next time."
            }
            Self::Computer => {
                "Your game is ready. It is kept on this computer and opens by itself next time."
            }
        }
    }

    pub fn game_open(self) -> String {
        format!("Your game is ready. It is open {}.", self.closing())
    }

    pub fn full(self) -> String {
        format!(
            "There is no room to keep this file on this device. You can use it {}.",
            self.closing()
        )
    }

    /// Why nothing can be kept.
    pub fn trouble(self, why: Trouble) -> &'static str {
        match (self, why) {
            (Self::Browser, Trouble::Newer) => {
                "Your library was last used by a newer version of the toolkit. Reload this page to use it."
            }
            (Self::Computer, Trouble::Newer) => {
                "Your library was last used by a newer version of the toolkit. Get that version to use it."
            }
            (Self::Browser, _) => {
                "Your browser doesn't let this page keep files. Everything works until you close this tab. Its privacy \
                 settings may be the reason."
            }
            (Self::Computer, _) => {
                "The toolkit can't keep files on this computer, because it may not write to its folder. Everything works \
                 until you close this window."
            }
        }
    }

    fn where_and_how_long(self) -> &'static [&'static str] {
        match self {
            Self::Browser => &[
                "In this browser's own storage, on this device. Nothing is uploaded, and your original files are never changed.",
                "Your browser may clear that storage: when the device runs out of room, when you clear your browsing data, \
                 in Safari after a week without a visit, and in a private window when you close it. So keep your original \
                 files.",
                "The other pages at hmatt1.github.io, by the same author, share this storage and could technically read it.",
            ],
            Self::Computer => &[
                "In a folder of the toolkit's own, on this computer. Nothing is uploaded, and your original files are never \
                 changed.",
                "They stay there until you forget them here.",
            ],
        }
    }
}

// --- the start page -----------------------------------------------------------------------------------------

pub struct Start<'a> {
    pub place: Place,
    /// A save waits for the game.
    pub save_waits: bool,
    pub trouble: Option<Trouble>,
    /// The dialog is open, or a file is being read.
    pub busy: bool,
    /// Whether the game shall be kept.
    pub keep: &'a mut bool,
    /// Whether it is explained why files may be gone.
    pub gone: &'a mut bool,
}

/// One thing to do: add the game.
pub fn start(ui: &mut egui::Ui, s: &mut Start<'_>) -> Option<Act> {
    let mut act = None;
    let area = ui.available_rect_before_wrap();
    let width = area.width().min(460.0);
    let top = (area.height() * 0.2).clamp(12.0, 170.0);
    let middle = egui::Rect::from_min_max(
        egui::pos2(area.center().x - width / 2.0, area.top()),
        egui::pos2(area.center().x + width / 2.0, area.bottom()),
    );
    let layout = egui::Layout::top_down(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(middle).layout(layout), |ui| {
        egui::ScrollArea::vertical().id_salt("start").show(ui, |ui| {
            ui.add_space(top);
            let title = if s.save_waits {
                "Now add your game"
            } else {
                "TrackMania DS toolkit"
            };
            ui.label(egui::RichText::new(title).size(28.0).strong());
            ui.add_space(4.0);
            let below = if s.save_waits {
                "Your save is open. Your tracks are built from the blocks in the game."
            } else {
                "See the tracks, cars and sounds in your own copy of the game."
            };
            ui.label(egui::RichText::new(below).size(15.0));
            ui.add_space(24.0);
            let text = egui::RichText::new("Add your game…").size(19.0);
            let fill = ui.visuals().selection.bg_fill;
            let text = text.color(ui.visuals().selection.stroke.color);
            let button = egui::Button::new(text).fill(fill).min_size(egui::vec2(230.0, 46.0));
            if ui.add_enabled(!s.busy, button).clicked() {
                act = Some(Act::Add);
            }
            ui.add_space(4.0);
            ui.weak(match s.place {
                Place::Browser => "or drop the file anywhere on this page",
                Place::Computer => "or drop the file anywhere on this window",
            });
            ui.add_space(14.0);
            match s.trouble {
                // A box that could not keep its promise is not offered.
                Some(why) => {
                    ui.colored_label(ui.visuals().warn_fg_color, s.place.trouble(why));
                    if why == Trouble::Newer && s.place == Place::Browser && ui.button("Reload").clicked() {
                        act = Some(Act::Reload);
                    }
                }
                None => {
                    ui.checkbox(s.keep, "Keep it on this device for next time");
                }
            }
            ui.add_space(22.0);
            ui.weak(
                "You need the game file of TrackMania DS (USA). It usually ends in .nds. It stays on this device: nothing \
                 is uploaded.",
            );
            // On a computer nobody clears it.
            if s.place == Place::Browser && s.trouble.is_none() {
                ui.add_space(8.0);
                if *s.gone {
                    ui.label("Browsers sometimes clear what pages have kept. Add your game again: the button above takes it.");
                } else if ui.link("Been here before, and your files are gone?").clicked() {
                    *s.gone = true;
                }
            }
            ui.add_space(12.0);
        });
    });
    act
}

// --- the Library page ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    Kept,
    /// Kept, but its file is damaged.
    Damaged,
    /// Only until the window is closed.
    Open,
}

pub struct SaveRow<'a> {
    pub id: u32,
    pub name: &'a str,
    pub tracks: usize,
}

pub struct SingleRow<'a> {
    pub name: &'a str,
    /// "Model", "Script".
    pub what: &'a str,
    pub len: u64,
}

pub struct Shown<'a> {
    pub place: Place,
    pub game: Option<GameState>,
    pub saves: Vec<SaveRow<'a>>,
    pub single: Option<SingleRow<'a>>,
    /// Bytes of ours in the storage.
    pub kept: u64,
    /// Things there that this version does not know.
    pub others: usize,
    pub trouble: Option<Trouble>,
    pub busy: bool,
    pub promise: Option<Promise>,
    /// "Forget everything" has been clicked and is to be confirmed.
    pub confirm: &'a mut bool,
}

const GAME_LEN: u64 = tmds_core::rom::SUPPORTED_SIZE as u64;

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// One thing: what it is, and its buttons beside it, or below it on a phone.
fn item(
    ui: &mut egui::Ui,
    name: &str,
    about: &str,
    warn: bool,
    buttons: &[(&str, &str, Act)],
) -> Option<Act> {
    let mut act = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let text = |ui: &mut egui::Ui| {
            ui.vertical(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(name).strong().size(15.0)).truncate());
                if warn {
                    ui.colored_label(ui.visuals().warn_fg_color, about);
                } else {
                    ui.weak(about);
                }
            });
        };
        let button =
            |ui: &mut egui::Ui, act: &mut Option<Act>, (b, hover, a): &(&str, &str, Act)| {
                if ui.button(*b).on_hover_text(*hover).clicked() {
                    *act = Some(*a);
                }
            };
        if ui.available_width() < 480.0 {
            text(ui);
            ui.horizontal_wrapped(|ui| {
                for b in buttons {
                    button(ui, &mut act, b);
                }
            });
        } else {
            // As high as its two lines, not as all that is left of the page.
            let size = egui::vec2(ui.available_width(), 40.0);
            let row = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(size, row, |ui| {
                for b in buttons.iter().rev() {
                    button(ui, &mut act, b);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), text);
            });
        }
    });
    act
}

pub fn library(ui: &mut egui::Ui, s: &mut Shown<'_>) -> Option<Act> {
    let mut act = None;
    egui::ScrollArea::vertical()
        .id_salt("library")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width().min(720.0);
            let side = (ui.available_width() - width) / 2.0;
            ui.horizontal_top(|ui| {
                // Not even its own gap where there is no room.
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.reset_style();
                    ui.set_width(width);
                    act = contents(ui, s);
                });
            });
        });
    act
}

fn contents(ui: &mut egui::Ui, s: &mut Shown<'_>) -> Option<Act> {
    let mut act = None;
    ui.add_space(6.0);
    ui.heading("Library");
    ui.add_space(8.0);
    if let Some(why) = s.trouble {
        ui.colored_label(ui.visuals().warn_fg_color, s.place.trouble(why));
        if why == Trouble::Newer && s.place == Place::Browser && ui.button("Reload").clicked() {
            act = Some(Act::Reload);
        }
        ui.add_space(8.0);
    }
    let close = "It is not kept. Your own file stays as it is.";
    let show = ("Show tracks", "Go to its tracks");
    ui.strong("Your game");
    let forget = (
        "Forget",
        "Remove the toolkit's copy. Your own file stays as it is.",
        Act::ForgetGame,
    );
    let of_the_game = match s.game {
        Some(GameState::Kept) => {
            let about = format!("{} · kept", size(GAME_LEN));
            item(
                ui,
                GAME_NAME,
                &about,
                false,
                &[(show.0, show.1, Act::ShowGame), forget],
            )
        }
        Some(GameState::Damaged) => {
            let about = "This file was damaged while it was kept. Forget it, or add it again.";
            item(ui, GAME_NAME, about, true, &[forget])
        }
        Some(GameState::Open) => {
            let about = format!("{} · only open now", size(GAME_LEN));
            let mut buttons = vec![(show.0, show.1, Act::ShowGame)];
            if s.trouble.is_none() {
                buttons.push((
                    "Keep it",
                    "Then it opens by itself next time",
                    Act::KeepGame,
                ));
            }
            buttons.push(("Close", close, Act::CloseGame));
            item(ui, GAME_NAME, &about, false, &buttons)
        }
        None => {
            ui.weak("Not here yet. Everything in the toolkit is made from it.");
            None
        }
    };
    act = act.or(of_the_game);
    if !s.saves.is_empty() {
        ui.add_space(10.0);
        ui.strong("Your saves");
        for save in &s.saves {
            let about = format!("{} · only open now", count(save.tracks, "track", "tracks"));
            let buttons = [
                (show.0, show.1, Act::ShowSave(save.id)),
                ("Close", close, Act::CloseSave(save.id)),
            ];
            // Without the game there is nothing to show them with.
            let from = usize::from(!matches!(s.game, Some(GameState::Kept | GameState::Open)));
            let clicked = ui.push_id(save.id, |ui| {
                item(ui, save.name, &about, false, &buttons[from..])
            });
            act = act.or(clicked.inner);
        }
    }
    if let Some(single) = &s.single {
        ui.add_space(10.0);
        ui.strong("Single files");
        let about = format!("{} · {} · only open now", single.what, size(single.len));
        let buttons = [
            ("Open", "Look at it", Act::ShowSingle),
            ("Close", close, Act::CloseSingle),
        ];
        act = act.or(item(ui, single.name, &about, false, &buttons));
    }
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!s.busy, egui::Button::new("Add a file…"))
            .clicked()
        {
            act = Some(Act::Add);
        }
        ui.weak("or drop files anywhere: your game, saves of it, single models and scripts");
    });
    if s.trouble.is_none() {
        ui.add_space(10.0);
        ui.separator();
        act = act.or(storage(ui, s));
    }
    ui.add_space(12.0);
    act
}

/// How much is kept, and how to be rid of it.
fn storage(ui: &mut egui::Ui, s: &mut Shown<'_>) -> Option<Act> {
    let mut act = None;
    let is_empty = s.kept == 0 && s.others == 0;
    let here = match s.place {
        Place::Browser => "in this browser, on this device only",
        Place::Computer => "on this computer only",
    };
    ui.horizontal_wrapped(|ui| {
        if is_empty {
            ui.label(format!("Nothing is kept {here}."));
            *s.confirm = false;
            return;
        }
        ui.label(format!("{} kept {here}.", size(s.kept)));
        if !*s.confirm {
            if ui.button("Forget everything…").clicked() {
                *s.confirm = true;
            }
            return;
        }
        let what = match (s.game, s.others) {
            (Some(GameState::Kept | GameState::Damaged), 0) => {
                "Forget the game, and close everything?".to_owned()
            }
            (Some(GameState::Kept | GameState::Damaged), n) => {
                format!(
                    "Forget the game and {}, and close everything?",
                    count(n, "other thing", "other things")
                )
            }
            (_, n) => format!(
                "Forget {}, and close everything?",
                count(n, "thing", "things")
            ),
        };
        ui.colored_label(ui.visuals().warn_fg_color, what);
        if ui.button("Yes, forget everything").clicked() {
            act = Some(Act::ForgetEverything);
            *s.confirm = false;
        }
        if ui.button("No").clicked() {
            *s.confirm = false;
        }
    });
    if s.others > 0 {
        ui.weak(format!(
            "{} in it can't be shown by this version of the toolkit.",
            count(s.others, "thing", "things")
        ));
    }
    ui.collapsing("Where are my files, and for how long?", |ui| {
        for text in s.place.where_and_how_long() {
            ui.label(*text);
        }
        ui.add_space(4.0);
        match s.place {
            Place::Computer => {
                if !is_empty && ui.button("Open the folder").clicked() {
                    act = Some(Act::OpenFolder);
                }
            }
            Place::Browser => {
                let button = ui.button("Ask my browser to keep them");
                if button.on_hover_text("Your browser may ask you a question, too").clicked() {
                    act = Some(Act::AskToKeep);
                }
                match s.promise {
                    Some(Promise::Yes) => {
                        ui.label("Your browser has promised to keep them until you clear them yourself.");
                    }
                    Some(Promise::No) => {
                        ui.label("Your browser has made no promise. It may do so when you have been here more often.");
                    }
                    None => {}
                }
            }
        }
    });
    act
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "pages_tests.rs"]
mod tests;
