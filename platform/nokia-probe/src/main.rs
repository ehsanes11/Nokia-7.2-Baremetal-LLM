#![no_std]
#![no_main]

//! Minimal, strictly read-only AArch64 first-boot diagnostic probe for
//! Nokia 7.2 (`DDV_sprout`).
//!
//! - Uses a standard 64-byte AArch64 Linux `Image` header and self-relocates
//!   `R_AARCH64_RELATIVE` entries from the actual physical load address chosen
//!   by ABL (`fastboot boot`), so no load address is guessed or hardcoded.
//! - Preserves `x0..x3` at `_entry`, reads architected CPU/MMU/cache system
//!   registers, inspects the live FDT in `x0` via `arm64-boot-contract` and
//!   `fdt-memory-map`, renders RGBW calibration bands + diagnostic text via
//!   `fb-console` to the explicitly configured framebuffer, cleans D-cache to
//!   PoC if enabled, and parks in `wfe`.
//! - Touches ZERO storage (UFS/eMMC), modem, PMIC, clock, or interrupt
//!   registers.

use arm64_boot_contract::PrimaryEntryRegisters;
use core::arch::{asm, global_asm};
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_unaligned};
use fb_console::PixelFormat;
use nokia_probe::display::{render_probe_screen, ProbeDisplayConfig};
use nokia_probe::report::{
    inspect_fdt_slice, validate_fdt_header_prefix, FdtHeaderCheckError, ProbeReport, SystemRegs,
};

#[cfg(not(feature = "splash-9d400000"))]
compile_error!(
    "nokia-probe baremetal binary requires explicit framebuffer target feature (e.g. `splash-9d400000`)"
);

const SELECTED_FORMAT_COUNT: usize = (cfg!(feature = "fmt-rgb888") as usize)
    + (cfg!(feature = "fmt-bgr888") as usize)
    + (cfg!(feature = "fmt-xrgb8888") as usize)
    + (cfg!(feature = "fmt-xbgr8888") as usize)
    + (cfg!(feature = "fmt-bgrx8888") as usize);

const _: () = {
    assert!(
        SELECTED_FORMAT_COUNT == 1,
        "select exactly one pixel-format feature: fmt-rgb888, fmt-bgr888, fmt-xrgb8888, fmt-xbgr8888, or fmt-bgrx8888"
    );
};

const fn selected_pixel_format() -> PixelFormat {
    #[cfg(feature = "fmt-rgb888")]
    {
        PixelFormat::Rgb888
    }
    #[cfg(feature = "fmt-bgr888")]
    {
        PixelFormat::Bgr888
    }
    #[cfg(feature = "fmt-xrgb8888")]
    {
        PixelFormat::Xrgb8888
    }
    #[cfg(feature = "fmt-xbgr8888")]
    {
        PixelFormat::Xbgr8888
    }
    #[cfg(feature = "fmt-bgrx8888")]
    {
        PixelFormat::Bgrx8888
    }
    #[cfg(not(any(
        feature = "fmt-rgb888",
        feature = "fmt-bgr888",
        feature = "fmt-xrgb8888",
        feature = "fmt-xbgr8888",
        feature = "fmt-bgrx8888"
    )))]
    {
        PixelFormat::Rgb888
    }
}

const fn selected_display_config() -> ProbeDisplayConfig {
    ProbeDisplayConfig::nokia_splash_9d400000(
        selected_pixel_format(),
        cfg!(feature = "stride-4352"),
    )
}

unsafe extern "C" {
    static __image_start: u8;
    static __image_end: u8;
}

global_asm!(
    r#"
    .section .text.boot, "ax"
    .global _image_start
_image_start:
    b _entry
    .word 0
    .quad 0x80000               // text_offset (standard 512 KiB)
    .quad __image_size          // image_size (includes .bss)
    .quad 0x0a                  // LE, 4K pages, phys_placement anywhere in RAM
    .quad 0
    .quad 0
    .quad 0
    .word 0x644d5241            // ARM\x64 magic
    .word 0

    .global _entry
_entry:
    // Preserve bootloader entry registers x0..x3 immediately.
    mov x19, x0
    mov x20, x1
    mov x21, x2
    mov x22, x3

    // Record actual runtime physical base of the image (linked at 0x0).
    adr x23, _image_start

    // Zero .bss before touching Rust code or stack.
    adrp x0, __bss_start
    add x0, x0, :lo12:__bss_start
    adrp x1, __bss_end
    add x1, x1, :lo12:__bss_end
1:
    cmp x0, x1
    b.hs 2f
    str xzr, [x0], #8
    b 1b
2:

    // Set up 64 KiB internal stack inside .bss.
    adrp x0, __stack_top
    add x0, x0, :lo12:__stack_top
    mov sp, x0

    // Self-relocate R_AARCH64_RELATIVE (type 0x403) entries using runtime base x23.
    adrp x0, __rela_start
    add x0, x0, :lo12:__rela_start
    adrp x1, __rela_end
    add x1, x1, :lo12:__rela_end
    mov x24, xzr
    mov x5, #0x403
3:
    cmp x0, x1
    b.hs 5f
    ldp x2, x3, [x0]            // x2 = r_offset, x3 = r_info
    ldr x4, [x0, #16]           // x4 = r_addend
    add x0, x0, #24
    and x3, x3, #0xffffffff
    cmp x3, x5
    b.ne 3b
    add x6, x23, x2             // target = base + r_offset
    add x7, x23, x4             // value  = base + r_addend
    str x7, [x6]
    add x24, x24, #1
    b 3b
5:
    dsb ish
    isb

    // Allow FP/SIMD instructions emitted by LLVM safely at EL1 or EL2 without
    // modifying MMU, caches, interrupts, or any SoC peripheral.
    mrs x0, CurrentEL
    lsr x0, x0, #2
    and x0, x0, #3
    cmp x0, #2
    b.eq 6f
    cmp x0, #1
    b.eq 7f
    b 8f
6:
    mrs x1, cptr_el2
    bic x1, x1, #(1 << 10)      // clear TFP so EL2 does not trap SIMD/FP
    msr cptr_el2, x1
7:
    mrs x1, cpacr_el1
    orr x1, x1, #(3 << 20)      // FPEN = 0b11
    msr cpacr_el1, x1
    isb
8:
    mov x0, x19
    mov x1, x20
    mov x2, x21
    mov x3, x22
    mov x4, x23
    mov x5, x24
    bl rust_main
9:
    wfe
    b 9b

    .section .bss.stack, "aw", %nobits
    .align 12
__stack_bottom:
    .skip 0x10000
__stack_top:
    "#
);

fn read_system_regs() -> SystemRegs {
    let current_el_raw: u64;
    let sctlr_el1: u64;
    let mair_el1: u64;
    let tcr_el1: u64;
    let midr_el1: u64;
    let id_aa64pfr0_el1: u64;
    let id_aa64isar0_el1: u64;
    let id_aa64isar1_el1: u64;

    // SAFETY: Reading architected EL1 ID/control registers is side-effect-free
    // at EL1 and EL2 (the only Linux Image entry exception levels).
    unsafe {
        asm!("mrs {}, CurrentEL", out(reg) current_el_raw, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, sctlr_el1", out(reg) sctlr_el1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, mair_el1", out(reg) mair_el1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, tcr_el1", out(reg) tcr_el1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, midr_el1", out(reg) midr_el1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64pfr0_el1", out(reg) id_aa64pfr0_el1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64isar0_el1", out(reg) id_aa64isar0_el1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64isar1_el1", out(reg) id_aa64isar1_el1, options(nomem, nostack, preserves_flags));
    }

    let sctlr_el2 = if ((current_el_raw >> 2) & 0x3) == 2 {
        let val: u64;
        // SAFETY: CurrentEL == 2 was just verified above.
        unsafe {
            asm!("mrs {}, sctlr_el2", out(reg) val, options(nomem, nostack, preserves_flags));
        }
        Some(val)
    } else {
        None
    };

    SystemRegs {
        current_el_raw,
        sctlr_el1,
        sctlr_el2,
        mair_el1,
        tcr_el1,
        midr_el1,
        id_aa64pfr0_el1,
        id_aa64isar0_el1,
        id_aa64isar1_el1,
    }
}

/// Clean data cache by VA to Point of Coherency (`dc cvac`) over `[base, base + len)`
/// so MDSS video-mode DMA reads freshly rendered pixels even if ABL left caches ON.
///
/// # Safety
/// Caller must ensure `[base, base + len)` is a valid mapped memory range.
unsafe fn clean_dcache_to_poc(base: usize, len: usize) {
    let ctr_el0: u64;
    // SAFETY: CTR_EL0 is readable at EL1/EL2 with no side effects.
    unsafe {
        asm!("mrs {}, ctr_el0", out(reg) ctr_el0, options(nomem, nostack, preserves_flags));
    }
    let dminline_log2_words = ((ctr_el0 >> 16) & 0xf) as usize;
    let line_bytes = 4usize << dminline_log2_words;
    let start = base & !(line_bytes - 1);
    let end = base.saturating_add(len);
    let mut addr = start;
    while addr < end {
        // SAFETY: Caller guarantees `[base, base + len)` is accessible RAM.
        unsafe {
            asm!("dc cvac, {}", in(reg) addr, options(nostack, preserves_flags));
        }
        addr = addr.saturating_add(line_bytes);
    }
    // SAFETY: Ensure cache cleans complete before display DMA scans out.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main(
    x0: u64,
    x1: u64,
    x2: u64,
    x3: u64,
    image_base: u64,
    relocs_applied: u64,
) -> ! {
    let entry_regs = PrimaryEntryRegisters { x0, x1, x2, x3 };
    let sys_regs = read_system_regs();
    let image_size = (addr_of!(__image_end) as u64).saturating_sub(addr_of!(__image_start) as u64);

    // Strictly read-only FDT header probe: only read x0 when aligned and non-null.
    let (header_magic, header_totalsize, fdt_slice) =
        match arm64_boot_contract::validate_primary_entry(entry_regs) {
            Err(err) => (
                None,
                None,
                Err(FdtHeaderCheckError::EntryContractFailed(err)),
            ),
            Ok(ptr) => {
                let fdt_addr = ptr.address() as usize;
                // SAFETY: `validate_primary_entry` confirmed `x0` is non-null,
                // 8-byte aligned, and `x1..x3 == 0` under the AArch64 Image
                // handoff contract. Only the first 8 header bytes are read
                // before validating magic and bounds.
                let magic = unsafe { u32::from_be(read_unaligned(fdt_addr as *const u32)) };
                let totalsize =
                    unsafe { u32::from_be(read_unaligned((fdt_addr + 4) as *const u32)) };
                match validate_fdt_header_prefix(magic, totalsize) {
                    Ok(size) => {
                        // SAFETY: Header magic (`0xd00d_feed`) and bounded
                        // `totalsize` (`40..=4 MiB`) were validated above.
                        let bytes =
                            unsafe { core::slice::from_raw_parts(fdt_addr as *const u8, size) };
                        (Some(magic), Some(totalsize), Ok(bytes))
                    }
                    Err(err) => (Some(magic), Some(totalsize), Err(err)),
                }
            }
        };

    let fdt = inspect_fdt_slice(entry_regs, header_magic, header_totalsize, fdt_slice);
    let report = ProbeReport {
        image_base,
        image_size,
        relocs_applied,
        entry_regs,
        sys_regs,
        fdt,
    };

    let display = selected_display_config();
    if let Some(needed) = display.required_bytes() {
        if needed <= display.region_size {
            // SAFETY: The caller explicitly enabled `splash-9d400000`, opting
            // into Nokia 7.2's verified DT continuous-splash buffer
            // (`0x9d40_0000`, 35 MiB), and `needed <= region_size` was checked.
            let fb =
                unsafe { core::slice::from_raw_parts_mut(display.fb_phys_addr as *mut u8, needed) };
            let _ = render_probe_screen(fb, display, &report);
            if sys_regs.mmu_enabled() || sys_regs.dcache_enabled() {
                // SAFETY: `fb` covers `[fb_phys_addr, fb_phys_addr + needed)`.
                unsafe {
                    clean_dcache_to_poc(display.fb_phys_addr as usize, needed);
                }
            }
        }
    }

    park()
}

fn park() -> ! {
    loop {
        // SAFETY: Side-effect-free wait-for-event idle loop.
        unsafe {
            asm!("wfe", options(nomem, nostack, preserves_flags));
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    park()
}
