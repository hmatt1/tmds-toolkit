//! `--film`: a film without a click. The app opens, shows what its other options say, saves the film and closes. A script knows by the exit code
//! whether it is there, and whether under its own name.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui;
use serde_json::Value as Json;
use tmds_session::Kind;
use tmds_video::IfThere;
use web_time::{Duration, Instant};

use super::{TmdsApp, say};
use crate::films::To;

/// What the command line asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub path: PathBuf,
    pub overwrite: bool,
    /// The parameters of `video.get_plan`.
    pub with: Json,
}

impl Task {
    /// # Errors
    /// `with` is no object.
    pub fn new(path: PathBuf, with: Option<&str>) -> Result<Self, String> {
        let with = with.unwrap_or("{}");
        let mut with: Json = serde_json::from_str(with)
            .ok()
            .filter(Json::is_object)
            .ok_or("--film-with: not an object in JSON, like {\"rate\": 30}")?;
        let overwrite = match with.as_object_mut().and_then(|w| w.remove("overwrite")) {
            None => false,
            Some(Json::Bool(yes)) => yes,
            // Whoever writes "yes" would find the old file.
            Some(_) => return Err("--film-with: \"overwrite\" is true or false".into()),
        };
        Ok(Self {
            path,
            overwrite,
            with,
        })
    }
}

/// So long something may take that is only waited for: the game and its track, or a film that does not go on. Nobody sits there to cancel it.
const PATIENCE: Duration = Duration::from_secs(300);
/// So long a film may take to end that was given up. A drive that does not answer can hold it.
const LAST_PATIENCE: Duration = Duration::from_secs(60);

/// How far that is.
#[derive(Default)]
pub enum AtStart {
    #[default]
    Nothing,
    /// The game is on its way. Since when nothing has been loaded.
    Starting(Option<Instant>),
    /// Since when what has to be filmed is not ready.
    Wanted(Task, Option<Instant>),
    /// Since when it is given up, because it did not go on.
    Making { gave_up: Option<Instant> },
    /// What was to be shown is not: another race is not what somebody wanted.
    Refused(String),
}

/// Whether that has taken longer than `most`.
fn is_too_long(since: &mut Option<Instant>, now: Instant, most: Duration) -> bool {
    now.duration_since(*since.get_or_insert(now)) >= most
}

impl AtStart {
    /// `problems`: what of the other options did not work.
    pub fn new(task: &Task, problems: &[String]) -> Self {
        if problems.is_empty() {
            Self::Wanted(task.clone(), None)
        } else {
            Self::Refused("what was to be filmed is not on the screen".into())
        }
    }
}

/// The video is not there.
const FAILED: u8 = 1;
/// It is there, under another name than the one that was asked for. 2 is a command line that cannot be read.
const ELSEWHERE: u8 = 3;

static EXIT_CODE: AtomicU8 = AtomicU8::new(0);

/// What a script is told: 0 if all is well, or nobody has asked for a film.
pub fn exit_code() -> i32 {
    EXIT_CODE.load(Ordering::Relaxed).into()
}

impl TmdsApp {
    /// Once in every turn, after the films' own.
    pub(super) fn film_at_start(&mut self, ctx: &egui::Context) {
        let is_loading = self.loader.is_busy();
        let ended = match &mut self.film_at_start {
            AtStart::Nothing => return,
            AtStart::Refused(why) => Err(why.clone()),
            AtStart::Starting(since) => {
                if is_loading {
                    *since = None;
                } else if is_too_long(since, Instant::now(), PATIENCE) {
                    // Such as a save without its game.
                    self.film_at_start = AtStart::Refused("no game was opened".into());
                }
                ctx.request_repaint_after(Duration::from_secs(1));
                return;
            }
            AtStart::Making { gave_up } => {
                if self.films.is_busy() {
                    if gave_up.is_some() {
                        if is_too_long(gave_up, Instant::now(), LAST_PATIENCE) {
                            self.films.abandon(&self.host);
                        }
                    } else if self.films.quiet() >= PATIENCE {
                        *gave_up = Some(Instant::now());
                        self.films.cancel();
                    }
                    ctx.request_repaint_after(Duration::from_secs(1));
                    return;
                }
                // Not under which name: that can be personal.
                let why = match self.films.told() {
                    _ if gave_up.is_some() => "it did not go on any more".to_owned(),
                    Some((text, _)) => text,
                    None => "it was cancelled".to_owned(),
                };
                self.films.is_saved().then_some(()).ok_or(why)
            }
            AtStart::Wanted(task, since) => {
                let to = To::Path {
                    path: task.path.clone(),
                    if_there: if task.overwrite {
                        IfThere::Replace
                    } else {
                        IfThere::Refuse
                    },
                    folder: None,
                };
                let view = self.mode.and_then(|i| self.source_views.get(i));
                let begun = match view {
                    Some(v) => {
                        let with = task.with.clone();
                        self.films.export(ctx, &self.host, v.as_ref(), with, to)
                    }
                    None => Err(tmds_session::Error::needs(
                        "track",
                        "no track is on the screen",
                    )),
                };
                match begun {
                    Ok(_) => {
                        self.film_at_start = AtStart::Making { gave_up: None };
                        return;
                    }
                    Err(e)
                        if e.kind == Kind::NotReady
                            && !is_too_long(since, Instant::now(), PATIENCE) =>
                    {
                        ctx.request_repaint_after(Duration::from_millis(50));
                        return;
                    }
                    Err(e) => Err(e.message),
                }
            }
        };
        self.film_at_start = AtStart::Nothing;
        match ended {
            Ok(()) => match self.films.elsewhere() {
                None => say("The video is saved."),
                Some(why) => {
                    EXIT_CODE.store(ELSEWHERE, Ordering::Relaxed);
                    say("The video is saved, but not under the name that was asked for.");
                    // With both names. For whoever has typed one of them, and not for the log.
                    eprintln!("tmds-app: {why}");
                }
            },
            Err(why) => {
                EXIT_CODE.store(FAILED, Ordering::Relaxed);
                say(&format!("--film: {why}"));
            }
        }
        // Drives that are kept nowhere are asked about, as whenever a window closes.
        self.host.films = self.films.would_be_lost();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Startup;
    use crate::app::flow::{Held, OpenGhost};
    use crate::intake::WholeGhost;
    use crate::library::Library;
    use crate::library::store::Memory;
    use crate::test_gpu::gpu;
    use crate::test_ui::{Patience, Window};

    #[test]
    fn overwriting_is_yes_or_no() {
        let task = |with: &str| Task::new("a.mp4".into(), Some(with));
        let t = task(r#"{ "overwrite": true, "rate": 30 }"#).expect("a task");
        assert!(t.overwrite && t.with == serde_json::json!({ "rate": 30 }));
        assert!(!task("{}").expect("a task").overwrite);
        assert!(!task(r#"{ "overwrite": false }"#).expect("a task").overwrite);
        for bad in [r#""yes""#, "1", "null"] {
            let e = task(&format!(r#"{{ "overwrite": {bad} }}"#)).expect_err("refused");
            assert!(e.contains("true or false"), "{e}");
        }
    }

    #[test]
    fn nothing_is_waited_for_without_end() {
        let start = Instant::now();
        let mut since = None;
        assert!(!is_too_long(&mut since, start, PATIENCE));
        assert!(!is_too_long(&mut since, start + PATIENCE / 2, PATIENCE));
        assert!(is_too_long(&mut since, start + PATIENCE, PATIENCE));
    }

    /// A drive of the toolkit's that is only open.
    fn open_drive() -> OpenGhost {
        let facts = serde_json::json!({
            "time": 0, "laps": 1, "checkpoints": 0, "start": [0, 0, 0], "track": "0".repeat(40),
        });
        let file = WholeGhost {
            facts: serde_json::from_value(facts).expect("facts"),
            name: "Drive 1".into(),
            bytes: Vec::new(),
            sha1: "1".repeat(40),
        };
        OpenGhost::new(Held {
            file: file.into(),
            name: "Drive 1".into(),
            on: None,
            look: None,
        })
    }

    /// An app without a game whose film is over, with a drive that is kept nowhere: its window asks as always.
    #[test]
    fn drives_that_are_kept_nowhere_are_asked_about() {
        for has_drive in [true, false] {
            let mut w = Window::new(None, [1000, 700]);
            let cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
            let mut app = TmdsApp::new(&cc, Library::new(Box::new(Memory::default())));
            app.desk.ghosts.extend(has_drive.then(open_drive));
            app.film_at_start = AtStart::Refused("a test".into());
            let mut closed = Vec::new();
            for closes in [false, true, false] {
                w.closes = closes;
                w.frame(Vec::new(), |ui| {
                    let ctx = ui.ctx().clone();
                    app.film_at_start(&ctx);
                    app.asks_before_closing(&ctx);
                    eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
                });
                closed.push(w.asked.clone());
            }
            assert!(closed[0].contains(&egui::ViewportCommand::Close));
            let stays = closed[1].contains(&egui::ViewportCommand::CancelClose);
            assert_eq!(stays, has_drive);
            assert_eq!(w.text.contains("Close anyway"), has_drive, "{}", w.text);
        }
    }

    /// The app from its command line to its end, without a window: whether the film is there, and what else is.
    fn run(args: &[&str]) -> bool {
        run_and(args, |_, _| {})
    }

    /// `each`: done before every pass.
    fn run_and(args: &[&str], mut each: impl FnMut(&mut TmdsApp, &Window)) -> bool {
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
        EXIT_CODE.store(0, Ordering::Relaxed);
        let patience = Patience::new();
        loop {
            // As `App::logic` does.
            app.host.turn_by(&w.ctx, 1.0 / 60.0);
            app.films.turn(&w.ctx, &app.host);
            app.host.films = app.films.would_be_lost();
            app.film_at_start(&w.ctx);
            each(&mut app, &w);
            w.frame(Vec::new(), |ui| {
                eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest());
            });
            let closes = |c: &egui::ViewportCommand| matches!(c, egui::ViewportCommand::Close);
            if w.asked.iter().any(closes) {
                return exit_code() == 0;
            }
            // Until the film begins it is the game that is loaded.
            let step = format!("{} {}", app.loader.is_busy(), app.films.step());
            patience.check_steps("the end of the app", step);
        }
    }

    /// *Forget everything* does not end a film, and says so.
    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn a_film_goes_on_when_everything_is_forgotten() {
        let folder =
            std::env::temp_dir().join(format!("tmds-app-film-forgotten-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = folder.join("pictures");
        let to = file.to_str().expect("a plain name");
        let with = r#"{ "kind": "pictures", "size_px": [96, 64], "from_step": 0, "to_step": 600 }"#;
        let look = ["--view", "Tracks", "--select", "sta/easy/0"];
        let (mut said, mut heard) = (false, false);
        let is_there = run_and(
            &[&look[..], &["--film", to, "--film-with", with]].concat(),
            |app, w| {
                if app.films.is_busy() && !said {
                    app.act(&crate::library::pages::Act::ForgetEverything, &w.ctx);
                    said = true;
                    return;
                }
                heard |= w.text.contains("The video that is being saved goes on");
            },
        );
        assert!(is_there && said && heard);
        assert!(std::fs::read_dir(&file).expect("the pictures").count() > 500);
        std::fs::remove_dir_all(&folder).expect("removes");
    }

    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn a_film_from_the_command_line() {
        let folder =
            std::env::temp_dir().join(format!("tmds-app-film-line-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        // Its name says nothing of what became of it.
        let file = folder.join("cancelled.mp4");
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
            // While a player has it open the new one gets another name, and a script can tell that from a failure.
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt as _;
                let mut player = std::fs::OpenOptions::new();
                let player = player.read(true).share_mode(1).open(&file);
                let player = player.expect("open");
                assert!(!run(&[&look[..], &["--film-with", &again]].concat()));
                assert_eq!(exit_code(), i32::from(ELSEWHERE));
                drop(player);
                let other = folder.join("cancelled 2.mp4");
                assert_eq!(std::fs::metadata(&other).expect("the film").len(), bytes);
                std::fs::remove_file(&other).expect("removes");
            }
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
        // Nor does a film take the place of any other file.
        let notes = folder.join("notes.txt");
        std::fs::write(&notes, b"mine").expect("a file");
        let again = with.replace("{ ", r#"{ "overwrite": true, "#);
        let to = notes.to_str().expect("a plain name");
        let look = ["--view", "Tracks", "--select", "sta/easy/0"];
        assert!(!run(
            &[&look[..], &["--film", to, "--film-with", &again]].concat()
        ));
        assert_eq!(std::fs::read(&notes).expect("it"), b"mine");
        assert_eq!(names(), 1);
        std::fs::remove_dir_all(&folder).expect("removes");
    }
}
