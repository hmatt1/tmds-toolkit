//! The block editor (`docs/studio/block-editor.md` 7): a mode of the Tracks view, as the builder is, with the same picture. The block itself is the session's; which point
//! is chosen, where the camera is and at which height the block stands are this window's.
//!
//! [`stand`] has the small track with the block on it, [`place`] the picture with the points to pull, [`paint`] the grounds, [`bars`] what is around it,
//! [`trial`] the test drive, and [`words`] what is said.

#![forbid(clippy::disallowed_methods)]

mod bars;
mod paint;
mod place;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod shaper_tests;
mod stand;
pub(in crate::tracks) mod trial;
mod words;

use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::blocks::lift::{Kind, Ready, forms};
use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::{Catalog, PieceList};
use tmds_core::tracks::TrackSource;
use tmds_core::vfs::Vfs;
use tmds_session::build::BlockKit;
use tmds_session::own_blocks::{
    BlockRef, Ends, GroundName, MadeBlock, Pull, TriedOut, USUAL_WIDTH, try_out,
};
use tmds_session::{Command, OwnClose, OwnGround, OwnLift, OwnNew, OwnOpen, OwnShape, State};
use tmds_sim::trial::{Course, Game, Place};
use web_time::{Duration, Instant};

use self::paint::{Brush, Swatches};
use self::place::Drawn;
use self::stand::{Counts, Stand};
use self::trial::TestDrive;
use super::in_place::{OwnModel, Worn};
use super::stage::Stage;
use super::{DataState, TracksView, scene};
use crate::keys::ShaperKey;
use crate::library::index::Meant;
use crate::model_view::camera::Orbit;

/// If making the block and driving over it takes longer than this, it is done when the point is let go.
const SLOW: Duration = Duration::from_millis(14);
/// A point is pulled in steps of so many centimetres, and with Shift of so many.
const STEP: i32 = 50;
const SMALL_STEP: i32 = 10;

/// What of the block editor is this window's.
#[derive(Default)]
pub struct Shaper {
    work: Option<Work>,
    /// What was open before, to go back to. With a track in the builder it is that.
    came_from: Option<TrackSource>,
    /// The block that somebody has left for a track, until the session knows.
    left: Option<u32>,
    /// A block in the library with which somebody goes on, by its id there: the app gets it.
    pub(in crate::tracks) goes_on: Option<String>,
    /// The new block with which somebody wants to begin, whatever they have made before.
    begins_anew: Option<u32>,
    /// Another name that is being typed.
    typed: Option<String>,
    /// How wide a pulled point's foot is, in metres.
    width: Option<i32>,
    /// With which of the trial cars somebody drives, from the slowest one on.
    speed: Option<usize>,
    wants_drive: bool,
    /// Whoever is there has a finger, and no mouse.
    by_finger: bool,
    pub(in crate::tracks) drive: Option<TestDrive>,
    cars: Option<Arc<CarLibrary>>,
    swatches: Swatches,
}

impl Shaper {
    pub(in crate::tracks) fn is_open(&self) -> bool {
        self.work.is_some()
    }

    /// Whether "back" leads to something else in the editor first, as in [`TracksView::shaper_goes_back`].
    #[cfg(any(target_arch = "wasm32", test))]
    pub(in crate::tracks) fn has_a_step_back(&self) -> bool {
        let of = |w: &Work| w.tool != Tool::Shape || w.chosen.is_some();
        self.work.as_ref().is_some_and(of)
    }

    fn width(&self) -> i32 {
        self.width.unwrap_or(USUAL_WIDTH)
    }

    fn speed(&self) -> usize {
        self.speed.unwrap_or(1)
    }
}

/// What the hand does with the block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tool {
    /// Pulls its points, and gives it ready shapes.
    #[default]
    Shape,
    /// Paints its fields.
    Ground,
}

/// The block in the editor, and what somebody is doing with it.
struct Work {
    number: u32,
    kit: Arc<BlockKit>,
    block: Arc<MadeBlock>,
    /// `None` until it is known what goes with what.
    ends: Option<Ends>,
    /// At which heights there is such a block, and at which it stands now.
    heights: [bool; 2],
    is_raised: bool,
    /// How the block stands for the trial cars, once somebody has looked: on the ground, and one level up.
    ways: [Option<Option<Place>>; 2],
    stand: Option<Result<Stand, String>>,
    /// What the cars have made of it, and for which heights of its points that is.
    tried: Option<Result<TriedOut, String>>,
    tried_for: Option<Arc<MadeBlock>>,
    /// How long that has taken.
    took: Duration,
    counts: Option<Counts>,
    /// The point that is chosen.
    chosen: Option<usize>,
    /// The point under the mouse.
    over: Option<usize>,
    pull: Option<Held>,
    tool: Tool,
    /// The ground that is painted next.
    paint: GroundName,
    brush: Option<Brush>,
    /// The button went down beside the block: until it is up again nothing is painted, whatever comes under the mouse.
    looks_around: bool,
    /// The field under the mouse.
    over_field: Option<usize>,
    orbit: Orbit,
    /// How it was turned before it looked from above.
    turned: Option<(f32, f32)>,
    /// It looks from above because somebody paints with a finger.
    is_above_to_paint: bool,
    shows_all: bool,
    drawn: Option<Drawn>,
    /// Something to say until the next change.
    said: Option<String>,
    /// Keys that are still down from the test drive do nothing here before they are up.
    drove: bool,
}

/// A point that somebody holds with the mouse.
struct Held {
    point: usize,
    /// How the block was when they took it.
    from: Arc<MadeBlock>,
    /// The last height that was sent, in centimetres.
    to: i32,
    /// It has been pulled at all: else it was a click.
    has_moved: bool,
}

/// What somebody wants, from a key or a button.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// A ready shape, as a first click makes it.
    Ready(Kind),
    /// The same one with another height or length.
    Shape(Ready),
    /// The chosen point, in centimetres.
    Pull(i32),
    Width(i32),
    Raised(bool),
    Speed(usize),
    Tool(Tool),
    Paint(GroundName),
    /// Every field at once.
    PaintAll,
    Nothing,
    FromAbove,
    ShowAll,
    TestDrive,
}

impl From<ShaperKey> for Act {
    fn from(k: ShaperKey) -> Self {
        let step = |small| if small { SMALL_STEP } else { STEP };
        match k {
            ShaperKey::Higher { small } => Self::Pull(step(small)),
            ShaperKey::Lower { small } => Self::Pull(-step(small)),
            ShaperKey::Nothing => Self::Nothing,
            ShaperKey::FromAbove => Self::FromAbove,
            ShaperKey::ShowAll => Self::ShowAll,
            ShaperKey::TestDrive => Self::TestDrive,
            ShaperKey::Speed(n) => Self::Speed(n),
        }
    }
}

impl Work {
    fn new(number: u32, kit: Arc<BlockKit>, block: Arc<MadeBlock>) -> Self {
        let BlockName { environment, id } = block.base;
        let piece = kit.library().catalog.env(environment).pieces.get(&id);
        // One that has no form for the ground is always one level up.
        let heights = piece.map_or([true, false], |p| {
            let [first, second] = forms(environment, p);
            let first = first.filter(|f| f.is_on_the_ground);
            [first.is_some(), second.is_some() || first.is_none()]
        });
        // A dip is seen where it is one.
        let has_dip = block.heights.iter().any(|h| *h < 0);
        Self {
            number,
            kit,
            block,
            ends: None,
            heights,
            is_raised: !heights[0] || has_dip && heights[1],
            ways: [None, None],
            stand: None,
            tried: None,
            tried_for: None,
            took: Duration::ZERO,
            counts: None,
            chosen: None,
            over: None,
            pull: None,
            tool: Tool::Shape,
            paint: GroundName::Grass,
            brush: None,
            looks_around: false,
            over_field: None,
            orbit: Orbit::default(),
            turned: None,
            is_above_to_paint: false,
            shows_all: true,
            drawn: None,
            said: None,
            drove: false,
        }
    }

    fn ready(&self) -> Option<Ready> {
        self.block.ready(self.ends.as_ref()?)
    }

    /// How low its points can be at the height at which it stands now.
    fn lowest(&self) -> i16 {
        if self.is_raised {
            self.kit.lowest(self.block.base)
        } else {
            0
        }
    }

    /// Why nothing can be lower than the road here.
    fn no_dip(&self) -> &'static str {
        match self.kit.lowest(self.block.base) {
            0 => words::NO_DIP,
            _ => words::NO_DIP_HERE,
        }
    }

    /// Whether what is below the road is not there at this height.
    fn is_level_here(&self) -> bool {
        !self.is_raised && self.block.heights.iter().any(|h| *h < 0)
    }

    /// The block with this point pulled to a height.
    fn pulled(&self, from: &MadeBlock, point: usize, to: i32, width: i32) -> Option<OwnLift> {
        let ends = self.ends.as_ref()?;
        // Whoever pulls on the ground leaves alone what is below it.
        let lowest = self
            .lowest()
            .min(from.heights.iter().min().copied().unwrap_or(0));
        let heights = from.pulled(&[point], Pull::To(to), width, ends, lowest);
        (heights != *self.block.heights).then(|| OwnLift {
            heights_cm: Some(heights.into_iter().map(i32::from).collect()),
            ..OwnLift::of()
        })
    }

    fn look_down(&mut self) {
        let o = &mut self.orbit;
        match self.turned.take() {
            Some((yaw, pitch)) => (o.yaw, o.pitch) = (yaw, pitch),
            None => {
                self.turned = Some((o.yaw, o.pitch));
                (o.yaw, o.pitch) = (0.0, 1.55);
            }
        }
    }
}

/// What *Change this block* does: the block that was made of it last goes on, else there is a new one.
pub fn change(s: &State, of: BlockName) -> Command {
    match s.doc.own_blocks().filter(|(_, b)| b.base == of).last() {
        Some((n, _)) => OwnOpen::of(BlockRef::Number(n)).into(),
        None => anew(of),
    }
}

/// Another one of the same block of the game.
fn anew(of: BlockName) -> Command {
    OwnNew {
        open: true,
        ..OwnNew::of(of.to_string())
    }
    .into()
}

/// Why a block can't be changed yet. `None`: it can.
pub fn cannot_change(kit: &Catalog, of: BlockName) -> Option<&'static str> {
    let cat = kit.env(of.environment);
    let piece = cat.pieces.get(&of.id);
    if piece.is_none_or(|p| p.list != PieceList::TopFolder) {
        return Some("The game's own editor doesn't have this one either: it is a part of others");
    }
    let shape = piece.and_then(|p| kit.shape(p));
    if shape.is_none_or(|s| [s.sx(), s.sz()] != [1, 1]) {
        return Some(NOT_ONE_CELL);
    }
    let has_role = !cat.roles_of(of.id).is_empty();
    has_role.then_some(HAS_A_ROLE)
}

/// Whether the editor can go on with a block out of a file.
///
/// # Errors
/// Why not, in words.
pub fn can_be_changed(file: &BlockFile, catalog: &Catalog, vfs: &Vfs<'_>) -> Result<(), String> {
    file.fits(catalog).map_err(|e| e.to_string())?;
    let block = MadeBlock::of_file(file)?;
    if let Some(why) = cannot_change(catalog, block.base) {
        return Err(match why {
            NOT_ONE_CELL => "so far only blocks of one cell can be changed".into(),
            HAS_A_ROLE => "so far no start, checkpoint or finish can be changed".into(),
            why => why.to_owned(),
        });
    }
    block.check(file, catalog, vfs)
}

const NOT_ONE_CELL: &str = "Later. So far only blocks of one cell can be changed";
const HAS_A_ROLE: &str = "Later. So far no start, checkpoint or finish can be changed";

impl TracksView {
    /// Runs something with the game's files.
    fn with_the_game<T>(
        &mut self,
        run: impl FnOnce(Game<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let (DataState::Ready(data), Some(rom)) = (&self.state, &self.rom) else {
            return Err("no game is open".into());
        };
        let known = self.shaper.cars.clone();
        let done = rom.with_views(|_, vfs| {
            let cars = match known {
                Some(cars) => cars,
                None => Arc::new(CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?),
            };
            let game = Game {
                vfs,
                tracks: &data.library,
                cars: &cars,
            };
            Ok::<_, String>((run(game)?, cars))
        })?;
        let (out, cars) = done?;
        self.shaper.cars = Some(cars);
        Ok(out)
    }

    /// A whole block out of its file, to be changed here.
    ///
    /// # Errors
    /// Why this version can't, in words.
    pub(super) fn edit_own_block(
        &mut self,
        file: &BlockFile,
        item: Option<Meant>,
    ) -> Result<(), String> {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        let (DataState::Ready(data), Some(rom)) = (&self.state, &self.rom) else {
            return Err("the game's tracks can't be read".into());
        };
        let catalog = &data.library.catalog;
        rom.with_views(|_, vfs| can_be_changed(file, catalog, vfs))??;
        let brought = self.playback.studio.bring_block(file.clone(), item);
        brought.map(drop).map_err(|e| e.message)
    }

    /// Takes the block that the session has in the editor. Whether there is one.
    fn follow_the_shaper(&mut self) -> bool {
        self.work_out_fits();
        let found = {
            let s = self.playback.state();
            let open = s.building.blocks.open();
            let block = open.and_then(|n| Some((n, Arc::clone(s.doc.own_block(n)?))));
            s.building.kit().cloned().zip(block)
        };
        let still = found.as_ref().map(|(_, (n, _))| *n);
        if self.shaper.left.is_some() && still == self.shaper.left {
            return false;
        }
        self.shaper.left = None;
        let Some((kit, (number, block))) = found else {
            if self.shaper.work.take().is_some() {
                self.leave_the_shaper();
            }
            return false;
        };
        let is_same = |w: &Work| w.number == number && Arc::ptr_eq(&w.kit, &kit);
        if !self.shaper.work.as_ref().is_some_and(is_same) {
            if self.shaper.work.is_none() {
                if !self.builder.is_open() {
                    self.shaper.came_from = self.selected.take();
                }
                self.opened = None;
                self.open_error = None;
                self.screen.picture.set_track(None);
                // No race goes on behind it.
                self.open_ghosts();
                self.sound.hide();
            }
            self.shaper.typed = None;
            self.shaper.work = Some(Work::new(number, kit, block));
            self.screen.render_needed = true;
        } else if let Some(w) = &mut self.shaper.work
            && !Arc::ptr_eq(&w.block, &block)
        {
            (w.block, w.said) = (block, None);
            self.screen.render_needed = true;
        }
        if let Some(w) = &mut self.shaper.work
            && w.ends.is_none()
        {
            w.ends = w.kit.ends_of(&w.block);
        }
        true
    }

    /// Back to what was there before.
    fn leave_the_shaper(&mut self) {
        self.shaper.drive = None;
        self.screen.picture.wear(Vec::new());
        self.screen.picture.lines.clear();
        self.screen.picture.close();
        self.view_id = None;
        if self.builder.is_open() {
            self.builder.shows_again();
        } else if let Some(before) = self.shaper.came_from.take() {
            self.open(before);
            self.reveal = true;
        }
        self.screen.render_needed = true;
    }

    /// Another track is opened from elsewhere: nobody changes a block any more. It is still there.
    pub(super) fn leave_the_shaper_for_another(&mut self) {
        let Some(w) = self.shaper.work.take() else {
            return;
        };
        self.shaper.left = Some(w.number);
        (self.shaper.drive, self.shaper.came_from) = (None, None);
        self.screen.picture.wear(Vec::new());
        self.sound.over();
        self.playback.studio.send(OwnClose {});
    }

    /// The whole view while a block is in the editor. Whether one is.
    pub(super) fn shaper_ui(&mut self, ui: &mut egui::Ui) -> bool {
        self.end_shape_drive();
        if !self.follow_the_shaper() {
            return false;
        }
        let mut acts = Vec::new();
        if let Some(id) = self.view_id {
            let keys = crate::keys::shaper(ui.ctx(), &self.playback.studio, id);
            acts.extend(keys.into_iter().map(Act::from));
        }
        let is_narrow = crate::viewers::on_a_phone(ui);
        let is_lying = crate::phone::held(ui.ctx()) == crate::phone::Held::Lying;
        let is_small = is_narrow || is_lying;
        egui::Panel::top("shaper_top").show(ui, |ui| self.shaper_top(ui, is_small, &mut acts));
        self.made_before(ui);
        egui::Panel::bottom("shaper_line").show(ui, |ui| self.shaper_line(ui, &mut acts));
        if is_narrow {
            egui::Panel::bottom("shaper_tools_below")
                .show(ui, |ui| self.shaper_tools(ui, true, &mut acts));
        } else {
            let wide = if is_lying { 232.0 } else { 300.0 };
            egui::Panel::left("shaper_tools")
                .resizable(false)
                .exact_size(wide)
                .show(ui, |ui| self.shaper_tools(ui, false, &mut acts));
        }
        self.shaping_place(ui, acts);
        if std::mem::take(&mut self.shaper.wants_drive) {
            self.begin_shape_drive(ui.ctx());
        }
        true
    }

    /// A phone's "back": the way out, also of a point that is chosen, and of painting.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn shaper_goes_back(&mut self) {
        self.screen.render_needed = true;
        match &mut self.shaper.work {
            Some(w) if w.tool != Tool::Shape => w.take(Tool::Shape, true),
            Some(w) if w.chosen.is_some() => w.chosen = None,
            _ => self.playback.studio.send(OwnClose {}),
        }
    }

    fn shape_act(&mut self, act: Act) {
        let by_finger = self.shaper.by_finger;
        let width = self.shaper.width();
        let studio = self.playback.studio.clone();
        let Some(w) = &mut self.shaper.work else {
            return;
        };
        w.said = None;
        match act {
            Act::Ready(Kind::Dip) if w.lowest() == 0 => {
                w.said = Some(w.no_dip().to_owned());
            }
            Act::Ready(kind) => {
                w.chosen = None;
                studio.send(OwnShape::of(tmds_session::own_blocks::ShapeName::from(
                    kind,
                )));
            }
            Act::Shape(r) => studio.send(OwnShape {
                height_m: Some(f64::from(r.height) / 100.0),
                length_m: Some(r.length.into()),
                turn: Some(r.turn.into()),
                ..OwnShape::of(tmds_session::own_blocks::ShapeName::from(r.kind))
            }),
            // Those points are not to be seen.
            Act::Pull(_) | Act::Width(_) if w.tool != Tool::Shape => {}
            Act::Tool(tool) => w.take(tool, by_finger),
            Act::Paint(ground) => w.paint = ground,
            Act::PaintAll => studio.send(OwnGround::of(w.paint)),
            Act::Pull(by) => {
                let Some(point) = w.chosen else {
                    w.said = Some(words::FINGER.to_owned());
                    return;
                };
                let now = i32::from(w.block.heights[point]);
                let most = i32::from(tmds_core::blocks::lift::HIGHEST);
                // To the next step of that size, also from a height in between.
                let step = by.abs();
                let to = match by > 0 {
                    true => now.div_euclid(step) * step + step,
                    false => -((-now).div_euclid(step) * step + step),
                };
                let to = to.clamp(w.lowest().into(), most);
                if to == now && w.lowest() == 0 && by < 0 {
                    w.said = Some(w.no_dip().to_owned());
                }
                if let Some(lift) = w.pulled(&w.block, point, to, width) {
                    studio.send(lift);
                }
            }
            Act::Width(m) => self.shaper.width = Some(m),
            Act::Raised(yes) => {
                w.is_raised = yes;
                (w.stand, w.tried, w.tried_for) = (None, None, None);
            }
            Act::Speed(n) => {
                self.shaper.speed = Some(n);
                w.drawn = None;
            }
            Act::Nothing => w.chosen = None,
            Act::FromAbove => w.look_down(),
            Act::ShowAll => w.shows_all = true,
            Act::TestDrive => self.shaper.wants_drive = true,
        }
        self.screen.render_needed = true;
    }

    /// Drives the trial cars over the block if it is another one, and puts it on in the picture.
    fn try_the_block(&mut self) {
        let Some(w) = &self.shaper.work else { return };
        let is_new = |of: &Arc<MadeBlock>| !Arc::ptr_eq(of, &w.block);
        if !w.tried_for.as_ref().is_none_or(is_new) {
            return;
        }
        let is_held = w.pull.is_some() || w.brush.is_some();
        if w.ends.is_none() || is_held && w.took > SLOW {
            return;
        }
        let began = Instant::now();
        let (block, raised) = (Arc::clone(&w.block), w.is_raised);
        let (known, road) = (
            w.ways[usize::from(raised)],
            w.ends.as_ref().and_then(|e| e.way),
        );
        let has_stand = w.stand.is_some();
        let BlockName { environment, id } = block.base;
        let done = self.with_the_game(|game| {
            let way =
                known.unwrap_or_else(|| Course::find_along(game, environment, id, raised, road));
            let place = way.unwrap_or(Place::beside_the_plain_road(environment, id, raised));
            let stand = (!has_stand).then(|| Stand::new(game, &block, place));
            Ok((way, stand, try_out(game, &block, way)))
        });
        let Some(w) = &mut self.shaper.work else {
            return;
        };
        let is_other = w
            .tried_for
            .as_ref()
            .is_none_or(|b| b.heights != block.heights || b.grounds != block.grounds);
        w.tried_for = Some(Arc::clone(&block));
        match done {
            Ok((way, stand, tried)) => {
                w.ways[usize::from(raised)] = Some(way);
                w.tried = Some(tried);
                if let Some(stand) = stand {
                    w.stand = Some(stand);
                    self.show_the_stand();
                }
            }
            Err(e) => w.tried = Some(Err(e)),
        }
        if is_other || !has_stand {
            self.dress_the_block();
        }
        if let Some(w) = &mut self.shaper.work {
            w.drawn = None;
            // The first time it is read and placed as well.
            if has_stand {
                w.took = began.elapsed();
            }
        }
        self.screen.render_needed = true;
    }

    /// Loads the small track.
    fn show_the_stand(&mut self) {
        let (DataState::Ready(data), Some(w)) = (&self.state, &mut self.shaper.work) else {
            return;
        };
        let stand = match &w.stand {
            Some(Ok(stand)) => stand,
            Some(Err(e)) => {
                self.open_error = Some(e.clone());
                return;
            }
            None => return,
        };
        let track = &stand.track;
        let time = track.table.time_of_day;
        match data.library.scene(track.table.environment, time) {
            Ok(scene) => {
                let code = &data.library.catalog.code;
                let plan = scene::plan(track, &scene, code, &data.no_cull);
                let beside = self.screen.picture.shown.is_some();
                self.open_error = None;
                self.screen.start(Stage::new(plan, time), beside);
            }
            Err(e) => self.open_error = Some(e.to_string()),
        }
    }

    /// The model of the block as it is now, in the picture.
    fn dress_the_block(&mut self) {
        let Some(w) = &mut self.shaper.work else {
            return;
        };
        let Some(Ok(stand)) = &w.stand else { return };
        let picture = &self.screen.picture;
        // The one that is loaded is the one of this track.
        let stage = picture.loading.as_ref().or(picture.shown.as_ref());
        let Some(colours) = stage.map(|s| s.plan.colours()) else {
            return;
        };
        let own = w.tried.as_ref().and_then(|t| t.as_ref().ok()?.own.clone());
        let catalog = &w.kit.library().catalog;
        let read = |p: &str| picture.read(p);
        let made = stand.look(&w.block, own.as_deref(), colours, catalog, &read);
        let made = made.and_then(|(model, counts)| {
            w.counts = Some(counts);
            let Some(gpu) = &self.screen.gpu else {
                return Ok(None);
            };
            let mut renderer = gpu.shared.renderer.borrow_mut();
            let model = OwnModel::new(&model, &mut renderer)?;
            Ok(Some(Worn {
                pieces: Rc::from([stand.piece]),
                instead_of: stand.instead_of.clone(),
                model: Rc::new(model),
            }))
        });
        match made {
            Ok(worn) => self.screen.picture.wear(worn.into_iter().collect()),
            Err(e) => {
                self.screen.picture.wear(Vec::new());
                w.tried = Some(Err(e));
            }
        }
    }
}
