# Bootloader reconnaissance

## Verified device and host

The handset is identified by Android properties as:

- Product/model: Nokia 7.2
- Device codename: `DDV_sprout`
- Product build: `Daredevil_00WW`
- SoC platform: Qualcomm `sdm660`
- Android build: Android 11, `RKQ1.210607.001/00WW_3_690`
- Host OS used for reconnaissance: macOS (Darwin 22.6.0, x86_64)
- Host tools: ADB 37.0.3 and Fastboot 37.0.3

Do not commit device serial numbers, IMEI, unlock tokens, or other unique identifiers.

## Verified read-only Fastboot results

Commands executed:

```bash
fastboot devices
fastboot getvar product
fastboot getvar unlocked
fastboot getvar secure
fastboot getvar current-slot
```

Observed results:

| Variable | Result |
|---|---|
| product | `Nokia7.2` |
| unlocked | `yes` |
| secure | `yes` |
| current-slot | `b` |

The bootloader reports itself as unlocked. The `secure: yes` value is a separate Fastboot variable and does not contradict `unlocked: yes`; do not infer the complete verified-boot policy from this variable alone.

Android-side properties also reported:

| Property | Result |
|---|---|
| `ro.boot.verifiedbootstate` | `orange` |
| `ro.boot.flash.locked` | `0` |
| `ro.hardware` | `qcom` |
| `ro.board.platform` | `sdm660` |

## Verified A/B partition layout

Read-only commands:

```bash
fastboot getvar partition-size:boot_a
fastboot getvar partition-size:boot_b
fastboot getvar partition-size:dtbo_a
fastboot getvar partition-size:dtbo_b
fastboot getvar partition-size:vbmeta_a
fastboot getvar partition-size:vbmeta_b
fastboot getvar has-slot:boot
fastboot getvar has-slot:dtbo
fastboot getvar has-slot:vbmeta
```

Observed results:

| Partition | Size (hex) | Size |
|---|---:|---:|
| boot_a | `0x4000000` | 64 MiB |
| boot_b | `0x4000000` | 64 MiB |
| dtbo_a | `0xA00000` | 10 MiB |
| dtbo_b | `0xA00000` | 10 MiB |
| vbmeta_a | `0x10000` | 64 KiB |
| vbmeta_b | `0x10000` | 64 KiB |

Fastboot reports `has-slot: yes` for boot, dtbo, and vbmeta. The active slot at the time of inspection was `b`.

## Android boot-property and access observations — 2026-12-24

The following read-only Android-side queries were executed:

```sh
getprop ro.boot.bootdevice
getprop ro.boot.hardware
getprop ro.boot.slot_suffix
getprop ro.bootmode
getprop ro.boot.verifiedbootstate
cat /proc/cmdline
cat /proc/bootconfig
```

Results:

| Query | Result |
|---|---|
| `ro.boot.bootdevice` | `c0c4000.sdhci` |
| `ro.boot.hardware` | `qcom` |
| `ro.boot.slot_suffix` | `_b` |
| `ro.bootmode` | `unknown` |
| `ro.boot.verifiedbootstate` | `orange` |
| `/proc/cmdline` | `Permission denied` |
| `/proc/bootconfig` | Not accessible (file absent or access unavailable) |

The `ro.boot.bootdevice` property identifies the boot-device controller path as reported by Android; it does not by itself prove the exact physical storage topology or bootloader sequence. The denial reading `/proc/cmdline` is a shell permission restriction, not evidence that the kernel command line is empty. The bootconfig result is inconclusive because the command suppressed errors and reported only that the content was unavailable.

## Boot partition block-device mappings — 2026-12-24

Read-only command:

```sh
ls -l /dev/block/by-name/boot*
```

Observed symlinks:

| Partition alias | Block device |
|---|---|
| `/dev/block/by-name/boot_a` | `/dev/block/mmcblk0p13` |
| `/dev/block/by-name/boot_b` | `/dev/block/mmcblk0p14` |

These results establish the Android-visible block-device aliases for the two boot slots. They do not establish the contents or exact image format of either partition. The active slot remains `b` according to the previously observed boot properties/Fastboot output. No raw partition data has been read or modified.

## Safety and next steps

All checks recorded here are read-only. No partition has been flashed, erased, formatted, or modified as part of this reconnaissance.

Do not run `fastboot flash`, `fastboot erase`, `fastboot format`, `fastboot set_active`, or boot an unvalidated image. Before any experimental boot, establish a device-specific recovery path and verify the exact boot image format, kernel configuration, device tree, boot chain, and partition compatibility.

The next investigation should remain read-only: identify the boot image format and collect device-tree/kernel information through supported Android interfaces or trusted device-specific sources. Do not assume that an unlocked bootloader alone makes a bare-metal payload bootable.
