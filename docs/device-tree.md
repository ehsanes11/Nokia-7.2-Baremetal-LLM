

## UART pinctrl child-property schema and parent controller — captured 2026-12-24

A read-only inspection attempted to read generic child properties named pins, function, drive-strength, bias-pull-up, and bias-disable from the six active/sleep state directories. None of those exact property files was present, so the command produced no pin-level values. This is a property-name/schema mismatch, not evidence that the pinctrl states are empty or invalid.

The pinctrl parent /soc/pinctrl@03000000 reports:

- compatible = qcom,sdm660-pinctrl
- reg bytes: 03 00 00 00 00 c0 00 00, which decode using the confirmed /soc 1-cell address/size widths to base 0x03000000, size 0x00c00000 (12 MiB).
- #gpio-cells = <2>

The enabled UART node remains compatible = qcom,msm-hsuart-v14, status = ok, with its previously decoded two register ranges unchanged.

Next inspection requirement: list the actual property filenames and raw values inside each referenced pinctrl state directory, then decode the Qualcomm SDM660 pinctrl binding format. Do not infer GPIO numbers or mux settings from directory names alone. No pinmux or device state was modified.
