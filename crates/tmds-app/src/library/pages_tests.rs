//! The start page and the Library page by themselves, in both places and at every width: what is said, what is offered, and that every
//! button is within reach.

use super::*;
use crate::test_ui::Window;

const SIZES: [[u32; 2]; 3] = [[1280, 800], [390, 700], [320, 568]];
const PLACES: [Place; 2] = [Place::Browser, Place::Computer];

struct Case {
    place: Place,
    game: Option<GameState>,
    saves: usize,
    single: bool,
    others: usize,
    trouble: Option<Trouble>,
    promise: Option<Promise>,
    confirm: bool,
}

const FULL: Case = Case {
    place: Place::Browser,
    game: Some(GameState::Kept),
    saves: 2,
    single: true,
    others: 0,
    trouble: None,
    promise: None,
    confirm: false,
};

const NAMES: [&str; 3] = [
    "Summer",
    "My save",
    "A name as long as names may be, forty letters",
];

fn draw(c: &mut Case, clicked: &mut Option<Act>) -> impl FnMut(&mut egui::Ui) {
    let (place, game, saves, single, others) = (c.place, c.game, c.saves, c.single, c.others);
    let (trouble, promise) = (c.trouble, c.promise);
    let confirm = &mut c.confirm;
    move |ui: &mut egui::Ui| {
        let mut shown = Shown {
            place,
            game,
            saves: (0..saves)
                .map(|i| SaveRow {
                    id: i as u32 + 1,
                    name: NAMES[i % 3],
                    tracks: i,
                })
                .collect(),
            single: single.then_some(SingleRow {
                name: "car.nsbmd",
                what: "Model",
                len: 38_000,
            }),
            kept: if game == Some(GameState::Open) || game.is_none() {
                0
            } else {
                GAME_LEN
            } + 5_000 * others as u64,
            others,
            trouble,
            busy: false,
            promise,
            confirm,
        };
        if let Some(act) = library(ui, &mut shown) {
            *clicked = Some(act);
        }
    }
}

fn frames(w: &mut Window, c: &mut Case) {
    let mut none = None;
    let mut ui = draw(c, &mut none);
    for _ in 0..3 {
        w.frame(Vec::new(), &mut ui);
    }
}

fn click(w: &mut Window, c: &mut Case, text: &str) -> Option<Act> {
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

/// What is kept can be forgotten; what is only open can be closed. Saves and single files are not kept yet, so nothing says they
/// could be.
#[test]
fn each_thing_offers_what_can_be_done_with_it() {
    for place in PLACES {
        let mut w = Window::new(None, [1280, 1000]);
        let mut c = Case { place, ..FULL };
        frames(&mut w, &mut c);
        assert_eq!([how_many(&w, "Forget"), how_many(&w, "Close")], [1, 3]);
        assert_eq!(how_many(&w, "Keep it"), 0, "{}", w.text);
        for said in [
            "32 MB · kept",
            "0 tracks · only open now",
            "1 track · only open now",
        ] {
            assert!(w.find(said).is_some(), "{said}\n{}", w.text);
        }
        assert!(w.find("Model · 38 KB · only open now").is_some());
        assert_eq!(click(&mut w, &mut c, "Forget"), Some(Act::ForgetGame));
        assert_eq!(click(&mut w, &mut c, "Show tracks"), Some(Act::ShowGame));
        assert_eq!(click(&mut w, &mut c, "Open"), Some(Act::ShowSingle));
        assert_eq!(click(&mut w, &mut c, "Close"), Some(Act::CloseSave(1)));
        assert_eq!(click(&mut w, &mut c, "Add a file…"), Some(Act::Add));

        // The game is only open: it can be kept, and closed, not forgotten.
        c.game = Some(GameState::Open);
        frames(&mut w, &mut c);
        assert_eq!([how_many(&w, "Forget"), how_many(&w, "Close")], [0, 4]);
        assert_eq!(how_many(&w, "Keep it"), 1);
        assert!(w.find("Nothing is kept").is_some() && w.find("Forget everything").is_none());
        assert_eq!(click(&mut w, &mut c, "Keep it"), Some(Act::KeepGame));
        assert_eq!(click(&mut w, &mut c, "Close"), Some(Act::CloseGame));

        // Damaged: it cannot be shown, nor can the tracks that need it.
        c.game = Some(GameState::Damaged);
        frames(&mut w, &mut c);
        assert!(w.find("damaged while it was kept").is_some());
        assert_eq!(
            [how_many(&w, "Forget"), how_many(&w, "Show tracks")],
            [1, 0]
        );

        c.game = None;
        frames(&mut w, &mut c);
        assert!(w.find("Not here yet.").is_some());
        assert_eq!(
            [how_many(&w, "Forget"), how_many(&w, "Show tracks")],
            [0, 0]
        );
    }
}

/// Without storage nothing is called kept, and nothing is there to be forgotten.
#[test]
fn without_storage_everything_is_only_open() {
    for place in PLACES {
        for trouble in [Trouble::Refused, Trouble::Newer, Trouble::Busy] {
            let mut w = Window::new(None, [1280, 1000]);
            let mut c = Case {
                place,
                game: Some(GameState::Open),
                trouble: Some(trouble),
                ..FULL
            };
            frames(&mut w, &mut c);
            assert_eq!(how_many(&w, "Close"), 4);
            for never in [
                "Forget",
                "Keep it",
                "kept in",
                "kept on",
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

#[test]
fn everything_is_forgotten_only_after_a_question() {
    let mut w = Window::new(None, [1280, 1000]);
    for (game, others, asks) in [
        (
            Some(GameState::Kept),
            0,
            "Forget the game, and close everything?",
        ),
        (
            Some(GameState::Damaged),
            2,
            "Forget the game and 2 other things, and close everything?",
        ),
        (None, 1, "Forget 1 thing, and close everything?"),
    ] {
        let mut c = Case {
            game,
            others,
            ..FULL
        };
        frames(&mut w, &mut c);
        assert_eq!(click(&mut w, &mut c, "Forget everything…"), None);
        frames(&mut w, &mut c);
        assert!(w.find(asks).is_some(), "{}", w.text);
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

#[test]
fn it_is_said_where_the_files_are() {
    for place in PLACES {
        let mut w = Window::new(None, [1280, 1200]);
        let mut c = Case { place, ..FULL };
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
        ] {
            assert_eq!(w.text.contains(said), browser, "{said}");
        }
        // Not there yet.
        assert!(!w.text.contains("export"));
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
                place,
                saves: 3,
                confirm: true,
                ..FULL
            };
            // As high as it needs: what is outside at the sides is not seen all the same.
            let mut w = Window::new(None, [size[0], 1400]);
            frames(&mut w, &mut c);
            let all = [
                ("Show tracks", 4),
                ("Forget", 1),
                ("Close", 4),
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

// --- the start page -----------------------------------------------------------------------------------------

struct First {
    place: Place,
    save_waits: bool,
    trouble: Option<Trouble>,
    keep: bool,
    gone: bool,
}

fn first(w: &mut Window, f: &mut First, text: Option<&str>) -> Option<Act> {
    let mut act = None;
    let mut ui = |ui: &mut egui::Ui| {
        let mut s = Start {
            place: f.place,
            save_waits: f.save_waits,
            trouble: f.trouble,
            busy: false,
            keep: &mut f.keep,
            gone: &mut f.gone,
        };
        act = act.or(start(ui, &mut s));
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
                keep: true,
                gone: false,
            };
            first(&mut w, &mut f, None);
            for said in [
                "TrackMania DS toolkit",
                "Add your game…",
                "or drop the file anywhere",
                "Keep it on this device for next time",
                "It usually ends in .nds",
            ] {
                let at = w.find(said);
                let at = at.unwrap_or_else(|| panic!("{size:?}: {said}\n{}", w.text));
                // In the middle, as far as a line of text can be.
                let middle = size[0] as f32 / 2.0;
                assert!(
                    (at.center().x - middle).abs() < 12.0,
                    "{size:?} {said}: {at:?}"
                );
            }
            assert_eq!(
                first(&mut w, &mut f, Some("Add your game…")),
                Some(Act::Add)
            );
            // The box can be unticked.
            first(&mut w, &mut f, Some("Keep it on this device"));
            assert!(!f.keep);
            // Only a browser clears anything by itself.
            let link = "Been here before, and your files are gone?";
            assert_eq!(w.find(link).is_some(), place == Place::Browser);
            if place == Place::Browser {
                first(&mut w, &mut f, Some(link));
                first(&mut w, &mut f, None);
                assert!(
                    w.find("Browsers sometimes clear what pages have kept.")
                        .is_some()
                );
            }
        }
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
                keep: true,
                gone: false,
            };
            first(&mut w, &mut f, None);
            assert!(!w.text.contains("for next time") && !w.text.contains("Been here before"));
            assert!(w.text.contains(place.trouble(trouble)), "{}", w.text);
            assert!(w.find("Now add your game").is_some() && w.find("Add your game…").is_some());
        }
    }
}
