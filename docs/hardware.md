# Hardware inventory

## Known starting point (not yet device-verified)

| Item | Current value | Evidence/status |
|---|---|---|
| Product | Nokia 7.2 | User-reported handset; exact SKU unknown |
| Device codename | `DDV_sprout` | Listed by the TeamWin Nokia 7.2 device tree; verify on handset |
| SoC | Qualcomm Snapdragon 660 (SDM660) | **VERIFIED physical silicon** via `/sys/devices/soc0` (`soc_id=317`, `machine=SDM660`, `raw_id=140`, `revision=1.0`, `foundry_id=3`) and SMEM firmware (`Sdm660LA`, `SDM660_GEN_PACK`, `660.adsp`, `660.cdsp`). Live DT root `qcom,sdm636-mtp` is a running-kernel DTB string artifact carrying `qcom,msm-id=<0x13d 0>` (`317`). |
| CPU architecture | ARM64 (8 cores: 4× `0x51/0x801` @ 1.843 GHz + 4× `0x51/0x800` @ 2.208 GHz) | **VERIFIED** via `/proc/cpuinfo` (`Features: fp asimd evtstrm aes pmull sha1 sha2 crc32`; NEON present, no DotProd/FP16) |
| GPU | Qualcomm Adreno 512 (`Adreno512v1`, max 647 MHz) | **VERIFIED** via `/sys/class/kgsl/kgsl-3d0/gpu_model` and `max_gpuclk` (corrects earlier TeamWin listing of Adreno 509, which belongs to SDM636) |
| Display panel | Tianma FT8719 FHD+ MIPI DSI video-mode panel (`1080×2340`, 60 Hz) | **VERIFIED** via `/sys/class/graphics/fb0/*` (`32 bpp`, `stride=4352`, `virtual_size=1080,4680`) and `chosen/bootargs` (`panelhwid=101`) |
| RAM | 6 GiB class (`0x8000_0000..0x1_fd8c_0000` declared in DT; Linux `MemTotal` 5,872,668 kB) | **VERIFIED** DT declaration and Linux `MemTotal`; retail SKU label inferred (`androidboot.skuid=600WW`) |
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

The Android system release and fingerprint conflict remains unresolved.

## Read-only silicon, GPU, and display capture — 2026-12-31

A follow-up read-only ADB capture (uid 2000, no root, no Fastboot/reboot) resolved the physical SoC identity and documented the active display pipeline:

| Item | Verified observation | Status |
|---|---|---|
| SoC identity (`/sys/devices/soc0`) | `soc_id=317` (`0x13d`), `machine=SDM660`, `raw_id=140`, `revision=1.0`, `foundry_id=3`, `hw_platform=MTP`, `vendor=Qualcomm` | VERIFIED physical SDM660 |
| SMEM firmware images (`/sys/devices/soc0/images`) | XBL `BOOT.XF.1.4-00287-S660LZB-1` (`Sdm660LA`), MPSS `SDM660_GEN_PACK`, ADSP `660.adsp.prodQ`, CDSP `660.cdsp.prodQ` | VERIFIED |
| GPU (`/sys/class/kgsl/kgsl-3d0`) | `gpu_model=Adreno512v1`, `max_gpuclk=647000000` (647 MHz; available: 647/588/465/370/266/160 MHz) | VERIFIED (rules out SDM636 Adreno 509) |
| CPU features (`/proc/cpuinfo`) | `Hardware: Qualcomm Technologies, Inc SDM660`; 4× `0x51/0x801` + 4× `0x51/0x800`; `Features: fp asimd evtstrm aes pmull sha1 sha2 crc32` | VERIFIED (NEON yes; no DotProd/FP16) |
| Primary display (`/sys/class/graphics/fb0`) | `tianma ft8719 fhdplus video mode dsi panel` (`mipi dsi video panel`), `U:1080x2340p-60`, `bits_per_pixel=32`, `stride=4352`, `virtual_size=1080,4680`, `panelhwid=101` | VERIFIED (ABL-stage format/stride still unverified) |
| Pstore / ramoops | `# CONFIG_PSTORE is not set` in `/proc/config.gz`; `/sys/fs/pstore/` absent | VERIFIED unavailable |
| Restricted interfaces (uid 2000) | `/sys/firmware/fdt` (`411640` bytes, mode `0400`), `/proc/iomem`, `/proc/cmdline`, `/dev/block/by-name/boot_b` (`0600`) | INACCESSIBLE without root |

This explains the earlier DT contradiction: the handset silicon and Qualcomm SMEM firmware are **verified SDM660** (`soc_id=317`, `Adreno512v1`), while the running `4.4.205-black_caps+` kernel's DTB carries root strings from `sdm636-mtp.dts` paired with `qcom,msm-id=<0x13d 0>` so ABL selected it on SDM660 hardware.


## Bare-metal first-boot silicon verification — 2026-12-31 (`platform/nokia-probe`)

Verified directly on physical Nokia 7.2 silicon via non-destructive RAM-only `fastboot boot` of `platform/nokia-probe` (Android boot image v1, `page_size=4096`, `kernel_addr=0x00008000`, `ramdisk_addr=0x01000000`, `second_addr=0x00f00000`, `tags_addr=0x00000100`, `os_version=9.0.0`, `patch=2019-12`, `Image.gz-dtb`):

| Item | Verified live bare-metal observation | Status |
|---|---|---|
| Entry exception level & MMU/caches | `CurrentEL=1 (raw=0x4)`, `M=0 C=0 I=0`, `SCTLR_EL1=0x0000000000c00800`, `MAIR_EL1=0x00000000ffbb4400`, `TCR_EL1=0x000000018080351f` | VERIFIED |
| Boot register & image handoff | `x0=0x83200000` (live FDT), `x1=0`, `x2=0`, `x3=0`; PIE `Image` loaded at `0x8008_0000` (`relocs=54`) | VERIFIED |
| Boot-core CPU ID & features | `MIDR_EL1=0x51af8014` (`imp=0x51 part=0x801 r10p4`), `PFR0=0x0000000001002222`, `ISAR0=0x0000000000011120`, `ISAR1=0x0` → `neon=1`, `fp16=dotprod=i8mm=sve=0`, `policy_backend=aarch64-neon` | VERIFIED |
| ABL continuous-splash framebuffer | `0x9d40_0000` (`splash_region@9d400000`, 35 MiB), `1080×2340`, **`Xrgb8888` (32 bpp)**, **tight `stride = 4320` bytes/row** (confirmed via pure RED/GREEN/BLUE/WHITE calibration bars; `stride=4352` produced an exact +8 px/row slant) | VERIFIED |
| Live ABL FDT memory & reservations | `totalsize=410,052 B`, `RAM[0]=0x8000_0000..0x1_0000_0000` (2048 MiB), `RAM[1]=0x1_0000_0000..0x1_fd8c_0000` (4056 MiB), `/memreserve/ count=0`, `static /reserved-memory=9` (`0x8560_0000..0x9f80_0000`), `shared-dma-pool(reusable)=5` (172 MiB), `other unresolved dynamic=0` | VERIFIED |


## Bare-metal LLM inference verification on physical silicon — 2026-12-31 (`platform/nokia-llm`)

Executed `models/stories15M-q4_0.gguf` (`19,077,344` bytes, `Q4_0`, 6 layers, dim 288, vocab 32,000) directly on physical Nokia 7.2 (`DDV_sprout`, SDM660) via non-destructive RAM-only `fastboot boot tmp/nokia-llm-boot.img`:

| Metric | Verified physical silicon measurement |
|---|---|
| Image & entry | `base=0x8008_0000`, `relocs=1585`, `EL=1`, `SCTLR=0xc00800`, `MIDR=0x51af8014` (`neon=1`, `aarch64-neon`) |
| Live FDT & zero-copy initrd | `FDT=410,128 B` (`ram_banks=2`, `static_res=9`, `cma_pools=5`), `INITRD base=0x8340_0000 size=19,077,344 B` |
| XPU-safe EL1 MMU + caches | `sctlr=0xc01805`, `wb_2m=2923` (Normal WB-WA), `fb_nc_2m=5` (Normal Non-Cacheable splash), `skip_res=124` (unmapped carveouts) |
| Upper Bank 1 heap | `base=0x1_0000_0000`, `size=64 MiB`, `bounds=PASS`, `peak_live=3,592,143 B`, `peak_blk=4,539,232 B` |
| Generic timer (`CNTFRQ_EL0`) | `19,200,000 Hz` (19.2 MHz Qualcomm XO timer) |
| Model load (`Gguf` + `Tokenizer` + `Model`) | `54,111 us` (`54.1 ms`) |
| **Prefill throughput** | **`152.42 tok/s`** (`6.5 ms/tok`, 5 tokens in `32,802 us`) |
| **Decode throughput (single-core NEON)** | **`51.83 tok/s`** (`19.2 ms/tok`, 63 tokens in `1,215,323 us`) |
| Reclamation & determinism | `base=1,294,495`, `after1=1,294,495`, `after2=1,294,495`, `free_blks=1`, `ok=true`, `DETERMINISM (8/8): PASS`, `NOKIA 7.2 BARE-METAL LLM PASS` |


## 8-core PSCI 1.0 SMP bare-metal LLM verification — 2026-12-31 (`boot_b`, `platform/nokia-llm`)

Booted `tmp/nokia-llm-smp-boot.img` (with secondary core stacks placed in upper Bank 1 at `0x1_0400_0000`, `image_size=0x145000`, `stories15M-q4_0.gguf` initrd at `0x8340_0000..0x8463_18e0`) directly from `boot_b` on physical Nokia 7.2 (`DDV_sprout`, SDM660):

| Configuration | Active cores | Prefill (`tok/s`) | Prefill scaling | Decode (`tok/s`) | Token parity |
|---|---:|---:|---:|---:|---|
| `1x Silver` (primary boot core) | 1 | `153.12` | `1.00×` | `51.31` | Baseline (64/64) |
| `Gold+Silver` (4 Gold + primary) | 5 | `249.68` | `1.63×` | `50.98` | `64/64 OK` |
| `ALL cores` (4 Gold + 4 Silver) | 8 | **`280.00`** | **`1.83×`** | `50.97` | `64/64 OK` |

- **PSCI 1.0 bring-up:** `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon` (zero GIC/IRQ/clock/PMIC MMIO).
- **MMU, Heap & Integrity:** `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`, `HEAP: base=0x1_0000_0000 size=64 MiB stacks=0x1_0400_0000`, `peak_live=3,591,503 B`, `peak_blk=4,538,496 B`, `RECLAIM: base=1,294,495 after1=1,294,495 after2=1,294,495 free_blks=1 ok=true`, `SMP TOKEN PARITY (64/64): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`, 104 px top margin cleared the teardrop camera notch.
- **Scaling analysis:** Batched prefill scales cleanly (`1.83×` across 8 cores), while batch=1 autoregressive decode on tiny `dim=288` `stories15M` is fork-join barrier/synchronization-bound per matvec; decode SMP scaling requires larger hidden dimensions (`dim >= 576–2048`) or coarser work partitioning.


## Optimized 4-way 8-core SMP benchmark — 2026-12-31 (`boot_b`, commit `baa66df`)

After overriding `platform_api::WorkerPool::run_chunked` and `run_chunked_bytes` in parallel (fixing the serial default previously taken by `inference-core::matvec_fused`, RoPE, attention, and quantization during batch=1 decode), adding bounded hybrid spin-before-`wfe` (`HYBRID_SPIN_ITERS = 2048`), and adding a dedicated Gold-cluster driver (`exec_on_slot` + `view_from_driver`), `tmp/nokia-llm-gold-bench-boot.img` ran all 4 configurations on `stories15M-q4_0.gguf` (64 tokens) directly on physical Nokia 7.2 (`boot_b`):

| Configuration | Active cores | Prefill (`tok/s`) | Decode (`tok/s`) | Decode scaling | Token parity |
|---|---:|---:|---:|---:|---|
| `1x Silver` (primary boot core) | 1 | `153.30` | `51.43` | `1.00×` | Baseline (64/64) |
| `1x Gold` (single Gold core) | 1 | `140.50` | `57.60` | `1.11×` | `64/64 OK` |
| `4x Gold L2` (same-cluster Gold only) | 4 | `463.13` | `181.38` | `3.52×` | `64/64 OK` |
| `ALL cores` (4 Gold + 4 Silver) | 8 | **`801.15`** (`5.23×`) | **`278.90`** | **`5.42×`** | `64/64 OK` |

- `IMG: base=0x80080000 size=0x146000 relocs=1551`, `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip_res=124`, `HEAP: base=0x100000000 size=64 MiB stacks=0x104000000 (Bank 1)`.
- `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`, `INITRD: 0x83400000..0x846318e0 (19077344 B)`, `MODEL: vocab=32000 layers=6 dim=288 load=54226 us`.
- `HEAP: peak_live=3591503 B peak_blk=4538496 B`, `RECLAIM: base=1294495 after1=1294495 after2=1294495 free_blks=1 ok=true`, `SMP TOKEN PARITY (64/64): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.


## Verified eMMC / SDHCI controller from SDM660 DTB (`tmp/nokia-appended.dtb`, `msm-id=<0x13d 0>`)

Extracted directly from both SDM660 DTBs (`DTB[2]` and `DTB[3]`, `/soc` `#address-cells=<1>`, `#size-cells=<1>`):

| Property | `sdhc1` (internal eMMC) | `sdhc2` (removable microSD) |
|---|---|---|
| DT path & alias | `/soc/sdhci@c0c4000` (`alias sdhc1`) | `/soc/sdhci@c084000` (`alias sdhc2`) |
| `compatible` | `qcom,sdhci-msm-v5` | `qcom,sdhci-msm-v5` |
| `status` | `ok` | `ok` |
| `reg` / `reg-names` | `hc_mem = 0x0c0c_4000` (`0x1000`), `cmdq_mem = 0x0c0c_5000` (`0x1000`) | `hc_mem = 0x0c08_4000` (`0x1000`) |
| Media & speed modes | `qcom,nonremovable`; `HS400_1p8v`, `HS200_1p8v`, `DDR_1p8v` | Removable; `SDR12`, `SDR25`, `SDR50`, `DDR50`, `SDR104` |
| Clock rates (`qcom,clk-rates`) | `400 kHz .. 384 MHz` (`iface_clk`, `core_clk`, `ice_core_clk`) | `400 kHz .. 200 MHz` (`iface_clk`, `core_clk`) |
| Voltages | `vdd = 2.95 V`, `vdd-io = 1.8 V` (`vdd-io-always-on`) | `vdd = 2.95 V`, `vdd-io = 1.8–2.95 V` |


## Stage A & Stage B live eMMC + 8-core `SmolLM2-135M` verification — 2026-12-31 (`boot_b`, commit `2cbac6a`)

### Stage A — Live SDHCI 64-bit ADMA2 & GPT verification (`EMMC GPT PROBE PASS`)

Live register snapshot read directly from `/soc/sdhci@c0c4000` (`hc_mem`) and `0x0c0c_5000` (`cmdq_mem`) at ABL handoff on physical Nokia 7.2:
- `hc_mem @ 0x0c0c_4000`: `ver = 0x6b02` (SDHCI 3.00, Qualcomm MSM v5), `cap0 = 0x742dc8b2` (`ADMA2=1`, `64bit_sys_bus=1`, `SDMA=0`, `8bit_embedded=1`, `1.8V`, `200 MHz` base clock), `pstate = 0x01f8_00f0` (idle), `hostctl = 0x38` (`EXT_DAT_WIDTH` 8-bit + `DMA_SEL = 0b11` 64-bit ADMA2), `pwr = 0x0b` (1.8V bus power ON), `clk = 0x0007`, `hctl2 = 0x0003` (HS200), `ist_en = 0x003f`, `est_en = 0x07ff`, `sig_en = 0`, `xfer = 0x0033`.
- `cmdq_mem @ 0x0c0c_5000`: `ver = 0x510`, `cfg = 0x0 (en=0)`, `ctl = 0x0`, `is = 0x0` (Command Queueing Engine disabled).
- Live eMMC GPT verified read-only via 64-bit ADMA2:
  - `LBA 0 (MBR): sig=0xaa55`
  - `GPT: EFI PART rev=0x10000 entries=68 entry_lba=2 crc=OK`
  - `usable_lba = 34..244,277,214` (`backup = 244,277,247`, 128 GB internal eMMC)
  - `system_a`: `idx=14`, `lba = 524,288..6,815,743` (`3,072 MiB`)
  - `boot_b`: `idx=13`, `lba = 393,216..524,287` (`64 MiB`)

### Stage B — `SmolLM2-135M-Instruct-Q4_0.gguf` loaded from eMMC `system_a` & 4-way 8-core SMP benchmark (32 tokens)

Booted `tmp/nokia-smollm2-emmc-boot.img` directly from `boot_b` on physical Nokia 7.2 (`DDV_sprout`, SDM660):

| Configuration | Active cores | Prefill (`tok/s`) | Decode (`tok/s`) | Decode scaling | Token parity |
|---|---:|---:|---:|---:|---|
| `1x Silver` (primary boot core) | 1 | `8.84` | `5.09` | `1.00×` | Baseline (32/32) |
| `1x Gold` (single Gold core) | 1 | `7.35` | `5.18` | `1.01×` | `32/32 OK` |
| `4x Gold L2` (same-cluster Gold only) | 4 | `27.74` | `17.96` | `3.52×` | `32/32 OK` |
| `ALL cores` (4 Gold + 4 Silver) | 8 | **`54.69`** (`6.19×`) | **`32.31`** | **`6.34×`** | `32/32 OK` |

- `IMG: base=0x80080000 size=0x14c000 relocs=1600`, `MMU+CACHE: sctlr=0xc01805 wb_2m=2923 fb_nc_2m=5 skip=124 dev4k=2`.
- `HEAP: base=0x100000000 size=128 MiB stacks=0x108000000 (Bank 1)`, `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`.
- `STORE: "SmolLM2-135M-Instruct-Q4_0.gguf" (91,893,088 B, crc32=0x4603f43d)`, **`EMMC LOAD PASS: 61.7 MiB/s (1,419 ms), CRC32=OK`**, `MODEL: vocab=49152 layers=30 dim=576 load=161,287 us`.
- `HEAP: peak_live=9,901,051 B peak_blk=11,388,432 B`, `RECLAIM: base=3,179,467 after1=3,179,467 after2=3,179,467 free_blks=1 ok=true`, `SMP TOKEN PARITY (32/32): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.


## `SmolLM2-360M-Instruct-Q4_0.gguf` eMMC + 8-core SMP verification — 2026-12-31 (`boot_b`, commit `e4bb14e`)

Booted `tmp/nokia-smollm2-360m-emmc-boot.img` directly from `boot_b` on physical Nokia 7.2 (`DDV_sprout`, SDM660) with `tmp/smollm2-360m-emmc.bin` staged in `system_a`:

| Configuration | Active cores | Prefill (`tok/s`) | Decode (`tok/s`) | Decode scaling | Token parity |
|---|---:|---:|---:|---:|---|
| `1x Silver` (primary boot core) | 1 | `3.04` | `1.81` | `1.00×` | Baseline (32/32) |
| `1x Gold` (single Gold core) | 1 | `2.42` | `1.79` | `0.98×` | `32/32 OK` |
| `4x Gold L2` (same-cluster Gold only) | 4 | `9.46` | `6.46` | `3.56×` | `32/32 OK` |
| `ALL cores` (4 Gold + 4 Silver) | 8 | **`19.56`** (`6.43×`) | **`11.82`** | **`6.53×`** | `32/32 OK` |

- `PSCI v1.0 (0x10000): online=8/8 (4G+4S) fail=0 to=0`, `POLICY (8 cores): neon=1 dotprod=0 backend=aarch64-neon`.
- `STORE: "SmolLM2-360M-Instruct-Q4_0.gguf" (229,733,280 B, crc32=0x7915076e)`, `448,698` payload sectors streamed from `system_a` → Bank 1 `0x1_1000_0000`, **`EMMC LOAD PASS: 61.8 MiB/s (3,540 ms), CRC32=OK`**, `MODEL: vocab=49152 layers=32 dim=960 load=161,631 us`.
- Generated text (32 tokens): `"Once upon a time, in a land far, far away, there was a magical kingdom called Everia. In Everia, there lived a brave and noble knight named Sir Val"`.
- `HEAP: peak_live=14,838,715 B peak_blk=16,326,240 B`, `RECLAIM: base=3,291,019 after1=3,291,019 after2=3,291,019 free_blks=1 ok=true`, `SMP TOKEN PARITY (32/32): PASS`, `NOKIA 7.2 BARE-METAL SMP LLM PASS`.


## Touch Stage A — FocalTech FT8719 SPI4 verification — 2027-01-01 (`boot_b`, commit `c540054`)

Verified directly on physical Nokia 7.2 (`DDV_sprout`, SDM660) via `--features touch-probe` (10 surgical 4 KiB Device-nGnRnE MMIO pages: 3 GCC + 6 TLMM NORTH + 1 QUP4 SPI):

- `IMG: base=0x80080000 size=0x3a000 relocs=73`
- **GCC clocks (`0x0010_0000`):** `GCC post: ahb=0x2000c220 spi=0x00000001 cmd=0x00000000 cfg=0x7` (`blsp1_qup4_spi_apps_clk` running at exact `4.8 MHz` from `19.2 MHz` XO, `CLK_OFF = 0`).
- **TLMM NORTH (`0x0390_0000`):** `TLMM pst: g12..15=0x84/0x84/0x84/0x84` (`blsp_spi4`, func 1, 6 mA, no-pull), `r66=0x2c3` (`GPIO 66` reset output), `i67=0xc3` (`GPIO 67` IRQ input pull-up).
- **BLSP1 QUP4 SPI (`0x0c17_8000`):** `ver=0x20070000 st=0x1c op=0xc0 qe=0x0 se=0x0` (SPI Mode 1, `CPOL=0`, `CPHA=1`, MSB-aligned 8-bit `QUP_OUTPUT_FIFO` `(byte << 24)`).
- **FocalTech FT8719 (`0-flash PRAM`):** `PRE-RESET STATUS: 0x00 (fw_idle=0 rom_idle=1 irq67=1)`, `POST-RESET STATUS: 0x00 (irq67_high=0)`, **`FT8719 BOOT ID: 0x87 0x19 (known_ft8719=true)`**, **`FT8719 SPI TOUCH PROBE PASS`** (CRC-16 Kermit verified).


## Touch Stage B & Stage C — Live FT8719 PRAM Keyboard & Standalone Bare-Metal AI Chat (`SmolLM2-360M` & `SmolLM2-1.7B`) — 2027-01-01 (`boot_b`, commits `fe1c185`, `b46f0ae`, `218a71c`, `00def5b`)

Verified directly on physical Nokia 7.2 (`DDV_sprout`, SDM660, `boot_b`, 0% Android / 0% Linux):
- **Touch Stage B (`--features touch-probe`, commit `fe1c185`):** Uploaded user-supplied FocalTech FT8719 0-Flash PRAM firmware (passed at runtime via gitignored ABL `--ramdisk` in `tmp/`, never stored in git) over bare-metal `BLSP1 QUP4 SPI4` (`0x0c17_8000`, `ver=0x20070000`, `4.8 MHz`, `BOOT ID 0x87 0x19`), verified hardware ECC and started firmware, and confirmed live 90-byte capacitive touch polling driving the on-screen QWERTY/`123` keyboard.
- **Touch Stage C — Standalone Bare-Metal AI Pocket Chat (`--features ai-chat`, `v0.2.0-ai-chat`):**
  - **Binary & MMU contract:** `text_offset=0x80000`, `image_size=0x15d000`, `1790/1790 R_AARCH64_RELATIVE`, 12 surgical 4 KiB Device-nGnRnE MMIO pages (`SDHCI1` `0x0c0c_4000` / `0x0c0c_5000`, `GCC` ×3, `TLMM NORTH` ×6, `BLSP1 QUP4 SPI4` `0x0c17_8000`) in 3 L2 slots; all TrustZone/Hyp/Modem/ADSP/CDSP/WLAN static carveouts left unmapped.
  - **Flicker-free UI (`1080×2340`, `Xrgb8888`, `stride=4320`, below `104 px` notch margin):** Surgical dirty-key (`redraw_single_key`) & dirty-bar (`redraw_input_box`) updates, `TouchDebouncer`, rounded QWERTY + `123`/`ABC` + `DEL` + `SPACE` + `?` + `.` + `CLR` + `SEND` keyboard, ChatML prompt encoding (`<|im_start|>`/`<|im_end|>`), live `Utf8Stream` token streaming, `tok/s` status bar, and zero-leak session reclamation.
  - **Live physical silicon chat results (8/8 PSCI 1.0 cores, `aarch64-neon`):**
    - **`SmolLM2-360M-Instruct-Q4_0.gguf` (`219.09 MiB`):** eMMC load `3,540 ms @ 61.8 MiB/s`, `CRC32=OK`, **`11.5 tok/s`** live touch chat (`11.82 tok/s` benchmark, `6.53×`).
    - **`SmolLM2-1.7B-Instruct-Q4_0.gguf` (`947.83 MiB`, `993,874,912 B`, `24L`, `dim=2048`):** eMMC load `16,681 ms @ 56.8 MiB/s`, `CRC32=OK`, `256 MiB` Bank 1 heap (`0x1_0000_0000`), stacks `0x1_1000_0000`, model buffer `0x1_1800_0000`, `KvType::F16` (`192 MiB` session budget), split `Q8_0` dense layers / `Q8_K` tied `Q6_K` head, **`2.4 tok/s`** live touch chat on 8 cores.
  - **Packer note:** `scripts/pack-emmc-model.sh` pads `BMLLMGGF` outputs to a 4096-byte multiple (trailing zeros) for clean `fastboot` sparse flashing on `>512 MiB` models.
