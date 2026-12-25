//! Two ends of a real pipe, in one program. That another program really joins the app is tried in `tmds-app`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use tmds_session::{Error, Kind, Options};

use super::pipe::{Listener, connect};
use super::place::{self, App};
use super::*;
use crate::desk::{Calls, never};
use crate::folders::tests::Room;

/// Says again what it is told, and does a few other things.
#[derive(Clone, Default)]
struct Echo {
    is_gone: Arc<AtomicBool>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Calls for Echo {
    fn call(
        &mut self,
        method: &str,
        params: Json,
        options: &Options,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Json, Error> {
        self.calls.lock().expect("whole").push(method.to_owned());
        match method {
            "long" => {
                while !cancelled() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(Error::new(Kind::Cancelled, "called off"))
            }
            "bad" => Err(Error::needs("track", "no track is open").with("given", params)),
            "big" => Ok(json!({ "text": "x".repeat(4 << 20), "back": params })),
            _ => Ok(
                json!({ "method": method, "params": params, "names": options.names, "wait": options.waits(), "revision": options.if_revision }),
            ),
        }
    }

    fn take_events(&mut self) -> Vec<Event> {
        Vec::new()
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        self.is_gone.store(true, Ordering::Relaxed);
    }
}

struct Open {
    server: Option<Server>,
    folder: PathBuf,
    echo: Echo,
    events: Arc<Mutex<Vec<Arc<Events>>>>,
    _room: Room,
}

fn open() -> Open {
    let room = Room::new();
    let folder = room.0.join("join");
    let echo = Echo::default();
    let events: Arc<Mutex<Vec<Arc<Events>>>> = Arc::default();
    let (e, all) = (echo.clone(), Arc::clone(&events));
    let server = Server::new(&folder, move |_| {
        let events = Arc::new(Events::default());
        all.lock().expect("whole").push(Arc::clone(&events));
        let calls = Box::new(e.clone());
        Some(Guest { calls, events })
    });
    Open {
        server: Some(server.expect("a pipe")),
        folder,
        echo,
        events,
        _room: room,
    }
}

impl Open {
    fn join(&self) -> Joined {
        Joined::new(&self.folder, None, "a test").expect("joins")
    }
}

fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let since = Instant::now();
    while !is_so() {
        assert!(since.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn ask(app: &mut Joined, method: &str, params: Json) -> Result<Json, Error> {
    app.call(method, params, &Options::default(), &never)
}

#[test]
fn calls_errors_and_options_arrive_as_they_were() {
    let open = open();
    let mut app = open.join();
    assert_eq!(*open.echo.calls.lock().expect("whole"), ["app.hello"]);
    let options = Options {
        names: true,
        if_revision: Some(7),
        wait: Some(false),
        ..Options::default()
    };
    let said = json!({ "text": "Zoë\n\"\u{1F3C1}" });
    let answer = app.call("ghosts.set", said.clone(), &options, &never);
    let expected = json!({ "method": "ghosts.set", "params": said, "names": true, "wait": false, "revision": 7 });
    assert_eq!(answer.expect("works"), expected);
    let e = ask(&mut app, "bad", json!([1])).expect_err("bad");
    assert_eq!((e.kind, e.why()), (Kind::NotNow, Some("no_track")));
    assert!(e.data.contains(&("given", json!([1]))));
    // One after the other.
    for i in 0..2000 {
        assert_eq!(ask(&mut app, "a", json!(i)).expect("works")["params"], i);
    }
}

/// More than there is room for in the pipe, both ways, and by several at once.
#[test]
fn large_things_go_both_ways() {
    let open = open();
    std::thread::scope(|threads| {
        for n in 0..3 {
            let open = &open;
            threads.spawn(move || {
                let mut app = open.join();
                let much = json!({ "n": n, "bytes": "y".repeat(3 << 20) });
                for _ in 0..3 {
                    let answer = ask(&mut app, "big", much.clone()).expect("works");
                    assert_eq!(answer["text"].as_str().map(str::len), Some(4 << 20));
                    assert!(answer["back"] == much);
                }
            });
        }
    });
}

/// What others do is told while nobody calls, once, however often it happens meanwhile.
#[test]
fn events_come_by_themselves() {
    let open = open();
    let mut app = open.join();
    let events = open.events.lock().expect("whole")[0].clone();
    let tell = |method: &str, params: Json| {
        events.put(Event {
            method: method.into(),
            params,
        });
    };
    tell("document.changed", json!({ "revision": 5 }));
    until("the event", || {
        let mut all = app.take_events();
        all.pop().is_some_and(|e| e.params["revision"] == 5)
    });
    // Nobody reads: the last one of each is held, and each job.
    let held = Events::default();
    for i in 0..10_000 {
        for (method, params) in [
            ("document.changed", json!({ "revision": i })),
            ("jobs.finished", json!({ "job": format!("j{i}") })),
        ] {
            held.put(Event {
                method: method.into(),
                params,
            });
        }
    }
    let all = held.take();
    assert_eq!(all.len(), HELD);
    let last = all.iter().find(|e| e.method == "document.changed");
    assert_eq!(last.expect("held").params["revision"], 9_999);
    held.close();
    assert_eq!(held.wait(), None);
}

#[test]
fn a_call_can_be_called_off_from_afar() {
    let open = open();
    let mut app = open.join();
    let since = Instant::now();
    let is_late = || since.elapsed() > Duration::from_millis(50);
    let e = app.call("long", Json::Null, &Options::default(), &is_late);
    assert_eq!(e.expect_err("called off").kind, Kind::Cancelled);
    // And it goes on.
    ask(&mut app, "a", Json::Null).expect("works");
}

/// **Stop**: everybody is gone at once, whoever waits for an answer and whoever does not even read; and nobody comes in any more.
#[test]
fn stopping_ends_everybody_at_once() {
    let mut open = open();
    let mut waits = open.join();
    // Asks for more than fits into the pipe and never reads any of it.
    let app = &place::apps(&open.folder)[0];
    let (_reader, mut writer, _) = connect(&app.name, app.process).expect("a line");
    for i in 0..3 {
        let call = json!({ "jsonrpc": "2.0", "id": i, "method": "big" });
        writeln!(writer, "{call}").expect("writes");
    }
    until("both", || {
        open.echo
            .calls
            .lock()
            .expect("whole")
            .contains(&"big".into())
    });
    let server = open.server.take();
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        let since = Instant::now();
        drop(server);
        since.elapsed()
    });
    // On a thread of its own: if it were never told, this test is to fail, and not to wait as well.
    let waits = std::thread::spawn(move || {
        let e = ask(&mut waits, "long", Json::Null);
        (e, waits)
    });
    until("the end of the call that waits", || waits.is_finished());
    let (e, mut waits) = waits.join().expect("no panic");
    let e = e.expect_err("it is over");
    assert_eq!((e.kind, e.why()), (Kind::Unavailable, Some("app_gone")));
    // Not after whatever they were doing. How fast it is, is no business of a computer that does ten other things as well.
    assert!(stop.join().expect("ends") < Duration::from_secs(5));
    assert!(waits.is_gone());
    let again = ask(&mut waits, "a", Json::Null).expect_err("still");
    assert_eq!(again.why(), Some("app_gone"));
    let e = Joined::new(&open.folder, None, "x").map(drop);
    assert_eq!(e.expect_err("nobody").why(), Some("no_app"));
    assert_eq!(place::apps(&open.folder), []);
    // Its threads are gone, too, and with them whoever answered.
    until("the end of the threads", || {
        Arc::strong_count(&open.echo.calls) == 1
    });
}

/// Eight, and the ninth is told so. When one goes, there is room.
#[test]
fn not_more_than_a_few_at_once() {
    let open = open();
    let mut all: Vec<Joined> = (0..MOST).map(|_| open.join()).collect();
    let e = Joined::new(&open.folder, None, "x").map(drop);
    let e = e.expect_err("full");
    assert_eq!((e.kind, e.why()), (Kind::Busy, Some("too_many")));
    all.pop();
    until("room", || Joined::new(&open.folder, None, "x").is_ok());
}

/// The name is taken: we do not begin. Whoever sits there is not trusted, since the file says whose the app is.
#[test]
fn a_taken_name_is_not_ours() {
    let listener = Listener::new(&crate::folders::random()).expect("a pipe");
    assert!(Listener::named(listener.name.clone()).is_err());
    let me = std::process::id();
    let come = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            while come.load(Ordering::Relaxed) == 0 {
                let _ = listener.accept();
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let ours = connect(&listener.name, me).map(drop);
        let others = connect(&listener.name, me + 1).map(drop);
        // Before anything is said of it: the thread above waits for this.
        come.store(1, Ordering::Relaxed);
        assert!(ours.is_ok(), "{ours:?}");
        if cfg!(windows) {
            let e = others.expect_err("somebody else's");
            assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
        }
    });
    // Never anything but a pipe of this computer.
    if cfg!(windows) {
        for name in [r"\\server\pipe\x", r"C:\x", "x"] {
            assert!(connect(name, me).is_err());
        }
    }
}

/// An app that was killed leaves its file. The next one takes it away, and nobody is led astray by it before.
#[test]
fn what_a_killed_app_leaves_behind_goes() {
    let room = Room::new();
    let folder = room.0.join("join");
    std::fs::create_dir_all(&folder).expect("a folder");
    let dead = json!({ "format": "tmds-join", "version": 1, "name": r"\\.\pipe\tmds-toolkit-0", "process": 1 });
    std::fs::write(folder.join("1.json"), dead.to_string()).expect("writes");
    std::fs::write(folder.join("2.json"), "{").expect("writes");
    std::fs::write(folder.join("other.txt"), "somebody's").expect("writes");
    let e = Joined::new(&folder, None, "x").map(drop);
    assert_eq!(e.expect_err("gone").why(), Some("no_app"));
    let echo = Echo::default();
    let _server = Server::new(&folder, move |_| {
        Some(Guest {
            calls: Box::new(echo.clone()),
            events: Arc::default(),
        })
    })
    .expect("a pipe");
    let left = std::fs::read_dir(&folder).expect("there").count();
    assert_eq!(
        left, 3,
        "ours, what is none of ours, and what nobody can read"
    );
    assert!(!folder.join("1.json").exists());
    Joined::new(&folder, None, "x").expect("joins");
    Joined::new(&folder, Some(std::process::id()), "x").expect("this one");
    let e = Joined::new(&folder, Some(1), "x").map(drop);
    assert_eq!(e.expect_err("not that one").why(), Some("no_app"));
}

/// Two apps at a time stay beside each other, and somebody has to say which one is meant.
#[test]
fn of_two_apps_one_has_to_be_named() {
    let open = open();
    let me = std::process::id();
    let ours = place::apps(&open.folder).remove(0);
    // As if another one had written it: here it is the same process.
    let other = App {
        process: me + 1,
        ..ours.clone()
    };
    place::write(&open.folder, &other, |_| false).expect("writes");
    let mut all = place::apps(&open.folder);
    all.sort_by_key(|a| a.process);
    assert_eq!(all, [ours, other]);
    std::fs::copy(
        open.folder.join(format!("{me}.json")),
        open.folder.join("again.json"),
    )
    .expect("copies");
    let e = Joined::new(&open.folder, None, "x").map(drop);
    assert_eq!(e.expect_err("which one").why(), Some("several_apps"));
}

/// The end of the line is told as such, to a program that reads by itself.
#[test]
fn a_reader_sees_the_end() {
    let mut open = open();
    let app = &place::apps(&open.folder)[0];
    let (mut reader, mut writer, _) = connect(&app.name, app.process).expect("a line");
    writeln!(writer, r#"{{"jsonrpc":"2.0","id":1,"method":"a"}}"#).expect("writes");
    let mut first = [0; 1];
    reader.read_exact(&mut first).expect("an answer");
    open.server = None;
    // On a thread of its own: without an end this test is to fail, and not to wait for it.
    let rest = std::thread::spawn(move || {
        let mut rest = Vec::new();
        reader.read_to_end(&mut rest).map(|_| rest)
    });
    until("the end", || rest.is_finished());
    let rest = rest.join().expect("no panic").expect("the end");
    assert!(rest.ends_with(b"\n"));
}

/// In front of the app as `tmds rpc --join` is: what a call has changed is told after its answer, however fast the news are.
#[test]
fn news_do_not_overtake_their_answer() {
    /// Tells of a change right behind each answer.
    struct Changes(u64);
    impl Calls for Changes {
        fn call(
            &mut self,
            _: &str,
            _: Json,
            _: &Options,
            _: &dyn Fn() -> bool,
        ) -> Result<Json, Error> {
            self.0 += 1;
            Ok(json!({ "n": self.0 }))
        }
        fn take_events(&mut self) -> Vec<Event> {
            vec![Event {
                method: "document.changed".into(),
                params: json!({ "n": self.0 }),
            }]
        }
    }
    let room = Room::new();
    let folder = room.0.join("join");
    let _server = Server::new(&folder, |_| {
        let events = Arc::new(Events::default());
        Some(Guest {
            calls: Box::new(Changes(0)),
            events,
        })
    })
    .expect("a pipe");
    let app = Joined::new(&folder, None, "x").expect("joins");
    let mut desk = crate::Desk::joined(app, crate::Rights::default());
    let events = desk.events().expect("others are there");
    let mut input = String::new();
    for i in 0..500 {
        input += &json!({ "jsonrpc": "2.0", "id": i, "method": "ghosts.list" }).to_string();
        input += "\n";
    }
    let told = crate::tests::Told::default();
    let read = std::io::Cursor::new(input.into_bytes());
    // Everything that has come is done, though the input has ended long before.
    let end = crate::protocol::serve_beside(&mut desk, read, told.clone(), &events);
    assert_eq!(end, crate::protocol::End::Done);
    let mut last = 1;
    let mut answers = 0;
    for l in told.lines() {
        match l["result"]["n"].as_u64() {
            Some(n) => (last, answers) = (n, answers + 1),
            None => {
                let n = l["params"]["n"].as_u64().expect("news");
                assert!(n <= last, "{n} before its answer");
            }
        }
    }
    assert_eq!(answers, 500);
}

/// An app whose window stands still answers nobody. Whoever joins it is told so.
#[test]
fn an_app_that_does_not_answer_is_not_waited_for() {
    struct Stands;
    impl Calls for Stands {
        fn call(
            &mut self,
            _: &str,
            _: Json,
            _: &Options,
            cancelled: &dyn Fn() -> bool,
        ) -> Result<Json, Error> {
            while !cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(Error::new(Kind::Cancelled, "called off"))
        }
        fn take_events(&mut self) -> Vec<Event> {
            Vec::new()
        }
    }
    let room = Room::new();
    let folder = room.0.join("join");
    let _server = Server::new(&folder, |_| {
        Some(Guest {
            calls: Box::new(Stands),
            events: Arc::default(),
        })
    })
    .expect("a pipe");
    let short = Duration::from_millis(300);
    let e = Joined::with_patience(&folder, None, "x", short).map(drop);
    assert_eq!(e.expect_err("nobody there").why(), Some("no_answer"));
}

/// Something that answers at a pipe, as another program or another version would. What it was told.
struct Other {
    app: App,
    told: Arc<Mutex<Vec<Json>>>,
    is_over: Arc<AtomicBool>,
}

impl Other {
    fn new(
        greeting: Option<Json>,
        answer: impl Fn(&Json) -> Json + Send + Sync + Clone + 'static,
    ) -> Self {
        let listener = Listener::new(&crate::folders::random()).expect("a pipe");
        let app = App {
            name: listener.name.clone(),
            process: std::process::id(),
            proof: "the secret".into(),
        };
        let told: Arc<Mutex<Vec<Json>>> = Arc::default();
        let is_over = Arc::new(AtomicBool::new(false));
        let (all, over) = (Arc::clone(&told), Arc::clone(&is_over));
        std::thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                let Ok(Some(((reader, mut writer, _), _))) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                };
                let (all, greeting, answer) = (Arc::clone(&all), greeting.clone(), answer.clone());
                std::thread::spawn(move || {
                    if let Some(g) = greeting {
                        let line = json!({ "jsonrpc": "2.0", "method": "app.here", "params": g });
                        let _ = writeln!(writer, "{line}");
                    }
                    for line in crate::protocol::Lines::new(reader, 1 << 20) {
                        let crate::protocol::Line::Text(line) = line else {
                            continue;
                        };
                        let call: Json = serde_json::from_slice(&line).expect("JSON");
                        let mut back = answer(&call);
                        back["jsonrpc"] = "2.0".into();
                        back["id"] = call["id"].clone();
                        all.lock().expect("whole").push(call);
                        let _ = writeln!(writer, "{back}");
                    }
                });
            }
        });
        Self { app, told, is_over }
    }

    fn told(&self) -> Vec<Json> {
        self.told.lock().expect("whole").clone()
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

/// Whoever plays the app, at a pipe with the right name, is told nothing: neither who comes nor what they want.
#[test]
fn nobody_can_play_the_app() {
    let fine = json!({ "result": {} });
    for greeting in [
        None,
        Some(json!({ "api": crate::desk::API, "version": "9.9.9" })),
        Some(json!({ "proof": "something else", "api": crate::desk::API, "version": "9.9.9" })),
        Some(json!({ "proof": "", "api": crate::desk::API, "version": "9.9.9" })),
    ] {
        let room = Room::new();
        let answer = fine.clone();
        let other = Other::new(greeting.clone(), move |_| answer.clone());
        place::write(&room.0, &other.app, |_| false).expect("writes");
        let e = Joined::with_patience(&room.0, None, "x", Duration::from_millis(500)).map(drop);
        let e = e.expect_err("not the app");
        assert!(matches!(e.why(), Some("not_the_app" | "no_answer")), "{e}");
        assert_eq!(other.told(), Vec::<Json>::new(), "{greeting:?}");
    }
}

/// A file without the secret says nothing about who is there, whatever that one shows.
#[test]
fn a_file_without_a_secret_is_not_enough() {
    let room = Room::new();
    let greeting = json!({ "proof": "", "api": crate::desk::API });
    let other = Other::new(Some(greeting), |_| json!({ "result": {} }));
    let app = App {
        proof: String::new(),
        ..other.app.clone()
    };
    place::write(&room.0, &app, |_| false).expect("writes");
    let e = Joined::new(&room.0, None, "x").map(drop);
    assert_eq!(e.expect_err("not the app").why(), Some("not_the_app"));
}

/// An app of another version says so before anything else, and the error says which of the two is old and what to do.
#[test]
fn versions_that_do_not_fit_say_which_is_old() {
    for (api, version, says) in [
        ("0.2", "99.0.0", "this tmds is the older one"),
        ("0.0", "0.0.1", "the app is the older one"),
        ("1.0", "99.0.0", "this tmds is the older one"),
    ] {
        let room = Room::new();
        let greeting = json!({ "proof": "the secret", "api": api, "version": version });
        let other = Other::new(Some(greeting), |_| json!({ "result": {} }));
        place::write(&room.0, &other.app, |_| false).expect("writes");
        let e = Joined::new(&room.0, None, "x").map(drop);
        let e = e.expect_err("they do not fit");
        assert_eq!(
            (e.kind, e.why()),
            (Kind::Unavailable, Some("other_version"))
        );
        assert!(
            e.message.contains(says) && e.message.contains(version),
            "{e}"
        );
        assert_eq!(other.told(), Vec::<Json>::new());
    }
}

/// A newer app whose interface fits: what this program does not know of it is not refused here, and comes back as it is.
#[test]
fn a_newer_app_can_do_more() {
    let room = Room::new();
    let greeting = json!({ "proof": "the secret", "api": crate::desk::API, "version": "99.0.0" });
    let other = Other::new(Some(greeting), |call| match call["method"].as_str() {
        Some("ghosts.sing") => json!({ "result": { "sings": call["params"]["how"] } }),
        Some("ghosts.dance") => {
            json!({ "error": { "code": 1099, "message": "Not today.", "data": { "kind": "too_late" } } })
        }
        Some("ghosts.fly") => {
            json!({ "error": { "code": -32601, "message": "none", "data": { "kind": "no_such_command" } } })
        }
        _ => json!({ "result": {} }),
    });
    place::write(&room.0, &other.app, |_| false).expect("writes");
    let app = Joined::new(&room.0, None, "x").expect("they fit");
    let mut desk = crate::Desk::joined(app, crate::Rights::default());
    let mut ask = |method: &str| {
        let how = json!({ "how": "loudly" });
        desk.call(method, how, &Options::default(), &never)
    };
    assert_eq!(ask("ghosts.sing").expect("it can")["sings"], "loudly");
    let e = ask("ghosts.dance").expect_err("it said no");
    assert_eq!((e.kind.name(), e.kind.code()), ("too_late", 1099));
    let e = ask("ghosts.fly").expect_err("nobody can");
    assert_eq!(e.kind, Kind::NoSuchCommand);
    assert!(e.message.contains("this tmds is the older one"), "{e}");
    // Without the app nobody else is asked.
    let mut own = crate::Desk::new(crate::Headless::new(None), crate::Rights::default());
    let e = own.call("ghosts.sing", Json::Null, &Options::default(), &never);
    assert_eq!(e.expect_err("none").kind, Kind::NoSuchCommand);
}

/// The file of an app of another version stays for as long as that one is there, and nobody takes it for one that they could join blindly.
#[test]
fn the_file_of_another_version_stays() {
    let room = Room::new();
    let folder = room.0.join("join");
    std::fs::create_dir_all(&folder).expect("a folder");
    let greeting = json!({ "proof": "another", "api": "7.0", "version": "99.0.0" });
    let other = Other::new(Some(greeting), |_| json!({ "result": {} }));
    let theirs = |name: &str| {
        json!({ "format": "tmds-join", "version": 2, "name": name, "process": other.app.process, "more": [1] }).to_string()
    };
    // Of the same process here, so under another number than our own file has.
    let write = |file: &str, name: &str| {
        std::fs::write(folder.join(file), theirs(name)).expect("writes");
    };
    write("7.json", &other.app.name);
    write("8.json", &(other.app.name.clone() + "0"));
    let me = App {
        name: "x".into(),
        process: other.app.process + 1,
        proof: "p".into(),
    };
    let has_gone = |a: &App| connect(&a.name, a.process).is_err_and(|e| super::pipe::is_gone(&e));
    place::write(&folder, &me, has_gone).expect("writes");
    assert!(folder.join("7.json").exists(), "that one lives");
    assert!(!folder.join("8.json").exists(), "that one does not");
}

/// Somebody who comes and says nothing is sent away, so that others can come. Whoever has called stays, however long they are quiet.
#[test]
fn the_silent_do_not_keep_places() {
    let room = Room::new();
    let echo = Echo::default();
    let calls = echo.clone();
    let patience = Duration::from_millis(400);
    let _server = Server::with_patience(&room.0, patience, move |_| {
        Some(Guest {
            calls: Box::new(calls.clone()),
            events: Arc::default(),
        })
    })
    .expect("a pipe");
    // On a computer with much to do joining itself can take longer than that.
    let mut quiet = None;
    until("a line", || {
        quiet = Joined::new(&room.0, None, "x").ok();
        quiet.is_some()
    });
    let mut quiet = quiet.expect("joined");
    let app = &place::apps(&room.0)[0];
    let silent: Vec<_> = (0..MOST)
        .filter_map(|_| connect(&app.name, app.process).ok())
        .collect();
    assert!(!silent.is_empty());
    until("room for somebody else", || {
        Joined::new(&room.0, None, "x").is_ok()
    });
    std::thread::sleep(2 * patience);
    ask(&mut quiet, "a", Json::Null).expect("it is still here");
}

/// While nobody says anything a thread waits in `read`, and only we can end that: a pipe that makes it wait itself would keep it for ever.
#[test]
fn stopping_ends_a_reader_that_waits() {
    let open = open();
    let app = &place::apps(&open.folder)[0];
    let (mut reader, _writer, stopper) = connect(&app.name, app.process).expect("a line");
    let (put, ends) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = reader.read_to_end(&mut all);
        let _ = put.send(());
    });
    let early = ends.recv_timeout(Duration::from_millis(100));
    assert!(early.is_err(), "it waits");
    stopper.stop();
    let patience = Duration::from_secs(20);
    ends.recv_timeout(patience).expect("it has ended");
}
