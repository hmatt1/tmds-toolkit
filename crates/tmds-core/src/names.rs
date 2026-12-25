//! What a name may be that is written into our own files: a driver's (`docs/formats/studio-ghost.md` 2.2), a block's or its author's
//! (`docs/studio/own-blocks.md` 1).

/// The most characters of a name, and the most bytes: a ghost has one byte for its length.
pub const MAX_NAME: usize = 64;
pub const MAX_NAME_BYTES: usize = 255;

/// Whether a text can be a name: 1 to [`MAX_NAME`] characters in at most [`MAX_NAME_BYTES`] bytes of UTF-8, without any
/// character of this list, which is the format's and does not change with new versions of Unicode:
///
/// - control characters: U+0000 to 001F, 007F to 009F;
/// - what turns the direction of text or cannot be seen: U+061C, 200B, 200E, 200F, 2028 to 202E, 2060 to 206F, FEFF, FFF9 to FFFB,
///   E0000 to E007F;
/// - at either end also spaces and joiners: U+0020, 00A0, 1680, 2000 to 200D, 202F, 205F, 3000.
pub fn is_name(s: &str) -> bool {
    let not_at_an_end = |c: char| {
        matches!(
            c,
            ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200D}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    };
    (1..=MAX_NAME).contains(&s.chars().count())
        && s.len() <= MAX_NAME_BYTES
        && !s.chars().any(is_never_in_a_name)
        && !s.starts_with(not_at_an_end)
        && !s.ends_with(not_at_an_end)
}

/// Control characters, and those that turn the direction of a text or cannot be seen. A text of a stranger is shown without them.
pub fn is_never_in_a_name(c: char) -> bool {
    matches!(c, '\0'..='\u{1F}' | '\u{7F}'..='\u{9F}' | '\u{61C}' | '\u{200B}' | '\u{200E}' | '\u{200F}')
        || matches!(c, '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}')
        || matches!(c, '\u{E0000}'..='\u{E007F}')
}
