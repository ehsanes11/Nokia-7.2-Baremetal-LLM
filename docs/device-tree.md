# Device tree and kernel source investigation

## Objective

Find the exact device-tree (DT) and kernel source corresponding to this handset's model, SKU, and firmware. The community device-tree repository `TeamWin/android_device_nokia_DDV_sprout` identifies Nokia 7.2 as `DDV_sprout`; treat this as a source lead only.

## Verified handset observations

Read-only Android queries reported:

| Item | Observed value |
|---|---|
| Product/model | Nokia 7.2 |
| Device codename | `DDV_sprout` |
| LineageOS build | `21.0-20240901-UNOFFICIAL-Daredevil` |
| LineageOS version property | `21.0` |
| Android release property | `14` |
| Android system fingerprint | `Nokia/Daredevil_00WW/DDV_sprout:11/RKQ1.210607.001/00WW_3_690:user/release-keys` |
| Android property `ro.board.platform` (earlier query) | `sdm660` |
| Kernel | `Linux localhost 4.4.205-black_caps+ #1 SMP PREEMPT Sun Sep 1 17:56:27 IST 2024 aarch64` |
| Active slot suffix | `_b` |
| Device-tree path | `/sys/firmware/devicetree/base` exists |
| proc device-tree | `/proc/device-tree` symlinks to `/sys/firmware/devicetree/base` |

The LineageOS build identifier and release property indicate an unofficial LineageOS 21 build based on Android 14. Do not confuse the Android release value `14` with LineageOS major version `14`.

The system fingerprint reports an Android 11-era build identifier, while the Android release property reports 14. This likely reflects a fingerprint inherited or overridden by the custom ROM build; the fingerprint alone must not be used to infer the active Android release.

The property `ro.vendor.build.fingerprint` returned:

```text
Nokia/Daredevil_00WW/DDV_sprout:10/QKQ1.191014.001/00WW_2_340:user/release-keys
```

The vendor fingerprint identifies an Android 10-era Nokia vendor build. This is plausible for a custom ROM using an older vendor partition, but the precise firmware composition remains to be verified.

The property `ro.bootimage.build.fingerprint` returned the same Android 10-era fingerprint in an earlier query. Do not assume that this proves the active boot image is Android 10; verify image provenance and partition contents before selecting sources or images.

## Live Device Tree platform discrepancy

The live Device Tree exists at `/sys/firmware/devicetree/base`. The handset returned these string properties:

- model: Qualcomm Technologies, Inc. SDM 636 PM660 + PM660L MTP
- compatible: `qcom,sdm636-mtp`; `qcom,sdm636`; `qcom,mtp`

Earlier, Android property `ro.board.platform` returned `sdm660` and the GPU query reported Adreno 512. This is a material discrepancy. Do not choose an SoC target or kernel source until the live Qualcomm MSM ID, board ID, PMIC ID, and matching kernel/device-tree sources are checked. The MTP suffix in the DT model string does not prove the physical handset is an MTP board.

The Device Tree string properties are NUL-terminated binary data, so direct terminal output may contain escaped or non-printable characters. Decode on the Mac with:

```bash
adb exec-out cat /sys/firmware/devicetree/base/model | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/compatible | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/qcom,msm-id | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/qcom,board-id | hexdump -C
adb exec-out cat /sys/firmware/devicetree/base/qcom,pmic-id | hexdump -C
```

The command `adb shell cat /proc/cmdline` returned `Permission denied` in the unrooted Android shell. This is a permissions limitation, not evidence of a kernel fault.

## Required evidence

1. Exact model/SKU and product codename from the handset.
2. Current system, vendor, and boot-image fingerprints/build versions captured together.
3. Kernel source release matching the installed LineageOS build, where available.
4. Device-tree model and compatible strings, decoded as NUL-separated strings.
5. Qualcomm MSM ID, board ID, and PMIC ID from the live DT.
6. Relevant boot image format, header version, and vendor_boot/init_boot arrangement, if applicable.

## Safe initial commands

```bash
adb shell uname -a
adb shell getprop ro.product.device
adb shell getprop ro.lineage.version
adb shell getprop ro.build.version.release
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
