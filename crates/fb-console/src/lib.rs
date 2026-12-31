#![no_std]
#![forbid(unsafe_code)]

//! Safe `#![no_std]` linear framebuffer text console with built-in 8×16 bitmap
//! font, configurable stride, integer scaling, and vertical scrolling.
//!
//! Operates strictly on a caller-supplied `&mut [u8]` backing buffer; it never
//! dereferences raw physical addresses or performs MMIO. A platform adapter is
//! responsible for mapping the framebuffer and performing any required cache
//! maintenance after writes.

pub mod font8x16;

use core::fmt;
use font8x16::{glyph_rows, GLYPH_HEIGHT, GLYPH_WIDTH};

/// Linear framebuffer pixel byte layout (memory byte order, lowest address first).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PixelFormat {
    /// 24-bit packed `[R, G, B]` (3 bytes/pixel).
    Rgb888,
    /// 24-bit packed `[B, G, R]` (3 bytes/pixel).
    Bgr888,
    /// 32-bit `[B, G, R, 0xFF]` (LE `0xFF_RR_GG_BB`, matches `Xrgb8888`).
    Xrgb8888,
    /// 32-bit `[R, G, B, 0xFF]` (LE `0xFF_BB_GG_RR`, matches `Xbgr8888`).
    Xbgr8888,
    /// 32-bit `[0xFF, R, G, B]` (LE `0xBB_GG_RR_FF`, `Bgrx8888`).
    Bgrx8888,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb888 | Self::Bgr888 => 3,
            Self::Xrgb8888 | Self::Xbgr8888 | Self::Bgrx8888 => 4,
        }
    }

    /// Encode an RGB color into `dst` (must have length `>= bytes_per_pixel()`).
    pub fn encode(self, color: Color, dst: &mut [u8]) {
        match self {
            Self::Rgb888 => {
                dst[0] = color.r;
                dst[1] = color.g;
                dst[2] = color.b;
            }
            Self::Bgr888 => {
                dst[0] = color.b;
                dst[1] = color.g;
                dst[2] = color.r;
            }
            Self::Xrgb8888 => {
                dst[0] = color.b;
                dst[1] = color.g;
                dst[2] = color.r;
                dst[3] = 0xFF;
            }
            Self::Xbgr8888 => {
                dst[0] = color.r;
                dst[1] = color.g;
                dst[2] = color.b;
                dst[3] = 0xFF;
            }
            Self::Bgrx8888 => {
                dst[0] = 0xFF;
                dst[1] = color.r;
                dst[2] = color.g;
                dst[3] = color.b;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const GREEN: Self = Self::rgb(0, 230, 118);
    pub const AMBER: Self = Self::rgb(255, 193, 7);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FramebufferSpec {
    pub width: usize,
    pub height: usize,
    pub stride_bytes: usize,
    pub format: PixelFormat,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FbError {
    ZeroDimension,
    InvalidScale,
    StrideTooSmall,
    SizeOverflow,
    BufferTooSmall { needed: usize, available: usize },
    DisplaySmallerThanGlyph,
}

/// Linear framebuffer text console implementing `core::fmt::Write`.
pub struct FbConsole<'a> {
    buffer: &'a mut [u8],
    spec: FramebufferSpec,
    scale: usize,
    fg: Color,
    bg: Color,
    col: usize,
    row: usize,
    cols: usize,
    rows: usize,
}

impl<'a> FbConsole<'a> {
    /// Create a console with integer scale `1` (8×16 pixels per glyph), white
    /// foreground on black background.
    pub fn new(buffer: &'a mut [u8], spec: FramebufferSpec) -> Result<Self, FbError> {
        Self::with_scale(buffer, spec, 1)
    }

    /// Create a console with an explicit integer pixel scale (`>= 1`, e.g. `2`
    /// renders 16×32 cells for high-DPI mobile screens).
    pub fn with_scale(
        buffer: &'a mut [u8],
        spec: FramebufferSpec,
        scale: usize,
    ) -> Result<Self, FbError> {
        if spec.width == 0 || spec.height == 0 {
            return Err(FbError::ZeroDimension);
        }
        if scale == 0 {
            return Err(FbError::InvalidScale);
        }
        let bpp = spec.format.bytes_per_pixel();
        let min_stride = spec.width.checked_mul(bpp).ok_or(FbError::SizeOverflow)?;
        if spec.stride_bytes < min_stride {
            return Err(FbError::StrideTooSmall);
        }
        let needed = spec
            .stride_bytes
            .checked_mul(spec.height)
            .ok_or(FbError::SizeOverflow)?;
        if buffer.len() < needed {
            return Err(FbError::BufferTooSmall {
                needed,
                available: buffer.len(),
            });
        }
        let cell_w = GLYPH_WIDTH
            .checked_mul(scale)
            .ok_or(FbError::SizeOverflow)?;
        let cell_h = GLYPH_HEIGHT
            .checked_mul(scale)
            .ok_or(FbError::SizeOverflow)?;
        let cols = spec.width / cell_w;
        let rows = spec.height / cell_h;
        if cols == 0 || rows == 0 {
            return Err(FbError::DisplaySmallerThanGlyph);
        }
        Ok(Self {
            buffer,
            spec,
            scale,
            fg: Color::WHITE,
            bg: Color::BLACK,
            col: 0,
            row: 0,
            cols,
            rows,
        })
    }

    pub const fn grid_size(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    pub const fn cursor(&self) -> (usize, usize) {
        (self.col, self.row)
    }

    pub fn set_colors(&mut self, fg: Color, bg: Color) {
        self.fg = fg;
        self.bg = bg;
    }

    /// Fill the entire visible framebuffer area with `bg` and reset the cursor
    /// to `(0, 0)`. Stride padding bytes beyond `width * bpp` are preserved.
    pub fn clear(&mut self) {
        let mut bg_px = [0u8; 4];
        let bpp = self.spec.format.bytes_per_pixel();
        self.spec.format.encode(self.bg, &mut bg_px[..bpp]);
        for y in 0..self.spec.height {
            let row_start = y * self.spec.stride_bytes;
            for x in 0..self.spec.width {
                let off = row_start + x * bpp;
                self.buffer[off..off + bpp].copy_from_slice(&bg_px[..bpp]);
            }
        }
        self.col = 0;
        self.row = 0;
    }

    pub fn write_byte(&mut self, byte: u8) {
        match byte {
            b'\r' => self.col = 0,
            b'\n' => self.newline(),
            b'\t' => {
                let next_tab = ((self.col / 4) + 1) * 4;
                let spaces = next_tab.min(self.cols).saturating_sub(self.col).max(1);
                for _ in 0..spaces {
                    self.write_printable(b' ');
                }
            }
            other => self.write_printable(other),
        }
    }

    fn write_printable(&mut self, byte: u8) {
        if self.col >= self.cols {
            self.newline();
        }
        self.draw_glyph(self.col, self.row, byte);
        self.col += 1;
    }

    fn newline(&mut self) {
        self.col = 0;
        if self.row + 1 < self.rows {
            self.row += 1;
        } else {
            self.scroll_up_one_row();
        }
    }

    fn scroll_up_one_row(&mut self) {
        let cell_h = GLYPH_HEIGHT * self.scale;
        let stride = self.spec.stride_bytes;
        let total_text_h = self.rows * cell_h;
        let bpp = self.spec.format.bytes_per_pixel();
        let row_vis_bytes = self.spec.width * bpp;

        for dst_y in 0..(total_text_h - cell_h) {
            let src_start = (dst_y + cell_h) * stride;
            let dst_start = dst_y * stride;
            self.buffer
                .copy_within(src_start..src_start + row_vis_bytes, dst_start);
        }

        let mut bg_px = [0u8; 4];
        self.spec.format.encode(self.bg, &mut bg_px[..bpp]);
        for y in (total_text_h - cell_h)..total_text_h {
            let row_start = y * stride;
            for x in 0..self.spec.width {
                let off = row_start + x * bpp;
                self.buffer[off..off + bpp].copy_from_slice(&bg_px[..bpp]);
            }
        }
    }

    fn draw_glyph(&mut self, col: usize, row: usize, byte: u8) {
        let bpp = self.spec.format.bytes_per_pixel();
        let mut fg_px = [0u8; 4];
        let mut bg_px = [0u8; 4];
        self.spec.format.encode(self.fg, &mut fg_px[..bpp]);
        self.spec.format.encode(self.bg, &mut bg_px[..bpp]);

        let bitmap = glyph_rows(byte);
        let origin_x = col * GLYPH_WIDTH * self.scale;
        let origin_y = row * GLYPH_HEIGHT * self.scale;
        let stride = self.spec.stride_bytes;

        for (gy, bits) in bitmap.into_iter().enumerate() {
            for sy in 0..self.scale {
                let y = origin_y + gy * self.scale + sy;
                let row_start = y * stride;
                for gx in 0..GLYPH_WIDTH {
                    let on = (bits & (0x80 >> gx)) != 0;
                    let px = if on { &fg_px[..bpp] } else { &bg_px[..bpp] };
                    for sx in 0..self.scale {
                        let x = origin_x + gx * self.scale + sx;
                        let off = row_start + x * bpp;
                        self.buffer[off..off + bpp].copy_from_slice(px);
                    }
                }
            }
        }
    }
}

impl fmt::Write for FbConsole<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            self.write_byte(b);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use core::fmt::Write;
    use std::vec;

    #[test]
    fn rejects_invalid_specs_and_undersized_buffers() {
        let mut buf = vec![0u8; 64];
        let base = FramebufferSpec {
            width: 16,
            height: 32,
            stride_bytes: 64,
            format: PixelFormat::Xrgb8888,
        };
        assert_eq!(
            FbConsole::new(&mut buf, FramebufferSpec { width: 0, ..base }).err(),
            Some(FbError::ZeroDimension)
        );
        assert_eq!(
            FbConsole::with_scale(&mut buf, base, 0).err(),
            Some(FbError::InvalidScale)
        );
        assert_eq!(
            FbConsole::new(
                &mut buf,
                FramebufferSpec {
                    stride_bytes: 60,
                    ..base
                }
            )
            .err(),
            Some(FbError::StrideTooSmall)
        );
        assert_eq!(
            FbConsole::new(&mut buf, base).err(),
            Some(FbError::BufferTooSmall {
                needed: 2048,
                available: 64,
            })
        );
        let mut small = vec![0u8; 4 * 4 * 4];
        assert_eq!(
            FbConsole::new(
                &mut small,
                FramebufferSpec {
                    width: 4,
                    height: 4,
                    stride_bytes: 16,
                    format: PixelFormat::Xrgb8888,
                }
            )
            .err(),
            Some(FbError::DisplaySmallerThanGlyph)
        );
    }

    #[test]
    fn encodes_all_pixel_formats_and_preserves_stride_padding() {
        let color = Color::rgb(0x11, 0x22, 0x33);
        let expected: [(PixelFormat, &[u8]); 5] = [
            (PixelFormat::Rgb888, &[0x11, 0x22, 0x33]),
            (PixelFormat::Bgr888, &[0x33, 0x22, 0x11]),
            (PixelFormat::Xrgb8888, &[0x33, 0x22, 0x11, 0xFF]),
            (PixelFormat::Xbgr8888, &[0x11, 0x22, 0x33, 0xFF]),
            (PixelFormat::Bgrx8888, &[0xFF, 0x11, 0x22, 0x33]),
        ];
        for (format, want) in expected {
            let bpp = format.bytes_per_pixel();
            let stride = 8 * bpp + 12; // padded stride like Nokia's 4352
            let mut buf = vec![0xAAu8; stride * 16];
            {
                let mut fb = FbConsole::new(
                    &mut buf,
                    FramebufferSpec {
                        width: 8,
                        height: 16,
                        stride_bytes: stride,
                        format,
                    },
                )
                .unwrap();
                fb.set_colors(color, Color::BLACK);
                fb.clear();
                fb.write_byte(b'#');
            }
            // Padding bytes at end of row 0 must remain untouched (0xAA).
            assert!(buf[8 * bpp..stride].iter().all(|&b| b == 0xAA));
            // '#' row 1 (scanline 2) is 0xFE -> pixel x=0 is foreground.
            let off = 2 * stride;
            assert_eq!(&buf[off..off + bpp], want);
        }
    }

    #[test]
    fn scrolls_and_wraps_cleanly_with_fmt_write() {
        // 16x32 pixels -> 2 cols x 2 rows at scale 1.
        let stride = 16 * 4;
        let mut buf = vec![0u8; stride * 32];
        let spec = FramebufferSpec {
            width: 16,
            height: 32,
            stride_bytes: stride,
            format: PixelFormat::Xrgb8888,
        };
        let mut fb = FbConsole::new(&mut buf, spec).unwrap();
        assert_eq!(fb.grid_size(), (2, 2));
        fb.set_colors(Color::GREEN, Color::BLACK);
        fb.clear();

        // Write 3 lines to force a vertical scroll.
        writeln!(&mut fb, "A").unwrap();
        writeln!(&mut fb, "B").unwrap();
        write!(&mut fb, "C").unwrap();
        assert_eq!(fb.cursor(), (1, 1));

        // After scrolling: row 0 has 'B', row 1 has 'C' (col 0) and blank col 1.
        // Verify row 0 col 0 matches 'B' top pixel (0xFC -> x=0 is ON) while 'A' had x=0 OFF (0x38).
        let row0_x0 = &buf[0..4];
        assert_eq!(row0_x0, &[118, 230, 0, 0xFF]); // GREEN in Xrgb8888
                                                   // Verify row 1 col 1 is cleared to BLACK.
        let row1_col1 = &buf[16 * stride + 8 * 4..16 * stride + 8 * 4 + 4];
        assert_eq!(row1_col1, &[0, 0, 0, 0xFF]);
    }

    #[test]
    fn renders_scaled_2x_cells_for_hidpi_panels() {
        let stride = 32 * 3;
        let mut buf = vec![0u8; stride * 32];
        let mut fb = FbConsole::with_scale(
            &mut buf,
            FramebufferSpec {
                width: 32,
                height: 32,
                stride_bytes: stride,
                format: PixelFormat::Rgb888,
            },
            2,
        )
        .unwrap();
        assert_eq!(fb.grid_size(), (2, 1));
        fb.set_colors(Color::AMBER, Color::BLACK);
        fb.clear();
        fb.write_byte(b'E'); // row 0 is 0xFE -> x=0..6 ON, scaled 2x -> x=0..13 ON
        for y in 0..4 {
            assert_eq!(&buf[y * stride..y * stride + 3], &[255, 193, 7]);
        }
    }
}
