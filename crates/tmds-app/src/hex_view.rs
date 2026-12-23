//! Virtualized hex dump: only the visible rows are formatted each frame (`ScrollArea::show_rows`).
//!
//! egui lays out in `f32` points. A 32 MiB file is 2 Mi rows of ~16 pt, about 3.4e7 pt, where
//! `f32` steps are already 2-4 pt, so rows would jitter. The data is therefore shown in pages of
//! [`PAGE_BYTES`] (256 Ki rows, about 4.5e6 pt, sub-pixel precision), with page buttons and a
//! go-to-offset box that picks the page and the scroll position.

use std::fmt::Write as _;

use eframe::egui;

pub const BYTES_PER_ROW: usize = 16;
pub const PAGE_BYTES: usize = 4 * 1024 * 1024;
const ROWS_PER_PAGE: usize = PAGE_BYTES / BYTES_PER_ROW;

#[derive(Default)]
pub struct HexView {
    page: usize,
    goto_text: String,
    goto_error: Option<String>,
    /// Scroll position (in points) to apply on the next frame.
    pending_scroll: Option<f32>,
    /// Offset to highlight after a go-to.
    highlight: Option<usize>,
}

impl HexView {
    /// Back to the top, e.g. when another entry is selected.
    pub fn reset(&mut self) {
        *self = Self {
            goto_text: std::mem::take(&mut self.goto_text),
            pending_scroll: Some(0.0),
            ..Self::default()
        };
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, data: &[u8]) {
        let pages = data.len().div_ceil(PAGE_BYTES).max(1);
        self.page = self.page.min(pages - 1);

        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        let row_pitch = row_height + ui.spacing().item_spacing.y;

        let controls = |ui: &mut egui::Ui| {
            ui.label("Go to offset:");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.goto_text)
                    .desired_width(110.0)
                    .hint_text("0x1234 or 4660"),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Go").clicked() || enter {
                match parse_offset(&self.goto_text) {
                    Some(off) if off < data.len() => {
                        self.page = off / PAGE_BYTES;
                        let row = (off % PAGE_BYTES) / BYTES_PER_ROW;
                        // Leave a few rows of context above the target.
                        self.pending_scroll = Some(row.saturating_sub(4) as f32 * row_pitch);
                        self.highlight = Some(off);
                        self.goto_error = None;
                    }
                    Some(_) => self.goto_error = Some("past the end".to_owned()),
                    None => self.goto_error = Some("not a number".to_owned()),
                }
            }
            if let Some(err) = &self.goto_error {
                ui.colored_label(ui.visuals().error_fg_color, err);
            }

            if pages > 1 {
                ui.separator();
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("< Prev"))
                    .clicked()
                {
                    self.page -= 1;
                    self.pending_scroll = Some(0.0);
                }
                let start = self.page * PAGE_BYTES;
                let end = data.len().min(start + PAGE_BYTES);
                ui.label(format!(
                    "Page {}/{pages}  (0x{start:08X}..0x{end:08X})",
                    self.page + 1
                ));
                if ui
                    .add_enabled(self.page + 1 < pages, egui::Button::new("Next >"))
                    .clicked()
                {
                    self.page += 1;
                    self.pending_scroll = Some(0.0);
                }
            }
        };
        if crate::viewers::on_a_phone(ui) {
            ui.horizontal_wrapped(controls);
        } else {
            ui.horizontal(controls);
        }
        ui.separator();

        let page_start = self.page * PAGE_BYTES;
        let page = data
            .get(page_start..data.len().min(page_start + PAGE_BYTES))
            .unwrap_or(&[]);
        let rows = page.len().div_ceil(BYTES_PER_ROW);
        debug_assert!(rows <= ROWS_PER_PAGE);

        let mut area = egui::ScrollArea::both()
            .id_salt("hex_view")
            .auto_shrink([false, false]);
        if let Some(y) = self.pending_scroll.take() {
            area = area.vertical_scroll_offset(y);
        }

        let highlight = self.highlight;
        let highlight_color = ui.visuals().selection.bg_fill;
        let mut line = String::with_capacity(80);
        area.show_rows(ui, row_height, rows, |ui, range| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for row in range {
                let row_off = row * BYTES_PER_ROW;
                let bytes = page
                    .get(row_off..page.len().min(row_off + BYTES_PER_ROW))
                    .unwrap_or(&[]);
                let abs = page_start + row_off;
                format_row(&mut line, abs, bytes);
                let mut text = egui::RichText::new(line.as_str()).monospace();
                if highlight.is_some_and(|h| h / BYTES_PER_ROW == abs / BYTES_PER_ROW) {
                    text = text.background_color(highlight_color);
                }
                ui.label(text);
            }
        });
    }
}

/// `00001230  41 42 ...  |AB..|`
pub fn format_row(out: &mut String, offset: usize, bytes: &[u8]) {
    out.clear();
    let _ = write!(out, "{offset:08X}  ");
    for i in 0..BYTES_PER_ROW {
        match bytes.get(i) {
            Some(b) => {
                let _ = write!(out, "{b:02X} ");
            }
            None => out.push_str("   "),
        }
        if i == 7 {
            out.push(' ');
        }
    }
    out.push_str(" |");
    for &b in bytes {
        out.push(if b.is_ascii_graphic() || b == b' ' {
            b as char
        } else {
            '.'
        });
    }
    out.push('|');
}

/// `"0x1F"`, `"1fh"`, `"$1F"` -> 31 (hex); plain digits are decimal.
pub fn parse_offset(text: &str) -> Option<usize> {
    let t = text.trim().replace('_', "");
    let lower = t.to_ascii_lowercase();
    if let Some(hex) = lower
        .strip_prefix("0x")
        .or_else(|| lower.strip_prefix('$'))
        .or_else(|| lower.strip_suffix('h'))
    {
        usize::from_str_radix(hex, 16).ok()
    } else {
        lower.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_format() {
        let mut s = String::new();
        format_row(&mut s, 0x10, b"AB\x00\xFFxyz");
        assert_eq!(
            s,
            "00000010  41 42 00 FF 78 79 7A                              |AB..xyz|"
        );
        format_row(&mut s, 0, &[0u8; 16]);
        assert_eq!(
            s,
            "00000000  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00  |................|"
        );
    }

    #[test]
    fn offsets() {
        assert_eq!(parse_offset("0x1F"), Some(31));
        assert_eq!(parse_offset("$1f"), Some(31));
        assert_eq!(parse_offset("1Fh"), Some(31));
        assert_eq!(parse_offset(" 31 "), Some(31));
        assert_eq!(parse_offset("0x1_0000"), Some(0x10000));
        assert_eq!(parse_offset("zz"), None);
        assert_eq!(parse_offset(""), None);
    }
}
