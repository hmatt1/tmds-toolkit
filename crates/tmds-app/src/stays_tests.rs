//! Whoever adds a choice decides whether it stays: these fail until that is done.

use std::path::Path;

/// How an egui widget or one of ours is written by which somebody chooses something.
const CHOICES: [&str; 16] = [
    ".checkbox(",
    ".checkbox_with(",
    ".checkbox_here(",
    "Checkbox::new(",
    ".selectable_value(",
    ".selectable_label(",
    "Button::selectable(",
    ".toggle_value(",
    ".radio",
    "Slider::new(",
    ".slider(",
    "DragValue::new(",
    ".choice(",
    ".choice_here(",
    ".switch(",
    "ComboBox::from",
];

/// How many of them there are in each file, all of them decided on: `docs/studio/library.md` 7.6 says which stay, and why the others don't.
const DECIDED: [(&str, usize); 37] = [
    ("blocks/mod.rs", 23),
    ("cars/mod.rs", 10),
    ("files.rs", 4),
    ("library/give.rs", 5),
    ("library/into_game/page.rs", 3),
    ("library/pages.rs", 5),
    ("model_view/glb_view.rs", 2),
    ("model_view/mod.rs", 11),
    ("model_view/save_card.rs", 5),
    ("pictures/mod.rs", 15),
    ("places.rs", 4),
    ("programs.rs", 1),
    ("sounds/mod.rs", 3),
    ("sounds/panel.rs", 7),
    ("texts/mod.rs", 6),
    ("tracks/build/bars.rs", 1),
    ("tracks/build/list.rs", 2),
    ("tracks/build/mod.rs", 1),
    ("tracks/build/place.rs", 2),
    ("tracks/build/solving.rs", 1),
    ("tracks/camera_menu.rs", 2),
    ("tracks/crowd_rows.rs", 7),
    ("tracks/drive.rs", 9),
    ("tracks/editor/mod.rs", 4),
    ("tracks/film_card.rs", 9),
    ("tracks/ghost_bar.rs", 3),
    ("tracks/ghost_lines/panel.rs", 15),
    ("tracks/ghost_list.rs", 14),
    ("tracks/ghost_ui.rs", 6),
    ("tracks/mod.rs", 16),
    ("tracks/on_phone.rs", 1),
    ("tracks/physics/panel.rs", 2),
    ("tracks/pick.rs", 1),
    ("tracks/settings.rs", 3),
    ("tracks/shape/bars.rs", 3),
    ("viewers/mod.rs", 2),
    ("viewers/nations.rs", 1),
];

const HOW: &str = "Decide whether it stays: if so, it needs one line in the view's `choices` (or in tmds_session::choices) and a row in the table of \
                   docs/studio/library.md 7.6; if not, a row that says why. Then put the new number into DECIDED.";

fn files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("the source").flatten() {
        let path = e.path();
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_choice_is_decided_on() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    files(&src, &mut all);
    let mut found = Vec::new();
    for path in all {
        let name = path.strip_prefix(&src).expect("in it").to_string_lossy();
        let name = name.replace('\\', "/");
        let is_test = name.contains("tests") || name.ends_with("renders.rs");
        // Where our own widgets are made, nobody chooses anything yet.
        if is_test || name == "widgets.rs" || name == "test_ui.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("reads");
        let text = text.split("\nmod tests {").next().unwrap_or_default();
        let lines = text.lines().filter(|l| !l.trim_start().starts_with("//"));
        // rustfmt breaks a long call before its name, never within.
        let n: usize = lines
            .map(|l| CHOICES.iter().map(|c| l.matches(c).count()).sum::<usize>())
            .sum();
        if n > 0 {
            found.push((name, n));
        }
    }
    found.sort();
    let decided = DECIDED.map(|(f, n)| (f.to_owned(), n));
    assert_eq!(found, decided, "\n{HOW}\n");
}

/// The table in the document names every choice that stays, by the name it is stored under.
#[test]
fn the_table_names_what_the_session_stores() {
    let table = table();
    for name in tmds_session::choices::names() {
        assert!(is_named(&table, &name), "{name} is not in the table. {HOW}");
    }
}

pub fn table() -> String {
    let doc = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/studio/library.md");
    let doc = std::fs::read_to_string(doc).expect("the document");
    let from = doc.find("### 7.6").expect("the chapter about what stays");
    let rest = &doc[from + 5..];
    rest[..rest
        .find("\n### ")
        .or(rest.find("\n## "))
        .unwrap_or(rest.len())]
        .to_owned()
}

/// By its whole name, or as `keys.*` with all that begin so.
pub fn is_named(table: &str, name: &str) -> bool {
    let group = name
        .rsplit_once('.')
        .map(|(group, _)| format!("`{group}.*`"));
    let top = name.split('.').next().map(|group| format!("`{group}.*`"));
    let own = format!("`{name}`");
    let begins = name.char_indices().filter(|(_, c)| *c == '_');
    let mut begins = begins.map(|(i, _)| format!("`{}_*`", &name[..i]));
    [Some(own), group, top]
        .into_iter()
        .flatten()
        .any(|n| table.contains(&n))
        || begins.any(|n| table.contains(&n))
}
