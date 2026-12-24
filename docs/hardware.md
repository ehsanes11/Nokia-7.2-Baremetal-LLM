# Hardware inventory

## Known starting point (not yet device-verified)

| Item | Current value | Evidence/status |
|---|---|---|
| Product | Nokia 7.2 | User-reported handset; exact SKU unknown |
| Device codename | `DDV_sprout` | Listed by the TeamWin Nokia 7.2 device tree; verify on handset |
| SoC | Qualcomm Snapdragon 660 (SDM660) | Expected for Nokia 7.2; verify |
| CPU architecture | ARM64 | Expected from SoC; verify |
| GPU | Qualcomm Adreno 509 | Listed by the TeamWin Nokia 7.2 device tree; verify on handset |
| RAM | 4 GB listed by TeamWin device tree; handset variant still unverified | Measure on handset; do not infer from this table |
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
