//! Cars view: the three cars with their 16 skins, as the game shows them in a race, to other racers, in the shop and on the
//! screen where a skin is chosen; prices; and a few figures that compare how the cars drive.
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]). The two config files are read once, the first time the view is
//! shown. A car's models are uploaded once per look and shared by its skins, which only bring their own picture
//! ([`draw`], which knows nothing of this view). What is chosen loads in the frame it is chosen in; the small pictures of
//! the list, all 16 drawn in one pass, follow within a time budget per frame. A frame is rendered only when something
//! changed or moves. The figures are in [`figures`].

pub mod draw;
pub mod figures;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
mod save_model;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod view_tests;

use std::collections::HashMap;
use std::rc::Rc;

use eframe::egui;
use tmds_core::cars::{
    self as core, CarLibrary, CarParts, CarPose, CarRig, CarScreen, FieldStatus, FieldValue, Look,
    PoseSource, RestPose, SKINS, Skin, SurfaceKind,
};
use tmds_core::pieces::Environment;
use tmds_render::math;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{self as tr, Camera, DrawInstance, ModelTransform, Rgb5, ViewMode, Wireframe};
use web_time::{Duration, Instant};

use crate::data_source::DataSource;
use crate::model_view::camera::{Orbit, Pointer, focus_ring};
use crate::model_view::{GpuView, Library, repaint_waker, scene_for, target_size};
use crate::rom_source::RomSource;
use crate::stays::{ENVIRONMENTS, Stays};
use crate::tracks::scene::{Bounds, corners, race_colours};
use crate::viewers::{Panels, SourceContext, SourceView};
use draw::{CarDraw, CarModel, Paint};

/// Time loading the skins' pictures for the list may take per frame (at least one per frame).
const LOAD_BUDGET: Duration = Duration::from_millis(12);
/// Largest offscreen target side, in pixels (as the model viewer).
const MAX_VIEW_SIDE: u32 = 4096;
/// The game's frame rate.
const FRAMES_PER_SECOND: f32 = 60.0;
/// Behind the car, except on the screen where a skin is chosen.
const BACKGROUND: Rgb5 = Rgb5::new(23, 25, 28);
const GROUND: Rgb5 = Rgb5::new(17, 18, 19);
const GROUND_RADIUS: f32 = 2.8;
/// The list's small pictures: columns, and points per picture.
const COLUMNS: usize = 2;
const TILE: egui::Vec2 = egui::vec2(104.0, 62.0);
/// How they are laid out in their one texture.
const SHEET: [usize; 2] = [4, 4];
/// Problems listed at most.
const MAX_SHOWN_PROBLEMS: usize = 12;

pub fn open(cx: &SourceContext) -> Box<dyn SourceView> {
    Box::new(CarsView::new(cx))
}

/// What a pose is made from.
struct Setup {
    rig: CarRig,
    rest: RestPose,
    /// Why `rest` is only the car with its wheels on the ground, not sunk on its springs.
    rest_error: Option<String>,
}

/// What is read once per ROM.
struct Data {
    library: CarLibrary,
    setups: [Setup; 3],
    figures: Vec<figures::Figure>,
    /// The race's daytime colours of each environment.
    race: Result<[RaceConfig; 3], String>,
}

impl Data {
    fn new(library: CarLibrary, race: Result<[RaceConfig; 3], String>) -> Self {
        let setups = Environment::ALL.map(|car| {
            let rig = library.rig(car);
            let (rest, rest_error) = match library.rest_pose(car) {
                Ok(r) => (r, None),
                Err(e) => {
                    let unsprung = RestPose {
                        car,
                        front: 0,
                        rear: 0,
                        origin_height: rig.radius[0].saturating_sub(rig.wheels[0][1]),
                        pitch: 0,
                    };
                    (unsprung, Some(e.to_string()))
                }
            };
            Setup {
                rig,
                rest,
                rest_error,
            }
        });
        Self {
            figures: figures::figures(&library),
            library,
            setups,
            race,
        }
    }
}

enum DataState {
    /// Not read yet: the first frame shows a message, the next reads.
    NotRead,
    Reading,
    Ready(Box<Data>),
    Failed(String),
}

/// What decides which models are uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    car: Environment,
    look: Look,
    /// With the stand ([`Look::SkinSelect`]).
    stand: bool,
    /// The race's colours instead of the car screens'.
    race_light: bool,
}

/// What can be done to the car as in a race.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Play {
    /// −1 (right) to 1 (left).
    steer: f32,
    /// 0 to 1: how far the car is pressed down on its springs.
    press: f32,
    rolling: bool,
    spin: [i32; 4],
}

/// What the buttons of the side panels say when pointed at.
const PANELS: [&str; 2] = [
    "Show or hide the list of cars and skins",
    "Show or hide what is known about this car",
];

struct CarsView {
    /// `None` only in tests without a ROM, which hand the view its data directly.
    rom: Option<Rc<RomSource>>,
    library: Library,
    state: DataState,
    car: Environment,
    /// 0..15.
    skin: u8,
    look: Look,
    stand: bool,
    ground: bool,
    /// Whether the race's light is used: on the game's car screens, and for the looks of a race ([`is_race`]).
    race_light: [bool; 2],
    wireframe: bool,
    turning: bool,
    play: Play,
    /// Fraction of a game frame the wheels have not turned for yet.
    clock: f32,
    orbit: Orbit,
    /// The camera must be set for a car or look that has just been chosen.
    refit: bool,
    gpu: Option<GpuView>,
    /// The list's small pictures.
    sheet: Option<GpuView>,
    /// What the sheet shows: a model, which skins have their paint, and how much of the model is missing.
    sheet_for: Option<(Key, u16, usize)>,
    sheet_error: Option<String>,
    models: Vec<(Key, CarModel)>,
    /// By the look whose file they come from, and the skin.
    paints: HashMap<(Look, u8), Paint>,
    floor: Option<tr::GpuModel>,
    /// Why there is no floor; it is tried again when something else is chosen.
    floor_error: Option<String>,
    render_needed: bool,
    render_error: Option<String>,
    /// Which side panels are open; unset until the first frame shows how much room there is.
    panels: Option<Panels>,
    /// The view's width in the last frame.
    width: f32,
    /// Bring the selected skin into view (it was not chosen by clicking it).
    reveal: bool,
    save_card: crate::model_view::save_card::SaveCard,
}

impl CarsView {
    fn new(cx: &SourceContext) -> Self {
        Self::with_source(
            Some(Rc::clone(&cx.rom)),
            Rc::clone(&cx.source),
            cx.render_state.as_ref(),
        )
    }

    fn with_source(
        rom: Option<Rc<RomSource>>,
        source: Rc<dyn DataSource>,
        render_state: Option<&eframe::egui_wgpu::RenderState>,
    ) -> Self {
        Self {
            rom,
            library: Library::new(Some(source)),
            state: DataState::NotRead,
            car: Environment::Stadium,
            skin: 0,
            look: Look::RaceNear,
            stand: true,
            ground: true,
            race_light: [false, true],
            wireframe: false,
            turning: true,
            play: Play::default(),
            clock: 0.0,
            orbit: Orbit::default(),
            refit: true,
            gpu: render_state.map(GpuView::new),
            sheet: render_state.map(GpuView::new),
            sheet_for: None,
            sheet_error: None,
            models: Vec::new(),
            paints: HashMap::new(),
            floor: None,
            floor_error: None,
            render_needed: true,
            render_error: None,
            panels: None,
            width: 0.0,
            reveal: false,
            save_card: Default::default(),
        }
    }

    /// Whether there is a device and it is lost: nothing can be uploaded or drawn any more.
    fn device_lost(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(|g| g.shared.health.device_lost().is_some())
    }

    /// Reads the config files (once).
    fn read_data(&mut self) {
        let library = match &self.rom {
            Some(rom) => rom
                .with_views(|_, vfs| CarLibrary::from_vfs(vfs).map_err(|e| e.to_string()))
                .and_then(|r| r),
            None => Err("no ROM is open".into()),
        };
        self.state = match library {
            Ok(l) => {
                let race = race_colours(&|p| self.library.read(p));
                if race.is_err() {
                    // The options say why.
                    self.race_light = [false; 2];
                }
                DataState::Ready(Box::new(Data::new(l, race)))
            }
            Err(e) => DataState::Failed(format!("The cars cannot be read: {e}")),
        };
    }

    fn data(&self) -> Option<&Data> {
        match &self.state {
            DataState::Ready(d) => Some(d),
            _ => None,
        }
    }

    fn preset(&self, race_light: bool) -> Preset {
        match self.data().map(|d| &d.race) {
            Some(Ok(race)) if race_light => Preset::Race(race[self.car.index()]),
            _ => Preset::CarViewer,
        }
    }

    // --- choosing -------------------------------------------------------------------------------------------

    fn choose_car(&mut self, car: Environment) {
        if self.car != car {
            self.car = car;
            // The other car's models and pictures are freed first.
            self.models.clear();
            self.paints.clear();
            self.refit = true;
        }
        self.changed();
    }

    fn choose_skin(&mut self, skin: u8) {
        self.skin = skin;
        self.changed();
    }

    fn choose_look(&mut self, look: Look) {
        self.refit |= self.look != look;
        self.look = look;
        self.changed();
    }

    /// Something else is to be shown.
    fn changed(&mut self) {
        self.render_needed = true;
        self.floor_error = None;
        if self.sheet_error.is_some() {
            self.sheet_for = None;
        }
        for g in self.gpu.iter_mut().chain(&mut self.sheet) {
            g.retry_target();
        }
    }

    fn key(&self) -> Key {
        Key {
            car: self.car,
            look: self.look,
            stand: self.stand || self.look != Look::SkinSelect,
            race_light: self.lit_as_race(self.look),
        }
    }

    fn lit_as_race(&self, look: Look) -> bool {
        self.race_light[usize::from(is_race(look))]
    }

    /// The race body with wheels: the first thing shown, and what the small pictures are drawn with.
    fn sheet_key(&self) -> Key {
        Key {
            car: self.car,
            look: Look::RaceNear,
            stand: true,
            race_light: self.lit_as_race(Look::RaceNear),
        }
    }

    fn model(&self, key: Key) -> Option<&CarModel> {
        self.models.iter().find(|(k, _)| *k == key).map(|(_, m)| m)
    }

    fn paint(&self, look: Look, skin: u8) -> Option<&Paint> {
        self.paints.get(&(draw::paint_source(look), skin))
    }

    /// Loads a look's models unless they are there.
    fn load_model(&mut self, key: Key) {
        if self.model(key).is_some() || self.device_lost() {
            return;
        }
        let preset = self.preset(key.race_light);
        let library = &self.library;
        let mut renderer = self.gpu.as_ref().map(|g| g.shared.renderer.borrow_mut());
        let model = CarModel::load(
            key.car,
            key.look,
            key.stand,
            &preset,
            &|p| library.read(p),
            renderer.as_deref_mut(),
        );
        drop(renderer);
        // One light at a time for each look.
        self.models
            .retain(|(k, _)| k.look != key.look || k.race_light == key.race_light);
        self.models.push((key, model));
        self.render_needed = true;
    }

    /// Loads a skin's paint unless it is there.
    fn load_paint(&mut self, look: Look, skin: u8) {
        if self.paint(look, skin).is_some() || self.device_lost() {
            return;
        }
        let library = &self.library;
        let mut renderer = self.gpu.as_ref().map(|g| g.shared.renderer.borrow_mut());
        let paint = Paint::load(
            self.car,
            skin,
            look,
            &|p| library.read(p),
            renderer.as_deref_mut(),
        );
        drop(renderer);
        self.paints.insert((draw::paint_source(look), skin), paint);
        self.render_needed = true;
    }

    // --- the car -------------------------------------------------------------------------------------------

    /// The car's parts where they are now.
    fn parts(&self) -> CarParts {
        let Some(d) = self.data().filter(|_| is_race(self.look)) else {
            return draw::whole_car();
        };
        let setup = &d.setups[self.car.index()];
        // The other cars' model has its wheels built in, always at rest.
        let play = if self.look == Look::RaceNear {
            self.play
        } else {
            Play::default()
        };
        let bottom = self.model(self.key()).and_then(CarModel::body_bottom);
        let pose = pose(&setup.rest, &setup.rig, bottom, &play);
        // The only error is an angle that `pose` never makes.
        setup
            .rig
            .assemble(&pose, PoseSource::Physics)
            .unwrap_or_else(|_| draw::whole_car())
    }

    fn bounds(&self) -> Option<Bounds> {
        self.model(self.key())?.bounds(&self.parts())
    }

    /// The default camera of the car and look.
    fn reset_view(&mut self) {
        self.orbit = if self.look == Look::SkinSelect && self.stand {
            // Inside the dome, which is part of the model.
            game_orbit(CarScreen::SkinSelect, self.car)
        } else {
            let mut o = Orbit::fitted(self.bounds());
            // The box's corners are empty: the car can come closer.
            o.distance *= 0.86;
            o.pitch = 0.27;
            o
        };
        self.refit = false;
        self.render_needed = true;
    }

    // --- panels ---------------------------------------------------------------------------------------------

    /// The list; whether a skin was clicked, be it the one that is shown.
    fn list(&mut self, ui: &mut egui::Ui) -> bool {
        let mut car = self.car;
        ui.horizontal(|ui| {
            for e in Environment::ALL {
                ui.selectable_value(&mut car, e, egui::RichText::new(e.name()).strong());
            }
        });
        if car != self.car {
            self.choose_car(car);
        }
        ui.separator();
        self.draw_sheet(ui.ctx());
        let sheet = self.sheet.as_ref().and_then(GpuView::picture);
        let mut clicked = None;
        let Some(data) = self.data() else {
            return false;
        };
        egui::ScrollArea::vertical()
            .id_salt(("cars_list", self.car.index()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.sheet_problem().is_some() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Not all small pictures can be shown. Technical details say why.",
                    );
                }
                let skins: Vec<&Skin> = data.library.skins.of(self.car).collect();
                let gap = ui.spacing().item_spacing.x;
                let width = (ui.available_width() - gap * (COLUMNS - 1) as f32) / COLUMNS as f32;
                for row in skins.chunks(COLUMNS) {
                    ui.horizontal(|ui| {
                        for s in row {
                            let there = self
                                .paint(Look::RaceNear, s.skin)
                                .is_some_and(|p| p.image.is_some());
                            let picture = sheet.filter(|_| there).map(|id| (id, cell(s.skin)));
                            let selected = s.skin == self.skin;
                            let r = tile(ui, width, s, picture, selected);
                            if selected && self.reveal {
                                r.scroll_to_me(Some(egui::Align::Center));
                            }
                            if r.clicked() {
                                clicked = Some(s.skin);
                            }
                        }
                    });
                }
            });
        self.reveal = false;
        if let Some(s) = clicked {
            self.choose_skin(s);
        }
        clicked.is_some()
    }

    /// Why small pictures are missing from the list, if any are.
    fn sheet_problem(&self) -> Option<String> {
        let sheet = self.sheet.as_ref()?;
        let near = self.model(self.sheet_key());
        let paints = (0..SKINS).filter_map(|s| self.paint(Look::RaceNear, s)?.error.clone());
        let first = sheet.errors().into_iter().next();
        first
            .or_else(|| self.sheet_error.clone())
            .or_else(|| near?.problems().next().map(str::to_owned))
            .or_else(|| paints.into_iter().next())
    }

    /// Loads the pictures for the list, a few per frame, and draws all cars the list shows into one texture.
    fn draw_sheet(&mut self, ctx: &egui::Context) {
        if self.device_lost() || self.sheet.is_none() {
            return;
        }
        let key = self.sheet_key();
        self.load_model(key);
        let start = Instant::now();
        for skin in 0..SKINS {
            if self.paint(Look::RaceNear, skin).is_none() {
                if start.elapsed() >= LOAD_BUDGET {
                    ctx.request_repaint();
                    break;
                }
                self.load_paint(Look::RaceNear, skin);
            }
        }
        let max_side = MAX_VIEW_SIDE.min(match &self.sheet {
            Some(g) => g.shared.rs.device.limits().max_texture_dimension_2d,
            None => return,
        });
        let size = TILE * egui::vec2(SHEET[0] as f32, SHEET[1] as f32);
        let px = target_size(size, ctx.pixels_per_point(), max_side);
        let Some(sheet) = &mut self.sheet else { return };
        // A frame that failed late is drawn once more.
        let fresh = sheet.prepare(px, ctx);
        let painted = (0..SKINS)
            .filter(|&s| {
                let p = self.paints.get(&(Look::RaceNear, s));
                p.is_some_and(|p| p.image.is_some())
            })
            .fold(0u16, |bits, s| bits | 1 << s);
        let near = self.model(key);
        let missing = near.map_or(0, |m| m.problems().count());
        let now = Some((key, painted, missing));
        if self.sheet_for == now && !fresh {
            return;
        }
        let Some((scene, instances)) = self.sheet_scene(px) else {
            return;
        };
        let Some(GpuView {
            shared,
            target: Some(target),
            ..
        }) = &self.sheet
        else {
            return;
        };
        let drawn = shared
            .renderer
            .borrow_mut()
            .render_scene(target, &instances, &scene, &[]);
        self.sheet_error = drawn.err().map(|e| e.to_string());
        self.sheet_for = now;
    }

    /// All 16 skins side by side, seen from so far away that each looks as if it were in the middle.
    fn sheet_scene(&self, px: [u32; 2]) -> Option<(tr::Scene, Vec<DrawInstance<'_>>)> {
        let model = self.model(self.sheet_key())?;
        let setup = &self.data()?.setups[self.car.index()];
        let pose = pose(&setup.rest, &setup.rig, None, &Play::default());
        let parts = setup.rig.assemble(&pose, PoseSource::Physics).ok()?;
        let bounds = model.bounds(&parts)?;
        let mut orbit = Orbit::fitted(Some(bounds));
        orbit.pitch = 0.3;
        orbit.yaw = 0.75;
        let back = math::normalize(math::sub(orbit.eye(), orbit.target));
        let right = math::normalize(math::cross([0.0, 1.0, 0.0], back));
        let up = math::cross(back, right);
        // The size of one picture in the world: the car's outline with a margin.
        let reach = |axis: [f32; 3]| {
            corners(bounds)
                .iter()
                .map(|&c| math::dot(math::sub(c, orbit.target), axis).abs())
                .fold(0.0, f32::max)
        };
        let [columns, rows] = SHEET.map(|n| n as f32);
        let aspect = px[0] as f32 / columns / (px[1] as f32 / rows);
        let height = (reach(right) * 2.0 / aspect).max(reach(up) * 2.0) * 1.02;
        let width = height * aspect;
        let distance = height * 60.0;
        let camera = Camera {
            eye: std::array::from_fn(|k| orbit.target[k] + back[k] * distance),
            target: orbit.target,
            fov_y: 2.0 * (height * rows * 0.5 / distance).atan(),
            near: distance * 0.8,
            far: distance * 1.2,
            ..Camera::default()
        };
        let mut scene = scene_for(
            &self.preset(self.lit_as_race(Look::RaceNear)),
            camera,
            ViewMode::Shaded,
            Wireframe::Off,
        );
        scene.fog.enabled = false;
        // Transparent: the list's own colours show around the cars.
        scene.clear_color = Rgb5::BLACK;
        scene.clear_alpha = 0;
        let mut instances = Vec::new();
        for skin in 0..SKINS {
            let Some(paint) = self
                .paint(Look::RaceNear, skin)
                .and_then(|p| p.image.as_ref())
            else {
                continue;
            };
            let [column, row] = cell_of(skin).map(|v| v as f32);
            let x = (column + 0.5 - columns / 2.0) * width;
            let y = (rows / 2.0 - row - 0.5) * height;
            let car = CarDraw {
                model,
                paint: Some(paint),
                parts: &parts,
                materials: None,
                shadow: false,
                tint: [0; 4],
                glass: None,
            };
            instances.extend(draw::draws([car]).into_iter().map(|(_, mut i)| {
                let t = &mut i.transform.translation;
                *t = std::array::from_fn(|k| t[k] + right[k] * x + up[k] * y);
                i
            }));
        }
        Some((scene, instances))
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let mut look = self.look;
        let before = (self.stand, self.ground);
        ui.horizontal_wrapped(|ui| {
            if let Some(p) = &mut self.panels
                && Panels::toggles_beside(self.width)
            {
                let [list, info] = PANELS;
                p.toggles(ui, list, info);
                ui.separator();
            }
            ui.label("Show the car");
            for l in LOOKS {
                ui.selectable_value(&mut look, l, look_label(l));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.turning, "Turn slowly");
            match self.look {
                Look::RaceNear | Look::RaceFar => {
                    ui.checkbox(&mut self.ground, "Ground and shadow")
                        .on_hover_text(
                            "The floor is this viewer's. The shadow is made the way the game makes it.",
                        );
                }
                Look::SkinSelect => {
                    ui.checkbox(&mut self.stand, "Stand and mirror image");
                }
                Look::Shop => {}
            }
            if ui.button("Reset view").clicked() {
                self.reset_view();
            }
            self.save_model(ui);
            ui.weak(
                "Drag to turn, right-drag to move, wheel or pinch to zoom. After a click, the arrow keys and + and - do \
                 the same.",
            );
        });
        if look != self.look {
            self.choose_look(look);
        }
        if before.0 != self.stand {
            self.refit = true;
            self.changed();
        }
        self.render_needed |= before.1 != self.ground;
        let skin = self.data().map(|d| &d.library.skins);
        let free = skin
            .and_then(|s| s.get(self.car, self.skin))
            .is_some_and(|s| s.free);
        ui.label(look_text(self.look, self.car, free));
    }

    fn info(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("cars_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.about(ui);
                ui.add_space(8.0);
                self.play(ui);
                self.more_options(ui);
                egui::CollapsingHeader::new("Technical details")
                    .id_salt("cars_technical")
                    .show(ui, |ui| self.technical(ui));
            });
    }

    /// The car and the skin in plain words, and how the cars compare.
    fn about(&self, ui: &mut egui::Ui) {
        let Some(data) = self.data() else { return };
        let Some(skin) = data.library.skins.get(self.car, self.skin) else {
            return;
        };
        ui.heading(format!("{} car, {}", self.car.name(), skin.plain_name()));
        ui.label(if skin.free {
            "You have this skin from the start.".to_owned()
        } else {
            format!("Costs {} in the shop.", price(skin))
        });
        ui.weak(format!(
            "The {} car is the one you drive on all {0} tracks. Skins change how the car looks and which horn it has, \
             not how it drives. The game has no names for them, only numbers.",
            self.car.name()
        ));
        ui.add_space(8.0);
        ui.strong("How the three cars compare");
        ui.weak("On a flat road.");
        for f in &data.figures {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(f.name).strong());
            ui.add(egui::Label::new(f.meaning).wrap());
            egui::Grid::new(("cars_figure", f.name))
                .num_columns(3)
                .show(ui, |ui| {
                    for (car, v) in Environment::ALL.into_iter().zip(&f.values) {
                        let mine = car == self.car;
                        let text = |t: &str| {
                            let t = egui::RichText::new(t);
                            if mine { t.strong() } else { t }
                        };
                        ui.label(text(car.name()));
                        match v {
                            Ok(v) => {
                                bar(ui, f.share(v.amount), mine);
                                ui.label(text(&v.text));
                            }
                            Err(e) => {
                                ui.weak("not known").on_hover_text(e);
                            }
                        }
                        ui.end_row();
                    }
                });
        }
    }

    /// The car as a toy.
    fn play(&mut self, ui: &mut egui::Ui) {
        let before = self.play;
        let possible = self.look == Look::RaceNear;
        egui::CollapsingHeader::new("Move its parts")
            .id_salt("cars_play")
            .show(ui, |ui| {
                if !possible {
                    ui.weak(format!(
                        "Only the car under \"{}\" has parts that move.",
                        look_label(Look::RaceNear)
                    ));
                }
                ui.add_enabled_ui(possible, |ui| {
                    let p = &mut self.play;
                    // A car seen from the front turns the other way, so the slider says which is which.
                    let steer = egui::Slider::new(&mut p.steer, 1.0..=-1.0).show_value(false);
                    ui.horizontal(|ui| {
                        ui.label("Steer left");
                        ui.add(steer);
                        ui.label("right");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Press down");
                        ui.add(egui::Slider::new(&mut p.press, 0.0..=1.0).show_value(false));
                    });
                    ui.checkbox(&mut p.rolling, "Turn the wheels").on_hover_text(
                        "As fast as in the game from about 15 km/h on: above that they turn at the same speed however \
                         fast the car drives.",
                    );
                    if ui.button("Back to rest").clicked() {
                        *p = Play::default();
                    }
                });
            });
        self.render_needed |= before != self.play;
    }

    fn more_options(&mut self, ui: &mut egui::Ui) {
        let mut light = self.lit_as_race(self.look);
        let before = (light, self.wireframe);
        let race = self.data().map(|d| d.race.as_ref().err().cloned());
        egui::CollapsingHeader::new("More options")
            .id_salt("cars_options")
            .show(ui, |ui| {
                let error = race.flatten();
                ui.add_enabled_ui(error.is_none(), |ui| {
                    let r = ui
                        .checkbox(&mut light, "Light as in a race")
                        .on_hover_text(
                            "The light on this car's own tracks by day. Otherwise it is the light of the screens \
                             where you choose or buy a car.",
                        );
                    if let Some(e) = error {
                        r.on_disabled_hover_text(format!("The race colours cannot be read: {e}"));
                    }
                });
                ui.checkbox(&mut self.wireframe, "Outline every polygon");
            });
        if before != (light, self.wireframe) {
            self.race_light[usize::from(is_race(self.look))] = light;
            self.changed();
        }
    }

    /// The collapsed section for people who know the files.
    fn technical(&self, ui: &mut egui::Ui) {
        let Some(data) = self.data() else { return };
        let Some(skin) = data.library.skins.get(self.car, self.skin) else {
            return;
        };
        let setup = &data.setups[self.car.index()];
        let model = self.model(self.key());
        egui::Grid::new("cars_technical_grid")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                let mut row = |k: &str, v: String| {
                    ui.label(k);
                    ui.add(egui::Label::new(v).selectable(true).wrap());
                    ui.end_row();
                };
                row("Name in the files", key_text(&skin.name_key));
                row("Folder number", skin.skin.to_string());
                row("Lock bit in the save", skin.lock_bit.to_string());
                let files = if self.look == Look::Shop && skin.free {
                    // cars.md §1.2: these are the only car files no code asks for.
                    "none: the game's shop never shows this skin".to_owned()
                } else {
                    let files = core::load_order(self.car, self.skin, self.look);
                    files.unwrap_or_default().join(", ")
                };
                row("Files the game loads", files);
                if let Some(m) = model {
                    row("Triangles", m.triangles().to_string());
                    let missing: Vec<&str> = m.missing_textures().collect();
                    if !missing.is_empty() {
                        row("Textures not found", missing.join(", "));
                    }
                }
                let [front, rear] = [setup.rest.front, setup.rest.rear].map(fx);
                row(
                    "Springs at rest",
                    match &setup.rest_error {
                        None => format!("front {front}, rear {rear}"),
                        Some(e) => format!("not known: {e}"),
                    },
                );
            });
        let paint = self.paint(self.look, self.skin);
        let small = self.sheet_problem();
        let small = small.map(|e| format!("Small pictures: {e}"));
        let problems: Vec<&str> = model
            .into_iter()
            .flat_map(CarModel::problems)
            .chain(paint.and_then(|p| p.error.as_deref()))
            .chain(small.as_deref())
            .collect();
        for p in problems.iter().take(MAX_SHOWN_PROBLEMS) {
            ui.colored_label(ui.visuals().warn_fg_color, *p);
        }
        if problems.len() > MAX_SHOWN_PROBLEMS {
            let more = problems.len() - MAX_SHOWN_PROBLEMS;
            ui.colored_label(ui.visuals().warn_fg_color, format!("… and {more} more"));
        }
        ui.add_space(6.0);
        ui.strong(format!("Driving values ({})", core::VEHICLES_PATH));
        ui.weak(
            "Point at a name to see what it does. u is the game's unit of length, about a metre.",
        );
        let params = data.library.params(self.car);
        egui::Grid::new("cars_params")
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                for f in core::vehicle_fields() {
                    let Some(value) = params.value(f.key) else {
                        continue;
                    };
                    let used = f.status == FieldStatus::Used;
                    let name = if used {
                        ui.label(f.key)
                    } else {
                        ui.weak(f.key)
                    };
                    name.on_hover_text(format!("{} ({})", f.meaning, f.functions));
                    ui.label(value_text(&value));
                    ui.weak(if used { f.unit } else { f.status.label() });
                    ui.end_row();
                }
            });
        ui.add_space(6.0);
        ui.strong("On other surfaces");
        ui.weak(
            "Grip and steering are multiplied by these; the last number slows the car down. Surfaces that are not \
             listed drive like road.",
        );
        for (kind, n) in SurfaceKind::ALL
            .into_iter()
            .zip(&data.library.vehicles.surfaces)
        {
            let Some(n) = n else { continue };
            ui.label(format!(
                "{}: grip {}, steering {} fast and {} slow, turning dies out {}, drag {}",
                kind.name(),
                fx(n.side_friction),
                fx(n.steer_when_fast),
                fx(n.steer_when_slow),
                fx(n.angular_friction_y_ground),
                fx(n.normal_driving_friction),
            ));
        }
        for i in &data.library.vehicles.ignored {
            ui.weak(format!("{i}: the game does not read this"));
        }
    }

    // --- the picture ----------------------------------------------------------------------------------------

    /// Moves what moves by itself, and asks for the next frame if anything does.
    fn animate(&mut self, ui: &egui::Ui) {
        let rolling = self.play.rolling && self.look == Look::RaceNear;
        let seen = self.gpu.as_ref().is_some_and(|g| !g.is_stuck());
        if !self.turning && !rolling || !seen || self.device_lost() {
            return;
        }
        // A long pause (a tab in the background) must not become a jump.
        let frames = ui.input(|i| i.stable_dt).clamp(0.0, 0.1) * FRAMES_PER_SECOND;
        if self.turning {
            // The game's camera goes round the car; its lights go with it.
            let step = core::TURNTABLE_STEP as f32 / 4096.0;
            self.orbit.yaw = (self.orbit.yaw + step * frames) % std::f32::consts::TAU;
        }
        if rolling {
            self.clock += frames;
            let whole = self.clock.floor();
            self.clock -= whole;
            for s in &mut self.play.spin {
                for _ in 0..whole as u32 {
                    *s = core::spin_step(*s, i32::MAX / 0x100, 0x1000);
                }
            }
        }
        self.render_needed = true;
        ui.ctx().request_repaint();
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        // What is chosen is loaded at once: no frame shows something else.
        self.load_model(self.key());
        self.load_paint(self.look, self.skin);
        if self.refit {
            self.reset_view();
        }
        let p = Pointer::read(ui, &response);
        if self.orbit.apply(&p, 1.0, rect.size().min_elem()) {
            // Whoever turns the car wants to look at something.
            self.turning &= !p.turning;
            self.render_needed = true;
        }
        let keys = self.orbit.apply_keys(ui, &response);
        self.turning &= !keys.turned;
        self.render_needed |= keys.turned || keys.zoomed;
        if response.double_clicked() {
            self.reset_view();
        }
        self.animate(ui);
        self.draw(ui, rect);
        focus_ring(ui, rect, &response);
    }

    /// Leaves out what turned out not to fit (on the web that is known a frame or so after the upload).
    fn late_errors(&mut self, ctx: &egui::Context) {
        let mut any = false;
        for (_, m) in &mut self.models {
            any |= m.drop_failed();
        }
        for p in self.paints.values_mut() {
            any |= p.drop_failed();
        }
        if let Some(e) = self.floor.as_ref().and_then(|f| f.work().error()) {
            self.floor = None;
            self.floor_error = Some(e);
            any = true;
        }
        if any {
            self.render_needed = true;
            ctx.request_repaint();
        }
    }

    fn scene(&self, aspect: f32) -> tr::Scene {
        let wire = if self.wireframe {
            Wireframe::Overlay
        } else {
            Wireframe::Off
        };
        let mut s = scene_for(
            &self.preset(self.lit_as_race(self.look)),
            self.orbit.camera_for(aspect),
            ViewMode::Shaded,
            wire,
        );
        // Nothing here is as far away as the race's haze begins.
        s.fog.enabled = false;
        s.clear_alpha = 31;
        // Skin select has the game's white; the shop's background is a picture the viewer does not draw.
        s.clear_color = if self.look == Look::SkinSelect && self.stand {
            Rgb5::WHITE
        } else {
            BACKGROUND
        };
        s
    }

    /// Whether there is a floor with a shadow on it.
    fn on_ground(&self) -> bool {
        self.ground && is_race(self.look)
    }

    /// Renders when needed and shows the picture.
    fn draw(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        if self.gpu.is_none() {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No graphics device: the car cannot be drawn.",
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().error_fg_color,
            );
            return;
        }
        if self.device_lost() {
            // The status bar says what happened.
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        let max_side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        let px = target_size(rect.size(), ui.ctx().pixels_per_point(), max_side);
        self.render_needed |= gpu.prepare(px, ui.ctx());
        let floor_wanted = self.floor.is_none() && self.floor_error.is_none();
        if self.on_ground()
            && floor_wanted
            && let Some(gpu) = &self.gpu
        {
            let floor = draw::ground(GROUND_RADIUS, GROUND);
            match gpu.shared.renderer.borrow_mut().upload(&floor) {
                Ok(f) => self.floor = Some(f),
                Err(e) => self.floor_error = Some(e.to_string()),
            }
        }
        self.late_errors(ui.ctx());
        let Some(gpu) = &self.gpu else { return };
        let mut renderer = gpu.shared.renderer.borrow_mut();
        let model = self.model(self.key());
        let paint = self.paint(self.look, self.skin);
        let mut drawn = None;
        if self.render_needed
            && let Some(target) = &gpu.target
        {
            let parts = self.parts();
            // Without a floor there is nothing for a shadow to fall on.
            let ground = self.on_ground() && self.floor.is_some();
            let floor = self.floor.iter().filter(|_| ground);
            let mut instances: Vec<DrawInstance<'_>> = floor
                .map(|f| DrawInstance::new(f, ModelTransform::default()))
                .collect();
            let car = model.map(|model| CarDraw {
                model,
                paint: paint.and_then(|p| p.image.as_ref()),
                parts: &parts,
                materials: None,
                shadow: ground,
                tint: [0; 4],
                glass: None,
            });
            instances.extend(draw::draws(car).into_iter().map(|(_, i)| i));
            let scene = self.scene(rect.aspect_ratio());
            drawn = Some(renderer.render_scene(target, &instances, &scene, &[]));
        }
        renderer.poll_errors(&repaint_waker(ui.ctx()));
        drop(renderer);
        let incomplete = model.is_some_and(|m| m.problems().next().is_some());
        let incomplete = incomplete
            .then(|| "Parts of this car could not be shown. Technical details say why.".to_owned());
        let unpainted = paint.is_some_and(|p| p.error.is_some()).then(|| {
            "This skin's picture could not be shown. Technical details say why.".to_owned()
        });
        let error = match &drawn {
            Some(d) => {
                let e = d.as_ref().err();
                e.map(|e| format!("The car cannot be drawn: {e}"))
            }
            None => self.render_error.clone(),
        };
        let floor = self.floor_error.as_ref().filter(|_| self.on_ground());
        let floor = floor.map(|e| format!("The ground cannot be shown: {e}"));
        gpu.paint(ui, rect, &[&error, &incomplete, &unpainted, &floor]);
        self.render_error = error;
        self.render_needed &= drawn.is_none();
    }
}

/// The looks as the view offers them, the car one drives first.
const LOOKS: [Look; 4] = [Look::RaceNear, Look::RaceFar, Look::Shop, Look::SkinSelect];

/// Whether a look is one of a race, not of the game's car screens.
fn is_race(look: Look) -> bool {
    matches!(look, Look::RaceNear | Look::RaceFar)
}

fn look_label(look: Look) -> &'static str {
    match look {
        Look::RaceNear => "in a race",
        Look::RaceFar => "as others see it",
        Look::Shop => "in the shop",
        Look::SkinSelect => "when choosing a skin",
    }
}

/// `free`: the skin is one of those the game's shop does not sell.
fn look_text(look: Look, car: Environment, free: bool) -> String {
    match look {
        Look::RaceNear => "Your own car while you drive it, here standing still.".into(),
        Look::RaceFar => "The simpler model the game uses for all other cars in a race: ghosts and friends. Its wheels \
                          are part of the body and never turn."
            .into(),
        Look::Shop => {
            let what = match car {
                Environment::Stadium => "The cockpit, the driver and the suspension",
                Environment::Desert | Environment::Rally => "The windows",
            };
            let never = if free {
                " The game never shows this skin in its shop, because you have it from the start."
            } else {
                ""
            };
            format!(
                "The model you see before you buy a skin. {what} have no picture on them: as far as the game's code \
                 shows, it looks for one here but doesn't find it.{never}"
            )
        }
        Look::SkinSelect => "The most detailed model, on the screen where you choose a skin. The room, the \
                             floor and the mirror image below it belong to the model."
            .into(),
    }
}

fn price(skin: &Skin) -> String {
    format!("{} coppers", skin.price)
}

/// The names by which `--select` asks for a look.
#[cfg(not(target_arch = "wasm32"))]
const LOOK_NAMES: [(&str, Look); 4] = [
    ("race", Look::RaceNear),
    ("others", Look::RaceFar),
    ("shop", Look::Shop),
    ("choose", Look::SkinSelect),
];

/// Reads a `--select` name: `<car>/<skin>`, the skin as the view numbers it (1-16), and a look after it if wanted:
/// `desert/3`, `sta/16/shop`.
#[cfg(not(target_arch = "wasm32"))]
fn parse_selection(name: &str) -> Option<(Environment, u8, Look)> {
    let mut parts = name.trim().split('/');
    let car = parts.next()?;
    let car = Environment::ALL
        .into_iter()
        .find(|e| car.eq_ignore_ascii_case(e.short_name()) || car.eq_ignore_ascii_case(e.name()))?;
    let number: u8 = parts.next()?.parse().ok()?;
    let skin = number.checked_sub(1).filter(|s| *s < SKINS)?;
    let look = match parts.next() {
        None => Look::RaceNear,
        Some(l) => LOOK_NAMES.iter().find(|n| l.eq_ignore_ascii_case(n.0))?.1,
    };
    parts.next().is_none().then_some((car, skin, look))
}

/// The game's camera of a car screen, from this view's angle (the game's goes round the car).
fn game_orbit(screen: CarScreen, car: Environment) -> Orbit {
    let setup = core::screen_setup(screen, car);
    let f = |v: i32| v as f32 / 4096.0;
    let mut o = Orbit::default();
    // Long after the screen has opened, so the camera has risen to its height.
    let Some(c) = core::Turntable::at_frame(1000).camera(&setup) else {
        return o;
    };
    o.target = c.target.map(f);
    let up = f(c.eye[1]) - o.target[1];
    let away = f(setup.distance);
    o.distance = away.hypot(up);
    o.pitch = up.atan2(away);
    o.fov_y = f(setup.fov).to_radians();
    // Room for the dome around the car.
    o.radius = 4.0;
    o
}

/// The car on level ground at the origin, moved as `play` says. `bottom`: the body's lowest point from its origin.
fn pose(rest: &RestPose, rig: &CarRig, bottom: Option<f32>, play: &Play) -> CarPose {
    let mut p = rest.pose(rest.level_matrix([0; 3]));
    // Pressed down, the wheels move into the body as far as the game draws them, and the body comes down with them until
    // it touches the ground.
    let clearance = bottom.map_or(i32::MAX, |y| {
        rest.origin_height.saturating_add((y * 4096.0) as i32)
    });
    let room = rig
        .visual_max
        .saturating_sub(rest.front.max(rest.rear))
        .min(clearance)
        .max(0);
    let down = (room as f32 * play.press.clamp(0.0, 1.0)) as i32;
    p.compression = p.compression.map(|c| c.saturating_add(down));
    p.matrix.m[3][1] = p.matrix.m[3][1].saturating_sub(down);
    p.steering = (play.steer.clamp(-1.0, 1.0) * 4095.0) as i32;
    p.spin = play.spin;
    p
}

/// Column and row of a skin in the sheet.
fn cell_of(skin: u8) -> [usize; 2] {
    let k = usize::from(skin);
    [k % SHEET[0], k / SHEET[0]]
}

/// Where a skin's small picture is in the sheet's texture.
fn cell(skin: u8) -> egui::Rect {
    let [x, y] = cell_of(skin).map(|v| v as f32);
    let size = egui::vec2(1.0 / SHEET[0] as f32, 1.0 / SHEET[1] as f32);
    egui::Rect::from_min_size(egui::pos2(x * size.x, y * size.y), size)
}

/// A skin in the list: its picture, number and price.
fn tile(
    ui: &mut egui::Ui,
    width: f32,
    skin: &Skin,
    picture: Option<(egui::TextureId, egui::Rect)>,
    selected: bool,
) -> egui::Response {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::FontId::new(body.size * 0.85, body.family.clone());
    let margin = 4.0;
    let scale = ((width - 2.0 * margin) / TILE.x).clamp(0.2, 1.0);
    let image = TILE * scale;
    let height = image.y + body.size + small.size + 3.0 * margin + 4.0;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width.max(20.0), height), egui::Sense::click());
    let name = skin.plain_name();
    let below = if skin.free {
        "free".to_owned()
    } else {
        price(skin)
    };
    response.widget_info(|| {
        let label = format!("{name}, {below}");
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.style().interact_selectable(&response, selected);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let fill = if selected || response.hovered() || response.has_focus() {
        visuals.weak_bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    painter.rect_filled(rect, 4.0, fill);
    let at = egui::pos2(rect.center().x - image.x / 2.0, rect.top() + margin);
    if let Some((id, uv)) = picture {
        let place = egui::Rect::from_min_size(at, image);
        painter.image(id, place, uv, egui::Color32::WHITE);
    }
    let strong = if selected {
        visuals.text_color()
    } else {
        ui.visuals().strong_text_color()
    };
    let middle = rect.center().x;
    let top = egui::Align2::CENTER_TOP;
    let y = at.y + image.y + margin * 0.5;
    painter.text(egui::pos2(middle, y), top, name, body.clone(), strong);
    let color = if selected {
        visuals.text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let y = y + body.size + 3.0;
    painter.text(egui::pos2(middle, y), top, below, small, color);
    response
}

/// A bar filled to `share` (0-1).
fn bar(ui: &mut egui::Ui, share: f32, strong: bool) {
    let height = ui.text_style_height(&egui::TextStyle::Body) * 0.6;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, height), egui::Sense::hover());
    let v = ui.visuals();
    ui.painter().rect_filled(rect, 3.0, v.extreme_bg_color);
    let mut filled = rect;
    filled.set_width(rect.width() * share.clamp(0.0, 1.0));
    let color = if strong {
        v.selection.bg_fill
    } else {
        v.weak_text_color()
    };
    ui.painter().rect_filled(filled, 3.0, color);
}

fn fx(v: i32) -> String {
    tmds_core::lua::fx32_decimal(v)
}

fn key_text(key: &[u8]) -> String {
    tmds_core::strings::latin1(key)
}

fn value_text(v: &FieldValue) -> String {
    match v {
        FieldValue::Number(n) => fx(*n),
        FieldValue::Vector(v) => v.map(fx).join(", "),
        FieldValue::Bool(b) => if *b { "yes" } else { "no" }.to_owned(),
        FieldValue::Gears(g) => {
            let gears: Vec<String> = g
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    let name = if i == 0 {
                        "reverse".to_owned()
                    } else {
                        format!("gear {i}")
                    };
                    format!("{name}: {} mph in {} s", fx(g.mph), fx(g.seconds))
                })
                .collect();
            gears.join("\n")
        }
    }
}

impl SourceView for CarsView {
    fn choices(&mut self, s: &mut Stays<'_>) {
        const LOOKS: [(&str, Look); 4] = [
            ("near", Look::RaceNear),
            ("far", Look::RaceFar),
            ("shop", Look::Shop),
            ("skins", Look::SkinSelect),
        ];
        let stadium = Environment::Stadium;
        s.one_of("cars.car", &mut self.car, stadium, &ENVIRONMENTS);
        let mut skin = f32::from(self.skin);
        s.number("cars.skin", &mut skin, 0.0, (0.0, 15.0));
        self.skin = skin as u8;
        s.one_of("cars.look", &mut self.look, Look::RaceNear, &LOOKS);
        s.flag("cars.turning", &mut self.turning, true);
        s.flag("cars.ground", &mut self.ground, true);
        s.flag("cars.stand", &mut self.stand, true);
        s.flag("cars.race_light_on_screens", &mut self.race_light[0], false);
        s.flag("cars.race_light_in_race", &mut self.race_light[1], true);
        s.flag("cars.outlines", &mut self.wireframe, false);
        let panels = [Some("cars.list"), Some("cars.details")];
        s.panels(panels, &mut self.panels, &mut self.width);
        if s.takes_any() {
            (self.refit, self.render_needed) = (true, true);
        }
    }

    fn title(&self) -> &str {
        "Cars"
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String> {
        let (car, skin, look) =
            parse_selection(name).ok_or("no such car and skin (e.g. desert/3)")?;
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        if let DataState::Failed(e) = &self.state {
            return Err(e.clone());
        }
        self.choose_car(car);
        self.choose_skin(skin);
        self.choose_look(look);
        self.reveal = true;
        Ok(())
    }

    fn hide(&mut self) {
        for g in self.gpu.iter_mut().chain(&mut self.sheet) {
            g.release();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        crate::phone::dress_usual(ui);
        if matches!(self.state, DataState::NotRead) {
            // Show a message this frame; read on the next.
            self.state = DataState::Reading;
            ui.centered_and_justified(|ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading the cars…");
                });
            });
            ui.ctx().request_repaint();
            return;
        }
        if matches!(self.state, DataState::Reading) {
            self.read_data();
        }
        if let DataState::Failed(e) = &self.state {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        let panels = Panels::begin(&mut self.panels, &mut self.width, ui, PANELS);
        if panels.covers(self.width) {
            if panels.info {
                self.info(ui);
                return;
            }
            if self.list(ui) {
                // It was the list's turn; now the car's, also with the skin it has already.
                self.panels = Some(Panels::for_width(self.width));
                ui.ctx().request_repaint();
            }
            return;
        }
        if panels.list {
            egui::Panel::left("cars_list")
                .resizable(true)
                .default_size(250.0)
                .show(ui, |ui| self.list(ui));
        }
        if panels.info {
            egui::Panel::right("cars_info")
                .resizable(true)
                .default_size(320.0)
                .show(ui, |ui| self.info(ui));
        }
        egui::Panel::top("cars_controls").show(ui, |ui| self.controls(ui));
        self.viewport(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn selection_names() {
        use Environment::{Desert, Rally, Stadium};
        let near = Look::RaceNear;
        assert_eq!(parse_selection("desert/3"), Some((Desert, 2, near)));
        assert_eq!(parse_selection("STA/1"), Some((Stadium, 0, near)));
        assert_eq!(
            parse_selection("Rally/16/shop"),
            Some((Rally, 15, Look::Shop))
        );
        for l in LOOKS {
            let name = LOOK_NAMES.iter().find(|n| n.1 == l).expect("a name").0;
            assert_eq!(
                parse_selection(&format!("ral/2/{name}")),
                Some((Rally, 1, l))
            );
        }
        for bad in [
            "",
            "desert",
            "desert/",
            "desert/0",
            "desert/17",
            "moon/1",
            "sta/1/x",
            "sta/1/shop/2",
        ] {
            assert_eq!(parse_selection(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_games_camera_is_met() {
        for car in Environment::ALL {
            for screen in [CarScreen::SkinSelect, CarScreen::Shop] {
                let setup = core::screen_setup(screen, car);
                let c = core::Turntable::at_frame(1000)
                    .camera(&setup)
                    .expect("a camera");
                let mut o = game_orbit(screen, car);
                // The game's angle: from +x towards the car's back.
                let [x, y, z] = c.eye.map(|v| v as f32 / 4096.0);
                o.yaw = x.atan2(z);
                let e = o.eye();
                for (a, b) in e.into_iter().zip([x, y, z]) {
                    assert!((a - b).abs() < 2e-3, "{e:?} {:?}", [x, y, z]);
                }
            }
        }
    }

    #[test]
    fn turning_goes_the_games_way() {
        let setup = core::screen_setup(CarScreen::SkinSelect, Environment::Rally);
        let yaw = |frame| {
            let c = core::Turntable::at_frame(frame)
                .camera(&setup)
                .expect("a camera");
            (c.eye[0] as f32).atan2(c.eye[2] as f32)
        };
        let step = yaw(1) - yaw(0);
        assert!(
            (step - core::TURNTABLE_STEP as f32 / 4096.0).abs() < 1e-3,
            "{step}"
        );
    }

    #[test]
    fn every_skin_has_its_own_small_picture() {
        let all: Vec<egui::Rect> = (0..SKINS).map(cell).collect();
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        for (i, a) in all.iter().enumerate() {
            assert!(whole.contains_rect(*a), "{i}");
            for b in &all[..i] {
                assert!(a.intersect(*b).area() < 1e-6 || !a.intersects(b.shrink(0.01)));
            }
        }
    }
}
