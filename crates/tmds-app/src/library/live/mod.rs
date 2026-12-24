//! The library as the site has it without a recycle bin (commit `a9c77b8`): the very sources, only without their tests. **Never to be changed.** For tests
//! alone: whatever this version does with a list and files of the present one, nothing of the recycle bin may be lost, and whatever it has written has to
//! open here. An old tab, or an old program beside a new one, does just that.

#![allow(
    dead_code,
    unused_imports,
    clippy::pedantic,
    reason = "as it was then, and only a part is used"
)]

pub mod folder;
pub mod index;
pub mod rules;
pub mod store;

pub use super::ghost;
