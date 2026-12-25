//! Many cars at once, each with its own state, for training and searching.
//!
//! With the feature `parallel` the cars are shared out among the threads of the [rayon](https://docs.rs/rayon) pool the call is made
//! in; without it they are driven one after the other. Cars share nothing but the worlds, which nobody changes, so the result is that
//! of [`crate::step`] for each of them, whatever the number of threads.

use crate::{Buttons, Events, State, Stop, World, step};

/// Which car drives in which world.
#[derive(Debug, Clone, Copy)]
pub struct Worlds<'a> {
    list: &'a [World],
    of: Option<&'a [u32]>,
}

impl<'a> Worlds<'a> {
    /// All cars in the same one.
    pub fn one(world: &'a World) -> Self {
        Self {
            list: std::slice::from_ref(world),
            of: None,
        }
    }

    /// Car `i` in `list[of[i]]`.
    ///
    /// # Panics
    /// If `of` names a world that is not in the list.
    pub fn each(list: &'a [World], of: &'a [u32]) -> Self {
        assert!(
            of.iter().all(|&w| (w as usize) < list.len()),
            "no such world"
        );
        Self { list, of: Some(of) }
    }

    pub fn of(&self, car: usize) -> &'a World {
        &self.list[self.of.map_or(0, |of| of[car] as usize)]
    }
}

/// The fewest cars worth waking another thread for. Less than twice as many are driven by the caller itself.
pub const CARS_A_THREAD: usize = 16;

/// One update of every car: [`step`] with `buttons[i]` for `states[i]`, its result in `results[i]`.
///
/// # Panics
/// If the lists are not equally long. For the states the same holds as in [`step`].
pub fn step_batch(
    worlds: Worlds<'_>,
    states: &mut [State],
    buttons: &[Buttons],
    results: &mut [Result<Events, Stop>],
) {
    let n = states.len();
    assert!(
        buttons.len() == n && results.len() == n && worlds.of.is_none_or(|of| of.len() == n),
        "one of everything for each car"
    );
    let one = |i: usize, state: &mut State, result: &mut Result<Events, Stop>| {
        *result = step(worlds.of(i), state, buttons[i], &mut ());
    };
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        states
            .par_iter_mut()
            .zip(results)
            .enumerate()
            .with_min_len(CARS_A_THREAD)
            .for_each(|(i, (state, result))| one(i, state, result));
    }
    #[cfg(not(feature = "parallel"))]
    for (i, (state, result)) in states.iter_mut().zip(results).enumerate() {
        one(i, state, result);
    }
}
