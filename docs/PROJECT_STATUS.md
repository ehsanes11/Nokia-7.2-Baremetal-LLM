# Project status

**Current phase:** Phase 0 evidence closure (hardware-gated); Phase 2–3 portable runtime + QEMU `virt` real open-weight LLM inference (`stories260K`, `stories15M-q4_0`, `SmolLM2-135M-Instruct-Q4_0`) validated with EL1 MMU/caches, NEON parity, timer telemetry, and zero-leak reclamation

**Verified milestones:** Phase 1 reference analysis and host baseline complete; Phase 2 portable architecture + GGUF compatibility matrix complete; all portable `no_std` crates, QEMU `virt` EL1 synthetic smoke, and 3 real open-weight GGUF models (`stories260K`, `stories15M-q4_0`, `SmolLM2-135M-Instruct-Q4_0`) validated on host and bare-metal QEMU `virt` (emulator-only)

**Last updated:** 2026-12-31

## Completed work

- Located the private project checkout at `/home/tala/Nokia-7.2-Baremetal-LLM-repo`; branch `main`, remote `origin` is the requested GitHub repository.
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

## Active work

- Resolve the live SDM636 root compatible versus SDM660 Android platform, `qcom,msm-id`, and SDM660 pinctrl compatible.
- Establish the exact source/build provenance of the running `4.4.205-black_caps+` kernel and the selected live DTB.
- Define testable boot-handoff and memory-region contracts from the pinned upstream and trusted public sources, without inventing Nokia address values.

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
- No inference or bare-metal execution has been demonstrated on the physical Nokia 7.2.

## Nokia 7.2 Hardware-Gate Checklist (Required Before `platform-nokia`)

Do not implement `platform-nokia`, invent register addresses, or attempt a device boot until every open item below is closed with verified evidence:

- [x] **SoC identity (SDM636 vs. SDM660):** **VERIFIED physical SDM660** via `/sys/devices/soc0` (`soc_id=317`, `machine=SDM660`, `raw_id=140`, SMEM `Sdm660LA`/ADSP/CDSP/MPSS firmware) and `/sys/class/kgsl/kgsl-3d0/gpu_model=Adreno512v1` (647 MHz). The live DT root string `qcom,sdm636-mtp` is a running-kernel DTB labeling artifact paired with `qcom,msm-id=<0x13d 0>`.
- [ ] **Raw `/sys/firmware/fdt` `/memreserve/` & `/proc/iomem`:** Complete 14-node `/reserved-memory` tree is now verified (9 static `0x8560_0000..0x9f80_0000` + 5 dynamic `shared-dma-pool`/`reusable` pools `< 4 GiB`; upper bank `0x1_0000_0000..0x1_fd8c_0000` has zero DT reservations). However, `/sys/firmware/fdt` (`0400`) and `/proc/iomem` remain inaccessible at uid 2000, so any ABL-injected `/memreserve/` entries must be parsed live from `x0` at boot.
- [ ] **Bootloader entry contract (EL / MMU / caches / registers / image format):** Verify exact Nokia ABL handoff for custom RAM-only `fastboot boot` (accepted Android boot image header version, kernel/DTB load addresses, entry EL1 vs. EL2, MMU/cache state, `x0–x3` contract, and non-destructive recovery path). `/dev/block/by-name/boot_b` is mode `0600`.
- [ ] **Verified physical console / output route (partially closed):** Continuous-splash linear framebuffer at `splash_region@9d400000` (`0x9d40_0000`, 35 MiB, `phandle=0x0268`, MIPI DSI video-mode `1080×2340` Tianma FT8719 panel) is verified as the strongest candidate (UART is suspended/unconfirmed; `CONFIG_PSTORE` is unset). Still need exact ABL-stage pixel format (`RGB888` vs. 32-bit `XRGB8888`/`ABGR8888`) and stride at handoff.
- [ ] **Exact `4.4.205-black_caps+` kernel & booted DTB provenance:** `chosen/bootargs` verified (`androidboot.skuid=600WW`, `boardid=1`, `slot_suffix=_b`, `dtbo_idx=0`, `panelhwid=101`), but exact running-kernel source commit remains unknown (non-blocking for a custom Rust bare-metal kernel once the ABL boot contract above is verified).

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
