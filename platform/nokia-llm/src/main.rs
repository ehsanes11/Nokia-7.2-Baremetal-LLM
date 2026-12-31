#![no_std]
#![no_main]

//! Bare-metal AArch64 SMP LLM inference runtime for physical Nokia 7.2
//! (`DDV_sprout`, Qualcomm SDM660).
//!
//! Built strictly on verified physical Nokia 7.2 telemetry:
//! - Standard 64-byte PIE AArch64 `Image` self-relocating from ABL's load address
//! - `CurrentEL=1`, `M=0 C=0 I=0`, `x0=fdt_ptr`, `x1=x2=x3=0`
//! - Live `fb-console` on `0x9d40_0000` (`1080×2340`, `Xrgb8888`, `stride=4320`,
//!   104 px top notch safe margin, `scale=2`)
//! - XPU-safe EL1 identity MMU + I/D-cache (Normal WB-WA for safe RAM banks,
//!   Normal Non-Cacheable for active splash framebuffer, UNMAPPED for all other
//!   static `/reserved-memory` carveouts and `< 0x8000_0000`)
//! - PSCI 1.0 SMC secondary CPU bring-up discovered dynamically from live FDT
//!   `/psci` and `/cpus/cpu@*` (zero GIC/IRQ/clock/PMIC MMIO), fail-closed
//!   `FeatureGate::from_per_core` across all online cores, and lock-free atomic
//!   `wfe`/`sev` fork-join `WorkerPool`
//! - Scaled 64/128 MiB reclaiming `BoundedHeap` strictly inside upper Bank 1
//!   (`>= 0x1_0000_0000`) and zero-copy GGUF loading from ABL `/chosen/linux,initrd`

extern crate alloc;

use alloc::vec::Vec;
use arm64_boot_contract::{
    validate_primary_entry, BootObjects, PhysicalRange, PrimaryEntryRegisters, Reservation,
    ReservationKind,
};
use arm64_feature_policy::CpuFeatures;
use core::alloc::{GlobalAlloc, Layout};
use core::arch::{asm, global_asm};
use core::cell::UnsafeCell;
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{addr_of, read_unaligned};
use fb_console::{Color, FbConsole, FramebufferSpec, PixelFormat};
use fdt_memory_map::{parse_memory_description_with_policy, DynamicReservationPolicy};
use inference_core::{KvType, Model, NoHook, Session, SessionOptions};
use model_format::{Gguf, Limits};
use nokia_llm::fdt_smp::parse_smp_topology;
use nokia_llm::heap::{recommended_heap_bytes, select_upper_bank_heap, BoundedHeap};
use nokia_llm::mmu::{
    enable_el1_mmu_and_caches, NOKIA_FB_BASE, NOKIA_FB_MAP_SIZE, SCTLR_MCI_MASK, TWO_MIB,
};
use nokia_llm::smp::baremetal::{bring_up_secondaries, SMP_POOL};
use nokia_llm::smp::MAX_WORKERS;
use nokia_llm::timer::{read_cntfrq_el0, read_cntvct_el0, ticks_to_us};
use platform_api::{InlinePool, WorkerPool};
use portable_runtime::{
    greedy_token, verify_reclamation_cycle, FeatureGate, HeapTelemetry, MemoryPlan, SelectedBackend,
};
use tokenizer::Tokenizer;

const FB_WIDTH: usize = 1080;
const FB_HEIGHT: usize = 2340;
const FB_TOP_MARGIN_PX: usize = 104; // clears Nokia 7.2 teardrop camera notch
const FB_STRIDE: usize = FB_WIDTH * 4; // verified tight 4320 bytes/row
const FB_BYTES: usize = FB_STRIDE * FB_HEIGHT;
const FB_TOP_MARGIN_BYTES: usize = FB_TOP_MARGIN_PX * FB_STRIDE;
const FB_SCALE: usize = 2; // 67 cols x 69 rows below notch margin
const MAX_FDT_BYTES: usize = 4 * 1024 * 1024;
const FDT_MAGIC: u32 = 0xd00d_feed;
const PROMPT_TEXT: &str = "Once upon a time";
const GENERATE_TOKENS: usize = 64; // prefill + 63 decode steps
const SYNTHETIC_GGUF: &[u8] = include_bytes!("../../../tests/fixtures/synthetic_qwen35.gguf");

#[global_allocator]
static HEAP: BoundedHeap = BoundedHeap::new();

unsafe extern "C" {
    static __image_start: u8;
    static __image_end: u8;
}

global_asm!(
    r#"
    .section .text.boot, "ax"
    .global _image_start
_image_start:
    b _entry
    .word 0
    .quad 0x80000               // text_offset (standard 512 KiB)
    .quad __image_size          // image_size (includes .bss)
    .quad 0x0a                  // LE, 4K pages, phys_placement anywhere in RAM
    .quad 0
    .quad 0
    .quad 0
    .word 0x644d5241            // ARM\x64 magic
    .word 0

    .global _entry
_entry:
    // Preserve ABL entry registers x0..x3 immediately.
    mov x19, x0
    mov x20, x1
    mov x21, x2
    mov x22, x3

    // Record actual runtime physical base of the image (linked at 0x0).
    adrp x23, _image_start
    add x23, x23, :lo12:_image_start

    // Zero .bss (page tables + primary & secondary stacks + statics).
    adrp x0, __bss_start
    add x0, x0, :lo12:__bss_start
    adrp x1, __bss_end
    add x1, x1, :lo12:__bss_end
1:
    cmp x0, x1
    b.hs 2f
    str xzr, [x0], #8
    b 1b
2:

    // Set up 128 KiB primary stack inside .bss.
    adrp x0, __stack_top
    add x0, x0, :lo12:__stack_top
    mov sp, x0

    // Self-relocate R_AARCH64_RELATIVE (0x403) entries using runtime base x23.
    adrp x0, __rela_start
    add x0, x0, :lo12:__rela_start
    adrp x1, __rela_end
    add x1, x1, :lo12:__rela_end
    mov x24, xzr
    mov x5, #0x403
3:
    cmp x0, x1
    b.hs 5f
    ldp x2, x3, [x0]            // x2 = r_offset, x3 = r_info
    ldr x4, [x0, #16]           // x4 = r_addend
    add x0, x0, #24
    and x3, x3, #0xffffffff
    cmp x3, x5
    b.ne 3b
    add x6, x23, x2
    add x7, x23, x4
    str x7, [x6]
    add x24, x24, #1
    b 3b
5:
    dsb ish
    isb

    // Enable FP/SIMD at EL1 (verified CurrentEL=1 on Nokia 7.2 ABL).
    mrs x0, CurrentEL
    lsr x0, x0, #2
    and x0, x0, #3
    cmp x0, #1
    b.ne 6f
    mrs x1, cpacr_el1
    orr x1, x1, #(3 << 20)      // FPEN = 0b11
    msr cpacr_el1, x1
    isb
6:
    mov x0, x19
    mov x1, x20
    mov x2, x21
    mov x3, x22
    mov x4, x23
    mov x5, x24
    bl rust_main
7:
    wfe
    b 7b

    .section .bss.stack, "aw", %nobits
    .align 12
__stack_bottom:
    .skip 0x20000               // 128 KiB primary stack
__stack_top:
    "#
);

struct BenchRun {
    tokens: [u32; GENERATE_TOKENS],
    token_count: usize,
    prefill_us: u64,
    decode_us: u64,
    peak_live: usize,
    peak_block: usize,
    after: HeapTelemetry,
}

/// Single-writer handoff slot used to return a `BenchRun` from a Gold core
/// running inside `SMP_POOL.exec_on_slot` back to Primary after the Acquire join.
struct SyncResultSlot(UnsafeCell<Option<Result<BenchRun, &'static str>>>);

// SAFETY: Written exclusively by the single Gold driver core during
// `exec_on_slot`, and read exclusively by Primary after `exec_on_slot`'s
// Release/Acquire barrier completes.
unsafe impl Sync for SyncResultSlot {}

impl SyncResultSlot {
    const fn empty() -> Self {
        Self(UnsafeCell::new(None))
    }

    fn store(&self, val: Result<BenchRun, &'static str>) {
        // SAFETY: Exclusive write from the single active Gold driver core.
        unsafe {
            *self.0.get() = Some(val);
        }
    }

    fn take(self) -> Option<Result<BenchRun, &'static str>> {
        self.0.into_inner()
    }
}

fn read_el_and_sctlr() -> (u64, u64) {
    let el_raw: u64;
    let sctlr: u64;
    // SAFETY: Reading `CurrentEL` and `SCTLR_EL1` is side-effect-free at EL1.
    unsafe {
        asm!("mrs {}, CurrentEL", out(reg) el_raw, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack, preserves_flags));
    }
    ((el_raw >> 2) & 0x3, sctlr)
}

#[inline]
fn flush_fb_barrier() {
    // SAFETY: Data synchronization barrier so Normal-NC framebuffer writes are
    // globally visible to MDSS video-mode DMA immediately.
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
    }
}

fn fail(console: &mut FbConsole<'_>, reason: &str) -> ! {
    console.set_colors(Color::AMBER, Color::BLACK);
    writeln!(console, "\nFATAL: {reason}").ok();
    writeln!(console, "PARKED IN WFE - HOLD POWER TO REBOOT TO ANDROID").ok();
    flush_fb_barrier();
    park()
}

fn tok_per_sec_x100(tokens: u64, us: u64) -> u64 {
    if us == 0 {
        return 0;
    }
    ((u128::from(tokens) * 100_000_000u128) / u128::from(us)) as u64
}

#[allow(clippy::too_many_arguments)]
fn print_bench_line(
    console: &mut FbConsole<'_>,
    label: &str,
    workers: usize,
    prompt_len: u64,
    decode_steps: u64,
    run: &BenchRun,
    base_decode_x100: u64,
    parity_ok: bool,
) {
    let pf_x100 = tok_per_sec_x100(prompt_len, run.prefill_us);
    let dc_x100 = tok_per_sec_x100(decode_steps, run.decode_us);
    let speedup_x100 = if base_decode_x100 > 0 {
        (u128::from(dc_x100) * 100u128 / u128::from(base_decode_x100)) as u64
    } else {
        100
    };
    writeln!(
        console,
        "{label} ({workers}c): pf={}.{:02} dec={}.{:02} tok/s ({}.{:02}x) match={}",
        pf_x100 / 100,
        pf_x100 % 100,
        dc_x100 / 100,
        dc_x100 % 100,
        speedup_x100 / 100,
        speedup_x100 % 100,
        if parity_ok { "OK" } else { "DIFF" }
    )
    .ok();
    flush_fb_barrier();
}

#[allow(clippy::too_many_arguments)]
fn run_timed_generation<P: WorkerPool>(
    model: &Model<'_>,
    session_opts: SessionOptions,
    prompt_tokens: &[u32],
    gen_count: usize,
    selected_backend: &SelectedBackend,
    pool: &P,
    cntfrq_hz: u64,
) -> Result<BenchRun, &'static str> {
    let decode_steps = gen_count - 1;
    let mut tokens = [0u32; GENERATE_TOKENS];
    let mut token_count = 0usize;

    HEAP.reset_peak_to_live();
    let (prefill_ticks, decode_ticks, peak_live, peak_block) = {
        let mut session = Session::new(model, session_opts).map_err(|_| "Session::new failed")?;
        let mut hook = NoHook;
        let t0 = read_cntvct_el0();
        let prefill_res = match selected_backend {
            SelectedBackend::Aarch64Neon(b) => session.prefill(prompt_tokens, b, pool, &mut hook),
            SelectedBackend::Scalar(b) => session.prefill(prompt_tokens, b, pool, &mut hook),
        };
        let t1 = read_cntvct_el0();
        if prefill_res.is_err() {
            return Err("session.prefill failed");
        }
        let prefill_ticks = t1.saturating_sub(t0);

        let Some(mut next_tok) = greedy_token(session.logits()) else {
            return Err("non-finite prefill logits");
        };
        tokens[token_count] = next_tok;
        token_count += 1;

        let dt0 = read_cntvct_el0();
        for _ in 0..decode_steps {
            let dec_res = match selected_backend {
                SelectedBackend::Aarch64Neon(b) => session.decode(next_tok, b, pool, &mut hook),
                SelectedBackend::Scalar(b) => session.decode(next_tok, b, pool, &mut hook),
            };
            if dec_res.is_err() {
                return Err("session.decode failed");
            }
            let Some(tok) = greedy_token(session.logits()) else {
                return Err("non-finite decode logits");
            };
            next_tok = tok;
            tokens[token_count] = next_tok;
            token_count += 1;
        }
        let dt1 = read_cntvct_el0();

        let peak = HEAP.telemetry();
        (
            prefill_ticks,
            dt1.saturating_sub(dt0),
            peak.peak_live_bytes,
            peak.peak_block_bytes,
        )
    };
    let after = HEAP.telemetry();
    Ok(BenchRun {
        tokens,
        token_count,
        prefill_us: ticks_to_us(prefill_ticks, cntfrq_hz).unwrap_or(0),
        decode_us: ticks_to_us(decode_ticks, cntfrq_hz).unwrap_or(0),
        peak_live,
        peak_block,
        after,
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main(
    x0: u64,
    x1: u64,
    x2: u64,
    x3: u64,
    image_base: u64,
    relocs_applied: u64,
) -> ! {
    // SAFETY: Verified physical Nokia 7.2 continuous-splash framebuffer at
    // `0x9d40_0000` (`1080×2340`, `Xrgb8888`, tight `stride = 4320`, 10,108,800 B
    // strictly inside 35 MiB `splash_region@9d400000`).
    let fb_slice = unsafe { core::slice::from_raw_parts_mut(NOKIA_FB_BASE as *mut u8, FB_BYTES) };
    for px in fb_slice[..FB_TOP_MARGIN_BYTES].chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 0, 0, 0xFF]);
    }
    let spec = FramebufferSpec {
        width: FB_WIDTH,
        height: FB_HEIGHT - FB_TOP_MARGIN_PX,
        stride_bytes: FB_STRIDE,
        format: PixelFormat::Xrgb8888,
    };
    let mut console =
        match FbConsole::with_scale(&mut fb_slice[FB_TOP_MARGIN_BYTES..], spec, FB_SCALE) {
            Ok(c) => c,
            Err(_) => park(),
        };
    console.set_colors(Color::GREEN, Color::BLACK);
    console.clear();
    writeln!(
        &mut console,
        "NOKIA 7.2 BARE-METAL SMP LLM (SDM660 / PSCI 1.0)"
    )
    .ok();
    console.set_colors(Color::WHITE, Color::BLACK);
    let image_size = (addr_of!(__image_end) as u64).saturating_sub(addr_of!(__image_start) as u64);
    writeln!(
        &mut console,
        "IMG: base={image_base:#x} size={image_size:#x} relocs={relocs_applied}"
    )
    .ok();
    flush_fb_barrier();

    // 1. Verify CurrentEL=1 and M=0 C=0 I=0 before enabling MMU/caches.
    let (el, sctlr_entry) = read_el_and_sctlr();
    if el != 1 || (sctlr_entry & SCTLR_MCI_MASK) != 0 {
        fail(&mut console, "expected EL1 with M=0 C=0 I=0");
    }

    // 2. Validate x0..x3 handoff and parse live FDT memory + SMP topology.
    let fdt_ptr = match validate_primary_entry(PrimaryEntryRegisters { x0, x1, x2, x3 }) {
        Ok(ptr) => ptr.address() as usize,
        Err(_) => fail(&mut console, "arm64-boot-contract rejected x0..x3"),
    };
    // SAFETY: Validated non-null 8-byte-aligned ABL FDT pointer.
    let fdt_magic = unsafe { u32::from_be(read_unaligned(fdt_ptr as *const u32)) };
    let fdt_size = unsafe { u32::from_be(read_unaligned((fdt_ptr + 4) as *const u32)) as usize };
    if fdt_magic != FDT_MAGIC || !(40..=MAX_FDT_BYTES).contains(&fdt_size) {
        fail(&mut console, "invalid live FDT header magic/size");
    }
    // SAFETY: Magic and bounded total size verified above.
    let fdt = unsafe { core::slice::from_raw_parts(fdt_ptr as *const u8, fdt_size) };
    let desc = match parse_memory_description_with_policy(
        fdt,
        DynamicReservationPolicy::IgnoreReusableSharedDmaPool,
    ) {
        Ok(d) => d,
        Err(_) => fail(&mut console, "fdt-memory-map rejected live FDT"),
    };
    if desc.reservations().iter().any(|r| r.range.is_none()) {
        fail(&mut console, "unknown non-reusable dynamic reservation");
    }
    let smp_topo = match parse_smp_topology(fdt) {
        Ok(t) => t,
        Err(_) => fail(&mut console, "fdt_smp rejected live FDT"),
    };

    // 3. Enable XPU-safe EL1 identity MMU + I/D-cache on primary core.
    let fb_map_range = PhysicalRange::new(NOKIA_FB_BASE, NOKIA_FB_MAP_SIZE);
    // SAFETY: Single-core EL1 bring-up with M=0 C=0 I=0 verified above.
    let mmu =
        match unsafe { enable_el1_mmu_and_caches(desc.ram(), desc.reservations(), fb_map_range) } {
            Ok(report) => report,
            Err(_) => fail(&mut console, "EL1 MMU + cache enable failed"),
        };
    let cntfrq_hz = read_cntfrq_el0();
    if cntfrq_hz == 0 {
        fail(&mut console, "CNTFRQ_EL0 reported 0 Hz");
    }
    writeln!(
        &mut console,
        "MMU+CACHE: sctlr={:#x} wb_2m={} fb_nc={} skip={}",
        mmu.sctlr_el1,
        mmu.stats.ram_wb_2m_blocks,
        mmu.stats.fb_nc_2m_blocks,
        mmu.stats.skipped_reserved_2m_blocks
    )
    .ok();
    flush_fb_barrier();

    // 4. Plan free RAM in upper Bank 1: `heap_bytes` for BoundedHeap + 2 MiB for secondary stacks.
    let objects = BootObjects {
        kernel_image: PhysicalRange::new(image_base, image_size),
        fdt_blob: PhysicalRange::new(fdt_ptr as u64, fdt_size as u64),
    };
    let initrd_opt = desc.initrd();
    let heap_bytes = recommended_heap_bytes(initrd_opt.map(|ir| ir.size));
    let mut extra_buf = [Reservation::unresolved(ReservationKind::Firmware); 1];
    let extra_slice: &[Reservation] = if let Some(ir) = initrd_opt {
        extra_buf[0] = Reservation::resolved(ReservationKind::Firmware, ir);
        &extra_buf[..1]
    } else {
        &[]
    };
    let plan = match MemoryPlan::<64>::from_fdt_with_policy(
        fdt,
        objects,
        extra_slice,
        DynamicReservationPolicy::IgnoreReusableSharedDmaPool,
    ) {
        Ok(p) => p,
        Err(_) => fail(&mut console, "MemoryPlan rejected live FDT"),
    };
    let total_bank1_bytes = heap_bytes + TWO_MIB;
    let Some(bank1_arena) = select_upper_bank_heap(plan.regions(), total_bank1_bytes) else {
        fail(&mut console, "no Bank 1 arena available for heap + stacks");
    };
    let heap_range = PhysicalRange::new(bank1_arena.base, heap_bytes);
    let secondary_stacks_base = bank1_arena.base + heap_bytes;
    // SAFETY: `heap_range` is 2 MiB-aligned inside upper Bank 1, mapped Normal WB-WA.
    if !unsafe { HEAP.initialize(heap_range.base, heap_range.size) } {
        fail(&mut console, "BoundedHeap initialization failed");
    }
    let oversize = Layout::from_size_align((heap_range.size as usize) + 64, 16).unwrap();
    // SAFETY: Exhaustion check expects null.
    if !unsafe { HEAP.alloc(oversize) }.is_null() {
        fail(&mut console, "BoundedHeap failed exhaustion check");
    }
    writeln!(
        &mut console,
        "HEAP: base={:#x} size={} MiB stacks={:#x} (Bank 1)",
        heap_range.base,
        heap_range.size / (1024 * 1024),
        secondary_stacks_base
    )
    .ok();
    flush_fb_barrier();

    // 5. PSCI 1.0 SMC secondary bring-up using dynamic FDT MPIDRs & Bank 1 stacks.
    // SAFETY: MMU is active on primary; `secondary_stacks_base` owns 2 MiB of
    // mapped Normal WB-WA Bank 1 RAM; `bring_up_secondaries` cleans boot args
    // and page tables to PoC before issuing verified `smc #0` `CPU_ON_64`.
    let smp_rep =
        unsafe { bring_up_secondaries(&smp_topo, &mmu, cntfrq_hz, secondary_stacks_base) };
    let psci_maj = (smp_rep.psci_version_raw >> 16) & 0xffff;
    let psci_min = smp_rep.psci_version_raw & 0xffff;
    writeln!(
        &mut console,
        "PSCI v{psci_maj}.{psci_min} ({:#x}): online={}/{} ({}G+{}S) fail={} to={}",
        smp_rep.psci_version_raw,
        smp_rep.online_count,
        smp_rep.dt_cpus_found,
        smp_rep.gold_online_count,
        smp_rep.silver_online_count,
        smp_rep.failed_on_calls,
        smp_rep.timed_out_cores
    )
    .ok();

    // 6. Fail-closed CPU feature intersection across EVERY online core.
    let mut online_features = [CpuFeatures::default(); MAX_WORKERS];
    let feat_count = SMP_POOL.collect_online_features(&mut online_features);
    let gate = FeatureGate::from_per_core(&online_features[..feat_count]);
    let selected_backend = gate.select_backend();
    writeln!(
        &mut console,
        "POLICY ({feat_count} cores): neon={} dotprod={} backend={}",
        u8::from(gate.common_features().neon),
        u8::from(gate.common_features().dotprod),
        selected_backend.name()
    )
    .ok();
    flush_fb_barrier();

    // 7. Zero-copy GGUF bytes from ABL `/chosen/linux,initrd` (or synthetic fallback).
    let (model_bytes, is_real_model): (&[u8], bool) = match initrd_opt {
        Some(ir) => {
            let Ok(ir_end) = ir.end() else {
                fail(&mut console, "initrd range overflow");
            };
            writeln!(
                &mut console,
                "INITRD: {:#x}..{:#x} ({} B)",
                ir.base, ir_end, ir.size
            )
            .ok();
            let inside_ram = desc
                .ram()
                .iter()
                .any(|b| b.end().is_ok_and(|be| ir.base >= b.base && ir_end <= be));
            let overlaps_res = desc.reservations().iter().any(|r| {
                r.range
                    .is_some_and(|rr| rr.end().is_ok_and(|re| ir.base < re && rr.base < ir_end))
            });
            if !inside_ram || overlaps_res {
                fail(&mut console, "initrd overlaps reserved or unmapped RAM");
            }
            let Ok(len) = usize::try_from(ir.size) else {
                fail(&mut console, "initrd size overflows usize");
            };
            // SAFETY: Verified inside non-reserved mapped RAM and excluded from HEAP.
            (
                unsafe { core::slice::from_raw_parts(ir.base as *const u8, len) },
                true,
            )
        }
        None => {
            writeln!(
                &mut console,
                "INITRD: none -> synthetic_qwen35.gguf ({} B)",
                SYNTHETIC_GGUF.len()
            )
            .ok();
            (SYNTHETIC_GGUF, false)
        }
    };
    flush_fb_barrier();

    let load_t0 = read_cntvct_el0();
    let gguf = match Gguf::parse(model_bytes, &Limits::default()) {
        Ok(g) => g,
        Err(_) => fail(&mut console, "GGUF parse failed"),
    };
    let tokenizer = match Tokenizer::from_gguf(&gguf) {
        Ok(t) => t,
        Err(_) => fail(&mut console, "Tokenizer::from_gguf failed"),
    };
    let model = match Model::load(&gguf) {
        Ok(m) => m,
        Err(_) => fail(&mut console, "Model::load failed"),
    };
    let load_us = ticks_to_us(read_cntvct_el0().saturating_sub(load_t0), cntfrq_hz).unwrap_or(0);
    writeln!(
        &mut console,
        "MODEL: vocab={} layers={} dim={} load={} us",
        model.config.vocab_size, model.config.n_layers, model.config.dim, load_us
    )
    .ok();
    flush_fb_barrier();

    let mut prompt_tokens = Vec::new();
    if is_real_model {
        if tokenizer
            .encode(PROMPT_TEXT, tokenizer.add_bos, 64, &mut prompt_tokens)
            .is_err()
            || prompt_tokens.is_empty()
        {
            fail(&mut console, "prompt tokenization failed");
        }
    } else {
        let Some(t1) = tokenizer.token_id("t1") else {
            fail(&mut console, "synthetic token t1 missing");
        };
        let Some(t2) = tokenizer.token_id("t2") else {
            fail(&mut console, "synthetic token t2 missing");
        };
        prompt_tokens.push(t1);
        prompt_tokens.push(t2);
    }

    let session_opts = SessionOptions {
        context_len: 128,
        max_bytes: heap_bytes / 2,
        kv_type: KvType::F32,
    };
    let gen_count = if is_real_model { GENERATE_TOKENS } else { 8 };
    let prompt_len = prompt_tokens.len() as u64;
    let decode_steps = (gen_count - 1) as u64;

    let baseline = HEAP.telemetry();
    if !baseline.conserved() {
        fail(&mut console, "baseline heap conservation failed");
    }

    // 8. 4-way SMP benchmark: 1x Silver, 1x Gold, 4x Gold (same-cluster), ALL 8 cores.
    writeln!(
        &mut console,
        "\n--- SMP BENCH ({gen_count} TOK, HYBRID SPIN+CHUNKED) ---"
    )
    .ok();
    flush_fb_barrier();

    let run_1s = match run_timed_generation(
        &model,
        session_opts,
        &prompt_tokens,
        gen_count,
        &selected_backend,
        &InlinePool,
        cntfrq_hz,
    ) {
        Ok(r) => r,
        Err(msg) => fail(&mut console, msg),
    };
    let base_dec_x100 = tok_per_sec_x100(decode_steps, run_1s.decode_us);
    print_bench_line(
        &mut console,
        "1x Silver ",
        1,
        prompt_len,
        decode_steps,
        &run_1s,
        base_dec_x100,
        true,
    );

    let mut all_parity_ok = true;
    let gold_driver = SMP_POOL.first_gold_secondary();
    let gold_mask = SMP_POOL.gold_only_mask();
    let all_mask = SMP_POOL.online_mask();

    let run_1g = if let Some(g0) = gold_driver {
        let slot = SyncResultSlot::empty();
        SMP_POOL.exec_on_slot(g0, &|| {
            slot.store(run_timed_generation(
                &model,
                session_opts,
                &prompt_tokens,
                gen_count,
                &selected_backend,
                &InlinePool,
                cntfrq_hz,
            ));
        });
        let r = match slot.take() {
            Some(Ok(r)) => r,
            Some(Err(msg)) => fail(&mut console, msg),
            None => fail(&mut console, "1x Gold driver returned no result"),
        };
        let ok = r.tokens[..r.token_count] == run_1s.tokens[..run_1s.token_count];
        all_parity_ok &= ok;
        print_bench_line(
            &mut console,
            "1x Gold   ",
            1,
            prompt_len,
            decode_steps,
            &r,
            base_dec_x100,
            ok,
        );
        Some(r)
    } else {
        None
    };

    let run_4g = if let Some(g0) = gold_driver {
        if gold_mask.count_ones() > 1 {
            let slot = SyncResultSlot::empty();
            let gold_workers = gold_mask.count_ones() as usize;
            SMP_POOL.exec_on_slot(g0, &|| {
                let gold_view = SMP_POOL.view_from_driver(g0, gold_mask);
                slot.store(run_timed_generation(
                    &model,
                    session_opts,
                    &prompt_tokens,
                    gen_count,
                    &selected_backend,
                    &gold_view,
                    cntfrq_hz,
                ));
            });
            let r = match slot.take() {
                Some(Ok(r)) => r,
                Some(Err(msg)) => fail(&mut console, msg),
                None => fail(&mut console, "4x Gold driver returned no result"),
            };
            let ok = r.tokens[..r.token_count] == run_1s.tokens[..run_1s.token_count];
            all_parity_ok &= ok;
            print_bench_line(
                &mut console,
                "4x Gold L2",
                gold_workers,
                prompt_len,
                decode_steps,
                &r,
                base_dec_x100,
                ok,
            );
            Some(r)
        } else {
            None
        }
    } else {
        None
    };

    let run_all = if all_mask.count_ones() > 1 {
        let view = SMP_POOL.view(all_mask);
        let r = match run_timed_generation(
            &model,
            session_opts,
            &prompt_tokens,
            gen_count,
            &selected_backend,
            &view,
            cntfrq_hz,
        ) {
            Ok(r) => r,
            Err(msg) => fail(&mut console, msg),
        };
        let ok = r.tokens[..r.token_count] == run_1s.tokens[..run_1s.token_count];
        all_parity_ok &= ok;
        print_bench_line(
            &mut console,
            "ALL cores ",
            view.workers(),
            prompt_len,
            decode_steps,
            &r,
            base_dec_x100,
            ok,
        );
        Some(r)
    } else {
        None
    };

    // Strict zero-leak reclamation verification across consecutive identical sessions.
    let (after_prev, s1, s2) = match (&run_1g, &run_4g, &run_all) {
        (Some(a), Some(b), Some(c)) => (a.after, b, c),
        (Some(a), None, Some(c)) => (run_1s.after, a, c),
        (Some(a), Some(b), None) => (run_1s.after, a, b),
        (None, Some(b), Some(c)) => (run_1s.after, b, c),
        (None, None, Some(c)) => (baseline, &run_1s, c),
        (None, Some(b), None) => (baseline, &run_1s, b),
        (Some(a), None, None) => (baseline, &run_1s, a),
        (None, None, None) => {
            let r2 = match run_timed_generation(
                &model,
                session_opts,
                &prompt_tokens,
                gen_count,
                &selected_backend,
                &InlinePool,
                cntfrq_hz,
            ) {
                Ok(r) => r,
                Err(msg) => fail(&mut console, msg),
            };
            all_parity_ok &= r2.tokens[..r2.token_count] == run_1s.tokens[..run_1s.token_count];
            let reclaim_res = verify_reclamation_cycle(
                baseline,
                baseline,
                run_1s.after,
                run_1s.peak_live,
                run_1s.peak_block,
                r2.after,
                r2.peak_live,
                r2.peak_block,
            );
            print_story_and_footer(
                &mut console,
                &tokenizer,
                is_real_model,
                &run_1s.tokens[..run_1s.token_count],
                baseline,
                run_1s.after,
                r2.after,
                run_1s.peak_live,
                run_1s.peak_block,
                all_parity_ok,
                reclaim_res.is_ok(),
            );
            park()
        }
    };
    let reclaim_res = verify_reclamation_cycle(
        baseline,
        after_prev,
        s1.after,
        s1.peak_live,
        s1.peak_block,
        s2.after,
        s2.peak_live,
        s2.peak_block,
    );

    print_story_and_footer(
        &mut console,
        &tokenizer,
        is_real_model,
        &run_1s.tokens[..run_1s.token_count],
        baseline,
        s1.after,
        s2.after,
        s2.peak_live,
        s2.peak_block,
        all_parity_ok,
        reclaim_res.is_ok(),
    );
    park()
}

#[allow(clippy::too_many_arguments)]
fn print_story_and_footer(
    console: &mut FbConsole<'_>,
    tokenizer: &Tokenizer,
    is_real_model: bool,
    tokens: &[u32],
    baseline: HeapTelemetry,
    after1: HeapTelemetry,
    after2: HeapTelemetry,
    peak_live: usize,
    peak_block: usize,
    parity_ok: bool,
    reclaim_ok: bool,
) {
    let mut decoded = Vec::new();
    tokenizer.decode(tokens, &mut decoded);
    writeln!(
        console,
        "\n--- GENERATED STORY ({} TOKENS) ---",
        tokens.len()
    )
    .ok();
    console.set_colors(Color::GREEN, Color::BLACK);
    if is_real_model {
        write!(console, "{PROMPT_TEXT}").ok();
    }
    if let Ok(text) = core::str::from_utf8(&decoded) {
        writeln!(console, "{text}").ok();
    }

    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(console, "\n--- HEAP & PARITY ---").ok();
    writeln!(
        console,
        "HEAP   : peak_live={peak_live} B peak_blk={peak_block} B"
    )
    .ok();
    writeln!(
        console,
        "RECLAIM: base={} after1={} after2={} free_blks={} ok={reclaim_ok}",
        baseline.live_bytes, after1.live_bytes, after2.live_bytes, after2.free_blocks
    )
    .ok();
    writeln!(
        console,
        "SMP TOKEN PARITY ({}/{}): {}",
        tokens.len(),
        tokens.len(),
        if parity_ok { "PASS" } else { "FAIL" }
    )
    .ok();

    if parity_ok && reclaim_ok {
        console.set_colors(Color::GREEN, Color::BLACK);
        writeln!(console, "\nNOKIA 7.2 BARE-METAL SMP LLM PASS").ok();
    } else {
        console.set_colors(Color::AMBER, Color::BLACK);
        writeln!(console, "\nNOKIA 7.2 BARE-METAL SMP LLM WARN").ok();
    }
    console.set_colors(Color::WHITE, Color::BLACK);
    writeln!(console, "PARKED IN WFE - HOLD POWER TO REBOOT TO ANDROID").ok();
    flush_fb_barrier();
}

fn park() -> ! {
    loop {
        // SAFETY: Side-effect-free wait-for-event idle loop.
        unsafe {
            asm!("wfe", options(nomem, nostack, preserves_flags));
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    park()
}
