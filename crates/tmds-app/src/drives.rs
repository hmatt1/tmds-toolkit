//! Kept drives when a game is closed or forgotten, or the window: they are named before, and come back when the game is open again. The session has them
//! (`tmds-session`, `kept.rs`); here is what is said and asked.

use eframe::egui;
use tmds_session::DriveBringBack;

use super::flow::{Do, FIRST_VIEW, Page};
use super::{TmdsApp, view_named};
use crate::library::ghost;
use crate::library::pages::{Act, Thing};

/// "Drive 1, Mine and your last drive".
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        // More than anybody reads.
        [first, second, third, rest @ ..] if rest.len() > 1 => {
            format!("{first}, {second}, {third} and {} more", rest.len())
        }
        [some @ .., last] => format!("{} and {last}", some.join(", ")),
    }
}

/// While the window waits for the storage.
#[cfg(not(target_arch = "wasm32"))]
const CLOSING: &str = "Storing what is not stored yet. Then the window closes by itself.";

/// Where they end for good.
const END: &str = if cfg!(target_arch = "wasm32") {
    "before you close this page"
} else {
    "before you close the program"
};

/// What is asked before drives go that are nowhere else.
fn question(names: &[String], for_good: bool) -> String {
    let (are, they) = if names.len() == 1 {
        ("is", "It goes")
    } else {
        ("are", "They go")
    };
    let all = list(names);
    // A name can begin with any letter.
    let mut letters = all.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    let all: String = first.chain(letters).collect();
    if for_good {
        return format!("{all} {are} not stored on this device. {they} for good.");
    }
    let come = if names.len() == 1 { "comes" } else { "come" };
    format!(
        "{all} {are} not stored on this device. {they} with the game, and {come} back if you open it again {END}."
    )
}

/// The same before the window closes. `film`: one is being made. A game can go without that.
#[cfg(not(target_arch = "wasm32"))]
fn question_of_the_window(unsaved: &[String], film: bool) -> Option<String> {
    let video = "A video is still being saved. Close anyway and lose it?";
    match (unsaved, film) {
        ([], false) => None,
        ([], true) => Some(video.into()),
        (all, false) => Some(question(all, true)),
        (all, true) => Some(format!("{} {video}", question(all, true))),
    }
}

impl TmdsApp {
    /// Whether something else has to be answered before this is done.
    pub(super) fn asks_about_drives(&mut self, act: &Act) -> bool {
        let closes = *act == Act::Close(Thing::Game);
        let for_good = *act == Act::ForgetEverything;
        if !closes && !for_good && *act != Act::Remove(Thing::Game) {
            return false;
        }
        if !for_good {
            self.store_blocks_now();
        }
        // A finished drive is not the game's: it goes on being stored without it.
        self.host.shell().session().hand_over();
        let waiting = self.names_not_stored();
        let (mut unsaved, any) = {
            let shell = self.host.shell();
            let session = shell.session();
            let names = session.goes_with_the_game();
            (names, !session.drive_names().is_empty())
        };
        unsaved.retain(|n| !waiting.contains(n));
        // Those that are only open stay so when the game is closed. Tracks go with it.
        // Changed blocks do as well, and nothing brings them back.
        let (unsaved, gone) = if for_good {
            (Vec::new(), self.host.unsaved())
        } else {
            let tracks = self.host.open_tracks.iter().cloned();
            let come_back: Vec<String> = unsaved.into_iter().chain(tracks).collect();
            (come_back, self.blocks_that_go())
        };
        let both = [(&unsaved, false), (&gone, true)];
        let both = both.into_iter().filter(|(all, _)| !all.is_empty());
        let text: Vec<String> = both.map(|(all, gone)| question(all, gone)).collect();
        if !text.is_empty() && !std::mem::take(&mut self.host.drives_may_go) {
            let text = text.join(" ");
            #[cfg(not(target_arch = "wasm32"))]
            self.programs_ask_later();
            self.notice(text, true, Some(Do::Anyway(act.clone())));
            return true;
        }
        self.host.drives_may_go = false;
        // Forgetting has its own way back.
        let has_tracks = {
            let session = self.host.shell().session();
            session.state().doc.all_built().next().is_some()
        };
        if closes
            && (any || has_tracks)
            && let Some(rom) = self.desk.game.clone()
        {
            let text = match any {
                true => "The game is closed. Your drives come back with it.",
                false => "The game is closed. Your tracks come back with it.",
            };
            self.notice(text.into(), false, Some(Do::Reopen(rom)));
        }
        false
    }

    /// Undone drives, wherever the Tracks view does not speak of them itself: without a race, in other views, and without a game. The window or
    /// page asks about them before it is left.
    pub(super) fn undone_bar(&mut self, ui: &mut egui::Ui) {
        let studio = self.host.studio();
        let (undone, count, has_race) = {
            let s = studio.read();
            (ghost::undone(&s), s.undone.len(), s.race.is_some())
        };
        let Some((text, [back, go, hover])) = undone else {
            return;
        };
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        let tracks = view_named(&titles, FIRST_VIEW);
        let in_tracks = tracks.is_some() && self.mode == tracks && self.desk.page == Page::Views;
        if in_tracks && has_race {
            return;
        }
        egui::Panel::top("undone").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(text);
                if self.desk.game.is_none() {
                    ui.label(format!("{back}: add your game first."));
                } else if ui.button(back).clicked() {
                    (0..count).for_each(|_| studio.send(DriveBringBack {}));
                }
                if ui.button(go).on_hover_text(hover).clicked() {
                    studio.let_undone_go();
                }
            });
        });
    }

    /// The window stays for what is still being stored: somebody has clicked on its cross, and would wonder. Over everything, so that nothing moves.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn closing_line(&self, ctx: &egui::Context) {
        let waits = [self.desk.built.closing, self.made_blocks.closing];
        let copies = self.desk.into_game.as_ref();
        let waits_for_copies = copies.is_some_and(|i| i.is_closing());
        if !self.desk.hunt.is_closing() && !waits_for_copies && waits == [None, None] {
            return;
        }
        egui::Area::new(egui::Id::unique("closing"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.strong(CLOSING));
            });
    }

    /// The window is to be closed. With drives that are nowhere else, it stays until somebody has said that they may go. In a browser the page
    /// asks (`host/leave.rs`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn asks_before_closing(&mut self, ctx: &egui::Context) {
        // All that wait go on in passes in which nobody asks: the drives first, then the tracks, then the blocks. Then it asks itself to close.
        let after_copies = self.can_close_after_copies(ctx);
        if self.can_close_now(ctx) || after_copies {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let is_asked = ctx.input(|i| i.viewport().close_requested());
        let was_asked = self.desk.built.closing.is_some() || self.made_blocks.closing.is_some();
        if !is_asked && !was_asked {
            return;
        }
        let stay = |ctx: &egui::Context| {
            if is_asked {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        };
        // Before any question, and also after "Close anyway": that is no answer about a drive that is on its way.
        if self.waits_for_finished(ctx) || self.waits_for_copies() {
            // Only for a moment: it closes by itself.
            stay(ctx);
            return ctx.request_repaint();
        }
        // They are tried once more before anybody is asked, but not after that, if nothing has been built since.
        let versions = self.host.shell().session().track_versions();
        let may_tracks_go = self.host.tracks_may_go.as_ref() == Some(&versions);
        let were_tried = is_asked && self.host.tracks_tried.take() == Some(versions);
        if !were_tried && self.stores_before_closing(ctx) {
            return stay(ctx);
        }
        if self.blocks_before_closing(ctx) {
            return stay(ctx);
        }
        let film = self.host.films;
        let mut unsaved = self.host.unsaved();
        // One that has finished this very moment is on no other list yet.
        for name in self.names_only_here() {
            if !unsaved.contains(&name) {
                unsaved.push(name);
            }
        }
        // "Close anyway" was said of those that were named then, of each track as it was, and of nothing that has come since.
        let may_tracks_go = may_tracks_go || self.host.open_tracks.is_empty();
        let may_go = self
            .host
            .window_may_close
            .as_ref()
            .is_some_and(|(named, with_film)| {
                let are_named = unsaved.iter().all(|n| named.contains(n));
                are_named && may_tracks_go && (*with_film || !film)
            });
        let question = question_of_the_window(&unsaved, film).filter(|_| !may_go);
        let Some(question) = question else {
            if !is_asked {
                let versions = self.host.shell().session().track_versions();
                self.host.tracks_tried = Some(versions);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        };
        self.host.asked_about = (unsaved, film);
        stay(ctx);
        // It can be closed from the taskbar as well, where nobody would see the question.
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.programs_ask_later();
        self.notice(question, true, Some(Do::CloseWindow));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_are_named() {
        let names = |all: &[&str]| all.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let one = question(&names(&["your last drive"]), true);
        assert_eq!(
            one,
            "Your last drive is not stored on this device. It goes for good."
        );
        let some = question(&names(&["Drive 1", "Mine", "your last drive"]), false);
        assert!(
            some.starts_with(
                "Drive 1, Mine and your last drive are not stored on this device. They go with the game"
            ),
            "{some}"
        );
        assert!(question(&names(&["\u{e4}h"]), true).starts_with("\u{c4}h is"));
        let window = |all: &[&str], film| question_of_the_window(&names(all), film);
        assert_eq!(window(&[], false), None);
        let video = "A video is still being saved. Close anyway and lose it?";
        assert_eq!(window(&[], true).as_deref(), Some(video));
        let both = window(&["Drive 1"], true).expect("a question");
        assert!(both.starts_with("Drive 1 is not stored") && both.ends_with(video));
    }
}
