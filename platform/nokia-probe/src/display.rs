//! Explicit framebuffer layout and visual pixel-format verification pattern
//! for the Nokia 7.2 continuous-splash diagnostic probe.

use crate::report::{write_diagnostic_report, ProbeReport};
use fb_console::{Color, FbConsole, FbError, FramebufferSpec, PixelFormat};

/// Verified Nokia 7.2 DT `splash_region@9d400000` base address (`phandle 0x0268`).
pub const SPLASH_9D400000_BASE: u64 = 0x9d40_0000;
/// Verified Nokia 7.2 DT `splash_region@9d400000` size (35 MiB).
pub const SPLASH_9D400000_SIZE: usize = 0x0230_0000;
/// Verified Tianma FT8719 MIPI DSI video-mode panel width in pixels.
pub const PANEL_WIDTH: usize = 1080;
/// Verified Tianma FT8719 MIPI DSI video-mode panel height in pixels.
pub const PANEL_HEIGHT: usize = 2340;
/// Verified Linux `fb0` row stride in bytes on Nokia 7.2 (32 bpp, 32-byte aligned).
pub const LINUX_FB0_STRIDE_BYTES: usize = 4352;

/// Height in pixels of each horizontal color calibration band (RED, GREEN, BLUE, WHITE).
pub const COLOR_BAND_HEIGHT: usize = 40;
/// Thin black divider between calibration bands.
pub const COLOR_BAND_GAP: usize = 4;
/// Width in pixels of left/right white edge markers used to spot stride skew immediately.
pub const EDGE_MARKER_WIDTH: usize = 12;
/// Total pixel rows reserved at the top of the display for the 4 calibration bands.
pub const CALIBRATION_HEADER_HEIGHT: usize = 4 * (COLOR_BAND_HEIGHT + COLOR_BAND_GAP) + 8;

/// Explicit, caller-supplied display geometry and framebuffer placement.
/// No hidden default addresses are fabricated inside this library.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProbeDisplayConfig {
    pub fb_phys_addr: u64,
    pub region_size: usize,
    pub spec: FramebufferSpec,
    pub text_scale: usize,
}

impl ProbeDisplayConfig {
    /// Construct an explicit configuration targeting Nokia 7.2's verified DT
    /// `splash_region@9d400000` (`1080×2340`) with the caller's chosen pixel
    /// format and stride mode.
    pub const fn nokia_splash_9d400000(format: PixelFormat, use_linux_fb0_stride: bool) -> Self {
        let tight_stride = PANEL_WIDTH * format.bytes_per_pixel();
        let stride_bytes = if use_linux_fb0_stride && LINUX_FB0_STRIDE_BYTES >= tight_stride {
            LINUX_FB0_STRIDE_BYTES
        } else {
            tight_stride
        };
        Self {
            fb_phys_addr: SPLASH_9D400000_BASE,
            region_size: SPLASH_9D400000_SIZE,
            spec: FramebufferSpec {
                width: PANEL_WIDTH,
                height: PANEL_HEIGHT,
                stride_bytes,
                format,
            },
            text_scale: 2,
        }
    }

    /// Minimum framebuffer bytes needed for `spec.height` scanlines.
    pub const fn required_bytes(&self) -> Option<usize> {
        self.spec.stride_bytes.checked_mul(self.spec.height)
    }
}

pub const fn format_name(format: PixelFormat) -> &'static str {
    match format {
        PixelFormat::Rgb888 => "Rgb888(24bpp)",
        PixelFormat::Bgr888 => "Bgr888(24bpp)",
        PixelFormat::Xrgb8888 => "Xrgb8888(32bpp)",
        PixelFormat::Xbgr8888 => "Xbgr8888(32bpp)",
        PixelFormat::Bgrx8888 => "Bgrx8888(32bpp)",
    }
}

/// Draw 4 horizontal color calibration bands (RED, GREEN, BLUE, WHITE) at the
/// top of `fb`, framed by vertical white edge markers (`EDGE_MARKER_WIDTH`) so
/// channel swaps (`RGB` vs `BGR`) and stride/bpp mismatches are unmistakable on
/// first boot. Returns the byte offset of the first scanline below the bands.
pub fn draw_calibration_bands(
    fb: &mut [u8],
    spec: FramebufferSpec,
    band_height: usize,
    gap: usize,
) -> Result<(usize, usize), FbError> {
    if spec.width == 0 || spec.height == 0 {
        return Err(FbError::ZeroDimension);
    }
    let bpp = spec.format.bytes_per_pixel();
    let min_stride = spec.width.checked_mul(bpp).ok_or(FbError::SizeOverflow)?;
    if spec.stride_bytes < min_stride {
        return Err(FbError::StrideTooSmall);
    }
    let total_needed = spec
        .stride_bytes
        .checked_mul(spec.height)
        .ok_or(FbError::SizeOverflow)?;
    if fb.len() < total_needed {
        return Err(FbError::BufferTooSmall {
            needed: total_needed,
            available: fb.len(),
        });
    }

    let header_rows = 4usize
        .checked_mul(band_height + gap)
        .and_then(|v| v.checked_add(8))
        .ok_or(FbError::SizeOverflow)?;
    if header_rows >= spec.height {
        return Err(FbError::DisplaySmallerThanGlyph);
    }

    let bands = [
        Color::rgb(255, 0, 0),
        Color::rgb(0, 255, 0),
        Color::rgb(0, 0, 255),
        Color::WHITE,
    ];
    let edge_w = EDGE_MARKER_WIDTH.min(spec.width / 4);

    // Clear the header area to black first (preserving stride padding bytes).
    fill_rect_rows(fb, spec, 0, header_rows, Color::BLACK);

    for (idx, color) in bands.into_iter().enumerate() {
        let y0 = idx * (band_height + gap);
        let y1 = y0 + band_height;
        fill_band_with_edges(fb, spec, y0, y1, color, Color::WHITE, edge_w);
    }

    let byte_offset = header_rows
        .checked_mul(spec.stride_bytes)
        .ok_or(FbError::SizeOverflow)?;
    Ok((header_rows, byte_offset))
}

fn fill_rect_rows(
    fb: &mut [u8],
    spec: FramebufferSpec,
    y_start: usize,
    y_end: usize,
    color: Color,
) {
    let bpp = spec.format.bytes_per_pixel();
    let mut px = [0u8; 4];
    spec.format.encode(color, &mut px[..bpp]);
    for y in y_start..y_end {
        let row_start = y * spec.stride_bytes;
        for x in 0..spec.width {
            let off = row_start + x * bpp;
            fb[off..off + bpp].copy_from_slice(&px[..bpp]);
        }
    }
}

fn fill_band_with_edges(
    fb: &mut [u8],
    spec: FramebufferSpec,
    y_start: usize,
    y_end: usize,
    fill: Color,
    edge: Color,
    edge_w: usize,
) {
    let bpp = spec.format.bytes_per_pixel();
    let mut fill_px = [0u8; 4];
    let mut edge_px = [0u8; 4];
    spec.format.encode(fill, &mut fill_px[..bpp]);
    spec.format.encode(edge, &mut edge_px[..bpp]);

    let right_edge_start = spec.width.saturating_sub(edge_w);
    for y in y_start..y_end {
        let row_start = y * spec.stride_bytes;
        for x in 0..spec.width {
            let off = row_start + x * bpp;
            let px = if x < edge_w || x >= right_edge_start {
                &edge_px[..bpp]
            } else {
                &fill_px[..bpp]
            };
            fb[off..off + bpp].copy_from_slice(px);
        }
    }
}

/// Render the calibration header bands followed by the full diagnostic text
/// report onto `fb` using `FbConsole`.
pub fn render_probe_screen(
    fb: &mut [u8],
    config: ProbeDisplayConfig,
    report: &ProbeReport,
) -> Result<(usize, usize), FbError> {
    let (header_rows, byte_offset) =
        draw_calibration_bands(fb, config.spec, COLOR_BAND_HEIGHT, COLOR_BAND_GAP)?;
    let text_spec = FramebufferSpec {
        width: config.spec.width,
        height: config.spec.height - header_rows,
        stride_bytes: config.spec.stride_bytes,
        format: config.spec.format,
    };
    let mut console = FbConsole::with_scale(&mut fb[byte_offset..], text_spec, config.text_scale)?;
    console.set_colors(Color::WHITE, Color::BLACK);
    console.clear();
    let _ = write_diagnostic_report(&mut console, config, report);
    Ok(console.grid_size())
}
