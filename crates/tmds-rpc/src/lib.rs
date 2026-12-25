//! The studio for programs (`docs/studio/scripting.md`): a session without a window ([`Headless`]), what callers may do and what they get ([`Desk`]), and the
//! lines they talk in ([`protocol`]). The commands themselves are those of `tmds-session`: nothing here is a second way to do a thing.
//!
//! There is no network in here, and nothing that keeps anything. An app that is open can be joined ([`join`]), if the person lets programs do so.

#![forbid(unsafe_code)]

pub mod desk;
mod folders;
mod headless;
pub mod help;
pub mod join;
mod mcp;
#[cfg(test)]
mod mcp_tests;
mod never_over;
mod picture;
pub mod protocol;
mod seat;
mod stored;
#[cfg(test)]
mod tests;
pub mod typed;

pub use desk::{API, Calls, Desk, Rights, never};
pub use folders::{Folder, NotThatFolder, VideosFolder, video_name};
pub use headless::{Game, Headless, Opened, Tracks, about, failed, what};
pub use mcp::Mcp;
pub use never_over::{Kept, never_over};
pub use seat::{Begun, Event, Host, Seat, Waits};
pub use stored::place as library_place;
