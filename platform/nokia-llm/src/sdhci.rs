//! Minimal, strictly READ-ONLY 64-bit ADMA2 SDHCI driver for Qualcomm
//! `qcom,sdhci-msm-v5` (`/soc/sdhci@c0c4000`, `sdhc1` internal eMMC on
//! Nokia 7.2 / SDM660).
//!
//! Verified live hardware configuration left by Qualcomm ABL:
//! - `ver = 0x6b02` (SDHCI 3.00, Qualcomm MSM v5)
//! - `cap0 = 0x742d_c8b2` (`ADMA2 = 1`, `64bit_sys_bus = 1`, `SDMA = 0`,
//!   `8bit_embedded = 1`, `1.8V`, `200 MHz` base clock)
//! - `hostctl = 0x38` (`EXT_DAT_WIDTH` 8-bit | `DMA_SEL = 0b11` 64-bit ADMA2),
//!   `pwr = 0x0b` (1.8V bus power ON), `clk = 0x0007`, `hctl2 = 0x0003` (HS200),
//!   `CQE` (`0x0c0c_5000`) disabled (`cfg = 0`).
//!
//! Safety guarantees:
//! - Contains ZERO write, erase, or program eMMC commands — ONLY `CMD17`
//!   (`READ_SINGLE_BLOCK`), `CMD18` (`READ_MULTIPLE_BLOCK`), and `CMD12`
//!   (`STOP_TRANSMISSION`).
//! - Never triggers `SW_RST_ALL`, preserves ABL power/clocks/8-bit HS200/ADMA2
//!   64-bit configuration, and keeps `SIGNAL_EN = 0` (IRQs masked).
//! - Uses a dedicated 64-byte-aligned Bank 0 (`< 4 GiB`) 16 KiB DMA bounce
//!   buffer + 64-byte-aligned single-entry 64-bit ADMA2 descriptor with
//!   explicit `dc cvac` / `dc civac` + `dsb sy` cache maintenance so stack
//!   cache lines are never disturbed and transfers never depend on `> 4 GiB`
//!   SMMU mappings.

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
const REG_ADMA_ERR: usize = 0x54;
#[cfg(target_arch = "aarch64")]
const REG_ADMA_SYS_ADDR_LO: usize = 0x58;
#[cfg(target_arch = "aarch64")]
const REG_ADMA_SYS_ADDR_HI: usize = 0x5C;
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
/// `HOST_CONTROL_1` bits `[4:3]` (`DMA_SEL`): `0b11` selects 64-bit ADMA2,
/// matching ABL's observed `hostctl = 0x38` (`EXT_DAT_WIDTH | ADMA2_64`).
const HOST_CTRL1_DMA_SEL_MASK: u32 = 0b11 << 3;
const HOST_CTRL1_DMA_SEL_ADMA2_64: u32 = 0b11 << 3;
const CLK_INT_EN: u32 = 1 << 0;
const CLK_INT_STABLE: u32 = 1 << 1;
const CLK_SD_EN: u32 = 1 << 2;

#[cfg(target_arch = "aarch64")]
const INT_CMD_COMPLETE: u32 = 1 << 0;
#[cfg(target_arch = "aarch64")]
const INT_XFER_COMPLETE: u32 = 1 << 1;
#[cfg(target_arch = "aarch64")]
const INT_ERROR: u32 = 1 << 15;

/// Explicit `NORMAL_INT_STATUS_EN` (`0x34`) mask matching ABL (`0x003F`):
/// `CMD_COMPLETE | XFER_COMPLETE | BLK_GAP | DMA_INT | BUF_WR_RDY | BUF_RD_RDY`.
#[cfg(target_arch = "aarch64")]
const NORMAL_INT_STATUS_EN_DMA: u16 = 0x003F;
/// Explicit `ERR_INT_STATUS_EN` (`0x36`) mask matching ABL (`0x07FF`):
/// standard SDHCI 3.00 error bits including `ADMA_ERR` (bit 9) and `TUNING_ERR`.
#[cfg(target_arch = "aarch64")]
const ERR_INT_STATUS_EN_DMA: u16 = 0x07FF;

/// Transfer Mode flags (`0x0C`, 16-bit).
#[cfg(any(target_arch = "aarch64", test))]
const XFER_DMA_EN: u32 = 1 << 0;
#[cfg(any(target_arch = "aarch64", test))]
const XFER_BLK_CNT_EN: u32 = 1 << 1;
#[cfg(any(target_arch = "aarch64", test))]
const XFER_DATA_READ: u32 = 1 << 4;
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

/// Maximum sectors per `CMD18` ADMA2 transfer chunk (`32 × 512 B = 16 KiB`).
/// Sized so the static Bank 0 bounce buffer keeps `.bss` compact (`+16 KiB`)
/// while delivering full ADMA2 speed (`< 0.5 s` for 91.9 MiB).
pub const MAX_MULTI_SECTORS: usize = 32;
pub const DMA_CHUNK_BYTES: usize = MAX_MULTI_SECTORS * 512;

/// ADMA2 descriptor attribute bits: `VALID (0x01) | END (0x02) | ACT_TRAN (0x20)`.
pub const ADMA2_ATTR_TRAN_END: u16 = 0x0023;

/// Single 64-bit ADMA2 descriptor (96-bit SDHCI v3.00 layout padded to 16 bytes
/// with trailing zero so it is also valid for 128-bit SDHCI v4.00 layout when
/// `END = 1`).
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Adma2Desc64 {
    pub attr: u16,
    pub length: u16,
    pub addr_lo: u32,
    pub addr_hi: u32,
    pub reserved: u32,
}

impl Adma2Desc64 {
    pub const fn empty() -> Self {
        Self {
            attr: 0,
            length: 0,
            addr_lo: 0,
            addr_hi: 0,
            reserved: 0,
        }
    }

    /// Build a single-entry terminal `TRAN` descriptor covering `length_bytes`
    /// (`1..=65535`, non-zero 16-bit length) at 64-bit physical address `phys_addr`.
    pub const fn tran_end(phys_addr: u64, length_bytes: u16) -> Self {
        Self {
            attr: ADMA2_ATTR_TRAN_END,
            length: length_bytes,
            addr_lo: phys_addr as u32,
            addr_hi: (phys_addr >> 32) as u32,
            reserved: 0,
        }
    }
}

/// Dedicated 64-byte-aligned static DMA bounce area in Bank 0 (`.bss`, `< 4 GiB`).
#[cfg(target_arch = "aarch64")]
#[repr(C, align(64))]
struct DmaBounce {
    desc: Adma2Desc64,
    buf: [u8; DMA_CHUNK_BYTES],
}

#[cfg(target_arch = "aarch64")]
static mut DMA_BOUNCE: DmaBounce = DmaBounce {
    desc: Adma2Desc64::empty(),
    buf: [0u8; DMA_CHUNK_BYTES],
};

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
    pub adma_err: u32,
    pub adma_addr_lo: u32,
    pub adma_addr_hi: u32,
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

    pub const fn supports_adma2_64(&self) -> bool {
        ((self.capabilities_0 >> 19) & 1) != 0 && ((self.capabilities_0 >> 28) & 1) != 0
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
    Adma2NotSupported(u32),
    LbaOverflow,
    BufferNotSectorAligned,
    TimeoutCmdInhibit,
    TimeoutDatInhibit,
    TimeoutCmdComplete {
        cmd: u32,
        int_status: u32,
        pstate: u32,
    },
    TimeoutXferComplete {
        lba: u32,
        cmd_int_seen: u32,
        int_status: u32,
        pstate: u32,
        resp0: u32,
        adma_err: u32,
        blk_cnt: u16,
        xfer_mode: u16,
        head_u32: u32,
        tail_u16: u16,
    },
    HardwareError {
        cmd: u32,
        int_status: u32,
        resp0: u32,
        adma_err: u32,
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

/// Select 64-bit ADMA2 (`DMA_SEL = 0b11`) in `HOST_CONTROL_1` while preserving
/// `EXT_DAT_WIDTH` (bit 5, 8-bit bus) and `POWER_CONTROL` / `BLOCK_GAP` / `WAKEUP`.
pub const fn select_host_ctrl1_adma2_64(host_pwr_reg: u32) -> u32 {
    (host_pwr_reg & !HOST_CTRL1_DMA_SEL_MASK) | HOST_CTRL1_DMA_SEL_ADMA2_64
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
    /// (verified `/soc/sdhci@c0c4000`) in **64-bit ADMA2 polling mode**,
    /// matching Qualcomm ABL's verified `hostctl = 0x38` configuration.
    ///
    /// # Safety
    /// `base` must point to a mapped 4 KiB Device-nGnRnE SDHCI `hc_mem` page.
    /// Must only be called on the single primary core (owns static `DMA_BOUNCE`).
    pub unsafe fn attach(base: u64, cntfrq_hz: u64) -> Result<Self, SdhciError> {
        let base_usize = base as usize;
        // SAFETY: Caller guarantees `base` is mapped Device-nGnRnE SDHCI MMIO.
        let raw_snap = unsafe { read_snapshot(base_usize) };
        let int_clk_ready = (raw_snap.clk_to_rst_reg & (CLK_INT_EN | CLK_INT_STABLE))
            == (CLK_INT_EN | CLK_INT_STABLE);
        if !raw_snap.bus_powered() || !int_clk_ready {
            return Err(SdhciError::NotReadyByBootloader(raw_snap));
        }
        if !raw_snap.supports_adma2_64() {
            return Err(SdhciError::Adma2NotSupported(raw_snap.capabilities_0));
        }

        // Preserve ABL's `EXT_DAT_WIDTH` (8-bit bus), `POWER_CONTROL`, and
        // 64-bit ADMA2 selection (`hostctl = 0x38`).
        let host_pwr_dma = select_host_ctrl1_adma2_64(raw_snap.host_pwr_reg);
        let clk_to = (raw_snap.clk_to_rst_reg & 0x0000_FFFF) | CLK_SD_EN | (0x0Eu32 << 16);

        // SAFETY: Valid SDHCI register writes; IRQs remain masked (`SIGNAL_EN = 0`).
        unsafe {
            mmio_write32(base_usize, REG_HOST_PWR_BG_WK, host_pwr_dma);
            mmio_write32(base_usize, REG_CLK_TO_RST, clk_to);
            mmio_write32(base_usize, REG_INT_SIGNAL_EN, 0);
            mmio_write16(
                base_usize,
                REG_NORMAL_INT_STATUS_EN,
                NORMAL_INT_STATUS_EN_DMA,
            );
            mmio_write16(base_usize, REG_ERR_INT_STATUS_EN, ERR_INT_STATUS_EN_DMA);
            mmio_write32(base_usize, REG_INT_STATUS, 0xFFFF_FFFF);
            dsb_sy();
        }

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

    /// Read one 512-byte sector at `lba` using read-only 64-bit ADMA2 `CMD17`.
    pub fn read_sector(&self, lba: u64, dst: &mut [u8; SECTOR_BYTES]) -> Result<(), SdhciError> {
        self.read_chunk_adma2(lba, 1, dst)
    }

    /// Read `dst.len() / 512` contiguous sectors starting at `start_lba` via
    /// chunked read-only 64-bit ADMA2 `CMD18` + `CMD12` (or `CMD17` for 1-sector
    /// chunks), transferring through the 64-byte-aligned Bank 0 bounce buffer.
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
            self.read_chunk_adma2(lba, chunk, slice)?;
            done += chunk;
        }
        Ok(())
    }

    fn read_chunk_adma2(
        &self,
        start_lba: u64,
        sectors: usize,
        dst: &mut [u8],
    ) -> Result<(), SdhciError> {
        use core::ptr::addr_of_mut;

        debug_assert!((1..=MAX_MULTI_SECTORS).contains(&sectors));
        let byte_len = sectors * SECTOR_BYTES;
        debug_assert_eq!(dst.len(), byte_len);

        let lba32 = u32::try_from(start_lba).map_err(|_| SdhciError::LbaOverflow)?;
        self.wait_ready_cmd_dat()?;

        // Prepare 64-byte-aligned Bank 0 (`< 4 GiB`) descriptor & bounce buffer.
        // SAFETY: Single-core synchronous access to static `DMA_BOUNCE`,
        // mapped identity Normal WB-WA. Clean+invalidate bounce buffer before
        // DMA so no dirty lines evict over incoming data; clean descriptor so
        // the ADMA2 engine reads it from DRAM.
        let (desc_phys, buf_ptr) = unsafe {
            let bounce = &mut *addr_of_mut!(DMA_BOUNCE);
            let buf_ptr = bounce.buf.as_mut_ptr();
            let buf_phys = buf_ptr as u64;
            bounce.desc = Adma2Desc64::tran_end(buf_phys, byte_len as u16);
            let desc_ptr = addr_of_mut!(bounce.desc);
            crate::mmu::clean_dcache_to_poc(desc_ptr as usize, core::mem::size_of::<Adma2Desc64>());
            crate::mmu::clean_invalidate_dcache_to_poc(buf_ptr as usize, byte_len);
            (desc_ptr as u64, buf_ptr)
        };

        let is_multi = sectors > 1;
        let (cmd_idx, xfer_mode): (u32, u16) = if is_multi {
            (
                CMD18_READ_MULTIPLE_BLOCK,
                (XFER_DMA_EN | XFER_BLK_CNT_EN | XFER_DATA_READ | XFER_MULTI_BLK) as u16,
            )
        } else {
            (
                CMD17_READ_SINGLE_BLOCK,
                (XFER_DMA_EN | XFER_BLK_CNT_EN | XFER_DATA_READ) as u16,
            )
        };

        // SAFETY: Validated mapped SDHCI MMIO; pure read-only ADMA2 command.
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
            mmio_write32(self.base, REG_ADMA_SYS_ADDR_LO, desc_phys as u32);
            mmio_write32(self.base, REG_ADMA_SYS_ADDR_HI, (desc_phys >> 32) as u32);
            mmio_write16(self.base, REG_BLK_SIZE, SECTOR_BYTES as u16);
            mmio_write16(self.base, REG_BLK_COUNT, sectors as u16);
            mmio_write32(self.base, REG_ARGUMENT, lba32);
            mmio_write16(self.base, REG_TRANSFER_MODE, xfer_mode);
            dsb_sy();
            let cmd16 = encode_cmd16(
                cmd_idx,
                CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
            );
            mmio_write16(self.base, REG_COMMAND, cmd16);
            dsb_sy();
        }

        let (resp0, cmd_int_seen) = self.wait_int(cmd_idx, INT_CMD_COMPLETE)?;
        // If `XFER_COMPLETE` was already raised alongside `CMD_COMPLETE`,
        // `wait_int` only cleared `CMD_COMPLETE`, so `wait_xfer_complete` sees
        // it immediately on the first poll.
        self.wait_xfer_complete(lba32, cmd_idx, cmd_int_seen, resp0, buf_ptr, byte_len)?;

        if is_multi {
            // Issue manual `CMD12` (`STOP_TRANSMISSION`, R1b) to return card to TRAN.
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
        }

        // SAFETY: Clear W1C status, invalidate bounce buffer cache lines after
        // DMA completion, and copy the freshly read sectors to `dst`.
        unsafe {
            mmio_write32(self.base, REG_INT_STATUS, 0xFFFF_FFFF);
            crate::mmu::clean_invalidate_dcache_to_poc(buf_ptr as usize, byte_len);
            core::ptr::copy_nonoverlapping(buf_ptr, dst.as_mut_ptr(), byte_len);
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

    fn wait_int(&self, cmd: u32, mask: u32) -> Result<(u32, u32), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read diagnostic registers and clear error flags.
                let resp0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                let adma_err = unsafe { mmio_read32(self.base, REG_ADMA_ERR) };
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd,
                    int_status: st,
                    resp0,
                    adma_err,
                    pstate,
                });
            }
            if (st & mask) == mask {
                // SAFETY: Read R1 response and W1C clear ONLY the acknowledged bit.
                let resp0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                unsafe { mmio_write16(self.base, REG_NORMAL_INT_STATUS, mask as u16) };
                return Ok((resp0, st));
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

    fn wait_xfer_complete(
        &self,
        lba: u32,
        cmd: u32,
        cmd_int_seen: u32,
        resp0: u32,
        buf_ptr: *const u8,
        byte_len: usize,
    ) -> Result<(), SdhciError> {
        let t0 = crate::timer::read_cntvct_el0();
        loop {
            // SAFETY: Read-only poll of `INT_STATUS`.
            let st = unsafe { mmio_read32(self.base, REG_INT_STATUS) };
            if (st & (INT_ERROR | 0xFFFF_0000)) != 0 {
                // SAFETY: Read diagnostic registers and clear error status.
                let r0 = unsafe { mmio_read32(self.base, REG_RESP0) };
                let adma_err = unsafe { mmio_read32(self.base, REG_ADMA_ERR) };
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                unsafe { mmio_write32(self.base, REG_INT_STATUS, st) };
                return Err(SdhciError::HardwareError {
                    cmd,
                    int_status: st,
                    resp0: r0,
                    adma_err,
                    pstate,
                });
            }
            if (st & INT_XFER_COMPLETE) != 0 {
                // SAFETY: W1C clear `XFER_COMPLETE`.
                unsafe { mmio_write16(self.base, REG_NORMAL_INT_STATUS, INT_XFER_COMPLETE as u16) };
                return Ok(());
            }
            if crate::timer::read_cntvct_el0().saturating_sub(t0) >= self.timeout_ticks {
                // SAFETY: Read-only diagnostic snapshot of controller & bounce buffer.
                let pstate = unsafe { mmio_read32(self.base, REG_PRESENT_STATE) };
                let adma_err = unsafe { mmio_read32(self.base, REG_ADMA_ERR) };
                let blk_cnt = unsafe { mmio_read16(self.base, REG_BLK_COUNT) };
                let xfer_mode = unsafe { mmio_read16(self.base, REG_TRANSFER_MODE) };
                unsafe {
                    crate::mmu::clean_invalidate_dcache_to_poc(buf_ptr as usize, byte_len);
                }
                let head_u32 = unsafe {
                    u32::from_le_bytes([
                        *buf_ptr,
                        *buf_ptr.add(1),
                        *buf_ptr.add(2),
                        *buf_ptr.add(3),
                    ])
                };
                let tail_u16 = unsafe {
                    u16::from_le_bytes([*buf_ptr.add(byte_len - 2), *buf_ptr.add(byte_len - 1)])
                };
                return Err(SdhciError::TimeoutXferComplete {
                    lba,
                    cmd_int_seen,
                    int_status: st,
                    pstate,
                    resp0,
                    adma_err,
                    blk_cnt,
                    xfer_mode,
                    head_u32,
                    tail_u16,
                });
            }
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
            adma_err: mmio_read32(base, REG_ADMA_ERR),
            adma_addr_lo: mmio_read32(base, REG_ADMA_SYS_ADDR_LO),
            adma_addr_hi: mmio_read32(base, REG_ADMA_SYS_ADDR_HI),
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
    fn encodes_readonly_adma2_64_commands_and_descriptor() {
        let cmd17 = encode_xfer_cmd(
            XFER_DMA_EN | XFER_BLK_CNT_EN | XFER_DATA_READ,
            CMD17_READ_SINGLE_BLOCK,
            CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
        );
        // DMA_EN (bit 0) = 1, BLK_CNT_EN (bit 1) = 1, DATA_READ (bit 4) = 1 -> 0x0013.
        assert_eq!(cmd17 & 0xffff, 0x0013);
        assert_eq!((cmd17 >> 24) & 0x3f, 17);

        let cmd18 = encode_xfer_cmd(
            XFER_DMA_EN | XFER_BLK_CNT_EN | XFER_DATA_READ | XFER_MULTI_BLK,
            CMD18_READ_MULTIPLE_BLOCK,
            CMD_DATA_PRESENT | CMD_IDX_CHECK | CMD_CRC_CHECK | CMD_RESP_R1,
        );
        // Matches ABL's exact observed `xfer = 0x0033`.
        assert_eq!(cmd18 & 0xffff, 0x0033);
        assert_eq!((cmd18 >> 24) & 0x3f, 18);

        // Selecting 64-bit ADMA2 preserves 8-bit bus (`0x20`) & `pwr = 0x0b` -> `0x0b38`.
        assert_eq!(select_host_ctrl1_adma2_64(0x0000_0b20), 0x0000_0b38);
        assert_eq!(select_host_ctrl1_adma2_64(0x0000_0b38), 0x0000_0b38);

        // Verify 64-bit ADMA2 descriptor layout (`VALID | END | TRAN = 0x0023`).
        assert_eq!(core::mem::align_of::<Adma2Desc64>(), 64);
        assert!(core::mem::size_of::<Adma2Desc64>() >= 16);
        let desc = Adma2Desc64::tran_end(0x0000_0001_1000_0000, 16384);
        assert_eq!(desc.attr, 0x0023);
        assert_eq!(desc.length, 16384);
        assert_eq!(desc.addr_lo, 0x1000_0000);
        assert_eq!(desc.addr_hi, 0x0000_0001);
        assert_eq!(desc.reserved, 0);

        let snap = SdhciSnapshot {
            host_version: 0x6b02,
            capabilities_0: 0x742d_c8b2,
            present_state: 0x01f8_00f0,
            host_pwr_reg: 0x0000_0b38,
            clk_to_rst_reg: 0x000e_0007,
            int_status: 0,
            int_stat_en: 0x003f,
            err_stat_en: 0x07ff,
            sig_en: 0,
            hostctl2: 0x0003,
            transfer_mode: 0x0033,
            block_size: 512,
            block_count: 0,
            sdma_or_blkcnt32: 0,
            adma_err: 0,
            adma_addr_lo: 0,
            adma_addr_hi: 0,
        };
        assert!(snap.bus_powered());
        assert!(snap.clocks_active());
        assert!(snap.supports_adma2_64());
        assert_eq!(snap.host_ctrl1(), 0x38);
    }
}
