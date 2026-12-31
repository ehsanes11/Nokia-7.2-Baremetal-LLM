# QEMU memory-contract and synthetic inference smoke

**Status:** Executed successfully on QEMU `virt`; this is emulator-only evidence.

## Components

- `qemu/kernel` is a freestanding AArch64 Image used only with QEMU `virt`.
- Its entry validates x0–x3, reads the QEMU-provided FDT, and calls
  `portable_runtime::MemoryPlan::from_fdt` with the linker-defined image and
  FDT extents.
- It obtains a 64 MiB aligned extent from `PhysicalRegionAllocator` and backs
  Rust's global allocator with `bmllm_qemu_memory_kernel::heap::BoundedHeap`,
  an identity-mapped, bounded, address-sorted coalescing free-list allocator
  with live-byte, block-byte, peak-usage, and allocation/deallocation
  accounting (`live_block_bytes + free_bytes == capacity_bytes`). The identity
  mapping and QEMU boot state are not established for Nokia.
- It probes architectural EL1 CPU feature registers (`ID_AA64PFR0_EL1`,
  `ID_AA64ISAR0_EL1`, `ID_AA64ISAR1_EL1`), decodes them via
  `arm64-feature-policy`, and applies the fail-closed pool policy
  (`select_backend_for_pool` / `common_features`) for the single QEMU boot CPU.
- It parses the deterministic 20,096-byte `tests/fixtures/synthetic_qwen35.gguf`,
  loads the upstream tokenizer and two-layer Qwen3.5 synthetic model, runs a
  prefill plus 4-step autoregressive decode loop (5 generated tokens) on both
  `backend-scalar` and `backend-aarch64` (`aarch64-neon`), verifies logit parity
  and exact token agreement at every step, and then runs two consecutive bounded
  `Session` instances to verify deterministic peak usage and zero-leak
  reclamation back to the model/tokenizer baseline.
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

The emulator passed the generic Image register contract with x0 pointing at a
1 MiB FDT and x1–x3 zero. The parser reported one RAM region and no explicit
reservations. The memory planner excluded the linked kernel and FDT; the
bounded allocator supplied a 64 MiB QEMU-only reclaiming heap and rejected an
oversized allocation. On QEMU `cortex-a57`, EL1 ID registers read
`pfr0=0x1000022`, `isar0=0x11120`, and `isar1=0x0`, decoding `neon=true` and
`fp16=dotprod=i8mm=sve=false`. `arm64-feature-policy` selected `aarch64-neon`,
which matched `backend-scalar` across prefill (`3.576279e-7` max abs diff) and
all 4 autoregressive decode steps (`9.536743e-7` worst max abs diff),
generating `[2, 2, 2, 2, 2]` (`t2t2t2t2t2`). Across two consecutive bounded
sessions, peak live usage was deterministic (`53,556` bytes live / `57,472`
bytes block in both sessions) and every session allocation reclaimed cleanly
back to the `11,184`-byte model/tokenizer baseline with `free_blocks=1` and
`free_bytes=67,095,840`. All pass markers (`CPU FEATURE DECODE PASS`,
`BACKEND SELECTION PASS`, `SCALAR VS NEON MULTISTEP PARITY PASS`,
`SCALAR VS NEON PARITY PASS`, `HEAP RECLAMATION ZERO-LEAK PASS`,
`bounded heap exhaustion check=PASS`, and `BMLLM QEMU MEMORY CONTRACT PASS`)
were present.

This does not verify physical Nokia SoC identity, bootloader behavior, DTB
provenance, UART address, exception-level setup, RAM ownership, cache/MMU state,
or performance. It is not a Nokia image and must not be booted on the phone.
