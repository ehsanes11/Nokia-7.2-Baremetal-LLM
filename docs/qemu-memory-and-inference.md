# QEMU memory-contract and synthetic inference smoke

**Status:** Executed successfully on QEMU `virt`; this is emulator-only evidence.

## Components

- `qemu/kernel` is a freestanding AArch64 Image used only with QEMU `virt`.
- Its entry validates `x0–x3`, reads the QEMU-provided FDT, and configures an
  EL1 identity-mapped MMU (`mmu::enable_el1_mmu_and_caches`: 4 KiB granule,
  39-bit VA, `L1[0]` Device-nGnRnE for QEMU MMIO/PL011, `L2` 2 MiB Normal
  Write-Back Read/Write-Allocate Inner-Shareable blocks mapped strictly for
  FDT-reported RAM banks), enabling I-cache and D-cache with barriers and
  TLB/I-cache maintenance (failing closed if not at EL1 or MMU already enabled).
- It calls `portable_runtime::MemoryPlan::from_fdt` with the linker-defined
  image and FDT extents.
- It obtains a 64 MiB aligned extent from `PhysicalRegionAllocator` and backs
  Rust's global allocator with `bmllm_qemu_memory_kernel::heap::BoundedHeap`,
  an identity-mapped, bounded, address-sorted coalescing free-list allocator
  with live-byte, block-byte, peak-usage, and allocation/deallocation
  accounting (`live_block_bytes + free_bytes == capacity_bytes`). The identity
  mapping and QEMU boot state are not established for Nokia.
- It probes architectural EL1 CPU feature registers (`ID_AA64PFR0_EL1`,
  `ID_AA64ISAR0_EL1`, `ID_AA64ISAR1_EL1`), decodes them via
  `arm64-feature-policy`, and dispatches through `portable_runtime::FeatureGate`
  and `portable_runtime::run_bounded_session` (using `CNTFRQ_EL0`/`CNTVCT_EL0`
  ticks).
- It parses the deterministic 20,096-byte `tests/fixtures/synthetic_qwen35.gguf`,
  loads the upstream tokenizer and two-layer Qwen3.5 synthetic model, runs a
  prefill plus 4-step autoregressive decode loop (5 generated tokens) on both
  `backend-scalar` and `backend-aarch64` (`aarch64-neon`), verifies logit parity
  and exact token agreement at every step (`verify_multistep_parity`), records
  `TimingTelemetry`, and runs two consecutive bounded `Session` instances to
  verify deterministic peak usage and zero-leak reclamation
  (`verify_reclamation_cycle`).
- The vendored source subset is from
  `baremetal.llm` commit `16e472e92fab852ebe6f63e9db72990e352784dc`, with
  Apache-2.0 license text retained at `vendor/baremetal-llm-core/LICENSE`.
  The only local source adaptation adds a tokenizer model/empty-merge entry to
  the existing fixture builder and an environment-gated GGUF fixture export.

## Reproduction

```sh
source /home/tala/.cargo/env
bash scripts/generate-synthetic-model-fixture.sh
bash scripts/qemu-memory-smoke.sh
```

Both commands use Rust 1.94.0 and offline Cargo resolution. No downloaded model
weights are involved. The QEMU script builds an ARM64 image, converts the ELF
to a raw Image with rustup's `llvm-objcopy`, boots one `cortex-a57` CPU with
256 MiB RAM and networking disabled, and checks for the memory and inference
pass markers. QEMU is expected to remain in WFE until the script's timeout.

## Observed result

The emulator passed the generic Image register contract with `x0` pointing at a
1 MiB FDT and `x1–x3` zero. The parser reported one 256 MiB RAM region and no
explicit reservations. EL1 MMU + I/D-cache activation succeeded (`el=1`,
`sctlr=0xc5183d`, `mair=0xff00`, `tcr=0x400803519`, `mapped_2m_blocks=128`).
The memory planner excluded the linked kernel and FDT; the bounded allocator
supplied a 64 MiB QEMU-only reclaiming heap and rejected an oversized
allocation. On QEMU `cortex-a57`, EL1 ID registers read `pfr0=0x1000022`,
`isar0=0x11120`, and `isar1=0x0`, decoding `neon=true` and
`fp16=dotprod=i8mm=sve=false`. `FeatureGate` selected `aarch64-neon`, which
matched `backend-scalar` across prefill (`3.576279e-7` max abs diff) and all 4
autoregressive decode steps (`9.536743e-7` worst max abs diff), generating
`[2, 2, 2, 2, 2]` (`t2t2t2t2t2`). Generic timer (`CNTFRQ_EL0=62,500,000 Hz`)
measured `scalar_prefill_us=16570` (`1,035,678` ticks), `scalar_decode_us=1473`
(`92,102` ticks), `neon_prefill_us=5950` (`371,930` ticks), and
`neon_decode_us=1554` (`97,140` ticks). Across two consecutive bounded sessions,
peak live usage was deterministic (`53,576` bytes live / `57,520` bytes block in
both sessions) and every session allocation reclaimed cleanly back to the
`11,184`-byte model/tokenizer baseline with `free_blocks=1`,
`free_bytes=67,095,840`, `allocs=1,139`, and `deallocs=1,069`. All pass markers
(`MMU CACHE ENABLE PASS`, `CPU FEATURE DECODE PASS`, `BACKEND SELECTION PASS`,
`SCALAR VS NEON MULTISTEP PARITY PASS`, `SCALAR VS NEON PARITY PASS`,
`TIMER BENCHMARK PASS`, `HEAP RECLAMATION ZERO-LEAK PASS`,
`bounded heap exhaustion check=PASS`, and `BMLLM QEMU MEMORY CONTRACT PASS`)
were present.

This does not verify physical Nokia SoC identity, bootloader behavior, DTB
provenance, UART address, exception-level setup, RAM ownership, cache/MMU state,
or performance. It is not a Nokia image and must not be booted on the phone.
