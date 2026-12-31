# System architecture — Nokia 7.2 LLM port

**Status:** Phase 2 portable architecture baseline defined; hardware-specific decisions are gated on Phase 0 evidence.
**Reference:** `baremetal.llm` snapshot `16e472e92fab852ebe6f63e9db72990e352784dc`
**Execution evidence:** upstream host and QEMU only. No Nokia execution is claimed.

## Design goals

1. Preserve a portable inference core that can be validated on the host before any device image exists.
2. Keep scalar inference as the correctness oracle and safe fallback.
3. Add AArch64 optimizations only behind verified runtime CPU feature flags.
4. Make model, KV-cache, scratch, and allocator budgets explicit and fail with typed errors before allocation where possible.
5. Keep OS-hosted, QEMU, and physical bare-metal execution distinguishable in logs and benchmark records.
6. Keep Nokia MMIO and boot contracts out of shared inference code and out of this design until sourced from the exact board/build.

## Runtime layers

| Layer | Responsibility | Evidence / gate |
|---|---|---|
| Application and generation loop | Prompt construction, token sampling, stop conditions, output | Shared model/tokenizer tests; no Nokia UI assumed |
| Model and inference core | GGUF metadata, model views, session planning, KV state, transformer execution, cancellation | Upstream `model-format`, `tokenizer`, `inference-core`; synthetic test passes on host |
| Compute contract | Tensor/quantized-weight representation and backend operations | Upstream `compute` and `backend-api` contracts |
| CPU backend | Scalar baseline; AArch64 NEON and optional feature-specific kernels | Scalar tests pass; AArch64 code receives features from platform and uses guarded target-feature calls |
| Platform adapter | Clock, worker pool, console, CPU feature detection, memory source/store | Existing `platform-api`; implement a new Nokia adapter only after Phase 0 |
| Boot and hardware layer | Entry, exception level, MMU, memory exclusions, interrupt controller, timer, UART, PSCI | Nokia facts unresolved; do not borrow Alioth or QEMU addresses |

The desired inference path is `bounded model source → GGUF parse/config → model load → session memory admission → tokenizer/prefill → sample/decode loop`. The core can remain `no_std + alloc`. Host tests use native Linux. A later Android userspace diagnostic executable would run under Android/Linux and must be labelled as hosted execution. A physical bare-metal target requires a separately verified boot handoff and board adapter.

## First implementation boundary

The first code boundary should be a thin `platform-nokia` crate selected explicitly by the kernel build, with no Nokia-specific constants in the shared kernel or inference crates. Initially it should implement only contracts supported by confirmed evidence: console output, monotonic timer, usable CPU set, memory map, and CPU feature reporting. Any missing datum returns `None` or a typed unsupported error. No guessed fallback address is allowed.

In the pinned upstream, `platform-api` already defines `Clock`, `Console`, `WorkerPool`, optional `CpuTopology`/`CpuFrequency`/`ThermalSensor`, `CpuFeatures`, and the `PlatformInfo` summary. It does **not** define a common validated memory-map or boot-handoff trait: QEMU and Alioth keep FDT parsing, exclusions, heap backing, and board startup in platform-specific modules. The Nokia port should follow that split rather than treating `PlatformInfo::ram_total_bytes` as an allocator map. Before code is added, the DDV adapter contract must specify how validated RAM regions and exclusions reach the allocator, how boot arguments/FDT lifetime are represented, and how initialization failures stop startup.

The reference has `platform/qemu-virt` and `platform/alioth`; neither is a Nokia platform. QEMU `virt` remains an emulator for generic kernel bring-up. `platform/alioth` and `drivers/sm8250` are not board templates for register constants because they target another SoC and boot contract.

## Memory and model ownership

- Treat the OS-reported available RAM and any total-RAM property as observations, not as the bare-metal memory map. Bare-metal usable ranges must come from a validated boot handoff/FDT and exclude kernel image, FDT, firmware, crash buffers, secure/shared-memory reservations, page tables, stacks, and allocator metadata.
- Preserve the upstream `Session::new` admission model: compute model/session/cache/scratch requirements with checked arithmetic, enforce a caller-provided budget, and return a typed error before attempting the full allocation.
- Model bytes should remain owned by a bounded read-only source. The GGUF parser can borrow tensor bytes; metadata/config and session state have explicit allocations. Do not copy full weights into a second heap buffer without a measured necessity.
- The initial physical boot experiment, if ever approved, should use a small model loaded from an explicitly reviewed source. Embedded model bytes change the kernel image and are not part of this design phase.
- The OS-side memory reading previously recorded for the phone is not a substitute for contiguous usable RAM. Do not assign model-size capacity until the target memory map and reservations are known.

## Tensor and inference strategy

Use the upstream GGUF-backed `WeightMatrix` representation and model-specific validated loading. Start with F32 and Q4_0/Q8_0 formats where an exact scalar path and test vectors exist. Support for another quantization or architecture is an explicit capability decision, not implied by GGUF parsing alone.

Keep `backend-scalar::Scalar` as the reference. The AArch64 backend is portable to non-AArch64 builds and selects NEON, dot-product, and FP16 paths only when the platform supplies the corresponding runtime feature flags. Current handset evidence advertises Advanced SIMD/NEON but does not advertise dot-product; the initial Nokia feature record therefore must not enable SDOT. Re-read and verify feature values from the target at runtime before enabling optimized dispatch.

Initial scheduling should use a one-worker inline pool until a platform worker pool is proven to satisfy the join/happens-before contract. Multi-core inference can be enabled after CPU topology, PSCI/SMP bring-up, cache coherency, interrupt delivery, and bounded shutdown are verified. QEMU's four-worker success is emulated evidence only.

## Error handling, observability, and safety

- Keep parser, budget, context, cancellation, backend-loss, and unsupported-platform failures typed. Do not convert an unknown hardware state to a success-shaped default.
- Route diagnostics through platform console/log traits. Keep serial/device identifiers and private firmware data out of logs and artifacts.
- Record `BootEnvironment` truthfully (`linux-hosted`, `android-hosted`, `qemu-virt`, or `physical-bare-metal`) and retain toolchain, source revision, CPU feature flags, model digest, and memory-plan inputs with benchmark results.
- Isolate unsafe MMIO, assembly, page-table, and DMA code in the platform/backend boundary. Every unsafe block must name its mapping, alignment, bounds, ownership, synchronization, and lifetime invariants.
- Read-only device reconnaissance remains the default. No boot, root, Fastboot, write, or install operation follows from this architecture document.

## Validation sequence

1. Run locked parser/tokenizer/scalar tests and synthetic scalar model inference on the host.
2. Run the full default workspace tests on the pinned upstream snapshot.
3. Cross-check the bare target and run a no-model QEMU kernel self-test. Record QEMU ROM requirements separately from kernel failures.
4. Add a minimal model fixture only if it can be generated deterministically in-tree; do not fetch model weights. Test model loading and generated tokens on host and QEMU before any physical target work.
5. Validate the exact Nokia board contract from source provenance and read-only live evidence. Only then implement a platform adapter.
6. Keep Android userspace experiments, physical bare-metal boot, and performance measurements as separate phases and evidence classes.

The independent portable primitives live in `crates/arm64-boot-contract`, `crates/fdt-memory-map`, `crates/arm64-feature-policy`, and `crates/portable-runtime`. `MemoryPlan::from_fdt` connects parsed memory and reservations to a bounded physical interval allocator. A minimal QEMU `virt` kernel now consumes that plan and supplies a QEMU-only identity-mapped bump heap to the pinned upstream GGUF/tokenizer/scalar pipeline. This demonstrates synthetic prefill/decode in QEMU; it does not establish a Nokia virtual mapping or boot contract. See [`qemu-memory-and-inference.md`](qemu-memory-and-inference.md), [`boot-contract.md`](boot-contract.md), and [`cpu-feature-policy.md`](cpu-feature-policy.md).

## Current decisions and unresolved inputs

**Decided:** shared `no_std + alloc` inference boundary; scalar-first correctness; runtime-guarded ARM64 optimization; explicit memory admission; new Nokia platform crate; no Alioth constants reused.

**Unresolved:** exact SoC/board identity; selected DTB provenance; kernel config/source commit; reliable bare-metal memory map and reservations; GIC version/redistributor map; timer frequency and interrupt; PSCI conduit/capabilities; UART boot-time routing; bootloader image/entry contract; whether the boot chain permits a safe, reviewed RAM-only test. These prevent implementation of the hardware layer and any claim of target execution.

## Phase 2 exit criteria

- Runtime/layer and ownership boundaries are defined without guessed board data.
- The platform interface and CPU dispatch policy are explicit.
- Validation distinguishes host, QEMU, Android userspace, and physical bare-metal evidence.
- Hardware-dependent fields remain blocked until Phase 0 resolves the source evidence.
