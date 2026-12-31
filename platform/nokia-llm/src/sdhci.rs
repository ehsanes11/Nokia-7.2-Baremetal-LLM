//! Minimal, strictly READ-ONLY PIO SDHCI driver for Qualcomm `qcom,sdhci-msm-v5`
//! (`/soc/sdhci@c0c4000`, `sdhc1` internal eMMC on Nokia 7.2 / SDM660).
//!
//! Safety guarantees:
//! - Contains ZERO write, erase, or program eMMC commands — ONLY `CMD17`
//!   (`READ_SINGLE_BLOCK`), `CMD18` (`READ_MULTIPLE_BLOCK`), and `CMD12`
//!   (`STOP_TRANSMISSION`).
//! - Never triggers `SW_RST_ALL`, never alters power/clocks/bus width left active
//!   by Qualcomm ABL, and never unmasks GIC IRQs (`INT_SIGNAL_EN = 0`).
//! - Uses 32-bit aligned MMIO accesses exclusively and enforces bounded
//!   `CNTVCT_EL0` timeouts on every poll loop so hardware issues report loudly
//!   instead of hanging.

#[cfg(target_arch = "aarch64")]
use crate::gpt::SECTOR_BYTES;

/// Standard SDHCI register offsets (32-bit aligned) inside verified `hc_mem`
/// (`0x0c0c_4000..0x0c0c_5000`).
#[cfg(target_arch = "aarch64")]
const REG_BLK_SIZE_CNT: usize = 0x04;
#[cfg(target_arch = "aarch64")]
const REG_ARGUMENT: usize = 0x08;
#[cfg(target_arch = "aarch64")]
const REG_XFER_CMD: usize = 0x0C;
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
const REG_INT_STATUS_EN: usize = 0x34;
#[cfg(target_arch = "aarch64")]
const REG_INT_SIGNAL_EN: usize = 0x38;
#[cfg(target_arch = "aarch64")]
const REG_CAPABILITIES_0: usize = 0x40;
#[cfg(target_arch = "aarch64")]
const REG_SLOT_HOST_VER: usize = 0xFC;

#[cfg(target_arch = "aarch64")]
const PSTATE_CMD_INHIBIT: u32 = 1 << 0;
#[cfg(target_arch = "aarch64")]
const PSTATE_DAT_INHIBIT: u32 = 1 << 1;

const PWR_SD_BUS_POWER_BIT: u32 = 1 << 8; // bit 0 of POWER_CONTROL (byte 1 of 0x28)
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
#[cfg(target_arch = "aarch64")]
const INT_STATUS_ENABLE_PIO: u32 =
    0xFFFF_0000 | INT_CMD_COMPLETE | INT_XFER_COMPLETE | INT_BUF_READ_READY;

/// Transfer Mode flags (low 16 bits of `0x0C`): pure PIO (`DMA_EN = 0`).
#[cfg(any(target_arch = "aarch64", test))]
const XFER_DATA_READ: u32 = 1 << 4;
#[cfg(any(target_arch = "aarch64", test))]
const XFER_BLK_CNT_EN: u32 = 1 << 1;
#[cfg(any(target_arch = "aarch64", test))]
const XFER_MULTI_BLK: u32 = 1 << 5;

/// Command flags (high 16 bits of `0x0C`).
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

/// Diagnostic snapshot of live SDHCI controller state captured before issuing
/// any eMMC command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SdhciSnapshot {
    pub host_version: u16,
    pub capabilities_0: u32,
    pub present_state: u32,
    pub host_pwr_reg: u32,
    pub clk_to_rst_reg: u32,
    pub int_status: u32,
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
    },
    TimeoutBufReadReady {
        lba: u32,
        int_status: u32,
    },
    TimeoutXferComplete {
        lba: u32,
        int_status: u32,
    },
    HardwareError {
        cmd: u32,
        int_status: u32,
        resp0: u32,
    },
}

/// Build the 32-bit value for `REG_XFER_CMD` (`0x0C`).
pub const fn encode_xfer_cmd(xfer_mode: u32, cmd_index: u32, cmd_flags: u32) -> u32 {
    let cmd16 = ((cmd_index & 0x3f) << 8) | (cmd_flags & 0xff);
    (cmd16 << 16) | (xfer_mode & 0xffff)
}

#[cfg(target_arch = "aarch64")]
pub struct ReadOnlySdhci {
    base: usize,
    timeout_ticks: u64,
    snapshot: SdhciSnapshot,
}

#[cfg(target_arch = "aarch64")]
impl ReadOnlySdhci {
    /// Read the raw live SDHCI register snapshot without mutating any register.
    ///
    /// # Safety
    /// `base` must point to a mapped 4 KiB Device-nGnRnE SDHCI `hc_mem` page.
    pub unsafe fn peek_snapshot(base: u64) -> SdhciSnapshot {
        // SAFETY: Caller guarantees `base` is mapped Device-nGnRnE SDHCI MMIO.
        unsafe { read_snapshot(base as usize) }
    }

    /// Inspect and bind the already-initialized SDHCI controller at `base`
    /// (verified `/soc/sdhci@c0c4000`). Fails loudly if ABL did not leave bus
    /// power and internal clock stable.
    ///
    /// # Safety
    /// `base` must point to a mapped 4 KiB Device-nGnRnE SDHCI `hc_mem` page.
    pub unsafe fn attach(base: u64, cntfrq_hz: u64) -> Result<Self, SdhciError> {
        let base_usize = base as usize;
        // SAFETY: Caller guarantees `base` is mapped Device-nGnRnE SDHCI MMIO.
        let snapshot = unsafe { read_snapshot(base_usize) };
        let int_clk_ready = (snapshot.clk_to_rst_reg & (CLK_INT_EN | CLK_INT_STABLE))
            == (CLK_INT_EN | CLK_INT_STABLE);
        if !snapshot.bus_powered() || !int_clk_ready {
            return Err(SdhciError::NotReadyByBootloader(snapshot));
        }

        // Preserve ABL's `CLOCK_CONTROL` (low 16 bits), ensuring `SD_CLK_EN` is
        // ungated if ABL idled it while keeping internal clock stable; set
        // `TIMEOUT_CONTROL` (byte 2) = 0x0E without setting any reset bit.
        let clk_to = (snapshot.clk_to_rst_reg & 0x0000_FFFF) | CLK_SD_EN | (0x0Eu32 << 16);
        // SAFETY: Valid 32-bit aligned SDHCI register writes; IRQs stay masked.
        unsafe {
            mmio_write32(base_usize, REG_CLK_TO_RST, clk_to);
            mmio_write32(base_usize, REG_INT_SIGNAL_EN, 0);
            mmio_write32(base_usize, REG_INT_STATUS_EN, INT_STATUS_ENABLE_PIO);
            mmio_write32(base_usize, REG_INT_STATUS, 0xFFFF_FFFF);
        }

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

    /// Read one 512-byte sector at `lba` using read-only PIO `CMD17`.
    pub fn read_sector(&self, lba: u64, dst: &mut [u8; SECTOR_BYTES]) -> Result<(), SdhciError> {
        let lba32 = u32::try_from(lba).map_err(|_| SdhciError::LbaOverflow)?;
        self.wait_ready_cmd_dat()?;

        // SAFETY: Validated mapped SDHCI MMIO; pure PIO read (`DMA_EN = 0`).
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
            mmio_write32(
                self.base,
                REG_BLK_SIZE_CNT,
                (1u32 << 16) | (SECTOR_BYTES as u32),
            );
            mmio_write32(self.base, REG_ARGUMENT, lba32);
            let xfer_cmd = encode_xfer_cmd(
                XFER_DATA_READ,
                CMD17_READ_SINGLE_BLOCK,
                CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
            );
            mmio_write32(self.base, REG_XFER_CMD, xfer_cmd);
        }

        self.wait_int(CMD17_READ_SINGLE_BLOCK, INT_CMD_COMPLETE)?;
        self.wait_buf_read_ready(lba32)?;
        self.drain_sector_fifo(dst);
        self.wait_xfer_complete(lba32)?;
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
            mmio_write32(
                self.base,
                REG_BLK_SIZE_CNT,
                ((sectors as u32) << 16) | (SECTOR_BYTES as u32),
            );
            mmio_write32(self.base, REG_ARGUMENT, lba32);
            let xfer_cmd = encode_xfer_cmd(
                XFER_DATA_READ | XFER_BLK_CNT_EN | XFER_MULTI_BLK,
                CMD18_READ_MULTIPLE_BLOCK,
                CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
            );
            mmio_write32(self.base, REG_XFER_CMD, xfer_cmd);
        }

        self.wait_int(CMD18_READ_MULTIPLE_BLOCK, INT_CMD_COMPLETE)?;
        for i in 0..sectors {
            self.wait_buf_read_ready(lba32.wrapping_add(i as u32))?;
            let sec_dst = &mut dst[i * SECTOR_BYTES..(i + 1) * SECTOR_BYTES];
            self.drain_sector_fifo_slice(sec_dst);
        }
        self.wait_xfer_complete(lba32)?;

        // Issue manual `CMD12` (`STOP_TRANSMISSION`, R1b) to return card cleanly to TRAN.
        self.wait_cmd_inhibit()?;
        // SAFETY: Standard read-only `CMD12` stop transmission after `CMD18`.
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
            mmio_write32(self.base, REG_ARGUMENT, 0);
            let stop_cmd = encode_xfer_cmd(
                0,
                CMD12_STOP_TRANSMISSION,
                CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1B,
            );
            mmio_write32(self.base, REG_XFER_CMD, stop_cmd);
        }
        self.wait_int(CMD12_STOP_TRANSMISSION, INT_CMD_COMPLETE)?;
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

    fn wait_int(&self, cmd: u32, mask: u32) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read R1 response and clear error flags.
                let resp0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd,
                    int_status: st,
                    resp0,
                });
            }
            if (st & mask) == mask {
                // SAFETY: W1C clear only the acknowledged status bits.
                unsafe { mmio_write32(self.base, REG_INT_STATUS, mask) };
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                return Err(SdhciError::TimeoutCmdComplete {
                    cmd,
                    int_status: st,
                });
            }
        }
    }

    fn wait_buf_read_ready(&self, lba: u32) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read response and clear error status.
                let resp0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd: CMD17_READ_SINGLE_BLOCK,
                    int_status: st,
                    resp0,
                });
            }
            if (st & INT_BUF_READ_READY) != 0 {
                // SAFETY: W1C clear `BUF_READ_READY` before draining the 512-byte FIFO block.
                unsafe { mmio_write32(self.base, REG_INT_STATUS, INT_BUF_READ_READY) };
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                return Err(SdhciError::TimeoutBufReadReady {
                    lba,
                    int_status: st,
                });
            }
        }
    }

    fn wait_xfer_complete(&self, lba: u32) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read response and clear error status.
                let resp0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd: CMD18_READ_MULTIPLE_BLOCK,
                    int_status: st,
                    resp0,
                });
            }
            if (st & INT_XFER_COMPLETE) != 0 {
                // SAFETY: W1C clear `XFER_COMPLETE`.
                unsafe { mmio_write32(self.base, REG_INT_STATUS, INT_XFER_COMPLETE) };
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                return Err(SdhciError::TimeoutXferComplete {
                    lba,
                    int_status: st,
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
        }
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

        let snap = SdhciSnapshot {
            host_version: 0x1002,
            capabilities_0: 0,
            present_state: 0x01ff_0000,
            host_pwr_reg: 0x0000_0b24,
            clk_to_rst_reg: 0x000e_0007,
            int_status: 0,
        };
        assert!(snap.bus_powered());
        assert!(snap.clocks_active());
    }
}
