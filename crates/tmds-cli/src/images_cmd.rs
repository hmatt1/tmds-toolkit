//! `tmds images list|export`: menu backgrounds, sprites, fonts and icons (`docs/formats/graphics-2d.md`).

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;

use tmds_core::graphics2d::{
    Artwork, FileMatch, FileRef, Image, ImageEntry, ImageKind, PaletteSource, Store, images,
    load_palette, palettes,
};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// ---- JSON pieces, also for `tmds sounds`: each returns a complete value. ----

/// A string. Every one printed is plain text of this tool or a name of printable ASCII.
pub fn quoted(s: &str) -> String {
    format!("{s:?}")
}

pub fn array(items: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = items.into_iter().collect();
    format!("[{}]", v.join(", "))
}

pub fn object(fields: &[(&str, String)]) -> String {
    let v: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    format!("{{{}}}", v.join(", "))
}

pub fn or_null(v: Option<String>) -> String {
    v.unwrap_or_else(|| "null".to_owned())
}

// ---- list ----

/// A picture and what its files say about its size.
pub struct Listed {
    entry: ImageEntry,
    depth_bits: u8,
    /// Of a screen or the icon.
    size: Option<(u32, u32)>,
    cells: usize,
}

impl Listed {
    fn new(entry: ImageEntry, art: &Artwork) -> Self {
        let tiles = match art {
            Artwork::Screen { screen, .. } => Some((screen.width(), screen.height())),
            Artwork::Tiles { chars } => chars.size_tiles(),
            Artwork::Sprites { .. } => None,
        };
        Self {
            entry,
            depth_bits: art.depth().bits(),
            size: tiles.map(|(w, h)| (u32::from(w) * 8, u32::from(h) * 8)),
            cells: art.cell_count(),
        }
    }
}

/// Every picture, its files decoded.
pub fn load_all(rom: &Rom<'_>, vfs: &Vfs<'_>) -> Result<Vec<Listed>> {
    images()
        .into_iter()
        .map(|e| {
            let art = e.load(rom, vfs)?;
            Ok(Listed::new(e, &art))
        })
        .collect()
}

pub fn list_text(all: &[Listed]) -> String {
    let mut o = String::new();
    let mut group = None;
    for l in all {
        let e = &l.entry;
        if group != Some(e.group) {
            if group.is_some() {
                o.push('\n');
            }
            let _ = writeln!(
                o,
                "{}\n  {:<46} {:<42} {:<10} {:<20} use",
                e.group.label(),
                "name",
                "title",
                "size",
                "match"
            );
            group = Some(e.group);
        }
        let size = match l.size {
            Some((w, h)) => format!("{w} x {h}"),
            None => format!("{} cells", l.cells),
        };
        let _ = writeln!(
            o,
            "  {:<46} {:<42} {size:<10} {:<20} {}",
            e.name,
            e.title,
            e.certainty().label(),
            e.usage.label()
        );
    }
    o
}

/// The path as `tmds vfs` and `tmds rom ls` know it, and which of the two.
fn file_fields(f: &FileRef) -> [(&'static str, String); 2] {
    let store = match f.store {
        Store::Vfs => "vfs",
        Store::NitroFs => "rom",
    };
    [("store", quoted(store)), ("path", quoted(&f.path))]
}

fn match_json(m: &FileMatch) -> String {
    let mut v = file_fields(&m.file).to_vec();
    v.push(("certainty", quoted(m.certainty.label())));
    v.push(("reason", quoted(m.reason)));
    object(&v)
}

/// `tmds images list --json`: an array with one object per picture. Sizes are in pixels.
pub fn list_json(all: &[Listed]) -> String {
    let one = |l: &Listed| {
        let e = &l.entry;
        let palettes = e.palettes.iter().map(|p| {
            let mut v = match &p.source {
                PaletteSource::File(f) => file_fields(f).to_vec(),
                PaletteSource::Grey => {
                    vec![("store", or_null(None)), ("path", or_null(None))]
                }
            };
            v.push(("title", quoted(p.title)));
            v.push(("certainty", quoted(p.certainty.label())));
            v.push(("reason", quoted(p.reason)));
            object(&v)
        });
        object(&[
            ("name", quoted(e.name)),
            ("title", quoted(e.title)),
            ("group", quoted(e.group.label())),
            ("kind", quoted(e.kind.label())),
            ("shown_by_the_game", e.usage.is_shown().to_string()),
            ("usage", quoted(e.usage.label())),
            ("certainty", quoted(e.certainty().label())),
            ("width_px", or_null(l.size.map(|s| s.0.to_string()))),
            ("height_px", or_null(l.size.map(|s| s.1.to_string()))),
            ("cells", l.cells.to_string()),
            ("bits_per_pixel", l.depth_bits.to_string()),
            ("tiles", match_json(&e.tiles)),
            (
                "arrangement",
                or_null(e.arrangement.as_ref().map(match_json)),
            ),
            ("palettes", array(palettes)),
            ("menus", array(e.menus().map(quoted))),
        ])
    };
    let v: Vec<String> = all.iter().map(one).collect();
    format!("[{}]\n", v.join(",\n "))
}

// ---- export ----

/// The pictures with these names (letters in any case), each once, or all.
pub fn select(names: &[String]) -> Result<Vec<ImageEntry>> {
    let all = images();
    if names.is_empty() {
        return Ok(all);
    }
    let mut found: Vec<ImageEntry> = Vec::new();
    for n in names {
        let e = all.iter().find(|e| e.name.eq_ignore_ascii_case(n));
        let e = e.ok_or_else(|| format!("no image {n:?} (`tmds images list` shows the names)"))?;
        if !found.iter().any(|f| f.name == e.name) {
            found.push(e.clone());
        }
    }
    Ok(found)
}

/// The palette of this name, e.g. `FE/Cell/FrontEnd`, or `grey`.
pub fn palette(name: &str) -> Result<PaletteSource> {
    if name.eq_ignore_ascii_case("grey") {
        return Ok(PaletteSource::Grey);
    }
    let short = |f: &FileRef| {
        let name = f.path.split_once("/common/").map_or(&*f.path, |p| p.1);
        let name = name.strip_suffix(".nclr").unwrap_or(name);
        name.to_owned()
    };
    let all = palettes();
    match all
        .iter()
        .find(|p| short(&p.file).eq_ignore_ascii_case(name))
    {
        Some(p) => Ok(PaletteSource::File(p.file.clone())),
        None => {
            let shared = all.iter().filter(|p| p.shared).map(|p| short(&p.file));
            let shared: Vec<String> = shared.collect();
            Err(format!(
                "no palette {name:?}. Shared ones: {}; others have the name of their screen; or grey",
                shared.join(", ")
            )
            .into())
        }
    }
}

/// How to write the pictures.
#[derive(Default)]
pub struct ExportOptions {
    /// Instead of each picture's first.
    pub palette: Option<PaletteSource>,
    /// One file per cell instead of a sheet.
    pub cells: bool,
}

/// What [`export`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Exported {
    pub files: usize,
    /// Cells with nothing to see, which get no file.
    pub blank_cells: usize,
}

/// The file names given out in one export.
#[derive(Default)]
pub struct FileNames {
    /// In lower case, since some file systems do not tell the cases apart.
    used: HashSet<String>,
}

impl FileNames {
    /// A file name from a picture's or a sound's: letters, digits and `_` only. When two names come out the same, the
    /// later one gets a number, so that no file of an export overwrites another.
    pub fn next(&mut self, name: &str, extension: &str) -> String {
        let safe = |c: char| if c.is_ascii_alphanumeric() { c } else { '_' };
        let base: String = name.chars().map(safe).collect();
        let mut stem = base.clone();
        let mut n = 1;
        while !self.used.insert(stem.to_ascii_lowercase()) {
            n += 1;
            stem = format!("{base}_{n}");
        }
        format!("{stem}.{extension}")
    }
}

fn write_png(outdir: &Path, file_name: &str, image: &Image) -> Result<()> {
    let png = crate::model_cmd::png_rgba(image.width(), image.height(), image.rgba())?;
    let path = outdir.join(file_name);
    std::fs::write(&path, png).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(())
}

/// Writes the pictures as PNG with transparency, one after the other.
pub fn export(
    rom: &Rom<'_>,
    vfs: &Vfs<'_>,
    entries: &[ImageEntry],
    options: &ExportOptions,
    outdir: &Path,
) -> Result<Exported> {
    let mut done = Exported::default();
    let mut names = FileNames::default();
    for e in entries {
        let art = e.load(rom, vfs)?;
        let first = e.palettes.first().map(|p| &p.source);
        let source = options.palette.as_ref().or(first);
        let source = source.ok_or_else(|| format!("{} has no palette", e.name))?;
        let palette = load_palette(rom, vfs, source, art.depth())?;
        if options.cells && e.kind == ImageKind::Sprites {
            for i in 0..art.cell_count() {
                let cell = art.cell(i, &palette, 0)?.image;
                if cell.rgba().iter().skip(3).step_by(4).all(|a| *a == 0) {
                    done.blank_cells += 1;
                    continue;
                }
                let file = names.next(&format!("{} {i:03}", e.name), "png");
                write_png(outdir, &file, &cell)?;
                done.files += 1;
            }
        } else {
            let file = names.next(e.name, "png");
            write_png(outdir, &file, &art.compose(&palette)?)?;
            done.files += 1;
        }
    }
    Ok(done)
}

/// A strict JSON reader, so that the hand-written output is checked by parsing it.
#[cfg(test)]
pub mod json {
    use std::collections::BTreeMap;

    #[derive(Debug, Clone, PartialEq)]
    pub enum J {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<J>),
        Obj(BTreeMap<String, J>),
    }

    impl J {
        pub fn get(&self, key: &str) -> &J {
            let J::Obj(o) = self else {
                panic!("{key}: not an object")
            };
            o.get(key).unwrap_or_else(|| panic!("no key {key}"))
        }
        pub fn arr(&self) -> &[J] {
            let J::Arr(a) = self else {
                panic!("{self:?} is not an array")
            };
            a
        }
        pub fn num(&self) -> f64 {
            let J::Num(n) = self else {
                panic!("{self:?} is not a number")
            };
            *n
        }
        pub fn str(&self) -> &str {
            let J::Str(s) = self else {
                panic!("{self:?} is not a string")
            };
            s
        }
    }

    fn skip(t: &mut &str, lit: &str) -> bool {
        *t = t.trim_start();
        let rest = t.strip_prefix(lit);
        *t = rest.unwrap_or(t);
        rest.is_some()
    }

    /// The rest of a string. An escape is a failure: nothing printed needs one.
    fn string(t: &mut &str) -> String {
        let (s, rest) = t.split_once('"').expect("the end of a string");
        assert!(!s.contains('\\') && !s.contains(char::is_control), "{s:?}");
        *t = rest;
        s.to_owned()
    }

    fn value(t: &mut &str) -> J {
        for (lit, v) in [
            ("null", J::Null),
            ("true", J::Bool(true)),
            ("false", J::Bool(false)),
        ] {
            if skip(t, lit) {
                return v;
            }
        }
        if skip(t, "\"") {
            return J::Str(string(t));
        }
        if skip(t, "[") {
            let mut v = Vec::new();
            while !skip(t, "]") {
                assert!(v.is_empty() || skip(t, ","), "no comma");
                v.push(value(t));
            }
            return J::Arr(v);
        }
        if skip(t, "{") {
            let mut v = BTreeMap::new();
            while !skip(t, "}") {
                assert!(v.is_empty() || skip(t, ","), "no comma");
                assert!(skip(t, "\""), "no key");
                let k = string(t);
                assert!(skip(t, ":"), "no colon");
                assert_eq!(v.insert(k.clone(), value(t)), None, "{k} twice");
            }
            return J::Obj(v);
        }
        let end = t
            .find(|c: char| !c.is_ascii_digit() && !"-.".contains(c))
            .unwrap_or(t.len());
        let (n, rest) = t.split_at(end);
        *t = rest;
        let whole = n.trim_start_matches('-').split('.').next().unwrap();
        assert!(
            whole == "0" || !whole.is_empty() && !whole.starts_with('0'),
            "bad number {n:?}"
        );
        J::Num(n.parse().unwrap_or_else(|_| panic!("bad number {n:?}")))
    }

    pub fn parse(text: &str) -> J {
        let mut t = text;
        let v = value(&mut t);
        assert_eq!(t.trim(), "", "trailing text");
        v
    }
}

#[cfg(test)]
mod tests {
    use super::json::{J, parse};
    use super::*;
    use std::collections::BTreeSet;
    use tmds_core::graphics2d::{Characters, Depth};

    /// The catalogue with made-up sizes (no ROM values).
    fn listed() -> Vec<Listed> {
        images()
            .into_iter()
            .map(|entry| Listed {
                depth_bits: 4,
                size: (entry.kind != ImageKind::Sprites).then_some((64, 16)),
                cells: if entry.kind == ImageKind::Sprites {
                    3
                } else {
                    0
                },
                entry,
            })
            .collect()
    }

    #[test]
    fn the_list_has_every_image_in_its_group() {
        let t = list_text(&listed());
        // 161 pictures, and for each of the 9 groups its name, the column titles and an empty line between.
        assert_eq!(t.lines().count(), 161 + 9 * 2 + 8);
        let line = |name: &str| {
            let mut found = t
                .lines()
                .filter(|l| l.split_whitespace().next() == Some(name));
            let line = found.next().unwrap_or_else(|| panic!("no {name}"));
            assert!(found.next().is_none(), "{name} twice");
            line
        };
        let main = line("FrontEnd/Screen/ConceptTopBG");
        assert!(
            main.contains("Main menu") && main.contains("64 x 16"),
            "{main}"
        );
        assert!(
            main.contains("certain") && main.ends_with("used by the game"),
            "{main}"
        );
        let medals = line("FE/Cell/Coppers");
        assert!(
            medals.contains("Medals") && medals.contains("3 cells"),
            "{medals}"
        );
        let blank = line("Editor/Screen/BlankTopBG");
        assert!(
            blank.contains("64 x 16") && blank.contains("unknown"),
            "{blank}"
        );
        assert!(blank.ends_with("not used by the game"), "{blank}");
    }

    #[test]
    fn json_says_how_sure_each_match_is() {
        let j = parse(&list_json(&listed()));
        assert_eq!(j.arr().len(), 161);
        let find = |name: &str| {
            let mut it = j.arr().iter().filter(|e| e.get("name").str() == name);
            it.next().unwrap_or_else(|| panic!("no {name}"))
        };
        let e = find("Editor/Screen/SaveDataTop");
        assert_eq!(e.get("certainty").str(), "a guess");
        assert_eq!(e.get("shown_by_the_game"), &J::Bool(false));
        assert_eq!(
            (e.get("width_px").num(), e.get("height_px").num()),
            (64.0, 16.0)
        );
        assert_eq!(e.get("tiles").get("certainty").str(), "certain");
        assert_eq!(
            e.get("tiles").get("path").str(),
            "graphics/2dmaps/common/editor/screen/savedatatopbg.ncgr"
        );
        assert_eq!(e.get("palettes").arr()[0].get("certainty").str(), "a guess");

        let e = find("Editor/Screen/BlankTopBG");
        assert_eq!(e.get("palettes").arr()[0].get("path"), &J::Null);
        assert_eq!(e.get("certainty").str(), "unknown");
        let e = find("Editor/Cell/EditorSprites");
        assert_eq!(e.get("palettes").arr().len(), 3);
        assert_eq!((e.get("width_px"), e.get("cells").num()), (&J::Null, 3.0));
        let e = find("download");
        assert_eq!(e.get("arrangement"), &J::Null);
        assert_eq!(e.get("tiles").get("store").str(), "rom");
        let e = find("FrontEnd/Screen/ProfileTopBG");
        let menus: Vec<&str> = e.get("menus").arr().iter().map(J::str).collect();
        assert_eq!(menus, ["Profile choice", "Profile"]);
    }

    #[test]
    fn names_are_checked() {
        let v = select(&["fe/cell/ab".to_owned(), "download".to_owned()]).unwrap();
        assert_eq!(v[0].name, "FE/Cell/AB");
        assert_eq!(v.len(), 2);
        // A repeated name counts once.
        let twice = ["fe/cell/ab", "FE/Cell/AB"].map(str::to_owned);
        assert_eq!(select(&twice).unwrap().len(), 1);
        assert_eq!(select(&[]).unwrap().len(), 161);
        assert!(select(&["nope".to_owned()]).is_err());

        assert_eq!(palette("GREY").unwrap(), PaletteSource::Grey);
        let PaletteSource::File(f) = palette("fe/cell/FrontEnd").unwrap() else {
            panic!("a file")
        };
        assert_eq!(f.path, "graphics/2dsprites/common/fe/cell/frontend.nclr");
        assert!(palette("FrontEnd/Screen/ConceptTopBG").is_ok());
        let e = palette("nope").unwrap_err().to_string();
        assert!(e.contains("hud/screen/hud_palette"), "{e}");
    }

    #[test]
    fn file_names_are_safe_and_distinct() {
        let mut given = FileNames::default();
        let names: BTreeSet<String> = images()
            .iter()
            .map(|e| given.next(e.name, "png").to_ascii_lowercase())
            .collect();
        assert_eq!(names.len(), 161);
        assert!(names.iter().all(|n| crate::safe_component(n)));

        let mut given = FileNames::default();
        assert_eq!(given.next("a/b c:..", "wav"), "a_b_c___.wav");
        // Three names that would be one file, on Windows too, and one that is taken by then.
        let same = ["x/y", "x_y", "X Y", "x_y_2"].map(|n| given.next(n, "wav"));
        assert_eq!(same, ["x_y.wav", "x_y_2.wav", "X_Y_3.wav", "x_y_2_2.wav"]);
    }

    #[test]
    fn sizes_come_from_the_files() {
        let chars = Characters::from_raw(Depth::Four, &[0; 32 * 6], 3).unwrap();
        let icon = images().pop().unwrap();
        let l = Listed::new(icon, &Artwork::Tiles { chars });
        assert_eq!((l.size, l.cells, l.depth_bits), (Some((24, 16)), 0, 4));
    }

    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn every_rom_image_exports() {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md");
        let data = std::fs::read(path).expect("reading TMDS_ROM");
        let rom = Rom::open(&data).expect("the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let all = load_all(&rom, &vfs).expect("images");
        let j = parse(&list_json(&all));
        let screens = j.arr().iter().filter(|e| e.get("kind").str() == "screen");
        assert!(screens.clone().all(|e| e.get("width_px").num() == 256.0));
        assert!(screens.clone().all(|e| e.get("height_px").num() == 192.0));
        assert_eq!(screens.count(), 115);
        let cells: f64 = j.arr().iter().map(|e| e.get("cells").num()).sum();
        assert_eq!(cells, 2245.0);

        let dir = std::env::temp_dir().join(format!("tmds-images-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let run = |entries: &[ImageEntry], options: &ExportOptions| {
            export(&rom, &vfs, entries, options, &dir)
        };
        let whole = run(&images(), &ExportOptions::default());
        let cells = run(
            &images(),
            &ExportOptions {
                cells: true,
                palette: Some(PaletteSource::Grey),
            },
        );
        let written = std::fs::read_dir(&dir).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        let sheets = Exported {
            files: 161,
            blank_cells: 0,
        };
        assert_eq!(whole.unwrap(), sheets);
        // 156 cells without objects and 185 blank ones.
        let one_by_one = Exported {
            files: 116 + 2245 - 341,
            blank_cells: 341,
        };
        assert_eq!(cells.unwrap(), one_by_one);
        // The screens and the icon have the same names both times.
        assert_eq!(written, 161 + 2245 - 341);
    }
}
