# Nokia 7.2 Bare-Metal LLM Runtime

Freestanding `#![no_std]` AArch64 Rust LLM inference runtime running directly on **physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660)** hardware — zero Linux kernel, zero Android userspace, zero GIC/IRQ/clock/PMIC driver hacks.

> **Status: WORKING ON PHYSICAL SILICON (2026-12-31).** All 5 Nokia 7.2 hardware gates are closed and verified directly on physical SDM660 silicon. `platform/nokia-llm` boots directly on Nokia 7.2 (`boot_b` and RAM-only `fastboot boot`), brings up **all 8/8 Kryo 260 cores (4 Gold + 4 Silver)** via PSCI 1.0 SMC, enables XPU-safe EL1 identity MMU + I/D-caches, renders live text directly onto the `1080×2340` continuous-splash framebuffer (`0x9d40_0000`, `Xrgb8888`, `stride=4320`), and runs real open-weight GGUF inference (`stories15M-q4_0.gguf`) at **`278.90 tok/s` decode (`5.42×`)** and **`801.15 tok/s` prefill (`5.23×`)** with verified **64/64 SMP token parity** and **zero-leak heap reclamation**.

## Verified Physical Nokia 7.2 Results (`stories15M-q4_0.gguf`, 64 tokens)

Measured directly on physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660, `CNTFRQ_EL0 = 19.2 MHz`, EL1 MMU+caches ON, `aarch64-neon`, zero-copy GGUF initrd at `0x8340_0000..0x8463_18e0`, 64 MiB Bank 1 heap at `0x1_0000_0000`, secondary stacks at `0x1_0400_0000`, booted directly from `boot_b`, commit `baa66df`):

| Configuration | Online Cores | Prefill (`tok/s`) | Decode (`tok/s`) | Decode Scaling | Token Parity |
|---|---:|---:|---:|---:|---|
| `1x Silver` (primary boot core) | 1 | `153.30` | `51.43` | `1.00×` | Baseline (64/64) |
| `1x Gold` (single Gold core) | 1 | `140.50` | `57.60` | `1.11×` | `64/64 OK` |
| `4x Gold L2` (same-cluster Gold only) | 4 | `463.13` | `181.38` | `3.52×` | `64/64 OK` |
| `ALL cores` (4 Gold + 4 Silver) | 8 | **`801.15`** (`5.23×`) | **`278.90`** | **`5.42×`** | `64/64 OK` |

- **PSCI 1.0 bring-up & SMP dispatch:** `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0` with hybrid spin-before-`wfe` fork-join barrier (`HYBRID_SPIN_ITERS = 2048`) and parallel `run_chunked`/`run_chunked_bytes` overrides (unlocking parallel `matvec_fused`, RoPE, attention, and quantization during decode; zero GIC/IPI needed).
- **MMU & XPU safety:** `sctlr=0xc01805`, `wb_2m=2923` (Normal WB-WA safe RAM), `fb_nc_2m=5` (Normal Non-Cacheable splash FB), `skip_res=124` (Qualcomm TrustZone/Hyp/Modem/ADSP/CDSP static carveouts left unmapped to prevent speculative XPU faults).
- **Memory & zero-leak integrity:** `peak_live=3,591,503 B`, `peak_blk=4,538,496 B`, `RECLAIM: base=1,294,495 → after1=1,294,495 → after2=1,294,495` (`free_blks=1`, `ok=true`).
- **Root-cause scaling insight:** An earlier SMP pass (`99bb362`) saw flat `~51 tok/s` decode because `SmpPoolView` inherited `platform-api`'s serial default `run_chunked` / `run_chunked_bytes` (used by `inference-core::matvec_fused` on batch=1 decode) and paid `wfe`/`sev` latency at every barrier. Overriding both in parallel plus bounded hot-spin (`baa66df`) delivered **5.42× decode** and **5.23× prefill** scaling across all 8 cores (**18.6× faster** than QEMU `virt` emulation).

### Also Validated on Bare-Metal QEMU `virt` (`-cpu cortex-a57`, EL1 MMU + I/D-caches ON)
- `stories260K.gguf` (`F32`, 1.13 MiB): 24/24 exact tokens, NEON `249.44 tok/s` vs Scalar `126.90 tok/s`, zero-leak PASS.
- `stories15M-q4_0.gguf` (`Q4_0`, 18.19 MiB): 24/24 exact tokens, bit-exact `0.000000e0` Scalar-vs-NEON diff, NEON `15.00 tok/s` (3.4× slower than physical Nokia 7.2!).
- `SmolLM2-135M-Instruct-Q4_0.gguf` (`Q4_0`, 87.64 MiB, `-m 512M`): 16/16 exact Scalar-vs-NEON tokens, NEON `1.77 tok/s`, zero-leak PASS.

## Repository Layout

- `platform/nokia-llm` — physical Nokia 7.2 (`DDV_sprout`, SDM660) PIE AArch64 bare-metal SMP LLM runtime (EL1 XPU-safe MMU, PSCI 1.0 8-core bring-up, lock-free `wfe`/`sev` `WorkerPool`, Bank 1 `BoundedHeap` & secondary stacks, live `fb-console` output with 104 px top notch margin)
- `platform/nokia-probe` — minimal, strictly read-only first-boot diagnostic probe (RGBW calibration bars, live EL/MMU/CPU/FDT reporter) used to close all 5 Nokia 7.2 hardware gates
- `crates/arm64-boot-contract` — `#![no_std]` `#![forbid(unsafe_code)]` AArch64 FDT handoff validation & free-interval subtraction
- `crates/fdt-memory-map` — `#![no_std]` `#![forbid(unsafe_code)]` bounded FDT parser (RAM banks, `/memreserve/`, static & reusable `shared-dma-pool` policy, `/chosen/linux,initrd`)
- `crates/arm64-feature-policy` — `#![no_std]` `#![forbid(unsafe_code)]` CPU ID register decoder & fail-closed multi-core backend selector
- `crates/fb-console` — `#![no_std]` `#![forbid(unsafe_code)]` linear framebuffer text console (8×16 font, scaling, scrolling, `Rgb888`/`Bgr888`/`Xrgb8888`/`Xbgr8888`/`Bgrx8888`)
- `crates/portable-runtime` — `#![no_std]` `#![forbid(unsafe_code)]` FDT-to-memory-plan integration, parity, timing, and zero-leak reclamation orchestration
- `qemu/kernel` — QEMU `virt` AArch64 bare-metal test harness (EL1 MMU, NEON parity, timer & heap reclamation smoke)
- `vendor/baremetal-llm-core` — Apache-2.0 vendored inference/GGUF/tokenizer/NEON subset (pinned upstream snapshot `16e472e92fab852ebe6f63e9db72990e352784dc`)
- `scripts/validate-portable-crates.sh` — 100% offline CI validation (fmt, all host tests, Clippy `-D warnings` host + bare-metal for `qemu/kernel`, `nokia-probe`, `nokia-llm`, release cross-builds, and QEMU `virt` smoke)
- `docs/` & `logs/` — verified hardware evidence, device-tree inventory, model compatibility matrix, probe safety plan, and full development log

## Quick Offline Validation

```bash
bash scripts/validate-portable-crates.sh
```

## Safety Rules

- Always keep verified backups of original stock `boot_a`/`boot_b` images before any device experiment; prefer RAM-only `fastboot boot` for testing.
- Never commit device serials, private dumps (`tmp/`), or downloaded model weights (`models/`).
- Do not fabricate hardware addresses, register offsets, IRQs, or boot parameters — every constant in `platform/nokia-llm` is grounded in live Nokia 7.2 hardware telemetry.

## Upstream Reference

- [quanliew28/baremetal.llm](https://github.com/quanliew28/baremetal.llm)

## License

This repository's original code, documentation, and scripts are provided under the MIT License. Vendored third-party code under `vendor/baremetal-llm-core` retains its Apache-2.0 license and notices. See [LICENSE](LICENSE).
