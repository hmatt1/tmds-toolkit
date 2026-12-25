//! The start page and the Library page by themselves, in both places and at every width: what is said, what is offered, and that every
//! button is within reach.

use super::super::InBin;
use super::super::rules::{GAME_NAME, list_of};
use super::*;
use crate::test_ui::Window;

const SIZES: [[u32; 2]; 3] = [[1280, 800], [390, 700], [320, 568]];
const PLACES: [Place; 2] = [Place::Browser, Place::Computer];
const GAME_LEN: u64 = 32 << 20;

struct Case {
    place: Place,
    game: Option<State>,
    /// How each save is.
    saves: Vec<State>,
    single: Option<State>,
    others: usize,
    /// The list has been read.
    known: bool,
    left: bool,
    /// The kinds of what is in the recycle bin.
    bin: Vec<&'static str>,
    choices: bool,
    trouble: Option<Trouble>,
    changing: bool,
    promise: Option<Promise>,
    confirm: bool,
    keep: bool,
    export: Option<Export>,
    renaming: Option<(Thing, String)>,
    install: Install,
}

fn full(place: Place) -> Case {
    Case {
        place,
        game: Some(State::Kept),
        saves: vec![State::Kept, State::Open],
        single: Some(State::Open),
        others: 0,
        known: true,
        left: false,
        bin: Vec::new(),
        choices: false,
        trouble: None,
        changing: false,
        promise: None,
        confirm: false,
        keep: true,
        export: None,
        renaming: None,
        install: Install::No,
    }
}

/// A drive has no original elsewhere, so nobody is told that their own file stays.
#[test]
fn nobody_promises_a_file_that_may_not_be() {
    for state in [State::Kept, State::Open] {
        for is_ghost in [false, true] {
            let row = Row {
                thing: Thing::Stored("gf1".into()),
                name: "Drive 1",
                what: String::new(),
                state,
                can_show: true,
                can_rename: true,
                is_ghost,
            };
            let hovers: Vec<_> = row.buttons(true).into_iter().map(|b| b.1).collect();
            let promises = hovers.iter().any(|h| h.contains("Your own file"));
            let warns = hovers.iter().any(|h| h.contains("there is no other copy"));
            // What goes into the recycle bin is not gone.
            let is_gone = is_ghost && state == State::Open;
            assert_eq!((promises, warns), (!is_ghost, is_gone), "{hovers:?}");
        }
    }
    for place in [Place::Browser, Place::Computer] {
        let said = place.where_and_how_long().join(" ");
        assert!(said.contains("A drive that you have made here has no original elsewhere"));
    }
}

const NAMES: [&str; 3] = [
    "Summer",
    "My save",
    "A name as long as names may be, forty letters",
];

fn draw(c: &mut Case, clicked: &mut Option<Act>) -> impl FnMut(&mut egui::Ui) {
    move |ui: &mut egui::Ui| {
        let saves = c.saves.iter().enumerate().map(|(i, state)| Row {
            thing: Thing::Save(i as u32 + 1),
            name: NAMES[i % 3],
            what: count(i, "track", "tracks"),
            state: *state,
            can_show: c.game.is_some_and(|g| g != State::Damaged),
            can_rename: true,
            is_ghost: false,
        });
        let bin = InBin {
            what: list_of(&c.bin),
            len: 20_480 * c.bin.len() as u64,
            has_ghosts: c.bin.contains(&"ghost"),
            ..InBin::default()
        };
        let mut shown = Shown {
            place: c.place,
            game: c.game.map(|state| Row {
                thing: Thing::Game,
                name: GAME_NAME,
                what: size(GAME_LEN),
                state,
                can_show: true,
                can_rename: false,
                is_ghost: false,
            }),
            saves: saves.collect(),
            ghosts: Vec::new(),
            packs: Vec::new(),
            singles: c
                .single
                .map(|state| Row {
                    thing: Thing::Single,
                    name: "car.nsbmd",
                    what: "Model · 38 KB".into(),
                    state,
                    can_show: true,
                    can_rename: state == State::Kept,
                    is_ghost: false,
                })
                .into_iter()
                .collect(),
            blocks: BlocksToExport::default(),
            kept: c.known.then_some(GAME_LEN),
            left: c.left,
            bin: (!c.bin.is_empty()).then_some(&bin),
            choices: c.choices,
            own_settings: c.choices,
            others: c.others,
            trouble: c.trouble,
            busy: false,
            changing: c.changing,
            loading: false,
            promise: c.promise,
            confirm: &mut c.confirm,
            keep: &mut c.keep,
            export: &mut c.export,
            exporting: false,
            renaming: &mut c.renaming,
            install: c.install,
        };
        if let Some(act) = library(ui, &mut shown) {
            *clicked = Some(act);
        }
    }
}

fn frame(w: &mut Window, c: &mut Case, events: Vec<egui::Event>) -> Option<Act> {
    let mut clicked = None;
    w.frame(events, draw(c, &mut clicked));
    clicked
}

fn frames(w: &mut Window, c: &mut Case) {
    for _ in 0..3 {
        frame(w, c, Vec::new());
    }
}

fn click(w: &mut Window, c: &mut Case, text: &str) -> Option<Act> {
    if text == "Yes, forget everything" {
        // Nobody can say that at once.
        (0..12).for_each(|_| frames(w, c));
    }
    let mut clicked = None;
    let mut ui = draw(c, &mut clicked);
    // The button, not a sentence with the word in it.
    match w.middle_of(text) {
        Some(at) => w.click_at(at, &mut ui),
        None => w.click(text, &mut ui),
    }
    drop(ui);
    clicked
}

fn how_many(w: &Window, text: &str) -> usize {
    w.places.iter().filter(|(t, _)| t == text).count()
}

/// Every button of the page, in reading order.
fn buttons(w: &Window) -> Vec<&str> {
    let all = [
        "Show tracks",
        "Open",
        "Rename",
        "Keep it",
        "Forget",
        "Move to the bin",
        "Delete for good…",
        "More",
        "Close",
        "Try again",
    ];
    let mut found: Vec<_> = w
        .places
        .iter()
        .filter(|(t, _)| all.contains(&t.as_str()))
        .collect();
    found.sort_by(|(_, a), (_, b)| {
        (a.top(), a.left())
            .partial_cmp(&(b.top(), b.left()))
            .expect("numbers")
    });
    found.iter().map(|(t, _)| t.as_str()).collect()
}

/// What is kept can go into the bin, and the game be forgotten; what is only open can be kept, or closed.
#[test]
fn each_thing_offers_what_can_be_done_with_it() {
    for place in PLACES {
        let mut w = Window::new(None, [1280, 1000]);
        let mut c = full(place);
        frames(&mut w, &mut c);
        assert_eq!(
            buttons(&w),
            [
                ["Show tracks", "Forget"].as_slice(),
                &["Show tracks", "Rename", "Move to the bin", "More"],
                &["Show tracks", "Rename", "Keep it", "Close"],
                &["Open", "Keep it", "Close"],
            ]
            .concat()
        );
        for said in [
            "32 MB · stored",
            "0 tracks · stored",
            "1 track · not stored",
            "Model · 38 KB · not stored",
        ] {
            assert!(w.find(said).is_some(), "{said}\n{}", w.text);
        }
        for (button, act) in [
            ("Forget", Act::Remove(Thing::Game)),
            ("Move to the bin", Act::Remove(Thing::Save(1))),
            ("Show tracks", Act::Show(Thing::Game)),
            ("Open", Act::Show(Thing::Single)),
            ("Keep it", Act::Keep(Thing::Save(2))),
            ("Close", Act::Close(Thing::Save(2))),
            ("Add a file…", Act::Add),
        ] {
            assert_eq!(click(&mut w, &mut c, button), Some(act));
        }

        // What cannot be shown says why, and offers what helps.
        c.game = Some(State::Damaged);
        c.saves = vec![State::Damaged, State::Unread];
        c.single = None;
        frames(&mut w, &mut c);
        assert_eq!(w.text.matches("damaged while it was stored").count(), 2);
        assert!(w.find("It couldn't be opened just now.").is_some());
        // A damaged one could not come back.
        let unread = ["Try again", "Move to the bin", "More"];
        assert_eq!(
            buttons(&w),
            [&["Forget", "Delete for good…"][..], &unread].concat()
        );
        assert_eq!(click(&mut w, &mut c, "Try again"), Some(Act::TryAgain));

        c.game = None;
        c.saves = vec![State::Kept, State::Open];
        frames(&mut w, &mut c);
        assert!(w.find("Not here yet.").is_some());
        assert_eq!(
            buttons(&w),
            [
                "Rename",
                "Move to the bin",
                "More",
                "Rename",
                "Keep it",
                "Close"
            ]
        );
        // In the menu, and beside it where nothing is to be kept.
        assert_eq!(click(&mut w, &mut c, "More"), None);
        frames(&mut w, &mut c);
        let delete = Some(Act::Delete(Thing::Save(1)));
        assert_eq!(click(&mut w, &mut c, "Delete for good…"), delete);
        c.keep = false;
        frames(&mut w, &mut c);
        frames(&mut w, &mut c);
        assert_eq!(
            buttons(&w)[..3],
            ["Rename", "Delete for good…", "Move to the bin"]
        );
        assert_eq!(click(&mut w, &mut c, "Delete for good…"), delete);
    }
}

/// One after the other: while something is being changed, nothing else is. Looking around goes on.
#[test]
fn while_the_library_changes_nothing_else_does() {
    let mut w = Window::new(None, [1280, 1000]);
    let mut c = Case {
        changing: true,
        ..full(Place::Computer)
    };
    frames(&mut w, &mut c);
    for button in [
        "Forget",
        "Move to the bin",
        "Rename",
        "Keep it",
        "Close",
        "Forget everything…",
        KEEP,
    ] {
        assert_eq!(click(&mut w, &mut c, button), None, "{button}");
    }
    assert!(c.renaming.is_none() && !c.confirm && c.keep);
    assert_eq!(
        click(&mut w, &mut c, "Open"),
        Some(Act::Show(Thing::Single))
    );
    c.changing = false;
    frames(&mut w, &mut c);
    click(&mut w, &mut c, KEEP);
    assert!(!c.keep, "the box is here, too");
    assert_eq!(
        click(&mut w, &mut c, "Forget"),
        Some(Act::Remove(Thing::Game))
    );
}

#[test]
fn a_new_name_is_typed_in_place() {
    for size in SIZES {
        let mut w = Window::new(None, [size[0], 1200]);
        let mut c = full(Place::Computer);
        frames(&mut w, &mut c);
        assert_eq!(click(&mut w, &mut c, "Rename"), None, "not yet");
        assert_eq!(c.renaming, Some((Thing::Save(1), "Summer".into())));
        frames(&mut w, &mut c);
        assert_eq!([how_many(&w, "Save name"), how_many(&w, "Cancel")], [1, 1]);
        // It has the keyboard at once.
        frame(&mut w, &mut c, vec![egui::Event::Text(" 2010".into())]);
        let typed = c.renaming.as_ref().map(|r| r.1.clone());
        assert!(typed.is_some_and(|t| t.contains("Summer") && t.contains(" 2010")));
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let rename = Some(Act::Rename(Thing::Save(1)));
        assert_eq!(frame(&mut w, &mut c, vec![key(egui::Key::Enter)]), rename);
        assert_eq!(click(&mut w, &mut c, "Save name"), rename);
        // Never longer than a name may be.
        frames(&mut w, &mut c);
        let long = egui::Event::Text("x".repeat(100));
        frame(&mut w, &mut c, vec![long]);
        let typed = c.renaming.as_ref().map_or(0, |r| r.1.chars().count());
        assert!(typed <= super::super::rules::MAX_NAME, "{typed}");
        assert_eq!(click(&mut w, &mut c, "Cancel"), None);
        assert!(c.renaming.is_none());
        frames(&mut w, &mut c);
        assert_eq!(how_many(&w, "Summer"), 1);
    }
}

/// Without storage nothing is called kept, and nothing is there to be forgotten.
#[test]
fn without_storage_everything_is_only_open() {
    for place in PLACES {
        for trouble in [Trouble::Refused, Trouble::Newer, Trouble::Busy] {
            let mut w = Window::new(None, [1280, 1000]);
            let mut c = Case {
                game: Some(State::Open),
                saves: vec![State::Open; 2],
                trouble: Some(trouble),
                ..full(place)
            };
            frames(&mut w, &mut c);
            assert_eq!(how_many(&w, "Close"), 4);
            for never in [
                "Forget",
                "Keep it",
                "stored in",
                "stored on",
                "Where are my files",
            ] {
                assert!(!w.text.contains(never), "{never}\n{}", w.text);
            }
            let why = place.trouble(trouble);
            assert!(w.text.contains(why), "{}", w.text);
            let can_reload = trouble == Trouble::Newer && place == Place::Browser;
            assert_eq!(how_many(&w, "Reload"), usize::from(can_reload));
        }
    }
}

/// "Nothing is kept" is said only when that is known.
#[test]
fn what_is_not_known_is_not_claimed() {
    let mut w = Window::new(None, [390, 1000]);
    let mut c = Case {
        game: None,
        saves: Vec::new(),
        single: None,
        known: false,
        ..full(Place::Computer)
    };
    frames(&mut w, &mut c);
    assert!(!w.text.contains("Nothing is stored"), "{}", w.text);
    assert!(
        w.text
            .contains("What you have stored can't be read just now")
    );
    assert_eq!(click(&mut w, &mut c, "Try again"), Some(Act::TryAgain));
    c.known = true;
    frames(&mut w, &mut c);
    assert!(w.text.contains("Nothing is stored") && !w.text.contains("Forget everything"));
    // Settings are ours, too.
    c.choices = true;
    frames(&mut w, &mut c);
    assert!(
        w.text
            .contains("Only your settings are stored on this computer only.")
    );
    click(&mut w, &mut c, "Forget everything…");
    frames(&mut w, &mut c);
    assert!(
        w.find("Forget your settings, and close everything?")
            .is_some()
    );
    click(&mut w, &mut c, "No");
    c.choices = false;
    // A copy that could not be removed is there, whatever the list says.
    c.left = true;
    frames(&mut w, &mut c);
    assert!(!w.text.contains("Nothing is stored") && w.text.contains("Forget everything"));
    assert!(w.text.contains("is still there"), "{}", w.text);
}

#[test]
fn everything_is_forgotten_only_after_a_question() {
    let (kept, open) = (State::Kept, State::Open);
    let mut w = Window::new(None, [1280, 1000]);
    for (game, saves, single, others, asks) in [
        (Some(kept), vec![], None, 0, "Forget the game, and close"),
        (
            Some(kept),
            vec![kept, State::Damaged, open],
            Some(kept),
            0,
            "Forget the game, 2 saves and 1 file, and close",
        ),
        (
            Some(State::Damaged),
            vec![],
            Some(open),
            2,
            "Forget the game and 2 other things, and close",
        ),
        (Some(open), vec![kept], None, 0, "Forget 1 save, and close"),
        (None, vec![], None, 1, "Forget 1 other thing, and close"),
        // With two ghosts in the recycle bin (90).
        (
            Some(kept),
            vec![kept],
            None,
            90,
            "Forget the game and 1 save, delete 2 ghosts in the recycle bin for good, and close everything? Drives that you have not saved",
        ),
        (
            None,
            vec![],
            None,
            90,
            "Delete 2 ghosts in the recycle bin for good, and close everything? Drives that you have not saved",
        ),
    ] {
        let bin = vec!["ghost"; if others == 90 { 2 } else { 0 }];
        let others = others % 90;
        let mut c = Case {
            game,
            saves,
            single,
            others,
            bin,
            ..full(Place::Browser)
        };
        frames(&mut w, &mut c);
        assert_eq!(click(&mut w, &mut c, "Forget everything…"), None);
        frames(&mut w, &mut c);
        assert!(w.find(asks).is_some(), "{asks}\n{}", w.text);
        assert_eq!(click(&mut w, &mut c, "No"), None);
        frames(&mut w, &mut c);
        assert!(w.find(asks).is_none());
        click(&mut w, &mut c, "Forget everything…");
        frames(&mut w, &mut c);
        let act = click(&mut w, &mut c, "Yes, forget everything");
        assert_eq!(act, Some(Act::ForgetEverything));
        assert!(!c.confirm);
    }
}

/// The saves are ticked and the game is not; what is not kept is not offered, and an empty file neither.
#[test]
fn what_is_exported_is_chosen_first() {
    let (kept, open) = (State::Kept, State::Open);
    for size in SIZES {
        for place in PLACES {
            let mut w = Window::new(None, [size[0], 1600]);
            let mut c = full(place);
            frames(&mut w, &mut c);
            assert!(!w.text.contains("The game, too"));
            assert_eq!(click(&mut w, &mut c, "Export my library…"), None);
            let first = Export {
                saves: true,
                game: false,
                blocks: false,
            };
            assert_eq!(c.export, Some(first));
            frames(&mut w, &mut c);
            assert!(
                w.text
                    .contains("They hold player names and what is left of deleted tracks.")
            );
            assert!(w.text.contains("it must not be passed on"));
            let act = click(&mut w, &mut c, "Save the file…");
            assert_eq!((act, c.export), (Some(Act::Export(first)), None));

            click(&mut w, &mut c, "Export my library…");
            frames(&mut w, &mut c);
            click(&mut w, &mut c, "The game, too (32 MB)");
            click(&mut w, &mut c, "Saves");
            let act = click(&mut w, &mut c, "Save the file…");
            let only_the_game = Export {
                saves: false,
                game: true,
                blocks: false,
            };
            assert_eq!(act, Some(Act::Export(only_the_game)));

            click(&mut w, &mut c, "Export my library…");
            frames(&mut w, &mut c);
            assert_eq!(c.export, Some(first), "as if for the first time");
            click(&mut w, &mut c, "Saves");
            // Neither a save nor the game: the single file is only open.
            assert_eq!(click(&mut w, &mut c, "Save the file…"), None);
            assert!(c.export.is_some());
            assert_eq!(click(&mut w, &mut c, "Not now"), None);
            assert!(c.export.is_none());
        }
    }
    let mut w = Window::new(None, [1280, 1200]);
    for (game, saves, single, others, texts) in [
        (Some(open), vec![open], Some(open), 0, None),
        (
            Some(open),
            vec![kept],
            None,
            0,
            Some((true, false, false, false)),
        ),
        (
            Some(kept),
            vec![open],
            None,
            1,
            Some((false, true, false, true)),
        ),
        (
            None,
            vec![],
            Some(kept),
            0,
            Some((false, false, true, false)),
        ),
    ] {
        let mut c = Case {
            game,
            saves,
            single,
            others,
            ..full(Place::Browser)
        };
        frames(&mut w, &mut c);
        assert_eq!(
            how_many(&w, "Export my library…"),
            usize::from(texts.is_some())
        );
        let Some((saves, game, rest, newer)) = texts else {
            continue;
        };
        click(&mut w, &mut c, "Export my library…");
        frames(&mut w, &mut c);
        assert_eq!(how_many(&w, "Saves") == 1, saves);
        assert_eq!(how_many(&w, "The game, too (32 MB)") == 1, game);
        assert_eq!(w.text.contains("single files are always in it"), rest);
        assert_eq!(
            w.text
                .contains("a newer version of the toolkit has added is not in it"),
            newer
        );
    }
}

#[test]
fn it_is_said_where_the_files_are() {
    for place in PLACES {
        let mut w = Window::new(None, [1280, 1200]);
        let mut c = full(place);
        frames(&mut w, &mut c);
        assert!(
            w.find("Nothing is uploaded").is_none(),
            "not before it is asked"
        );
        click(&mut w, &mut c, "Where are my files");
        for _ in 0..20 {
            frames(&mut w, &mut c);
        }
        assert!(
            w.find("Nothing is uploaded, and your original files are never changed.")
                .is_some()
        );
        // The shared address and what browsers clear are no matter of a computer's folder.
        let browser = place == Place::Browser;
        for said in [
            "in Safari after a week",
            "in a private window when you close it",
            "hmatt1.github.io",
            "The answer counts for all pages",
        ] {
            assert_eq!(w.text.contains(said), browser, "{said}");
        }
        assert!(w.text.contains("Saves hold player names"));
        // A folder on a computer can be copied without us.
        assert_eq!(w.text.contains("or export your library"), browser);
        if browser {
            let act = click(&mut w, &mut c, "Ask my browser to keep them");
            assert_eq!(act, Some(Act::AskToKeep));
            for (promise, said) in [
                (Promise::Yes, "has promised"),
                (Promise::No, "has made no promise"),
            ] {
                c.promise = Some(promise);
                frames(&mut w, &mut c);
                assert!(w.find(said).is_some());
            }
        } else {
            assert_eq!(
                click(&mut w, &mut c, "Open the folder"),
                Some(Act::OpenFolder)
            );
        }
    }
}

/// At every width each button is inside the window, if need be after scrolling down.
#[test]
fn every_button_is_within_reach() {
    for size in SIZES {
        for place in PLACES {
            let mut c = Case {
                saves: vec![State::Kept; 3],
                confirm: true,
                ..full(place)
            };
            // As high as it needs: what is outside at the sides is not seen all the same.
            let mut w = Window::new(None, [size[0], 1400]);
            frames(&mut w, &mut c);
            let all = [
                ("Show tracks", 4),
                ("Rename", 3),
                ("Forget", 1),
                ("Move to the bin", 3),
                ("More", 3),
                ("Keep it", 1),
                ("Close", 1),
                ("Open", 1),
                ("Add a file…", 1),
                ("Yes, forget everything", 1),
                ("No", 1),
            ];
            for (button, n) in all {
                assert_eq!(how_many(&w, button), n, "{size:?}: {button}\n{}", w.text);
            }
            for name in ["Summer", "My save", "car.nsbmd", GAME_NAME] {
                assert_eq!(how_many(&w, name), 1, "{size:?}: {name}");
            }
            // It scrolls where it is higher than the window.
            let mut w = Window::new(None, size);
            frames(&mut w, &mut c);
            assert!(w.find("Library").is_some());
        }
    }
}

/// Installing is one row where it can be, and on an iPhone it is said before that the library there is empty.
#[test]
fn installing_is_offered_where_it_can_be() {
    const HOME: &str = "Put the toolkit on your Home Screen";
    const BUTTON: &str = "Install the toolkit…";
    for size in SIZES {
        for (install, button, home) in [
            (Install::No, 0, 0),
            (Install::OwnLibrary, 0, 0),
            (Install::Offered, 1, 0),
            (Install::ByHand, 0, 1),
        ] {
            let mut c = full(Place::Browser);
            c.install = install;
            let mut w = Window::new(None, [size[0], 1400]);
            frames(&mut w, &mut c);
            let there = (how_many(&w, BUTTON), how_many(&w, HOME));
            assert_eq!(there, (button, home), "{size:?}, {install:?}\n{}", w.text);
            if install == Install::Offered {
                assert_eq!(click(&mut w, &mut c, BUTTON), Some(Act::Install));
            }
            if install == Install::ByHand {
                assert!(!w.text.contains("Add to Home Screen"), "folded");
                click(&mut w, &mut c, HOME);
                (0..10).for_each(|_| frames(&mut w, &mut c));
                for said in [
                    "Add to Home Screen",
                    "empty library there",
                    "take it along now",
                ] {
                    assert!(w.text.contains(said), "{size:?}: {said}\n{}", w.text);
                }
            }
        }
    }
}

/// Whose work is in it can be read on the website. On a computer it lies beside the program.
#[test]
fn the_licences_are_one_quiet_link() {
    const LINK: &str = "Libraries and fonts in the toolkit";
    for size in SIZES {
        for place in PLACES {
            let is_there = usize::from(place == Place::Browser);
            let mut c = full(place);
            let mut w = Window::new(None, [size[0], 1400]);
            frames(&mut w, &mut c);
            assert_eq!(how_many(&w, LINK), is_there, "{size:?}, {place:?}");
            let mut f = First {
                place,
                save_waits: false,
                trouble: None,
                unread: false,
                keep: true,
                gone: false,
                lost: false,
                install: Install::No,
            };
            let mut w = Window::new(None, [size[0], 1400]);
            first(&mut w, &mut f, None);
            assert_eq!(how_many(&w, LINK), is_there, "start, {size:?}, {place:?}");
        }
    }
}

/// On both pages, in both places and at every width: the way to the guide and to where a mistake is reported, in one row and large enough. That what is written there is
/// public can be read before, also by whoever has no mouse.
#[test]
fn the_guide_and_the_place_for_mistakes_are_one_click_away() {
    let project = "https://github.com/hmatt1/tmds-toolkit/";
    let ways = [
        ("How to use it", "blob/main/docs/guide.md"),
        ("Something wrong?", "issues"),
    ];
    for size in SIZES {
        for place in PLACES {
            for is_start in [false, true] {
                let mut c = full(place);
                let mut f = First {
                    place,
                    save_waits: false,
                    trouble: None,
                    unread: false,
                    keep: true,
                    gone: false,
                    lost: false,
                    install: Install::No,
                };
                let mut w = Window::new(None, [size[0], 1600]);
                let mut show = |w: &mut Window, text: Option<&str>| match (is_start, text) {
                    (true, text) => assert!(first(w, &mut f, text).is_none()),
                    (false, None) => frames(w, &mut c),
                    (false, Some(text)) => assert!(click(w, &mut c, text).is_none()),
                };
                show(&mut w, None);
                let at = ways.map(|(text, _)| w.find(text).expect(text));
                let when = format!("{size:?}, {place:?}, {is_start}");
                assert_eq!(at[0].center().y, at[1].center().y, "one row: {when}");
                assert!(at[1].right() < size[0] as f32, "{when}: {at:?}");
                let is_for_fingers = size[0] < 560;
                let said = w.text.contains("Something wrong? (public page)");
                assert_eq!(said, is_for_fingers, "{when}");
                assert_eq!(w.opened, None, "nothing by itself");
                for (text, to) in ways {
                    show(&mut w, Some(text));
                    assert_eq!(w.opened.take(), Some(format!("{project}{to}")), "{when}");
                }
                if is_start {
                    continue;
                }
                // Before anybody clicks, the mouse is told what it leads to.
                let on = w.find("Something wrong?").expect("a link").center();
                for at in [egui::pos2(1.0, 1.0), on] {
                    frame(&mut w, &mut c, vec![egui::Event::PointerMoved(at)]);
                }
                for _ in 0..30 {
                    frames(&mut w, &mut c);
                }
                let hint = "What you write there is public";
                assert!(w.text.contains(hint), "{when}:\n{}", w.text);
            }
        }
    }
}

/// Which version it is, for a report of a mistake.
#[test]
fn the_version_is_said() {
    let mut c = full(Place::Browser);
    let mut w = Window::new(None, [390, 1600]);
    frames(&mut w, &mut c);
    assert!(
        w.text
            .contains(&format!("Version {}", tmds_core::version()))
    );
    // The website knows its own.
    crate::site::tell_version(&w.ctx, "b8d93bda");
    frames(&mut w, &mut c);
    let number = env!("CARGO_PKG_VERSION");
    assert!(w.text.contains(&format!("Version {number} (b8d93bda)")));
}

// --- the start page -----------------------------------------------------------------------------------------

struct First {
    place: Place,
    save_waits: bool,
    trouble: Option<Trouble>,
    unread: bool,
    keep: bool,
    gone: bool,
    lost: bool,
    install: Install,
}

fn first(w: &mut Window, f: &mut First, text: Option<&str>) -> Option<Act> {
    let mut act = None;
    let mut ui = |ui: &mut egui::Ui| {
        let mut s = Start {
            place: f.place,
            save_waits: f.save_waits,
            trouble: f.trouble,
            unread: f.unread,
            busy: false,
            keep: &mut f.keep,
            gone: &mut f.gone,
            lost: f.lost,
            install: f.install,
        };
        act = start(ui, &mut s).or(act.take());
    };
    match text {
        Some(text) => w.click(text, &mut ui),
        None => {
            for _ in 0..3 {
                w.frame(Vec::new(), &mut ui);
            }
        }
    }
    act
}

#[test]
fn the_start_page_has_one_thing_to_do() {
    for size in SIZES {
        for place in PLACES {
            let mut w = Window::new(None, size);
            let mut f = First {
                place,
                save_waits: false,
                trouble: None,
                unread: false,
                keep: true,
                gone: false,
                lost: false,
                install: Install::No,
            };
            first(&mut w, &mut f, None);
            for said in [
                "TrackMania DS toolkit",
                "Add your game…",
                if size[0] < 560 {
                    "Your device then shows its files."
                } else {
                    "or drop the file anywhere"
                },
                "Keep my game, saves, drives and settings for next time",
                "Untick this on a shared computer.",
                "It usually ends in .nds",
            ] {
                let at = w.find(said);
                let at = at.unwrap_or_else(|| panic!("{size:?}: {said}\n{}", w.text));
                // In the middle, as far as a line of text can be.
                let middle = size[0] as f32 / 2.0;
                assert!(
                    (at.center().x - middle).abs() < 16.0,
                    "{size:?} {said}: {at:?}"
                );
            }
            assert_eq!(
                first(&mut w, &mut f, Some("Add your game…")),
                Some(Act::Add)
            );
            // The box can be unticked.
            first(
                &mut w,
                &mut f,
                Some("Keep my game, saves, drives and settings"),
            );
            assert!(!f.keep);
            // Only a browser clears anything by itself.
            let link = "Been here before, and your files are gone?";
            assert_eq!(w.find(link).is_some(), place == Place::Browser);
            if place == Place::Browser {
                first(&mut w, &mut f, Some(link));
                first(&mut w, &mut f, None);
                assert!(
                    w.find("Browsers sometimes clear what pages have stored.")
                        .is_some()
                );
            }
        }
    }
}

/// Somebody whose files are gone is told so, without having to ask.
#[test]
fn the_start_page_says_when_something_is_gone() {
    for size in SIZES {
        let mut w = Window::new(None, size);
        let mut f = First {
            place: Place::Browser,
            save_waits: false,
            trouble: None,
            unread: false,
            keep: true,
            gone: false,
            lost: true,
            install: Install::No,
        };
        first(&mut w, &mut f, None);
        assert!(w.text.contains(LOST) && !w.text.contains("Been here before"));
        assert!(
            w.text
                .contains("Browsers sometimes clear what pages have stored.")
        );
        assert!(w.find("Add your game…").is_some());
    }
}

/// Whoever has played in Safari looks here for what they had.
#[test]
fn the_start_page_on_a_home_screen_says_where_the_library_is() {
    for (install, says) in [(Install::OwnLibrary, true), (Install::ByHand, false)] {
        let mut w = Window::new(None, [390, 700]);
        let mut f = First {
            place: Place::Browser,
            save_waits: false,
            trouble: None,
            unread: false,
            keep: true,
            gone: false,
            lost: false,
            install,
        };
        first(&mut w, &mut f, None);
        assert_eq!(w.text.contains("has a library of its own"), says);
        assert!(w.find("Add your game…").is_some());
    }
}

/// A box that could not keep its promise is not there; the reason is.
#[test]
fn the_start_page_promises_nothing_without_storage() {
    for place in PLACES {
        for trouble in [Trouble::Refused, Trouble::Newer] {
            let mut w = Window::new(None, [390, 700]);
            let mut f = First {
                place,
                save_waits: true,
                trouble: Some(trouble),
                unread: false,
                keep: true,
                gone: false,
                lost: false,
                install: Install::No,
            };
            first(&mut w, &mut f, None);
            assert!(!w.text.contains("for next time") && !w.text.contains("Been here before"));
            assert!(w.text.contains(place.trouble(trouble)), "{}", w.text);
            assert!(w.find("Now add your game").is_some() && w.find("Add your game…").is_some());
        }
    }
}

/// Another window holds the library: somebody who has kept things is not treated as new.
#[test]
fn the_start_page_says_when_the_library_is_in_use() {
    let mut w = Window::new(None, [390, 700]);
    let mut f = First {
        place: Place::Browser,
        save_waits: false,
        trouble: None,
        unread: true,
        keep: true,
        gone: false,
        lost: false,
        install: Install::No,
    };
    first(&mut w, &mut f, None);
    assert!(
        w.text
            .contains("What you have stored can't be read just now")
            && !w.text.contains("for next time")
    );
    assert_eq!(
        first(&mut w, &mut f, Some("Try again")),
        Some(Act::TryAgain)
    );
}

#[test]
fn messages_about_saves() {
    let account = Place::Computer.saves(Saves::Kept, 1);
    assert!(account.ends_with("anyone who uses this computer account can see it."));
    for (how, n, said) in [
        (
            Saves::Kept,
            1,
            "Your save is open, and stored on this device. It holds player names; anyone who uses this browser can see it.",
        ),
        (
            Saves::Kept,
            3,
            "Your 3 saves are open, and stored on this device. They hold player names; anyone who uses this browser can see them.",
        ),
        (
            Saves::Open,
            1,
            "Your save is open until you close this tab.",
        ),
        (
            Saves::Open,
            2,
            "Your 2 saves are open until you close this tab.",
        ),
        (
            Saves::NotKept,
            1,
            "Your save is no longer stored. It is open until you close this tab.",
        ),
        (
            Saves::NotKept,
            2,
            "Your 2 saves are no longer stored. They are open until you close this tab.",
        ),
    ] {
        assert_eq!(Place::Browser.saves(how, n), said);
    }
}

/// Blocks made from the game's stay out unless somebody takes them along for themselves, and what nobody can say is said by name.
#[test]
fn blocks_of_the_game_stay_out_of_a_file() {
    let blocks = |of_the_game, unsure: &[&'static str]| BlocksToExport {
        count: of_the_game + unsure.len(),
        of_the_game,
        unsure: unsure.to_vec(),
        have_looks: false,
    };
    assert_eq!(blocks(0, &[]).after(false), "");
    assert_eq!(
        blocks(1, &[]).after(false),
        " 1 block is left out: something of the game is in it, and that must not be passed on."
    );
    assert_eq!(
        blocks(2, &["Dune", "Ramp"]).after(false),
        " 2 blocks are left out: something of the game is in them, and that must not be passed on. Nobody can say whether something of the game is in \"Dune\" and \"Ramp\". Look at them before you pass this file on."
    );
    assert_eq!(
        blocks(2, &[]).after(true),
        " Blocks with something of the game are in it: keep it for yourself."
    );
    let many = blocks(0, &["A", "B", "C", "D", "E", "F", "G"]).after(false);
    assert!(many.contains("\"D\", \"E\" and 2 more"), "{many}");
}
