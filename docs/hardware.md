# Hardware inventory

## Known starting point (not yet device-verified)

| Item | Current value | Evidence/status |
|---|---|---|
| Product | Nokia 7.2 | User-reported handset; exact SKU unknown |
| Device codename | `DDV_sprout` | Listed by the TeamWin Nokia 7.2 device tree; verify on handset |
| SoC | Qualcomm Snapdragon 660 (SDM660) | Project target; current Android `ro.board.platform=sdm660` conflicts with live DT root compatible `qcom,sdm636-mtp`; actual board/DT identity unresolved |
| CPU architecture | ARM64 | Expected from SoC; verify |
| GPU | Qualcomm Adreno 509 | Listed by the TeamWin Nokia 7.2 device tree; verify on handset |
| RAM | 4 GB listed by TeamWin device tree; handset variant still unverified | Current Linux `MemTotal` is 5,872,668 kB and DT declares two larger ranges; actual physical SKU remains unverified |
| Android build | Unknown | Collect build fingerprint |
| Bootloader state | User reports unlocked | Must verify with Fastboot |
| Storage/partition layout | Unknown | Do not write or modify |

## Host inventory

Record the Linux host used for build and analysis:

```bash
uname -a
cat /etc/os-release
rustc --version 2>/dev/null || true
cargo --version 2>/dev/null || true
qemu-system-aarch64 --version 2>/dev/null || true
```

## Read-only Android inventory

With Android booted and USB debugging authorized:

```bash
adb devices -l
adb shell getprop ro.product.manufacturer
adb shell getprop ro.product.model
adb shell getprop ro.product.device
adb shell getprop ro.product.name
adb shell getprop ro.build.fingerprint
adb shell getprop ro.boot.hardware
adb shell getprop ro.soc.model
adb shell getprop ro.boot.slot_suffix
adb shell cat /proc/meminfo | head -n 5
```

Some properties may be blank or unavailable depending on firmware. Save output only after redacting serial numbers, account identifiers, and other personal data.

## Read-only Fastboot inventory

Enter bootloader mode only through the normal Android reboot path:

```bash
adb reboot bootloader
fastboot devices
fastboot getvar product
fastboot getvar unlocked
fastboot getvar secure
fastboot getvar current-slot
```

Fastboot implementations differ; an unsupported variable is not proof of a particular state. Record the exact output and error text.

Return to Android with:

```bash
fastboot reboot
```

Do not run flash, erase, format, set-active, or other write commands.

## Evidence log

For every reported fact, record:
- exact command or source URL;
- date collected;
- handset model/SKU (redacted where needed);
- whether the result was observed on this handset or inferred from a public source.

## Current host and Android capture — 2026-12-29

This capture was made from Ubuntu host `tala` using ADB in the host execution context. The ADB shell was Android uid 2000 (`shell`); no root shell was used. See `logs/phase-0-host-capture.txt` for sanitized command output. Device serials and the serial-bearing portions of boot arguments are omitted.

| Item | Current observation | Status |
|---|---|---|
| Host OS | Ubuntu 24.04.5 LTS, x86_64, kernel `6.8.0-163-generic` | VERIFIED |
| Host tools | Git 2.43.0; ADB 1.0.41 / platform-tools 34.0.4-debian; `dtc`, `rustc`, `cargo`, and `qemu-system-aarch64` not found | VERIFIED |
| Android identity properties | Manufacturer HMD Global; model Nokia 7.2; device `DDV_sprout`; product `Daredevil_00WW` | VERIFIED |
| Build identity | `ro.build.version.release=14`, SDK 34, build ID `AP2A.240805.005`, LineageOS `21.0-20240901-UNOFFICIAL-Daredevil`, patch level `2024-08-05` | VERIFIED |
| Build fingerprint | `Nokia/Daredevil_00WW/DDV_sprout:11/RKQ1.210607.001/00WW_3_690:user/release-keys` | VERIFIED; contradicts the version/SDK and LineageOS properties above |
| SoC properties | `ro.board.platform=sdm660`; `ro.soc.model`, `ro.soc.manufacturer`, and `ro.hardware.chipname` are empty | VERIFIED |
| Device Tree root | Model says `Qualcomm Technologies, Inc. SDM 636 PM660 + PM660L MTP`; compatible strings are `qcom,sdm636-mtp`, `qcom,sdm636`, `qcom,mtp` | VERIFIED; conflicts with `ro.board.platform=sdm660` and the project target |
| CPU topology | CPUs 0–7 online; two package IDs with four core IDs each (0–3 in each package) | VERIFIED |
| CPU frequency policy | CPUs 0–3 report max 1,843,200 kHz; CPUs 4–7 report max 2,208,000 kHz | VERIFIED |
| Memory | `/proc/meminfo` reports `MemTotal: 5872668 kB` (about 5.60 GiB usable by Linux) | VERIFIED; physical SKU/capacity remains INFERRED/UNKNOWN |
| Kernel | `4.4.205-black_caps+`, ARM64, build timestamp `Sun Sep 1 17:56:27 IST 2024` | VERIFIED |
| Runtime kernel configuration | `/proc/config.gz` readable; ARM64, SMP, 8 CPUs, HZ=100, OF flattened tree, GIC/GICv3, ARM architectural timer, and `CONFIG_SERIAL_MSM_HS=y`; `CONFIG_SERIAL_MSM` unset | VERIFIED |
| Boot slot / verified boot | `ro.boot.slot_suffix=_b`, `ro.boot.verifiedbootstate=orange`, `ro.boot.flash.locked=0` | VERIFIED as Android boot properties; current Fastboot verification was not performed |
| Device Tree access | `/proc/device-tree` points to `/sys/firmware/devicetree/base`, which is readable. `/sys/firmware/fdt` is mode `0400` and inaccessible to the shell uid | VERIFIED |

The Android system release and fingerprint conflict is unresolved. The root Device Tree's SDM636 identity also conflicts with Android's `sdm660` board property and earlier repository captures that described an SDM660 live root. Do not choose one value as authoritative or derive a bare-metal SoC target from this mixed identity evidence. The memory report is Linux-usable RAM, not a reliable marketing-capacity/SKU identifier.
