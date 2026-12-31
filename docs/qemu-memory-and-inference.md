# QEMU memory-contract and synthetic inference smoke

**Status:** Executed successfully on QEMU `virt`; this is emulator-only evidence.

## Components

- `qemu/kernel` is a freestanding AArch64 Image used only with QEMU `virt`.
- Its entry validates x0–x3, reads the QEMU-provided FDT, and calls
  `portable_runtime::MemoryPlan::from_fdt` with the linker-defined image and
  FDT extents.
- It obtains a 64 MiB aligned extent from `PhysicalRegionAllocator` and uses
  that QEMU RAM interval as an identity-mapped, bounded bump heap. The allocator
  never frees individual objects; the whole arena is reclaimed when the image
  stops. The identity mapping and QEMU boot state are not established for
  Nokia.
- It parses the deterministic 20,096-byte `tests/fixtures/synthetic_qwen35.gguf`,
  loads the upstream tokenizer and two-layer Qwen3.5 synthetic model, runs
  scalar prefill for token IDs 1 and 2, chooses a greedy token, and decodes it.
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
bounded allocator supplied a 64 MiB QEMU-only heap. The scalar synthetic model
generated token ID 2, decoded as `t2`, and both pass markers were present.

This does not verify physical Nokia SoC identity, bootloader behavior, DTB
provenance, UART address, exception-level setup, RAM ownership, cache/MMU state,
or performance. It is not a Nokia image and must not be booted on the phone.
