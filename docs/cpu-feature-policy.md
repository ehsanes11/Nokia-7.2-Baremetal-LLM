# ARM64 CPU feature policy

**Status:** host-tested register decoder and conservative backend selector; exercised on QEMU `virt` (`cortex-a57`) with live EL1 `ID_AA64*` probing and `backend-aarch64` NEON vs. `Scalar` parity; no Nokia target register probe or Nokia SIMD execution.

The pinned upstream has a pure decoder in `platform/qemu-virt/src/cpu.rs` for `ID_AA64PFR0_EL1`, `ID_AA64ISAR0_EL1`, and `ID_AA64ISAR1_EL1`, then uses runtime detection to populate `CpuFeatures`. The [`arm64-feature-policy`](../crates/arm64-feature-policy/) crate separates the pure field decode (`decode_features`), conservative pool-wide feature intersection (`common_features`), and pool-level backend selection (`select_backend_for_pool`) from any system-register access. It contains no `unsafe` and executes no SIMD instructions.

The decoder records AdvSIMD/NEON, FP16, DotProd, I8MM, and SVE fields. `common_features` intersects every feature flag across all participating CPUs (returning all-false on an empty slice), and `select_backend_for_pool` permits the NEON backend only when every CPU in the inference worker set reports NEON; an empty or mixed set chooses scalar.

In the emulator-only [`qemu/kernel`](../qemu/kernel/src/main.rs), EL1 reads `ID_AA64PFR0_EL1`, `ID_AA64ISAR0_EL1`, and `ID_AA64ISAR1_EL1`, feeds them through `arm64-feature-policy`, constructs `backend-aarch64::Aarch64` with the intersected features, and verifies prefill/decode logit and token parity against `backend-scalar::Scalar` on the deterministic synthetic GGUF fixture.

Current live Nokia `/proc/cpuinfo` evidence advertises `asimd` on all eight cores and does not advertise `asimddp`. The input report is kernel-exposed feature evidence, not a direct read of the ID registers. No Nokia target register read or Nokia backend execution has been done. A Nokia runtime adapter must collect per-core capabilities from a supported OS interface or safely accessible architectural registers, and extended instructions must remain disabled unless individually verified.

Test coverage checks absent/present feature fields, neighboring-field isolation, empty and heterogeneous worker sets, feature intersection, all-NEON selection, host fixture bridging, and QEMU `virt` EL1 parity. Run the complete workspace verification with:

```sh
bash scripts/validate-portable-crates.sh
```
