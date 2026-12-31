# Nokia 7.2 First-Boot Diagnostic Probe Plan (`platform/nokia-probe`)

**Status:** Build-verified offline (`aarch64-unknown-none`, PIE AArch64 `Image`). **NOT YET BOOTED ON DEVICE.** Blocked pending Gate 4 confirmation and explicit user authorization.

## 1. Purpose & Non-Destructive Safety Guarantees

`platform/nokia-probe` is a minimal, strictly read-only AArch64 diagnostic image intended to close the remaining Nokia 7.2 (`DDV_sprout`, physical SDM660) hardware gates on a **RAM-only `fastboot boot`** without flashing or modifying any storage partition.

What `nokia-probe` **does**:
1. Exposes a standard 64-byte AArch64 Linux `Image` header (`magic = ARM\x64`, `text_offset = 0x80000`, `flags = 0x0a` LE / 4 KiB / place-anywhere).
2. Preserves `x0..x3` at `_entry`, zeroes its own 64 KiB `.bss` stack, and self-relocates its `R_AARCH64_RELATIVE` table from the actual runtime load address (`adr x23, _image_start`) — zero hardcoded kernel load address.
3. Reads architected CPU and MMU/cache registers (`CurrentEL`, `SCTLR_EL1`, optional `SCTLR_EL2`, `MAIR_EL1`, `TCR_EL1`, `MIDR_EL1`, `ID_AA64PFR0_EL1`, `ID_AA64ISAR0_EL1`, `ID_AA64ISAR1_EL1`) without modifying MMU, caches, or exception routing.
4. Validates `x0..x3` with `arm64-boot-contract` and inspects the live `x0` FDT read-only with `fdt-memory-map` (reporting RAM banks, `/memreserve/` count, static `/reserved-memory` count and span, reusable `shared-dma-pool` count/size, other unresolved dynamic reservations, and any parser error cleanly on screen).
5. Renders 4 horizontal RGBW calibration bars (RED, GREEN, BLUE, WHITE with white left/right edge markers to detect channel swaps or stride skew immediately) plus the diagnostic report via `fb-console` (`scale = 2`, 67×67 text grid on `1080×2340`) to the explicitly selected `splash_region@9d400000` (`0x9d40_0000`, 35 MiB), cleans D-cache to PoC if caches are active, and parks in an idle `wfe` loop.

What `nokia-probe` **never touches**:
- **Zero writes** to UFS/eMMC storage, partition tables, `boot_a`/`boot_b`, `dtbo`, or NV items.
- **Zero writes** to PMIC, clocks, regulators, modem/ADSP/CDSP/Venus, GIC/interrupts, UART, or MMU control registers.

## 2. Explicit Build Commands (Zero Hidden Defaults)

Building the bare-metal binary requires explicitly opting into both the verified framebuffer target (`splash-9d400000`) and **exactly one** pixel format feature (`fmt-rgb888`, `fmt-bgr888`, `fmt-xrgb8888`, `fmt-xbgr8888`, or `fmt-bgrx8888`), plus optional `stride-4352` for 32-bit Linux `fb0` stride alignment:

```bash
# Example A: 24-bit packed RGB888 (common Qualcomm ABL/LK continuous-splash format, stride = 3240)
cargo +1.94.0 build \
    --manifest-path platform/nokia-probe/Cargo.toml \
    --target aarch64-unknown-none \
    --features baremetal,splash-9d400000,fmt-rgb888 \
    --release --locked --offline

# Example B: 32-bit XRGB8888 with verified Linux fb0 stride (4352 bytes/row)
cargo +1.94.0 build \
    --manifest-path platform/nokia-probe/Cargo.toml \
    --target aarch64-unknown-none \
    --features baremetal,splash-9d400000,fmt-xrgb8888,stride-4352 \
    --release --locked --offline
```

Extract the raw AArch64 `Image` binary using Rust's bundled `llvm-objcopy`:

```bash
sysroot="$(rustc +1.94.0 --print sysroot)"
host="$(rustc +1.94.0 -vV | sed -n 's/^host: //p')"
"$sysroot/lib/rustlib/$host/bin/llvm-objcopy" -O binary \
    target/aarch64-unknown-none/release/nokia-probe \
    target/aarch64-unknown-none/release/nokia-probe.img
```

### Interpreting the Visual Calibration Bars on First Boot
- **Top-to-bottom bands are RED, GREEN, BLUE, WHITE with crisp vertical white edges:** exact pixel format and row stride confirmed.
- **Top band is BLUE and 3rd band is RED (edges remain vertical):** R/B channel order is swapped (`Rgb888` ↔ `Bgr888` or `Xrgb8888` ↔ `Xbgr8888`).
- **Bands/edges shear diagonally or show rainbow striations:** bytes-per-pixel (`24 bpp` vs `32 bpp`) or row stride (`4320` vs `4352`) mismatch.

## 3. Missing Gate 4 Inputs Required Before Any Boot Attempt

Do **not** assemble a `boot.img` or run `fastboot boot` until every Gate 4 item below is verified from an authentic Nokia 7.2 (`DDV_sprout`) boot image or official LineageOS build artifact:

1. **Android `boot.img` header version & layout:** Confirm header version (`v0`/`v1`/`v2`), `page_size` (typically `4096`), and exact load offsets (`--base`, `--kernel_offset`, `--ramdisk_offset`, `--tags_offset`, `--second_offset`, `--dtb_offset` if v2) from an actual Nokia 7.2 `boot.img` via `unpack_bootimg` / Python header parser.
2. **DTB delivery mechanism expected by Nokia ABL:** Confirm whether ABL expects a **gzipped/uncompressed `Image.gz-dtb` (appended DTB)** or a separate v2 **`--dtb` section**, and obtain a confirmed matching DTB (never fabricate a DTB).
3. **Host packaging & transport tools (currently missing on Ubuntu host):**
   - `fastboot` (Android platform-tools): **MISSING** locally (only `adb` is present).
   - `mkbootimg` / `unpack_bootimg` (AOSP `mkbootimg` Python scripts): **MISSING** locally (`python3` and `gzip` are present).
   - Reference Nokia 7.2 `boot.img` / LineageOS zip: **NONE** present locally.
4. **Bootloader unlock & RAM-boot capability check:** Confirm `fastboot getvar unlocked` / `fastboot boot` support before attempting a RAM-only boot (note: on locked bootloaders, `fastboot boot` is rejected cleanly by ABL without modifying flash).

## 4. RAM-Only `fastboot boot` Procedure & Instant Rollback (Future — Requires Explicit Authorization)

When Gate 4 is closed and the user explicitly authorizes a hardware test:

1. **Package in RAM-only `boot.img` (host-only):** Pack `nokia-probe.img` (compressed or uncompressed per Gate 4) with the verified DTB and exact confirmed `boot.img` header fields into a temporary `probe-boot.img`.
2. **Enter bootloader (non-destructive):** `adb reboot bootloader` (or hardware key combo), then verify the handset is visible via `fastboot devices`.
3. **RAM-only boot (NEVER `fastboot flash`):**
   ```bash
   fastboot boot probe-boot.img
   ```
   `fastboot boot` uploads the image solely into volatile DRAM and jumps to it; it does **not** write to `boot_a`, `boot_b`, or any persistent partition.
4. **Capture the output:** Photograph the screen (calibration bars + all 4 diagnostic sections: entry registers, `CurrentEL`/`SCTLR`/`MAIR`/`TCR`, `MIDR`/CPU features, and live FDT `/memreserve/` + `/reserved-memory` counts).
5. **Rollback / return to Android:**
   - **Normal rollback:** Hold the physical **Power** button for ~10–15 seconds until the device hard-resets; ABL boots the untouched installed Android (`slot_suffix=_b`) normally.
   - **If display stays black (e.g., ABL disabled continuous splash or different FB address/format):** Hold **Power** for ~10–15 seconds to force a clean hardware reset back into untouched Android. No persistent state was altered.
