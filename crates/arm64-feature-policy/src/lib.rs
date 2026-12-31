#![no_std]
#![forbid(unsafe_code)]

//! Pure AArch64 feature decoding and conservative compute-backend policy.
//!
//! This crate never reads system registers and never executes SIMD. A
//! platform-specific probe must collect architected feature-register values
//! safely and provide one record per CPU that can execute inference tasks.

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CpuFeatures {
    pub neon: bool,
    pub fp16: bool,
    pub dotprod: bool,
    pub i8mm: bool,
    pub sve: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Backend {
    Scalar,
    Aarch64Neon,
}

/// Decode the fields used by the pinned reference platform's feature probe.
///
/// `ID_AA64PFR0_EL1.AdvSIMD[23:20] == 0xf` means Advanced SIMD is absent.
/// DotProd is `ID_AA64ISAR0_EL1.DP[47:44]`; I8MM is
/// `ID_AA64ISAR1_EL1.I8MM[55:52]`. The FP and SVE interpretations follow the
/// pinned upstream decoder. This function only decodes values; it does not
/// verify that the registers were read on the intended CPU.
pub const fn decode_features(pfr0: u64, isar0: u64, isar1: u64) -> CpuFeatures {
    let fp = (pfr0 >> 16) & 0xf;
    let advsimd = (pfr0 >> 20) & 0xf;
    let sve = (pfr0 >> 32) & 0xf;
    let dotprod = (isar0 >> 44) & 0xf;
    let i8mm = (isar1 >> 52) & 0xf;
    CpuFeatures {
        neon: advsimd != 0xf,
        fp16: fp == 1,
        dotprod: dotprod != 0,
        i8mm: i8mm != 0,
        sve: sve != 0,
    }
}

/// Intersect features across every participating CPU.
///
/// An empty participant list returns all features disabled so callers fail
/// closed instead of assuming capabilities for an unprobed worker set.
pub fn common_features(per_core: &[CpuFeatures]) -> CpuFeatures {
    let Some((&first, rest)) = per_core.split_first() else {
        return CpuFeatures::default();
    };
    let mut common = first;
    for features in rest {
        common.neon &= features.neon;
        common.fp16 &= features.fp16;
        common.dotprod &= features.dotprod;
        common.i8mm &= features.i8mm;
        common.sve &= features.sve;
    }
    common
}

/// Enable the NEON backend only when every participating CPU advertises it.
///
/// An empty or mixed/unknown participant list selects scalar. This avoids
/// dispatching a NEON kernel to a worker whose capabilities were not proven.
pub fn select_backend_for_pool(per_core: &[CpuFeatures]) -> Backend {
    if common_features(per_core).neon {
        Backend::Aarch64Neon
    } else {
        Backend::Scalar
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_missing_optional_features() {
        let features = decode_features(0xf << 20, 0, 0);
        assert_eq!(
            features,
            CpuFeatures {
                neon: false,
                fp16: false,
                dotprod: false,
                i8mm: false,
                sve: false,
            }
        );
    }

    #[test]
    fn decodes_neon_fp16_dotprod_i8mm_and_sve_fields() {
        let pfr0 = (1 << 16) | (1 << 20) | (1 << 32);
        let isar0 = 1 << 44;
        let isar1 = 1 << 52;
        assert_eq!(
            decode_features(pfr0, isar0, isar1),
            CpuFeatures {
                neon: true,
                fp16: true,
                dotprod: true,
                i8mm: true,
                sve: true,
            }
        );
    }

    #[test]
    fn ignores_neighboring_register_fields() {
        let features = decode_features((0xf << 20) | (1 << 24), 1 << 40, 1 << 48);
        assert_eq!(features, CpuFeatures::default());
    }

    #[test]
    fn selects_scalar_for_empty_or_mixed_cpu_sets() {
        assert_eq!(select_backend_for_pool(&[]), Backend::Scalar);
        assert_eq!(
            select_backend_for_pool(&[
                CpuFeatures {
                    neon: true,
                    ..CpuFeatures::default()
                },
                CpuFeatures::default(),
            ]),
            Backend::Scalar
        );
    }

    #[test]
    fn selects_neon_only_when_all_workers_support_it() {
        let all_neon = [
            CpuFeatures {
                neon: true,
                ..CpuFeatures::default()
            },
            CpuFeatures {
                neon: true,
                dotprod: true,
                ..CpuFeatures::default()
            },
        ];
        assert_eq!(select_backend_for_pool(&all_neon), Backend::Aarch64Neon);
    }

    #[test]
    fn intersects_features_conservatively_across_workers() {
        assert_eq!(common_features(&[]), CpuFeatures::default());
        let mixed = [
            CpuFeatures {
                neon: true,
                fp16: true,
                dotprod: true,
                i8mm: false,
                sve: false,
            },
            CpuFeatures {
                neon: true,
                fp16: false,
                dotprod: true,
                i8mm: true,
                sve: true,
            },
        ];
        assert_eq!(
            common_features(&mixed),
            CpuFeatures {
                neon: true,
                fp16: false,
                dotprod: true,
                i8mm: false,
                sve: false,
            }
        );
    }
}
