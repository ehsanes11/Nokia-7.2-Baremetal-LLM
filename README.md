# Nokia 7.2 Bare-Metal LLM Runtime

Freestanding `#![no_std]` AArch64 Rust LLM inference runtime running directly on **physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660)** hardware — zero Linux kernel, zero Android userspace, zero GIC/IRQ/clock/PMIC driver hacks.

> **Status: WORKING STANDALONE BARE-METAL AI POCKET CHAT UP TO `SmolLM2-1.7B` ON PHYSICAL SILICON (`v0.2.0-ai-chat`, 2027-01-01).** Physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660) boots directly from `boot_b` with **0% Android and 0% Linux**, brings up **all 8/8 Kryo 260 cores (4 Gold + 4 Silver)** via PSCI 1.0 SMC, enables XPU-safe EL1 identity MMU + I/D-caches, streams up to ~1 GiB GGUF weights from internal eMMC (`system_a`, `/soc/sdhci@c0c4000`, 64-bit ADMA2) into upper Bank 1 (`0x1_1800_0000`), uploads FocalTech FT8719 0-Flash PRAM firmware over bare-metal `BLSP1 QUP4 SPI4` (`0x0c17_8000`, `ver=0x20070000`, `BOOT ID 0x87 0x19`), and drives a **flicker-free dark touchscreen AI chat UI (`1080×2340`)** with live word-by-word ChatML token streaming and real-time `tok/s` telemetry!

## Physical Nokia 7.2 8-Core Bare-Metal Scoreboard (`Q4_0`, `aarch64-neon`, 0% Android/Linux)

| Model | Size & Storage Load | Prefill (8c) | Decode (8c) | Scaling / Parity |
|---|---|---:|---:|---|
| **`SmolLM2-1.7B-Instruct-Q4_0.gguf`** (`24L`, `dim=2048`, `256 MiB` heap, `KvType::F16`, split `Q8_0` layers / `Q8_K` tied `Q6_K` head) | `947.83 MiB` (`993,874,912 B`), eMMC `16,681 ms @ 56.8 MiB/s`, `CRC32=OK` | — *(interactive)* | **`2.4 tok/s`** *(live touch chat)* | Live 8-core standalone chat PASS (`16/16` F16/F32 host parity) |
| **`SmolLM2-360M-Instruct-Q4_0.gguf`** (`32L`, `dim=960`) | `219.09 MiB` (`229,733,280 B`), eMMC `3,540 ms @ 61.8 MiB/s`, `CRC32=OK` | **`19.56 tok/s`** | **`11.82 tok/s`** bench / **`11.5 tok/s`** *(live touch chat)* | **`6.53×`** decode, `32/32 PASS`, zero-leak |
| **`SmolLM2-135M-Instruct-Q4_0.gguf`** (`30L`, `dim=576`) | `87.64 MiB` (`91,893,088 B`), eMMC `1,419 ms @ 61.7 MiB/s`, `CRC32=OK` | **`54.69 tok/s`** | **`32.31 tok/s`** | **`6.34×`** decode, `32/32 PASS`, zero-leak |
| **`stories15M-q4_0.gguf`** (`6L`, `dim=288`) | `18.19 MiB` (`19,077,344 B`), zero-copy ABL `initrd` | **`801.15 tok/s`** | **`278.90 tok/s`** | **`5.42×`** decode, `64/64 PASS`, zero-leak |

## Verified Physical Nokia 7.2 Details

### 1. `SmolLM2-360M-Instruct-Q4_0.gguf` (32 tokens, loaded from internal eMMC `system_a` via 64-bit ADMA2)

Measured directly on physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660, `CNTFRQ_EL0 = 19.2 MHz`, EL1 MMU+caches ON, `aarch64-neon`, 128 MiB Bank 1 heap at `0x1_0000_0000`, secondary stacks at `0x1_0800_0000`, model buffer in Bank 1 `0x1_1000_0000`, booted directly from `boot_b`, commit `e4bb14e`):

| Configuration | Online Cores | Prefill (`tok/s`) | Decode (`tok/s`) | Decode Scaling | Token Parity |
|---|---:|---:|---:|---:|---|
| `1x Silver` (primary boot core) | 1 | `3.04` | `1.81` | `1.00×` | Baseline (32/32) |
| `1x Gold` (single Gold core) | 1 | `2.42` | `1.79` | `0.98×` | `32/32 OK` |
| `4x Gold L2` (same-cluster Gold only) | 4 | `9.46` | `6.46` | `3.56×` | `32/32 OK` |
| `ALL cores` (4 Gold + 4 Silver) | 8 | **`19.56`** (`6.43×`) | **`11.82`** | **`6.53×`** | `32/32 OK` |

- **Bare-metal eMMC 64-bit ADMA2 load:** `448,698` payload sectors (`229,733,280 B`, `crc32=0x7915076e`) streamed from `system_a` into Bank 1 (`0x1_1000_0000`) at **`61.8 MiB/s` (`3,540 ms`, `CRC32=OK`)**; `MODEL: vocab=49152 layers=32 dim=960 load=161,631 us`.
- **Sample bare-metal generation (32 tokens):** `"Once upon a time, in a land far, far away, there was a magical kingdom called Everia. In Everia, there lived a brave and noble knight named Sir Val"`
- **Memory & zero-leak integrity:** `peak_live=14,838,715 B`, `peak_blk=16,326,240 B`, `RECLAIM: base=3,291,019 → after1=3,291,019 → after2=3,291,019` (`free_blks=1`, `ok=true`), `SMP TOKEN PARITY (32/32): PASS`.

### 2. `SmolLM2-135M-Instruct-Q4_0.gguf` (32 tokens, loaded from internal eMMC `system_a` via 64-bit ADMA2)

Measured directly on physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660, `CNTFRQ_EL0 = 19.2 MHz`, EL1 MMU+caches ON, `aarch64-neon`, 128 MiB Bank 1 heap at `0x1_0000_0000`, secondary stacks at `0x1_0800_0000`, model buffer in Bank 1 `>= 0x1_1000_0000`, booted directly from `boot_b`, commit `2cbac6a`):

| Configuration | Online Cores | Prefill (`tok/s`) | Decode (`tok/s`) | Decode Scaling | Token Parity |
|---|---:|---:|---:|---:|---|
| `1x Silver` (primary boot core) | 1 | `8.84` | `5.09` | `1.00×` | Baseline (32/32) |
| `1x Gold` (single Gold core) | 1 | `7.35` | `5.18` | `1.01×` | `32/32 OK` |
| `4x Gold L2` (same-cluster Gold only) | 4 | `27.74` | `17.96` | `3.52×` | `32/32 OK` |
| `ALL cores` (4 Gold + 4 Silver) | 8 | **`54.69`** (`6.19×`) | **`32.31`** | **`6.34×`** | `32/32 OK` |

- **Bare-metal eMMC 64-bit ADMA2 load:** `SDHCI @ 0xc0c4000` (`ver=0x6b02`, `pwr=0x0b`, `clk=0x0007`, `hostctl=0x38` 8-bit HS200 + 64-bit ADMA2, `CQE` off) parsed live GPT (`EFI PART`, 68 entries, `system_a = LBA 524,288..6,815,743`, 3072 MiB) and streamed `91,893,088 B` (`SmolLM2-135M-Instruct-Q4_0.gguf`, `crc32=0x4603f43d`) into Bank 1 at **`61.7 MiB/s` (`1,419 ms`, `CRC32=OK`)**; `MODEL: vocab=49152 layers=30 dim=576 load=161,287 us`.
- **Memory & zero-leak integrity:** `peak_live=9,901,051 B`, `peak_blk=11,388,432 B`, `RECLAIM: base=3,179,467 → after1=3,179,467 → after2=3,179,467` (`free_blks=1`, `ok=true`), **`18.3×` faster** than QEMU `virt` emulation (`1.77 tok/s`).

### 3. `stories15M-q4_0.gguf` (64 tokens, zero-copy initrd)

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

### 4. Standalone Bare-Metal AI Touch Chat (`--features ai-chat`, `v0.2.0-ai-chat`)

Verified working directly on physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660) booted from `boot_b` (`commits b46f0ae..00def5b`, `image_size=0x15d000`, `1790/1790 R_AARCH64_RELATIVE`, 12 surgical 4 KiB Device-nGnRnE MMIO pages across `SDHCI1` + `GCC` + `TLMM NORTH` + `BLSP1 QUP4 SPI4`):
- **Bare-metal FT8719 0-Flash PRAM touch driver:** Enables `gcc_blsp1_ahb_clk` + `gcc_blsp1_qup4_spi_apps_clk` (`4.8 MHz` from `19.2 MHz` XO), configures `TLMM NORTH` `GPIO 12..15` (`blsp_spi4`), `GPIO 66` (`ts_reset`), and `GPIO 67` (`ts_irq`), talks SPI Mode 1 over `BLSP1 QUP4 SPI4` (`0x0c17_8000`, `ver=0x20070000`, `BOOT ID = 0x87 0x19`, CRC-16 Kermit), uploads user-supplied FT8719 PRAM firmware passed via ABL `initrd` (kept strictly gitignored in `tmp/`), and polls live capacitive touch coordinates.
- **Flicker-free modern dark ChatML UI (`1080×2340`, below `104 px` notch margin):** Rounded-corner dark QWERTY + `123`/`ABC` + `DEL` + `SPACE` + `?` + `.` + `CLR` + `SEND` keycaps, `TouchDebouncer` (`3`-poll release confirmation), surgical dirty-key (`redraw_single_key`) & dirty-bar (`redraw_input_box`) redraws with `dmb sy; dsb sy`, compact status bar (`SmolLM2-1.7B` / `SmolLM2-360M | 8 cores` + `READY` / `THINKING...` / live `tok/s`), and bounded scrollable word-wrapping chat viewport (`USER:` / `AI:`) with live `Utf8Stream` token streaming.
- **Live physical silicon chat results (8 cores, zero Android/Linux):**
  - **`SmolLM2-360M-Instruct-Q4_0.gguf`:** **`11.5 tok/s`** live streaming touch chat (`system_a` loaded in `3,540 ms @ 61.8 MiB/s`).
  - **`SmolLM2-1.7B-Instruct-Q4_0.gguf` (`947.83 MiB`):** **`2.4 tok/s`** live streaming touch chat (`system_a` loaded in `16,681 ms @ 56.8 MiB/s`, `CRC32=OK`, `256 MiB` Bank 1 heap at `0x1_0000_0000`, stacks at `0x1_1000_0000`, model at `0x1_1800_0000`, `KvType::F16` with `192 MiB` session budget, and split `Q8_0` layers / `Q8_K` tied `Q6_K` output head in `inference-core`).
- **4096-byte sparse-flash alignment:** `scripts/pack-emmc-model.sh` pads `BMLLMGGF` images to a 4096-byte multiple (trailing zeros) so `fastboot` sparse flashing works cleanly for `>512 MiB` models up to `2560 MiB`.

### Also Validated on Bare-Metal QEMU `virt` (`-cpu cortex-a57`, EL1 MMU + I/D-caches ON)
- `stories260K.gguf` (`F32`, 1.13 MiB): 24/24 exact tokens, NEON `249.44 tok/s` vs Scalar `126.90 tok/s`, zero-leak PASS.
- `stories15M-q4_0.gguf` (`Q4_0`, 18.19 MiB): 24/24 exact tokens, bit-exact `0.000000e0` Scalar-vs-NEON diff, NEON `15.00 tok/s` (3.4× slower than physical Nokia 7.2!).
- `SmolLM2-135M-Instruct-Q4_0.gguf` (`Q4_0`, 87.64 MiB, `-m 512M`): 16/16 exact Scalar-vs-NEON tokens, NEON `1.77 tok/s`, zero-leak PASS.

## Repository Layout

- `platform/nokia-llm` — physical Nokia 7.2 (`DDV_sprout`, SDM660) PIE AArch64 bare-metal SMP LLM & standalone AI chat runtime (EL1 XPU-safe MMU with surgical 4 KiB SDHCI/GCC/TLMM/QUP4 Device-nGnRnE pages, PSCI 1.0 8-core bring-up, hybrid spin-before-`wfe` `WorkerPool`, read-only 64-bit ADMA2 eMMC + GPT + `BMLLMGGF` model loader, bare-metal BLSP1 QUP4 SPI4 + FocalTech FT8719 PRAM touch driver, flicker-free dark touchscreen chat UI + QWERTY/`123` keyboard, Bank 1 `BoundedHeap` & secondary stacks, live `fb-console` output with 104 px top notch margin)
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
