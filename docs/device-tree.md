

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
