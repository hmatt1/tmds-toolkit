//! Workers that drive the tries of crowds in a browser, as `crew.rs` has threads (`docs/studio/crowds.md` 2.1). A page on a plain server shares no memory with them, so
//! they get messages: the program once, a pack and its world once, and then the numbers of tries.
//!
//! **There is no second program.** The browser gives a worker the one that it has compiled for this page, so both are always of one version, nothing more is loaded, and it
//! works without a network.
//!
//! **Whatever goes wrong with a worker costs nothing but time:** what it had is given back, and others or the page itself drive it.

use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui;
use tmds_session::{Elsewhere, Portion, Session};
use wasm_bindgen::prelude::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::js_sys::{Array, Reflect, Uint8Array, Uint32Array};
use web_sys::{Blob, BlobPropertyBag, MessageEvent, Url, Worker, WorkerOptions, WorkerType};
use web_time::{Duration, Instant};

/// More of them gain little; a phone has less memory, and gets hot.
const MOST: usize = 8;
const MOST_ON_A_PHONE: usize = 4;
/// For fewer tries nobody is asked: the page has them before a worker has begun.
const LEAST: usize = 60;
/// One that has said nothing for so long, while this page was running, is as good as gone.
const PATIENCE: Duration = Duration::from_secs(10);
/// If none has said anything for so long, the page drives as well: nobody should wait for that.
const SILENCE: Duration = Duration::from_secs(2);

/// One thing after the other, as they come. The program is this page's own.
const WORKER: &str = "
let app, all = Promise.resolve();
const say = (what, id, bytes) => postMessage([what, id, bytes], bytes ? [bytes.buffer] : []);
onmessage = ({ data: [what, id, a, b] }) => {
  all = all.then(async () => {
    if (what === 'program') {
      app = await import(a);
      app.initSync({ module: b });
      say('ready', id);
    } else if (what === 'open') {
      if (!app.tries_open(a, b)) throw new Error('another track');
    } else {
      say('done', id, app.tries_drive(a));
    }
  }).catch((e) => { say('failed', id); close(); });
};
";

thread_local! {
    /// In a worker: what it drives on.
    static OPEN: RefCell<Option<Elsewhere>> = const { RefCell::new(None) };
}

/// In a worker.
pub fn open(pack: &[u8], world: &[u8]) -> bool {
    OPEN.with_borrow_mut(|o| {
        *o = Elsewhere::open(pack, world);
        o.is_some()
    })
}

/// In a worker.
pub fn drive(tries: &[u32]) -> Vec<u8> {
    OPEN.with_borrow(|o| o.as_ref().map_or_else(Vec::new, |o| o.drive(tries)))
}

enum Said {
    Ready,
    Done(u32, Vec<u8>),
    Failed,
}

type Heard = Rc<RefCell<Vec<(u32, Said)>>>;

/// A worker, and what it has to do.
struct Mate {
    id: u32,
    worker: Worker,
    is_ready: bool,
    /// Which pack and world it has.
    of: Option<Portion>,
    out: Vec<(u32, Portion)>,
    /// How long nothing has come from it.
    silent: Duration,
    _hears: Closure<dyn FnMut(MessageEvent)>,
    _fails: Closure<dyn FnMut()>,
}

impl Drop for Mate {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onerror(None);
        self.worker.set_onmessageerror(None);
        self.worker.terminate();
    }
}

fn text(v: &JsValue) -> String {
    v.as_string().unwrap_or_default()
}

fn said(e: &MessageEvent) -> Said {
    let all = Array::from(&e.data());
    let id = all.get(1).as_f64().unwrap_or(-1.0);
    match &*text(&all.get(0)) {
        "ready" => Said::Ready,
        "done" => match all.get(2).dyn_into::<Uint8Array>() {
            Ok(bytes) => Said::Done(id as u32, bytes.to_vec()),
            Err(_) => Said::Failed,
        },
        _ => Said::Failed,
    }
}

impl Mate {
    fn new(id: u32, from: &str, app: &JsValue, heard: &Heard, ctx: &egui::Context) -> Option<Self> {
        let options = WorkerOptions::new();
        options.set_type(WorkerType::Module);
        let worker = Worker::new_with_options(from, &options).ok()?;
        let tell = {
            let (heard, ctx) = (Rc::clone(heard), ctx.clone());
            move |said| {
                heard.borrow_mut().push((id, said));
                ctx.request_repaint();
            }
        };
        let also = tell.clone();
        let hears = Closure::<dyn FnMut(MessageEvent)>::new(move |e| tell(said(&e)));
        let fails = Closure::<dyn FnMut()>::new(move || also(Said::Failed));
        worker.set_onmessage(Some(hears.as_ref().unchecked_ref()));
        worker.set_onerror(Some(fails.as_ref().unchecked_ref()));
        worker.set_onmessageerror(Some(fails.as_ref().unchecked_ref()));
        let mate = Self {
            id,
            worker,
            is_ready: false,
            of: None,
            out: Vec::new(),
            silent: Duration::ZERO,
            _hears: hears,
            _fails: fails,
        };
        mate.say("program", 0, app, &wasm_bindgen::module())?;
        Some(mate)
    }

    fn say(&self, what: &str, id: u32, a: &JsValue, b: &JsValue) -> Option<()> {
        let all = Array::of4(&what.into(), &id.into(), a, b);
        self.worker.post_message(&all).ok()
    }
}

#[derive(Default)]
pub struct Team {
    mates: Vec<Mate>,
    /// The address of [`WORKER`]. It stays: some browsers read from it later than one would think.
    script: Option<String>,
    heard: Heard,
    /// What the workers get for a training, made once.
    bytes: Option<(Portion, [Uint8Array; 2])>,
    /// Of this one no world can go to a worker.
    only_here: Option<Portion>,
    /// Workers don't work here: they can't be made, or have all failed.
    has_given_up: bool,
    last: Option<Instant>,
    next: u32,
}

/// As many as the computer has cores, but for two, so that the page itself stays quick.
fn how_many(ctx: &egui::Context) -> usize {
    let cores = web_sys::window().map_or(1.0, |w| w.navigator().hardware_concurrency());
    let most = match crate::phone::is_for_fingers(ctx) {
        true => MOST_ON_A_PHONE,
        false => MOST,
    };
    (cores as usize).saturating_sub(2).clamp(1, most)
}

impl Team {
    /// Takes back what is done and hands out what comes next. Whether workers do it: then the page itself need not.
    pub fn turn(&mut self, session: &mut Session, ctx: &egui::Context) -> bool {
        let now = Instant::now();
        // A page that nobody sees has no turns, and a computer may have slept.
        let since = self.last.replace(now).map_or(Duration::ZERO, |l| now - l);
        let since = since.min(Duration::from_secs(1));
        if session.state().drive.is_on() || !session.is_driving_crowds() {
            self.dismiss(session);
            return false;
        }
        self.listen(session, since);
        if self.has_given_up {
            return false;
        }
        if self.mates.is_empty() {
            let coming = session.state().crowds().iter().map(|c| c.count().coming);
            if coming.sum::<usize>() >= LEAST {
                self.begin(ctx);
            }
            return false;
        }
        // Two for each, so that none of them waits for a picture.
        for enough in [1, 2] {
            for m in 0..self.mates.len() {
                if self.mates[m].is_ready && self.mates[m].out.len() < enough {
                    let Some(p) = session.next_portion() else {
                        break;
                    };
                    if let Some(p) = self.hand(m, p) {
                        session.give_portion(p);
                        return false;
                    }
                }
            }
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        let is_at_it = |m: &Mate| m.is_ready && m.silent < SILENCE;
        self.mates.iter().any(is_at_it)
    }

    /// They end, and what they had is given back.
    fn dismiss(&mut self, session: &mut Session) {
        for mut m in self.mates.drain(..) {
            m.out.drain(..).for_each(|(_, p)| session.give_portion(p));
        }
        self.heard.borrow_mut().clear();
        (self.bytes, self.only_here) = (None, None);
    }

    fn begin(&mut self, ctx: &egui::Context) {
        let window: JsValue = web_sys::window().into();
        // `Trunk.toml` sets it, a moment after the start.
        let app = Reflect::get(&window, &"tmdsProgram".into()).unwrap_or_default();
        if !app.is_string() {
            return;
        }
        if self.script.is_none() {
            let options = BlobPropertyBag::new();
            options.set_type("text/javascript");
            let source =
                Blob::new_with_str_sequence_and_options(&Array::of1(&WORKER.into()), &options);
            self.script = source
                .and_then(|s| Url::create_object_url_with_blob(&s))
                .ok();
        }
        if let Some(from) = &self.script {
            for _ in 0..how_many(ctx) {
                self.next += 1;
                let Some(m) = Mate::new(self.next, from, &app, &self.heard, ctx) else {
                    break;
                };
                self.mates.push(m);
            }
        }
        if self.mates.is_empty() {
            self.gives_up();
        }
    }

    fn gives_up(&mut self) {
        self.has_given_up = true;
        log::info!("tries are driven by the page itself: no worker works here");
    }

    fn listen(&mut self, session: &mut Session, since: Duration) {
        let mut failed = Vec::new();
        for m in &mut self.mates {
            m.silent += since;
            let waits = !m.is_ready || !m.out.is_empty();
            if waits && m.silent > PATIENCE {
                failed.push(m.id);
            }
        }
        for (id, said) in self.heard.take() {
            let Some(m) = self.mates.iter_mut().find(|m| m.id == id) else {
                continue;
            };
            m.silent = Duration::ZERO;
            failed.retain(|f| *f != id);
            match said {
                Said::Ready => m.is_ready = true,
                Said::Done(of, bytes) => {
                    let at = m.out.iter().position(|(o, _)| *o == of);
                    if let Some((_, mut p)) = at.map(|at| m.out.remove(at)) {
                        let is_good = p.come_back(&bytes);
                        session.give_portion(p);
                        if !is_good {
                            failed.push(id);
                        }
                    }
                }
                Said::Failed => failed.push(id),
            }
        }
        if failed.is_empty() {
            return;
        }
        for m in self.mates.iter_mut().filter(|m| failed.contains(&m.id)) {
            m.out.drain(..).for_each(|(_, p)| session.give_portion(p));
        }
        self.mates.retain(|m| !failed.contains(&m.id));
        if self.mates.is_empty() {
            self.gives_up();
        }
    }

    /// Gives this portion to a worker, or back.
    fn hand(&mut self, m: usize, p: Portion) -> Option<Portion> {
        let is_it = |of: &Option<Portion>| of.as_ref().is_some_and(|of| of.is_of_the_same(&p));
        if is_it(&self.only_here) {
            return Some(p);
        }
        if !self.bytes.as_ref().is_some_and(|b| b.0.is_of_the_same(&p)) {
            let Some(bytes) = p.to_go_elsewhere() else {
                self.only_here = Some(p.clone());
                return Some(p);
            };
            self.bytes = Some((p.clone(), bytes.map(|b| Uint8Array::from(&b[..]))));
        }
        let mate = &mut self.mates[m];
        if let (false, Some((_, [pack, world]))) = (is_it(&mate.of), &self.bytes) {
            mate.say("open", 0, pack, world);
            mate.of = Some(p.clone());
        }
        if mate.out.is_empty() {
            mate.silent = Duration::ZERO;
        }
        self.next += 1;
        // If it can't be said, nothing comes back, and that is noticed.
        let tries = Uint32Array::from(&p.tries()[..]);
        mate.say("drive", self.next, &tries, &JsValue::UNDEFINED);
        mate.out.push((self.next, p));
        None
    }
}
