//! Pure `#![no_std]`, `#![forbid(unsafe_code)]` on-screen QWERTY / `123` touch
//! keyboard layout, hit-tester, and bounded prompt input buffer for Nokia 7.2
//! (`1080×2340` portrait display).

#![forbid(unsafe_code)]

pub const SCREEN_WIDTH: usize = 1080;
pub const SCREEN_HEIGHT: usize = 2340;
pub const INPUT_BAR_Y: usize = 1484;
pub const INPUT_BAR_H: usize = 76;
pub const INPUT_BOX_X: usize = 20;
pub const INPUT_BOX_W: usize = 820;
pub const TOP_SEND_X: usize = 860;
pub const TOP_SEND_W: usize = 200;

pub const KB_TOP_Y: usize = 1580;
pub const KB_ROW_PITCH: usize = 170;
pub const KB_KEY_H: usize = 150;
pub const KB_PAD: usize = 10;

pub const MAX_PROMPT_BYTES: usize = 240;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyAction {
    Char(u8),
    Backspace,
    ToggleSym,
    Send,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub label: &'static str,
    pub action: KeyAction,
    pub is_accent: bool,
}

impl KeyRect {
    pub const fn contains(&self, px: usize, py: usize) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Identifies a unique button on the keyboard (for visual press highlight).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyId {
    TopSend,
    Grid { row: usize, col: usize },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyHit {
    pub id: KeyId,
    pub rect: KeyRect,
}

const ALPHA_ROWS: [&[(&str, KeyAction)]; 4] = [
    &[
        ("Q", KeyAction::Char(b'q')),
        ("W", KeyAction::Char(b'w')),
        ("E", KeyAction::Char(b'e')),
        ("R", KeyAction::Char(b'r')),
        ("T", KeyAction::Char(b't')),
        ("Y", KeyAction::Char(b'y')),
        ("U", KeyAction::Char(b'u')),
        ("I", KeyAction::Char(b'i')),
        ("O", KeyAction::Char(b'o')),
        ("P", KeyAction::Char(b'p')),
    ],
    &[
        ("A", KeyAction::Char(b'a')),
        ("S", KeyAction::Char(b's')),
        ("D", KeyAction::Char(b'd')),
        ("F", KeyAction::Char(b'f')),
        ("G", KeyAction::Char(b'g')),
        ("H", KeyAction::Char(b'h')),
        ("J", KeyAction::Char(b'j')),
        ("K", KeyAction::Char(b'k')),
        ("L", KeyAction::Char(b'l')),
    ],
    &[
        ("Z", KeyAction::Char(b'z')),
        ("X", KeyAction::Char(b'x')),
        ("C", KeyAction::Char(b'c')),
        ("V", KeyAction::Char(b'v')),
        ("B", KeyAction::Char(b'b')),
        ("N", KeyAction::Char(b'n')),
        ("M", KeyAction::Char(b'm')),
        ("?", KeyAction::Char(b'?')),
        ("DEL", KeyAction::Backspace),
    ],
    &[
        ("123", KeyAction::ToggleSym),
        ("SPACE", KeyAction::Char(b' ')),
        (".", KeyAction::Char(b'.')),
        ("SEND", KeyAction::Send),
    ],
];

const SYM_ROWS: [&[(&str, KeyAction)]; 4] = [
    &[
        ("1", KeyAction::Char(b'1')),
        ("2", KeyAction::Char(b'2')),
        ("3", KeyAction::Char(b'3')),
        ("4", KeyAction::Char(b'4')),
        ("5", KeyAction::Char(b'5')),
        ("6", KeyAction::Char(b'6')),
        ("7", KeyAction::Char(b'7')),
        ("8", KeyAction::Char(b'8')),
        ("9", KeyAction::Char(b'9')),
        ("0", KeyAction::Char(b'0')),
    ],
    &[
        ("-", KeyAction::Char(b'-')),
        ("/", KeyAction::Char(b'/')),
        (":", KeyAction::Char(b':')),
        (";", KeyAction::Char(b';')),
        ("(", KeyAction::Char(b'(')),
        (")", KeyAction::Char(b')')),
        (",", KeyAction::Char(b',')),
        ("!", KeyAction::Char(b'!')),
        ("@", KeyAction::Char(b'@')),
    ],
    &[
        ("'", KeyAction::Char(b'\'')),
        ("\"", KeyAction::Char(b'"')),
        ("+", KeyAction::Char(b'+')),
        ("=", KeyAction::Char(b'=')),
        ("*", KeyAction::Char(b'*')),
        ("#", KeyAction::Char(b'#')),
        ("%", KeyAction::Char(b'%')),
        ("?", KeyAction::Char(b'?')),
        ("DEL", KeyAction::Backspace),
    ],
    &[
        ("ABC", KeyAction::ToggleSym),
        ("SPACE", KeyAction::Char(b' ')),
        (".", KeyAction::Char(b'.')),
        ("SEND", KeyAction::Send),
    ],
];

/// Top-right `SEND` button next to the prompt input box.
pub const fn top_send_rect() -> KeyRect {
    KeyRect {
        x: TOP_SEND_X,
        y: INPUT_BAR_Y,
        w: TOP_SEND_W,
        h: INPUT_BAR_H,
        label: "SEND",
        action: KeyAction::Send,
        is_accent: true,
    }
}

/// Compute the exact rectangle for keyboard key `(row, col)` in `sym_mode`.
pub fn key_rect(row: usize, col: usize, sym_mode: bool) -> Option<KeyRect> {
    let table = if sym_mode { &SYM_ROWS } else { &ALPHA_ROWS };
    let keys = *table.get(row)?;
    let (label, action) = *keys.get(col)?;
    let y = KB_TOP_Y + row * KB_ROW_PITCH;
    let is_accent = matches!(action, KeyAction::Send);

    // Row 3 gives `SPACE` extra width for comfortable thumb typing.
    if row == 3 {
        // Total width = 1080; 5 gaps of 10 px = 50 px -> 1030 px across 4 keys.
        let widths = [170usize, 500, 140, 220];
        let mut x = KB_PAD;
        for w in widths.iter().take(col) {
            x += *w + KB_PAD;
        }
        return Some(KeyRect {
            x,
            y,
            w: widths[col],
            h: KB_KEY_H,
            label,
            action,
            is_accent,
        });
    }

    let cols = keys.len();
    let total_pad = KB_PAD * (cols + 1);
    let key_w = (SCREEN_WIDTH - total_pad) / cols;
    let row_used = total_pad + cols * key_w;
    let left_margin = KB_PAD + (SCREEN_WIDTH - row_used) / 2;
    let x = left_margin + col * (key_w + KB_PAD);
    Some(KeyRect {
        x,
        y,
        w: key_w,
        h: KB_KEY_H,
        label,
        action,
        is_accent,
    })
}

/// Number of keys in keyboard row `row`.
pub fn row_len(row: usize, sym_mode: bool) -> usize {
    let table = if sym_mode { &SYM_ROWS } else { &ALPHA_ROWS };
    table.get(row).map_or(0, |r| r.len())
}

/// Map a screen touch coordinate `(x, y)` to a keyboard/send button hit.
pub fn hit_test(x: u16, y: u16, sym_mode: bool) -> Option<KeyHit> {
    let px = usize::from(x);
    let py = usize::from(y);
    let top_send = top_send_rect();
    if top_send.contains(px, py) {
        return Some(KeyHit {
            id: KeyId::TopSend,
            rect: top_send,
        });
    }
    for row in 0..4 {
        let cols = row_len(row, sym_mode);
        for col in 0..cols {
            if let Some(rect) = key_rect(row, col, sym_mode) {
                if rect.contains(px, py) {
                    return Some(KeyHit {
                        id: KeyId::Grid { row, col },
                        rect,
                    });
                }
            }
        }
    }
    None
}

/// Fixed-capacity `#![no_std]` ASCII prompt input buffer.
pub struct PromptBuffer {
    buf: [u8; MAX_PROMPT_BYTES],
    len: usize,
}

impl Default for PromptBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptBuffer {
    pub const fn new() -> Self {
        Self {
            buf: [0u8; MAX_PROMPT_BYTES],
            len: 0,
        }
    }

    pub fn push_ascii(&mut self, ch: u8) -> bool {
        if self.len >= MAX_PROMPT_BYTES || !(0x20..=0x7E).contains(&ch) {
            return false;
        }
        self.buf[self.len] = ch;
        self.len += 1;
        true
    }

    pub fn pop(&mut self) -> bool {
        if self.len == 0 {
            return false;
        }
        self.len -= 1;
        true
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_tests_qwerty_sym_toggle_del_space_and_send() {
        // Center of 'Q' (row 0, col 0)
        let q = key_rect(0, 0, false).unwrap();
        let hit_q = hit_test((q.x + q.w / 2) as u16, (q.y + q.h / 2) as u16, false).unwrap();
        assert_eq!(hit_q.rect.action, KeyAction::Char(b'q'));
        assert_eq!(hit_q.id, KeyId::Grid { row: 0, col: 0 });

        // Same coordinate in symbol mode gives '1'
        let hit_1 = hit_test((q.x + q.w / 2) as u16, (q.y + q.h / 2) as u16, true).unwrap();
        assert_eq!(hit_1.rect.action, KeyAction::Char(b'1'));

        // Row 3 keys: 123, SPACE, '.', SEND fit strictly inside 1080 px
        let r3_send = key_rect(3, 3, false).unwrap();
        assert!(r3_send.x + r3_send.w <= SCREEN_WIDTH);
        assert_eq!(r3_send.action, KeyAction::Send);

        let top_send = top_send_rect();
        let hit_top = hit_test((top_send.x + 20) as u16, (top_send.y + 20) as u16, false).unwrap();
        assert_eq!(hit_top.id, KeyId::TopSend);

        // PromptBuffer typing & DEL
        let mut p = PromptBuffer::new();
        assert!(p.push_ascii(b'h'));
        assert!(p.push_ascii(b'i'));
        assert!(p.push_ascii(b' '));
        assert!(p.push_ascii(b'!'));
        assert!(p.pop());
        assert_eq!(p.as_str(), "hi ");
        p.clear();
        assert!(p.is_empty());
    }
}
