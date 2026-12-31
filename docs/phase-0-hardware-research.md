# Phase 0 — hardware compatibility research

**Date:** 2026-12-29

**Device under inspection:** Nokia 7.2, `DDV_sprout`

**Access:** ADB shell uid 2000; read-only. No root or bootloader-mode operation.

## Executive assessment

Current evidence remains **inconclusive between SDM636 and SDM660**. Android reports `ro.board.platform=sdm660`, and the live MSM selector `<0x13d 0>` matches the SDM660 base DTSI in a public Longcheer kernel candidate. However, that candidate's `sdm636-mtp.dts` exactly matches the live root model, compatible list, board ID, and PMIC records; its included SDM636 base DTSI declares the other MSM selector, `<0x159 0>`. This is a direct mixed-identity contradiction, not a resolved identity. Treat SDM660 as a working hypothesis only; do not claim the physical SoC is verified.

The project is not ready to use the upstream POCO F3 board layer. The strongest current work is portable CPU inference design, not hardware initialization.

## Findings

| Finding | Classification | Evidence and limits |
|---|---|---|
| Android product is Nokia 7.2 / `DDV_sprout` / `Daredevil_00WW`. | Confirmed live | Android properties and ADB enumeration; serial omitted |
| `ro.board.platform=sdm660`, `ro.boot.hardware=qcom`. | Confirmed live | `getprop` |
| Root DT model/compatible identify SDM636 MTP. | Confirmed live | `/proc/device-tree/model` and `compatible` |
| `qcom,msm-id=<0x13d 0>`, `qcom,board-id=<8 0>`, and the three recorded PMIC tuples. | Confirmed live | Byte-level DT properties, decoded big-endian |
| Candidate DTBs 3/4 are SDM660-labelled and record matching MSM/board/PMIC selectors; candidates 1/2 use MSM ID `<0x159 0>` and do not match live MSM ID. | Confirmed static | Existing `docs/bootloader.md` analysis; candidate DTBs are absent locally and were not re-read |
| Public Longcheer source at branch head `b3b44952020ec5b90fc126cb32346a60118739c0` declares 4.4.205; its `sdm636-mtp.dts` matches the live DT root/board/PMIC fields while `sdm636.dtsi` declares MSM 345 and `sdm660.dtsi` declares MSM 317. | Confirmed static | Read-only GitHub API inspection; exact source files and branch head are linked in `docs/boot-contract.md`; source predates installed build and is not proven to match it |
| The actual SoC is SDM660. | Inference | Multiple Android/selector/pinctrl clues agree, but root DT conflicts; no silicon ID source independently validates the interpretation |
| Eight CPUs are present/online, exposed as two four-core package IDs. | Confirmed live | `/sys/devices/system/cpu` |
| CPU architecture is ARMv8-A / AArch64. | Confirmed live | Kernel is `aarch64`; each `/proc/cpuinfo` stanza reports architecture 8 |
| Qualcomm implementer `0x51`; CPU part IDs `0x801` for CPUs 0–3 and `0x800` for CPUs 4–7. | Confirmed live | `/proc/cpuinfo`; exact Qualcomm core marketing names not independently established |
| Advanced SIMD / NEON is available. | Confirmed live | `asimd` appears in each core's Linux `Features` field |
| Dot-product SIMD (`asimddp`) is available to this kernel. | Unknown / not advertised | No `asimddp` token appears in the live feature lists. Do not compile/use a dot-product-only path without a stronger runtime probe |
| `MemTotal=5,872,668 kB`. | Confirmed live | `/proc/meminfo`; Linux-usable memory, not a SKU label |
| DT declares RAM at `0x80000000` size `0x80000000` and `0x100000000` size `0xfd8c0000`. | Confirmed live | Two `/memory/reg` tuples decoded using root two-address/two-size-cell widths |
| Device has about 6 GiB physical RAM. | Inference | DT-declared ranges and Linux MemTotal are consistent with that scale, but reservation/firmware accounting and SKU are unresolved |
| Public Nokia 7.2 reference listings identify SDM660, Kryo 260, and Adreno 509; some list a 4 GB variant. | Confirmed static | TeamWin device tree page; it does not identify this individual handset's SKU |
| GPU on this unit is Adreno 509. | Inference | Nokia 7.2 family reference only; no live GPU ID read was collected |
| GIC is `arm,gic-v3`, root interrupt parent phandle 1, three interrupt cells. | Confirmed live | Exported DT |
| PSCI is `arm,psci-1.0`, method `smc`; runtime config enables `CONFIG_ARM_PSCI_FW=y`. | Confirmed live | Exported DT and readable `/proc/config.gz` |
| Architected timer node exists (`arm,armv8-timer`); timer IRQ bytes are present in DT. | Confirmed live | Exported DT; frequency and all interrupt semantics have not been fully validated in this report |
| Enabled UART is `c1af000`, `qcom,msm-hsuart-v14`, driver `msm_serial_hs`; other inspected UART nodes are disabled. | Confirmed live | DT and sysfs; runtime suspended, no active console listed |
| UART pinctrl phandle `0xe1` resolves to `qcom,sdm660-pinctrl`, an interrupt controller with two interrupt cells and two GPIO cells. | Confirmed live | Phandle traversal through readable exported DT |
| UART map entries 0/1 map to GIC specifiers `<0 113 0>` / `<0 239 0>`. | Confirmed live, decoded | 16-cell map and GIC cell widths; values are GIC specifiers, not Linux IRQ numbers |
| UART map entry 2 likely maps GPIO 17 with flags 0. | Inference | Remaining cells `<0x11 0>` fit pinctrl's two interrupt cells only if its parent address-cell count is zero; property is absent from exported node |
| Current Android system reports 14 / SDK 34 / LineageOS 21; fingerprint properties still carry older Nokia Android 11 and Android 10 partition fingerprints. | Confirmed live | `getprop`; property mismatch cause is unknown |
| The live Lineage version/incremental identify `21.0-20240901-UNOFFICIAL-Daredevil`; a public project listing has a matching 2024-09-01 package name. | Confirmed live version string; confirmed static listing; installed artifact match is Inferred | No package download, signature check, source manifest, or binary digest comparison |
| Runtime SELinux enforcement mode. | Unknown | `getenforce` denied to shell; `ro.boot.selinux=permissive` is a boot property only |
| Complete live FDT / raw DTB hash. | Inaccessible | `/sys/firmware/fdt` is mode `0400`; root access is prohibited |
| Exact bootloader-selected DTB and physical SKU. | Unknown | No raw FDT or read-only selector handoff record accessible |

## Hardware implications

The `asimd` flag supports a portable ARM64 NEON backend. Dot-product instructions must remain disabled unless verified by a runtime ID-register probe or a supported kernel feature flag. CPU part values and topology should be recorded verbatim until matched to a trusted SDM660 source.

The memory evidence supports planning a constrained model session, but it is not a safe bare-metal heap map. The DT also includes modem, DSP, WLAN, splash, and other reserved regions, and dynamic pools are not fully accounted for. A bare-metal allocator cannot be derived from `MemTotal` alone.

The live UART is not confirmed as a physical console. Its node is enabled and bound, but the boot arguments mention a different UART address/name, the enabled UART runtime is suspended, and no active console is listed. Do not design early boot logging around this UART until console handoff/pin exposure is proved.

## External reference and source quality

- [TeamWin DDV_sprout device tree](https://github.com/TeamWin/android_device_nokia_DDV_sprout) identifies the Nokia 7.2 family as SDM660 with Kryo 260 and Adreno 509. This is family-level static evidence, not a live unit measurement.
- The more relevant public Longcheer kernel candidate and the exact SDM636/SDM660 source-selector comparison are recorded in [boot-contract.md](boot-contract.md). Its version and matching DTS text make it useful source evidence but not exact installed-kernel provenance.
- The public [Nokia DDV Lineage device configuration](https://github.com/nokia-msm8998/android_device_nokia_DDV/blob/lineage-24.0/BoardConfig.mk) sets `TARGET_BOOTLOADER_BOARD_NAME := sdm660` and inherits the Nokia `sdm660-common` board configuration. This independently corroborates the SDM660 software target for DDV in that source branch. It is newer than the handset's reported LineageOS 21 build, is not the running build manifest, and cannot by itself establish the silicon or booted DTB on this unit.
- The [Nokia-SDM660 kernel source repository](https://github.com/Nokia-SDM660/android_kernel_nokia_FIH-SDM660) is a public source candidate for the FIH SDM630/636/660 platform. Its existence does not prove the running image came from it.
- No firmware archive was downloaded or opened during this pass. The earlier candidate DTB record came from an archive whose provenance concerns are documented in `docs/bootloader.md`.

## Phase 0 exit assessment

The compatibility report is now specific enough to say SDM660 is the leading target hypothesis and NEON/ARM64 are live-confirmed. Phase 0 remains **open** because exact physical SoC/board identity, selected DTB, kernel commit/config provenance, SKU/RAM variant, and UART console routing are not all established. These uncertainties affect low-level initialization and cannot be papered over by a successful host build.
