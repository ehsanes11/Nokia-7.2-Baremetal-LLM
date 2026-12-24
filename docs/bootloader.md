# Bootloader reconnaissance

## Important distinction

The user reports that the Nokia 7.2 bootloader is unlocked. This is not yet independently verified. The first task is to collect read-only Fastboot evidence.

## Host tools

On Ubuntu/Debian:

```bash
sudo apt update
sudo apt install -y android-tools-adb android-tools-fastboot
```

Check versions:

```bash
adb version
fastboot --version
```

## Android-side checks

Enable Developer Options and USB debugging, connect the phone, authorize the host, then:

```bash
adb devices -l
adb shell getprop ro.product.device
adb shell getprop ro.boot.flash.locked
adb shell getprop ro.boot.verifiedbootstate
adb shell getprop ro.boot.vbmeta.device_state
```

Property availability varies by build. Do not treat a missing property as a result.

## Fastboot checks (read-only)

```bash
adb reboot bootloader
fastboot devices
fastboot getvar product
fastboot getvar unlocked
fastboot getvar secure
fastboot getvar current-slot
```

Capture output in a local file if helpful, then sanitize before committing:

```bash
# Example only: inspect output locally before sharing or committing.
fastboot getvar all 2>&1
```

**Do not publish** serial numbers, IMEI, device identifiers, unlock tokens, or personal information. Avoid committing raw `fastboot getvar all` output without redaction.

Return to Android:

```bash
fastboot reboot
```

## Stop conditions

Stop and investigate before proceeding if:
- product/codename does not match the expected Nokia 7.2 device;
- bootloader state is locked, unknown, or contradictory;
- the handset reports an unusual product/SKU;
- the device cannot return to Android normally;
- the only proposed next step requires writing a partition.

No custom boot image should be attempted until exact device identity, kernel/DT compatibility, and recovery procedures are established.
