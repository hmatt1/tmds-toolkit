//! The strands that a picture holds on the GPU: thousands of thin lines in bundles, each line under a number. Whose they are it does not know; for the tries of
//! trainings that is in `crowd.rs`. The points of a line go there once. Which lines are seen, and in which colours, is written anew when it changes.

use std::collections::{BTreeMap, HashSet};

use tmds_render::{GpuStrands, Renderer, StrandLook, StrandPoint, StrandsDraw};

/// A bundle in a frame.
#[derive(Clone, Copy, Debug)]
pub struct BundleDraw {
    pub bundle: u32,
    pub look: StrandLook,
}

#[derive(Default)]
struct Bundle {
    buffers: Vec<GpuStrands>,
    /// Which lines are in each of them, and with how many points.
    parts: Vec<Vec<(u32, usize)>>,
    lines: HashSet<u32>,
    /// What the colours were made of.
    painted: Option<u64>,
}

#[derive(Default)]
pub struct HeldStrands {
    bundles: BTreeMap<u32, Bundle>,
    /// Why they cannot be shown.
    pub error: Option<String>,
    /// The bundles that were there then, each with the number of what was wanted of it, once that is known. They are not tried again before something else is wanted
    /// ([`HeldStrands::keep`]): in every frame anew they would keep the computer busy for nothing.
    failed: BTreeMap<u32, Option<u64>>,
}

impl HeldStrands {
    pub fn holds(&self, bundle: u32, line: u32) -> bool {
        let b = self.bundles.get(&bundle);
        b.is_some_and(|b| b.lines.contains(&line))
    }

    /// Whether the colours of a bundle are those of this number.
    pub fn is_painted(&self, bundle: u32, number: u64) -> bool {
        let b = self.bundles.get(&bundle);
        b.is_some_and(|b| b.painted == Some(number))
    }

    /// Puts lines into a bundle, each with its colour.
    pub fn put(
        &mut self,
        renderer: &mut Renderer,
        bundle: u32,
        lines: &[(u32, Vec<StrandPoint>)],
        colour: impl Fn(u32) -> [u8; 4],
    ) {
        if self.has_failed(bundle) {
            return;
        }
        let b = self.bundles.entry(bundle).or_default();
        for (line, points) in lines {
            b.lines.insert(*line);
            let colours = vec![colour(*line); points.len()];
            let mut from = 0;
            while from < points.len() {
                let there = b.buffers.last().map_or(0, |last| {
                    renderer.push_strands(last, &points[from..], &colours[from..])
                });
                if there > 0
                    && let Some(parts) = b.parts.last_mut()
                {
                    parts.push((*line, there));
                }
                if from + there >= points.len() {
                    break;
                }
                // The next buffer begins where this one ends, or there would be a gap.
                from = (from + there).saturating_sub(usize::from(there > 0));
                b.buffers.push(renderer.new_strands());
                b.parts.push(Vec::new());
            }
        }
    }

    /// Colours all lines of a bundle; those with an alpha of 0 are not seen. `number`: another one for other colours.
    pub fn paint(
        &mut self,
        renderer: &Renderer,
        bundle: u32,
        number: u64,
        colour: impl Fn(u32) -> [u8; 4],
    ) {
        let Some(b) = self.bundles.get_mut(&bundle) else {
            return;
        };
        for (buffer, parts) in b.buffers.iter().zip(&b.parts) {
            let mut colours = Vec::with_capacity(buffer.len());
            for (line, points) in parts {
                colours.resize(colours.len() + points, colour(*line));
            }
            renderer.paint_strands(buffer, &colours);
        }
        b.painted = Some(number);
    }

    /// Lets go of all other bundles. `seen`: the number of what is wanted of a bundle now, or `None` if none of its lines is to be seen. One that had no room is tried again with another
    /// number, or when it was not to be seen for a while.
    pub fn keep(&mut self, wanted: impl Fn(u32) -> bool, seen: impl Fn(u32) -> Option<u64>) {
        self.bundles.retain(|k, _| wanted(*k));
        self.failed.retain(|k, was| {
            let now = seen(*k);
            now.is_some_and(|n| *was.get_or_insert(n) == n)
        });
        if self.failed.is_empty() {
            self.error = None;
        }
    }

    /// Whether there was no room for the lines of this bundle, and nothing else is wanted of it since.
    pub fn has_failed(&self, bundle: u32) -> bool {
        self.failed.contains_key(&bundle)
    }

    pub(super) fn fail(&mut self, error: &str) {
        let all = std::mem::take(&mut self.bundles);
        self.failed.extend(all.into_keys().map(|k| (k, None)));
        self.error = Some(format!(
            "The lines of the tries cannot be shown: {error}. Fewer tries may have room."
        ));
    }

    /// Lets go of all of them if there was no room for one. Whether that is so.
    pub fn drop_failed(&mut self) -> bool {
        let mut all = self.bundles.values().flat_map(|b| &b.buffers);
        let error = all.find_map(|b| b.work().error());
        if let Some(e) = &error {
            self.fail(e);
        }
        error.is_some()
    }

    pub fn draws<'a>(&'a self, all: &'a [BundleDraw]) -> impl Iterator<Item = StrandsDraw<'a>> {
        all.iter().filter_map(|d| {
            Some(StrandsDraw {
                strands: &self.bundles.get(&d.bundle)?.buffers,
                look: d.look,
            })
        })
    }

    /// Lines and points that are held.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn count(&self) -> (usize, usize) {
        let lines = self.bundles.values().map(|b| b.lines.len()).sum();
        let buffers = self.bundles.values().flat_map(|b| &b.buffers);
        (lines, buffers.map(GpuStrands::len).sum())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::test_gpu::gpu;
    use tmds_render::STRAND_POINTS;

    /// A line that begins in one buffer goes on in the next one, without a gap, and has its colour in both.
    #[test]
    fn a_line_goes_on_in_the_next_buffer() {
        let Some(shared) = gpu("a_line_goes_on_in_the_next_buffer") else {
            return;
        };
        let mut r = Renderer::new(&shared.device, &shared.queue);
        let mut held = HeldStrands::default();
        let line = |from: usize, n: usize| -> Vec<StrandPoint> {
            let point = |i: usize| StrandPoint {
                at: [i as f32, 0.0, 0.0],
                step: i as f32,
            };
            (from..from + n).map(point).collect()
        };
        let half = STRAND_POINTS / 2 + 10;
        let lines = [(3, line(0, half)), (8, line(0, half)), (9, line(0, 5))];
        held.put(&mut r, 1, &lines, |_| [255; 4]);
        // One point is in both.
        assert_eq!(held.count(), (3, 2 * half + 5 + 1));
        assert!(held.holds(1, 8) && !held.holds(1, 4) && !held.holds(2, 8));
        let b = &held.bundles[&1];
        assert_eq!(b.buffers.len(), 2);
        for (buffer, parts) in b.buffers.iter().zip(&b.parts) {
            assert_eq!(parts.iter().map(|p| p.1).sum::<usize>(), buffer.len());
        }
        held.paint(&r, 1, 7, |line| [line as u8; 4]);
        assert!(held.is_painted(1, 7) && !held.is_painted(1, 8));
        assert_eq!(r.take_error(), None);
        assert!(!held.drop_failed());
        held.keep(|b| b != 1, |_| None);
        assert_eq!(held.count(), (0, 0));

        // What had no room is not tried again in every frame, until something else is wanted, or it is wanted again.
        held.put(&mut r, 1, &lines, |_| [255; 4]);
        held.fail("no room");
        assert_eq!(held.count(), (0, 0));
        let uploads = r.uploads_made();
        for _ in 0..3 {
            held.keep(|_| true, |_| Some(5));
            held.put(&mut r, 1, &lines, |_| [255; 4]);
            assert!(held.has_failed(1) && !held.has_failed(2));
            assert!(held.error.as_ref().is_some_and(|e| e.contains("no room")));
        }
        assert_eq!((held.count(), r.uploads_made()), ((0, 0), uploads));
        held.keep(|_| true, |_| Some(6));
        assert!(!held.has_failed(1) && held.error.is_none());
        held.put(&mut r, 1, &lines, |_| [255; 4]);
        assert_eq!(held.count().0, 3);
        held.fail("no room");
        held.keep(|_| true, |_| Some(6));
        held.keep(|_| true, |_| None);
        assert!(!held.has_failed(1) && held.error.is_none());
    }
}
