//! Architectural generic-timer helpers (`CNTFRQ_EL0` / `CNTVCT_EL0`).

pub use portable_runtime::{ticks_to_ns, ticks_to_us};

#[cfg(target_arch = "aarch64")]
pub fn read_cntfrq_el0() -> u64 {
    let freq: u64;
    // SAFETY: `CNTFRQ_EL0` is an architected read-only system register.
    unsafe {
        core::arch::asm!(
            "mrs {}, cntfrq_el0",
            out(reg) freq,
            options(nomem, nostack, preserves_flags),
        );
    }
    freq
}

#[cfg(target_arch = "aarch64")]
pub fn read_cntvct_el0() -> u64 {
    let count: u64;
    // SAFETY: `ISB` prevents speculative reordering before reading the
    // architected read-only virtual counter `CNTVCT_EL0`.
    unsafe {
        core::arch::asm!(
            "isb",
            "mrs {}, cntvct_el0",
            out(reg) count,
            options(nomem, nostack, preserves_flags),
        );
    }
    count
}
