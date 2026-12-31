//! Pure `#![no_std]` diagnostic data structures, FDT inspection summary, and
//! report formatter for `nokia-probe`.

use crate::display::{format_name, ProbeDisplayConfig};
use arm64_boot_contract::{
    validate_primary_entry, PhysicalRange, PrimaryEntryRegisters, ReservationKind, ValidationError,
};
use arm64_feature_policy::{decode_features, select_backend_for_pool, Backend, CpuFeatures};
use core::fmt;
use fdt_memory_map::{
    parse_memory_description, parse_memory_description_with_policy, DynamicReservationPolicy,
    FdtMemoryError, MAX_RAM_REGIONS,
};

/// Maximum FDT blob size accepted by the read-only probe (4 MiB).
pub const MAX_PROBE_FDT_BYTES: usize = 4 * 1024 * 1024;
/// Standard FDT magic value (`0xd00d_feed`).
pub const FDT_MAGIC: u32 = 0xd00d_feed;

/// Read-only snapshot of AArch64 boot-time CPU and MMU/cache system registers.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SystemRegs {
    pub current_el_raw: u64,
    pub sctlr_el1: u64,
    pub sctlr_el2: Option<u64>,
    pub mair_el1: u64,
    pub tcr_el1: u64,
    pub midr_el1: u64,
    pub id_aa64pfr0_el1: u64,
    pub id_aa64isar0_el1: u64,
    pub id_aa64isar1_el1: u64,
}

impl SystemRegs {
    /// Decoded current exception level (`0..=3`).
    pub const fn current_el(&self) -> u64 {
        (self.current_el_raw >> 2) & 0x3
    }

    /// Active `SCTLR_ELx` for the current exception level (EL2 if entered at EL2,
    /// otherwise EL1).
    pub const fn active_sctlr(&self) -> u64 {
        if self.current_el() == 2 {
            match self.sctlr_el2 {
                Some(v) => v,
                None => self.sctlr_el1,
            }
        } else {
            self.sctlr_el1
        }
    }

    pub const fn mmu_enabled(&self) -> bool {
        (self.active_sctlr() & (1 << 0)) != 0
    }

    pub const fn dcache_enabled(&self) -> bool {
        (self.active_sctlr() & (1 << 2)) != 0
    }

    pub const fn icache_enabled(&self) -> bool {
        (self.active_sctlr() & (1 << 12)) != 0
    }

    /// Decode `(implementer, variant, arch, partnum, revision)` from `MIDR_EL1`.
    pub const fn midr_fields(&self) -> (u8, u8, u8, u16, u8) {
        let implementer = ((self.midr_el1 >> 24) & 0xff) as u8;
        let variant = ((self.midr_el1 >> 20) & 0xf) as u8;
        let arch = ((self.midr_el1 >> 16) & 0xf) as u8;
        let partnum = ((self.midr_el1 >> 4) & 0xfff) as u16;
        let revision = (self.midr_el1 & 0xf) as u8;
        (implementer, variant, arch, partnum, revision)
    }

    pub const fn decoded_features(&self) -> CpuFeatures {
        decode_features(
            self.id_aa64pfr0_el1,
            self.id_aa64isar0_el1,
            self.id_aa64isar1_el1,
        )
    }
}

/// Reason a raw `x0` FDT pointer could not be turned into a byte slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FdtHeaderCheckError {
    EntryContractFailed(ValidationError),
    BadMagic(u32),
    InvalidTotalSize(u32),
}

/// Structured counts collected from a live FDT via `fdt-memory-map`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FdtCounts {
    pub ram_banks: [PhysicalRange; MAX_RAM_REGIONS],
    pub ram_count: usize,
    pub total_ram_bytes: u64,
    pub memreserve_count: usize,
    pub static_reserved_count: usize,
    pub static_reserved_min_base: Option<u64>,
    pub static_reserved_max_end: Option<u64>,
    pub unresolved_dynamic_count: usize,
    pub reusable_dma_pool_count: usize,
    pub reusable_dma_pool_total_bytes: u64,
    pub initrd: Option<PhysicalRange>,
}

/// Complete read-only FDT inspection outcome (never panics on malformed input).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FdtProbeSummary {
    pub entry_result: Result<u64, ValidationError>,
    pub header_magic: Option<u32>,
    pub header_totalsize: Option<u32>,
    pub header_error: Option<FdtHeaderCheckError>,
    pub strict_unresolved_count: usize,
    pub strict_parse_error: Option<FdtMemoryError>,
    pub counts: Result<FdtCounts, FdtMemoryError>,
}

/// Complete diagnostic payload rendered by `nokia-probe`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProbeReport {
    pub image_base: u64,
    pub image_size: u64,
    pub relocs_applied: u64,
    pub entry_regs: PrimaryEntryRegisters,
    pub sys_regs: SystemRegs,
    pub fdt: FdtProbeSummary,
}

/// Validate the FDT header magic and `totalsize` before mapping the full slice.
pub const fn validate_fdt_header_prefix(
    magic: u32,
    totalsize: u32,
) -> Result<usize, FdtHeaderCheckError> {
    if magic != FDT_MAGIC {
        return Err(FdtHeaderCheckError::BadMagic(magic));
    }
    let size = totalsize as usize;
    if size < 40 || size > MAX_PROBE_FDT_BYTES {
        return Err(FdtHeaderCheckError::InvalidTotalSize(totalsize));
    }
    Ok(size)
}

/// Inspect a live FDT byte slice (or header-check error) using both strict
/// `FailClosed` parsing and `IgnoreReusableSharedDmaPool` inspection.
pub fn inspect_fdt_slice(
    entry_regs: PrimaryEntryRegisters,
    header_magic: Option<u32>,
    header_totalsize: Option<u32>,
    fdt_slice: Result<&[u8], FdtHeaderCheckError>,
) -> FdtProbeSummary {
    let entry_result = validate_primary_entry(entry_regs).map(|ptr| ptr.address());
    let fdt = match fdt_slice {
        Ok(bytes) => bytes,
        Err(err) => {
            return FdtProbeSummary {
                entry_result,
                header_magic,
                header_totalsize,
                header_error: Some(err),
                strict_unresolved_count: 0,
                strict_parse_error: None,
                counts: Err(FdtMemoryError::Truncated),
            };
        }
    };

    let (strict_unresolved_count, strict_parse_error) = match parse_memory_description(fdt) {
        Ok(desc) => {
            let unresolved = desc
                .reservations()
                .iter()
                .filter(|r| r.range.is_none())
                .count();
            (unresolved, None)
        }
        Err(err) => (0, Some(err)),
    };

    let counts = parse_memory_description_with_policy(
        fdt,
        DynamicReservationPolicy::IgnoreReusableSharedDmaPool,
    )
    .map(|desc| {
        let mut ram_banks = [PhysicalRange::new(0, 0); MAX_RAM_REGIONS];
        let ram_count = desc.ram().len();
        let mut total_ram_bytes = 0u64;
        for (dst, &bank) in ram_banks.iter_mut().zip(desc.ram().iter()) {
            *dst = bank;
            total_ram_bytes = total_ram_bytes.saturating_add(bank.size);
        }

        let mut memreserve_count = 0usize;
        let mut static_reserved_count = 0usize;
        let mut unresolved_dynamic_count = 0usize;
        let mut static_min: Option<u64> = None;
        let mut static_max: Option<u64> = None;

        for res in desc.reservations() {
            match (res.kind, res.range) {
                (ReservationKind::FdtMemReserve, Some(_)) => {
                    memreserve_count += 1;
                }
                (ReservationKind::FdtReservedMemory, Some(range)) => {
                    static_reserved_count += 1;
                    static_min = Some(match static_min {
                        Some(cur) => cur.min(range.base),
                        None => range.base,
                    });
                    if let Ok(end) = range.end() {
                        static_max = Some(match static_max {
                            Some(cur) => cur.max(end),
                            None => end,
                        });
                    }
                }
                (_, None) => {
                    unresolved_dynamic_count += 1;
                }
                _ => {}
            }
        }

        let reusable_dma_pool_count = desc.reusable_dynamic_pools().len();
        let reusable_dma_pool_total_bytes = desc
            .reusable_dynamic_pools()
            .iter()
            .fold(0u64, |acc, p| acc.saturating_add(p.size));

        FdtCounts {
            ram_banks,
            ram_count,
            total_ram_bytes,
            memreserve_count,
            static_reserved_count,
            static_reserved_min_base: static_min,
            static_reserved_max_end: static_max,
            unresolved_dynamic_count,
            reusable_dma_pool_count,
            reusable_dma_pool_total_bytes,
            initrd: desc.initrd(),
        }
    });

    FdtProbeSummary {
        entry_result,
        header_magic,
        header_totalsize,
        header_error: None,
        strict_unresolved_count,
        strict_parse_error,
        counts,
    }
}

/// Format the full read-only diagnostic report. Line widths are kept concise
/// (<= 64 chars) so they fit cleanly at `scale=2` on a `1080px`-wide panel
/// (67 text columns) without unintended wrapping.
pub fn write_diagnostic_report<W: fmt::Write>(
    out: &mut W,
    display: ProbeDisplayConfig,
    report: &ProbeReport,
) -> fmt::Result {
    writeln!(out, "NOKIA 7.2 BARE-METAL FIRST-BOOT PROBE (READ-ONLY)")?;
    writeln!(out, "BARS TOP->BOT: RED | GREEN | BLUE | WHITE")?;
    writeln!(
        out,
        "FB: {:#x} {}x{} {} stride={}",
        display.fb_phys_addr,
        display.spec.width,
        display.spec.height,
        format_name(display.spec.format),
        display.spec.stride_bytes
    )?;
    writeln!(
        out,
        "IMG: base={:#x} size={:#x} relocs={}",
        report.image_base, report.image_size, report.relocs_applied
    )?;
    writeln!(out)?;

    writeln!(out, "[1] ENTRY HANDOFF (arm64-boot-contract)")?;
    writeln!(
        out,
        " x0={:#018x} x1={:#x}",
        report.entry_regs.x0, report.entry_regs.x1
    )?;
    writeln!(
        out,
        " x2={:#x} x3={:#x}",
        report.entry_regs.x2, report.entry_regs.x3
    )?;
    match report.fdt.entry_result {
        Ok(addr) => writeln!(out, " contract=PASS fdt_ptr={:#x}", addr)?,
        Err(err) => writeln!(out, " contract=FAIL err={:?}", err)?,
    }
    writeln!(out)?;

    let sr = report.sys_regs;
    writeln!(out, "[2] EL & MMU/CACHE SNAPSHOT (READ-ONLY)")?;
    writeln!(
        out,
        " CurrentEL={} (raw={:#x}) M={} C={} I={}",
        sr.current_el(),
        sr.current_el_raw,
        u8::from(sr.mmu_enabled()),
        u8::from(sr.dcache_enabled()),
        u8::from(sr.icache_enabled())
    )?;
    writeln!(out, " SCTLR_EL1={:#018x}", sr.sctlr_el1)?;
    if let Some(el2) = sr.sctlr_el2 {
        writeln!(out, " SCTLR_EL2={:#018x}", el2)?;
    }
    writeln!(out, " MAIR_EL1 ={:#018x}", sr.mair_el1)?;
    writeln!(out, " TCR_EL1  ={:#018x}", sr.tcr_el1)?;
    writeln!(out)?;

    let (imp, var, arch, part, rev) = sr.midr_fields();
    let feat = sr.decoded_features();
    let backend = select_backend_for_pool(&[feat]);
    let backend_name = match backend {
        Backend::Aarch64Neon => "aarch64-neon",
        Backend::Scalar => "scalar",
    };
    writeln!(out, "[3] CPU ID & FEATURE POLICY")?;
    writeln!(
        out,
        " MIDR_EL1={:#010x} imp={:#x} part={:#x} r{}p{}",
        sr.midr_el1, imp, part, var, rev
    )?;
    writeln!(out, " arch={:#x} PFR0={:#018x}", arch, sr.id_aa64pfr0_el1)?;
    writeln!(out, " ISAR0   ={:#018x}", sr.id_aa64isar0_el1)?;
    writeln!(out, " ISAR1   ={:#018x}", sr.id_aa64isar1_el1)?;
    writeln!(
        out,
        " neon={} fp16={} dotprod={} i8mm={} sve={}",
        u8::from(feat.neon),
        u8::from(feat.fp16),
        u8::from(feat.dotprod),
        u8::from(feat.i8mm),
        u8::from(feat.sve)
    )?;
    writeln!(out, " policy_backend={}", backend_name)?;
    writeln!(out)?;

    writeln!(out, "[4] LIVE FDT INSPECTION (fdt-memory-map)")?;
    match (report.fdt.header_magic, report.fdt.header_totalsize) {
        (Some(m), Some(sz)) => writeln!(out, " header magic={:#010x} totalsize={} B", m, sz)?,
        _ => writeln!(out, " header=<not read>")?,
    }
    if let Some(err) = report.fdt.header_error {
        writeln!(out, " fdt_header=ERR {:?}", err)?;
    } else {
        match report.fdt.strict_parse_error {
            None => writeln!(
                out,
                " strict_policy: parsed (unresolved={})",
                report.fdt.strict_unresolved_count
            )?,
            Some(err) => writeln!(out, " strict_policy: ERR {:?}", err)?,
        }
        match &report.fdt.counts {
            Ok(c) => {
                writeln!(
                    out,
                    " ram_banks={} total={} MiB",
                    c.ram_count,
                    c.total_ram_bytes / (1024 * 1024)
                )?;
                for (i, bank) in c.ram_banks[..c.ram_count].iter().enumerate() {
                    let end = bank.base.saturating_add(bank.size);
                    writeln!(
                        out,
                        "  RAM[{}]: {:#011x}..{:#011x} ({} MiB)",
                        i,
                        bank.base,
                        end,
                        bank.size / (1024 * 1024)
                    )?;
                }
                writeln!(out, " /memreserve/ count={}", c.memreserve_count)?;
                match (c.static_reserved_min_base, c.static_reserved_max_end) {
                    (Some(lo), Some(hi)) => writeln!(
                        out,
                        " static /reserved-memory={} ({:#x}..{:#x})",
                        c.static_reserved_count, lo, hi
                    )?,
                    _ => writeln!(out, " static /reserved-memory={}", c.static_reserved_count)?,
                }
                writeln!(
                    out,
                    " shared-dma-pool(reusable)={} ({} MiB)",
                    c.reusable_dma_pool_count,
                    c.reusable_dma_pool_total_bytes / (1024 * 1024)
                )?;
                writeln!(
                    out,
                    " other unresolved dynamic={}",
                    c.unresolved_dynamic_count
                )?;
                match c.initrd {
                    Some(ir) => writeln!(out, " /chosen initrd={:#x} size={} B", ir.base, ir.size)?,
                    None => writeln!(out, " /chosen initrd=none")?,
                }
            }
            Err(err) => writeln!(out, " fdt_parse=ERR {:?}", err)?,
        }
    }

    writeln!(out)?;
    writeln!(out, "STATUS: PROBE COMPLETE - NO HARDWARE MODIFIED")?;
    writeln!(out, "PARKED IN WFE - HOLD POWER TO REBOOT TO ANDROID")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use crate::display::{render_probe_screen, ProbeDisplayConfig};
    use fb_console::{FramebufferSpec, PixelFormat};
    use std::string::String;
    use std::vec;
    use std::vec::Vec;

    fn push_be32(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_be_bytes());
    }

    fn push_be64(out: &mut Vec<u8>, v: u64) {
        out.extend_from_slice(&v.to_be_bytes());
    }

    fn align4(out: &mut Vec<u8>) {
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    fn add_string(strings: &mut Vec<u8>, name: &str) -> u32 {
        let off = strings.len() as u32;
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
        off
    }

    fn push_prop(struct_buf: &mut Vec<u8>, strings: &mut Vec<u8>, name: &str, value: &[u8]) {
        let nameoff = add_string(strings, name);
        push_be32(struct_buf, 3); // FDT_PROP
        push_be32(struct_buf, value.len() as u32);
        push_be32(struct_buf, nameoff);
        struct_buf.extend_from_slice(value);
        align4(struct_buf);
    }

    fn begin_node(struct_buf: &mut Vec<u8>, name: &str) {
        push_be32(struct_buf, 1); // FDT_BEGIN_NODE
        struct_buf.extend_from_slice(name.as_bytes());
        struct_buf.push(0);
        align4(struct_buf);
    }

    fn end_node(struct_buf: &mut Vec<u8>) {
        push_be32(struct_buf, 2); // FDT_END_NODE
    }

    /// Build a synthetic Nokia-like FDT with 2 RAM banks, 1 `/memreserve/`,
    /// 2 static `/reserved-memory` nodes, and 1 reusable `shared-dma-pool`.
    fn build_synthetic_nokia_like_fdt() -> Vec<u8> {
        let mut s = Vec::new();
        let mut strings = Vec::new();

        begin_node(&mut s, "");
        push_prop(&mut s, &mut strings, "#address-cells", &2u32.to_be_bytes());
        push_prop(&mut s, &mut strings, "#size-cells", &2u32.to_be_bytes());

        begin_node(&mut s, "memory");
        push_prop(&mut s, &mut strings, "device_type", b"memory\0");
        let mut reg = Vec::new();
        push_be64(&mut reg, 0x8000_0000);
        push_be64(&mut reg, 0x8000_0000);
        push_be64(&mut reg, 0x1_0000_0000);
        push_be64(&mut reg, 0xfd8c_0000);
        push_prop(&mut s, &mut strings, "reg", &reg);
        end_node(&mut s);

        begin_node(&mut s, "reserved-memory");
        push_prop(&mut s, &mut strings, "#address-cells", &2u32.to_be_bytes());
        push_prop(&mut s, &mut strings, "#size-cells", &2u32.to_be_bytes());
        push_prop(&mut s, &mut strings, "ranges", &[]);

        begin_node(&mut s, "splash_region@9d400000");
        let mut splash_reg = Vec::new();
        push_be64(&mut splash_reg, 0x9d40_0000);
        push_be64(&mut splash_reg, 0x0230_0000);
        push_prop(&mut s, &mut strings, "reg", &splash_reg);
        end_node(&mut s);

        begin_node(&mut s, "hyp_region@85800000");
        let mut hyp_reg = Vec::new();
        push_be64(&mut hyp_reg, 0x8580_0000);
        push_be64(&mut hyp_reg, 0x0060_0000);
        push_prop(&mut s, &mut strings, "reg", &hyp_reg);
        end_node(&mut s);

        begin_node(&mut s, "linux,cma");
        push_prop(&mut s, &mut strings, "compatible", b"shared-dma-pool\0");
        push_prop(&mut s, &mut strings, "reusable", &[]);
        push_prop(&mut s, &mut strings, "size", &0x0200_0000u64.to_be_bytes());
        end_node(&mut s);

        end_node(&mut s); // reserved-memory
        end_node(&mut s); // root
        push_be32(&mut s, 9); // FDT_END

        // Header (40 B) + 1 memreserve entry (16 B) + terminator (16 B) = 72 B
        let off_mem_rsvmap = 40u32;
        let off_dt_struct = 40u32 + 32u32;
        let off_dt_strings = off_dt_struct + s.len() as u32;
        let totalsize = off_dt_strings + strings.len() as u32;

        let mut blob = Vec::with_capacity(totalsize as usize);
        push_be32(&mut blob, FDT_MAGIC);
        push_be32(&mut blob, totalsize);
        push_be32(&mut blob, off_dt_struct);
        push_be32(&mut blob, off_dt_strings);
        push_be32(&mut blob, off_mem_rsvmap);
        push_be32(&mut blob, 17); // version
        push_be32(&mut blob, 16); // last_comp_version
        push_be32(&mut blob, 0); // boot_cpuid_phys
        push_be32(&mut blob, strings.len() as u32);
        push_be32(&mut blob, s.len() as u32);
        // memreserve: 1 entry + zero terminator
        push_be64(&mut blob, 0x8000_0000);
        push_be64(&mut blob, 0x0001_0000);
        push_be64(&mut blob, 0);
        push_be64(&mut blob, 0);
        blob.extend_from_slice(&s);
        blob.extend_from_slice(&strings);
        blob
    }

    #[test]
    fn inspects_fdt_counts_and_formats_concise_diagnostic_report() {
        let fdt = build_synthetic_nokia_like_fdt();
        let entry_regs = PrimaryEntryRegisters {
            x0: 0x8300_0000,
            x1: 0,
            x2: 0,
            x3: 0,
        };
        let summary = inspect_fdt_slice(
            entry_regs,
            Some(FDT_MAGIC),
            Some(fdt.len() as u32),
            Ok(&fdt),
        );
        assert_eq!(summary.entry_result, Ok(0x8300_0000));
        assert_eq!(summary.strict_unresolved_count, 1);
        assert_eq!(summary.strict_parse_error, None);
        let counts = summary.counts.expect("valid FDT counts");
        assert_eq!(counts.ram_count, 2);
        assert_eq!(counts.memreserve_count, 1);
        assert_eq!(counts.static_reserved_count, 2);
        assert_eq!(counts.static_reserved_min_base, Some(0x8580_0000));
        assert_eq!(counts.static_reserved_max_end, Some(0x9f70_0000));
        assert_eq!(counts.reusable_dma_pool_count, 1);
        assert_eq!(counts.reusable_dma_pool_total_bytes, 0x0200_0000);
        assert_eq!(counts.unresolved_dynamic_count, 0);

        let report = ProbeReport {
            image_base: 0x8008_0000,
            image_size: 0x1_8000,
            relocs_applied: 12,
            entry_regs,
            sys_regs: SystemRegs {
                current_el_raw: 1 << 2,
                sctlr_el1: 0x30d0_0800,
                sctlr_el2: None,
                mair_el1: 0,
                tcr_el1: 0,
                midr_el1: 0x51af_8014,
                id_aa64pfr0_el1: 0x0000_0000_0000_0022,
                id_aa64isar0_el1: 0x0000_0000_0001_1120,
                id_aa64isar1_el1: 0,
            },
            fdt: summary,
        };
        let cfg = ProbeDisplayConfig::nokia_splash_9d400000(PixelFormat::Rgb888, false);
        let mut text = String::new();
        write_diagnostic_report(&mut text, cfg, &report).unwrap();
        assert!(text.contains("contract=PASS"));
        assert!(text.contains("policy_backend=aarch64-neon"));
        assert!(text.contains("/memreserve/ count=1"));
        assert!(text.contains("static /reserved-memory=2"));
        assert!(text.contains("shared-dma-pool(reusable)=1 (32 MiB)"));
        assert!(text.contains("PARKED IN WFE"));
        // Every line fits within the 67-col budget of 1080px at scale=2.
        for line in text.lines() {
            assert!(
                line.len() <= 67,
                "line exceeded 67 chars ({}): {line}",
                line.len()
            );
        }
    }

    #[test]
    fn reports_bad_entry_and_bad_fdt_cleanly_without_panicking() {
        let entry_regs = PrimaryEntryRegisters {
            x0: 0x8300_0003, // misaligned
            x1: 0xdead,
            x2: 0,
            x3: 0,
        };
        let summary = inspect_fdt_slice(
            entry_regs,
            None,
            None,
            Err(FdtHeaderCheckError::EntryContractFailed(
                ValidationError::InvalidFdtPointer,
            )),
        );
        assert_eq!(
            summary.entry_result,
            Err(ValidationError::InvalidFdtPointer)
        );
        assert!(summary.header_error.is_some());

        let report = ProbeReport {
            image_base: 0x8008_0000,
            image_size: 0x1_0000,
            relocs_applied: 0,
            entry_regs,
            sys_regs: SystemRegs {
                current_el_raw: 2 << 2,
                sctlr_el1: 0,
                sctlr_el2: Some(0x30c5_1835),
                ..SystemRegs::default()
            },
            fdt: summary,
        };
        assert_eq!(report.sys_regs.current_el(), 2);
        assert!(report.sys_regs.mmu_enabled());
        assert!(report.sys_regs.dcache_enabled());
        assert!(report.sys_regs.icache_enabled());

        let cfg = ProbeDisplayConfig::nokia_splash_9d400000(PixelFormat::Xrgb8888, true);
        assert_eq!(cfg.spec.stride_bytes, 4352);
        let mut text = String::new();
        write_diagnostic_report(&mut text, cfg, &report).unwrap();
        assert!(text.contains("contract=FAIL"));
        assert!(text.contains("fdt_header=ERR"));
        assert!(text.contains("SCTLR_EL2="));
    }

    #[test]
    fn renders_calibration_bands_and_report_to_framebuffer() {
        // Scaled-down buffer with stride padding to verify full rendering path quickly.
        let width = 560;
        let height = 900;
        let stride_bytes = width * 4 + 16;
        let cfg = ProbeDisplayConfig {
            fb_phys_addr: 0x9d40_0000,
            region_size: stride_bytes * height,
            spec: FramebufferSpec {
                width,
                height,
                stride_bytes,
                format: PixelFormat::Xrgb8888,
            },
            text_scale: 1,
        };
        let mut fb = vec![0x5Au8; stride_bytes * height];
        let report = ProbeReport {
            image_base: 0x8008_0000,
            image_size: 0x1_4000,
            relocs_applied: 4,
            entry_regs: PrimaryEntryRegisters {
                x0: 0,
                x1: 0,
                x2: 0,
                x3: 0,
            },
            sys_regs: SystemRegs::default(),
            fdt: inspect_fdt_slice(
                PrimaryEntryRegisters {
                    x0: 0,
                    x1: 0,
                    x2: 0,
                    x3: 0,
                },
                None,
                None,
                Err(FdtHeaderCheckError::EntryContractFailed(
                    ValidationError::InvalidFdtPointer,
                )),
            ),
        };

        let (cols, rows) = render_probe_screen(&mut fb, cfg, &report).unwrap();
        assert_eq!(cols, width / 8);
        assert!(rows >= 40);
        // Band 0 (y=0): left edge marker is WHITE, center pixel is pure RED (Xrgb8888 => [0, 0, 255, 255]).
        assert_eq!(&fb[0..4], &[255, 255, 255, 255]);
        let center_off = (width / 2) * 4;
        assert_eq!(&fb[center_off..center_off + 4], &[0, 0, 255, 255]);
        // Stride padding bytes at end of row 0 remain untouched (0x5A).
        assert!(fb[width * 4..stride_bytes].iter().all(|&b| b == 0x5A));
    }
}
