//! A `.glb` that somebody has opened: a thing of the game that was changed in Blender beside its original, or a model from elsewhere, with a car for its size
//! (`docs/studio/model-import.md` 2). What the file is, `tmds_models::open` finds out. Nothing of it is kept.

use std::rc::Rc;

use eframe::egui;
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::{Catalog, Environment};
use tmds_models::open::{
    ByName, Game, Opened, Opening, Origin, Size, Subject, Told, box_for_size, car_for_size,
    in_the_real_game, on_a_ds, open,
};
use tmds_models::{Layer, Thing, extend_box, race_colours};
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{
    DrawInstance, GpuModel, ModelTransform, RenderModel, Rgb5, Scene, ViewMode, Wireframe,
};
use tmds_session::clean_text;

use super::camera::{Orbit, Pointer, focus_ring};
use super::library::Library;
use super::{GpuView, MAX_VIEW_SIDE, repaint_waker, scene_for, target_size};
use crate::rom_source::RomSource;
use crate::tracks::my_block::ChangedBlock;
use crate::viewers::{OpenContext, Panels, Tabs, Viewer, extension, on_a_phone};

pub fn matches(path: &str, bytes: &[u8]) -> bool {
    extension(path) == "glb" || bytes.starts_with(b"glTF")
}

pub fn tabs(cx: &OpenContext<'_>) -> Tabs {
    vec![Box::new(GlbViewer::new(cx))]
}

fn words(e: tmds_models::ReadError) -> String {
    format!("This 3D model can't be opened: {e}.")
}

/// How far the car stands beside what is shown, in metres.
const ASIDE: f32 = 2.5;

/// Models at their places.
#[derive(Default)]
struct Parts {
    models: Vec<RenderModel>,
    at: Vec<(usize, ModelTransform)>,
}

impl Parts {
    fn of_thing(t: &Thing) -> Self {
        let seen = t.parts.iter().filter(|p| p.layer == Layer::Seen);
        Self {
            models: t.shapes.iter().map(|s| s.model.clone()).collect(),
            at: seen.filter_map(|p| Some((p.shape?, p.transform))).collect(),
        }
    }

    fn of_file(o: &Opened) -> Self {
        let seen = o.document.nodes.iter().filter(|n| n.layer == Layer::Seen);
        Self {
            models: o.document.models.clone(),
            at: seen.filter_map(|n| Some((n.model?, n.transform))).collect(),
        }
    }

    fn bounds(&self) -> Option<tmds_models::Bounds> {
        let mut out = None;
        for (m, at) in &self.at {
            if let Some(b) = self.models.get(*m).and_then(tmds_models::bounds) {
                extend_box(&mut out, b, at);
            }
        }
        out
    }

    fn moved(mut self, by: [f32; 3]) -> Self {
        for (_, at) in &mut self.at {
            at.translation = std::array::from_fn(|k| at.translation[k] + by[k]);
        }
        self
    }
}

/// One picture: what stands in it, on the graphics device once it is drawn.
struct Pane {
    title: &'static str,
    gpu: Option<GpuView>,
    parts: Parts,
    models: Vec<Option<GpuModel>>,
    is_uploaded: bool,
    error: Option<String>,
}

impl Pane {
    fn new(title: &'static str, parts: Parts, cx: &Setup) -> Self {
        Self {
            title,
            gpu: cx.render_state.as_ref().map(GpuView::new),
            parts,
            models: Vec::new(),
            is_uploaded: false,
            error: None,
        }
    }

    /// Draws it if something has changed, and shows it.
    fn show(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        needs: bool,
        car: Option<&mut Self>,
        scene: impl Fn(f32) -> Scene,
    ) {
        let Some(gpu) = &mut self.gpu else {
            let text = "There is no graphics device, so the model cannot be drawn.";
            let font = egui::TextStyle::Body.resolve(ui.style());
            let color = ui.visuals().error_fg_color;
            let middle = egui::Align2::CENTER_CENTER;
            ui.painter().text(rect.center(), middle, text, font, color);
            return;
        };
        if gpu.shared.health.device_lost().is_some() {
            // The status bar says what happened.
            return;
        }
        let side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        let px = target_size(rect.size(), ui.ctx().pixels_per_point(), side);
        let mut needs = needs | gpu.prepare(px, ui.ctx());
        let shared = Rc::clone(&gpu.shared);
        needs |= self.upload(&shared);
        let mut car = car;
        if let Some(car) = &mut car {
            needs |= car.upload(&shared);
        }
        let Some(gpu) = &self.gpu else { return };
        let mut renderer = shared.renderer.borrow_mut();
        if needs && let Some(target) = &gpu.target {
            let mut all = self.instances();
            all.extend(car.iter().flat_map(|c| c.instances()));
            let drawn = renderer.render_scene(target, &all, &scene(rect.aspect_ratio()), &[]);
            self.error = drawn.err().map(|e| e.to_string());
        }
        renderer.poll_errors(&repaint_waker(ui.ctx()));
        drop(renderer);
        gpu.paint(ui, rect, &[&self.error]);
        if !self.title.is_empty() {
            let at = rect.left_bottom() + egui::vec2(10.0, -10.0);
            let font = egui::TextStyle::Heading.resolve(ui.style());
            let bottom = egui::Align2::LEFT_BOTTOM;
            let color = egui::Color32::from_white_alpha(220);
            ui.painter().text(at, bottom, self.title, font, color);
        }
    }

    /// Whether there is something new to draw, or something that turned out not to fit is gone.
    fn upload(&mut self, shared: &super::SharedGpu) -> bool {
        let is_new = !self.is_uploaded;
        if is_new {
            self.is_uploaded = true;
            let mut renderer = shared.renderer.borrow_mut();
            for m in &self.parts.models {
                let made = renderer.upload(m);
                self.models.push(match made {
                    Ok(m) => Some(m),
                    Err(e) => {
                        self.error = Some(e.to_string());
                        None
                    }
                });
            }
        }
        let mut is_gone = false;
        for slot in &mut self.models {
            // On the web that is known a frame or so later.
            if let Some(e) = slot.as_ref().and_then(|m| m.work().error()) {
                *slot = None;
                self.error = Some(format!("A part cannot be shown: {e}"));
                is_gone = true;
            }
        }
        is_new || is_gone
    }

    fn instances(&self) -> Vec<DrawInstance<'_>> {
        let all = self.parts.at.iter();
        let model = |m: &usize| self.models.get(*m).and_then(Option::as_ref);
        all.filter_map(|(m, at)| Some(DrawInstance::new(model(m)?, *at)))
            .collect()
    }

    /// Lets go of the picture and the models while something else is shown.
    fn release(&mut self) {
        if let Some(g) = &mut self.gpu {
            g.release();
        }
        self.models.clear();
        self.is_uploaded = false;
    }
}

/// What the viewer was opened with.
struct Setup {
    game: Option<Rc<RomSource>>,
    render_state: Option<eframe::egui_wgpu::RenderState>,
}

/// What is there once a file is read.
struct Loaded {
    opened: Rc<Opened>,
    size: Size,
    /// The block that it was made from, if it can be shown on a track.
    block: Option<Subject>,
    /// What there is room for in the real game.
    room: Vec<String>,
    /// What is different from the original. `None`: there is none beside it.
    told: Option<Told>,
    /// Why there is no original, or none of its notes, and what is to be known about the colours.
    hints: Vec<String>,
    /// The race's colours that both stand in.
    race: RaceConfig,
    original: Option<Pane>,
    mine: Pane,
    /// Both have the same one beside them.
    car: Option<Pane>,
    bounds: Option<tmds_models::Bounds>,
}

struct GlbViewer {
    setup: Setup,
    /// The file as it was opened first, with its pictures: another look at it needs no second one.
    first: Option<Rc<Opened>>,
    file: Result<Box<Loaded>, String>,
    leaves_colours: bool,
    shows_car: bool,
    /// Somebody wants to see it on a track.
    wanted: Option<Rc<ChangedBlock>>,
    orbit: Orbit,
    render_needed: bool,
    panels: Option<Panels>,
    width: f32,
}

/// What of the game is needed for the original.
struct FromGame {
    catalog: Catalog,
    cars: CarLibrary,
    colours: [RaceConfig; 3],
    library: Library,
}

impl FromGame {
    fn read(rom: &Rc<RomSource>) -> Result<Self, String> {
        let both = rom.with_views(|rom, vfs| {
            let catalog = Catalog::from_rom(rom, vfs).map_err(|e| e.to_string())?;
            let cars = CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
            Ok::<_, String>((catalog, cars))
        });
        let (catalog, cars) = both??;
        let library = Library::new(Some(rom.clone()));
        let colours = race_colours(&|p| library.read(p))?;
        Ok(Self {
            catalog,
            cars,
            colours,
            library,
        })
    }
}

/// How somebody gets a file by which everything can be told.
const TICK: &str =
    "Tick Custom Properties in Blender's export, under Include, and save it once more.";

impl Loaded {
    fn new(
        bytes: &[u8],
        first: &Rc<Opened>,
        leaves_colours: bool,
        setup: &Setup,
    ) -> Result<Self, String> {
        let game = setup.game.as_ref().map(FromGame::read).transpose()?;
        let read = |p: &str| game.as_ref().and_then(|g| g.library.read(p));
        let of_game = game.as_ref().map(|g| Game {
            catalog: &g.catalog,
            cars: &g.cars,
            colours: &g.colours,
            read: &read,
        });
        let mut hints: Vec<String> = Vec::new();
        let by_note = first.subject();
        let by_name = || match first.subject_by_name(of_game.as_ref()?) {
            ByName::One(s) => Some(s),
            ByName::No => None,
            ByName::Several(n) => {
                hints.push(format!(
                    "{n} blocks of the game have this model, so nobody can say which one it was made from. {TICK}"
                ));
                None
            }
        };
        let is_noted = by_note.is_some();
        let subject = by_note.or_else(by_name);
        if first.is_a_track() {
            hints.push("This is a whole track, or a part of one. The original stands only beside a single block or car.".into());
        }
        let environment = subject
            .as_ref()
            .map_or(Environment::Stadium, |s| s.environment());
        let race = game
            .as_ref()
            .map(|g| g.colours[environment.index()])
            .unwrap_or_default();
        // New materials get the colours of the place where the original stands.
        let how = Opening {
            slot: race.track_slot,
            leaves_colours,
            ..Opening::default()
        };
        let original = match (&subject, &of_game) {
            (Some(s), Some(g)) => match s.original(g) {
                Ok(t) => Some(t),
                Err(e) => {
                    // A note can say anything.
                    let e = clean_text(&e);
                    hints.push(format!("There is nothing to compare it with: {e}."));
                    None
                }
            },
            (Some(_), None) => {
                hints.push("Add your game, and its original stands beside it.".into());
                None
            }
            _ => None,
        };
        let car = match &of_game {
            Some(g) => car_for_size(environment, g)?,
            None => box_for_size(),
        };
        let (opened, told) = match &original {
            Some(t) => {
                let how = how.as_beside(t.shapes.iter().flat_map(|s| &s.model.materials));
                let in_light = |light: &str| subject.as_ref()?.as_saved(of_game.as_ref()?, light);
                let both = first.beside(bytes, &how, &in_light);
                let (opened, told) = both.map_err(words)?;
                (Rc::new(opened), Some(told))
            }
            None if how.slot == Opening::default().slot && !leaves_colours => {
                (Rc::clone(first), None)
            }
            None => (Rc::new(first.again(bytes, &how).map_err(words)?), None),
        };
        let maybe_painted = told.as_ref().is_some_and(|t| t.maybe_painted);
        if original.is_some() && !is_noted {
            hints.push(format!(
                "Our notes are gone from this file, so its light stays as it was when it was saved, and nobody can tell whether its \
                 corners are painted. {TICK}"
            ));
        } else if opened.has_light_in_it && !leaves_colours && (original.is_none() || maybe_painted)
        {
            hints.push(
                "It can't be told whether its corners are painted. If you have painted them, tick \"Leave its colours as they are\"."
                    .into(),
            );
        }
        let is_car = matches!(subject, Some(Subject::Car { .. }));
        let is_block = matches!(subject, Some(Subject::Block { .. }));
        let block = subject.filter(|_| original.is_some() && is_block);
        let room = if is_block {
            in_the_real_game(&opened, original.as_ref())
        } else {
            Vec::new()
        };
        let mine = Parts::of_file(&opened);
        let original = original.map(|t| Parts::of_thing(&t));
        let mut bounds = mine.bounds();
        if let Some(b) = original.as_ref().and_then(Parts::bounds) {
            extend_box(&mut bounds, b, &ModelTransform::default());
        }
        // Beside the wider one of the two, on the ground of a track where there is one in reach.
        let (lo, hi) = bounds.unwrap_or_default();
        let ground = if lo[1] <= 0.0 && hi[1] >= 0.0 {
            0.0
        } else {
            lo[1]
        };
        let car = Parts::of_thing(&car);
        let half = car.bounds().map_or(1.0, |(lo, _)| -lo[0]);
        let car = car.moved([hi[0] + ASIDE + half, ground, (lo[2] + hi[2]) / 2.0]);
        // A car needs none beside it.
        let mine_is = if original.is_some() { "Yours" } else { "" };
        Ok(Self {
            block,
            room,
            told,
            hints,
            size: opened.size(Layer::Seen),
            race,
            original: original.map(|p| Pane::new("The game's", p, setup)),
            mine: Pane::new(mine_is, mine, setup),
            car: (!is_car).then(|| Pane::new("", car, setup)),
            bounds,
            opened,
        })
    }

    /// The box that the first picture shows.
    fn framed(&self, shows_car: bool) -> Option<tmds_models::Bounds> {
        let mut out = self.bounds;
        let car = self.car.as_ref().filter(|_| shows_car);
        if let Some(b) = car.and_then(|c| c.parts.bounds()) {
            extend_box(&mut out, b, &ModelTransform::default());
        }
        out
    }

    fn panes(&mut self) -> impl Iterator<Item = &mut Pane> {
        let first = self.original.iter_mut();
        first.chain([&mut self.mine]).chain(self.car.iter_mut())
    }
}

impl GlbViewer {
    fn new(cx: &OpenContext<'_>) -> Self {
        let setup = Setup {
            game: cx.game.clone(),
            render_state: cx.render_state.clone(),
        };
        // The loader has opened it already.
        let known = cx.source.as_ref().and_then(|s| s.model());
        let first = match known {
            Some(o) => Ok(o),
            None => open(cx.bytes, &Opening::default()).map(Rc::new),
        };
        let first = first.map_err(words);
        let file = first.as_ref().map_err(String::clone);
        let file = file.and_then(|o| Loaded::new(cx.bytes, o, false, &setup));
        let file = file.map(Box::new);
        let shows_car = true;
        let framed = file.as_ref().ok().and_then(|f| f.framed(shows_car));
        Self {
            setup,
            first: first.ok(),
            file,
            leaves_colours: false,
            shows_car,
            wanted: None,
            orbit: Orbit::fitted(framed),
            render_needed: true,
            panels: None,
            width: 0.0,
        }
    }

    fn reset_view(&mut self) {
        let shows_car = self.shows_car;
        let framed = self.file.as_ref().ok().and_then(|f| f.framed(shows_car));
        self.orbit.reset(framed);
        self.render_needed = true;
    }

    fn controls(&mut self, ui: &mut egui::Ui, bytes: &[u8]) {
        let Ok(file) = &self.file else { return };
        let has_light_in_it = file.opened.has_light_in_it;
        let has_car = file.car.is_some();
        let block = file.block.clone();
        let painted = file.told.iter().flat_map(|t| &t.painted).cloned();
        let painted = painted.collect();
        ui.horizontal_wrapped(|ui| {
            if let (Some(subject), Some(first)) = (block, &self.first) {
                let button = ui.button("Show it on the track");
                let hover = "Yours instead of the game's, wherever this block stands. Only the look: cars drive as before.";
                if button.on_hover_text(hover).clicked() {
                    self.wanted = Some(Rc::new(ChangedBlock {
                        bytes: bytes.to_vec(),
                        opened: Rc::clone(first),
                        subject,
                        leaves_colours: self.leaves_colours,
                        painted,
                    }));
                }
            }
            if ui.button("Reset view").clicked() {
                self.reset_view();
            }
            if has_car
                && ui
                    .checkbox(&mut self.shows_car, "A car for its size")
                    .on_hover_text("Is it as large as it should be? 1 in the file is 1 metre.")
                    .changed()
            {
                self.render_needed = true;
            }
            if has_light_in_it
                && ui
                    .checkbox(&mut self.leaves_colours, "Leave its colours as they are")
                    .on_hover_text(
                        "The game's light was in the colours of the file. It is worked out anew here, so that it goes along when you turn \
                         the view. A material that you have painted keeps its colours by itself. Tick this for all of the model.",
                    )
                    .changed()
                && let Some(first) = &self.first
            {
                let file = Loaded::new(bytes, first, self.leaves_colours, &self.setup);
                self.file = file.map(Box::new);
                self.render_needed = true;
            }
        });
        ui.weak(if crate::phone::has_mouse(ui.ctx()) {
            "Drag to turn, right-drag to move, wheel to zoom, double-click to reset."
        } else {
            "Drag to turn, two fingers to zoom, tap twice to reset."
        });
    }

    fn pictures(&mut self, ui: &mut egui::Ui) {
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let p = Pointer::read(ui, &response);
        self.render_needed |= self.orbit.apply(&p, 1.0, rect.size().min_elem());
        let keys = self.orbit.apply_keys(ui, &response);
        self.render_needed |= keys.turned || keys.zoomed;
        if response.double_clicked() {
            self.reset_view();
        }
        let Ok(file) = &mut self.file else { return };
        let file = &mut **file;
        let (race, orbit) = (file.race, self.orbit);
        let scene = |aspect: f32| {
            let camera = orbit.camera_for(aspect);
            let light = Preset::Race(race);
            let mut s = scene_for(&light, camera, ViewMode::Shaded, Wireframe::Off);
            // Nothing here is as far away as the race's haze begins.
            s.fog.enabled = false;
            (s.clear_alpha, s.clear_color) = (31, Rgb5::new(5, 6, 8));
            s
        };
        // One camera for both, so turning one turns the other, and the light goes along alike.
        let needs = std::mem::take(&mut self.render_needed);
        let mut car = file.car.as_mut().filter(|_| self.shows_car);
        match &mut file.original {
            None => file.mine.show(ui, rect, needs, car, scene),
            Some(original) => {
                let [a, b] = halves(rect);
                original.show(ui, a, needs, car.as_deref_mut(), scene);
                file.mine.show(ui, b, needs, car, scene);
            }
        }
        focus_ring(ui, rect, &response);
    }

    fn details(&self, ui: &mut egui::Ui) {
        let Ok(file) = &self.file else { return };
        egui::ScrollArea::vertical()
            .id_salt("glb_details")
            .auto_shrink([false, false])
            .show(ui, |ui| file.details(ui));
    }
}

/// Two pictures beside each other, or one over the other where that gives them more room.
fn halves(rect: egui::Rect) -> [egui::Rect; 2] {
    const GAP: f32 = 4.0;
    let (a, b) = if rect.width() >= rect.height() {
        rect.split_left_right_at_fraction(0.5)
    } else {
        rect.split_top_bottom_at_fraction(0.5)
    };
    if rect.width() >= rect.height() {
        [
            a.with_max_x(a.max.x - GAP / 2.0),
            b.with_min_x(b.min.x + GAP / 2.0),
        ]
    } else {
        [
            a.with_max_y(a.max.y - GAP / 2.0),
            b.with_min_y(b.min.y + GAP / 2.0),
        ]
    }
}

impl Loaded {
    fn details(&self, ui: &mut egui::Ui) {
        let o = &self.opened;
        let size = &self.size;
        ui.heading(match o.origin {
            Origin::Ours => "Saved from the game",
            Origin::Changed => "Yours, made from the game",
            Origin::Elsewhere if self.told.is_some() => "Yours, made from the game",
            Origin::Elsewhere => "A 3D model",
        });
        let count = |n: usize, one: &str, more: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {more}"),
        };
        let [w, h, l] = size.metres();
        ui.label(format!(
            "{}, {}",
            count(size.triangles, "triangle", "triangles"),
            count(size.pictures, "picture", "pictures")
        ));
        ui.label(format!("{w:.1} m wide, {h:.1} m high, {l:.1} m long"));
        for c in &o.credits {
            ui.weak(clean_text(c));
        }
        let list = |ui: &mut egui::Ui, title: &str, all: &[String]| {
            ui.add_space(8.0);
            ui.strong(title);
            for t in all {
                // Names of materials and pictures are in there.
                ui.label(clean_text(t));
            }
        };
        if let Some(told) = &self.told {
            let title = "Compared with the game's";
            match told.different.is_empty() {
                true => list(ui, title, &[told.nothing().to_owned()]),
                false => list(ui, title, &told.different),
            }
        }
        for hint in &self.hints {
            ui.add_space(8.0);
            ui.label(hint);
        }
        if !o.different.is_empty() {
            list(ui, "Different here from the file", &o.different);
        }
        ui.add_space(8.0);
        ui.strong("On a DS");
        ui.label(on_a_ds(size.triangles));
        if !self.room.is_empty() {
            ui.add_space(8.0);
            ui.strong("As a block in the real game");
            for t in &self.room {
                // Names of materials are in there.
                ui.weak(clean_text(t));
            }
        }
        ui.add_space(8.0);
        ui.weak(match &self.block {
            Some(_) => "It is only open now, and can't be kept yet.",
            None => "It is only open now, and can't be kept or put on a track yet.",
        });
    }
}

impl Viewer for GlbViewer {
    fn title(&self) -> &str {
        "3D model"
    }

    fn wants_on_track(&mut self) -> Option<Rc<ChangedBlock>> {
        self.wanted.take()
    }

    fn hide(&mut self) {
        if let Ok(file) = &mut self.file {
            file.panes().for_each(Pane::release);
        }
        self.render_needed = true;
    }

    fn ui(&mut self, ui: &mut egui::Ui, bytes: &[u8]) {
        if let Err(e) = &self.file {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        if on_a_phone(ui) {
            let texts = [
                Panels::NO_LIST,
                "Show or hide what is known about this model",
            ];
            let panels = Panels::begin(&mut self.panels, &mut self.width, ui, texts);
            if panels.covers(self.width) {
                self.details(ui);
                return;
            }
        } else {
            egui::Panel::right("glb_side")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.details(ui));
        }
        egui::Panel::top("glb_controls").show(ui, |ui| self.controls(ui, bytes));
        self.pictures(ui);
    }
}
