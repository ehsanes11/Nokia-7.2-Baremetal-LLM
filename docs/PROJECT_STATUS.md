# Project status

**Current phase:** Phase 0 evidence closure; Phase 2 portable runtime and Phase 3 QEMU baseline validated; Phase 6 synthetic inference demonstration started

**Verified milestones:** Phase 1 reference analysis and host baseline complete; Phase 2 architecture draft complete; three independent `no_std` host-side contract crates pass host tests, Clippy, and AArch64 compile checks

**Last updated:** 2026-12-29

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
- QEMU pretrained-model inference parity: **not run**; model weights were not downloaded.
- This session ran one read-only ADB property/kernel query. An initial sandbox attempt failed because it could not bind port 5037; the approved host-context retry succeeded. No model weights were downloaded and no APK was installed.
- No inference or bare-metal execution has been demonstrated on the Nokia 7.2.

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
