//! Pictures view: everything flat the game has: menu screens, icons and sprites, the race display, the track editor's
//! pictures, fonts, the download icon, and what no player ever sees.
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]). What there is and what is said about it is in [`items`] and needs
//! no ROM. The files of the chosen picture are decoded once and kept while it is shown; it is drawn again (into one
//! texture) only when another picture, part or palette is chosen. The list's small pictures ([`thumbs`]) are made for the
//! rows in view. All of it is freed when another view is shown. [`canvas`] shows a picture large.

mod canvas;
mod items;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
mod thumbs;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod view_tests;

use std::rc::Rc;

use eframe::egui;
use tmds_core::graphics2d::{
    Artwork, Certainty, Depth, Font, FontSet, Graphics2dError, HAlign, Image, ImageEntry,
    ImageKind, NO_WRAP, Palette, PaletteSource, SheetCell, TextBox, compose_text, load_palette,
};
use tmds_core::strings::latin1;
use tmds_render::RgbaImage;

use crate::rom_source::RomSource;
use crate::save::{Kind, Saver};
use crate::stays::Stays;
use crate::viewers::{Panels, SourceContext, SourceView};
use canvas::{Background, Canvas};
use items::{
    Catalogue, Item, Part, START_UP, Section, colour_words, is_start_up_page, where_shown,
};
use thumbs::{Thumb, Thumbs};

/// Width of a sheet of sprites, in pixels.
const SHEET_WIDTH: u32 = 512;
/// The part of a sheet that its small picture shows.
const SMALL_SHEET: [u32; 2] = [128, 96];
/// Room for a small picture in the list, in points: both screens of a menu, or anything else.
const MENU_TILE: egui::Vec2 = egui::vec2(96.0, 144.0);
const TILE: egui::Vec2 = egui::vec2(120.0, 90.0);
/// Smallest width of a column of the list.
const COLUMN: f32 = 128.0;
/// The width of a DS screen.
const SCREEN_WIDTH: i32 = 256;
/// What the buttons of the side panels say when pointed at.
const PANELS: [&str; 2] = [
    "Show or hide the list of pictures",
    "Show or hide what is known about this picture",
];
/// Characters of the user's own text at most.
const MAX_TEXT: usize = 500;

pub fn open(cx: &SourceContext) -> Box<dyn SourceView> {
    Box::new(PicturesView::new(Rc::clone(&cx.rom) as Rc<dyn Shelf>))
}

/// Where the pictures' files come from.
trait Shelf {
    fn art(&self, entry: &ImageEntry) -> Result<Artwork, String>;
    fn palette(&self, source: &PaletteSource, depth: Depth) -> Result<Palette, String>;
    fn fonts(&self) -> Result<Vec<Font>, String>;
}

impl Shelf for RomSource {
    fn art(&self, entry: &ImageEntry) -> Result<Artwork, String> {
        self.with_views(|rom, vfs| entry.load(rom, vfs))?
            .map_err(|e| e.to_string())
    }

    fn palette(&self, source: &PaletteSource, depth: Depth) -> Result<Palette, String> {
        self.with_views(|rom, vfs| load_palette(rom, vfs, source, depth))?
            .map_err(|e| e.to_string())
    }

    fn fonts(&self) -> Result<Vec<Font>, String> {
        self.with_views(|_, vfs| FontSet::from_vfs(vfs))?
            .map(|f| f.fonts().to_vec())
            .map_err(|e| e.to_string())
    }
}

/// Why something cannot be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Problem {
    /// For everyone.
    said: String,
    /// For the technical details.
    why: String,
}

impl Problem {
    fn broken(why: impl ToString) -> Self {
        Self {
            said: "This picture could not be shown. Technical details say why.".to_owned(),
            why: why.to_string(),
        }
    }

    fn too_large(why: impl ToString) -> Self {
        Self {
            said: "This is too large for one picture.".to_owned(),
            why: why.to_string(),
        }
    }
}

/// The colours a text can have in the game: a palette of the font's entry, and the row in it (graphics-2d.md 5.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TextColour {
    #[default]
    Normal,
    Disabled,
    OwnName,
    Message,
}

impl TextColour {
    const ALL: [Self; 4] = [Self::Normal, Self::Disabled, Self::OwnName, Self::Message];

    fn label(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Disabled => "not available",
            Self::OwnName => "highlighted name (network race, hot seat)",
            Self::Message => "message in a race",
        }
    }

    /// The last two are used in a race only, whose palette comes second.
    fn palette(self) -> usize {
        usize::from(matches!(self, Self::OwnName | Self::Message))
    }

    fn row(self) -> u8 {
        match self {
            Self::Normal => 0,
            Self::Disabled => 1,
            Self::OwnName => 4,
            Self::Message => 7,
        }
    }
}

/// The user's own text and how it is written.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Writing {
    text: String,
    font: usize,
    align: HAlign,
    colour: TextColour,
    /// Break lines at the width of a DS screen.
    wrap: bool,
}

/// What a finished picture was made from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Files {
        item: Item,
        part: Part,
        cell: Option<usize>,
        palette: Option<PaletteSource>,
    },
    Text(Writing),
}

struct Picture {
    /// Empty when there is nothing to see.
    image: RgbaImage,
    texture: Option<egui::TextureHandle>,
    see_through: bool,
    /// Of a sheet.
    cells: Vec<SheetCell>,
    /// How many of them have nothing to see.
    blank_cells: usize,
    /// Characters the font does not have.
    unsupported: Vec<char>,
}

impl Picture {
    fn new(image: RgbaImage) -> Self {
        let mut alphas = image.rgba.iter().skip(3).step_by(4);
        Self {
            see_through: alphas.any(|a| *a == 0),
            image,
            texture: None,
            cells: Vec::new(),
            blank_cells: 0,
            unsupported: Vec::new(),
        }
    }

    /// Whether there is anything to see.
    fn is_blank(&self) -> bool {
        let mut alphas = self.image.rgba.iter().skip(3).step_by(4);
        alphas.all(|a| *a == 0)
    }
}

struct PicturesView {
    shelf: Rc<dyn Shelf>,
    catalogue: Catalogue,
    section: Section,
    item: Item,
    part: Part,
    /// One picture of a sprite file; `None` for all of them.
    cell: Option<usize>,
    /// The user's choice; `None` for the picture's own.
    palette: Option<PaletteSource>,
    writing: Writing,
    /// The decoded files of the picture shown last.
    art: Option<(usize, Artwork)>,
    fonts: Option<Result<Vec<Font>, String>>,
    picture: Option<(Key, Result<Picture, Problem>)>,
    canvas: Canvas,
    thumbs: Thumbs,
    saver: Saver,
    panels: Option<Panels>,
    /// The view's width in the last frame.
    width: f32,
    /// Bring the chosen item into view (it was not chosen by clicking it).
    reveal: bool,
}

impl PicturesView {
    fn new(shelf: Rc<dyn Shelf>) -> Self {
        let catalogue = Catalogue::new();
        let section = Section::Menus;
        // The main menu is what most people know best.
        let first = |i: &&Item| catalogue.title(**i) == "Main menu";
        let items = catalogue.items(section);
        let item = items.iter().find(first).or(items.first());
        Self {
            shelf,
            section,
            item: item.copied().unwrap_or(Item::Text),
            catalogue,
            part: Part::Both,
            cell: None,
            palette: None,
            writing: Writing {
                text: "TrackMania DS".to_owned(),
                font: 1,
                align: HAlign::Left,
                colour: TextColour::Normal,
                wrap: true,
            },
            art: None,
            fonts: None,
            picture: None,
            canvas: Canvas::default(),
            thumbs: Thumbs::default(),
            saver: Saver::default(),
            panels: None,
            width: 0.0,
            reveal: true,
        }
    }

    // --- choosing -------------------------------------------------------------------------------------------

    fn choose(&mut self, item: Item) {
        if self.item != item {
            self.item = item;
            self.part = Part::Both;
            self.changed_cell(None);
            self.palette = None;
        }
    }

    fn choose_part(&mut self, part: Part) {
        if self.part != part {
            self.part = part;
            self.palette = None;
            self.canvas.reset();
            self.saver.clear();
        }
    }

    fn changed_cell(&mut self, cell: Option<usize>) {
        self.cell = cell;
        self.canvas.reset();
        self.saver.clear();
    }

    /// The catalogue's entry of what is shown, if it is one picture.
    fn entry(&self) -> Option<&ImageEntry> {
        let pictures = self.catalogue.pictures(self.item, self.part);
        match pictures[..] {
            [e] => Some(e),
            _ => None,
        }
    }

    // --- making pictures --------------------------------------------------------------------------------------

    fn is_current(&self) -> bool {
        match &self.picture {
            Some((Key::Text(w), _)) => self.item == Item::Text && *w == self.writing,
            Some((
                Key::Files {
                    item,
                    part,
                    cell,
                    palette,
                },
                _,
            )) => {
                (*item, *part, *cell) == (self.item, self.part, self.cell)
                    && *palette == self.palette
            }
            None => false,
        }
    }

    /// Makes what is chosen, unless it is there.
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.is_current() {
            return;
        }
        // The old texture is freed first.
        self.picture = None;
        let (key, made) = if self.item == Item::Text {
            (Key::Text(self.writing.clone()), self.write())
        } else {
            let key = Key::Files {
                item: self.item,
                part: self.part,
                cell: self.cell,
                palette: self.palette.clone(),
            };
            (key, self.compose())
        };
        let made = made.and_then(|mut p| {
            let i = &p.image;
            if !p.is_blank() {
                let most = ctx.input(|i| i.max_texture_side);
                let size = [i.width as usize, i.height as usize];
                if size[0].max(size[1]) > most {
                    let why = format!("{} x {} pixels, the most is {most}", size[0], size[1]);
                    return Err(Problem::too_large(why));
                }
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &i.rgba);
                let options = egui::TextureOptions {
                    // Sharp when large; in a small window better blurred than with pixels missing.
                    minification: egui::TextureFilter::Linear,
                    ..egui::TextureOptions::NEAREST
                };
                p.texture = Some(ctx.load_texture("picture", image, options));
            }
            Ok(p)
        });
        self.picture = Some((key, made));
    }

    /// The chosen picture or menu from its files.
    fn compose(&mut self) -> Result<Picture, Problem> {
        let pictures = self.catalogue.pictures(self.item, self.part);
        if let Item::Image(index) = self.item {
            let e = pictures
                .first()
                .ok_or_else(|| Problem::broken("no entry"))?;
            if self.art.as_ref().is_none_or(|a| a.0 != index) {
                self.art = None;
                self.art = Some((index, self.shelf.art(e).map_err(Problem::broken)?));
            }
            let Some((_, art)) = &self.art else {
                return Err(Problem::broken("no files"));
            };
            let source = self.palette.as_ref().or(first_palette(e));
            let source = source.ok_or_else(|| Problem::broken("no palette"))?;
            let palette = self.shelf.palette(source, art.depth());
            let palette = palette.map_err(Problem::broken)?;
            return match (e.kind, self.cell) {
                (ImageKind::Sprites, None) => {
                    let s = art.sheet(&palette, 0, SHEET_WIDTH).map_err(problem)?;
                    let mut p = Picture::new(pixels(s.image));
                    let blank = |c: &&SheetCell| {
                        let mut rows = c.y..c.y + c.height;
                        rows.all(|y| {
                            let mut row = c.x..c.x + c.width;
                            row.all(|x| p.image.pixel(x, y).is_none_or(|p| p[3] == 0))
                        })
                    };
                    p.blank_cells = s.cells.iter().filter(blank).count();
                    p.cells = s.cells;
                    Ok(p)
                }
                (ImageKind::Sprites, Some(cell)) => {
                    let c = art.cell(cell, &palette, 0).map_err(problem)?;
                    Ok(Picture::new(pixels(c.image)))
                }
                _ => Ok(Picture::new(pixels(
                    art.compose(&palette).map_err(problem)?,
                ))),
            };
        }
        // A menu's screens are quick to read again.
        self.art = None;
        let chosen = self.palette.as_ref();
        let screens = pictures
            .into_iter()
            .map(|e| screen(self.shelf.as_ref(), e, chosen));
        let screens = screens.collect::<Result<Vec<_>, _>>()?;
        Ok(Picture::new(stack(screens)))
    }

    /// Reads the fonts once.
    fn read_fonts(&mut self) -> Result<&[Font], &str> {
        let fonts = self.fonts.get_or_insert_with(|| self.shelf.fonts());
        fonts.as_deref().map_err(String::as_str)
    }

    /// The user's text in the game's font.
    fn write(&mut self) -> Result<Picture, Problem> {
        self.read_fonts().map_err(Problem::broken)?;
        let Some(Ok(fonts)) = &self.fonts else {
            return Err(Problem::broken("no fonts"));
        };
        let font = fonts.get(self.writing.font);
        let font = font.ok_or_else(|| Problem::broken("no such font"))?;
        let index = self.catalogue.image_named(font.resource());
        let index = index.ok_or_else(|| Problem::broken(format!("no {}", font.resource())))?;
        if self.art.as_ref().is_none_or(|a| a.0 != index) {
            self.art = None;
            let art = self.shelf.art(&self.catalogue.images[index]);
            self.art = Some((index, art.map_err(Problem::broken)?));
        }
        let Some((_, art)) = &self.art else {
            return Err(Problem::broken("no files"));
        };
        let palettes = &self.catalogue.images[index].palettes;
        let source = palettes.get(self.writing.colour.palette());
        let source = source.or(palettes.first()).map(|p| &p.source);
        let source = source.ok_or_else(|| Problem::broken("no palette"))?;
        let palette = self.shelf.palette(source, art.depth());
        written(font, art, &palette.map_err(Problem::broken)?, &self.writing)
    }

    /// The small picture of an item in the list.
    fn small(&mut self, item: Item) -> Result<RgbaImage, String> {
        let shelf = Rc::clone(&self.shelf);
        match item {
            Item::Menu(_) => {
                let pictures = self.catalogue.pictures(item, Part::Both).into_iter();
                let screens = pictures.map(|e| screen(shelf.as_ref(), e, None));
                let screens = screens.collect::<Result<Vec<_>, _>>();
                screens.map(stack).map_err(|p| p.why)
            }
            Item::Image(i) => {
                let e = self.catalogue.images.get(i).ok_or("no entry")?;
                if e.kind != ImageKind::Sprites {
                    let image = screen(shelf.as_ref(), e, None);
                    return image.map(pixels).map_err(|p| p.why);
                }
                let art = shelf.art(e)?;
                let palette = shelf.palette(first_palette(e).ok_or("no palette")?, art.depth())?;
                let sheet = art.sheet(&palette, 0, SMALL_SHEET[0]);
                let mut image = pixels(sheet.map_err(|e| e.to_string())?.image);
                // The first few, or none could be made out. Wide ones are made smaller, so there is room for more.
                let rows = SMALL_SHEET[1].max(image.width * SMALL_SHEET[1] / SMALL_SHEET[0]);
                image.height = image.height.min(rows);
                image
                    .rgba
                    .truncate(image.width as usize * image.height as usize * 4);
                Ok(image)
            }
            Item::Text => {
                self.read_fonts().map_err(str::to_owned)?;
                let Some(Ok(fonts)) = &self.fonts else {
                    return Err("no fonts".into());
                };
                let font = fonts.get(3).or(fonts.first()).ok_or("no fonts")?;
                let index = self.catalogue.image_named(font.resource());
                let e = &self.catalogue.images[index.ok_or("no such font")?];
                let art = shelf.art(e)?;
                let palette = shelf.palette(first_palette(e).ok_or("no palette")?, art.depth())?;
                let sample = Writing {
                    text: "Abc 123".to_owned(),
                    colour: TextColour::Normal,
                    ..self.writing.clone()
                };
                let made = written(font, &art, &palette, &sample);
                made.map(|p| p.image).map_err(|p| p.why)
            }
        }
    }

    // --- the list ---------------------------------------------------------------------------------------------

    /// Returns whether a picture was clicked, also the one that is shown.
    fn list(&mut self, ui: &mut egui::Ui) -> bool {
        let before = self.section;
        ui.horizontal_wrapped(|ui| {
            for s in Section::ALL {
                ui.selectable_value(&mut self.section, s, s.label());
            }
        });
        if self.section != before {
            // Its first item, or what was chosen in it is far from what one looks at.
            if let Some(&first) = self.catalogue.items(self.section).first() {
                self.choose(first);
            }
        }
        ui.weak(self.section.about());
        ui.separator();
        let items = self.catalogue.items(self.section).to_vec();
        let room = if self.section == Section::Menus {
            MENU_TILE
        } else {
            TILE
        };
        let gap = ui.spacing().item_spacing.x;
        let bar = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin;
        let width = (ui.available_width() - bar).max(COLUMN);
        let columns = (((width + gap) / (COLUMN + gap)) as usize).max(1);
        let tile = egui::vec2(
            (width - gap * (columns - 1) as f32) / columns as f32,
            room.y + 2.2 * ui.text_style_height(&egui::TextStyle::Body) + 12.0,
        );
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("pictures_list", self.section))
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal)
            && let Some(at) = items.iter().position(|i| *i == self.item)
        {
            let row = tile.y + ui.spacing().item_spacing.y;
            let middle = (ui.available_height() - row).max(0.0) / 2.0;
            let top = (at / columns) as f32 * row - middle;
            area = area.vertical_scroll_offset(top.max(0.0));
        }
        self.thumbs.begin();
        let mut clicked = None;
        let rows = items.len().div_ceil(columns);
        area.show_rows(ui, tile.y, rows, |ui, range| {
            for row in items.chunks(columns).skip(range.start).take(range.len()) {
                ui.horizontal(|ui| {
                    for &item in row {
                        let title = self.catalogue.title(item);
                        let thumb = self.thumbs.get(item);
                        if picture_button(ui, tile, room, title, &thumb, self.item == item) {
                            clicked = Some(item);
                        }
                    }
                });
            }
        });
        let mut thumbs = std::mem::take(&mut self.thumbs);
        thumbs.load(ui.ctx(), |item| self.small(item));
        self.thumbs = thumbs;
        if let Some(item) = clicked {
            self.choose(item);
        }
        clicked.is_some()
    }

    // --- above the picture --------------------------------------------------------------------------------------

    fn controls(&mut self, ui: &mut egui::Ui) {
        if self.panels.is_some_and(|p| !p.info) {
            // Otherwise the details say what it is.
            ui.strong(self.catalogue.title(self.item));
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(p) = &mut self.panels
                && Panels::toggles_beside(self.width)
            {
                let [list, info] = PANELS;
                p.toggles(ui, list, info);
                ui.separator();
            }
            self.canvas.controls(ui);
            ui.separator();
            self.save_button(ui);
        });
        self.saver.show_message(ui);
        match self.item {
            Item::Menu(_) => {
                if self.catalogue.pictures(self.item, Part::Both).len() < 2 {
                    ui.weak("There is no picture for the lower screen.");
                    return;
                }
                let mut part = self.part;
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut part, Part::Both, "Both screens");
                    ui.selectable_value(&mut part, Part::Top, "Upper screen");
                    ui.selectable_value(&mut part, Part::Bottom, "Lower screen");
                });
                self.choose_part(part);
            }
            Item::Image(_) => self.cell_controls(ui),
            Item::Text => self.writing_controls(ui),
        }
    }

    fn save_button(&mut self, ui: &mut egui::Ui) {
        let there = |p: &Picture| p.texture.is_some();
        let ready = matches!(&self.picture, Some((_, Ok(p))) if there(p));
        if !self.saver.button(ui, "Save as PNG…", ready) {
            return;
        }
        let Some((_, Ok(p))) = &self.picture else {
            return;
        };
        match p.image.to_png() {
            Ok(png) => {
                let name = self.file_name();
                self.saver.start(ui.ctx(), &name, Kind::Png, png);
            }
            Err(e) => self
                .saver
                .fail(format!("The picture could not be saved: {e}")),
        }
    }

    fn file_name(&self) -> String {
        let title = self.catalogue.title(self.item);
        match (self.entry(), self.cell) {
            (Some(e), Some(cell)) => format!("{}_{cell:03}", e.name),
            (Some(e), None) => e.name.to_owned(),
            (None, _) => {
                let words = title.split(|c: char| !c.is_ascii_alphanumeric());
                let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
                words.join("-").to_ascii_lowercase()
            }
        }
    }

    /// Going through the pictures of a sprite file.
    fn cell_controls(&mut self, ui: &mut egui::Ui) {
        let count = self.art.as_ref().map_or(0, |a| a.1.cell_count());
        if count == 0 {
            return;
        }
        let blank = match &self.picture {
            Some((_, Ok(p))) if p.blank_cells > 0 => format!(", {} of them empty", p.blank_cells),
            _ => String::new(),
        };
        let mut cell = self.cell;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut cell, None, "All together");
            let one = cell.is_some();
            if ui.selectable_label(one, "One by one").clicked() && !one {
                cell = Some(0);
            }
            if let Some(c) = cell {
                if ui.add_enabled(c > 0, egui::Button::new("<")).clicked() {
                    cell = Some(c - 1);
                }
                ui.label(format!("Picture {c} of 0 to {}", count - 1));
                let more = ui.add_enabled(c + 1 < count, egui::Button::new(">"));
                if more.clicked() {
                    cell = Some(c + 1);
                }
            } else {
                ui.weak(format!(
                    "{count} pictures in one file{blank}. Click one to see it alone."
                ));
            }
        });
        if cell != self.cell {
            self.changed_cell(cell);
        }
    }

    fn writing_controls(&mut self, ui: &mut egui::Ui) {
        let fonts: Vec<String> = match self.read_fonts() {
            Ok(f) => f.iter().map(font_label).collect(),
            Err(_) => Vec::new(),
        };
        let w = &mut self.writing;
        let before = w.clone();
        ui.add(
            egui::TextEdit::multiline(&mut w.text)
                .hint_text("Type a text")
                .desired_rows(2)
                .char_limit(MAX_TEXT)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal_wrapped(|ui| {
            for (i, f) in fonts.iter().enumerate() {
                ui.selectable_value(&mut w.font, i, f);
            }
            ui.separator();
            for (a, label) in [
                (HAlign::Left, "left"),
                (HAlign::Centre, "middle"),
                (HAlign::Right, "right"),
            ] {
                ui.selectable_value(&mut w.align, a, label);
            }
            ui.separator();
            egui::ComboBox::from_id_salt("pictures_text_colour")
                .selected_text(w.colour.label())
                .show_ui(ui, |ui| {
                    for c in TextColour::ALL {
                        ui.selectable_value(&mut w.colour, c, c.label());
                    }
                })
                .response
                .on_hover_text("The colours the game writes in");
            ui.checkbox(&mut w.wrap, "Break lines at the screen's edge")
                .on_hover_text(
                    "A DS screen is 256 pixels wide. The game breaks lines between words.",
                );
        });
        if before != self.writing {
            self.saver.clear();
        }
    }

    // --- the picture ------------------------------------------------------------------------------------------

    fn show_picture(&mut self, ui: &mut egui::Ui) {
        self.refresh(ui.ctx());
        let mut clicked = None;
        match &self.picture {
            Some((_, Ok(p))) => {
                let Some(texture) = &p.texture else {
                    let text = match self.item {
                        Item::Text => "Type a text above.",
                        _ => "There is nothing in this one.",
                    };
                    ui.centered_and_justified(|ui| ui.weak(text));
                    return;
                };
                let size = [p.image.width, p.image.height];
                let shown = self.canvas.show(ui, texture.id(), size, p.see_through);
                let under = shown.pixel.and_then(|[x, y]| {
                    let inside = |c: &&SheetCell| {
                        (c.x..c.x + c.width).contains(&x) && (c.y..c.y + c.height).contains(&y)
                    };
                    p.cells.iter().find(inside)
                });
                if let Some(c) = under {
                    let corner = egui::vec2(c.x as f32, c.y as f32) * shown.scale;
                    let field = egui::Rect::from_min_size(
                        shown.rect.min + corner,
                        egui::vec2(c.width as f32, c.height as f32) * shown.scale,
                    );
                    let stroke = ui.visuals().selection.stroke;
                    let painter = ui.painter().with_clip_rect(shown.response.rect);
                    painter.rect_stroke(field, 0.0, stroke, egui::StrokeKind::Outside);
                    if shown.response.clicked() {
                        clicked = Some(c.cell);
                    }
                    let name = self.cell_name(c.cell);
                    shown.response.on_hover_text_at_pointer(name);
                }
            }
            Some((_, Err(p))) => {
                ui.centered_and_justified(|ui| {
                    ui.colored_label(ui.visuals().error_fg_color, &p.said);
                });
            }
            None => {}
        }
        if clicked.is_some() {
            self.changed_cell(clicked);
        }
    }

    /// "Picture 5", and for a font which character it is.
    fn cell_name(&self, cell: usize) -> String {
        match self.character(cell) {
            Some(c) => format!("Picture {cell}: {c}"),
            None => format!("Picture {cell}"),
        }
    }

    /// The character a picture of a font stands for.
    fn character(&self, cell: usize) -> Option<String> {
        let name = self.entry()?.name;
        let Some(Ok(fonts)) = &self.fonts else {
            return None;
        };
        let font = fonts
            .iter()
            .find(|f| f.resource().eq_ignore_ascii_case(name))?;
        font.glyphs().get(cell).map(|c| latin1(&[*c]))
    }

    // --- beside the picture -------------------------------------------------------------------------------------

    fn info(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("pictures_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading(self.catalogue.title(self.item));
                if self.item == Item::Text {
                    self.about_writing(ui);
                } else {
                    self.about(ui);
                    ui.add_space(8.0);
                    self.colours(ui);
                }
                ui.add_space(8.0);
                self.background(ui);
                egui::CollapsingHeader::new("Technical details")
                    .id_salt("pictures_technical")
                    .show(ui, |ui| self.technical(ui));
            });
    }

    fn about(&self, ui: &mut egui::Ui) {
        if let (Some(cell), Some(_)) = (self.cell, self.entry()) {
            ui.strong(self.cell_name(cell));
        }
        match self.catalogue.pictures(self.item, self.part)[..] {
            [e] => {
                ui.label(where_shown(e));
            }
            ref screens if screens.iter().all(|e| is_start_up_page(e)) => {
                ui.label(START_UP);
            }
            ref screens => {
                ui.label(
                    "The two pictures behind this menu. The game writes its texts and puts its buttons on top.",
                );
                if let Some(e) = screens.iter().find(|e| !e.usage.is_shown()) {
                    ui.label(where_shown(e));
                }
            }
        }
        // A sheet's size is this view's doing.
        if let Some((_, Ok(p))) = &self.picture
            && p.cells.is_empty()
        {
            ui.weak(format!("{} x {} pixels", p.image.width, p.image.height));
        }
    }

    /// How sure the colours are, and others to try.
    fn colours(&mut self, ui: &mut egui::Ui) {
        ui.strong("Colours");
        let pictures = self.catalogue.pictures(self.item, self.part);
        let [e] = pictures[..] else {
            // The less sure of the two.
            if let Some(e) = pictures.iter().max_by_key(|e| e.certainty()) {
                show_certainty(ui, e, 0);
            }
            ui.weak("Choose one of the two screens to try other colours.");
            return;
        };
        let known = match &self.palette {
            None => Some(0),
            Some(s) => e.palettes.iter().position(|p| p.source == *s),
        };
        match known {
            Some(k) => {
                show_certainty(ui, e, k);
            }
            None => {
                ui.label(
                    "You chose these colours. We don't know of a place where the game uses them.",
                );
            }
        }
        if e.tiles.certainty >= Certainty::Guess {
            ui.weak(
                "The picture itself is a guess, too: a part of it is missing in the game's files.",
            );
        }
        let mut chosen = self.palette.clone().or(first_palette(e).cloned());
        let others: Vec<(PaletteSource, &str)> = self
            .catalogue
            .other_palettes(e)
            .map(|p| (PaletteSource::File(p.file.clone()), p.title))
            .chain([(PaletteSource::Grey, "Only grey")])
            .filter(|(s, _)| e.palettes.iter().all(|p| p.source != *s))
            .collect();
        let own = |k: usize| own_palette_label(e, k);
        let text = match known {
            Some(k) => own(k),
            None => {
                let other = others.iter().find(|(s, _)| Some(s) == chosen.as_ref());
                other.map_or_else(String::new, |(_, t)| (*t).to_owned())
            }
        };
        egui::ComboBox::from_id_salt("pictures_palette")
            .selected_text(text)
            .width(200.0)
            .show_ui(ui, |ui| {
                for (k, p) in e.palettes.iter().enumerate() {
                    ui.selectable_value(&mut chosen, Some(p.source.clone()), own(k));
                }
                ui.separator();
                for (s, title) in &others {
                    ui.selectable_value(&mut chosen, Some(s.clone()), *title);
                }
            })
            .response
            .on_hover_text("Try other colours from the game's files");
        let chosen = chosen.filter(|s| Some(s) != first_palette(e));
        if chosen != self.palette {
            self.palette = chosen;
            self.saver.clear();
        }
    }

    fn background(&mut self, ui: &mut egui::Ui) {
        if !matches!(&self.picture, Some((_, Ok(p))) if p.see_through) {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Behind it:");
            for b in Background::ALL {
                ui.selectable_value(&mut self.canvas.background, b, b.label());
            }
        });
        ui.weak("Parts of this picture are transparent. A saved picture keeps them so.");
    }

    fn about_writing(&self, ui: &mut egui::Ui) {
        ui.label("Your text as the game would write it, with its own letters and spacing.");
        if let Some((_, Ok(p))) = &self.picture
            && !p.unsupported.is_empty()
        {
            let list: Vec<String> = p.unsupported.iter().map(char::to_string).collect();
            let them = if list.len() == 1 { "it" } else { "them" };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "The game's font does not have: {}  The game draws a 1 instead of {them}, and so does this page.",
                    list.join("  ")
                ),
            );
        }
        if self.writing.text.contains('&') {
            ui.weak("The & is only a thin line in all of the game's fonts. It is like that in the game's files.");
        }
        let Some(Ok(fonts)) = &self.fonts else { return };
        let Some(font) = fonts.get(self.writing.font) else {
            return;
        };
        if font.name() == "font48" && self.writing.text.contains('~') {
            // graphics-2d.md 5.3
            ui.weak(
                "As far as the game's code shows, it draws the right end of the ~ in this font wrong. Here it is as in the \
                 file.",
            );
        }
        ui.add_space(8.0);
        ui.strong(format!("The {} characters it has", font.glyphs().len()));
        ui.label(latin1(font.glyphs()));
    }

    fn technical(&self, ui: &mut egui::Ui) {
        if let Some((_, Err(p))) = &self.picture {
            ui.colored_label(ui.visuals().error_fg_color, &p.why);
        }
        if let Some(Err(e)) = &self.fonts {
            ui.colored_label(ui.visuals().warn_fg_color, format!("Fonts: {e}"));
        }
        let mut pictures = self.catalogue.pictures(self.item, self.part);
        if self.item == Item::Text {
            let font = match &self.fonts {
                Some(Ok(f)) => f.get(self.writing.font),
                _ => None,
            };
            let e = font.and_then(|f| self.catalogue.image_named(f.resource()));
            pictures.extend(e.map(|i| &self.catalogue.images[i]));
            if let Some(f) = font {
                ui.label(format!(
                    "{}: line height {} pixels, space {} pixels",
                    f.name(),
                    f.line_height_raw() >> 12,
                    f.advance(b' ')
                ));
            }
        }
        for e in pictures {
            egui::Grid::new(("pictures_technical_grid", e.name))
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    let mut row = |k: &str, v: &str| {
                        ui.label(k);
                        ui.add(egui::Label::new(v).selectable(true).wrap());
                        ui.end_row();
                    };
                    row("Name in the files", e.name);
                    row("Use", e.usage.label());
                    let file = |m: &tmds_core::graphics2d::FileMatch| {
                        format!("{} ({}: {})", m.file.path, m.certainty.label(), m.reason)
                    };
                    row("Tiles", &file(&e.tiles));
                    if let Some(a) = &e.arrangement {
                        row("Arrangement", &file(a));
                    }
                    for p in &e.palettes {
                        let path = match &p.source {
                            PaletteSource::File(f) => f.path.as_str(),
                            PaletteSource::Grey => "none",
                        };
                        let text = format!("{path} ({}: {})", p.certainty.label(), p.reason);
                        row("Palette", &text);
                    }
                    if let Some((i, art)) = &self.art
                        && self.catalogue.images.get(*i).map(|i| i.name) == Some(e.name)
                    {
                        row("Bits per pixel", &art.depth().bits().to_string());
                        if art.cell_count() > 0 {
                            row("Cells", &art.cell_count().to_string());
                        }
                    }
                });
            ui.add_space(4.0);
        }
    }
}

fn problem(e: Graphics2dError) -> Problem {
    match e {
        Graphics2dError::ImageTooLarge { .. }
        | Graphics2dError::ImageTooLong { .. }
        | Graphics2dError::TextTooLong { .. }
        | Graphics2dError::Limit { .. } => Problem::too_large(e),
        _ => Problem::broken(e),
    }
}

fn first_palette(e: &ImageEntry) -> Option<&PaletteSource> {
    e.palettes.first().map(|p| &p.source)
}

/// How sure the colours of a picture's own palette `k` are.
fn show_certainty(ui: &mut egui::Ui, e: &ImageEntry, k: usize) {
    let (word, sentence) = colour_words(e, k);
    if let Some(word) = word {
        ui.label(format!("How sure: {word}."));
    }
    ui.weak(sentence);
}

/// What the chooser calls the picture's own palette `k`.
fn own_palette_label(e: &ImageEntry, k: usize) -> String {
    let Some(p) = e.palettes.get(k) else {
        return String::new();
    };
    if p.title == e.title {
        return "Its own colours".to_owned();
    }
    if p.source == PaletteSource::Grey {
        return "Only grey".to_owned();
    }
    let how = match p.certainty {
        Certainty::Certain | Certainty::FromCode => "as in the game",
        Certainty::ByFolder => "most likely",
        Certainty::Guess | Certainty::Unknown => "our guess",
    };
    format!("{} ({how})", p.title)
}

fn pixels(image: Image) -> RgbaImage {
    RgbaImage {
        width: image.width(),
        height: image.height(),
        rgba: image.into_rgba(),
    }
}

/// A whole picture that is not made of sprites, in its own colours or `chosen` ones.
fn screen(
    shelf: &dyn Shelf,
    e: &ImageEntry,
    chosen: Option<&PaletteSource>,
) -> Result<Image, Problem> {
    let art = shelf.art(e).map_err(Problem::broken)?;
    let source = chosen.or(first_palette(e));
    let source = source.ok_or_else(|| Problem::broken("no palette"))?;
    let palette = shelf.palette(source, art.depth());
    art.compose(&palette.map_err(Problem::broken)?)
        .map_err(problem)
}

/// Pictures one below the other, as the DS's screens are.
fn stack(images: Vec<Image>) -> RgbaImage {
    let width = images.iter().map(Image::width).max().unwrap_or(0);
    let mut out = RgbaImage {
        width,
        height: 0,
        rgba: Vec::new(),
    };
    for i in images {
        out.height += i.height();
        let row = i.width() as usize * 4;
        if i.width() == width {
            out.rgba.extend_from_slice(i.rgba());
        } else if row > 0 {
            for r in i.rgba().chunks(row) {
                out.rgba.extend_from_slice(r);
                out.rgba
                    .resize(out.rgba.len() + width as usize * 4 - row, 0);
            }
        }
    }
    out
}

/// A text in a font.
fn written(font: &Font, art: &Artwork, palette: &Palette, w: &Writing) -> Result<Picture, Problem> {
    let (bank, chars) = art.sprites().map_err(problem)?;
    let text = font.encode(&w.text);
    let at = TextBox {
        width_raw: if w.wrap { SCREEN_WIDTH << 12 } else { NO_WRAP },
        h_align: w.align,
        ..TextBox::default()
    };
    let layout = font.layout(&text.bytes, &at).map_err(problem)?;
    let made = compose_text(&layout, bank, chars, palette, w.colour.row());
    let mut p = Picture::new(pixels(made.map_err(problem)?.image));
    p.unsupported = text.unsupported;
    Ok(p)
}

/// The number in a font's name, which is what tells them apart.
fn font_label(f: &Font) -> String {
    match f.name().strip_prefix("font") {
        Some(n) => format!("Font {n}"),
        None => f.name().to_owned(),
    }
}

/// An item of the list: its small picture and title. Returns whether it was clicked.
fn picture_button(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    room: egui::Vec2,
    title: &str,
    thumb: &Thumb,
    selected: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, title.to_owned())
    });
    if !ui.is_rect_visible(rect) {
        return response.clicked();
    }
    let visuals = ui.style().interact_selectable(&response, selected);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let fill = if selected || response.hovered() || response.has_focus() {
        visuals.weak_bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    painter.rect_filled(rect, 4.0, fill);
    let margin = 4.0;
    let room = egui::Rect::from_min_size(
        egui::pos2(rect.center().x - room.x / 2.0, rect.top() + margin),
        room,
    );
    let small = egui::TextStyle::Small.resolve(ui.style());
    let weak = ui.visuals().weak_text_color();
    let say = |text: &str| {
        let middle = egui::Align2::CENTER_CENTER;
        painter.text(room.center(), middle, text, small.clone(), weak);
    };
    match thumb {
        Thumb::Ready(id, size, see_through) => {
            // A small one is not blown up more than twice.
            let ratio = (room.size() / *size).min_elem().min(2.0);
            let place = egui::Rect::from_center_size(room.center(), *size * ratio);
            if *see_through {
                // Black letters and white ones both show on it.
                painter.rect_filled(place, 2.0, egui::Color32::from_gray(0xA8));
            }
            let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(*id, place, whole, egui::Color32::WHITE);
        }
        Thumb::Loading => say("…"),
        Thumb::Failed => say("not readable"),
    }
    let color = if selected {
        visuals.text_color()
    } else {
        ui.visuals().text_color()
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job =
        egui::text::LayoutJob::simple(title.to_owned(), font, color, rect.width() - 2.0 * margin);
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    let at = egui::pos2(rect.center().x, room.bottom() + margin);
    painter.galley(at, galley, color);
    response.clicked()
}

impl SourceView for PicturesView {
    fn choices(&mut self, s: &mut Stays<'_>) {
        const GROUNDS: [(&str, Background); 3] = [
            ("pattern", Background::Checkerboard),
            ("white", Background::White),
            ("black", Background::Black),
        ];
        const ALIGN: [(&str, HAlign); 3] = [
            ("left", HAlign::Left),
            ("centre", HAlign::Centre),
            ("right", HAlign::Right),
        ];
        const COLOURS: [(&str, TextColour); 4] = [
            ("normal", TextColour::Normal),
            ("disabled", TextColour::Disabled),
            ("own_name", TextColour::OwnName),
            ("message", TextColour::Message),
        ];
        let ground = &mut self.canvas.background;
        s.one_of(
            "pictures.background",
            ground,
            Background::Checkerboard,
            &GROUNDS,
        );
        let w = &mut self.writing;
        let mut font = w.font as f32;
        s.number("pictures.text_font", &mut font, 1.0, (0.0, 4.0));
        w.font = font as usize;
        s.one_of("pictures.text_align", &mut w.align, HAlign::Left, &ALIGN);
        let normal = TextColour::Normal;
        s.one_of("pictures.text_colour", &mut w.colour, normal, &COLOURS);
        s.flag("pictures.text_wrap", &mut w.wrap, true);
        let panels = [Some("pictures.list"), Some("pictures.details")];
        s.panels(panels, &mut self.panels, &mut self.width);
    }

    fn title(&self) -> &str {
        "Pictures"
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String> {
        let s = self.catalogue.parse(name).ok_or_else(|| {
            "no such picture (e.g. \"Main menu\", HUD/Cell/HUD_Small#3 or text#Hello)".to_owned()
        })?;
        self.choose(s.item);
        self.choose_part(s.part);
        self.changed_cell(s.cell);
        if let Some(text) = s.text {
            self.writing.text = text.chars().take(MAX_TEXT).collect();
        }
        if let Some((section, _)) = self.catalogue.find(s.item) {
            self.section = section;
        }
        self.reveal = true;
        let made = if s.item == Item::Text {
            self.write()
        } else {
            self.compose()
        };
        made.map(|_| ()).map_err(|p| p.why)
    }

    fn hide(&mut self) {
        // Each by itself: where the list takes the picture's place there are small pictures only.
        self.picture = None;
        self.art = None;
        self.thumbs.clear();
        self.canvas.release();
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        crate::phone::dress_usual(ui);
        let panels = Panels::begin(&mut self.panels, &mut self.width, ui, PANELS);
        // For the letters' names on a font's sheet, and the writing page.
        if self.section == Section::Fonts {
            let _ = self.read_fonts();
        }
        if panels.covers(self.width) {
            if panels.info {
                self.refresh(ui.ctx());
                self.info(ui);
            } else if self.list(ui) {
                // It was the list's turn; now the picture's. Not for another group, where one is still looking.
                self.panels = Some(Panels::for_width(self.width));
                ui.ctx().request_repaint();
            }
            return;
        }
        if panels.list {
            egui::Panel::left("pictures_list")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.list(ui));
        }
        // After the list, before what is said about it.
        self.refresh(ui.ctx());
        if panels.info {
            egui::Panel::right("pictures_info")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.info(ui));
        }
        egui::Panel::top("pictures_controls").show(ui, |ui| self.controls(ui));
        self.show_picture(ui);
    }
}
