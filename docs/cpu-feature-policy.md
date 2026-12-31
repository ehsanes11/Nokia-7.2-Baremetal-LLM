# ARM64 CPU feature policy

**Status:** host-tested register decoder and conservative backend selector; no runtime system-register probe or Nokia SIMD execution.

The pinned upstream has a pure decoder in `platform/qemu-virt/src/cpu.rs` for `ID_AA64PFR0_EL1`, `ID_AA64ISAR0_EL1`, and `ID_AA64ISAR1_EL1`, then uses runtime detection to populate `CpuFeatures`. The new [`arm64-feature-policy`](../crates/arm64-feature-policy/) crate separates the pure field decode and pool-level policy from any system-register access. It contains no `unsafe` and executes no SIMD instructions.

The decoder records AdvSIMD/NEON, FP16, DotProd, I8MM, and SVE fields. The selector permits the NEON backend only when every CPU in the inference worker set reports NEON; an empty or mixed set chooses scalar. This is a conservative policy model, not an implementation of SIMD kernels.

Current live Nokia `/proc/cpuinfo` evidence advertises `asimd` on all eight cores and does not advertise `asimddp`. The input report is kernel-exposed feature evidence, not a direct read of the ID registers. No target register read or backend execution has been done. A runtime adapter must collect per-core capabilities from a supported OS interface or safely accessible architectural registers, and extended instructions must remain disabled unless individually verified.

Test coverage checks absent/present feature fields, neighboring-field isolation, empty and heterogeneous worker sets, and all-NEON selection. Tests use synthetic register values. Run the complete workspace verification with:

```sh
bash scripts/validate-portable-crates.sh
```
