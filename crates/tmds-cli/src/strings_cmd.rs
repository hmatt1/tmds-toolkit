//! `tmds strings get|list`: the game's texts by name, in one language.

use std::fmt::Write as _;

use tmds_core::strings::{self, Language, Part, TextTable, Tokens, latin1};
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn language(code: &str) -> Result<Language> {
    Language::from_code(code).ok_or_else(|| {
        let codes: Vec<&str> = Language::ALL.iter().map(|l| l.code()).collect();
        format!("unknown language {code:?} (one of {})", codes.join(", ")).into()
    })
}

pub fn part(name: &str) -> Result<Part> {
    Part::ALL
        .into_iter()
        .find(|p| p.folder().eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("unknown part {name:?} (common, frontend or backend)").into())
}

/// `strings/Main/tokens.dat` and all three parts of `language` (a viewer loads them all; each text belongs to one
/// part).
pub fn load(vfs: &Vfs<'_>, language: Language) -> Result<TextTable> {
    let path = strings::tokens_path();
    let tokens = Tokens::parse(&vfs.read_path(&path)?).map_err(|e| format!("{path}: {e}"))?;
    let mut table = TextTable::new(tokens);
    for p in Part::ALL {
        let path = strings::str_path(p, language);
        table
            .load_part(p, &vfs.read_path(&path)?)
            .map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(table)
}

/// Control characters escaped (one entry per line); other text as is.
fn one_line(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

pub fn get_text(table: &TextTable, name: &str) -> Result<String> {
    let id = table
        .tokens()
        .find_id(name.as_bytes())
        .ok_or_else(|| format!("no text named {name:?}"))?;
    Ok(format!("{}\n", latin1(table.text(id))))
}

pub fn list_text(table: &TextTable, only: Option<Part>) -> Result<String> {
    let mut o = String::new();
    writeln!(o, "{:>5}  {:<9} {:<40} text", "id", "part", "name")?;
    for (id, r) in table.tokens().records.iter().enumerate() {
        if only.is_some_and(|p| p != r.part) {
            continue;
        }
        writeln!(
            o,
            "{id:>5}  {:<9} {:<40} {}",
            r.part.folder(),
            latin1(&r.name),
            one_line(&latin1(table.text(id)))
        )?;
    }
    Ok(o)
}
