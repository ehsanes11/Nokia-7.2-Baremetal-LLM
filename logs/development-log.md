# Development log

## 2026-12-29 — initial autonomous engineering session

### Investigated

- Verified the local repository path, `main` branch, origin URL and existing local changes. Preserved all existing work.
- Read the project documentation and inspected local files. No Nokia DTB/DTS source files are present.
- Cloned the public upstream reference to `/tmp/baremetal.llm-upstream` at `16e472e92fab852ebe6f63e9db72990e352784dc` for read-only inspection.
- Inspected workspace manifests, architecture/model/backend/kernel documentation, license notices and key entry points.
- Verified the Nokia kernel candidate repository, exact cited commit, 4.4.205 Makefile version and matching HSUART compatible through read-only GitHub API calls.
- Read ARM CPU feature lines from `/proc/cpuinfo`; NEON/ASIMD is advertised on all eight cores, dot-product is not advertised.

### Implemented

- Added Phase 0 hardware compatibility and kernel/DT provenance reports.
- Added upstream architecture analysis and an evidence-gated porting plan.
- Added project status and known limitations documentation.

### Tests and validation

- `git diff --check`: passed for tracked changes. New untracked Markdown files were checked separately for trailing whitespace; intentional hard-break whitespace was removed.
- Rust tests, builds, QEMU, AArch64 cross-compilation: not run; host lacks Rust and QEMU tools. No packages installed.
- Phone commands were read-only ADB shell property/CPU reads. No root, reboot, Fastboot, or device writes.

### Remaining

- Resolve the SDM636/SDM660 and build fingerprint inconsistencies.
- Obtain trusted exact kernel/DT provenance and finish Phase 0 exit evidence.
- Complete the host/QEMU baseline after toolchain setup and required host prerequisites are available.

## 2026-12-29 — Phase 1 host validation planning

### Investigated

- Reconfirmed the pinned upstream worktree at `16e472e92fab852ebe6f63e9db72990e352784dc`; it is the 91 MiB reference checkout under `/tmp/baremetal.llm-upstream`.
- Read the upstream toolchain files, root and kernel manifests/lockfiles, CI QEMU job, model inventory, synthetic inference test, and QEMU scripts.
- Verified the workspace declares Rust 1.94, edition 2021, while `rust-toolchain.toml` follows floating `stable` and requests `rustfmt`, `clippy`, `llvm-tools`, `aarch64-unknown-none`, and `aarch64-linux-android`.
- Found `synthetic_model_loads_and_runs` in `inference-core`: it builds synthetic GGUF bytes in memory, loads a model, and performs scalar prefill/decode without external weights.
- Found `tools/qemu-smoke.sh`, which boots the default kernel on QEMU and checks `BMLLM: SELFTEST PASS` without fetching a model. `tools/qemu-infer.sh` runs `tools/models/fetch.sh` if its GGUF is absent, so it was excluded.
- Rechecked host inventory: x86_64 Ubuntu 24.04.5, 8 logical CPUs, 15 GiB RAM (about 14 GiB available), 80 GiB free disk. Rust/Cargo/rustup, QEMU, Clang, GCC, Make, CMake, dtc, and pkg-config are absent from PATH.

### Implemented

- Added `docs/phase-1-host-validation-plan.md` with exact proposed toolchain/test commands, target requirements, model-download boundary, disk budget, and execution blockers.
- Updated `docs/PROJECT_STATUS.md` to reflect Phase 1 planning and the unexecuted baseline.

### Tests and validation

- No package was installed. No Cargo build/test or QEMU run was attempted because the required tools are absent and installation is deferred.
- `git diff --check`: passed (no whitespace errors). No build/test pass is claimed.

### Next

- Install the approved QEMU package and the evidenced `gcc` host linker from an interactive privileged session, then rerun blocked commands. Preserve no-model-download and read-only-phone constraints.

## 2026-12-29 — approved host toolchain setup and validation attempt

### Host preflight

- `cat /etc/os-release`: Ubuntu 24.04.5 LTS (Noble Numbat).
- `df -h "$HOME"`: 98 GiB total, 13 GiB used, 80 GiB available.
- `free -h`: 15 GiB RAM; about 14 GiB available; 4 GiB swap unused.
- `git status --short --branch`: `main...origin/main` with pre-existing modifications/untracked documentation. All were preserved.

### Commands and outcomes

- `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none` — exit 0; rustup installed. Bootstrap warned that host `cc` is missing.
- `source ~/.cargo/env && rustup toolchain install 1.94.0 --profile minimal --component rustfmt --component clippy --component llvm-tools --target aarch64-unknown-none` — exit 0; rustc 1.94.0 (4a4ef493e, 2026-03-02) installed.
- `source ~/.cargo/env && rustc +1.94.0 -Vv && cargo +1.94.0 -V && rustup +1.94.0 component list --installed && rustup +1.94.0 target list --installed` — exit 0; verified rustc/cargo 1.94.0, rustfmt, clippy, llvm-tools, and `aarch64-unknown-none`.
- `sudo apt-get update && sudo apt-get install -y --no-install-recommends qemu-system-arm` — exit 1 before apt ran: `sudo: a terminal is required to read the password` / `sudo: a password is required`. QEMU remains uninstalled.
- `source ~/.cargo/env && cargo +1.94.0 test --locked -p model-format -p tokenizer -p backend-scalar` — sandbox attempt failed to resolve crates.io; approved network retry fetched crates but exited 101 with `linker cc not found` while linking backend-scalar/model-format test binaries.
- `source ~/.cargo/env && cargo +1.94.0 check --locked --tests -p model-format -p tokenizer -p backend-scalar` — exit 0; test targets type-checked, but tests were not executed.
- `source ~/.cargo/env && cargo +1.94.0 test --locked -p inference-core synthetic_model_loads_and_runs` — exit 101; Cargo could not link test binaries due `linker cc not found`. Synthetic inference was not executed.
- `source ~/.cargo/env && cargo +1.94.0 check --locked --tests -p inference-core` — exit 0; test code type-checked, no test execution.
- `source ~/.cargo/env && cargo +1.94.0 check --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none` — sandbox attempt failed to resolve static.crates.io; approved network retry fetched locked crates but exited 101 because the `generic-array` build script could not find/link `cc`.
- `tools/qemu-smoke.sh` — exit 2: `qemu-smoke: qemu-system-aarch64 not found`.

### Result and next

Rust setup and compile-only checks passed. No unit tests, scalar inference, kernel check, or QEMU smoke passed. Actual errors establish that a host C linker is required for requested test/kernel commands; `gcc` is the smallest identified package candidate. The approved QEMU installation is pending because the command runner cannot provide the interactive sudo password. No model weights were fetched and no phone/ADB command was used. The detailed results are also in `docs/phase-1-host-validation-plan.md` and the project status is updated.

## 2026-12-29 — resumed Phase 1 and Phase 2 design

### Host validation

- At session start, read `docs/PROJECT_STATUS.md` and this log, then verified repository state. The previous project changes remained present.
- A later host check found `/usr/bin/cc`, `/usr/bin/qemu-system-aarch64`, installed `gcc` 4:13.2.0-7ubuntu1, and `qemu-system-arm` 1:8.2.2+ds-0ubuntu1.20. The current session did not install these packages; provenance is unknown.
- `source ~/.cargo/env && cargo +1.94.0 test --locked -p model-format -p tokenizer -p backend-scalar` completed successfully: model-format 51 passed/1 ignored, tokenizer 25 passed, scalar 11 passed/1 ignored.
- `source ~/.cargo/env && cargo +1.94.0 test --locked -p inference-core synthetic_model_loads_and_runs` passed 1 synthetic Qwen3.5 scalar inference test; 120 library tests were filtered.
- `source ~/.cargo/env && cargo +1.94.0 check --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none` passed in 10.40 seconds.
- `source ~/.cargo/env && RUSTUP_TOOLCHAIN=1.94.0 tools/qemu-smoke.sh` built the image then failed because `efi-virtio.rom` was unavailable.
- `timeout 60 qemu-system-aarch64 -M virt,gic-version=3 -cpu cortex-a76 -smp 4 -m 2G -nographic -net none -kernel kernel/target/aarch64-unknown-none/release/bmllm-kernel.img` exited 0 and printed `BMLLM: SELFTEST PASS`. This is QEMU virt evidence only.
- `source ~/.cargo/env && cargo +1.94.0 test --locked --workspace` completed without reported failures. It ran extensive synthetic and fault-injection tests. Model-dependent, measurement-only, and internet-dependent tests marked ignored by upstream remained ignored.
- `source ~/.cargo/env && cargo +1.94.0 fmt --all -- --check` completed with no formatting differences.
- `sudo apt-get install -y --no-install-recommends ipxe-qemu` failed before apt ran because sudo required an interactive password. The direct no-network QEMU smoke passed, so this package is only needed for the unmodified upstream wrapper's default network setup.
- No model weights were downloaded. No ADB or phone command was used.

### Documentation and design

- Updated `docs/architecture-analysis.md` with actual baseline outcomes and the Phase 1 conclusion.
- Updated `docs/porting-plan.md` to distinguish completed host/emulator work from Nokia evidence.
- Added `docs/system-architecture.md` with shared core, memory, backend dispatch, platform boundary, logging, and validation decisions. It contains no guessed Nokia addresses or initialization sequence.
- A read-only source review of pinned `crates/platform-api/src/lib.rs` and `platform/qemu-virt/src/lib.rs` confirmed the reusable `Clock`, `Console`, `WorkerPool`, topology/feature summary contracts. Memory-map parsing, exclusions, boot handoff, and heap backing are platform-specific rather than a shared trait; the architecture document now records that limitation.
- Public Nokia DDV `lineage-24.0` `BoardConfig.mk` selects `sdm660-common` and sets the bootloader board name to `sdm660`. Recorded as branch-specific static corroboration only; installed LineageOS 21 provenance and physical silicon remain unresolved.
- Focused `cargo clippy --locked --all-targets -p model-format -p tokenizer -p backend-scalar -p inference-core -- -D warnings` passed (exit 0).
- `cargo clippy --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none -- -D warnings` passed (exit 0).
- Corrected the Phase 1 plan's stale present-tense inventory: GCC/`cc` and QEMU were later observed and used; their installation provenance remains unknown.
- Final `git diff --check` passed; a separate scan of the updated untracked documents found no trailing whitespace. Worktree changes remain uncommitted.
- Updated `docs/PROJECT_STATUS.md`; Phase 0 hardware/source provenance remains the gate before a Nokia platform implementation.

### Current blocker

- The live Nokia evidence still conflicts on SDM636/SDM660 and does not establish the exact selected DTB or bare-metal boot/memory contract. QEMU pretrained-model inference is also unrun because model downloads remain disallowed. Do not claim physical or Nokia bare-metal execution.

## 2026-12-29 — Phase 0 source follow-up and portable contract milestone

### Session start and live identity

- Re-read `docs/PROJECT_STATUS.md` and `logs/development-log.md`, then checked the repository status. Existing tracked documentation modifications and untracked reports were preserved; no commit, push, or cleanup command was run.
- The first sandbox ADB query failed while binding local port 5037 (`could not install *smartsocket* listener: Operation not permitted`). Retried the same read-only query through host-context approval; it returned current properties without serial output. No phone state was changed.
- Fresh live values: Android 14 / SDK 34; Lineage `21.0-20240901-UNOFFICIAL-Daredevil`; incremental `eng.root.20240901.175103`; build ID `AP2A.240805.005`; display `lineage_Daredevil-userdebug 14 AP2A.240805.005 eng.root.20240901.175103`; kernel `4.4.205-black_caps+` dated 2024-09-01. Legacy Android 11 system and Android 10 vendor/boot/ODM fingerprint strings remain unexplained.
- Public Nokia-SDM660 build listing contains `lineage-21.0-20240901-UNOFFICIAL-Daredevil.zip`. The matching date/name supports the likely build identity but does not authenticate the installed artifact; no package was downloaded.

### Source provenance and SDM636/SDM660 comparison

- Read-only GitHub API inspection of `Nokia-SDM660/android_kernel_nokia_LC-SDM660` found branch `android-15.0-GCC` at `b3b44952020ec5b90fc126cb32346a60118739c0`, dated 2023-11-12. Its Makefile reports `VERSION=4`, `PATCHLEVEL=4`, `SUBLEVEL=205`.
- In that revision, `sdm636-mtp.dts` matches the live root model, compatible values, board selector, and PMIC tuples. `sdm636.dtsi` specifies MSM ID 345 / `0x159`; `sdm660.dtsi` specifies 317 / `0x13d`, matching the live MSM selector. `sdm660-mtp.dts` shares the board and PMIC selectors but has SDM660 root strings.
- This establishes that the live root fields and MSM selector align with different source-family descriptions. It does not prove this branch built the handset kernel or resolve silicon identity. The branch predates the 2024 image, and no matching `black_caps+` source/config/hash was found.
- Source, build identity, and evidence classifications are recorded in `docs/boot-contract.md`, `docs/phase-0-hardware-research.md`, `docs/phase-0-kernel-dtb-provenance.md`, and the appended live capture in `docs/phase-0-live-reconnaissance.md`.

### Implemented

- Added a root Cargo workspace and pinned `rust-toolchain.toml` for Rust 1.94.0, rustfmt, Clippy, llvm-tools, and `aarch64-unknown-none`.
- Added `crates/arm64-boot-contract`: validates generic AArch64 Image-style x0–x3 FDT handoff values and computes free intervals from sorted RAM banks, loaded image/FDT extents, and typed reservations. Unknown extents fail closed; calculation allocates nothing.
- Added `crates/fdt-memory-map`: bounded version-17 FDT parser for memory banks, FDT memreserve entries, static `/reserved-memory` entries, and unresolved dynamic reservations. It uses byte-slice reads only and does not dereference physical addresses.
- Added `crates/arm64-feature-policy`: pure ID-register field decoder and conservative NEON/scalar worker-pool policy. It performs no system-register reads and executes no SIMD.
- Added `scripts/validate-portable-crates.sh`; documented generic evidence and limits in `docs/boot-contract.md` and `docs/cpu-feature-policy.md`. Updated README, system architecture, Phase 0 records, and status.

### Tests and exact results

- `source ~/.cargo/env && cargo +1.94.0 test --workspace --offline` passed: 23 unit tests (11 boot contract, 7 FDT parser/integration, 5 feature policy), zero failures; doc-tests passed with zero tests.
- `bash scripts/validate-portable-crates.sh` passed. The script ran `cargo +1.94.0 fmt --all -- --check`, the locked/offline workspace tests, locked/offline workspace Clippy with `-D warnings`, and locked/offline workspace `cargo check --target aarch64-unknown-none`.
- `source ~/.cargo/env && cargo +1.94.0 build --workspace --release --locked --offline` passed (optimized host libraries).
- `source ~/.cargo/env && cargo +1.94.0 build --workspace --release --target aarch64-unknown-none --locked --offline` passed (optimized AArch64 bare-target libraries).
- `bash -n scripts/validate-portable-crates.sh` passed.
- During development the first FDT compile found missing test `std`, a fixture lifetime issue, and an inferred field type; these were corrected. Initial synthetic parser failures exposed incorrect test string-table offsets; the fixture was corrected. Clippy's modulo warning was fixed. One feature-policy test expected the wrong AdvSIMD value for a neighboring bit; the test input was corrected. All checks pass in the final consolidated run.
- No device FDT was read, no phone write or configuration change was attempted, and no model was downloaded. These host/synthetic results do not establish DDV boot compatibility or inference execution.

### Remaining blockers

- The public Longcheer source is only a candidate, not the exact installed kernel/DT source. A trusted September 2024 build manifest and exact kernel commit/config/hash remain unavailable.
- The live root model/compatible strings match SDM636 MTP source while the live MSM selector matches SDM660 source. Physical SoC and bootloader-selected DTB remain unknown.
- The generic FDT and memory contract code has no runtime adapter; full reservation ownership, mapping coverage, initial EL/cache/MMU state, and bootloader acceptance are not established for Nokia.
- The exact Lineage build artifact was not downloaded or signature/hash checked. Nokia execution and pretrained-model inference remain unverified.

## 2026-12-29 — adversarial FDT tests and portable memory runtime

### Implemented

- Reviewed the FDT parser and found it accepted bytes after `FDT_END` and properties after child nodes. Both malformed forms are now rejected.
- Added synthetic parser cases for truncated property payloads, strings offsets outside the strings block, trailing structure tokens, property ordering, RAM region capacity, and mixed two-cell address/one-cell size tuples.
- Added `crates/portable-runtime`. `MemoryPlan::from_fdt` parses an FDT, combines its reservations with a bounded caller-supplied reservation list, and invokes the fail-closed planner. `PhysicalRegionAllocator` implements bounded first-fit address allocation, checked power-of-two alignment, splitting, opaque handles, release, and adjacent-region coalescing.
- The allocator returns physical ranges only. It does not expose pointers, map memory, or implement `GlobalAlloc`; a platform mapping contract remains necessary before model allocations can use it.
- Added an end-to-end synthetic FDT test that derives free regions around kernel/FDT objects and a platform reservation, then allocates an aligned region.

### Validation

- `source ~/.cargo/env && cargo +1.94.0 test -p fdt-memory-map --offline`: an initial malformed test fixture used the wrong inherited size-cell width; after correction, 13 tests passed.
- `source ~/.cargo/env && cargo +1.94.0 test -p portable-runtime --offline`: passed 5 tests, including full-capacity release coalescing and parser-to-allocator integration.
- `source ~/.cargo/env && cargo +1.94.0 test --workspace --offline`: passed 34 unit tests across four crates, zero failures.
- `cargo +1.94.0 fmt --all` applied formatting. Full Clippy, AArch64 checks, QEMU integration, and inference integration remain pending after later implementation stages.

### Remaining

- The portable allocator still needs a target-owned pointer mapping and synchronization policy before it can back `alloc` on bare metal.
- No local kernel currently consumes the new runtime crate. QEMU `virt` bring-up is the next implementation stage; Nokia remains blocked by unresolved boot/DTB provenance and no proven mapping contract.
- The actual GGUF/tokenizer/transformer pipeline is not yet part of this workspace. Previously executed upstream synthetic inference tests are not evidence for this runtime or a QEMU inference target.

## 2026-12-31 — baseline cleanup, NEON parity, reclaiming heap, EL1 MMU/caches, timers, and portable orchestration

### Implemented

- Audited repository state, fixed non-interactive QEMU output stalling in `scripts/qemu-memory-smoke.sh` (`-display none -monitor none -serial stdio </dev/null`), deleted 3 orphaned per-crate `Cargo.lock` files, corrected UART `interrupt-map` transcription typos and `0xe1` phandle status, fixed `synthetic_qwen35.gguf` byte size (`20,096`), and refreshed `docs/known-limitations.md`. Created 3 local baseline commits (`233de25`, `5004c5a`, `b022bb0`).
- Added `common_features` to `crates/arm64-feature-policy`, probed EL1 `ID_AA64PFR0_EL1`/`ISAR0`/`ISAR1` in `qemu/kernel`, dispatched `backend-aarch64` (`aarch64-neon`), and verified Scalar-vs-NEON parity inside QEMU (`b4ff5f3`).
- Replaced the leak-only `BumpHeap` with `BoundedHeap` (address-sorted coalescing free-list `GlobalAlloc` with live/block/peak/conservation accounting), extended QEMU parity to prefill + 4 autoregressive decode steps (5 tokens), and verified deterministic peak and zero-leak reclamation across two consecutive bounded sessions (`e74b0f2`).
- Audited vendored `baremetal-llm-core` and added `docs/model-compatibility.md` detailing supported GGUF architectures, quantizations, tokenizer modes, memory sizing, and smallest open-weight candidate models without downloading weights (`7e0047f`).
- Implemented EL1 identity-mapped MMU (`L1[0]` Device-nGnRnE + FDT-driven `L2` 2 MiB Normal WB-WA Inner-Shareable blocks), I-cache/D-cache activation with barriers and TLB/I-cache invalidation (`qemu/kernel/src/mmu.rs`), and `CNTFRQ_EL0`/`CNTVCT_EL0` prefill/decode timing (`qemu/kernel/src/timer.rs`) on QEMU `virt` (`f65cdb5`).
- Extracted hardware-independent runtime helpers (`FeatureGate`, `SelectedBackend`, `run_bounded_session`, `verify_multistep_parity`, `TimingTelemetry`, `HeapTelemetry`, `verify_reclamation_cycle`, `RunTelemetry`) into `#![no_std]` / `#![forbid(unsafe_code)]` `crates/portable-runtime` with unit tests (`e738448`).
- Updated `docs/PROJECT_STATUS.md` (including the Nokia 7.2 hardware-gate checklist), `docs/qemu-memory-and-inference.md`, and this log.

### Validation

- `bash scripts/validate-portable-crates.sh`: **passed (exit 0)** at every milestone. Final suite: 48 workspace tests passed (0 failed), 89 vendored core tests passed (2 ignored), `rustfmt --check`, Clippy `-D warnings` (host + baremetal), `aarch64-unknown-none` check, and QEMU `virt` smoke (`MMU CACHE ENABLE PASS`, `CPU FEATURE DECODE PASS`, `BACKEND SELECTION PASS`, `SCALAR VS NEON MULTISTEP PARITY PASS`, `SCALAR VS NEON PARITY PASS`, `TIMER BENCHMARK PASS`, `HEAP RECLAMATION ZERO-LEAK PASS`, `bounded heap exhaustion check=PASS`, `BMLLM QEMU MEMORY CONTRACT PASS`).
- `git diff --check`: **passed**.
- No Nokia device commands were executed, no partitions were touched, no Nokia hardware addresses were fabricated, no external model files were downloaded, and no commits were pushed.

## 2026-12-31 — real open-weight GGUF inference on bare-metal QEMU `virt` (`stories260K`, `stories15M-q4_0`, `SmolLM2-135M-Instruct-Q4_0`)

### Implemented

- Pushed baseline commits through `bfd829c` to `origin/main` after confirming clean tree and `models/` gitignore rule.
- Added `/chosen/linux,initrd-{start,end}` parsing to `crates/fdt-memory-map` (with unit test), FDT-scaled bounded heap sizing (`MIN_HEAP_BYTES=64 MiB` up to `half of largest free extent`, capped at `256 MiB`) and zero-copy initrd inference mode to `qemu/kernel/src/main.rs`, `#[ignore]` host parity suite `qemu/kernel/tests/real_model_parity.rs`, and `scripts/qemu-real-model-smoke.sh` (auto-selecting `-m 512M` for models > 32 MiB while keeping `scripts/validate-portable-crates.sh` fast and offline).

### Downloaded Models (gitignored `models/`, user-approved)

- `models/stories260K.gguf` (`ggml-org/tiny-llamas`, `F32`): `1,185,376` bytes, SHA-256 `047bf46455a544931cff6fef14d7910154c56afbc23ab1c5e56a72e69912c04b`.
- `models/stories15M-q4_0.gguf` (`ggml-org/tiny-llamas`, `Q4_0`): `19,077,344` bytes, SHA-256 `6151b1929d7f5aa3385d9ddef3393e55587c0a55de661562322bc51dfda93a04`.
- `models/SmolLM2-135M-Instruct-Q4_0.gguf` (`bartowski/SmolLM2-135M-Instruct-GGUF`, `Q4_0`): `91,893,088` bytes, SHA-256 `bcc3af2849ad6095af57e9b5cd43775256efdc66e306acb529172f92d0c04b03`.

### Validation Results (Host + QEMU `virt`, emulator-only)

- `cargo +1.94.0 test --release -p bmllm-qemu-memory-kernel --test real_model_parity --locked --offline -- --ignored --nocapture`: **3 passed, 0 failed** (`stories260K`: 64/64 exact vs. `stories260K-f32.json`; `stories15M-q4_0`: 64/64 exact vs. `stories15M-q4_0.json`; `SmolLM2-135M-Instruct-Q4_0`: 10/10 exact tokenizer vs. `smollm2-135m-q4_0.json` + 16/16 deterministic repeatability across sessions, diverging after 6 shared tokens from base `smollm2-135m-q4_0.json` because the downloaded file is Instruct).
- `bash scripts/qemu-real-model-smoke.sh`: **PASS** across all 3 models with EL1 MMU + I/D-caches enabled (`sctlr=0xc5183d`), `aarch64-neon` selected via EL1 ID registers, exact Scalar-vs-NEON token match, and zero-leak heap reclamation (`free_blocks=1`):
  - `stories260K.gguf` (`-m 256M`, `mapped_2m_blocks=128`): 24/24 tokens, `prefill_max_diff=1.053512e-5`, `decode_max_diff=1.859665e-5`, NEON `249.44 tok/s` vs. Scalar `126.90 tok/s`, peak live `310,945 B` → `33,313 B`.
  - `stories15M-q4_0.gguf` (`-m 256M`, `mapped_2m_blocks=128`): 24/24 tokens, bit-exact `0.000000e0` prefill/decode diff, NEON `15.00 tok/s` vs. Scalar `6.17 tok/s`, peak live `8,835,999 B` → `1,294,495 B`.
  - `SmolLM2-135M-Instruct-Q4_0.gguf` (`-m 512M`, `mapped_2m_blocks=256`, FDT-scaled `154,664,960 B` heap): 16/16 tokens (`"Once upon a time, I was a young man, a young man with a passion for the outdoors"`), `prefill_max_diff=4.950595e-1`, `decode_max_diff=8.382468e-1`, NEON `1.77 tok/s` (`2.44 tok/s` prefill) vs. Scalar `0.76 tok/s`, peak live `13,228,011 B` (`14,716,640 B` block) → `3,179,467 B`.
- `bash scripts/validate-portable-crates.sh`: re-verified offline pass (exit 0). No Nokia device interaction occurred.

## 2026-12-31 — read-only Nokia 7.2 hardware-gate recon, `fb-console`, and FDT dynamic-pool policy

### Investigated (read-only ADB uid 2000; no root, reboot, or device writes; raw captures kept in gitignored `tmp/nokia-recon/`)

- Verified physical SoC identity as **Qualcomm SDM660**: `/sys/devices/soc0` reports `soc_id=317` (`0x13d`), `machine=SDM660`, `raw_id=140`, `revision=1.0`, `foundry_id=3`, and SMEM firmware `BOOT.XF.1.4-00287-S660LZB-1` (`Sdm660LA`), `SDM660_GEN_PACK`, `660.adsp.prodQ`, `660.cdsp.prodQ`. `/sys/class/kgsl/kgsl-3d0/gpu_model` reports `Adreno512v1` (max 647 MHz), ruling out SDM636's Adreno 509. Live DT root `qcom,sdm636-mtp` is a running-kernel DTB string artifact paired with `qcom,msm-id=<0x13d 0>`.
- Inventoried all 14 `/proc/device-tree/reserved-memory` children: 9 static `reg` regions inside `0x8560_0000..0x9f80_0000` plus 5 dynamic Linux `shared-dma-pool` + `reusable` pools all constrained `< 0x1_0000_0000`. Upper RAM bank `0x1_0000_0000..0x1_fd8c_0000` (~3.96 GiB) has zero `/reserved-memory` nodes in the exported DT. `/sys/firmware/fdt` (`0400`), `/proc/iomem`, `/proc/cmdline`, and `/dev/block/by-name/boot_b` (`0600`) remain inaccessible at uid 2000.
- Verified continuous-splash framebuffer path: `/soc/qcom,mdss_mdp@c900000/qcom,mdss_fb_primary/qcom,cont-splash-memory/linux,contiguous-region` resolves to phandle `0x0268` = `splash_region@9d400000` (`0x9d40_0000`, 35 MiB), driving MIPI DSI video-mode panel `tianma ft8719 fhdplus video mode dsi panel` (`1080×2340`, 60 Hz; Linux `fb0` reports 32 bpp / stride 4352; ABL-stage format/stride still unverified). `# CONFIG_PSTORE is not set` in `/proc/config.gz`.

### Implemented

- Updated `docs/hardware.md`, `docs/device-tree.md`, and `docs/PROJECT_STATUS.md` with verified read-only facts and updated the hardware-gate checklist.
- Added `#![no_std]` / `#![forbid(unsafe_code)]` crate `crates/fb-console` with built-in 8×16 ASCII bitmap font, integer scaling, scrolling, padded-stride preservation, and `Rgb888`/`Bgr888`/`Xrgb8888`/`Xbgr8888`/`Bgrx8888` pixel encoding + unit tests.
- Added `DynamicReservationPolicy` (`FailClosed` default vs. `IgnoreReusableSharedDmaPool`) and `DynamicPoolInfo` to `crates/fdt-memory-map` (and `MemoryPlan::from_fdt_with_policy` in `crates/portable-runtime`) so Linux `shared-dma-pool` + `reusable` pools can be inspected/excluded by explicit policy while all non-reusable or `no-map` dynamic pools still fail closed.


## 2026-12-31 — physical Nokia 7.2 first-boot verification (all 5 gates closed) & `platform/nokia-llm` bring-up

### Verified on Physical Nokia 7.2 (`DDV_sprout`, SDM660) via RAM-Only `fastboot boot`

- Closed Gate 4 from the user's Nokia 7.2 Android 9 `boot.img`: `header_version=1`, `page_size=4096`, `kernel_addr=0x00008000`, `ramdisk_addr=0x01000000`, `second_addr=0x00f00000`, `tags_addr=0x00000100` (`--base 0x00000000`), `os_version=9.0.0`, `patch=2019-12`, `Image.gz-dtb` payload (gzipped AArch64 `Image` + 4 concatenated appended DTBs).
- Booted `platform/nokia-probe` non-destructively via `fastboot boot` (3 iterations confirming `Xrgb8888` + tight `stride=4320`):
  - Exact framebuffer: `0x9d40_0000`, `1080×2340`, `Xrgb8888 (32bpp)`, `stride=4320` (RED/GREEN/BLUE/WHITE calibration bars exact, crisp `scale=2` text).
  - Exact entry state: `CurrentEL=1 (raw=0x4)`, `M=0 C=0 I=0`, `SCTLR_EL1=0x0000000000c00800`, `MAIR_EL1=0x00000000ffbb4400`, `TCR_EL1=0x000000018080351f`, `x0=0x83200000`, `x1=x2=x3=0`, PIE load `base=0x8008_0000` (`size=0x1a000`, `relocs=54`).
  - Exact boot-core CPU ID: `MIDR_EL1=0x51af8014` (`imp=0x51 part=0x801 r10p4`), `PFR0=0x0000000001002222`, `ISAR0=0x0000000000011120`, `ISAR1=0x0` → `neon=1`, `fp16=dotprod=i8mm=sve=0`, `policy_backend=aarch64-neon`.
  - Exact live ABL FDT (`totalsize=410,052 B`): `RAM[0]=0x8000_0000..0x1_0000_0000` (2048 MiB), `RAM[1]=0x1_0000_0000..0x1_fd8c_0000` (4056 MiB), `/memreserve/ count=0`, `static /reserved-memory=9` (`0x8560_0000..0x9f80_0000`), `shared-dma-pool(reusable)=5` (172 MiB), `other unresolved dynamic=0`, `/chosen initrd=none`.

### Implemented

- Updated `docs/PROJECT_STATUS.md`, `docs/hardware.md`, `docs/device-tree.md`, `docs/nokia-probe-plan.md`, and this log with all verified physical first-boot facts (all 5 hardware gates closed).
- Added `platform/nokia-llm` targeting physical Nokia 7.2:
  - Position-independent AArch64 `Image` (`_image_start` + self-relocating `.rela.dyn`, preserving `x0..x3`, verifying `CurrentEL=1` and `M=0 C=0 I=0`).
  - Live `fb-console` (`0x9d40_0000`, `1080×2340`, `Xrgb8888`, `stride=4320`, `scale=2`).
  - XPU-safe EL1 identity MMU (`platform/nokia-llm/src/mmu.rs`): maps safe Bank 0 + Bank 1 2 MiB blocks as Normal WB-WA Inner-Shareable, maps `splash_region@9d40_0000..0x9de0_0000` (10 MiB active framebuffer) as Normal Non-Cacheable (`MAIR Attr2 = 0x44`) so screen updates appear live without XPU exposure, and leaves all other static `/reserved-memory` carveouts (`0x8560_0000..0x9f80_0000`) and low MMIO (`< 0x8000_0000`) completely unmapped (`0`).
  - Live FDT planning with `IgnoreReusableSharedDmaPool` (failing closed on any unknown dynamic reservation) and a 64 MiB reclaiming `BoundedHeap` placed strictly inside upper Bank 1 (`>= 0x1_0000_0000`).
  - Zero-copy GGUF loading from ABL `/chosen/linux,initrd-{start,end}` (packed with `models/stories15M-q4_0.gguf` as ramdisk) with `aarch64-neon` 64-token generation, `CNTFRQ_EL0`/`CNTVCT_EL0` tok/s telemetry, peak heap, and zero-leak reclamation check rendered directly to the Nokia 7.2 screen.


## 2026-12-31 — first bare-metal LLM inference on physical Nokia 7.2 (`stories15M-q4_0.gguf` @ 51.83 tok/s) & `SmolLM2-135M` prep

### Verified on Physical Nokia 7.2 (`DDV_sprout`, SDM660) — RAM-Only `fastboot boot tmp/nokia-llm-boot.img`

- Booted `platform/nokia-llm` on the first try with zero crashes and generated all 64 exact tokens of `stories15M-q4_0.gguf` live in green on the physical `1080×2340` display:
  - `IMG: base=0x80080000 relocs=1585`, `ENTRY: EL=1 SCTLR=0xc00800`, `FDT: 410128 B, ram_banks=2, static_res=9, cma_pools=5`, `CPU: MIDR=0x51af8014 neon=1 backend=aarch64-neon`.
  - `MMU+CACHE ON: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`.
  - `HEAP: base=0x100000000 size=64 MiB (Bank 1, bounds=PASS)`, `INITRD: base=0x83400000 size=19077344 B (zero-copy GGUF)`, `MODEL: vocab=32000 layers=6 dim=288 load=54111 us`.
  - `CNTFRQ: 19200000 Hz`, **`PREFILL: 152.42 tok/s (6.5 ms/tok, 5 tok, 32802 us)`**, **`DECODE: 51.83 tok/s (19.2 ms/tok, 63 tok, 1215323 us)`**.
  - `HEAP: peak_live=3592143 B peak_blk=4539232 B`, `RECLAIM: base=1294495 after1=1294495 after2=1294495 free_blks=1 ok=true`, `DETERMINISM (8/8): PASS`, `NOKIA 7.2 BARE-METAL LLM PASS`.

### Implemented

- Recorded verified physical silicon benchmark results in `docs/PROJECT_STATUS.md`, `docs/hardware.md`, and this log.
- Updated `platform/nokia-llm`:
  - Added a 104 px top safe margin (`FB_TOP_MARGIN_PX = 104`, cleared to black before binding `FbConsole` to the remaining `1080×2236` viewport) so the first text line cleanly clears the Nokia 7.2 teardrop camera notch.
  - Scaled upper Bank 1 `BoundedHeap` size cleanly (`64 MiB` for models `<= 32 MiB`, `128 MiB` for larger models such as `SmolLM2-135M-Instruct-Q4_0.gguf`), kept `first_run_tokens` on the stack so determinism and reclamation reuse the same 2 sessions, and printed `INITRD` address/range before safety checks for clear diagnostics.
- Packed and binary-verified `tmp/nokia-smollm2-135m-boot.img` (`models/SmolLM2-135M-Instruct-Q4_0.gguf` ramdisk + `tmp/nokia-appended.dtb` + Gate 4 `mkbootimg` parameters; gitignored).


## 2026-12-31 — ABL ramdisk-slot investigation (`SmolLM2-135M`) & `--base 0x80000000` diagnostic boot image

### Observed on Physical Nokia 7.2 (RAM-only `fastboot boot`)

- Both `tmp/nokia-smollm2-135m-boot.img` (`--base 0x00000000 --ramdisk_offset 0x01000000`) and `tmp/nokia-smollm2-135m-a400-boot.img` (`--base 0x00000000 --ramdisk_offset 0x24000000`) transferred cleanly (`OKAY`) and stayed on the `android one` splash screen (non-destructive, recovered cleanly to Android). This confirms that under `--base 0x00000000` ABL either ignores relative `--ramdisk_offset` and forces `0x8340_0000` (34 MiB window before `wlan_msa_guard@85600000`) or enforces a ramdisk size/slot cap below ~90 MiB.
- Packed diagnostic `tmp/nokia-llm-base80-boot.img` using known-working `stories15M-q4_0.gguf` (19 MiB) with `--base 0x80000000 --kernel_offset 0x00008000 --ramdisk_offset 0x24000000 --tags_offset 0x00000100` (`ramdisk_load_address=0xa4000000`) so the live `INITRD:` line directly reveals whether ABL honors absolute physical ramdisk addresses or hardcodes `0x8340_0000`.


## 2026-12-31 — ABL `--base 0x80000000` rejection confirmed & PSCI 1.0 SMP `WorkerPool` implemented

### Observed on Physical Nokia 7.2

- `fastboot boot tmp/nokia-llm-base80-boot.img` (`--base 0x80000000`) returned `Booting FAILED (Status read failed (No such device))`, confirming Nokia 7.2 ABL strictly requires `--base 0x00000000` (`kernel_addr=0x00008000`, `tags_addr=0x00000100`) and fixes the `fastboot boot` initrd window at `0x8340_0000..0x8560_0000` (~34 MiB max before `wlan_msa_guard@85600000`).

### Implemented

- Added `platform/nokia-llm/src/fdt_smp.rs` (`#![forbid(unsafe_code)]`): parses `/psci` (`compatible`, `method`) and depth-2 `/cpus/cpu@*` MPIDRs (`reg`, `enable-method = "psci"`) dynamically from the live `x0` FDT with host unit tests.
- Added `platform/nokia-llm/src/smp.rs`: verifies `/psci/method == "smc"` and `PSCI_VERSION >= 1.0` (`smc #0`, `0x8400_0000`), cleans `SecondaryBootArgs` and page tables to PoC (`dc cvac; dsb sy`), brings up secondary cores via `PSCI_CPU_ON_64` (`0xC400_0003`) with dedicated 64 KiB stacks and `CNTVCT_EL0` timeout (failing gracefully to single-core if any core fails), collects per-core `MIDR_EL1` + ID registers for `FeatureGate::from_per_core`, and implements `platform_api::WorkerPool` using atomic epoch + work-stealing `fetch_add` + `wfe`/`sev` + completion counter (with multi-threaded host stress tests).
- Updated `platform/nokia-llm/src/main.rs` to benchmark `stories15M-q4_0.gguf` across `1x Silver`, `4x Gold + 1x Silver` (all online Gold + primary), and `ALL online cores`, verifying identical generated story tokens and zero-leak reclamation on screen.


## 2026-12-31 — HISTORIC MILESTONE: 8-core PSCI 1.0 SMP bare-metal LLM verified on physical Nokia 7.2 (`boot_b`)

### Root-Cause Fix (`Load Error` -> Bank 1 Secondary Stacks)

- Diffed failing `tmp/nokia-llm-smp-boot.img` against working `tmp/nokia-llm-boot.img`: the only structural difference was `image_size` jumping from `0x142000` to `0x1c5000` due to 8 × 64 KiB `SECONDARY_STACKS` in `.bss`.
- Moved secondary stacks out of `.bss` into a 2 MiB slice in upper Bank 1 (`0x1_0400_0000`, immediately after the 64 MiB `BoundedHeap`, mapped Normal WB-WA), shrinking `.bss` back to `164,416 B` and `image_size` back to `0x145000`.

### Verified Directly on Physical Nokia 7.2 (`DDV_sprout`, SDM660) Booted from `boot_b`

- `IMG: base=0x80080000 size=0x145000 relocs=1535`
- `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`
- `HEAP: base=0x100000000 size=64 MiB stacks=0x104000000 (Bank 1)`
- **`PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`**
- `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`
- `INITRD: 0x83400000..0x846318e0 (19077344 B)` (`stories15M-q4_0.gguf`, zero-copy)
- `MODEL: vocab=32000 layers=6 dim=288 load=54030 us`, `CNTFRQ=19200000 Hz`
- 3-way 64-token benchmark:
  - `1x Silver (1c)`: `pf=153.12 dec=51.31 tok/s (1.00x) match=OK`
  - `Gold+Silver (5c)`: `pf=249.68 dec=50.98 tok/s (0.99x) match=OK` (`1.63×` prefill)
  - `ALL cores (8c)`: **`pf=280.00`** (**`1.83×` prefill**) `dec=50.97 tok/s (0.99x) match=OK`
- `HEAP: peak_live=3591503 B peak_blk=4538496 B`, `RECLAIM: base=1294495 after1=1294495 after2=1294495 free_blks=1 ok=true`, **`SMP TOKEN PARITY (64/64): PASS`**, **`NOKIA 7.2 BARE-METAL SMP LLM PASS`**, 104 px top margin cleared the teardrop camera notch cleanly.
- Architectural insight: batched prefill scales cleanly up to `1.83×` on 8 cores, while batch=1 decode on tiny `dim=288` `stories15M` is barrier/synchronization-bound per matvec; decode SMP speedup requires larger hidden dimensions (`dim >= 576–2048`) or coarser work partitioning.


## 2026-12-31 — RECORD SMASHED on physical Nokia 7.2 (`boot_b`): 278.90 tok/s decode (5.42×) & 801.15 tok/s prefill (5.23×)

### Root-Cause Diagnosis & Fix (`baa66df`)

- Inspected `vendor/baremetal-llm-core/crates/inference-core/src/lib.rs` (`matvec_fused`, RoPE, attention, quantization) and `platform-api/src/lib.rs`: batch=1 decode dispatches fused matvecs through `WorkerPool::run_chunked` and `run_chunked_bytes`, whose `platform-api` defaults execute **serially on the caller**. Because `SmpPoolView` had only overridden `run()`, decode ran serially on the 1.843 GHz Silver primary core in `99bb362`.
- Overrode `run_chunked` and `run_chunked_bytes` in parallel on `SmpPoolView`, added a bounded `HYBRID_SPIN_ITERS = 2048` spin-before-`wfe` poll on `target_epoch`/`done_workers`/`driver_done`, and added `exec_on_slot` + `view_from_driver` to run dedicated `1x Gold` and `4x Gold L2` (same-cluster) benchmarks alongside `1x Silver` and `ALL 8 cores`.

### Verified Directly on Physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`, `stories15M-q4_0.gguf`, 64 tokens)

- `IMG: base=0x80080000 size=0x146000 relocs=1551`, `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`, `HEAP: base=0x100000000 size=64 MiB stacks=0x104000000 (Bank 1)`.
- `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`, `INITRD: 0x83400000..0x846318e0 (19077344 B)`, `MODEL: vocab=32000 layers=6 dim=288 load=54226 us`.
- 4-way benchmark results:
  - `1x Silver   (1c)`: `pf=153.30 dec= 51.43 tok/s (1.00x) match=OK`
  - `1x Gold     (1c)`: `pf=140.50 dec= 57.60 tok/s (1.11x) match=OK`
  - `4x Gold L2  (4c)`: `pf=463.13 dec=181.38 tok/s (3.52x) match=OK`
  - `ALL cores   (8c)`: **`pf=801.15 (5.23x) dec=278.90 tok/s (5.42x) match=OK`**
- `HEAP: peak_live=3591503 B peak_blk=4538496 B`, `RECLAIM: base=1294495 after1=1294495 after2=1294495 free_blks=1 ok=true`, `SMP TOKEN PARITY (64/64): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.


## 2026-12-31 — Phases 1–4 implemented & offline-verified: read-only PIO eMMC driver, GPT probe, and `SmolLM2-135M` Bank 1 loader

### Verified from Real SDM660 DTB (`tmp/nokia-appended.dtb`, `msm-id=<0x13d 0>`)

- Extracted internal eMMC node `/soc/sdhci@c0c4000` (`alias sdhc1`, `compatible="qcom,sdhci-msm-v5"`, `status="ok"`, `qcom,nonremovable`, `reg=<0x0c0c4000 0x1000>, <0x0c0c5000 0x1000>`, `reg-names="hc_mem", "cmdq_mem"`, HS400/HS200/DDR 1.8V, `400 kHz..384 MHz`), matching `ro.boot.bootdevice=c0c4000.sdhci`; recorded in `docs/hardware.md` and `docs/device-tree.md`.

### Implemented & Validated Offline (Pending User Physical Execution)

- `platform/nokia-llm/src/mmu.rs`: added surgical 4 KiB Device-nGnRnE mapping (`L1[0] -> L2[96] -> L3[196]`) strictly for `0x0c0c_4000..0x0c0c_5000` when eMMC features are enabled; all TrustZone/Hyp/Modem/ADSP/CDSP/WLAN carveouts remain unmapped (`0`).
- `platform/nokia-llm/src/sdhci.rs`: minimal read-only PIO SDHCI driver (`CMD17`, `CMD18`, `CMD12` only; zero write/erase commands; bounded `CNTVCT_EL0` timeouts; fails loudly if ABL did not leave bus power/internal clock active).
- `platform/nokia-llm/src/gpt.rs` & `platform/nokia-llm/src/model_store.rs` (`#![forbid(unsafe_code)]`): IEEE CRC32-verified GPT parser (`EFI PART`, UTF-16LE `"system_a"` match, LBA bounds) and 512-byte `BMLLMGGF` v1 model container verifier (`GGUF` magic + payload CRC32) with host unit tests.
- `platform/nokia-llm/src/main.rs` & `scripts/pack-emmc-model.sh`: wired Stage A (`--features emmc-gpt-probe`, read-only LBA 0–33 diagnostic) and Stage B (`--features emmc-model-loader`, 128 MiB Bank 1 heap `0x1_0000_0000`, 2 MiB stacks `0x1_0800_0000`, Bank 1 model buffer `0x1_1000_0000`, 4-way 8-core 32-token benchmark), added both modes to `scripts/validate-portable-crates.sh` (`-D warnings`), and packed/binary-verified `tmp/nokia-emmc-gpt-probe-boot.img`, `tmp/smollm2-135m-emmc.bin`, and `tmp/nokia-smollm2-emmc-boot.img` offline.


## 2026-12-31 — COMPLETE END-TO-END VICTORY on physical Nokia 7.2: 64-bit ADMA2 eMMC GPT + 8-core `SmolLM2-135M` at `32.31 tok/s` (`6.34×`)

### Live SDHCI Root-Cause & 64-bit ADMA2 Switch (`67ed216`, `2cbac6a`)

- Initial PIO Stage A probes booted cleanly and captured exact live registers from `/soc/sdhci@c0c4000` (`hc_mem`) and `0x0c0c_5000` (`cmdq_mem`): `ver=0x6b02`, `cap0=0x742dc8b2` (`ADMA2=1`, `64bit_sys_bus=1`, `SDMA=0`, `8bit_embedded=1`, `200 MHz`), `hostctl=0x38` (`EXT_DAT_WIDTH | ADMA2_64`), `pwr=0x0b`, `clk=0x0007`, `hctl2=0x0003` (HS200), `xfer=0x0033`, `CQE cfg=0(en=0)`.
- Switched `platform/nokia-llm/src/sdhci.rs` to strictly read-only **64-bit ADMA2** (`CMD17` `xfer=0x0013` / `CMD18` `xfer=0x0033` + `CMD12`, 64-byte-aligned Bank 0 16 KiB DMA bounce buffer + single-entry `Adma2Desc64` with `dc cvac` / `dc civac` cache maintenance, preserving ABL's exact `hostctl=0x38`).

### Verified Directly on Physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`, zero Linux / zero Android)

- **Stage A (`EMMC GPT PROBE PASS`):**
  - `LBA 0 (MBR): sig=0xaa55`
  - `GPT: EFI PART rev=0x10000 entries=68 entry_lba=2 crc=OK`, `usable_lba=34..244277214 (backup=244277247)`
  - `system_a: idx=14 lba=524288..6815743 (3072 MiB)`, `boot_b: idx=13 lba=393216..524287 (64 MiB)`
- **Stage B (`SmolLM2-135M-Instruct-Q4_0.gguf`, 32 tokens, loaded from eMMC `system_a`):**
  - `IMG: base=0x80080000 size=0x14c000 relocs=1600`, `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip=124 dev4k=2`, `HEAP: base=0x100000000 size=128 MiB stacks=0x108000000 (Bank 1)`.
  - `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`, `SDHCI @ 0xc0c4000: ver=0x6b02 pwr=0x0b clk=0x0007`.
  - `STORE: "SmolLM2-135M-Instruct-Q4_0.gguf" (91893088 B, crc32=0x4603f43d)`, **`EMMC LOAD PASS: 61.7 MiB/s (1419 ms), CRC32=OK`**, `MODEL: vocab=49152 layers=30 dim=576 load=161287 us`.
  - 4-way benchmark results:
    - `1x Silver   (1c)`: `pf= 8.84 dec= 5.09 tok/s (1.00x) match=OK`
    - `1x Gold     (1c)`: `pf= 7.35 dec= 5.18 tok/s (1.01x) match=OK`
    - `4x Gold L2  (4c)`: `pf=27.74 dec=17.96 tok/s (3.52x) match=OK`
    - `ALL cores   (8c)`: **`pf=54.69 (6.19x) dec=32.31 tok/s (6.34x) match=OK`**
  - `HEAP: peak_live=9901051 B peak_blk=11388432 B`, `RECLAIM: base=3179467 after1=3179467 after2=3179467 free_blks=1 ok=true`, `SMP TOKEN PARITY (32/32): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.


## 2026-12-31 — `SmolLM2-360M-Instruct-Q4_0.gguf` verified on physical Nokia 7.2 (`11.82 tok/s`, `6.53×`) & public release finalization

### Verified Directly on Physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b` + `system_a` eMMC, commit `e4bb14e`)

- **Model & eMMC 64-bit ADMA2 load:** `SmolLM2-360M-Instruct-Q4_0.gguf` (`229,733,280 B`, `crc32=0x7915076e`, `vocab=49152`, `layers=32`, `dim=960`, `load=161,631 us`), `448,698` payload sectors streamed from `system_a` → Bank 1 `0x1_1000_0000`, **`EMMC LOAD PASS: 61.8 MiB/s (3,540 ms), CRC32=OK`**.
- **4-way 32-token SMP benchmark (`online=8/8 4G+4S`, `neon=1 dotprod=0 backend=aarch64-neon`):**
  - `1x Silver   (1c)`: `pf= 3.04 dec= 1.81 tok/s (1.00x) match=OK`
  - `1x Gold     (1c)`: `pf= 2.42 dec= 1.79 tok/s (0.98x) match=OK`
  - `4x Gold L2  (4c)`: `pf= 9.46 dec= 6.46 tok/s (3.56x) match=OK`
  - `ALL cores   (8c)`: **`pf=19.56 (6.43x) dec=11.82 tok/s (6.53x) match=OK`**
- **Generated text (32 tokens):** `"Once upon a time, in a land far, far away, there was a magical kingdom called Everia. In Everia, there lived a brave and noble knight named Sir Val"`.
- **Integrity:** `HEAP: peak_live=14,838,715 B peak_blk=16,326,240 B`, `RECLAIM: base=3,291,019 after1=3,291,019 after2=3,291,019 free_blks=1 ok=true`, `SMP TOKEN PARITY (32/32): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.

### Pre-Release Cleanup

- Restored the complete standard MIT License text in root `LICENSE` (keeping `vendor/baremetal-llm-core/LICENSE` Apache-2.0 untouched).
- Scrubbed local absolute user paths across tracked docs/logs (`<repo-root>` / `$HOME` / `~/.cargo/env`) and verified zero remaining local user path or device serial hits in tracked files.
- Tagged release `v0.1.0-nokia72-smp`.


## 2027-01-01 — Touch Stage A PASSED on physical Nokia 7.2 (`FT8719 BOOT ID = 0x87 0x19`) & Stage B PRAM/Keyboard implementation

### Verified Touch Stage A on Physical Nokia 7.2 (`boot_b`, commit `c540054`)

- Resolved QUP4 SPI4 8-bit unpacked `QUP_OUTPUT_FIFO` alignment (`(byte as u32) << 24`, matching mainline `spi-qup.c`) and post-reset `QUP_HW_VERSION` read order.
- Live verified output on physical Nokia 7.2 screen:
  - `IMG: base=0x80080000 size=0x3a000 relocs=73`
  - `GCC post: ahb=0x2000c220 spi=0x00000001 cmd=0x00000000 cfg=0x7`
  - `TLMM pst: g12..15=0x84/0x84/0x84/0x84 r66=0x2c3 i67=0xc3`
  - `QUP4 @ 0xc178000: ver=0x20070000 st=0x1c op=0xc0 qe=0x0 se=0x0`
  - `PRE-RESET STATUS: 0x00 (fw_idle=0 rom_idle=1 irq67=1)`, `POST-RESET STATUS: 0x00 (irq67_high=0)`
  - **`FT8719 BOOT ID: 0x87 0x19 (known_ft8719=true)`**, **`FT8719 SPI TOUCH PROBE PASS`** (CRC-16 Kermit verified), with crisp QWERTY key labels rendered on the `1080×2340` continuous-splash display.


## 2027-01-01 — Touch Stage B & Stage C PASSED on physical Nokia 7.2 (`v0.2.0-ai-chat` Standalone Bare-Metal AI Pocket Chat)

### Verified Touch Stage B on Physical Nokia 7.2 (`boot_b`, commit `fe1c185`)

- Implemented FocalTech FT8719 PRAM upload (`0xAE`/`0xCC`/`0xCE`/`0xCD`/`0x08` + hardware ECC check) and 90-byte capacitive touch packet polling over bare-metal `BLSP1 QUP4 SPI4` (`0x0c17_8000`, `4.8 MHz`).
- Verified live FT8719 touchscreen typing on physical Nokia 7.2 silicon using user-supplied PRAM firmware passed via gitignored ABL `--ramdisk` (proprietary touch firmware is never committed to git).

### Verified Touch Stage C — Standalone Bare-Metal AI Chat on Physical Nokia 7.2 (`boot_b`, commit `b46f0ae`)

- Added flicker-free `#![no_std]` `#![forbid(unsafe_code)]` dark chat UI renderer (`platform/nokia-llm/src/chat_ui.rs`) and `TouchDebouncer` + monotonic `PromptBuffer::revision()` dirty tracking (`platform/nokia-llm/src/keyboard.rs`):
  - Eliminated Stage B redraw flicker via surgical `redraw_single_key` + revision-tracked `redraw_input_box` + `dmb sy; dsb sy` Normal-NC framebuffer barrier.
  - Rounded-corner dark keycaps (`QWERTY` + `123`/`ABC` + `DEL` + `SPACE` + `.` + `CLR` + `SEND`), top status bar (`SmolLM2-360M | 8 cores` + `READY`/`THINKING...`/`tok/s`), and bounded scrollable word-wrapping `USER:` / `AI:` viewport (`y = 168..1464`, strictly below the `104 px` teardrop notch margin).
- Wired `--features ai-chat` in `platform/nokia-llm/src/main.rs`:
  - Maps all 12 verified 4 KiB Device-nGnRnE MMIO pages (`SDHCI1` ×2, `GCC` ×3, `TLMM NORTH` ×6, `SPI4 QUP` ×1) inside the existing 3 L2 MMIO slots, preserving all XPU carveout exclusions.
  - Boots 8/8 cores via PSCI 1.0 SMC, loads `SmolLM2-360M-Instruct-Q4_0.gguf` from `system_a` into Bank 1 (`0x1_1000_0000`) via 64-bit ADMA2, uploads FT8719 PRAM from ABL `initrd`, formats `SEND` prompts with exact SmolLM2 ChatML special token IDs (`<|im_start|>`/`<|im_end|>`), streams 8-core `aarch64-neon` replies live into the chat window via `Utf8Stream`, updates `tok/s`, reclaims session heap cleanly, and returns immediately to touch polling.
- Packed & verified `tmp/nokia-ai-chat-boot.img` (`2,396,160 B`, `image_size=0x15b000`, `1757/1757 R_AARCH64_RELATIVE`, `ramdisk=131,072 B` exact FT8719 FW match, SHA-256 `a80a47195daf38d3e29dc43b9718bfa206a5598a5301272757590f80c0a8a2f0`) and confirmed working on physical Nokia 7.2 silicon (`boot_b`, leaving `system_a` untouched): **`SmolLM2-360M-Instruct-Q4_0.gguf`** ran live streaming touch chat at **`11.5 tok/s`** across 8 cores.

### Upgrade to `SmolLM2-1.7B-Instruct-Q4_0.gguf` (`947.83 MiB`) & Physical Silicon PASS (`commits 218a71c, 00def5b`)

- Scaled `platform/nokia-llm` & `scripts/pack-emmc-model.sh` for multi-gigabyte `Q4_0` models:
  - Raised `MAX_MODEL_PAYLOAD_BYTES` and packer cap to `2560 MiB`, with 4096-byte trailing-zero padding in `scripts/pack-emmc-model.sh` so `fastboot` sparse flashing works cleanly for `>512 MiB` models.
  - Raised `LARGE_MODEL_HEAP_BYTES` to `256 MiB` (`0x1_0000_0000..0x1_1000_0000`), placed stacks at `0x1_1000_0000`, moved `EMMC_MODEL_BANK1_BASE` to `0x1_1800_0000` (`3,672 MiB` headroom), enabled `KvType::F16` (`72 MiB` at `context_len=384`) with `192 MiB` session budget for `dim >= 1536`, and added `(24, 2048) => "SmolLM2-1.7B"` status bar label.
- Fixed `Model::load` for imatrix `Q4_0` Llama GGUFs with `Q6_K` tied embedding/output heads (`vendor/baremetal-llm-core/crates/inference-core/src/lib.rs`):
  - Initial physical boot hit `EMMC LOAD PASS: 56.8 MiB/s (16,681 ms), CRC32=OK` followed by `Model::load failed` (`mixed Q8_0 and Q8_K quantized weights are not supported`, because `SmolLM2-1.7B-Instruct-Q4_0.gguf` uses `165` `Q4_0` + `3` `Q4_1` layer weights and `1` `Q6_K` tied `token_embd`/`output` head).
  - Split `layer_activation_flags()` vs `head_has_k_quant()` and passed `(layer_has_k, head_has_k)` independently to `build_layer_graph` and `build_head_graph` inside `llama_templates` (while keeping both `scratch.q8` and `scratch.q8_k` allocated in `LlamaLayout`).
  - Verified host ChatML parity (`16/16` bit-identical tokens between `KvType::F16` and `KvType::F32`: `"What is the capital of France?"` → `"The capital of France is Paris."` + `<|im_end|>`).
- Repacked `tmp/nokia-ai-chat-1.7b-boot.img` (`2,404,352 B`, `image_size=0x15d000`, `1790/1790 R_AARCH64_RELATIVE`, SHA-256 `7660ffb7df04cae0c95bf02e2ceae2973f5807dd745c61c37cb894f359ccdffd`) and verified live on physical Nokia 7.2 silicon (`boot_b`, 0% Android/Linux): **`SmolLM2-1.7B-Instruct-Q4_0.gguf` (`947.83 MiB`)** loaded from `system_a` in `16,681 ms @ 56.8 MiB/s` (`CRC32=OK`) and streamed live touch chat replies at **`2.4 tok/s`** across all 8 cores!
- Cut and pushed release tag `v0.2.0-ai-chat`.
