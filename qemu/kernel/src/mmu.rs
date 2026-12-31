//! Minimal AArch64 EL1 identity-mapped MMU + I/D-cache setup for QEMU `virt`.
//!
//! Uses a 4 KiB translation granule with 39-bit VA (`T0SZ = 25`, 3-level walk
//! starting at L1):
//! - `L1[0]` (`0x0000_0000..0x4000_0000`): 1 GiB Device-nGnRnE block covering
//!   QEMU `virt` MMIO peripherals including PL011 UART (`0x0900_0000`).
//! - `L1[1..=4]` (`0x4000_0000..0x1_4000_0000`, 4 GiB window): L2 tables with
//!   2 MiB Normal Write-Back Read/Write-Allocate Inner-Shareable blocks mapped
//!   only for RAM banks discovered from QEMU's live FDT. Unmapped RAM slots
//!   remain zero (invalid/faulting).
//!
//! This module is QEMU `virt`-specific and must not be assumed valid for
//! physical Nokia 7.2 hardware.

use arm64_boot_contract::PhysicalRange;

pub const GIB: u64 = 1024 * 1024 * 1024;
pub const TWO_MIB: u64 = 2 * 1024 * 1024;
pub const RAM_WINDOW_BASE: u64 = GIB;
pub const MAX_RAM_GIB: usize = 4;
pub const RAM_WINDOW_END: u64 = RAM_WINDOW_BASE + (MAX_RAM_GIB as u64) * GIB;

/// `Attr0 = 0x00` (Device-nGnRnE), `Attr1 = 0xFF` (Normal Inner/Outer WB RW-Alloc).
pub const MAIR_EL1_VALUE: u64 = 0x0000_0000_0000_FF00;

/// `SCTLR_EL1` bits: `M` (MMU), `C` (D-cache), `I` (I-cache).
pub const SCTLR_M: u64 = 1 << 0;
pub const SCTLR_C: u64 = 1 << 2;
pub const SCTLR_I: u64 = 1 << 12;
pub const SCTLR_MCI_MASK: u64 = SCTLR_M | SCTLR_C | SCTLR_I;

const DESC_BLOCK: u64 = 0b01;
const DESC_TABLE: u64 = 0b11;
const ATTR_IDX_DEVICE: u64 = 0 << 2;
const ATTR_IDX_NORMAL: u64 = 1 << 2;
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

pub const fn device_l1_block_descriptor(base: u64) -> u64 {
    (base & 0x0000_FFFF_C000_0000) | DESC_BLOCK | ATTR_IDX_DEVICE | ACCESS_FLAG | PXN | UXN
}

pub const fn normal_l2_block_descriptor(base: u64) -> u64 {
    (base & 0x0000_FFFF_FFE0_0000) | DESC_BLOCK | ATTR_IDX_NORMAL | SH_INNER | ACCESS_FLAG | UXN
}

pub const fn table_descriptor(next_table_phys: u64) -> u64 {
    (next_table_phys & 0x0000_FFFF_FFFF_F000) | DESC_TABLE
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MmuError {
    UnsupportedExceptionLevel(u64),
    MmuAlreadyEnabled,
    UartOutsideDeviceWindow,
    MisalignedPageTable,
    RamOutsideMappedWindow,
    NoMappedRamBlocks,
    EnableVerificationFailed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MmuReport {
    pub el: u64,
    pub mair_el1: u64,
    pub tcr_el1: u64,
    pub sctlr_el1: u64,
    pub mapped_2m_blocks: usize,
}

#[repr(C, align(4096))]
pub struct IdentityPageTables {
    pub l1: [u64; 512],
    pub l2_ram: [[u64; 512]; MAX_RAM_GIB],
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
            l2_ram: [[0; 512]; MAX_RAM_GIB],
        }
    }

    /// Populate identity-mapped Device-nGnRnE (`L1[0]`) and Normal WB-WA RAM
    /// 2 MiB blocks for every bank in `ram`. Fails closed if UART or RAM falls
    /// outside the supported QEMU `virt` window or if page tables are misaligned.
    pub fn populate(&mut self, ram: &[PhysicalRange], uart_base: u64) -> Result<usize, MmuError> {
        if uart_base >= RAM_WINDOW_BASE {
            return Err(MmuError::UartOutsideDeviceWindow);
        }
        let l1_addr = self.l1.as_ptr() as u64;
        if l1_addr & 0xfff != 0 {
            return Err(MmuError::MisalignedPageTable);
        }

        self.l1.fill(0);
        for table in &mut self.l2_ram {
            table.fill(0);
        }

        // Map [0x0000_0000, 0x4000_0000) as Device-nGnRnE for QEMU virt MMIO.
        self.l1[0] = device_l1_block_descriptor(0);

        let mut l2_used = [false; MAX_RAM_GIB];
        let mut mapped_blocks = 0usize;

        for bank in ram {
            let Ok(end) = bank.end() else {
                return Err(MmuError::RamOutsideMappedWindow);
            };
            if bank.base < RAM_WINDOW_BASE || end > RAM_WINDOW_END {
                return Err(MmuError::RamOutsideMappedWindow);
            }
            let mut cursor = bank.base & !(TWO_MIB - 1);
            let aligned_end = end
                .checked_add(TWO_MIB - 1)
                .ok_or(MmuError::RamOutsideMappedWindow)?
                & !(TWO_MIB - 1);
            if aligned_end > RAM_WINDOW_END {
                return Err(MmuError::RamOutsideMappedWindow);
            }
            while cursor < aligned_end {
                let l1_idx = (cursor / GIB) as usize;
                let l2_slot = l1_idx - 1;
                let l2_idx = ((cursor % GIB) / TWO_MIB) as usize;
                if self.l2_ram[l2_slot][l2_idx] == 0 {
                    self.l2_ram[l2_slot][l2_idx] = normal_l2_block_descriptor(cursor);
                    mapped_blocks += 1;
                }
                l2_used[l2_slot] = true;
                cursor += TWO_MIB;
            }
        }

        if mapped_blocks == 0 {
            return Err(MmuError::NoMappedRamBlocks);
        }

        for (slot, used) in l2_used.into_iter().enumerate() {
            if used {
                let l2_addr = self.l2_ram[slot].as_ptr() as u64;
                if l2_addr & 0xfff != 0 {
                    return Err(MmuError::MisalignedPageTable);
                }
                self.l1[slot + 1] = table_descriptor(l2_addr);
            }
        }

        Ok(mapped_blocks)
    }
}

#[cfg(target_arch = "aarch64")]
static mut PAGE_TABLES: IdentityPageTables = IdentityPageTables::new();

/// Configure and enable the EL1 MMU, I-cache, and D-cache with identity-mapped
/// tables covering QEMU `virt` MMIO (`L1[0]`) and FDT-reported RAM banks.
///
/// # Safety
/// Must be called exactly once on the boot CPU at EL1 with the MMU disabled,
/// where the running image, stack, FDT, and `PAGE_TABLES` reside inside `ram`.
#[cfg(target_arch = "aarch64")]
pub unsafe fn enable_el1_mmu_and_caches(
    ram: &[PhysicalRange],
    uart_base: u64,
) -> Result<MmuReport, MmuError> {
    let current_el: u64;
    let sctlr_before: u64;
    let mmfr0: u64;
    // SAFETY: Reading CurrentEL, SCTLR_EL1, and ID_AA64MMFR0_EL1 has no side
    // effects when entered at EL1 on QEMU virt.
    unsafe {
        core::arch::asm!(
            "mrs {}, CurrentEL",
            out(reg) current_el,
            options(nomem, nostack, preserves_flags),
        );
    }
    let el = (current_el >> 2) & 0x3;
    if el != 1 {
        return Err(MmuError::UnsupportedExceptionLevel(el));
    }
    // SAFETY: Verified `el == 1` above.
    unsafe {
        core::arch::asm!(
            "mrs {}, sctlr_el1",
            out(reg) sctlr_before,
            options(nomem, nostack, preserves_flags),
        );
        core::arch::asm!(
            "mrs {}, id_aa64mmfr0_el1",
            out(reg) mmfr0,
            options(nomem, nostack, preserves_flags),
        );
    }
    if sctlr_before & SCTLR_M != 0 {
        return Err(MmuError::MmuAlreadyEnabled);
    }

    // SAFETY: Single-core boot-time initialization before MMU enable; no other
    // reference to `PAGE_TABLES` exists.
    let (mapped_2m_blocks, ttbr0) = unsafe {
        let tables = &mut *core::ptr::addr_of_mut!(PAGE_TABLES);
        let mapped = tables.populate(ram, uart_base)?;
        (mapped, tables.l1.as_ptr() as u64)
    };

    let tcr = build_tcr_el1(mmfr0 & 0xf);
    let mair = MAIR_EL1_VALUE;
    let sctlr_target = sctlr_before | SCTLR_MCI_MASK;
    let sctlr_after: u64;

    // SAFETY: Identity page tables cover all currently executing code, stack,
    // FDT, and QEMU PL011 MMIO. Barriers and TLB/I-cache invalidations follow
    // the ARMv8-A EL1 MMU activation sequence.
    unsafe {
        core::arch::asm!(
            "dsb ishst",
            "msr mair_el1, {mair}",
            "msr tcr_el1, {tcr}",
            "msr ttbr0_el1, {ttbr0}",
            "isb",
            "tlbi vmalle1",
            "ic iallu",
            "dsb nsh",
            "isb",
            "msr sctlr_el1, {sctlr}",
            "isb",
            "mrs {after}, sctlr_el1",
            mair = in(reg) mair,
            tcr = in(reg) tcr,
            ttbr0 = in(reg) ttbr0,
            sctlr = in(reg) sctlr_target,
            after = out(reg) sctlr_after,
            options(nostack),
        );
    }

    if (sctlr_after & SCTLR_MCI_MASK) != SCTLR_MCI_MASK {
        return Err(MmuError::EnableVerificationFailed);
    }

    Ok(MmuReport {
        el,
        mair_el1: mair,
        tcr_el1: tcr,
        sctlr_el1: sctlr_after,
        mapped_2m_blocks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::boxed::Box;

    #[test]
    fn populates_device_and_ram_blocks_and_leaves_unmapped_zero() {
        let mut tables = Box::new(IdentityPageTables::new());
        let ram = [PhysicalRange::new(0x4000_0000, 256 * 1024 * 1024)];
        let mapped = tables.populate(&ram, 0x0900_0000).unwrap();
        assert_eq!(mapped, 128);
        assert_eq!(tables.l1[0], device_l1_block_descriptor(0));
        assert_eq!(tables.l1[1] & 0b11, DESC_TABLE);
        assert_eq!(tables.l1[2], 0);
        assert_eq!(tables.l2_ram[0][0], normal_l2_block_descriptor(0x4000_0000));
        assert_eq!(
            tables.l2_ram[0][127],
            normal_l2_block_descriptor(0x4fe0_0000)
        );
        assert_eq!(tables.l2_ram[0][128], 0);
    }

    #[test]
    fn rejects_ram_outside_window_or_uart_outside_device_window() {
        let mut tables = Box::new(IdentityPageTables::new());
        assert_eq!(
            tables.populate(&[PhysicalRange::new(0x4000_0000, TWO_MIB)], 0x4000_0000),
            Err(MmuError::UartOutsideDeviceWindow)
        );
        assert_eq!(
            tables.populate(&[PhysicalRange::new(0x1000_0000, TWO_MIB)], 0x0900_0000),
            Err(MmuError::RamOutsideMappedWindow)
        );
        assert_eq!(
            tables.populate(&[], 0x0900_0000),
            Err(MmuError::NoMappedRamBlocks)
        );
    }

    #[test]
    fn tcr_encodes_39bit_va_and_caps_ips() {
        let tcr = build_tcr_el1(4);
        assert_eq!(tcr & 0x3f, 25);
        assert_eq!((tcr >> 23) & 1, 1);
        assert_eq!((tcr >> 32) & 0x7, 4);
        assert_eq!((build_tcr_el1(9) >> 32) & 0x7, 5);
    }
}
