# Known limitations

## Target evidence

- The SoC is SDM660-likely, not conclusively identified. The live DT root identifies SDM636 while Android properties, `qcom,msm-id`, and pinctrl evidence point to SDM660.
- The exact Nokia SKU and physical RAM capacity are unknown. Linux reports 5,872,668 kB usable memory; DT declares larger physical ranges, and public family references list multiple RAM variants.
- Running kernel source commit/config and exact selected DTB are unknown. A public candidate kernel source has matching Linux 4.4.205 and UART compatible, but does not prove runtime provenance.
- Candidate DTB files are not present locally; candidate selector matches are documented static evidence only.
- Complete raw live FDT is inaccessible to the non-root shell, and root access is not permitted.
- The system release/fingerprint properties are mixed across Android 14, Android 11 and Android 10 labels.
- UART output routing and the final GPIO interrupt-map interpretation are not fully confirmed.

## Development environment

- Host has Rust 1.94.0 (`rustfmt`, `clippy`, `llvm-tools`, `aarch64-unknown-none`), GCC, and `qemu-system-aarch64` 8.2.2; `dtc` and `ipxe-qemu` (`efi-virtio.rom`) remain unavailable.
- Portable `no_std` contract crates, a vendored `baremetal.llm` inference subset, and a QEMU `virt` synthetic-inference image pass host and emulator validation, but no Nokia platform adapter (`platform-nokia`) or Nokia-specific hardware driver exists yet.
- No pretrained model weights are present or downloaded; only the deterministic 20,096-byte synthetic GGUF fixture (`tests/fixtures/synthetic_qwen35.gguf`) is checked in.

## Product claims

- No Nokia 7.2 bare-metal boot or inference has been demonstrated.
- Host or QEMU inference, if later completed, will not count as actual-device execution.
- Android userspace execution is not bare metal.
- No performance, thermal or stability result exists for this Nokia device.
