//! `--film`: a film without a click. The app opens, shows what its other options say, saves the film and closes. A script knows by the exit code
//! whether it is there.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;
use serde_json::Value as Json;
use tmds_session::Kind;
use web_time::Duration;

use super::{TmdsApp, say};
use crate::films::To;

/// What the command line asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub path: PathBuf,
    /// The parameters of `video.export`, but for `to`.
    pub with: Json,
}

impl Task {
    /// # Errors
    /// `with` is no object.
    pub fn new(path: PathBuf, with: Option<&str>) -> Result<Self, String> {
        let with = with.unwrap_or("{}");
        let with: Json = serde_json::from_str(with)
            .ok()
            .filter(Json::is_object)
            .ok_or("--film-with: not an object in JSON, like {\"rate\": 30}")?;
        Ok(Self { path, with })
    }
}

/// How far that is.
#[derive(Default)]
pub enum AtStart {
    #[default]
    Nothing,
    Wanted(Task),
    Making,
    /// What was to be shown is not: another race is not what somebody wanted.
    Refused(String),
}

impl AtStart {
    /// `problems`: what of the other options did not work.
    pub fn new(task: &Task, problems: &[String]) -> Self {
        if problems.is_empty() {
            Self::Wanted(task.clone())
        } else {
            Self::Refused("what was to be filmed is not on the screen".into())
        }
    }
}

static HAS_FAILED: AtomicBool = AtomicBool::new(false);

/// Whether a film was asked for and is not there.
pub fn has_failed() -> bool {
    HAS_FAILED.load(Ordering::Relaxed)
}

impl TmdsApp {
    /// Once in every turn, after the films' own.
    pub(super) fn film_at_start(&mut self, ctx: &egui::Context) {
        let ended = match &self.film_at_start {
            AtStart::Nothing => return,
            AtStart::Refused(why) => Err(why.clone()),
            AtStart::Making => match self.films.told() {
                None => return,
                Some((text, is_error)) => {
                    // Not under which name: that can be personal.
                    let is_there = !is_error && !text.contains("cancelled");
                    is_there.then_some(()).ok_or(text)
                }
            },
            AtStart::Wanted(task) => {
                let mut with = task.with.clone();
                let overwrite = with.as_object_mut().and_then(|w| w.remove("overwrite"));
                let to = To::Path {
                    path: task.path.clone(),
                    overwrite: overwrite == Some(true.into()),
                };
                let view = self.mode.and_then(|i| self.source_views.get(i));
                let begun = match view {
                    Some(v) => self.films.export(ctx, &self.host, v.as_ref(), with, to),
                    // The game is still on its way.
                    None if self.loader.is_busy() || self.startup.is_some() => return,
                    None => Err(tmds_session::Error::needs(
                        "track",
                        "no track is on the screen",
                    )),
                };
                match begun {
                    Ok(_) => {
                        self.film_at_start = AtStart::Making;
                        return;
                    }
                    Err(e) if e.kind == Kind::NotReady => {
                        ctx.request_repaint_after(Duration::from_millis(50));
                        return;
                    }
                    Err(e) => Err(e.message),
                }
            }
        };
        self.film_at_start = AtStart::Nothing;
        match ended {
            Ok(()) => say("The video is saved."),
            Err(why) => {
                HAS_FAILED.store(true, Ordering::Relaxed);
                say(&format!("--film: {why}"));
            }
        }
        self.host.window_may_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Startup;
    use crate::library::Library;
    use crate::library::store::Memory;
    use crate::test_gpu::gpu;
    use crate::test_ui::{Patience, Window};

    /// The app from its command line to its end, without a window: whether the film is there, and what else is.
    fn run(args: &[&str]) -> bool {
        let gpu = gpu("--film").expect("a GPU");
        let mut w = Window::new(Some(&gpu), [1000, 700]);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let rom =
            std::env::var_os("TMDS_ROM").expect("TMDS_ROM is not set: see docs/development.md");
        let args = args.iter().map(std::ffi::OsString::from);
        let (file, startup) =
            Startup::from_args(std::iter::once(rom).chain(args)).expect("arguments");
        let app = TmdsApp::new(&cc, Library::new(Box::new(Memory::default())));
        let mut app = app.with_initial_file(&w.ctx, file, startup);
        HAS_FAILED.store(false, Ordering::Relaxed);
        let patience = Patience::new();
        loop {
            // As `App::logic` does.
            app.host.turn_by(&w.ctx, 1.0 / 60.0);
            app.films.turn(&w.ctx, &app.host);
            app.film_at_start(&w.ctx);
            w.frame(Vec::new(), |ui| {
                eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
            });
            let closes = |c: &egui::ViewportCommand| matches!(c, egui::ViewportCommand::Close);
            if w.asked.iter().any(closes) {
                return !has_failed();
            }
            patience.check("the end of the app");
        }
    }

    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn a_film_from_the_command_line() {
        let folder =
            std::env::temp_dir().join(format!("tmds-app-film-line-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = folder.join("a b.mp4");
        let to = file.to_str().expect("a plain name");
        let look = [
            "--view",
            "Tracks",
            "--select",
            "sta/easy/0",
            "--ghosts",
            "gold,silver",
            "--film",
            to,
        ];
        let with = r#"{ "size_px": [320, 180], "from_step": 0, "to_step": 60, "rate": 30 }"#;
        let names = || std::fs::read_dir(&folder).expect("there").count();
        if cfg!(windows) {
            assert!(run(&[&look[..], &["--film-with", with]].concat()));
            let bytes = std::fs::metadata(&file).expect("the film").len();
            assert!(bytes > 10_000 && names() == 1, "{bytes} bytes");
            // It is there now, and stays as it is unless somebody says so.
            assert!(!run(&[&look[..], &["--film-with", with]].concat()));
            let again = with.replace("{ ", r#"{ "overwrite": true, "#);
            assert!(run(&[&look[..], &["--film-with", &again]].concat()));
            assert_eq!(std::fs::metadata(&file).expect("the film").len(), bytes);
            std::fs::remove_file(&file).expect("removes");
        }
        // What cannot be ends the app, too, and writes nothing.
        assert!(!run(
            &[&look[..], &["--film-with", r#"{ "rate": 0 }"#]].concat()
        ));
        // Nor is another race filmed than the one that was asked for.
        for look in [["sta/nothing/0", "gold"], ["sta/easy/0", "platinum"]] {
            let look = ["--view", "Tracks", "--select", look[0], "--ghosts", look[1]];
            assert!(!run(
                &[&look[..], &["--film", to, "--film-with", with]].concat()
            ));
        }
        assert_eq!(names(), 0);
        std::fs::remove_dir_all(&folder).expect("removes");
    }
}
