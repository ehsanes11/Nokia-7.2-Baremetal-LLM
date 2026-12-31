# Phase 0 — kernel and Device Tree provenance

**Date:** 2026-12-29

## Running kernel evidence

Live Android reports:

```text
Linux version 4.4.205-black_caps+ #1 SMP PREEMPT Sun Sep 1 17:56:27 IST 2024
(nobody@android-build) (gcc version 4.9.x 20150123) aarch64
```

Android properties identify an unofficial LineageOS 21 display build dated 2024-09-01 (`AP2A.240805.005`). System/product fingerprints retain Android 11-era Nokia strings; vendor, boot image and ODM fingerprints retain Android 10-era Nokia strings. These properties show a mixed build-property set but do not authenticate the running kernel binary.

## Public kernel source candidate

The public repository `Nokia-SDM660/android_kernel_nokia_FIH-SDM660` was inspected by read-only GitHub API calls. Its default branch is `android-13.0-CLANG`. The previously cited commit `93d5001a0f1ec788dcfaaeca429e19b27fd67f2a` exists, is dated 2022-10-19, and its `Makefile` declares Linux `4.4.205`. At that commit, `drivers/tty/serial/msm_serial_hs.c` declares compatible `qcom,msm-hsuart-v14`, matching the live UART compatible and driver family.

This is **source-family/version corroboration**, not exact provenance. The commit predates the handset's 2024 kernel build by nearly two years; its Makefile has no `black_caps` suffix, and no build ID, source commit, config hash, or reproducible image hash ties it to the running kernel. The project must not call this the exact running kernel source.

### Longcheer candidate and selector comparison

DDV is identified as a Longcheer device in the Nokia source organization, and a separate public [`android_kernel_nokia_LC-SDM660`](https://github.com/Nokia-SDM660/android_kernel_nokia_LC-SDM660) repository describes itself as Longcheer SDM636/660 source. Its `android-15.0-GCC` branch head inspected on 2026-12-29 is `b3b44952020ec5b90fc126cb32346a60118739c0`, dated 2023-11-12. The Makefile declares 4.4.205, matching the running release number, but not its `black_caps+` local suffix or 2024 build date.

In that exact source revision, `sdm636-mtp.dts` matches the live root model, compatible values, board selector, and all three PMIC records. It includes `sdm636.dtsi`, which declares MSM ID 345 (`0x159`). The same tree's `sdm660.dtsi` declares MSM ID 317 (`0x13d`), matching the live MSM selector; `sdm660-mtp.dts` has an SDM660 root compatible but shares the same board and PMIC selectors. Therefore the live exported DT combines root fields that match the SDM636 MTP source with a SoC selector that matches SDM660 source. The cause could be a customized or overlaid source, later property modification, stale/mixed DTB, or a different source revision. There is no evidence to choose among these. This candidate is stronger than the previously inspected FIH source family for DDV, but still is not the exact running source.

References:

- [Kernel repository](https://github.com/Nokia-SDM660/android_kernel_nokia_FIH-SDM660)
- [Inspected candidate commit](https://github.com/Nokia-SDM660/android_kernel_nokia_FIH-SDM660/commit/93d5001a0f1ec788dcfaaeca429e19b27fd67f2a)
- [Candidate serial driver at that commit](https://github.com/Nokia-SDM660/android_kernel_nokia_FIH-SDM660/blob/93d5001a0f1ec788dcfaaeca429e19b27fd67f2a/drivers/tty/serial/msm_serial_hs.c)

## Device Tree evidence

The readable live exported DT reports root compatible `qcom,sdm636-mtp`, MSM selector `<0x13d 0>`, board selector `<8 0>`, and the three PMIC selector tuples captured in `docs/phase-0-live-reconnaissance.md`. The enabled UART node uses the SDM660-style pinctrl controller compatible `qcom,sdm660-pinctrl`. This tree is internally mixed; the raw FDT is not accessible to the non-root Android shell and root use is prohibited.

The older static analysis describes four concatenated DTB candidates extracted from an Android 9-era OTA archive: candidates 1/2 are SDM636 with MSM ID `<0x159 0>`; candidates 3/4 are SDM660 with `<0x13d 0>`. Static records say 3/4 also match the live board and PMIC selectors. The candidate DTB/DTS files are absent under the current repository and `/home/tala`, so this pass could not re-hash, decompile, compare, or validate them. The earlier archive's unusual future-dated metadata and unclear signer remain provenance concerns; candidate matching is not authenticity evidence.

No exact match has been established between the current exported tree, candidate DTBs 3/4, the running kernel image, and a trusted source tree. The bootloader-selected DTB is **UNKNOWN**.

### Public DDV board configuration corroboration

The public Nokia DDV device configuration's `lineage-24.0` `BoardConfig.mk` sets `TARGET_BOOTLOADER_BOARD_NAME := sdm660` and inherits `device/nokia/sdm660-common/BoardConfigCommon.mk` ([source](https://github.com/nokia-msm8998/android_device_nokia_DDV/blob/lineage-24.0/BoardConfig.mk)). This is **confirmed static** evidence that this DDV software branch is configured for the SDM660 common platform. It does not identify the source revision, build manifest, or selected DTB for the reported LineageOS 21 image installed on the inspected handset. The live DT root compatible remains in contradiction and is not reclassified.

## Provenance questions to close

1. Locate a trusted source/build manifest for the installed LineageOS 21 build without downloading or installing firmware; the live version string and public package listing match by date/name only.
2. Identify the exact kernel source commit and config used for `4.4.205-black_caps+`; the Longcheer source candidate matches the 4.4.205 release number only.
3. Obtain candidate DTBs only from a source whose origin and checksum/signature can be verified; do not use the suspicious archive as a trusted image.
4. Reconcile the live root's SDM636 compatible string with its SDM660 MSM selector, SDM660 pinctrl, and Android `sdm660` property.
5. Keep the live FDT inaccessible unless root access is separately authorized. No root or partition access is part of this work.
