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


## Boot block-device metadata and boot properties — 2026-12-24

Read-only command:

```sh
ls -l /dev/block/mmcblk0p13
ls -l /dev/block/mmcblk0p14
getprop | grep -iE "boot|slot|vbmeta|avb"
```

The block-device nodes were reported as:

| Device | Type / major:minor | Permissions |
|---|---|---|
| `/dev/block/mmcblk0p13` | block, 179:13 | `brw-------` |
| `/dev/block/mmcblk0p14` | block, 179:14 | `brw-------` |

The root-only mode (`0600`) explains why an unprivileged Android shell cannot read these raw block devices. No attempt was made to bypass permissions or read their contents.

Relevant non-unique boot properties observed:

| Property | Result |
|---|---|
| `ro.boot.avb_version` | `1.3` |
| `ro.boot.baseband` | `msm` |
| `ro.boot.boardid` | `1` |
| `ro.boot.bootdevice` | `c0c4000.sdhci` |
| `ro.boot.bootreason` | `bootloader` |
| `ro.boot.console` | `ttyMSM0` |
| `ro.boot.dtbo_idx` | `0` |
| `ro.boot.flash.locked` | `0` |
| `ro.boot.hardware` | `qcom` |
| `ro.boot.slot_suffix` | `_b` |
| `ro.boot.verifiedbootstate` | `orange` |
| `ro.bootimage.build.date` | `Wed Jun 3 03:32:03 CST 2020` |
| `ro.bootimage.build.date.utc` | `1591126323` |
| `ro.bootimage.build.fingerprint` | Nokia Daredevil Android 10-era fingerprint |
| `ro.bootloader` | `unknown` |
| `ro.bootmode` | `unknown` |
| `ro.product.ab_ota_partitions` | `boot,dtbo,system,vbmeta,vendor` |
| `ro.boot.selinux` | `permissive` |

Security note: `ro.boot.selinux=permissive` indicates the boot property reports SELinux permissive mode. This is a security concern for a device intended for development or network-connected experiments. It is not evidence by itself of the exact runtime enforcement state for every process; confirm with `getenforce` in a separate read-only check. Do not weaken security further.

The boot-image fingerprint/date is from 2020 and identifies an Android 10-era boot image build, while the installed system is a later custom LineageOS build. This is a useful provenance clue, not proof of the exact currently loaded boot image binary or its format.

The console property `ttyMSM0` is a kernel console naming clue. It does not prove that the UART pins are physically exposed or accessible on the handset.

**Privacy:** the raw property dump also contained device-unique serial identifiers. They are intentionally excluded from this repository and should not be posted publicly.

## Safety and next steps

All checks recorded here are read-only. No partition has been flashed, erased, formatted, or modified as part of this reconnaissance.

Do not run `fastboot flash`, `fastboot erase`, `fastboot format`, `fastboot set_active`, or boot an unvalidated image. Before any experimental boot, establish a device-specific recovery path and verify the exact boot image format, kernel configuration, device tree, boot chain, and partition compatibility.

The next investigation should remain read-only: verify runtime SELinux mode with `getenforce`, and identify boot image format using trusted, non-destructive sources or a host-side copy obtained through an explicitly authorized and safe method. Do not assume that an unlocked bootloader alone makes a bare-metal payload bootable.


## SELinux status and Android security patch — 2026-12-24

Read-only commands:

```sh
getenforce
getprop ro.build.version.security_patch
```

Observed results:

| Query | Result |
|---|---|
| `getenforce` | `Couldn't get enforcing status: Permission denied` |
| `ro.build.version.security_patch` | `2024-08-05` |

The runtime SELinux enforcement state remains **unverified**. The earlier `ro.boot.selinux=permissive` property is a boot-reported property, but the direct `getenforce` query was denied, so do not state that the active runtime state has been confirmed.

The Android security patch property reports 2024-08-05. This is the patch level advertised by the installed system, not an independent audit of all vendor firmware or bootloader components.

No security settings were changed. Do not attempt to bypass the permission restriction or disable SELinux.


## Host-side boot image analysis tools — 2026-12-24

On the macOS host, the following tool lookups were run:

```sh
which magiskboot
which unpack_bootimg
which mkbootimg
which avbtool
```

All four commands returned `not found`. Therefore none of these executable names is currently available through the host shell's `PATH`. This does not prove that no equivalent tools or scripts exist elsewhere on the Mac.

No tools were installed and no device or partition was modified. The next safe route is to locate an authentic ROM package or boot image already available to the user, verify its provenance and checksum, then use trusted host-side parsers to inspect a copy. Do not obtain a boot image by reading the raw phone block device without an explicitly authorized, safe acquisition method.


## Local firmware archive and patched boot image discovery — 2026-12-24

The macOS host search found these files under `~/Downloads/nokia root`:

- `DDV-1390-0-00WW-B01-update_enchanted.zip`
- `833c052838239419faa9a4510da474c8b0caf7e3.zip`
- `magisk_patched-30700_aTLIJ.img`

Read-only `unzip -l` output showed that both ZIP archives contain a `payload.bin` of 1,590,468,315 bytes. The first archive is labelled as signed by `nDasJoWo`; the second as signed by `SignApk`. Archive listing alone does not establish authenticity, integrity, exact firmware version, or that either archive matches the currently installed custom ROM. The two archives may contain identical payloads, but this has not yet been verified.

The host `file` utility identified `magisk_patched-30700_aTLIJ.img` as an Android boot image and reported:
- kernel offset: `0x8000`
- ramdisk offset: `0x1000000`
- page size: 4096
- command line includes `androidboot.console=ttyMSM0`
- command line includes `earlycon=msm_serial_dm,0xc170000`
- command line includes `androidboot.hardware=qcom`

This is a Magisk-patched image by filename, not an authenticated stock image. Its exact source build, partition origin, kernel/ramdisk contents, and relationship to the currently running phone remain unverified. Do not flash or boot it.

The reported early-console address `0xc170000` is noteworthy because the previously inspected live Device Tree marked `uart@c170000` disabled, while another UART node `uart@c1af000` was marked `ok`. This discrepancy requires investigation and is not enough to conclude the boot image is incompatible: bootloader console settings, DT fixups/overlays, and the actual console path must be checked.

The attempted SHA-256 command in the user's terminal transcript produced no visible digest output, so no hashes are recorded here. Obtain hashes with a single-line command before trusting or comparing the archives.

All inspection so far is host-side and read-only. No image has been flashed or written to the phone.


## OTA metadata and local file hashes — 2026-12-24

The user inspected `DDV-1390-0-00WW-B01-update_enchanted.zip` without extracting or installing it. Its `META-INF/com/android/metadata` reports:

| Field | Value |
|---|---|
| `ota-type` | `AB` |
| `pre-device` | `DDV_sprout` |
| `post-build` | `Nokia/Daredevil_00WW/DDV_sprout:9/PKQ1.190118.001/00WW_1_390:user/release-keys` |
| `post-build-incremental` | `00WW_1_390` |
| `post-sdk-level` | `28` (Android 9) |
| `post-security-patch-level` | `2099-12-05` |
| `post-timestamp` | `4102403430` |

The archive listing labelled its signer as `nDasJoWo`. These metadata values are unusual: the patch level and timestamp are future-dated, and the build is Android 9-era. This raises a provenance/integrity concern but does not alone prove malicious modification. Do not treat this package as a trusted stock firmware source until its origin and cryptographic signature are independently verified.

The archive's `payload_properties.txt` reports:
- `FILE_SIZE=1590468315`
- `FILE_HASH=60WglTKGpDUkBJhzZgkQ3hAxnq0woUdbE9IDzmvo7oU=`
- `METADATA_SIZE=115335`
- `METADATA_HASH=RJWB3UU9DYczUfFfZWausJ3WBKaCt+19EXA0qXCC+nA=`

Local SHA-256 digests reported by the host:

| File | SHA-256 |
|---|---|
| `DDV-1390-0-00WW-B01-update_enchanted.zip` | `416e4cf968a4c2588a1c177e0aab1bb203284741dc4613ba1e322d8e285c946f` |
| `833c052838239419faa9a4510da474c8b0caf7e3.zip` | `64b333f27911c1bdaa154353a7435a779eefd461b114a46a1097f533bad45af2` |
| `magisk_patched-30700_aTLIJ.img` | `f802187767dcd25e08a9a2ea80ed5151139159ac83507b59ddf6c5c987c65d71` |

The two ZIP archives have different whole-file hashes. Their payload contents have not yet been compared. Whole-file hashes alone do not establish authenticity; an independently trusted expected digest or verified signing chain is needed. The payload property hash is a Base64-encoded payload digest and can be checked after safely extracting/streaming the payload.

The patched image's `file` output remains: Android bootimg, kernel offset `0x8000`, ramdisk offset `0x1000000`, page size 4096, command line containing `androidboot.console=ttyMSM0`, `earlycon=msm_serial_dm,0xc170000`, and `androidboot.hardware=qcom`.

No files were flashed or installed on the handset.


## OTA payload comparison and payload hash verification — 2026-12-24

The user streamed `payload.bin` from each ZIP archive to SHA-256 without extracting it to disk. Both payloads produced the same digest:

```text
eb45a0953286a43524049873660910de10319ead30a1475b13d203ce6be8ee85
```

Therefore, the two ZIP archives contain byte-identical `payload.bin` content, even though their whole-archive SHA-256 digests differ.

The Base64 `FILE_HASH` value in the first archive's `payload_properties.txt`:

```text
60WglTKGpDUkBJhzZgkQ3hAxnq0woUdbE9IDzmvo7oU=
```

decodes to the same SHA-256 digest:

```text
eb45a0953286a43524049873660910de10319ead30a1475b13d203ce6be8ee85
```

This confirms that the payload bytes match the digest declared by that payload properties file. It does **not** authenticate the OTA package or prove the package is official; an attacker who modifies a package can also modify its properties file. The unusual Android 9 build metadata and future patch/timestamp values remain unresolved provenance warnings.

Next safe step: inspect the OTA payload manifest and partition list using a trusted host-side payload dumper/parser, preferably from a verified source. Do not apply the OTA, execute its scripts, or flash any extracted image. First identify whether it contains a boot partition image and determine the build identity associated with that partition.


## Host Python availability and OTA payload parser selection — 2026-12-24

The macOS host reports Python `3.10.9` and pip `22.3.1` from the Anaconda installation. No Python package has been installed for this task.

For OTA payload inspection, the candidate selected for evaluation is `ssut/payload-dumper-go`. Its upstream README documents:
- listing partition names from a payload (`-l`);
- selecting specific partitions (`-p`);
- reading a raw `payload.bin` or original OTA ZIP;
- verification of operation data, source images, and final image SHA-256;
- a macOS Homebrew installation path (`brew install payload-dumper-go`).

This tool is preferred over installing an unverified Python script into the user's Anaconda base environment. The upstream project documents an `xz` dependency. Before installation, inspect the local Homebrew formula and dependency status. Install only on macOS, preferably via Homebrew, and use the tool initially only to list payload partitions. Do not extract images until the manifest has been reviewed and sufficient disk space confirmed.

Upstream documentation: https://github.com/ssut/payload-dumper-go


## Homebrew formula and Go toolchain inspection — 2026-12-24

The user's macOS host reported:

- `go version go1.26.5 darwin/amd64`
- Homebrew formula `payload-dumper-go`: stable 2.1.0, Apache-2.0, not installed.
- Homebrew formula `payload-dumper-go` declares build dependency `go` and required dependency `xz`.
- Homebrew formula `xz`: stable 5.8.5, not installed.

The upstream README documents Homebrew installation (`brew install payload-dumper-go`), direct ZIP input, and `-l` to list payload partitions without extracting images. It also documents `-p` for selected partition extraction. The official README reports SHA-256 verification of operation data and output images and warns that some delta operations (PUFFDIFF, ZUCCHINI, LZ4DIFF_*) are not supported yet.

References:
- https://github.com/ssut/payload-dumper-go
- https://pkg.go.dev/github.com/ssut/payload-dumper-go

Next host-only step: install via the Homebrew formula and run `payload-dumper-go -l` against the local OTA ZIP. This should be limited to listing the manifest at first; do not extract or apply the suspicious Android 9-era package before its provenance is resolved. The command reads only the local archive and does not interact with the phone.


## OTA payload manifest partition listing — 2026-12-24

The installed `payload-dumper-go` was invoked in list-only mode:

```sh
payload-dumper-go -l DDV-1390-0-00WW-B01-update_enchanted.zip
```

It successfully parsed payload version 2 and reported:
- Manifest length: 115,311 bytes
- Manifest signature length: 264 bytes

Partitions found:

| Partition | Reported image size |
|---|---:|
| xbl | 2.6 MB |
| rpm | 225 kB |
| tz | 2.0 MB |
| hyp | 278 kB |
| pmic | 41 kB |
| modem | 115 MB |
| abl | 274 kB |
| boot | 67 MB |
| cmnlib | 225 kB |
| cmnlib64 | 274 kB |
| system | 3.2 GB |
| bluetooth | 569 kB |
| vendor | 805 MB |
| devcfg | 49 kB |
| keymaster | 315 kB |
| dtbo | 8.4 MB |
| vbmeta | 4.1 kB |

The reported boot image size of 67 MB is consistent with the previously observed 64 MiB boot partition capacity (64 MiB is approximately 67.1 decimal MB), subject to confirming the exact unrounded manifest size before any future write operation. The listed dtbo and vbmeta partitions also align with previously observed partition names, but their listed sizes must not be assumed to match slot capacities without exact size checks.

The listing confirms that this OTA payload contains boot, dtbo, and vbmeta partition operations. It does not prove that the images are compatible with the currently installed LineageOS build. The OTA metadata still identifies an Android 9-era build and contains anomalous future-dated patch/timestamp fields; provenance remains unverified. The manifest signature length alone does not establish a trusted signing identity.

The tool was used with `-l` only. No partition image was extracted, applied, or flashed, and the phone was not modified.


## OTA boot partition extraction — 2026-12-24

The user ran `payload-dumper-go` in selected-partition mode:

```sh
payload-dumper-go -p boot -o ota_boot_inspection DDV-1390-0-00WW-B01-update_enchanted.zip
```

The tool reported the `boot` partition (67 MB) extracted to 100% with no visible error. The actual output filename, exact byte size, and digest have not yet been confirmed. The extracted image is a host-side inspection artifact only; it has not been flashed or booted. The OTA provenance concerns remain unresolved, so this image must not be used as a device boot image.


## Boot image component comparison — 2026-12-24

Compared the OTA-extracted `ota_boot_inspection/boot.img` with local `magisk_patched-30700_aTLIJ.img` using the Android boot image v0 header layout and SHA-256 of the kernel and ramdisk payloads.

| Field | OTA boot | Magisk-patched file |
|---|---:|---:|
| File size | 67,108,864 bytes | 67,108,864 bytes |
| Page size | 4,096 | 4,096 |
| Kernel size | 14,576,478 bytes | 14,529,640 bytes |
| Kernel SHA-256 | `af8026a10c016f3b08bcc5dd0a23ec08bbe2444770f5d1284c475128168a5ce0` | `6787448dcd19327cde1d1ab85fc8ccf1602dd8b6194fc6cac96b73cf3346aae0` |
| Ramdisk size | 6,542,115 bytes | 6,588,565 bytes |
| Ramdisk SHA-256 | `33d478d4d72ec043ced1efa5b6163c32a8f34ae446a3ddfd1145909d3f9389c5` | `f59a1daf1086e17a293bf1be301f9b8718c08d449402c7645eb029c41e2d7de9` |
| Second size | 0 | 0 |
| Reported DT size field | 1 | 1 |

Both images have the same reported boot command line and page size, but both kernel and ramdisk payload hashes differ. This means the Magisk-patched image is not a simple ramdisk-only modification of this extracted OTA boot image. Its source boot image is not established. Do not flash or boot either image based on this comparison. Next investigation: inspect embedded kernel version/build strings from the two kernel payloads and compare ramdisk contents offline.


## Kernel compression identification — 2026-12-24

The extracted kernel payloads from both boot images were identified by macOS `file` as gzip-compressed data:
- OTA kernel: gzip, max compression, reported uncompressed size modulo 2^32 = 6,386,785 bytes; gzip header flags/time fields are zero and OS byte 0x03.
- Magisk-patched kernel: gzip, max compression, reported uncompressed size modulo 2^32 = 6,386,785 bytes; gzip header flags/time fields are zero and OS byte 0xff.

The differing gzip header bytes and differing compressed-payload SHA-256 values do not by themselves prove different uncompressed kernel contents. Next step is validate each gzip stream with `gzip -t`, decompress to separate local files, and compare uncompressed SHA-256 and embedded build strings. No image has been flashed or booted.


## Decompressed kernel comparison and embedded build identity — 2026-12-24

The user ran `gzip -t` and `gzip -dc` on both extracted kernel payloads. macOS gzip emitted `trailing garbage ignored` for both files, but decompression completed and produced:
- OTA uncompressed kernel SHA-256: `c1637d0a3f6e82b00f682403e8844735cce766018561ff0ed7e0ed81d0052d0a`
- Magisk-patched uncompressed kernel SHA-256: `0552f81289ffea4fc11bc06526ea65a76a7ca29a81c910c0fcdac8d341d3caae`

The uncompressed hashes differ, so the decompressed kernel byte streams are not identical. Both contain the same embedded build string:
`Linux version 4.4.153-perf+ (jenkins@sz-ubuntu-104) (gcc version 4.9.x 20150123 (prerelease) (GCC) ) #1 SMP PREEMPT Sat Dec 14 15:56:33 CST 2019`.

This differs from the currently running device kernel reported as `4.4.205-black_caps+` built 2024-09-01. Therefore, neither image is established as the active boot image for the current LineageOS installation. The gzip trailing-garbage warning remains to be investigated; it may indicate appended data after the gzip stream, so exact decompressed payload boundaries and trailing bytes must be examined before further comparison. No flashing or booting was performed.


## Appended data after gzip kernel stream — 2026-12-24

A Python `zlib.decompressobj(31)` inspection found that each extracted kernel payload consists of a complete gzip stream followed by 1,639,653 bytes of appended data:
- OTA: total kernel payload 14,576,478 bytes; gzip stream 12,936,825 bytes; decompressed output 39,710,728 bytes.
- Magisk-patched: total kernel payload 14,529,640 bytes; gzip stream 12,889,987 bytes; decompressed output 39,710,728 bytes.
- Both appended-data regions begin with FDT magic `d0 0d fe ed` (Device Tree Blob), followed by a big-endian total-size field `0x000644d1` in the first header.

This explains the earlier `gzip: trailing garbage ignored` warnings: the kernel field includes an appended DTB-like region after the gzip member. The earlier `file` output's reported gzip original-size value was misleading because the file ends with appended non-gzip data; do not interpret that value as the decompressed kernel size.

Next, compare SHA-256 of the gzip-decompressed bytes and appended data separately, and enumerate FDT magic/header offsets in the appended region to determine whether the DTB portions are byte-identical. No flashing or booting performed.


## Kernel versus appended DTB comparison — 2026-12-24

The gzip stream and appended region were hashed separately for both boot images:
- OTA decompressed kernel SHA-256: `c1637d0a3f6e82b00f682403e8844735cce766018561ff0ed7e0ed81d0052d0a`
- Magisk-patched decompressed kernel SHA-256: `0552f81289ffea4fc11bc06526ea65a76a7ca29a81c910c0fcdac8d341d3caae`
- Both appended regions are 1,639,653 bytes and have identical SHA-256: `d331d85afb3b2fdb37370afef7411d8c68462416daf883218f4bdf72b2d437cd`.

Four concatenated DTB candidates were found at offsets 0, 410,833, 821,173, and 1,230,187, with header totalsizes 410,833; 410,340; 409,014; and 409,466 bytes respectively. The four sizes sum to 1,639,653 bytes, exactly the appended-region length. This indicates the appended region consists of four concatenated DTBs, and it is byte-identical in both images. The kernels differ, while the appended DTB collection is identical.

This is useful evidence that the Magisk-patched image shares the same appended DTB collection as the OTA image, but it does not establish the Magisk image's exact source or that either image matches the currently running LineageOS boot image. No flashing or booting was performed.


## Individual DTB extraction — 2026-12-24

The four concatenated DTBs were split from the OTA kernel payload's appended region and saved locally:
- `ota_dtb_1.dtb`, 410,833 bytes, SHA-256 `7af7a1212dbca473aaff689a9cc054775cdee51d11046e72b0b866ce60a17718`
- `ota_dtb_2.dtb`, 410,340 bytes, SHA-256 `62e613579bceb93db697dd9dfd06388680e99c55b3426a9bfb1584f8b8f8522a`
- `ota_dtb_3.dtb`, 409,014 bytes, SHA-256 `98ec5c2fb3fe642450afc6f5bc02fe8a6a771ebdbec6ffab311285eea6c0fde5`
- `ota_dtb_4.dtb`, 409,466 bytes, SHA-256 `8ddb76232368062476321f0d07228b5fce640252e08935cc7cdae29196885b57`

These are four distinct DTB blobs. Their board/model/compatible properties have not yet been decoded. They are static analysis artifacts only.


## DTB compatible-string triage — 2026-12-24

A strings scan of the four extracted DTBs found:
- DTB 1 (410,833 bytes): compatible strings include `qcom,sdm636-mtp`, `qcom,sdm636`, `qcom,mtp`.
- DTB 2 (410,340 bytes): same SDM636/MTP compatible family.
- DTB 3 (409,014 bytes): compatible strings include `qcom,sdm660-mtp`, `qcom,sdm660`, `qcom,mtp`.
- DTB 4 (409,466 bytes): same SDM660/MTP compatible family.

This confirms the concatenated DTB collection includes two SDM636-labelled variants and two SDM660-labelled variants. The strings output alone does not identify board revisions, PMIC combinations, or which DTB the bootloader selects. Do not infer that the SDM636-labelled DTBs are active on this SDM660 device. Next step is decompile all four DTBs to DTS and inspect root `model`, `compatible`, Qualcomm `qcom,msm-id`, `qcom,board-id`, and PMIC ID properties, then compare those selectors against the live device-tree values previously recorded.


## DTB selector match against live device — 2026-12-24

Decompiled root properties show:
- DTB 1 and DTB 2: `qcom,sdm636-mtp`, `qcom,msm-id = <0x159 0x00>`, board ID `<0x08 0x00>`, and PMIC tuple list matching the common three tuples recorded from the live device.
- DTB 3 and DTB 4: `qcom,sdm660-mtp`, `qcom,msm-id = <0x13d 0x00>`, board ID `<0x08 0x00>`, and the same three PMIC tuples.

The live device's previously decoded `qcom,msm-id` was `<317 0>` (decimal), which is `<0x13d 0>` in hexadecimal. Its live board ID was `<8 0>`, and its PMIC tuples match the values above. Therefore DTB 3 and DTB 4 match all three observed Qualcomm selector properties; DTB 1 and DTB 2 do not match the live MSM ID. This narrows the matching candidates to DTB 3 and DTB 4, but does not establish which one the bootloader selects. Their full DTS contents must be diffed to identify differences and check whether one is a variant for another hardware revision. No DTB has been flashed or applied to the device.


## DTB 3 versus DTB 4 decompiled comparison — 2026-12-24

The user ran `diff -u ota_dtb_3.dts ota_dtb_4.dts`; the diff file contains zero lines. Thus the two DTBs produce identical DTS text under the installed `dtc` decompiler. Their original binary sizes and SHA-256 hashes differ, so byte identity is not established. The next check is to recompile both decompiled DTS files into normalized DTB outputs and compare those normalized hashes/sizes. This can indicate whether the difference is only in binary serialization/padding, while still not proving which blob the bootloader selected.


## Normalized DTB 3 versus DTB 4 comparison — 2026-12-24

The user recompiled both decompiled DTS files with `dtc -I dts -O dtb`. The compiler emitted numerous structural warnings (unit-address formatting, missing reg/ranges, duplicate unit addresses, and provider/phandle validation warnings) for this legacy vendor DTS. These warnings were emitted during DTS-to-DTB compilation and do not by themselves prove the original DTBs are invalid; they indicate that the legacy vendor tree does not satisfy all checks expected by the host dtc version.

Both normalized outputs had the same SHA-256:
`98ec5c2fb3fe642450afc6f5bc02fe8a6a771ebdbec6ffab311285eea6c0fde5`
Both normalized outputs were approximately 399 KiB, and `cmp` reported `IDENTICAL`.

Therefore, after decompilation and recompilation, DTB 3 and DTB 4 normalize to byte-identical DTB outputs. Their original blobs differ in byte size/hash, but no semantic difference was represented in the DTS text generated by this dtc toolchain. The original raw difference may be due to serialization/layout/padding or metadata not preserved by the decompile/recompile round trip; do not claim padding is the only cause without inspecting the original FDT headers and blocks.

Both blobs still match the observed live Qualcomm selector properties (MSM ID 0x13d, board ID 0x08, and the recorded PMIC tuples). The bootloader's actual selected DTB remains unknown. No DTB or boot image has been flashed or applied.


## Current Android boot properties — 2026-12-29

Fresh read-only Android queries from the connected handset reported:

| Property | Result |
|---|---|
| `ro.boot.hardware` | `qcom` |
| `ro.board.platform` | `sdm660` |
| `ro.boot.bootdevice` | `c0c4000.sdhci` |
| `ro.boot.slot_suffix` | `_b` |
| `ro.boot.verifiedbootstate` | `orange` |
| `ro.boot.flash.locked` | `0` |
| `ro.bootloader` | `unknown` |
| `ro.bootmode` | `unknown` |
| `ro.boot.console` | `ttyMSM0` |
| `ro.boot.selinux` | `permissive` |

These are Android properties, not a fresh Fastboot query. They support recording slot B and the boot-reported unlocked/verified-boot state, but Fastboot `unlocked`, `secure`, and `current-slot` were not rechecked in this pass. `getenforce` returned `Permission denied`, so runtime SELinux mode is still **UNKNOWN**; do not promote the boot property to a runtime enforcement finding.

The `chosen/bootargs` property is readable in the exported Device Tree and includes `console=ttyMSM0,115200,n8`, `earlycon=msm_serial_dm,0xc170000`, `androidboot.selinux=permissive`, and slot suffix `_b`. Serial number, PSN, and storage UUID fields were omitted from the sanitized capture. The `c170000` UART node is disabled in the live tree, while `c1af000` is enabled; the registered TTY is `ttyHS0`, and no active console was listed in `/sys/class/tty/console/active`. The relationship between the boot arguments and current runtime console remains unresolved.

The current Android release property says `14` / SDK `34` and the display ID identifies LineageOS 21, while `ro.build.fingerprint` embeds Android `11` and build `RKQ1.210607.001`. This contradicts the earlier documentation's Android 11 summary based only on the fingerprint. Treat the system build identity as internally inconsistent until verified from a trusted build manifest or image.

`/proc/cmdline` was denied and `/proc/bootconfig` was absent. `/sys/firmware/fdt` is root-readable only (mode `0400`); no root access was attempted. No Fastboot mode transition or bootloader command was performed.
