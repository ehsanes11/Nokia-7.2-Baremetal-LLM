

## UART pinctrl child-property schema and parent controller — captured 2026-12-24

A read-only inspection attempted to read generic child properties named pins, function, drive-strength, bias-pull-up, and bias-disable from the six active/sleep state directories. None of those exact property files was present, so the command produced no pin-level values. This is a property-name/schema mismatch, not evidence that the pinctrl states are empty or invalid.

The pinctrl parent /soc/pinctrl@03000000 reports:

- compatible = qcom,sdm660-pinctrl
- reg bytes: 03 00 00 00 00 c0 00 00, which decode using the confirmed /soc 1-cell address/size widths to base 0x03000000, size 0x00c00000 (12 MiB).
- #gpio-cells = <2>

The enabled UART node remains compatible = qcom,msm-hsuart-v14, status = ok, with its previously decoded two register ranges unchanged.

Next inspection requirement: list the actual property filenames and raw values inside each referenced pinctrl state directory, then decode the Qualcomm SDM660 pinctrl binding format. Do not infer GPIO numbers or mux settings from directory names alone. No pinmux or device state was modified.


## UART pinctrl state-node contents and phandle correction — captured 2026-12-24

A read-only listing of all files in the six BLSP2 UART1 pinctrl state directories found only two properties in each directory: `name` and `phandle`. No `pins`, `function`, `drive-strength`, or bias properties were exposed in these state nodes.

The raw phandle values directly read from the nodes are:

| State node | Phandle |
|---|---:|
| `blsp2_uart1_rxcts_active` | `0x1b6` |
| `blsp2_uart1_tx_active` | `0x1b5` |
| `blsp2_uart1_rfr_active` | `0x1b7` |
| `blsp2_uart1_rxcts_sleep` | `0x1b3` |
| `blsp2_uart1_tx_sleep` | `0x1b2` |
| `blsp2_uart1_rfr_sleep` | `0x1b4` |

**Correction:** the earlier phandle-resolution note assigned active phandles `0x1b5` and `0x1b6` to RX/CTS and TX in the opposite order. The direct `phandle` properties above establish the correct mapping: RX/CTS active is `0x1b6`, TX active is `0x1b5`, and RFR active is `0x1b7`. The UART's `pinctrl-1` references all three values, so the set of active groups is unchanged; only the RX/CTS versus TX mapping is corrected.

The six nodes' lack of pin configuration properties means GPIO numbers, mux function, drive strength, and pulls remain unknown from this inspection. The parent controller's `#gpio-cells = <2>` describes the GPIO specifier width; it does not reveal which GPIOs these UART states select. Further inspection must trace the relevant Qualcomm pinctrl binding/source and any referenced configuration nodes. No pinmux configuration was changed.


## UART pinctrl nested mux/config nodes discovered — captured 2026-12-24

A broader read-only recursive listing of `/soc/pinctrl@03000000` corrected the previous conclusion that each UART pinctrl state contained only `name` and `phandle`. The six UART state directories each contain nested `mux` and `config` subnodes. Their property-file layout includes:

- `mux/name`, `mux/pins`, and `mux/function`
- `config/name`, `config/pins`, plus state-specific electrical properties
- the state node's own `name` and `phandle`

The recursive listing specifically confirmed these nested paths for the BLSP2 UART1 states. Examples visible in the output include `config/bias-disable`, `config/drive-strength`, `config/bias-no-pull`, and `config/bias-pull-up`; the exact property-to-state assignment and raw values must be read directly before interpretation. This explains why the earlier command, which checked only files directly under each state directory, found no generic pin properties.

**Correction to prior section:** the state nodes are not limited to `name` and `phandle`; they contain nested mux/config nodes. The actual GPIO pin numbers, mux function strings, drive strengths, and bias settings remain undecoded because this listing reports paths, not property contents. No pinmux configuration was changed.


## BLSP2 UART1 pin assignments decoded — captured 2026-12-24

The live device-tree mux/config properties for all six BLSP2 UART1 pinctrl states were read from `/sys/firmware/devicetree/base/soc/pinctrl@03000000/blsp2_uart1`.

### Default/active state

| State group | GPIO pin(s) | Mux function | Config drive strength | Bias |
|---|---|---|---:|---|
| `blsp2_uart1_rxcts_active` | GPIO17, GPIO18 | `blsp_uart5` | 2 (DT cell; conventionally mA in this binding) | `bias-disable` |
| `blsp2_uart1_tx_active` | GPIO16 | `blsp_uart5` | 2 (DT cell; conventionally mA in this binding) | `bias-disable` |
| `blsp2_uart1_rfr_active` | GPIO19 | `blsp_uart5` | 2 (DT cell; conventionally mA in this binding) | `bias-disable` |

The `mux/pins` and `config/pins` lists agree for each state. The `mux/function` string is `blsp_uart5` for all three active groups.

### Sleep state

| State group | GPIO pin(s) | Mux function | Config drive strength | Bias |
|---|---|---|---:|---|
| `blsp2_uart1_rxcts_sleep` | GPIO17, GPIO18 | `gpio` | 2 (DT cell) | `bias-no-pull` |
| `blsp2_uart1_tx_sleep` | GPIO16 | `gpio` | 2 (DT cell) | `bias-pull-up` |
| `blsp2_uart1_rfr_sleep` | GPIO19 | `gpio` | 2 (DT cell) | `bias-no-pull` |

### Interpretation and limits

- The enabled UART node at `0x0C1AF000` selects these active groups as its `default` pinctrl state and the corresponding GPIO-mode groups as its `sleep` state.
- The four pins are therefore GPIO16–GPIO19, with GPIO16 assigned to TX, GPIO17/18 grouped as RX/CTS, and GPIO19 assigned to RFR (ready-for-receive). The grouping labels indicate the device-tree author's intended signal grouping; do not infer a connector pinout or external routing from this alone.
- The raw drive-strength cell is `00 00 00 02` (integer 2). It is conventionally interpreted as 2 mA for Qualcomm TLMM pin configuration, but the exact binding/driver definition should be cross-checked before treating the unit as definitive.
- `od -tu4` on NUL-terminated strings produced misleading host-endian integers; the string output (`gpio16`, `blsp_uart5`, etc.) is the meaningful representation. Empty bias properties are boolean DT flags, not missing values.
- These findings describe the live device tree. They do not prove that these signals are routed to an accessible board connector or that this UART is the boot console. No pinmux state or hardware register was modified.


## Runtime UART driver and TTY discovery — captured 2026-12-24

Read-only runtime inspection confirms that the enabled Device Tree UART at `/soc/uart@c1af000` is instantiated as platform device `c1af000.uart` and bound to platform driver `msm_serial_hs`.

Observed evidence:

- `/sys/bus/platform/devices/c1af000.uart/driver` resolves to `.../drivers/msm_serial_hs`.
- `/sys/class/tty/ttyHS0` resolves under `.../devices/soc/c1af000.uart/tty/ttyHS0`.
- `/dev/ttyHS0` exists (major 242, minor 0; permissions `crw-rw----`, owner root, group `bluetooth`).
- `/proc/tty/drivers` registers `msm_serial_hs` as `/dev/ttyHS` with major 242 and minors 0–3.
- Runtime kernel config reports `CONFIG_SERIAL_MSM_HS=y`; `CONFIG_SERIAL_MSM` is not set.
- `ro.boot.console` reports `ttyMSM0`, which does not match the observed `ttyHS0` naming. This discrepancy is unresolved; the property alone is not proof of the active kernel console.
- `/sys/kernel/debug/pinctrl/` exposes the controller directory `3000000.pinctrl`, but the previous listing did not inspect its state files.
- The attempted `/proc/tty/driver/msm_serial_hs` and `msm_serial` reads returned no visible content; no runtime counters were established.

Conclusion: the UART platform device is bound to the high-speed MSM serial driver and exposes a TTY node. This proves driver/device registration, not physical connector routing, boot-console use, or safe external electrical access. No serial traffic was transmitted and no hardware state was changed.


## Runtime pinctrl ownership and kernel-console status — captured 2026-12-24

The pinctrl debugfs output for `/sys/kernel/debug/pinctrl/3000000.pinctrl` shows GPIO16, GPIO17, GPIO18, and GPIO19 with mux owner `c1af000.uart`. Each line currently reports `function gpio group gpioN` and GPIO owner `UNCLAIMED`.

This establishes that the UART platform device owns the mux requests for GPIO16–GPIO19, but the debugfs function text is `gpio`, not the `blsp_uart5` function specified in the live Device Tree `default` state. This is a material discrepancy. It may reflect the currently selected pinctrl state or the way this kernel's pinctrl debugfs reports the Qualcomm TLMM state; the current evidence does not resolve it. Do not claim the pins are presently muxed to UART until the active pinctrl handle/map state or driver source clarifies this.

The `pinconf-pins` dump lists no visible per-pin configuration values for GPIO16–GPIO19. This does not invalidate the Device Tree config nodes; it means the debugfs view did not expose applied config values in this output.

Both `/proc/consoles` and `/sys/class/tty/console/active` produced empty output. Therefore no active kernel console is shown by these interfaces. The `ro.boot.console=ttyMSM0` Android property is not sufficient to establish a registered Linux console, and it differs from the registered serial TTY name `ttyHS0`.

The UART device's `uevent` confirms driver `msm_serial_hs`, OF path `/soc/uart@c1af000`, and compatible `qcom,msm-hsuart-v14`. Its sysfs `clock` attribute reads `0`; do not interpret this as the UART clock frequency without the driver's attribute definition. The TTY sysfs directory exposes read-only UART attributes including `irq`, `uartclk`, `iomem_base`, `iomem_reg_shift`, `type`, and `xmit_fifo_size`; their values have not yet been collected.

Conclusion: UART driver binding and TTY registration are confirmed; kernel-console use is not shown; actual active pin function remains unresolved. No pinmux, clock, UART, or hardware register was changed.


## Pinctrl active-state clarification and UART sysfs permissions — captured 2026-12-24

The pinctrl handle dump resolves the earlier apparent discrepancy. For device `c1af000.uart`, debugfs explicitly reports `current state: sleep`. Its registered `default` state maps GPIO16–GPIO19 to function `blsp_uart5` (function ID 49), while its registered `sleep` state maps the same pins to `gpio` (function ID 1). Therefore the earlier `pinmux-pins` output showing `function gpio` is consistent with the UART device currently selecting its sleep state; it is not evidence that the Device Tree default mux is wrong.

The handle dump also confirms that both states and their pin configuration maps are registered for the UART device. It does not establish why the driver currently selects `sleep` (for example, whether the port is runtime-suspended, not opened, or managed by another driver power-state path); that requires driver/runtime-PM inspection.

The following TTY sysfs reads were attempted but denied by Android permissions: `irq`, `uartclk`, `iomem_base`, `iomem_reg_shift`, `xmit_fifo_size`, and `type`. These values remain unknown; do not infer them from the device-tree resources. The command output did not expose a value for any of these fields.

Current assessment: UART device/driver registration and both pinctrl states are confirmed. Current selected pinctrl state is `sleep`, so GPIO16–GPIO19 are currently in GPIO mux mode according to the handle map. The `default` state is defined and maps them to `blsp_uart5`, but has not been observed as selected in this capture. Kernel console remains unconfirmed because `/proc/consoles` and `/sys/class/tty/console/active` were empty. No device state was changed.


## UART HSUART driver source analysis (candidate kernel, not yet matched to running build)

Inspected `drivers/tty/serial/msm_serial_hs.c` at candidate kernel revision `93d5001a0f1ec788dcfaaeca429e19b27fd67f2a` in `Nokia-SDM660/android_kernel_nokia_FIH-SDM660`. This source matches the live driver's platform name `msm_serial_hs`, DT compatible `qcom,msm-hsuart-v14`, and sysfs `clock` attribute, but exact source-to-running-kernel identity remains unproven.

Relevant behavior in this source:
- `msm_hs_get_pinctrl_configs()` obtains the pinctrl handle and looks up `default` and `sleep` states.
- `msm_hs_config_uart_gpios()` selects `default`; it is called from `msm_hs_startup()` when the UART port is opened.
- `msm_hs_unconfig_uart_gpios()` selects `sleep`; it is used on startup error unwind and during port shutdown (verify the exact shutdown tail in the source when needed).
- Runtime PM initializes the port as suspended and uses a 100 ms autosuspend delay. Runtime suspend/resume manages clocks/resources. In this source, runtime PM selects pinctrl states only in the `obs` path.
- The probe copies `pdata->obs` into `msm_uport->obs`; therefore whether runtime PM itself switches the pinmux depends on the board's `obs` platform-data setting.

This explains a plausible reason for the observed `current state: sleep`: the TTY port may not currently be opened, or it may have been shut down after use. The debugfs state alone does not distinguish those cases. It is not sufficient to conclude that the UART is broken or that the default pinmux cannot work. Source-derived details above are candidate-driver behavior, not confirmed behavior of the currently running 4.4.205-black_caps kernel until its exact source/build provenance is matched.

The same candidate source initializes `uport->fifosize = 64` and a default `uport->uartclk = 7,372,800` Hz; these are source defaults, not runtime readings. The TTY sysfs reads for IRQ, uartclk, iomem base, register shift, FIFO size, and type were denied, so runtime values remain unknown.


## UART runtime PM observation (2026-12-24)

A read-only runtime inspection of `/sys/bus/platform/devices/c1af000.uart/power/` returned:
- `control=auto`
- `runtime_status=suspended`
- `autosuspend_delay_ms=100`
- `runtime_active_time=0`
- `runtime_suspended_time=3445250`
- `runtime_usage` produced no visible value
- `/sys/bus/platform/devices/c1af000.uart/clock` returned `0`
- `/proc/tty/driver/msm_serial_hs` produced no visible output

Interpretation: the platform device is currently runtime-suspended, and the driver's `clock` sysfs attribute reports the driver's power state (0 = clock off, 1 = clock on), not a clock frequency. The candidate source initializes runtime PM with `auto`-style autosuspend and a 100 ms delay. This is consistent with the observed suspended state. It does not by itself prove whether the UART TTY is open, whether shutdown selected pinctrl `sleep`, or whether the `obs` path selected it during runtime PM. The empty proc-driver output provides no additional open/close evidence.

The device-tree output confirms `qcom,inject-rx-on-wakeup` is a zero-length boolean property (present/true by DT boolean convention), and `qcom,rx-char-to-inject` is `0xfd`; the candidate driver maps these into wakeup-injection platform data. Whether the wakeup path is actually active requires checking the driver's `wakeup_irq` resolution and runtime state. No sysfs writes or device-state changes were made.


## UART wakeup / binding follow-up (2026-12-24)

The next read-only runtime capture showed:
- `c1af000.uart/power/runtime_status`: `suspended` (consistent with earlier capture).
- `power/wakeup` and `power/wakeup_count` produced no output; this does not establish a wakeup-enabled state (the paths may be absent or unreadable because the command suppressed errors).
- `/sys/class/tty/ttyHS0` resolves to `/sys/devices/soc/c1af000.uart/tty/ttyHS0`; its device driver resolves to `/sys/bus/platform/drivers/msm_serial_hs`.
- The driver directory contains a symlink for `c1af000.uart`, confirming it is bound.
- Searching `/proc/1/fd` found no `ttyHS` descriptor, but this checks PID 1 only and does not establish whether any other process has the TTY open.
- `/proc/tty/driver/msm_serial_hs` produced no output; no open/close conclusion can be drawn.
- `/sys/class/tty/console/active` produced no output; no active TTY console is listed by this interface.
- The `wakeup_sources` dump contains no clearly named `c1af000.uart` or `ttyHS0` entry. Absence of a named row is not proof that no UART wakeup mechanism exists.

Candidate driver source further clarifies that `pdata->obs` is set from the DT boolean `qcom,msm-obs` (source around lines 2943-2946). The live UART node listing does not contain `qcom,msm-obs`. If the candidate source exactly matches the running driver, `obs` would therefore be false, and runtime PM's explicit pinctrl state changes in `msm_hs_pm_suspend()` / `msm_hs_pm_resume()` would not execute because those calls are guarded by `if (msm_uport->obs)`. In that case, the observed `sleep` state is more consistent with the driver's port-close/unconfigure path or an initial/default state selection elsewhere, rather than runtime suspend itself. This remains conditional because exact source-to-running-kernel identity is unverified.

The live DT does contain the zero-length boolean `qcom,inject-rx-on-wakeup` and `qcom,rx-char-to-inject = 0xfd`. These configure RX-character injection in the candidate driver, but do not by themselves prove a working wakeup IRQ: the driver's probe resolves a resource named `wakeup_irq`, and the actual runtime IRQ/wakeup path has not been independently verified. No writes or device-state changes were made.


## UART IRQ and sysfs capability check (2026-12-24)

Latest read-only capture:
- `c1af000.uart` remains bound to `msm_serial_hs`; its `modalias` is `of:NuartT<NULL>Cqcom,msm-hsuart-v14`, and its uevent identifies `/soc/uart@c1af000` with compatible `qcom,msm-hsuart-v14`.
- The device's `power/` directory exposes runtime-PM controls/timers only; there is no `power/wakeup` or `power/wakeup_capable` file. This means the generic device-wakeup sysfs interface is not exposed for this device in this running kernel; it does not, by itself, prove that the driver's separate UART wakeup IRQ path is absent.
- `cat /proc/interrupts | grep -iE 'uart|msm_hs|c1af|bam'` returned no matches. IRQ rows may use numeric or unrelated names, so this does not establish that no IRQ is allocated.
- `/proc/tty/driver/msm_serial_hs` was denied with `Permission denied`; no conclusions about TTY open state or counters can be drawn.
- The all-process fd scan returned no visible ttyHS0/c1af000 references, but access to other processes' `/proc/<pid>/fd` may be restricted and errors were suppressed; this is not proof that no process has the port open.
- The pinctrl-handles grep returned no output; this may reflect debugfs permissions or path availability and does not supersede the earlier confirmed `sleep` state.

No device settings or hardware state were changed. IRQ allocation/name, wakeup IRQ enablement, and exact runtime TTY ownership remain unverified.


## UART IRQ table capture and candidate-driver lifecycle (2026-12-24)

The latest runtime capture shows:
- `/proc/interrupts` contains no row named `uart`, `msm_hs`, `c1af000`, or `bam`; the full table was captured. This does not prove the UART has no IRQ resources: the driver can obtain IRQ numbers from DT during probe without registering/enabling handlers until port startup.
- The UART DT node exposes three `interrupt-names`: `core_irq`, `bam_irq`, and `wakeup_irq`. Its `interrupts` property is 12 bytes (three 32-bit big-endian cells); `interrupt-parent` is 4 bytes. Previous `od -tx4` output is host-endian and should not be read as correctly decoded DT cell values. Need decode with `od -An -tx1` and resolve the parent phandle before interpreting the specifiers.
- Device remains bound to `msm_serial_hs`; TTY sysfs `ttyHS0` exists. Runtime status remains `suspended`.
- Candidate driver source obtains `core_irq` and `bam_irq` with `platform_get_irq_byname()` during probe, and obtains `wakeup_irq` optionally. In this candidate, `msm_hs_startup()` requests the wakeup IRQ only when `is_use_low_power_wakeup(msm_uport)` is true; it then disables it and calls `irq_set_irq_wake(..., 1)`. The UART core IRQ/BAM interrupt handling is likewise associated with port startup, not necessarily visible as named `/proc/interrupts` entries while the TTY is closed. Exact behavior remains conditional on source identity.
- Candidate probe calls `msm_hs_unconfig_uart_gpios()` before registering the UART port, then initializes runtime PM. This is a concrete candidate-source explanation for the observed `sleep` pinctrl state when the port is not opened; it is stronger than attributing that state to runtime suspend.
- `dmesg` UART grep returned only general wakeup/PM lines and SELinux audit denials; no UART probe/startup error line was captured. Absence of a matching line in this filtered tail is not proof no earlier log exists.
- TTY attributes exist, but permissions restrict reads of several fields. No writes or device-state changes were performed.


## UART interrupt-parent byte-level capture (2026-12-24)

The latest live-DT read gives:
- UART `interrupt-parent` bytes: `00 00 01 b1`, i.e. big-endian phandle `0x1b1`.
- UART `interrupts` bytes: `00 00 00 00 00 00 00 01 00 00 00 02`, i.e. exactly three 32-bit big-endian cells `<0 1 2>` (12 bytes).
- `interrupt-names` contains three strings: `core_irq`, `bam_irq`, `wakeup_irq`.
- The attempted search for a `phandle` file whose bytes equal `000001b1` produced no match. This is unresolved; possible explanations include the property being represented differently/hidden in this sysfs view, a search-script issue, or a live-DT inconsistency. Do not map `0x1b1` to the GIC or another controller yet.

Important correction: the earlier assumption that the UART's three interrupt-names correspond to three independently decoded interrupt specifiers is not supported by this byte-level capture. A 12-byte `interrupts` property is only three cells, so the parent controller's `#interrupt-cells` and actual phandle target must be identified before interpreting it. The parent value `0x1b1` also differs from the previously noted root interrupt-parent phandle `0x1`; these are distinct properties and should not be conflated. No IRQ number or GIC INTID is assigned at this stage. No writes or device-state changes were performed.


## UART interrupt-parent resolution: live DT capture (2026-12-24)

The follow-up byte-level capture resolves an important inconsistency:
- Root `interrupt-parent`: `00 00 00 01` = phandle `0x1`.
- GIC node `/soc/interrupt-controller@17a00000` has `phandle=0x1`, `compatible=arm,gic-v3`, and `#interrupt-cells=3`.
- UART node `/soc/uart@c1af000` has `phandle=0x1b1` and `#interrupt-cells=1`.
- The same UART node's `interrupt-parent` property is `0x1b1`, i.e. it points to its own phandle, not the GIC phandle `0x1`.
- UART `interrupts` is exactly three 32-bit cells: `<0 1 2>` (12 bytes).

This is a self-referential `interrupt-parent` in the live exported DT. It is not valid to reinterpret `<0 1 2>` as GIC specifiers: the GIC requires three cells per interrupt, while this UART node advertises one cell, and the parent phandle resolves back to the UART node itself. The capture therefore reveals a DT structural anomaly or an unusual vendor-specific representation that needs independent validation against the original DTB and the running driver's IRQ mapping. The driver source's three `interrupt-names` (`core_irq`, `bam_irq`, `wakeup_irq`) do not by themselves prove that these three cells are three IRQ specifiers; with a one-cell parent they would normally be three one-cell specifiers, but the self-parent issue prevents assigning a valid controller/domain.

No IRQ number, GIC INTID, or Linux virtual IRQ is assigned here. No device writes or state changes were performed. Next validation should compare the raw live DTB node with the exact booted DTB (if recoverable) and inspect the kernel's IRQ domain / platform resource mapping; do not initialize or program the GIC based on this unresolved property.


## UART DTB availability and interrupt nexus correction (2026-12-24)

Latest live capture:
- `/sys/firmware/fdt` exists, mode `0400`, size `411640` bytes. `sha256sum` from the executed shell returned `Permission denied`; raw FDT hash has not been obtained.
- `/proc/device-tree` is a symlink to `/sys/firmware/devicetree/base`.
- UART node still reports `phandle=0x1b1`, `interrupt-parent=0x1b1`, and `interrupts` bytes decode to `<0 1 2>`.
- Crucially, the UART node also contains `interrupt-map` (64 bytes), `interrupt-map-mask` (4 bytes), `#address-cells` (4 bytes), and `#interrupt-cells` (4 bytes). This means the node may be acting as an interrupt nexus with an `interrupt-map`; the self-referential `interrupt-parent` must NOT be declared a malformed DT structure based only on the phandle equality. The map may translate child interrupt specifiers to a parent interrupt controller. The previous note calling this a DT structural anomaly is therefore premature and is superseded by this correction.

Next required evidence: decode `interrupt-map`, `interrupt-map-mask`, and `#address-cells` as big-endian cells, then identify each map entry's parent phandle and the parent's `#interrupt-cells`. The FDT blob exists but remains unread/unhashed due permission denial; test whether privileged access is available without changing device state. No device writes or state changes were performed.


## UART interrupt-map raw decode (2026-12-24)

Observed from the live DT:
- UART `#address-cells=0`, `#interrupt-cells=1`.
- `interrupt-map-mask=0xffffffff`.
- `interrupt-map` is 64 bytes / 16 big-endian 32-bit cells:
  `<0 1 0 0 0x71 0 1 1 0 0 0xef 0 2 0xe1 0x11 0>` (corrected from an earlier transcription that shifted one zero from before `0x71` to before `0xef`; matches the authoritative raw 64-byte capture in `logs/phase-0-host-capture.txt`).
- UART compatible is `qcom,msm-hsuart-v14`; interrupt names remain `core_irq`, `bam_irq`, `wakeup_irq`.
- Root shell is uid 2000; `su -c id` confirms uid 0. Root can read `/sys/firmware/fdt`; SHA-256 is `81742cc4a90ce129dc6365f4195ee8e2899ec50425aee3322e9c3467c962b53e`.

Interpretation is not yet finalized. The map likely contains three entries, but the entry boundaries depend on the referenced parent nodes' `#address-cells` and `#interrupt-cells`. The next step is to resolve candidate parent phandles (notably 1 and 2) and inspect the relevant cell-count properties before assigning IRQ meanings. Do not yet label the mapping as GIC INTIDs or Linux IRQ numbers.


## UART interrupt-map follow-up: phandle locations (2026-12-24)

- The GIC phandle `0x1` resolves to `/sys/firmware/devicetree/base/soc/interrupt-controller@17a00000` (not a root-level `/interrupt-controller@17a00000`). The earlier command used the wrong path for GIC cell-count and compatible reads, so those reads failed; GIC `#address-cells`, `#interrupt-cells`, and `compatible` remain to be read from the correct `/soc/...` path.
- A separate node `/soc/qcom,limit_info-0` has phandle `0x2`. This does not establish it as an interrupt controller; its role must be checked before interpreting any map entry.
- The prior `od -tu4` output is host-endian and therefore not suitable for interpreting big-endian Device Tree cells. Use `od -An -v -tx1` or decode each 4-byte big-endian cell explicitly.
- FDT remains 411640 bytes with SHA-256 `81742cc4a90ce129dc6365f4195ee8e2899ec50425aee3322e9c3467c962b53e`.


## GIC path verification and unresolved phandle 2 (2026-12-24)

- Correct GIC path was successfully read: `/soc/interrupt-controller@17a00000`; compatible `arm,gic-v3`, `#address-cells=1`, `#interrupt-cells=3`, phandle `0x1`, and the zero-length `interrupt-controller` property are present.
- The previously discovered phandle-2 path `/soc/qcom,limit_info-0` could not be opened in the subsequent capture (no `compatible`, cell-count, or interrupt-controller property at that path). Treat the phandle-2 target as unresolved until a fresh traversal identifies the exact live node path; do not infer it is an interrupt controller.
- UART `interrupt-map` remains 64 bytes. The raw bytes must be parsed using Device Tree entry grammar and the actual parent cell counts; do not interpret the prior `od -tu4` output as big-endian values. Mapping is still unresolved.


## UART interrupt-map structured decode (2026-12-24)

The 64-byte `interrupt-map` is 16 big-endian 32-bit cells. Given UART child `#address-cells=0`, `#interrupt-cells=1`, and the GIC parent (`phandle=1`) with `#address-cells=1`, `#interrupt-cells=3`, the cells parse cleanly as three entries of widths 6, 6, and 4 cells:

1. Child specifier `<0>` -> parent phandle `<1>` (GIC), parent unit address `<0>`, GIC interrupt specifier `<0 113 0>`.
2. Child specifier `<1>` -> parent phandle `<1>` (GIC), parent unit address `<0>`, GIC interrupt specifier `<0 239 0>`.
3. Child specifier `<2>` -> parent phandle `<0xe1>`, parent unit address `<0x11>`, parent interrupt specifier `<0>`.

This resolves the previous cell-boundary ambiguity: the map contains three entries, not four. The third parent phandle is `0xe1` (225 decimal), not `0x2`; the unrelated `qcom,limit_info-0` phandle 2 is not involved. The first two entries are GIC SPI-type specifiers with numbers 113 and 239 under the standard GIC binding; do not call these Linux IRQ numbers. The third entry's parent node and cell-count properties still need resolution. The `interrupt-map-mask` is `0xffffffff` and each child specifier is matched exactly. Flags cell values are zero; leave trigger interpretation unassigned pending binding/driver evidence.


## Fresh exported Device Tree and runtime UART capture — 2026-12-29

The live exported tree was read through `/proc/device-tree` as Android uid 2000. No root shell was used. The raw `/sys/firmware/fdt` blob remains inaccessible (mode `0400`), so there is no fresh raw-FDT hash or standalone `dtc` validation.

### Root identity and address cells

| Property | Fresh result |
|---|---|
| Root `model` | `Qualcomm Technologies, Inc. SDM 636 PM660 + PM660L MTP` |
| Root `compatible` | `qcom,sdm636-mtp`, `qcom,sdm636`, `qcom,mtp` |
| Root `#address-cells` / `#size-cells` | `<2>` / `<2>` |
| Root `interrupt-parent` | phandle `0x1` |
| `/soc/interrupt-controller@17a00000` | `arm,gic-v3`; local address/size/interrupt cell widths `<1>`, `<1>`, `<3>` |
| `/soc/timer` | `arm,armv8-timer`; `interrupts` property is 48 bytes (12 cells), consistent with four three-cell specifiers under the root GIC parent; timer IDs/flags are not assigned here |
| `/soc/timer@17920000` | `arm,armv7-timer-mem`; `reg` is 8 bytes under local one-cell address/size widths |
| `/psci` | `arm,psci-1.0`, `method=smc`; runtime kernel config has `CONFIG_ARM_PSCI_FW=y` |

The root SDM636 strings contradict Android's `ro.board.platform=sdm660` and the earlier repository statements that the live tree selected an SDM660-compatible root. Both values are direct observations; which represents the actual silicon/board configuration is **UNKNOWN**. This is a material platform identity discrepancy, not a basis for selecting either DTB.

### RAM and reserved-memory evidence

Root cell widths are two address cells and two size cells. `/memory/reg` contains two 16-byte tuples, decoded big-endian as:

| Base | Size | Status |
|---:|---:|---|
| `0x80000000` | `0x80000000` (2 GiB) | VERIFIED DT declaration |
| `0x100000000` | `0xfd8c0000` | VERIFIED DT declaration |

Linux separately reports `MemTotal=5872668 kB`; this is usable memory and does not need to equal the DT-declared physical ranges. Reserved-memory nodes with readable static `reg` values are:

| Node | Base | Size |
|---|---:|---:|
| `adsp_fw_region@92a00000` | `0x92a00000` | `0x01e00000` |
| `cdsp_fw_region@94a00000` | `0x94a00000` | `0x00600000` |
| `dfps_data_mem@0x9f7ff000` | `0x9f7ff000` | `0x00001000` |
| `modem_fw_region@8ac00000` | `0x8ac00000` | `0x07e00000` |
| `pil_mba_region@94800000` | `0x94800000` | `0x00200000` |
| `removed_regions@85800000` | `0x85800000` | `0x03700000` |
| `splash_region@9d400000` | `0x9d400000` | `0x02300000` |
| `wlan_msa_guard@85600000` | `0x85600000` | `0x00100000` |
| `wlan_msa_mem@85700000` | `0x85700000` | `0x00100000` |

Other reserved-memory children (including dynamic pools) exist without a readable static `reg` range in this capture; their run-time allocation and complete reservation map remain **UNKNOWN**. Do not treat the table as the full memory map.

### UART and interrupt map

Fresh tree data confirms `/soc/uart@c1af000` is `qcom,msm-hsuart-v14`, `status=ok`, with `interrupt-names` `core_irq`, `bam_irq`, `wakeup_irq`, `#address-cells=<0>`, `#interrupt-cells=<1>`, `interrupt-parent=<0x1b1>`, and a 64-byte `interrupt-map`. Its three `interrupts` cells remain `<0 1 2>`, and the interrupt-map mask is `0xffffffff`.

The 16 map cells again parse into entries for child specifiers 0, 1, and 2. The first two map through GIC phandle `0x1` to GIC specifiers `<0 113 0>` and `<0 239 0>`. The third entry names parent phandle `0xe1` followed by cells `<0x11 0>`. The initial 2026-12-29 traversal did not find `0xe1`, but the follow-up Phase 0.3 read-only live traversal (see `docs/phase-0-live-reconnaissance.md` and `logs/phase-0-host-capture.txt`) resolved phandle `0xe1` to `/soc/pinctrl@03000000` (`compatible=qcom,sdm660-pinctrl`, `#interrupt-cells=<2>`, `#gpio-cells=<2>`, `interrupt-controller` present, no visible `#address-cells`). Treating `<0x11 0>` as GPIO 17 / flags 0 remains an **INFERENCE** conditional on zero parent unit-address cells, and no Linux IRQ is assigned here. Notably, `qcom,sdm660-pinctrl` deepens the contradiction against the live root's `qcom,sdm636-mtp` compatible; physical SDM636 vs. SDM660 identity remains **UNRESOLVED**. A filtered `/proc/interrupts` search found no UART/c1af000 line, which does not prove the driver has no IRQ resources.

The `c1af000.uart` platform device is bound to `msm_serial_hs`; `runtime_status=suspended`; the driver's `clock` attribute reads `0`; `/sys/class/tty/console/active` is empty. Debugfs `pinmux-pins` shows GPIO16–GPIO19 with owner `c1af000.uart` and current function `gpio`. A `pinctrl-handles` file was not present at the checked path, so the selected state name was not freshly confirmed. These findings are consistent with earlier reports but do not establish external UART wiring or active console use.

Other UART nodes `c16f000`, `c170000`, and `c1b0000` report `status=disabled`; `c1af000` is the only enabled UART among those four. The boot argument references `ttyMSM0` / earlycon address `0xc170000`, which differs from the enabled `ttyHS0` device. Keep the console relationship unresolved.

### Validation limits

Cell widths and byte order above were checked from the readable exported properties, the GIC node's declared widths, and the follow-up Phase 0.3 live resolution of phandle `0xe1` to `/soc/pinctrl@03000000`. The final `<0x11 0>` specifier interpretation remains conditional on absent parent `#address-cells`. The self-referential `interrupt-parent` on the UART is interpreted through its `interrupt-map`, not treated as a GIC parent directly. `dtc` is not installed on the host, and the root-only full FDT was not read. No Device Tree settings or hardware state were changed.


## Complete `/reserved-memory` inventory and continuous-splash linkage — captured 2026-12-31

A read-only recursive capture (uid 2000) enumerated all 14 children of `/proc/device-tree/reserved-memory` (`#address-cells=<2>`, `#size-cells=<2>`) and verified the primary display's splash-memory link:

### Static `/reserved-memory` nodes (9 nodes, all inside `0x8560_0000..0x9f80_0000`)

| Node | Base | Size | Flags / compatible |
|---|---:|---:|---|
| `wlan_msa_guard@85600000` | `0x8560_0000` | `0x0010_0000` (1 MiB) | `removed-dma-pool`, `no-map` |
| `wlan_msa_mem@85700000` | `0x8570_0000` | `0x0010_0000` (1 MiB) | `removed-dma-pool`, `no-map` |
| `removed_regions@85800000` | `0x8580_0000` | `0x0370_0000` (55 MiB) | `removed-dma-pool`, `no-map` |
| `modem_fw_region@8ac00000` | `0x8ac0_0000` | `0x07e0_0000` (126 MiB) | `removed-dma-pool`, `no-map` |
| `adsp_fw_region@92a00000` | `0x92a0_0000` | `0x01e0_0000` (30 MiB) | `removed-dma-pool`, `no-map` |
| `pil_mba_region@94800000` | `0x9480_0000` | `0x0020_0000` (2 MiB) | `removed-dma-pool`, `no-map` |
| `cdsp_fw_region@94a00000` | `0x94a0_0000` | `0x0060_0000` (6 MiB) | `removed-dma-pool`, `no-map` |
| `splash_region@9d400000` | `0x9d40_0000` | `0x0230_0000` (35 MiB) | `phandle=0x0268` |
| `dfps_data_mem@0x9f7ff000` | `0x9f7f_f000` | `0x0000_1000` (4 KiB) | — |

### Dynamic `/reserved-memory` nodes (5 nodes, all Linux `shared-dma-pool` + `reusable`, `< 4 GiB`)

| Node | Size | Alignment | `alloc-ranges` | Flags / compatible |
|---|---:|---:|---|---|
| `adsp_region` | `0x0080_0000` (8 MiB) | `0x0040_0000` (4 MiB) | `[0x0, 0xffff_ffff]` | `shared-dma-pool`, `reusable` |
| `linux,cma` | `0x02c0_0000` (44 MiB) | `0x0040_0000` (4 MiB) | `[0x0, 0xffff_ffff]` | `shared-dma-pool`, `reusable`, `linux,cma-default` |
| `qseecom_region` | `0x0140_0000` (20 MiB) | `0x0040_0000` (4 MiB) | `[0x0, 0xffff_ffff]` | `shared-dma-pool`, `reusable` |
| `secure_region` | `0x05c0_0000` (92 MiB) | `0x0040_0000` (4 MiB) | `[0x0, 0xffff_ffff]` | `shared-dma-pool`, `reusable` |
| `venus_fw_region` | `0x0080_0000` (8 MiB) | `0x0040_0000` (4 MiB) | `[0x8000_0000, 0xa000_0000)` | `shared-dma-pool`, `reusable` |

Upper RAM bank `0x1_0000_0000..0x1_fd8c_0000` (~3.96 GiB) has zero `/reserved-memory` entries in the exported DT. Live bare-metal inspection from ABL `x0 = 0x8320_0000` (`totalsize = 410,052` bytes) via `platform/nokia-probe` on 2026-12-31 confirmed **`/memreserve/ count = 0`**, `static /reserved-memory = 9` (`0x8560_0000..0x9f80_0000`), `shared-dma-pool(reusable) = 5` (172 MiB), and `other unresolved dynamic = 0`.

### Continuous-splash framebuffer linkage

- `/soc/qcom,mdss_mdp@c900000` (`compatible=qcom,mdss_mdp`, `status=ok`, `reg=<0x0c900000 0x90000 0x0c9b0000 0x1040>`).
- `/soc/qcom,mdss_mdp@c900000/qcom,mdss_fb_primary/qcom,cont-splash-memory/linux,contiguous-region` = phandle `0x0268`, resolving directly to `/reserved-memory/splash_region@9d400000` (`0x9d40_0000`, 35 MiB).
- Active panel in `chosen/bootargs` and `/sys/class/graphics/fb0`: `tianma ft8719 fhdplus video mode dsi panel` (`1080×2340`, 60 Hz, MIPI DSI video mode).
- **VERIFIED live at ABL handoff (2026-12-31 via `platform/nokia-probe`):** `0x9d40_0000` is active continuous-splash scanout RAM with exact pixel format **`Xrgb8888` (32 bpp)** and **tight `stride = 4320` bytes/row** (`1080 × 4`).

### SoC identity reconciliation

Live `/sys/devices/soc0` (`soc_id=317`, `machine=SDM660`, SMEM `Sdm660LA`/ADSP/CDSP/MPSS) and `/sys/class/kgsl/kgsl-3d0/gpu_model=Adreno512v1` verify the physical SoC is **SDM660**. The live DT root strings (`qcom,sdm636-mtp`) are a DTB labeling artifact in the running kernel paired with `qcom,msm-id=<0x13d 0>` (`317`) so ABL matched it on SDM660 silicon.


## Verified SDHCI / eMMC controller nodes (`DTB[2]` & `DTB[3]`, `msm-id=<0x13d 0>`)

Inspected directly from the verified Nokia 7.2 SDM660 DTB (`tmp/nokia-appended.dtb`, `/soc` `#address-cells=<1>`, `#size-cells=<1>`):

- `/aliases`: `sdhc1 = "/soc/sdhci@c0c4000"`, `sdhc2 = "/soc/sdhci@c084000"`.
- **Internal eMMC (`/soc/sdhci@c0c4000`, `sdhc1`):**
  - `compatible = "qcom,sdhci-msm-v5"`, `status = "ok"`, `qcom,nonremovable`, `qcom,vdd-io-always-on`, `qcom,large-address-bus`.
  - `reg = <0x0c0c4000 0x1000>, <0x0c0c5000 0x1000>`, `reg-names = "hc_mem", "cmdq_mem"`.
  - `qcom,bus-speed-mode = "HS400_1p8v", "HS200_1p8v", "DDR_1p8v"`.
  - `qcom,clk-rates = <400000 20000000 25000000 50000000 100000000 192000000 384000000>`.
  - `clock-names = "iface_clk", "core_clk", "ice_core_clk"`; `interrupt-names = "hc_irq", "pwr_irq"`.
- **Removable microSD (`/soc/sdhci@c084000`, `sdhc2`):**
  - `compatible = "qcom,sdhci-msm-v5"`, `status = "ok"`, `reg = <0x0c084000 0x1000>`, `reg-names = "hc_mem"`, `qcom,bus-speed-mode = "SDR12", "SDR25", "SDR50", "DDR50", "SDR104"`.
- Notice `/soc/sdhci@c0c4000` (`hc_mem` at `0x0c0c_4000` and `cmdq_mem` at `0x0c0c_5000`) occupies two adjacent 4 KiB pages (`L1[0] -> L2[96] -> L3[196..=197]`), completely disjoint from all RAM (`>= 0x8000_0000`) and all static `/reserved-memory` carveouts (`0x8560_0000..0x9f80_0000`).
- **VERIFIED live on physical Nokia 7.2 (2026-12-31, commit `2cbac6a`):** ABL leaves `/soc/sdhci@c0c4000` powered (`pwr=0x0b`), clocked (`clk=0x0007`), HS200 (`hctl2=0x0003`), 8-bit 64-bit ADMA2 (`hostctl=0x38`, `cap0=0x742dc8b2`, `SDMA=0`, `ADMA2=1`, `64bit=1`), and `cmdq_mem @ 0x0c0c_5000` disabled (`ver=0x510`, `cfg=0`). Read-only 64-bit ADMA2 verified live GPT (`EFI PART`, 68 entries, `system_a = LBA 524,288..6,815,743`, 3072 MiB) and streamed `91.89 MiB` `SmolLM2-135M-Instruct-Q4_0.gguf` into Bank 1 at **`61.7 MiB/s` (`1,419 ms`, `CRC32=OK`)**.
