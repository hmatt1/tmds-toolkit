//! What this computer or browser can do, tried out once for each choice. That takes up to some seconds the first time, so nobody waits for it.

use eframe::egui;
use tmds_video::{Offer, Settings};

/// What an encoder is opened with.
#[cfg(not(target_arch = "wasm32"))]
pub type Found = Offer;
#[cfg(target_arch = "wasm32")]
pub type Found = tmds_video::web::Choice;

#[cfg(not(target_arch = "wasm32"))]
pub fn in_short(found: &Found) -> Offer {
    found.clone()
}

#[cfg(target_arch = "wasm32")]
pub fn in_short(found: &Found) -> Offer {
    found.offer.clone()
}

/// Answers that are kept.
const KEPT: usize = 16;

#[derive(Default)]
pub struct Offers {
    known: Vec<(Settings, Found)>,
    asked: Option<Asked>,
}

#[cfg(not(target_arch = "wasm32"))]
type Answer = std::sync::mpsc::Receiver<Found>;
#[cfg(target_arch = "wasm32")]
type Answer = std::rc::Rc<std::cell::RefCell<Option<Found>>>;

struct Asked {
    about: Settings,
    answer: Answer,
}

impl Offers {
    /// The answer for these settings, if it is known. Else it is asked for, one after the other.
    pub fn of(&mut self, ctx: &egui::Context, settings: &Settings) -> Option<Found> {
        self.poll();
        if let Some((_, found)) = self.known.iter().find(|(s, _)| s == settings) {
            return Some(found.clone());
        }
        if self.asked.is_none() {
            self.asked = Some(Asked {
                about: settings.clone(),
                answer: ask(ctx, settings.clone()),
            });
        }
        None
    }

    /// Takes an answer that has come.
    pub fn poll(&mut self) {
        let Some(asked) = &self.asked else { return };
        #[cfg(not(target_arch = "wasm32"))]
        let found = match asked.answer.try_recv() {
            Ok(found) => Some(found),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Offer {
                video: false,
                sound: false,
                why: Some("It could not be found out what this computer can do.".into()),
            }),
        };
        #[cfg(target_arch = "wasm32")]
        let found = asked.answer.borrow_mut().take();
        if let Some(found) = found
            && let Some(asked) = self.asked.take()
        {
            self.learn(asked.about, found);
        }
    }

    /// Something is known now.
    pub fn learn(&mut self, about: Settings, found: Found) {
        if self.known.len() == KEPT {
            self.known.remove(0);
        }
        self.known.push((about, found));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn ask(ctx: &egui::Context, settings: Settings) -> Answer {
    let (to, answer) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    // Without a thread nobody answers, and that is an answer, too.
    let _ = std::thread::Builder::new()
        .name("films".into())
        .spawn(move || {
            let _ = to.send(tmds_video::look(&settings));
            ctx.request_repaint();
        });
    answer
}

#[cfg(target_arch = "wasm32")]
fn ask(ctx: &egui::Context, settings: Settings) -> Answer {
    let answer = Answer::default();
    let (to, ctx) = (std::rc::Rc::clone(&answer), ctx.clone());
    wasm_bindgen_futures::spawn_local(async move {
        let found = tmds_video::web::look(&settings).await;
        *to.borrow_mut() = Some(found);
        ctx.request_repaint();
    });
    answer
}
