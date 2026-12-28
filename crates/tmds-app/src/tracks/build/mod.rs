//! The track builder (`docs/studio/track-builder.md`): a mode of the Tracks view, with the same picture. The track itself is the session's; which block is
//! in the hand, where the camera is and what the list shows are this window's.
//!
//! [`hand`] works out where a block would stand, [`names`] what it is called, [`words`] what is said. [`bars`] has the buttons above and the line below,
//! [`list`] the blocks, and [`place`] the picture. [`trial`] is the test drive, and
//! [`shown`] a track that is only looked at, with its ghosts, and what leads from there into the builder and back. [`solving`] is all that a puzzle has of its own.

#![forbid(clippy::disallowed_methods)]

mod bars;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod builder_tests;
mod gaps;
mod hand;
mod heard;
mod list;
mod names;
mod place;
mod shown;
mod solving;
mod trial;
mod words;
mod yours;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui;
use tmds_core::blocks::BlockFile;
use tmds_core::build::{
    Block, Carried, Cells, Crowd, End, Fits, Layout, Offer, OwnKey, Puzzle, WORTH_A_WORD, fullest,
};
use tmds_core::custom::Missing;
use tmds_core::pieces::Environment;
use tmds_core::strings::Language;
use tmds_core::tracks::{GameMemory, TrackSource};
use tmds_session::build::{BlockAt, BlockKit, BuiltTrack, TrackKept};
use tmds_session::{BuildClose, BuildNew, BuildOpen, BuildRemove, EnvironmentName};

pub use self::bars::DRIVE;
use self::gaps::Gaps;
use self::hand::{Hand, Seen, What, around, next_end, next_hand};
use self::heard::Cue;
use self::list::Shows;
use self::names::{Group, Named, has_direction, is_plain};
use self::place::{Marks, SeenFor, Staged};
use self::solving::Solves;
pub(super) use self::trial::BACK;
use self::trial::Trial;
use self::words::{Help, Learnt};
use self::yours::{Swap, Yours};
use super::{DataState, TracksView};
use crate::blocks::icons::Icons;
use crate::keys::BuilderKey;
use crate::model_view::camera::Orbit;
use crate::stays::Stays;
use crate::widgets::Widgets;

/// After a block was put down, the hand takes no other for so many seconds: a double click puts one.
const PAUSE: f64 = 0.35;

/// What of the builder is this window's.
#[derive(Default)]
pub struct Builder {
    /// The track in it.
    work: Option<Work>,
    /// What was open before, to go back to.
    came_from: Option<TrackSource>,
    /// The track that somebody has gone out of last, as long as no other one was opened since: they go on with it.
    pub(in crate::tracks) just_built: Option<u32>,
    /// The track that somebody has left for another one, until the session knows.
    left: Option<u32>,
    icons: Option<Icons>,
    /// The blocks' names, and for which environment and language they are.
    names: Vec<Named>,
    names_for: Option<(Environment, Language)>,
    /// Why nobody knows what goes with what.
    broken: [Option<String>; 3],
    /// The place from which it was opened, by its name: the way out leads there, and not to the track that was open before.
    behind: Option<String>,
    /// Somebody has just gone out that way.
    is_left: bool,
    /// How wide it is: whoever has begun here has not seen the track itself yet, whose view would know it.
    room: f32,
    /// The id of the track that is in it, or was in it when the app was closed. Empty: none.
    last: String,
    /// That one is from another time and still to be opened, as soon as the library has brought it.
    opens_last: bool,
    /// The camera stays where it is, instead of following the road.
    stands_still: bool,
    learnt: Learnt,
    shows: Shows,
    /// The blocks of one's own, and the way into their editor and back.
    yours: Yours,
    /// Another name that is being typed.
    typed: Option<String>,
    /// The time of the last frame, and when a picture was clicked on.
    now: f64,
    picked_at: f64,
    /// Somebody wants to drive on it, as soon as this frame is over.
    wants_trial: bool,
    /// The menu's button for [`Act::FromHere`] was pressed.
    wants_from_here: bool,
    /// On which block it begins then, if not at the start, and in which direction somebody looks at it.
    from: Option<(Block, [f32; 2])>,
    /// Or to race on it.
    wants_race: Cell<bool>,
    /// The track that was opened as a race last: of two that are laid out alike it is this one.
    raced: Option<u32>,
    trial: Option<Trial>,
    /// Somebody has steered in one: the line with the keys is not needed any more.
    has_steered: bool,
    #[cfg(test)]
    heard: Vec<Cue>,
}

impl Builder {
    /// Whether a track is being built now.
    pub(in crate::tracks) fn is_open(&self) -> bool {
        self.work.is_some()
    }

    /// The id of the track that was in it when the app was closed, as long as that is still to be opened.
    pub(in crate::tracks) fn last_one(&self) -> Option<&str> {
        self.opens_last.then_some(self.last.as_str())
    }

    /// Whether the way out leads to another page.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in crate::tracks) fn leads_out(&self) -> bool {
        self.behind.is_some()
    }

    /// A track is in it, and none was open before.
    pub(in crate::tracks) fn is_first(&self) -> bool {
        self.work.is_some() && self.came_from.is_none()
    }

    pub(in crate::tracks) fn set_behind(&mut self, place: Option<&str>) {
        if self.behind.as_deref() != place {
            self.behind = place.map(str::to_owned);
        }
    }

    pub(in crate::tracks) fn has_been_left(&mut self) -> bool {
        std::mem::take(&mut self.is_left)
    }

    /// A block of the track that somebody wants to have in their library.
    pub(in crate::tracks) fn block_to_keep(&mut self) -> Option<std::rc::Rc<BlockFile>> {
        self.yours.keeps.take()
    }

    /// Something else has had the picture meanwhile: it has to be made again.
    pub(in crate::tracks) fn shows_again(&mut self) {
        if let Some(w) = &mut self.work {
            (w.staged, w.marks, w.has_edges) = (None, None, false);
        }
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub(in crate::tracks) fn is_solving(&self) -> bool {
        self.work.as_ref().is_some_and(|w| w.solves.is_some())
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub(in crate::tracks) fn moves_a_block(&self) -> bool {
        self.work.as_ref().is_some_and(|w| w.moved().is_some())
    }
}

/// The track in the builder, and what somebody is doing with it.
struct Work {
    number: u32,
    kit: Arc<BlockKit>,
    track: Arc<BuiltTrack>,
    /// It is to solve a puzzle.
    solves: Option<Solves>,
    /// It is known what goes with what.
    is_known: bool,
    cells: Option<Cells>,
    ends: Vec<End>,
    end: Option<End>,
    /// The road that was just built leads out of the building area here.
    dead_end: Option<End>,
    offers: Vec<Offer>,
    missing: Vec<Missing>,
    /// How much memory the original game has left for it, and of which state that is known.
    memory: Option<GameMemory>,
    memory_of: Option<Layout>,
    /// How large the game's files are for which that was asked.
    sizes: RefCell<HashMap<String, usize>>,
    /// The place where the most blocks are close together, if it is worth a word; and whose somebody has looked at already.
    crowd: Option<Crowd>,
    crowd_seen: Option<[u8; 3]>,
    /// Where a block of the other game is missing, if it was made out of one.
    gaps: Gaps,
    /// The person has just taken it away from there, or moved it: perhaps out of the road.
    left_from: Option<Block>,
    /// With the next change the road goes on from the end that is nearest to here, with something in the hand.
    goes_on_at: Option<[f32; 3]>,
    hand: Option<Hand>,
    /// It is empty because no road was open any more, and not because somebody wants it so.
    was_emptied: bool,
    /// What was in the hand for each block that was put down in this visit: undo gives it back.
    hands: Vec<(Block, Hand)>,
    /// The blocks that were put down last, each once, the latest first.
    used: Vec<What>,
    /// Those of one's own that were in the hand or on the track in this visit: the track does not have each of them now.
    known: Vec<Arc<Carried>>,
    /// Where blocks got another look in this visit: the hand goes along, also with undo and redo.
    swaps: Vec<Swap>,
    /// The height at which it stands freely.
    row: u8,
    /// The column under the pointer, or the one that was tapped.
    over: Option<[i32; 2]>,
    /// How far the middle of a block that is being moved is from there.
    held_at: [i32; 2],
    /// What is shown of the hand, and for what that was worked out.
    seen: Option<Seen>,
    seen_for: Option<SeenFor>,
    /// Another number with every change of the track.
    changes: u64,
    /// Where the mouse is.
    pointer: Option<egui::Pos2>,
    /// The block was turned where the road goes on, and stands there although it doesn't: a full round leads back to the road.
    goes_round: bool,
    /// A block that stands there and is chosen.
    chosen: Option<Block>,
    /// The block that was just put down, and whether it goes on from the end.
    put: Option<(Block, bool)>,
    put_at: f64,
    /// Where the mouse was then. As long as it rests there, the hand stays with the road, which has gone on from under it.
    rests_at: Option<egui::Pos2>,
    /// The road goes on somewhere else: perhaps out of sight.
    went_on: bool,
    orbit: Orbit,
    /// How it was turned before it looked from above.
    turned: Option<(f32, f32)>,
    /// Where the camera glides to.
    glides_to: Option<[f32; 3]>,
    /// All of it is to be in view as soon as it is known what lies over the picture.
    shows_all: bool,
    staged: Option<Staged>,
    marks: Option<Marks>,
    /// The edges around the blocks of its puzzle are drawn.
    has_edges: bool,
    /// Something to say until the next change.
    said: Option<String>,
    /// What the person has just asked for, to be heard once the track is another one.
    does: Option<Cue>,
    /// Whether there was something to redo.
    could_redo: bool,
    /// Keys that are still down from the test drive do nothing here before they are up.
    drove: bool,
    /// Where the car left the road in the last test drive, or where that could not go on, and in words what was there. Until the next change.
    left_at: Option<([f32; 3], &'static str)>,
}

/// What somebody wants, from a key or a button. It is done once the widgets of this frame are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Puts the block down.
    Put,
    Turn {
        back: bool,
    },
    Height(i32),
    TakeAway,
    /// Takes the chosen block into the hand.
    PickUp,
    /// What was picked up is where it was: instead of an undo.
    LetGo,
    Nothing,
    NextEnd,
    FromAbove,
    ShowAll,
    Pick(What),
    /// Why it can't be done.
    Say(&'static str),
    /// The chosen block goes into the block editor.
    Change,
    /// All of its kind become as the chosen one is.
    Everywhere,
    /// Whether the newer one is to be used here.
    Newer(bool),
    Help(Help),
    /// The next place where a block is missing.
    NextGap,
    /// This one stays open.
    LeaveGap,
    /// All that were left open count again.
    CountGapsAgain,
    /// The nearest block goes there, or wherever one of its kind is missing.
    CloseGaps {
        only_here: bool,
    },
    TestDrive,
    /// A test drive from the chosen block, or from the one in the middle of the picture.
    FromHere,
}

impl From<BuilderKey> for Act {
    fn from(k: BuilderKey) -> Self {
        match k {
            BuilderKey::Turn { back } => Self::Turn { back },
            BuilderKey::Higher => Self::Height(1),
            BuilderKey::Lower => Self::Height(-1),
            BuilderKey::TakeAway => Self::TakeAway,
            BuilderKey::Nothing => Self::Nothing,
            BuilderKey::NextEnd => Self::NextEnd,
            BuilderKey::FromAbove => Self::FromAbove,
            BuilderKey::ShowAll => Self::ShowAll,
            BuilderKey::Put => Self::Put,
            BuilderKey::TestDrive => Self::TestDrive,
            BuilderKey::FromHere => Self::FromHere,
            BuilderKey::LetGo => Self::LetGo,
        }
    }
}

impl Work {
    fn new(
        number: u32,
        kit: Arc<BlockKit>,
        track: Arc<BuiltTrack>,
        puzzle: Option<Arc<Puzzle>>,
    ) -> Self {
        let mut w = Self {
            number,
            kit,
            track: Arc::clone(&track),
            solves: puzzle.map(Solves::new),
            is_known: false,
            cells: None,
            ends: Vec::new(),
            end: None,
            dead_end: None,
            offers: Vec::new(),
            missing: Vec::new(),
            memory: None,
            memory_of: None,
            sizes: RefCell::default(),
            crowd: None,
            crowd_seen: None,
            gaps: Gaps::default(),
            left_from: None,
            goes_on_at: None,
            hand: None,
            was_emptied: false,
            hands: Vec::new(),
            used: Vec::new(),
            known: Vec::new(),
            swaps: Vec::new(),
            row: 0,
            over: None,
            held_at: [0, 0],
            seen: None,
            seen_for: None,
            changes: 0,
            pointer: None,
            goes_round: false,
            chosen: None,
            put: None,
            put_at: f64::NEG_INFINITY,
            rests_at: None,
            went_on: false,
            orbit: Orbit::default(),
            turned: None,
            glides_to: None,
            shows_all: false,
            staged: None,
            marks: None,
            has_edges: false,
            said: None,
            does: None,
            could_redo: false,
            drove: false,
            left_at: None,
        };
        w.take_track(track);
        // The first block that fits is in the hand at once. Whoever opens a track that has all it needs wants to look at it, and perhaps to change something.
        // A puzzle lacks nothing but its road.
        let has_gaps = !w.missing.is_empty() || w.solves.is_some() && !w.ends.is_empty();
        w.hand = w.next_hand(None).filter(|_| has_gaps);
        w.orbit = w.first_view();
        w
    }

    fn env(&self) -> Environment {
        self.track.layout.environment()
    }

    fn catalog(&self) -> &tmds_core::pieces::EnvCatalog {
        self.kit.library().catalog.env(self.env())
    }

    /// The track is another one than it was: by a click, by undo, or by somebody else.
    fn take_track(&mut self, track: Arc<BuiltTrack>) {
        self.changes += 1;
        if self.cells.is_some() && track.layout == self.track.layout {
            // Another name, or other laps: that is nothing to the hand.
            self.track = track;
            self.missing = self.what_is_missing();
            self.put = None;
            return;
        }
        let was_whole = self.cells.is_some() && self.ends.is_empty() && self.missing.is_empty();
        self.goes_round = false;
        self.left_at = None;
        self.swap_in_the_hand(&track.layout);
        self.track = track;
        let kit = Arc::clone(&self.kit);
        let l = &self.track.layout;
        self.cells = kit.rules().cells(l).ok();
        if let Some(s) = &mut self.solves {
            s.count(&kit, &self.track);
        }
        self.missing = self.what_is_missing();
        let crowd = self.cells.as_ref().and_then(|c| fullest(l, c));
        self.crowd = crowd.filter(|c| c.places.len() >= WORTH_A_WORD);
        self.is_known = kit.fits(l.environment()).is_some();
        self.see_gaps();
        let l = &self.track.layout;
        let old_ends = std::mem::replace(&mut self.ends, kit.ends(l).unwrap_or_default());
        // Also if it has become a hill meanwhile, or is none any more.
        let all = || l.blocks().map(|(_, b)| b);
        let same = |c: Block| all().find(|b| b.plain() == c.plain());
        self.chosen = self
            .chosen
            .and_then(|c| all().find(|b| *b == c).or_else(|| same(c)));
        let put = self.put.take();
        let put = put.filter(|(p, _)| l.blocks().any(|(_, b)| b == *p));
        let ends = &self.ends;
        let has_own = |p: Block| {
            let own = |e: &End| l.get(e.place) == Some(p);
            ends.iter().any(own)
        };
        let goes_on_at = self.goes_on_at.take();
        // Where the road has been opened. The ends of what was moved are none of it.
        let opened = self.left_from.take().and_then(|b| {
            let is_new = |e: &&End| find(&old_ends, e).is_none();
            let is_its = |e: &&End| l.get(e.place).is_some_and(|b| Some(b) == self.chosen);
            let new = ends.iter().filter(|e| is_new(e) && !is_its(e));
            let new: Vec<End> = new.copied().collect();
            let at = [0, 1, 2].map(|i| f32::from(b.cell[i]) * [32.0, 8.0, 32.0][i]);
            nearest(&new, at)
        });
        let end = match (put, self.end) {
            _ if opened.is_some() => opened,
            (None, _) if goes_on_at.is_some() => goes_on_at.and_then(|at| nearest(ends, at)),
            // A tree beside the road is no reason to go on elsewhere.
            (Some((p, false)), Some(old)) if !has_own(p) => find(ends, &old),
            (Some((p, _)), old) => next_end(ends, l, p, old.as_ref()),
            (None, Some(old)) => find(ends, &old).or_else(|| nearest(ends, old.at())),
            (None, None) => {
                let last = l.blocks().last().map(|(_, b)| b);
                let last = || last.and_then(|b| next_end(ends, l, b, None));
                self.first_end(ends).or_else(last)
            }
        };
        let mut dead = kit.dead_ends(l).into_iter();
        self.dead_end = match (put, self.dead_end) {
            (Some((p, _)), _) if !has_own(p) => dead.find(|e| l.get(e.place) == Some(p)),
            (None, Some(old)) => dead.find(|e| *e == old),
            _ => None,
        };
        // A track may have been built like that elsewhere, or been opened so.
        if ends.is_empty() && !self.missing.is_empty() {
            self.dead_end = self.dead_end.or_else(|| kit.dead_ends(l).pop());
        }
        // Undone: what was in the hand for that block is there again, unless somebody has taken another one since.
        let is_there = |b: Block| l.blocks().any(|(_, x)| x == b);
        let mut given_back = None;
        while put.is_none() && self.hands.last().is_some_and(|(b, _)| !is_there(*b)) {
            given_back = self.hands.pop().map(|(_, h)| h);
        }
        // Somebody else has taken away what is being moved.
        let mut hand = self.hand.filter(|h| h.from.is_none_or(is_there));
        if given_back.is_some()
            && !hand.is_some_and(|h| h.is_picked)
            && (hand.is_some() || self.was_emptied)
        {
            hand = given_back;
        }
        self.went_on = put.is_some() && end != self.end;
        self.choose_end(end);
        // Wherever that was meant to be: the next one goes on from the road.
        if put.is_some() {
            self.over = None;
        }
        // Whoever puts down several trees wants another one of the same kind.
        let again =
            put.is_some_and(|(p, snaps)| !snaps && !has_own_end(&self.ends, &self.track, p));
        let next = self.next_hand(hand);
        let is_left = hand.is_some_and(|h| h.from.is_some() || self.has_more_of(h.id));
        self.hand = match hand {
            // The last one of a puzzle's blocks of that kind was just put down.
            Some(_) if !is_left => next,
            Some(h) if h.from.is_some() || again && h.is_picked => Some(h),
            // Only what is put down brings another block into the hand.
            // What somebody has picked stays, also where no road is open.
            Some(h) if put.is_none() && (h.is_picked || next.is_none() && end.is_some()) => {
                Some(Hand {
                    way: 0,
                    is_free: false,
                    ..h
                })
            }
            Some(_) => next,
            None if goes_on_at.is_some() || self.was_emptied => next,
            None => None,
        };
        self.was_emptied = self.hand.is_none() && (hand.is_some() || self.was_emptied);
        let is_open = put.is_some() && was_whole && !self.ends.is_empty();
        if is_open || opened.is_some() && self.missing.is_empty() {
            self.said = Some(words::OPEN_AGAIN.to_owned());
        }
    }

    fn what_is_missing(&self) -> Vec<Missing> {
        match self.solves {
            // Its start, its finish and its checkpoints stand there already, and some have no checkpoint.
            Some(_) => Vec::new(),
            None => self.kit.missing(&self.track),
        }
    }

    /// The person's own block is where the road goes on, or goes on somewhere else.
    fn has_put(&mut self, block: Block, hand: Hand) {
        self.hands.push((block, hand));
        self.used.retain(|what| *what != What::of(block));
        self.used.insert(0, What::of(block));
        self.used.truncate(4);
    }

    /// Goes on at this end, or at none.
    fn choose_end(&mut self, end: Option<End>) {
        self.end = end;
        let layout = &self.track.layout;
        let offers = end.and_then(|e| self.kit.offers_in(self.puzzle(), layout, &e));
        self.offers = offers.unwrap_or_default();
        if self.moved().is_none() {
            self.row = end.map_or(0, |e| e.cell[1]);
        }
        self.changes += 1;
        self.hand = self.next_hand(self.hand);
    }

    fn next_hand(&self, now: Option<Hand>) -> Option<Hand> {
        // One that is being moved is no choice for the end of the road.
        if now.is_some_and(|h| h.from.is_some()) {
            return now;
        }
        let cat = self.catalog();
        next_hand(now, &self.offers, cat, |id| is_plain(cat, id))
    }

    /// Takes a block that stands there into the hand, as it stands.
    ///
    /// `column`: the one under the pointer, if that is what has picked it up. It is held there from then on, however tall or wide it is.
    fn pick_up(&mut self, b: Block, column: Option<[i32; 2]>) {
        if self.is_given(b) {
            self.said = Some(words::GIVEN.to_owned());
            return;
        }
        let over = middle(&self.kit, self.env(), b);
        self.held_at = column.map_or([0, 0], |c| [over[0] - c[0], over[1] - c[1]]);
        self.hand = Some(Hand::picked_up(b));
        self.over = Some(over);
        self.row = b.cell[1];
        // It stays where it is until the mouse moves.
        self.rests_at = self.pointer;
        (self.chosen, self.said) = (None, None);
        (self.goes_round, self.was_emptied) = (false, false);
    }

    /// A block of one's own that the track has, or that was in the hand.
    fn carried(&self, key: OwnKey) -> Option<Arc<Carried>> {
        let known = || self.known.iter().find(|o| o.key() == key);
        self.track.layout.carried(key).or_else(known).cloned()
    }

    /// The block that is being moved, as it stands in the track.
    fn moved(&self) -> Option<Block> {
        self.hand.and_then(|h| h.from)
    }

    /// The hand lets go of it, and it is where it was.
    fn let_go(&mut self) {
        if let Some(b) = self.moved() {
            (self.hand, self.chosen, self.said) = (None, Some(b), None);
        }
    }

    /// The track as it is seen: without the block that is being moved.
    fn without_the_moved(&self) -> Layout {
        let mut l = self.track.layout.clone();
        if let Some(place) = self.moved().and_then(|b| hand::place_of(&l, b)) {
            l.take(place);
        }
        l
    }

    /// The end after the chosen one.
    fn next_end(&mut self) {
        if self.moved().is_some() {
            // It goes on from none.
            return;
        }
        let at = self
            .end
            .and_then(|e| self.ends.iter().position(|x| *x == e));
        let next = at.map_or(0, |i| (i + 1) % self.ends.len().max(1));
        if let Some(e) = self.ends.get(next).copied() {
            self.choose_end(Some(e));
            self.glides_to = Some(e.at());
        }
    }

    /// The turns that a block has where the road goes on: first those that go on, by the number of their way, then the others. What looks the same is
    /// there once.
    fn round(&self, h: &Hand) -> Vec<(Option<usize>, Block)> {
        let (env, cat) = (self.env(), self.catalog());
        let is_alike = |a: Block, b: Block| {
            // A hill can be steeper on one side.
            let can_be = h.own.is_none() && !has_direction(cat, h.id);
            a == b || can_be && self.kit.is_alike(env, a, b)
        };
        let ways = self.offers.iter().find(|o| o.id == h.id);
        let mut all: Vec<(Option<usize>, Block)> = Vec::new();
        for (i, b) in ways.iter().flat_map(|o| &o.ways).enumerate() {
            if !all.iter().any(|(_, a)| is_alike(*a, *b)) {
                all.push((Some(i), *b));
            }
        }
        let Some((_, first)) = all.first().copied() else {
            return all;
        };
        let at = middle(&self.kit, env, first);
        for turn in 1..4 {
            let turned = Hand {
                turn: (first.turn + turn) % 4,
                ..*h
            };
            let there = around(&self.kit, &self.track.layout, &turned, at, first.cell[1]);
            let is_new = |b: &Block| {
                !all.iter()
                    .any(|(_, a)| a.turn == b.turn || is_alike(*a, *b))
            };
            if let Some(b) = there.filter(is_new) {
                all.push((None, b));
            }
        }
        all
    }

    /// Another turn. At the end of a road a full round leads back to where it goes on.
    fn turn(&mut self, back: bool) {
        let (Some(h), Some(seen)) = (self.hand, &self.seen) else {
            return;
        };
        // The places are those of the game's block.
        let (now, snaps) = (seen.block.plain(), seen.snaps);
        let mut new = Hand {
            is_picked: true,
            ..h
        };
        if snaps || self.goes_round {
            let all = self.round(&h);
            let at = all.iter().position(|(_, b)| *b == now).unwrap_or(0);
            let step = if back { all.len().max(1) - 1 } else { 1 };
            let Some((way, block)) = all.get((at + step) % all.len().max(1)).copied() else {
                return;
            };
            self.goes_round = way.is_none();
            self.rests_at = self.pointer;
            match way {
                Some(way) => {
                    (new.way, new.is_free) = (way, false);
                    self.over = None;
                }
                None => {
                    (new.turn, new.is_free) = (block.turn, true);
                    self.over = Some(middle(&self.kit, self.env(), block));
                    self.row = block.cell[1];
                }
            }
            self.hand = Some(new);
            return;
        }
        // Freely: the next one that looks different.
        let (env, over) = (self.env(), middle(&self.kit, self.env(), now));
        let turns = (1..4).map(|k| (now.turn + if back { 4 - k } else { k }) % 4);
        let can_be_alike = h.own.is_none() && !has_direction(self.catalog(), h.id);
        let mut turns = turns.filter(|turn| {
            let turned = Hand { turn: *turn, ..h };
            let b = around(&self.kit, &self.track.layout, &turned, over, now.cell[1]);
            b.is_none_or(|b| !(can_be_alike && self.kit.is_alike(env, now, b)))
        });
        if let Some(turn) = turns.next() {
            (new.turn, new.is_turned) = (turn, true);
        }
        self.hand = Some(new);
    }

    fn raise(&mut self, by: i32) {
        let env = self.env();
        let (Some(h), Some(seen)) = (&mut self.hand, &self.seen) else {
            return;
        };
        let Ok((low, high)) = self.kit.rules().rows(env, h.id) else {
            return;
        };
        let now = i32::from(seen.block.cell[1]);
        // It rises where it is, and follows the mouse only when that moves.
        self.over = Some(middle(&self.kit, env, seen.block));
        self.rests_at = self.pointer;
        self.goes_round = false;
        h.turn = seen.block.turn;
        let row = (now + by).clamp(low.into(), high.into());
        // One that the game has put lower than its editor does would rise by going down.
        if row == now || (row > now) != (by > 0) {
            // The one moment in which that has to be said.
            self.said = Some(match (by > 0, high) {
                (true, 0) => "This block only stands on the ground.".into(),
                (true, _) => "This block can't stand any higher.".into(),
                (false, _) if low > 0 && now > 0 => {
                    "This block only stands above the ground.".into()
                }
                (false, _) => "It stands on the ground already.".into(),
            });
            return;
        }
        self.said = None;
        self.row = row as u8;
        (h.is_free, h.is_picked) = (true, true);
    }

    /// Somebody has clicked on a picture: takes the block into the hand. The one that they have there goes back; one that has come there by itself is theirs
    /// from now on.
    fn pick(&mut self, what: impl Into<What>) {
        let what = what.into();
        let id = what.id;
        if !self.has_more_of(id) {
            self.said = Some(words::USED_UP.to_owned());
            return;
        }
        // That was about another one.
        self.said
            .take_if(|s| [words::USED_UP, words::GIVEN].contains(&s.as_str()));
        // One that is being moved is where it was, also if this is of the same kind.
        self.hand = self.hand.filter(|h| h.from.is_none());
        self.chosen = None;
        self.was_emptied = false;
        match &mut self.hand {
            Some(h) if h.what() == what && !h.is_theirs => {
                (h.is_picked, h.is_theirs) = (true, true);
                return;
            }
            Some(h) if h.what() == what => self.hand = None,
            _ => {
                self.hand = Some(Hand {
                    own: what.own,
                    is_theirs: true,
                    ..Hand::new(id, true)
                });
            }
        }
        self.goes_round = false;
        // One that does not go on from the end needs a place to be seen at.
        let fits = self.offers.iter().any(|o| o.id == id);
        if fits {
            // Nor where somebody has tapped for another one.
            self.over = None;
        } else if self.over.is_none() {
            let t = self.orbit.target;
            self.over = Some([0, 2].map(|i| (t[i] / 32.0).round().clamp(0.0, 19.0) as i32));
        }
    }
}

/// The same end among others.
fn find(ends: &[End], e: &End) -> Option<End> {
    let mut all = ends.iter();
    all.find(|n| (n.cell, n.side) == (e.cell, e.side)).copied()
}

fn has_own_end(ends: &[End], track: &BuiltTrack, b: Block) -> bool {
    ends.iter().any(|e| track.layout.get(e.place) == Some(b))
}

fn nearest(ends: &[End], [x, y, z]: [f32; 3]) -> Option<End> {
    let away = |e: &End| {
        let p = e.at();
        (p[0] - x).powi(2) + (p[1] - y).powi(2) + (p[2] - z).powi(2)
    };
    let near = |a: &&End, b: &&End| away(a).total_cmp(&away(b));
    ends.iter().min_by(near).copied()
}

/// The column in the middle of a block.
fn middle(kit: &BlockKit, env: Environment, b: Block) -> [i32; 2] {
    let cells = kit.rules().footprint(env, b).unwrap_or_default();
    let [w, d] = [0, 2].map(|i| {
        let all = || cells.iter().map(|c| i32::from(c[i]));
        all().max().unwrap_or(0) - all().min().unwrap_or(0) + 1
    });
    // As `hand::around` finds the cell of a column.
    let [x, _, z] = b.cell.map(i32::from);
    [x - w / 2, z + (d - 1) / 2]
}

impl Builder {
    pub fn choices(&mut self, s: &mut Stays<'_>) {
        let mut follows = !self.stands_still;
        s.flag("tracks.build_follow", &mut follows, true);
        self.stands_still = !follows;
        let is_id =
            |w: &str| w.is_empty() || w.len() == 16 && w.bytes().all(|b| b.is_ascii_hexdigit());
        s.word("tracks.built", &mut self.last, "", is_id);
        self.opens_last |= s.takes("tracks.built") && !self.last.is_empty();
        let l = &mut self.learnt;
        s.flag("tracks.build_knows_put", &mut l.put, false);
        s.flag("tracks.build_knows_turn", &mut l.turn, false);
        s.flag("tracks.build_knows_height", &mut l.height, false);
        s.flag("tracks.build_knows_look", &mut l.look, false);
        s.flag("tracks.build_knows_nothing", &mut l.nothing, false);
    }
}

impl TracksView {
    /// The button of a new track in this environment.
    /// Whether it was pressed.
    pub(super) fn new_track_button(&self, ui: &mut egui::Ui, text: &str, env: Environment) -> bool {
        let hover = format!(
            "A new {} track, out of the game's own blocks. It begins with a start.",
            env.name()
        );
        let studio = &self.playback.studio;
        let button = egui::Button::new(text);
        let is_pressed = Widgets::new(ui, studio).button_here(button, &hover);
        if is_pressed {
            studio.send(BuildNew {
                open: true,
                ..BuildNew::of(EnvironmentName::from(env))
            });
        }
        is_pressed
    }

    /// The tracks that are built here, above those of the saves. Whether one was opened, or a new one begun.
    /// `on_a_page`: with room for the way into the real game.
    pub(super) fn built_list(&self, ui: &mut egui::Ui, on_a_page: bool) -> bool {
        let mut is_opened = false;
        ui.add_space(6.0);
        ui.strong("Built here");
        ui.horizontal_wrapped(|ui| {
            ui.label("New track:");
            for env in Environment::ALL {
                is_opened |= self.new_track_button(ui, env.name(), env);
            }
        });
        let are_stored = self.playback.state().building.are_stored();
        let all: Vec<(u32, String, String, bool)> = {
            let s = self.playback.state();
            let line = |(n, t): (u32, &Arc<BuiltTrack>)| {
                let record = s.building.record(n);
                if record.is_some_and(|r| r.solves().is_some()) {
                    // It is listed below its puzzle.
                    return None;
                }
                let env = t.layout.environment().name();
                let mut small = format!("{env} · {}", words::blocks(t.layout.len()));
                let kept = record.map(tmds_session::build::Record::kept);
                if kept == Some(TrackKept::Open) {
                    small.push_str(" · not stored");
                }
                Some((n, t.name.to_string(), small, t.layout.is_empty()))
            };
            s.doc.all_built().filter_map(line).collect()
        };
        if all.is_empty() {
            ui.weak(match are_stored {
                true => "None yet. A track that you build is stored here by itself.",
                false => "None yet. Nothing is stored just now: a track goes with this window.",
            });
        }
        let shown = self.shown_built();
        for (number, name, small, is_empty) in all {
            let mut tile = |ui: &mut egui::Ui, wide: f32| {
                let row = egui::Layout::top_down_justified(egui::Align::LEFT);
                ui.allocate_ui_with_layout(egui::vec2(wide, 0.0), row, |ui| {
                    let mut w = Widgets::new(ui, &self.playback.studio);
                    let text = list::two_lines(w.ui, &name, &small);
                    let button = egui::Button::selectable(shown == Some(number), text);
                    if w.button_here(button, "Build on it, or drive on it") {
                        self.playback.studio.send(open(number));
                        is_opened = true;
                    }
                });
            };
            if !on_a_page {
                let wide = ui.available_width();
                tile(ui, wide);
                continue;
            }
            ui.horizontal(|ui| {
                let wide = (ui.available_width() - 150.0).max(80.0);
                tile(ui, wide);
                let w = &mut Widgets::new(ui, &self.playback.studio);
                w.enabled = !is_empty;
                let hover = "Into a copy of your save, for an emulator or your DS";
                if w.button_here(egui::Button::new(crate::app::INTO_THE_GAME), hover) {
                    w.studio().wish(tmds_session::Wish::TrackIntoGame(number));
                }
            });
        }
        ui.add_space(6.0);
        is_opened
    }

    /// The left half of the page *Build*. Whether a track was opened: in the builder, or `false` to be looked at.
    pub(super) fn your_tracks_part(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        if !self.has_tracks() {
            return None;
        }
        self.make_rows();
        let is_built = self.built_list(ui, true);
        ui.separator();
        ui.add_space(6.0);
        ui.strong("Built in the game");
        let is_shown = self.own_list(ui);
        if is_shown {
            // As from every other list.
            self.leave_the_builder_for_another();
        }
        (is_built || is_shown).then_some(is_built)
    }

    /// Works out what goes with what, for the environment of the track in the builder first. A few hundredths of a second for each, once.
    pub(in crate::tracks) fn work_out_fits(&mut self) {
        let (DataState::Ready(data), Some(rom)) = (&self.state, &self.rom) else {
            return;
        };
        let wanted = {
            let s = self.playback.state();
            let Some(kit) = s.building.kit().cloned() else {
                return;
            };
            let env = |n: u32| s.doc.built(n).map(|t| t.layout.environment());
            // Where the roads of a changed block end is known from the same.
            let block = s.building.blocks.open().and_then(|n| s.doc.own_block(n));
            let block = block.map(|b| b.base.environment);
            let open = block.or(s.building.open().and_then(env));
            let all = s.doc.all_built().map(|(_, t)| t.layout.environment());
            let broken = &self.builder.broken;
            let is_new = |e: &Environment| broken[e.index()].is_none() && kit.fits(*e).is_none();
            let found = open.into_iter().chain(all).find(is_new);
            found.map(|e| (kit, e))
        };
        let Some((kit, env)) = wanted else { return };
        let fits = rom
            .with_views(|_, vfs| Fits::from_game(&data.library, vfs, env))
            .and_then(|f| f.map_err(|e| e.to_string()));
        match fits {
            Ok(f) => kit.set_fits(f),
            Err(e) => self.builder.broken[env.index()] = Some(e),
        }
    }

    /// Takes the track that the session has in the builder. Whether there is one.
    fn follow_the_builder(&mut self) -> bool {
        self.work_out_fits();
        let found = {
            let s = self.playback.state();
            let kit = s.building.kit().cloned();
            let track = s.building.open().and_then(|n| {
                let track = s.doc.built(n)?;
                Some((n, Arc::clone(track)))
            });
            kit.zip(track)
        };
        let still = found.as_ref().map(|(_, (n, _))| *n);
        if self.builder.left.is_some() && still == self.builder.left {
            return false;
        }
        self.builder.left = None;
        let Some((kit, (number, track))) = found else {
            if let Some(w) = self.builder.work.take() {
                self.leave_the_builder(w.solves.is_some());
                self.builder.just_built = (!w.track.layout.is_empty()).then_some(w.number);
                self.builder.is_left = self.builder.behind.is_some();
            }
            return false;
        };
        let is_same = |w: &Work| w.number == number && Arc::ptr_eq(&w.kit, &kit);
        if !self.builder.work.as_ref().is_some_and(is_same) {
            if self.builder.work.is_none() {
                self.builder.came_from = self.selected.take();
                self.opened = None;
                self.open_error = None;
                self.screen.picture.set_track(None);
                // No race goes on behind it.
                self.open_ghosts();
                self.sound.hide();
            }
            let id = self.playback.state().building.id_of(number);
            self.builder.last = id.unwrap_or_default();
            self.builder.opens_last = false;
            self.builder.typed = None;
            self.builder.shows = Shows::default();
            let puzzle = {
                let s = self.playback.state();
                let record = s.building.record(number);
                let puzzle = record.and_then(|r| kit.puzzle_of(r).ok().flatten());
                puzzle.map(Arc::clone)
            };
            let mut work = Work::new(number, kit, track, puzzle);
            work.shows_all = work.missing.is_empty();
            let gaps = {
                let s = self.playback.state();
                let record = s.building.record(number);
                record.map_or_else(Vec::new, tmds_session::build::Record::gaps)
            };
            work.take_gaps(gaps);
            let is_untouched = {
                let s = self.playback.state();
                let record = s.building.record(number);
                record.is_some_and(|r| r.is_like_the_games(&work.kit, &work.track))
            };
            if is_untouched {
                // Those of the game are as they are.
                work.crowd_seen = work.crowd.as_ref().map(|c| c.cell);
            }
            self.builder.work = Some(work);
            self.screen.render_needed = true;
            return true;
        }
        let also = self.playback.studio.take_also_undone();
        let can_redo = self.playback.state().building.can_redo();
        let Some(w) = &mut self.builder.work else {
            return false;
        };
        let could_redo = std::mem::replace(&mut w.could_redo, can_redo);
        let mut heard = None;
        if !Arc::ptr_eq(&w.track, &track) {
            let does = w.does.take();
            // Undone, or done again. What a program builds is silent.
            let does = does.or((could_redo || can_redo).then_some(Cue::Place));
            let does = does.filter(|_| w.track.layout != track.layout);
            heard = does;
            w.said = also.as_ref().map(words::also_undone);
            w.take_track(track);
            self.screen.render_needed = true;
        }
        if let Some(cue) = heard {
            self.cue(cue);
        }
        true
    }

    /// Whoever has closed the app while building goes on there. The library brings the tracks a moment after the game.
    pub(super) fn open_the_last_built(&mut self) {
        if !self.builder.opens_last {
            return;
        }
        let (number, plays) = {
            let s = self.playback.state();
            let plays = s.stage.transport.playing || s.drive.is_on();
            (s.building.with_id(&self.builder.last), plays)
        };
        if plays {
            return self.open_no_last_built();
        }
        if let Some(number) = number {
            self.builder.opens_last = false;
            self.playback.studio.send(open(number));
        }
    }

    /// Somebody has begun something else meanwhile.
    pub(super) fn open_no_last_built(&mut self) {
        if std::mem::take(&mut self.builder.opens_last) {
            self.builder.last.clear();
        }
    }

    /// Another track is opened from elsewhere, as by *Watch* in the library: nobody builds any more, nor drives there. What was built is stored as always.
    pub(super) fn leave_the_builder_for_another(&mut self) {
        self.leave_the_shaper_for_another();
        let Some(w) = self.builder.work.take() else {
            return;
        };
        self.builder.left = Some(w.number);
        self.builder.last.clear();
        (self.builder.trial, self.builder.came_from) = (None, None);
        self.builder.icons = None;
        self.builder.yours.close();
        self.nobody_builds_heard();
        self.playback.studio.send(BuildClose {});
    }

    /// From Home, on with what was built last.
    pub(in crate::tracks) fn build_on_the_last(&mut self) {
        if let Some(number) = self.builder.just_built.take()
            && self.builder.work.is_none()
        {
            self.playback.studio.send(open(number));
        }
    }

    /// Back to what was there before.
    fn leave_the_builder(&mut self, solved: bool) {
        self.nobody_builds_heard();
        self.builder.last.clear();
        self.screen.picture.close();
        self.builder.icons = None;
        self.builder.yours.close();
        // A solution is on the list below its puzzle.
        self.own.listed = !solved;
        self.view_id = None;
        // Where the list has the window to itself, it is what one goes back to. A puzzle itself has the way to go on with it.
        // Whoever goes out to another page goes back to neither.
        let room = if self.width > 0.0 {
            self.width
        } else {
            self.builder.room
        };
        let is_alone = room < crate::viewers::Panels::ONE;
        if is_alone && self.builder.behind.is_none() {
            self.panels = Some(crate::viewers::Panels {
                list: !solved,
                info: false,
            });
        }
        if let Some(before) = self.builder.came_from.take() {
            self.open(before);
            self.reveal = true;
        }
        self.screen.render_needed = true;
    }

    /// The whole view while a track is in the builder. Whether one is.
    pub(super) fn builder_ui(&mut self, ui: &mut egui::Ui) -> bool {
        self.end_test_drive(ui.ctx());
        if !self.follow_the_builder() {
            // Nothing is shown in between.
            return self.builder.is_left;
        }
        self.builder.room = ui.available_width();
        self.name_the_blocks(ui.ctx());
        self.follow_yours();
        if self.sound_open.get() && crate::keys::leaves_card(ui.ctx()) {
            self.sound_open.set(false);
        }
        let mut acts = Vec::new();
        if let Some(id) = self.view_id {
            let studio = &self.playback.studio;
            let work = self.builder.work.as_ref();
            let moves = work.is_some_and(|w| w.moved().is_some());
            let keys = crate::keys::builder(ui.ctx(), studio, id, moves);
            acts.extend(keys.into_iter().map(Act::from));
            // The bar stays where it is, whatever is in the hand.
        }
        let is_narrow = crate::viewers::on_a_phone(ui);
        // On its side a phone has a column for the blocks, two of them wide, and no more room than upright for the buttons above.
        let is_lying = crate::phone::held(ui.ctx()) == crate::phone::Held::Lying;
        let is_small = is_narrow || is_lying;
        egui::Panel::top("builder_top").show(ui, |ui| self.builder_top(ui, is_small, &mut acts));
        egui::Panel::bottom("builder_line").show(ui, |ui| self.builder_line(ui, &mut acts));
        if is_narrow {
            egui::Panel::bottom("builder_blocks_below")
                .show(ui, |ui| self.block_list(ui, true, &mut acts));
        } else if is_lying {
            egui::Panel::left("builder_blocks_beside")
                .resizable(false)
                .exact_size(194.0)
                .show(ui, |ui| self.block_list(ui, false, &mut acts));
        } else {
            egui::Panel::left("builder_blocks")
                .resizable(true)
                .default_size(334.0)
                .size_range(180.0..=700.0)
                .show(ui, |ui| self.block_list(ui, false, &mut acts));
        }
        let rect = ui.available_rect_before_wrap();
        self.building_place(ui, acts);
        self.picture_yours(ui.ctx());
        if self.builder.yours.begins.take() {
            self.begin_yours();
        }
        self.builder_sound_card(ui, rect);
        self.builder_heard(ui.ctx());
        if std::mem::take(&mut self.builder.wants_from_here) {
            self.act(Act::FromHere);
        }
        if std::mem::take(&mut self.builder.wants_trial) {
            self.begin_test_drive(ui.ctx());
        }
        if self.builder.wants_race.take() {
            self.race_it();
        }
        true
    }

    /// A phone's "back": a block that is being moved is where it was before. Else the way out, which loses nothing: the track is stored by itself.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in crate::tracks) fn builder_goes_back(&mut self) {
        match self.builder.work.as_mut().filter(|w| w.moved().is_some()) {
            Some(w) => w.let_go(),
            None => self.playback.studio.send(BuildClose {}),
        }
        self.screen.render_needed = true;
    }

    /// Everything but putting a block down, for which [`TracksView::building_place`] knows where.
    fn act(&mut self, act: Act) {
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let learnt = &mut self.builder.learnt;
        match act {
            Act::Put => {}
            Act::Turn { back } => {
                learnt.turn |= w.hand.is_some();
                let (hand, over) = (w.hand, w.over);
                w.turn(back);
                if (w.hand.map(|h| (h.turn, h.way)), w.over)
                    != (hand.map(|h| (h.turn, h.way)), over)
                {
                    self.cue(Cue::Rotate);
                }
            }
            Act::Height(by) => {
                learnt.height |= w.hand.is_some();
                w.raise(by);
                // It says why.
                if w.hand.is_some() && w.said.is_some() {
                    self.cue(Cue::NotPossible);
                }
            }
            Act::PickUp | Act::TakeAway if w.chosen.is_some_and(|b| w.is_given(b)) => {
                w.said = Some(words::GIVEN.to_owned());
                self.cue(Cue::NotPossible);
            }
            Act::PickUp => {
                if let Some(b) = w.chosen {
                    w.pick_up(b, None);
                }
            }
            Act::LetGo => w.let_go(),
            Act::TakeAway => {
                let moved = w.moved();
                if moved.is_some() {
                    w.hand = None;
                }
                if let Some(b) = w.chosen.take().or(moved) {
                    w.left_from = Some(b);
                    let at = BlockAt::of(w.env(), b);
                    w.does = Some(Cue::Delete);
                    self.playback.studio.send(BuildRemove::of(vec![at]));
                }
            }
            Act::Nothing => {
                learnt.nothing |= w.hand.is_some();
                // One that was picked up is where it was.
                let back = w.hand.and_then(|h| h.from);
                (w.hand, w.chosen, w.said) = (None, back, None);
                w.was_emptied = false;
            }
            Act::NextEnd => w.next_end(),
            Act::FromAbove => w.look_down(),
            Act::ShowAll => w.shows_all = true,
            Act::Pick(what) => {
                // A double click on a picture does not put it back.
                if self.builder.now - self.builder.picked_at >= PAUSE {
                    let is_left = w.has_more_of(what.id);
                    let own = what.own.and_then(|key| self.builder.yours.carried(key));
                    if let Some(own) = own.filter(|o| w.carried(o.key()).is_none()) {
                        if let Err(e) = w.kit.shapes_of(own) {
                            w.said = Some(e.message);
                            return self.cue(Cue::NotPossible);
                        }
                        w.known.push(Arc::clone(own));
                    }
                    w.pick(what);
                    self.builder.picked_at = self.builder.now;
                    if !is_left {
                        self.cue(Cue::NotPossible);
                    }
                }
            }
            Act::Say(why) => {
                w.said = Some(why.to_owned());
                self.cue(Cue::NotPossible);
            }
            Act::Change => self.change_chosen(),
            Act::Everywhere => self.wear_everywhere(),
            Act::Newer(takes) => self.answer_newer(takes),
            Act::Help(help) => self.help(help),
            Act::NextGap => w.next_gap(),
            Act::LeaveGap => w.leave_gap(),
            Act::CountGapsAgain => w.count_gaps_again(),
            Act::CloseGaps { only_here } => self.close_gaps(only_here),
            Act::TestDrive => self.builder.wants_trial = true,
            Act::FromHere => match w.block_here(self.aspect) {
                Some(block) => (self.builder.wants_trial, self.builder.from) = (true, Some(block)),
                None => w.said = Some(words::NO_BLOCK_HERE.to_owned()),
            },
        }
        self.screen.render_needed = true;
    }

    fn help(&mut self, help: Help) {
        let names = &self.builder.names;
        let Some(w) = &mut self.builder.work else {
            return;
        };
        let group_of = |id: u8| names.iter().find(|n| n.id == id).map(|n| n.group);
        match help {
            Help::Blocks(group) => {
                let is_it = |id: u8| group_of(id) == Some(group);
                let fits = w.offers.iter().map(|o| o.id).find(|id| is_it(*id));
                let first = names.iter().map(|n| n.id).find(|id| is_it(*id));
                self.builder.shows.help_with(group);
                if let Some(id) = fits.or(first) {
                    w.hand = None;
                    w.pick(id);
                    if let Some(h) = &mut w.hand {
                        (h.is_wanted, h.is_theirs) = (fits.is_some(), false);
                    }
                    if group == Group::Checkpoint && fits.is_none() {
                        w.said = Some(words::INTO_THE_ROAD.to_owned());
                    }
                }
            }
            Help::There(group) => {
                let mut all = w.track.layout.blocks().map(|(_, b)| b);
                // The last one is the one too many.
                let last = all
                    .by_ref()
                    .filter(|b| group_of(b.id) == Some(group))
                    .last();
                (w.hand, w.chosen) = (None, last);
                if let Some(b) = last {
                    let c = b.cell.map(f32::from);
                    w.glides_to = Some([c[0] * 32.0, c[1] * 8.0, c[2] * 32.0]);
                }
            }
            Help::Crowd => {
                if let Some(c) = &w.crowd {
                    let [x, y, z] = c.cell.map(f32::from);
                    w.glides_to = Some([x * 32.0, y * 8.0, z * 32.0]);
                    w.crowd_seen = Some(c.cell);
                }
            }
            Help::Longer => {
                let mut all = w.track.layout.blocks().map(|(_, b)| b);
                let finish = all.find(|b| group_of(b.id) == Some(Group::Finish));
                if let Some(b) = finish {
                    let [x, y, z] = b.cell.map(f32::from);
                    w.goes_on_at = Some([x * 32.0, y * 8.0, z * 32.0]);
                    w.does = Some(Cue::Delete);
                    let at = BlockAt::of(w.env(), b);
                    self.playback.studio.send(BuildRemove::of(vec![at]));
                }
            }
            Help::Drive => self.builder.wants_trial = true,
        }
    }

    /// The names and the pictures of the blocks of this environment.
    fn name_the_blocks(&mut self, ctx: &egui::Context) {
        let Some(env) = self.builder.work.as_ref().map(Work::env) else {
            return;
        };
        if self.builder.icons.as_ref().is_none_or(|i| i.env != env)
            && let Some(rom) = &self.rom
        {
            use tmds_core::graphics2d::BlockIcons;
            let read = rom.with_views(|rom, vfs| BlockIcons::load(rom, vfs, env));
            let read = read.and_then(|r| r.map_err(|e| e.to_string()));
            self.builder.icons = Some(Icons::new(ctx, env, read));
        }
        let wanted = Some((env, self.language));
        let DataState::Ready(data) = &mut self.state else {
            return;
        };
        if self.builder.names_for == wanted {
            return;
        }
        let library = &self.library;
        let table = data.texts.as_mut().ok();
        let table = table.and_then(|t| t.table(self.language, &|p| library.read(p)).ok());
        self.builder.names = names::named(data.library.catalog.env(env), table);
        self.builder.names_for = wanted;
    }
}

/// What a block of the game is called where nobody has the game's texts at hand: with our own words, and its number behind it.
pub fn plain_name(cat: &tmds_core::pieces::EnvCatalog, of: tmds_core::blocks::BlockName) -> String {
    let named = names::named(cat, None);
    let name = named.into_iter().find(|n| n.id == of.id).map(|n| n.name);
    name.map_or_else(|| of.to_string(), |n| format!("{n} ({of})"))
}

fn open(number: u32) -> BuildOpen {
    BuildOpen::of(tmds_session::build::TrackRef::Number(number))
}
