//! A track drawn from a description: which cars, lines and overlays, and through which camera ([`Frame`]).
//!
//! It holds what is on the GPU for that and draws into any target of any size, with or without a window. It knows nothing of who
//! drives, of clocks, panels or egui, and must not learn it: a picture for a file, a video or a hundred cars is drawn by the same code.
//!
//! In this order: [`TrackPicture::set_track`] and [`TrackPicture::start`], [`TrackPicture::load`] until nothing is loading any more,
//! [`TrackPicture::load_car`] until it has nothing to do, [`HeldLines::put`] for each line, [`HeldOver::put`] for each sign, and for every frame
//! [`TrackPicture::upload_overlays`] and [`TrackPicture::render`]. [`super::screen::Screen`] does the frame's part for a window.
//!
//! **Nothing here fails aloud.** Whoever draws without a [`super::screen::Screen`] has to do what that does:
//!
//! - call [`TrackPicture::drop_failed`] before each frame. What did not fit on the GPU is known only some time after its upload on the
//!   web, and a frame with it in it is lost as a whole;
//! - look at [`TrackPicture::errors`], the lines' [`HeldLines::error`] and [`Garage::problems`] after each frame: the picture is empty, or
//!   without its lines or cars, and nothing else says so.

use std::sync::Arc;

use tmds_core::pieces::Environment;
use tmds_core::tracks::Track;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{
    self as tr, Camera, GpuOverlay, LineOverlay, OffscreenTarget, OverlayDraw, Renderer, Wireframe,
};
use web_time::Duration;

use super::fit::{Fit, fit};
use super::garage::{Alike, Car, Garage, alike, far_first, near_and_many};
use super::held_lines::{HeldLines, LineDraw};
use super::held_over::{HeldOver, PictureDraw};
use super::held_strands::{BundleDraw, HeldStrands};
use super::in_place::{InPlace, Stand, Worn};
use super::my_block::MyBlock;
use super::physics::held::HeldLab;
use super::scene::{self, Converter, Lamp};
use super::smoke::{PuffDraw, Smoke};
use super::stage::Stage;
use crate::model_view::library::Library;

/// Overlay slots.
pub const MARKERS: usize = 0;
pub const GRID: usize = 1;
pub const COLLISION: usize = 2;

/// The cars of a frame.
#[derive(Clone, Copy, Default)]
pub struct Cars<'a> {
    /// Whose cars they are. Nothing is drawn while those of another environment are loaded.
    pub env: Option<Environment>,
    /// The near model with its wheels.
    pub detailed: bool,
    pub cars: &'a [Car],
    /// Those that are drawn together in any case.
    pub many: &'a [Alike],
}

/// What a frame shows. By default nothing but the track, without haze, from outside: whoever adds a field gives it a default that changes
/// nothing for the others.
#[derive(Clone, Copy, Default)]
pub struct Frame<'a> {
    pub camera: Camera,
    /// Where the pieces' distances are measured from, for the order they are drawn in.
    pub origin: [f32; 3],
    /// Close to the road, as the game's cameras: with their clip planes, and what they never see is left out.
    pub close: bool,
    /// Cleared to transparent black, as the game does. Its cameras never see that, but others can: then the haze's colour is better.
    pub clears_black: bool,
    /// Which lamp of the start is lit.
    pub lamp: Lamp,
    pub haze: bool,
    /// How far the sky has turned; `None` for how the track's time of day has it at the start.
    pub sky_angle: Option<i32>,
    pub wireframe: bool,
    /// By [`MARKERS`], [`GRID`] and [`COLLISION`]; and whether they show through the track.
    pub overlays: [bool; 3],
    pub overlays_through: bool,
    pub lines: &'a [LineDraw],
    /// Thousands of thin lines, below those.
    pub strands: &'a [BundleDraw],
    pub cars: Cars<'a>,
    /// What the cars' tyres let go.
    pub smoke: &'a [PuffDraw],
    /// Over all of it, the last one on top. [`HeldOver`] has them.
    pub over: &'a [PictureDraw],
    /// Drawn with this share of the pixels in each direction, all but what is over it (`fewer.rs`). `None`: with all.
    pub share: Option<f32>,
}

/// What went wrong with the overlays and the frame. The lines have their own ([`HeldLines::error`]).
#[derive(Default)]
pub struct Errors {
    pub overlay: Option<String>,
    pub render: Option<String>,
    /// Why models that were made here are not shown ([`TrackPicture::wear`]). The game's are there then.
    pub worn: Option<String>,
}

/// What has turned out not to fit since the last [`TrackPicture::take_failed`]. It is not tried again by itself: whoever wants it shown
/// should stop, or it is uploaded again and again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Failed {
    pub overlays: [bool; 3],
    pub lines: bool,
}

pub struct TrackPicture {
    library: Library,
    /// What the overlays are made of.
    track: Option<(Arc<Track>, LineOverlay)>,
    converter: Converter,
    /// The complete stage, and the one being loaded (drawn itself while there is no complete one).
    pub shown: Option<Stage>,
    pub loading: Option<Stage>,
    pub overlays: [Option<GpuOverlay>; 3],
    pub garage: Garage,
    smoke: Smoke,
    pub lines: HeldLines,
    pub strands: HeldStrands,
    pub over: HeldOver,
    /// A block of somebody's own in place of the game's.
    pub my_block: Option<MyBlock>,
    /// See [`TrackPicture::wear`].
    worn: Vec<Worn>,
    /// What the physics lab shows of a step. Empty while it is closed.
    pub lab: HeldLab,
    pub errors: Errors,
    failed: [bool; 3],
}

impl TrackPicture {
    /// `library`: the game's files.
    pub fn new(library: Library) -> Self {
        Self {
            library,
            track: None,
            converter: Converter::default(),
            shown: None,
            loading: None,
            overlays: [None, None, None],
            garage: Garage::default(),
            smoke: Smoke::default(),
            lines: HeldLines::default(),
            strands: HeldStrands::default(),
            over: HeldOver::default(),
            my_block: None,
            worn: Vec::new(),
            lab: HeldLab::default(),
            errors: Errors::default(),
            failed: [false; 3],
        }
    }

    /// The same track for a film. `None`: it is not all there yet. The marks at its start, checkpoints and finish are made anew, as is what belongs to cars and lines.
    pub fn for_film(&self) -> Option<Self> {
        // A new field does not compile until somebody has decided about it.
        let Self {
            library,
            shown,
            loading,
            // As it is in the window.
            my_block,
            worn,
            track: _,
            converter: _,
            overlays: _,
            garage: _,
            smoke: _,
            lines: _,
            strands: _,
            over: _,
            lab: _,
            errors: _,
            failed: _,
        } = self;
        let mut new = Self::new(library.clone());
        new.shown = Some(shown.as_ref().filter(|_| loading.is_none())?.shared());
        new.my_block.clone_from(my_block);
        new.worn.clone_from(worn);
        Some(new)
    }

    /// A file of the game.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.library.read(path)
    }

    // --- the track ------------------------------------------------------------------------------------------

    /// Another track, or the same one placed anew, with the lines that mark its start, checkpoints and finish. Its models come with
    /// [`TrackPicture::start`].
    pub fn set_track(&mut self, track: Option<(Arc<Track>, LineOverlay)>) {
        self.track = track;
        self.overlays = [None, None, None];
        self.errors.overlay = None;
    }

    /// The lines that mark the start, the checkpoints and the finish.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn markers(&self) -> &LineOverlay {
        &self.track.as_ref().expect("a track is open").1
    }

    /// Starts loading a stage, with the models the current ones share with it. `beside`: the current picture stays until it is
    /// complete.
    pub fn start(&mut self, mut stage: Stage, beside: bool) {
        self.errors.render = None;
        for old in self.shown.iter().chain(&self.loading) {
            stage.reuse(old);
        }
        if !beside {
            self.shown = None;
        }
        self.loading = Some(stage);
    }

    /// Models that were made here, in place of the game's at some pieces, instead of those from before. Whoever places the track anew has to say anew which pieces those are, and at
    /// another time of day they have to be made anew.
    pub fn wear(&mut self, worn: Vec<Worn>) {
        self.worn = worn;
        self.errors.worn = None;
    }

    pub fn worn(&self) -> &[Worn] {
        &self.worn
    }

    /// No track is shown.
    pub fn close(&mut self) {
        self.shown = None;
        self.loading = None;
    }

    /// Loads the next models, for at most `budget` (at least one). Without a renderer they are only converted. Whether there was
    /// anything to do.
    pub fn load(&mut self, renderer: Option<&mut Renderer>, budget: Duration) -> bool {
        let Some(stage) = &mut self.loading else {
            return false;
        };
        let library = &self.library;
        stage.load(&mut self.converter, &|p| library.read(p), renderer, budget);
        if stage.is_loaded() {
            self.shown = self.loading.take();
        }
        true
    }

    /// The stage to draw: the complete one, or the one being loaded when there is none.
    pub fn stage(&self) -> Option<&Stage> {
        self.shown.as_ref().or(self.loading.as_ref())
    }

    /// Where the sky begins and how fast it turns, if it does at this time of day.
    pub fn sky(&self) -> Option<(i32, i32)> {
        let plan = &self.stage()?.plan;
        (plan.sky_spin != 0).then_some((plan.sky_angle, plan.sky_spin))
    }

    // --- cars -----------------------------------------------------------------------------------------------

    /// The light the cars are made for: the complete stage's.
    fn light(&self) -> Option<RaceConfig> {
        self.shown.as_ref().map(|s| s.plan.config)
    }

    /// Loads one more thing that cars with these skins need. Whether there was one.
    pub fn load_car(
        &mut self,
        renderer: Option<&mut Renderer>,
        env: Environment,
        detailed: bool,
        skins: impl IntoIterator<Item = u8>,
    ) -> bool {
        let Some(light) = self.light() else {
            return false;
        };
        let library = &self.library;
        let read = |p: &str| library.read(p);
        let mut renderer = renderer;
        let any = self
            .garage
            .step(env, light, detailed, skins, &read, renderer.as_deref_mut());
        self.smoke.step(light, &read, renderer);
        any
    }

    // --- a frame --------------------------------------------------------------------------------------------

    /// Uploads the overlays that are `wanted` and not there yet. Whether there were any.
    pub fn upload_overlays(&mut self, renderer: &mut Renderer, wanted: [bool; 3]) -> bool {
        let Some((track, markers)) = &self.track else {
            return false;
        };
        let mut any = false;
        for slot in [MARKERS, GRID, COLLISION] {
            if !wanted[slot] || self.overlays[slot].is_some() {
                continue;
            }
            let built = match slot {
                MARKERS => Ok(markers.clone()),
                GRID => Ok(scene::grid_overlay(track)),
                _ => scene::collision_overlay(track, &|p| self.library.read(p)),
            };
            let uploaded =
                built.and_then(|l| renderer.upload_overlay(&l).map_err(|e| e.to_string()));
            match uploaded {
                Ok(g) => self.overlays[slot] = Some(g),
                Err(e) => {
                    self.failed[slot] = true;
                    self.errors.overlay = Some(format!("These lines cannot be shown: {e}"));
                }
            }
            any = true;
        }
        any
    }

    /// Leaves out the models and lines that turned out not to fit, wherever they are used by now (on the web that is known a frame or
    /// so after their upload). Whether there were any.
    pub fn drop_failed(&mut self) -> bool {
        let mut any = false;
        for stage in self.shown.iter_mut().chain(&mut self.loading) {
            any |= stage.drop_failed();
        }
        any |= self.my_block.as_mut().is_some_and(MyBlock::drop_failed);
        if let Some(e) = self.worn.iter().find_map(Worn::error) {
            self.worn.clear();
            self.errors.worn = Some(e);
            any = true;
        }
        for (g, failed) in self.overlays.iter_mut().zip(&mut self.failed) {
            if let Some(e) = g.as_ref().and_then(|g| g.work().error()) {
                *g = None;
                *failed = true;
                self.errors.overlay = Some(format!("These lines cannot be shown: {e}"));
                any = true;
            }
        }
        any | self.lines.drop_failed()
            | self.strands.drop_failed()
            | self.over.drop_failed()
            | self.lab.drop_failed()
            | self.garage.drop_failed()
            | self.smoke.drop_failed()
    }

    /// What has failed since the last call.
    pub fn take_failed(&mut self) -> Failed {
        Failed {
            overlays: std::mem::take(&mut self.failed),
            lines: self.lines.take_failed(),
        }
    }

    /// Draws a frame into `target`, whatever its size. Without a track nothing is drawn. What goes wrong is in
    /// [`TrackPicture::errors`].
    pub fn render(&mut self, renderer: &mut Renderer, target: &OffscreenTarget, f: &Frame<'_>) {
        let Some(stage) = self.shown.as_mut().or(self.loading.as_mut()) else {
            return;
        };
        stage.set_order(f.origin, f.close);
        stage.lamp = f.lamp;
        let mut world = stage.world;
        let mut places = [Vec::new(), Vec::new()];
        if let (Some(b), Some((track, _))) = (&mut self.my_block, &self.track) {
            places = b.places(track, &stage.plan);
            if places.iter().any(|p| !p.is_empty()) {
                let library = &self.library;
                let read = |p: &str| library.read(p);
                let colours = stage.plan.colours();
                b.light(colours, &places, &mut self.converter, &read, renderer);
                let gate = [false, true]
                    .into_iter()
                    .zip(&places)
                    .find_map(|(raised, all)| {
                        let mut specs = all.iter().map(|i| stage.plan.draws[*i].spec);
                        let is_gate =
                            |s: &usize| stage.plan.specs[*s].usage == scene::Use::StartGate;
                        Some((stage.models[specs.find(is_gate)?].as_ref()?, raised))
                    });
                b.prepare(gate);
                b.extend(&mut world, &stage.plan, &places);
            }
        }
        let worn: Vec<Vec<usize>> = self.worn.iter().map(|w| w.draws(&stage.plan)).collect();
        let hills: Vec<Vec<usize>> = stage.worn.iter().map(|w| w.draws(&stage.plan)).collect();
        for (w, draws) in self.worn.iter().zip(&worn) {
            w.extend(&mut world, &stage.plan, draws);
        }
        for (w, draws) in stage.worn.iter().zip(&hills) {
            w.extend(&mut world, &stage.plan, draws);
        }
        let mine = self.my_block.iter().flat_map(|b| b.stands(&places));
        let mine: Vec<_> = mine.map(|(s, p)| (s as &dyn InPlace, p)).collect();
        let has_mine = !mine.is_empty();
        let made = self.worn.iter().zip(&worn);
        let made = made.chain(stage.worn.iter().zip(&hills));
        let made = made.map(|(w, draws)| (&*w.model as &dyn InPlace, draws.as_slice()));
        let others = made.chain(mine).filter(|(_, draws)| !draws.is_empty());
        let others: Vec<Stand<'_>> = others.map(|(who, draws)| Stand { who, draws }).collect();
        let fit = fit(f.camera.eye, world, stage.sky_radius, f.close);
        let s = frame_scene(stage, f.camera, fit, f.clears_black, f.haze, f.wireframe);
        let overlays = self.overlays.iter().zip(f.overlays);
        let overlays = overlays.filter_map(|(g, on)| g.as_ref().filter(|_| on));
        let overlays = overlays.map(|g| OverlayDraw {
            depth_test: !f.overlays_through,
            ..OverlayDraw::new(g)
        });
        let overlays = overlays.chain(self.lab.draws());
        let draws: Vec<_> = overlays.chain(self.lines.draws(f.lines)).collect();
        let c = f.cars;
        let light = stage.plan.config;
        let (near, many) = near_and_many(c.cars, f.camera.eye);
        let (sorted, many) = (far_first(&near, f.camera.eye), alike(&many));
        let many: Vec<&Alike> = many.iter().chain(c.many).collect();
        self.garage.prepare(light, c.detailed, &sorted, &many);
        let crowds = self.garage.crowds(c.env, light, &many);
        let seen = (&sorted, f.camera.eye);
        let mut cars = self.garage.draws(c.env, light, c.detailed, seen);
        cars.extend(self.smoke.draws(&f.camera, f.smoke));
        // By their `drawOrder`: the smoke comes after the cars, but before those that can be seen through.
        cars.sort_by_key(|(order, _)| *order);
        // Too much in a picture is not drawn at all. The track is not to go because of somebody's block.
        let without = (!others.is_empty()).then(|| cars.clone());
        let mut instances = stage.instances(&f.camera, f.sky_angle, fit.sky, cars, &others);
        let mut too_much = None;
        if let Some(cars) = without
            && let Err(e) = tr::validate_instances(&instances)
        {
            too_much = Some(e.to_string());
            instances = stage.instances(&f.camera, f.sky_angle, fit.sky, cars, &[]);
        }
        let strands: Vec<_> = self.strands.draws(f.strands).collect();
        let many = tr::Many {
            crowds: &crowds,
            strands: &strands,
        };
        #[cfg(all(test, not(target_arch = "wasm32")))]
        super::draw_log::note(target, (&instances, &many), &s, &draws, f.over);
        let drawn = renderer.render_crowd(target, &instances, &many, &s, &draws);
        let drawn = drawn.and_then(|_| renderer.draw_over(target, &self.over.draws(f.over)));
        self.errors.render = drawn
            .err()
            .map(|e| format!("The track cannot be drawn: {e}"));
        if let Some(why) = too_much {
            if let Some(b) = self.my_block.as_mut().filter(|_| has_mine) {
                b.is_too_much(&why, places.iter().map(Vec::len).sum());
            }
            if worn.iter().any(|draws| !draws.is_empty()) {
                self.worn.clear();
                self.errors.worn = Some(why);
            }
            if !stage.worn.is_empty() {
                stage.worn.clear();
                stage.unworn = Some(super::hills::FLAT.into());
            }
        }
    }
}

/// The scene of a frame: the race's lights and fog for the stage's colours and the camera, with the clip planes of
/// `fit`. `game`: cleared as the game does.
pub fn frame_scene(
    stage: &Stage,
    mut camera: Camera,
    fit: Fit,
    game: bool,
    haze: bool,
    wire: bool,
) -> tr::Scene {
    camera.near = fit.near;
    camera.far = fit.far;
    let preset = Preset::Race(stage.plan.config);
    let mut s = preset.scene(camera);
    preset.update(&mut s);
    s.fog.enabled = haze;
    // The game clears to transparent black (the preset's), which its cameras never see behind the sky and the ground.
    // From high up a sliver between the ground's edge and the sky's lower rim can show: let it look like haze.
    if !game {
        s.clear_color = stage.plan.config.fog_color;
        s.clear_alpha = 31;
    }
    if wire {
        s.wireframe = Wireframe::Overlay;
    }
    s
}
