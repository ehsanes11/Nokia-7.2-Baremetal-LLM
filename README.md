# Nokia 7.2 Bare-Metal LLM Port

Research project to evaluate whether the `baremetal.llm` Rust inference kernel can be ported to the Nokia 7.2 (community codename lead: `DDV_sprout`).

> **Status: reconnaissance only.** No Nokia 7.2 port is claimed to work. The upstream project's bare-metal phone target is the Xiaomi POCO F3 (`alioth`); this repository tracks the separate investigation required for Nokia 7.2.

## Goals

1. Identify the exact handset variant, firmware, boot chain, and board identifiers.
2. Collect read-only hardware and bootloader information.
3. Locate and verify device-tree and kernel sources for this exact variant.
4. Compare required drivers and platform assumptions with upstream `baremetal.llm`.
5. Build and test incrementally, starting with host/QEMU validation.
6. Only consider a RAM-only boot after a device-specific image and recovery plan have been reviewed.

## Safety rules

- Do not run `fastboot flash`, `fastboot erase`, `fastboot format`, `fastboot set_active`, or partition-writing commands during reconnaissance.
- Do not assume that a bootloader is unlocked because it was described as unlocked; verify state using read-only commands.
- Do not use another model's boot image, DTB, vendor firmware, or partition layout.
- Preserve original boot/vendor images and device data before any future device experiment.
- Keep secrets, serial numbers, IMEIs, unlock credentials, proprietary firmware, and personal data out of Git history.
- A RAM-only boot is not automatically risk-free. It must be reviewed against the exact device and bootloader first.

## Repository layout

- `docs/hardware.md` — device identification and hardware inventory
- `docs/bootloader.md` — read-only bootloader reconnaissance
- `docs/device-tree.md` — device-tree/source investigation
- `docs/porting-roadmap.md` — staged engineering plan
- `crates/arm64-boot-contract` — generic AArch64/FDT entry validation and memory interval planning
- `crates/fdt-memory-map` — bounded FDT RAM and reservation parser
- `crates/arm64-feature-policy` — pure feature-register decoding and conservative dispatch policy
- `crates/portable-runtime` — FDT-to-memory-plan integration and bounded physical-region allocation
- `qemu/kernel` — QEMU `virt` ARM64 image that consumes the validated memory plan and runs a deterministic synthetic GGUF through tokenizer, scalar prefill, and decode
- `vendor/baremetal-llm-core` — license-preserving pinned upstream model/tokenizer/inference subset used by the QEMU fixture
- `scripts/generate-synthetic-model-fixture.sh` and `scripts/qemu-memory-smoke.sh` — deterministic fixture generation and offline QEMU inference validation
- `logs/` — sanitized command output and test records
- `scripts/` — reproducible, non-destructive helper scripts
- `scripts/validate-portable-crates.sh` — offline format, host-test, Clippy, and AArch64-check runner for the portable contract crates
- `kernel/` — future porting work; currently empty

## First milestone

Complete the read-only inventory in [docs/hardware.md](docs/hardware.md) and [docs/bootloader.md](docs/bootloader.md). Do not attempt to boot a custom image yet.

## Upstream

- [quanliew28/baremetal.llm](https://github.com/quanliew28/baremetal.llm)
- [Upstream quick start](https://github.com/quanliew28/baremetal.llm/blob/main/docs/QUICKSTART.md)
- [Upstream compatibility](https://github.com/quanliew28/baremetal.llm/blob/main/docs/COMPATIBILITY.md)

## License

This repository's original documentation and scripts are provided under the MIT License. Third-party source code and firmware retain their own licenses. See [LICENSE](LICENSE).
