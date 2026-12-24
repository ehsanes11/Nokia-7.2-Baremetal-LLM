# Device tree and kernel source investigation

## Objective

Find the exact device-tree (DT) and kernel source corresponding to this handset's model, SKU, and firmware. The community device-tree repository `TeamWin/android_device_nokia_DDV_sprout` identifies Nokia 7.2 as `DDV_sprout`; treat this as a source lead only.

## Verified handset observations

Read-only Android queries reported:

| Item | Observed value |
|---|---|
| Product/model | Nokia 7.2 |
| Device codename | `DDV_sprout` |
| SoC platform | Qualcomm `sdm660` |
| Android system fingerprint | `Nokia/Daredevil_00WW/DDV_sprout:11/RKQ1.210607.001/00WW_3_690:user/release-keys` |
| Kernel | `Linux localhost 4.4.205-black_caps+ #1 SMP PREEMPT Sun Sep 1 17:56:27 IST 2024 aarch64` |
| Active slot suffix | `_b` |
| Device-tree path | `/sys/firmware/devicetree/base` exists |
| proc device-tree | `/proc/device-tree` symlinks to `/sys/firmware/devicetree/base` |

The property `ro.bootimage.build.fingerprint` returned:

```text
Nokia/Daredevil_00WW/DDV_sprout:10/QKQ1.191014.001/00WW_2_340:user/release-keys
```

This differs from the Android 11 system fingerprint. The discrepancy is unresolved; do not assume it proves that an Android 10 boot image is currently active. Verify the relevant boot/vendor properties and firmware provenance before selecting kernel sources or images.

The command `adb shell cat /proc/cmdline` returned `Permission denied` in the unrooted Android shell. This is a permissions limitation, not evidence of a kernel fault.

## Required evidence

1. Exact model/SKU and product codename from the handset.
2. System, vendor, and boot-image fingerprints/build versions.
3. Kernel version from `adb shell uname -a`.
4. Device-tree model and compatible strings.
5. Kernel source release matching the installed firmware, where available.
6. Relevant boot image format, header version, and vendor_boot/init_boot arrangement, if applicable.

## Safe initial commands

```bash
adb shell uname -a
adb shell getprop ro.product.device
adb shell getprop ro.build.fingerprint
adb shell getprop ro.vendor.build.fingerprint
adb shell getprop ro.boot.hardware
adb shell getprop ro.bootimage.build.fingerprint
adb shell getprop ro.boot.slot_suffix
adb shell ls /sys/firmware/devicetree/base
```

Do not extract proprietary firmware from untrusted sources or commit copyrighted binaries. Keep locally acquired boot/vendor images outside this repository unless redistribution rights are explicit.

## Comparison with upstream baremetal.llm

The upstream bare-metal target is currently specific to Xiaomi POCO F3 (`alioth`). A Nokia port will require more than changing a device codename. Audit at least:

- boot protocol and image format;
- exception level and initial CPU state;
- memory map and reserved regions;
- timer and interrupt controller;
- GIC and SMP startup;
- UART/USB console;
- framebuffer/display path;
- thermal monitoring and shutdown/failsafe path;
- storage access, if used;
- watchdog/reset behavior.

Every feature must be marked as observed, implemented, tested, or unknown. Do not claim support based only on SoC similarity.


## Live Device Tree platform discrepancy

The live Device Tree exists at /sys/firmware/devicetree/base. The handset returned these string properties:

- model: Qualcomm Technologies, Inc. SDM 636 PM660 + PM660L MTP
- compatible: qcom,sdm636-mtp; qcom,sdm636; qcom,mtp

Earlier, Android property ro.board.platform returned sdm660 and the GPU query reported Adreno 512. This is a material discrepancy. Do not choose an SoC target or kernel source until the live Qualcomm MSM ID, board ID, PMIC ID, and matching kernel/device-tree sources are checked. The MTP suffix in the DT model string does not prove the physical handset is an MTP board.

The Device Tree string properties are NUL-terminated binary data, so direct terminal output may contain escaped or non-printable characters. Decode on the Mac with:

```bash
adb exec-out cat /sys/firmware/devicetree/base/model | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/compatible | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/qcom,msm-id | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/qcom,board-id | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/qcom,pmic-id | hexdump -C
```

The current Android release, system fingerprint, vendor fingerprint, and boot-image fingerprint outputs are also inconsistent across the captured sessions. Capture them together before selecting a firmware/kernel baseline. Do not infer the active firmware composition from a single property.
