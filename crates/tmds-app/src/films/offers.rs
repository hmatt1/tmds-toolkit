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
    /// For tests: there is no encoder.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub none: bool,
    /// And it takes its time to answer.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub late: bool,
    /// And it can do no sound.
    #[cfg(all(test, windows))]
    pub silent: bool,
}

#[cfg(not(target_arch = "wasm32"))]
type Answer = std::sync::mpsc::Receiver<Found>;
#[cfg(target_arch = "wasm32")]
type Answer = std::rc::Rc<std::cell::RefCell<Option<Found>>>;

struct Asked {
    about: Settings,
    answer: Answer,
}

/// What an encoder is asked about: all but which part of the race it is. That makes no difference to it, and can change with every picture. How long a film may be
/// is looked at elsewhere ([`super::Order::check`]).
fn any_part(settings: &Settings) -> Settings {
    Settings {
        from_step: 0,
        to_step: 60,
        ..settings.clone()
    }
}

impl Offers {
    /// The answer for these settings, if it is known. Else it is asked for, one after the other.
    pub fn of(&mut self, ctx: &egui::Context, settings: &Settings) -> Option<Found> {
        #[cfg(all(test, not(target_arch = "wasm32")))]
        if self.late {
            return None;
        }
        #[cfg(all(test, not(target_arch = "wasm32")))]
        if self.none {
            return Some(Offer {
                video: false,
                sound: false,
                why: Some("There is no video encoder in this test.".into()),
            });
        }
        let settings = &any_part(settings);
        self.poll();
        if let Some((_, found)) = self.known.iter().find(|(s, _)| s == settings) {
            #[cfg(all(test, windows))]
            if self.silent {
                return Some(Offer {
                    sound: false,
                    ..found.clone()
                });
            }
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use tmds_video::{Quality, Ratio};

    use super::*;

    /// "To here" is another place in every picture while the race goes on. The encoder is asked about it once.
    #[test]
    fn a_race_that_goes_on_asks_nothing_new() {
        let ctx = egui::Context::default();
        let of = |to_step| Settings {
            size: (1280, 720),
            rate: Ratio { num: 60, den: 1 },
            quality: Quality::Good,
            from_step: 0,
            to_step,
            speed: Ratio::ONE,
            sound: true,
        };
        let mut offers = Offers::default();
        let yes = Offer {
            video: true,
            sound: true,
            why: None,
        };
        // As if it had answered. Really asking it here would load Windows' libraries beside the test that creates the graphics device, and some drivers do not survive that.
        offers.learn(any_part(&of(100)), yes.clone());
        for to_step in 101..400 {
            assert_eq!(offers.of(&ctx, &of(to_step)), Some(yes.clone()));
        }
        assert!(offers.asked.is_none());
    }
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
