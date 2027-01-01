//! Pure `#![no_std]`, `#![forbid(unsafe_code)]` FocalTech FT8719 SPI touch
//! protocol framing, CRC-16 Kermit verification, and multi-touch report parser.
//!
//! Protocol constants verified directly from Nokia 7.2 SDM660 kernel driver
//! (`drivers/input/touchscreen/focaltech_touch/focaltech_{spi,core,common}.*`):
//! - Bus: SPI Mode 1 (`CPOL = 0`, `CPHA = 1`, `spi-cpha` in SDM660 DTB), max 5 MHz.
//! - Packet types: `STATUS_PACKAGE = 0x05`, `COMMAND_PACKAGE = 0xC0`, `DATA_PACKAGE = 0x3F`.
//! - Timing: `30 us` delay after byte 0 while CS stays LOW; `150 us` after CS HIGH.
//! - CRC-16 Kermit: initial `0xFFFF`, reflected polynomial `0x8408`, 2 LE bytes appended.

#![forbid(unsafe_code)]

pub const STATUS_PACKAGE: u8 = 0x05;
pub const COMMAND_PACKAGE: u8 = 0xC0;
pub const DATA_PACKAGE: u8 = 0x3F;

pub const DATA_CRC_EN: u8 = 0x20;
pub const WRITE_CMD: u8 = 0x00;
pub const READ_CMD: u8 = 0x80 | DATA_CRC_EN;

pub const DELAY_AFTER_FIRST_BYTE_US: u64 = 30;
pub const CS_HIGH_DELAY_US: u64 = 150;
pub const BUSY_QUERY_DELAY_US: u64 = 150;
pub const BUSY_QUERY_TIMEOUT: usize = 100;

/// FocalTech FT8719 ROM bootloader & register commands.
pub const FTS_CMD_START1: u8 = 0x55;
pub const FTS_CMD_START2: u8 = 0xAA;
pub const FTS_CMD_START_DELAY_MS: u64 = 10;
pub const FTS_CMD_READ_ID: u8 = 0x90;

pub const FTS_REG_CHIP_ID: u8 = 0xA3;
pub const FTS_REG_CHIP_ID2: u8 = 0x9F;
pub const FTS_REG_FW_VER: u8 = 0xA6;

/// Known FT8719 chip / boot ID pairs (`FTS_CHIP_TYPE_MAPPING` for `_FT8719 = 0x8719080D`).
pub const FT8719_KNOWN_IDS: [(u8, u8); 3] = [(0x87, 0x19), (0x87, 0xA9), (0x87, 0xB9)];

/// Compute FocalTech's CRC-16 Kermit (`init = 0xFFFF`, reflected poly `0x8408`).
pub fn crc16_kermit(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            if (crc & 0x01) != 0 {
                crc = (crc >> 1) ^ 0x8408;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

/// Verify trailing 2-byte little-endian Kermit CRC over `data[..data.len() - 2]`.
pub fn verify_kermit_crc(rdata_with_crc: &[u8]) -> bool {
    if rdata_with_crc.len() < 3 {
        return false;
    }
    let payload_len = rdata_with_crc.len() - 2;
    let calc = crc16_kermit(&rdata_with_crc[..payload_len]);
    let read = u16::from_le_bytes([rdata_with_crc[payload_len], rdata_with_crc[payload_len + 1]]);
    calc == read
}

/// Check FocalTech SPI status byte returned by `STATUS_PACKAGE` (`[0x05, 0xFF]`).
///
/// - When application firmware is running: `(status & 0x81) == 0x01`.
/// - When ROM bootloader is active (0-flash PRAM waiting): `(status & 0x81) == 0x00`.
pub const fn status_is_idle(status: u8, fw_is_running: bool) -> bool {
    if fw_is_running {
        (status & 0x81) == 0x01
    } else {
        (status & 0x81) == 0x00
    }
}

/// Returns `true` if `(idh, idl)` matches a verified FT8719 chip/ROM/PRAM ID.
pub fn is_known_ft8719_id(idh: u8, idl: u8) -> bool {
    FT8719_KNOWN_IDS.contains(&(idh, idl))
}

/// Build a `COMMAND_PACKAGE` frame `[0xC0, ctrl | (cmd.len() & 0x0F), cmd...]`.
/// Returns the encoded frame length, or `None` if `cmd` is too large for `out`.
pub fn encode_command_package(ctrl: u8, cmd: &[u8], out: &mut [u8]) -> Option<usize> {
    if cmd.is_empty() || cmd.len() > 15 || out.len() < 2 + cmd.len() {
        return None;
    }
    out[0] = COMMAND_PACKAGE;
    out[1] = ctrl | (cmd.len() as u8 & 0x0F);
    out[2..2 + cmd.len()].copy_from_slice(cmd);
    Some(2 + cmd.len())
}

/// Single parsed touch point from FT8719 touch report buffer (`1080×2340`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TouchPoint {
    pub id: u8,
    pub event: u8, // 0 = down, 1 = up, 2 = contact
    pub x: u16,
    pub y: u16,
}

/// Parse up to `out.len()` touch points from a FocalTech touch-data packet
/// (matching `fts_read_parse_touchdata` layout: byte 0 = header `0x9x`,
/// byte 2 = point count, 6 bytes per point starting at byte 3).
pub fn parse_touch_report(buf: &[u8], out: &mut [TouchPoint]) -> Option<usize> {
    if buf.len() < 9 || (buf[0] & 0xF0) != 0x90 {
        return None;
    }
    let count = (buf[2] & 0x0F) as usize;
    let max_in_buf = (buf.len() - 3) / 6;
    let n = count.min(max_in_buf).min(out.len());
    let mut written = 0usize;
    for i in 0..n {
        let base = 3 + i * 6;
        let event = buf[base] >> 6;
        let x = (u16::from(buf[base] & 0x0F) << 8) | u16::from(buf[base + 1]);
        let id = buf[base + 2] >> 4;
        let y = (u16::from(buf[base + 2] & 0x0F) << 8) | u16::from(buf[base + 3]);
        if event != 0x03 {
            out[written] = TouchPoint { id, event, x, y };
            written += 1;
        }
    }
    Some(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kermit_crc_and_command_package_encoding() {
        let payload = [0x87u8, 0xA9];
        let crc = crc16_kermit(&payload);
        let mut frame = [0u8; 4];
        frame[..2].copy_from_slice(&payload);
        frame[2..4].copy_from_slice(&crc.to_le_bytes());
        assert!(verify_kermit_crc(&frame));

        frame[0] ^= 0x01;
        assert!(!verify_kermit_crc(&frame));

        let mut cmd_buf = [0u8; 8];
        let len = encode_command_package(READ_CMD, &[FTS_CMD_READ_ID], &mut cmd_buf).unwrap();
        assert_eq!(&cmd_buf[..len], &[0xC0, 0xA1, 0x90]);

        assert!(status_is_idle(0x00, false));
        assert!(!status_is_idle(0x01, false));
        assert!(status_is_idle(0x01, true));
        assert!(!status_is_idle(0x81, true));
        assert!(is_known_ft8719_id(0x87, 0x19));
        assert!(is_known_ft8719_id(0x87, 0xA9));
        assert!(!is_known_ft8719_id(0x00, 0x00));
    }

    #[test]
    fn parses_ft8719_touch_report_coordinates() {
        // Header 0x90, gesture 0x00, 1 point at (x=540=0x21c, y=1800=0x708), down (0), id=0
        let mut report = [0u8; 15];
        report[0] = 0x90;
        report[2] = 0x01;
        report[3] = 0x02; // event=0, x_hi=2
        report[4] = 0x1c; // x_lo=0x1c -> 540
        report[5] = 0x07; // id=0, y_hi=7
        report[6] = 0x08; // y_lo=0x08 -> 1800
        let mut pts = [TouchPoint {
            id: 0,
            event: 0,
            x: 0,
            y: 0,
        }; 4];
        let n = parse_touch_report(&report, &mut pts).unwrap();
        assert_eq!(n, 1);
        assert_eq!(
            pts[0],
            TouchPoint {
                id: 0,
                event: 0,
                x: 540,
                y: 1800
            }
        );
    }
}
