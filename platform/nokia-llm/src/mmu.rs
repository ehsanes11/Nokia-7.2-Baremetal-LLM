//! XPU-safe AArch64 EL1 identity-mapped MMU + I/D-cache setup for physical
//! Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660).
//!
//! Uses a 4 KiB translation granule with 39-bit VA (`T0SZ = 25`, 3-level walk
//! starting at L1):
//! - `L1[0..=1]` (`0x0000_0000..0x8000_0000`): unmapped (`0`) — zero MMIO touches.
//! - `L1[2..=7]` (`0x8000_0000..0x2_0000_0000`, 6 GiB RAM window): L2 tables
//!   of 2 MiB blocks built strictly from the live FDT RAM banks and static
//!   reservations:
//!   - Active continuous-splash framebuffer (`0x9d40_0000..0x9de0_0000`, 10 MiB
//!     covering all `1080×2340×4` bytes inside verified 35 MiB
//!     `splash_region@9d400000`): **Normal Non-Cacheable (`Attr2 = 0x44`,
//!     PXN+UXN)** so `fb-console` writes stream live to MDSS video-mode DMA
//!     without cache-maintenance lag.
//!   - Any 2 MiB block overlapping any other static `/reserved-memory` or
//!     `/memreserve/` region (e.g. TrustZone/Hyp/Modem/ADSP/CDSP/WLAN carveouts
//!     in `0x8560_0000..0x9f80_0000`): **UNMAPPED (`0`)** to prevent speculative
//!     CPU prefetches from triggering Qualcomm XPU violations.
//!   - All remaining whole 2 MiB blocks strictly inside FDT RAM banks (including
//!     kernel/initrd/FDT in `0x8000_0000..0x8560_0000` and upper Bank 1
//!     `0x1_0000_0000..0x1_fd80_0000`): **Normal Write-Back Read/Write-Allocate
//!     Inner-Shareable (`Attr1 = 0xFF`)**.

use arm64_boot_contract::{PhysicalRange, Reservation};

pub const GIB: u64 = 1024 * 1024 * 1024;
pub const TWO_MIB: u64 = 2 * 1024 * 1024;
pub const FOUR_KIB: u64 = 4096;
pub const L1_START_INDEX: usize = 2; // 0x8000_0000
pub const L2_TABLE_COUNT: usize = 6; // 0x8000_0000 .. 0x2_0000_0000 (6 GiB)
pub const RAM_WINDOW_BASE: u64 = (L1_START_INDEX as u64) * GIB;
pub const RAM_WINDOW_END: u64 = RAM_WINDOW_BASE + (L2_TABLE_COUNT as u64) * GIB;

/// Verified Nokia 7.2 internal eMMC SDHCI controller (`sdhc1 = /soc/sdhci@c0c4000`,
/// `qcom,sdhci-msm-v5`, `hc_mem = 0x0c0c_4000`, size `0x1000`).
pub const NOKIA_SDHCI1_BASE: u64 = 0x0c0c_4000;
/// Verified Nokia 7.2 internal eMMC SDHCI Command Queueing register page
/// (`sdhc1 = /soc/sdhci@c0c4000`, `cmdq_mem = 0x0c0c_5000`, size `0x1000`).
pub const NOKIA_SDHCI1_CMDQ_BASE: u64 = 0x0c0c_5000;
/// Verified Nokia 7.2 touchscreen SPI controller (`/soc/spi@c178000`,
/// `qcom,spi-qup-v2`, BLSP1 QUP4, `spi_physical = 0x0c17_8000`, size `0x600`).
pub const NOKIA_SPI4_QUP_BASE: u64 = 0x0c17_8000;
/// Verified Nokia 7.2 GCC clock controller (`/soc/clock-controller@100000`,
/// `qcom,gcc-sdm660`): 4 KiB pages for `BLSP1_AHB` vote/halt and `QUP4_SPI`.
pub const NOKIA_GCC_BASE: u64 = 0x0010_0000;
pub const NOKIA_GCC_BLSP1_AHB_HALT_PAGE: u64 = 0x0011_7000;
pub const NOKIA_GCC_QUP4_SPI_PAGE: u64 = 0x0011_f000;
pub const NOKIA_GCC_APCS_VOTE_PAGE: u64 = 0x0015_2000;
/// Verified Nokia 7.2 TLMM NORTH tile (`/soc/pinctrl@03000000`, `qcom,sdm660-pinctrl`,
/// `north = 0x0390_0000`): 4 KiB pages for `GPIO 12..15` (`blsp_spi4`),
/// `GPIO 66` (`focaltech,reset-gpio`), and `GPIO 67` (`focaltech,irq-gpio`).
pub const NOKIA_TLMM_NORTH_BASE: u64 = 0x0390_0000;
pub const NOKIA_TLMM_GPIO12_PAGE: u64 = NOKIA_TLMM_NORTH_BASE + 12 * FOUR_KIB;
pub const NOKIA_TLMM_GPIO13_PAGE: u64 = NOKIA_TLMM_NORTH_BASE + 13 * FOUR_KIB;
pub const NOKIA_TLMM_GPIO14_PAGE: u64 = NOKIA_TLMM_NORTH_BASE + 14 * FOUR_KIB;
pub const NOKIA_TLMM_GPIO15_PAGE: u64 = NOKIA_TLMM_NORTH_BASE + 15 * FOUR_KIB;
pub const NOKIA_TLMM_GPIO66_PAGE: u64 = NOKIA_TLMM_NORTH_BASE + 66 * FOUR_KIB;
pub const NOKIA_TLMM_GPIO67_PAGE: u64 = NOKIA_TLMM_NORTH_BASE + 67 * FOUR_KIB;

/// Maximum distinct 2 MiB L2 slots supported for surgical 4 KiB Device-nGnRnE
/// MMIO mappings inside `L1[0]` (`0x0000_0000..0x4000_0000`): GCC, TLMM NORTH,
/// and BLSP1/SDHCI (`0x0c00_0000..0x0c20_0000`).
pub const MAX_MMIO_L2_SLOTS: usize = 3;
/// Verified Nokia 7.2 continuous-splash framebuffer base (`splash_region@9d400000`).
pub const NOKIA_FB_BASE: u64 = 0x9d40_0000;
/// 2 MiB-aligned mapping size covering all `1080 * 2340 * 4 = 10,108,800` bytes
/// inside the verified 35 MiB `splash_region@9d400000`.
pub const NOKIA_FB_MAP_SIZE: u64 = 5 * TWO_MIB;

/// `Attr0 = 0x00` (Device-nGnRnE),
/// `Attr1 = 0xFF` (Normal Inner/Outer WB RW-Alloc),
/// `Attr2 = 0x44` (Normal Inner/Outer Non-Cacheable — continuous splash FB).
pub const MAIR_EL1_VALUE: u64 = 0x0000_0000_0044_FF00;

/// `SCTLR_EL1` bits: `M` (MMU), `C` (D-cache), `I` (I-cache).
pub const SCTLR_M: u64 = 1 << 0;
pub const SCTLR_C: u64 = 1 << 2;
pub const SCTLR_I: u64 = 1 << 12;
pub const SCTLR_MCI_MASK: u64 = SCTLR_M | SCTLR_C | SCTLR_I;

const DESC_BLOCK: u64 = 0b01;
const DESC_TABLE: u64 = 0b11;
const DESC_PAGE: u64 = 0b11;
const ATTR_IDX_DEVICE: u64 = 0 << 2;
const ATTR_IDX_NORMAL_WB: u64 = 1 << 2;
const ATTR_IDX_NORMAL_NC: u64 = 2 << 2;
const SH_INNER: u64 = 0b11 << 8;
const ACCESS_FLAG: u64 = 1 << 10;
const PXN: u64 = 1 << 53;
const UXN: u64 = 1 << 54;

/// Build `TCR_EL1` for 4 KiB granule, 39-bit TTBR0 VA (`T0SZ = 25`), TTBR1
/// disabled (`EPD1 = 1`), WB-WA inner-shareable walks, and hardware `IPS`.
pub const fn build_tcr_el1(parange: u64) -> u64 {
    let ips = if parange > 5 { 5 } else { parange };
    let t0sz = 25u64;
    let irgn0_wb_wa = 0b01u64 << 8;
    let orgn0_wb_wa = 0b01u64 << 10;
    let sh0_inner = 0b11u64 << 12;
    let tg0_4k = 0b00u64 << 14;
    let epd1_disable = 1u64 << 23;
    t0sz | irgn0_wb_wa | orgn0_wb_wa | sh0_inner | tg0_4k | epd1_disable | (ips << 32)
}

pub const fn normal_wb_l2_block(base: u64) -> u64 {
    (base & 0x0000_FFFF_FFE0_0000) | DESC_BLOCK | ATTR_IDX_NORMAL_WB | SH_INNER | ACCESS_FLAG | UXN
}

pub const fn normal_nc_l2_block(base: u64) -> u64 {
    (base & 0x0000_FFFF_FFE0_0000)
        | DESC_BLOCK
        | ATTR_IDX_NORMAL_NC
        | SH_INNER
        | ACCESS_FLAG
        | PXN
        | UXN
}

pub const fn table_descriptor(next_table_phys: u64) -> u64 {
    (next_table_phys & 0x0000_FFFF_FFFF_F000) | DESC_TABLE
}

pub const fn device_l3_page(base: u64) -> u64 {
    (base & 0x0000_FFFF_FFFF_F000) | DESC_PAGE | ATTR_IDX_DEVICE | ACCESS_FLAG | PXN | UXN
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MmuError {
    UnsupportedExceptionLevel(u64),
    MmuOrCacheAlreadyEnabled(u64),
    MisalignedPageTable,
    InvalidFramebufferRange,
    InvalidMmioPage,
    RamOutsideMappedWindow,
    NoMappedRamBlocks,
    FramebufferNotMapped,
    EnableVerificationFailed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MmuStats {
    pub ram_wb_2m_blocks: usize,
    pub fb_nc_2m_blocks: usize,
    pub skipped_reserved_2m_blocks: usize,
    pub device_4k_pages: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MmuReport {
    pub el: u64,
    pub mair_el1: u64,
    pub tcr_el1: u64,
    pub ttbr0_el1: u64,
    pub sctlr_el1: u64,
    pub stats: MmuStats,
}

#[repr(C, align(4096))]
pub struct IdentityPageTables {
    pub l1: [u64; 512],
    pub l2_mmio: [u64; 512],
    pub l3_mmio: [[u64; 512]; MAX_MMIO_L2_SLOTS],
    pub l2_ram: [[u64; 512]; L2_TABLE_COUNT],
}

impl Default for IdentityPageTables {
    fn default() -> Self {
        Self::new()
    }
}

impl IdentityPageTables {
    pub const fn new() -> Self {
        Self {
            l1: [0; 512],
            l2_mmio: [0; 512],
            l3_mmio: [[0; 512]; MAX_MMIO_L2_SLOTS],
            l2_ram: [[0; 512]; L2_TABLE_COUNT],
        }
    }

    /// Populate identity-mapped L1/L2 descriptors covering safe FDT RAM banks
    /// as Normal WB-WA, `fb_range` as Normal Non-Cacheable, leaving every other
    /// static reserved-memory / memreserve block unmapped (`0`).
    pub fn populate(
        &mut self,
        ram: &[PhysicalRange],
        reservations: &[Reservation],
        fb_range: PhysicalRange,
    ) -> Result<MmuStats, MmuError> {
        self.populate_with_mmio_page(ram, reservations, fb_range, None)
    }

    /// Same as [`Self::populate`], plus optionally maps ONE exact 4 KiB
    /// Device-nGnRnE page inside `0x0000_0000..0x4000_0000` (used for verified
    /// `/soc/sdhci@c0c4000` `hc_mem` while leaving every other low MMIO address
    /// unmapped).
    pub fn populate_with_mmio_page(
        &mut self,
        ram: &[PhysicalRange],
        reservations: &[Reservation],
        fb_range: PhysicalRange,
        mmio_page_base: Option<u64>,
    ) -> Result<MmuStats, MmuError> {
        match mmio_page_base {
            Some(page) => self.populate_with_mmio_pages(ram, reservations, fb_range, &[page]),
            None => self.populate_with_mmio_pages(ram, reservations, fb_range, &[]),
        }
    }

    /// Same as [`Self::populate`], plus maps an explicit list of verified 4 KiB
    /// Device-nGnRnE pages across up to [`MAX_MMIO_L2_SLOTS`] distinct 2 MiB
    /// blocks inside `0x0000_0000..0x4000_0000` (e.g. GCC, TLMM NORTH, and
    /// SDHCI/BLSP1), leaving every other low MMIO address unmapped.
    pub fn populate_with_mmio_pages(
        &mut self,
        ram: &[PhysicalRange],
        reservations: &[Reservation],
        fb_range: PhysicalRange,
        mmio_pages: &[u64],
    ) -> Result<MmuStats, MmuError> {
        let l1_addr = self.l1.as_ptr() as u64;
        if l1_addr & 0xfff != 0 {
            return Err(MmuError::MisalignedPageTable);
        }
        let fb_end = fb_range
            .end()
            .map_err(|_| MmuError::InvalidFramebufferRange)?;
        if fb_range.base < RAM_WINDOW_BASE
            || fb_end > RAM_WINDOW_END
            || !fb_range.base.is_multiple_of(TWO_MIB)
            || !fb_range.size.is_multiple_of(TWO_MIB)
        {
            return Err(MmuError::InvalidFramebufferRange);
        }

        self.l1.fill(0);
        self.l2_mmio.fill(0);
        for l3 in &mut self.l3_mmio {
            l3.fill(0);
        }
        for table in &mut self.l2_ram {
            table.fill(0);
        }

        let mut device_4k_pages = 0usize;
        if !mmio_pages.is_empty() {
            let l2_phys = self.l2_mmio.as_ptr() as u64;
            if (l2_phys & 0xfff) != 0 {
                return Err(MmuError::MisalignedPageTable);
            }
            let mut slot_l2_idx: [Option<usize>; MAX_MMIO_L2_SLOTS] = [None; MAX_MMIO_L2_SLOTS];
            for &mmio_base in mmio_pages {
                if mmio_base >= GIB || !mmio_base.is_multiple_of(FOUR_KIB) {
                    return Err(MmuError::InvalidMmioPage);
                }
                let l2_idx = (mmio_base / TWO_MIB) as usize;
                let l3_idx = ((mmio_base % TWO_MIB) / FOUR_KIB) as usize;
                let slot = if let Some(pos) = slot_l2_idx.iter().position(|&s| s == Some(l2_idx)) {
                    pos
                } else if let Some(pos) = slot_l2_idx.iter().position(|s| s.is_none()) {
                    slot_l2_idx[pos] = Some(l2_idx);
                    pos
                } else {
                    return Err(MmuError::InvalidMmioPage);
                };
                if self.l3_mmio[slot][l3_idx] == 0 {
                    self.l3_mmio[slot][l3_idx] = device_l3_page(mmio_base);
                    device_4k_pages += 1;
                }
            }
            let mut any_slot = false;
            for (slot, maybe_l2) in slot_l2_idx.into_iter().enumerate() {
                if let Some(l2_idx) = maybe_l2 {
                    let l3_phys = self.l3_mmio[slot].as_ptr() as u64;
                    if (l3_phys & 0xfff) != 0 {
                        return Err(MmuError::MisalignedPageTable);
                    }
                    self.l2_mmio[l2_idx] = table_descriptor(l3_phys);
                    any_slot = true;
                }
            }
            if any_slot {
                self.l1[0] = table_descriptor(l2_phys);
            }
        }

        let mut table_used = [false; L2_TABLE_COUNT];
        let mut ram_wb_2m_blocks = 0usize;
        let mut fb_nc_2m_blocks = 0usize;
        let mut skipped_reserved_2m_blocks = 0usize;

        for bank in ram {
            let bank_end = bank.end().map_err(|_| MmuError::RamOutsideMappedWindow)?;
            if bank.base < RAM_WINDOW_BASE || bank_end > RAM_WINDOW_END {
                return Err(MmuError::RamOutsideMappedWindow);
            }
            // Only map whole 2 MiB blocks strictly contained inside `bank`.
            let first_block = align_up_u64(bank.base, TWO_MIB);
            let last_block_end = bank_end & !(TWO_MIB - 1);
            let mut block = first_block;
            while block < last_block_end {
                let block_end = block + TWO_MIB;
                let offset = block - RAM_WINDOW_BASE;
                let l2_idx = (offset / GIB) as usize;
                let entry_idx = ((offset % GIB) / TWO_MIB) as usize;

                let in_fb = block >= fb_range.base && block_end <= fb_end;
                if in_fb {
                    self.l2_ram[l2_idx][entry_idx] = normal_nc_l2_block(block);
                    table_used[l2_idx] = true;
                    fb_nc_2m_blocks += 1;
                } else if overlaps_any_reservation(block, block_end, reservations) {
                    // Leave unmapped (`0`) to prevent speculative fetches into
                    // Qualcomm TrustZone/Hyp/Modem XPU carveouts.
                    skipped_reserved_2m_blocks += 1;
                } else {
                    self.l2_ram[l2_idx][entry_idx] = normal_wb_l2_block(block);
                    table_used[l2_idx] = true;
                    ram_wb_2m_blocks += 1;
                }

                block = block_end;
            }
        }

        if ram_wb_2m_blocks == 0 {
            return Err(MmuError::NoMappedRamBlocks);
        }
        let expected_fb_blocks = (fb_range.size / TWO_MIB) as usize;
        if fb_nc_2m_blocks != expected_fb_blocks {
            return Err(MmuError::FramebufferNotMapped);
        }

        for (i, used) in table_used.into_iter().enumerate() {
            if used {
                let l2_phys = self.l2_ram[i].as_ptr() as u64;
                if l2_phys & 0xfff != 0 {
                    return Err(MmuError::MisalignedPageTable);
                }
                self.l1[L1_START_INDEX + i] = table_descriptor(l2_phys);
            }
        }

        Ok(MmuStats {
            ram_wb_2m_blocks,
            fb_nc_2m_blocks,
            skipped_reserved_2m_blocks,
            device_4k_pages,
        })
    }
}

fn align_up_u64(value: u64, align: u64) -> u64 {
    let mask = align - 1;
    value.saturating_add(mask) & !mask
}

fn overlaps_any_reservation(
    block_start: u64,
    block_end: u64,
    reservations: &[Reservation],
) -> bool {
    for res in reservations {
        if let Some(range) = res.range {
            if let Ok(res_end) = range.end() {
                if block_start < res_end && range.base < block_end {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(target_arch = "aarch64")]
static mut PAGE_TABLES: IdentityPageTables = IdentityPageTables::new();

/// Enable the EL1 MMU, I-cache, and D-cache using an identity map built from
/// the live FDT RAM banks and static reservations.
///
/// # Safety
/// Must be called once during single-core EL1 bring-up while `M == 0, C == 0, I == 0`,
/// with the running image, stack, FDT, and initrd located inside non-reserved
/// 2 MiB blocks of `ram`, and `fb_range` located inside verified splash RAM.
#[cfg(target_arch = "aarch64")]
pub unsafe fn enable_el1_mmu_and_caches(
    ram: &[PhysicalRange],
    reservations: &[Reservation],
    fb_range: PhysicalRange,
) -> Result<MmuReport, MmuError> {
    // SAFETY: Caller upholds EL1 bring-up invariants with no extra MMIO page.
    unsafe { enable_el1_mmu_and_caches_with_mmio(ram, reservations, fb_range, None) }
}

/// Same as [`enable_el1_mmu_and_caches`], additionally mapping one verified
/// 4 KiB Device-nGnRnE MMIO page (e.g. `/soc/sdhci@c0c4000`).
///
/// # Safety
/// Same invariants as [`enable_el1_mmu_and_caches`]; `mmio_page_base` must be
/// a verified 4 KiB-aligned SoC peripheral page inside `0x0..0x4000_0000`.
#[cfg(target_arch = "aarch64")]
pub unsafe fn enable_el1_mmu_and_caches_with_mmio(
    ram: &[PhysicalRange],
    reservations: &[Reservation],
    fb_range: PhysicalRange,
    mmio_page_base: Option<u64>,
) -> Result<MmuReport, MmuError> {
    match mmio_page_base {
        // SAFETY: Caller upholds all EL1 MMU bring-up and MMIO page invariants.
        Some(page) => unsafe {
            enable_el1_mmu_and_caches_with_mmio_pages(ram, reservations, fb_range, &[page])
        },
        // SAFETY: Caller upholds all EL1 MMU bring-up invariants with no MMIO pages.
        None => unsafe {
            enable_el1_mmu_and_caches_with_mmio_pages(ram, reservations, fb_range, &[])
        },
    }
}

/// Same as [`enable_el1_mmu_and_caches`], additionally mapping an explicit list
/// of verified 4 KiB Device-nGnRnE MMIO pages inside one 2 MiB block of
/// `0x0..0x4000_0000` (e.g., `/soc/sdhci@c0c4000` `hc_mem` + `cmdq_mem`).
///
/// # Safety
/// Same invariants as [`enable_el1_mmu_and_caches`]; every address in
/// `mmio_pages` must be a verified 4 KiB-aligned SoC peripheral page.
#[cfg(target_arch = "aarch64")]
pub unsafe fn enable_el1_mmu_and_caches_with_mmio_pages(
    ram: &[PhysicalRange],
    reservations: &[Reservation],
    fb_range: PhysicalRange,
    mmio_pages: &[u64],
) -> Result<MmuReport, MmuError> {
    use core::arch::asm;
    use core::ptr::addr_of_mut;

    let current_el: u64;
    // SAFETY: Reading `CurrentEL` is side-effect-free at EL1.
    unsafe {
        asm!("mrs {}, CurrentEL", out(reg) current_el, options(nomem, nostack, preserves_flags));
    }
    let el = (current_el >> 2) & 0x3;
    if el != 1 {
        return Err(MmuError::UnsupportedExceptionLevel(el));
    }

    let sctlr_before: u64;
    // SAFETY: Verified `CurrentEL == 1` above.
    unsafe {
        asm!("mrs {}, sctlr_el1", out(reg) sctlr_before, options(nomem, nostack, preserves_flags));
    }
    if (sctlr_before & SCTLR_MCI_MASK) != 0 {
        return Err(MmuError::MmuOrCacheAlreadyEnabled(sctlr_before));
    }

    let mmfr0: u64;
    // SAFETY: `ID_AA64MMFR0_EL1` is readable at EL1.
    unsafe {
        asm!("mrs {}, id_aa64mmfr0_el1", out(reg) mmfr0, options(nomem, nostack, preserves_flags));
    }
    let parange = mmfr0 & 0xf;
    let tcr = build_tcr_el1(parange);

    // SAFETY: Single-core bring-up before MMU activation; exclusive access to static table.
    let tables = unsafe { &mut *addr_of_mut!(PAGE_TABLES) };
    let stats = tables.populate_with_mmio_pages(ram, reservations, fb_range, mmio_pages)?;
    let ttbr0 = tables.l1.as_ptr() as u64;

    // SAFETY: `ttbr0` points to our 4 KiB-aligned identity page tables covering
    // the executing code, stack, FDT, initrd, upper Bank 1 heap, and Normal-NC
    // continuous-splash framebuffer while excluding Qualcomm static carveouts.
    unsafe {
        asm!(
            "msr mair_el1, {mair}",
            "msr tcr_el1, {tcr}",
            "msr ttbr0_el1, {ttbr0}",
            "dsb ish",
            "isb",
            "tlbi vmalle1",
            "ic iallu",
            "dsb ish",
            "isb",
            mair = in(reg) MAIR_EL1_VALUE,
            tcr = in(reg) tcr,
            ttbr0 = in(reg) ttbr0,
            options(nostack),
        );

        let sctlr_new = sctlr_before | SCTLR_MCI_MASK;
        asm!(
            "msr sctlr_el1, {sctlr}",
            "dsb ish",
            "isb",
            sctlr = in(reg) sctlr_new,
            options(nostack),
        );
    }

    let sctlr_after: u64;
    // SAFETY: Read-back verification of `SCTLR_EL1`.
    unsafe {
        asm!("mrs {}, sctlr_el1", out(reg) sctlr_after, options(nomem, nostack, preserves_flags));
    }
    if (sctlr_after & SCTLR_MCI_MASK) != SCTLR_MCI_MASK {
        return Err(MmuError::EnableVerificationFailed);
    }

    Ok(MmuReport {
        el,
        mair_el1: MAIR_EL1_VALUE,
        tcr_el1: tcr,
        ttbr0_el1: ttbr0,
        sctlr_el1: sctlr_after,
        stats,
    })
}

/// Clean a memory range `[base, base + len)` from D-cache to Point of Coherency
/// (`dc cvac` + `dsb sy`) so secondary cores starting with MMU/D-cache OFF read
/// up-to-date boot arguments and page tables from DRAM.
///
/// # Safety
/// Caller must ensure `[base, base + len)` is mapped readable memory.
#[cfg(target_arch = "aarch64")]
pub unsafe fn clean_dcache_to_poc(base: usize, len: usize) {
    use core::arch::asm;

    let ctr_el0: u64;
    // SAFETY: `CTR_EL0` is readable at EL1 with no side effects.
    unsafe {
        asm!("mrs {}, ctr_el0", out(reg) ctr_el0, options(nomem, nostack, preserves_flags));
    }
    let dminline_log2_words = ((ctr_el0 >> 16) & 0xf) as usize;
    let line_bytes = 4usize << dminline_log2_words;
    let start = base & !(line_bytes - 1);
    let end = base.saturating_add(len);
    let mut addr = start;
    while addr < end {
        // SAFETY: Caller guarantees `[base, base + len)` is mapped memory.
        unsafe {
            asm!("dc cvac, {}", in(reg) addr, options(nostack, preserves_flags));
        }
        addr = addr.saturating_add(line_bytes);
    }
    // SAFETY: Ensure all cache line cleans reach PoC before PSCI CPU_ON.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
    }
}

/// Clean and invalidate a memory range `[base, base + len)` to Point of
/// Coherency (`dc civac` + `dsb sy`). Used around non-coherent 64-bit ADMA2
/// DMA buffers (64-byte-aligned static bounce buffer) before and after DMA.
///
/// # Safety
/// Caller must ensure `[base, base + len)` is mapped Normal memory exclusively
/// owned by the caller and aligned to cache-line boundaries so adjacent data is
/// not disturbed.
#[cfg(target_arch = "aarch64")]
pub unsafe fn clean_invalidate_dcache_to_poc(base: usize, len: usize) {
    use core::arch::asm;

    let ctr_el0: u64;
    // SAFETY: `CTR_EL0` is readable at EL1 with no side effects.
    unsafe {
        asm!("mrs {}, ctr_el0", out(reg) ctr_el0, options(nomem, nostack, preserves_flags));
    }
    let dminline_log2_words = ((ctr_el0 >> 16) & 0xf) as usize;
    let line_bytes = 4usize << dminline_log2_words;
    let start = base & !(line_bytes - 1);
    let end = base.saturating_add(len);
    let mut addr = start;
    while addr < end {
        // SAFETY: Caller guarantees `[base, base + len)` is exclusively owned mapped memory.
        unsafe {
            asm!("dc civac, {}", in(reg) addr, options(nostack, preserves_flags));
        }
        addr = addr.saturating_add(line_bytes);
    }
    // SAFETY: Complete cache maintenance before DMA start or CPU reads after DMA.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
    }
}

/// Clean the static EL1 identity page tables to Point of Coherency before
/// starting secondary CPUs.
///
/// # Safety
/// Must be called after `enable_el1_mmu_and_caches` has populated `PAGE_TABLES`.
#[cfg(target_arch = "aarch64")]
pub unsafe fn clean_page_tables_to_poc() {
    use core::mem::size_of;
    use core::ptr::addr_of;
    // SAFETY: `PAGE_TABLES` is mapped Normal WB-WA in our identity map.
    unsafe {
        clean_dcache_to_poc(
            addr_of!(PAGE_TABLES) as usize,
            size_of::<IdentityPageTables>(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arm64_boot_contract::ReservationKind;
    extern crate std;
    use std::boxed::Box;

    #[test]
    fn maps_safe_ram_and_nc_splash_while_leaving_xpu_carveouts_unmapped() {
        let mut tables = Box::new(IdentityPageTables::new());
        let ram = [
            PhysicalRange::new(0x8000_0000, 0x8000_0000),
            PhysicalRange::new(0x1_0000_0000, 0xfd8c_0000),
        ];
        // Verified Nokia 7.2 static reserved span (TZ/Hyp/Modem/ADSP/CDSP + splash + dfps).
        let reservations = [
            Reservation::resolved(
                ReservationKind::FdtReservedMemory,
                PhysicalRange::new(0x8560_0000, 0x17e0_0000), // 0x8560_0000..0x9d40_0000
            ),
            Reservation::resolved(
                ReservationKind::FdtReservedMemory,
                PhysicalRange::new(0x9d40_0000, 0x0230_0000), // splash_region
            ),
            Reservation::resolved(
                ReservationKind::FdtReservedMemory,
                PhysicalRange::new(0x9f7f_f000, 0x1000), // dfps
            ),
        ];
        let fb = PhysicalRange::new(NOKIA_FB_BASE, NOKIA_FB_MAP_SIZE);
        let stats = tables.populate(&ram, &reservations, fb).unwrap();

        assert_eq!(stats.fb_nc_2m_blocks, 5);
        // L1[0..=1] (< 0x8000_0000) must remain completely unmapped.
        assert_eq!(tables.l1[0], 0);
        assert_eq!(tables.l1[1], 0);
        // L1[2..=7] must all be valid table descriptors.
        for idx in 2..=7 {
            assert_eq!(tables.l1[idx] & 0b11, DESC_TABLE);
        }
        // Kernel/FDT block at 0x8000_0000 (L2[0][0]) -> Normal WB.
        assert_eq!(tables.l2_ram[0][0], normal_wb_l2_block(0x8000_0000));
        // TrustZone/WLAN block at 0x8560_0000 (offset 0x560_0000 = index 43) -> UNMAPPED!
        assert_eq!(tables.l2_ram[0][43], 0);
        // Modem block at 0x8ac0_0000 (index 86) -> UNMAPPED!
        assert_eq!(tables.l2_ram[0][86], 0);
        // Active framebuffer 0x9d40_0000..0x9de0_0000 (indices 234..=238) -> Normal NC!
        for i in 0..5 {
            assert_eq!(
                tables.l2_ram[0][234 + i],
                normal_nc_l2_block(NOKIA_FB_BASE + (i as u64) * TWO_MIB)
            );
        }
        // Unused splash tail 0x9de0_0000 (index 239) -> UNMAPPED!
        assert_eq!(tables.l2_ram[0][239], 0);
        // Bank 1 start 0x1_0000_0000 (L2[2][0]) -> Normal WB!
        assert_eq!(tables.l2_ram[2][0], normal_wb_l2_block(0x1_0000_0000));
        // Bank 1 unmapped tail >= 0x1_fd80_0000 (L2[5][508..512]) -> UNMAPPED!
        assert_eq!(tables.l2_ram[5][508], 0);
        assert_eq!(stats.device_4k_pages, 0);

        // Now verify exact 4 KiB Device-nGnRnE mapping across 3 distinct 2 MiB
        // L2 blocks: SDHCI/SPI4 (L2[96]), GCC (L2[0]), and TLMM NORTH (L2[28]).
        let stats_mmio = tables
            .populate_with_mmio_pages(
                &ram,
                &reservations,
                fb,
                &[
                    NOKIA_SDHCI1_BASE,
                    NOKIA_SDHCI1_CMDQ_BASE,
                    NOKIA_SPI4_QUP_BASE,
                    NOKIA_GCC_QUP4_SPI_PAGE,
                    NOKIA_TLMM_GPIO12_PAGE,
                ],
            )
            .unwrap();
        assert_eq!(stats_mmio.device_4k_pages, 5);
        assert_eq!(tables.l1[0] & 0b11, DESC_TABLE);
        assert_eq!(tables.l1[1], 0);
        assert_eq!(tables.l2_mmio[96] & 0b11, DESC_TABLE);
        assert_eq!(tables.l2_mmio[0] & 0b11, DESC_TABLE);
        assert_eq!(tables.l2_mmio[28] & 0b11, DESC_TABLE);
        assert_eq!(tables.l2_mmio[95], 0);
        assert_eq!(tables.l2_mmio[97], 0);
        assert_eq!(tables.l3_mmio[0][196], device_l3_page(NOKIA_SDHCI1_BASE));
        assert_eq!(
            tables.l3_mmio[0][197],
            device_l3_page(NOKIA_SDHCI1_CMDQ_BASE)
        );
        assert_eq!(tables.l3_mmio[0][376], device_l3_page(NOKIA_SPI4_QUP_BASE));
        assert_eq!(tables.l3_mmio[0][195], 0);
        assert_eq!(tables.l3_mmio[0][198], 0);
        assert_eq!(
            tables.l3_mmio[1][0x11f],
            device_l3_page(NOKIA_GCC_QUP4_SPI_PAGE)
        );
        assert_eq!(
            tables.l3_mmio[2][0x10c],
            device_l3_page(NOKIA_TLMM_GPIO12_PAGE)
        );
        // TrustZone block at 0x8560_0000 remains UNMAPPED.
        assert_eq!(tables.l2_ram[0][43], 0);
    }

    #[test]
    fn tcr_encodes_39bit_va_and_caps_ips() {
        let tcr = build_tcr_el1(2);
        assert_eq!(tcr & 0x3f, 25);
        assert_eq!((tcr >> 23) & 1, 1);
        assert_eq!((tcr >> 32) & 0x7, 2);
        assert_eq!((build_tcr_el1(9) >> 32) & 0x7, 5);
    }
}
