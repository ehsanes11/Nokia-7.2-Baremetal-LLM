//! Minimal, strictly READ-ONLY PIO SDHCI driver for Qualcomm `qcom,sdhci-msm-v5`
//! (`/soc/sdhci@c0c4000`, `sdhc1` internal eMMC on Nokia 7.2 / SDM660).
//!
//! Safety guarantees:
//! - Contains ZERO write, erase, or program eMMC commands — ONLY `CMD17`
//!   (`READ_SINGLE_BLOCK`), `CMD18` (`READ_MULTIPLE_BLOCK`), and `CMD12`
//!   (`STOP_TRANSMISSION`).
//! - Never triggers `SW_RST_ALL`, never alters bus power/clocks/8-bit bus width
//!   left active by Qualcomm ABL, and never unmasks GIC IRQs (`SIGNAL_EN = 0`).
//! - Clears `HOST_CONTROL_1.DMA_SEL` (`[4:3]`) to `0b00` while preserving
//!   `EXT_DAT_WIDTH` (bit 5, 8-bit bus) and sets `TRANSFER_MODE.DMA_EN = 0` for
//!   strict PIO transfers.
//! - Uses bounded `CNTVCT_EL0` timeouts on every poll loop so hardware issues
//!   report full live register diagnostics instead of hanging.

#[cfg(target_arch = "aarch64")]
use crate::gpt::SECTOR_BYTES;

/// Standard SDHCI register offsets inside verified `hc_mem`
/// (`0x0c0c_4000..0x0c0c_5000`).
#[cfg(target_arch = "aarch64")]
const REG_SDMA_OR_BLKCNT32: usize = 0x00;
#[cfg(target_arch = "aarch64")]
const REG_BLK_SIZE: usize = 0x04;
#[cfg(target_arch = "aarch64")]
const REG_BLK_COUNT: usize = 0x06;
#[cfg(target_arch = "aarch64")]
const REG_ARGUMENT: usize = 0x08;
#[cfg(target_arch = "aarch64")]
const REG_TRANSFER_MODE: usize = 0x0C;
#[cfg(target_arch = "aarch64")]
const REG_COMMAND: usize = 0x0E;
#[cfg(target_arch = "aarch64")]
const REG_RESP0: usize = 0x10;
#[cfg(target_arch = "aarch64")]
const REG_BUFFER_DATA_PORT: usize = 0x20;
#[cfg(target_arch = "aarch64")]
const REG_PRESENT_STATE: usize = 0x24;
#[cfg(target_arch = "aarch64")]
const REG_HOST_PWR_BG_WK: usize = 0x28;
#[cfg(target_arch = "aarch64")]
const REG_CLK_TO_RST: usize = 0x2C;
#[cfg(target_arch = "aarch64")]
const REG_INT_STATUS: usize = 0x30;
#[cfg(target_arch = "aarch64")]
const REG_NORMAL_INT_STATUS: usize = 0x30;
#[cfg(target_arch = "aarch64")]
const REG_NORMAL_INT_STATUS_EN: usize = 0x34;
#[cfg(target_arch = "aarch64")]
const REG_ERR_INT_STATUS_EN: usize = 0x36;
#[cfg(target_arch = "aarch64")]
const REG_INT_SIGNAL_EN: usize = 0x38;
#[cfg(target_arch = "aarch64")]
const REG_HOST_CTRL2: usize = 0x3E;
#[cfg(target_arch = "aarch64")]
const REG_CAPABILITIES_0: usize = 0x40;
#[cfg(target_arch = "aarch64")]
const REG_SLOT_HOST_VER: usize = 0xFC;

/// Standard JEDEC/SDHCI Command Queueing Engine offsets inside verified
/// `cmdq_mem` (`0x0c0c_5000..0x0c0c_6000`) — read-only diagnostic peek.
#[cfg(target_arch = "aarch64")]
const CQE_REG_VER: usize = 0x00;
#[cfg(target_arch = "aarch64")]
const CQE_REG_CAP: usize = 0x04;
#[cfg(target_arch = "aarch64")]
const CQE_REG_CFG: usize = 0x08;
#[cfg(target_arch = "aarch64")]
const CQE_REG_CTL: usize = 0x0C;
#[cfg(target_arch = "aarch64")]
const CQE_REG_IS: usize = 0x10;

#[cfg(target_arch = "aarch64")]
const PSTATE_CMD_INHIBIT: u32 = 1 << 0;
#[cfg(target_arch = "aarch64")]
const PSTATE_DAT_INHIBIT: u32 = 1 << 1;

const PWR_SD_BUS_POWER_BIT: u32 = 1 << 8; // bit 0 of POWER_CONTROL (byte 1 of 0x28)
/// `HOST_CONTROL_1` bits `[4:3]` (`DMA_SEL`): clearing both bits selects PIO /
/// disables ADMA while preserving bit 5 (`EXT_DAT_WIDTH` = 8-bit bus).
const HOST_CTRL1_DMA_SEL_MASK: u32 = 0b11 << 3;
const CLK_INT_EN: u32 = 1 << 0;
const CLK_INT_STABLE: u32 = 1 << 1;
const CLK_SD_EN: u32 = 1 << 2;

#[cfg(target_arch = "aarch64")]
const INT_CMD_COMPLETE: u32 = 1 << 0;
#[cfg(target_arch = "aarch64")]
const INT_XFER_COMPLETE: u32 = 1 << 1;
#[cfg(target_arch = "aarch64")]
const INT_BUF_READ_READY: u32 = 1 << 5;
#[cfg(target_arch = "aarch64")]
const INT_ERROR: u32 = 1 << 15;

/// Explicit `NORMAL_INT_STATUS_EN` (`0x34`) mask for PIO polling:
/// `CMD_COMPLETE (0x01) | XFER_COMPLETE (0x02) | BLK_GAP (0x04) | DMA_INT (0x08) | BUF_WR_RDY (0x10) | BUF_RD_RDY (0x20)`.
#[cfg(target_arch = "aarch64")]
const NORMAL_INT_STATUS_EN_PIO: u16 = 0x003F;
/// Explicit `ERR_INT_STATUS_EN` (`0x36`) mask: standard SDHCI 3.00 error bits
/// (CMD/DAT timeout/CRC/end-bit/index, current limit, AutoCMD, ADMA).
#[cfg(target_arch = "aarch64")]
const ERR_INT_STATUS_EN_PIO: u16 = 0x03FF;

/// Transfer Mode flags (`0x0C`, 16-bit): pure PIO (`DMA_EN = 0`).
#[cfg(any(target_arch = "aarch64", test))]
const XFER_DATA_READ: u32 = 1 << 4;
#[cfg(any(target_arch = "aarch64", test))]
const XFER_BLK_CNT_EN: u32 = 1 << 1;
#[cfg(any(target_arch = "aarch64", test))]
const XFER_MULTI_BLK: u32 = 1 << 5;

/// Command flags (`0x0E`, 16-bit).
#[cfg(any(target_arch = "aarch64", test))]
const CMD_RESP_R1: u32 = 0b10; // 48-bit response
#[cfg(target_arch = "aarch64")]
const CMD_RESP_R1B: u32 = 0b11; // 48-bit response with busy check
#[cfg(any(target_arch = "aarch64", test))]
const CMD_CRC_CHECK: u32 = 1 << 3;
#[cfg(any(target_arch = "aarch64", test))]
const CMD_IDX_CHECK: u32 = 1 << 4;
#[cfg(any(target_arch = "aarch64", test))]
const CMD_DATA_PRESENT: u32 = 1 << 5;

#[cfg(target_arch = "aarch64")]
const CMD12_STOP_TRANSMISSION: u32 = 12;
#[cfg(any(target_arch = "aarch64", test))]
const CMD17_READ_SINGLE_BLOCK: u32 = 17;
#[cfg(any(target_arch = "aarch64", test))]
const CMD18_READ_MULTIPLE_BLOCK: u32 = 18;

/// Maximum sectors per `CMD18` multi-block PIO transfer (64 KiB).
pub const MAX_MULTI_SECTORS: usize = 128;

/// Diagnostic snapshot of live SDHCI `hc_mem` controller state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SdhciSnapshot {
    pub host_version: u16,
    pub capabilities_0: u32,
    pub present_state: u32,
    pub host_pwr_reg: u32,
    pub clk_to_rst_reg: u32,
    pub int_status: u32,
    pub int_stat_en: u16,
    pub err_stat_en: u16,
    pub sig_en: u32,
    pub hostctl2: u16,
    pub transfer_mode: u16,
    pub block_size: u16,
    pub block_count: u16,
    pub sdma_or_blkcnt32: u32,
}

impl SdhciSnapshot {
    pub const fn bus_powered(&self) -> bool {
        (self.host_pwr_reg & PWR_SD_BUS_POWER_BIT) != 0
    }

    pub const fn clocks_active(&self) -> bool {
        (self.clk_to_rst_reg & (CLK_INT_EN | CLK_INT_STABLE | CLK_SD_EN))
            == (CLK_INT_EN | CLK_INT_STABLE | CLK_SD_EN)
    }

    pub const fn host_ctrl1(&self) -> u8 {
        (self.host_pwr_reg & 0xff) as u8
    }

    pub const fn power_ctrl(&self) -> u8 {
        ((self.host_pwr_reg >> 8) & 0xff) as u8
    }

    pub const fn clock_ctrl(&self) -> u16 {
        (self.clk_to_rst_reg & 0xffff) as u16
    }
}

/// Read-only diagnostic snapshot of the SDHCI Command Queueing Engine
/// (`cmdq_mem` at `0x0c0c_5000`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CqeSnapshot {
    pub ver: u32,
    pub cap: u32,
    pub cfg: u32,
    pub ctl: u32,
    pub is: u32,
}

impl CqeSnapshot {
    pub const fn enabled(&self) -> bool {
        (self.cfg & 1) != 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SdhciError {
    NotReadyByBootloader(SdhciSnapshot),
    LbaOverflow,
    BufferNotSectorAligned,
    TimeoutCmdInhibit,
    TimeoutDatInhibit,
    TimeoutCmdComplete {
        cmd: u32,
        int_status: u32,
        pstate: u32,
    },
    TimeoutBufReadReady {
        lba: u32,
        int_status: u32,
        pstate: u32,
        resp0: u32,
    },
    TimeoutXferComplete {
        lba: u32,
        int_status: u32,
        pstate: u32,
        resp0: u32,
        blk_size: u16,
        blk_cnt: u16,
        xfer_mode: u16,
        tail_u16: u16,
    },
    HardwareError {
        cmd: u32,
        int_status: u32,
        resp0: u32,
        pstate: u32,
    },
}

/// Build the 32-bit combined value `(COMMAND << 16) | TRANSFER_MODE` for `0x0C..0x0F`.
pub const fn encode_xfer_cmd(xfer_mode: u32, cmd_index: u32, cmd_flags: u32) -> u32 {
    let cmd16 = encode_cmd16(cmd_index, cmd_flags) as u32;
    (cmd16 << 16) | (xfer_mode & 0xffff)
}

/// Build the 16-bit `COMMAND` register (`0x0E`) value.
pub const fn encode_cmd16(cmd_index: u32, cmd_flags: u32) -> u16 {
    (((cmd_index & 0x3f) << 8) | (cmd_flags & 0xff)) as u16
}

/// Clear `HOST_CONTROL_1.DMA_SEL` (`bits [4:3]`) for pure PIO while preserving
/// `EXT_DAT_WIDTH` (bit 5, 8-bit eMMC) and `POWER_CONTROL` / `BLOCK_GAP` / `WAKEUP`.
pub const fn clear_host_ctrl1_dma_sel(host_pwr_reg: u32) -> u32 {
    host_pwr_reg & !HOST_CTRL1_DMA_SEL_MASK
}

#[cfg(target_arch = "aarch64")]
pub struct ReadOnlySdhci {
    base: usize,
    timeout_ticks: u64,
    snapshot: SdhciSnapshot,
}

#[cfg(target_arch = "aarch64")]
impl ReadOnlySdhci {
    /// Read the raw live SDHCI `hc_mem` register snapshot without mutating any register.
    ///
    /// # Safety
    /// `base` must point to a mapped 4 KiB Device-nGnRnE SDHCI `hc_mem` page.
    pub unsafe fn peek_snapshot(base: u64) -> SdhciSnapshot {
        // SAFETY: Caller guarantees `base` is mapped Device-nGnRnE SDHCI MMIO.
        unsafe { read_snapshot(base as usize) }
    }

    /// Read the raw live Command Queueing Engine (`cmdq_mem`) register snapshot
    /// without mutating any register.
    ///
    /// # Safety
    /// `cmdq_base` must point to a mapped 4 KiB Device-nGnRnE `cmdq_mem` page.
    pub unsafe fn peek_cqe_snapshot(cmdq_base: u64) -> CqeSnapshot {
        let base = cmdq_base as usize;
        // SAFETY: Caller guarantees `cmdq_base` is mapped Device-nGnRnE `cmdq_mem`.
        unsafe {
            CqeSnapshot {
                ver: mmio_read32(base, CQE_REG_VER),
                cap: mmio_read32(base, CQE_REG_CAP),
                cfg: mmio_read32(base, CQE_REG_CFG),
                ctl: mmio_read32(base, CQE_REG_CTL),
                is: mmio_read32(base, CQE_REG_IS),
            }
        }
    }

    /// Inspect and bind the already-initialized SDHCI controller at `base`
    /// (verified `/soc/sdhci@c0c4000`). Fails loudly if ABL did not leave bus
    /// power and internal clock stable.
    ///
    /// Configures pure PIO polling:
    /// - Clears `HOST_CONTROL_1.DMA_SEL` (`[4:3] = 0b00`) while preserving
    ///   `EXT_DAT_WIDTH` (`0x20`, 8-bit bus) and `POWER_CONTROL`.
    /// - Keeps `SD_CLK_EN` active and sets `TIMEOUT_CONTROL = 0x0E` (no reset).
    /// - Explicitly enables `NORMAL_INT_STATUS_EN` (`0x34`) and
    ///   `ERR_INT_STATUS_EN` (`0x36`) while keeping `INT_SIGNAL_EN` (`0x38`) = 0.
    ///
    /// # Safety
    /// `base` must point to a mapped 4 KiB Device-nGnRnE SDHCI `hc_mem` page.
    pub unsafe fn attach(base: u64, cntfrq_hz: u64) -> Result<Self, SdhciError> {
        let base_usize = base as usize;
        // SAFETY: Caller guarantees `base` is mapped Device-nGnRnE SDHCI MMIO.
        let raw_snap = unsafe { read_snapshot(base_usize) };
        let int_clk_ready = (raw_snap.clk_to_rst_reg & (CLK_INT_EN | CLK_INT_STABLE))
            == (CLK_INT_EN | CLK_INT_STABLE);
        if !raw_snap.bus_powered() || !int_clk_ready {
            return Err(SdhciError::NotReadyByBootloader(raw_snap));
        }

        // Clear `DMA_SEL` bits [4:3] in `HOST_CONTROL_1` for pure PIO while
        // preserving `EXT_DAT_WIDTH` (bit 5 = 8-bit bus) and `POWER_CONTROL`.
        let host_pwr_pio = clear_host_ctrl1_dma_sel(raw_snap.host_pwr_reg);
        // Preserve ABL's `CLOCK_CONTROL` (low 16 bits), ensuring `SD_CLK_EN` is
        // ungated; set `TIMEOUT_CONTROL` (byte 2) = 0x0E without any SW reset bit.
        let clk_to = (raw_snap.clk_to_rst_reg & 0x0000_FFFF) | CLK_SD_EN | (0x0Eu32 << 16);

        // SAFETY: Valid SDHCI register writes; IRQs remain masked (`SIGNAL_EN = 0`).
        unsafe {
            mmio_write32(base_usize, REG_HOST_PWR_BG_WK, host_pwr_pio);
            mmio_write32(base_usize, REG_CLK_TO_RST, clk_to);
            mmio_write32(base_usize, REG_INT_SIGNAL_EN, 0);
            mmio_write16(
                base_usize,
                REG_NORMAL_INT_STATUS_EN,
                NORMAL_INT_STATUS_EN_PIO,
            );
            mmio_write16(base_usize, REG_ERR_INT_STATUS_EN, ERR_INT_STATUS_EN_PIO);
            mmio_write32(base_usize, REG_INT_STATUS, 0xFFFF_FFFF);
            dsb_sy();
        }

        // Read back post-attach state so diagnostics reflect exact active regs.
        // SAFETY: Valid mapped Device-nGnRnE SDHCI MMIO.
        let snapshot = unsafe { read_snapshot(base_usize) };

        // Generous 500 ms per-operation polling timeout via `CNTFRQ_EL0`.
        let timeout_ticks = (cntfrq_hz / 2).max(1);
        Ok(Self {
            base: base_usize,
            timeout_ticks,
            snapshot,
        })
    }

    pub const fn initial_snapshot(&self) -> SdhciSnapshot {
        self.snapshot
    }

    /// Read a fresh live snapshot of `hc_mem` registers.
    pub fn snapshot(&self) -> SdhciSnapshot {
        // SAFETY: `self.base` is validated mapped SDHCI MMIO.
        unsafe { read_snapshot(self.base) }
    }

    /// Read one 512-byte sector at `lba` using read-only PIO `CMD17`.
    pub fn read_sector(&self, lba: u64, dst: &mut [u8; SECTOR_BYTES]) -> Result<(), SdhciError> {
        let lba32 = u32::try_from(lba).map_err(|_| SdhciError::LbaOverflow)?;
        self.wait_ready_cmd_dat()?;

        // SAFETY: Validated mapped SDHCI MMIO; pure PIO read (`DMA_EN = 0`).
        // Write `BLK_SIZE`, `BLK_COUNT`, `ARGUMENT`, and `TRANSFER_MODE` (`0x0C`)
        // strictly BEFORE triggering `COMMAND` (`0x0E`).
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
            mmio_write16(self.base, REG_BLK_SIZE, SECTOR_BYTES as u16);
            mmio_write16(self.base, REG_BLK_COUNT, 1);
            mmio_write32(self.base, REG_ARGUMENT, lba32);
            mmio_write16(self.base, REG_TRANSFER_MODE, XFER_DATA_READ as u16);
            dsb_sy();
            let cmd16 = encode_cmd16(
                CMD17_READ_SINGLE_BLOCK,
                CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
            );
            mmio_write16(self.base, REG_COMMAND, cmd16);
            dsb_sy();
        }

        let resp0 = self.wait_int(CMD17_READ_SINGLE_BLOCK, INT_CMD_COMPLETE)?;
        self.wait_buf_read_ready(lba32, resp0)?;
        self.drain_sector_fifo(dst);
        let tail_u16 = u16::from_le_bytes([dst[SECTOR_BYTES - 2], dst[SECTOR_BYTES - 1]]);
        self.wait_xfer_complete(lba32, resp0, tail_u16)?;
        // SAFETY: Clear W1C interrupt status after read completion.
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
        }
        Ok(())
    }

    /// Read `dst.len() / 512` contiguous sectors starting at `start_lba` via
    /// chunked read-only PIO `CMD18` + `CMD12` (falling back to `CMD17` for
    /// 1-sector remainders).
    pub fn read_sectors(&self, start_lba: u64, dst: &mut [u8]) -> Result<(), SdhciError> {
        if !dst.len().is_multiple_of(SECTOR_BYTES) {
            return Err(SdhciError::BufferNotSectorAligned);
        }
        let total_sectors = dst.len() / SECTOR_BYTES;
        let mut done = 0usize;
        while done < total_sectors {
            let chunk = (total_sectors - done).min(MAX_MULTI_SECTORS);
            let lba = start_lba + (done as u64);
            let slice = &mut dst[done * SECTOR_BYTES..(done + chunk) * SECTOR_BYTES];
            if chunk == 1 {
                let mut sec = [0u8; SECTOR_BYTES];
                self.read_sector(lba, &mut sec)?;
                slice.copy_from_slice(&sec);
            } else {
                self.read_multi_chunk(lba, chunk, slice)?;
            }
            done += chunk;
        }
        Ok(())
    }

    fn read_multi_chunk(
        &self,
        start_lba: u64,
        sectors: usize,
        dst: &mut [u8],
    ) -> Result<(), SdhciError> {
        let lba32 = u32::try_from(start_lba).map_err(|_| SdhciError::LbaOverflow)?;
        self.wait_ready_cmd_dat()?;

        // SAFETY: Validated mapped SDHCI MMIO; pure PIO multi-block read (`DMA_EN = 0`).
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
            mmio_write16(self.base, REG_BLK_SIZE, SECTOR_BYTES as u16);
            mmio_write16(self.base, REG_BLK_COUNT, sectors as u16);
            mmio_write32(self.base, REG_ARGUMENT, lba32);
            let xfer_mode = (XFER_DATA_READ | XFER_BLK_CNT_EN | XFER_MULTI_BLK) as u16;
            mmio_write16(self.base, REG_TRANSFER_MODE, xfer_mode);
            dsb_sy();
            let cmd16 = encode_cmd16(
                CMD18_READ_MULTIPLE_BLOCK,
                CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
            );
            mmio_write16(self.base, REG_COMMAND, cmd16);
            dsb_sy();
        }

        let resp0 = self.wait_int(CMD18_READ_MULTIPLE_BLOCK, INT_CMD_COMPLETE)?;
        for i in 0..sectors {
            self.wait_buf_read_ready(lba32.wrapping_add(i as u32), resp0)?;
            let sec_dst = &mut dst[i * SECTOR_BYTES..(i + 1) * SECTOR_BYTES];
            self.drain_sector_fifo_slice(sec_dst);
        }
        let tail_u16 = u16::from_le_bytes([dst[dst.len() - 2], dst[dst.len() - 1]]);
        self.wait_xfer_complete(lba32, resp0, tail_u16)?;

        // Issue manual `CMD12` (`STOP_TRANSMISSION`, R1b) to return card cleanly to TRAN.
        self.wait_cmd_inhibit()?;
        // SAFETY: Standard read-only `CMD12` stop transmission after `CMD18`.
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
            mmio_write32(self.base, REG_ARGUMENT, 0);
            mmio_write16(self.base, REG_TRANSFER_MODE, 0);
            dsb_sy();
            let stop_cmd = encode_cmd16(
                CMD12_STOP_TRANSMISSION,
                CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1B,
            );
            mmio_write16(self.base, REG_COMMAND, stop_cmd);
            dsb_sy();
        }
        let _ = self.wait_int(CMD12_STOP_TRANSMISSION, INT_CMD_COMPLETE)?;
        self.wait_ready_cmd_dat()?;
        // SAFETY: Clear W1C interrupt status.
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
        }
        Ok(())
    }

    fn wait_cmd_inhibit(&self) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `PRESENT_STATE`.
            let ps = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
            if (ps & PSTATE_CMD_INHIBIT) == 0 {
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                return Err(SdhciError::TimeoutCmdInhibit);
            }
        }
    }

    fn wait_ready_cmd_dat(&self) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `PRESENT_STATE`.
            let ps = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
            if (ps & (PSTATE_CMD_INHIBIT | PSTATE_DAT_INHIBIT)) == 0 {
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                return Err(if (ps & PSTATE_CMD_INHIBIT) != 0 {
                    SdhciError::TimeoutCmdInhibit
                } else {
                    SdhciError::TimeoutDatInhibit
                });
            }
        }
    }

    fn wait_int(&self, cmd: u32, mask: u32) -> Result<u32, SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read R1 response and clear error flags.
                let resp0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd,
                    int_status: st,
                    resp0,
                    pstate,
                });
            }
            if (st & mask) == mask {
                // SAFETY: Read R1 response and W1C clear only the acknowledged normal bit.
                let resp0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                unsafe { mmio_write16(self.base, REG_NORMAL_INT_STATUS, mask as u16) };
                return Ok(resp0);
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                // SAFETY: Diagnostic read of `PRESENT_STATE`.
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                return Err(SdhciError::TimeoutCmdComplete {
                    cmd,
                    int_status: st,
                    pstate,
                });
            }
        }
    }

    fn wait_buf_read_ready(&self, lba: u32, resp0: u32) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read response and clear error status.
                let r0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd: CMD17_READ_SINGLE_BLOCK,
                    int_status: st,
                    resp0: r0,
                    pstate,
                });
            }
            if (st & INT_BUF_READ_READY) != 0 {
                // SAFETY: W1C clear `BUF_READ_READY` (16-bit write) before draining FIFO.
                unsafe {
                    mmio_write16(self.base, REG_NORMAL_INT_STATUS, INT_BUF_READ_READY as u16)
                };
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                // SAFETY: Diagnostic read of `PRESENT_STATE`.
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                return Err(SdhciError::TimeoutBufReadReady {
                    lba,
                    int_status: st,
                    pstate,
                    resp0,
                });
            }
        }
    }

    fn wait_xfer_complete(&self, lba: u32, resp0: u32, tail_u16: u16) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read response and clear error status.
                let r0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd: CMD18_READ_MULTIPLE_BLOCK,
                    int_status: st,
                    resp0: r0,
                    pstate,
                });
            }
            if (st & INT_XFER_COMPLETE) != 0 {
                // SAFETY: W1C clear `XFER_COMPLETE`.
                unsafe { mmio_write16(self.base, REG_NORMAL_INT_STATUS, INT_XFER_COMPLETE as u16) };
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                // SAFETY: Diagnostic read-only snapshot of live controller state.
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                let blk_size = unsafe { mmio_read16(self.base, REG_BLK_SIZE) };
                let blk_cnt = unsafe { mmio_read16(self.base, REG_BLK_COUNT) };
                let xfer_mode = unsafe { mmio_read16(self.base, REG_TRANSFER_MODE) };
                return Err(SdhciError::TimeoutXferComplete {
                    lba,
                    int_status: st,
                    pstate,
                    resp0,
                    blk_size,
                    blk_cnt,
                    xfer_mode,
                    tail_u16,
                });
            }
        }
    }

    fn drain_sector_fifo(&self, dst: &mut [u8; SECTOR_BYTES]) {
        self.drain_sector_fifo_slice(dst);
    }

    fn drain_sector_fifo_slice(&self, dst: &mut [u8]) {
        for chunk in dst.chunks_exact_mut(4) {
            // SAFETY: `BUF_READ_READY` confirmed 128 × 32-bit words are ready in FIFO.
            let word = unsafe { mmio_read32(self.base, REG_BUFFER_DATA_PORT) };
            chunk.copy_from_slice(&word.to_le_bytes());
        }
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn read_snapshot(base: usize) -> SdhciSnapshot {
    // SAFETY: Caller guarantees `base` is mapped Device-nGnRnE SDHCI MMIO.
    unsafe {
        let slot_ver = mmio_read32(base, REG_SLOT_HOST_VER);
        SdhciSnapshot {
            host_version: (slot_ver >> 16) as u16,
            capabilities_0: mmio_read32(base, REG_CAPABILITIES_0),
            present_state: mmio_read32(base, REG_PRESENT_STATE),
            host_pwr_reg: mmio_read32(base, REG_HOST_PWR_BG_WK),
            clk_to_rst_reg: mmio_read32(base, REG_CLK_TO_RST),
            int_status: mmio_read32(base, REG_INT_STATUS),
            int_stat_en: mmio_read16(base, REG_NORMAL_INT_STATUS_EN),
            err_stat_en: mmio_read16(base, REG_ERR_INT_STATUS_EN),
            sig_en: mmio_read32(base, REG_INT_SIGNAL_EN),
            hostctl2: mmio_read16(base, REG_HOST_CTRL2),
            transfer_mode: mmio_read16(base, REG_TRANSFER_MODE),
            block_size: mmio_read16(base, REG_BLK_SIZE),
            block_count: mmio_read16(base, REG_BLK_COUNT),
            sdma_or_blkcnt32: mmio_read32(base, REG_SDMA_OR_BLKCNT32),
        }
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn dsb_sy() {
    // SAFETY: Data synchronization barrier for Device-nGnRnE MMIO ordering.
    unsafe {
        core::arch::asm!("dsb sy", options(nostack, preserves_flags));
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn mmio_read16(base: usize, offset: usize) -> u16 {
    // SAFETY: Aligned 16-bit Device-nGnRnE MMIO read within mapped 4 KiB page.
    unsafe { core::ptr::read_volatile((base + offset) as *const u16) }
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn mmio_write16(base: usize, offset: usize, value: u16) {
    // SAFETY: Aligned 16-bit Device-nGnRnE MMIO write within mapped 4 KiB page.
    unsafe { core::ptr::write_volatile((base + offset) as *mut u16, value) }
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
    fn encodes_readonly_sdhci_commands_with_zero_dma() {
        let cmd17 = encode_xfer_cmd(
            XFER_DATA_READ,
            CMD17_READ_SINGLE_BLOCK,
            CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
        );
        // DMA_EN (bit 0) must be 0; DATA_READ (bit 4) must be 1; cmd index = 17.
        assert_eq!(cmd17 & 1, 0);
        assert_eq!(cmd17 & XFER_DATA_READ, XFER_DATA_READ);
        assert_eq!((cmd17 >> 24) & 0x3f, 17);

        let cmd18 = encode_xfer_cmd(
            XFER_DATA_READ | XFER_BLK_CNT_EN | XFER_MULTI_BLK,
            CMD18_READ_MULTIPLE_BLOCK,
            CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
        );
        assert_eq!(cmd18 & 1, 0);
        assert_eq!(cmd18 & 0xffff, 0x0032);
        assert_eq!((cmd18 >> 24) & 0x3f, 18);

        // Clearing DMA_SEL ([4:3] = 0x18) on observed ABL hostctl=0x38 leaves
        // EXT_DAT_WIDTH (0x20, 8-bit bus) and pwr=0x0b intact.
        assert_eq!(clear_host_ctrl1_dma_sel(0x0000_0b38), 0x0000_0b20);

        let snap = SdhciSnapshot {
            host_version: 0x6b02,
            capabilities_0: 0x742d_c8b2,
            present_state: 0x01f8_00f0,
            host_pwr_reg: 0x0000_0b20,
            clk_to_rst_reg: 0x000e_0007,
            int_status: 0,
            int_stat_en: 0x003f,
            err_stat_en: 0x03ff,
            sig_en: 0,
            hostctl2: 0,
            transfer_mode: 0x0010,
            block_size: 512,
            block_count: 1,
            sdma_or_blkcnt32: 0,
        };
        assert!(snap.bus_powered());
        assert!(snap.clocks_active());
        assert_eq!(snap.host_ctrl1(), 0x20);
        assert_eq!(snap.power_ctrl(), 0x0b);
    }
}
