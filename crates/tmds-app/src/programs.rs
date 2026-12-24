//! Programs that work in the app beside the person (`docs/studio/scripting.md` 8): the switch, who is there and what they do, **Stop**, and how what they have
//! changed is put back. Off until somebody switches it on, and off again with the next start.
//!
//! While it is on, a line at the top of the window says so, whatever page or view is shown.

use eframe::egui;

use super::TmdsApp;
use crate::host::door::{Around, Shown};

/// The card with the switch, and what it says.
#[derive(Default)]
pub(super) struct Programs {
    is_open: bool,
    /// Why nobody can join.
    trouble: Option<String>,
}

/// "speed, camera, lines": what the names of choices are about, each once.
fn about<'a>(choices: impl Iterator<Item = &'a str>) -> String {
    let mut all: Vec<&str> = Vec::new();
    for name in choices {
        let word = match name.split('.').next().unwrap_or(name) {
            "smooth" => "smooth motion",
            "countdown" => "the countdown",
            "speed" => "the speed",
            "sound" => "the sound",
            "camera" => "the camera",
            "medals" => "which medals are shown",
            "physics" => "the physics lab",
            "effects" => "effects",
            "lines" => "the lines",
            _ => "other settings",
        };
        if !all.contains(&word) {
            all.push(word);
        }
    }
    all.join(", ")
}

/// Who has joined, on one line.
fn who(all: &[Shown]) -> String {
    match all {
        [] => "Programs can join. Nobody has yet.".into(),
        [one] => {
            let what = match one.did {
                _ if one.drives => "is driving".to_owned(),
                Some(s) => format!("has joined, last: {}", s.name),
                None => "has joined, and only looks so far".into(),
            };
            format!("{} {what}", one.name)
        }
        more => {
            let driver = more.iter().find(|s| s.drives);
            let driver = driver.map(|s| format!(", {} is driving", s.name));
            format!(
                "{} programs have joined{}",
                more.len(),
                driver.unwrap_or_default()
            )
        }
    }
}

impl TmdsApp {
    /// The programs' turn, after the session's own: what is finished is told before anything new begins.
    pub(super) fn serve_programs(&mut self, ctx: &egui::Context) {
        let around = Around {
            views: &mut self.source_views,
            game: self.desk.game.as_ref(),
        };
        if self.host.serve(ctx, around) {
            // Where the person was is still where they are the next time.
            self.a_program_opened_a_track();
        }
    }

    /// The button in the status bar.
    pub(super) fn programs_button(&mut self, ui: &mut egui::Ui) {
        let is_on = self.host.door.is_open();
        let hover = "Let scripts and AI assistants work in this window beside you";
        let button = ui.selectable_label(is_on || self.programs.is_open, "Programs");
        if button.on_hover_text(hover).clicked() {
            self.programs.is_open = !self.programs.is_open;
        }
    }

    /// The line at the top. It stays after **Stop** for as long as there is something to put back.
    pub(super) fn programs_line(&mut self, ui: &mut egui::Ui) {
        let is_on = self.host.door.is_open();
        let has_changes = self.host.studio().read().has_guests_changes();
        if !is_on && !has_changes {
            return;
        }
        let all = self.guests();
        let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.35);
        let frame = egui::Frame::side_top_panel(ui.style()).fill(fill);
        egui::Panel::top("programs").frame(frame).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if is_on {
                    if ui
                        .button("Stop")
                        .on_hover_text("Sends all programs away, and lets nobody join any more")
                        .clicked()
                    {
                        self.stop_programs();
                    }
                    ui.strong(who(&all));
                } else {
                    ui.strong("Programs have been here.");
                }
                self.changes(ui, false);
                if is_on && !self.programs.is_open && ui.button("More\u{2026}").clicked() {
                    self.programs.is_open = true;
                }
            });
        });
    }

    fn guests(&self) -> Vec<Shown> {
        self.host.door.guests(&self.host.shell().session())
    }

    pub(super) fn stop_programs(&mut self) {
        self.host.stop_programs();
        super::say("programs were sent away");
    }

    /// What programs have changed that is the person's, and the two answers to that.
    fn changes(&mut self, ui: &mut egui::Ui, at_length: bool) {
        let (choices, taken) = {
            let studio = self.host.studio();
            let s = studio.read();
            let taken: Vec<String> = s.taken_by_programs().map(str::to_owned).collect();
            (about(s.changed_by_programs()), taken)
        };
        if choices.is_empty() && taken.is_empty() {
            return;
        }
        let taken = match &taken[..] {
            [] => String::new(),
            [one] => format!("{one} was taken off the track"),
            more => format!("{} ghosts were taken off the track", more.len()),
        };
        let mut said = String::new();
        if !choices.is_empty() {
            said = format!("Changed: {choices}.");
        }
        if !taken.is_empty() {
            said += if said.is_empty() { "" } else { " " };
            said += &taken;
            said += ".";
        }
        if at_length {
            ui.label(said);
        } else {
            ui.add(egui::Label::new(said).truncate());
        }
        let hover =
            "The settings are as you had chosen them, and your ghosts are on the track again";
        if ui.button("Put back").on_hover_text(hover).clicked() {
            self.host.shell().session().put_back();
        }
        let hover = "These are your settings from now on. Ghosts in your library stay there.";
        if ui.button("Leave it so").on_hover_text(hover).clicked() {
            self.host.shell().session().leave_it_so();
        }
    }

    /// The card.
    pub(super) fn programs_card(&mut self, ctx: &egui::Context) {
        if !self.programs.is_open {
            return;
        }
        let mut stays = true;
        let window = egui::Window::new("Programs beside you")
            .id(egui::Id::unique("programs_card"))
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .default_pos(ctx.content_rect().left_bottom() + egui::vec2(8.0, -34.0))
            .open(&mut stays);
        window.show(ctx, |ui| self.card(ui));
        // It can be closed from inside as well.
        self.programs.is_open &= stays;
    }

    fn card(&mut self, ui: &mut egui::Ui) {
        let is_on = self.host.door.is_open();
        let mut on = is_on;
        let switch = ui.checkbox(&mut on, "Let programs join");
        switch.on_hover_text("Until you stop it, or close the toolkit");
        if on && !is_on {
            self.programs.trouble = self.host.door.let_in().err();
        } else if !on && is_on {
            self.stop_programs();
        }
        if let Some(why) = &self.programs.trouble {
            ui.colored_label(ui.visuals().warn_fg_color, why);
        }
        ui.label(
            "A script or an AI assistant on this computer can then work in this window: open tracks, play, drive, change ghosts and compare them. You see all of it, and \
             you can stop it at any time.",
        );
        ui.add_space(4.0);
        ui.label(
            "They cannot delete your ghosts, change your library or your settings, or read a file through the toolkit. While you drive, they can only look at your race. \
             What they make is on the track, and you can keep it.",
        );
        ui.separator();
        if !is_on {
            ui.weak("It is off. Nobody can join before you switch it on.");
            return;
        }
        let all = self.guests();
        if all.is_empty() {
            ui.strong("Nobody has joined yet.");
            ui.label("In a terminal:");
            code(ui, "tmds call ghosts.list --join");
            ui.label("An AI assistant's program starts this, as one of its servers:");
            code(ui, "tmds mcp --join");
            ui.weak("The page docs/scripting.md says how to get the program tmds.");
        }
        for s in &all {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&s.name);
                if let Some(p) = s.process {
                    ui.weak(format!("process {p}"));
                }
            });
            let did = match s.did {
                _ if s.drives => "Is driving now.".to_owned(),
                Some(spec) => {
                    let words = spec.words();
                    let words = tmds_rpc::desk::first_sentence(&words);
                    format!("Last: {}. {words}", spec.name)
                }
                None => "Has only looked so far.".into(),
            };
            ui.indent(("program", s.name.as_str(), s.process), |ui| ui.label(did));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| self.changes(ui, true));
        if ui.button("Stop").clicked() {
            self.stop_programs();
        }
    }
}

/// A line to copy.
fn code(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.monospace(text);
        if ui.small_button("Copy").clicked() {
            ui.ctx().copy_text(text.to_owned());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_said_in_words() {
        let all = ["camera.yaw_deg", "camera.which", "lines.width", "speed"];
        assert_eq!(about(all.into_iter()), "the camera, the lines, the speed");
        // Every choice there is has words of its own.
        for name in tmds_session::choices::names() {
            let is_keys = name.starts_with("keys.");
            assert!(
                is_keys || about([name.as_str()].into_iter()) != "other settings",
                "{name}"
            );
        }
    }

    #[test]
    fn who_is_there_is_said_on_one_line() {
        let one = |name: &str, drives| Shown {
            name: name.into(),
            process: Some(7),
            did: tmds_session::spec("ghosts.set"),
            drives,
        };
        assert!(who(&[]).contains("Nobody"));
        assert_eq!(
            who(&[one("tmds mcp", false)]),
            "tmds mcp has joined, last: ghosts.set"
        );
        assert_eq!(who(&[one("tmds mcp", true)]), "tmds mcp is driving");
        let two = who(&[one("a", false), one("b", true)]);
        assert_eq!(two, "2 programs have joined, b is driving");
    }
}
