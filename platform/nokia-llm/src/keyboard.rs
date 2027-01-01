//! Pure `#![no_std]`, `#![forbid(unsafe_code)]` on-screen QWERTY / `123` touch
//! keyboard layout, hit-tester, and bounded prompt input buffer for Nokia 7.2
//! (`1080×2340` portrait display).

#![forbid(unsafe_code)]

pub const SCREEN_WIDTH: usize = 1080;
pub const SCREEN_HEIGHT: usize = 2340;
pub const NOTCH_MARGIN_Y: usize = 104;
pub const STATUS_BAR_Y: usize = NOTCH_MARGIN_Y;
pub const STATUS_BAR_H: usize = 64;
pub const CHAT_AREA_Y: usize = STATUS_BAR_Y + STATUS_BAR_H; // 168
pub const INPUT_STRIP_Y: usize = 1464;
pub const CHAT_AREA_H: usize = INPUT_STRIP_Y - CHAT_AREA_Y; // 1296

pub const INPUT_BAR_Y: usize = 1478;
pub const INPUT_BAR_H: usize = 76;
pub const INPUT_BOX_X: usize = 18;
pub const INPUT_BOX_W: usize = 736;
pub const TOP_CLR_X: usize = 766;
pub const TOP_CLR_W: usize = 98;
pub const TOP_SEND_X: usize = 876;
pub const TOP_SEND_W: usize = 186;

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
    Clear,
    Send,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyStyle {
    Normal,
    Special,
    Danger,
    Accent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub label: &'static str,
    pub action: KeyAction,
    pub style: KeyStyle,
}

impl KeyRect {
    pub const fn contains(&self, px: usize, py: usize) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Identifies a unique button on the keyboard/input bar (for surgical single-key redraws).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyId {
    TopClr,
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

/// Top-right `CLR` button next to the prompt input box (clears prompt, or clears chat if prompt is empty).
pub const fn top_clr_rect() -> KeyRect {
    KeyRect {
        x: TOP_CLR_X,
        y: INPUT_BAR_Y,
        w: TOP_CLR_W,
        h: INPUT_BAR_H,
        label: "CLR",
        action: KeyAction::Clear,
        style: KeyStyle::Danger,
    }
}

/// Top-right `SEND` button next to the prompt input box.
pub const fn top_send_rect() -> KeyRect {
    KeyRect {
        x: TOP_SEND_X,
        y: INPUT_BAR_Y,
        w: TOP_SEND_W,
        h: INPUT_BAR_H,
        label: "SEND",
        action: KeyAction::Send,
        style: KeyStyle::Accent,
    }
}

/// Resolve any `KeyId` to its `KeyRect` in the current symbol mode.
pub fn rect_for_id(id: KeyId, sym_mode: bool) -> Option<KeyRect> {
    match id {
        KeyId::TopClr => Some(top_clr_rect()),
        KeyId::TopSend => Some(top_send_rect()),
        KeyId::Grid { row, col } => key_rect(row, col, sym_mode),
    }
}

/// Compute the exact rectangle for keyboard key `(row, col)` in `sym_mode`.
pub fn key_rect(row: usize, col: usize, sym_mode: bool) -> Option<KeyRect> {
    let table = if sym_mode { &SYM_ROWS } else { &ALPHA_ROWS };
    let keys = *table.get(row)?;
    let (label, action) = *keys.get(col)?;
    let y = KB_TOP_Y + row * KB_ROW_PITCH;
    let style = match action {
        KeyAction::Send => KeyStyle::Accent,
        KeyAction::Backspace | KeyAction::ToggleSym => KeyStyle::Special,
        KeyAction::Clear => KeyStyle::Danger,
        KeyAction::Char(_) => KeyStyle::Normal,
    };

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
            style,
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
        style,
    })
}

/// Number of keys in keyboard row `row`.
pub fn row_len(row: usize, sym_mode: bool) -> usize {
    let table = if sym_mode { &SYM_ROWS } else { &ALPHA_ROWS };
    table.get(row).map_or(0, |r| r.len())
}

/// Map a screen touch coordinate `(x, y)` to a keyboard/input-bar button hit.
pub fn hit_test(x: u16, y: u16, sym_mode: bool) -> Option<KeyHit> {
    let px = usize::from(x);
    let py = usize::from(y);
    let top_clr = top_clr_rect();
    if top_clr.contains(px, py) {
        return Some(KeyHit {
            id: KeyId::TopClr,
            rect: top_clr,
        });
    }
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

/// Fixed-capacity `#![no_std]` ASCII prompt input buffer with monotonic
/// revision counter for zero-flicker dirty tracking.
pub struct PromptBuffer {
    buf: [u8; MAX_PROMPT_BYTES],
    len: usize,
    revision: u64,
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
            revision: 0,
        }
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn push_ascii(&mut self, ch: u8) -> bool {
        if self.len >= MAX_PROMPT_BYTES || !(0x20..=0x7E).contains(&ch) {
            return false;
        }
        self.buf[self.len] = ch;
        self.len += 1;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn pop(&mut self) -> bool {
        if self.len == 0 {
            return false;
        }
        self.len -= 1;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn clear(&mut self) {
        if self.len != 0 {
            self.len = 0;
            self.revision = self.revision.wrapping_add(1);
        }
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

/// Clean touch press/release debouncer: fires on fresh press and requires
/// `RELEASE_CONFIRM_POLLS` consecutive finger-up polls before releasing so
/// brief SPI/capacitive glitches never double-trigger a single tap.
pub struct TouchDebouncer {
    down: bool,
    up_streak: u8,
    active_key: Option<KeyId>,
}

const RELEASE_CONFIRM_POLLS: u8 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TouchEvent {
    None,
    KeyPressed(KeyHit),
    CanvasTouch { x: u16, y: u16 },
    Released { prev_key: Option<KeyId> },
}

impl Default for TouchDebouncer {
    fn default() -> Self {
        Self::new()
    }
}

impl TouchDebouncer {
    pub const fn new() -> Self {
        Self {
            down: false,
            up_streak: 0,
            active_key: None,
        }
    }

    pub const fn active_key(&self) -> Option<KeyId> {
        self.active_key
    }

    pub const fn is_down(&self) -> bool {
        self.down
    }

    /// Update debouncer with optional current contact coordinate `(x, y)`.
    pub fn update(&mut self, contact: Option<(u16, u16)>, sym_mode: bool) -> TouchEvent {
        match contact {
            Some((x, y)) => {
                self.up_streak = 0;
                if !self.down {
                    self.down = true;
                    if let Some(hit) = hit_test(x, y, sym_mode) {
                        self.active_key = Some(hit.id);
                        return TouchEvent::KeyPressed(hit);
                    }
                    return TouchEvent::CanvasTouch { x, y };
                }
                if self.active_key.is_none() && hit_test(x, y, sym_mode).is_none() {
                    return TouchEvent::CanvasTouch { x, y };
                }
                TouchEvent::None
            }
            None => {
                if self.down {
                    self.up_streak = self.up_streak.saturating_add(1);
                    if self.up_streak >= RELEASE_CONFIRM_POLLS {
                        self.down = false;
                        self.up_streak = 0;
                        let prev_key = self.active_key.take();
                        return TouchEvent::Released { prev_key };
                    }
                }
                TouchEvent::None
            }
        }
    }

    pub fn clear_active_key(&mut self) {
        self.active_key = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_tests_qwerty_clr_sym_toggle_del_space_and_send() {
        let q = key_rect(0, 0, false).unwrap();
        let hit_q = hit_test((q.x + q.w / 2) as u16, (q.y + q.h / 2) as u16, false).unwrap();
        assert_eq!(hit_q.rect.action, KeyAction::Char(b'q'));
        assert_eq!(hit_q.id, KeyId::Grid { row: 0, col: 0 });

        let hit_1 = hit_test((q.x + q.w / 2) as u16, (q.y + q.h / 2) as u16, true).unwrap();
        assert_eq!(hit_1.rect.action, KeyAction::Char(b'1'));

        let r3_send = key_rect(3, 3, false).unwrap();
        assert!(r3_send.x + r3_send.w <= SCREEN_WIDTH);
        assert_eq!(r3_send.action, KeyAction::Send);

        let top_clr = top_clr_rect();
        assert_eq!(
            hit_test((top_clr.x + 10) as u16, (top_clr.y + 10) as u16, false)
                .unwrap()
                .id,
            KeyId::TopClr
        );

        let top_send = top_send_rect();
        assert_eq!(
            hit_test((top_send.x + 20) as u16, (top_send.y + 20) as u16, false)
                .unwrap()
                .id,
            KeyId::TopSend
        );

        let mut p = PromptBuffer::new();
        assert_eq!(p.revision(), 0);
        assert!(p.push_ascii(b'h'));
        assert!(p.push_ascii(b'i'));
        assert_eq!(p.revision(), 2);
        assert!(p.pop());
        assert_eq!(p.as_str(), "h");
        assert_eq!(p.revision(), 3);
        p.clear();
        assert!(p.is_empty());
    }

    #[test]
    fn debouncer_fires_once_per_tap_and_ignores_single_drop_glitch() {
        let q = key_rect(0, 0, false).unwrap();
        let pt = ((q.x + q.w / 2) as u16, (q.y + q.h / 2) as u16);
        let mut db = TouchDebouncer::new();

        // First touch fires KeyPressed once
        assert!(matches!(
            db.update(Some(pt), false),
            TouchEvent::KeyPressed(_)
        ));
        // Continued hold does not re-fire
        assert_eq!(db.update(Some(pt), false), TouchEvent::None);
        // Single missed sample does not release (anti-bounce!)
        assert_eq!(db.update(None, false), TouchEvent::None);
        assert_eq!(db.update(Some(pt), false), TouchEvent::None);
        // 3 consecutive up samples emit Released with previous key ID
        assert_eq!(db.update(None, false), TouchEvent::None);
        assert_eq!(db.update(None, false), TouchEvent::None);
        assert_eq!(
            db.update(None, false),
            TouchEvent::Released {
                prev_key: Some(KeyId::Grid { row: 0, col: 0 })
            }
        );
    }
}
