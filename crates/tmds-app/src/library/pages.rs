//! The start page and the Library page (`docs/studio/library.md` 3 and 5), and the words for what has happened. They only draw and say
//! what was clicked; `flow.rs` does it.

use std::borrow::Cow;

use eframe::egui;

use super::index::Meant;
use super::rules::size;
use super::store::Trouble;
use crate::site::Install;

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

/// What that page is called.
pub const PROGRAMS: &str = "Programs and AI";

/// What a row is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thing {
    Game,
    /// An open save, by its number in this run.
    Save(u32),
    /// The single file that is open.
    Single,
    /// A ghost that is only open now, by its number in this run.
    Ghost(u32),
    /// The tries of a training that are only open now, by the SHA-1 of their file.
    Pack(String),
    /// Something in the library that is not open, by its id there.
    Stored(String),
}

/// What was clicked. A new name is in [`Shown::renaming`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Add,
    Show(Thing),
    /// A ghost, as a file of one's own.
    SaveFile(Thing),
    /// A block in the library: on in the block editor, or onto a track.
    Change(String),
    UseBlock(String),
    Keep(Thing),
    /// Into the recycle bin; the game is forgotten.
    Remove(Thing),
    /// For good. First it is asked.
    Delete(Thing),
    Close(Thing),
    Rename(Thing),
    /// What could not be read.
    TryAgain,
    /// Of the library, as one file.
    Export(Export),
    ForgetEverything,
    /// Everything that somebody has chosen for themselves is as in the beginning.
    UsualSettings,
    /// Of the browser: that it does not clear our storage.
    AskToKeep,
    OpenFolder,
    Reload,
    /// The page gets an icon of its own.
    Install,
    OpenBin,
    /// The page Library.
    OpenLibrary,
    /// The page Programs and AI.
    OpenPrograms,
    /// Out of the recycle bin again.
    PutBack(Vec<Meant>),
    /// The same as [`Act::Delete`], for things in the bin.
    AskDelete(Vec<Meant>),
    /// More rows of the bin's page.
    MoreOfBin,
}

/// What is to be part of an exported library. Ghosts and single files always are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Export {
    pub saves: bool,
    /// Not by itself: a file is easily passed on, and the game must not be.
    pub game: bool,
    /// The same of blocks with something of the game in them. With the game they are in it as well: then the file is for oneself anyway.
    pub blocks: bool,
}

/// The blocks of the library, as far as it matters for a file that somebody may pass on (`docs/studio/own-blocks.md` 6, 5).
#[derive(Default)]
pub struct BlocksToExport<'a> {
    pub count: usize,
    /// With something of the game in them.
    pub of_the_game: usize,
    /// The names of those of which nobody can say it.
    pub unsure: Vec<&'a str>,
    /// Some have a look of their own.
    pub have_looks: bool,
}

/// `"Hill" and "Dune"`, and how many more.
fn some_names(names: &[&str]) -> String {
    const MOST: usize = 5;
    let mut all: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    if all.len() > MOST {
        all.truncate(MOST);
        all.push(format!("{} more", names.len() - MOST));
    }
    let last = all.pop().unwrap_or_default();
    match all.is_empty() {
        true => last,
        false => format!("{} and {last}", all.join(", ")),
    }
}

impl BlocksToExport<'_> {
    /// How many are left out, and why. `None`: none.
    fn left_out(&self, with_them: bool) -> Option<String> {
        let n = self.of_the_game;
        match n {
            _ if n == 0 || with_them => None,
            1 => Some("1 block is left out: something of the game is in it, and that must not be passed on.".into()),
            _ => Some(format!("{n} blocks are left out: something of the game is in them, and that must not be passed on.")),
        }
    }

    fn doubts(&self) -> Option<String> {
        let one = self.unsure.len() == 1;
        (!self.unsure.is_empty()).then(|| {
            format!(
                "Nobody can say whether something of the game is in {}. Look at {} before you pass this file on.",
                some_names(&self.unsure),
                if one { "it" } else { "them" }
            )
        })
    }

    /// What is said when the file is there: a space, and the sentences.
    pub fn after(&self, with_them: bool) -> String {
        let is_in_it = with_them && self.of_the_game > 0;
        let own = is_in_it.then(|| {
            "Blocks with something of the game are in it: keep it for yourself.".to_owned()
        });
        let all = [own, self.left_out(with_them), self.doubts()];
        all.into_iter().flatten().map(|t| format!(" {t}")).collect()
    }
}

/// What came of asking the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Promise {
    Yes,
    No,
}

/// How saves are, for the message about them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saves {
    /// Just opened, and kept.
    Kept,
    /// Just opened, and not kept.
    Open,
    /// They were kept until now, and are deleted: they had only just been added.
    NotKept,
    /// They were kept until now, and are in the recycle bin.
    InBin,
}

impl Place {
    /// "until you close ..."
    pub fn closing(self) -> &'static str {
        match self {
            Self::Browser => "until you close this tab",
            Self::Computer => "until you close this window",
        }
    }

    pub fn game_kept(self) -> &'static str {
        match self {
            Self::Browser => {
                "Your game is ready. It is stored in this browser and opens by itself next time."
            }
            Self::Computer => {
                "Your game is ready. It is stored on this computer and opens by itself next time."
            }
        }
    }

    pub fn game_open(self) -> String {
        format!("Your game is ready. It is open {}.", self.closing())
    }

    pub fn saves(self, how: Saves, n: usize) -> String {
        let closing = self.closing();
        let (your, are, they) = if n == 1 {
            ("Your save".to_owned(), "is", "It is")
        } else {
            (format!("Your {n} saves"), "are", "They are")
        };
        let (hold, them) = if n == 1 {
            ("It holds", "it")
        } else {
            ("They hold", "them")
        };
        let who = match self {
            Self::Browser => "anyone who uses this browser",
            Self::Computer => "anyone who uses this computer account",
        };
        match how {
            Saves::Kept => {
                format!(
                    "{your} {are} open, and stored on this device. {hold} player names; {who} can see {them}."
                )
            }
            Saves::Open => format!("{your} {are} open {closing}."),
            Saves::NotKept => format!("{your} {are} no longer stored. {they} open {closing}."),
            Saves::InBin => {
                format!(
                    "{your} {are} in the recycle bin, and open {closing}. {hold} player names there, too."
                )
            }
        }
    }

    /// After saves have been added without a question.
    pub fn who_sees_saves(self) -> &'static str {
        match self {
            Self::Browser => "Saves hold player names; anyone who uses this browser can see them.",
            Self::Computer => {
                "Saves hold player names; anyone who uses this computer account can see them."
            }
        }
    }

    /// Ghosts have been kept.
    pub fn ghosts_kept(self, n: usize) -> String {
        let (your, are) = if n == 1 {
            ("Your ghost".to_owned(), "is")
        } else {
            (format!("Your {n} ghosts"), "are")
        };
        format!("{your} {are} stored on this device.")
    }

    /// Ghosts have not been kept, or are not any more.
    pub fn ghosts_open(self, n: usize, was_kept: bool) -> String {
        let closing = self.closing();
        let (your, is, it) = if n == 1 {
            ("Your ghost".to_owned(), "is", "It is")
        } else {
            (format!("Your {n} ghosts"), "are", "They are")
        };
        if was_kept {
            format!("{your} {is} in the recycle bin now. {it} open {closing}.")
        } else {
            format!("{your} {is} open {closing}.")
        }
    }

    pub fn full(self) -> String {
        format!(
            "There is no room to keep this file on this device. You can use it {}.",
            self.closing()
        )
    }

    /// A track that is built here can't be stored.
    pub fn no_room_for_track(self) -> &'static str {
        match self {
            Self::Browser => {
                "Your track is not stored: this browser has no room left for it. It stays open until you close this tab, and is tried again as soon as you \
                 delete something or come back here."
            }
            Self::Computer => {
                "Your track is not stored: there is no room left on this device. It stays open until you close this window, and is tried again as soon as \
                 you delete something or come back here."
            }
        }
    }

    pub fn track_waits(self) -> &'static str {
        "Your track is not stored yet: another window is using the library. It is tried again as soon as you come back here, or build on."
    }

    pub fn full_for_update(self) -> String {
        format!(
            "There is no room to keep the newer version of your save. It is open beside the old one {}.",
            self.closing()
        )
    }

    /// It has stopped while it opened what somebody had looked at last.
    pub fn stopped(self) -> &'static str {
        match self {
            Self::Browser => {
                "This page stopped the last time, soon after it had opened what you were looking at. So \"Go on\" leads to the first track now."
            }
            Self::Computer => {
                "The toolkit stopped the last time, soon after it had opened what you were looking at. So \"Go on\" leads to the first track now."
            }
        }
    }

    pub fn silent(self) -> &'static str {
        match self {
            Self::Browser => {
                "This browser's storage doesn't answer, so nothing can be stored now. Everything works until you close this tab. If it stays so, save what you \
                 need as files, close the whole browser and open it again: loading the page again is not enough."
            }
            Self::Computer => {
                "The folder of the toolkit doesn't answer, so nothing can be stored now. Everything works until you close this window."
            }
        }
    }

    /// There is a library, but it cannot be read.
    fn unread(self) -> &'static str {
        match self {
            // Where Chrome's storage has stopped, only another start of the browser brings it back (`web.rs`).
            Self::Browser => {
                "What you have stored can't be read just now: your browser's storage doesn't answer. If trying again doesn't help, close the whole browser and \
                 open it again. Loading the page again is not enough."
            }
            Self::Computer => {
                "What you have stored can't be read just now. Another window or program may be using it."
            }
        }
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
                "The toolkit can't keep files on this computer, because it may not use its folder. Everything works until you \
                 close this window."
            }
        }
    }

    /// Another window has forgotten everything, or nobody knows who: something has failed since because of that.
    pub fn all_gone(self) -> &'static str {
        match self {
            Self::Browser => {
                "What you had stored is not in this browser any more: another tab has forgotten everything, or the browser has cleared its storage. What is \
                 open now stays open until you close this tab."
            }
            Self::Computer => {
                "What you had stored is not on this computer any more: another window has forgotten everything, or its folder has been emptied. What is open \
                 now stays open until you close this window."
            }
        }
    }

    /// Why `n` things were not `done` ("forgotten", "deleted", "moved to the recycle bin", "put back"), or not wholly.
    pub fn not_done(self, n: usize, why: Trouble, done: &str) -> Cow<'static, str> {
        let because = match (why, self) {
            (Trouble::Left, _) if n == 1 => {
                return "It is deleted from your library, but the copy is still on this device, because another program is using it. The toolkit removes \
                 it as soon as it can."
                    .into();
            }
            (Trouble::Left, _) => {
                return "They are deleted from your library, but copies are still on this device, because another program is using them. The toolkit \
                 removes them as soon as it can."
                    .into();
            }
            (Trouble::Newer, place) => return place.trouble(Trouble::Newer).into(),
            (Trouble::Changed, _) if n > 1 => {
                "another window has just changed one of them. Look at them again."
            }
            (Trouble::Changed, _) => "another window has just changed it. Look at it again.",
            (Trouble::Full, _) => {
                "this device has no room left at all. Make some room, and try again."
            }
            (Trouble::TooMany, _) => {
                "the list of your library is as long as it can be. Delete something for good first."
            }
            (Trouble::NoRoomForBlocks, _) => {
                "all blocks together would be too large. Delete one in the recycle bin for good first."
            }
            (Trouble::NoRoomForPacks, _) => {
                "all trainings together would be too large. Delete one in the recycle bin for good first."
            }
            (Trouble::Damaged, _) if n > 1 => "they were damaged while they were stored.",
            (Trouble::Damaged, _) => "it was damaged while it was stored.",
            (Trouble::Busy, Self::Browser) => {
                "your browser's storage doesn't answer. Try again. If that doesn't help, close the whole browser and open it again."
            }
            (Trouble::Busy, Self::Computer) => "another window is using the library. Try again.",
            (Trouble::Refused, Self::Browser) => {
                "your browser doesn't let this page change what it has stored."
            }
            (Trouble::Refused, Self::Computer) => "the toolkit may not change its folder.",
        };
        let it_was = if n == 1 { "It was" } else { "They were" };
        format!("{it_was} not {done}, because {because}").into()
    }

    fn where_and_how_long(self) -> &'static [&'static str] {
        match self {
            Self::Browser => &[
                "In this browser's own storage, on this device. Nothing is uploaded, and your original files are never changed. Saves \
                 hold player names and what is left of deleted tracks.",
                "Your browser may clear that storage: when the device runs out of room, when you clear your browsing data, \
                 in Safari after a week without a visit, and in a private window when you close it. So keep your original \
                 files, or export your library.",
                NO_ORIGINAL,
                "The other pages at hmatt1.github.io, by the same author, share this storage and could technically read or change it.",
            ],
            Self::Computer => &[
                "In a folder of the toolkit's own, on this computer. Nothing is uploaded, and your original files are never \
                 changed. Saves hold player names and what is left of deleted tracks.",
                "They stay there until you delete them here. The recycle bin is part of that.",
                NO_ORIGINAL,
            ],
        }
    }
}

const NO_ORIGINAL: &str = "A drive that you have made here has no original elsewhere: save the drives that you care about as files.";

/// The box, on both pages. A new visitor has not chosen yet.
const KEEP: &str = "Keep my game, saves, drives and settings for next time";
const SHARED: &str = "Untick this on a shared computer.";

const LOST: &str = "You have stored files in this browser before, and they are not here any more.";

// --- the start page -----------------------------------------------------------------------------------------

pub struct Start<'a> {
    pub place: Place,
    /// A save waits for the game.
    pub save_waits: bool,
    pub trouble: Option<Trouble>,
    /// There is a library, but another window holds it.
    pub unread: bool,
    /// The dialog is open, or a file is being read.
    pub busy: bool,
    /// Whether the game and saves shall be kept.
    pub keep: &'a mut bool,
    /// Something was kept here, and is gone: nobody new.
    pub lost: bool,
    /// Whether it is explained why files may be gone.
    pub gone: &'a mut bool,
    pub install: Install,
}

/// One thing to do: add the game.
pub fn start(ui: &mut egui::Ui, s: &mut Start<'_>) -> Option<Act> {
    let mut act = None;
    let area = ui.available_rect_before_wrap();
    let width = area.width().min(460.0);
    let held = crate::phone::held(ui.ctx());
    let top = match held {
        crate::phone::Held::Lying => 6.0,
        _ => (area.height() * 0.2).clamp(12.0, 170.0),
    };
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
                "Your save is here. Your tracks are built from the blocks in the game."
            } else {
                "Drive on the tracks in your own copy of the game, build your own, edit your drives, and look at everything that is in it."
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
            let for_fingers = "Your device then shows its files. Choose the one that ends in .nds. If it is a .zip, tap it in your files first: that unpacks it.";
            ui.weak(match s.place {
                _ if crate::phone::is_for_fingers(ui.ctx()) => for_fingers,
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
                None if s.unread => {
                    ui.colored_label(ui.visuals().warn_fg_color, s.place.unread());
                    if ui.button("Try again").clicked() {
                        act = Some(Act::TryAgain);
                    }
                }
                None => {
                    ui.checkbox(s.keep, KEEP);
                    ui.weak(SHARED);
                }
            }
            ui.add_space(22.0);
            ui.weak(
                "You need the game file of TrackMania DS (USA). It usually ends in .nds. Everything stays on this device: \
                 nothing is uploaded.",
            );
            if s.install == Install::OwnLibrary && s.trouble.is_none() {
                ui.add_space(8.0);
                ui.label(
                    "The toolkit on the Home Screen has a library of its own. What you have kept in your browser is still there: open this page in the \
                     browser, choose Library and Export my library, and add that file here.",
                );
            }
            // On a computer nobody clears it.
            if s.place == Place::Browser && s.trouble.is_none() && !s.unread {
                ui.add_space(8.0);
                if s.lost {
                    ui.colored_label(ui.visuals().warn_fg_color, LOST);
                }
                if *s.gone || s.lost {
                    ui.label(
                        "Browsers sometimes clear what pages have stored. Add your game and your saves again, or a library that you have exported: the button \
                         above takes all of them.",
                    );
                } else if ui.link("Been here before, and your files are gone?").clicked() {
                    *s.gone = true;
                }
            }
            licences(ui, s.place);
            ui.add_space(12.0);
            // They can join before there is a game, and only on a computer.
            if s.place == Place::Computer && ui.link(PROGRAMS).clicked() {
                act = Some(Act::OpenPrograms);
            }
            ways_out(ui);
            ui.weak(format!("Version {}", crate::site::version(ui.ctx())));
            ui.add_space(12.0);
        });
    });
    act
}

// --- questions ----------------------------------------------------------------------------------------------

/// For so long nobody may touch anything before "yes" can be clicked, in seconds.
const QUIET: f64 = 0.5;

/// How a question has been so far.
#[derive(Clone, Copy, Default)]
struct Asked {
    /// The last pass in which it was there.
    pass: u64,
    /// Since when no mouse button and no key that clicks has been down.
    quiet: Option<f64>,
    /// That was long enough.
    is_ready: bool,
    /// No such key is held any more from before.
    is_let_go: bool,
    /// Where the button was.
    at: Option<egui::Rect>,
}

/// The two answers to a question before something is deleted for good. **Nobody says yes by accident:** the question may come up under the pointer of
/// somebody who clicks twice, or be pushed there by another message; and egui clicks the focused button again and again as long as Enter is held. So
/// "yes" waits until nothing has been touched for [`QUIET`], again whenever it moves, and the focus is on "no", which waits for the keys as well.
/// `id`: another question has another one.
pub fn answers(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    [yes, no]: [&str; 2],
    enabled: bool,
) -> Option<bool> {
    let id = ui.make_persistent_id(("answers", id));
    let pass = ui.ctx().cumulative_pass_nr();
    let before = ui.data(|d| d.get_temp::<Asked>(id));
    let before = before.filter(|a| a.pass + 1 >= pass);
    let is_first = before.is_none();
    let mut asked = before.unwrap_or_default();
    let keys = [egui::Key::Enter, egui::Key::Space];
    let (now, mouse, key) = ui.input(|i| {
        let mouse = i.pointer.any_down() || i.pointer.any_released();
        let key = keys.iter().any(|k| i.key_down(*k) || i.key_pressed(*k));
        (i.time, mouse, key)
    });
    if mouse || key {
        asked.quiet = None;
    } else {
        let since = *asked.quiet.get_or_insert(now);
        asked.is_ready |= now - since >= QUIET;
    }
    let button = ui.add_enabled(enabled && asked.is_ready, egui::Button::new(yes));
    let is_there = |at: egui::Rect| (at.min - button.rect.min).length() < 1.0;
    let has_moved = !asked.at.is_some_and(is_there);
    asked.at = Some(button.rect);
    let mut answer = (button.clicked() && !has_moved).then_some(true);
    if has_moved {
        (asked.is_ready, asked.quiet) = (false, None);
    }
    let button = ui.button(no);
    if is_first {
        button.request_focus();
    }
    if button.clicked() && (!key || asked.is_let_go) {
        answer = Some(false);
    }
    asked.is_let_go |= !key;
    if !asked.is_ready {
        ui.ctx()
            .request_repaint_after(web_time::Duration::from_millis(50));
    }
    asked.pass = pass;
    ui.data_mut(|d| d.insert_temp(id, asked));
    answer
}

// --- the Library page ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Kept,
    /// Only until the window is closed.
    Open,
    /// The same, and it can't be kept.
    Loose,
    /// The same, but it is in the recycle bin as well.
    Binned,
    /// Kept, but its file is damaged.
    Damaged,
    /// Kept, but it could not be read the last time.
    Unread,
}

impl State {
    /// Whether there is something in the storage.
    pub fn is_kept(self) -> bool {
        !matches!(self, Self::Open | Self::Binned)
    }
}

pub struct Row<'a> {
    pub thing: Thing,
    pub name: &'a str,
    /// "4 tracks", "Model · 38 KB".
    pub what: String,
    pub state: State,
    /// Whether there is something to be seen.
    pub can_show: bool,
    pub can_rename: bool,
    /// It is watched, not looked at.
    pub is_ghost: bool,
}

pub struct Shown<'a> {
    pub place: Place,
    pub game: Option<Row<'a>>,
    pub saves: Vec<Row<'a>>,
    pub ghosts: Vec<Row<'a>>,
    /// The tries of trainings.
    pub packs: Vec<Row<'a>>,
    pub singles: Vec<Row<'a>>,
    /// Bytes of ours in the storage. `None`: that cannot be told, as the list has not been read.
    pub kept: Option<u64>,
    /// What is in the recycle bin, if there is anything.
    pub bin: Option<&'a super::InBin>,
    /// Something that is off the list is still in the storage.
    pub left: bool,
    /// So are settings: keys, sound, lines.
    pub choices: bool,
    /// Something is chosen that is not as in the beginning.
    pub own_settings: bool,
    /// Things there that this version does not know.
    pub others: usize,
    /// Blocks of one's own.
    pub blocks: BlocksToExport<'a>,
    pub trouble: Option<Trouble>,
    /// The dialog is open, or a file is being read.
    pub busy: bool,
    /// The library is changing something: until that is done, nothing else is.
    pub changing: bool,
    /// The list is still on its way.
    pub loading: bool,
    pub promise: Option<Promise>,
    /// "Forget everything" has been clicked and is to be confirmed.
    pub confirm: &'a mut bool,
    /// Whether the game and saves that are added are kept.
    pub keep: &'a mut bool,
    /// What is to be exported, while that is being chosen.
    pub export: &'a mut Option<Export>,
    /// The file is being made or saved.
    pub exporting: bool,
    /// The thing that is being given another name, and what has been typed so far.
    pub renaming: &'a mut Option<(Thing, String)>,
    pub install: Install,
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

const CLOSE: &str = "It is not stored. Your own file stays as it is.";
/// The same for a ghost, which may have been driven here.
const CLOSE_GHOST: &str =
    "It is not stored. If you have not saved it as a file, there is no other copy.";
const REMOVE_GHOST: &str = "Out of the library and off its track, into the recycle bin. It stays there until you delete it.";
const REMOVE: &str =
    "The toolkit's copy goes into the recycle bin, and stays there until you delete it.";
const DAMAGED: &str = "This file was damaged while it was stored. Delete it, or add it again.";
const DAMAGED_GAME: &str = "This file was damaged while it was stored. Forget it, or add it again.";
const DELETE: &str = "Delete for good…";
const DELETE_HOVER: &str = "Without the recycle bin. You are asked once more.";

impl Row<'_> {
    /// What is said about it, and whether that is a warning.
    fn about(&self) -> (String, bool) {
        match self.state {
            State::Kept => (format!("{} · stored", self.what), false),
            State::Open => (format!("{} · not stored", self.what), false),
            State::Loose => (format!("{} · only open now", self.what), false),
            State::Binned => (
                format!("{} · open, and in the recycle bin", self.what),
                false,
            ),
            State::Damaged if self.thing == Thing::Game => (DAMAGED_GAME.into(), true),
            State::Damaged => (DAMAGED.into(), true),
            State::Unread => ("It couldn't be opened just now.".into(), true),
        }
    }

    /// Label, hover text, what it does, and whether it changes something.
    fn buttons(&self, can_keep: bool) -> Vec<(&'static str, &'static str, Act, bool)> {
        let thing = || self.thing.clone();
        let mut all = Vec::new();
        let is_whole = matches!(
            self.state,
            State::Kept | State::Open | State::Loose | State::Binned
        );
        if is_whole && self.can_show {
            let is_file = matches!(
                self.thing,
                Thing::Single | Thing::Ghost(_) | Thing::Stored(_)
            );
            let (label, hover) = if self.is_ghost {
                ("Watch", "Opens its track, where it drives")
            } else if is_file {
                ("Open", "Look at it")
            } else {
                ("Show tracks", "Go to its tracks")
            };
            all.push((label, hover, Act::Show(thing()), false));
        }
        if is_whole && self.is_ghost {
            let hover = "To keep it elsewhere, or to give it to a friend, who adds it here or drops it on the window";
            all.push(("Save as a file", hover, Act::SaveFile(thing()), false));
        }
        if self.state == State::Unread {
            all.push(("Try again", "Read it once more", Act::TryAgain, false));
        }
        if is_whole && self.can_rename {
            let hover = if self.is_ghost {
                "Give it another name, here and on its track"
            } else {
                "Give it another name here. Your own file keeps its name."
            };
            all.push(("Rename", hover, Act::Rename(thing()), true));
        }
        if self.thing == Thing::Game && self.state.is_kept() {
            let hover = "Remove the toolkit's copy. Your own file stays as it is.";
            all.push(("Forget", hover, Act::Remove(thing()), true));
        } else if self.state == State::Damaged {
            // There is nothing that could come back.
            all.push((
                DELETE,
                "You are asked once more",
                Act::Delete(thing()),
                true,
            ));
        } else if self.state.is_kept() {
            let hover = if self.is_ghost { REMOVE_GHOST } else { REMOVE };
            all.push(("Move to the bin", hover, Act::Remove(thing()), true));
        } else {
            if can_keep && self.state != State::Loose {
                let hover = "Then it is there next time";
                all.push(("Keep it", hover, Act::Keep(thing()), true));
            }
            let hover = match self.state {
                State::Binned => "It stays in the recycle bin",
                _ if self.is_ghost && !matches!(self.thing, Thing::Pack(_)) => CLOSE_GHOST,
                _ => CLOSE,
            };
            all.push(("Close", hover, Act::Close(thing()), true));
        }
        all
    }
}

/// What the page *Replays* shows.
pub struct Replays<'a> {
    pub ghosts: Vec<Row<'a>>,
    /// The track of each from above, as far as it is made: its place is kept. Empty: a list without any.
    pub pictures: Vec<Option<egui::TextureHandle>>,
    /// The way to those of the game, below the others: whether it was pressed.
    pub medals: Option<&'a mut bool>,
    pub can_keep: bool,
    pub keep: bool,
    pub changing: bool,
    pub renaming: &'a mut Option<(Thing, String)>,
}

/// The ghosts, each with what can be done with it.
pub fn replays(ui: &mut egui::Ui, s: &mut Replays<'_>) -> Option<Act> {
    page(ui, "replays", |ui| {
        let act = ghosts(ui, s);
        if let Some(pressed) = &mut s.medals {
            ui.add_space(12.0);
            **pressed = ui.button("Watch the medal ghosts").clicked();
            ui.weak("Gold, silver and bronze, on each of the game's 90 races.");
        }
        ui.add_space(12.0);
        act
    })
}

/// The same in a page that has more.
pub fn ghosts(ui: &mut egui::Ui, s: &mut Replays<'_>) -> Option<Act> {
    let mut act = None;
    for (i, row) in s.ghosts.iter().enumerate() {
        let clicked = ui.push_id(("replay", i), |ui| {
            // To watch it, and to give it away: what somebody comes for.
            let look = Look {
                most: 2,
                picture: s.pictures.get(i).map(Option::as_ref),
            };
            item(ui, row, (s.can_keep, s.keep), look, s.changing, s.renaming)
        });
        act = act.or(clicked.inner);
    }
    act
}

/// How a thing is shown. `most`: so many of its buttons are beside it, and the others under *More*. `picture`: `Some(None)` is one that is still to be made.
#[derive(Clone, Copy)]
struct Look<'a> {
    most: usize,
    picture: Option<Option<&'a egui::TextureHandle>>,
}

/// A name with what there is to say about it, and buttons beside it, or below it on a phone.
fn row(
    ui: &mut egui::Ui,
    name: &str,
    (about, warn): (String, bool),
    picture: Option<Option<&egui::TextureHandle>>,
    buttons: impl FnOnce(&mut egui::Ui, bool),
) {
    let text = |ui: &mut egui::Ui| {
        if let Some(picture) = picture {
            let (at, _) = ui.allocate_exact_size(egui::vec2(66.0, 40.0), egui::Sense::hover());
            match picture {
                Some(t) => egui::Image::new(t).corner_radius(3.0).paint_at(ui, at),
                None => {
                    let ground = ui.visuals().faint_bg_color;
                    ui.painter().rect_filled(at, 3.0, ground);
                }
            }
        }
        ui.vertical(|ui| {
            let name = egui::RichText::new(name).strong().size(15.0);
            ui.add(egui::Label::new(name).truncate());
            if warn {
                ui.colored_label(ui.visuals().warn_fg_color, about);
            } else {
                ui.weak(about);
            }
        });
    };
    if ui.available_width() < 480.0 {
        match picture {
            Some(_) => drop(ui.horizontal(text)),
            None => text(ui),
        }
        ui.horizontal_wrapped(|ui| buttons(ui, false));
    } else {
        // As high as its two lines, not as all that is left of the page.
        let size = egui::vec2(ui.available_width(), 40.0);
        let line = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(size, line, |ui| {
            // The last one comes first.
            buttons(ui, true);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), text);
        });
    }
}

/// One thing of the library. `keep`: the box is ticked.
fn item(
    ui: &mut egui::Ui,
    of: &Row<'_>,
    (can_keep, keep): (bool, bool),
    Look { most, picture }: Look<'_>,
    changing: bool,
    renaming: &mut Option<(Thing, String)>,
) -> Option<Act> {
    let mut act = None;
    let frame = egui::Frame::group(ui.style());
    if let Some((thing, typed)) = renaming
        && *thing == of.thing
    {
        let mut done = false;
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let width = ui.available_width().min(300.0);
                let edit = egui::TextEdit::singleline(typed)
                    .char_limit(super::rules::MAX_NAME)
                    .desired_width(width);
                let edit = ui.add(crate::widgets::in_the_middle(ui, edit));
                edit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, "New name")
                });
                let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.memory(|m| m.focused().is_none()) && !entered {
                    edit.request_focus();
                }
                let save = ui.add_enabled(!changing, egui::Button::new("Save name"));
                if save.clicked() || entered && !changing {
                    act = Some(Act::Rename(of.thing.clone()));
                }
                done =
                    ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if done {
            *renaming = None;
        }
        return act;
    }
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut buttons = of.buttons(can_keep);
        // What can go into the bin can be deleted without it, too. Where nothing is to be kept, that comes first.
        let goes = buttons
            .iter()
            .position(|b| matches!(&b.2, Act::Remove(t) if *t != Thing::Game));
        let delete = (DELETE, DELETE_HOVER, Act::Delete(of.thing.clone()), true);
        if let Some(at) = goes.filter(|_| !keep) {
            buttons.insert(at, delete.clone());
        }
        let mut rest = buttons.split_off(most.min(buttons.len()));
        rest.extend((goes.is_some() && keep).then_some(delete));
        let mut button =
            |ui: &mut egui::Ui, (label, hover, a, changes): &(&str, &str, Act, bool)| {
                let button = ui.add_enabled(!(*changes && changing), egui::Button::new(*label));
                if button.on_hover_text(*hover).clicked() {
                    act = Some(a.clone());
                }
            };
        row(ui, of.name, of.about(), picture, |ui, from_the_end| {
            let menu = |ui: &mut egui::Ui, button: &mut dyn FnMut(&mut egui::Ui, usize)| {
                if !rest.is_empty() {
                    ui.menu_button("More", |ui| {
                        crate::phone::dress_list(ui);
                        (0..rest.len()).for_each(|i| button(ui, i));
                    });
                }
            };
            if from_the_end {
                menu(ui, &mut |ui, i| button(ui, &rest[i]));
                buttons.iter().rev().for_each(|b| button(ui, b));
            } else {
                buttons.iter().for_each(|b| button(ui, b));
                menu(ui, &mut |ui, i| button(ui, &rest[i]));
            }
        });
    });
    // Not done yet: first the new name is typed.
    if let Some(Act::Rename(thing)) = &act {
        *renaming = Some((thing.clone(), of.name.to_owned()));
        return None;
    }
    act
}

pub fn library(ui: &mut egui::Ui, s: &mut Shown<'_>) -> Option<Act> {
    page(ui, "library", |ui| {
        let act = contents(ui, s);
        licences(ui, s.place);
        ui.add_space(12.0);
        act
    })
}

/// Whose work is in the website. The page is made when it is published (`tools/licences.py`), so a build of one's own has none.
pub fn licences(ui: &mut egui::Ui, place: Place) {
    if place == Place::Browser {
        let text = egui::RichText::new("Libraries and fonts in the toolkit").weak();
        // In a tab of its own: nobody leaves what is open here for that.
        ui.add(egui::Hyperlink::from_label_and_url(text, "licences.html").open_in_new_tab(true));
    }
}

/// A column in the middle of the window, which scrolls.
fn page(
    ui: &mut egui::Ui,
    id: &str,
    contents: impl FnOnce(&mut egui::Ui) -> Option<Act>,
) -> Option<Act> {
    let mut act = None;
    egui::ScrollArea::vertical()
        .id_salt(id)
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
                    act = contents(ui);
                });
            });
        });
    act
}

// --- the recycle bin ----------------------------------------------------------------------------------------

pub struct BinRow<'a> {
    pub meant: Meant,
    pub name: &'a str,
    /// What it is, and since when and how it is here.
    pub what: String,
}

pub struct BinShown<'a> {
    /// "12 ghosts and 1 save".
    pub what: &'a str,
    pub len: u64,
    /// What went there last comes first.
    pub rows: Vec<BinRow<'a>>,
    /// How many have no row, as there are too many.
    pub left_out: usize,
    pub all: &'a [Meant],
    pub changing: bool,
    pub trouble: Option<Trouble>,
    pub place: Place,
}

pub fn bin(ui: &mut egui::Ui, s: &BinShown<'_>) -> Option<Act> {
    page(ui, "bin", |ui| bin_contents(ui, s))
}

fn bin_contents(ui: &mut egui::Ui, s: &BinShown<'_>) -> Option<Act> {
    let mut act = None;
    ui.add_space(6.0);
    ui.heading("Recycle bin");
    ui.add_space(8.0);
    if let Some(why) = s.trouble {
        ui.colored_label(ui.visuals().warn_fg_color, s.place.trouble(why));
        ui.add_space(8.0);
    }
    let is_empty = s.all.is_empty();
    if is_empty {
        ui.label("Nothing is in it.");
    } else {
        ui.label(format!(
            "{}, {}. {} here until you delete {}.",
            s.what,
            size(s.len),
            if s.all.len() == 1 {
                "It stays"
            } else {
                "They stay"
            },
            if s.all.len() == 1 { "it" } else { "them" },
        ));
    }
    ui.horizontal_wrapped(|ui| {
        if is_empty {
            return;
        }
        let mut button = |text: &str, hover: &str, a: fn(Vec<Meant>) -> Act| {
            let button = ui.add_enabled(!s.changing, egui::Button::new(text));
            if button.on_hover_text(hover).clicked() {
                act = Some(a(s.all.to_vec()));
            }
        };
        let hover = "Into the library, as it was before";
        button("Put all back", hover, Act::PutBack);
        button("Empty the bin…", "You are asked once more", Act::AskDelete);
    });
    ui.add_space(8.0);
    for r in &s.rows {
        let mut button = |ui: &mut egui::Ui, (text, hover, a): (&str, &str, Act)| {
            let button = ui.add_enabled(!s.changing, egui::Button::new(text));
            if button.on_hover_text(hover).clicked() {
                act = Some(a);
            }
        };
        let one = || vec![r.meant.clone()];
        let back = (
            "Put back",
            "Into the library and onto its track, as it was before",
            Act::PutBack(one()),
        );
        let delete = (DELETE, "You are asked once more", Act::AskDelete(one()));
        ui.push_id(&r.meant.0, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                row(
                    ui,
                    r.name,
                    (r.what.clone(), false),
                    None,
                    |ui, from_the_end| {
                        let both = if from_the_end {
                            [delete, back]
                        } else {
                            [back, delete]
                        };
                        both.into_iter().for_each(|b| button(ui, b));
                    },
                );
            });
        });
    }
    if s.left_out > 0 {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("{} more are not shown.", s.left_out));
            if ui.button("Show more").clicked() {
                act = Some(Act::MoreOfBin);
            }
        });
    }
    ui.add_space(12.0);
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
    // All of this is at the top: below hundreds of ghosts nobody would find it.
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!s.busy, egui::Button::new("Add a file…"))
            .clicked()
        {
            act = Some(Act::Add);
        }
        let or_drop = match crate::phone::is_for_fingers(ui.ctx()) {
            true => "",
            false => "or drop files anywhere: ",
        };
        ui.weak(format!("{or_drop}your game, saves and ghosts of it, trainings (.ghostpack), single models and scripts, 3D models (.glb), or an exported library"));
    });
    if s.trouble.is_none() {
        act = act.or(storing(ui, s));
    }
    ui.add_space(10.0);
    if let Some(bin) = s.bin {
        ui.horizontal_wrapped(|ui| {
            ui.strong("Recycle bin");
            ui.label(format!("{}, {}", bin.what, size(bin.len)));
            if ui.button("Open the bin").clicked() {
                act = Some(Act::OpenBin);
            }
        });
        ui.add_space(10.0);
    }
    let can_keep = s.trouble.is_none();
    ui.strong("Your game");
    if s.game.is_none() {
        ui.weak("Not here yet. Everything in the toolkit is made from it.");
    }
    for (title, rows) in [
        ("", s.game.as_slice()),
        ("Your saves", &s.saves),
        ("Your ghosts", &s.ghosts),
        ("Trainings", &s.packs),
        ("Single files", &s.singles),
    ] {
        if !title.is_empty() && !rows.is_empty() {
            ui.add_space(10.0);
            ui.strong(title);
        }
        for (i, row) in rows.iter().enumerate() {
            let clicked = ui.push_id((title, i), |ui| {
                item(
                    ui,
                    row,
                    (can_keep, *s.keep),
                    Look {
                        most: usize::MAX,
                        picture: None,
                    },
                    s.changing,
                    s.renaming,
                )
            });
            act = act.or(clicked.inner);
        }
    }
    act = act.or(install(ui, s.install));
    if s.trouble.is_none() && s.kept.is_some() {
        ui.add_space(10.0);
        ui.separator();
        act = act.or(storage(ui, s));
    }
    ui.add_space(12.0);
    ways_out(ui);
    about(ui, s.place);
    ui.add_space(12.0);
    act
}

/// To the guide, and to where a mistake can be reported: beside each other, and in the middle where everything is.
pub fn ways_out(ui: &mut egui::Ui) {
    use crate::site::Page;
    use crate::widgets::link;
    // A finger sees no words under it, and has to know it, too.
    let wrong = match crate::phone::is_for_fingers(ui.ctx()) {
        true => "Something wrong? (public page)",
        false => "Something wrong?",
    };
    const HOW: &str = "How to use it";
    const BETWEEN: f32 = 18.0;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let wide = |text: &str| {
        let text = text.to_owned();
        let text = ui
            .painter()
            .layout_no_wrap(text, font.clone(), egui::Color32::WHITE);
        text.size().x
    };
    let high = crate::phone::at_least(ui, ui.spacing().interact_size.y);
    let size = egui::vec2(wide(HOW) + BETWEEN + wide(wrong), high);
    let row = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, row, |ui| {
        ui.spacing_mut().item_spacing.x = BETWEEN;
        ui.spacing_mut().button_padding.x = 0.0;
        let hover = "The guide, in plain words. It opens in your browser.";
        link(ui, HOW, Page::Guide, hover);
        let hover = "Tell us: this opens the project's page for that on GitHub, in your browser. What you write there is public, so everybody can read it. Nothing is sent by itself.";
        link(ui, wrong, Page::Issues, hover);
    });
}

/// So that whoever reports a mistake can say where.
pub fn about(ui: &mut egui::Ui, place: Place) {
    let version = crate::site::version(ui.ctx());
    ui.weak(match place {
        // The page is always the newest one, or says that there is one.
        Place::Browser => format!("Version {version}"),
        Place::Computer => {
            format!("Version {version}. It never looks for a newer one: that is yours to do.")
        }
    });
}

/// An icon of its own, where that can be.
fn install(ui: &mut egui::Ui, how: Install) -> Option<Act> {
    let mut act = None;
    match how {
        Install::No | Install::OwnLibrary => return None,
        Install::Offered => {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Install the toolkit…").clicked() {
                    act = Some(Act::Install);
                }
                ui.weak("an icon of its own on this device, without the browser's bars. It has the same library.");
            });
        }
        Install::ByHand => {
            ui.add_space(8.0);
            ui.collapsing("Put the toolkit on your Home Screen", |ui| {
                ui.label("It opens without the browser's bars then, which leaves more room for driving. Tap Share in your browser, and then Add to Home Screen.");
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "It begins with an empty library there: iPhones and iPads keep the two apart.",
                );
                ui.label(
                    "Safari may clear the library here after a week without a visit, so take it along now: export it below, with the game ticked, and add that \
                     file there.",
                );
            });
        }
    }
    act
}

/// "Forget the game, 2 saves and 1 file, and close everything?"
fn question(s: &Shown<'_>) -> String {
    let kept = |rows: &[Row<'_>]| rows.iter().filter(|r| r.state.is_kept()).count();
    let mut all = Vec::new();
    if kept(s.game.as_slice()) > 0 {
        all.push("the game".to_owned());
    }
    for (n, one, many) in [
        (kept(&s.saves), "save", "saves"),
        (kept(&s.ghosts), "ghost", "ghosts"),
        (kept(&s.packs), "training", "trainings"),
        (kept(&s.singles), "file", "files"),
        (s.others, "other thing", "other things"),
    ] {
        if n > 0 {
            all.push(count(n, one, many));
        }
    }
    let nothing = if s.choices && !s.left {
        "your settings"
    } else {
        "what is left"
    };
    let bin = match s.bin.map(|b| &b.what) {
        None => String::new(),
        Some(what) if all.is_empty() => format!("Delete {what} in the recycle bin for good"),
        Some(what) => format!(", delete {what} in the recycle bin for good"),
    };
    let last = all.pop().unwrap_or_else(|| nothing.into());
    let list = match (all.is_empty(), bin.starts_with('D')) {
        (true, true) => String::new(),
        (true, false) => format!("Forget {last}"),
        (false, _) => format!("Forget {} and {last}", all.join(", ")),
    };
    // A drive is nowhere else, unless somebody has saved it. Those that are not kept are asked about by name.
    let gone = if kept(&s.ghosts) == 0 && !s.bin.is_some_and(|b| b.has_ghosts) {
        ""
    } else {
        " Drives that you have not saved as files are gone for good then."
    };
    let settings = if s.choices {
        " Your settings are as in the beginning then."
    } else {
        ""
    };
    format!("{list}{bin}, and close everything?{gone}{settings}")
}

/// First what is to be in the file, then the button that makes it.
fn export(ui: &mut egui::Ui, s: &mut Shown<'_>) -> Option<Act> {
    let count = |rows: &[Row<'_>]| rows.iter().filter(|r| r.state.is_kept()).count();
    let kept = |rows: &[Row<'_>]| count(rows) > 0;
    let (game, saves) = (kept(s.game.as_slice()), kept(&s.saves));
    let rest = kept(&s.ghosts) || kept(&s.packs) || kept(&s.singles);
    let Some(what) = s.export else {
        let button = egui::Button::new("Export my library…");
        let hover = "One file with your files in it, to put away or to use elsewhere";
        let clicked = ui.add_enabled(!s.exporting, button).on_hover_text(hover);
        if clicked.clicked() {
            *s.export = Some(Export {
                saves: true,
                game: false,
                blocks: false,
            });
        }
        return None;
    };
    let mut act = None;
    let mut done = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.strong("Export my library");
        ui.label("One zip file. Add it like any other file, and what is in it is back.");
        if saves {
            ui.checkbox(&mut what.saves, "Saves");
            ui.weak("They hold player names and what is left of deleted tracks.");
        }
        if s.others > 0 {
            ui.weak("What a newer version of the toolkit has added is not in it. Use that version to export it.");
        }
        if game {
            ui.checkbox(&mut what.game, "The game, too (32 MB)");
            ui.weak("For yourself only: it must not be passed on.");
        }
        if rest {
            ui.weak(
                "Ghosts, trainings and single files are always in it. A ghost holds the buttons that were pressed and the day of the drive, and can hold the name \
                 of its driver.",
            );
        }
        let blocks = &s.blocks;
        if blocks.of_the_game > 0 && !what.game {
            ui.checkbox(&mut what.blocks, "Blocks with something of the game in them");
            let text = blocks.left_out(what.blocks);
            ui.weak(text.unwrap_or_else(|| "For yourself only: they must not be passed on.".into()));
        }
        if let Some(text) = blocks.doubts() {
            ui.weak(text);
        }
        if blocks.have_looks {
            ui.weak(
                "The looks of your blocks come with the names that somebody has given to objects, materials and pictures: sometimes that of a person or a folder. \
                 The page of a block shows them.",
            );
        }
        if blocks.count > 0 {
            ui.weak("Older versions of the toolkit leave your blocks out. Keep this file.");
        }
        if kept(&s.packs) {
            ui.weak("Older versions of the toolkit leave your trainings out. Keep this file.");
        }
        ui.weak("Tracks that you have built are in it whole, also copies of the game's own tracks: this file is meant for yourself. To give a track to somebody, use Share it in the builder.");
        ui.weak("The names that you have given things are in it, too. Your settings are not.");
        if s.bin.is_some() {
            ui.weak("Nor is what is in the recycle bin: put back first what you want in it.");
        }
        let is_left_out = !(what.game || what.blocks);
        let others = count(&s.ghosts) + count(&s.packs) + count(&s.singles);
        let rest = others > if is_left_out { blocks.of_the_game } else { 0 };
        let any = rest || saves && what.saves || game && what.game;
        ui.horizontal_wrapped(|ui| {
            let make = egui::Button::new("Save the file…");
            if ui.add_enabled(any && !s.exporting, make).clicked() {
                act = Some(Act::Export(*what));
                done = true;
            }
            done |= ui.button("Not now").clicked();
        });
    });
    if done {
        *s.export = None;
    }
    act
}

/// Whether there is nothing in the storage but settings.
fn is_empty(s: &Shown<'_>) -> bool {
    let rows = s.game.iter().chain(&s.saves).chain(&s.ghosts);
    let mut rows = rows.chain(&s.packs).chain(&s.singles);
    let nothing = !rows.any(|r| r.state.is_kept()) && s.others == 0 && !s.left;
    nothing && s.bin.is_none()
}

/// How much is stored, the file to take it along, and whether anything is stored at all.
fn storing(ui: &mut egui::Ui, s: &mut Shown<'_>) -> Option<Act> {
    let mut act = None;
    let here = match s.place {
        Place::Browser => "in this browser, on this device only",
        Place::Computer => "on this computer only",
    };
    let Some(kept) = s.kept else {
        if s.loading {
            ui.weak("Reading what is stored…");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, s.place.unread());
                if ui.button("Try again").clicked() {
                    act = Some(Act::TryAgain);
                }
            });
        }
        return act;
    };
    let is_empty = is_empty(s);
    ui.label(match (is_empty, s.choices) {
        (true, false) => format!("Nothing is stored {here}."),
        (true, true) => format!("Only your settings are stored {here}."),
        (false, _) => format!("{} stored {here}.", size(kept)),
    });
    if !is_empty {
        act = act.or(export(ui, s));
    }
    ui.add_enabled(!s.changing, egui::Checkbox::new(s.keep, KEEP));
    act
}

/// What else there is to say about the storage, and how to be rid of everything.
fn storage(ui: &mut egui::Ui, s: &mut Shown<'_>) -> Option<Act> {
    let mut act = None;
    let is_empty = is_empty(s);
    ui.horizontal_wrapped(|ui| {
        if is_empty && !s.choices {
            *s.confirm = false;
            return;
        }
        if !*s.confirm {
            let button = egui::Button::new("Forget everything…");
            if ui.add_enabled(!s.changing, button).clicked() {
                *s.confirm = true;
            }
            return;
        }
        ui.colored_label(ui.visuals().warn_fg_color, question(s));
        let both = ["Yes, forget everything", "No"];
        if let Some(yes) = answers(ui, "forget everything", both, !s.changing) {
            act = yes.then_some(Act::ForgetEverything);
            *s.confirm = false;
        }
    });
    ui.weak(format!(
        "\"{KEEP}\": {SHARED} What you have set (the camera, the speed, sound, keys and so on) is forgotten at once then. Files that are stored already stay until you delete them, \
         and so does what is in the recycle bin."
    ));
    let usual = ui.add_enabled(s.own_settings, egui::Button::new("Usual settings"));
    let hover = "Everything looks, sounds and drives as in the beginning. Your files, drives and saves stay.";
    if usual.on_hover_text(hover).clicked() {
        act = Some(Act::UsualSettings);
    }
    if s.left {
        ui.weak(
            "A copy that you don't need any more is still there, because another program is using it. The toolkit removes it as \
             soon as it can.",
        );
    }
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
                ui.weak("The answer counts for all pages at hmatt1.github.io, not only for this one.");
                match s.promise {
                    Some(Promise::Yes) => {
                        ui.label("Your browser has promised to keep them until you clear them yourself.");
                    }
                    Some(Promise::No) => {
                        ui.label("Your browser has made no promise. It may do so when you have been here more often.");
                    }
                    None => {}
                }
                ui.add_space(4.0);
                ui.label(
                    "Your browser also keeps the toolkit itself, about 10 MB, so that it works without a network. Forget everything leaves that. If something is \
                     wrong with it:",
                );
                ui.hyperlink_to("Fetch the toolkit anew", "repair.html");
            }
        }
    });
    act
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "pages_tests.rs"]
mod tests;
