# AArch64 boot handoff and memory contract

**Status:** source-backed generic contract prototype; not verified for DDV_sprout.
**Code:** [`arm64-boot-contract`](../crates/arm64-boot-contract/)

## Evidence boundary

The generic AArch64 Linux Image entry convention documents the primary CPU entry registers as `x0 = physical DTB address` and `x1` through `x3 = 0`; it also specifies an 8-byte-aligned DTB, a non-secure EL1 or EL2 entry, MMU off, masked interrupts, and cache/DMA handoff requirements ([kernel documentation](https://www.kernel.org/doc/html/v6.8/arch/arm64/booting.html)). The pinned `baremetal.llm` entry assembly preserves `x0` and passes it to `kernel_main`; both its QEMU and Alioth boot adapters parse that physical address as the FDT. See the pinned [`kernel/src/lib.rs`](https://github.com/quanliew28/baremetal.llm/blob/16e472e92fab852ebe6f63e9db72990e352784dc/kernel/src/lib.rs), [`platform/qemu-virt/src/lib.rs`](https://github.com/quanliew28/baremetal.llm/blob/16e472e92fab852ebe6f63e9db72990e352784dc/platform/qemu-virt/src/lib.rs), and [`platform/alioth/src/boot.rs`](https://github.com/quanliew28/baremetal.llm/blob/16e472e92fab852ebe6f63e9db72990e352784dc/platform/alioth/src/boot.rs).

This is enough to define a **candidate interface** for a later DDV adapter, not enough to assert that Nokia ABL invokes a custom image under this convention or satisfies its other entry requirements. Current read-only evidence establishes neither custom-image acceptance nor the initial exception level, MMU/cache state, DMA quiescence, or boot-time FDT lifetime on this handset.

## Contract prototype

`validate_primary_entry` checks a nonzero 8-byte-aligned `x0` and zero `x1`–`x3`. It deliberately does not dereference the pointer or claim it is mapped. A platform-specific FDT parser must validate the blob header, total size, structure/string blocks, cell widths, and all decoded ranges before constructing `BootObjects` or reservations.

The [`fdt-memory-map`](../crates/fdt-memory-map/) parser accepts an accessible FDT byte slice, validates a version-17 header and block bounds, decodes one- or two-cell RAM and reservation tuples, sorts/rejects overlapping RAM banks, and preserves memory-reservation entries. Static `/reserved-memory` `reg` extents become typed reservations. Dynamic `size` entries are marked unresolved instead of being assigned invented addresses. The FDT specification allows child reserved-memory nodes to use a static `reg` or a dynamically allocated `size` with optional alignment/allowed ranges ([reserved-memory specification](https://devicetree-specification.readthedocs.io/en/latest/chapter3-devicenodes.html#reserved-memory-node)).

`derive_free_regions` takes:

- Sorted, non-overlapping physical RAM banks decoded from `/memory`.
- Extents for the complete loaded image and validated FDT blob. The image extent must include BSS and static stacks.
- Typed reservations from the FDT memory-reservation block, `/reserved-memory`, firmware/boot allocations, framebuffer, and any platform-owned DMA or stack range not already covered by the image.
- A caller-owned output slice, so planning allocates nothing and reports required capacity before writing.

It rejects empty/overflowing ranges, unsorted or overlapping RAM banks, image/FDT extents outside reported RAM, insufficient output space, no free RAM, and unresolved reservations. Reservation intervals can be unordered, overlapping, or outside a RAM bank; their intersections are coalesced before emitting free ranges. Unknown reservation ownership is acceptable only when its physical extent is known and kept reserved. Dynamic reservations whose extent cannot be resolved must fail closed.

The code is a policy helper, not an FDT parser or physical allocator. It does not establish that `/memory` contains every usable bank, that all secure/shared firmware ownership is described, that MMIO ranges are absent from a malformed memory node, or that the chosen output memory is identity-mapped. Those are adapter gates. Before heap initialization, the platform adapter must also account for page-table, stack, image, FDT, firmware, crash-log, shared-memory, framebuffer, and DMA extents, and must prove that its MMU mapping covers every free range.

## QEMU and Alioth review

At pinned upstream commit `16e472e92fab852ebe6f63e9db72990e352784dc`, QEMU and Alioth both derive free memory from FDT RAM minus the image, FDT, FDT `memreserve`, and `/reserved-memory`. They use checked end arithmetic and bounded arrays. QEMU also excludes the framebuffer and RAM outside its map; Alioth additionally excludes its splash, ramoops, and optional carved DMA/GPU pools. Their platform-specific ranges, MMU mappings, GIC/timer addresses, and console constants are not reused here.

Useful reusable patterns are: parse once at boot, retain the validated DTB extent, use bounded parser output, fail on capacity overflow, sort/merge exclusions, subtract before initializing the heap, and make platform-owned allocations explicit. This crate implements only the interval-validation/subtraction portion with synthetic inputs.

## Synthetic tests

The model-free test suite covers register validation, alignment, RAM ordering/overlap, arithmetic overflow, boot objects outside RAM, intersecting and overlapping reservations, reservations outside reported RAM, all-RAM-reserved failure, unresolved reservation failure, and output-capacity atomicity. Test addresses are artificial and carry no Nokia claim.

Run the reproducible workspace checks from the repository root:

```sh
bash scripts/validate-portable-crates.sh
```

## DDV source and build observations

Fresh read-only properties on 2026-12-29 report Android 14 / SDK 34, `ro.lineage.version=21.0-20240901-UNOFFICIAL-Daredevil`, incremental `eng.root.20240901.175103`, build ID `AP2A.240805.005`, and display ID `lineage_Daredevil-userdebug 14 AP2A.240805.005 eng.root.20240901.175103`. The public Nokia-SDM660 project page lists a global Nokia 7.2 package named `lineage-21.0-20240901-UNOFFICIAL-Daredevil.zip` ([listing](https://github.com/Nokia-SDM660/Nokia-SDM660.github.io/blob/master/README.md)). The date and version match. This identifies the likely advertised build family, but no package was downloaded or signature/hash compared, so the installed binary's exact artifact provenance is **inferred**, not authenticated.

The public [`Nokia-SDM660/android_kernel_nokia_LC-SDM660`](https://github.com/Nokia-SDM660/android_kernel_nokia_LC-SDM660) repository describes itself as Longcheer SDM636/660 source. Its `android-15.0-GCC` branch head inspected on 2026-12-29 was `b3b44952020ec5b90fc126cb32346a60118739c0` (2023-11-12); its [`Makefile`](https://github.com/Nokia-SDM660/android_kernel_nokia_LC-SDM660/blob/b3b44952020ec5b90fc126cb32346a60118739c0/Makefile) declares Linux 4.4.205. This is a stronger family/version candidate than the previously inspected FIH-only candidate because DDV is listed as a Longcheer device in the [Nokia device-source organization](https://github.com/nokia-msm8998). It still predates the 2024 installed build and does not have an observed `black_caps+` identity or matching build hash.

In that same source revision:

- [`sdm636-mtp.dts`](https://github.com/Nokia-SDM660/android_kernel_nokia_LC-SDM660/blob/b3b44952020ec5b90fc126cb32346a60118739c0/arch/arm/boot/dts/qcom/sdm636-mtp.dts) exactly matches the live root model string, compatible list, board selector, and three PMIC tuples.
- [`sdm636.dtsi`](https://github.com/Nokia-SDM660/android_kernel_nokia_LC-SDM660/blob/b3b44952020ec5b90fc126cb32346a60118739c0/arch/arm/boot/dts/qcom/sdm636.dtsi) declares `qcom,msm-id = <345 0>` (`0x159 0`).
- [`sdm660.dtsi`](https://github.com/Nokia-SDM660/android_kernel_nokia_LC-SDM660/blob/b3b44952020ec5b90fc126cb32346a60118739c0/arch/arm/boot/dts/qcom/sdm660.dtsi) declares `qcom,msm-id = <317 0>` (`0x13d 0`), which matches the live selector.
- `sdm660-mtp.dts` uses an SDM660 root model/compatible but the same board and PMIC selectors, showing those selectors alone do not distinguish the two source families.

This narrows the live conflict: the root properties match a stock SDM636 MTP source file while the live MSM selector matches the SDM660 base source file. A customized composite, a later property override, a stale/mixed DTB, or another source revision could explain it; none has been proven. The `qcom,sdm660-pinctrl` node and Android `ro.board.platform=sdm660` remain corroborating evidence but cannot erase the direct mismatch. Physical SoC and exact booted DTB remain **UNKNOWN**.
