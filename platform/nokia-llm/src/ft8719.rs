//! Pure `#![no_std]`, `#![forbid(unsafe_code)]` FocalTech FT8719 SPI touch
//! protocol framing, CRC-16 Kermit verification, PRAM firmware header/ECC
//! helpers, and multi-touch report parser.
//!
//! Protocol constants verified directly from Nokia 7.2 SDM660 kernel driver
//! (`drivers/input/touchscreen/focaltech_touch/focaltech_{spi,core,flash,common}.*`):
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

/// FocalTech FT8719 ROM bootloader & PRAM upload commands.
pub const FTS_CMD_START1: u8 = 0x55;
pub const FTS_CMD_START2: u8 = 0xAA;
pub const FTS_CMD_START_DELAY_MS: u64 = 10;
pub const FTS_CMD_READ_ID: u8 = 0x90;
pub const FTS_ROMBOOT_CMD_WRITE: u8 = 0xAE;
pub const FTS_ROMBOOT_CMD_ECC: u8 = 0xCC;
pub const FTS_ROMBOOT_CMD_ECC_READ: u8 = 0xCD;
pub const FTS_ROMBOOT_CMD_ECC_FINISH: u8 = 0xCE;
pub const FTS_ROMBOOT_CMD_START_APP: u8 = 0x08;

/// PRAM firmware layout constants (`focaltech_flash.{c,h}`).
pub const FTS_APP_INFO_OFFSET: usize = 0x100;
pub const FTS_MIN_FW_LEN: usize = 0x120;
pub const FTS_MAX_PRAM_LEN: usize = 128 * 1024;
pub const FTS_PRAM_PACKET_SIZE: usize = 4 * 1024 - 4; // 4092 B (`FTS_FLASH_PACKET_LENGTH_SPI_LOW`)
pub const AL2_FCS_COEF: u16 = (1 << 15) | (1 << 10) | (1 << 3); // 0x8408

/// FT8719 application registers.
pub const FTS_REG_CHIP_ID: u8 = 0xA3;
pub const FTS_REG_CHIP_ID2: u8 = 0x9F;
pub const FTS_REG_FW_VER: u8 = 0xA6;

/// Touch report payload length (`FTS_TOUCH_DATA_LEN (63) + FTS_GESTURE_DATA_LEN (28) - 1 = 90`).
pub const FTS_TOUCH_SPI_PAYLOAD_LEN: usize = 90;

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

/// Extract and validate the active PRAM code length from a FocalTech FT8719
/// firmware binary (`code_len` at `0x100..0x102`, bitwise complement
/// `code_len_n` at `0x102..0x104` such that `code_len + code_len_n == 0xFFFF`).
pub fn parse_pram_firmware_len(fw: &[u8]) -> Option<usize> {
    if fw.len() < FTS_MIN_FW_LEN {
        return None;
    }
    let code_len = u16::from_be_bytes([fw[FTS_APP_INFO_OFFSET], fw[FTS_APP_INFO_OFFSET + 1]]);
    let code_len_n = u16::from_be_bytes([fw[FTS_APP_INFO_OFFSET + 2], fw[FTS_APP_INFO_OFFSET + 3]]);
    if u32::from(code_len) + u32::from(code_len_n) != 0xFFFF {
        return None;
    }
    let len = usize::from(code_len);
    if len < FTS_MIN_FW_LEN || len > fw.len() || len > FTS_MAX_PRAM_LEN || !len.is_multiple_of(2) {
        return None;
    }
    Some(len)
}

/// Compute FocalTech host-side PRAM ECC (`fts_ecc_cal_host` in `focaltech_flash.c`)
/// over big-endian 16-bit words using `AL2_FCS_COEF = 0x8408`.
pub fn pram_ecc_host(data: &[u8]) -> u16 {
    let mut ecc: u16 = 0;
    let mut i = 0usize;
    while i + 1 < data.len() {
        ecc ^= u16::from_be_bytes([data[i], data[i + 1]]);
        for _ in 0..16 {
            if (ecc & 0x01) != 0 {
                ecc = (ecc >> 1) ^ AL2_FCS_COEF;
            } else {
                ecc >>= 1;
            }
        }
        i += 2;
    }
    ecc
}

/// Encode the 6-byte `0xAE` PRAM write command header (`[0xAE, a16, a8, a0, l8, l0]`).
pub const fn encode_pram_write_cmd(addr: u32, len: u16) -> [u8; 6] {
    [
        FTS_ROMBOOT_CMD_WRITE,
        ((addr >> 16) & 0xFF) as u8,
        ((addr >> 8) & 0xFF) as u8,
        (addr & 0xFF) as u8,
        ((len >> 8) & 0xFF) as u8,
        (len & 0xFF) as u8,
    ]
}

/// Encode the 7-byte `0xCC` PRAM ECC calculation command (`[0xCC, s16, s8, s0, l16, l8, l0]`).
pub const fn encode_pram_ecc_cmd(saddr: u32, len: u32) -> [u8; 7] {
    [
        FTS_ROMBOOT_CMD_ECC,
        ((saddr >> 16) & 0xFF) as u8,
        ((saddr >> 8) & 0xFF) as u8,
        (saddr & 0xFF) as u8,
        ((len >> 16) & 0xFF) as u8,
        ((len >> 8) & 0xFF) as u8,
        (len & 0xFF) as u8,
    ]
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

impl TouchPoint {
    pub const fn is_down_or_contact(&self) -> bool {
        self.event == 0 || self.event == 2
    }
}

/// Parse up to `out.len()` touch points from a FocalTech FT8719 SPI touch-data
/// payload slice (`spi_payload = buf[1..]` from `fts_read(NULL, 0, buf + 1, ...)`):
/// - `spi_payload[0]` = `buf[1]`: packet header (`(b & 0xF0) == 0x90`)
/// - `spi_payload[1]` = `buf[2]` (`FTS_TOUCH_POINT_NUM`): active point count (`0..=10`)
/// - `spi_payload[2 + i*6 .. 8 + i*6]`: 6-byte record per touch slot matching
///   `focaltech_core.c`: `event = b[0] >> 6`, `x = ((b[0] & 0x0F) << 8) | b[1]`,
///   `id = b[2] >> 4`, `y = ((b[2] & 0x0F) << 8) | b[3]`.
pub fn parse_touch_report(spi_payload: &[u8], out: &mut [TouchPoint]) -> Option<usize> {
    if spi_payload.len() < 8 || (spi_payload[0] & 0xF0) != 0x90 {
        return None;
    }
    let point_num = spi_payload[1] & 0x0F;
    if point_num > 10 {
        return None;
    }
    let max_slots = ((spi_payload.len() - 2) / 6).min(10);
    let mut written = 0usize;
    for i in 0..max_slots {
        let base = 2 + i * 6;
        let id = spi_payload[base + 2] >> 4;
        if id >= 0x0F || id >= 10 {
            break;
        }
        let event = spi_payload[base] >> 6;
        let x = (u16::from(spi_payload[base] & 0x0F) << 8) | u16::from(spi_payload[base + 1]);
        let y = (u16::from(spi_payload[base + 2] & 0x0F) << 8) | u16::from(spi_payload[base + 3]);
        if event != 0x03 && written < out.len() {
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
    fn kermit_crc_pram_header_and_command_encoding() {
        let payload = [0x87u8, 0x19];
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

        // PRAM header validation (code_len=0xd68c, complement=0x2973 -> sum=0xffff).
        let mut fake_fw = [0u8; 0x200];
        let cl: u16 = 0x0180;
        let cln: u16 = 0xFFFF - cl;
        fake_fw[0x100..0x102].copy_from_slice(&cl.to_be_bytes());
        fake_fw[0x102..0x104].copy_from_slice(&cln.to_be_bytes());
        assert_eq!(parse_pram_firmware_len(&fake_fw), Some(0x180));
        fake_fw[0x102] ^= 1;
        assert_eq!(parse_pram_firmware_len(&fake_fw), None);

        assert_eq!(
            encode_pram_write_cmd(0x001000, 4092),
            [0xAE, 0x00, 0x10, 0x00, 0x0F, 0xFC]
        );
        assert_eq!(
            encode_pram_ecc_cmd(0, 54924),
            [0xCC, 0x00, 0x00, 0x00, 0x00, 0xD6, 0x8C]
        );
        // Host ECC over zero bytes is 0; non-zero bytes produce deterministic u16.
        assert_eq!(pram_ecc_host(&[0, 0, 0, 0]), 0);
        assert_ne!(pram_ecc_host(&[0x02, 0x15, 0x6d, 0x02]), 0);

        assert!(status_is_idle(0x00, false));
        assert!(!status_is_idle(0x01, false));
        assert!(status_is_idle(0x01, true));
        assert!(!status_is_idle(0x81, true));
        assert!(is_known_ft8719_id(0x87, 0x19));
        assert!(is_known_ft8719_id(0x87, 0xA9));
        assert!(!is_known_ft8719_id(0x00, 0x00));
    }

    #[test]
    fn parses_ft8719_touch_report_matching_focaltech_core_offsets() {
        // Exact `buf[1..]` layout:
        // [0]=0x90 header, [1]=0x01 point_num,
        // slot 0 at [2..8]: x=540 (0x21c), y=1800 (0x708), event=0 (down), id=0
        // slot 1 at [8..14]: id=0x0f terminator
        let mut spi_payload = [0xFFu8; 62];
        spi_payload[0] = 0x90;
        spi_payload[1] = 0x01;
        spi_payload[2] = 0x02; // event=0, x_hi=2
        spi_payload[3] = 0x1c; // x_lo=0x1c -> 540
        spi_payload[4] = 0x07; // id=0, y_hi=7
        spi_payload[5] = 0x08; // y_lo=0x08 -> 1800
        spi_payload[6] = 0x20; // pressure
        spi_payload[7] = 0x10; // area

        let mut pts = [TouchPoint {
            id: 0,
            event: 0,
            x: 0,
            y: 0,
        }; 4];
        let n = parse_touch_report(&spi_payload, &mut pts).unwrap();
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
        assert!(pts[0].is_down_or_contact());
    }
}
