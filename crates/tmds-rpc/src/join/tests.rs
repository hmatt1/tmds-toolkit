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
    // One after the other, fast.
    let since = Instant::now();
    for i in 0..2000 {
        assert_eq!(ask(&mut app, "a", json!(i)).expect("works")["params"], i);
    }
    let each = since.elapsed() / 2000;
    assert!(each < Duration::from_millis(5), "{each:?} for a call");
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
    assert!(stop.join().expect("ends") < Duration::from_millis(100));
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
    assert_eq!(left, 2, "ours, and what is none of ours");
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
    place::write(&open.folder, &other, |a| *a == ours).expect("writes");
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
    let e = Joined::new(&folder, None, "x").map(drop);
    assert_eq!(e.expect_err("nobody there").why(), Some("no_answer"));
}
