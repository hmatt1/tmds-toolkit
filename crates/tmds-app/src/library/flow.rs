//! What happens with files: a part of `app.rs`, in a file of its own. The game, saves and a single file are open side by side. The game
//! and saves are kept in the library, unless that is not wanted, and come back out of it at the next start; a single file is kept if
//! somebody says so (`docs/studio/library.md` 3 and 4).
//!
//! Nothing here logs or says a file's name. Names are painted where 6.2 allows it: on the Library page, over a save's tracks, over a
//! single file, and on a button that acts on that thing.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use eframe::egui;
use tmds_core::rom::SUPPORTED_SHA1_HEX;
use tmds_core::save::SaveFile;
use tmds_core::tracks::TrackSource;
use tmds_session::build;
use web_time::{Duration, Instant};

use super::{TmdsApp, say, view_named};
use crate::data_source::{DataSource, LoadedFile};
use crate::files::Files;
use crate::intake::{self, Intake, WholeGhost};
use crate::library::bundle::{self, Bundle};
use crate::library::ghost::{Facts, Races, names, race_name};
use crate::library::index::{
    ASKED, BLOCK, DRIVE, Edit, FILE, GAME, GHOST, Index, Item, MAX_BLOCK, MAX_BLOCKS, MAX_PACK,
    MAX_PACKS, MAX_SAVES, MODEL, Meant, NewItem, OTHER, PACK, SAVE, SCRIPT, Setting, TRACK, how,
};
use crate::library::laid_out;
use crate::library::pages::{self, Act, Export, HERE, Place, Promise, Saves, State, Thing};
use crate::library::store::{Answer, Before, Trouble, now};
use crate::library::{Done, Exported, Library, bytes_to_keep, rules};
use crate::loader::{LoadEvent, LoadTimings};
use crate::phone;
use crate::rom_source::RomSource;
use crate::save::{Kind, Saver};
use crate::site::Install;
use crate::viewers::{self, OpenSave, SaveRequest, SourceContext, extension};

/// One ghost in the library and on its track.
#[path = "on_track.rs"]
mod on_track;

/// Where everything goes that leaves the library.
#[path = "bin.rs"]
mod bin;

/// Finished drives that are stored by themselves.
#[path = "hunting.rs"]
mod hunting;

/// The person's best drives, and whose the ghosts are.
#[path = "best.rs"]
mod best;

#[path = "remembered.rs"]
mod remembered;

/// Tracks that are built here.
#[path = "built.rs"]
mod built;
/// Tracks for others, and from them.
#[path = "give.rs"]
mod give;
/// Tracks and blocks into copies of the person's own save and game.
#[path = "into_game/mod.rs"]
pub mod into_game;
/// Blocks of one's own, and the drives on them.
#[path = "own_blocks.rs"]
mod own_blocks;
pub(super) use own_blocks::Packed;
/// The tries of trainings.
#[path = "packs.rs"]
mod packs;
/// How often somebody has begun on each track.
#[path = "tries.rs"]
mod tries;
/// Blocks of one's own for the builder.
#[path = "yours.rs"]
mod yours;

use bin::{Bin, Leaving, Others};
use hunting::Hunt;
use on_track::Links;
pub(super) use remembered::NEWS_OF;
use remembered::{INSTALL_TOLD, Remembered};
use tries::Tries;

/// Files taken from one drop: a ROM, a save, and some more to explain. The others are only counted.
const MAX_DROPPED: usize = 4;
/// Saves that are offered in a question.
const MAX_OFFERED: usize = 3;
/// From then on the window says that opening the game takes longer than usual. The start page is not shown before it is known that there is
/// no game to come: it would look as if that were gone.
const SAY_AGAIN_AFTER: Duration = Duration::from_secs(4);
/// From then on the empty window says that something is being done.
const SAY_AFTER: Duration = Duration::from_millis(700);
/// How wide the menu is beside a view, on a phone that lies on its side.
const BESIDE: f32 = 112.0;
/// How often the empty window looks at the clock.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// A save that comes is compared with those that are kept. It waits for them, but not for ever.
const WAIT_FOR_LIBRARY: Duration = Duration::from_secs(2);

/// Why a ghost cannot be watched.
/// Of a ghost that says which layout it was driven on, and that is none of the game's, nor one in an open save.
const NOT_OPEN: &str = "It was driven on a track that somebody has built. Open the save which has that track to watch it.";

/// Why a ghost of a track that is built here cannot be watched: it is laid out in another way by now. Its name is not said: this is written into the log.
const EARLIER: &str = "It was driven on a track of yours as that was before you changed it. It can be watched as soon as the track is like that again.";

/// The same of a solution of a puzzle.
const EARLIER_SOLUTION: &str = "It was driven on a solution of yours as that was before you changed it. It can be watched as soon as the solution is like that again.";
/// The same where that track is in the recycle bin.
const BINNED: &str =
    "It was driven on a track of yours that is in the recycle bin. Put that back to watch it.";

const NO_RACE: &str = "It fits none of the game's races, platform tracks and puzzles, so there is no track to show it on.";

/// The view a game opens on, by title: what most people come for.
pub const FIRST_VIEW: &str = "Tracks";
/// What the file browser is called among the views.
pub const FILES_VIEW: &str = "Game files";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// Where the app begins, and from where everything is reached; without a game the page that asks for it.
    Home,
    /// Where somebody picks a track.
    Tracks,
    Replays,
    Build,
    Ai,
    /// What leads to the views that look into the game.
    Explore,
    /// What holds everywhere.
    Settings,
    /// On a phone: the places for which its bar has no room.
    More,
    /// One of the game's views, as an open track, or its files.
    Views,
    Library,
    /// The recycle bin, which is part of the library.
    Bin,
    /// The single file that is open beside the game.
    Single,
    /// What goes along with a track that somebody gives away.
    Share,
    /// A track or a block on its way into the real game.
    IntoGame,
}

/// What a single file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SingleKind {
    /// Of the game.
    Model,
    Script,
    /// A `.glb`, which somebody has changed or found. It can't be kept yet: `docs/studio/model-import.md` 10, step 3.
    Glb,
    /// A `.tmdsblock`.
    Block,
    /// A `.tmdstrack`, or a `.Challenge.Gbx`. It is not kept as a file: it becomes a track.
    Track,
}

impl SingleKind {
    fn word(self) -> &'static str {
        match self {
            Self::Model => "Model",
            Self::Script => "Script",
            Self::Glb => "3D model",
            Self::Block => "Block",
            Self::Track => "Track from a file",
        }
    }
}

/// A single file that is open beside the game.
pub struct Single {
    name: String,
    kind: SingleKind,
    len: u64,
    /// The file itself, to keep it. A test may show something else.
    file: Option<Rc<LoadedFile>>,
    pub files: Files,
}

/// The contents of a save, as it was at some time.
#[derive(Clone)]
pub struct Version {
    save: Rc<SaveFile>,
    bytes: Rc<Vec<u8>>,
    sha1: String,
    source: Option<String>,
}

/// A save that has come, and waits until the ones that are kept have been read: it may be a newer version of one of them.
#[derive(Clone)]
pub struct Waiting {
    version: Version,
    /// What its file is called.
    name: String,
    /// Which request it was.
    number: u64,
    since: Instant,
}

/// A ghost in memory.
#[derive(Clone)]
pub struct Held {
    pub file: Rc<WholeGhost>,
    pub name: String,
    /// The race it is on, as [`Item::on`] has it.
    pub on: Option<String>,
    /// How it looked when it was here, as [`Item::look`] has it.
    pub look: Option<serde_json::Value>,
}

/// A ghost that is only open now: not kept, or not yet.
pub struct OpenGhost {
    pub(super) id: u32,
    pub held: Held,
}

#[cfg(test)]
impl OpenGhost {
    pub fn new(held: Held) -> Self {
        Self { id: 1, held }
    }

    pub fn id(&self) -> u32 {
        self.id
    }
}

/// Things that are being added out of an exported library, one after the other.
struct Importing {
    bundle: Bundle,
    /// The next of its things.
    next: usize,
    /// The one that is on its way into the library, by its hash.
    current: Option<(String, &'static str)>,
    added: Vec<&'static str>,
    /// How many were here already.
    here: usize,
    /// Whether they are kept. Not if the box says so or the command line has brought them: then they are only opened.
    keep: bool,
    /// Beyond what can be open or kept.
    no_room: usize,
    /// Blocks that are too large, or too many.
    large_blocks: usize,
    /// The same of packs.
    large_packs: usize,
    /// Models and scripts where nothing is kept: only one of them can be open.
    not_opened: usize,
    stopped: Option<Trouble>,
    /// There was nothing in the library before.
    was_empty: bool,
}

/// Something that was forgotten, closed or replaced, and can come back: it is still in memory as long as the message is there. What was in the library is
/// in the recycle bin instead.
pub enum Back {
    Game(Rc<RomSource>),
    /// Ghosts that were only open. There may be no other copy, so nothing but the person ends their message.
    Ghosts(Vec<Held>),
    /// The version of this save before the newer one.
    Version(u32, Box<Version>),
}

/// What can be done about a message.
pub enum Do {
    Undo(Back),
    /// Out of the recycle bin again. With them ghosts that were only open, and that somebody has taken off their track at the same time.
    PutBack(Vec<Meant>, Vec<Held>),
    /// A block, and then the drive that was made on it is to be watched.
    PutBackAndWatch(Meant, String),
    /// Into it again: they have just been put back.
    MoveBack(Vec<Meant>),
    /// Asks whether these are to be deleted for good.
    AskDelete(Vec<Meant>),
    /// The answer to that.
    Delete(Vec<Meant>),
    OpenBin,
    Keep(Vec<Thing>),
    /// Saves, and whether this is the message that has just added them.
    DontKeep(Vec<u32>, bool),
    /// Ghosts, by their ids in the library.
    DontKeepGhosts(Vec<String>),
    ForgetGame,
    /// It is a newer version of this save.
    Update(u32, Rc<Waiting>),
    /// It is none of them.
    IsNew(Rc<Waiting>),
    TryAgain,
    /// Says which file is the right one.
    WhichFile,
    OpenLibrary,
    Reload,
    Install,
    /// Shows this ghost on its track.
    Watch(String),
    /// Shows the tries of a training on their track.
    WatchTries(TrackSource),
    /// To the page with what has become of the copies for the real game.
    ShowCopies,
    /// It belongs on this one of several.
    OnTrack(String, TrackSource),
    /// Kept drives go with it (`drives.rs`).
    Anyway(Act),
    Reopen(Rc<RomSource>),
    /// Asks the browser not to clear what is kept.
    AskToKeep,
    /// The drives with these files are the person's, or somebody else's.
    Whose(Vec<String>, bool),
    /// They are not the person's after all: what was known before.
    NotYours(Vec<Meant>, Option<&'static str>),
    /// Everything that was chosen before "Usual settings".
    Settings(tmds_session::choices::Choices),
    /// The same with the window.
    #[cfg(not(target_arch = "wasm32"))]
    CloseWindow,
    /// A track that is stored nowhere, by its number: for good.
    DeleteTrack(u32),
}

impl Do {
    /// `many`: there are several saves to choose from.
    fn label(&self, saves: &[OpenSave], many: bool) -> String {
        let label = match self {
            Self::Undo(_) | Self::PutBack(..) | Self::MoveBack(_) | Self::NotYours(..) => "Undo",
            Self::PutBackAndWatch(..) => "Put it back and watch",
            Self::AskDelete(_) => "Delete for good…",
            Self::Delete(all) if all.len() > 1 => "Delete them for good",
            Self::Delete(_) | Self::DeleteTrack(_) => "Delete it for good",
            Self::OpenBin => "Open the recycle bin",
            Self::Whose(_, true) => "Mine",
            Self::Whose(_, false) => "A friend's",
            Self::Keep(all) if all.len() > 1 => "Keep them",
            Self::Keep(_) => "Keep it",
            Self::DontKeep(all, _) if all.len() > 1 => "Don't keep them",
            Self::DontKeep(..) => "Don't keep it",
            Self::DontKeepGhosts(all) if all.len() > 1 => "Don't keep them",
            Self::DontKeepGhosts(_) => "Don't keep it",
            Self::ForgetGame => "Forget",
            Self::Update(id, w) => {
                let Some(s) = saves.iter().find(|s| s.id == *id) else {
                    return "Yes".into();
                };
                let how = if many {
                    let news = rules::news(&s.save, &w.version.save);
                    format!(" ({})", news.short())
                } else {
                    String::new()
                };
                return format!("Yes, update \"{}\"{how}", s.name);
            }
            Self::IsNew(_) => "No, it's another one",
            Self::Watch(_) => "Watch",
            Self::WatchTries(_) => "Watch them",
            Self::ShowCopies => "Show it",
            Self::OnTrack(_, t) => return race_name(t),
            Self::TryAgain => "Try again",
            Self::WhichFile => "Which file do I need?",
            Self::OpenLibrary => "Open the library",
            Self::Reload => "Reload",
            Self::AskToKeep => "Ask my browser to keep them",
            Self::Install => "Install…",
            Self::Anyway(Act::Close(_)) => "Close it anyway",
            Self::Anyway(_) => "Forget anyway",
            Self::Reopen(_) | Self::Settings(_) => "Undo",
            #[cfg(not(target_arch = "wasm32"))]
            Self::CloseWindow => "Close anyway",
        };
        label.into()
    }

    /// Whether it changes the library, which does one thing after the other.
    fn changes(&self) -> bool {
        !matches!(
            self,
            Self::WhichFile
                | Self::OpenLibrary
                | Self::OpenBin
                | Self::AskDelete(_)
                | Self::Reload
                | Self::AskToKeep
                | Self::Install
                | Self::Watch(_)
                | Self::WatchTries(_)
                | Self::ShowCopies
        )
    }

    fn is_answer(&self) -> bool {
        matches!(self, Self::Update(..) | Self::IsNew(_) | Self::Whose(..))
    }
}

/// What there is to say on a page.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Says {
    notices: bool,
    only_here: bool,
    undone: bool,
    status: bool,
}

/// So many messages are on the screen at once. On a phone it is one.
const MOST_MESSAGES: usize = 4;

/// How the messages are below each other.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stack {
    /// While somebody drives. `true`: only what waits for an answer.
    Race(bool),
    /// From an upper edge: those that stay first, and a new one at the end.
    Down,
    /// Up from a lower edge: those that stay last, and a new one at the top.
    Up,
}

/// A message above everything else, until it is dismissed, or for some seconds if it only confirms something.
pub struct Notice {
    /// No other one has it. Whoever holds a key down on a button must not press one of the message that takes its place.
    id: u64,
    pub text: String,
    /// Something did not work, as opposed to something that did.
    warn: bool,
    what: Vec<Do>,
    /// About which saves it is: the next one of the same kind joins them.
    saves: Option<(Saves, Vec<u32>)>,
    /// The same for ghosts that are only open, and whether they were kept before.
    ghosts: Option<(bool, Vec<u32>)>,
    /// It has been on the screen. On a phone they come one after the other.
    seen: std::cell::Cell<bool>,
    /// It only confirms something, and goes by itself when somebody has had the time to read it ([`TmdsApp::only_confirms`]).
    goes: bool,
    /// For so many seconds it has been on the screen.
    shown: std::cell::Cell<f32>,
}

impl Notice {
    fn new(text: String, warn: bool, what: Vec<Do>) -> Self {
        static ALL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            id: ALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            text,
            warn,
            what,
            saves: None,
            ghosts: None,
            seen: Default::default(),
            goes: false,
            shown: Default::default(),
        }
    }

    /// Whether it goes by itself. Whatever has not worked never does, nor does a message with a button that is nowhere else, such as *Undo*.
    fn goes_by_itself(&self) -> bool {
        let is_elsewhere = |d: &Do| matches!(d, Do::OpenLibrary | Do::OpenBin | Do::Watch(_));
        self.goes && !self.warn && self.what.iter().all(is_elsewhere)
    }

    /// How many seconds somebody has for reading it.
    fn time(&self) -> f32 {
        (3.0 + self.text.chars().count() as f32 * 0.07).max(6.0)
    }

    /// It has something that is open nowhere else, so it stays until it is answered.
    fn is_question(&self) -> bool {
        self.what.iter().any(Do::is_answer)
    }

    /// It leads to copies for the real game that nobody has seen.
    fn shows_copies(&self) -> bool {
        self.what.iter().any(|d| matches!(d, Do::ShowCopies))
    }

    /// Somebody has begun something that goes on only when they have answered.
    fn is_waited_for(&self) -> bool {
        let is_it = |d: &Do| match d {
            Do::Anyway(_) => true,
            #[cfg(not(target_arch = "wasm32"))]
            Do::CloseWindow => true,
            _ => false,
        };
        self.is_question() || self.asks_to_delete() || self.what.iter().any(is_it)
    }

    /// It asks whether something is to be deleted for good.
    fn asks_to_delete(&self) -> bool {
        matches!(self.what.first(), Some(Do::Delete(_) | Do::DeleteTrack(_)))
    }

    /// It has ghosts that are nowhere else.
    fn holds_ghosts(&self) -> bool {
        let holds = |d: &Do| match d {
            Do::Undo(Back::Ghosts(_)) => true,
            Do::PutBack(_, closed) => !closed.is_empty(),
            _ => false,
        };
        self.what.iter().any(holds)
    }

    /// The save it asks about, and those it may be a newer version of.
    fn asks_about(&self) -> Option<(Rc<Waiting>, Vec<u32>)> {
        let mut what = self.what.iter();
        let w = what.find_map(|d| match d {
            Do::IsNew(w) => Some(Rc::clone(w)),
            _ => None,
        })?;
        let ids = self.what.iter().filter_map(|d| match d {
            Do::Update(id, _) => Some(*id),
            _ => None,
        });
        Some((w, ids.collect()))
    }
}

/// What happens to a thing in the window when it has been forgotten at once, without the recycle bin.
enum Parting {
    /// The game is closed, and can come back.
    Game(Option<Rc<RomSource>>),
    /// A save that was added just now stays open: it was only not to be kept.
    Stay(u32),
}

/// Another version for a save, and why.
enum Coming {
    Newer(Waiting),
    /// The old one is wanted back.
    Undone(Version),
}

impl Coming {
    fn version(&self) -> &Version {
        match self {
            Self::Newer(w) => &w.version,
            Self::Undone(v) => v,
        }
    }
}

/// Something on its way into the library.
struct Keeping {
    /// It took so long that the app has said it could not be kept.
    given_up: bool,
}

/// What is wanted of something in the library that is not open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Want {
    Show,
    /// It is not to be kept, and stays open.
    LetGo,
    /// A ghost, for its track, which is open.
    Track,
    /// A block, for the track of a drive that was made on it.
    Use,
    /// To go along with a track.
    Share,
    /// A block, to go on changing it.
    Change,
    /// A ghost, for the layout in it: a drive on the same solution is to be watched.
    LayOut,
    /// As a file of one's own, to give it away.
    Save,
}

/// What is open, what is kept, and which page is shown.
pub struct Desk {
    pub library: Library,
    pub page: Page,
    /// Where "Back" leads from a single file.
    pub(super) back: Page,
    /// The same from a view: the place where it was opened.
    pub(super) from: Page,
    /// The page of the last turn.
    pub(super) was_on: Page,
    /// Somebody has gone from there straight into the builder: the way out of it leads there again.
    pub(super) for_building: bool,
    /// Whether Home tells what is new, once that is known.
    pub(super) news: Option<bool>,
    /// Somebody has come by *More*, on a phone.
    pub(super) by_more: bool,
    /// Which ghosts are on the page *Replays*.
    pub(super) replays: super::places::Whose,
    pub game: Option<Rc<RomSource>>,
    /// In the order of the lists: the command line's first, then as they are in the library.
    pub saves: Vec<OpenSave>,
    last_save: u32,
    /// The one from the command line.
    given: Option<u32>,
    /// The save to go to when the game is there.
    arrived: Option<u32>,
    pub waiting: VecDeque<Waiting>,
    /// Ghosts that are only open now.
    pub ghosts: Vec<OpenGhost>,
    last_ghost: u32,
    /// Ghosts and libraries that have come, with the numbers of their requests. They wait until it is known what is kept.
    ghosts_waiting: VecDeque<(WholeGhost, u64)>,
    /// See [`packs`].
    packs: packs::Packs,
    bundles: VecDeque<(Bundle, u64)>,
    importing: Option<Importing>,
    /// Where the game's races begin, to say which one a ghost fits. Read with the first ghost.
    races: Option<Races>,
    /// Which of the ghosts are on their track.
    pub links: Links,
    /// Which of the tracks are in the project.
    pub built: built::Built,
    pub give: give::Give,
    pub into_game: Option<Box<into_game::IntoGame>>,
    pub bin: Bin,
    pub hunt: Hunt,
    pub tries: Tries,
    your_blocks: yours::KnownBlocks,
    /// Drives that would go into the bin, while somebody looks at them.
    room: Option<Vec<Meant>>,
    pub remembered: Remembered,
    /// Whether what is being exported may have something of the game in it.
    is_for_oneself: bool,
    /// What is to be exported, while that is being chosen.
    export: Option<Export>,
    /// The library is being made into a file.
    is_exporting: bool,
    /// The file that is ready to be saved: its name, its bytes, and what else is to be said about it.
    exported: Option<(String, Vec<u8>)>,
    remark: String,
    /// A ghost, or a training, that is ready to be saved as a file: its name and its bytes.
    pub(super) leaves: Option<(String, Kind, Vec<u8>)>,
    /// What saves it. One for itself: what comes of a library is said in other words.
    pub(super) ghost_saver: Saver,
    pub saver: Saver,
    /// Saves that were closed, by their hash, and the first request after that: an older one does not bring them back.
    closed: Vec<(String, u64)>,
    pub single: Option<Single>,
    /// The first request of the person at the window; those before are the command line's, and never kept.
    pub by_hand_from: u64,
    /// Requests before this one were made before everything was forgotten.
    asked_from: u64,
    pub notices: Vec<Notice>,
    /// So much room messages have below the page.
    room_below: f32,
    /// Saves that are not to be kept, by their hash: somebody has said so in this visit.
    refused: HashSet<String>,
    /// What is on its way into the library, by its hash.
    keeping: HashMap<String, Keeping>,
    /// A game that somebody has added, and whether it was open already. What to do with it is decided when the box is known.
    added: Option<bool>,
    /// It is explained why files may be gone.
    gone: bool,
    /// Something was kept in this browser, and is not there any more.
    pub lost: bool,
    /// "Forget everything" is to be confirmed.
    confirm: bool,
    /// What is being given another name, and what has been typed.
    pub renaming: Option<(Thing, String)>,
    promise: Option<Promise>,
    #[cfg(target_arch = "wasm32")]
    promised: Rc<std::cell::Cell<Option<Option<bool>>>>,
    /// The game is being read out of the library.
    reading: bool,
    /// What is kept but could not be read, by its id, and why. It is not tried again by itself.
    pub unread: HashMap<String, Trouble>,
    wanted: VecDeque<(String, Want)>,
    /// What is being forgotten, by its id.
    parting: Vec<(String, Parting)>,
    /// What is being replaced: which save, and by what.
    coming: Vec<(u32, Coming)>,
    /// How long the game took out of the library, if it came from there.
    pub from_library: Option<Duration>,
    /// When the window was painted for the first time.
    pub since: Option<Instant>,
    had_focus: bool,
}

impl Desk {
    pub fn new(library: Library, ctx: &egui::Context) -> Self {
        library.attach(ctx);
        Self {
            library,
            page: Page::Home,
            back: Page::Home,
            from: Page::Home,
            was_on: Page::Home,
            for_building: false,
            news: None,
            by_more: false,
            replays: Default::default(),
            game: None,
            saves: Vec::new(),
            last_save: 0,
            given: None,
            arrived: None,
            waiting: VecDeque::new(),
            ghosts: Vec::new(),
            last_ghost: 0,
            ghosts_waiting: VecDeque::new(),
            packs: packs::Packs::default(),
            bundles: VecDeque::new(),
            importing: None,
            races: None,
            links: Links::default(),
            built: built::Built::default(),
            give: give::Give::default(),
            into_game: None,
            bin: Bin::default(),
            hunt: Hunt::default(),
            tries: Tries::default(),
            your_blocks: Default::default(),
            room: None,
            remembered: Remembered::default(),
            is_for_oneself: false,
            export: None,
            is_exporting: false,
            exported: None,
            remark: String::new(),
            leaves: None,
            ghost_saver: Saver::default(),
            saver: Saver::default(),
            closed: Vec::new(),
            single: None,
            by_hand_from: 0,
            asked_from: 0,
            notices: Vec::new(),
            room_below: 0.0,
            refused: HashSet::new(),
            keeping: HashMap::new(),
            added: None,
            gone: false,
            lost: false,
            confirm: false,
            renaming: None,
            promise: None,
            #[cfg(target_arch = "wasm32")]
            promised: Rc::default(),
            reading: false,
            unread: HashMap::new(),
            wanted: VecDeque::new(),
            parting: Vec::new(),
            coming: Vec::new(),
            from_library: None,
            since: None,
            had_focus: true,
        }
    }

    /// Whether the game may still come out of the library: until then nothing else is shown in its place. A storage that does not answer is
    /// given up after [`Library::patience`].
    pub fn is_starting(&self) -> bool {
        let unknown = self.library.index().is_none() && self.library.trouble().is_none();
        let unknown = unknown && self.library.is_busy();
        self.game.is_none() && (unknown || self.reading)
    }

    /// The kept game, as the list has it.
    fn kept_game(&self) -> Option<&Item> {
        self.library.index().and_then(|i| i.game())
    }

    /// The single file that is open, as the list has it, if it is kept.
    pub(super) fn kept_single(&self) -> Option<&Item> {
        let file = self.single.as_ref()?.file.as_ref()?;
        self.library.with_file(file.sha1_hex())
    }

    /// Nothing is open or kept: a new visitor.
    fn is_bare(&self) -> bool {
        let kept = self.library.index().is_some_and(|i| !i.items.is_empty());
        let open = !self.saves.is_empty() || !self.waiting.is_empty() || !self.ghosts.is_empty();
        let open = open || !self.packs.is_empty();
        self.game.is_none() && !open && self.single.is_none() && !kept
    }

    fn can_keep(&self) -> bool {
        self.library.trouble().is_none()
    }

    fn save(&self, id: u32) -> Option<&OpenSave> {
        self.saves.iter().find(|s| s.id == id)
    }

    /// The names that saves have, but for this one's.
    fn names_beside(&self, id: Option<u32>) -> Vec<&str> {
        let open = self.saves.iter().filter(|s| Some(s.id) != id);
        let mut names: Vec<&str> = open.map(|s| s.name.as_str()).collect();
        // Kept ones that are not open, such as a damaged one.
        let items = self.library.index().into_iter().flat_map(|i| &i.items);
        let shut = items.filter(|i| {
            let is_open = |s: &OpenSave| s.kept.as_ref().is_some_and(|k| k.0 == i.id);
            i.kind == SAVE && !self.saves.iter().any(is_open)
        });
        names.extend(shut.map(|i| i.name.as_str()));
        names
    }
}

/// With the numbers it takes to decide. With several to choose from, they are on the buttons.
fn question(saves: &[OpenSave], ids: &[u32], w: &Waiting) -> String {
    let asks = "Is this a newer version of a save you have?";
    match ids {
        [id] => match saves.iter().find(|s| s.id == *id) {
            Some(s) => {
                let news = rules::news(&s.save, &w.version.save);
                format!("{asks} {}", news.compared())
            }
            None => asks.into(),
        },
        _ => asks.into(),
    }
}

fn version_of(s: &OpenSave) -> Version {
    Version {
        save: Rc::clone(&s.save),
        bytes: Rc::clone(&s.bytes),
        sha1: s.sha1.clone(),
        source: s.source.clone(),
    }
}

fn set_version(s: &mut OpenSave, v: &Version) {
    s.save = Rc::clone(&v.save);
    s.bytes = Rc::clone(&v.bytes);
    s.sha1.clone_from(&v.sha1);
    s.source.clone_from(&v.source);
}

fn item_of(name: &str, v: &Version) -> NewItem {
    NewItem {
        kind: SAVE,
        name: name.to_owned(),
        file: v.sha1.clone(),
        len: v.bytes.len() as u64,
        source: v.source.clone(),
        ghost: None,
        block: None,
        pack: None,
        on: None,
        look: None,
        from: None,
        by_itself: false,
    }
}

impl TmdsApp {
    // --- the game -------------------------------------------------------------------------------------------

    /// Shows the game: its files, and the whole-ROM views ([`viewers::SOURCE_VIEWS`]), opening on [`FIRST_VIEW`].
    pub fn show_game(&mut self, rom: Rc<RomSource>) {
        // What was done just now with drives that wait counts, too.
        self.follow_waiting();
        // The old ones and their GPU resources go first.
        self.close_game();
        let source: Rc<dyn DataSource> = rom.clone();
        self.source_views = viewers::source_views_for(&SourceContext {
            rom: Rc::clone(&rom),
            source: Rc::clone(&source),
            render_state: self.render_state.clone(),
            studio: self.host.studio(),
            films: self.films.clone(),
        });
        self.tell_your_blocks_again();
        self.files = Some(Files::new(source, self.render_state.clone()));
        self.host.bring_drives_back();
        self.mode = self.views_as_before();
        self.desk.game = Some(rom);
        self.compare_again();
        // A save that has waited for the game is what is wanted; those that are only kept are not.
        let arrived = self.desk.arrived.take();
        self.hand_over_saves(arrived);
    }

    fn close_game(&mut self) {
        self.put_tracks_aside();
        self.source_views.clear();
        self.hold_looks();
        self.host.close_game();
        self.files = None;
        self.mode = None;
        self.desk.game = None;
        self.compare_again();
        self.desk.races = None;
        self.desk.links.close();
        self.desk.from_library = None;
        self.error = None;
    }

    /// A game out of a file that somebody has chosen.
    fn add_game(&mut self, rom: RomSource, by_hand: bool) {
        let fresh = self.desk.game.is_none();
        let mut arrived = false;
        if fresh {
            say(&format!("opened the ROM: {}", rom.summary()));
            if by_hand && self.desk.arrived.is_none() {
                // "Now add your game", said the page, for the tracks in the save.
                self.desk.arrived = self.desk.saves.last().map(|s| s.id);
            }
            arrived = self.desk.arrived.is_some();
            self.show_game(Rc::new(rom));
        }
        // Whoever looks at a 3D model has added the game for it: now its original stands beside it. The same for a block, which can be used now, and a track, which can be opened.
        let is_glb = |s: &Single| {
            matches!(
                s.kind,
                SingleKind::Glb | SingleKind::Block | SingleKind::Track
            )
        };
        if self.desk.page != Page::Single || !self.desk.single.as_ref().is_some_and(is_glb) {
            // With the tracks of a save that has waited for it, else where everything begins.
            self.desk.page = if arrived { Page::Views } else { Page::Home };
        }
        if by_hand {
            self.desk.added = Some(!fresh);
            self.keep_added_game();
        }
    }

    /// Keeps the game that has just been added, if that is wanted. As long as the library has not been read, nobody knows.
    fn keep_added_game(&mut self) {
        let library = &self.desk.library;
        if library.index().is_none() && library.trouble().is_none() && library.is_busy() {
            return;
        }
        let Some(was_open) = self.desk.added.take() else {
            return;
        };
        let item = self.desk.kept_game();
        let is_bad = item.is_some_and(|i| self.desk.unread.contains_key(&i.id));
        let is_kept = item.is_some() && !is_bad;
        let can = self.desk.can_keep();
        if !is_kept && (self.desk.library.keeps_new() || can && is_bad) {
            // What came of it is said when it has come.
            self.keep(&Thing::Game);
        } else if was_open && (is_kept || !can) {
            self.tell("You already have this file.".into(), None);
            self.only_confirms();
        } else if is_kept {
            self.tell(HERE.game_kept().into(), None);
            self.only_confirms();
        } else {
            let what = can.then(|| Do::Keep(vec![Thing::Game]));
            self.tell(HERE.game_open(), what);
        }
    }

    // --- keeping and forgetting -----------------------------------------------------------------------------

    /// Stores something that is open. What came of it is said when it has come ([`TmdsApp::library_done`]).
    fn keep(&mut self, thing: &Thing) {
        let (new, bytes) = match thing {
            Thing::Game => match &self.desk.game {
                Some(rom) => (rules::game(), bytes_to_keep(rom.bytes())),
                None => return,
            },
            Thing::Save(id) => match self.desk.save(*id) {
                Some(s) => (item_of(&s.name, &version_of(s)), bytes_to_keep(&s.bytes)),
                None => return,
            },
            Thing::Single => {
                let single = self.desk.single.as_ref();
                let Some((single, file)) = single.and_then(|s| Some((s, s.file.as_ref()?))) else {
                    return;
                };
                if single.kind == SingleKind::Block {
                    let file = tmds_core::blocks::BlockFile::read(file.bytes());
                    let kept = file.map_err(|e| e.to_string());
                    if let Err(why) = kept.and_then(|f| self.keep_block(&f, None)) {
                        self.warn(why, None);
                    }
                    return;
                }
                let items = self.desk.library.index().into_iter().flat_map(Index::kept);
                let taken: Vec<&str> = items.map(|i| i.name.as_str()).collect();
                let new = NewItem {
                    kind: match single.kind {
                        SingleKind::Model => MODEL,
                        SingleKind::Script => SCRIPT,
                        SingleKind::Glb | SingleKind::Block | SingleKind::Track => return,
                    },
                    name: rules::accepted(&single.name, &taken).unwrap_or_else(|| "A file".into()),
                    file: file.sha1_hex().to_owned(),
                    len: single.len,
                    source: None,
                    ghost: None,
                    block: None,
                    pack: None,
                    on: None,
                    look: None,
                    from: None,
                    by_itself: false,
                };
                (new, bytes_to_keep(file.bytes()))
            }
            Thing::Ghost(id) => match self.desk.ghosts.iter().find(|g| g.id == *id) {
                Some(g) => {
                    let Held {
                        file,
                        name,
                        on,
                        look,
                    } = &g.held;
                    let new = NewItem {
                        kind: GHOST,
                        name: name.clone(),
                        file: file.sha1.clone(),
                        len: file.bytes.len() as u64,
                        source: None,
                        ghost: Some(file.facts.clone()),
                        block: None,
                        pack: None,
                        on: on.clone(),
                        look: look.clone(),
                        from: self.desk.links.whence(&file.sha1),
                        by_itself: self.desk.hunt.is_writing(&file.sha1),
                    };
                    (new, bytes_to_keep(&file.bytes))
                }
                None => return,
            },
            Thing::Pack(file) => match self.pack_to_keep(file) {
                Some(new) => new,
                None => return,
            },
            Thing::Stored(_) => return,
        };
        self.desk.refused.remove(&new.file);
        let keeping = Keeping { given_up: false };
        self.desk.keeping.insert(new.file.clone(), keeping);
        self.desk.library.change(Edit::Keep(new), Some(bytes));
    }

    fn is_open(&self, new: &NewItem) -> bool {
        let desk = &self.desk;
        match new.kind {
            GAME => desk.game.is_some(),
            SAVE => desk.saves.iter().any(|s| s.sha1 == new.file),
            GHOST => desk.ghosts.iter().any(|g| g.held.file.sha1 == new.file),
            PACK => desk.packs.has(&new.file),
            _ => {
                let file = desk.single.as_ref().and_then(|s| s.file.as_ref());
                file.is_some_and(|f| f.sha1_hex() == new.file)
            }
        }
    }

    fn has_kept(&mut self, new: &NewItem) {
        let keeping = self.desk.keeping.remove(&new.file);
        self.finished_was_tried(&new.file, Ok(()));
        let index = self.desk.library.index();
        // The store says whether it was here before, or in the recycle bin.
        let made = index.and_then(|i| i.made.clone());
        if let Some(item) = self.desk.library.with_file(&new.file).cloned() {
            let is_new = made.as_ref() == Some(&item.id);
            self.desk.unread.remove(&item.id);
            // It was said that it could not be kept, and it was closed since: then it does not come back. Unless another window has
            // kept it, too.
            if keeping.is_some_and(|k| k.given_up) && is_new && !self.is_open(new) {
                say("something was stored after it had been closed");
                return self.move_to_bin(vec![(item, Leaving::Close)], how::CLOSED);
            }
            self.desk.bin.just_added.remove(&item.id);
            if new.kind == SAVE && is_new {
                self.desk.bin.just_added.insert(item.id.clone());
            }
            if new.kind == GHOST {
                // It is in the library now, and need not be in memory as well.
                self.desk.ghosts.retain(|g| g.held.file.sha1 != new.file);
                if !self.desk.links.was_quiet(&new.file) {
                    self.tell_of_ghost(&item);
                }
                return;
            }
        }
        if new.kind == BLOCK && self.is_made_here(&new.file) {
            // The editor says it, and nobody has asked.
            return say("stored a block");
        }
        if new.kind == BLOCK && !self.is_open(new) {
            // It came with a track: "this file" would be the track's, which is on the page.
            let item = self.desk.library.with_file(&new.file);
            let name = item.map(|i| i.name.clone()).unwrap_or_default();
            say("stored a block out of a track");
            let text = format!("The block \"{name}\" is in your library now.");
            self.name_it(text, false, vec![Do::OpenLibrary]);
            return self.only_confirms();
        }
        match new.kind {
            GAME => {
                self.tell(HERE.game_kept().into(), None);
                self.only_confirms();
            }
            PACK => self.tell_of_pack(&new.file),
            SAVE => {
                let save = self.desk.saves.iter().find(|s| s.sha1 == new.file);
                if let Some(id) = save.map(|s| s.id) {
                    self.tell_of_save(Saves::Kept, id);
                }
            }
            _ => {
                let text = "This file is stored. You find it again on the page Library.";
                self.tell(text.into(), None);
                self.only_confirms();
            }
        }
    }

    fn has_not_kept(&mut self, new: &NewItem, why: Trouble) {
        self.desk.keeping.remove(&new.file);
        self.desk.links.was_quiet(&new.file);
        if self.finished_was_tried(&new.file, Err(why)) {
            return;
        }
        let is_about_room = matches!(why, Trouble::Full | Trouble::NoRoomForBlocks);
        if is_about_room && new.kind == BLOCK && self.goes_on_without_its_look(&new.file) {
            return say("no room for a block with its look: it is stored without");
        }
        match why {
            Trouble::Full => self.no_room(HERE.full()),
            Trouble::TooMany => self.list_is_full(),
            Trouble::NoRoomForBlocks => self.warn(own_blocks::no_room(), Some(Do::OpenBin)),
            Trouble::NoRoomForPacks => self.warn(packs::no_room(), Some(Do::OpenBin)),
            Trouble::Refused | Trouble::Newer => self.library_trouble(why),
            // With the list that comes it is tried again.
            _ if new.kind == BLOCK && self.is_made_here(&new.file) => {
                let text = "Your changed block could not be stored just now. It is still open.";
                self.warn(text.into(), Some(Do::TryAgain));
            }
            _ => {
                let save = self.desk.saves.iter().find(|s| s.sha1 == new.file);
                let ghosts = &self.desk.ghosts;
                let ghost = ghosts.iter().find(|g| g.held.file.sha1 == new.file);
                let thing = match (new.kind, save, ghost) {
                    (GAME, ..) => Thing::Game,
                    (PACK, ..) => Thing::Pack(new.file.clone()),
                    (_, Some(s), _) => Thing::Save(s.id),
                    (_, _, Some(g)) => Thing::Ghost(g.id),
                    _ => Thing::Single,
                };
                let text = "It is open, but it could not be stored just now.";
                self.warn(text.into(), Some(Do::Keep(vec![thing])));
            }
        }
    }

    /// The game does not go into the recycle bin: it is large, and everybody has the file it came from.
    fn forget_game(&mut self) {
        if let Some(item) = self.desk.kept_game().cloned() {
            let game = self.desk.game.clone();
            self.part(&item, Parting::Game(game));
        }
    }

    fn part(&mut self, item: &Item, how: Parting) {
        self.desk.parting.push((item.id.clone(), how));
        self.desk.library.change(Edit::forget(item), None);
    }

    /// Takes saves out of the library that stay open. `at_once`: this is the message that has just added them. They were never meant to be here, and
    /// do not go into the recycle bin; but one that was here before does.
    fn dont_keep(&mut self, ids: &[u32], at_once: bool) {
        for id in ids {
            let Some(save) = self.desk.save(*id) else {
                continue;
            };
            let kept = save.kept.clone();
            self.desk.refused.insert(save.sha1.clone());
            let index = self.desk.library.index();
            let item = kept.and_then(|(id, _)| index?.item(&id)).cloned();
            match item {
                Some(item) if at_once && self.desk.bin.just_added.remove(&item.id) => {
                    self.part(&item, Parting::Stay(*id));
                }
                Some(item) => {
                    self.move_to_bin(vec![(item, Leaving::Stay(*id))], how::NOT_KEPT);
                }
                None => self.tell_of_save(Saves::NotKept, *id),
            }
        }
    }

    fn has_forgotten(&mut self, item: &str) {
        self.desk.unread.remove(item);
        let at = self.desk.parting.iter().position(|(id, _)| id == item);
        let Some((_, how)) = at.map(|i| self.desk.parting.remove(i)) else {
            return;
        };
        let game = match how {
            Parting::Stay(id) => return self.tell_of_save(Saves::NotKept, id),
            Parting::Game(game) => game,
        };
        self.close_game();
        let text = "Forgotten. Your own file is still where it was.";
        self.tell(text.into(), game.map(|g| Do::Undo(Back::Game(g))));
    }

    fn undo(&mut self, back: Back) {
        let thing = match back {
            Back::Game(rom) => {
                if self.desk.game.is_none() {
                    self.show_game(rom);
                }
                self.desk.page = Page::Views;
                Thing::Game
            }
            Back::Ghosts(all) => return self.bring_ghosts_back(all),
            Back::Version(id, v) => return self.bring(id, Coming::Undone(*v)),
        };
        self.keep(&thing);
    }

    /// Has the bytes of something that is kept read. What was wanted of it before does not count any more.
    pub(super) fn want(&mut self, id: String, what: Want) {
        let wanted = &mut self.desk.wanted;
        wanted.retain(|(i, _)| *i != id);
        wanted.push_back((id, what));
    }

    // --- ghosts ---------------------------------------------------------------------------------------------

    /// They are only in their message now. Those that go one after the other have one together.
    pub(super) fn tell_of_gone_ghosts(&mut self, gone: Vec<Held>) {
        if gone.is_empty() {
            return;
        }
        let mut all = Vec::new();
        self.desk.notices.retain_mut(|n| {
            let Some(Do::Undo(Back::Ghosts(before))) = n.what.first_mut() else {
                return true;
            };
            all.append(before);
            false
        });
        for held in gone {
            all.retain(|h: &Held| h.file.sha1 != held.file.sha1);
            all.push(held);
        }
        let text = match all.len() {
            0 => return,
            1 => "Closed. It was not stored.".into(),
            n => format!("{n} ghosts are closed. They were not stored."),
        };
        self.tell(text, Some(Do::Undo(Back::Ghosts(all))));
    }

    /// All that one message had.
    fn bring_ghosts_back(&mut self, all: Vec<Held>) {
        let files: Vec<String> = all.iter().map(|g| g.file.sha1.clone()).collect();
        for held in all {
            // Another window may have kept it, or somebody has added its file.
            let index = self.desk.library.index();
            if index.is_none_or(|i| i.with_file(&held.file.sha1).is_none()) {
                self.push_ghost(held);
            }
        }
        files.iter().for_each(|f| self.back_on_track(f));
    }

    /// It is there again in another way: its message has it no more.
    fn is_no_longer_gone(&mut self, file: &str) {
        let mut left = Vec::new();
        let mut is_said = false;
        self.desk.notices.retain_mut(|n| {
            if let Some(Do::PutBack(_, closed)) = n.what.first_mut() {
                let before = closed.len();
                closed.retain(|g| g.file.sha1 != file);
                is_said |= closed.len() < before;
                return true;
            }
            let Some(Do::Undo(Back::Ghosts(all))) = n.what.first_mut() else {
                return true;
            };
            let before = all.len();
            all.retain(|g| g.file.sha1 != file);
            if all.len() == before {
                return true;
            }
            left.append(all);
            false
        });
        if !left.is_empty() {
            self.tell_of_gone_ghosts(left);
        }
        if is_said {
            // It speaks of one less.
            self.review_bin();
        }
    }

    fn push_ghost(&mut self, held: Held) -> u32 {
        self.is_no_longer_gone(&held.file.sha1.clone());
        let there = self.desk.ghosts.iter();
        let there = there
            .filter(|g| g.held.file.sha1 == held.file.sha1)
            .map(|g| g.id)
            .next();
        if let Some(id) = there {
            return id;
        }
        self.desk.last_ghost += 1;
        let id = self.desk.last_ghost;
        self.desk.ghosts.push(OpenGhost { id, held });
        id
    }

    /// Closes a ghost that is only open. There may be no other one, so it can come back.
    fn close_ghost(&mut self, id: u32) {
        let at = self.desk.ghosts.iter().position(|g| g.id == id);
        let Some(mut held) = at.map(|at| self.desk.ghosts.remove(at).held) else {
            return;
        };
        if let Some(now) = self.look_now(&held.file.sha1) {
            held.look = now;
        }
        self.take_off_track(&held.file.sha1);
        let there = self.desk.library.binned_with(&held.file.sha1);
        if let Some(there) = there.map(Item::meant) {
            return self.tell_of_moved(vec![there], Vec::new());
        }
        self.tell_of_gone_ghosts(vec![held]);
    }

    /// Whether it is known what is kept, or that this cannot be found out; and nothing is being changed, such as everything forgotten:
    /// what is added now would come in behind that.
    fn can_add(&self) -> bool {
        let library = &self.desk.library;
        let is_known = library.index().is_some() || library.trouble().is_some();
        !library.is_changing() && (is_known || !library.is_busy())
    }

    /// Takes the ghosts that have come. They are kept like saves, by the same box; but several of them never belong together.
    fn take_ghosts(&mut self) {
        while self.can_add()
            && let Some((file, number)) = self.desk.ghosts_waiting.pop_front()
        {
            let by_hand = number >= self.desk.by_hand_from;
            let (hash, places) = (file.sha1.clone(), self.places_for(&file.facts, None));
            let here = self.open_race();
            let here = here.filter(|t| self.is_of(&file.facts, *t));
            self.has_file(&hash);
            self.desk.links.is_from(&hash, FILE);
            // Where it can be seen at once.
            let index = self.desk.library.index();
            // Also if it was given away from here, without its layout.
            if let Some(there) = index.and_then(|i| laid_out::same_drive(i, &hash)) {
                let there = there.file.clone();
                let what = if places.is_empty() && there == hash {
                    Do::OpenLibrary
                } else {
                    Do::Watch(there)
                };
                self.tell("You already have this file.".into(), Some(what));
                self.only_confirms();
                continue;
            }
            self.host.shell().session().came_back(&file.bytes);
            let items = index.into_iter().flat_map(|i| &i.items);
            let taken: Vec<&str> = items
                .filter(|i| i.kind == GHOST)
                .map(|i| i.name.as_str())
                .chain(self.desk.ghosts.iter().map(|g| g.held.name.as_str()))
                .collect();
            let name = rules::ghost_name(&file.name, &taken);
            say("opened a ghost");
            let id = self.push_ghost(Held {
                file: Rc::new(file),
                name,
                on: here.map(|t| t.name()),
                look: None,
            });
            // It may have been taken off its track before.
            self.back_on_track(&hash);
            if let Some(on) = here {
                self.show_there(&hash, on, false);
            }
            if by_hand && self.keeps_ghosts() && !self.desk.refused.contains(&hash) {
                self.keep(&Thing::Ghost(id));
                continue;
            }
            self.tell_of_open_ghost(id, false);
        }
    }

    /// One more is open and not kept. Several that come together get one message here, too.
    fn tell_of_open_ghost(&mut self, id: u32, was_kept: bool) {
        let mut all = Vec::new();
        self.desk.notices.retain(|n| match &n.ghosts {
            Some((was, ids)) if *was == was_kept => {
                all.extend(ids.iter().filter(|i| **i != id));
                false
            }
            _ => true,
        });
        all.push(id);
        // Not those that were closed meanwhile.
        all.retain(|id| self.desk.ghosts.iter().any(|g| g.id == *id));
        let mut text = HERE.ghosts_open(all.len(), was_kept);
        let alone = self.desk.ghosts.iter().find(|g| all[..] == [g.id]);
        let alone = alone.map(|g| g.held.clone()).filter(|_| !was_kept);
        let mut watch = None;
        if let Some(held) = alone {
            text.push_str(&self.where_it_fits(&held.file, held.on.as_deref()));
            let places = self.places_for(&held.file.facts, held.on.as_deref());
            watch = (!places.is_empty()).then(|| Do::Watch(held.file.sha1.clone()));
        }
        let full = self.full_text();
        let can = self.desk.can_keep() && full.is_none();
        if let Some(full) = full {
            text.push_str(&format!(" {full}"));
        }
        let what = all.iter().map(|id| Thing::Ghost(*id)).collect();
        self.tell(text, can.then_some(Do::Keep(what)));
        if let Some(n) = self.desk.notices.last_mut() {
            n.ghosts = Some((was_kept, all));
            n.what.extend(watch);
        }
    }

    /// One ghost more has been kept. Several that come together get one message.
    fn tell_of_ghost(&mut self, item: &Item) {
        let mut ids = Vec::new();
        self.desk.notices.retain(|n| match &n.what[..] {
            [Do::DontKeepGhosts(all), ..] => {
                ids.extend(all.iter().filter(|i| **i != item.id).cloned());
                false
            }
            _ => true,
        });
        ids.push(item.id.clone());
        let mut text = HERE.ghosts_kept(ids.len());
        let mut watch = None;
        if let (1, Some(facts)) = (ids.len(), item.ghost.clone()) {
            let places = self.places_for(&facts, item.on.as_deref());
            text.push_str(&self.fits(&facts, item.on.as_deref(), &places));
            watch = (!places.is_empty()).then(|| Do::Watch(item.file.clone()));
        }
        self.tell(text, Some(Do::DontKeepGhosts(ids)));
        if let Some(n) = self.desk.notices.last_mut() {
            n.what.extend(watch);
            n.what.push(Do::OpenLibrary);
        }
    }

    fn where_it_fits(&mut self, file: &WholeGhost, on: Option<&str>) -> String {
        let places = self.places_for(&file.facts, on);
        self.fits(&file.facts, on, &places)
    }

    /// " It was driven on Desert B2.", for the end of a message.
    fn fits(&self, facts: &Facts, on: Option<&str>, places: &[TrackSource]) -> String {
        if self.desk.game.is_none() {
            return " Add your game to watch it.".into();
        }
        let is_sure = facts.track.is_some();
        if places.is_empty() {
            return match is_sure {
                true => format!(" {}", self.why_not_here(facts, on)),
                false => format!(" {NO_RACE}"),
            };
        }
        let how = if is_sure { "was driven on" } else { "fits" };
        if let [one] = places
            && facts.own.is_some()
        {
            return format!(" It {how} {}.", self.place_name(one));
        }
        format!(" It {how} {}.", names(places))
    }

    /// What the page says about a ghost: its time, the race it is on, if the game is open, and what is known of its buttons.
    /// Where it was driven, and how fast: the track and the time.
    pub(super) fn told_of_ghost(&self, i: &Item) -> String {
        let places = self.places(&i.file, i.on.as_deref());
        let place = match &places[..] {
            [one] => Some(self.place_name(one)),
            _ => None,
        };
        let time = i.ghost.as_ref().map(Facts::time_text);
        let all: Vec<String> = place.into_iter().chain(time).collect();
        all.join(" \u{b7} ")
    }

    pub(super) fn ghost_text(
        &self,
        file: &str,
        facts: Option<&Facts>,
        on: Option<&str>,
        len: u64,
    ) -> String {
        let Some(facts) = facts else {
            return format!("Ghost · {}", rules::size(len));
        };
        let mut all = vec![facts.time_text()];
        if self.desk.game.is_some() {
            let places = self.places(file, on);
            all.push(match (&places[..], facts.track) {
                ([], Some(_)) if facts.own.is_some() => {
                    self.why_no_block(facts).unwrap_or_default()
                }
                ([], Some(_)) => match (self.had_layout(facts, on), self.solution_of(facts, on)) {
                    (Some(was), None) => format!("on an earlier state of your track \"{was}\""),
                    (Some(was), Some(_)) => {
                        format!("on an earlier state of your solution \"{was}\"")
                    }
                    (None, _) if self.is_in_the_bin(facts) => {
                        let name = facts.track.and_then(|t| self.binned_with_layout(t));
                        let name = name.unwrap_or_default();
                        format!("on your track \"{name}\", which is in the recycle bin")
                    }
                    (None, None) => {
                        "on a track that somebody has built, in none of the open saves".into()
                    }
                    (None, Some(what)) => format!("on {what} that isn't here"),
                },
                ([], None) => "fits none of the game's races, platform tracks and puzzles".into(),
                ([one], Some(_)) => self.place_name(one),
                (several, _) => format!("fits {}", names(several)),
            });
        }
        if let Some(check) = self.check_text(file) {
            all.push(check.into());
        } else if facts.track.is_some() {
            all.push("with its buttons".into());
        }
        all.push(rules::size(len));
        all.join(" · ")
    }

    // --- a library as a file --------------------------------------------------------------------------------

    /// Adds what is in an exported library, one thing after the other. Nothing here is replaced or removed.
    fn import_next(&mut self) {
        while let Some(mut im) = self.desk.importing.take() {
            let Some(thing) = im.bundle.things.get(im.next) else {
                return self.has_imported(&im);
            };
            im.next += 1;
            let mut new = thing.new.clone();
            let index = self.desk.library.index();
            let there = index.and_then(|i| laid_out::same_drive(i, &new.file));
            // One that is damaged here is repaired.
            if there.is_some_and(|i| !self.desk.unread.contains_key(&i.id)) || self.is_open(&new) {
                im.here += 1;
                self.desk.importing = Some(im);
                continue;
            }
            let kept = index.into_iter().flat_map(Index::kept);
            let only_open = self.desk.saves.iter().filter(|s| s.kept.is_none()).count();
            let saves = kept.filter(|i| i.kind == SAVE).count() + only_open;
            if new.kind == SAVE && there.is_none() && saves >= MAX_SAVES
                || self.desk.library.is_full()
            {
                im.no_room += 1;
                self.desk.importing = Some(im);
                continue;
            }
            if im.keep && index.is_some_and(|i| !i.has_room_for(&new)) {
                match new.kind {
                    PACK => im.large_packs += 1,
                    _ => im.large_blocks += 1,
                }
                self.desk.importing = Some(im);
                continue;
            }
            if new.kind == BLOCK && im.keep {
                let file = tmds_core::blocks::BlockFile::read(im.bundle.bytes(thing));
                new.block = file.ok().map(|f| self.facts_of_block(&f));
            }
            if new.kind != GAME {
                let all = index.into_iter().flat_map(Index::kept);
                let same_kind = all.filter(|i| (i.kind == SAVE) == (new.kind == SAVE));
                let mut taken: Vec<&str> = same_kind.map(|i| i.name.as_str()).collect();
                if new.kind == SAVE {
                    taken = self.desk.names_beside(None);
                }
                new.name = rules::accepted(&new.name, &taken).unwrap_or(new.name);
            }
            if new.kind == GHOST {
                // It can be one's own that has come back, or a friend's: that is asked once for the whole file, and until then it is nobody's best.
                if new.from == Some(DRIVE) {
                    new.from = Some(ASKED);
                }
                if let Some(from) = new.from {
                    self.desk.links.is_from(&new.file, from);
                }
                let bytes = im.bundle.bytes(thing);
                self.host.shell().session().came_back(bytes);
                self.desk.links.comes_again(&new.file);
            }
            if im.keep {
                let bytes = bytes_to_keep(im.bundle.bytes(thing));
                im.current = Some((new.file.clone(), new.kind));
                self.desk.importing = Some(im);
                return self.desk.library.change(Edit::Keep(new), Some(bytes));
            }
            // It is open until the window is closed, as if it had been added by itself.
            let bytes = im.bundle.bytes(thing).to_vec();
            if self.open_only(&new, bytes) {
                im.added.push(new.kind);
            } else {
                im.not_opened += 1;
            }
            self.desk.importing = Some(im);
        }
    }

    fn open_only(&mut self, new: &NewItem, bytes: Vec<u8>) -> bool {
        match new.kind {
            GAME => {
                let file = LoadedFile::new(new.name.clone(), bytes, new.file.clone());
                let Ok(rom) = RomSource::try_new(file) else {
                    return false;
                };
                self.show_game(Rc::new(rom));
                true
            }
            SAVE => {
                let Ok(save) = SaveFile::parse(&bytes) else {
                    return false;
                };
                let version = Version {
                    save: Rc::new(save),
                    bytes: Rc::new(bytes),
                    sha1: new.file.clone(),
                    source: new.source.clone(),
                };
                self.push_save(new.name.clone(), &version, None);
                self.hand_over_saves(None);
                true
            }
            // Without the game nobody can say what its blocks are: it waits for it.
            TRACK if self.desk.game.is_none() => {
                let base = None;
                self.desk
                    .built
                    .left
                    .push(crate::library::left_tracks::LeftTrack { base, bytes });
                true
            }
            TRACK => self.host.shell().session().bring_track(&bytes).is_ok(),
            GHOST => {
                let Some(facts) = new.ghost.clone() else {
                    return false;
                };
                let file = WholeGhost {
                    facts,
                    name: new.name.clone(),
                    bytes,
                    sha1: new.file.clone(),
                };
                self.has_file(&new.file);
                self.push_ghost(Held {
                    file: Rc::new(file),
                    name: new.name.clone(),
                    on: new.on.clone(),
                    look: new.look.clone(),
                });
                true
            }
            PACK => self.only_open_pack(new, bytes),
            _ => false,
        }
    }

    /// An answer for the thing that is being added. Whether it was one.
    fn import_goes_on(&mut self, new: &NewItem, answer: Answer<()>) -> bool {
        let Some(im) = &mut self.desk.importing else {
            return false;
        };
        let Some((_, kind)) = im.current.take_if(|(file, _)| *file == new.file) else {
            return false;
        };
        match answer {
            Ok(()) => {
                im.added.push(kind);
                let index = self.desk.library.index();
                if let Some(item) = index.and_then(|i| i.with_file(&new.file)) {
                    self.desk.unread.remove(&item.id);
                }
                self.import_next();
            }
            // Another window has stored one meanwhile.
            Err(Trouble::NoRoomForBlocks) => {
                im.large_blocks += 1;
                self.import_next();
            }
            Err(Trouble::NoRoomForPacks) => {
                im.large_packs += 1;
                self.import_next();
            }
            Err(why) => self.stop_importing(why),
        }
        true
    }

    fn stop_importing(&mut self, why: Trouble) {
        if let Some(mut im) = self.desk.importing.take() {
            im.stopped = Some(why);
            self.has_imported(&im);
        }
    }

    fn has_imported(&mut self, im: &Importing) {
        let is = |n: usize| if n == 1 { "thing was" } else { "things were" };
        let mut text = match (im.added.is_empty(), im.was_empty) {
            (true, _) if im.here > 0 => "Nothing new is in this library.".to_owned(),
            (true, _) => "Nothing in this library could be added.".into(),
            (false, _) if !im.keep => {
                let list = rules::list_of(&im.added);
                format!("Out of the library: {list}. Open {}.", HERE.closing())
            }
            (false, true) => format!("Your library is back: {}.", rules::list_of(&im.added)),
            (false, false) => format!("Added from the library: {}.", rules::list_of(&im.added)),
        };
        if im.keep && im.added.contains(&SAVE) {
            text.push(' ');
            text.push_str(HERE.who_sees_saves());
        }
        if im.here > 0 {
            text.push_str(&format!(" {} {} here already.", im.here, is(im.here)));
        }
        let out = im.bundle.left_out;
        if out > 0 {
            text.push_str(&format!(
                " {out} {} left out: damaged, or unknown to this version of the toolkit.",
                is(out)
            ));
        }
        if im.no_room > 0 {
            text.push_str(&format!(
                " {} {} left out: there can't be more than {MAX_SAVES} saves and {} things.",
                im.no_room,
                is(im.no_room),
                bundle::MAX_THINGS
            ));
        }
        if im.large_blocks > 0 {
            text.push_str(&format!(
                " {} {} left out: a block can have {}, and all together {}, those in the recycle bin included.",
                im.large_blocks,
                if im.large_blocks == 1 { "block was" } else { "blocks were" },
                rules::size(MAX_BLOCK),
                rules::size(MAX_BLOCKS)
            ));
        }
        if im.large_packs > 0 {
            text.push_str(&format!(
                " {} {} left out: one can have {}, and all together {}, those in the recycle bin included.",
                im.large_packs,
                if im.large_packs == 1 { "training was" } else { "trainings were" },
                rules::size(MAX_PACK),
                rules::size(MAX_PACKS)
            ));
        }
        if im.not_opened > 0 {
            text.push_str(&format!(
                " {} {} left out: models, scripts and blocks of a library can only be added where they can be stored.",
                im.not_opened,
                is(im.not_opened)
            ));
        }
        if let Some(why) = im.stopped {
            text.push_str(match why {
                Trouble::Full => {
                    " Then there was no room left on this device, and the rest was left out."
                }
                Trouble::TooMany => " Then your library was full, and the rest was left out.",
                _ => " Then the library could not be written any more, and the rest was left out.",
            });
        }
        let left_out = im.no_room + im.large_blocks + im.large_packs + im.not_opened + out;
        let is_fine = im.stopped.is_none() && left_out == 0;
        let what = Some(Do::OpenLibrary);
        self.notice(text, !is_fine, what);
        self.only_confirms();
        self.ask_whose(im);
    }

    /// Whoever has made this library has driven some of its ghosts. Whether that is the person is asked once, and not again on each track. Without an answer
    /// they stay as they are: nobody's best, each with its box **Mine**.
    fn ask_whose(&mut self, im: &Importing) {
        let ghosts = im.bundle.things.iter().map(|t| &t.new);
        let mut all: Vec<String> = Vec::new();
        for new in ghosts.filter(|n| n.kind == GHOST && matches!(n.from, Some(DRIVE | ASKED))) {
            // What was here before, and is known to be somebody's, is not in question.
            if self.whence(&new.file) == Some(ASKED) {
                all.push(new.file.clone());
            }
        }
        if all.is_empty() {
            return;
        }
        let there = match all.len() {
            1 => "1 of them is".to_owned(),
            n => format!("{n} of them are"),
        };
        let text = format!("Whose drives are these? {there} in the library that you have added.");
        self.notice(text, false, Some(Do::Whose(all.clone(), true)));
        if let Some(n) = self.desk.notices.last_mut() {
            n.what.push(Do::Whose(all, false));
        }
    }

    /// The answer to that.
    fn is_whose(&mut self, files: &[String], mine: bool) {
        let from = Some(if mine { DRIVE } else { FILE });
        let mut items = Vec::new();
        for file in files {
            self.desk.links.is_really_from(file, from);
            items.extend(self.desk.library.with_file(file).map(Item::meant));
        }
        if !items.is_empty() {
            self.desk.library.change(
                Edit::From {
                    items: items.clone(),
                    from,
                },
                None,
            );
        }
        if mine {
            self.are_yours_now(files.len(), items, Some(ASKED));
        }
    }

    /// Said after one click for several. `before`: what was known of them until then.
    fn are_yours_now(&mut self, n: usize, items: Vec<Meant>, before: Option<&'static str>) {
        let text = match n {
            1 => "1 drive is yours now.".to_owned(),
            n => format!("{n} drives are yours now."),
        };
        self.tell(text, Some(Do::NotYours(items, before)));
    }

    /// Undo of that.
    fn were_not_yours(&mut self, items: Vec<Meant>, before: Option<&'static str>) {
        for (_, file) in &items {
            self.desk.links.is_really_from(file, before);
        }
        let from = before;
        self.desk.library.change(Edit::From { items, from }, None);
    }

    /// Takes the libraries that have come.
    fn take_bundles(&mut self) {
        while self.can_add()
            && self.desk.importing.is_none()
            && let Some((bundle, number)) = self.desk.bundles.pop_front()
        {
            if self.desk.library.is_unread() {
                let text = "This library can't be added just now, because another window is using yours. Try again.";
                self.warn(text.into(), None);
                continue;
            }
            say("read an exported library");
            let index = self.desk.library.index();
            self.desk.importing = Some(Importing {
                bundle,
                next: 0,
                current: None,
                added: Vec::new(),
                here: 0,
                keep: number >= self.desk.by_hand_from && self.desk.library.keeps_new(),
                no_room: 0,
                large_blocks: 0,
                large_packs: 0,
                not_opened: 0,
                stopped: None,
                was_empty: index.is_none_or(|i| i.items.is_empty()),
            });
            self.import_next();
        }
    }

    fn export(&mut self, what: Export) {
        let Some(index) = self.desk.library.index() else {
            return;
        };
        let is_for_oneself = what.game || what.blocks;
        let is_the_games = |i: &Item| i.block.as_ref().is_some_and(|b| b.is_the_games());
        // What this version does not know can hold anything, and nobody could say what is passed on.
        let index = index.only(|i| match i.kind.as_str() {
            GAME => what.game,
            SAVE => what.saves,
            BLOCK => is_for_oneself || !is_the_games(i),
            GHOST | MODEL | SCRIPT | OTHER | TRACK | PACK => true,
            _ => false,
        });
        self.desk.is_for_oneself = is_for_oneself;
        self.desk.is_exporting = true;
        self.desk.library.export(index, is_for_oneself);
    }

    fn has_exported(&mut self, done: Exported) {
        self.desk.is_exporting = false;
        let Some(zip) = done.zip else {
            let text = "Your library has more than 256 MB or 1,000 things, more than one file can hold. Leave the game out, or move something to the recycle bin.";
            return self.warn(text.into(), None);
        };
        let blocks = self.blocks_to_export(&done.blocks_left_out);
        let mut remark = blocks.after(self.desk.is_for_oneself);
        if done.kinds.iter().any(|k| k == SAVE) {
            remark.push_str(" It has your saves in it, with the player names: give it only to people who may see them.");
        }
        if done.packs_left_out > 0 {
            let (s, is) = match done.packs_left_out {
                1 => ("1 training".to_owned(), "is"),
                n => (format!("{n} trainings"), "are"),
            };
            remark.push_str(&format!(
                " {s} {is} not in it, because this version can't read what is in there: from a newer version of the toolkit, or damaged."
            ));
        }
        if done.lost > 0 {
            let s = if done.lost == 1 { "thing" } else { "things" };
            remark.push_str(&format!(
                " {} {s} could not be read and is not in it.",
                done.lost
            ));
        }
        say("made the library into a file");
        self.desk.remark = remark;
        self.desk.exported = Some((bundle::file_name(now()), zip));
    }

    /// Saves the file that is ready, and says what became of it.
    fn save_exported(&mut self, ctx: &egui::Context) {
        if let Some((name, zip)) = self.desk.exported.take() {
            self.desk.saver.start(ctx, &name, Kind::Zip, zip);
        }
        let Some(message) = self.desk.saver.take_message() else {
            return;
        };
        let remark = std::mem::take(&mut self.desk.remark);
        // Not logged: somebody has chosen the name in it.
        let (text, warn) = match message {
            Ok(text) => (format!("{text}{remark}"), false),
            Err(text) => (text, true),
        };
        self.desk.notices.push(Notice::new(text, warn, Vec::new()));
    }

    // --- saves ----------------------------------------------------------------------------------------------

    /// Hands the open saves to the views. `arrived`: shows the tracks of this one.
    fn hand_over_saves(&mut self, arrived: Option<u32>) {
        for (i, v) in self.source_views.iter_mut().enumerate() {
            if v.set_saves(&self.desk.saves, arrived) && arrived.is_some() {
                self.mode = Some(i);
            }
        }
        self.review_questions();
    }

    /// A question may have answered itself: its save has come in another way, or the ones it is about are gone.
    fn review_questions(&mut self) {
        let Desk {
            saves,
            notices,
            waiting,
            ..
        } = &mut self.desk;
        notices.retain_mut(|n| {
            let Some((w, _)) = n.asks_about() else {
                return true;
            };
            if saves.iter().any(|s| s.sha1 == w.version.sha1) {
                return false;
            }
            let is_there = |id: u32| saves.iter().any(|s| s.id == id);
            n.what
                .retain(|d| !matches!(d, Do::Update(id, _) if !is_there(*id)));
            let ids = n.asks_about().map(|(_, ids)| ids).unwrap_or_default();
            if ids.is_empty() {
                // It is compared again, with those that are left.
                waiting.push_back((*w).clone());
                return false;
            }
            n.text = question(saves, &ids, &w);
            true
        });
    }

    /// Takes the saves that have come, when those that are kept are there to compare them with.
    fn take_waiting(&mut self, ctx: &egui::Context) {
        while let Some(w) = self.desk.waiting.front() {
            if !self.is_settled() && w.since.elapsed() < WAIT_FOR_LIBRARY {
                ctx.request_repaint_after(LOOK_EVERY);
                return;
            }
            if let Some(w) = self.desk.waiting.pop_front() {
                self.add_save(w);
            }
        }
    }

    fn add_save(&mut self, w: Waiting) {
        let by_hand = w.number >= self.desk.by_hand_from;
        let is_it = |sha1: &str| sha1 == w.version.sha1;
        // It was closed after this file had been asked for.
        let mut closed = self.desk.closed.iter();
        if closed.any(|(s, from)| is_it(s) && w.number < *from) {
            return say("left out a save that has been closed");
        }
        let open = self.desk.saves.iter().find(|s| is_it(&s.sha1));
        if let Some((id, is_kept)) = open.map(|s| (s.id, s.kept.is_some())) {
            if !by_hand {
                self.desk.given = Some(id);
                self.compare_notes();
            }
            self.show_save(id);
            if by_hand && is_kept {
                self.tell("You already have this file.".into(), None);
                self.only_confirms();
            } else if by_hand {
                self.keep_or_say(id);
            }
            return;
        }
        if by_hand {
            let like = |s: &OpenSave| rules::Likeness {
                file: s.source.is_some() && s.source == w.version.source,
                news: rules::news(&s.save, &w.version.save),
            };
            let all: Vec<_> = self.desk.saves.iter().map(|s| (s.id, like(s))).collect();
            match rules::verdict(&all) {
                rules::Verdict::New => {}
                rules::Verdict::Update(id) => return self.bring(id, Coming::Newer(w)),
                rules::Verdict::Ask(ids) => return self.ask(&ids, w),
            }
        }
        self.add_new_save(w, by_hand);
    }

    fn ask(&mut self, ids: &[u32], w: Waiting) {
        say("asked whether a save is a newer version of another");
        let w = Rc::new(w);
        let ids = &ids[..ids.len().min(MAX_OFFERED)];
        let text = question(&self.desk.saves, ids, &w);
        let mut what: Vec<Do> = ids
            .iter()
            .map(|id| Do::Update(*id, Rc::clone(&w)))
            .collect();
        what.push(Do::IsNew(w));
        self.desk.notices.push(Notice::new(text, false, what));
    }

    fn add_new_save(&mut self, w: Waiting, by_hand: bool) {
        let Some(id) = self.open_save(&w) else {
            return;
        };
        if !by_hand {
            self.desk.given = Some(id);
            self.compare_notes();
        }
        self.show_save(id);
        if by_hand {
            self.keep_or_say(id);
        }
    }

    /// Keeps a save that has just been added, unless that is not wanted: by the box, or as somebody has said of this very file.
    fn keep_or_say(&mut self, id: u32) {
        let refused = self.desk.save(id);
        let refused = refused.is_some_and(|s| self.desk.refused.contains(&s.sha1));
        if self.desk.library.keeps_new() && !refused {
            self.keep(&Thing::Save(id));
        } else {
            self.tell_of_save(Saves::Open, id);
        }
    }

    /// Opens it beside the others, under a name of its own.
    fn open_save(&mut self, w: &Waiting) -> Option<u32> {
        if self.desk.saves.len() >= MAX_SAVES {
            let text =
                format!("{MAX_SAVES} saves are open, and there can't be more. Remove one first.");
            self.warn(text, Some(Do::OpenLibrary));
            return None;
        }
        say("opened a save");
        let name = rules::save_name(&w.name, &self.desk.names_beside(None));
        Some(self.push_save(name, &w.version, None))
    }

    fn push_save(&mut self, name: String, v: &Version, kept: Option<(String, u64)>) -> u32 {
        self.desk.last_save += 1;
        let id = self.desk.last_save;
        self.desk.saves.push(OpenSave {
            id,
            call: format!("s{id}x"),
            name,
            save: Rc::clone(&v.save),
            bytes: Rc::clone(&v.bytes),
            sha1: v.sha1.clone(),
            source: v.source.clone(),
            kept,
        });
        id
    }

    /// Goes to a save's tracks, or to the page that asks for the game they need.
    fn show_save(&mut self, id: u32) {
        self.desk.page = Page::Views;
        if self.desk.game.is_none() {
            self.desk.arrived = Some(id);
        }
        self.hand_over_saves(Some(id));
    }

    /// Closes a save in the window. The library is left as it is, so a kept one comes back.
    pub fn close_save(&mut self, id: u32) {
        let next = self.loader.next_number();
        if let Some(at) = self.desk.saves.iter().position(|s| s.id == id) {
            let save = self.desk.saves.remove(at);
            self.desk.closed.retain(|(sha1, _)| *sha1 != save.sha1);
            self.desk.closed.push((save.sha1, next));
        }
        self.drop_notices_of(id);
        self.hand_over_saves(None);
    }

    /// Puts another version in a save's place: first in the library, if it is kept, then in the window.
    fn bring(&mut self, id: u32, coming: Coming) {
        let Some(s) = self.desk.save(id) else {
            // It was closed while the question was there.
            if let Coming::Newer(w) = coming {
                self.add_new_save(w, true);
            }
            return;
        };
        let Some((item, _)) = &s.kept else {
            return self.has_come(id, coming);
        };
        if !self.desk.can_keep() {
            return self.has_not_come(id, coming, Trouble::Refused);
        }
        let v = coming.version();
        let edit = Edit::Replace {
            id: item.clone(),
            file: s.sha1.clone(),
            new: item_of(&s.name, v),
            how: match coming {
                Coming::Newer(_) => how::UPDATED,
                Coming::Undone(_) => how::TAKEN_BACK,
            },
        };
        let bytes = bytes_to_keep(&v.bytes);
        self.desk.coming.push((id, coming));
        self.desk.library.change(edit, Some(bytes));
    }

    fn has_come(&mut self, id: u32, coming: Coming) {
        self.drop_notices_of(id);
        let Some(s) = self.desk.saves.iter_mut().find(|s| s.id == id) else {
            return;
        };
        let old = version_of(s);
        set_version(s, coming.version());
        let news = rules::news(&old.save, &s.save);
        // What was not kept is only in this message.
        let is_binned = self.desk.library.binned_with(&old.sha1).is_some();
        if let Coming::Undone(_) = coming {
            self.hand_over_saves(None);
            let mut text = "Your save is as it was before.".to_owned();
            if is_binned {
                text.push_str(" The newer version is in the recycle bin.");
            }
            self.tell(text, None);
            return self.only_confirms();
        }
        self.show_save(id);
        let undo = Do::Undo(Back::Version(id, Box::new(old)));
        let is_kept = self.desk.save(id).is_some_and(|s| s.kept.is_some());
        let mut text = news.text();
        if is_binned {
            text.push_str(" The version before it is in the recycle bin, with its player names.");
        }
        if !is_kept || self.desk.library.keeps() {
            return self.tell(text, Some(undo));
        }
        // Not what the box says: the old version was kept, and this one has taken its place.
        text.push_str(" The new one is stored on this device, as the old one was.");
        self.tell(text, Some(undo));
        if let Some(n) = self.desk.notices.last_mut() {
            n.what.push(Do::DontKeep(vec![id], false));
        }
    }

    /// A newer version is in the library after all, though the app has said that it could not be kept.
    fn has_come_late(&mut self, item: &str, new: &NewItem) {
        let is_it = |s: &&OpenSave| s.kept.as_ref().is_some_and(|k| k.0 == item);
        let Some(old) = self.desk.saves.iter().find(is_it) else {
            return;
        };
        if old.sha1 == new.file {
            return;
        }
        let (id, version) = (old.id, version_of(old));
        let beside = self.desk.saves.iter().find(|s| s.sha1 == new.file);
        if let Some((other, newer)) = beside.map(|s| (s.id, version_of(s))) {
            // It was open beside the old one until now.
            self.close_save(other);
            if let Some(s) = self.desk.saves.iter_mut().find(|s| s.id == id) {
                set_version(s, &newer);
            }
            self.show_save(id);
            let text = "The newer version of your save is stored after all.";
            let back = Back::Version(id, Box::new(version));
            return self.tell(text.into(), Some(Do::Undo(back)));
        }
        // It was closed since. The old one is what is open, and what is to be kept.
        say("put back a version, as the newer one was closed before it was stored");
        let edit = Edit::Replace {
            id: item.to_owned(),
            file: new.file.clone(),
            new: item_of(&new.name, &version),
            how: how::CLOSED,
        };
        let bytes = bytes_to_keep(&version.bytes);
        self.desk.library.change(edit, Some(bytes));
    }

    fn has_not_come(&mut self, id: u32, coming: Coming, why: Trouble) {
        match (coming, why) {
            // It is compared again, with what is there now.
            (Coming::Newer(mut w), Trouble::Changed) => {
                w.since = Instant::now();
                self.desk.waiting.push_front(w);
            }
            (Coming::Newer(w), _) => {
                if let Some(new) = self.open_save(&w) {
                    self.show_save(new);
                }
                match why {
                    Trouble::Full => self.no_room(HERE.full_for_update()),
                    Trouble::TooMany => self.list_is_full(),
                    Trouble::Refused | Trouble::Newer => self.library_trouble(why),
                    _ => {
                        let text = "The newer version of your save could not be stored just now. It is open beside the old one.";
                        self.warn(text.into(), Some(Do::OpenLibrary));
                    }
                }
            }
            (Coming::Undone(_), Trouble::Changed) => {
                let text =
                    "This can't be undone any more: another window has changed the save since.";
                self.warn(text.into(), None);
            }
            (Coming::Undone(v), _) => {
                let back = Back::Version(id, Box::new(v));
                self.warn(
                    "It could not be undone just now.".into(),
                    Some(Do::Undo(back)),
                );
            }
        }
    }

    // --- a single file --------------------------------------------------------------------------------------

    /// Shows something as if it were a single file.
    #[cfg(test)]
    pub fn show_single(&mut self, source: Rc<dyn DataSource>) {
        let name = source.label().to_owned();
        self.show_source(source, None, name);
    }

    /// Shows a file on its own, on top of whatever is open.
    fn show_file(&mut self, file: Rc<LoadedFile>, name: &str) {
        let source: Rc<dyn DataSource> = file.clone();
        self.show_source(source, Some(file), name.to_owned());
    }

    fn show_source(
        &mut self,
        source: Rc<dyn DataSource>,
        file: Option<Rc<LoadedFile>>,
        name: String,
    ) {
        let len = source.entries().iter().map(|e| e.size).sum();
        let first = source.entries().first();
        let bytes = first.and_then(|e| source.read(&e.path).ok());
        let begins = |with: &[u8]| bytes.as_ref().is_some_and(|b| b.starts_with(with));
        let kind = if begins(b"glTF") {
            SingleKind::Glb
        } else if begins(b"PK") {
            SingleKind::Block
        } else if begins(b"GBX") || bytes.as_ref().is_some_and(|b| build::is_a_track(b)) {
            SingleKind::Track
        } else if begins(b"BMD0") || extension(&name) == "nsbmd" {
            SingleKind::Model
        } else {
            SingleKind::Script
        };
        match self.desk.page {
            Page::Single => {}
            // That page goes with what it is about: it would lead back here, and this there.
            Page::IntoGame => {
                if self.behind(Page::IntoGame) != Some(Page::Single) {
                    self.desk.back = Page::Views;
                }
            }
            page => self.desk.back = page,
        }
        // The old one's GPU resources first.
        self.desk.single = None;
        self.desk.single = Some(Single {
            name,
            kind,
            len,
            file,
            files: Files::beside(source, self.desk.game.clone(), self.render_state.clone()),
        });
        self.desk.page = Page::Single;
    }

    /// The game has come or gone: a changed block has its original beside it only while there is one.
    fn compare_again(&mut self) {
        let game = self.desk.game.clone();
        if let Some(single) = &mut self.desk.single
            && matches!(
                single.kind,
                SingleKind::Glb | SingleKind::Block | SingleKind::Track
            )
            && let Some(file) = &single.file
        {
            let source: Rc<dyn DataSource> = file.clone();
            single.files = Files::beside(source, game, self.render_state.clone());
        }
    }

    // --- messages -------------------------------------------------------------------------------------------

    /// Something has worked. It is logged as well, so it names no file.
    pub(super) fn tell(&mut self, text: String, what: Option<Do>) {
        self.notice(text, false, what);
    }

    /// Something has not.
    fn warn(&mut self, text: String, what: Option<Do>) {
        self.notice(text, true, what);
    }

    pub(super) fn notice(&mut self, text: String, warn: bool, what: Option<Do>) {
        say(&text);
        // Not the same one again and again: the last one counts.
        self.desk.notices.retain(|n| n.text != text);
        let what = what.into_iter().collect();
        self.desk.notices.push(Notice::new(text, warn, what));
    }

    /// The last message only confirms that something was done, as somebody wanted it: it goes by itself. Never one about work that is stored nowhere.
    pub(super) fn only_confirms(&mut self) {
        if let Some(n) = self.desk.notices.last_mut() {
            n.goes = true;
        }
    }

    /// About one save, or one more: several that are dropped together get one message.
    fn tell_of_save(&mut self, how: Saves, id: u32) {
        let mut ids = Vec::new();
        self.desk.notices.retain(|n| match &n.saves {
            Some((h, all)) if *h == how => {
                ids.extend(all.iter().filter(|i| **i != id));
                false
            }
            _ => true,
        });
        self.drop_notices_of(id);
        ids.push(id);
        let text = HERE.saves(how, ids.len());
        let what = match how {
            Saves::Kept => Some(Do::DontKeep(ids.clone(), true)),
            Saves::Open | Saves::NotKept | Saves::InBin => self.desk.can_keep().then(|| {
                let things = ids.iter().map(|id| Thing::Save(*id));
                Do::Keep(things.collect())
            }),
        };
        self.notice(text, false, what);
        if let Some(n) = self.desk.notices.last_mut() {
            n.saves = Some((how, ids));
        }
    }

    /// What was said of this save is not so any more, or cannot be done any more.
    fn drop_notices_of(&mut self, id: u32) {
        self.desk.notices.retain(|n| {
            let is_about = n.saves.as_ref().is_some_and(|(_, ids)| ids[..] == [id]);
            let undoes = |d: &Do| matches!(d, Do::Undo(Back::Version(of, _)) if *of == id);
            !is_about && !n.what.iter().any(undoes)
        });
    }

    /// Something new begins. Questions stay, and so do ghosts that can come back: what they are about is open nowhere else. And what nobody has seen yet.
    pub(super) fn clear_notices(&mut self) {
        let holds = |n: &Notice| n.holds_ghosts() || n.shows_copies();
        let stays = |n: &Notice| n.is_question() || holds(n) || !n.seen.get();
        self.desk.notices.retain(stays);
    }

    fn library_trouble(&mut self, why: Trouble) {
        let reload = why == Trouble::Newer && HERE == Place::Browser;
        self.warn(HERE.trouble(why).into(), reload.then_some(Do::Reload));
    }

    /// Each message until it is dismissed, or until what it offers has been chosen.
    /// `held`: somebody is about to press something there, so nothing goes by itself. Where the first one begins that stays.
    fn notice_bar(&mut self, ui: &mut egui::Ui, stack: Stack, held: bool) -> Option<f32> {
        let only_questions = stack == Stack::Race(true);
        let time = ui.input(|i| i.unstable_dt).min(0.5);
        let (mut held, mut stays_from) = (held, None);
        let changing = self.desk.library.is_changing();
        let mut chosen = None;
        let all = self.desk.notices.iter().enumerate();
        let all = all.filter(|(_, n)| !only_questions || n.is_waited_for());
        let mut all: Vec<_> = all.collect();
        let count = all.len();
        let is_phone = phone::held(ui.ctx()) != phone::Held::No;
        if is_phone {
            // What waits for an answer, then what did not work, else the newest: it is about what somebody has just done. The others come after it.
            let waits = all.iter().rposition(|(_, n)| n.is_waited_for());
            let warns = || all.iter().rposition(|(_, n)| n.warn);
            let first = waits.or_else(warns).or(count.checked_sub(1));
            all = first.map(|k| all.swap_remove(k)).into_iter().collect();
        }
        // They lie over the page, so there are never many: those that somebody has to see come first, then the newest.
        if !matches!(stack, Stack::Race(_)) && all.len() > MOST_MESSAGES {
            all.sort_by_key(|(i, n)| std::cmp::Reverse((n.is_waited_for(), n.warn, *i)));
            all.truncate(MOST_MESSAGES);
            all.sort_by_key(|(i, _)| *i);
        }
        let wait = if is_phone { 0 } else { count - all.len() };
        let more = |ui: &mut egui::Ui, here: Stack| {
            if wait > 0 && stack == here {
                ui.weak(format!("and {wait} more"));
            }
        };
        more(ui, Stack::Up);
        match stack {
            Stack::Race(_) => {}
            Stack::Down => all.sort_by_key(|(_, n)| n.goes_by_itself()),
            Stack::Up => {
                all.reverse();
                all.sort_by_key(|(_, n)| !n.goes_by_itself());
            }
        }
        let there: Vec<u64> = all.iter().map(|(_, n)| n.id).collect();
        for (i, n) in all {
            phone::says(ui.ctx());
            n.seen.set(true);
            if !n.goes_by_itself() {
                stays_from.get_or_insert(ui.cursor().top());
            }
            ui.push_id(n.id, |ui| {
                let says = |ui: &mut egui::Ui| {
                    if n.warn {
                        ui.colored_label(ui.visuals().warn_fg_color, &n.text);
                    } else {
                        ui.strong(&n.text);
                    }
                };
                // Between large buttons the lines of a text would be far apart.
                let is_above = phone::held(ui.ctx()) == phone::Held::Upright;
                if is_above {
                    says(ui);
                }
                ui.horizontal_wrapped(|ui| {
                    if !is_above {
                        says(ui);
                    }
                    if n.asks_to_delete() {
                        let yes = n.what[0].label(&self.desk.saves, false);
                        let answer = pages::answers(ui, n.id, [&yes, "Not now"], !changing);
                        chosen = answer.map(|yes| (i, yes.then_some(0))).or(chosen);
                        return;
                    }
                    for (k, what) in n.what.iter().enumerate() {
                        let button =
                            egui::Button::new(what.label(&self.desk.saves, n.what.len() > 2));
                        let r = ui.add_enabled(!(changing && what.changes()), button);
                        held |= r.has_focus();
                        if r.clicked() {
                            chosen = Some((i, Some(k)));
                        }
                    }
                    // A question is answered, not dismissed.
                    if !n.is_question() && ui.button("OK").clicked() {
                        chosen = Some((i, None));
                    }
                    if is_phone && count > 1 {
                        ui.weak(format!("1 of {count}"));
                    }
                });
            });
        }
        more(ui, Stack::Down);
        let Some((i, k)) = chosen else {
            self.confirmations_go(ui.ctx(), &there, time, held);
            return stays_from;
        };
        let mut n = self.desk.notices.remove(i);
        let what = k.map(|k| n.what.swap_remove(k));
        match what {
            Some(Do::Undo(back)) => self.undo(back),
            Some(Do::Keep(things)) => {
                for thing in &things {
                    self.keep_as_it_is(thing);
                }
            }
            Some(Do::DontKeep(ids, at_once)) => self.dont_keep(&ids, at_once),
            Some(Do::PutBack(items, closed)) => {
                // Whoever sees all of them come back needs no message about some.
                self.put_back(items, !closed.is_empty());
                self.bring_ghosts_back(closed);
            }
            Some(Do::PutBackAndWatch(block, file)) => {
                self.desk.links.when_back = Some((block.0.clone(), file));
                self.put_back(vec![block], true);
            }
            Some(Do::MoveBack(items)) => self.move_back(&items),
            Some(Do::AskDelete(items)) => self.ask_delete(&items),
            Some(Do::Delete(items)) => self.delete(items),
            Some(Do::OpenBin) => self.desk.page = Page::Bin,
            Some(Do::Whose(files, mine)) => self.is_whose(&files, mine),
            Some(Do::NotYours(items, before)) => self.were_not_yours(items, before),
            Some(Do::DontKeepGhosts(ids)) => {
                ids.into_iter().for_each(|id| self.want(id, Want::LetGo));
            }
            Some(Do::Watch(file)) => self.watch(&file),
            Some(Do::WatchTries(on)) => self.watch_tries(on),
            Some(Do::ShowCopies) => self.desk.page = Page::IntoGame,
            Some(Do::OnTrack(file, on)) => self.place(&file, on),
            Some(Do::ForgetGame) => self.forget_game(),
            Some(Do::Anyway(act)) => {
                self.host.drives_may_go = true;
                self.act(&act, ui.ctx());
            }
            Some(Do::Settings(before)) => drop(self.set_settings(&before)),
            Some(Do::Reopen(rom)) => {
                if self.desk.game.is_none() {
                    self.show_game(rom);
                }
                self.desk.page = Page::Views;
            }
            Some(Do::Update(id, w)) => self.bring(id, Coming::Newer((*w).clone())),
            Some(Do::IsNew(w)) => self.add_new_save((*w).clone(), true),
            Some(Do::TryAgain) => self.try_again(),
            Some(Do::WhichFile) => {
                // The same message goes on.
                n.text = format!(
                    "The right file is a copy of the American cartridge, 33,554,432 bytes long. Its SHA-1 is \
                     {SUPPORTED_SHA1_HEX}. The README of the toolkit says more about it."
                );
                n.warn = false;
                self.desk.notices.insert(i, n);
            }
            Some(Do::OpenLibrary) => self.desk.page = Page::Library,
            Some(Do::Reload) => reload(),
            Some(Do::AskToKeep) => self.ask_to_keep(ui.ctx()),
            Some(Do::Install) => crate::site::install(),
            #[cfg(not(target_arch = "wasm32"))]
            Some(Do::CloseWindow) => {
                self.host.window_may_close = Some(self.host.asked_about.clone());
                let versions = self.host.shell().session().track_versions();
                self.host.tracks_may_go = Some(versions.clone());
                self.host.tracks_tried = Some(versions);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(Do::DeleteTrack(number)) => self.delete_track(number),
            None => {}
        }
        stays_from
    }

    /// Those that only confirm something go when they were there for long enough. `there`: they are on the screen, for `time` more seconds now.
    fn confirmations_go(&mut self, ctx: &egui::Context, there: &[u64], time: f32, held: bool) {
        let mut left = f32::INFINITY;
        self.desk.notices.retain(|n| {
            if !n.goes_by_itself() || !there.contains(&n.id) {
                return true;
            }
            if !held {
                n.shown.set(n.shown.get() + time);
            }
            let more = n.time() - n.shown.get();
            left = left.min(more.max(0.0));
            more > 0.0
        });
        if left.is_finite() {
            // Not in one long step: nobody knows whether the window was seen all the while.
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(left.clamp(0.02, 0.25)));
        }
    }

    // --- files that come in ---------------------------------------------------------------------------------

    fn pick_file(&mut self, ctx: &egui::Context) {
        self.clear_notices();
        self.loader.pick_file(ctx);
    }

    /// Takes dropped files, and what the loader and the library have ready.
    pub fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            self.clear_notices();
        }
        for file in dropped.iter().take(MAX_DROPPED) {
            self.loader.load_dropped(ctx, file);
        }
        if dropped.len() > MAX_DROPPED {
            let text = format!(
                "Only the first {MAX_DROPPED} of the {} files were looked at. Drop the others again, a few at a time.",
                dropped.len()
            );
            self.warn(text, None);
        }
        match self.loader.poll(ctx) {
            Some(LoadEvent::Done {
                file,
                timings,
                number,
            }) => self.open_file(file, timings, number),
            Some(LoadEvent::Failed(reason)) => {
                self.warn(format!("The file cannot be read: {reason}"), None);
            }
            None => {}
        }
        self.poll_library(ctx);
        self.after_loading(ctx);
        self.follow_ghost_file(ctx);
    }

    /// Applies the startup options once the last of the files is there, or has been given up.
    #[cfg_attr(target_arch = "wasm32", expect(unused_variables))]
    pub fn after_loading(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.loader.is_busy()
            && self.desk.waiting.is_empty()
            && !self.desk.is_starting()
            && self.is_settled()
            && let Some(startup) = self.startup.take()
        {
            self.only_this_time(ctx, |app| app.apply_startup(&startup));
        }
    }

    /// Opens what has been loaded. The identity check reuses the SHA-1 the loader just computed (no second hash).
    fn open_file(&mut self, file: LoadedFile, timings: LoadTimings, number: u64) {
        say(&format!(
            "loaded a file of {} bytes: read {:.1} ms, sha-1 {:.1} ms",
            timings.size,
            timings.read.as_secs_f64() * 1e3,
            timings.hash.as_secs_f64() * 1e3
        ));
        if number < self.desk.asked_from {
            return say("left out a file: everything has been forgotten since");
        }
        self.last_load = Some(timings);
        match intake::sort(file) {
            Intake::Rom(rom) => self.add_game(*rom, number >= self.desk.by_hand_from),
            Intake::Save(save) => self.desk.waiting.push_back(Waiting {
                version: Version {
                    source: Some(rules::source(&save.name)),
                    save: Rc::new(save.save),
                    bytes: Rc::new(save.bytes),
                    sha1: save.sha1,
                },
                name: save.name,
                number,
                since: Instant::now(),
            }),
            Intake::Single(file) => {
                say("opened a single file of the game");
                let name = file.label().to_owned();
                self.show_file(Rc::new(file), &name);
            }
            Intake::Ghost(file) => self.desk.ghosts_waiting.push_back((*file, number)),
            Intake::Pack(pack) => self.desk.packs.push(*pack, number),
            Intake::Library(library) => self.desk.bundles.push_back((*library, number)),
            Intake::WrongGame(why) => self.warn(why, Some(Do::WhichFile)),
            Intake::Refused(why) => self.warn(why, None),
        }
    }

    // --- the library ----------------------------------------------------------------------------------------

    /// A window that nobody sees has no frames: what is on its way into the library goes on all the same.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn follow_unseen(&mut self, ctx: &egui::Context) {
        if self.desk.library.is_busy() || self.desk.built.waits() {
            self.poll_library(ctx);
        }
    }

    pub(super) fn poll_library(&mut self, ctx: &egui::Context) {
        while let Some(done) = self.desk.library.poll() {
            self.library_done(done);
            if std::mem::take(&mut self.desk.library.has_lost_all) {
                self.warn(HERE.all_gone().into(), None);
            }
            self.compare_notes();
            self.review_bin();
        }
        // Another window may have changed something while this one was not looked at. While the library is busy it is not asked, but right after that.
        let focus = ctx.input(|i| i.focused);
        let comes_back = focus && !self.desk.had_focus;
        let has_to_wait = comes_back && self.desk.library.is_busy();
        if comes_back && !has_to_wait {
            self.desk.library.load();
            self.desk.hunt.try_again();
        }
        self.desk.had_focus = focus && !has_to_wait;
        self.keep_added_game();
        self.take_ghosts();
        self.take_packs();
        self.take_bundles();
        self.save_exported(ctx);
        self.follow_finished(ctx);
        self.follow_tries(ctx);
        self.follow_ghosts(ctx);
        self.follow_packs();
        self.follow_tracks(ctx);
        self.follow_giving(ctx);
        self.follow_into_game(ctx);
        self.know_your_blocks();
        if !ctx.input(|i| i.pointer.any_down()) {
            self.keep_looks();
        }
        self.take_waiting(ctx);
        if let Some(item) = self.next_read() {
            self.desk.reading = item.kind == GAME;
            self.desk.library.read(&item);
        } else if let Some(item) = self.next_name() {
            self.desk.library.read(&item);
        } else {
            self.names_are_known();
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(answer) = self.desk.promised.take() {
            let yes = answer == Some(true);
            self.desk.promise = Some(if yes { Promise::Yes } else { Promise::No });
        }
    }

    /// What is to be read out of the library next. What is kept opens by itself, at the start and when another window has added or
    /// changed it: the game first, then the saves. A single file waits until it is wanted.
    fn next_read(&self) -> Option<Item> {
        let desk = &self.desk;
        if desk.library.is_busy() || !desk.can_keep() {
            return None;
        }
        let index = desk.library.index()?;
        let is_good = |i: &&Item| !desk.unread.contains_key(&i.id);
        let game = index.game().filter(is_good);
        if let Some(game) = game
            && desk.game.is_none()
            && !self.loader.is_busy()
        {
            return Some(game.clone());
        }
        let mut wanted = desk.wanted.iter();
        if let Some(item) = wanted.find_map(|(id, _)| index.item(id)) {
            return Some(item.clone());
        }
        let is_open = |i: &Item| {
            let is_it = |s: &OpenSave| {
                s.sha1 == i.file && s.kept.as_ref().is_some_and(|(id, _)| *id == i.id)
            };
            desk.saves.iter().any(is_it)
        };
        let mut saves = index.items.iter().filter(|i| i.kind == SAVE);
        let save = saves.find(|i| is_good(i) && !is_open(i)).cloned();
        save.or_else(|| self.next_track())
    }

    /// Whether everything that is kept is open, as far as it can be.
    pub fn is_settled(&self) -> bool {
        let desk = &self.desk;
        let is_adding = desk.importing.is_some() || !desk.bundles.is_empty();
        !desk.library.is_busy()
            && !is_adding
            && desk.ghosts_waiting.is_empty()
            && !desk.packs.is_waiting()
            && desk.exported.is_none()
            && self.next_read().is_none()
    }

    /// Brings the open saves in line with the list: what is kept, under which id and name, and in which order.
    fn compare_notes(&mut self) {
        let desk = &mut self.desk;
        let items: Vec<&Item> = match (desk.library.index(), desk.library.trouble()) {
            // Without the recycle bin: what is there is not kept.
            (Some(index), _) => index.kept().collect(),
            // A newer version's library: nothing here is part of it.
            (None, Some(_)) => Vec::new(),
            (None, None) => return,
        };
        let is_it = |i: &Item, kept: &(String, u64)| i.id == kept.0 && i.added == kept.1;
        let mut changed = false;
        let known: Vec<Option<usize>> = desk
            .saves
            .iter()
            .map(|s| {
                let kept = s.kept.as_ref()?;
                items.iter().position(|i| is_it(i, kept))
            })
            .collect();
        for (n, s) in desk.saves.iter_mut().enumerate() {
            // Or the same save, kept by another window.
            let at = known[n].or_else(|| {
                let same = |i: &&Item| i.kind == SAVE && i.file == s.sha1;
                let at = items.iter().position(same)?;
                (!known.contains(&Some(at))).then_some(at)
            });
            let item = at.map(|at| items[at]);
            let kept = item.map(|i| (i.id.clone(), i.added));
            if s.kept != kept {
                s.kept = kept;
                changed = true;
            }
            if let Some(item) = item
                && s.name != item.name
            {
                s.name.clone_from(&item.name);
                changed = true;
            }
            let call = match &s.kept {
                Some((id, _)) => id.clone(),
                None => format!("s{}x", s.id),
            };
            if s.call != call {
                s.call = call;
                changed = true;
            }
        }
        if let Some(single) = &mut desk.single
            && let Some(file) = &single.file
            && let Some(item) = items.iter().find(|i| i.file == file.sha1_hex())
        {
            single.name.clone_from(&item.name);
        }
        let given = desk.given;
        let place = |s: &OpenSave| {
            let kept = s.kept.as_ref();
            let at = kept.and_then(|k| items.iter().position(|i| is_it(i, k)));
            let at = at.unwrap_or(usize::MAX);
            (given != Some(s.id), at, s.id)
        };
        if !desk.saves.is_sorted_by_key(place) {
            desk.saves.sort_by_key(place);
            changed = true;
        }
        if changed {
            self.hand_over_saves(None);
        }
    }

    fn library_done(&mut self, done: Done) {
        if !matches!(done, Done::Silent) {
            // It does answer.
            self.desk.notices.retain(|n| n.text != HERE.silent());
        }
        match done {
            Done::Loaded(Ok((remade, before))) => {
                // Somebody has looked here again, or another window has made room.
                if !self.desk.built.was_own_load() {
                    self.desk.built.try_again();
                }
                let n = self.desk.library.index().map_or(0, |i| i.items.len());
                let there = match before {
                    Before::None => "there was none before".to_owned(),
                    Before::Lost => "it is empty, although something was stored here".into(),
                    Before::There => format!("{n} things"),
                };
                say(&format!("read the library: {there}"));
                self.desk.lost = before == Before::Lost;
                if remade {
                    let text = "The list of your library was damaged and has been made again. Only names may be missing.";
                    self.warn(text.into(), None);
                }
                self.look_at_failures(true);
            }
            Done::Loaded(Err(why)) => {
                self.desk.built.was_own_load();
                if why == Trouble::Newer {
                    self.library_trouble(why);
                } else {
                    // Said on the start page and in the library, where it matters.
                    say(&format!("the library cannot be read: {why:?}"));
                }
                self.look_at_failures(false);
            }
            Done::Read(item, bytes, _) if self.learns_of_a_drive(&item, &bytes) => {}
            Done::Read(item, bytes, _) if self.learns_of_a_block(&item, &bytes) => {}
            Done::Read(item, bytes, took) => {
                if item.kind == GAME {
                    self.desk.reading = false;
                }
                self.has_read(&item, bytes, took);
            }
            Done::Changed(edit, answer) => self.has_changed(edit, answer),
            Done::Chosen(Setting::Keep(_), Ok(())) => {
                self.desk.built.try_again();
                say("remembered whether to keep files");
            }
            Done::Chosen(Setting::Choices(c), Ok(())) => {
                self.desk.remembered.has_stored(&c, true);
            }
            // They count until the window is closed, and nobody has asked for more just now.
            Done::Chosen(Setting::Choices(c), Err(why)) => {
                say(&format!("settings cannot be stored: {why:?}"));
                self.desk.remembered.has_stored(&c, false);
            }
            Done::Chosen(Setting::Keep(_), Err(why)) => {
                say(&format!("the choice cannot be stored: {why:?}"));
                let text = "Your choice could not be stored. It counts until you leave.";
                self.warn(text.into(), None);
            }
            Done::Cleared(Err(why)) => self.not_forgotten(why),
            Done::Cleared(Ok(())) => self.start_anew(),
            Done::Exported(done) => self.has_exported(*done),
            Done::Silent => {
                self.desk.reading = false;
                self.desk.is_exporting = false;
                self.stop_importing(Trouble::Refused);
                for k in self.desk.keeping.values_mut() {
                    k.given_up = true;
                }
                // Newer versions are not to be lost with it.
                for (id, coming) in std::mem::take(&mut self.desk.coming) {
                    self.has_not_come(id, coming, Trouble::Refused);
                }
                self.look_at_failures(false);
                self.warn(HERE.silent().into(), None);
            }
        }
    }

    /// The storage answers again: ghosts and built tracks that it had no answer for can be read now. An older version files a track among the others.
    fn answers_again(&mut self) {
        let desk = &mut self.desk;
        let index = desk.library.index();
        let is_one = |id: &str| {
            let item = index.and_then(|i| i.item(id));
            item.is_some_and(|i| [GHOST, TRACK, OTHER].contains(&i.own_kind()))
        };
        let before = desk.unread.len();
        desk.unread
            .retain(|id, why| *why != Trouble::Busy || !is_one(id));
        if desk.unread.len() < before {
            desk.links.look_again();
        }
    }

    fn has_changed(&mut self, edit: Edit, answer: Answer<()>) {
        if answer.is_ok() {
            self.answers_again();
            if !matches!(edit, Edit::Tries(_)) {
                self.try_tries_again();
            }
        }
        if let (Edit::Move { .. } | Edit::Delete(_) | Edit::Forget { .. }, Ok(())) = (&edit, answer)
        {
            // There may be room now.
            self.desk.hunt.try_again();
        }
        // The list here may be an old one, or something has happened all the same.
        match (&edit, answer) {
            (Edit::Delete(_) | Edit::Forget { .. }, Ok(())) => self.desk.built.try_again(),
            (_, Ok(())) => {}
            (Edit::Delete(_) | Edit::Forget { .. }, Err(Trouble::Left)) => self.desk.library.load(),
            (
                Edit::Move { .. } | Edit::PutBack(_) | Edit::Delete(_) | Edit::Forget { .. },
                Err(why),
            ) => return self.has_failed(edit, why),
            // Nothing can be kept: that is said, and stays so until somebody comes back.
            (_, Err(Trouble::Refused | Trouble::Newer)) => {}
            (_, Err(_)) => self.desk.library.load(),
        }
        if let Edit::Keep(new) = &edit
            && self.import_goes_on(new, answer)
        {
            return;
        }
        if self.track_is_stored(&edit, answer) {
            return;
        }
        match (edit, answer) {
            // The next version of a block. What it was before is in the recycle bin, if a drive needs it.
            (Edit::Rewrite { new, .. } | Edit::Replace { new, .. }, Ok(()))
                if new.kind == BLOCK =>
            {
                say("stored the next version of a block");
            }
            (Edit::Rewrite { new, .. } | Edit::Replace { new, .. }, Err(why))
                if new.kind == BLOCK =>
            {
                self.has_not_kept(&new, why);
            }
            // Only tracks are.
            (Edit::Rewrite { .. }, _) => {}
            (Edit::Keep(new), Ok(())) => self.has_kept(&new),
            (Edit::Keep(new), Err(why)) => self.has_not_kept(&new, why),
            (Edit::Replace { id: item, new, .. }, answer) => {
                let coming = &mut self.desk.coming;
                let at = coming
                    .iter()
                    .position(|(_, c)| c.version().sha1 == new.file);
                let Some((id, c)) = at.map(|at| coming.remove(at)) else {
                    if answer.is_ok() {
                        self.has_come_late(&item, &new);
                    }
                    return;
                };
                match answer {
                    Ok(()) => self.has_come(id, c),
                    Err(why) => self.has_not_come(id, c, why),
                }
            }
            (Edit::Rename { .. }, Ok(())) => say("renamed something"),
            (Edit::Recognise { .. }, Ok(())) => say("found a block among the other files"),
            (Edit::RecognisePack { .. }, Ok(())) => say("found a training among the other files"),
            // The next time.
            (Edit::Recognise { .. } | Edit::RecognisePack { .. }, Err(_)) => {}
            (Edit::Place { .. }, Ok(())) => say("remembered which track a ghost is on"),
            (Edit::Look(looks), Ok(())) => self.has_kept_looks(&looks),
            (Edit::From { .. }, Ok(())) => say("remembered whose ghosts are"),
            // Then it can go when somebody makes room, as before: the bin has it.
            (Edit::Touch(_), _) => {}
            (Edit::From { .. }, Err(_)) => {
                let text = "Whose these ghosts are could not be stored just now.";
                self.warn(text.into(), None);
            }
            (Edit::Know(all), Ok(())) => {
                say("remembered what is in the files of drives");
                self.desk
                    .links
                    .are_known_better(all.iter().map(|k| k.0.as_str()));
            }
            // Not at once: the list is read again after it, and that would begin anew without end.
            (Edit::Know(_), Err(_)) => {
                let index = self.desk.library.index();
                let generation = index.map(|i| i.generation);
                self.desk.links.is_not_known(generation);
            }
            (Edit::Tries(new), answer) => self.has_written_tries(&new, answer),
            (Edit::Look(_), Err(_)) => self.has_not_kept_looks(),
            (Edit::Place { .. }, Err(_)) => {
                self.stop_watching();
                self.warn("Its track could not be remembered just now.".into(), None);
            }
            (Edit::Rename { .. }, Err(_)) => {
                self.warn("The new name could not be stored just now.".into(), None);
            }
            (Edit::Forget { id, .. }, Ok(())) => self.has_forgotten(&id),
            (Edit::Forget { id, .. }, Err(why)) => {
                self.desk.parting.retain(|(p, _)| *p != id);
                self.not_forgotten(why);
            }
            (Edit::Move { items, .. }, Ok(())) => self.has_moved(&items),
            (Edit::PutBack(items), Ok(())) => self.has_put_back(&items),
            (Edit::Delete(items), answer) => self.has_deleted(&items, answer.is_err()),
            // Said above.
            (Edit::Move { .. } | Edit::PutBack(_), Err(_)) => {}
        }
    }

    fn not_forgotten(&mut self, why: Trouble) {
        let text = HERE.not_done(1, why, "forgotten");
        self.warn(text.into_owned(), Some(Do::OpenLibrary));
    }

    fn has_read(&mut self, item: &Item, bytes: Answer<Vec<u8>>, took: Duration) {
        let wanted = &mut self.desk.wanted;
        let at = wanted.iter().position(|(id, _)| *id == item.id);
        let want = at.and_then(|at| wanted.remove(at)).map(|(_, w)| w);
        if item.own_kind() == TRACK && item.is_in_bin() {
            let bytes = bytes.ok();
            let layouts = self.layouts_in(bytes.as_deref());
            return self.desk.built.learn(item, bytes.as_deref(), layouts);
        }
        // Forgotten meanwhile, or replaced.
        let index = self.desk.library.index();
        if index.and_then(|i| i.item(&item.id)).map(|i| &i.file) != Some(&item.file) {
            return;
        }
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(why) => {
                if want == Some(Want::Share) {
                    self.read_to_share(&item.file, None);
                }
                return self.has_not_read(item, why);
            }
        };
        self.desk.unread.remove(&item.id);
        match (item.kind.as_str(), want) {
            (GAME, _) => self.game_out_of_library(item, bytes, took),
            (SAVE, _) => self.save_out_of_library(item, bytes),
            (TRACK, _) | (OTHER | BLOCK, None) => self.track_out_of_library(item, &bytes),
            (_, None) => {}
            (_, Some(Want::Share)) => self.read_to_share(&item.file, Some(bytes)),
            (GHOST, Some(want)) => self.ghost_out_of_library(item, bytes, want),
            (PACK, Some(Want::Save)) => {
                self.desk.leaves = Some((item.name.clone(), Kind::Pack, bytes));
            }
            (PACK, Some(_)) => self.pack_out_of_library(item, bytes),
            (BLOCK, Some(Want::Use)) => self.block_out_of_library(item, &bytes),
            (BLOCK, Some(Want::Change)) => self.go_on_with(item, &bytes),
            (_, Some(_)) => {
                // The store has compared the bytes with this hash.
                let file = LoadedFile::new(item.name.clone(), bytes, item.file.clone());
                say("opened a single file out of the library");
                self.show_file(Rc::new(file), &item.name);
            }
        }
    }

    fn ghost_out_of_library(&mut self, item: &Item, bytes: Vec<u8>, want: Want) {
        // The store has compared the bytes with this hash.
        let Some(file) = on_track::whole_ghost(&item.name, bytes) else {
            return self.has_not_read(item, Trouble::Damaged);
        };
        let is_one_go = best::is_in_one_go(&file.bytes);
        self.desk.links.going.insert(file.sha1.clone(), is_one_go);
        // Read once is enough, whatever for: what the list lacks of it comes with the next change.
        let known = file.facts.known();
        let before = self.desk.links.known.insert(file.sha1.clone(), known);
        if before.as_ref() != self.desk.links.known.get(&file.sha1) {
            self.desk.links.look_again();
        }
        let held = Held {
            file: Rc::new(file),
            name: item.name.clone(),
            on: item.on.clone(),
            look: item.look.clone(),
        };
        match want {
            Want::LetGo => {
                self.desk.refused.insert(item.file.clone());
                let leaving = Leaving::StayGhost(held);
                self.move_to_bin(vec![(item.clone(), leaving)], how::NOT_KEPT);
            }
            Want::Track => self.put_on_track(&held),
            Want::LayOut => self.lay_out(&held.file.bytes),
            Want::Save => {
                let bytes = held.file.bytes.to_vec();
                self.desk.leaves = Some((held.name.clone(), Kind::Ghost, bytes));
            }
            Want::Show | Want::Use | Want::Share | Want::Change => {}
        }
    }

    /// Only what has been read whole and is not what it was is called damaged. Everything else may be better the next time.
    fn has_not_read(&mut self, item: &Item, why: Trouble) {
        self.desk.unread.insert(item.id.clone(), why);
        self.desk.links.awaited.take_if(|w| w.block == item.id);
        let is_game = item.kind == GAME;
        if why == Trouble::Damaged {
            let (text, what) = if is_game {
                (
                    "Your game was damaged while it was stored. Forget it, or add it again.",
                    Do::ForgetGame,
                )
            } else {
                (
                    "Something in your library was damaged while it was stored. Delete it there, or add it again.",
                    Do::OpenLibrary,
                )
            };
            return self.warn(text.into(), Some(what));
        }
        let text = if is_game {
            "Your game couldn't be opened just now."
        } else {
            "Something in your library couldn't be opened just now."
        };
        self.warn(text.into(), Some(Do::TryAgain));
    }

    fn try_again(&mut self) {
        self.desk.unread.retain(|_, why| *why == Trouble::Damaged);
        self.desk.library.load();
    }

    fn game_out_of_library(&mut self, item: &Item, bytes: Vec<u8>, took: Duration) {
        // Added by hand meanwhile.
        if self.desk.game.is_some() {
            return;
        }
        let file = LoadedFile::new(rules::GAME_NAME.into(), bytes, item.file.clone());
        if let Ok(rom) = RomSource::try_new(file) {
            let ms = took.as_secs_f64() * 1e3;
            say(&format!("opened the game out of the library: {ms:.0} ms"));
            self.show_game(Rc::new(rom));
            self.desk.from_library = Some(took);
        } else {
            self.has_not_read(item, Trouble::Damaged);
        }
    }

    fn save_out_of_library(&mut self, item: &Item, bytes: Vec<u8>) {
        let Ok(save) = SaveFile::parse(&bytes) else {
            return self.has_not_read(item, Trouble::Damaged);
        };
        let version = Version {
            save: Rc::new(save),
            bytes: Rc::new(bytes),
            sha1: item.file.clone(),
            source: item.source.clone(),
        };
        let kept = (item.id.clone(), item.added);
        let open = self.desk.saves.iter_mut();
        let open = open
            .filter(|s| s.kept.as_ref() == Some(&kept))
            .find(|s| s.sha1 != item.file);
        if let Some(s) = open {
            set_version(s, &version);
            let id = s.id;
            self.drop_notices_of(id);
            let text = "Another window has added a newer version of your save.";
            self.tell(text.into(), None);
        } else {
            say("opened a save out of the library");
            self.push_save(item.name.clone(), &version, Some(kept));
        }
        self.hand_over_saves(None);
    }

    /// Everything has been forgotten: as for a new visitor.
    fn start_anew(&mut self) {
        // Before the game is closed: that stores what is not stored yet.
        self.forget_tracks();
        self.close_game();
        self.host.forget_drives();
        #[cfg(target_arch = "wasm32")]
        self.host.forget_left_tracks();
        self.forget_settings();
        let desk = &mut self.desk;
        desk.saves.clear();
        desk.waiting.clear();
        desk.closed.clear();
        desk.given = None;
        desk.arrived = None;
        desk.single = None;
        desk.unread.clear();
        desk.wanted.clear();
        desk.ghosts.clear();
        desk.links = Links::default();
        desk.built.forget();
        desk.give = give::Give::default();
        desk.into_game = None;
        desk.bin = Bin::default();
        desk.hunt = Hunt::default();
        desk.tries = Tries::default();
        desk.room = None;
        #[cfg(target_arch = "wasm32")]
        self.host.goes.forget();
        desk.ghosts_waiting.clear();
        desk.packs = packs::Packs::default();
        desk.bundles.clear();
        desk.importing = None;
        desk.export = None;
        desk.exported = None;
        desk.lost = false;
        desk.saver.forget();
        desk.leaves = None;
        desk.ghost_saver.forget();
        desk.parting.clear();
        desk.coming.clear();
        desk.renaming = None;
        desk.notices.clear();
        desk.keeping.clear();
        desk.added = None;
        desk.page = Page::Home;
        // Nor what is still being read.
        desk.asked_from = self.loader.next_number();
        self.last_load = None;
        let mut text =
            "Everything is forgotten. Your own files are still where they were.".to_owned();
        if self.films.is_busy() {
            text += " The video that is being saved goes on: you can cancel it at the bottom.";
        }
        self.tell(text, None);
    }

    /// Takes the name that has been typed.
    fn rename(&mut self, thing: &Thing) {
        let Some((_, typed)) = self.desk.renaming.take() else {
            return;
        };
        let desk = &mut self.desk;
        let index = desk.library.index();
        let (item, name) = match thing {
            Thing::Save(id) => {
                let name = rules::accepted(&typed, &desk.names_beside(Some(*id)));
                let kept = desk.save(*id).and_then(|s| s.kept.as_ref());
                (kept.and_then(|(id, _)| index?.item(id)), name)
            }
            Thing::Ghost(id) => {
                let others = desk.ghosts.iter().filter(|g| g.id != *id);
                let items = index.into_iter().flat_map(Index::kept);
                let taken: Vec<&str> = items
                    .filter(|i| i.kind != SAVE)
                    .map(|i| i.name.as_str())
                    .chain(others.map(|g| g.held.name.as_str()))
                    .collect();
                (None, rules::accepted(&typed, &taken))
            }
            Thing::Single | Thing::Stored(_) => {
                let item = match thing {
                    Thing::Stored(id) => index.and_then(|i| i.item(id)),
                    _ => desk.kept_single(),
                };
                let all = index.into_iter().flat_map(Index::kept);
                let others = all.filter(|i| Some(&i.id) != item.map(|i| &i.id) && i.kind != SAVE);
                let taken: Vec<&str> = others.map(|i| i.name.as_str()).collect();
                (item, rules::accepted(&typed, &taken))
            }
            Thing::Game | Thing::Pack(_) => return,
        };
        let Some(name) = name else { return };
        match (item, thing) {
            (Some(item), _) if item.name == name => {}
            (Some(item), _) => {
                let edit = Edit::Rename {
                    id: item.id.clone(),
                    file: item.file.clone(),
                    name,
                };
                desk.library.change(edit, None);
            }
            // Only open now: so is its name.
            (None, Thing::Save(id)) => {
                if let Some(s) = desk.saves.iter_mut().find(|s| s.id == *id) {
                    s.name = name;
                }
                self.hand_over_saves(None);
            }
            (None, Thing::Ghost(id)) => {
                if let Some(g) = desk.ghosts.iter_mut().find(|g| g.id == *id) {
                    g.held.name = name;
                }
            }
            (None, _) => {}
        }
    }

    fn show_first_view(&mut self) {
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, FIRST_VIEW);
        self.desk.page = Page::Views;
    }

    pub(super) fn act(&mut self, act: &Act, ctx: &egui::Context) {
        if self.asks_about_drives(act) {
            return;
        }
        match act {
            Act::Add => self.pick_file(ctx),
            Act::Show(Thing::Game) => self.show_first_view(),
            Act::Show(Thing::Save(id)) => self.show_save(*id),
            Act::Show(Thing::Single) => {
                self.desk.back = Page::Library;
                self.desk.page = Page::Single;
            }
            Act::Show(Thing::Stored(id)) => {
                let index = self.desk.library.index();
                let item = index.and_then(|i| i.item(id));
                match item.map(|i| (i.kind.as_str(), i.file.clone())) {
                    Some((GHOST, file)) => self.watch(&file),
                    Some((TRACK, _)) => self.show_track(id),
                    Some((PACK, file)) => self.show_stored_pack(id, &file),
                    _ => self.want(id.clone(), Want::Show),
                }
            }
            Act::Show(Thing::Ghost(id)) => {
                let ghost = self.desk.ghosts.iter().find(|g| g.id == *id);
                if let Some(file) = ghost.map(|g| g.held.file.sha1.clone()) {
                    self.watch(&file);
                }
            }
            Act::SaveFile(thing) => self.save_ghost(thing),
            Act::Change(id) => self.want(id.clone(), Want::Change),
            Act::UseBlock(id) => self.want(id.clone(), Want::Use),
            Act::Show(Thing::Pack(file)) => self.watch_pack(file),
            Act::Keep(thing) => self.keep_as_it_is(thing),
            Act::Remove(thing) => self.remove(thing),
            Act::Delete(thing) => self.ask_delete_thing(thing),
            Act::PutBack(items) => self.put_back(items.clone(), false),
            Act::AskDelete(items) => self.ask_delete(items),
            Act::OpenBin => self.desk.page = Page::Bin,
            Act::OpenLibrary => self.desk.page = Page::Library,
            Act::OpenPrograms => self.desk.page = Page::Ai,
            Act::MoreOfBin => self.show_more_of_bin(),
            Act::Close(Thing::Game) => self.close_game(),
            Act::Close(Thing::Save(id)) => self.close_save(*id),
            Act::Close(Thing::Ghost(id)) => self.close_ghost(*id),
            Act::Close(Thing::Pack(file)) => self.close_pack(file),
            Act::Close(_) => self.desk.single = None,
            Act::Rename(thing) => self.rename(thing),
            Act::TryAgain => self.try_again(),
            Act::Export(what) => self.export(*what),
            Act::ForgetEverything => {
                // Nothing may come in behind it. What is on its way is not open, and so is forgotten again.
                self.desk.importing = None;
                self.desk.bundles.clear();
                self.desk.library.clear();
            }
            Act::UsualSettings => self.usual_settings(),
            Act::AskToKeep => self.ask_to_keep(ctx),
            Act::OpenFolder => open_folder(),
            Act::Reload => reload(),
            Act::Install => crate::site::install(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn ask_to_keep(&mut self, ctx: &egui::Context) {
        let (answer, ctx) = (Rc::clone(&self.desk.promised), ctx.clone());
        wasm_bindgen_futures::spawn_local(async move {
            answer.set(Some(crate::library::web::ask_to_keep().await));
            ctx.request_repaint();
        });
    }

    /// A computer does not clear anything.
    #[cfg(not(target_arch = "wasm32"))]
    fn ask_to_keep(&mut self, _ctx: &egui::Context) {
        let promise = if HERE == Place::Computer {
            Promise::Yes
        } else {
            Promise::No
        };
        self.desk.promise = Some(promise);
    }

    // --- bars and pages -------------------------------------------------------------------------------------

    /// The bar with the library and the views, the line of a single file, and the messages.
    pub fn bars(&mut self, ui: &mut egui::Ui) {
        self.desk.since.get_or_insert_with(Instant::now);
        if self.desk.page == Page::Single && self.desk.single.is_none()
            || matches!(
                self.desk.page,
                Page::Library | Page::Bin | Page::Share | Page::IntoGame
            ) && self.desk.is_bare()
        {
            self.desk.page = Page::Home;
        }
        // What is in the library can be seen without a game.
        let needs_a_game = matches!(
            self.desk.page,
            Page::Tracks | Page::Replays | Page::Build | Page::Explore
        );
        if needs_a_game && self.desk.game.is_none() {
            self.desk.page = Page::Home;
        }
        self.follow_page();
        if !matches!(self.desk.page, Page::Library | Page::Replays | Page::Ai) {
            self.desk.renaming = None;
        }
        // At the start it comes with the game, or not at all.
        let is_first = matches!(self.desk.page, Page::Home | Page::Views);
        let starting = self.desk.is_starting() && is_first;
        if !self.desk.is_bare() && !starting {
            match phone::held(ui.ctx()) {
                phone::Held::No => {
                    egui::Panel::top("menu").show(ui, |ui| self.places_bar(ui));
                }
                phone::Held::Upright => {}
                phone::Held::Lying => {
                    let beside = egui::Panel::left("menu_beside").exact_size(BESIDE);
                    beside.resizable(false).show(ui, |ui| self.menu_beside(ui));
                }
            }
        }
        if !starting && !self.desk.is_bare() && self.has_places_below(ui.ctx()) {
            egui::Panel::bottom("places").show(ui, |ui| self.places_below(ui));
        }
        if self.has_head() && phone::held(ui.ctx()) != phone::Held::Lying {
            egui::Panel::top("head").show(ui, |ui| self.head(ui));
        }
        if self.desk.page == Page::Single {
            egui::Panel::top("single").show(ui, |ui| self.single_bar(ui));
        }
        let picture = crate::tracks::picture_place(ui.ctx());
        let picture = picture.filter(|_| self.is_at_tracks() && !self.is_at_the_race());
        // A film's line begins with a click and is there for minutes, so it has a place of its own.
        let is_over = picture.is_some() && !self.films.has_a_line();
        let has_status = self.has_a_status(ui.ctx());
        if has_status && !is_over {
            egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        }
        if self.is_at_the_race() {
            return self.over_the_race(ui);
        }
        let (first, view_first) = self.not_stored_comes_first(ui.ctx());
        let says = Says {
            notices: !self.desk.notices.is_empty() && !first,
            only_here: self.has_only_here() && !view_first,
            undone: self.has_undone_line(),
            status: has_status && is_over,
        };
        match picture {
            Some(room) => self.over_the_picture(ui.ctx(), room, says),
            None => self.over_the_page(ui, says),
        }
    }

    /// On a phone, where only one message has room: whether "not stored" comes before what the app has to tell, which is so unless that is a question or did not
    /// work; and whether it is the view that says it, below.
    fn not_stored_comes_first(&mut self, ctx: &egui::Context) -> (bool, bool) {
        if phone::held(ctx) == phone::Held::No {
            return (false, false);
        }
        let is_new = self.only_here_is_new();
        let mut all = self.desk.notices.iter();
        let is_urgent = all.any(|n| n.is_waited_for() || n.warn);
        let by_the_view = phone::is_wanted(ctx) && !is_new;
        (
            !is_urgent && (is_new || by_the_view),
            !is_urgent && by_the_view,
        )
    }

    /// How many pages lie one behind the other, each with its own "back".
    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn pages_deep(&self, page: Page) -> usize {
        let card = usize::from(page == Page::Library && self.desk.room.is_some());
        let mut deep = card;
        let mut now = page;
        // Never in a circle: a file that was opened over a view leads there, and that to its place.
        while let Some(to) = self.behind(now).filter(|_| deep < 8) {
            (now, deep) = (to, deep + 1);
        }
        deep
    }

    /// To where one came from. Whether there is such a page. `does`: do it.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn leaves_page(&mut self, does: bool) -> bool {
        // The card with what would go into the bin.
        if self.desk.page == Page::Library && self.desk.room.is_some() {
            if does {
                self.desk.room = None;
            }
            return true;
        }
        let Some(to) = self.leads_back() else {
            return false;
        };
        if does {
            self.desk.page = to;
        }
        true
    }

    /// A phone on its side has the places in a column beside the page, and with a track open the way back and what belongs to that.
    fn menu_beside(&mut self, ui: &mut egui::Ui) {
        let layout = egui::Layout::top_down_justified(egui::Align::Center);
        let area = egui::ScrollArea::vertical().id_salt("menu_beside");
        area.show(ui, |ui| {
            ui.with_layout(layout, |ui| {
                // The names of tracks need all of the width.
                ui.spacing_mut().button_padding.x = 6.0;
                if self.desk.page != Page::Views {
                    // One that lies behind a place, as the recycle bin.
                    if self.leads_back().is_some_and(|to| to != Page::Home) {
                        self.back_beside(ui);
                        ui.separator();
                    }
                    self.places_beside(ui);
                } else {
                    self.back_beside(ui);
                    if let Some(view) = self.mode.and_then(|i| self.source_views.get_mut(i)) {
                        ui.separator();
                        view.beside(ui);
                    }
                }
                // At the end: it comes by itself.
                self.news(ui);
            })
        });
    }

    /// Somebody drives, and sees it.
    fn is_at_the_race(&self) -> bool {
        self.is_at_tracks() && self.host.shell().session().state().drive.is_on()
    }

    /// **Nothing that comes by itself changes the size of the picture while somebody drives.** So messages lie over it, and those that can wait come as soon as
    /// the car stands still: at a pause, or behind the finish.
    pub fn over_the_race(&mut self, ui: &mut egui::Ui) {
        let stands = {
            let shell = self.host.shell();
            let session = shell.session();
            let wheel = session.state().drive.wheel();
            wheel.is_some_and(|w| w.has_begun() && !w.is_running())
        };
        // Above the clock: at the top are the times at the checkpoints, and at the finish. Under a card only what somebody has to answer is worth a place.
        let free = crate::tracks::free_place(ui.ctx());
        let (stands, room) = match free {
            Some(room) => (stands, room),
            None => (false, ui.available_rect_before_wrap()),
        };
        let (first, _) = self.not_stored_comes_first(ui.ctx());
        let any = self
            .desk
            .notices
            .iter()
            .any(|n| stands || n.is_waited_for());
        let only_here = self.has_only_here() && free.is_some();
        let any = any && !(first && only_here);
        if !any && !only_here {
            return;
        }
        egui::Area::new(crate::tracks::over_the_race())
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(room.left_bottom() + egui::vec2(8.0, 0.0))
            .constrain_to(room)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((room.width() - 40.0).max(120.0));
                    if crate::touch::is_used(ui.ctx()) {
                        ui.spacing_mut().interact_size.y = crate::touch::SMALL;
                    }
                    if any {
                        self.notice_bar(ui, Stack::Race(!stands), !stands);
                    }
                    if only_here && !phone::has_said(ui.ctx()) {
                        self.only_here_bar(ui, stands, false);
                    }
                    // It has come up under the fingers of whoever still drives.
                    if crate::touch::waits_for_fingers(ui.ctx(), "over_the_race") {
                        crate::widgets::cover(ui);
                    }
                });
            });
    }

    /// **Nothing that comes or goes by itself moves what somebody is about to press.** So messages lie over the picture of a track.
    fn over_the_picture(&mut self, ctx: &egui::Context, room: egui::Rect, says: Says) {
        self.desk.room_below = 0.0;
        if says == Says::default() {
            return;
        }
        let id = egui::Id::unique("over_the_picture");
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(room.left_top() + egui::vec2(8.0, 8.0))
            .show(ctx, |ui| {
                self.all_messages(ui, id, room.width(), Stack::Down, says);
            });
    }

    /// On all other pages they lie over the lower edge. Those that stay have room of their own there, below the page: its last lines can be reached all the
    /// same, and nothing above them moves.
    fn over_the_page(&mut self, ui: &mut egui::Ui, says: Says) {
        if says == Says::default() {
            self.desk.room_below = 0.0;
            return;
        }
        let room = ui.available_rect_before_wrap();
        if self.desk.room_below > 0.0 {
            egui::Panel::bottom("room_for_messages")
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(self.desk.room_below.min(room.height() * 0.5))
                .show(ui, |_| {});
        }
        let id = egui::Id::unique("over_the_page");
        let stays = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(room.left_bottom() + egui::vec2(8.0, -8.0))
            .show(ui.ctx(), |ui| {
                self.all_messages(ui, id, room.width(), Stack::Up, says)
            });
        let high = stays.inner.map_or(0.0, |h| (h + 16.0).ceil());
        if (high - self.desk.room_below).abs() > 0.5 {
            self.desk.room_below = high;
            ui.ctx().request_repaint();
        }
    }

    /// How high those are that stay.
    fn all_messages(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        wide: f32,
        stack: Stack,
        says: Says,
    ) -> Option<f32> {
        let ctx = ui.ctx().clone();
        let there = ctx.memory(|m| m.area_rect(id));
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let held = pointer.is_some_and(|p| there.is_some_and(|r| r.contains(p)));
        let frame = egui::Frame::popup(ui.style());
        let below = frame.total_margin().bottom;
        let shown = frame.show(ui, |ui| {
            ui.set_max_width((wide - 40.0).clamp(120.0, 640.0));
            let mut stays_from = None;
            if says.notices {
                stays_from = self.notice_bar(ui, stack, held);
            }
            let from = ui.cursor().top();
            if says.only_here && !phone::has_said(&ctx) {
                stays_from.get_or_insert(from);
                self.only_here_bar(ui, true, stack == Stack::Down);
                phone::says(&ctx);
            }
            if says.undone && !phone::has_said(&ctx) {
                stays_from.get_or_insert(from);
                self.undone_line(ui);
            }
            if says.status {
                self.status_bar(ui);
            }
            if crate::touch::waits_for_fingers(&ctx, "messages") {
                crate::widgets::cover(ui);
            }
            stays_from.map(|from| ui.min_rect().bottom() - from)
        });
        shown.inner.map(|high| high + below)
    }

    pub(super) fn add_button(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.loader.is_busy();
        let least = egui::vec2(phone::at_least(ui, 0.0), 0.0);
        let add = ui.add_enabled(enabled, egui::Button::new("+ Add file").min_size(least));
        add.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Add a file"));
        let hover = "Add a file: your game, a save or a ghost of it, a single model or script, a track from a friend, an exported library. Or drop it anywhere.";
        if add.on_hover_text(hover).clicked() {
            self.pick_file(ui.ctx());
        }
    }

    fn single_bar(&mut self, ui: &mut egui::Ui) {
        let back = self.name_behind();
        let Some(single) = &self.desk.single else {
            return;
        };
        let is_kept = self.desk.kept_single().is_some();
        let can_keep = single.file.is_some() && !is_kept && self.desk.can_keep();
        let can_keep = can_keep && !matches!(single.kind, SingleKind::Glb | SingleKind::Track);
        let changing = self.desk.library.is_changing();
        let (leave, keep) = ui
            .horizontal_wrapped(|ui| {
                let leave = super::places::back_button(ui, &back);
                ui.strong(&single.name);
                let what = match single.kind {
                    SingleKind::Model => "model",
                    SingleKind::Script => "script",
                    SingleKind::Glb => "3D model",
                    SingleKind::Block => "block",
                    SingleKind::Track => "track",
                };
                let kept = if is_kept { " · stored" } else { "" };
                ui.weak(format!("a single {what}{kept}"));
                let button = egui::Button::new("Keep it");
                let keep = can_keep && ui.add_enabled(!changing, button).clicked();
                (leave, keep)
            })
            .inner;
        if leave {
            self.desk.page = self.desk.back;
        }
        if keep {
            self.keep(&Thing::Single);
        }
    }

    /// Tells the views and tabs that are not shown.
    pub fn hide_others(&mut self) {
        // Behind another page, no view is shown.
        let shown = if self.desk.page == Page::Views {
            self.mode
        } else {
            Some(usize::MAX)
        };
        for v in viewers::others(&mut self.source_views, shown) {
            v.hide();
        }
        if let Some(files) = &mut self.files {
            files.hide_others(shown.is_none());
        }
        if let Some(single) = &mut self.desk.single {
            single.files.hide_others(self.desk.page == Page::Single);
        }
    }

    /// What fills the window between the bars.
    pub fn page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut act = None;
        match self.desk.page {
            Page::Single => {
                if let Some(single) = &mut self.desk.single {
                    single.files.ui(ui);
                }
            }
            Page::Library => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.library_page(ui)).inner;
            }
            Page::Share => {
                let page = egui::CentralPanel::default();
                page.show(ui, |ui| self.share_page(ui));
            }
            Page::IntoGame => {
                let page = egui::CentralPanel::default();
                page.show(ui, |ui| self.real_game_page(ui));
            }
            Page::Bin => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.bin_page(ui)).inner;
            }
            Page::Views | Page::Home if self.desk.game.is_none() => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.start_page(ui)).inner;
            }
            Page::Home => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.home_page(ui)).inner;
            }
            Page::Tracks => {
                let page = egui::CentralPanel::default();
                page.show(ui, |ui| self.tracks_page(ui));
            }
            Page::Explore => {
                let page = egui::CentralPanel::default();
                page.show(ui, |ui| self.explore_page(ui));
            }
            Page::Settings => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.settings_page(ui)).inner;
            }
            Page::More => {
                let page = egui::CentralPanel::default();
                page.show(ui, |ui| self.more_page(ui));
            }
            Page::Replays => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.replays_page(ui)).inner;
            }
            Page::Build => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.build_page(ui)).inner;
            }
            Page::Ai => {
                let page = egui::CentralPanel::default();
                act = page.show(ui, |ui| self.ai_page(ui)).inner;
            }
            Page::Views => match self.mode.and_then(|i| self.source_views.get_mut(i)) {
                Some(view) => {
                    egui::CentralPanel::default().show(ui, |ui| view.ui(ui));
                }
                None => {
                    if let Some(files) = &mut self.files {
                        files.ui(ui);
                    }
                }
            },
        }
        self.follow_the_way_out(&ctx);
        // What the views have asked for.
        let asked = self.source_views.iter_mut().find_map(|v| v.save_request());
        if asked == Some(SaveRequest::Open) && !self.loader.is_busy() {
            act = Some(Act::Add);
        }
        if let Some(act) = act {
            self.act(&act, &ctx);
            ctx.request_repaint();
        }
    }

    fn library_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        self.room_card(ui);
        // What is typed is not part of what is shown beside it.
        let mut renaming = self.desk.renaming.take();
        let mut confirm = self.desk.confirm;
        let mut keep = self.desk.library.keeps();
        let mut export = self.desk.export;
        let desk = &self.desk;
        let index = desk.library.index();
        let items = || index.into_iter().flat_map(|i| &i.items);
        let state = |item: Option<&Item>| match item.map(|i| desk.unread.get(&i.id)) {
            None => State::Open,
            Some(None) => State::Kept,
            Some(Some(Trouble::Damaged)) => State::Damaged,
            Some(Some(_)) => State::Unread,
        };
        let open_state = |file: &str| match desk.library.binned_with(file) {
            Some(_) => State::Binned,
            None => State::Open,
        };
        let kept_game = desk.kept_game();
        let game = (desk.game.is_some() || kept_game.is_some()).then(|| pages::Row {
            thing: Thing::Game,
            name: rules::GAME_NAME,
            what: rules::size(tmds_core::rom::SUPPORTED_SIZE as u64),
            state: state(kept_game),
            can_show: desk.game.is_some(),
            can_rename: false,
            is_ghost: false,
        });
        let open = desk.saves.iter().map(|s| {
            let n = s.save.used_slots().count();
            let kept = s.kept.as_ref();
            pages::Row {
                thing: Thing::Save(s.id),
                name: &s.name,
                what: format!("{n} track{}", if n == 1 { "" } else { "s" }),
                state: match kept.and_then(|(id, _)| index?.item(id)) {
                    None => open_state(&s.sha1),
                    kept => state(kept),
                },
                // Without the game there is nothing to show them with.
                can_show: desk.game.is_some(),
                can_rename: true,
                is_ghost: false,
            }
        });
        let is_open = |i: &&Item| {
            let is_it = |s: &OpenSave| s.kept.as_ref().is_some_and(|(id, _)| *id == i.id);
            desk.saves.iter().any(is_it)
        };
        let stored = |i: &'_ Item, what: &str| {
            let thing = Thing::Stored(i.id.clone());
            let what = format!("{what} · {}", rules::size(i.len));
            (thing, what, state(Some(i)))
        };
        let shut = items().filter(|i| i.kind == SAVE && !is_open(i));
        let saves = open.chain(shut.map(|i| {
            let (thing, what, state) = stored(i, "Save");
            pages::Row {
                thing,
                name: &i.name,
                what,
                state,
                can_show: false,
                can_rename: false,
                is_ghost: false,
            }
        }));
        let single = desk.single.as_ref().map(|s| {
            let kept = desk.kept_single();
            pages::Row {
                thing: Thing::Single,
                name: &s.name,
                what: format!("{} · {}", s.kind.word(), rules::size(s.len)),
                state: match s.kind {
                    SingleKind::Glb | SingleKind::Track => State::Loose,
                    _ => state(kept),
                },
                can_show: true,
                can_rename: kept.is_some(),
                is_ghost: false,
            }
        });
        let shown = desk.kept_single().map(|i| &i.id);
        let singles = items().filter(|i| Some(&i.id) != shown);
        // The name that somebody has given a track is only known where it is open, and nowhere on the list.
        let names: HashMap<&str, std::sync::Arc<str>> = {
            let session = self.host.shell().session();
            let doc = &session.state().doc;
            let tracks = items().filter(|i| i.kind == TRACK);
            let name = |i: &'_ Item| Some(doc.built(desk.built.number_of(&i.id)?)?.name.clone());
            tracks
                .filter_map(|i| Some((i.id.as_str(), name(i)?)))
                .collect()
        };
        // Of which puzzle a track is a solution.
        let solved: HashMap<&str, String> = {
            let session = self.host.shell().session();
            let building = &session.state().building;
            let tracks = items().filter(|i| i.kind == TRACK);
            let of = |i: &'_ Item| building.record(desk.built.number_of(&i.id)?)?.solves();
            let of = |i: &Item| Some(format!("Solution of {}", race_name(&of(i)?)));
            tracks
                .filter_map(|i| Some((i.id.as_str(), of(i)?)))
                .collect()
        };
        let singles = singles.filter_map(|i| {
            let kind = match i.kind.as_str() {
                TRACK => {
                    let what = solved.get(i.id.as_str());
                    let what = what.map_or("Track that you have built", String::as_str);
                    let (thing, what, state) = stored(i, what);
                    return Some(pages::Row {
                        thing,
                        name: names.get(i.id.as_str()).map_or(i.name.as_str(), |n| &**n),
                        what,
                        state,
                        can_show: desk.game.is_some(),
                        can_rename: false,
                        is_ghost: false,
                    });
                }
                MODEL => "Model",
                SCRIPT => "Script",
                BLOCK => "Block",
                OTHER => "File",
                _ => return None,
            };
            let (thing, what, state) = stored(i, kind);
            Some(pages::Row {
                thing,
                name: &i.name,
                what,
                state,
                can_show: i.kind != OTHER,
                can_rename: true,
                is_ghost: false,
            })
        });
        let row = |thing, name, file: &str, what, state| pages::Row {
            thing,
            name,
            what,
            state,
            can_show: desk.game.is_some() && !self.places(file, None).is_empty(),
            can_rename: true,
            is_ghost: true,
        };
        let open = desk.ghosts.iter().map(|g| {
            let Held { file, name, on, .. } = &g.held;
            let len = file.bytes.len() as u64;
            let what = self.ghost_text(&file.sha1, Some(&file.facts), on.as_deref(), len);
            row(
                Thing::Ghost(g.id),
                name.as_str(),
                &file.sha1,
                what,
                open_state(&file.sha1),
            )
        });
        // The newest first, and before them all that are not stored.
        let kept = items().filter(|i| i.kind == GHOST);
        let ghosts = kept
            .map(|i| {
                let thing = Thing::Stored(i.id.clone());
                let what = self.ghost_text(&i.file, i.ghost.as_ref(), i.on.as_deref(), i.len);
                row(thing, i.name.as_str(), &i.file, what, state(Some(i)))
            })
            .chain(open)
            .rev();
        let known = [GAME, SAVE, GHOST, MODEL, SCRIPT, OTHER, TRACK, BLOCK, PACK];
        let mut page = pages::Shown {
            place: HERE,
            game,
            saves: saves.collect(),
            ghosts: ghosts.collect(),
            packs: self.pack_rows(),
            singles: single.into_iter().chain(singles).collect(),
            kept: index.map(|i| Index::len_of(i.items.iter())),
            bin: desk.library.bin().filter(|b| !b.all.is_empty()),
            left: index.is_some_and(|i| !i.gone.is_empty()),
            blocks: self.blocks_to_export(&[]),
            choices: desk.library.has_choices(),
            own_settings: self.has_own_settings(),
            others: items()
                .filter(|i| !i.is_in_bin() && !known.contains(&i.kind.as_str()))
                .count(),
            trouble: desk.library.trouble(),
            busy: self.loader.is_busy(),
            changing: desk.library.is_changing(),
            loading: desk.library.is_busy(),
            promise: desk.promise,
            confirm: &mut confirm,
            keep: &mut keep,
            export: &mut export,
            exporting: desk.is_exporting || desk.saver.is_busy(),
            renaming: &mut renaming,
            install: crate::site::now(ui.ctx()).install,
        };
        let act = pages::library(ui, &mut page);
        self.desk.export = export;
        (self.desk.renaming, self.desk.confirm) = (renaming, confirm);
        self.choose(keep);
        act
    }

    fn start_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        // Files of the command line are on their way.
        #[cfg(not(target_arch = "wasm32"))]
        let given = self.startup.is_some() && self.loader.is_busy();
        #[cfg(target_arch = "wasm32")]
        let given = false;
        if given || self.desk.is_starting() {
            // Not the start page: it would flash up before the game.
            let waited = self.desk.since.map_or(Duration::ZERO, |s| s.elapsed());
            let is_known = self.desk.library.index().is_some();
            let text = match (given, is_known, waited > SAY_AGAIN_AFTER) {
                (true, ..) => "Opening your file…",
                (_, true, false) => "Opening your game…",
                (_, true, true) => "Your game is still being opened. This takes longer than usual…",
                (_, false, false) => "Looking for the files you have stored…",
                (_, false, true) => {
                    "Still looking for the files you have stored. This takes longer than usual…"
                }
            };
            let next = if waited > SAY_AFTER {
                ui.centered_and_justified(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap())
                });
                SAY_AGAIN_AFTER
            } else {
                SAY_AFTER
            };
            let next = next.saturating_sub(waited).max(LOOK_EVERY);
            ui.ctx().request_repaint_after(next);
            return None;
        }
        let kept = self.desk.library.index().into_iter().flat_map(|i| &i.items);
        let save_waits = !self.desk.saves.is_empty() || kept.into_iter().any(|i| i.kind == SAVE);
        let mut keep = self.desk.library.keeps();
        let mut start = pages::Start {
            place: HERE,
            save_waits,
            trouble: self.desk.library.trouble(),
            unread: self.desk.library.is_unread(),
            busy: self.loader.is_busy(),
            keep: &mut keep,
            lost: self.desk.lost,
            gone: &mut self.desk.gone,
            install: crate::site::now(ui.ctx()).install,
        };
        let act = pages::start(ui, &mut start);
        self.choose(keep);
        act
    }

    /// Once ever, if the page can be installed. Not with the box unticked: nothing would remember that it has been said.
    pub(super) fn offer_to_install(&mut self, ctx: &egui::Context) {
        if !self.desk.library.keeps() {
            return;
        }
        let (text, what) = match crate::site::now(ctx).install {
            Install::Offered => (
                "More room for driving: the toolkit can have an icon of its own on this device, and opens without the browser's bars then.",
                Do::Install,
            ),
            // How it is done, and what has to be known before, is there.
            Install::ByHand => (
                "More room for driving: the toolkit can be on your Home Screen, and opens without the browser's bars then. Its library begins empty there. The page \
                 Library says how to take yours along.",
                Do::OpenLibrary,
            ),
            Install::No | Install::OwnLibrary => return,
        };
        if self.desk.remembered.is_first(INSTALL_TOLD) {
            self.tell(text.into(), Some(what));
        }
    }

    /// The box as it is now.
    fn choose(&mut self, keep: bool) {
        if keep != self.desk.library.keeps() {
            self.desk.library.choose(keep);
        }
    }
}

pub(super) fn reload() {
    #[cfg(target_arch = "wasm32")]
    crate::library::web::reload_page();
}

/// Shows the library's folder in the system's own window for files.
fn open_folder() {
    #[cfg(not(any(target_arch = "wasm32", test)))]
    if let Some(place) = crate::library::folder::place().filter(|p| p.is_dir()) {
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if std::process::Command::new(program)
            .arg(place)
            .spawn()
            .is_err()
        {
            say("the folder cannot be shown");
        }
    }
}
