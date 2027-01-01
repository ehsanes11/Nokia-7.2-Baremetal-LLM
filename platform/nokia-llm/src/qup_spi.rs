//! Minimal Qualcomm SDM660 `GCC` (`BLSP1` / `QUP4`), `TLMM NORTH` GPIO, and
//! `qcom,spi-qup-v2` FIFO SPI Mode 1 controller driver for Nokia 7.2's
//! FocalTech FT8719 touchscreen (`/soc/spi@c178000`).
//!
//! Every physical address, register offset, and FIFO shift convention is
//! verified directly against:
//! - Nokia 7.2 SDM660 DTB (`tmp/nokia-appended.dtb`): `/soc/spi@c178000`,
//!   `/soc/pinctrl@03000000`, `/soc/clock-controller@100000`
//! - Mainline Linux & Nokia LC-SDM660 `drivers/clk/qcom/gcc-sdm660.c`,
//!   `drivers/pinctrl/qcom/pinctrl-sdm660.c`, `arch/arm64/boot/dts/qcom/sdm630.dtsi`,
//!   and `drivers/spi/spi-qup.c` (including `word = byte << 24` for 8-bit
//!   unpacked `QUP_OUTPUT_FIFO` writes and `RESET -> RUN -> PAUSE -> TX -> RUN`).

#[cfg(target_arch = "aarch64")]
use crate::ft8719::{
    encode_command_package, encode_pram_ecc_cmd, encode_pram_write_cmd, is_known_ft8719_id,
    parse_pram_firmware_len, parse_touch_report, pram_ecc_host, status_is_idle, verify_kermit_crc,
    TouchPoint, BUSY_QUERY_DELAY_US, BUSY_QUERY_TIMEOUT, CS_HIGH_DELAY_US, DATA_CRC_EN,
    DATA_PACKAGE, DELAY_AFTER_FIRST_BYTE_US, FTS_CMD_READ_ID, FTS_CMD_START1, FTS_CMD_START2,
    FTS_CMD_START_DELAY_MS, FTS_PRAM_PACKET_SIZE, FTS_REG_CHIP_ID, FTS_REG_CHIP_ID2,
    FTS_REG_FW_VER, FTS_ROMBOOT_CMD_ECC_FINISH, FTS_ROMBOOT_CMD_ECC_READ,
    FTS_ROMBOOT_CMD_START_APP, FTS_TOUCH_SPI_PAYLOAD_LEN, READ_CMD, STATUS_PACKAGE, WRITE_CMD,
};
#[cfg(target_arch = "aarch64")]
use crate::mmu::{FOUR_KIB, NOKIA_GCC_BASE, NOKIA_SPI4_QUP_BASE, NOKIA_TLMM_NORTH_BASE};

/// Verified SDM660 GCC offsets (`base = 0x0010_0000`).
#[cfg(target_arch = "aarch64")]
const GCC_BLSP1_AHB_HALT_REG: usize = 0x17004;
#[cfg(target_arch = "aarch64")]
const GCC_BLSP1_AHB_VOTE_REG: usize = 0x52004;
#[cfg(target_arch = "aarch64")]
const GCC_BLSP1_AHB_ENABLE_BIT: u32 = 1 << 17;
#[cfg(target_arch = "aarch64")]
const GCC_BLSP1_QUP4_SPI_CBCR: usize = 0x1f004;
#[cfg(target_arch = "aarch64")]
const GCC_BLSP1_QUP4_SPI_CMD_RCGR: usize = 0x1f00c;
#[cfg(target_arch = "aarch64")]
const GCC_BLSP1_QUP4_SPI_CFG_RCGR: usize = 0x1f010;
#[cfg(target_arch = "aarch64")]
const GCC_CBCR_ENABLE: u32 = 1 << 0;
#[cfg(target_arch = "aarch64")]
const GCC_CBCR_CLK_OFF: u32 = 1 << 31;
#[cfg(target_arch = "aarch64")]
const GCC_RCGR_CMD_UPDATE: u32 = 1 << 0;
/// `F(4800000, P_XO, 4, 0, 0)` from `gcc-sdm660.c`: `SRC_SEL = 0` (19.2 MHz XO),
/// `SRC_DIV = 2 * 4 - 1 = 7` -> exact `4.8 MHz` (within FT8719's 5 MHz max).
pub const GCC_QUP4_SPI_4P8MHZ_CFG: u32 = 0x0000_0007;

/// Verified SDM660 TLMM GPIO config encoding (`CTL_REG` at `+0x00`, `IO_REG` at `+0x04`).
pub const fn encode_tlmm_cfg(
    pull: u32,
    func: u32,
    drv_strength_code: u32,
    output_enable: bool,
) -> u32 {
    (pull & 0x3)
        | ((func & 0xf) << 2)
        | ((drv_strength_code & 0x7) << 6)
        | (if output_enable { 1 << 9 } else { 0 })
}

/// Encode an 8-bit TX byte into a Qualcomm QUP v2 `QUP_OUTPUT_FIFO` word
/// (`PACK_EN = 0`): per mainline `spi-qup.c` (`spi_qup_write_to_fifo`),
/// single-byte words are left-aligned into bits `[31:24]`.
pub const fn encode_qup_tx_word_8bit(byte: u8) -> u32 {
    (byte as u32) << 24
}

pub const TLMM_PULL_NONE: u32 = 0;
pub const TLMM_PULL_UP: u32 = 3;
/// `6 mA` drive strength (`(6 / 2) - 1 = 2`), matching `drive-strength = <6>` in DTB `spi_4_active`.
pub const TLMM_DRV_6MA: u32 = 2;
/// `8 mA` drive strength (`(8 / 2) - 1 = 3`), matching `drive-strength = <8>` in DTB `pmx_ts_active`.
pub const TLMM_DRV_8MA: u32 = 3;
/// `blsp_spi4` is alternate function 1 on `GPIO 12..15` (`pinctrl-sdm660.c`).
pub const TLMM_FUNC_GPIO: u32 = 0;
pub const TLMM_FUNC_BLSP_SPI4: u32 = 1;

/// Verified Qualcomm QUP SPI v2 register offsets (`base = 0x0c17_8000`).
#[cfg(target_arch = "aarch64")]
const QUP_CONFIG: usize = 0x0000;
#[cfg(target_arch = "aarch64")]
const QUP_STATE: usize = 0x0004;
#[cfg(target_arch = "aarch64")]
const QUP_IO_M_MODES: usize = 0x0008;
#[cfg(target_arch = "aarch64")]
const QUP_SW_RESET: usize = 0x000c;
#[cfg(target_arch = "aarch64")]
const QUP_OPERATIONAL: usize = 0x0018;
#[cfg(target_arch = "aarch64")]
const QUP_ERROR_FLAGS: usize = 0x001c;
#[cfg(target_arch = "aarch64")]
const QUP_OPERATIONAL_MASK: usize = 0x0028;
#[cfg(target_arch = "aarch64")]
const QUP_HW_VERSION: usize = 0x0030;
#[cfg(target_arch = "aarch64")]
const QUP_MX_OUTPUT_CNT: usize = 0x0100;
#[cfg(target_arch = "aarch64")]
const QUP_OUTPUT_FIFO: usize = 0x0110;
#[cfg(target_arch = "aarch64")]
const QUP_MX_WRITE_CNT: usize = 0x0150;
#[cfg(target_arch = "aarch64")]
const QUP_MX_INPUT_CNT: usize = 0x0200;
#[cfg(target_arch = "aarch64")]
const QUP_MX_READ_CNT: usize = 0x0208;
#[cfg(target_arch = "aarch64")]
const QUP_INPUT_FIFO: usize = 0x0218;
#[cfg(target_arch = "aarch64")]
const SPI_CONFIG: usize = 0x0300;
#[cfg(target_arch = "aarch64")]
const SPI_IO_CONTROL: usize = 0x0304;
#[cfg(target_arch = "aarch64")]
const SPI_ERROR_FLAGS: usize = 0x0308;

#[cfg(target_arch = "aarch64")]
const QUP_CONFIG_SPI_MODE: u32 = 1 << 8;
#[cfg(target_arch = "aarch64")]
const QUP_STATE_VALID: u32 = 1 << 2;
#[cfg(target_arch = "aarch64")]
const QUP_STATE_RESET: u32 = 0;
#[cfg(target_arch = "aarch64")]
const QUP_STATE_RUN: u32 = 1;
#[cfg(target_arch = "aarch64")]
const QUP_STATE_PAUSE: u32 = 3;
#[cfg(target_arch = "aarch64")]
const QUP_IO_M_PACK_EN: u32 = 1 << 15;
#[cfg(target_arch = "aarch64")]
const QUP_IO_M_UNPACK_EN: u32 = 1 << 14;
#[cfg(target_arch = "aarch64")]
const QUP_IO_M_INPUT_MODE_MASK: u32 = 3 << 12;
#[cfg(target_arch = "aarch64")]
const QUP_IO_M_OUTPUT_MODE_MASK: u32 = 3 << 10;
#[cfg(target_arch = "aarch64")]
const QUP_OP_IN_FIFO_NOT_EMPTY: u32 = 1 << 5;
#[cfg(target_arch = "aarch64")]
const QUP_OP_OUT_FIFO_FULL: u32 = 1 << 6;
#[cfg(target_arch = "aarch64")]
const SPI_IO_C_FORCE_CS: u32 = 1 << 11;
#[cfg(target_arch = "aarch64")]
const SPI_IO_C_NO_TRI_STATE: u32 = 1 << 0;

/// Diagnostic snapshot of live GCC BLSP1 / QUP4 clock registers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GccSpi4Snapshot {
    pub blsp1_ahb_vote: u32,
    pub blsp1_ahb_cbcr: u32,
    pub qup4_spi_cbcr: u32,
    pub qup4_spi_cmd_rcgr: u32,
    pub qup4_spi_cfg_rcgr: u32,
}

/// Diagnostic snapshot of live TLMM NORTH GPIO registers for SPI4 + FT8719.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TlmmTouchSnapshot {
    pub gpio12_cfg: u32,
    pub gpio13_cfg: u32,
    pub gpio14_cfg: u32,
    pub gpio15_cfg: u32,
    pub gpio66_cfg: u32,
    pub gpio66_io: u32,
    pub gpio67_cfg: u32,
    pub gpio67_io: u32,
}

/// Live QUP4 SPI diagnostic register snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Qup4Diag {
    pub hw_ver: u32,
    pub state: u32,
    pub operational: u32,
    pub qup_err: u32,
    pub spi_err: u32,
    pub io_modes: u32,
}

/// Result of a verified FT8719 PRAM upload, hardware ECC match, and firmware boot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PramBootReport {
    pub boot_id: (u8, u8),
    pub chip_id: (u8, u8),
    pub fw_ver: u8,
    pub code_len: usize,
    pub host_ecc: u16,
    pub tp_ecc: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpiTouchError {
    ClockEnableTimeout(&'static str),
    QupStateTimeout(u32),
    QupFifoTimeout {
        stage: &'static str,
        op: u32,
        qup_err: u32,
        spi_err: u32,
    },
    FtsBusyTimeout {
        last_status: u8,
        fw_running: bool,
    },
    FtsCrcMismatch {
        raw: [u8; 4],
    },
    InvalidFirmwareHeader,
    UnexpectedBootId(u8, u8),
    PramEccTimeout,
    PramEccMismatch {
        host: u16,
        tp: u16,
    },
    TouchPacketInvalid {
        hdr: u8,
    },
    InvalidLength,
}

#[cfg(target_arch = "aarch64")]
pub struct QupSpi4Touch {
    cntfrq_hz: u64,
    timeout_ticks: u64,
}

#[cfg(target_arch = "aarch64")]
impl QupSpi4Touch {
    /// Read raw GCC BLSP1/QUP4 registers without mutating anything.
    ///
    /// # Safety
    /// Verified GCC 4 KiB pages (`0x11_7000`, `0x11_f000`, `0x15_2000`) must be mapped.
    pub unsafe fn peek_gcc() -> GccSpi4Snapshot {
        let base = NOKIA_GCC_BASE as usize;
        // SAFETY: Mapped Device-nGnRnE GCC pages.
        unsafe {
            GccSpi4Snapshot {
                blsp1_ahb_vote: mmio_read32(base, GCC_BLSP1_AHB_VOTE_REG),
                blsp1_ahb_cbcr: mmio_read32(base, GCC_BLSP1_AHB_HALT_REG),
                qup4_spi_cbcr: mmio_read32(base, GCC_BLSP1_QUP4_SPI_CBCR),
                qup4_spi_cmd_rcgr: mmio_read32(base, GCC_BLSP1_QUP4_SPI_CMD_RCGR),
                qup4_spi_cfg_rcgr: mmio_read32(base, GCC_BLSP1_QUP4_SPI_CFG_RCGR),
            }
        }
    }

    /// Read raw TLMM NORTH GPIO registers for `GPIO 12..15, 66, 67`.
    ///
    /// # Safety
    /// Verified TLMM NORTH 4 KiB pages for GPIOs 12..15, 66, 67 must be mapped.
    pub unsafe fn peek_tlmm() -> TlmmTouchSnapshot {
        // SAFETY: Mapped Device-nGnRnE TLMM NORTH pages.
        unsafe {
            TlmmTouchSnapshot {
                gpio12_cfg: tlmm_read(12, 0),
                gpio13_cfg: tlmm_read(13, 0),
                gpio14_cfg: tlmm_read(14, 0),
                gpio15_cfg: tlmm_read(15, 0),
                gpio66_cfg: tlmm_read(66, 0),
                gpio66_io: tlmm_read(66, 4),
                gpio67_cfg: tlmm_read(67, 0),
                gpio67_io: tlmm_read(67, 4),
            }
        }
    }

    /// Enable `blsp1_qup4_spi_apps_clk_src` (`4.8 MHz` from 19.2 MHz XO),
    /// `gcc_blsp1_ahb_clk` (APCS vote bit 17), and `gcc_blsp1_qup4_spi_apps_clk`
    /// CBCR; configure `TLMM NORTH` pins (`GPIO 12..15` = `blsp_spi4`,
    /// `GPIO 66` = reset output, `GPIO 67` = IRQ input pull-up); soft-reset QUP4
    /// and wait for `QUP_STATE_RESET` before reading `QUP_HW_VERSION`.
    ///
    /// # Safety
    /// All verified GCC, TLMM NORTH, and `0x0c17_8000` QUP4 4 KiB pages must be
    /// mapped as Device-nGnRnE.
    pub unsafe fn init(cntfrq_hz: u64) -> Result<(Self, Qup4Diag), SpiTouchError> {
        let timeout_ticks = (cntfrq_hz / 10).max(1); // 100 ms bounded timeout
        let gcc = NOKIA_GCC_BASE as usize;

        // 1. Configure `blsp1_qup4_spi_apps_clk_src` = 4.8 MHz from 19.2 MHz XO (div 4).
        // SAFETY: Mapped Device-nGnRnE GCC QUP4 page.
        unsafe {
            mmio_write32(gcc, GCC_BLSP1_QUP4_SPI_CFG_RCGR, GCC_QUP4_SPI_4P8MHZ_CFG);
            let cmd = mmio_read32(gcc, GCC_BLSP1_QUP4_SPI_CMD_RCGR);
            mmio_write32(gcc, GCC_BLSP1_QUP4_SPI_CMD_RCGR, cmd | GCC_RCGR_CMD_UPDATE);
            dsb_sy();
        }
        wait_until(timeout_ticks, || {
            // SAFETY: Mapped Device-nGnRnE GCC QUP4 page.
            (unsafe { mmio_read32(gcc, GCC_BLSP1_QUP4_SPI_CMD_RCGR) } & GCC_RCGR_CMD_UPDATE) == 0
        })
        .map_err(|_| SpiTouchError::ClockEnableTimeout("qup4_rcgr_update"))?;

        // 2. Vote `gcc_blsp1_ahb_clk` ON (`0x52004 |= BIT(17)`) and wait `CLK_OFF == 0`.
        // SAFETY: Mapped Device-nGnRnE GCC pages.
        unsafe {
            let vote = mmio_read32(gcc, GCC_BLSP1_AHB_VOTE_REG);
            mmio_write32(gcc, GCC_BLSP1_AHB_VOTE_REG, vote | GCC_BLSP1_AHB_ENABLE_BIT);
            dsb_sy();
        }
        wait_until(timeout_ticks, || {
            // SAFETY: Mapped Device-nGnRnE GCC halt page.
            (unsafe { mmio_read32(gcc, GCC_BLSP1_AHB_HALT_REG) } & GCC_CBCR_CLK_OFF) == 0
        })
        .map_err(|_| SpiTouchError::ClockEnableTimeout("blsp1_ahb"))?;

        // 3. Enable `gcc_blsp1_qup4_spi_apps_clk` CBCR (`0x1f004 |= BIT(0)`) and wait `CLK_OFF == 0`.
        // SAFETY: Mapped Device-nGnRnE GCC QUP4 page.
        unsafe {
            let cbcr = mmio_read32(gcc, GCC_BLSP1_QUP4_SPI_CBCR);
            mmio_write32(gcc, GCC_BLSP1_QUP4_SPI_CBCR, cbcr | GCC_CBCR_ENABLE);
            dsb_sy();
        }
        wait_until(timeout_ticks, || {
            // SAFETY: Mapped Device-nGnRnE GCC QUP4 page.
            (unsafe { mmio_read32(gcc, GCC_BLSP1_QUP4_SPI_CBCR) } & GCC_CBCR_CLK_OFF) == 0
        })
        .map_err(|_| SpiTouchError::ClockEnableTimeout("qup4_spi_cbcr"))?;

        // 4. Configure TLMM NORTH pins for `blsp_spi4` (`GPIO 12..15`) and touch IRQ/RESET.
        let spi_pin_cfg = encode_tlmm_cfg(TLMM_PULL_NONE, TLMM_FUNC_BLSP_SPI4, TLMM_DRV_6MA, false);
        let rst_pin_cfg = encode_tlmm_cfg(TLMM_PULL_UP, TLMM_FUNC_GPIO, TLMM_DRV_8MA, true);
        let irq_pin_cfg = encode_tlmm_cfg(TLMM_PULL_UP, TLMM_FUNC_GPIO, TLMM_DRV_8MA, false);
        // SAFETY: Mapped Device-nGnRnE TLMM NORTH pages for GPIOs 12..15, 66, 67.
        unsafe {
            tlmm_write(12, 0, spi_pin_cfg);
            tlmm_write(13, 0, spi_pin_cfg);
            tlmm_write(14, 0, spi_pin_cfg);
            tlmm_write(15, 0, spi_pin_cfg);
            // Keep RESET high before configuring OE so we don't glitch FT8719 before pre-reset probe.
            tlmm_write(66, 4, 1 << 1);
            tlmm_write(66, 0, rst_pin_cfg);
            tlmm_write(67, 0, irq_pin_cfg);
            dsb_sy();
        }

        let this = Self {
            cntfrq_hz,
            timeout_ticks,
        };

        // 5. Soft-reset QUP4 SPI, wait for RESET settle, then configure Mode 1 and read HW_VERSION.
        let qup = NOKIA_SPI4_QUP_BASE as usize;
        // SAFETY: BLSP1 AHB + QUP4 SPI clocks are verified active; page is mapped.
        unsafe {
            mmio_write32(qup, QUP_SW_RESET, 1);
            dsb_sy();
        }
        this.delay_us(100);
        this.set_qup_state(QUP_STATE_RESET)?;

        // Configure SPI Mode 1 (`CPOL = 0`, `CPHA = 1` -> `INPUT_FIRST = 0`), CS0, NO_TRI_STATE.
        // SAFETY: QUP4 is in RESET state and mapped Device-nGnRnE.
        unsafe {
            mmio_write32(qup, QUP_OPERATIONAL, 0);
            mmio_write32(qup, QUP_IO_M_MODES, 0);
            mmio_write32(qup, QUP_OPERATIONAL_MASK, 0);
            mmio_write32(qup, QUP_ERROR_FLAGS, 0xFFFF_FFFF);
            mmio_write32(qup, SPI_ERROR_FLAGS, 0xFFFF_FFFF);
            mmio_write32(qup, SPI_CONFIG, 0); // CPOL=0, CPHA=1 (INPUT_FIRST=0), non-HS (<26MHz)
            mmio_write32(qup, SPI_IO_CONTROL, SPI_IO_C_NO_TRI_STATE);
            dsb_sy();
        }

        let diag = this.diag();
        Ok((this, diag))
    }

    /// Read current QUP4 SPI diagnostic registers (`hw_ver`, `state`, `op`, `qup_err`, `spi_err`).
    pub fn diag(&self) -> Qup4Diag {
        let qup = NOKIA_SPI4_QUP_BASE as usize;
        // SAFETY: Mapped Device-nGnRnE QUP4 page with active clocks.
        unsafe {
            Qup4Diag {
                hw_ver: mmio_read32(qup, QUP_HW_VERSION),
                state: mmio_read32(qup, QUP_STATE),
                operational: mmio_read32(qup, QUP_OPERATIONAL),
                qup_err: mmio_read32(qup, QUP_ERROR_FLAGS),
                spi_err: mmio_read32(qup, SPI_ERROR_FLAGS),
                io_modes: mmio_read32(qup, QUP_IO_M_MODES),
            }
        }
    }

    /// Pulse `focaltech,reset-gpio` (`GPIO 66`) LOW for 5 ms, HIGH, then wait `hdelay_ms`.
    pub fn reset_ft8719(&self, hdelay_ms: u64) {
        // SAFETY: `GPIO 66` is configured as output in mapped TLMM NORTH page.
        unsafe {
            tlmm_write(66, 4, 0);
            dsb_sy();
        }
        self.delay_us(5_000);
        // SAFETY: Drive `GPIO 66` HIGH to release reset.
        unsafe {
            tlmm_write(66, 4, 1 << 1);
            dsb_sy();
        }
        if hdelay_ms > 0 {
            self.delay_us(hdelay_ms * 1_000);
        }
    }

    /// Read live logic level of `focaltech,irq-gpio` (`GPIO 67`, active-low).
    pub fn irq_pin_high(&self) -> bool {
        // SAFETY: Mapped Device-nGnRnE TLMM NORTH GPIO 67 page.
        (unsafe { tlmm_read(67, 4) } & 1) != 0
    }

    /// Execute one FocalTech SPI packet with CS0 held LOW across byte 0,
    /// `DELAY_AFTER_FIRST_BYTE_US` (30 us), and the remaining bytes, followed
    /// by CS0 HIGH + `CS_HIGH_DELAY_US` (150 us).
    pub fn fts_spi_transfer(
        &self,
        tx: &[u8],
        mut rx: Option<&mut [u8]>,
    ) -> Result<(), SpiTouchError> {
        if tx.is_empty() {
            return Err(SpiTouchError::InvalidLength);
        }
        if let Some(ref r) = rx {
            if r.len() != tx.len() {
                return Err(SpiTouchError::InvalidLength);
            }
        }

        self.set_cs_low(true);
        let res = (|| {
            let mut b0_rx = [0u8; 1];
            self.qup_fifo_xfer(&tx[0..1], &mut b0_rx)?;
            if let Some(ref mut r) = rx {
                r[0] = b0_rx[0];
            }
            self.delay_us(DELAY_AFTER_FIRST_BYTE_US);

            let mut offset = 1usize;
            while offset < tx.len() {
                let chunk = (tx.len() - offset).min(16);
                let mut tmp_rx = [0u8; 16];
                self.qup_fifo_xfer(&tx[offset..offset + chunk], &mut tmp_rx[..chunk])?;
                if let Some(ref mut r) = rx {
                    r[offset..offset + chunk].copy_from_slice(&tmp_rx[..chunk]);
                }
                offset += chunk;
            }
            Ok(())
        })();
        self.set_cs_low(false);
        self.delay_us(CS_HIGH_DELAY_US);
        res
    }

    /// Zero-copy TX-only FocalTech SPI packet sending `prefix` (e.g. `DATA_PACKAGE = 0x3F`),
    /// waiting `30 us`, and streaming `payload` directly in 16-byte QUP FIFO chunks while
    /// holding CS0 LOW. Used for up to 4092-byte PRAM packets without stack copies.
    pub fn fts_spi_write_prefix(&self, prefix: u8, payload: &[u8]) -> Result<(), SpiTouchError> {
        self.set_cs_low(true);
        let res = (|| {
            let mut b0_rx = [0u8; 1];
            self.qup_fifo_xfer(&[prefix], &mut b0_rx)?;
            self.delay_us(DELAY_AFTER_FIRST_BYTE_US);

            let mut offset = 0usize;
            while offset < payload.len() {
                let chunk = (payload.len() - offset).min(16);
                let mut tmp_rx = [0u8; 16];
                self.qup_fifo_xfer(&payload[offset..offset + chunk], &mut tmp_rx[..chunk])?;
                offset += chunk;
            }
            Ok(())
        })();
        self.set_cs_low(false);
        self.delay_us(CS_HIGH_DELAY_US);
        res
    }

    /// Zero-copy RX FocalTech SPI `DATA_PACKAGE` (`0x3F`) read of `rx_out.len()` bytes
    /// (typically payload + 2 trailing Kermit CRC bytes) while holding CS0 LOW.
    pub fn fts_spi_read_data_pkg(&self, rx_out: &mut [u8]) -> Result<(), SpiTouchError> {
        if rx_out.is_empty() {
            return Err(SpiTouchError::InvalidLength);
        }
        self.set_cs_low(true);
        let res = (|| {
            let mut b0_rx = [0u8; 1];
            self.qup_fifo_xfer(&[DATA_PACKAGE], &mut b0_rx)?;
            self.delay_us(DELAY_AFTER_FIRST_BYTE_US);

            let dummy = [0xFFu8; 16];
            let mut offset = 0usize;
            while offset < rx_out.len() {
                let chunk = (rx_out.len() - offset).min(16);
                self.qup_fifo_xfer(&dummy[..chunk], &mut rx_out[offset..offset + chunk])?;
                offset += chunk;
            }
            Ok(())
        })();
        self.set_cs_low(false);
        self.delay_us(CS_HIGH_DELAY_US);
        res
    }

    /// Upload a FocalTech FT8719 PRAM firmware image (`fw_blob`, supplied at
    /// runtime via ABL initrd), verify hardware PRAM ECC (`0xCC`/`0xCE`/`0xCD`),
    /// remap & start PRAM (`0x08`), and verify live application firmware ID + version.
    pub fn fts_upload_and_start_pram(
        &self,
        fw_blob: &[u8],
    ) -> Result<PramBootReport, SpiTouchError> {
        let code_len =
            parse_pram_firmware_len(fw_blob).ok_or(SpiTouchError::InvalidFirmwareHeader)?;
        let fw = &fw_blob[..code_len];
        let host_ecc = pram_ecc_host(fw);

        // 1. Hardware reset into ROM bootloader & confirm FT8719 Boot ID.
        self.reset_ft8719(8);
        let boot_id = self.fts_read_boot_id()?;
        if !is_known_ft8719_id(boot_id.0, boot_id.1) {
            return Err(SpiTouchError::UnexpectedBootId(boot_id.0, boot_id.1));
        }

        // 2. Stream `fw` into PRAM starting at 0x000000 in 4092-byte packets (`0xAE`).
        let mut pkg = [0u8; 12];
        let mut offset = 0usize;
        while offset < fw.len() {
            let pkt_len = (fw.len() - offset).min(FTS_PRAM_PACKET_SIZE);
            let cmd = encode_pram_write_cmd(offset as u32, pkt_len as u16);
            self.fts_wait_idle(false)?;
            let plen = encode_command_package(WRITE_CMD, &cmd, &mut pkg)
                .ok_or(SpiTouchError::InvalidLength)?;
            self.fts_spi_transfer(&pkg[..plen], None)?;
            self.fts_wait_idle(false)?;
            self.fts_spi_write_prefix(DATA_PACKAGE, &fw[offset..offset + pkt_len])?;
            self.delay_us(3_000);
            offset += pkt_len;
        }

        // 3. Trigger hardware ECC over `[0, code_len)` (`0xCC`, 7-byte cmd) and poll `0xCE`.
        let ecc_cmd = encode_pram_ecc_cmd(0, code_len as u32);
        self.fts_wait_idle(false)?;
        let elen = encode_command_package(WRITE_CMD, &ecc_cmd, &mut pkg)
            .ok_or(SpiTouchError::InvalidLength)?;
        self.fts_spi_transfer(&pkg[..elen], None)?;
        self.delay_us(3_000);

        let mut ecc_done = false;
        for _ in 0..100 {
            self.fts_wait_idle(false)?;
            let flen = encode_command_package(READ_CMD, &[FTS_ROMBOOT_CMD_ECC_FINISH], &mut pkg)
                .ok_or(SpiTouchError::InvalidLength)?;
            self.fts_spi_transfer(&pkg[..flen], None)?;
            self.fts_wait_idle(false)?;
            let mut st_buf = [0u8; 3];
            self.fts_spi_read_data_pkg(&mut st_buf)?;
            if !verify_kermit_crc(&st_buf) {
                return Err(SpiTouchError::FtsCrcMismatch {
                    raw: [st_buf[0], st_buf[1], st_buf[2], 0],
                });
            }
            if st_buf[0] == 0 {
                ecc_done = true;
                break;
            }
            self.delay_us(1_000);
        }
        if !ecc_done {
            return Err(SpiTouchError::PramEccTimeout);
        }

        // Read 2-byte big-endian PRAM ECC (`0xCD`).
        self.fts_wait_idle(false)?;
        let rlen = encode_command_package(READ_CMD, &[FTS_ROMBOOT_CMD_ECC_READ], &mut pkg)
            .ok_or(SpiTouchError::InvalidLength)?;
        self.fts_spi_transfer(&pkg[..rlen], None)?;
        self.fts_wait_idle(false)?;
        let mut ecc_buf = [0u8; 4];
        self.fts_spi_read_data_pkg(&mut ecc_buf)?;
        if !verify_kermit_crc(&ecc_buf) {
            return Err(SpiTouchError::FtsCrcMismatch { raw: ecc_buf });
        }
        let tp_ecc = u16::from_be_bytes([ecc_buf[0], ecc_buf[1]]);
        if tp_ecc != host_ecc {
            return Err(SpiTouchError::PramEccMismatch {
                host: host_ecc,
                tp: tp_ecc,
            });
        }

        // 4. Remap PRAM and start application firmware (`0x08`).
        self.fts_wait_idle(false)?;
        let slen = encode_command_package(WRITE_CMD, &[FTS_ROMBOOT_CMD_START_APP], &mut pkg)
            .ok_or(SpiTouchError::InvalidLength)?;
        self.fts_spi_transfer(&pkg[..slen], None)?;
        // Allow FT8719 application firmware to initialize scan engine.
        self.delay_us(200_000);

        // 5. Confirm application firmware is running (`(status & 0x81) == 0x01`) and read ID/version.
        let _ = self.fts_wait_idle(true)?;
        let idh = self.fts_read_reg_fw(FTS_REG_CHIP_ID)?;
        let idl = self.fts_read_reg_fw(FTS_REG_CHIP_ID2)?;
        let fw_ver = self.fts_read_reg_fw(FTS_REG_FW_VER)?;

        Ok(PramBootReport {
            boot_id,
            chip_id: (idh, idl),
            fw_ver,
            code_len,
            host_ecc,
            tp_ecc,
        })
    }

    /// Read one live multi-touch report packet from running FT8719 firmware
    /// (`DATA_PACKAGE 0x3F`, 90 payload bytes + 2 Kermit CRC bytes, matching
    /// `fts_read(NULL, 0, buf + 1, pnt_buf_size - 1)` in `focaltech_core.c`).
    pub fn fts_read_touch_packet(
        &self,
        out_points: &mut [TouchPoint],
    ) -> Result<usize, SpiTouchError> {
        let mut raw = [0u8; FTS_TOUCH_SPI_PAYLOAD_LEN + 2];
        self.fts_spi_read_data_pkg(&mut raw)?;
        if !verify_kermit_crc(&raw) {
            return Err(SpiTouchError::FtsCrcMismatch {
                raw: [raw[0], raw[1], raw[2], raw[3]],
            });
        }
        parse_touch_report(&raw[..FTS_TOUCH_SPI_PAYLOAD_LEN], out_points)
            .ok_or(SpiTouchError::TouchPacketInvalid { hdr: raw[0] })
    }

    /// Public microsecond busy-wait helper for interactive touch polling cadence.
    pub fn sleep_us(&self, us: u64) {
        self.delay_us(us);
    }

    /// Read one raw `STATUS_PACKAGE` (`[0x05, 0xFF]`) status byte from FT8719.
    pub fn fts_read_status(&self) -> Result<u8, SpiTouchError> {
        let tx = [STATUS_PACKAGE, 0xFF];
        let mut rx = [0u8; 2];
        self.fts_spi_transfer(&tx, Some(&mut rx))?;
        Ok(rx[1])
    }

    /// Poll `STATUS_PACKAGE` until FT8719 reports idle for either ROM bootloader
    /// (`fw_running = false`, `(st & 0x81) == 0x00`) or running firmware
    /// (`fw_running = true`, `(st & 0x81) == 0x01`).
    pub fn fts_wait_idle(&self, fw_running: bool) -> Result<u8, SpiTouchError> {
        let mut last = 0xFFu8;
        for _ in 0..BUSY_QUERY_TIMEOUT {
            self.delay_us(BUSY_QUERY_DELAY_US);
            let st = self.fts_read_status()?;
            last = st;
            if status_is_idle(st, fw_running) {
                return Ok(st);
            }
        }
        Err(SpiTouchError::FtsBusyTimeout {
            last_status: last,
            fw_running,
        })
    }

    /// Execute FocalTech ROM-mode `fts_read_bootid` (`0x55 0xAA`, wait 10 ms,
    /// `0x90` incell 1-byte command, read 2-byte Boot ID with CRC-16 Kermit).
    pub fn fts_read_boot_id(&self) -> Result<(u8, u8), SpiTouchError> {
        // 1. Send `0x55 0xAA` in bootloader mode (`fts_write([0x55, 0xAA])`:
        //    cmd = [0x55], data = [0xAA]).
        self.fts_wait_idle(false)?;
        let mut pkg = [0u8; 8];
        let plen = encode_command_package(WRITE_CMD, &[FTS_CMD_START1], &mut pkg)
            .ok_or(SpiTouchError::InvalidLength)?;
        self.fts_spi_transfer(&pkg[..plen], None)?;
        self.fts_wait_idle(false)?;
        self.fts_spi_transfer(&[DATA_PACKAGE, FTS_CMD_START2], None)?;

        self.delay_us(FTS_CMD_START_DELAY_MS * 1_000);

        // 2. Send `0x90` (`FTS_CMD_READ_ID`, 1-byte incell cmd) with `READ_CMD` (`0x80 | DATA_CRC_EN`).
        self.fts_wait_idle(false)?;
        let rlen = encode_command_package(READ_CMD, &[FTS_CMD_READ_ID], &mut pkg)
            .ok_or(SpiTouchError::InvalidLength)?;
        self.fts_spi_transfer(&pkg[..rlen], None)?;
        self.fts_wait_idle(false)?;

        // 3. Read `[DATA_PACKAGE, idh, idl, crc_lo, crc_hi]`.
        let tx = [DATA_PACKAGE, 0xFF, 0xFF, 0xFF, 0xFF];
        let mut rx = [0u8; 5];
        self.fts_spi_transfer(&tx, Some(&mut rx))?;
        let payload_and_crc = [rx[1], rx[2], rx[3], rx[4]];
        if (READ_CMD & DATA_CRC_EN) != 0 && !verify_kermit_crc(&payload_and_crc) {
            return Err(SpiTouchError::FtsCrcMismatch {
                raw: payload_and_crc,
            });
        }
        Ok((rx[1], rx[2]))
    }

    /// Read a single FT8719 register while application firmware is running.
    pub fn fts_read_reg_fw(&self, reg: u8) -> Result<u8, SpiTouchError> {
        self.fts_wait_idle(true)?;
        let mut pkg = [0u8; 8];
        // When `fw_is_running`, `fts_read` appends 16-bit big-endian `datalen = 1`.
        let plen = encode_command_package(READ_CMD, &[reg, 0x00, 0x01], &mut pkg)
            .ok_or(SpiTouchError::InvalidLength)?;
        self.fts_spi_transfer(&pkg[..plen], None)?;
        self.fts_wait_idle(true)?;

        let tx = [DATA_PACKAGE, 0xFF, 0xFF, 0xFF];
        let mut rx = [0u8; 4];
        self.fts_spi_transfer(&tx, Some(&mut rx))?;
        if !verify_kermit_crc(&rx[1..4]) {
            return Err(SpiTouchError::FtsCrcMismatch {
                raw: [rx[1], rx[2], rx[3], 0],
            });
        }
        Ok(rx[1])
    }

    fn set_cs_low(&self, assert_low: bool) {
        let qup = NOKIA_SPI4_QUP_BASE as usize;
        // SAFETY: Mapped Device-nGnRnE QUP4 page.
        unsafe {
            let mut ioc = mmio_read32(qup, SPI_IO_CONTROL);
            if assert_low {
                ioc |= SPI_IO_C_FORCE_CS;
            } else {
                ioc &= !SPI_IO_C_FORCE_CS;
            }
            mmio_write32(qup, SPI_IO_CONTROL, ioc);
            dsb_sy();
        }
    }

    fn set_qup_state(&self, state: u32) -> Result<(), SpiTouchError> {
        let qup = NOKIA_SPI4_QUP_BASE as usize;
        wait_until(self.timeout_ticks, || {
            // SAFETY: Mapped Device-nGnRnE QUP4 page.
            (unsafe { mmio_read32(qup, QUP_STATE) } & QUP_STATE_VALID) != 0
        })
        .map_err(|_| {
            // SAFETY: Diagnostic read of `QUP_STATE`.
            SpiTouchError::QupStateTimeout(unsafe { mmio_read32(qup, QUP_STATE) })
        })?;
        // SAFETY: Mapped Device-nGnRnE QUP4 page.
        unsafe {
            mmio_write32(qup, QUP_STATE, state);
            dsb_sy();
        }
        wait_until(self.timeout_ticks, || {
            // SAFETY: Mapped Device-nGnRnE QUP4 page.
            let st = unsafe { mmio_read32(qup, QUP_STATE) };
            (st & QUP_STATE_VALID) != 0 && (st & 0x3) == state
        })
        .map_err(|_| {
            // SAFETY: Diagnostic read of `QUP_STATE`.
            SpiTouchError::QupStateTimeout(unsafe { mmio_read32(qup, QUP_STATE) })
        })
    }

    /// Full-duplex 8-bit QUP FIFO transfer for `1..=16` bytes while CS is managed
    /// by caller, matching mainline Linux `spi_qup_do_pio`:
    /// `RESET -> configure -> RUN -> PAUSE -> write TX FIFO (byte << 24) -> RUN -> drain RX -> RESET`.
    fn qup_fifo_xfer(&self, tx: &[u8], rx: &mut [u8]) -> Result<(), SpiTouchError> {
        let n = tx.len() as u32;
        let qup = NOKIA_SPI4_QUP_BASE as usize;
        self.set_qup_state(QUP_STATE_RESET)?;

        // SAFETY: QUP4 is in RESET state and mapped Device-nGnRnE.
        unsafe {
            mmio_write32(qup, QUP_ERROR_FLAGS, 0xFFFF_FFFF);
            mmio_write32(qup, SPI_ERROR_FLAGS, 0xFFFF_FFFF);
            mmio_write32(qup, QUP_MX_READ_CNT, n);
            mmio_write32(qup, QUP_MX_WRITE_CNT, n);
            mmio_write32(qup, QUP_MX_INPUT_CNT, 0);
            mmio_write32(qup, QUP_MX_OUTPUT_CNT, 0);

            let mut iomode = mmio_read32(qup, QUP_IO_M_MODES);
            iomode &= !(QUP_IO_M_INPUT_MODE_MASK
                | QUP_IO_M_OUTPUT_MODE_MASK
                | QUP_IO_M_PACK_EN
                | QUP_IO_M_UNPACK_EN);
            mmio_write32(qup, QUP_IO_M_MODES, iomode);

            // 8-bit words (`N = 7`), SPI master mode (`BIT(8)`), both TX & RX active.
            mmio_write32(qup, QUP_CONFIG, QUP_CONFIG_SPI_MODE | 7);
            mmio_write32(qup, QUP_OPERATIONAL_MASK, 0);
            dsb_sy();
        }

        // Mainline `spi_qup_do_pio` sequence: RUN -> PAUSE -> pre-fill TX FIFO -> RUN.
        self.set_qup_state(QUP_STATE_RUN)?;
        self.set_qup_state(QUP_STATE_PAUSE)?;

        let mut tx_idx = 0usize;
        while tx_idx < tx.len() {
            // SAFETY: Mapped Device-nGnRnE QUP4 page.
            let op = unsafe { mmio_read32(qup, QUP_OPERATIONAL) };
            if (op & QUP_OP_OUT_FIFO_FULL) != 0 {
                break;
            }
            // SAFETY: Unpacked 8-bit TX word sits in bits `[31:24]`.
            unsafe { mmio_write32(qup, QUP_OUTPUT_FIFO, encode_qup_tx_word_8bit(tx[tx_idx])) };
            tx_idx += 1;
        }

        self.set_qup_state(QUP_STATE_RUN)?;
        let mut rx_idx = 0usize;
        let t0 = crate::timer::read_cntvct_el0();
        while rx_idx < rx.len() {
            // SAFETY: Mapped Device-nGnRnE QUP4 page.
            let op = unsafe { mmio_read32(qup, QUP_OPERATIONAL) };
            if tx_idx < tx.len() && (op & QUP_OP_OUT_FIFO_FULL) == 0 {
                // SAFETY: Output FIFO has space; write MSB-aligned 8-bit word.
                unsafe { mmio_write32(qup, QUP_OUTPUT_FIFO, encode_qup_tx_word_8bit(tx[tx_idx])) };
                tx_idx += 1;
            }
            if (op & QUP_OP_IN_FIFO_NOT_EMPTY) != 0 {
                // SAFETY: Input FIFO has data; 8-bit unpacked RX byte sits in bits `[7:0]`.
                let w = unsafe { mmio_read32(qup, QUP_INPUT_FIFO) };
                rx[rx_idx] = (w & 0xff) as u8;
                rx_idx += 1;
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                // SAFETY: Diagnostic reads on timeout.
                let qup_err = unsafe { mmio_read32(qup, QUP_ERROR_FLAGS) };
                let spi_err = unsafe { mmio_read32(qup, SPI_ERROR_FLAGS) };
                let _ = self.set_qup_state(QUP_STATE_RESET);
                return Err(SpiTouchError::QupFifoTimeout {
                    stage: if tx_idx < tx.len() { "tx" } else { "rx" },
                    op,
                    qup_err,
                    spi_err,
                });
            }
        }
        self.set_qup_state(QUP_STATE_RESET)?;
        Ok(())
    }

    fn delay_us(&self, us: u64) {
        let ticks = (u128::from(us) * u128::from(self.cntfrq_hz)).div_ceil(1_000_000u128) as u64;
        let t0 = crate::timer::read_cntvct_el0();
        while crate::timer::read_cntvct_el0().saturating_sub(t0) < ticks {
            core::hint::spin_loop();
        }
    }
}

#[cfg(target_arch = "aarch64")]
fn wait_until<F: FnMut() -> bool>(timeout_ticks: u64, mut cond: F) -> Result<(), ()> {
    let t0 = crate::timer::read_cntvct_el0();
    loop {
        if cond() {
            return Ok(());
        }
        if crate::timer::read_cntvct_el0().saturating_sub(t0) >= timeout_ticks {
            return Err(());
        }
        core::hint::spin_loop();
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn tlmm_read(gpio: u64, reg_offset: usize) -> u32 {
    let base = (NOKIA_TLMM_NORTH_BASE + gpio * FOUR_KIB) as usize;
    // SAFETY: Caller ensures the specific TLMM NORTH GPIO 4 KiB page is mapped.
    unsafe { mmio_read32(base, reg_offset) }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn tlmm_write(gpio: u64, reg_offset: usize, val: u32) {
    let base = (NOKIA_TLMM_NORTH_BASE + gpio * FOUR_KIB) as usize;
    // SAFETY: Caller ensures the specific TLMM NORTH GPIO 4 KiB page is mapped.
    unsafe { mmio_write32(base, reg_offset, val) }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn dsb_sy() {
    // SAFETY: Barrier for Device-nGnRnE MMIO ordering.
    unsafe {
        core::arch::asm!("dsb sy", options(nostack, preserves_flags));
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn mmio_read32(base: usize, offset: usize) -> u32 {
    // SAFETY: Aligned 32-bit Device-nGnRnE MMIO read within mapped 4 KiB page.
    unsafe { core::ptr::read_volatile((base + offset) as *const u32) }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn mmio_write32(base: usize, offset: usize, value: u32) {
    // SAFETY: Aligned 32-bit Device-nGnRnE MMIO write within mapped 4 KiB page.
    unsafe { core::ptr::write_volatile((base + offset) as *mut u32, value) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_sdm660_tlmm_gcc_and_qup_tx_word() {
        // blsp_spi4: no pull (0), func 1 (<<2 = 4), 6mA (2 << 6 = 0x80), OE=0 -> 0x84.
        assert_eq!(
            encode_tlmm_cfg(TLMM_PULL_NONE, TLMM_FUNC_BLSP_SPI4, TLMM_DRV_6MA, false),
            0x0000_0084
        );
        // ts_reset: pull-up (3), func 0, 8mA (3 << 6 = 0xc0), OE=1 (0x200) -> 0x2c3.
        assert_eq!(
            encode_tlmm_cfg(TLMM_PULL_UP, TLMM_FUNC_GPIO, TLMM_DRV_8MA, true),
            0x0000_02c3
        );
        // ts_irq: pull-up (3), func 0, 8mA (0xc0), OE=0 -> 0xc3.
        assert_eq!(
            encode_tlmm_cfg(TLMM_PULL_UP, TLMM_FUNC_GPIO, TLMM_DRV_8MA, false),
            0x0000_00c3
        );
        // 19.2 MHz / 4 = 4.8 MHz -> CFG_RCGR = (2*4 - 1) = 7, SRC_SEL = 0 (XO).
        assert_eq!(GCC_QUP4_SPI_4P8MHZ_CFG, 7);
        // 8-bit QUP_OUTPUT_FIFO word must be MSB-aligned (bits [31:24]).
        assert_eq!(encode_qup_tx_word_8bit(0x05), 0x0500_0000);
        assert_eq!(encode_qup_tx_word_8bit(0xC0), 0xC000_0000);
    }
}
