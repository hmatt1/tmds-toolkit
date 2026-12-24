//! The track builder (`docs/studio/track-builder.md`): a mode of the Tracks view, with the same picture. The track itself is the session's; which block is
//! in the hand, where the camera is and what the list shows are this window's.
//!
//! [`hand`] works out where a block would stand, [`names`] what it is called, [`words`] what is said. [`bars`] has the buttons above and the line below,
//! [`list`] the blocks, and [`place`] the picture.

#![forbid(clippy::disallowed_methods)]

mod bars;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod builder_tests;
mod hand;
mod list;
mod names;
mod place;
mod words;

use std::sync::Arc;

use eframe::egui;
use tmds_core::build::{Block, Cells, End, Fits, Offer};
use tmds_core::custom::Missing;
use tmds_core::pieces::Environment;
use tmds_core::strings::Language;
use tmds_core::tracks::TrackSource;
use tmds_session::build::{BlockAt, BlockKit, BuiltTrack};
use tmds_session::{BuildNew, BuildOpen, BuildRemove, EnvironmentName};

use self::hand::{Hand, Seen, next_end, next_hand};
use self::list::Shows;
use self::names::Named;
use self::place::{Marks, Staged};
use self::words::{Help, Learnt};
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
    icons: Option<Icons>,
    /// The blocks' names, and for which environment and language they are.
    names: Vec<Named>,
    names_for: Option<(Environment, Language)>,
    /// Why nobody knows what goes with what.
    broken: [Option<String>; 3],
    /// The camera stays where it is, instead of following the road.
    stands_still: bool,
    learnt: Learnt,
    shows: Shows,
    /// Another name that is being typed.
    typed: Option<String>,
    /// The time of the last frame, and when a picture was clicked on.
    now: f64,
    picked_at: f64,
}

/// The track in the builder, and what somebody is doing with it.
struct Work {
    number: u32,
    kit: Arc<BlockKit>,
    track: Arc<BuiltTrack>,
    /// It is known what goes with what.
    is_known: bool,
    cells: Option<Cells>,
    ends: Vec<End>,
    end: Option<End>,
    offers: Vec<Offer>,
    missing: Vec<Missing>,
    hand: Option<Hand>,
    /// The height at which it stands freely.
    row: u8,
    /// The column under the pointer, or the one that was tapped.
    over: Option<[i32; 2]>,
    /// What the last frame has shown of the hand.
    seen: Option<Seen>,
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
    staged: Option<Staged>,
    marks: Option<Marks>,
    /// Something to say until the next change.
    said: Option<String>,
}

/// What somebody wants, from a key or a button. It is done once the widgets of this frame are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Put,
    Turn { back: bool },
    Height(i32),
    TakeAway,
    Nothing,
    NextEnd,
    FromAbove,
    ShowAll,
    Pick(u8),
    Help(Help),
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
        }
    }
}

impl Work {
    fn new(number: u32, kit: Arc<BlockKit>, track: Arc<BuiltTrack>) -> Self {
        let mut w = Self {
            number,
            kit,
            track: Arc::clone(&track),
            is_known: false,
            cells: None,
            ends: Vec::new(),
            end: None,
            offers: Vec::new(),
            missing: Vec::new(),
            hand: None,
            row: 0,
            over: None,
            seen: None,
            chosen: None,
            put: None,
            put_at: f64::NEG_INFINITY,
            rests_at: None,
            went_on: false,
            orbit: Orbit::default(),
            turned: None,
            glides_to: None,
            staged: None,
            marks: None,
            said: None,
        };
        w.take_track(track);
        // The first block that fits is in the hand at once.
        w.hand = next_hand(None, &w.offers, w.catalog());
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
        self.track = track;
        let kit = Arc::clone(&self.kit);
        let l = &self.track.layout;
        self.cells = kit.rules().cells(l).ok();
        self.missing = kit.missing(&self.track);
        self.is_known = kit.fits(l.environment()).is_some();
        self.ends = kit.ends(l).unwrap_or_default();
        self.chosen = self.chosen.filter(|c| l.blocks().any(|(_, b)| b == *c));
        let put = self.put.take();
        let put = put.filter(|(p, _)| l.blocks().any(|(_, b)| b == *p));
        let ends = &self.ends;
        let has_own = |p: Block| {
            let own = |e: &End| l.get(e.place) == Some(p);
            ends.iter().any(own)
        };
        let end = match (put, self.end) {
            // A tree beside the road is no reason to go on elsewhere.
            (Some((p, false)), Some(old)) if !has_own(p) => find(ends, &old),
            (Some((p, _)), old) => next_end(ends, l, p, old.as_ref()),
            (None, Some(old)) => find(ends, &old).or_else(|| nearest(ends, old.at())),
            (None, None) => {
                let last = l.blocks().last().map(|(_, b)| b);
                last.and_then(|b| next_end(ends, l, b, None))
            }
        };
        let hand = self.hand;
        self.went_on = put.is_some() && end != self.end;
        self.choose_end(end);
        if put.is_some() && self.hand.is_some_and(|h| !h.is_picked) {
            self.over = None;
        }
        // Whoever puts down several trees wants another one of the same kind.
        let again =
            put.is_some_and(|(p, snaps)| !snaps && !has_own_end(&self.ends, &self.track, p));
        self.hand = match hand {
            Some(h) if again && h.is_picked => Some(h),
            Some(_) => self.hand,
            None => None,
        };
    }

    /// Goes on at this end, or at none.
    fn choose_end(&mut self, end: Option<End>) {
        self.end = end;
        let offers = end.and_then(|e| self.kit.offers(&self.track.layout, &e));
        self.offers = offers.unwrap_or_default();
        self.row = end.map_or(0, |e| e.cell[1]);
        self.hand = next_hand(self.hand, &self.offers, self.catalog());
    }

    /// The end after the chosen one.
    fn next_end(&mut self) {
        let at = self
            .end
            .and_then(|e| self.ends.iter().position(|x| *x == e));
        let next = at.map_or(0, |i| (i + 1) % self.ends.len().max(1));
        if let Some(e) = self.ends.get(next).copied() {
            self.choose_end(Some(e));
            self.glides_to = Some(e.at());
        }
    }

    /// Another turn: first through those that go on from the end, then freely.
    fn turn(&mut self, back: bool) {
        let (Some(h), Some(seen)) = (&mut self.hand, &self.seen) else {
            return;
        };
        let ways = self.offers.iter().find(|o| o.id == h.id);
        let ways = ways.map_or(0, |o| o.ways.len());
        if seen.snaps && ways > 1 {
            h.way = (h.way + if back { ways - 1 } else { 1 }) % ways;
            h.is_picked = true;
            return;
        }
        if seen.snaps {
            self.over = Some(middle(
                &self.kit,
                self.track.layout.environment(),
                seen.block,
            ));
            (self.row, h.turn) = (seen.block.cell[1], seen.block.turn);
        }
        h.turn = (h.turn + if back { 3 } else { 1 }) % 4;
        (h.is_free, h.is_picked) = (true, true);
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
        if seen.snaps {
            self.over = Some(middle(&self.kit, env, seen.block));
            h.turn = seen.block.turn;
        }
        let row = (now + by).clamp(low.into(), high.into());
        if row == now {
            // The one moment in which that has to be said.
            self.said = Some(match (by > 0, high) {
                (true, 0) => "This block only stands on the ground.".into(),
                (true, _) => "This block can't stand any higher.".into(),
                (false, _) if low > 0 => "This block only stands above the ground.".into(),
                (false, _) => "It stands on the ground already.".into(),
            });
            return;
        }
        self.said = None;
        self.row = row as u8;
        (h.is_free, h.is_picked) = (true, true);
    }

    /// Takes a block into the hand; the same one again puts it back.
    fn pick(&mut self, id: u8) {
        self.chosen = None;
        self.hand = match self.hand {
            Some(h) if h.id == id && h.is_picked => None,
            _ => Some(Hand::new(id, true)),
        };
        // One that does not go on from the end needs a place to be seen at.
        let fits = self.offers.iter().any(|o| o.id == id);
        if !fits && self.over.is_none() {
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
    pub(super) fn new_track_button(&self, ui: &mut egui::Ui, text: &str, env: Environment) {
        let hover = format!(
            "A new {} track, out of the game's own blocks. It begins with a start.",
            env.name()
        );
        let studio = &self.playback.studio;
        let button = egui::Button::new(text);
        Widgets::new(ui, studio).button(button, &hover, || BuildNew {
            open: true,
            ..BuildNew::of(EnvironmentName::from(env))
        });
    }

    /// The tracks that are built here, above those of the saves.
    pub(super) fn built_list(&self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.strong("Built here");
        ui.horizontal_wrapped(|ui| {
            ui.label("New track:");
            for env in Environment::ALL {
                self.new_track_button(ui, env.name(), env);
            }
        });
        let all: Vec<(u32, String, String)> = {
            let s = self.playback.state();
            let line = |(n, t): (u32, &Arc<BuiltTrack>)| {
                let env = t.layout.environment().name();
                let small = format!("{env} · {}", words::blocks(t.layout.len()));
                (n, t.name.to_string(), small)
            };
            s.doc.all_built().map(line).collect()
        };
        if all.is_empty() {
            ui.weak("None yet. A track that you build is kept here by itself.");
        }
        for (number, name, small) in all {
            let row = egui::Layout::top_down_justified(egui::Align::LEFT);
            let size = egui::vec2(ui.available_width(), 0.0);
            ui.allocate_ui_with_layout(size, row, |ui| {
                let mut w = Widgets::new(ui, &self.playback.studio);
                let text = list::two_lines(w.ui, &name, &small);
                let button = egui::Button::selectable(false, text);
                w.button(button, "Build on", || open(number));
            });
        }
        ui.add_space(6.0);
    }

    /// Works out what goes with what, for the environment of the track in the builder first. A few hundredths of a second for each, once.
    fn work_out_fits(&mut self) {
        let (DataState::Ready(data), Some(rom)) = (&self.state, &self.rom) else {
            return;
        };
        let wanted = {
            let s = self.playback.state();
            let Some(kit) = s.building.kit().cloned() else {
                return;
            };
            let env = |n: u32| s.doc.built(n).map(|t| t.layout.environment());
            let open = s.building.open().and_then(env);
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
        let Some((kit, (number, track))) = found else {
            if self.builder.work.take().is_some() {
                self.leave_the_builder();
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
            self.builder.typed = None;
            self.builder.shows = Shows::default();
            self.builder.work = Some(Work::new(number, kit, track));
            self.screen.render_needed = true;
            return true;
        }
        let also = self.playback.studio.take_also_undone();
        let Some(w) = &mut self.builder.work else {
            return false;
        };
        if !Arc::ptr_eq(&w.track, &track) {
            w.said = also.as_ref().map(words::also_undone);
            w.take_track(track);
            self.screen.render_needed = true;
        }
        true
    }

    /// Back to what was there before.
    fn leave_the_builder(&mut self) {
        self.screen.picture.close();
        self.builder.icons = None;
        self.own.listed = true;
        self.view_id = None;
        if let Some(before) = self.builder.came_from.take() {
            self.open(before);
            self.reveal = true;
        }
        self.screen.render_needed = true;
    }

    /// The whole view while a track is in the builder. Whether one is.
    pub(super) fn builder_ui(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.follow_the_builder() {
            return false;
        }
        self.name_the_blocks(ui.ctx());
        let mut acts = Vec::new();
        if let Some(id) = self.view_id {
            let studio = &self.playback.studio;
            let keys = crate::keys::builder(ui.ctx(), studio, id);
            acts.extend(keys.into_iter().map(Act::from));
        }
        let is_narrow = crate::viewers::on_a_phone(ui);
        egui::Panel::top("builder_top").show(ui, |ui| self.builder_top(ui, is_narrow, &mut acts));
        egui::Panel::bottom("builder_line").show(ui, |ui| self.builder_line(ui, &mut acts));
        if is_narrow {
            egui::Panel::bottom("builder_blocks_below")
                .show(ui, |ui| self.block_list(ui, true, &mut acts));
        } else {
            egui::Panel::left("builder_blocks")
                .resizable(true)
                .default_size(334.0)
                .size_range(180.0..=700.0)
                .show(ui, |ui| self.block_list(ui, false, &mut acts));
        }
        self.building_place(ui, acts);
        true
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
                w.turn(back);
            }
            Act::Height(by) => {
                learnt.height |= w.hand.is_some();
                w.raise(by);
            }
            Act::TakeAway => {
                if let Some(b) = w.chosen.take() {
                    let at = BlockAt::of(w.env(), b);
                    self.playback.studio.send(BuildRemove::of(vec![at]));
                }
            }
            Act::Nothing => {
                learnt.nothing |= w.hand.is_some();
                (w.hand, w.chosen, w.said) = (None, None, None);
            }
            Act::NextEnd => w.next_end(),
            Act::FromAbove => w.look_down(),
            Act::ShowAll => {
                w.show_all(self.aspect);
            }
            Act::Pick(id) => {
                // A double click on a picture does not put it back.
                if self.builder.now - self.builder.picked_at >= PAUSE {
                    w.pick(id);
                    self.builder.picked_at = self.builder.now;
                }
            }
            Act::Help(help) => self.help(help),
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
            Help::Drive => {}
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

fn open(number: u32) -> BuildOpen {
    BuildOpen::of(tmds_session::build::TrackRef::Number(number))
}
