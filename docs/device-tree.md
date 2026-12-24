# Device tree and kernel source investigation

## Objective

Find the exact device-tree (DT) and kernel source corresponding to this handset's model, SKU, and Android firmware. The community device-tree repository `TeamWin/android_device_nokia_DDV_sprout` identifies Nokia 7.2 as `DDV_sprout`. Treat this as a source lead only; confirm the exact codename and SKU on the handset before using any device files.

## Required evidence

1. Exact model/SKU and product codename from the handset.
2. Android build fingerprint and vendor/build version.
3. Kernel version from `adb shell uname -a`.
4. Device-tree compatibility and board identifiers from trusted sources or extracted read-only images.
5. Kernel source release matching the installed firmware, where available.
6. Relevant boot image format, header version, and vendor_boot/init_boot arrangement, if applicable.

## Safe initial commands

```bash
adb shell uname -a
adb shell getprop ro.product.device
adb shell getprop ro.build.fingerprint
adb shell getprop ro.boot.hardware
adb shell getprop ro.bootimage.build.fingerprint
```

Do not extract proprietary firmware from untrusted sources or commit copyrighted binaries. Keep any locally acquired boot/vendor images outside this repository unless redistribution rights are explicit.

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
