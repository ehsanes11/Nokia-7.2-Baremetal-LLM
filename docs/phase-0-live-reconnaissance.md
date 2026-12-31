# Phase 0 live reconnaissance — 2026-12-29

## Repository and access context

- Checkout: `/home/tala/Nokia-7.2-Baremetal-LLM-repo`
- Remote: `https://github.com/ehsanes11/Nokia-7.2-Baremetal-LLM.git`
- Branch: `main`, tracking `origin/main`
- Worktree was clean before these Phase 0 documentation changes.
- The earlier generated local artifacts at `/home/tala/Nokia-7.2-Baremetal-LLM` were preserved unchanged; that directory is not the Git checkout.
- Host-context ADB detected a Nokia 7.2, device codename `DDV_sprout`. Its serial is intentionally redacted in the log.
- All handset operations in this capture were reads through the Android shell (uid 2000). No root command, Fastboot mode transition, reboot, or write was attempted.

## Findings

| Finding | Classification | Evidence / limit |
|---|---|---|
| Host is Ubuntu 24.04.5 LTS, kernel `6.8.0-163-generic`, x86_64; Git 2.43.0 and ADB 1.0.41 are available. | VERIFIED | Host commands in sanitized log |
| `dtc`, Rust/Cargo, and `qemu-system-aarch64` are unavailable on PATH. | VERIFIED | Read-only command lookup |
| Handset Android properties report Nokia 7.2 / `DDV_sprout` / `Daredevil_00WW`. | VERIFIED | `getprop` |
| Android release is internally inconsistent: release `14`, SDK 34, LineageOS 21 display/version properties versus fingerprint text identifying Android 11 / `RKQ1.210607.001`. | VERIFIED | Direct property values conflict; root cause INFERRED/UNKNOWN |
| `ro.board.platform=sdm660`, but live DT root model/compatible identify SDM636 MTP. | VERIFIED | Direct property and `/proc/device-tree` reads conflict; actual board/DT selection UNKNOWN |
| Linux kernel is `4.4.205-black_caps+`, ARM64, built 2024-09-01. | VERIFIED | `uname -a`, `/proc/version` |
| Eight CPUs are online in two four-core topology packages; kernel config enables SMP, GICv3, ARM timer, PSCI firmware, and MSM HSUART. | VERIFIED | sysfs and readable `/proc/config.gz` |
| Linux `MemTotal` is 5,872,668 kB; Device Tree declares two RAM ranges, `0x80000000/0x80000000` and `0x100000000/0xfd8c0000`. | VERIFIED | `/proc/meminfo`, decoded DT `reg`; marketed RAM SKU INFERRED/UNKNOWN |
| Static reserved regions are partially inventoried in `docs/device-tree.md`; some dynamic/no-reg children remain unknown. | VERIFIED / INACCESSIBLE | Exported DT children; no complete physical reservation map |
| GIC node is `arm,gic-v3` with three interrupt cells; PSCI says `arm,psci-1.0` via SMC. | VERIFIED | Exported DT and kernel config |
| UART `c1af000` is enabled/bound to `msm_serial_hs`; UART runtime is suspended and no console is listed. | VERIFIED | DT, sysfs, and console interface |
| UART's third interrupt-map parent `0xe1` did not resolve to a visible `phandle` property. | VERIFIED / UNRESOLVED | Read-only exported-tree traversal; mapping remains unknown |
| Android properties report slot B, verified boot `orange`, and `ro.boot.flash.locked=0`. | VERIFIED as properties | No fresh Fastboot query; bootloader state is not independently reverified in this pass |
| Runtime SELinux mode. | UNKNOWN | `getenforce` is permission denied; boot property says `permissive` only |
| Full FDT blob, raw DTB hash, and root-only data. | INACCESSIBLE | `/sys/firmware/fdt` mode `0400`; shell uid is 2000; no root access attempted |
| `/proc/cmdline` and `/proc/bootconfig`. | INACCESSIBLE | Permission denied / path absent |

## Documentation contradictions

1. `docs/bootloader.md` previously described Android 11 from the fingerprint. Current properties report Android 14 / LineageOS 21 while the fingerprint still embeds Android 11. The new entry records the conflict and does not select one as authoritative.
2. `docs/device-tree.md` recorded a live SDM660 root compatible set. Current `/proc/device-tree` identifies SDM636 MTP, while `ro.board.platform` reports SDM660. This could be a device-tree selection/build inconsistency, but the explanation is **INFERRED**, not verified. Do not use the current root compatible to decide the actual SoC without independent validation.
3. The repository's hardware table lists 4 GB as an unverified expected configuration. Current `MemTotal` and DT regions indicate more addressable/usable memory than that expectation. Neither Linux `MemTotal` nor DT RAM declaration alone proves the retail SKU; preserve the 4 GB statement only as a stale public-source expectation and mark the actual installed RAM variant unresolved.
4. Prior docs report a bootloader Fastboot `unlocked=yes`, `secure=yes`, and current slot B. This session did not re-enter Fastboot. Fresh Android properties report slot B, `orange`, and `flash.locked=0`, which are compatible with the older observation but do not replace a current Fastboot check.
5. The boot arguments refer to `ttyMSM0` and an early-console address at disabled node `c170000`; the current tree enables `c1af000`, whose runtime TTY is `ttyHS0`. The active console remains unconfirmed.
6. The UART interrupt-map's first two entries resolve to GIC specifiers; the final `0xe1` target remains unresolved. Earlier docs correctly left it open; this capture confirms it was not resolved by visible `phandle` files.

## Safety and remaining work

No device setting, partition, boot slot, or configuration was changed. No Fastboot, reboot, flash, erase, format, set-active, or root operation ran. The raw FDT was not copied. The sanitized log omits the handset serial, PSN, storage UUID, and serial-bearing boot-argument fields.

Phase 0 is not complete for the actual board identity or full DT validation. Resolve the SDM636/SDM660 mismatch against trusted build/source provenance and a root-authorized FDT acquisition before choosing any SoC-specific design. Resolve phandle `0xe1` and independently validate all interrupt-map parent cell widths. Obtain a trusted exact-build kernel/DT source and identify the handset SKU before Phase 1 implementation planning. Keep all device work read-only.

## Phase 0.3 hardware identity verification — 2026-12-29

### Repository and local candidate inventory

At the start of this pass, the repository was on `main`, tracking `origin/main`. Existing local changes were present in `docs/bootloader.md`, `docs/device-tree.md`, and `docs/hardware.md`, plus the untracked Phase 0 report and log. They were preserved. The origin URL remained `https://github.com/ehsanes11/Nokia-7.2-Baremetal-LLM.git`.

A read-only search of the checkout and `/home/tala` found no `.dtb`, `.dts`, or `.dtsi` files. The four candidate DTB details below therefore come from the existing static-analysis record in `docs/bootloader.md`, not a fresh inspection of candidate binaries. No firmware, APK, or ZIP was extracted or executed.

### Live selector comparison

Fresh ADB reads from uid 2000 returned these exact big-endian bytes:

```text
qcom,msm-id:  00 00 01 3d 00 00 00 00
qcom,board-id: 00 00 00 08 00 00 00 00
qcom,pmic-id record 1: 00 01 00 1b 01 01 01 1a 00 00 00 00 00 00 00 00
qcom,pmic-id record 2: 00 01 00 1b 02 01 01 1a 00 00 00 00 00 00 00 00
qcom,pmic-id record 3: 00 01 00 1b 01 02 00 1a 00 00 00 00 00 00 00 00
```

The MSM ID decodes to `<0x13d 0>` and board ID to `<8 0>`. Comparing against the repository's static candidate record:

| Candidate DTB | Static compatible / MSM ID | Board and PMIC selector comparison | Result from recorded evidence |
|---|---|---|---|
| 1 | SDM636 / `<0x159 0>` | Board `<8 0>` and all three PMIC tuples recorded as matching | Does not match live MSM ID |
| 2 | SDM636 / `<0x159 0>` | Board `<8 0>` and all three PMIC tuples recorded as matching | Does not match live MSM ID |
| 3 | SDM660 / `<0x13d 0>` | Board `<8 0>` and all three PMIC tuples recorded as matching | Matches all recorded live selectors |
| 4 | SDM660 / `<0x13d 0>` | Board `<8 0>` and all three PMIC tuples recorded as matching | Matches all recorded live selectors |

Thus the fresh live selectors independently confirm the recorded selector values and support DTB 3/4 as selector matches, while rejecting DTB 1/2 on MSM ID. Since candidate files are not present locally, their property bytes and selector comparison were **CONFIRMED STATIC** from the dated repository record, not freshly revalidated. Selector match does not prove which DTB the bootloader selected or resolve the live root's SDM636-compatible strings.

### Fresh UART interrupt-map phandle resolution

Fresh live reads show `/soc/uart@c1af000` compatible `qcom,msm-hsuart-v14`, `status=ok`, and `reg` bytes:

```text
0c 1a f0 00 00 00 02 00 0c 18 40 00 00 01 f0 00
```

Its own `phandle` and `interrupt-parent` are both `0x1b1`; the live phandle scan resolves `0x1b1` to this UART nexus node. The UART has `#address-cells=<0>`, `#interrupt-cells=<1>`, `interrupts=<0 1 2>`, and `interrupt-names="core_irq bam_irq wakeup_irq"`. The `interrupt-map` remains 16 big-endian cells:

```text
<0 1 0 0 0x71 0 1 1 0 0 0xef 0 2 0xe1 0x11 0>
```

Live resolution now establishes:

| Phandle | Resolved live node | Evidence |
|---:|---|---|
| `0x1` | `/soc/interrupt-controller@17a00000` | `compatible=arm,gic-v3`, `#interrupt-cells=<3>`, interrupt-controller present |
| `0x1b1` | `/soc/uart@c1af000` | UART's own `phandle` equals its `interrupt-parent`; it acts as the interrupt nexus with an `interrupt-map` |
| `0xe1` | `/soc/pinctrl@03000000` | `compatible=qcom,sdm660-pinctrl`, `#interrupt-cells=<2>`, `#gpio-cells=<2>`, interrupt-controller present |

The first two map entries resolve to GIC specifiers `<0 113 0>` and `<0 239 0>`. The final entry is child specifier `<2>` to phandle `0xe1`, followed by cells `<0x11 0>`. The pinctrl node does not expose `#address-cells`; with zero parent address cells, the two remaining cells fit its two-cell interrupt specifier and likely represent GPIO 17 with flags 0 (**INFERENCE**, pending binding/source confirmation). Do not assign an electrical trigger type or Linux IRQ number from this alone. The phandle target itself is now **CONFIRMED LIVE**; the exact final specifier interpretation is not.

Notably, the resolved pinctrl node advertises `qcom,sdm660-pinctrl`, while the live root says SDM636. This adds a second direct Device Tree identity inconsistency. The exact silicon/board remains **UNKNOWN** despite the strong selector match to static SDM660 candidates.

### Build fingerprint mismatch follow-up

Fresh properties report `ro.build.version.release=14`, SDK `34`, codename `REL`, build ID `AP2A.240805.005`, and a LineageOS 21 display/version. However:

- `ro.build.fingerprint` and `ro.system.build.fingerprint` both contain Android 11 / `RKQ1.210607.001` / Nokia build `00WW_3_690`.
- `ro.vendor.build.fingerprint`, `ro.bootimage.build.fingerprint`, and `ro.odm.build.fingerprint` contain Android 10 / `QKQ1.191014.001` / Nokia build `00WW_2_340`.
- `ro.product.build.fingerprint` is empty.

This confirms a mixed/stale fingerprint property set. The running system release properties indicate Android 14, but the reason the system/product fingerprint remains Android 11-era is **UNKNOWN**; the vendor/boot/ODM Android 10 values may reflect older base partitions (**INFERENCE**). Properties alone do not authenticate the installed image or its source.

### Phase 0.3 status

- **Confirmed live:** handset identity properties, Android 14/SDK 34 release properties, kernel/ARM64, live selector bytes, UART properties, and phandle resolutions `0x1`, `0x1b1`, `0xe1`.
- **Confirmed static:** the dated repository record says candidate DTBs 3/4 match `<0x13d 0>`, `<8 0>`, and all three PMIC records; DTBs 1/2 differ on MSM ID.
- **Inference:** the final UART map cells likely encode GPIO 17 with flags zero if the pinctrl interrupt-parent address-cell count is zero.
- **Unknown:** physical SoC/board identity, bootloader-selected DTB, exact source/image provenance, and complete semantic interpretation of the final map entry.

Phase 0 exit criteria are **not met**. The selector evidence narrows candidates to DTB 3/4 statically, but the contradictory live root and pinctrl compatibles prevent a definitive hardware identity. Fresh candidate DTB files or a trusted exact-build DT source and an independently validated full live DT are still needed.

### Interrupt-map notation correction

The exact fresh 64-byte capture decodes to 16 cells: `<0 1 0 0 0x71 0 1 1 0 0 0xef 0 2 0xe1 0x11 0>` (grouped by entry widths 6, 6, and 4: `<0 1 0 0 0x71 0>`, `<1 1 0 0 0xef 0>`, `<2 0xe1 0x11 0>`). The 2026-12-24 compact cell list originally omitted a zero before `0x71` and inserted an extra zero before `0xef`; the raw 64-byte capture in `logs/phase-0-host-capture.txt` and this entry grouping are authoritative. The first two GIC mappings decode to `<0 113 0>` and `<0 239 0>`, and the last entry has child `<2>`, parent phandle `0xe1`, and two remaining cells `<0x11 0>`. Since the resolved parent lacks an explicit `#address-cells`, treating those last two cells as its interrupt specifier remains conditional on zero parent unit-address cells.

## 2026-12-29 follow-up — build identity and public source comparison

### Fresh read-only build properties

The host-context read-only command was:

```sh
adb shell 'for p in ro.build.version.release ro.build.version.sdk ro.build.version.incremental ro.build.id ro.build.display.id ro.build.fingerprint ro.system.build.fingerprint ro.vendor.build.fingerprint ro.product.build.fingerprint ro.bootimage.build.fingerprint ro.odm.build.fingerprint ro.lineage.version ro.lineage.build.version ro.product.device ro.product.name ro.product.model ro.board.platform ro.boot.hardware; do printf "%s=" "$p"; getprop "$p"; done; printf "kernel="; uname -a'
```

Sanitized result (there was no serial in the capture):

```text
ro.build.version.release=14
ro.build.version.sdk=34
ro.build.version.incremental=eng.root.20240901.175103
ro.build.id=AP2A.240805.005
ro.build.display.id=lineage_Daredevil-userdebug 14 AP2A.240805.005 eng.root.20240901.175103
ro.build.fingerprint=Nokia/Daredevil_00WW/DDV_sprout:11/RKQ1.210607.001/00WW_3_690:user/release-keys
ro.system.build.fingerprint=Nokia/Daredevil_00WW/DDV_sprout:11/RKQ1.210607.001/00WW_3_690:user/release-keys
ro.vendor.build.fingerprint=Nokia/Daredevil_00WW/DDV_sprout:10/QKQ1.191014.001/00WW_2_340:user/release-keys
ro.product.build.fingerprint=
ro.bootimage.build.fingerprint=Nokia/Daredevil_00WW/DDV_sprout:10/QKQ1.191014.001/00WW_2_340:user/release-keys
ro.odm.build.fingerprint=Nokia/Daredevil_00WW/DDV_sprout:10/QKQ1.191014.001/00WW_2_340:user/release-keys
ro.lineage.version=21.0-20240901-UNOFFICIAL-Daredevil
ro.lineage.build.version=21.0
ro.product.device=DDV_sprout
ro.product.name=Daredevil_00WW
ro.product.model=Nokia 7.2
ro.board.platform=sdm660
ro.boot.hardware=qcom
kernel=Linux localhost 4.4.205-black_caps+ #1 SMP PREEMPT Sun Sep 1 17:56:27 IST 2024 (nobody@android-build) (gcc version 4.9.x 20150123) aarch64 Toybox
```

The live Lineage version date matches the public listing name `lineage-21.0-20240901-UNOFFICIAL-Daredevil.zip`. This is a strong name/date match, but the installed package itself was not downloaded or cryptographically compared. The reason the system fingerprint remains Android 11-era while Lineage version properties say 21 / Android 14 remains **UNKNOWN**.

### Longcheer source evidence

Read-only GitHub API inspection found the Longcheer kernel branch `android-15.0-GCC` at `b3b44952020ec5b90fc126cb32346a60118739c0` (2023-11-12). Its Makefile reports Linux 4.4.205. In that revision:

- `sdm636-mtp.dts` has the exact live root model string, compatible list, board selector, and PMIC tuples.
- The included `sdm636.dtsi` declares MSM ID decimal 345 (`0x159`).
- `sdm660.dtsi` declares MSM ID decimal 317 (`0x13d`), equal to the live MSM selector.
- `sdm660-mtp.dts` has SDM660 root strings but the same board and PMIC selectors as the SDM636 MTP source.

This source result narrows the conflict to a mixed set of live root and MSM-selector evidence. It does not prove the inspected source branch built the installed kernel, explain the property mixture, or identify the physical SoC. The exact source files and branch hash are linked in `docs/boot-contract.md`.

### Host-side generic contracts

Added synthetic, no-unsafe Rust prototypes for ARM64 entry-register validation, FDT RAM/reservation parsing, interval subtraction, and conservative per-core NEON backend selection. These tests do not consume the live phone FDT or any Nokia address. Results: boot contract 11 passed; FDT memory parser 7 passed; feature policy 5 passed. Their limitations and commands are in `docs/boot-contract.md` and `docs/cpu-feature-policy.md`.
