//! The race on the screen as the pictures and the sound of a film (`docs/studio/video.md`, part 2).
//!
//! A film has a [`TracksView`] of its own, with a session of its own ([`tmds_session::Session::for_film`]) and without a window: an egui that nobody
//! sees draws it into a texture of the film's size. So cars, lines, names and signs come from the very code that draws them on the screen, and
//! whatever the visitor does meanwhile changes nothing in the film. The track's models are on the graphics card once: both views share them.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui::{self, mutex::RwLock};
use eframe::egui_wgpu::{self, wgpu};
use tmds_render::OffscreenTarget;
use tmds_session::heard::Heard;
use tmds_session::{
    Audience, Caller, Command, Effect, EffectChange, EffectsSet, Error, Eyes, Kind, Listening,
    Shell,
};
use tmds_video::{Clock, Filled, Moment, Picture, PictureSource, Ratio, SAMPLE_RATE, SoundSource};
use web_time::{Duration, Instant};

use super::camera::{self, Mode};
use super::over::draw_labels;
use super::picture::MARKERS;
use super::{GpuView, Opened, TracksView, scene};
use crate::model_view::repaint_waker;
use crate::sounds::mixer::Mixer;

/// The shorter side of a film has so many points, whatever its size in pixels and whatever the window's: names and lines take the same part of the
/// picture in every film, about what they have in a window on a desktop.
const POINTS: f32 = 720.0;
/// Time for the session's jobs before the source says that it is not there yet.
const JOBS_BUDGET: Duration = Duration::from_millis(4);
/// How loud a film is, of what the mixer could do: as the app is with its usual volume. Louder, many cars at once would be bent out of shape.
const VOLUME: f32 = 0.5;
/// The sound begins so many steps before the film, and nobody hears that: what has begun there still sounds in the film. Two seconds.
const LEAD: i64 = 120;
/// The film's last samples get quieter, or an engine that is cut off would click. A hundredth of a second.
const FADE: u64 = 480;

/// What of the things that lie over the picture is in the film. What is not on the screen is not in the film either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub race_display: bool,
    pub names: bool,
    pub lines: bool,
    /// The lines and labels at the start, the checkpoints and the finish.
    pub markers: bool,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            race_display: true,
            names: true,
            lines: true,
            markers: true,
        }
    }
}

/// What a film's pictures are to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilmOrder {
    pub size: (u32, u32),
    /// Pictures a second: the clouds move by themselves, and not with the race.
    pub rate: Ratio,
    pub countdown: bool,
    pub shown: Shown,
    /// Whether its sound has the game's music, whatever is chosen for the screen.
    pub music: bool,
}

/// The race of a film. The pictures and the sound have it together: each puts the clock where it needs it.
struct FilmRace {
    view: TracksView,
    shell: Shell,
    ctx: egui::Context,
    screen: Glass,
    rate: Ratio,
    /// Where the clouds are in the first picture, and how fast they are, if they move by themselves.
    clouds: Option<(i32, i32)>,
    /// How many models of the track were missing when it began, and whether somebody's own block was.
    missing: (usize, bool),
    is_settled: bool,
    drawn: bool,
    /// They drive the tries of trainings that were still to come when the video was asked for.
    #[cfg(not(target_arch = "wasm32"))]
    crew: Option<crate::host::crew::Crew>,
}

/// What an egui without a window paints on.
struct Glass {
    rs: egui_wgpu::RenderState,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    points: f32,
}

/// A race that is made into a film.
pub struct RaceFilm(Rc<RefCell<FilmRace>>);

/// The pictures of a film.
pub struct Pictures(Rc<RefCell<FilmRace>>);

/// Its sound.
pub struct Sound {
    race: Rc<RefCell<FilmRace>>,
    clock: Clock,
    listening: Listening,
    mixer: Mixer,
    /// The film's first step, and the next one to be heard: up to [`LEAD`] steps before that at first.
    first: i64,
    step: i64,
    has_begun: bool,
    /// Left and right, from the sample `from` on.
    made: Vec<f32>,
    from: u64,
}

impl Glass {
    fn new(device_of: &egui_wgpu::RenderState, size: (u32, u32)) -> Self {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let options = egui_wgpu::RendererOptions {
            // It hides steps in colours on a screen, and would be noise for an encoder.
            dithering: false,
            ..Default::default()
        };
        let renderer = egui_wgpu::Renderer::new(&device_of.device, format, options);
        let texture = device_of.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("film"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // It stays on this thread; egui wants it so.
        #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
        let renderer = Arc::new(RwLock::new(renderer));
        Self {
            rs: egui_wgpu::RenderState {
                target_format: format,
                renderer,
                ..device_of.clone()
            },
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            texture,
            size,
            points: size.0.min(size.1) as f32 / POINTS,
        }
    }

    /// One pass of `add`, on the texture. `number`: egui's clock goes by it, and not by the time of day.
    fn paint(&self, ctx: &egui::Context, number: u64, mut add: impl FnMut(&mut egui::Ui)) {
        let (w, h) = self.size;
        let size = egui::vec2(w as f32, h as f32) / self.points;
        let limits = self.rs.device.limits();
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(number as f64 / 60.0),
            max_texture_side: Some(limits.max_texture_dimension_2d as usize),
            focused: false,
            ..Default::default()
        };
        let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        window.native_pixels_per_point = Some(self.points);
        let mut out = ctx.run_ui(input, |ui| add(ui));
        let jobs = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [w, h],
            pixels_per_point: out.pixels_per_point,
        };
        let (device, queue) = (&self.rs.device, &self.rs.queue);
        let mut renderer = self.rs.renderer.write();
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                renderer.update_texture(device, queue, *id, delta);
            }
        }
        let label = Some("film");
        let mut orders = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label });
        let mut all = renderer.update_buffers(device, queue, &mut orders, &jobs, &screen);
        let mut pass = orders
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, &jobs, &screen);
        drop(pass);
        all.push(orders.finish());
        queue.submit(all);
        for id in &out.textures_delta.free {
            renderer.free_texture(id);
        }
        out.textures_delta.clear();
    }
}

impl TracksView {
    /// The race as it is on the screen now, for a film: the same track, ghosts, looks, lines, effects and camera. `ctx`: the window's, for its colours.
    ///
    /// # Errors
    /// There is nothing to film, or not yet.
    pub(super) fn race_film(
        &self,
        ctx: &egui::Context,
        order: &FilmOrder,
    ) -> Result<RaceFilm, Error> {
        // Every field has its name here, so that a new one does not compile until somebody has decided whether a film has the same.
        let Self {
            // A film has the same.
            rom,
            library,
            screen,
            opened,
            options,
            time_of_day,
            mode,
            fly,
            above,
            orbit,
            orbit_untouched,
            haze,
            moving_sky,
            show,
            on_top,
            wireframe,
            rigs,
            playback,
            lines,
            sound,
            // It works these out itself, as every view does.
            foreground: _,
            aspect: _,
            drawn: _,
            went_behind: _,
            kept_up: _,
            on_board: _,
            camera_chosen: _,
            audience: _,
            // Which track, and in what light: it is open.
            state: _,
            env: _,
            own: _,
            selected: _,
            open_error: _,
            time_chosen: _,
            last_track: _,
            picked: _,
            takes_picked: _,
            // Lists and panels, and what is only for whoever has a mouse and a keyboard.
            language: _,
            names_for: _,
            names: _,
            words: _,
            stock_names: _,
            texts_error: _,
            reveal: _,
            take_keyboard: _,
            panels: _,
            width: _,
            driving: _,
            sound_open: _,
            list: _,
            editor: _,
            lab: _,
            has_dragged: _,
            view_id: _,
            films: _,
            film_card: _,
            builder: _,
            shaper: _,
            no_drive: _,
            driven,
            save_card: _,
            my_block_seen: _,
            // The track itself is taken along.
            laid_out: _,
            // On the stage already.
            looks: _,
            pick: _,
        } = self;
        let gpu = screen.gpu.as_ref().filter(|_| !screen.device_lost());
        let gpu = gpu.ok_or_else(|| {
            Error::unavailable("no_graphics", "there is no graphics device to draw with")
        })?;
        let glass = Glass::new(&gpu.shared.rs, order.size);
        let own = GpuView::of(gpu.shared.on(&glass.rs));
        let screen = screen.for_film(own).ok_or_else(|| {
            let text = "the track is still being built: try again in a moment";
            Error::new(Kind::NotReady, text).with("why", "loading")
        })?;
        let shell = playback.studio.for_film(order.countdown)?;
        let set = |e: Effect, on: bool| {
            let to = EffectChange {
                on: Some(on),
                ..EffectChange::default()
            };
            let to = Command::from(EffectsSet::one(e, to));
            shell.session().run(Caller::Start, to)
        };
        if !order.shown.race_display {
            set(Effect::RaceDisplay, false)?;
        }
        set(Effect::Music, order.music)?;
        let balloon = driven.borrow().as_ref().map(|d| d.1);
        let balloon = balloon.unwrap_or(options.balloon_variant);
        let mut v = Self::with_library(rom.clone(), library.clone(), None, shell.studio());
        v.playback.studio.bring_grounds(balloon, self.grounds());
        v.screen = screen;
        // Without a ROM, in tests, there is none.
        if let Some(o) = opened {
            let track = Arc::clone(&o.track);
            let (markers, _) = scene::markers(&track);
            let marked = (Arc::clone(&track), markers);
            v.screen.picture.set_track(Some(marked));
            v.opened = Some(Opened {
                track,
                bare: Arc::clone(&o.bare),
                bounds: o.bounds,
                points: o.points.clone(),
                labels: o.labels.clone(),
                stock: None,
                own: None,
                hills: o.hills.clone(),
            });
        }
        (v.options, v.time_of_day) = (*options, *time_of_day);
        (v.mode, v.fly, v.above) = (*mode, *fly, *above);
        (v.orbit, v.orbit_untouched) = (*orbit, *orbit_untouched);
        v.camera_chosen = true;
        (v.haze, v.show, v.on_top) = (*haze, *show, *on_top);
        v.show[MARKERS] &= order.shown.markers;
        v.wireframe = *wireframe;
        v.rigs.clone_from(rigs);
        v.playback.like(playback);
        v.playback.names &= order.shown.names;
        v.lines = lines.for_film(glass.points, order.shown.lines);
        v.moving_sky = *moving_sky;
        let sky = v.screen.picture.sky().filter(|_| *moving_sky);
        let clouds = sky.map(|(start, spin)| (v.screen.sky_angle().unwrap_or(start), spin));
        let missing = v.screen.picture.stage().map_or(0, super::Stage::failed);
        let block = v.screen.picture.my_block.as_ref();
        let missing = (missing, block.is_some_and(|b| b.error.is_some()));
        v.audience = Audience::Film;
        let own_ctx = egui::Context::default();
        own_ctx.set_theme(ctx.theme());
        v.sound = sound.like();
        Ok(RaceFilm(Rc::new(RefCell::new(FilmRace {
            rate: order.rate,
            clouds,
            missing,
            view: v,
            shell,
            ctx: own_ctx,
            screen: glass,
            is_settled: false,
            drawn: false,
            #[cfg(not(target_arch = "wasm32"))]
            crew: None,
        }))))
    }

    /// The picture and what lies over it, without what is there for whoever has a mouse.
    fn film_picture(&mut self, ui: &egui::Ui) {
        let view = ui.ctx().content_rect();
        ui.painter().rect_filled(view, 0.0, egui::Color32::BLACK);
        self.aspect = view.width() / view.height();
        if self.orbit_untouched {
            self.reset_overview();
        }
        let rect = if self.mode == Mode::Start {
            camera::race_frame(view)
        } else {
            view
        };
        self.renew_lines();
        let camera = self.camera();
        let cars = self.cars_in_view();
        self.screen.render_needed = true;
        self.draw(ui, rect, camera, &cars);
        let mut taken = Vec::new();
        if self.show[MARKERS]
            && let Some(o) = &self.opened
        {
            taken = draw_labels(ui, rect, &camera, &o.labels);
        }
        self.ghost_names(ui, rect, &camera, &cars, &mut taken);
        self.lines_legend(ui, rect.shrink(8.0), self.playback.names);
    }

    /// Why the last picture is not as it should be, for the visitor. What the graphics card says is for the log.
    fn film_trouble(&self, (missing, has_no_block): (usize, bool)) -> Option<String> {
        if self.screen.device_lost() {
            return Some("the graphics card was lost. Close the toolkit and open it again".into());
        }
        let p = &self.screen.picture;
        let gpu = self.screen.gpu.iter().flat_map(GpuView::errors);
        let all = [
            &p.errors.overlay,
            &p.errors.render,
            &p.lines.error,
            &p.strands.error,
            &p.over.error,
        ];
        let cars = p.garage.problems().map(str::to_owned);
        let first = gpu
            .chain(all.into_iter().flatten().cloned())
            .chain(cars)
            .next();
        let models = || p.stage().is_some_and(|s| s.failed() > missing);
        let first = first.map(|e| {
            log::warn!("a picture of a video: {e}");
            "the graphics card did not draw it, perhaps for lack of memory. Choose a smaller size"
                .to_owned()
        });
        let block = p.my_block.as_ref().filter(|_| !has_no_block);
        first
            .or_else(|| block.and_then(|b| b.error.clone()))
            .or_else(|| models().then(|| "parts of the track did not fit any more".into()))
    }
}

impl FilmRace {
    /// A turn of the jobs of the film's session.
    fn work(&self) {
        let start = Instant::now();
        crate::host::work_here(&self.shell, || start.elapsed() < JOBS_BUDGET);
    }

    /// The same for the tries of trainings, on all cores where there are threads.
    fn work_on_tries(&mut self) {
        // What they are driven on may have to be made first.
        self.work();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let ctx = &self.ctx;
            let crew = self
                .crew
                .get_or_insert_with(|| crate::host::crew::Crew::new(ctx));
            crew.turn(&mut self.shell.session());
        }
    }

    fn target(&self) -> Option<&OffscreenTarget> {
        self.view.screen.gpu.as_ref()?.target.as_ref()
    }

    /// Whether the graphics card has told how the first picture went: in a browser that takes some frames.
    fn has_told(&self) -> bool {
        if let Some(g) = &self.view.screen.gpu {
            let waker = repaint_waker(&self.ctx);
            g.shared.renderer.borrow_mut().poll_errors(&waker);
        }
        let told = |t: &OffscreenTarget| !t.work().pending() && !t.frame().pending();
        self.target().is_some_and(told)
    }

    fn check(&self) -> Result<(), String> {
        self.view.film_trouble(self.missing).map_or(Ok(()), Err)
    }

    fn paint(&mut self, number: u64) -> Result<(), String> {
        let view = &mut self.view;
        self.screen
            .paint(&self.ctx, number, |ui| view.film_picture(ui));
        self.drawn = true;
        self.check()
    }

    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        // Nothing gets ready without it.
        if self.view.screen.device_lost() {
            return self.check().map(|()| Picture::NotYet);
        }
        if let Some((from, spin)) = self.clouds {
            let updates = 60 * number * u64::from(self.rate.den) / u64::from(self.rate.num);
            let updates = u32::try_from(updates).unwrap_or(u32::MAX);
            let angle = tmds_render::track::sky_angle_after(from, spin, updates);
            self.view.screen.place_sky(angle);
        }
        self.shell.session().show_moment(at.steps());
        let is_known = self.shell.session().prepare_looks();
        if !is_known {
            self.work();
            return Ok(Picture::NotYet);
        }
        // A video has all the tries that were wanted, also those that were still to come.
        if self.shell.session().is_driving_crowds() {
            self.work_on_tries();
            return Ok(Picture::NotYet);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.crew = None;
        }
        // The cars, their paint and the lines, one thing after the other.
        if self.view.step_ghosts(&self.ctx) {
            return Ok(Picture::NotYet);
        }
        if !self.is_settled {
            if !self.drawn {
                self.paint(number)?;
            }
            if !self.has_told() {
                return Ok(Picture::NotYet);
            }
            self.check()?;
            self.is_settled = true;
        }
        self.paint(number)?;
        Ok(Picture::Texture(self.screen.texture.clone()))
    }

    /// Where the ears are in a step.
    fn ears(&mut self, step: i64) -> Option<Eyes> {
        self.shell.session().show_moment(step as f64);
        let camera = self.view.camera();
        self.view.ears(&camera)
    }

    /// What is heard in a step of the film. `None`: not yet.
    fn hear(
        &mut self,
        listening: &mut Listening,
        has_begun: bool,
        step: i64,
    ) -> Option<Vec<Heard>> {
        let eyes = self.ears(step);
        let is_known = self.shell.session().prepare_sounds(step, eyes.as_ref());
        if !is_known {
            self.work();
            return None;
        }
        let session = self.shell.session();
        let s = session.state();
        if !has_begun {
            listening.begin_film(s, step, eyes.as_ref());
        }
        Some(listening.film_step(s, step, eyes.as_ref()))
    }
}

impl RaceFilm {
    /// Where its pictures are.
    pub fn gpu(&self) -> (wgpu::Device, wgpu::Queue) {
        let race = self.0.borrow();
        (race.screen.rs.device.clone(), race.screen.rs.queue.clone())
    }

    /// Before the same film is made once more from its beginning. Each picture and each step is worked out from where it is, but what egui remembers of the first try is not to be in the
    /// second.
    pub fn again(&self) {
        let mut race = self.0.borrow_mut();
        let ctx = egui::Context::default();
        ctx.set_theme(race.ctx.theme());
        race.ctx = ctx;
        (race.is_settled, race.drawn) = (false, false);
    }

    pub fn pictures(&self) -> Pictures {
        Pictures(Rc::clone(&self.0))
    }

    /// Its sound, from the clock's first step on.
    ///
    /// # Errors
    /// The game's sounds cannot be read.
    pub fn sound(&self, clock: Clock) -> Result<Sound, String> {
        let race = self.0.borrow();
        let session = race.shell.session();
        let s = session.state();
        let open = s.race.as_ref().ok_or("no race is open")?;
        let (rules, bank) = race.view.sound.kit(race.view.rom.as_ref(), open.env)?;
        let first = clock.picture(0).step;
        let start = s.start().floor() as i64;
        let step = start.min(first).max(first - LEAD);
        let mut mixer = Mixer::new(bank, f64::from(SAMPLE_RATE), VOLUME);
        // The music began with the race.
        mixer.skip_music((step - start) as f64);
        Ok(Sound {
            listening: Listening::new(s, open, rules),
            mixer,
            race: Rc::clone(&self.0),
            first,
            step,
            clock,
            has_begun: false,
            made: Vec::new(),
            from: 0,
        })
    }
}

impl PictureSource for Pictures {
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        self.0.borrow_mut().draw(number, at)
    }
}

impl SoundSource for Sound {
    fn fill(&mut self, first: u64, out: &mut [[f32; 2]]) -> Result<Filled, String> {
        // What was given before is not asked for again.
        let old = first.saturating_sub(self.from) as usize;
        self.made.drain(..(2 * old).min(self.made.len()));
        self.from = first;
        while self.step < self.first || self.made.len() < 2 * out.len() {
            let is_early = self.step < self.first;
            // Any steps are as long as those before the film.
            let shift = if is_early { LEAD } else { 0 };
            let samples = |step| self.clock.first_sample_of(step + shift);
            let frames = (samples(self.step + 1) - samples(self.step)) as usize;
            let mut race = self.race.borrow_mut();
            let Some(heard) = race.hear(&mut self.listening, self.has_begun, self.step) else {
                return Ok(Filled::NotYet);
            };
            self.has_begun = true;
            self.mixer.step_of(&heard, frames, &mut self.made);
            self.step += 1;
            if is_early {
                self.made.clear();
            }
        }
        for ((k, o), made) in (first..).zip(out).zip(self.made.as_chunks::<2>().0) {
            let left = self.clock.samples().saturating_sub(k).min(FADE);
            *o = made.map(|v| v * (left as f32 / FADE as f32));
        }
        Ok(Filled::Yes)
    }
}
