//! What the Tracks view does with a block of somebody's own ([`super::my_block`]): it finds a track that has it, goes there, and says above the picture whose look it is.

use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::blocks::{BlockFile, BlockName, Look, Recipe};
use tmds_core::build::Fits;
use tmds_core::tracks::TrackKind;
use tmds_core::tracks::{self as core, Track, TrackSource};
use tmds_models::open::{Game, LookAt, Opening, StandsFor, Subject, look_stands_for, open};
use tmds_models::race_colours;

use super::camera::{self, Mode};
use super::my_block::{ChangedBlock, MyBlock, Source};
use super::picture::COLLISION;
use super::{DataState, TracksView, scene};
use crate::model_view::camera::Orbit;

/// With more triangles than this, all of its places together, a computer without a graphics card of its own does not manage 60 pictures a second for long: a new one
/// takes 8 ms for a picture with 1.1 million of them, and 35 ms with 6.5 million (measured, `docs/studio/model-import.md` 13).
const MANY: usize = 2_000_000;

/// So many times, in words.
fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

impl TracksView {
    /// Shows it wherever the block stands: on the open track, or else on the first of the game's that has it.
    pub(super) fn show_my_block(&mut self, file: Rc<ChangedBlock>) {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        let DataState::Ready(data) = &self.state else {
            return;
        };
        let catalog = &data.library.catalog;
        let Some(stands_for) = StandsFor::new(&file.subject, catalog) else {
            return;
        };
        let road_has_moved = self.has_moved_the_road(&file);
        let block = MyBlock::new(file, stands_for, catalog, road_has_moved);
        self.show_wherever_it_stands(block);
    }

    /// The same for a whole block: seen and driven on (own-blocks.md 8).
    ///
    /// # Errors
    /// Why it can't be used, in words.
    pub(super) fn use_own_block(&mut self, file: &Rc<BlockFile>) -> Result<(), String> {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        let block = self.block_of(file)?;
        self.show_wherever_it_stands(block);
        Ok(())
    }

    fn block_of(&self, file: &Rc<BlockFile>) -> Result<MyBlock, String> {
        let DataState::Ready(data) = &self.state else {
            return Err("the game's tracks can't be read".into());
        };
        let catalog = &data.library.catalog;
        file.fits(catalog).map_err(|e| e.to_string())?;
        let name = file.stands_for();
        let recipe = file.recipe().and_then(Result::ok);
        let is_of_it =
            |r: &Recipe| r.is_understood() && r.base == tmds_core::blocks::Base::Game(name);
        let recipe = recipe.filter(is_of_it).map(Rc::new);
        let is_painted = recipe.as_ref().is_some_and(|r| r.grounds.is_some());
        let turn = if is_painted { self.way_of(name) } else { 1 };
        let mut seen = [None, None];
        for (is_raised, seen) in [false, true].into_iter().zip(&mut seen) {
            let part = file.block.part(is_raised);
            // A look that came out of the recipe is in the file for others. Here the recipe counts: it is seen in the light of each time of day.
            let is_ours = |l: &Look| {
                recipe
                    .as_ref()
                    .is_some_and(|r| r.has_made_look(is_raised, l))
            };
            if let Some(look) = part.look.as_ref().filter(|l| !is_ours(l)) {
                let opened = open(look.bytes(), &Opening::default());
                let opened = opened.map_err(|e| format!("its look can't be opened: {e}"))?;
                let at = LookAt {
                    environment: name.environment,
                    id: name.id,
                    raised: is_raised,
                    far: false,
                };
                let stands_for = self.with_game(|game| look_stands_for(&opened, at, game));
                let stands_for = stands_for.flatten().ok_or("the game has no such block")?;
                let subject = Subject::Block {
                    environment: name.environment,
                    id: name.id,
                    turn: 0,
                    raised: is_raised.then_some(0),
                };
                let changed = ChangedBlock {
                    bytes: look.bytes().to_vec(),
                    opened: Rc::new(opened),
                    subject,
                    leaves_colours: false,
                    painted: Default::default(),
                };
                *seen = Some(Source::Glb(Rc::new(changed), stands_for));
            } else if let (Some(shape), Some(recipe)) = (&part.shape, &recipe)
                && recipe.has_made(is_raised, shape)
            {
                *seen = Some(Source::Lifted {
                    name,
                    is_raised,
                    recipe: Rc::clone(recipe),
                    turn,
                    library: Arc::clone(&data.library),
                });
            }
        }
        Ok(MyBlock::of_file(Rc::clone(file), seen))
    }

    /// The way the road of a block of the game goes. Where nobody has worked it out yet, that takes a few hundredths of a second, once for each environment.
    pub(super) fn way_of(&self, name: BlockName) -> u8 {
        let kit = self.playback.state().building.kit().cloned();
        let (Some(kit), Some(rom), DataState::Ready(data)) = (kit, &self.rom, &self.state) else {
            return 1;
        };
        if kit.fits(name.environment).is_none() {
            let fits =
                rom.with_views(|_, vfs| Fits::from_game(&data.library, vfs, name.environment));
            if let Ok(Ok(fits)) = fits {
                kit.set_fits(fits);
            }
        }
        let block = kit.to_change(name, "".into());
        let ends = block.and_then(|b| kit.ends_of(&b));
        ends.map_or(1, |e| e.turn())
    }

    fn show_wherever_it_stands(&mut self, block: MyBlock) {
        let last = self.screen.picture.my_block.as_ref();
        let was_shown = last.is_some_and(|b| b.is_in_place_of(&block));
        self.wear(Some(block));
        if self.opened.is_none()
            && let Some(last) = TrackSource::parse(&self.last_track)
        {
            self.open(last);
            self.reveal = true;
        }
        let [here, others] = self.my_block_places();
        // Whoever has made the next version of it wants to see that from where they looked at the last one. And nobody is taken off a track on which they drive.
        if self.is_driving() || was_shown && here > 0 {
            return;
        }
        if here > 0 {
            self.look_at_my_block(0);
        } else if others == 0 {
            self.go_to_my_block();
        }
    }

    /// Shows this block on the open track and on every other that is opened, or none any more. Another look alone changes nothing that the session knows of a track,
    /// so whoever drives drives on. With another ground it is another track, with other ghosts.
    pub(super) fn wear(&mut self, block: Option<MyBlock>) {
        self.screen.picture.my_block = block;
        if let Some(o) = &self.opened {
            let track = self.dressed(&o.bare);
            let has_own = |t: &Track| t.placement.has_own_ground();
            if has_own(&track) || has_own(&o.track) {
                if let Some(source) = self.selected {
                    self.place(source, Some(self.time_of_day));
                    self.open_ghosts();
                    self.bring_cameras();
                }
                return;
            }
            let (markers, _) = scene::markers(&track);
            let marked = (Arc::clone(&track), markers);
            self.screen.picture.set_track(Some(marked));
            if let Some(o) = &mut self.opened {
                o.track = track;
            }
        }
        self.screen.render_needed = true;
    }

    /// Somebody has changed the block that the tracks wear, or made one of their own out of it: from now on it is the new one. `false`: not while somebody drives, or the ground would change under
    /// them.
    pub(super) fn wear_next_version(&mut self, file: &Rc<BlockFile>) -> bool {
        let worn = self.screen.picture.my_block.as_ref();
        let Some(worn) = worn.and_then(|b| b.file.as_ref()) else {
            return true;
        };
        let is_made_of_it = file.based_on.first().is_some_and(|b| b.id == worn.id);
        if worn.id != file.id && !is_made_of_it || worn.block == file.block {
            return true;
        }
        if self.is_driving() {
            return false;
        }
        match self.block_of(file) {
            Ok(block) => self.wear(Some(block)),
            Err(e) => log::warn!("the next version of a block on the track: {e}"),
        }
        true
    }

    /// The same, unless one would drive on it.
    pub(super) fn dressed_in_looks(&self, bare: &Arc<Track>) -> Arc<Track> {
        let block = self.screen.picture.my_block.as_ref();
        match block.is_some_and(MyBlock::has_shape) {
            true => Arc::clone(bare),
            false => self.dressed(bare),
        }
    }

    /// Below the name of a track that has another ground than the game's.
    pub(super) fn with_which_block(&self) -> Option<String> {
        let o = self.opened.as_ref()?;
        let block = self.screen.picture.my_block.as_ref()?;
        let file = block.file.as_ref()?;
        let has_it = o.track.placement.has_own_ground();
        has_it.then(|| format!("With \"{}\" in place of {}", file.name, file.stands_for()))
    }

    /// A track with somebody's own block on it, wherever the game's stands.
    pub(super) fn dressed(&self, bare: &Arc<Track>) -> Arc<Track> {
        let block = self.screen.picture.my_block.as_ref().map(|b| &b.block);
        let (Some(block), Some(rom), DataState::Ready(data)) = (block, &self.rom, &self.state)
        else {
            return Arc::clone(bare);
        };
        let blocks = [Arc::clone(block)];
        let dressed = rom.with_views(|_, vfs| bare.wearing(&data.library, vfs, &blocks));
        match dressed.map(|t| t.map_err(|e| e.to_string())) {
            Ok(Ok(track)) => Arc::new(track),
            Ok(Err(e)) | Err(e) => {
                log::warn!("a block of somebody's own on the track: {e}");
                Arc::clone(bare)
            }
        }
    }

    /// Opens the first track that has it, or finds that there is none.
    fn go_to_my_block(&mut self) {
        let first = self.first_with_my_block();
        if let Some(b) = &mut self.screen.picture.my_block {
            b.is_nowhere = first.is_none();
        }
        if let Some(first) = first {
            self.own.leave();
            self.open(first);
            self.reveal = true;
            self.look_at_my_block(0);
        }
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(super) fn my_block_count(&self) -> usize {
        self.my_block_places()[0]
    }

    fn has_moved_the_road(&self, file: &ChangedBlock) -> bool {
        let moved = self.with_game(|game| file.opened.road_has_moved(&file.subject, game));
        // Without a shape to drive on there is nothing that could have moved.
        moved.and_then(Result::ok).unwrap_or(false)
    }

    /// What of the game a `.glb` is held against.
    pub(super) fn with_game<T>(&self, f: impl FnOnce(&Game<'_>) -> T) -> Option<T> {
        let DataState::Ready(data) = &self.state else {
            return None;
        };
        let read = |p: &str| self.library.read(p);
        let colours = race_colours(&read).ok()?;
        let rom = self.rom.as_ref()?;
        let cars = rom.with_views(|_, vfs| tmds_core::cars::CarLibrary::from_vfs(vfs).ok());
        let cars = cars.ok()??;
        Some(f(&Game {
            catalog: &data.library.catalog,
            cars: &cars,
            colours: &colours,
            read: &read,
        }))
    }

    /// How often the open track has it, and how often in its other form.
    fn my_block_places(&self) -> [usize; 2] {
        let block = self.screen.picture.my_block.as_ref();
        let both = block.zip(self.opened.as_ref());
        both.map_or([0; 2], |(b, o)| b.count(&o.track))
    }

    /// The first of the game's tracks, in the order of the list, that has the block in this form.
    fn first_with_my_block(&self) -> Option<TrackSource> {
        let DataState::Ready(data) = &self.state else {
            return None;
        };
        let block = self.screen.picture.my_block.as_ref()?;
        let here = Some(block.block.environment);
        let own = [Arc::clone(&block.block)];
        let has_it = |s: &TrackSource| {
            let track = self.rom.as_ref()?.with_views(|_, vfs| {
                // The table is read much faster than a track is placed.
                let path = core::resolve_script(vfs, &s.name())?;
                let bytes = vfs.read_path(&path).ok()?;
                let table = core::evaluate_chunk(&path, &bytes).ok()?;
                let table = core::read_track_table(&table, &path).ok()?;
                let is_there = table.pieces.iter().any(|p| p.id == block.block.stands_for);
                let track = is_there.then(|| data.library.load(vfs, s, self.options));
                track?.ok()?.wearing(&data.library, vfs, &own).ok()
            });
            (block.count(&track.ok()??)[0] > 0).then_some(())
        };
        let all = data.entries.iter();
        let all = all.filter(|e| e.header.as_ref().ok().map(|h| h.environment) == here);
        let mut all = all.map(|e| e.source);
        all.find(|s| has_it(s).is_some())
    }

    /// Puts the camera in front of the nth of them.
    pub(super) fn look_at_my_block(&mut self, n: usize) {
        let (Some(o), Some(block)) = (&self.opened, &self.screen.picture.my_block) else {
            return;
        };
        let placement = &o.track.placement;
        let pieces = placement.pieces.iter();
        let mut mine = pieces.filter(|p| block.is_worn_by(placement, p));
        let Some(piece) = mine.nth(n) else { return };
        // The cells that it fills: it need not have been drawn yet.
        let at = scene::transform(&piece.matrix).translation;
        let half = [24.0, 10.0, 24.0];
        let around = (
            std::array::from_fn(|k| at[k] - if k == 1 { 0.0 } else { half[k] }),
            std::array::from_fn(|k| at[k] + half[k]),
        );
        self.set_mode(Mode::Overview);
        self.orbit = Orbit::fitted(Some(around));
        camera::keep_above_ground(&mut self.orbit);
        self.orbit_untouched = false;
        self.camera_chosen = true;
        self.screen.render_needed = true;
        self.my_block_seen = self.opened.as_ref().map(|o| (o.track.source, n));
    }

    /// The quiet line above the picture: that a block here is somebody's own, and the way back. What else there is to know comes to whoever points at it.
    pub(super) fn my_block_line(&mut self, ui: &mut egui::Ui) {
        let Some(block) = &self.screen.picture.my_block else {
            return;
        };
        if self.opened.is_none() {
            return;
        }
        let [here, others] = self.my_block_places();
        let (is_shown, road_has_moved) = (block.is_shown, block.road_has_moved);
        let (is_raised, is_nowhere) = (block.is_raised(), block.is_nowhere);
        let all = here * block.triangles;
        let error = block.error.clone().filter(|_| here > 0 && is_shown);
        let is_drawn = here > 0 && error.is_none();
        let on = self.opened.as_ref().map(|o| &o.track);
        let has_shape = block.has_shape();
        let is_unseen = has_shape && on.is_some_and(|t| block.is_unseen(&t.placement));
        let name = block.file.as_ref().map(|f| f.name.clone());
        let is_puzzle = has_shape
            && on.is_some_and(|t| !matches!(t.source.kind, TrackKind::Race | TrackKind::Platform));
        enum Click {
            Switch,
            Next,
            Go,
            Shapes,
            Away,
        }
        let mut click = None;
        let mut button = |ui: &mut egui::Ui, text: &str, hover: &str, what: Click| {
            let is_large = crate::phone::is_for_fingers(ui.ctx());
            let shown = egui::Button::new(text);
            let shown = if is_large { shown } else { shown.small() };
            if ui.add(shown).on_hover_text(hover).clicked() {
                click = Some(what);
            }
        };
        let held = crate::phone::held(ui.ctx());
        let is = match (&name, is_shown) {
            (Some(name), _) if has_shape => {
                format!("\"{name}\" is here {}. You drive on it.", times(here))
            }
            (Some(name), true) => {
                format!("\"{name}\" is here {}. Only its look is new.", times(here))
            }
            (None, true) => format!(
                "Your block is here {}. Only its look is yours.",
                times(here)
            ),
            (_, false) => format!("The game's block is here {}. Yours is hidden.", times(here)),
        };
        let is_above = held == crate::phone::Held::Upright && here > 0 && error.is_none();
        const MOVED: &str =
            "You have moved the road or a wall. Cars still drive where the game's was.";
        const UNSEEN: &str =
            "It has no look of its own: you see the game's block, and drive on its shape.";
        let (long, short, why) = match is_unseen {
            true => (
                UNSEEN,
                "You see the game's block there.",
                "Where the two differ, cars float or sink in.",
            ),
            false => (
                MOVED,
                "Cars still drive where the game's road was.",
                "The game's road is not drawn there. Cars go through whatever you have added.",
            ),
        };
        let has_shapes = here > 0 && is_unseen || is_drawn && road_has_moved;
        let is_on = self.show[COLLISION];
        if is_above {
            ui.label(&is);
            if has_shapes {
                // In one line.
                ui.label(short);
            }
        }
        let mut shapes_too = false;
        ui.horizontal_wrapped(|ui| {
            if is_above {
                // All of them in one row.
                ui.spacing_mut().button_padding.x = 7.0;
            }
            if let Some(e) = &error {
                ui.colored_label(ui.visuals().warn_fg_color, e);
            } else if here > 0 {
                let mut more = match has_shape {
                    true => "That makes it a track of its own: without the game's medals and ghosts, and with its own best times. The game's track stays as it was.",
                    false => "Cars drive on the game's block. Times, medals and ghosts stay as they are.",
                }
                .to_owned();
                if others > 0 {
                    let place = if is_raised { "on the ground" } else { "above the ground" };
                    more.push_str(&format!(
                        " The same block is here {} more {place}, with another model. That stays the game's.",
                        times(others)
                    ));
                }
                // On its side all of it has one row: the page of the block says the rest.
                let first = is.split_inclusive('.').next().unwrap_or(&is);
                let is = if held == crate::phone::Held::Lying { first } else { &is };
                if !is_above {
                    ui.label(is).on_hover_text(more);
                }
                let (text, hover) = match is_shown {
                    true => ("Show the game's", "Show the game's own block again, to compare"),
                    false => ("Back to your block", "Show yours again"),
                };
                // Whoever drives on it would drive on something that nobody sees.
                if !has_shape {
                    button(ui, text, hover, Click::Switch);
                }
                if here > 1 {
                    let hover = "Put the camera in front of the next place where it stands";
                    button(ui, "Next one", hover, Click::Next);
                }
            } else if is_puzzle && others > 0 {
                ui.label("On a puzzle nobody can drive on a block of their own yet, so the game's is here.");
            } else {
                if others > 0 {
                    ui.label(if is_raised {
                        "This track has your block only on the ground. You have changed the one above it."
                    } else {
                        "This track has your block only above the ground. You have changed the one on the ground."
                    });
                }
                if is_nowhere {
                    ui.label("None of the game's tracks has this block.");
                } else {
                    if others == 0 {
                        ui.label("Your block isn't on this track.");
                    }
                    let hover = "Open the first of the game's tracks that has it";
                    button(ui, "Go to one that has it", hover, Click::Go);
                }
            }
            button(ui, "Take it away", "Show the game's own blocks only", Click::Away);
            let shapes = egui::Button::new("Collision shapes").selected(is_on);
            shapes_too = is_above && has_shapes && ui.add(shapes).clicked();
        });
        if shapes_too {
            click = Some(Click::Shapes);
        }
        // Also while it is hidden: the picture below is not to jump.
        if has_shapes && !is_above {
            ui.horizontal_wrapped(|ui| {
                ui.label(long).on_hover_text(why);
                let shapes = egui::Button::new("Collision shapes");
                let is_large = crate::phone::is_for_fingers(ui.ctx());
                let shapes = if is_large { shapes } else { shapes.small() };
                let shapes = ui.add(shapes.selected(self.show[COLLISION]));
                let hover = "Show or hide what cars really drive on and bump into";
                if shapes.on_hover_text(hover).clicked() {
                    click = Some(Click::Shapes);
                }
            });
        }
        if is_drawn && all > MANY {
            let warn = ui.visuals().warn_fg_color;
            let text = format!(
                "{:.1} million triangles together: the picture can stutter.",
                all as f64 / 1e6
            );
            let hover =
                "That is too much for many computers. A block of the game has some hundred.";
            ui.colored_label(warn, text).on_hover_text(hover);
        }
        match click {
            None => {}
            Some(Click::Switch) => {
                if let Some(b) = &mut self.screen.picture.my_block {
                    b.is_shown = !b.is_shown;
                }
            }
            Some(Click::Next) => {
                let track = self.opened.as_ref().map(|o| o.track.source);
                let last = self.my_block_seen.filter(|(on, _)| Some(*on) == track);
                self.look_at_my_block(last.map_or(0, |(_, n)| (n + 1) % here.max(1)));
            }
            Some(Click::Go) => self.go_to_my_block(),
            Some(Click::Shapes) => self.show[COLLISION] = !self.show[COLLISION],
            Some(Click::Away) => self.wear(None),
        }
        self.screen.render_needed |= click.is_some();
    }

    /// Whether somebody's own block is in the picture now.
    pub(super) fn has_my_block(&self) -> bool {
        let block = self.screen.picture.my_block.as_ref();
        block.is_some_and(|b| b.is_shown && b.error.is_none()) && self.my_block_places()[0] > 0
    }
}
