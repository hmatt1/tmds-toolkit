//! Between the race, whose steps come when a picture is drawn, and a device that wants samples at any moment. [`Feed`] waits for a few
//! steps before it begins, which is the fixed delay, and bridges short gaps.

use std::collections::VecDeque;

use tmds_session::heard::Heard;

use super::mixer::Mixer;

/// Steps that wait before the first sample is heard: the delay between picture and sound, together with the device's own.
pub const DELAY: usize = 4;
/// More than so many waiting steps would make the sound lag behind the picture.
const MOST_WAITING: usize = DELAY + 6;
/// So many steps the last one is held when no new one comes. After that it is quiet until there are enough again.
const PATIENCE: usize = 6;

/// See the module's text.
pub struct Feed {
    mixer: Mixer,
    waiting: VecDeque<Vec<Heard>>,
    last: Vec<Heard>,
    held: usize,
    /// It waits for [`DELAY`] steps.
    is_filling: bool,
    made: Vec<f32>,
    used: usize,
}

impl Feed {
    pub fn new(mixer: Mixer) -> Self {
        Self {
            mixer,
            waiting: VecDeque::new(),
            last: Vec::new(),
            held: 0,
            is_filling: true,
            made: Vec::new(),
            used: 0,
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.mixer.set_volume(volume);
    }

    /// What is heard in the next step.
    pub fn push(&mut self, step: Vec<Heard>) {
        self.waiting.push_back(step);
        if self.waiting.len() > MOST_WAITING {
            // Nothing is lost for long: each step says everything that is heard in it.
            self.waiting.drain(..self.waiting.len() - DELAY);
        }
    }

    /// Everything is over: fades out within a step.
    pub fn silence(&mut self) {
        self.waiting.clear();
        self.last.clear();
        self.is_filling = true;
    }

    /// The next two samples, left and right.
    pub fn next(&mut self) -> [f32; 2] {
        if self.used >= self.made.len() {
            self.make();
        }
        let at = self.used;
        self.used += 2;
        match self.made.get(at..at + 2) {
            Some(s) => [s[0], s[1]],
            None => [0.0; 2],
        }
    }

    fn make(&mut self) {
        self.made.clear();
        self.used = 0;
        if self.is_filling && self.waiting.len() >= DELAY {
            self.is_filling = false;
        }
        if !self.is_filling {
            match self.waiting.pop_front() {
                Some(step) => (self.last, self.held) = (step, 0),
                None if self.held < PATIENCE => self.held += 1,
                None => {
                    self.last.clear();
                    self.is_filling = true;
                }
            }
        }
        self.mixer.step(&self.last, &mut self.made);
    }
}

#[cfg(test)]
mod tests {
    use super::super::mixer::STEP;
    use super::super::mixer::tests::{ENGINE, RATE, bank, heard};
    use super::*;

    fn feed() -> Feed {
        Feed::new(Mixer::new(bank(), RATE, 1.0))
    }

    /// The loudest of so many steps from now on.
    fn listen(f: &mut Feed, steps: f64) -> f32 {
        let n = (steps * RATE * STEP.0 / STEP.1) as usize;
        (0..n).fold(0.0, |a, _| a.max(f.next()[0].abs()))
    }

    #[test]
    fn a_feed_begins_after_a_fixed_delay() {
        let mut f = feed();
        let engine = || vec![heard(0, ENGINE, 127, 0, 0)];
        for _ in 0..DELAY - 1 {
            f.push(engine());
            assert_eq!(listen(&mut f, 1.0), 0.0);
        }
        f.push(engine());
        assert!(listen(&mut f, 2.0) > 0.2);
    }

    #[test]
    fn a_feed_bridges_a_gap_and_gives_up_on_a_long_one() {
        let mut f = feed();
        let engine = || vec![heard(0, ENGINE, 127, 0, 0)];
        (0..DELAY).for_each(|_| f.push(engine()));
        listen(&mut f, DELAY as f64 + 1.0);
        assert!(listen(&mut f, 3.0) > 0.4, "held");
        listen(&mut f, 4.0);
        assert_eq!(listen(&mut f, 3.0), 0.0, "quiet");
        // It begins again with the same delay.
        f.push(engine());
        assert_eq!(listen(&mut f, 1.0), 0.0);
        (0..DELAY).for_each(|_| f.push(engine()));
        assert!(listen(&mut f, 3.0) > 0.2);
        f.silence();
        listen(&mut f, 2.0);
        assert_eq!(listen(&mut f, 2.0), 0.0);
    }

    #[test]
    fn the_volume_can_change_while_it_plays() {
        let mut f = feed();
        let engine = || vec![heard(0, ENGINE, 127, 0, 0)];
        (0..DELAY).for_each(|_| f.push(engine()));
        f.set_volume(0.0);
        listen(&mut f, 2.0);
        assert_eq!(listen(&mut f, 1.0), 0.0);
    }

    #[test]
    fn a_feed_does_not_fall_behind() {
        let mut f = feed();
        (0..500).for_each(|_| f.push(Vec::new()));
        assert!(f.waiting.len() <= MOST_WAITING);
    }
}
