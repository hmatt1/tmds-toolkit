//! Programs that work in the app beside the person (`docs/studio/scripting.md` 8): the switch, who is there and what they do, **Stop**, and how what they have
//! changed is put back. Off until somebody switches it on, and off again with the next start.
//!
//! While it is on, a line at the top of the window says so, whatever page or view is shown.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui;

use super::TmdsApp;
use crate::host::door::{Around, Shown};
use crate::host::videos::AT_ONCE;
use tmds_rpc::VideosFolder;
use tmds_session::{Doings, LeftToAsk};

/// The card with the switch, and what it says.
#[derive(Default)]
pub(super) struct Programs {
    is_open: bool,
    /// Why nobody can join, or was sent away.
    trouble: Option<String>,
    /// Where the line was, while it is there.
    line: Option<egui::Rect>,
    /// Whether something may go for good is being asked.
    asks: bool,
    /// A folder for their videos is being chosen.
    choosing: Option<Receiver<Chosen>>,
    /// Why it cannot be that one.
    no_folder: Option<String>,
    /// For tests, where no dialog opens: what somebody would choose there.
    #[cfg(test)]
    pub chooses: Option<PathBuf>,
}

/// What came of asking for a folder. `None`: they have changed their mind.
type Chosen = Option<Result<VideosFolder, String>>;

/// Asks on a thread of its own, so that the app goes on. A drive that does not answer is waited for there as well.
fn ask_for_a_folder(
    ctx: &egui::Context,
    dialog: impl FnOnce() -> Option<PathBuf> + Send + 'static,
) -> Receiver<Chosen> {
    let (to, answer) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let chosen = dialog().map(|f| VideosFolder::choose(&f));
        let _ = to.send(chosen);
        ctx.request_repaint();
    });
    answer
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
            "crowds" => "how trainings are shown",
            _ => "other settings",
        };
        if !all.contains(&word) {
            all.push(word);
        }
    }
    all.join(", ")
}

/// What was done, one after the other.
fn list(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [more @ .., last] => format!("{} and {last}", more.join(", ")),
    }
}

/// The last things of what was done: a line has no room for more, and beside it stands what concerns the person. The card has them all.
fn lately(did: &[String]) -> String {
    list(&did[did.len().saturating_sub(2)..])
}

/// "Rename 5 ghosts in your library as well?" `None`: nothing would change there.
fn in_the_library(left: &LeftToAsk) -> Option<String> {
    let of = |all: &[String]| match all {
        [one] => one.clone(),
        all => format!("{} ghosts", all.len()),
    };
    let what = match (&left.renamed[..], &left.look_otherwise[..]) {
        ([], []) => return None,
        (names, []) => format!("Rename {}", of(names)),
        ([], looks) => format!(
            "Change how {} {}",
            of(looks),
            if looks.len() == 1 { "looks" } else { "look" }
        ),
        (names, looks) => format!(
            "Rename {}, and change how {} {},",
            of(names),
            of(looks),
            if looks.len() == 1 { "looks" } else { "look" }
        ),
    };
    Some(format!("{what} in your library as well?"))
}

/// Who has joined, on one line. `last`: who was here before, if nobody is.
fn who(all: &[Shown], last: Option<&(String, Vec<String>)>) -> String {
    let names = |some: &[Shown]| -> Vec<String> { some.iter().map(|s| s.name.clone()).collect() };
    match all {
        [] => match last {
            None => "Programs can join. Nobody has yet.".into(),
            Some((name, did)) if did.is_empty() => format!("{name} was here and only looked."),
            Some((name, did)) => format!("{name} was here and {}.", lately(did)),
        },
        [one] if one.drives => format!("{} is driving.", one.name),
        [one] if let Some(n) = one.films => format!("{} is saving a video: {n} %.", one.name),
        [one] if one.did.is_empty() => format!("{} is here, and only looks so far.", one.name),
        [one] => format!("{} is here, and {}.", one.name, lately(&one.did)),
        more => {
            let mut here = names(&more[..more.len().min(2)]);
            if more.len() > 2 {
                here.push(format!("{} more", more.len() - 2));
            }
            let driver = more.iter().find(|s| s.drives);
            let driver = driver.map(|s| format!(", and {} is driving", s.name));
            let films = more.iter().find_map(|s| Some((s, s.films?)));
            let films = films.map(|(s, n)| format!(", and {} is saving a video: {n} %", s.name));
            let also = driver.or(films).unwrap_or_default();
            format!("{} are here{also}.", list(&here))
        }
    }
}

/// What programs have changed that was the person's. What is not there any more comes first, in case there is no room for all of it.
fn changed(d: &Doings) -> String {
    let mut out: Vec<String> = Vec::new();
    match &d.taken[..] {
        [] => {}
        [one] => out.push(format!("{one} was taken off the track.")),
        more => out.push(format!("{} were taken off the track.", list(more))),
    }
    match d.edited {
        0 => {}
        1 => out.push("One of your ghosts is not as you had it.".into()),
        n => out.push(format!("{n} of your ghosts are not as you had them.")),
    }
    if !d.settings.is_empty() {
        let about = about(d.settings.iter().map(String::as_str));
        out.push(format!("Changed: {about}."));
    }
    out.join(" ")
}

impl TmdsApp {
    /// The programs' turn, after the session's own: what is finished is told before anything new begins.
    pub(super) fn serve_programs(&mut self, ctx: &egui::Context) {
        let videos = self.videos_folder();
        let around = Around {
            views: &mut self.source_views,
            game: self.desk.game.as_ref(),
            films: Some(&self.films),
            videos,
        };
        match self.host.serve(ctx, around) {
            // Where the person was is still where they are the next time.
            Ok(true) => self.a_program_opened_a_track(),
            Ok(false) => {}
            Err(why) => {
                self.programs.trouble = Some(why);
                self.programs.is_open = true;
            }
        }
    }

    /// The button in the status bar.
    pub(super) fn programs_button(&mut self, ui: &mut egui::Ui) {
        let is_on = self.host.door.is_open();
        let hover = "Let scripts and AI assistants work in this window beside you";
        let button = ui.selectable_label(is_on || self.programs.is_open, "Programs and AI");
        if button.on_hover_text(hover).clicked() {
            self.programs.is_open = !self.programs.is_open;
        }
    }

    /// The line at the top. It stays after **Stop** for as long as there is something to put back, and for as long as the pointer is in it: nothing else is to come
    /// under a hand that is about to click. The buttons are always the same ones in the same places, before the text, whatever that says.
    pub(super) fn programs_line(&mut self, ui: &mut egui::Ui) {
        let is_on = self.host.door.is_open();
        let doings = self.host.shell().session().doings();
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let is_in_it = |line: egui::Rect| pointer.is_some_and(|p| line.contains(p));
        if !is_on && doings.is_empty() && !self.programs.line.is_some_and(is_in_it) {
            self.programs.line = None;
            return;
        }
        let (is_unseen, plays_unseen) = {
            let studio = self.host.studio();
            let s = studio.read();
            (s.is_race_unseen(), s.plays_unseen())
        };
        let mut said = if is_on {
            who(&self.guests(), self.host.door.last())
        } else {
            "Programs have been here.".to_owned()
        };
        if is_on && plays_unseen {
            said += " It plays where you cannot see it now.";
        }
        if is_on && self.host.door.videos().was_refused() {
            said += " A video was refused, as there was no more room for it: More\u{2026} lets you allow it.";
        }
        let changed = changed(&doings);
        let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.35);
        let frame = egui::Frame::side_top_panel(ui.style()).fill(fill);
        let line = egui::Panel::top("programs").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut press = |on: bool, text: &str, hover: &str| {
                    let button = ui.add_enabled(on, egui::Button::new(text));
                    button.on_hover_text(hover).clicked()
                };
                let hover = "Sends all programs away, and lets nobody join any more";
                if press(is_on, "Stop", hover) {
                    self.stop_programs();
                }
                let hover = "Your settings, your ghosts and your runs are as you had them. What programs have made themselves stays.";
                if press(!doings.is_empty(), "Put back", hover) {
                    self.host.shell().session().put_back();
                }
                let hover = "What programs have changed is as you want it. You are asked first if that changes your library, or if anything would be gone for good.";
                if press(!doings.is_empty(), "Leave it so", hover) {
                    self.programs.asks = !self.host.shell().session().leave_it_so();
                }
                if press(is_unseen, "Show", "Goes to the track") {
                    self.show_the_race();
                }
                let more = "Who is here, and what they can do";
                if press(true, "More\u{2026}", more) {
                    self.programs.is_open = !self.programs.is_open;
                }
                let mut text = egui::text::LayoutJob::default();
                let font = egui::TextStyle::Body.resolve(ui.style());
                let format = |c| egui::TextFormat::simple(font.clone(), c);
                text.append(&said, 0.0, format(ui.visuals().strong_text_color()));
                text.append(&changed, 8.0, format(ui.visuals().text_color()));
                ui.add(egui::Label::new(text).truncate());
            });
        });
        self.programs.line = Some(line.response.rect);
    }

    fn show_the_race(&mut self) {
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = super::view_named(&titles, super::flow::FIRST_VIEW);
        self.desk.page = super::Page::Views;
    }

    /// Asks what **Leave it so** cannot decide: whether stored ghosts change as well, and whether something may go that is nowhere else. In the middle of the window, away
    /// from the button that has asked for it.
    fn asks_what_is_left(&mut self, ctx: &egui::Context) {
        if !self.programs.asks {
            return;
        }
        let left = self.host.shell().session().left_to_ask();
        if left.is_empty() {
            // All is answered.
            self.programs.asks = false;
            return self.host.shell().session().leave_all_of_it_so();
        }
        let (question, why, buttons) = match in_the_library(&left) {
            Some(question) => {
                let why = "Programs have changed that on the track. Your library is as it was.";
                (
                    question,
                    why,
                    ["Not now", "Only on the track", "In my library too"],
                )
            }
            None => {
                let question = format!("Let {} go for good?", list(&left.gone));
                let why =
                    "A program has taken it away or changed it, and it is stored nowhere else.";
                (question, why, ["Not now", "Put back", "Let it go for good"])
            }
        };
        let modal = egui::Modal::new(egui::Id::unique("programs_asks"));
        let shown = modal.show(ctx, |ui| {
            ui.set_max_width(400.0);
            ui.strong(question);
            ui.label(why);
            ui.add_space(8.0);
            let one = |ui: &mut egui::Ui| buttons.map(|b| ui.button(b).clicked());
            ui.horizontal(one).inner
        });
        let is_about_library = !left.stored.is_empty();
        match shown.inner {
            [_, true, _] if is_about_library => self.leave_them_on_the_track(&left.stored),
            [_, _, true] if is_about_library => {
                self.host.shell().session().leave_ghosts_so(&left.stored);
            }
            [_, true, _] => {
                self.programs.asks = false;
                self.host.shell().session().put_back();
            }
            [_, _, true] => {
                self.programs.asks = false;
                self.host.shell().session().leave_all_of_it_so();
            }
            [not_now, ..] => self.programs.asks = !(not_now || shown.should_close()),
        }
    }

    /// The window is to be closed, or everything forgotten: that question comes first, and names what this one is about as well.
    pub(super) fn programs_ask_later(&mut self) {
        self.programs.asks = false;
    }

    fn guests(&self) -> Vec<Shown> {
        self.host.door.guests(&self.host.shell().session())
    }

    pub(super) fn stop_programs(&mut self) {
        self.host.stop_programs();
        super::say("programs were sent away");
    }

    /// The card.
    pub(super) fn programs_card(&mut self, ctx: &egui::Context) {
        self.asks_what_is_left(ctx);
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
        let hover = "It begins at the beginning, and says how to get the program tmds. It opens in your browser.";
        let page = crate::site::Page::ForPrograms;
        crate::widgets::link(ui, "The guide for scripts and AI assistants", page, hover);
        ui.add_space(4.0);
        ui.label(
            "They cannot delete a ghost from your library or change anything there, nor read a file through the toolkit. While you drive, they can only look at your race.",
        );
        ui.add_space(4.0);
        ui.label(
            "What they change here is held as you had it. Put back, in the line at the top, brings all of it back: your settings, your ghosts and the buttons of your runs. \
             What they make themselves is on the track, and stored only if you keep it.",
        );
        ui.add_space(4.0);
        ui.label(
            "With a track that they open come your stored ghosts of it, as with one that you open. Programs can read their names and tags, too.",
        );
        self.videos_part(ui, is_on);
        ui.separator();
        if !is_on {
            ui.weak("It is off. Nobody can join before you switch it on.");
            return;
        }
        let all = self.guests();
        if all.is_empty() {
            ui.strong(match self.host.door.last() {
                None => "Nobody has joined yet.".to_owned(),
                last => who(&all, last),
            });
            ui.label("In a terminal:");
            code(ui, "tmds call ghosts.list --join");
            ui.label("An AI assistant's program starts this, as one of its servers:");
            code(ui, "tmds mcp --join");
            ui.weak("The guide above says how to get the program tmds.");
        }
        for s in &all {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&s.name);
                if let Some(p) = s.process {
                    ui.weak(format!("process {p}"));
                }
            });
            let did = match &s.did[..] {
                _ if s.drives => "Is driving now.".to_owned(),
                _ if let Some(n) = s.films => {
                    format!("Is saving a video: {n} %.")
                }
                [] => "Has only looked so far.".into(),
                did => format!("Has {}.", list(did)),
            };
            ui.indent(("program", s.name.as_str(), s.process), |ui| {
                ui.label(did);
                // The line at the bottom has it as well, but this card can lie over that.
                let hover = "Nothing of it stays";
                if s.films.is_some() && ui.button("Cancel the video").on_hover_text(hover).clicked()
                {
                    let mut session = self.host.shell().session();
                    self.host.door.cancel_films(&mut session);
                }
            });
        }
    }
}

/// "1.5 GB"
fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

impl TmdsApp {
    /// Whether programs can save videos, and where. It is there as well while nobody can join.
    fn videos_part(&mut self, ui: &mut egui::Ui, is_on: bool) {
        ui.separator();
        if let Some(asked) = &self.programs.choosing {
            match asked.try_recv() {
                Err(TryRecvError::Empty) => {}
                Ok(Some(Ok(folder))) => {
                    self.choose_videos_folder(Some(&folder));
                    (self.programs.choosing, self.programs.no_folder) = (None, None);
                }
                Ok(Some(Err(why))) => {
                    self.programs.no_folder = Some(crate::films::sentence(&why));
                    self.programs.choosing = None;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.programs.choosing = None,
            }
        }
        let folder = self.videos_folder();
        let choose = match &folder {
            None => {
                ui.label(
                    "They cannot save videos. If you choose a folder for that, they can save what is on the screen into it, always as a new file.",
                );
                "Choose a folder for videos\u{2026}"
            }
            Some(folder) => {
                ui.label("They can save videos into this folder, always as a new file:");
                ui.monospace(folder.chosen.display().to_string());
                "Another folder\u{2026}"
            }
        };
        let is_free = self.programs.choosing.is_none();
        let mut takes_away = false;
        ui.horizontal(|ui| {
            if ui.add_enabled(is_free, egui::Button::new(choose)).clicked() {
                #[cfg(test)]
                let dialog = {
                    let folder = self.programs.chooses.clone();
                    move || folder
                };
                #[cfg(not(test))]
                let dialog = || rfd::FileDialog::new().pick_folder();
                self.programs.choosing = Some(ask_for_a_folder(ui.ctx(), dialog));
            }
            if folder.is_some() {
                let hover = "Programs save no videos from now on, and one that is on its way ends. What is there stays.";
                takes_away = ui.button("No more videos").on_hover_text(hover).clicked();
            }
        });
        if takes_away {
            self.choose_videos_folder(None);
        }
        if let Some(why) = &self.programs.no_folder {
            ui.colored_label(ui.visuals().warn_fg_color, why);
        }
        let videos = self.host.door.videos();
        if !is_on || folder.is_none() || takes_away {
            return;
        }
        let (written, allowed) = videos.used();
        ui.weak(format!(
            "They have written {} of the {} that they may while joining is on.",
            gb(written),
            gb(allowed)
        ));
        if !videos.is_short() {
            return;
        }
        let was_refused = videos.was_refused();
        if was_refused {
            let text = "A video was refused, as there was not enough room left for it.";
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
        ui.horizontal(|ui| {
            if ui.button(format!("Allow {} more", gb(AT_ONCE))).clicked() {
                videos.allow_more();
            }
            let hover = "It stays at that. Smaller videos can still fit.";
            if was_refused && ui.button("No").on_hover_text(hover).clicked() {
                videos.allow_no_more();
            }
        });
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
        let one = |name: &str, drives, did: &[&str]| Shown {
            name: name.into(),
            process: Some(7),
            did: did.iter().map(|d| (*d).to_owned()).collect(),
            drives,
            films: None,
        };
        assert_eq!(who(&[], None), "Programs can join. Nobody has yet.");
        let was = |did: &[&str]| {
            let did = did.iter().map(|d| (*d).to_owned()).collect();
            who(&[], Some(&("tmds call".into(), did)))
        };
        assert_eq!(was(&[]), "tmds call was here and only looked.");
        assert_eq!(
            was(&["opened Stadium A1"]),
            "tmds call was here and opened Stadium A1."
        );
        let mcp = |drives, did| who(&[one("tmds mcp", drives, did)], None);
        assert_eq!(
            mcp(false, &["opened Stadium A1", "changed ghosts", "drove"]),
            "tmds mcp is here, and changed ghosts and drove."
        );
        assert_eq!(mcp(false, &[]), "tmds mcp is here, and only looks so far.");
        assert_eq!(mcp(true, &["drove"]), "tmds mcp is driving.");
        let mut films = one("tmds mcp", false, &["started a video"]);
        films.films = Some(40);
        assert_eq!(who(&[films], None), "tmds mcp is saving a video: 40 %.");
        let mut two = ["a", "b"].map(|n| one(n, false, &[]));
        two[1].films = Some(7);
        assert_eq!(
            who(&two, None),
            "a and b are here, and b is saving a video: 7 %."
        );
        let all = ["a", "b", "c", "d"].map(|n| one(n, n == "b", &[]));
        assert_eq!(who(&all[..2], None), "a and b are here, and b is driving.");
        assert_eq!(
            who(&all, None),
            "a, b and 2 more are here, and b is driving."
        );
    }

    #[test]
    fn what_was_changed_is_said_by_name() {
        let d = Doings {
            settings: vec!["speed".into(), "camera.which".into()],
            taken: vec!["Anna".into(), "Berta".into()],
            edited: 1,
        };
        assert_eq!(
            changed(&d),
            "Anna and Berta were taken off the track. One of your ghosts is not as you had it. Changed: the speed, the camera."
        );
        assert_eq!(changed(&Doings::default()), "");
    }
}
