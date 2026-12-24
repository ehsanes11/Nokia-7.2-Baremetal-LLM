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


## Decoded Qualcomm identifiers — SDM660 confirmed

The following raw Device Tree cells were read from the live handset and decoded as big-endian 32-bit values:

| Property | Raw bytes | Decoded cells |
|---|---|---|
| `qcom,msm-id` | `00 00 01 3d 00 00 00 00` | `<317 0>` |
| `qcom,board-id` | `00 00 00 08 00 00 00 00` | `<8 0>` |
| `qcom,pmic-id` | 56 bytes, three tuples | `<0x0001001b 0x0101011a 0 0>`, `<0x0001001b 0x0201011a 0 0>`, `<0x0001001b 0x0102001a 0 0>` |

The `qcom,msm-id` value `317` matches Qualcomm SDM660 device-tree definitions (`qcom,msm-id = <317 0x0>` in `sdm660.dtsi`). This resolves the earlier SoC discrepancy: the handset's SoC is SDM660, consistent with the Nokia 7.2 model, `ro.board.platform=sdm660`, and the Adreno 512 GPU query.

The live DT root `model` / `compatible` strings still say `SDM 636` / `qcom,sdm636-*`. Do not treat those root strings alone as the silicon identity. The exact board-compatible naming appears to be inherited from or shared with an SDM636 MTP device-tree profile, while the silicon MSM ID is the stronger discriminator for the SoC. Keep the naming discrepancy documented until the exact Nokia DDV kernel source and its DTS selection are inspected.

A public Qualcomm-derived `sdm660.dtsi` source defines model `SDM 660`, compatible `qcom,sdm660`, and MSM ID 317. A public `sdm636-mtp.dts` source has the same board ID `<8 0>` and PMIC ID tuples seen on this handset, but uses the SDM636 MTP root compatible strings. These references demonstrate why board-compatible strings and silicon MSM ID must be considered separately.

**Current conclusion:** SoC = Qualcomm Snapdragon 660 / SDM660; board DT label = SDM636 MTP-compatible profile; exact DDV-specific source mapping remains to be verified. No firmware or partition has been modified.


## Candidate kernel source match — not yet proven exact

A public source candidate was inspected:

- Repository: `Nokia-SDM660/android_kernel_nokia_FIH-SDM660`
- Repository URL: https://github.com/Nokia-SDM660/android_kernel_nokia_FIH-SDM660
- Search result file: `arch/arm64/configs/SAT-perf_defconfig`
- Observed config header: `Linux/arm64 4.4.205 Kernel Configuration`
- Observed `CONFIG_LOCALVERSION="-black_caps"`
- The same config enables `CONFIG_ARCH_QCOM=y`, `CONFIG_ARCH_SDM660=y`, and `CONFIG_ARCH_SDM630=y`.
- The indexed source revision shown for this file was `93d5001a0f1ec788dcfaaeca429e19b27fd67f2a`.

This is a strong **candidate-family match** for the handset's reported `4.4.205-black_caps+` kernel: both the kernel release and local version suffix align, and the config targets Qualcomm SDM660. It is not proof that this exact source revision produced the installed September 2024 kernel binary. The public repository search did not find `DDV_sprout` in the indexed source, so device-specific DTS selection and build provenance remain unresolved.

The repository also contains `arch/arm64/configs/vendor/sdm660_defconfig`; it is an additional platform configuration lead, not evidence by itself that it was the config used for this handset.

### Verification still required

1. Obtain the running kernel's build metadata/config, if exposed (for example `/proc/config.gz`, kernel build strings, or a matching boot image inspected read-only).
2. Compare the source repository's branch/commit history and relevant DTS files with the installed ROM's device tree and build manifests.
3. Identify the exact defconfig and compiler/toolchain used for the installed build.
4. Compare the running kernel's module set and symbol/version metadata with the candidate source build, where accessible.

**Assessment:** kernel source candidate = high relevance; exact binary/source identity = unverified. Do not build a replacement image or attempt to boot/flash this source based on the version-string match alone. No device writes have been performed.


## Running-kernel configuration evidence — captured 2026-12-24

The handset exposes a readable `/proc/config.gz`. Read-only ADB queries returned:

```text
Linux localhost 4.4.205-black_caps+ #1 SMP PREEMPT Sun Sep 1 17:56:27 IST 2024 aarch64
Linux version 4.4.205-black_caps+ (nobody@android-build) (gcc version 4.9.x 20150123 (prerelease) (GCC)) #1 SMP PREEMPT Sun Sep 1 17:56:27 IST 2024
```

Selected values extracted directly from the running kernel's `/proc/config.gz`:

```text
CONFIG_ARM64=y
CONFIG_LOCALVERSION="-black_caps"
CONFIG_ARCH_QCOM=y
CONFIG_ARCH_SDM660=y
CONFIG_NR_CPUS=8
```

This is substantially stronger evidence than matching only `uname -r`: the live kernel configuration confirms ARM64, the `-black_caps` local version, Qualcomm architecture support, and SDM660 support. Together with the public candidate repository's `SAT-perf_defconfig` (Linux/arm64 4.4.205, `CONFIG_LOCALVERSION="-black_caps"`, `CONFIG_ARCH_SDM660=y`), this makes that repository a **very strong source candidate**.

Still, this does not cryptographically or uniquely prove that the exact public repository commit generated the installed kernel. The live kernel reports GCC 4.9.x, and the build timestamp is 2024-09-01 17:56:27 IST. The candidate source's exact commit, build tree, patches, defconfig, and toolchain must still be matched against the ROM build artifacts or manifests.

**Updated assessment:** kernel family/configuration match = very strong; exact source commit and build provenance = unverified. All checks above were read-only; no phone partitions or settings were modified.


## Live CPU topology, GIC, UART, and timer node discovery — captured 2026-12-24

A read-only directory scan of `/sys/firmware/devicetree/base` found:

- CPU nodes: `cpu@0`, `cpu@1`, `cpu@2`, `cpu@3`, `cpu@100`, `cpu@101`, `cpu@102`, and `cpu@103`.
- A `cpu-map` directory exists under `/cpus`.
- The GIC/interrupt-controller node is under the SoC: `/soc/interrupt-controller@17a00000`. There is no root-level `/interrupt-controller` directory; this is not an error in the live DT.
- UART-like nodes discovered under `/soc`: `uart@c170000`, `uart@c16f000`, `uart@c1b0000`, `uart@c1af000`, plus `serial@0c170000` and `serial@0c1b0000`.
- Timer-like nodes discovered under `/soc`: `timer` and `timer@17920000`.

The eight CPU nodes are consistent with the live kernel configuration `CONFIG_NR_CPUS=8`. The node naming suggests a possible two-cluster arrangement, but this must not be treated as confirmed until `cpu-map`, each CPU node's `reg`, and related properties are inspected.

The GIC address and node name identify a likely interrupt-controller block, but its compatible string, register ranges, interrupt-cell format, and interrupt routing have not yet been decoded. Likewise, UART and timer node names alone do not identify which instances are enabled, usable as a console, or suitable for bare-metal bring-up.

**Next read-only inspection:** decode `cpu-map`, CPU-node properties, GIC properties, UART compatible/status/reg properties, and timer compatible/status/reg/interrupts properties. Do not write to device-tree sysfs, bootloader variables, or partitions.


## Live CPU, GIC, UART, and timer properties — captured 2026-12-24

Read-only property bytes from the running Device Tree establish the following:

### CPU nodes and enable method

All eight CPU nodes report `compatible = "arm,armv8"` and `enable-method = "psci"`. Their 64-bit `reg` values are:

- `cpu@0` through `cpu@3`: MPIDR values `0x0`, `0x1`, `0x2`, `0x3`.
- `cpu@100` through `cpu@103`: MPIDR values `0x100`, `0x101`, `0x102`, `0x103`.

The live DT contains `/cpus/cpu-map/cluster0` and `cluster1`, which is consistent with a two-cluster topology. The captured command listed these directories but did not inspect their child symlinks/properties, so the exact mapping of MPIDR groups to cluster0/cluster1 is not yet directly recorded. CPU startup is described by the DT as PSCI-based; a bare-metal implementation must establish the actual PSCI/firmware handoff contract before attempting secondary-core startup.

### Interrupt controller

The node `/soc/interrupt-controller@17a00000` reports:

- `compatible = "arm,gic-v3"`
- `reg` raw cells: `17 a0 00 00 00 01 00 00 17 b0 00 00 00 10 00 00`
- `interrupts` raw cells: `00 00 00 01 00 00 00 09 00 00 00 04`

This confirms that the live DT describes a GICv3-compatible interrupt controller. The `reg` property contains two address/size pairs under the parent bus's address/size-cell conventions; preserve the raw values until the parent `#address-cells` / `#size-cells` and any ranges translation are checked. The `interrupts` property must be interpreted using its interrupt-parent's `#interrupt-cells` and binding; do not infer a complete interrupt routing configuration from these bytes alone.

### UART nodes

The four `uart@` nodes report `compatible = "qcom,msm-hsuart-v14"`. Their statuses are:

| Node | DT status |
|---|---|
| `uart@c16f000` | `disabled` |
| `uart@c170000` | `disabled` |
| `uart@c1af000` | `ok` |
| `uart@c1b0000` | `disabled` |

Thus `uart@c1af000` is the only one of these four explicitly enabled by the live DT. This does **not** yet prove it is physically routed to an accessible connector or configured as the Android/Linux console. The separately discovered `serial@` nodes have not had their properties inspected. UART clock, pinmux, baud-rate, and access requirements remain unknown.

### Timers

- `/soc/timer` reports `compatible = "arm,armv8-timer"` and has an `interrupts` property containing four interrupt specifier tuples. This is the architectural ARMv8 timer node.
- `/soc/timer@17920000` reports `compatible = "arm,armv7-timer-mem"` and `reg` bytes `17 92 00 00 00 00 10 00`. Its status and interrupt properties were not present in the captured output.

The architectural timer is a relevant candidate for timekeeping, but a bare-metal port still needs to confirm access at the intended exception level, timer frequency/counter behavior, interrupt routing, and required system-register setup. Do not assume the memory-mapped timer is interchangeable with the architectural timer.

**Current hardware discovery assessment:** CPU nodes/MPIDRs, PSCI enable-method, GICv3 compatibility, one DT-enabled Qualcomm HS UART, and the ARMv8 architectural timer have been observed. Exact cluster membership, usable physical UART route, GIC register translation/routing, timer operational details, and boot-time CPU/exception-level state remain unverified. All observations were read-only; no handset partitions or settings were changed.


## Live RAM and reserved-memory map — captured 2026-12-24

The live `/memory` node reports `device_type = "memory"` and two 64-bit address/size tuples. Interpreting the big-endian cells using the root's two address cells and two size cells:

| RAM bank | Start | Size | End (exclusive) |
|---|---:|---:|---:|
| 0 | `0x80000000` | `0x80000000` (2 GiB) | `0x100000000` |
| 1 | `0x100000000` | `0xFD8C0000` (about 4 GiB) | `0x1FD8C0000` |

The two ranges are contiguous. Total DT-described RAM is `0x17D8C0000` bytes (approximately 6 GiB). This is compatible with the earlier Android-visible memory figure of about 5.6 GiB, allowing for reserved and unavailable memory. The root and reserved-memory cell-count properties should be retained alongside this interpretation when producing a formal map.

### Fixed reserved regions

The following `reg` tuples were read from the live `/reserved-memory` children. Sizes are decoded from the final 64-bit cell pair.

| Node | Start | Size | DT flags / compatible |
|---|---:|---:|---|
| `wlan_msa_guard@85600000` | `0x85600000` | `0x00100000` (1 MiB) | `no-map`; `removed-dma-pool` |
| `wlan_msa_mem@85700000` | `0x85700000` | `0x00100000` (1 MiB) | `no-map`; `removed-dma-pool` |
| `removed_regions@85800000` | `0x85800000` | `0x03700000` (55 MiB) | `no-map`; `removed-dma-pool` |
| `modem_fw_region@8ac00000` | `0x8AC00000` | `0x07E00000` (126 MiB) | `no-map`; `removed-dma-pool` |
| `adsp_fw_region@92a00000` | `0x92A00000` | `0x01E00000` (30 MiB) | `no-map`; `removed-dma-pool` |
| `pil_mba_region@94800000` | `0x94800000` | `0x00200000` (2 MiB) | `no-map`; `removed-dma-pool` |
| `cdsp_fw_region@94a00000` | `0x94A00000` | `0x00600000` (6 MiB) | `no-map`; `removed-dma-pool` |
| `splash_region@9d400000` | `0x9D400000` | `0x02300000` (35 MiB) | no `no-map` property observed |
| `dfps_data_mem@0x9f7ff000` | `0x9F7FF000` | `0x00001000` (4 KiB) | no `no-map` property observed |

A present zero-length `no-map` property is a boolean DT property. It means the OS must not create its ordinary mapping for that region; it is not a numeric value. The `removed-dma-pool` compatible string also signals that these regions are not ordinary general-purpose RAM pools.

### Reserved-memory nodes without a fixed `reg` in the captured output

The following nodes were present but had no `reg` property in the captured output:

- `adsp_region` — `shared-dma-pool`, `reusable`
- `linux,cma` — `shared-dma-pool`, `reusable`
- `qseecom_region` — `shared-dma-pool`, `reusable`
- `secure_region` — `shared-dma-pool`, `reusable`
- `venus_fw_region` — `shared-dma-pool`, `reusable`

These may be dynamically allocated reserved-memory pools. Their `size`, `alignment`, `alloc-ranges`, and any other properties were not included in the previous command, so their final physical ranges and sizes remain unknown.

**Safety conclusion:** do not use any fixed reserved range for bare-metal code or data. Also do not assume that all unlisted RAM is safe: the dynamic pools, bootloader/firmware handoff, secure-world use, kernel placement, and runtime allocations still need investigation. This is an observed live Linux DT memory description, not yet a standalone bare-metal memory map. All queries were read-only; no memory or partition contents were modified.


## Dynamic reserved-memory pool sizes and allocation constraints — captured 2026-12-24

The live root and `/reserved-memory` nodes both report `#address-cells = <2>` and `#size-cells = <2>`. The `ranges` property is present and empty, indicating identity translation for this reserved-memory bus.

The following dynamic pool properties were decoded from big-endian 64-bit cells:

| Pool | Requested size | Alignment | alloc-ranges |
|---|---:|---:|---|
| `adsp_region` | `0x00800000` (8 MiB) | `0x00400000` (4 MiB) | start `0x0`, size `0xFFFFFFFF` |
| `linux,cma` | `0x2C000000` (704 MiB) | `0x00400000` (4 MiB) | start `0x0`, size `0xFFFFFFFF` |
| `qseecom_region` | `0x01400000` (20 MiB) | `0x00400000` (4 MiB) | start `0x0`, size `0xFFFFFFFF` |
| `secure_region` | `0x5C000000` (1,472 MiB) | `0x00400000` (4 MiB) | start `0x0`, size `0xFFFFFFFF` |
| `venus_fw_region` | `0x00800000` (8 MiB) | `0x00400000` (4 MiB) | start `0x80000000`, size `0x20000000` (512 MiB) |

The sum of the five requested pool sizes is `0x8A400000` bytes (2,212 MiB, approximately 2.16 GiB). This is a sum of DT pool requests, not proof that all five ranges are simultaneously allocated as fixed physical reservations. Their actual placement and runtime allocation state have not been inspected.

All five nodes report `compatible = "shared-dma-pool"` and have a present zero-length `reusable` property. They do not show a `no-map` property in the captured output. The `reusable` flag means the OS may use/reclaim the pool under the shared-DMA-pool semantics; it does not mean the memory is available to an unrelated bare-metal payload while Linux or firmware owns the platform.

For the four pools with `alloc-ranges = <0 0 0 0xffffffff>`, the raw property is a 4-cell tuple interpreted under the parent two-address-cell/two-size-cell convention as start address zero and size `0xFFFFFFFF`. Preserve this exact value; do not silently round it to 4 GiB. The Venus pool is explicitly constrained to the 512 MiB window beginning at `0x80000000`.

**Memory-map caution:** the dynamic pool sizes must not be subtracted from the RAM total as if their actual addresses were known, and they must not be overlaid with fixed regions without inspecting the live allocation results and bootloader/firmware reservations. No candidate free-RAM range is approved yet. A safe bare-metal memory map still requires determining the actual runtime placement of dynamic pools, kernel and initrd, page tables, firmware/secure-world memory, and bootloader handoff data.

All observations were read-only. No memory contents, device-tree properties, partitions, or bootloader settings were modified.


## Runtime memory information — captured 2026-12-24

An unprivileged `adb shell cat /proc/iomem` query returned `Permission denied`. This is an Android access restriction; no conclusion about the underlying physical resource map can be drawn from the denial.

The readable `/proc/meminfo` reported:

| Metric | Runtime value |
|---|---:|
| `MemTotal` | 5,872,668 KiB (about 5.60 GiB) |
| `MemFree` | 644,424 KiB (about 629.3 MiB) |
| `MemAvailable` | 3,466,864 KiB (about 3.31 GiB) |
| `CmaTotal` | 176,128 KiB (172 MiB) |
| `CmaFree` | 132 KiB |
| `SwapTotal` | 4,194,300 KiB |
| `SwapFree` | 4,194,300 KiB |

The live CMA total (172 MiB) is notably smaller than the `linux,cma` Device Tree pool's requested size (704 MiB). This mismatch must be investigated; do not assume the difference is free RAM or that the DT request was fully realized. Possible explanations include DT fixups/overrides, kernel command-line or boot-time CMA sizing, multiple memory regions/constraints, or the runtime reporting semantics. No explanation has yet been proven.

`MemAvailable` is the Linux estimate of memory available to user-space without swapping, not a physically free range for a bare-metal payload. `MemFree` is likewise not a physical address map. The runtime figures cannot identify the locations of kernel, CMA, secure-world, firmware, or other reserved allocations.

**Assessment:** Linux sees about 5.60 GiB of RAM. The physical resource map remains unknown because `/proc/iomem` is not readable to the unprivileged shell. No physical address range is approved for bare-metal use. Continue with read-only evidence gathering; do not attempt to reclaim or overwrite any reserved region.


## Reconfirmation of live DT root strings and UART status — 2026-12-24

A further read-only ADB query reconfirmed the live root properties:

- model: `Qualcomm Technologies, Inc. SDM 636 PM660 + PM660L MTP`
- compatible strings: `qcom,sdm636-mtp`, `qcom,sdm636`, `qcom,mtp`

It also reconfirmed the four UART statuses:

| UART node | Live DT status |
|---|---|
| `uart@c16f000` | `disabled` |
| `uart@c170000` | `disabled` |
| `uart@c1af000` | `ok` |
| `uart@c1b0000` | `disabled` |

This reproduces the earlier live-DT observations. In particular, the `0xc170000` address appearing in the legacy OTA/Magisk boot-image early-console command line corresponds to a UART node disabled in the currently running live DT, while `0xc1af000` is the only enabled `qcom,msm-hsuart-v14` node among these four. This remains a discrepancy to investigate, not proof of a broken console: the inspected boot images are not established as the active LineageOS boot image, and bootloader fixups/overlays or separate serial aliases may affect the actual console path.

The root compatible strings continue to identify an SDM636 MTP profile, while the separately decoded live `qcom,msm-id = <317 0>` matches SDM660. The root strings alone must not override the stronger silicon selector evidence. No device-tree property or handset partition was modified.


## CPU cluster phandle-to-MPIDR mapping — captured 2026-12-24

A read-only query inspected each CPU node's `phandle` and `reg` properties. The command used `od -tx4`, whose displayed 32-bit words are byte-swapped relative to Device Tree big-endian cell interpretation on this host. Decoding the raw property bytes as big-endian cells gives:

| CPU node | Phandle | `reg` / MPIDR | CPU-map membership |
|---|---:|---:|---|
| `cpu@0` | `0x13` | `0x0` | cluster0/core0 |
| `cpu@1` | `0x14` | `0x1` | cluster0/core1 |
| `cpu@2` | `0x15` | `0x2` | cluster0/core2 |
| `cpu@3` | `0x16` | `0x3` | cluster0/core3 |
| `cpu@100` | `0x17` | `0x100` | cluster1/core0 |
| `cpu@101` | `0x18` | `0x101` | cluster1/core1 |
| `cpu@102` | `0x19` | `0x102` | cluster1/core2 |
| `cpu@103` | `0x1a` | `0x103` | cluster1/core3 |

The `cpu-map` core references previously read as phandles `0x13`–`0x16` for cluster0 and `0x17`–`0x1a` for cluster1. The mapping therefore confirms two clusters of four CPUs, with MPIDR affinity values `0x0`–`0x3` in cluster0 and `0x100`–`0x103` in cluster1. This records the Device Tree topology; it does not establish which cores are online at runtime or the exact firmware/PSCI startup sequence. All queries were read-only.


## PSCI interface version — captured 2026-12-24

The live Device Tree `/psci/compatible` property was read-only queried and returned `arm,psci-1.0`. The CPU nodes also advertise `enable-method = "psci"`. This confirms that the live DT describes PSCI 1.0 as the CPU power/enable interface. It does not by itself prove which PSCI functions the resident firmware implements or that a standalone payload can call them in its eventual execution context; the boot handoff and conduit still need verification. No device settings or partitions were modified.


## PSCI calling convention — captured 2026-12-24

The live Device Tree `/psci/method` property returned bytes `73 6d 63 00`, which decode as the NUL-terminated string `smc`. Combined with `compatible = "arm,psci-1.0"`, the DT specifies PSCI 1.0 calls through the ARM Secure Monitor Call (SMC) conduit, not HVC. This is the declared DT contract; actual firmware behavior and permitted calls from a future bare-metal execution context remain to be validated. No handset settings or partitions were modified.


## PSCI node contents — captured 2026-12-24

A read-only listing of `/sys/firmware/devicetree/base/psci` showed only `compatible`, `method`, and `name`. No separate reset child/property was exposed in this node listing. This does not imply PSCI system-reset support is absent: PSCI function availability is part of the firmware interface and is not represented as one Device Tree file per function. Do not issue experimental SMC calls from the running OS. The platform's reset-controller/restart nodes and the firmware handoff contract remain to be inspected.


## Restart-controller node discovery — captured 2026-12-24

A read-only directory scan found a system restart node at `/soc/restart@10ac000`. Other matches included peripheral reset pinctrl states (touchscreen, UFS, audio-related) and the Qualcomm IMEM restart-reason node at `/soc/qcom,msm-imem@146bf000/restart_reason@65c`. These are not interchangeable: the `restart@10ac000` node is the primary candidate for SoC/system restart-controller description, while the IMEM node appears to store restart-reason information. The node names alone do not establish compatible binding, register range, reset behavior, or whether firmware/PSCI is preferred. Inspect the restart node's `compatible`, `reg`, `status`, and related properties before drawing conclusions. No reset was triggered and no device state was modified.


## Qualcomm PS_HOLD restart-controller properties — captured 2026-12-24

The live node `/soc/restart@10ac000` returned:

- `compatible`: bytes decode to `qcom,pshold`.
- `status`: property absent (no explicit status value was present).
- `reg`: raw bytes `01 0a c0 00 00 00 04 01 fd 30 00 00 00 00 00 04`.

The compatible string identifies the Qualcomm PS_HOLD restart-controller binding. The `reg` property contains two address/size pairs when interpreted as four big-endian 32-bit cells: address `0x010AC000`, size `0x4`; address `0x01FD3000`, size `0x4`. This interpretation assumes the parent `/soc` bus uses one address cell and one size cell; confirm its `#address-cells` and `#size-cells` before using these ranges in code. An absent `status` normally means the node is available under Device Tree conventions, but the effective binding and driver behavior still need source confirmation.

This is strong evidence for a Qualcomm PS_HOLD-based system restart mechanism. Do not write to either register or experiment with reset from the live phone. A future bare-metal implementation must validate the exact SoC binding, register semantics, secure access requirements, and whether PSCI SYSTEM_RESET should be used instead. No reset was triggered and no hardware state was modified.


## SoC bus address/size cell widths — captured 2026-12-24

The live `/soc/#address-cells` and `/soc/#size-cells` properties were read with `od -tu4`, which displayed `16777216` for each because the tool interpreted the big-endian bytes as a host-endian 32-bit integer. The raw cell value is `00 00 00 01` for both properties, so the correct Device Tree values are:

- `/soc/#address-cells = <1>`
- `/soc/#size-cells = <1>`

This confirms that each `reg` tuple under `/soc` is one 32-bit address cell followed by one 32-bit size cell. Therefore the PS_HOLD node's two tuples decode as address `0x010AC000`, size `0x4`; and address `0x01FD3000`, size `0x4`. This is a structural interpretation only; no register was accessed or written.


## ARM architectural timer clock frequency — captured 2026-12-24

The live Device Tree node `/soc/timer/clock-frequency` returned bytes `01 24 f8 00`. Interpreted as one big-endian 32-bit cell, this is `0x0124F800` = **19,197,952 Hz** (approximately 19.2 MHz). This is the Device Tree clock-frequency value for the `arm,armv8-timer` node. It is a useful platform timing reference, but a bare-metal implementation should still verify the architectural counter frequency through the appropriate system register in its own execution context before configuring timer intervals. No timer registers were written and no device state was modified.


## ARM architectural timer interrupt specifiers — captured 2026-12-24

The live `/soc/timer/interrupts` property returned 48 bytes, which group into four 3-cell big-endian tuples:

```text
<1 1 0x0f08>
<1 2 0x0f08>
<1 3 0x0f08>
<1 0 0x0f08>
```

These are the raw Device Tree interrupt specifiers. Their semantic meaning must not be inferred until the timer node's `interrupt-parent`, the referenced interrupt controller's `#interrupt-cells`, and the binding-specific cell definitions are confirmed. Preserve the raw tuples as captured; do not treat the second cell values as Linux IRQ numbers or directly program the GIC from them. No interrupt registers were accessed or modified.


## Timer interrupt-parent inheritance and GIC cell count — captured 2026-12-24

The timer node has no local `interrupt-parent` property. The GIC node `/soc/interrupt-controller@17a00000` reports `#interrupt-cells = <3>` (raw bytes `00 00 00 03`). The timer's 48-byte `interrupts` property therefore parses structurally as four 3-cell specifiers, but the effective interrupt parent must be resolved through the Device Tree ancestor hierarchy (likely an inherited parent property on `/soc` or the root). Do not assign GIC semantics to the tuples until that inherited parent is confirmed and the Qualcomm/ARM GIC binding's flags are interpreted. No device state was changed.


## Root-level interrupt-parent property — captured 2026-12-24

A read-only query found `/interrupt-parent = <1>` (raw bytes `00 00 00 01`). The `/soc` node has no local `interrupt-parent`. Therefore, the timer node inherits the root-level interrupt-parent phandle unless an intervening node overrides it. The node corresponding to phandle `1` still needs to be identified before treating the timer interrupt tuples as GIC specifiers. The GIC reports three interrupt cells, which is structurally consistent with the captured 3-cell tuples but does not alone prove that phandle 1 identifies this GIC. No device state was modified.


## Timer interrupt parent resolved to GICv3 — captured 2026-12-24

The read-only phandle scan found that phandle `1` belongs to `/soc/interrupt-controller@17a00000`. Since the root has `interrupt-parent = <1>`, `/soc` has no override, and the timer has no local override, the ARMv8 timer inherits this GICv3 node as its interrupt parent. The GIC has `#interrupt-cells = <3>`. The timer's four specifiers can therefore be interpreted using the standard GIC three-cell format as:

- PPI type `1`, number `1`, flags `0x0f08`
- PPI type `1`, number `2`, flags `0x0f08`
- PPI type `1`, number `3`, flags `0x0f08`
- PPI type `1`, number `0`, flags `0x0f08`

The first cell `1` denotes a PPI in the GIC binding; the second cell is the PPI number within that binding. Preserve the flags as raw `0x0f08` pending binding-specific interpretation. Do not treat these as Linux virtual IRQ numbers or program the GIC based on this summary alone. The parent relationship and tuple structure are now resolved; interrupt enable/configuration and timer behavior remain untested. No device state was modified.


## GICv3 redistributor-region count — captured 2026-12-24

The live GIC node reports:

- `compatible = "arm,gic-v3"`
- `status`: absent (under standard DT conventions, absence generally means enabled; confirm against the binding/consumer)
- `#redistributor-regions = <1>`
- `#interrupt-cells = <3>`

The single redistributor-region declaration is consistent with the previously captured GIC `reg` property containing a distributor range and one redistributor range. The exact address/size interpretation should be retained from the raw `reg` cells and checked against the SoC bus cell widths; no GIC registers have been accessed or modified.


## GICv3 register ranges decoded using the confirmed /soc cell widths — captured 2026-12-24

The live GIC `reg` bytes are:

```text
17 a0 00 00 00 01 00 00 17 b0 00 00 00 10 00 00
```

The previously confirmed `/soc/#address-cells = <1>` and `/soc/#size-cells = <1>` mean this property must be decoded as two 32-bit address/size tuples (not as two 64-bit tuples):

| Region | Base | Size |
|---|---:|---:|
| GIC Distributor | `0x17A00000` | `0x00010000` (64 KiB) |
| GIC Redistributor | `0x17B00000` | `0x00100000` (1 MiB) |

This is consistent with `#redistributor-regions = <1>`. **Correction to earlier wording in this document:** the GIC `reg` property is not two 64-bit address/size pairs; its parent bus cell widths require the two 32-bit tuples above. The previously recorded raw bytes remain unchanged. Do not access or write these MMIO ranges during reconnaissance; the decoded map is for documentation and later source/binding validation only.


## Enabled UART register ranges — captured 2026-12-24

The live node `/soc/uart@c1af000/reg` returned raw bytes:

```text
0c 1a f0 00 00 00 02 00 0c 18 40 00 00 01 f0 00
```

Using the confirmed `/soc/#address-cells = <1>` and `/soc/#size-cells = <1>`, this decodes as two 32-bit address/size tuples:

| Tuple | Base | Size |
|---|---:|---:|
| 1 | `0x0C1AF000` | `0x200` (512 bytes) |
| 2 | `0x0C184000` | `0x1F000` (124 KiB) |

The first range matches the UART node unit address. The second is an additional resource described by the same node; its role must be identified from the Qualcomm UART binding and matching driver/source before use. Although this node is the only one of the four inspected `qcom,msm-hsuart-v14` nodes marked `status = "ok"`, that does not alone prove it is the active boot console or externally routed UART. No MMIO registers were accessed or modified.


## Enabled UART clock references — captured 2026-12-24

The live UART node `/soc/uart@c1af000` reports two NUL-separated clock names:

- `core_clk`
- `iface_clk`

Its `clocks` property contains raw big-endian cells:

```text
<0xa1 0x37 0xa1 0x2e>
```

This appears to encode two clock references to provider phandle `0xa1`, with provider-specific clock specifiers `0x37` and `0x2e`, corresponding in order to `core_clk` and `iface_clk`. The provider node and its `#clock-cells` binding must be inspected before assigning clock IDs or frequencies. No clock was enabled, disabled, or reconfigured.


## UART clock-provider phandle resolved — captured 2026-12-24

The UART clock references use provider phandle `0xa1`. A read-only scan of Device Tree `phandle` properties resolved this to:

`/soc/clock-controller@100000`

The provider is identified by its node path only at this stage. Its compatible string, `#clock-cells`, register ranges, and the meaning/frequency of clock IDs `0x37` and `0x2e` remain to be inspected. No clock configuration was changed.


## SDM660 GCC clock-controller properties — captured 2026-12-24

The UART clock provider node `/soc/clock-controller@100000` reports:

- `compatible`: `qcom,gcc-sdm660` and `syscon`
- `#clock-cells = <1>`
- `reg`: raw bytes `00 10 00 00 00 09 40 00`

Using the confirmed `/soc/#address-cells = <1>` and `/soc/#size-cells = <1>`, the register range decodes to base `0x00100000`, size `0x00094000` (0x94000 bytes). The provider takes one clock specifier cell per clock reference. Thus the UART's two clock references are IDs `0x37` and `0x2e` at this GCC provider, in the order named `core_clk` and `iface_clk`. Their actual frequencies and enable/control register semantics still require matching SDM660 GCC binding/driver source inspection. No GCC MMIO registers or clock controls were accessed or modified.


## GCC clock-controller node inventory — captured 2026-12-24

A read-only listing of `/soc/clock-controller@100000` showed only `#clock-cells`, `#reset-cells`, `compatible`, `name`, `phandle`, `reg`, and two supply references (`vdd_dig-supply`, `vdd_dig_ao-supply`). There are no child clock nodes or directly exposed per-clock frequency properties in this node. Consequently, the UART clock rates cannot be obtained from this directory listing; resolving IDs `0x37` and `0x2e` and their rates requires the matching SDM660 GCC clock binding/driver source and potentially parent clock configuration. No clocks or regulators were changed.


## SDM660 GCC reset-controller cell width — captured 2026-12-24

The GCC node `/soc/clock-controller@100000/#reset-cells` returned raw bytes `00 00 00 01`, confirming `#reset-cells = <1>`. Reset consumers therefore provide one provider-specific reset ID cell per reset reference. This does not identify any particular UART reset ID; inspect the UART node's `resets` and `reset-names` properties and resolve their provider before documenting one. No reset was asserted or changed.


## UART reset dependencies — captured 2026-12-24

The live UART node `/soc/uart@c1af000` has neither a `reset-names` nor a `resets` property. Therefore, this Device Tree node does not declare an explicit reset-controller dependency for the UART. This does not prove the UART block never requires reset sequencing: reset may be handled by firmware, a parent/driver sequence, or SoC-specific initialization. No reset operation was performed.


## UART pinctrl state references — captured 2026-12-24

The live UART node `/soc/uart@c1af000` reports NUL-separated `pinctrl-names` values `sleep` and `default`. Its `pinctrl-0` property contains three phandle cells: `0x1b2`, `0x1b3`, and `0x1b4`. The phandle targets and any `pinctrl-1` property have not yet been inspected. Because the state names and indexed pinctrl properties must be correlated by index, do not assume `pinctrl-0` is the active/default state or infer the UART pin assignments from these phandles alone. No pinmux configuration was changed.


## UART default pinctrl state references — captured 2026-12-24

The UART `pinctrl-names` order is `sleep`, then `default`. Therefore, `pinctrl-0` is the sleep state and `pinctrl-1` is the default/active state. The default state references phandles `0x1b5`, `0x1b6`, and `0x1b7`; the sleep state references `0x1b2`, `0x1b3`, and `0x1b4`. The referenced nodes still need to be resolved to identify the actual GPIO pins and mux function. This corrects the earlier provisional note: `pinctrl-0` is not the default state on this node. No pinmux configuration was changed.


## UART active pinctrl phandles resolved — captured 2026-12-24

The UART node's `pinctrl-1` (the second state, named `default`) references phandles `0x1b5`, `0x1b6`, and `0x1b7`. A read-only phandle scan resolved them to:

- `/soc/pinctrl@03000000/blsp2_uart1/blsp2_uart1_rxcts_active`
- `/soc/pinctrl@03000000/blsp2_uart1/blsp2_uart1_tx_active`
- `/soc/pinctrl@03000000/blsp2_uart1/blsp2_uart1_rfr_active`

This identifies the active pinctrl group as BLSP2 UART1 RX/CTS, TX, and RFR (ready-for-receive) states. The actual GPIO numbers, mux function, drive strength, pull configuration, and whether all three signals are routed to an accessible connector remain to be decoded from each state's `pins` and `function`/configuration properties. Do not assume a conventional two-wire TX/RX mapping: the active state explicitly includes flow-control signals. No pinmux state was changed.
