# Reference implementation architecture analysis

**Reference:** [`quanliew28/baremetal.llm`](https://github.com/quanliew28/baremetal.llm), branch `main`, inspected snapshot `16e472e92fab852ebe6f63e9db72990e352784dc` (2026-12-28). A shallow read-only clone is at `/tmp/baremetal.llm-upstream`; it is not part of this repository.

## What the reference actually is

This is a broad Rust inference and device software project, not a small kernel crate. Its shared inference engine supports four execution environments:

| Environment | Reference implementation | What it proves |
|---|---|---|
| Hosted CLI | `platform/hosted`, `bmllm` | Host execution, model inspection, generation, benchmark tooling |
| Android | `platform/android` JNI plus Kotlin/Compose app | Android userspace execution through the shared core |
| Bare metal | `kernel` plus `platform/alioth` | Freestanding RAM-only boot path for Xiaomi POCO F3 / Alioth / SM8250 |
| QEMU | `kernel` plus `platform/qemu-virt` | Emulated ARM64 platform and kernel tests; not phone evidence |

The upstream README claims physical bare-metal inference on a POCO F3, while compatibility documentation limits bare-metal support to Alioth. No Nokia 7.2 support is claimed. The local project README's statement that the upstream target is Alioth is directionally correct but omits the hosted, Android, and QEMU paths and the current size of the codebase.

## Code organization and execution flow

- `crates/model-format`: bounded, zero-copy GGUF v2/v3 parsing and model configuration extraction.
- `crates/tokenizer`: SentencePiece-style and GPT-2 byte-level BPE tokenizers plus streaming UTF-8 output.
- `crates/inference-core`: `Model` / `Session`, Llama-family decoder, Qwen3.5 hybrid recurrent/attention model, Granite MoE path, sampler, memory admission and cancellation.
- `crates/compute` and `crates/backend-api`: tensor/quantization contracts and optional accelerator abstraction.
- `backends/scalar`: portable correctness/reference backend.
- `backends/aarch64`: ARM64 Advanced SIMD, dot-product and FP16 kernels selected through CPU feature information.
- `crates/exec-graph`, `paged-weights`, `model-store`, `storage-api`: graph planning, bounded model loading, paging, storage abstractions.
- `kernel`: `no_std`, `no_main` freestanding image with entry, memory, console, inference and UI modes.
- `platform/alioth`: Alioth board initialization, memory map, MMU, GIC, timer, PSCI, framebuffer and SM8250-specific drivers.
- `platform/qemu-virt`: separate virt machine support; its platform assumptions are not handset assumptions.

Inference is `GGUF -> model config -> Model::load -> Session::new -> tokenizer/prefill -> repeated decode/sample`. Session memory is sized and allocated up front under an explicit budget; the common per-token path is intended not to allocate. Shared engine crates are `no_std + alloc`; the host adapter supplies `std` file/time/thread facilities.

## Models and formats

The parser accepts GGUF v2/v3. Current architecture variants include Llama-style models (including TinyLlama/SmolLM2/TinyStories), Qwen3.5 hybrid models, and Granite MoE. Documented quantization/model coverage includes F32/F16, Q8_0, Q4_0, selected K-quants and ternary TQ1_0, with support varying by architecture and backend. The repository includes parity tests and small synthetic model fixtures; production model weights are not committed. Model downloads are performed by separate scripts and are not needed for this analysis.

Tokenizer metadata is carried in GGUF. The current code supports SentencePiece-style and GPT-2 BPE variants. Exact support is model/architecture-specific; the compatibility matrix, rather than format name alone, governs claims.

## Build system and dependencies

- Rust edition 2021, workspace version `0.1.0`, declared minimum Rust `1.94`.
- `rust-toolchain.toml` selects stable and requests `aarch64-unknown-none` and `aarch64-linux-android` targets.
- Kernel is an excluded Cargo package with its own lockfile/config; default target is `aarch64-unknown-none`. Alioth is a feature-gated board build; QEMU is the default kernel platform.
- Root workspace has 61 members and excludes the kernel, Android JNI package, integrations, fuzz workspace, and `crates/qcom-ipc` research workspace.
- Core inference/model-format/tokenizer/scalar/AArch64 crates use in-tree path dependencies. The whole repository also uses pinned crates.io dependencies (including TLS/crypto, `smoltcp`, `serde_json`, and test/fuzz dependencies); optional OpenUnifiedNPU integration uses a pinned external Git repository and is excluded from the default root workspace.
- Root `Cargo.lock` is committed. Upstream documents tests for parser bounds, tokenizer parity, numerical kernels, inference parity, reliability, and QEMU/phone paths.

### Local validation at pinned snapshot

The Ubuntu host now has Rust 1.94.0, the requested components/`aarch64-unknown-none` target, GCC, and QEMU. Against the exact snapshot in `/tmp/baremetal.llm-upstream`:

- `cargo +1.94.0 test --locked -p model-format -p tokenizer -p backend-scalar` passed (all default tests passed; one model-reference test was ignored).
- `cargo +1.94.0 test --locked -p inference-core synthetic_model_loads_and_runs` passed. It ran the in-memory synthetic Qwen3.5 fixture and scalar prefill/decode.
- `cargo +1.94.0 check --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none` passed.
- `cargo +1.94.0 test --locked --workspace` completed successfully, with expected ignored model/measurement/internet cases and no reported test failures.
- The repository's `tools/qemu-smoke.sh` built the kernel but QEMU exited because `efi-virtio.rom` was unavailable. The equivalent model-free QEMU boot with `-net none` completed with exit 0 and printed `BMLLM: SELFTEST PASS`.

These are upstream host and QEMU results, not Nokia results. No pretrained model was downloaded. QEMU inference parity against model reference vectors remains unrun because its script fetches model weights when they are absent. Exact command output and environmental history are in `docs/phase-1-host-validation-plan.md` and `logs/development-log.md`.

## Licensing and reuse boundaries

The upstream project is Apache-2.0 and supplies `LICENSE` / `NOTICE` and a detailed third-party provenance document. Fonts, imported driver material, pinned tools, and models have separate notices or licenses. Model files are not distributed. Any later code reuse must retain Apache notices and preserve third-party licenses; local documentation's MIT license does not override upstream code licenses.

Likely reusable after license review:

- `compute`, `model-format`, `tokenizer`, `inference-core`, scalar backend, and portions of the AArch64 backend.
- Platform-independent memory admission, model-store interfaces, and validation tests.

Not reusable as Nokia hardware descriptions:

- `platform/alioth` and `drivers/sm8250` board/register constants, boot contract, framebuffer, UFS, thermal, and peripheral assumptions. They target SM8250/POCO F3, whereas the Nokia evidence points to an SDM660-class device and is still internally inconsistent.
- QEMU `virt` memory map, PL011 UART, and virtio interfaces. They are useful as emulated test infrastructure, not phone hardware.
- `platform/hosted` uses OS facilities and does not satisfy a bare-metal objective by itself.

## Porting consequences

The inference core appears deliberately portable; hardware-specific initialization is concentrated in the kernel and platform layers. A Nokia implementation needs a separately named platform crate and verified boot/memory/device contracts, not Alioth constant substitution. Before implementing that platform, Phase 0 must resolve SoC/DT provenance and obtain sufficient memory, GIC, timer, PSCI, and output-device evidence. First executable validation should be host/QEMU and must remain clearly labelled as such.

## Phase 1 conclusion

The reference architecture, testable reuse boundary, license constraints, and host/QEMU tool requirements are documented. The model-free host and QEMU baselines now pass. Phase 1 is complete for reference analysis and model-free validation. Pretrained-model parity and Nokia execution are intentionally separate evidence gates; neither has been demonstrated.
