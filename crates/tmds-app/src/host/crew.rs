//! Threads that drive the tries of crowds (`tmds_session::Crowd`): as many as the computer has cores, but for two, so that the app itself stays quick.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui;
use tmds_session::{Portion, Session};

/// More of them gain little, and each has a drive in memory.
const MOST: usize = 24;

/// Which tries nothing will come of.
type Broke = (u32, Vec<u32>);

pub struct Crew {
    to: Sender<Portion>,
    from: Receiver<Result<Portion, Broke>>,
    threads: usize,
    /// Portions that were handed out and have not come back.
    out: usize,
    /// Somebody drives, or wants to: all is given back as it is.
    stands_back: Arc<AtomicBool>,
}

fn work(portion: Portion, stands_back: &AtomicBool) -> Result<Portion, Broke> {
    let about = portion.about();
    // A panic is a mistake of ours in one portion. It ends neither the thread nor the others.
    let driven = catch_unwind(AssertUnwindSafe(move || {
        let mut portion = portion;
        portion.go(|| !stands_back.load(Ordering::Relaxed));
        portion
    }));
    driven.map_err(|_| about)
}

impl Crew {
    pub fn new(ctx: &egui::Context) -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let stands_back = Arc::new(AtomicBool::new(false));
        let (to, portions) = channel::<Portion>();
        let portions = Arc::new(Mutex::new(portions));
        let (done, from) = channel();
        let mut threads = 0;
        for _ in 0..cores.saturating_sub(2).clamp(1, MOST) {
            let (portions, done) = (Arc::clone(&portions), done.clone());
            let (flag, ctx) = (Arc::clone(&stands_back), ctx.clone());
            // They end when the app drops its end of the channel.
            let run = move || {
                loop {
                    let next = portions
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .recv();
                    let Ok(portion) = next else { break };
                    if done.send(work(portion, &flag)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            };
            let thread = std::thread::Builder::new().name("tries".into()).spawn(run);
            threads += usize::from(thread.is_ok());
        }
        Self {
            to,
            from,
            threads,
            out: 0,
            stands_back,
        }
    }

    /// Takes back what is done and hands out what comes next: two portions for each thread, so that none of them waits for a picture.
    pub fn turn(&mut self, session: &mut Session) {
        let drives = session.state().drive.is_on();
        self.stands_back.store(drives, Ordering::Relaxed);
        while let Ok(done) = self.from.try_recv() {
            self.out = self.out.saturating_sub(1);
            match done {
                Ok(portion) => session.give_portion(portion),
                Err(broke) => session.portion_broke(broke),
            }
        }
        while self.out < 2 * self.threads {
            let Some(portion) = session.next_portion() else {
                break;
            };
            if let Err(e) = self.to.send(portion) {
                session.give_portion(e.0);
                break;
            }
            self.out += 1;
        }
        if self.threads == 0
            && let Some(mut portion) = session.next_portion()
        {
            // The system gives no threads at all: a little in every turn.
            portion.go(|| false);
            session.give_portion(portion);
        }
    }
}
