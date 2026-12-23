//! What the Pictures view lists, and what it says about each picture, without any drawing. Made from tmds-core's
//! catalogue (`docs/formats/graphics-2d.md`), which needs no ROM.

use tmds_core::graphics2d::{
    Certainty, Group, ImageEntry, ImageKind, MenuScreens, PaletteEntry, PaletteMatch,
    PaletteSource, Usage, images, menus, palettes,
};

/// The groups to browse by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Menus,
    Sprites,
    Race,
    Editor,
    Fonts,
    DownloadIcon,
    Unseen,
}

impl Section {
    pub const ALL: [Self; 7] = [
        Self::Menus,
        Self::Sprites,
        Self::Race,
        Self::Editor,
        Self::Fonts,
        Self::DownloadIcon,
        Self::Unseen,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Menus => "Menus",
            Self::Sprites => "Buttons and icons",
            Self::Race => "Race display",
            Self::Editor => "Track editor",
            Self::Fonts => "Fonts",
            Self::DownloadIcon => "Download icon",
            Self::Unseen => "Never seen in the game",
        }
    }

    /// One sentence above the list.
    pub fn about(self) -> &'static str {
        match self {
            Self::Menus => {
                "Both screens of each menu, one above the other as on the DS. The game writes the texts and puts the \
                 buttons on top of most of these pictures."
            }
            Self::Sprites => "The small pictures the game puts on top of its menus.",
            Self::Race => {
                "What you see on the lower screen in a race, and the digits on the upper one."
            }
            Self::Editor => "The track editor's screens, tools and small pictures of the blocks.",
            Self::Fonts => {
                "The letters the game writes with. You can write your own text with them."
            }
            Self::DownloadIcon => "The game's own icon.",
            Self::Unseen => {
                "These are in the game's files, but no player ever sees them: drafts, leftovers, and pictures for a \
                 European version."
            }
        }
    }
}

/// Something in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    /// Index into [`Catalogue::menus`].
    Menu(usize),
    /// Index into [`Catalogue::images`].
    Image(usize),
    /// A text of the user's own in the game's font.
    Text,
}

/// Which screen of a menu is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Both,
    Top,
    Bottom,
}

pub struct Catalogue {
    pub images: Vec<ImageEntry>,
    pub menus: Vec<MenuScreens>,
    palettes: Vec<PaletteEntry>,
    /// In the order of [`Section::ALL`].
    sections: [Vec<Item>; 7],
}

/// Menu pictures that a race shows in its own palette, and where the game's code does.
const ALSO_IN_A_RACE: [(&str, &str); 2] = [
    (
        "FE/Cell/arrows_cursor",
        "beside the items of the menus in a race (MenuScreen::addItemSprites)",
    ),
    (
        "FE/Cell/Wireless",
        "the link in a network race (createNetIcon of the race display)",
    ),
];

impl Catalogue {
    pub fn new() -> Self {
        let mut images = images();
        let palettes = palettes();
        // Core lists the menus' colours only for these; a race shows them, too.
        let race = palettes
            .iter()
            .find(|p| p.for_sprites && p.shared && p.title == "Race");
        for (name, reason) in ALSO_IN_A_RACE {
            let e = images.iter_mut().find(|e| e.name == name);
            if let (Some(e), Some(p)) = (e, race) {
                e.palettes.push(PaletteMatch {
                    source: PaletteSource::File(p.file.clone()),
                    title: p.title,
                    certainty: Certainty::FromCode,
                    reason,
                });
            }
        }
        let mut c = Self {
            images,
            menus: menus().collect(),
            palettes,
            sections: Default::default(),
        };
        for i in 0..c.menus.len() {
            let seen = c.screens(i).all(|e| e.usage.is_shown());
            let section = if seen {
                Section::Menus
            } else {
                Section::Unseen
            };
            c.add(section, Item::Menu(i));
        }
        for i in 0..c.images.len() {
            if let Some(section) = c.section_of(&c.images[i]) {
                c.add(section, Item::Image(i));
            }
        }
        // First, where people look for it.
        c.sections[Section::Fonts as usize].insert(0, Item::Text);
        c
    }

    fn add(&mut self, section: Section, item: Item) {
        self.sections[section as usize].push(item);
    }

    /// Where a picture is listed by itself; `None` if a menu shows it.
    fn section_of(&self, e: &ImageEntry) -> Option<Section> {
        if self.menu_with(e.name).is_some() {
            return None;
        }
        Some(match (e.usage.is_shown(), e.group, e.kind) {
            (false, ..) => Section::Unseen,
            (_, Group::Startup | Group::MenuTop | Group::MenuBottom, ImageKind::Screen) => {
                Section::Menus
            }
            (_, Group::Race, _) => Section::Race,
            (_, Group::Editor | Group::BlockIcons, _) => Section::Editor,
            (_, Group::Fonts, _) => Section::Fonts,
            (_, Group::DownloadPlay, _) => Section::DownloadIcon,
            _ => Section::Sprites,
        })
    }

    pub fn items(&self, section: Section) -> &[Item] {
        &self.sections[section as usize]
    }

    /// The section an item is in, and its place there.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn find(&self, item: Item) -> Option<(Section, usize)> {
        Section::ALL.into_iter().find_map(|s| {
            let at = self.items(s).iter().position(|i| *i == item)?;
            Some((s, at))
        })
    }

    /// By the game's own name, in any case.
    pub fn image_named(&self, name: &str) -> Option<usize> {
        self.images
            .iter()
            .position(|e| e.name.eq_ignore_ascii_case(name))
    }

    /// The first menu that shows a picture, and on which screen.
    fn menu_with(&self, name: &str) -> Option<(usize, Part)> {
        self.menus.iter().enumerate().find_map(|(i, m)| {
            if m.top == name {
                Some((i, Part::Top))
            } else {
                (m.bottom == Some(name)).then_some((i, Part::Bottom))
            }
        })
    }

    /// The screens of a menu: the upper one, then the lower one if there is one.
    fn screens(&self, menu: usize) -> impl Iterator<Item = &ImageEntry> {
        let m = self.menus.get(menu);
        let names = m.map(|m| [Some(m.top), m.bottom]).into_iter().flatten();
        names
            .flatten()
            .filter_map(|n| self.images.get(self.image_named(n)?))
    }

    /// The pictures an item consists of, from top to bottom.
    pub fn pictures(&self, item: Item, part: Part) -> Vec<&ImageEntry> {
        match item {
            Item::Menu(i) => {
                let all = self.screens(i).enumerate();
                all.filter(|(k, _)| match part {
                    Part::Both => true,
                    Part::Top => *k == 0,
                    Part::Bottom => *k == 1,
                })
                .map(|(_, e)| e)
                .collect()
            }
            Item::Image(i) => self.images.get(i).into_iter().collect(),
            Item::Text => Vec::new(),
        }
    }

    pub fn title(&self, item: Item) -> &'static str {
        match item {
            Item::Menu(i) => self.menus.get(i).map_or("", |m| m.title),
            Item::Image(i) => self.images.get(i).map_or("", |e| e.title),
            Item::Text => "Write a text",
        }
    }

    /// Reads a `--select` name: the game's name of a picture (`HUD/Cell/HUD_Small`), a title (`Main menu`), or `text`;
    /// after a `#` the number of one picture of a sprite file, or the text to write.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn parse(&self, name: &str) -> Option<Selection> {
        let (name, rest) = match name.split_once('#') {
            Some((n, r)) => (n.trim(), Some(r)),
            None => (name.trim(), None),
        };
        let mut s = Selection {
            item: Item::Text,
            part: Part::Both,
            cell: None,
            text: None,
        };
        if name.eq_ignore_ascii_case("text") {
            s.text = rest.map(str::to_owned);
            return Some(s);
        }
        let same = |title: &str| title.eq_ignore_ascii_case(name);
        if let Some(i) = self.image_named(name) {
            (s.item, s.part) = match self.menu_with(self.images[i].name) {
                Some((menu, part)) => (Item::Menu(menu), part),
                None => (Item::Image(i), Part::Both),
            };
        } else {
            // Some titles repeat; the first one a player sees is meant.
            let all = || Section::ALL.into_iter().flat_map(|c| self.items(c));
            s.item = *all().find(|i| same(self.title(**i)))?;
        }
        if let Some(r) = rest {
            let Item::Image(i) = s.item else { return None };
            if self.images[i].kind != ImageKind::Sprites {
                return None;
            }
            s.cell = Some(r.trim().parse().ok()?);
        }
        Some(s)
    }

    /// The palettes to offer for a picture besides its own ones: those made for several pictures of its kind.
    pub fn other_palettes(&self, e: &ImageEntry) -> impl Iterator<Item = &PaletteEntry> {
        let sprites = e.kind == ImageKind::Sprites;
        let own: Vec<PaletteSource> = e.palettes.iter().map(|p| p.source.clone()).collect();
        self.palettes.iter().filter(move |p| {
            p.shared
                && p.for_sprites == sprites
                && !own.contains(&PaletteSource::File(p.file.clone()))
        })
    }
}

/// What a `--select` name stands for.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub item: Item,
    pub part: Part,
    pub cell: Option<usize>,
    pub text: Option<String>,
}

/// The menus listed by name at most.
const MAX_MENUS: usize = 6;

/// What is said about the logos at the start (`SplashScreen`): they are no menus.
pub const START_UP: &str = "Shown for about two seconds when the game starts.";

pub fn is_start_up_page(e: &ImageEntry) -> bool {
    e.usage.is_shown() && e.group == Group::Startup && e.kind == ImageKind::Screen
}

/// Where the game shows a picture, in a sentence.
pub fn where_shown(e: &ImageEntry) -> String {
    match e.usage {
        Usage::Shown => {}
        Usage::EuropeOnly => {
            return "Never seen: the game has it for a European version, and this one is always the American version."
                .to_owned();
        }
        Usage::NeverSwitched => {
            return "Never seen: the game's program knows this picture, but nothing in the game ever opens it."
                .to_owned();
        }
        Usage::NeverDrawn => {
            return "Never seen: the game has it ready, but never draws it.".to_owned();
        }
        Usage::Unused => {
            return "Never seen: nothing in the game asks for this picture. It was left in the files.".to_owned();
        }
    }
    if is_start_up_page(e) {
        return START_UP.to_owned();
    }
    let menus: Vec<&str> = e.menus().collect();
    if !menus.is_empty() {
        let shown = menus.iter().take(MAX_MENUS).copied().collect::<Vec<_>>();
        let more = menus.len() - shown.len();
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        return format!("The background of: {}{more}.", shown.join("; "));
    }
    match e.group {
        Group::Startup => "While the game starts, loads or saves.",
        Group::MenuTop | Group::MenuBottom => "In the menus.",
        Group::MenuSprites => "On top of the menus' pictures.",
        Group::Race => "In a race.",
        Group::Editor => "In the track editor.",
        Group::BlockIcons => "In the track editor, where you choose a block or a folder of blocks.",
        Group::Fonts => "Wherever the game writes in this size.",
        Group::DownloadPlay => {
            "On the DS of a friend who joins your race without a game card (Download Play), and in the DS's own menu."
        }
    }
    .to_owned()
}

/// How sure the colours of a picture's own palette are: a few words, unless that is not the question, and a sentence.
pub fn colour_words(e: &ImageEntry, palette: usize) -> (Option<&'static str>, String) {
    if e.name == "Frontend/Cell/Loading" {
        // setLoadingSprites makes the colours anew, on every loading screen.
        let text = "The file's own colours. The game tints the ring while it turns.";
        return (None, text.to_owned());
    }
    let p = e.palettes.get(palette);
    let reason = p.map_or("", |p| p.reason);
    let (word, sentence) = match p.map_or(Certainty::Unknown, |p| p.certainty) {
        Certainty::Certain | Certainty::FromCode if !e.usage.is_shown() => (
            "certain",
            "These colours belong to it in the game's files.".to_owned(),
        ),
        Certainty::Certain | Certainty::FromCode => (
            "certain",
            "These are the colours the game shows it in.".to_owned(),
        ),
        // Core's reasons say what looks right and what does not.
        Certainty::ByFolder => ("almost certain", as_sentence(reason)),
        Certainty::Guess => (
            "a guess",
            format!(
                "The game never says which colours belong to it. {}",
                as_sentence(reason)
            ),
        ),
        Certainty::Unknown => (
            "not known",
            "Nothing in the game says which colours belong to it, and none look right. So it is shown in grey."
                .to_owned(),
        ),
    };
    (Some(word), sentence)
}

/// "a guess: looks right" as "Looks right."
fn as_sentence(reason: &str) -> String {
    let text = reason.strip_prefix("a guess: ").unwrap_or(reason);
    let mut c = text.chars();
    let first = c.next().map(|f| f.to_ascii_uppercase());
    let text: String = first.into_iter().chain(c).collect();
    format!("{text}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashSet};

    /// Every picture of the catalogue can be reached, by itself or in a menu, and only once by itself.
    #[test]
    fn every_picture_is_listed() {
        let c = Catalogue::new();
        assert_eq!((c.images.len(), c.menus.len()), (161, 47));
        let mut reached = BTreeSet::new();
        let mut items = HashSet::new();
        for s in Section::ALL {
            assert!(!c.items(s).is_empty(), "{s:?}");
            for &i in c.items(s) {
                assert!(items.insert(i), "{i:?} twice");
                assert!(!c.title(i).is_empty());
                assert_eq!(c.find(i).map(|f| f.0), Some(s));
                let pictures = c.pictures(i, Part::Both);
                assert_eq!(pictures.is_empty(), i == Item::Text);
                for e in &pictures {
                    reached.insert(e.name);
                }
                // What is never seen is in its own group, and nothing else is.
                if i != Item::Text {
                    let seen = pictures.iter().all(|e| e.usage.is_shown());
                    assert_eq!(seen, s != Section::Unseen, "{}", c.title(i));
                }
            }
        }
        assert_eq!(reached.len(), 161);
        // 57 are never seen; four of them make up the three European language menus.
        assert_eq!(c.items(Section::Unseen).len(), 57 - 4 + 3);
        assert_eq!(c.items(Section::DownloadIcon).len(), 1);
        // The five the game writes with, and the page to write on.
        assert_eq!(c.items(Section::Fonts).len(), 6);
    }

    #[test]
    fn the_parts_of_a_menu() {
        let c = Catalogue::new();
        let main = c.menus.iter().position(|m| m.title == "Main menu").unwrap();
        let names = |part| -> Vec<&str> {
            let p = c.pictures(Item::Menu(main), part);
            p.iter().map(|e| e.name).collect()
        };
        let (top, bottom) = (names(Part::Top), names(Part::Bottom));
        assert_eq!((top.len(), bottom.len()), (1, 1));
        assert_eq!(names(Part::Both), [top[0], bottom[0]], "the top one first");
        assert_eq!(top, ["FrontEnd/Screen/ConceptTopBG"]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn selection_names() {
        let c = Catalogue::new();
        let title = |n: &str| c.parse(n).map(|s| (c.title(s.item), s.part, s.cell));
        assert_eq!(title("main MENU"), Some(("Main menu", Part::Both, None)));
        assert_eq!(
            title("frontend/screen/concepttopbg"),
            Some(("Main menu", Part::Top, None))
        );
        assert_eq!(
            title("HUD/Cell/HUD_Small#12"),
            Some(("Digits, countdown and GO!", Part::Both, Some(12)))
        );
        assert_eq!(
            title("Editor/Screen/HelpTopMockUp").map(|t| t.0),
            Some("Editor help, draft")
        );
        let text = c.parse("text#Hello #1").unwrap();
        assert_eq!(
            (text.item, text.text.as_deref()),
            (Item::Text, Some("Hello #1"))
        );
        assert_eq!(c.parse("Text").unwrap().text, None);
        for bad in [
            "",
            "nope",
            "Main menu#1",
            "HUD/Cell/HUD_Small#x",
            "download#0",
        ] {
            assert_eq!(c.parse(bad), None, "{bad}");
        }
        // Every picture can be asked for by its name.
        for e in &c.images {
            let s = c.parse(e.name).unwrap();
            let pictures = c.pictures(s.item, s.part);
            assert_eq!(pictures.len(), 1, "{}", e.name);
            assert_eq!(pictures[0].name, e.name);
        }
    }

    #[test]
    fn sentences_are_for_players() {
        let c = Catalogue::new();
        for e in &c.images {
            let s = where_shown(e);
            assert!(s.ends_with('.'), "{s}");
            assert_eq!(s.starts_with("Never seen"), !e.usage.is_shown(), "{s}");
            for word in ["Screen/", "Cell/", "BG", "::", "_"] {
                assert!(!s.contains(word), "{s}");
            }
        }
        let six = &c.images[c
            .image_named("FrontEnd/Screen/GenericSixButtonBottomBG")
            .unwrap()];
        let s = where_shown(six);
        assert!(
            s.contains("Main menu; ") && s.ends_with(" more."),
            "a long list is cut: {s}"
        );
    }

    #[test]
    fn colours_are_not_praised_beyond_what_is_known() {
        let c = Catalogue::new();
        let words = |name: &str, k| colour_words(&c.images[c.image_named(name).expect(name)], k);
        for e in &c.images {
            for k in 0..e.palettes.len() {
                let (word, sentence) = colour_words(e, k);
                assert!(sentence.ends_with('.') && !sentence.contains("::"));
                assert!(!sentence.contains(".."), "{sentence}");
                let ring = e.name == "Frontend/Cell/Loading";
                assert_eq!(word.is_none(), ring, "{}", e.name);
                // What is never shown is not shown in any colours.
                let claimed = sentence.contains("the game shows it in");
                assert!(!claimed || e.usage.is_shown(), "{}: {sentence}", e.name);
            }
        }
        assert!(words("Frontend/Cell/Loading", 0).1.contains("tints"));
        // Core knows of the magenta in these two.
        let medals = words("FE/Cell/LargeCopperSprites", 0);
        assert_eq!(medals.0, Some("a guess"));
        assert!(medals.1.contains("magenta"), "{}", medals.1);
        assert!(words("FE/Cell/shopsprites", 0).1.contains("magenta"));
        // Both screens' colours are the game's.
        for (name, _) in ALSO_IN_A_RACE {
            let e = &c.images[c.image_named(name).expect(name)];
            assert!(e.palettes[1..].iter().any(|p| p.title == "Race"), "{name}");
            assert_eq!(words(name, 1).0, Some("certain"));
            assert!(c.other_palettes(e).all(|p| p.title != "Race"));
        }
    }

    /// The logos at the start are no menus with texts and buttons.
    #[test]
    fn start_up_pages() {
        let c = Catalogue::new();
        let pages = c.images.iter().filter(|e| is_start_up_page(e));
        let pages: Vec<&str> = pages.map(|e| e.name).collect();
        assert_eq!(pages.len(), 7, "{pages:?}");
        for m in c.menus.iter().filter(|m| m.title.starts_with("Start-up")) {
            for name in [Some(m.top), m.bottom].into_iter().flatten() {
                assert!(pages.contains(&name), "{name}");
                let e = &c.images[c.image_named(name).expect(name)];
                assert_eq!(where_shown(e), START_UP);
            }
        }
    }

    #[test]
    fn other_palettes_fit_the_kind_and_do_not_repeat() {
        let c = Catalogue::new();
        for e in &c.images {
            for p in c.other_palettes(e) {
                assert_eq!(p.for_sprites, e.kind == ImageKind::Sprites, "{}", e.name);
                let source = PaletteSource::File(p.file.clone());
                assert!(e.palettes.iter().all(|o| o.source != source), "{}", e.name);
            }
        }
    }
}
