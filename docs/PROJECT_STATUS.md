# Project status

**Current phase:** **STANDALONE BARE-METAL AI POCKET CHAT VERIFIED UP TO `SmolLM2-1.7B` ON PHYSICAL NOKIA 7.2 SILICON (`v0.2.0-ai-chat`)** — `platform/nokia-llm` (`--features ai-chat`, commits `b46f0ae..00def5b`) booted directly from `boot_b` on physical Nokia 7.2 (`DDV_sprout`, Qualcomm SDM660) with 0% Android and 0% Linux: brought up **all 8/8 cores (4 Gold + 4 Silver)** via PSCI 1.0 SMC, loaded `947.83 MiB` `SmolLM2-1.7B-Instruct-Q4_0.gguf` from internal eMMC (`system_a`, `/soc/sdhci@c0c4000`, 64-bit ADMA2, `16,681 ms @ 56.8 MiB/s`, `CRC32=OK`) into Bank 1 (`0x1_1800_0000`, `256 MiB` heap, `KvType::F16`, split `Q8_0` layers / `Q8_K` tied `Q6_K` head), uploaded FocalTech FT8719 0-Flash PRAM firmware over bare-metal `BLSP1 QUP4 SPI4` (`0x0c17_8000`, `ver=0x20070000`, `BOOT ID 0x87 0x19`), and ran the flicker-free dark ChatML touch UI at **`2.4 tok/s`** (`SmolLM2-1.7B`) and **`11.5 tok/s`** (`SmolLM2-360M`) across all 8 cores!

**Verified milestones:** Phase 0–2 complete; portable `no_std` crates + QEMU `virt` real open-weight LLM inference validated; **all 5 Nokia 7.2 hardware gates closed** via `platform/nokia-probe`; **4-model physical Nokia 7.2 8-core SMP scoreboard verified (`Q4_0`, `aarch64-neon`, 0% Android/Linux): `stories15M-q4_0` (`801.15 / 278.90 tok/s`, `5.42×`), `SmolLM2-135M-Instruct-Q4_0` (`54.69 / 32.31 tok/s`, `6.34×`), `SmolLM2-360M-Instruct-Q4_0` (`19.56 / 11.82 tok/s` bench, `11.5 tok/s` live touch chat, `6.53×`), and `SmolLM2-1.7B-Instruct-Q4_0` (`947.83 MiB`, `2.4 tok/s` live touch chat)**; **Touch Stages A, B, and C (`--features ai-chat`) all verified on physical Nokia 7.2 silicon.**

**Last updated:** 2027-01-01

## Completed work

- Located the project checkout at `<repo-root>`; branch `main`, remote `origin` is the configured GitHub repository.
- Preserved the pre-existing modified and untracked local documentation.
- Collected read-only Nokia 7.2 Android properties, kernel/CPU/memory information and exported Device Tree data. No root, Fastboot, reboot, or write operations were used.
- Confirmed Android reports release 14 / SDK 34 / LineageOS 21, while system fingerprints identify Android 11 and vendor/boot/ODM fingerprints identify Android 10.
- Confirmed live Qualcomm selectors: MSM ID `<0x13d 0>`, board ID `<8 0>`, and three PMIC records. These match the existing static selector record for candidate DTBs 3/4; candidate DTB files are not present locally.
- Resolved live UART interrupt-map phandles: `0x1` to GICv3, `0x1b1` to the UART interrupt nexus, and `0xe1` to the SDM660 pinctrl interrupt controller. The final two-cell specifier is conditionally interpreted as GPIO 17 / flags 0 because the parent has no visible `#address-cells` property.
- Inspected the referenced `baremetal.llm` upstream at commit `16e472e92fab852ebe6f63e9db72990e352784dc` in `/tmp/baremetal.llm-upstream` and verified the previously cited Nokia kernel source commit through read-only GitHub API calls.
- Added Phase 0 hardware/provenance reports and a Phase 1 architecture analysis/porting plan. These are evidence documents, not a port.
- Inspected upstream snapshot `16e472e92fab852ebe6f63e9db72990e352784dc` for toolchain declarations, package targets, synthetic tests, and QEMU scripts.
- Added a Phase 1 host validation plan with current host capacity, minimum requirements, disk estimates, and model-free test commands.
- Installed Rust 1.94.0 with `rustfmt`, `clippy`, `llvm-tools`, and `aarch64-unknown-none`; verified rustc/cargo versions and installed target/components.
- Focused model-format/tokenizer/scalar tests passed; the synthetic scalar inference test passed.
- The full default upstream workspace test run completed without reported failures. Upstream-ignored model, measurement, and internet cases were not enabled.
- Freestanding AArch64 kernel `cargo check` passed. The QEMU self-test passed using the prebuilt image with `-net none`; the stock wrapper still reports missing `efi-virtio.rom` because `ipxe-qemu` is unavailable.
- Added `docs/system-architecture.md` with shared runtime, memory, backend, platform boundary, validation sequence, and evidence gates. It contains no guessed Nokia hardware constants.
- Reviewed the exact pinned `platform-api` traits and QEMU adapter. Documented which contracts are reusable and that memory-map/boot-handoff handling remains platform-specific upstream.
- Confirmed public DDV `lineage-24.0` board configuration selects SDM660 common platform as static corroboration; it does not establish the handset's installed LineageOS 21 source or physical silicon.
- Refreshed read-only build properties: LineageOS 21.0-20240901-UNOFFICIAL-Daredevil, incremental `eng.root.20240901.175103`, Android 14 / SDK 34, and kernel `4.4.205-black_caps+`. The public package listing matches the build date/name; exact artifact provenance is not authenticated.
- Inspected the public Longcheer kernel candidate at branch head `b3b44952020ec5b90fc126cb32346a60118739c0`; Makefile says 4.4.205. Its SDM636 MTP source matches live root/board/PMIC fields, while the live MSM selector matches its SDM660 base DTSI. This sharpens the identity conflict without resolving it.
- Added `crates/arm64-boot-contract`: register validation plus allocation-free interval subtraction with typed reservations and fail-closed unresolved-reservation handling. 11 synthetic tests pass.
- Added `crates/fdt-memory-map`: bounded version-17 FDT parsing of memory, memreserve, static reserved-memory, and unresolved dynamic reservations. 7 synthetic tests pass, including parser-to-planner integration and fail-closed dynamic reservation handling.
- Added `crates/arm64-feature-policy`: pure ID-register decoding and per-worker-set NEON/scalar selection. 5 synthetic tests pass.
- Hardened `fdt-memory-map` against malformed properties, invalid string offsets, trailing structure data, invalid property ordering, over-capacity region lists, and mixed address/size cell widths. Parser tests increased from 7 to 13 and pass.
- Added `crates/portable-runtime`: `MemoryPlan::from_fdt` connects the bounded parser to reservation subtraction, and a fixed-capacity `PhysicalRegionAllocator` supports aligned first-fit allocation, split/coalesce, allocation handles, and duplicate-release rejection. It tracks physical intervals only; it does not create pointer mappings.
- A synthetic runtime integration test builds an FDT in memory, excludes boot objects and a platform reservation, then allocates from a planned free extent.
- Added a minimal `qemu/kernel` ARM64 Image that validates the generic entry, parses QEMU's live FDT through `MemoryPlan::from_fdt`, reserves a 64 MiB QEMU-only heap through `PhysicalRegionAllocator`, and runs the pinned upstream GGUF/tokenizer/scalar inference pipeline.
- Vendored only the inference-core dependency closure from upstream commit `16e472e92fab852ebe6f63e9db72990e352784dc`; retained Apache-2.0 licensing and isolated it in its own Cargo workspace. A local fixture-export hook is environment-gated and adds tokenizer metadata to the existing deterministic synthetic Qwen3.5 fixture.
- Generated `tests/fixtures/synthetic_qwen35.gguf` (20,096 bytes, no pretrained content) from the upstream fixture test. QEMU prefill/decode produced token ID 2 and decoded `t2`.
- All three crates passed focused Clippy with `-D warnings` and `cargo check` for `aarch64-unknown-none`. No live phone FDT was used by these tests.
- Added `docs/boot-contract.md` and `docs/cpu-feature-policy.md`; updated the Phase 0 reports, system architecture, README, and this status document.
- Audited vendored `baremetal-llm-core` (`model-format`, `tokenizer`, `compute`, `inference-core`, `backend-scalar`, `backend-aarch64`) and documented exact GGUF architectures, quantizations, tokenizer modes, memory sizing, and smallest open-weight candidate models in `docs/model-compatibility.md` (no model weights downloaded).
- Wired EL1 CPU feature register probing (`ID_AA64PFR0_EL1`, `ID_AA64ISAR0_EL1`, `ID_AA64ISAR1_EL1`) through `arm64-feature-policy` (`common_features` + `select_backend_for_pool`) into `backend-aarch64` (`aarch64-neon`) on QEMU `virt`, verified against `backend-scalar` across prefill + 4 autoregressive decode steps (5 tokens).
- Replaced the leak-only `BumpHeap` in `qemu/kernel` with `BoundedHeap`, a coalescing free-list `GlobalAlloc` with exact live/block/peak/conservation accounting; verified deterministic peak usage and zero-leak reclamation back to the model/tokenizer baseline across two consecutive bounded `Session` runs.
- Implemented minimal AArch64 EL1 identity-mapped page tables (`L1[0]` Device-nGnRnE for QEMU MMIO, `L2` 2 MiB Normal WB-WA Inner-Shareable blocks mapped from FDT RAM), enabled MMU + I-cache + D-cache with barriers/TLB/I-cache invalidation, and added `CNTFRQ_EL0`/`CNTVCT_EL0` timing around prefill and decode on QEMU `virt`.
- Extracted hardware-independent runtime orchestration (`FeatureGate`, `SelectedBackend`, `run_bounded_session`, `verify_multistep_parity`, `TimingTelemetry`, `HeapTelemetry`, `verify_reclamation_cycle`, `RunTelemetry`) into `#![no_std]` / `#![forbid(unsafe_code)]` `crates/portable-runtime`.
- Added `/chosen/linux,initrd-{start,end}` FDT parsing to `fdt-memory-map`, FDT-scaled bounded heap sizing in `qemu/kernel`, host real-model parity tests (`qemu/kernel/tests/real_model_parity.rs`, `#[ignore]` by default), and `scripts/qemu-real-model-smoke.sh` (keeping `scripts/validate-portable-crates.sh` fast and 100% offline).
- With user approval, downloaded `stories260K.gguf`, `stories15M-q4_0.gguf`, and `SmolLM2-135M-Instruct-Q4_0.gguf` into gitignored `models/` and validated host parity plus bare-metal QEMU `virt` (`cortex-a57`, EL1 MMU + I/D-caches ON, zero-copy initrd) text generation, Scalar-vs-NEON parity, `CNTVCT_EL0` tokens/sec, and zero-leak heap reclamation across all 3 models.
- Completed read-only Nokia 7.2 hardware-gate capture (uid 2000, no root/reboot/flash): verified physical SoC is **SDM660** (`soc_id=317`, `machine=SDM660`, `Adreno512v1` @ 647 MHz, SMEM `Sdm660LA`/ADSP/CDSP/MPSS firmware; DT root `qcom,sdm636-mtp` is a running-kernel DTB labeling artifact carrying `qcom,msm-id=0x13d`), inventoried all 14 `/reserved-memory` nodes (9 static in `0x8560_0000..0x9f80_0000` + 5 dynamic `shared-dma-pool`/`reusable` pools `< 4 GiB`; upper 3.96 GiB bank has zero DT reservations), and verified `mdss_fb_primary/qcom,cont-splash-memory` resolves to `splash_region@9d400000` (`phandle=0x0268`, 35 MiB) driving a MIPI DSI video-mode `1080×2340` Tianma FT8719 panel (`# CONFIG_PSTORE is not set`).
- Added `#![no_std]` / `#![forbid(unsafe_code)]` `crates/fb-console` (linear framebuffer text console with 8×16 font, integer scaling, scrolling, configurable stride, and `Rgb888`/`Bgr888`/`Xrgb8888`/`Xbgr8888`/`Bgrx8888` formats) and `DynamicReservationPolicy` (`FailClosed` default vs. `IgnoreReusableSharedDmaPool` with inspectable pool metadata) in `crates/fdt-memory-map` + `crates/portable-runtime`.
- Built and booted `platform/nokia-probe` via non-destructive RAM-only `fastboot boot` on physical Nokia 7.2 (`DDV_sprout`), closing all 5 hardware gates:
  - Verified exact ABL continuous-splash framebuffer: `0x9d40_0000`, `1080×2340`, `Xrgb8888` (32 bpp), tight `stride = 4320` (pure RED/GREEN/BLUE/WHITE calibration bars and crisp text).
  - Verified Gate 4 Android boot image v1 contract (`page_size=4096`, `kernel_addr=0x00008000`, `ramdisk_addr=0x01000000`, `second_addr=0x00f00000`, `tags_addr=0x00000100`, `os_version=9.0.0`, `patch=2019-12`, `Image.gz-dtb` with 4 concatenated DTBs) and ABL runtime load address (`base=0x8008_0000`, `relocs=54`).
  - Verified live ABL handoff state: `CurrentEL=1 (raw=0x4)`, `M=0 C=0 I=0`, `SCTLR_EL1=0x0000000000c00800`, `MAIR_EL1=0x00000000ffbb4400`, `TCR_EL1=0x000000018080351f`, `x0=0x83200000`, `x1=x2=x3=0`.
  - Verified live CPU registers on boot core: `MIDR_EL1=0x51af8014` (`imp=0x51 part=0x801 r10p4`), `PFR0=0x0000000001002222`, `ISAR0=0x0000000000011120`, `ISAR1=0x0`, `neon=1 fp16=0 dotprod=0 i8mm=0 sve=0` → `policy_backend=aarch64-neon`.
  - Verified live ABL FDT (`totalsize=410,052 B`): `RAM[0]=0x8000_0000..0x1_0000_0000` (2048 MiB), `RAM[1]=0x1_0000_0000..0x1_fd8c_0000` (4056 MiB), `/memreserve/ count=0`, `static /reserved-memory=9` (`0x8560_0000..0x9f80_0000`), `shared-dma-pool(reusable)=5` (172 MiB), `other unresolved dynamic=0`, `/chosen initrd=none`.
- Added `platform/nokia-llm` targeting physical Nokia 7.2 (EL1 identity MMU with XPU-safe exclusion of static carveouts, Normal Non-Cacheable `splash_region@9d400000`, 104 px top camera-notch safe margin, dynamic 64/128 MiB reclaiming `BoundedHeap` in upper Bank 1 `>= 0x1_0000_0000`, zero-copy ramdisk/initrd GGUF loading, `aarch64-neon` 64-token streaming generation with `CNTVCT_EL0` tok/s, determinism, and zero-leak check rendered live via `fb-console`).
- **Executed bare-metal LLM inference on physical Nokia 7.2 (`DDV_sprout`, SDM660) via non-destructive RAM-only `fastboot boot tmp/nokia-llm-boot.img` (`stories15M-q4_0.gguf`, 19,077,344 B zero-copy initrd at `0x8340_0000`):**
  - Generated 64 exact tokens live in green on the physical `1080×2340` display (`MMU+CACHE ON: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`, `HEAP: base=0x100000000 size=64 MiB`).
  - Measured on physical Kryo 260 boot core (`CNTFRQ=19,200,000 Hz`, single-core `aarch64-neon`): **prefill `152.42 tok/s`** (`6.5 ms/tok`, 5 tok in `32,802 us`), **decode `51.83 tok/s`** (`19.2 ms/tok`, 63 tok in `1,215,323 us`), model load `54,111 us`.
  - Heap & determinism: `peak_live=3,592,143 B`, `peak_blk=4,539,232 B`, `RECLAIM: base=1,294,495 after1=1,294,495 after2=1,294,495 free_blks=1 ok=true`, `DETERMINISM (8/8): PASS`, `NOKIA 7.2 BARE-METAL LLM PASS`.

- **Executed 8-core PSCI 1.0 SMP bare-metal LLM inference on physical Nokia 7.2 (`DDV_sprout`, SDM660) booted directly from `boot_b` (`tmp/nokia-llm-smp-boot.img` with Bank 1 secondary stacks at `0x1_0400_0000` and `stories15M-q4_0.gguf` zero-copy initrd at `0x8340_0000..0x8463_18e0`):**
  - `IMG: base=0x80080000 size=0x145000 relocs=1535`, `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`, `HEAP: base=0x100000000 size=64 MiB stacks=0x104000000 (Bank 1)`.
  - **`PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`**, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`, `MODEL: vocab=32000 layers=6 dim=288 load=54030 us`, `CNTFRQ=19200000 Hz`.
  - 3-way 64-token benchmark on physical silicon:
    - `1x Silver (1c)`: prefill **`153.12 tok/s`**, decode **`51.31 tok/s`** (`1.00×`), `match=OK`.
    - `Gold+Silver (5c)`: prefill **`249.68 tok/s`** (`1.63×`), decode **`50.98 tok/s`** (`0.99×`), `match=OK`.
    - `ALL cores (8c)`: prefill **`280.00 tok/s`** (**`1.83×`**), decode **`50.97 tok/s`** (`0.99×`), `match=OK`.
    - Insight: batched prefill scales cleanly up to **1.83×** across 8 cores, while batch=1 decode on tiny `dim=288` `stories15M` is barrier/synchronization-bound per matvec (parallel decode speedup requires larger layer dimensions such as `dim >= 576–2048` or reduced barrier frequency).
  - Integrity: `HEAP: peak_live=3,591,503 B peak_blk=4,538,496 B`, `RECLAIM: base=1,294,495 after1=1,294,495 after2=1,294,495 free_blks=1 ok=true`, `SMP TOKEN PARITY (64/64): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`, 104 px top margin cleared the teardrop camera notch cleanly.

- **Executed optimized 4-way 8-core PSCI 1.0 SMP bare-metal LLM benchmark on physical Nokia 7.2 (`DDV_sprout`, SDM660) booted directly from `boot_b` (`baa66df`, parallel `run_chunked`/`run_chunked_bytes` + hybrid spin-before-`wfe` barrier + Gold-cluster driver, `stories15M-q4_0.gguf` zero-copy initrd at `0x8340_0000..0x8463_18e0`):**
  - `IMG: base=0x80080000 size=0x146000 relocs=1551`, `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`, `HEAP: base=0x100000000 size=64 MiB stacks=0x104000000 (Bank 1)`.
  - **`PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`**, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`, `MODEL: vocab=32000 layers=6 dim=288 load=54226 us`.
  - 4-way 64-token benchmark on physical silicon:
    - `1x Silver (1c)`: prefill `153.30 tok/s`, decode `51.43 tok/s` (`1.00×`), `match=OK`.
    - `1x Gold (1c)`: prefill `140.50 tok/s`, decode `57.60 tok/s` (`1.11×`), `match=OK`.
    - `4x Gold L2 (4c)`: prefill `463.13 tok/s`, decode **`181.38 tok/s` (`3.52×`)**, `match=OK`.
    - `ALL cores (8c)`: prefill **`801.15 tok/s` (`5.23×`)**, decode **`278.90 tok/s` (`5.42×`)**, `match=OK`.
  - Root-cause explanation: our first SMP build (`99bb362`) saw flat `~51 tok/s` decode because `SmpPoolView` did not override `platform_api::WorkerPool::run_chunked` / `run_chunked_bytes` (which `inference-core::matvec_fused`, RoPE, attention, and quantization invoke during batch=1 decode, falling back to serial execution on the Silver caller) and used pure `wfe`/`sev` barriers. Adding parallel `run_chunked`/`run_chunked_bytes` + bounded `HYBRID_SPIN_ITERS = 2048` spin-before-`wfe` (`baa66df`) unlocked **5.42× decode** and **5.23× prefill** across all 8 cores.
  - Integrity: `HEAP: peak_live=3,591,503 B peak_blk=4,538,496 B`, `RECLAIM: base=1,294,495 after1=1,294,495 after2=1,294,495 free_blks=1 ok=true`, `SMP TOKEN PARITY (64/64): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.

- **Executed Stage A & Stage B bare-metal eMMC large-model inference (`SmolLM2-135M-Instruct-Q4_0.gguf`) across all 8/8 cores on physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`, commit `2cbac6a`):**
  - **Stage A (`EMMC GPT PROBE PASS`, read-only 64-bit ADMA2 on `/soc/sdhci@c0c4000`):**
    - Live registers: `ver=0x6b02`, `cap0=0x742dc8b2` (`ADMA2=1`, `64bit=1`, `SDMA=0`, `8bit=1`, `200 MHz`), `hostctl=0x38` (8-bit + 64-bit ADMA2), `pwr=0x0b`, `clk=0x0007`, `hctl2=0x0003` (HS200), `CQE @ 0xc0c5000 cfg=0(en=0)`.
    - Live GPT parsed: `LBA 0 (MBR): sig=0xaa55`, `GPT: EFI PART rev=0x10000 entries=68 entry_lba=2 crc=OK`, `usable_lba=34..244277214 (backup=244277247)`, `system_a: idx=14 lba=524288..6815743 (3072 MiB)`, `boot_b: idx=13 lba=393216..524287 (64 MiB)`.
  - **Stage B (`SmolLM2-135M-Instruct-Q4_0.gguf`, 8-core SMP loaded from `system_a` eMMC into Bank 1):**
    - `IMG: base=0x80080000 size=0x14c000 relocs=1600`, `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip=124 dev4k=2`, `HEAP: base=0x100000000 size=128 MiB stacks=0x108000000 (Bank 1)`, `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`.
    - `STORE: "SmolLM2-135M-Instruct-Q4_0.gguf" (91893088 B, crc32=0x4603f43d)`, **`EMMC LOAD PASS: 61.7 MiB/s (1419 ms), CRC32=OK`**, `MODEL: vocab=49152 layers=30 dim=576 load=161287 us`.
    - 4-way 32-token benchmark on physical silicon:
      - `1x Silver (1c)`: prefill `8.84 tok/s`, decode `5.09 tok/s` (`1.00×`), `match=OK`.
      - `1x Gold (1c)`: prefill `7.35 tok/s`, decode `5.18 tok/s` (`1.01×`), `match=OK`.
      - `4x Gold L2 (4c)`: prefill `27.74 tok/s`, decode **`17.96 tok/s` (`3.52×`)**, `match=OK`.
      - `ALL cores (8c)`: prefill **`54.69 tok/s` (`6.19×`)**, decode **`32.31 tok/s` (`6.34×`)**, `match=OK`.
    - Integrity: `HEAP: peak_live=9,901,051 B peak_blk=11,388,432 B`, `RECLAIM: base=3,179,467 after1=3,179,467 after2=3,179,467 free_blks=1 ok=true`, `SMP TOKEN PARITY (32/32): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.
- **Executed bare-metal eMMC large-model inference on `SmolLM2-360M-Instruct-Q4_0.gguf` (`229,733,280 B`, 32 layers, `dim=960`) across all 8/8 cores on physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`, commit `e4bb14e`):**
  - **eMMC 64-bit ADMA2 load:** `448,698` payload sectors from `system_a` → Bank 1 `0x1_1000_0000`, `crc32=0x7915076e`, **`EMMC LOAD PASS: 61.8 MiB/s (3,540 ms), CRC32=OK`**, `MODEL: vocab=49152 layers=32 dim=960 load=161,631 us`.
  - **4-way 32-token SMP benchmark (`online=8/8 4G+4S`, `neon=1 dotprod=0 backend=aarch64-neon`):**
    - `1x Silver (1c)`: prefill `3.04 tok/s`, decode `1.81 tok/s` (`1.00×`), `match=OK`.
    - `1x Gold (1c)`: prefill `2.42 tok/s`, decode `1.79 tok/s` (`0.98×`), `match=OK`.
    - `4x Gold L2 (4c)`: prefill `9.46 tok/s`, decode **`6.46 tok/s` (`3.56×`)**, `match=OK`.
    - `ALL cores (8c)`: prefill **`19.56 tok/s` (`6.43×`)**, decode **`11.82 tok/s` (`6.53×`)**, `match=OK`.
  - **Generated text (32 tokens):** `"Once upon a time, in a land far, far away, there was a magical kingdom called Everia. In Everia, there lived a brave and noble knight named Sir Val"`
  - **Integrity:** `HEAP: peak_live=14,838,715 B peak_blk=16,326,240 B`, `RECLAIM: base=3,291,019 after1=3,291,019 after2=3,291,019 free_blks=1 ok=true`, `SMP TOKEN PARITY (32/32): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.
- **Executed Touch Stage A (`--features touch-probe`, commit `c540054`) on physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`):**
  - Enabled `gcc_blsp1_ahb_clk` + `gcc_blsp1_qup4_spi_apps_clk` (`4.8 MHz` from `19.2 MHz` XO, `GCC post: ahb=0x2000c220 spi=0x00000001 cmd=0x00000000 cfg=0x7`), configured `TLMM NORTH` `GPIO 12..15` (`blsp_spi4`, `0x84`), `GPIO 66` (`ts_reset`, `0x2c3`), and `GPIO 67` (`ts_irq`, `0xc3`), and brought up `BLSP1 QUP4 SPI` (`0x0c17_8000`, `ver=0x20070000 st=0x1c op=0xc0 qe=0x0 se=0x0`, Mode 1, MSB-aligned 8-bit `QUP_OUTPUT_FIFO`).
  - Verified live FocalTech FT8719 ROM bootloader response with CRC-16 Kermit: **`FT8719 BOOT ID: 0x87 0x19 (known_ft8719=true)`**, **`FT8719 SPI TOUCH PROBE PASS`**, plus full labeled QWERTY keyboard UI preview rendered on the `1080×2340` continuous-splash display.
- **Executed Touch Stage B (`--features touch-probe` + runtime FT8719 PRAM initrd, commit `fe1c185`) on physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`):**
  - Uploaded user-supplied FT8719 PRAM firmware (supplied strictly via gitignored ABL `--ramdisk`, never stored in git) over bare-metal `BLSP1 QUP4 SPI4` (`0xAE`/`0xCC`/`0xCE`/`0xCD`/`0x08` + hardware ECC check), started touch firmware, and verified live 90-byte capacitive touch packet polling driving the on-screen QWERTY/`123` keyboard.
- **Executed Touch Stage C — Standalone Bare-Metal AI Pocket Chat (`--features ai-chat`, commits `b46f0ae`, `218a71c`, `00def5b`) on physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`):**
  - Verified working on physical Nokia 7.2 silicon with **0% Android and 0% Linux**: maps all 12 verified 4 KiB Device-nGnRnE MMIO pages (`SDHCI1` ×2, `GCC` ×3, `TLMM NORTH` ×6, `SPI4 QUP` ×1) in 3 L2 slots while keeping TrustZone/Hyp/Modem/ADSP/CDSP/WLAN carveouts unmapped.
  - Eliminated Stage B redraw flicker via surgical dirty-key (`redraw_single_key`) + revision-tracked dirty-bar (`redraw_input_box`) updates + `TouchDebouncer` (`3`-poll release confirmation) + `dmb sy; dsb sy` Normal-NC barrier; rounded QWERTY + `123`/`ABC` + `DEL` + `SPACE` + `?` + `.` + `CLR` + `SEND` keyboard below the `104 px` notch margin with live `Utf8Stream` token streaming.
  - **Verified `SmolLM2-360M-Instruct-Q4_0.gguf` (`219.09 MiB`):** **`11.5 tok/s`** live streaming touch chat on 8 cores (`eMMC 3,540 ms @ 61.8 MiB/s`).
  - **Upgraded & verified `SmolLM2-1.7B-Instruct-Q4_0.gguf` (`947.83 MiB`, `993,874,912 B`, `24L`, `dim=2048`):**
    - Raised `MAX_MODEL_PAYLOAD_BYTES` & `scripts/pack-emmc-model.sh` cap to `2560 MiB` (with 4096-byte trailing-zero padding for clean `fastboot` sparse flashing on `>512 MiB` models), raised `LARGE_MODEL_HEAP_BYTES` to `256 MiB` (`0x1_0000_0000..0x1_1000_0000`), placed stacks at `0x1_1000_0000` and model buffer at `0x1_1800_0000`, enabled `KvType::F16` (`72 MiB` at `context_len=384`, `192 MiB` session budget).
    - Split `layer_has_k` vs `head_has_k` in `vendor/baremetal-llm-core/crates/inference-core/src/lib.rs` so `Arch::Llama` supports `Q4_0`/`Q4_1` (`Q8_0`) trunk layers paired with a `Q6_K` (`Q8_K`) tied embedding/output head (verified `16/16` exact `F16`/`F32` KV host parity on ChatML `"What is the capital of France?"` → `"The capital of France is Paris."` + `<|im_end|>`).
    - **Verified on physical Nokia 7.2 silicon:** `EMMC LOAD PASS: 56.8 MiB/s (16,681 ms), CRC32=OK`, **`2.4 tok/s`** live streaming touch chat across all 8 cores!

## Active work

- Multi-turn conversation history within bounded context, optional `Qwen3.5` bare-metal touch chat testing, and further baseline-NEON (`Q4_0`/`Q6_K`) matvec optimization.

## Test and validation results

- `git diff --check`: recheck after this session's edits.
- Rust 1.94.0 installation and target verification: **passed**.
- `cargo test --locked -p model-format -p tokenizer -p backend-scalar`: **passed**, 87 passed and 2 ignored.
- `cargo test --locked -p inference-core synthetic_model_loads_and_runs`: **passed**, 1 passed; the synthetic model ran through scalar prefill/decode.
- `cargo test --locked --workspace`: **completed successfully**, no reported failures; upstream-ignored tests were not run.
- Focused upstream `cargo clippy --locked --all-targets -p model-format -p tokenizer -p backend-scalar -p inference-core -- -D warnings`: **passed**.
- Freestanding kernel `cargo clippy --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none -- -D warnings`: **passed**.
- `cargo +1.94.0 test --manifest-path crates/arm64-boot-contract/Cargo.toml --offline`: **passed**, 11 tests.
- `cargo +1.94.0 test --manifest-path crates/fdt-memory-map/Cargo.toml --offline`: **passed**, 7 tests.
- `cargo +1.94.0 test --manifest-path crates/arm64-feature-policy/Cargo.toml --offline`: **passed**, 5 tests.
- `bash scripts/validate-portable-crates.sh`: **passed**; workspace formatting, 23 host unit tests, Clippy with warnings denied, and AArch64 cross-check all completed successfully.
- `cargo +1.94.0 test --workspace --offline`: **passed after runtime changes**, 34 unit tests (11 boot contract, 5 feature policy, 13 FDT parser, 5 portable runtime), zero failures.
- `cargo +1.94.0 test --workspace --offline`: **passed after the unrelated-node FDT fix**, 35 unit tests (11 boot contract, 5 feature policy, 14 FDT parser, 5 portable runtime), zero failures.
- Pinned upstream synthetic host inference `synthetic_model_loads_and_runs`: **passed**, including GGUF load, scalar prefill/decode, reset determinism, and budget rejection. The tokenizer lookup/decode assertion in `synthetic_graph_op_counters_match_logical_model`: **passed**.
- `bash scripts/qemu-memory-smoke.sh`: **passed**. Actual QEMU `virt` boot consumed its live FDT, planned memory, initialized a 64 MiB bounded heap, loaded the deterministic GGUF/tokenizer, ran scalar prefill/decode, and printed `synthetic inference prompt=[1,2] generated=2 decoded="t2"` and the pass marker. Timeout status 124 is expected because the kernel parks in WFE.
- `cargo +1.94.0 build --workspace --release --locked --offline`: **passed**.
- `cargo +1.94.0 build --workspace --release --target aarch64-unknown-none --locked --offline`: **passed** for the three library crates.
- `bash -n scripts/validate-portable-crates.sh`: **passed**.
- `cargo check --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none`: **passed**.
- `cargo fmt --all -- --check`: **passed**.
- QEMU model-free self-test: **passed** with networking disabled, exit 0 and `BMLLM: SELFTEST PASS`. The upstream wrapper fails until `ipxe-qemu` supplies `efi-virtio.rom`.
- `bash scripts/validate-portable-crates.sh` (2026-12-31): **passed (exit 0)** across all checks:
  - `cargo +1.94.0 fmt --all -- --check`: **passed**.
  - `cargo +1.94.0 test --workspace --locked --offline`: **passed**, 48 unit/integration tests (`arm64-boot-contract`: 11, `arm64-feature-policy`: 6, `bmllm_qemu_memory_kernel` heap/mmu unit tests: 5, `host_fixture`: 2, `fdt-memory-map`: 14, `portable-runtime`: 10), zero failures.
  - `cargo +1.94.0 clippy --workspace --all-targets --locked --offline -- -D warnings` and `cargo +1.94.0 check --workspace --target aarch64-unknown-none --locked --offline`: **passed**.
  - Vendored core (`model-format`, `tokenizer`, `backend-scalar`, `inference-core` synthetic): **passed** (87 + 2 passed, 2 ignored).
  - `qemu/kernel` bare-metal Clippy (`aarch64-unknown-none`, `--features baremetal`, `-D warnings`): **passed**.
  - `bash scripts/qemu-memory-smoke.sh` (QEMU `virt`, `-cpu cortex-a57`, `-m 256M`, emulator-only): **passed**. Measured emulator metrics:
    - EL1 MMU + I/D-cache: `el=1`, `sctlr=0xc5183d`, `mair=0xff00`, `tcr=0x400803519`, `mapped_2m_blocks=128` (`MMU CACHE ENABLE PASS`).
    - CPU ID & policy: `pfr0=0x1000022`, `isar0=0x11120`, `isar1=0x0` → `neon=true`, `fp16=dotprod=i8mm=sve=false` → `selected-backend=aarch64-neon` (`CPU FEATURE DECODE PASS`, `BACKEND SELECTION PASS`).
    - Multi-step Scalar-vs-NEON parity (prefill + 4 decode steps): `prefill_max_diff=3.576279e-7`, `decode_max_diff=9.536743e-7`, `tokens=[2, 2, 2, 2, 2]`, `decoded="t2t2t2t2t2"` (`SCALAR VS NEON MULTISTEP PARITY PASS`, `SCALAR VS NEON PARITY PASS`).
    - Generic timer (`CNTFRQ_EL0=62,500,000 Hz`): `scalar_prefill_us=16570` (`1,035,678` ticks), `scalar_decode_us=1473` (`92,102` ticks), `neon_prefill_us=5950` (`371,930` ticks), `neon_decode_us=1554` (`97,140` ticks) (`TIMER BENCHMARK PASS`).
    - Reclaiming heap (`64 MiB` arena): `baseline_live=11,184`, `s1_peak_live=53,576`, `s2_peak_live=53,576`, `s1_peak_block=57,520`, `s2_peak_block=57,520`, `after_s1_live=11,184`, `after_s2_live=11,184`, `free_bytes=67,095,840`, `free_blocks=1`, `allocs=1,139`, `deallocs=1,069` (`HEAP RECLAMATION ZERO-LEAK PASS`, `bounded heap exhaustion check=PASS`, `BMLLM QEMU MEMORY CONTRACT PASS`).
- **QEMU `virt` real open-weight LLM inference (2026-12-31, emulator-only, EL1 MMU + I/D-caches ON, zero-copy `-initrd`):**
  - **`models/stories260K.gguf`** (`1,185,376` bytes, `F32`, SHA-256 `047bf46455a544931cff6fef14d7910154c56afbc23ab1c5e56a72e69912c04b`):
    - Host parity vs. `stories260K-f32.json`: **64/64 exact tokens**.
    - QEMU (`-m 256M`, `mapped_2m_blocks=128`, `64 MiB` heap): 24/24 exact tokens (`Once upon a time, there was a little girl named Lily. She loved to play outside in the p`), Scalar-vs-NEON `prefill_max_diff=1.053512e-5`, `decode_max_diff=1.859665e-5`, NEON **`249.44 tok/s`** decode vs. Scalar `126.90 tok/s` (**1.97×**), peak live `310,945 B`, reclaimed to `33,313 B` (`free_blocks=1`).
  - **`models/stories15M-q4_0.gguf`** (`19,077,344` bytes, `Q4_0`, SHA-256 `6151b1929d7f5aa3385d9ddef3393e55587c0a55de661562322bc51dfda93a04`):
    - Host parity vs. `stories15M-q4_0.json`: **64/64 exact tokens**.
    - QEMU (`-m 256M`, `mapped_2m_blocks=128`, `64 MiB` heap): 24/24 exact tokens (`Once upon a time, there was a little girl named Lily. She loved to play outside and explore the world around her. One day`), Scalar-vs-NEON **bit-exact `0.000000e0`** prefill & decode diff, NEON **`15.00 tok/s`** decode (`33.30 tok/s` prefill) vs. Scalar `6.17 tok/s` (**2.43×**), peak live `8,835,999 B`, reclaimed to `1,294,495 B` (`free_blocks=1`).
  - **`models/SmolLM2-135M-Instruct-Q4_0.gguf`** (`91,893,088` bytes, `Q4_0`, SHA-256 `bcc3af2849ad6095af57e9b5cd43775256efdc66e306acb529172f92d0c04b03`):
    - Host check: exact **10/10** GPT-2 BPE (`pre="smollm"`) tokenizer match vs. `smollm2-135m-q4_0.json` and 16/16 deterministic repeatability across sessions (note: checked-in `smollm2-135m-q4_0.json` is base SmolLM2-135M, so Instruct diverges after 6 shared tokens as expected).
    - QEMU (`-m 512M`, `mapped_2m_blocks=256`, FDT-scaled `154,664,960 B` heap): 16/16 exact Scalar-vs-NEON tokens (`Once upon a time, I was a young man, a young man with a passion for the outdoors`), `prefill_max_diff=4.950595e-1`, `decode_max_diff=8.382468e-1`, NEON **`1.77 tok/s`** decode (`2.44 tok/s` prefill) vs. Scalar `0.76 tok/s` (**2.33×**), peak live `13,228,011 B` (`14,716,640 B` block), reclaimed cleanly to `3,179,467 B` (`free_blocks=1`, `allocs=50,142`, `deallocs=875`).
- **Physical Nokia 7.2 (`DDV_sprout`) first bare-metal Rust execution (2026-12-31, RAM-only `fastboot boot`):** **PASSED** (`platform/nokia-probe` rendered full-color `Xrgb8888` `stride=4320` report onto `splash_region@9d400000` and parked cleanly in `wfe`; untouched Android recovered cleanly on power reset).
- **Physical Nokia 7.2 (`DDV_sprout`, SDM660) bare-metal LLM inference (`platform/nokia-llm` + `stories15M-q4_0.gguf`, 2026-12-31, RAM-only `fastboot boot`):** **PASSED** on first try:
  - Boot & MMU: `IMG base=0x8008_0000 relocs=1585`, `ENTRY EL=1 SCTLR=0xc00800`, `FDT=410,128 B` (`ram_banks=2`, `static_res=9`, `cma_pools=5`), `MIDR=0x51af8014` → `aarch64-neon`, `MMU+CACHE ON: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`.
  - Memory & model: `HEAP base=0x1_0000_0000 size=64 MiB` (Bank 1, `bounds=PASS`), `INITRD base=0x8340_0000 size=19,077,344 B` (zero-copy GGUF), `vocab=32000 layers=6 dim=288 load=54,111 us`.
  - Performance (`CNTFRQ=19,200,000 Hz`, single-core `aarch64-neon`): **prefill `152.42 tok/s`** (`6.5 ms/tok`, 5 tok in `32,802 us`), **decode `51.83 tok/s`** (`19.2 ms/tok`, 63 tok in `1,215,323 us`, **3.46× faster** than QEMU `virt` software emulation).
  - Integrity: 64 exact tokens rendered live on screen, `peak_live=3,592,143 B`, `peak_blk=4,539,232 B`, `RECLAIM: base=1,294,495 after1=1,294,495 after2=1,294,495 free_blks=1 ok=true`, `DETERMINISM (8/8): PASS`, `NOKIA 7.2 BARE-METAL LLM PASS`.
- **Physical Nokia 7.2 (`DDV_sprout`, SDM660) 8-core PSCI 1.0 SMP bare-metal LLM inference (`platform/nokia-llm` + `stories15M-q4_0.gguf`, 2026-12-31, booted directly from `boot_b`):** **PASSED**:
  - `IMG base=0x8008_0000 size=0x145000 relocs=1535`, `MMU+CACHE sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`, `HEAP base=0x1_0000_0000 size=64 MiB stacks=0x1_0400_0000 (Bank 1)`.
  - **`PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`**, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`, `INITRD 0x8340_0000..0x8463_18e0 (19,077,344 B)`, `MODEL load=54,030 us`, `CNTFRQ=19,200,000 Hz`.
  - Benchmark (`64 tokens`, `match=OK` across all 3 configs): `1x Silver (1c)` prefill `153.12` / decode `51.31 tok/s`; `Gold+Silver (5c)` prefill `249.68` (`1.63×`) / decode `50.98 tok/s`; `ALL cores (8c)` prefill **`280.00 tok/s` (`1.83×`)** / decode `50.97 tok/s`.
  - `HEAP peak_live=3,591,503 B peak_blk=4,538,496 B`, `RECLAIM: base=1,294,495 after1=1,294,495 after2=1,294,495 free_blks=1 ok=true`, `SMP TOKEN PARITY (64/64): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.
- **Physical Nokia 7.2 (`DDV_sprout`, SDM660) optimized 4-way 8-core SMP benchmark (`baa66df`, parallel `run_chunked`/`run_chunked_bytes` + hybrid spin-before-`wfe`, 2026-12-31, `boot_b`):** **PASSED** — `1x Silver (1c)`: `pf=153.30 / dec=51.43 tok/s (1.00×)`; `1x Gold (1c)`: `pf=140.50 / dec=57.60 tok/s (1.11×)`; `4x Gold L2 (4c)`: `pf=463.13 / dec=181.38 tok/s (3.52×)`; `ALL cores (8c)`: **`pf=801.15 (5.23×) / dec=278.90 tok/s (5.42×)`**; `64/64 SMP TOKEN PARITY: PASS`; `RECLAIM: 1,294,495 → 1,294,495 → 1,294,495 (free_blks=1, ok=true)`.

## Nokia 7.2 Hardware-Gate Checklist (ALL 5 GATES CLOSED — 2026-12-31)

Every gate required before `platform/nokia-llm` is now closed with verified evidence from physical Nokia 7.2 silicon and the handset's own Android 9 `boot.img`:

- [x] **Gate 1 — SoC identity (SDM636 vs. SDM660):** **VERIFIED physical SDM660** via `/sys/devices/soc0` (`soc_id=317`, `machine=SDM660`, `raw_id=140`, SMEM `Sdm660LA`/ADSP/CDSP/MPSS), `Adreno512v1` (647 MHz), and live bare-metal `MIDR_EL1=0x51af8014` (`imp=0x51 part=0x801 r10p4`), `PFR0=0x01002222`, `ISAR0=0x11120`, `ISAR1=0x0` (`neon=1`, `fp16=dotprod=i8mm=sve=0` → `aarch64-neon`).
- [x] **Gate 2 — Live FDT `/memreserve/` & `/reserved-memory`:** **VERIFIED live from ABL `x0=0x83200000` (`totalsize=410,052 B`):** `RAM[0]=0x8000_0000..0x1_0000_0000` (2048 MiB), `RAM[1]=0x1_0000_0000..0x1_fd8c_0000` (4056 MiB), `/memreserve/ count=0`, `static /reserved-memory=9` (`0x8560_0000..0x9f80_0000`), `shared-dma-pool(reusable)=5` (172 MiB), `other unresolved dynamic=0`. Upper Bank 1 (`>= 0x1_0000_0000`) is completely free of DT reservations.
- [x] **Gate 3 — Bootloader entry contract (EL / MMU / caches / registers / load address):** **VERIFIED live on silicon:** `CurrentEL=1 (raw=0x4)`, `M=0 C=0 I=0`, `SCTLR_EL1=0x0000000000c00800`, `MAIR_EL1=0x00000000ffbb4400`, `TCR_EL1=0x000000018080351f`, `x0=0x83200000`, `x1=x2=x3=0`, PIE `Image` loaded at `0x8008_0000` (`relocs=54`), clean hard-reset rollback to untouched Android confirmed.
- [x] **Gate 4 — Boot image format & ABL packaging contract:** **VERIFIED from Nokia 7.2 Android 9 `boot.img` & live `fastboot boot`:** Android boot header v1, `page_size=4096`, `kernel_addr=0x00008000`, `ramdisk_addr=0x01000000`, `second_addr=0x00f00000`, `tags_addr=0x00000100` (`--base 0x00000000`), `os_version=9.0.0`, `patch=2019-12`, payload `Image.gz-dtb` (gzipped AArch64 `Image` + concatenated appended DTBs).
- [x] **Gate 5 — Verified physical console / output route:** **VERIFIED live on screen:** continuous-splash linear framebuffer at `0x9d40_0000` (`splash_region@9d400000`, 35 MiB), `1080×2340`, `Xrgb8888` (32 bpp), tight `stride = 4320` bytes/row (pure RED/GREEN/BLUE/WHITE calibration bars and crisp `scale=2` text).

## Technical decisions

- Treat SDM660 as the leading hypothesis, not verified silicon identity. The current live DT has contradictory root and pinctrl compatible strings.
- Keep all handset access read-only. Do not use the upstream Alioth platform code as a Nokia hardware description: it targets a POCO F3 / SM8250 board.
- Prefer a separate Nokia platform layer and reuse only hardware-independent inference crates after the target contract is validated.
- Keep the upstream implementation as an external reference; it is Apache-2.0 and includes third-party notices. Preserve its license and notices if any code is later copied.

## Known issues and blockers

- No exact handset SKU or conclusive physical SoC identification. Live root and MSM selector fields align with different SDM636/SDM660 source files.
- No local candidate `.dtb`, `.dts`, or `.dtsi` files; prior candidate comparisons exist only as static records.
- `/sys/firmware/fdt` is root-only. Root is prohibited by current project policy, so the complete live FDT cannot be captured.
- Current fingerprint properties are mixed across Android 14 system, Android 11 system/product fingerprint, and Android 10 vendor/boot/ODM fingerprints.
- Exact running-kernel source commit and matching DTB are unknown. The Longcheer source candidate matches the release number but predates the running 2024 build and has no matching `black_caps+` or binary hash.
- The host currently reports Rust 1.94.0, `gcc`, and QEMU installed. The stock QEMU smoke wrapper needs the missing `ipxe-qemu` ROM package; its sudo install request could not obtain an interactive password. The model-free direct QEMU command passed.
- The upstream `rust-toolchain.toml` tracks floating `stable`, while the workspace requires Rust 1.94; use an explicit 1.94.0 selection for reproducible validation rather than silently following a newer stable release.
- No Nokia boot or recovery experiment is authorized; Fastboot/reboot/flash operations are out of scope.

## Next actions

1. Validate QEMU inference repeatability, heap exhaustion behavior, and fixture reproducibility; then add host-side fixture-based end-to-end tests.
2. Implement Android-hosted diagnostics separately from bare-metal; do not install anything on the phone.
3. Keep the Nokia adapter blocked until bootloader entry, exact kernel/DT provenance, complete reservation ownership, and memory mapping are evidenced.
4. Continue public-source research for the September 2024 Lineage build manifest and exact kernel commit without fetching firmware packages.
