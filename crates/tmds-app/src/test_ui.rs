//! Tests only: an egui window without a window. It runs a view's real UI code with made-up input and, with the shared
//! test device, paints it as the app does (egui-wgpu into a texture), so that what the views register with egui is
//! really used. Plus a made-up [`DataSource`].

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, epaint, mutex::RwLock};
use eframe::egui_wgpu::{self, RenderState};

use crate::data_source::{DataSource, DataSourceError, Entry};
use crate::host::Host;
use crate::model_view::{NO_ROOM, SharedGpu};
use crate::test_gpu::Gpu;
use crate::viewers::{Panels, SourceView};

/// For waiting until something is there that a job or a thread makes. How many frames that takes depends on what else the computer does, so
/// the bound is a time, and one that is only reached when it never comes.
pub struct Patience {
    most: std::time::Duration,
    since: std::cell::Cell<std::time::Instant>,
    /// The last step of what goes on by steps.
    step: std::cell::RefCell<String>,
}

impl Patience {
    pub fn new() -> Self {
        Self::of(std::time::Duration::from_secs(120))
    }

    pub fn of(most: std::time::Duration) -> Self {
        Self {
            most,
            since: std::time::Instant::now().into(),
            step: Default::default(),
        }
    }

    /// To be called in every round.
    pub fn check(&self, what: &str) {
        let is_late = self.since.get().elapsed() >= self.most;
        assert!(!is_late, "never comes: {what}, {}", self.step.borrow());
    }

    /// The same for work that takes as long as the computer lets it, such as a film while others need the graphics card: only the time since its last step
    /// counts. `step`: how far it is, in any words that change with every step.
    pub fn check_steps(&self, what: &str, step: String) {
        if *self.step.borrow() != step {
            self.step.replace(step);
            self.since.set(std::time::Instant::now());
        }
        self.check(what);
    }
}

/// The window. Declare it before the views it shows: they free their textures in its renderer.
pub struct Window {
    pub ctx: egui::Context,
    /// In points, which are pixels here.
    pub size: [u32; 2],
    /// Every text painted in the last frame, one per line.
    pub text: String,
    /// The same with where they are, for those that can be seen whole.
    pub places: Vec<(String, egui::Rect)>,
    /// Where all texts of the last frame are, also those that cannot be seen.
    pub painted: Vec<egui::Rect>,
    /// How many filled polygons were painted in the last frame (the triangles of play buttons).
    pub polygons: usize,
    /// The rectangles of the last frame with a ground of their own, and its colour.
    pub grounds: Vec<(egui::Rect, egui::Color32)>,
    /// What was copied last.
    pub copied: Option<String>,
    /// The page that a link was to open last, in the browser.
    pub opened: Option<String>,
    /// What screen readers were told in the last frame, once `ctx.enable_accesskit()` has been called.
    pub spoken: String,
    /// Files that are dropped on the window in the next frame.
    pub dropped: Vec<egui::DroppedFileHandle>,
    /// Another window has the keyboard.
    pub unfocused: bool,
    /// What the system says of the window.
    pub viewport: Option<egui::ViewportInfo>,
    /// Somebody closes the window in the next frame.
    pub closes: bool,
    /// What the last frame has asked of the window.
    pub asked: Vec<egui::ViewportCommand>,
    /// What the device takes; egui assumes 2048 if nobody says.
    pub max_texture_side: Option<usize>,
    pub render_state: Option<RenderState>,
    /// What the last frame looked like, all of it.
    pub shot: Option<wgpu::Texture>,
    /// The session of the views in it. Its turn comes before every pass, as in the app.
    pub host: Host,
    /// Commands of the person that did not work, in words.
    pub problems: Vec<String>,
    /// How long a frame takes.
    pub seconds: f64,
    time: f64,
}

/// Lets go of the thread's shared renderer while the thread still runs: in debug builds wgpu-core uses a thread-local of
/// its own to free a buffer, which may be gone by the time ours is destroyed.
impl Drop for Window {
    fn drop(&mut self) {
        crate::model_view::forget_shared_gpu();
    }
}

/// Without the numbers of the nodes, as in "#8947161662556698905": nobody reads them out. Some are others in every run, and whoever takes such digits for
/// letters finds a piece of any word in them now and then.
pub fn without_numbers(spoken: &str) -> String {
    let mut parts = spoken.split('#');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |all, part| {
        all + "#" + part.trim_start_matches(|c: char| c.is_ascii_digit())
    })
}

impl Window {
    pub fn new(gpu: Option<&Gpu>, size: [u32; 2]) -> Self {
        crate::model_view::forget_shared_gpu();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let ctx = egui::Context::default();
        Self {
            host: Host::here(&ctx),
            problems: Vec::new(),
            ctx,
            size,
            text: String::new(),
            places: Vec::new(),
            painted: Vec::new(),
            polygons: 0,
            grounds: Vec::new(),
            copied: None,
            opened: None,
            spoken: String::new(),
            dropped: Vec::new(),
            unfocused: false,
            viewport: None,
            closes: false,
            asked: Vec::new(),
            max_texture_side: None,
            render_state: gpu.map(|g| RenderState {
                adapter: g.adapter.clone(),
                available_adapters: vec![g.adapter.clone()],
                instance: g.instance.clone(),
                device: g.device.clone(),
                queue: g.queue.clone(),
                target_format: format,
                renderer: Arc::new(RwLock::new(egui_wgpu::Renderer::new(
                    &g.device,
                    format,
                    egui_wgpu::RendererOptions::default(),
                ))),
            }),
            shot: None,
            seconds: 1.0 / 60.0,
            time: 0.0,
        }
    }

    /// One frame, at 60 per second unless `seconds` says otherwise; returns when egui wants the next one ([`Duration::MAX`]: not before new input).
    pub fn frame(
        &mut self,
        events: Vec<egui::Event>,
        mut add: impl FnMut(&mut egui::Ui),
    ) -> Duration {
        self.time += self.seconds;
        let seconds = self.seconds;
        let [w, h] = self.size;
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w as f32, h as f32),
            )),
            time: Some(self.time),
            max_texture_side: self.max_texture_side,
            events,
            dropped_files: std::mem::take(&mut self.dropped),
            focused: !self.unfocused,
            ..Default::default()
        };
        if let Some(window) = &self.viewport {
            input
                .viewports
                .insert(egui::ViewportId::ROOT, window.clone());
        }
        if std::mem::take(&mut self.closes) {
            let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            window.events.push(egui::ViewportEvent::Close);
        }
        crate::widgets::check::forget();
        crate::phone::dress(&self.ctx);
        let (host, problems) = (&mut self.host, &mut self.problems);
        let mut out = self.ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            host.turn_by(&ctx, seconds);
            host.serve(&ctx, Default::default())
                .expect("no mistake of ours");
            egui::CentralPanel::default().show(ui, |ui| add(ui));
            problems.extend(host.after_ui(&ctx));
        });
        for command in &out.platform_output.commands {
            match command {
                egui::OutputCommand::CopyText(text) => self.copied = Some(text.clone()),
                egui::OutputCommand::OpenUrl(to) => self.opened = Some(to.url.clone()),
                _ => {}
            }
        }
        let spoken = out.platform_output.accesskit_update.as_ref();
        self.spoken = spoken.map_or_else(String::new, |s| without_numbers(&format!("{s:?}")));
        self.text.clear();
        self.places.clear();
        self.painted.clear();
        let filled =
            |s: &&epaint::ClippedShape| matches!(&s.shape, epaint::Shape::Path(p) if p.closed);
        self.polygons = out.shapes.iter().filter(filled).count();
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32));
        let ground = |s: &epaint::ClippedShape| match &s.shape {
            epaint::Shape::Rect(r) => Some((r.rect, r.fill)),
            _ => None,
        };
        self.grounds = out.shapes.iter().filter_map(ground).collect();
        for s in &out.shapes {
            let seen = s.clip_rect.intersect(window).expand(1.0);
            collect_text(&s.shape, &mut |text, at| {
                self.text.push_str(text);
                self.text.push('\n');
                self.painted.push(at);
                if seen.contains_rect(at) {
                    self.places.push((text.to_owned(), at));
                }
            });
        }
        let shapes = std::mem::take(&mut out.shapes);
        if let Some(rs) = &self.render_state {
            let jobs = self.ctx.tessellate(shapes, out.pixels_per_point);
            self.shot = Some(paint(rs, self.size, &out.textures_delta, &jobs));
        }
        out.textures_delta.clear();
        let asked = out.viewport_output.values();
        self.asked = asked.flat_map(|v| v.commands.clone()).collect();
        out.viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX)
    }

    /// Scrolls what is on top until this is seen whole. It is somewhere in it.
    pub fn scroll_until(&mut self, text: &str, ui: impl FnMut(&mut egui::Ui)) {
        let at = self.places.last().expect("a text").1.center();
        self.scroll_at(at, text, ui);
    }

    /// The same with what is there.
    pub fn scroll_at(&mut self, at: egui::Pos2, text: &str, mut ui: impl FnMut(&mut egui::Ui)) {
        let is_it = |t: &str| t.lines().next().is_some_and(|t| t.trim() == text);
        for _ in 0..60 {
            if self.places.iter().any(|(t, _)| is_it(t)) {
                return;
            }
            let down = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -30.0),
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            };
            self.frame(vec![egui::Event::PointerMoved(at), down], &mut ui);
            for _ in 0..4 {
                self.frame(Vec::new(), &mut ui);
            }
        }
        panic!(
            "{text} cannot be reached at {:?}:\n{}",
            self.size, self.text
        );
    }

    /// The middle of the first text painted in the last frame that is exactly `text`.
    pub fn middle_of(&self, text: &str) -> Option<egui::Pos2> {
        let found = self.places.iter().find(|(t, _)| t == text);
        found.map(|(_, r)| r.center())
    }
}

impl Window {
    /// Runs a view whose target cannot be allocated, which it learns a frame later, as on the web: it says so in every
    /// frame, does not try again and again, does not ask for frames for ever, and recovers with the next size.
    pub fn check_late_target_failure(
        &mut self,
        gpu: &SharedGpu,
        mut ui: impl FnMut(&mut egui::Ui),
    ) {
        let made = || gpu.renderer.borrow().targets_made();
        for _ in 0..5 {
            self.frame(Vec::new(), &mut ui);
        }
        assert!(!self.text.contains(NO_ROOM), "{}", self.text);
        let before = made();
        gpu.renderer.borrow_mut().simulate(true, true);
        self.size[0] -= 40;
        let mut delay = Duration::ZERO;
        for i in 0..90 {
            delay = self.frame(Vec::new(), &mut ui);
            let says_so = self.text.contains(NO_ROOM);
            assert!(says_so || i < 4, "frame {i}: {}", self.text);
        }
        assert_eq!(made() - before, 1, "targets allocated");
        assert_eq!(delay, Duration::MAX, "asks for more frames");
        // The one frame in which egui showed it, as nobody knew.
        let (errors, _) = gpu.health.take_errors();
        assert!(!errors.is_empty(), "the simulated failure is a real one");

        // There is room again, but nobody knows that before the next target is known to be good.
        gpu.renderer.borrow_mut().simulate(true, false);
        self.size[0] += 20;
        self.frame(Vec::new(), &mut ui);
        assert!(self.text.contains(NO_ROOM), "{}", self.text);
        for _ in 0..5 {
            self.frame(Vec::new(), &mut ui);
        }
        assert!(!self.text.contains(NO_ROOM), "{}", self.text);
        assert_eq!(made() - before, 2, "targets allocated");
        assert_eq!(gpu.health.take_errors(), (Vec::new(), 0));
        gpu.renderer.borrow_mut().simulate(false, false);
    }
}

impl Window {
    /// Where the first text that contains `text` is, if all of it can be seen.
    pub fn find(&self, text: &str) -> Option<egui::Rect> {
        let mut all = self.places.iter();
        all.find(|(t, _)| t.contains(text)).map(|(_, r)| *r)
    }

    /// The box in the bar that shows a medal's ghost.
    pub fn box_of(&self, medal: tmds_core::ghosts::Medal) -> egui::Pos2 {
        let id = crate::tracks::box_id(medal.into());
        self.ctx.read_response(id).expect("a box").rect.center()
    }

    /// What the page with the ghosts is called at this width: its button is where the text is.
    pub fn ghosts_tab(&self) -> Option<(String, egui::Rect)> {
        let is_it = |t: &str| {
            let names = ["Ghosts and lines (", "Ghosts ("];
            names.iter().any(|n| t.starts_with(n))
        };
        let mut all = self.places.iter();
        all.find(|(t, _)| is_it(t.trim())).cloned()
    }

    /// The small arrow beside **Sound**, which opens the card.
    pub fn sound_arrow(&self) -> Option<egui::Pos2> {
        let sound = self.middle_of("Sound")?;
        Some(sound + egui::vec2(crate::sounds::panel::TO_THE_ARROW, 0.0))
    }

    pub fn click(&mut self, text: &str, mut ui: impl FnMut(&mut egui::Ui)) {
        let at = self.find(text);
        let at = at.unwrap_or_else(|| panic!("no {text} to click in:\n{}", self.text));
        self.click_at(at.center(), &mut ui);
    }

    pub fn click_at(&mut self, at: egui::Pos2, mut ui: impl FnMut(&mut egui::Ui)) {
        self.frame(vec![egui::Event::PointerMoved(at)], &mut ui);
        for pressed in [true, false] {
            let press = egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![press], &mut ui);
        }
        self.frame(Vec::new(), &mut ui);
    }

    /// A whole-ROM view in small windows: whichever panels are open, their buttons are there and work. `open` sets the
    /// panels; `list`, `info` and `picture` are texts of the list, the details and the controls of the picture.
    pub fn check_side_panels<V>(
        &mut self,
        v: &mut V,
        open: impl Fn(&mut V, Panels),
        texts: [&str; 3],
    ) where
        V: SourceView,
    {
        let sizes = [([390, 700], true), ([788, 851], false)];
        self.check_side_panels_in(&sizes, v, open, texts);
    }

    /// The same for one that has a layout of its own on a phone. `sizes`: small windows, and whether an open panel is alone there.
    pub fn check_side_panels_in<V>(
        &mut self,
        sizes: &[([u32; 2], bool)],
        v: &mut V,
        open: impl Fn(&mut V, Panels),
        [list, info, picture]: [&str; 3],
    ) where
        V: SourceView,
    {
        let there = |w: &Self| [list, info, picture].map(|t| w.find(t).is_some());
        for &(size, alone) in sizes {
            self.size = size;
            for start in [(false, false), (true, false), (false, true), (true, true)] {
                let what = format!("{size:?} {start:?}");
                open(
                    v,
                    Panels {
                        list: start.0,
                        info: start.1,
                    },
                );
                for _ in 0..3 {
                    self.frame(Vec::new(), |ui| v.ui(ui));
                }
                let [l, i, p] = there(self);
                assert!(!(l && i), "{what}: one at a time");
                assert_eq!(l || i, start != (false, false), "{what}:\n{}", self.text);
                assert_eq!(p, !(alone && (l || i)), "{what}:\n{}", self.text);
                // Closed again, then each opened, which closes the other.
                if l || i {
                    self.click(if l { "List" } else { "Details" }, |ui| v.ui(ui));
                }
                assert_eq!(there(self), [false, false, true], "{what}: closed");
                for (button, want) in [
                    ("List", [true, false, !alone]),
                    ("Details", [false, true, !alone]),
                    ("List", [true, false, !alone]),
                    ("List", [false, false, true]),
                ] {
                    self.click(button, |ui| v.ui(ui));
                    self.frame(Vec::new(), |ui| v.ui(ui));
                    assert_eq!(there(self), want, "{what}: {button}\n{}", self.text);
                }
            }
        }
        // Where there is room, both.
        self.size = [1280, 800];
        for _ in 0..2 {
            self.frame(Vec::new(), |ui| v.ui(ui));
        }
        assert_eq!(there(self), [true; 3], "{}", self.text);
        // One that is closed there is closed again after the window was small for a while.
        self.click("List", |ui| v.ui(ui));
        for size in [[390, 700], [1280, 800]] {
            self.size = size;
            for _ in 0..2 {
                self.frame(Vec::new(), |ui| v.ui(ui));
            }
        }
        assert_eq!(there(self), [false, true, true], "{}", self.text);
        self.click("List", |ui| v.ui(ui));
        self.frame(Vec::new(), |ui| v.ui(ui));
        assert_eq!(there(self), [true; 3], "{}", self.text);
    }
}

/// A view of tracks as the app shows it: upright on a phone the ways to other tracks are in the app's row at the top.
pub fn with_its_ways(v: &mut impl SourceView, ui: &mut egui::Ui) {
    if crate::phone::held(ui.ctx()) == crate::phone::Held::Upright {
        egui::Panel::top("head").show(ui, |ui| ui.horizontal(|ui| v.beside(ui)));
    }
    v.ui(ui);
}

fn collect_text(s: &epaint::Shape, found: &mut impl FnMut(&str, egui::Rect)) {
    match s {
        epaint::Shape::Text(t) => found(t.galley.text(), t.galley.rect.translate(t.pos.to_vec2())),
        epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, found)),
        _ => {}
    }
}

/// What egui-wgpu's painter does for a frame, into a texture.
fn paint(
    rs: &RenderState,
    [width, height]: [u32; 2],
    textures: &epaint::textures::TexturesDelta,
    jobs: &[epaint::ClippedPrimitive],
) -> wgpu::Texture {
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: 1.0,
    };
    let output = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test window"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: rs.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = output.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = rs.renderer.write();
    for (id, deltas) in &textures.set {
        for delta in deltas {
            renderer.update_texture(&rs.device, &rs.queue, *id, delta);
        }
    }
    let mut encoder = rs
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let mut commands = renderer.update_buffers(&rs.device, &rs.queue, &mut encoder, jobs, &screen);
    let mut pass = encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test window"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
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
    renderer.render(&mut pass, jobs, &screen);
    drop(pass);
    commands.push(encoder.finish());
    rs.queue.submit(commands);
    for id in &textures.free {
        renderer.free_texture(id);
    }
    output
}

/// Files by path, made up by a test.
pub struct Files {
    entries: Vec<Entry>,
    bytes: Vec<Vec<u8>>,
}

impl Files {
    pub fn new(files: Vec<(&str, Vec<u8>)>) -> Self {
        let entries = files
            .iter()
            .map(|(path, b)| Entry {
                path: (*path).to_owned(),
                size: b.len() as u64,
            })
            .collect();
        Self {
            entries,
            bytes: files.into_iter().map(|(_, b)| b).collect(),
        }
    }
}

impl DataSource for Files {
    fn label(&self) -> &str {
        "made up"
    }

    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn info(&self, _path: &str) -> Vec<(String, String)> {
        Vec::new()
    }

    fn read(&self, path: &str) -> Result<Cow<'_, [u8]>, DataSourceError> {
        self.entries
            .iter()
            .position(|e| e.path == path)
            .map(|i| Cow::Borrowed(self.bytes[i].as_slice()))
            .ok_or_else(|| DataSourceError::NotFound(path.to_owned()))
    }
}
