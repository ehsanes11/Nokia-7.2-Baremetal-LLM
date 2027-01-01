//! Flicker-free `#![no_std]`, `#![forbid(unsafe_code)]` modern dark chat UI
//! renderer for physical Nokia 7.2 (`1080×2340`, `Xrgb8888`, `stride = 4320`).
//!
//! Design principles for zero flicker on Normal Non-Cacheable scanout RAM:
//! - Never clears or redraws the whole screen after initial layout.
//! - Rounded-corner dark keycaps (`radius = 14 px`) are redrawn **surgically**
//!   one key at a time (`redraw_key_state`) only when its pressed state changes.
//! - The input bar is redrawn only when `PromptBuffer::revision()` changes.
//! - The top status bar updates in-place only on state / `tok/s` changes.
//! - The scrollable chat viewport (`y = 168..1464`) handles clean word-wrapped
//!   `USER:` and `AI:` streaming and scrolls strictly inside its own bounds.

#![forbid(unsafe_code)]

use crate::keyboard::{
    key_rect, rect_for_id, row_len, top_clr_rect, top_send_rect, KeyId, KeyRect, KeyStyle,
    PromptBuffer, CHAT_AREA_H, CHAT_AREA_Y, INPUT_BAR_H, INPUT_BAR_Y, INPUT_BOX_W, INPUT_BOX_X,
    INPUT_STRIP_Y, KB_TOP_Y, NOTCH_MARGIN_Y, SCREEN_HEIGHT, SCREEN_WIDTH, STATUS_BAR_H,
    STATUS_BAR_Y,
};
use fb_console::font8x16::{glyph_rows, GLYPH_HEIGHT, GLYPH_WIDTH};

pub const FB_STRIDE: usize = SCREEN_WIDTH * 4;
pub const FB_BYTES: usize = FB_STRIDE * SCREEN_HEIGHT;

/// `Xrgb8888` memory pixel order `[B, G, R, 0xFF]`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bgra(pub [u8; 4]);

impl Bgra {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([b, g, r, 0xFF])
    }
}

// Modern dark theme palette (GitHub Dark / Gboard Dark aesthetic)
pub const COL_BLACK: Bgra = Bgra::rgb(0, 0, 0);
pub const COL_CHAT_BG: Bgra = Bgra::rgb(13, 17, 23); // #0D1117
pub const COL_STATUS_BG: Bgra = Bgra::rgb(22, 27, 34); // #161B22
pub const COL_STATUS_LINE: Bgra = Bgra::rgb(48, 54, 61); // #30363D
pub const COL_INPUT_STRIP_BG: Bgra = Bgra::rgb(18, 22, 29); // #12161D
pub const COL_INPUT_BG: Bgra = Bgra::rgb(28, 33, 43); // #1C212B
pub const COL_INPUT_BORDER: Bgra = Bgra::rgb(56, 66, 84); // #384254
pub const COL_KB_BG: Bgra = Bgra::rgb(16, 19, 24); // #101318

pub const COL_KEY_NORMAL: Bgra = Bgra::rgb(37, 43, 54); // #252B36
pub const COL_KEY_SPECIAL: Bgra = Bgra::rgb(28, 33, 43); // #1C212B
pub const COL_KEY_DANGER: Bgra = Bgra::rgb(78, 34, 42); // #4E222A
pub const COL_KEY_ACCENT: Bgra = Bgra::rgb(31, 136, 61); // #1F883D
pub const COL_KEY_PRESSED: Bgra = Bgra::rgb(56, 139, 253); // #388BFD
pub const COL_KEY_BORDER: Bgra = Bgra::rgb(64, 74, 92); // #404A5C
pub const COL_KEY_TOP_EDGE: Bgra = Bgra::rgb(82, 94, 114); // subtle top bevel

pub const COL_TEXT_PRIMARY: Bgra = Bgra::rgb(240, 246, 252); // #F0F6FC
pub const COL_TEXT_MUTED: Bgra = Bgra::rgb(139, 148, 158); // #8B949E
pub const COL_USER_TAG: Bgra = Bgra::rgb(88, 166, 255); // #58A6FF
pub const COL_AI_TAG: Bgra = Bgra::rgb(63, 185, 80); // #3FB950
pub const COL_AI_TEXT: Bgra = Bgra::rgb(230, 237, 243); // #E6EDF3
pub const COL_AMBER: Bgra = Bgra::rgb(210, 153, 34); // #D29922
pub const COL_CYAN: Bgra = Bgra::rgb(57, 211, 200); // #39D3C8

/// Fast horizontal span fill (single scanline, clipped to screen bounds).
#[inline]
pub fn fill_span(fb: &mut [u8], y: usize, x0: usize, x1: usize, col: Bgra) {
    if y >= SCREEN_HEIGHT || x0 >= x1 {
        return;
    }
    let sx = x0.min(SCREEN_WIDTH);
    let ex = x1.min(SCREEN_WIDTH);
    let row_off = y * FB_STRIDE;
    for x in sx..ex {
        let off = row_off + x * 4;
        fb[off..off + 4].copy_from_slice(&col.0);
    }
}

/// Fast solid rectangle fill.
pub fn fill_rect(fb: &mut [u8], x: usize, y: usize, w: usize, h: usize, col: Bgra) {
    let x1 = x.saturating_add(w).min(SCREEN_WIDTH);
    let y1 = y.saturating_add(h).min(SCREEN_HEIGHT);
    for row in y..y1 {
        fill_span(fb, row, x, x1, col);
    }
}

/// Integer corner inset for a quarter-circle of radius `r` at row distance `dy` from edge.
const fn corner_inset(r: usize, dy: usize) -> usize {
    if dy >= r {
        return 0;
    }
    let d = r - dy;
    let r2 = r * r;
    let d2 = d * d;
    if d2 >= r2 {
        return r;
    }
    // Smallest `inset` where `(r - inset)^2 + d^2 <= r^2`
    let target = r2 - d2;
    let mut k = 0usize;
    while (k + 1) * (k + 1) <= target {
        k += 1;
    }
    r - k
}

/// Draw a modern rounded-corner rectangle with 2 px border and optional subtle top bevel,
/// writing each row strictly once from left to right (zero overdraw flicker!).
#[allow(clippy::too_many_arguments)]
pub fn draw_rounded_box(
    fb: &mut [u8],
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    radius: usize,
    bg: Bgra,
    border: Bgra,
    top_edge: Bgra,
    fill: Bgra,
) {
    if w < 6 || h < 6 {
        return;
    }
    let r = radius.min(w / 2).min(h / 2);
    for ry in 0..h {
        let py = y + ry;
        if py >= SCREEN_HEIGHT {
            break;
        }
        let dist_edge = ry.min(h - 1 - ry);
        let inset = corner_inset(r, dist_edge);
        let ox0 = x + inset;
        let ox1 = x + w - inset;

        // Paint outer corner backdrop cleanly so rounded edges stay crisp.
        if inset > 0 {
            fill_span(fb, py, x, ox0, bg);
            fill_span(fb, py, ox1, x + w, bg);
        }

        if ry < 2 {
            fill_span(fb, py, ox0, ox1, top_edge);
        } else if ry >= h - 2 {
            fill_span(fb, py, ox0, ox1, border);
        } else {
            let ix0 = (ox0 + 2).min(ox1);
            let ix1 = ox1.saturating_sub(2).max(ix0);
            fill_span(fb, py, ox0, ix0, border);
            fill_span(fb, py, ix0, ix1, fill);
            fill_span(fb, py, ix1, ox1, border);
        }
    }
}

/// Render crisp scaled ASCII string starting at `(x, y)` (transparent background).
pub fn draw_text_at(fb: &mut [u8], x: usize, y: usize, text: &str, scale: usize, fg: Bgra) {
    let gw = GLYPH_WIDTH * scale;
    for (ci, ch) in text.bytes().enumerate() {
        let gx = x + ci * gw;
        if gx + gw > SCREEN_WIDTH {
            break;
        }
        let rows = glyph_rows(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for bit in 0..GLYPH_WIDTH {
                if (bits & (0x80 >> bit)) != 0 {
                    fill_rect(fb, gx + bit * scale, y + ry * scale, scale, scale, fg);
                }
            }
        }
    }
}

/// Render a single character cell with solid opaque background (no clearing flash).
pub fn draw_char_opaque(
    fb: &mut [u8],
    x: usize,
    y: usize,
    ch: u8,
    scale: usize,
    fg: Bgra,
    bg: Bgra,
) {
    let rows = glyph_rows(ch);
    for (ry, &bits) in rows.iter().enumerate() {
        for sy in 0..scale {
            let py = y + ry * scale + sy;
            if py >= SCREEN_HEIGHT {
                continue;
            }
            let row_off = py * FB_STRIDE;
            for bit in 0..GLYPH_WIDTH {
                let col = if (bits & (0x80 >> bit)) != 0 { fg } else { bg };
                let bx = x + bit * scale;
                for sx in 0..scale {
                    let px = bx + sx;
                    if px < SCREEN_WIDTH {
                        let off = row_off + px * 4;
                        fb[off..off + 4].copy_from_slice(&col.0);
                    }
                }
            }
        }
    }
}

/// Render centered scaled ASCII label inside `(rx, ry, rw, rh)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_label_centered(
    fb: &mut [u8],
    rx: usize,
    ry: usize,
    rw: usize,
    rh: usize,
    label: &str,
    scale: usize,
    fg: Bgra,
) {
    let gw = GLYPH_WIDTH * scale;
    let gh = GLYPH_HEIGHT * scale;
    let text_w = label.len() * gw;
    let start_x = rx + rw.saturating_sub(text_w) / 2;
    let start_y = ry + rh.saturating_sub(gh) / 2;
    draw_text_at(fb, start_x, start_y, label, scale, fg);
}

/// Draw a single rounded dark keycap cleanly (used both for initial draw and
/// surgical zero-flicker press/release updates).
pub fn draw_keycap(fb: &mut [u8], rect: KeyRect, pressed: bool, backdrop: Bgra) {
    let fill = if pressed {
        COL_KEY_PRESSED
    } else {
        match rect.style {
            KeyStyle::Normal => COL_KEY_NORMAL,
            KeyStyle::Special => COL_KEY_SPECIAL,
            KeyStyle::Danger => COL_KEY_DANGER,
            KeyStyle::Accent => COL_KEY_ACCENT,
        }
    };
    let top_edge = if pressed {
        COL_TEXT_PRIMARY
    } else if rect.style == KeyStyle::Accent {
        COL_AI_TAG
    } else {
        COL_KEY_TOP_EDGE
    };
    let radius = if rect.h <= 80 { 14 } else { 18 };
    draw_rounded_box(
        fb,
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        backdrop,
        COL_KEY_BORDER,
        top_edge,
        fill,
    );
    let scale = if rect.label.len() > 3 || rect.h <= 80 {
        2
    } else {
        3
    };
    draw_label_centered(
        fb,
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        rect.label,
        scale,
        COL_TEXT_PRIMARY,
    );
}

/// Surgically redraw ONLY one button by `KeyId` (zero flicker!).
pub fn redraw_single_key(fb: &mut [u8], id: KeyId, sym_mode: bool, pressed: bool) {
    if let Some(rect) = rect_for_id(id, sym_mode) {
        let backdrop = match id {
            KeyId::TopClr | KeyId::TopSend => COL_INPUT_STRIP_BG,
            KeyId::Grid { .. } => COL_KB_BG,
        };
        draw_keycap(fb, rect, pressed, backdrop);
    }
}

/// Redraw ONLY the prompt input text field (called only when `prompt.revision()` changed).
pub fn redraw_input_box(fb: &mut [u8], prompt: &PromptBuffer) {
    draw_rounded_box(
        fb,
        INPUT_BOX_X,
        INPUT_BAR_Y,
        INPUT_BOX_W,
        INPUT_BAR_H,
        14,
        COL_INPUT_STRIP_BG,
        COL_INPUT_BORDER,
        COL_INPUT_BORDER,
        COL_INPUT_BG,
    );
    let inner_x = INPUT_BOX_X + 18;
    let inner_y = INPUT_BAR_Y + (INPUT_BAR_H - GLYPH_HEIGHT * 2) / 2;
    if prompt.is_empty() {
        draw_text_at(
            fb,
            inner_x,
            inner_y,
            "Ask SmolLM2 anything...",
            2,
            COL_TEXT_MUTED,
        );
    } else {
        // Fit up to 42 chars + cursor '_' inside 700 px (43 * 16 = 688 px).
        let text = prompt.as_str();
        let vis = if text.len() > 42 {
            &text[text.len() - 42..]
        } else {
            text
        };
        draw_text_at(fb, inner_x, inner_y, vis, 2, COL_TEXT_PRIMARY);
        let cur_x = inner_x + vis.len() * (GLYPH_WIDTH * 2) + 2;
        fill_rect(
            fb,
            cur_x,
            inner_y + 2,
            4,
            GLYPH_HEIGHT * 2 - 4,
            COL_USER_TAG,
        );
    }
}

/// Draw the compact top status bar (`y = 104..168`) showing left title and right live metric.
pub fn draw_status_bar(fb: &mut [u8], left_text: &str, right_text: &str, right_color: Bgra) {
    fill_rect(
        fb,
        0,
        STATUS_BAR_Y,
        SCREEN_WIDTH,
        STATUS_BAR_H - 2,
        COL_STATUS_BG,
    );
    fill_rect(
        fb,
        0,
        STATUS_BAR_Y + STATUS_BAR_H - 2,
        SCREEN_WIDTH,
        2,
        COL_STATUS_LINE,
    );
    let text_y = STATUS_BAR_Y + (STATUS_BAR_H - 2 - GLYPH_HEIGHT * 2) / 2;
    draw_text_at(fb, 24, text_y, left_text, 2, COL_TEXT_PRIMARY);

    let rw = right_text.len() * (GLYPH_WIDTH * 2);
    let rx = SCREEN_WIDTH.saturating_sub(rw + 24);
    draw_text_at(fb, rx, text_y, right_text, 2, right_color);
}

/// Draw the full lower input strip + 4-row keyboard ONCE (at startup or `123 <-> ABC` toggle).
pub fn draw_keyboard_and_bar(
    fb: &mut [u8],
    prompt: &PromptBuffer,
    sym_mode: bool,
    active_key: Option<KeyId>,
) {
    fill_rect(
        fb,
        0,
        INPUT_STRIP_Y,
        SCREEN_WIDTH,
        KB_TOP_Y - INPUT_STRIP_Y,
        COL_INPUT_STRIP_BG,
    );
    fill_rect(fb, 0, INPUT_STRIP_Y, SCREEN_WIDTH, 2, COL_STATUS_LINE);
    fill_rect(
        fb,
        0,
        KB_TOP_Y - 12,
        SCREEN_WIDTH,
        SCREEN_HEIGHT - (KB_TOP_Y - 12),
        COL_KB_BG,
    );

    redraw_input_box(fb, prompt);
    draw_keycap(
        fb,
        top_clr_rect(),
        active_key == Some(KeyId::TopClr),
        COL_INPUT_STRIP_BG,
    );
    draw_keycap(
        fb,
        top_send_rect(),
        active_key == Some(KeyId::TopSend),
        COL_INPUT_STRIP_BG,
    );

    for row in 0..4 {
        let cols = row_len(row, sym_mode);
        for col in 0..cols {
            if let Some(rect) = key_rect(row, col, sym_mode) {
                draw_keycap(
                    fb,
                    rect,
                    active_key == Some(KeyId::Grid { row, col }),
                    COL_KB_BG,
                );
            }
        }
    }
}

/// Display column width of a mapped character.
const fn mapped_char_len(ch: char) -> usize {
    if ch == '\u{2026}' {
        3
    } else {
        1
    }
}

/// Clear the notch top margin (`y = 0..104`) and chat viewport (`y = 168..1464`).
pub fn clear_notch_and_chat(fb: &mut [u8]) {
    fill_rect(fb, 0, 0, SCREEN_WIDTH, NOTCH_MARGIN_Y, COL_BLACK);
    fill_rect(fb, 0, CHAT_AREA_Y, SCREEN_WIDTH, CHAT_AREA_H, COL_CHAT_BG);
}

/// Scrollable, word-wrapping bare-metal chat log strictly confined to
/// `y = CHAT_AREA_Y..INPUT_STRIP_Y` (`168..1464`). Never touches the status bar,
/// input bar, or keyboard!
pub struct ChatViewport {
    col: usize,
    row: usize,
    cols: usize,
    rows: usize,
    pad_x: usize,
    pad_y: usize,
    cell_w: usize,
    cell_h: usize,
    scale: usize,
}

impl Default for ChatViewport {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatViewport {
    pub const fn new() -> Self {
        let scale = 2;
        let pad_x = 24;
        let pad_y = 12;
        let cell_w = GLYPH_WIDTH * scale; // 16 px
        let cell_h = GLYPH_HEIGHT * scale + 4; // 36 px line pitch for comfortable reading
        let cols = (SCREEN_WIDTH - 2 * pad_x) / cell_w; // 64 cols
        let rows = (CHAT_AREA_H - 2 * pad_y) / cell_h; // 35 rows
        Self {
            col: 0,
            row: 0,
            cols,
            rows,
            pad_x,
            pad_y,
            cell_w,
            cell_h,
            scale,
        }
    }

    pub fn clear(&mut self, fb: &mut [u8]) {
        fill_rect(fb, 0, CHAT_AREA_Y, SCREEN_WIDTH, CHAT_AREA_H, COL_CHAT_BG);
        self.col = 0;
        self.row = 0;
    }

    pub fn newline(&mut self, fb: &mut [u8]) {
        self.col = 0;
        if self.row + 1 < self.rows {
            self.row += 1;
        } else {
            self.scroll_one_row(fb);
        }
    }

    /// Write UTF-8 text with clean word wrapping and graceful ASCII mapping for
    /// common Unicode punctuation (curly quotes, dashes, non-breaking spaces).
    pub fn write_wrapped(&mut self, fb: &mut [u8], text: &str, fg: Bgra) {
        let mut iter = text.char_indices().peekable();
        while let Some((start, ch)) = iter.next() {
            match ch {
                '\r' => continue,
                '\n' => {
                    self.newline(fb);
                    continue;
                }
                ' ' | '\t' | '\u{00A0}' => {
                    if self.col > 0 && self.col < self.cols {
                        self.put_byte(fb, b' ', fg);
                    }
                    continue;
                }
                _ => {}
            }
            let mut end = start + ch.len_utf8();
            let mut word_cols = mapped_char_len(ch);
            while let Some(&(next_i, next_ch)) = iter.peek() {
                if matches!(next_ch, ' ' | '\t' | '\n' | '\r' | '\u{00A0}') {
                    break;
                }
                end = next_i + next_ch.len_utf8();
                word_cols += mapped_char_len(next_ch);
                iter.next();
            }
            if self.col > 0 && word_cols <= self.cols && self.col + word_cols > self.cols {
                self.newline(fb);
            }
            for wch in text[start..end].chars() {
                self.put_char_mapped(fb, wch, fg);
            }
        }
    }

    fn put_char_mapped(&mut self, fb: &mut [u8], ch: char, fg: Bgra) {
        match ch {
            '\u{2018}' | '\u{2019}' => self.put_byte(fb, b'\'', fg),
            '\u{201C}' | '\u{201D}' => self.put_byte(fb, b'"', fg),
            '\u{2013}' | '\u{2014}' => self.put_byte(fb, b'-', fg),
            '\u{2022}' => self.put_byte(fb, b'*', fg),
            '\u{2026}' => {
                self.put_byte(fb, b'.', fg);
                self.put_byte(fb, b'.', fg);
                self.put_byte(fb, b'.', fg);
            }
            c if c.is_ascii() && (0x20..=0x7E).contains(&(c as u32)) => {
                self.put_byte(fb, c as u8, fg);
            }
            _ => self.put_byte(fb, b'?', fg),
        }
    }

    /// Write a single streamed token chunk immediately (wrapping cleanly if needed).
    pub fn write_stream_chunk(&mut self, fb: &mut [u8], chunk: &str, fg: Bgra) {
        self.write_wrapped(fb, chunk, fg);
    }

    /// Write a `USER: <prompt>` entry with subtle top spacing and distinct tag color.
    pub fn write_user_message(&mut self, fb: &mut [u8], text: &str) {
        if self.col != 0 {
            self.newline(fb);
        }
        if self.row > 0 {
            self.newline(fb);
        }
        self.write_wrapped(fb, "USER: ", COL_USER_TAG);
        self.write_wrapped(fb, text, COL_TEXT_PRIMARY);
        self.newline(fb);
    }

    /// Start an `AI: ` streaming line.
    pub fn begin_ai_message(&mut self, fb: &mut [u8]) {
        if self.col != 0 {
            self.newline(fb);
        }
        self.write_wrapped(fb, "AI: ", COL_AI_TAG);
    }

    fn put_byte(&mut self, fb: &mut [u8], ch: u8, fg: Bgra) {
        if self.col >= self.cols {
            self.newline(fb);
        }
        let x = self.pad_x + self.col * self.cell_w;
        let y = CHAT_AREA_Y + self.pad_y + self.row * self.cell_h;
        draw_char_opaque(fb, x, y, ch, self.scale, fg, COL_CHAT_BG);
        self.col += 1;
    }

    fn scroll_one_row(&mut self, fb: &mut [u8]) {
        let top_y = CHAT_AREA_Y + self.pad_y;
        let total_h = self.rows * self.cell_h;
        let shift_bytes = self.cell_h * FB_STRIDE;
        let copy_bytes = (total_h - self.cell_h) * FB_STRIDE;
        let base_off = top_y * FB_STRIDE;
        fb.copy_within(
            base_off + shift_bytes..base_off + shift_bytes + copy_bytes,
            base_off,
        );

        let clear_y = top_y + total_h - self.cell_h;
        fill_rect(fb, 0, clear_y, SCREEN_WIDTH, self.cell_h, COL_CHAT_BG);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec;

    #[test]
    fn renders_rounded_key_status_bar_and_chat_without_oob() {
        let mut fb = vec![0u8; FB_BYTES];
        clear_notch_and_chat(&mut fb);
        draw_status_bar(&mut fb, "SmolLM2-360M | 8c", "11.8 tok/s", COL_AI_TAG);
        let mut prompt = PromptBuffer::new();
        prompt.push_ascii(b'h');
        prompt.push_ascii(b'i');
        draw_keyboard_and_bar(&mut fb, &prompt, false, None);
        redraw_single_key(&mut fb, KeyId::Grid { row: 0, col: 0 }, false, true);
        redraw_single_key(&mut fb, KeyId::Grid { row: 0, col: 0 }, false, false);

        let mut chat = ChatViewport::new();
        chat.write_user_message(&mut fb, "hello nokia");
        chat.begin_ai_message(&mut fb);
        chat.write_stream_chunk(&mut fb, "Hello from bare-metal SDM660!", COL_AI_TEXT);

        // Verify notch remains pure black and keyboard region was painted.
        assert_eq!(&fb[0..4], &COL_BLACK.0);
        let kb_off = (KB_TOP_Y + 20) * FB_STRIDE + 50 * 4;
        assert_ne!(&fb[kb_off..kb_off + 4], &COL_BLACK.0);
    }
}
