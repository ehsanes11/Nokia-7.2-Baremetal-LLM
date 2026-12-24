# Porting roadmap

## Phase 0 — Reconnaissance (current)

- [ ] Confirm exact Nokia 7.2 SKU and device codename.
- [ ] Verify bootloader state with read-only Fastboot queries.
- [ ] Record Android build fingerprint, kernel version, and RAM.
- [ ] Identify matching kernel and device-tree sources.
- [ ] Establish a recovery procedure for the exact handset.
- [ ] Review upstream `baremetal.llm` architecture and safety assumptions.

**Exit criterion:** device identity and boot chain are documented with reproducible evidence.

## Phase 1 — Host-side baseline

- [ ] Clone upstream repository at a recorded commit.
- [ ] Build hosted CLI on the Ubuntu host.
- [ ] Run known model tests.
- [ ] Run upstream QEMU inference tests.
- [ ] Record toolchain versions and test outputs.

**Exit criterion:** upstream baseline passes without modifying the phone.

## Phase 2 — Platform feasibility

- [ ] Map upstream POCO F3 platform code and SoC-specific assumptions.
- [ ] Compare Nokia boot protocol, memory map, interrupts, timers, SMP, UART, and display.
- [ ] Identify hardware blocks that require new drivers.
- [ ] Document blockers and feasibility before writing device-specific code.

## Phase 3 — Minimal emulator/platform work

- [ ] Keep shared inference core unchanged where possible.
- [ ] Add a separately named Nokia platform target only after evidence supports it.
- [ ] Add unit tests and QEMU/host tests for portable code.
- [ ] Add static checks and reproducible build instructions.

## Phase 4 — Device validation (not authorized by this plan alone)

- [ ] Review exact image format and recovery plan.
- [ ] Confirm bootloader/boot chain behavior for the exact SKU.
- [ ] Review a RAM-only test image and all commands before execution.
- [ ] Preserve original images and user data.
- [ ] Monitor temperature and ensure an independently verified reset path.

No partition-writing or permanent flashing is part of this roadmap.
