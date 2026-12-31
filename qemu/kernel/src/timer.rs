//! Architectural generic-timer helpers (`CNTFRQ_EL0` / `CNTVCT_EL0`).

/// Convert timer ticks into integer microseconds using checked `u128` math.
/// Returns `None` if `freq_hz == 0`.
pub const fn ticks_to_us(ticks: u64, freq_hz: u64) -> Option<u64> {
    if freq_hz == 0 {
        return None;
    }
    let us = ((ticks as u128) * 1_000_000u128) / (freq_hz as u128);
    if us > u64::MAX as u128 {
        None
    } else {
        Some(us as u64)
    }
}

/// Convert timer ticks into integer nanoseconds using checked `u128` math.
/// Returns `None` if `freq_hz == 0`.
pub const fn ticks_to_ns(ticks: u64, freq_hz: u64) -> Option<u64> {
    if freq_hz == 0 {
        return None;
    }
    let ns = ((ticks as u128) * 1_000_000_000u128) / (freq_hz as u128);
    if ns > u64::MAX as u128 {
        None
    } else {
        Some(ns as u64)
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_ticks_to_us_and_ns() {
        assert_eq!(ticks_to_us(62_500, 62_500_000), Some(1_000));
        assert_eq!(ticks_to_ns(62_500, 62_500_000), Some(1_000_000));
        assert_eq!(ticks_to_us(100, 0), None);
        assert_eq!(ticks_to_ns(100, 0), None);
    }
}
