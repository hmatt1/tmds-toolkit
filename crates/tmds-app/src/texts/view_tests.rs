//! The Texts view without a ROM: its real UI, search and errors on made-up files. `rom_tests` runs it over the real ones.

use std::rc::Rc;
use std::time::Duration;

use eframe::egui;
use tmds_core::strings::{BUCKETS, FOLDER, Language, Part, name_hash, str_path, tokens_path};

use super::{State, TextsView, fold, has_placeholder};
use crate::data_source::DataSource;
use crate::test_ui::{Files, Window};
use crate::viewers::Panels;
use crate::viewers::SourceView;

/// A name, its part, and its text in a language.
type Made<'a> = (&'a str, Part, &'a dyn Fn(Language) -> String);

/// `tokens.dat` and the 18 text files for these texts.
fn files(texts: &[Made<'_>]) -> Vec<(String, Vec<u8>)> {
    // The game stores the names by the hash of the name.
    let mut sorted: Vec<&Made<'_>> = texts.iter().collect();
    sorted.sort_by_key(|t| name_hash(t.0.as_bytes()));
    let mut buckets = [0u16; BUCKETS];
    let mut blob = Vec::new();
    for (name, part, _) in &sorted {
        blob.push(part.number());
        blob.extend(name.bytes());
        blob.push(0);
        buckets[usize::from(name_hash(name.as_bytes()))] += name.len() as u16 + 2;
    }
    let mut tokens = Vec::new();
    for part in Part::ALL {
        let count = sorted.iter().filter(|t| t.1 == part).count() as u16;
        tokens.extend(count.to_le_bytes());
        tokens.extend(0x1_0000u32.to_le_bytes());
    }
    tokens.extend(buckets.iter().flat_map(|b| b.to_le_bytes()));
    tokens.extend(blob);
    let mut out = vec![(format!("vfs/{}", tokens_path()), tokens)];
    for part in Part::ALL {
        for language in Language::ALL {
            let mut file = Vec::new();
            for (_, _, text) in sorted.iter().filter(|t| t.1 == part) {
                let text: Vec<u8> = text(language).chars().map(|c| c as u8).collect();
                file.extend((text.len() as u16).to_le_bytes());
                file.extend(text);
            }
            out.push((format!("vfs/{}", str_path(part, language)), file));
        }
    }
    out
}

fn view_of(files: &[(String, Vec<u8>)]) -> TextsView {
    let files = files.iter().map(|(p, b)| (p.as_str(), b.clone()));
    let source: Rc<dyn DataSource> = Rc::new(Files::new(files.collect()));
    TextsView::new(source)
}

fn made() -> Vec<(String, Vec<u8>)> {
    let start = |l| {
        match l {
            Language::Fr => "Démarrer",
            Language::De => "Los geht's",
            Language::Es => "¡Salir a la calle!",
            Language::It => "Partenza",
            _ => "Start",
        }
        .to_owned()
    };
    let laps = |l: Language| format!("%d laps {}", l.code());
    let quit = |l: Language| format!("Quit {}", l.code());
    let mut all: Vec<Made<'_>> = vec![
        ("startbutton", Part::FrontEnd, &start),
        ("lapcount", Part::BackEnd, &laps),
    ];
    let names: Vec<String> = (0..300).map(|i| format!("quit{i}")).collect();
    all.extend(names.iter().map(|n| (n.as_str(), Part::Common, &quit as _)));
    // Two of one name.
    all.push(("lapcount", Part::BackEnd, &quit));
    files(&all)
}

fn frame(w: &mut Window, v: &mut TextsView, events: Vec<egui::Event>) -> Duration {
    w.frame(events, |ui| v.ui(ui))
}

fn settle(w: &mut Window, v: &mut TextsView) {
    for i in 0.. {
        if frame(w, v, Vec::new()) == Duration::MAX && i > 1 {
            break;
        }
        assert!(i < 100, "never calm");
    }
}

fn click(w: &mut Window, v: &mut TextsView, text: &str) {
    let pos = w.middle_of(text);
    let pos = pos.unwrap_or_else(|| panic!("no {text}: {}", w.text));
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(w, v, vec![egui::Event::PointerMoved(pos)]);
    frame(w, v, vec![button(true)]);
    frame(w, v, vec![button(false)]);
    frame(w, v, Vec::new());
}

fn found(v: &TextsView) -> Vec<&str> {
    let State::Ready(d) = &v.state else {
        panic!("not read")
    };
    v.found.iter().map(|i| d.rows[*i].name.as_str()).collect()
}

/// Words are found in every language, with or without accents and capitals, and in the names.
#[test]
fn the_search_looks_everywhere() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view_of(&made());
    settle(&mut w, &mut v);
    assert!(w.text.contains("303 of 303 texts"), "{}", w.text);
    assert!(found(&v).is_sorted(), "by name");
    for (words, names) in [
        ("demarrer", vec!["startbutton"]),
        ("DÉMARRER ", vec!["startbutton"]),
        ("¡salir a la", vec!["startbutton"]),
        ("partenza", vec!["startbutton"]),
        ("StartBut", vec!["startbutton"]),
        ("laps de", vec!["lapcount"]),
        ("nowhere", vec![]),
    ] {
        v.search = words.into();
        settle(&mut w, &mut v);
        assert_eq!(found(&v), names, "{words}");
        assert!(w.text.contains(&format!("{} of 303 texts", names.len())));
    }
    v.search.clear();
    settle(&mut w, &mut v);
    assert_eq!(v.found.len(), 303);
}

#[test]
fn folding() {
    assert_eq!(fold("ÀÉÎÕÜ Çñß"), "aeiou cnss");
    assert_eq!(fold("abc 12 ¿?"), "abc 12 ¿?");
    // As typed on a phone, and with the accents after their letters, as some systems have them.
    assert_eq!(fold("Los geht\u{2019}s \u{2018}x\u{2BC}"), "los geht's 'x'");
    assert_eq!(fold("De\u{301}marrer n\u{303}"), "demarrer n");
    assert_eq!(fold("\u{300}\u{36F}"), "");
}

/// Only what the game fills in is called a placeholder.
#[test]
fn placeholders() {
    for t in [
        "%d laps",
        "Lap %d/%d",
        "%s wins!",
        "Win %u gold",
        "%02d:%02d",
        "100% %d",
    ] {
        assert!(has_placeholder(t), "{t}");
    }
    for t in ["", "100%", "100 % sure", "50% des", "%", "%%", "% d", "5%!"] {
        assert!(!has_placeholder(t), "{t}");
    }
}

/// More columns than room: the titles stay with their columns, and the bar for up and down is in view. Other words start at the
/// top of what they find.
#[test]
fn a_wide_table_in_a_small_window() {
    let mut w = Window::new(None, [788, 700]);
    let mut v = view_of(&made());
    v.columns = Some([true; 6]);
    v.panels = Some(Panels {
        list: false,
        info: false,
    });
    settle(&mut w, &mut v);
    // To the right end.
    let over = w.find("Quit us").expect("a text").center();
    frame(&mut w, &mut v, vec![egui::Event::PointerMoved(over)]);
    let wheel = |x| egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(x, 0.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut w, &mut v, vec![wheel(-4000.0)]);
    settle(&mut w, &mut v);
    let titles = w.places.iter().filter(|(t, _)| t == "English (UK)");
    // The lowest of that name; above it is the button.
    let title = titles
        .map(|t| t.1)
        .max_by(|a, b| a.top().total_cmp(&b.top()));
    let text = w.find("Quit gb").expect("the last column");
    assert!((title.expect("a title").left() - text.left()).abs() < 1.0);

    // Dragging the bar at the right edge, back at the left end: the columns there are not the last ones.
    frame(&mut w, &mut v, vec![wheel(4000.0)]);
    settle(&mut w, &mut v);
    assert!(w.find("Quit us").is_some() && w.find("Quit gb").is_none());
    let edge = egui::pos2(788.0 - 12.0, 0.0);
    let bar = |y: f32| egui::pos2(edge.x, y);
    let button = |y, pressed| egui::Event::PointerButton {
        pos: bar(y),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let top = text.top() + 10.0;
    assert_eq!(v.seen.1.start, 0);
    frame(&mut w, &mut v, vec![egui::Event::PointerMoved(bar(top))]);
    frame(
        &mut w,
        &mut v,
        vec![egui::Event::PointerMoved(bar(top + 1.0))],
    );
    frame(&mut w, &mut v, vec![button(top, true)]);
    frame(
        &mut w,
        &mut v,
        vec![egui::Event::PointerMoved(bar(top + 200.0))],
    );
    frame(&mut w, &mut v, vec![button(top + 200.0, false)]);
    settle(&mut w, &mut v);
    assert!(v.seen.1.start > 50, "scrolled by the bar: {:?}", v.seen);

    v.search = "quit".into();
    settle(&mut w, &mut v);
    assert_eq!((v.seen.1.start, v.found.len()), (0, 301), "at the top");
}

/// The search does nothing while its words stay the same, and only rows in view are drawn.
#[test]
fn nothing_is_done_twice() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view_of(&made());
    v.search = "quit".into();
    settle(&mut w, &mut v);
    // `lapcount`'s namesake says "Quit", too.
    assert_eq!(v.found.len(), 301);
    let drawn = w.text.matches("Quit us").count();
    assert!((10..60).contains(&drawn), "{drawn} rows drawn");
    // If it searched again, it would find them again.
    v.found.clear();
    settle(&mut w, &mut v);
    assert!(v.found.is_empty());
    v.search.push('1');
    settle(&mut w, &mut v);
    assert_eq!(v.found.len(), 1 + 10 + 100, "quit1, quit1x, quit1xx");
}

/// A click shows a text in all languages; each can be copied.
#[test]
fn choosing_and_copying() {
    let mut w = Window::new(None, [1280, 900]);
    let mut v = view_of(&made());
    v.search = "start".into();
    settle(&mut w, &mut v);
    assert!(w.text.contains("Choose a text to see it"));
    click(&mut w, &mut v, "startbutton");
    for said in [
        "Loaded with the menus' texts.",
        "Not every text is shown in the game.",
        "Los geht's",
        "Partenza",
        "¡Salir a la calle!",
    ] {
        assert!(w.text.contains(said), "{said}: {}", w.text);
    }
    assert!(!w.text.contains("begins with %"));
    // German, Italian and British English.
    let note = "This version of the game does not offer this language.";
    assert_eq!(w.text.matches(note).count(), 3);
    click(&mut w, &mut v, "Copy name");
    assert_eq!(w.copied.as_deref(), Some("startbutton"));
    assert!(w.text.contains("Copied: the name."), "{}", w.text);
    click(&mut w, &mut v, "Copy");
    assert_eq!(w.copied.as_deref(), Some("Start"), "the first language");
    assert!(w.text.contains("Copied: English (US)."));
    click(&mut w, &mut v, "Copy all languages");
    let all = w.copied.clone().expect("copied");
    assert_eq!(all.lines().count(), 6);
    assert!(all.contains("French: Démarrer\n"), "{all}");

    // Another one: nothing copied yet, and what its % means.
    v.select("lapcount").expect("by name");
    settle(&mut w, &mut v);
    assert!(!w.text.contains("Copied"), "{}", w.text);
    assert!(w.text.contains("%d laps us") && w.text.contains("begins with %"));
    assert!(!w.text.contains("never seen"), "the first of the name");
    // The second of the same name is never found by the game.
    let State::Ready(d) = &v.state else {
        panic!("read")
    };
    let second = d.rows.iter().position(|r| r.hidden).expect("a second");
    assert_eq!(d.rows[second].name, "lapcount");
    assert_eq!(d.rows.iter().filter(|r| r.hidden).count(), 1);
    v.choose(second);
    settle(&mut w, &mut v);
    assert!(w.text.contains("this one is never seen"), "{}", w.text);
}

#[test]
fn selecting_from_the_command_line() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view_of(&made());
    // Far down the list: it is scrolled to.
    v.select("QUIT250").expect("by name, in any case");
    settle(&mut w, &mut v);
    assert_eq!(v.row().map(|r| r.name.as_str()), Some("quit250"));
    assert_eq!(w.text.matches("quit250").count(), 2, "in the list, too");
    // A word finds the first text with it.
    v.select("los geht").expect("by a word");
    settle(&mut w, &mut v);
    assert_eq!(v.row().map(|r| r.name.as_str()), Some("startbutton"));
    assert_eq!(found(&v), ["startbutton"]);
    for bad in ["nowhere", "", "  "] {
        assert!(v.select(bad).is_err(), "{bad:?}");
        assert!(v.search.is_empty());
    }
}

/// Columns: as many as fit, then as the user likes.
#[test]
fn languages_are_shown_side_by_side() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view_of(&made());
    settle(&mut w, &mut v);
    v.search = "start".into();
    settle(&mut w, &mut v);
    assert_eq!(v.columns, Some([true, true, true, true, false, false]));
    assert!(w.text.contains("Los geht's") && !w.text.contains("Partenza"));
    click(&mut w, &mut v, "Italian");
    assert!(w.text.contains("Partenza"), "{}", w.text);
    v.columns = Some([false; 6]);
    settle(&mut w, &mut v);
    assert!(w.text.contains("startbutton") && !w.text.contains("Partenza"));
}

/// In small windows the details and the table have the room in turns, as `Window::check_side_panels` asks of the views with a
/// list beside the picture; this one's list is the view itself.
#[test]
fn the_details_in_a_small_window() {
    let mut w = Window::new(None, [390, 700]);
    let mut v = view_of(&made());
    let there = |w: &Window| ["Choose a text", "303 of 303 texts"].map(|t| w.find(t).is_some());
    for (size, alone) in [([390, 700], true), ([788, 851], false)] {
        w.size = size;
        for (list, info) in [(false, false), (true, false), (false, true), (true, true)] {
            v.panels = Some(Panels { list, info });
            settle(&mut w, &mut v);
            assert!(w.find("List").is_none(), "nothing to open");
            assert_eq!(there(&w), [info, !(alone && info)], "{size:?} {info}");
            for _ in 0..2 {
                w.click("Details", |ui| v.ui(ui));
                settle(&mut w, &mut v);
                let info = v.panels.expect("set").info;
                assert_eq!(there(&w), [info, !(alone && info)], "{size:?}");
            }
            assert_eq!(v.panels.map(|p| p.info), Some(info), "opened and closed");
        }
    }
    w.size = [1280, 800];
    settle(&mut w, &mut v);
    v.panels = Some(Panels {
        list: false,
        info: true,
    });
    settle(&mut w, &mut v);
    assert_eq!(there(&w), [true; 2]);
    assert!(w.find("List").is_none() && w.find("Details").is_some());
}

/// On a phone: the name and one or two languages below each other, nothing outside the window, and there and back.
#[test]
fn a_phone_shows_two_languages() {
    let mut w = Window::new(None, [390, 700]);
    let mut v = view_of(&made());
    settle(&mut w, &mut v);
    assert_eq!(v.columns, None, "chosen when there is a table");
    v.search = "start".into();
    settle(&mut w, &mut v);
    let y = |w: &Window, t: &str| w.find(t).unwrap_or_else(|| panic!("{t}: {}", w.text)).min.y;
    let lines = ["startbutton", "Start", "Démarrer"].map(|t| w.middle_of(t).expect(t).y);
    assert!(lines.is_sorted() && lines[2] - lines[0] < 60.0, "{lines:?}");
    assert!(!w.text.contains("Los geht's"));
    v.pair = (3, None);
    settle(&mut w, &mut v);
    assert!(y(&w, "Los geht's") > y(&w, "startbutton") && !w.text.contains("Démarrer"));
    // Twice the same is shown once.
    v.pair = (3, Some(3));
    settle(&mut w, &mut v);
    assert_eq!(w.text.matches("Los geht's").count(), 1);

    // A click shows the text in all languages; from there one gets back, to the same place.
    v.search = "quit".into();
    v.select("quit250").expect("by name");
    settle(&mut w, &mut v);
    let before = y(&w, "quit250");
    w.click("quit250", |ui| v.ui(ui));
    settle(&mut w, &mut v);
    assert!(w.find("English (UK)").is_some(), "{}", w.text);
    assert!(w.find("303 of 303").is_none());
    w.click("Back to all texts", |ui| v.ui(ui));
    settle(&mut w, &mut v);
    assert_eq!(y(&w, "quit250"), before);
    // Rows of one language are lower, but the chosen one stays in view; without one, the first in view does.
    v.pair = (0, None);
    settle(&mut w, &mut v);
    y(&w, "quit250");
    v.selected = Some(0);
    let first = |v: &TextsView| v.seen.1.start;
    let before = first(&v);
    assert!(before > 100, "scrolled down");
    v.pair = (0, Some(2));
    settle(&mut w, &mut v);
    assert_eq!(first(&v), before);
    // Turned sideways it has a table, with as many languages as fit.
    w.size = [844, 390];
    settle(&mut w, &mut v);
    assert_eq!(v.columns, Some([true, true, true, false, false, false]));
}

/// One broken language is left out and said; without the names there is nothing.
#[test]
fn broken_files_are_said() {
    let path = format!("vfs/{FOLDER}/FrontEnd/fr.str");
    let mut all = made();
    let french = all.iter_mut().find(|f| f.0 == path).expect("French");
    french.1.push(0);
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view_of(&all);
    settle(&mut w, &mut v);
    assert!(
        w.text.contains("The texts in French cannot be read."),
        "{}",
        w.text
    );
    v.search = "partenza".into();
    settle(&mut w, &mut v);
    assert_eq!(found(&v), ["startbutton"], "the others stay");
    v.search = "demarrer".into();
    settle(&mut w, &mut v);
    assert!(v.found.is_empty());

    // The first language is the broken one.
    let mut all = made();
    for f in &mut all {
        if f.0.ends_with("/us.str") {
            f.1.clear();
        }
    }
    let mut v = view_of(&all);
    settle(&mut w, &mut v);
    assert!(w.text.contains("The texts in English (US) cannot be read."));
    assert!(w.text.contains("303 of 303 texts"), "{}", w.text);

    for all in [
        Vec::new(),
        vec![(format!("vfs/{FOLDER}/tokens.dat"), vec![1; 40])],
    ] {
        let mut v = view_of(&all);
        settle(&mut w, &mut v);
        assert!(w.text.contains("The texts cannot be read: "), "{}", w.text);
        assert!(v.select("startbutton").is_err());
    }
    // The names without a single language.
    let mut v = view_of(&made()[..1]);
    settle(&mut w, &mut v);
    assert!(w.text.contains("The texts cannot be read: "), "{}", w.text);
}
