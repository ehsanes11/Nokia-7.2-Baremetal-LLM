# Phase 1 — Host validation plan

**Inspected snapshot:** `16e472e92fab852ebe6f63e9db72990e352784dc`
**Inspection location:** `/tmp/baremetal.llm-upstream` (read-only reference checkout)
**Host:** Ubuntu 24.04.5 LTS, x86_64, Linux `6.8.0-163-generic`, 8 logical CPUs

## Scope and result

This document began as a requirements and execution plan. The actual installation and validation attempts are recorded below. Rust 1.94.0, GCC/`cc`, and QEMU were present during the resumed validation; the current session did not install GCC or QEMU, and their installation provenance is unknown. The snapshot contains a small in-memory synthetic GGUF test that exercises the scalar inference backend, and a QEMU boot smoke test that does not need model weights.

The upstream is a broad Rust workspace, rather than a Nokia-specific port. Its root workspace has 61 members, uses edition 2021, declares `rust-version = "1.94"`, and pins dependencies in `Cargo.lock`. The freestanding kernel is excluded from that root workspace and has its own `kernel/Cargo.lock`. The package license is Apache-2.0. The kernel's QEMU platform is `virt`; this does not establish compatibility with DDV_sprout.

## Toolchain and targets

The checked-in `rust-toolchain.toml` requests the floating `stable` channel, components `rustfmt`, `clippy`, and `llvm-tools`, and targets `aarch64-unknown-none` and `aarch64-linux-android`. `Cargo.toml` declares Rust 1.94 as its minimum. For a reproducible validation session, use Rust 1.94.0 explicitly and record the resolved `rustc -Vv` output; the checked-in floating `stable` declaration itself is not reproducibly pinned.

| Work | Minimum target/tooling | Notes |
|---|---|---|
| Host compile and unit tests | Rust/Cargo 1.94.0; native `x86_64-unknown-linux-gnu`; working host C linker (`cc`) | Actual validation below showed Cargo test linking fails without `cc`; the kernel's build scripts also require a host C compiler. On this host, `gcc` is absent. Cargo must be able to retrieve locked Rust crate sources on first use. |
| Scalar inference | Host target plus `backend-scalar` and `inference-core` | `inference-core` has `backend-scalar` as a dev dependency. The named synthetic test creates a GGUF byte buffer in memory and calls `prefill` and `decode` using `Scalar`. |
| Freestanding AArch64 check/build | `aarch64-unknown-none` Rust target; `llvm-tools` for `kernel/mkimage.sh` image conversion | The root toolchain file already requests this target. The kernel has a separate lockfile. The default QEMU kernel feature set does not enable the optional TLS stack. |
| QEMU boot smoke | `qemu-system-aarch64` (Ubuntu package `qemu-system-arm`) | QEMU runs the built `aarch64-unknown-none` kernel on `virt`; the smoke script expects `BMLLM: SELFTEST PASS` and does not fetch a model. |
| Android userspace build (not needed for this baseline) | `aarch64-linux-android`, Android NDK, linker configuration, `cargo-ndk` for the documented workflow | Do not install these for the first host/QEMU baseline. |
| Optional bare-target `ring`/TLS build | `clang` plus the configured ELF-capable archiver | Root `.cargo/config.toml` sets `CC_aarch64_unknown_none=clang`, freestanding `CFLAGS`, and `crates/net-tls/ar-elf.sh`. This is not required by the default QEMU smoke path. |

### Toolchain setup commands

The official rustup bootstrap is a separate prerequisite if `rustup` is not already available. After the user authorizes installation, the pinned components and target can be installed with:

```sh
rustup toolchain install 1.94.0 --profile minimal \
  --component rustfmt --component clippy --component llvm-tools \
  --target aarch64-unknown-none
```

Run repository commands with `RUSTUP_TOOLCHAIN=1.94.0` so the repository's `channel = "stable"` override does not silently select a newer compiler:

```sh
export RUSTUP_TOOLCHAIN=1.94.0
rustc -Vv
cargo -V
```

On Ubuntu 24.04, the upstream CI uses this QEMU package command (not run here):

```sh
sudo apt-get update
sudo apt-get install --no-install-recommends qemu-system-arm
```

The focused host test and default kernel check both encountered `linker cc not found` or a C-dependent build-script link error. Once privileged installation is available, the minimal additional package to address that observed host prerequisite is `gcc`; do not add the broader `build-essential` package without evidence that its extra tools are needed. Only if a later selected build enables the freestanding `net-tls`/`ring` path, add Clang and the ELF archive tooling after checking that feature build. The root configuration points `AR_aarch64_unknown_none` at `crates/net-tls/ar-elf.sh`.

## Host inventory and capacity

Measured in the current Ubuntu environment:

- Architecture: `x86_64`; kernel `6.8.0-163-generic`; 8 logical CPUs.
- Memory: 15 GiB total, about 14 GiB available at inspection; 4 GiB swap, unused.
- Filesystem containing `/home/tala`: 98 GiB total, 13 GiB used, 80 GiB available.
- Existing Nokia project checkout: approximately 484 KiB. Read-only upstream snapshot: 91 MiB.
- Present: Python 3, Git, GitHub CLI, and ADB.
- At the original inventory, Rust, QEMU, GCC, Clang, Make, CMake, dtc, and pkg-config were not on `PATH`. This was superseded by the resumed validation host check, which found Rust 1.94.0, `/usr/bin/cc`, GCC, and QEMU. Current exact state should be rechecked before future builds; do not infer package installation provenance from command availability.

Disk figures below are planning ranges, not measured installation sizes. Budget roughly 1.5–3 GiB for a minimal Rust host toolchain plus the AArch64 target and LLVM tools, 0.2–0.8 GiB for QEMU and its required libraries, and 2–5 GiB for first-use Cargo sources and debug/release build artifacts. Reserve 10 GiB for the complete model-free baseline and caches. The host currently has 80 GiB free. Do not reserve model-weight space for this phase.

## Smallest useful baseline

The smallest end-to-end host validation is the focused `inference-core` unit test below. It constructs a synthetic Qwen3.5 GGUF entirely in memory, parses and loads it, and performs scalar prefill/decode; it does not need a downloaded GGUF. Add the parser, tokenizer, and scalar package tests to cover their standalone APIs. These commands are proposed and have not passed in this environment:

```sh
cd /tmp/baremetal.llm-upstream
export RUSTUP_TOOLCHAIN=1.94.0
cargo test --locked -p model-format -p tokenizer -p backend-scalar
cargo test --locked -p inference-core synthetic_model_loads_and_runs
```

The second command builds the `inference-core` library test binary and runs the named synthetic test. Because this crate's dev dependencies also include backend-aarch64 and mock-accel, Cargo compiles those dev dependencies even though the selected test runs on the x86_64 host. This is still model-free. For a broader upstream host check after the focused baseline, use `cargo test --locked --workspace`; it may take substantially longer and includes many unrelated subsystems.

## AArch64 and QEMU validation sequence

First check the excluded freestanding kernel against its own lockfile and the requested bare target. Then build and run the upstream no-model boot smoke. `qemu-smoke.sh` builds the default QEMU image with `kernel/mkimage.sh`, launches QEMU for at most 60 seconds, and requires its self-test marker.

```sh
cd /tmp/baremetal.llm-upstream
export RUSTUP_TOOLCHAIN=1.94.0
cargo check --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none
tools/qemu-smoke.sh
```

`tools/qemu-infer.sh` is not part of this phase's no-download test sequence: when `models/stories15M-q4_0.gguf` is absent, it runs `tools/models/fetch.sh`. The checked-in `models/` directory contains its README but no model file. The checked-in JSON parity vectors are expected token IDs and metadata, not model weights. The kernel's `embed-model` feature also requires a GGUF input. No fetch script was run.

QEMU smoke establishes that this upstream kernel image boots and reaches its own self-test under emulation. It does not establish Nokia bootloader acceptance, physical-device compatibility, or LLM generation. The synthetic host inference test establishes scalar inference code-path execution with its tiny generated fixture, not performance or quality on a real pretrained model.

## Dependency and provenance notes

- Use `--locked` for both workspace and kernel commands so Cargo does not rewrite lockfiles.
- Host tests use the root `Cargo.lock`; the kernel command uses `kernel/Cargo.lock`.
- No Android NDK, model converter, or external model is needed for the focused host baseline or no-model QEMU smoke.
- The full workspace has optional and separate integration workspaces with additional external dependencies. Do not use `cargo test --workspace` as the first dependency-minimizing command.
- The root target configuration's Clang and archiver settings are for the optional freestanding TLS/ring path; confirm feature selection before treating them as baseline requirements.

## Blockers and next action

The initial plan was blocked by missing Rust/Cargo and QEMU. The actual setup attempt and current blockers are recorded below.

The Rust toolchain is installed and the model-free host tests, synthetic inference, full default workspace suite, and freestanding target check have passed. A direct QEMU boot with networking disabled passed. The stock smoke script still needs the `ipxe-qemu` ROM package because its default QEMU invocation tries to load `efi-virtio.rom`; installing that additional package remains blocked on interactive sudo. No pretrained model was downloaded, so pretrained QEMU inference parity remains unrun.

## 2026-12-29 setup and validation attempt

The user authorized Rust 1.94.0, `rustfmt`, `clippy`, `llvm-tools`, `aarch64-unknown-none`, and Ubuntu `qemu-system-arm`. Before installation, `/etc/os-release` reported Ubuntu 24.04.5 LTS and `df -h /home/tala` reported 80 GiB available. No project files were overwritten; Cargo outputs were written only in the `/tmp/baremetal.llm-upstream` reference checkout and the normal Cargo cache.

### Installation and toolchain verification

Commands and results:

```text
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
  exit 0; rustup bootstrap installed. The installer warned that host `cc` is absent.
source /home/tala/.cargo/env && rustup toolchain install 1.94.0 --profile minimal --component rustfmt --component clippy --component llvm-tools --target aarch64-unknown-none
  exit 0; rustc 1.94.0 (4a4ef493e 2026-03-02), seven requested components/target artifacts installed.
source /home/tala/.cargo/env && rustc +1.94.0 -Vv && cargo +1.94.0 -V && rustup +1.94.0 component list --installed && rustup +1.94.0 target list --installed
  exit 0; rustc 1.94.0, cargo 1.94.0 (85eff7c80 2026-01-15); rustfmt, clippy, llvm-tools, host std, and aarch64-unknown-none present.
sudo apt-get update && sudo apt-get install -y --no-install-recommends qemu-system-arm
  exit 1 before apt ran: `sudo: a terminal is required to read the password; either use the -S option to read from standard input or configure an askpass helper` and `sudo: a password is required`.
```

At the first setup attempt, sudo failed before apt ran and the QEMU package was absent. On a later host check, both `gcc` and `qemu-system-arm` were present; their installation was not performed by the command session recorded here. `ipxe-qemu` was not installed. No Android tooling or model weights were installed/downloaded. No phone command was run.

### Checks and test results

```text
source /home/tala/.cargo/env && cargo +1.94.0 test --locked -p model-format -p tokenizer -p backend-scalar
  Initial sandbox attempt could not resolve index.crates.io. Retry with approved network access fetched the index, then exited 101: `linker cc not found` for backend-scalar/model-format test binaries.
source /home/tala/.cargo/env && cargo +1.94.0 check --locked --tests -p model-format -p tokenizer -p backend-scalar
  exit 0; Finished `dev` profile in 1.31s. This type-checks test targets but does not execute them.
source /home/tala/.cargo/env && cargo +1.94.0 test --locked -p inference-core synthetic_model_loads_and_runs
  exit 101; Cargo attempted to compile the crate's test targets and could not link them: `linker cc not found`.
source /home/tala/.cargo/env && cargo +1.94.0 check --locked --tests -p inference-core
  exit 0; Finished `dev` profile in 6.42s. This type-checks test code, including the synthetic test, but does not execute inference.
source /home/tala/.cargo/env && cargo +1.94.0 check --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none
  Initial sandbox attempt could not resolve static.crates.io. Retry with approved network access downloaded locked crates but exited 101: `generic-array` build script failed because linker `cc` was not found.
tools/qemu-smoke.sh
  exit 2; `qemu-smoke: qemu-system-aarch64 not found`.
```

At the first attempt, Rust setup and compile-only checks succeeded, while test execution and the AArch64 check were blocked by missing `cc`; the QEMU package install was blocked by noninteractive sudo. Those outcomes were later superseded when the host reported GCC and QEMU installed. The resumed results below distinguish the passing commands from the still-failing stock QEMU wrapper and missing `ipxe-qemu` package.

### Resumed validation after host prerequisites became available

The host later reported `/usr/bin/cc`, `/usr/bin/qemu-system-aarch64`, installed `gcc` 4:13.2.0-7ubuntu1, and `qemu-system-arm` 1:8.2.2+ds-0ubuntu1.20. Their installation provenance was not observable from this session. No source was modified in the upstream checkout; build artifacts remain under its `kernel/target` and workspace `target` directories.

```text
source /home/tala/.cargo/env && cargo +1.94.0 test --locked -p model-format -p tokenizer -p backend-scalar
  Completed successfully. backend-scalar: 11 passed, 1 ignored. model-format: 51 passed, 1 ignored. tokenizer: 25 passed, 0 ignored. No failures.
source /home/tala/.cargo/env && cargo +1.94.0 test --locked -p inference-core synthetic_model_loads_and_runs
  Completed successfully: 1 passed, 0 failed, 120 filtered out; the in-memory scalar inference fixture ran.
source /home/tala/.cargo/env && cargo +1.94.0 check --locked --manifest-path kernel/Cargo.toml --target aarch64-unknown-none
  Completed successfully: `Finished dev profile` in 10.40s.
source /home/tala/.cargo/env && RUSTUP_TOOLCHAIN=1.94.0 tools/qemu-smoke.sh
  Kernel image built. Script failed: `qemu-system-aarch64: failed to find romfile "efi-virtio.rom"`.
timeout 60 qemu-system-aarch64 -M virt,gic-version=3 -cpu cortex-a76 -smp 4 -m 2G -nographic -net none -kernel kernel/target/aarch64-unknown-none/release/bmllm-kernel.img
  Exit 0; printed `BMLLM: SELFTEST PASS`. This is a model-free QEMU virt boot with the default network disabled. It does not validate Nokia hardware.
source /home/tala/.cargo/env && cargo +1.94.0 test --locked --workspace
  Completed successfully with no reported failures. This default workspace run includes extensive host fault-injection and synthetic integration coverage. Tests marked ignored by upstream remained ignored; model, measurement-only, and internet-dependent ignored tests were not enabled.
source /home/tala/.cargo/env && cargo +1.94.0 fmt --all -- --check
  Completed with no formatting differences.
sudo apt-get install -y --no-install-recommends ipxe-qemu
  Exit 1 before apt ran: sudo requires an interactive password. `ipxe-qemu` remains absent.
```

The full workspace run exercised synthetic model fixtures and in-memory model parity without downloading weights. It is a host test result. The direct QEMU boot is emulated self-test evidence. Pretrained-model QEMU inference, performance on Nokia, Android execution, and physical bare-metal execution remain unverified.
