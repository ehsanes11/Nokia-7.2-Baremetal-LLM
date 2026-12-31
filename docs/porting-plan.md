# Nokia 7.2 porting plan

This plan adapts the upstream architecture at commit `16e472e92fab852ebe6f63e9db72990e352784dc`. It does not authorize phone operations. All target-side work remains read-only until the user explicitly approves a separate device experiment.

## Stage A — close Phase 0 evidence (current)

1. Resolve the SDM636 root-compatible versus SDM660 selector/platform/pinctrl mismatch using trusted exact-build sources.
2. Identify the exact handset SKU/RAM variant and kernel source/config provenance.
3. Identify the selected DTB and validate cell widths, phandles, interrupts, memory reservations, GIC, timer, PSCI and UART mappings.
4. Establish a documented boot/recovery contract without changing boot mode or device state.

**Exit:** a board compatibility report with evidence classes and explicit unknowns is reliable enough to design a separate platform crate.

## Stage B — inspect and baseline upstream on the host

1. Pin the upstream source snapshot and record license/notices.
2. Install the approved Rust toolchain and host prerequisites without changing the phone.
3. Run locked host tests for core model parsing, tokenizer, scalar backend, inference, and the default workspace.
4. Cross-check the freestanding kernel and run the QEMU ARM64 model-free boot path. Label all outcomes host/emulated.

**Exit:** met for pinned-snapshot reference analysis, full default workspace tests, freestanding AArch64 `cargo check`, synthetic scalar inference, and a model-free QEMU self-test boot. The stock QEMU script needs the optional `ipxe-qemu` ROM package; a no-network QEMU invocation booted successfully without that package. Pretrained-model QEMU inference parity remains unrun because it requires absent model weights and model downloads are not authorized. None of these results proves Nokia compatibility.

## Stage C — design a minimal Nokia platform boundary

1. Reuse the portable inference/model/tokenizer crates only after license review.
2. Create a separate DDV platform crate; do not fork Alioth hardware constants.
3. Define validated boot handoff, available memory/reservation map, console, timer, GIC, CPU topology and worker-pool traits.
4. Provide a scalar backend and NEON baseline; enable dot-product/FP16 paths only after per-core feature checks.
5. Keep model loading behind a bounded read-only store interface.

**Exit:** platform contracts are unit-tested from synthetic fixtures and no unverified register writes are present.

The draft architecture boundary is in `docs/system-architecture.md`. Phase 0 hardware identity and provenance remain unresolved, so its Nokia hardware fields are deliberately unspecified and no board register map is proposed.

## Stage D — host/QEMU implementation and validation

1. Implement parser/contract validation and portable memory map tests.
2. Build a Nokia-shaped QEMU fixture only where the hardware contract is sourced; synthetic addresses must be labelled.
3. Validate a small model, tokenizer, numerical parity, allocation budget and failure handling on host/emulation.

**Exit:** reproducible host/emulator inference passes. It is still not phone or bare-metal verification.

## Stage E — device execution proposal (blocked pending approval)

Prepare a reviewable image format, exact commands, recovery path, and risk analysis. Any reboot, Fastboot, RAM boot, APK installation, root, or device write requires explicit user approval. Do not perform any such operation under this plan alone.

## Stage F — actual target inference and performance

Only after approval and a successful safety review: validate boot, run a small licensed model, verify token/numerical parity, measure memory and thermal behavior, then optimize. Do not describe QEMU/Android execution as bare metal.
